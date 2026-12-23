//! Command trees that act on entities and the world: `/recipe`, `/damage`,
//! `/rotate`, `/swing`, `/playsound`, `/stopsound`, `/particle`,
//! `/attribute`, `/ride`, `/spreadplayers`, `/place`, `/loot`,
//! `/forceload`, `/fillbiome`, `/worldborder`.
//!
//! Bedrock status (honest, not a PASS claim): the Bedrock production
//! dispatcher in `src/commands.rs` gates `/recipe`, `/spreadplayers`,
//! `/forceload`, `/loot`, `/place`, `/ride`, `/stopsound`, `/damage`,
//! `/playsound`, `/particle`, `/worldborder`, `/attribute` and
//! `/fillbiome` through [`command_id`] — a line this tree does not parse
//! to an executable id for that command is rejected with a usage
//! error before the local semantic handlers run, and the handlers'
//! duplicate shape validation (arity/action/shape checks for the
//! first eight) was deleted in the same changes, so this tree is the
//! single owner of those commands' syntax. Three Bedrock
//! harmonizations make that possible without rejecting Bedrock
//! lines: `/ride` target/vehicle and `/damage` target/damager are
//! multi-entity here (Bedrock selectors, e.g.
//! `/ride Alice mount @e[type=zombie]`; exactly-one damager stays a
//! handler semantic), `/damage` carries only the Bedrock
//! `<cause:DamageCause> [entity <damager>]` branch (the Java
//! damage-type/at/by tail is absent: the handler would read its
//! first token as the cause), and `/stopsound` carries the Bedrock
//! `<player> [sound]` branch beside the Java source branch (no
//! Java `*` branch: the handler would read `*` as the sound). The
//! local handlers still own semantics (target resolution and the
//! resulting effects), and AvailableCommands still comes from the
//! local Bedrock table. The gate harmonizes the Bedrock surface
//! the dispatcher/handlers already accept (case-insensitive
//! literals, tab separators, Bedrock-only selector options such
//! as `family=`/`hasitem=` and `@initiator`, whose internals stay
//! owned by the selector resolver) before parsing; the registered
//! tree itself keeps the Java shape above. The five later gates
//! harmonize the same way: `/playsound` gains the Bedrock
//! `<sound> [player] [pos] [volume] [pitch] [minimumVolume]`
//! branch beside the Java source branch (a junk source token
//! now parses as a player name and fails semantically as
//! no-such-player, never as an effect; pitch/minimumVolume are
//! unbounded above as the handler takes them); `/particle`
//! gains a Bedrock id branch (`minecraft:heart_particle`,
//! `[pos] [count]`) beside the Java `ParticleType` branch,
//! whose delta/speed/mode tail the handler refuses honestly;
//! bare `/worldborder` executes as `get` (the Java `time` tail
//! stays and the handler refuses it honestly); `/attribute`
//! targets are multi-player, its name is a plain id (the
//! handler's attribute list is the semantic check, as the Java
//! `Registries` data is not supplied on the Bedrock side), and
//! bare `<target> <attribute>` / `... base` execute as the
//! handler's default `get`; `/fillbiome`'s biome is likewise a
//! plain id (name resolution stays the handler's shared
//! resolver) and its `replace` filter stays registry-checked,
//! so the gate rejects that form the handler cannot take.
//! Foreign namespaces on `attribute`/`place` names and Java
//! particle SNBT options are likewise refused at the gate:
//! those handlers strip/read the token in a way that would
//! apply a vanilla namesake or claim a bogus spawn.
//! `/rotate` and `/swing` are gated the same way and now have
//! production handlers (`cmd_rotate`/`cmd_swing` in
//! `src/commands.rs`, Java-only so not advertised to Bedrock):
//! rotate sets yaw/pitch live (player MovePlayer rotation sync,
//! mob MoveActorAbsolute to seers), swing sends the Bedrock
//! arm-swing (player Animate 1, mob ActorEvent 4); the Java
//! offhand/animation/duration swing tail has no Bedrock channel
//! and is an honest handler error, never a claimed swing.
//! The gate also harmonizes the Bedrock token surface the
//! handlers already accept at their anchored positions (see
//! [`harmonize_tokens`]): numeric spellings Brigadier cannot read
//! (`+5`, `1e2`, `~+2`), float block coordinates the handlers
//! floor, a `/spreadplayers` maxRange below Java's minimum of 1,
//! `^` in two-axis positions, and plain target names over Java's
//! 16-unit player-name cap. The same anchored harmonization
//! covers the Java-only tails the handlers refuse honestly
//! (spreadplayers `under`, loot replace/insert/fish/kill/mine,
//! place jigsaw/template, particle delta/viewers, swing
//! duration, worldborder `time`), so their Bedrock spellings
//! reach that refusal instead of a gate usage error.
//! One tokenization mismatch is rejected outright instead of
//! harmonized: whitespace the gate and the production tokenizer
//! (double quotes and bracket depth only) disagree on splitting
//! — the tree reads `'Alice Bob'` as one string argument but
//! the handler would see two tokens and shift every following
//! index, and conversely a mid-word double quote
//! (`damage Al"ice 2`) or a bracket inside a single-quoted
//! segment (`@e[name='a[b c']`) merges the following tokens
//! for the handler while the gate still sees them separate —
//! except in the inline SNBT tails the `/loot` and
//! `/place feature` handlers rejoin from their tokens.
//! Build/tests on a snapshot, supervisor
//! confirmation and phone verification are still owed before any
//! PASS claim.
use super::{
    Dispatcher,
    args::{Arg, ArgType, integer},
    vanilla::{ENTITIES, ENTITY, GAMEMASTERS, PLAYERS},
};
use horizon_client_core::sound_source::SOUND_SOURCES;

/// Whether a Java sound-source literal is one the production
/// handlers actually read as a source. Java `SoundSource` also
/// has `ui`, but the handlers' source lists omit it:
/// `/playsound <sound> ui <player>` reads `ui` as the player
/// (and the player token as the volume), and
/// `/stopsound <player> ui <sound>` reads `ui` as the sound
/// name and stops that instead of refusing the source. So the
/// gate registers only the ten sources the handlers read, the
/// same split as the absent stopsound `*` branch; `ui` stays
/// an ordinary player/sound token in the Bedrock branches
/// until the handlers learn it as a source.
fn handler_sound_source(name: &str) -> bool {
    name != "ui" && SOUND_SOURCES.contains(&name)
}

fn float(min: f32) -> ArgType {
    ArgType::Float { min, max: f32::MAX }
}
fn double() -> ArgType {
    ArgType::Double {
        min: f64::MIN,
        max: f64::MAX,
    }
}

/// The shared `/spreadplayers … <respectTeams> <targets>` tail, with and
/// without the `under <maxHeight>` branch: one owner for both shapes.
fn spread_tail(d: &mut Dispatcher, parent: usize) {
    let respect = d.argument(parent, "respectTeams", ArgType::Bool);
    let targets = d.argument(respect, "targets", ENTITIES);
    d.executes(targets, "spreadplayers");
}

/// The shared `/loot … (fish|mine) <pos> [<hand>|<tool>]` tail: one
/// owner for both loot sources.
fn hand_or_tool(d: &mut Dispatcher, pos: usize, id: &'static str) {
    for hand in ["mainhand", "offhand"] {
        let h = d.literal(pos, hand);
        d.executes(h, id);
    }
    let tool = d.argument(pos, "tool", ArgType::Item);
    d.executes(tool, id);
}

/// Whether [`gate_line`] would return `line` byte for byte:
/// plain ASCII graphic tokens separated by single spaces, with
/// nothing the gate rewrites (no uppercase to lower, no `@`
/// selector to placeholder, no quote or brace to validate) and
/// no whitespace run to collapse. Non-space bytes must be ASCII
/// graphic, not merely non-whitespace: a vertical tab is
/// `char::is_whitespace` (so the gate collapses it) but not
/// `u8::is_ascii_whitespace`, so a whitespace-only check would
/// borrow a line the gate actually rewrites.
fn gate_identity(line: &str) -> bool {
    let mut prev_space = true;
    for &b in line.as_bytes() {
        if b == b' ' {
            if prev_space {
                return false;
            }
            prev_space = true;
            continue;
        }
        prev_space = false;
        if !b.is_ascii_graphic()
            || b.is_ascii_uppercase()
            || matches!(b, b'"' | b'\'' | b'@' | b'{' | b'}')
        {
            return false;
        }
    }
    !prev_space || line.is_empty()
}

/// The gate copy of a production line, harmonized to the Bedrock
/// surface the dispatcher and handlers already accept but the Java
/// tree would wrongly reject: literals are case-insensitive in
/// Bedrock dispatch (`/RECIPE GIVE Alice stick`, `/damage Alice 2 FALL`), any
/// whitespace separates tokens (the Bedrock tokenizer splits on tabs
/// too), and selector internals are owned by the Bedrock selector
/// resolver — Bedrock-only options (`family=`, `hasitem=`, `c=`,
/// `r=`) and `@initiator` have no Java selector form, so a selector
/// token is replaced by the `@s` placeholder (valid in both the
/// single-entity and multi-entity positions of this tree) and only
/// the command shape around it is gated here, the same split
/// `vanilla::bedrock_command_id` uses. Quoted text (player names, inline-table
/// strings) is copied verbatim, as is unquoted text inside an
/// inline SNBT compound (`/loot ... loot {pools:[...]}`,
/// `/place feature {...}`), whose keys are case-sensitive to the
/// codec that re-decodes the original; semantics still see the
/// original line, so lower-casing the copy cannot change an effect.
/// `None` when the line is malformed in a way the placeholder copy
/// would otherwise hide: unbalanced/mismatched selector brackets,
/// an unterminated quote, or an unbalanced SNBT compound. The
/// placeholder must never widen such a line to `@s` and let it
/// reach a handler as if its shape had been gated.
fn gate_line(line: &str) -> Option<std::borrow::Cow<'_, str>> {
    // The common dispatch is already in gate form (a plain
    // lowercase Bedrock line): borrow it instead of allocating
    // and copying a fresh `String` on every call, the same
    // split `harmonize_tokens` already makes for its output.
    if gate_identity(line) {
        return Some(std::borrow::Cow::Borrowed(line));
    }
    gate_line_slow(line)
}

/// The rewriting half of [`gate_line`], for a line the caller
/// already established is not in gate form. Split out so
/// [`command_id`] — which runs [`gate_identity`] first to skip
/// the tokenizer-mismatch scan on a plain line — does not pay
/// that identity scan a second time here on every non-plain
/// dispatch. An identity line passed here anyway would still
/// come out with the same text, only owned instead of
/// borrowed, so the split cannot change a gate result.
fn gate_line_slow(line: &str) -> Option<std::borrow::Cow<'_, str>> {
    // Scan the line in place by byte index: this runs on every
    // production dispatch of these commands, so collecting a
    // `Vec<char>` copy of the whole line (and a lower-cased
    // `String` per selector kind below) was pure allocation
    // overhead on top of the one output string the gate needs.
    let bytes = line.as_bytes();
    let mut out = String::with_capacity(line.len());
    let mut quote: Option<char> = None;
    let mut escaped = false;
    let mut pending_space = false;
    let mut brace_depth = 0i32;
    let mut i = 0;
    while i < line.len() {
        let ch = line[i..].chars().next().unwrap();
        if let Some(q) = quote {
            out.push(ch);
            if escaped {
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else if ch == q {
                quote = None;
            }
            i += ch.len_utf8();
            continue;
        }
        if ch.is_whitespace() {
            pending_space = true;
            i += ch.len_utf8();
            continue;
        }
        if pending_space && !out.is_empty() {
            out.push(' ');
        }
        // A token starts exactly when whitespace preceded this
        // character or nothing has been copied yet: mid-token,
        // the last copied character is a token character, a
        // closing quote or the `@s` placeholder, never the
        // separator space (that is pushed only on the
        // whitespace transition handled just above). Reading
        // that off `pending_space` keeps `out.ends_with(' ')`
        // off every character of a rewritten line.
        let token_start = pending_space || out.is_empty();
        pending_space = false;
        // A selector token: `@` + kind word + optional balanced
        // `[...]` options (quotes inside may hold brackets/spaces).
        // Only the kinds the production resolver knows are replaced;
        // an unknown word (`@foo`, `@sfoo`) is copied through so the
        // tree rejects it instead of the placeholder silently
        // widening it to `@s`.
        let selector_kind_len = if ch == '@' && token_start {
            let mut end = i + 1;
            while bytes.get(end).is_some_and(u8::is_ascii_alphabetic) {
                end += 1;
            }
            let kind = &line[i + 1..end];
            if ["a", "e", "n", "p", "r", "s", "initiator"]
                .iter()
                .any(|known| kind.eq_ignore_ascii_case(known))
            {
                Some(end - i)
            } else {
                None
            }
        } else {
            None
        };
        if let Some(kind_len) = selector_kind_len {
            i += kind_len;
            if bytes.get(i) == Some(&b'[') {
                // Bracket kinds must nest properly (`hasitem={...}`
                // inside `[...]`): a bare depth count would let
                // `@e[family=mob}` close the options with `}` and
                // widen the malformed selector to `@s`. Real
                // selector nesting is a few levels deep, so the
                // stack lives in a fixed buffer and only spills
                // to a `Vec` past it instead of allocating for
                // every selector with options.
                let mut stack = ['\0'; 16];
                let mut depth = 0usize;
                let mut spill: Vec<char> = Vec::new();
                let mut inner_quote: Option<char> = None;
                let mut inner_escaped = false;
                // A quote opens only where a string can start, so
                // an apostrophe inside an unquoted option value
                // (`name=don't`) stays a word character instead
                // of swallowing the closing bracket.
                let mut prev = '\0';
                while i < line.len() {
                    let c = line[i..].chars().next().unwrap();
                    i += c.len_utf8();
                    if let Some(q) = inner_quote {
                        if inner_escaped {
                            inner_escaped = false;
                        } else if c == '\\' {
                            inner_escaped = true;
                        } else if c == q {
                            inner_quote = None;
                            prev = c;
                        }
                        continue;
                    }
                    if (c == '"' || c == '\'')
                        && matches!(prev, '=' | ',' | '[' | '{' | ':')
                    {
                        inner_quote = Some(c);
                    } else if c == '[' || c == '{' {
                        if depth < stack.len() {
                            stack[depth] = c;
                            depth += 1;
                        } else {
                            spill.push(c);
                        }
                    } else if c == ']' || c == '}' {
                        let opener = if c == ']' { '[' } else { '{' };
                        let popped = match spill.pop() {
                            Some(c) => Some(c),
                            None if depth > 0 => {
                                depth -= 1;
                                Some(stack[depth])
                            }
                            None => None,
                        };
                        if popped != Some(opener) {
                            return None;
                        }
                        if depth == 0 && spill.is_empty() {
                            break;
                        }
                    }
                    if !c.is_whitespace() {
                        prev = c;
                    }
                }
                if depth != 0 || !spill.is_empty() || inner_quote.is_some() {
                    return None;
                }
            }
            out.push_str("@s");
            continue;
        }
        // A quote opens only where a string can start (token start or
        // after an NBT/selector separator), so an apostrophe inside a
        // word (`don't`) stays a word character.
        if (ch == '"' || ch == '\'')
            && (token_start
                || out.ends_with([':', '{', '[', ',', '=', '.']))
        {
            quote = Some(ch);
            out.push(ch);
        } else if brace_depth > 0 {
            // Inline SNBT: keys/values are case-sensitive.
            out.push(ch);
        } else {
            out.push(ch.to_ascii_lowercase());
        }
        match ch {
            '{' => brace_depth += 1,
            '}' => {
                brace_depth -= 1;
                if brace_depth < 0 {
                    return None;
                }
            }
            _ => {}
        }
        i += ch.len_utf8();
    }
    if quote.is_some() || brace_depth != 0 {
        return None;
    }
    Some(std::borrow::Cow::Owned(out))
}

/// Token spans of a gate line: split on whitespace outside quotes
/// and `[]`/`{}` depth, mirroring the production tokenizer (a quote
/// opens only where a string can start, as in [`gate_line`], and
/// depth saturates at zero: an unmatched closer in a plain token
/// such as a target `Alice]` must not merge the rest of the line
/// into that token's span, or the target placeholder would
/// swallow the following arguments and gate a shape the handler
/// reads with shifted indices), so an inline SNBT table/feature
/// stays one token. Only the first `limit` spans are collected
/// and the scan stops there: both callers read anchored token
/// positions near the head of the line, so tokenizing a long
/// inline SNBT tail (or junk after it) to the end was wasted
/// work on every dispatch. The spans live in a fixed stack
/// buffer (the deepest anchored position either caller reads
/// is token 12, so 13 slots cover both): collecting them in a
/// `Vec::with_capacity(limit)` allocated on every dispatch of
/// these commands, even lines needing no placeholder at all.
/// Returns the buffer and how many leading slots are filled.
fn token_spans(line: &str, limit: usize) -> ([(usize, usize); 13], usize) {
    let limit = limit.min(13);
    let mut spans = [(0, 0); 13];
    let mut filled = 0usize;
    if limit == 0 {
        return (spans, filled);
    }
    let mut start: Option<usize> = None;
    let mut quote: Option<char> = None;
    let mut escaped = false;
    let mut depth = 0i32;
    let mut prev: Option<char> = None;
    // Gate lines are overwhelmingly ASCII, so scan bytes
    // instead of decoding every `char` and asking the Unicode
    // whitespace table about it: for an ASCII byte the
    // whitespace set is exactly the six bytes matched below,
    // and every other decision here (quote, escape, bracket)
    // is already an ASCII character. The first non-ASCII byte
    // resumes the exact char loop with the state carried
    // over, so a Unicode name or separator tokenizes byte
    // for byte as before, and the `limit` early stop still
    // keeps a long tail past the anchored tokens unscanned
    // (an up-front `is_ascii` check would walk that tail).
    let bytes = line.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        let b = bytes[i];
        if b >= 0x80 {
            for (offset, ch) in line[i..].char_indices() {
                let i = i + offset;
                if start.is_none() && !ch.is_whitespace() {
                    start = Some(i);
                }
                if let Some(q) = quote {
                    if escaped {
                        escaped = false;
                    } else if ch == '\\' {
                        escaped = true;
                    } else if ch == q {
                        quote = None;
                    }
                } else if (ch == '"' || ch == '\'')
                    && prev.is_none_or(|p| {
                        p.is_whitespace()
                            || matches!(p, ':' | '{' | '[' | ',' | '=' | '.')
                    })
                {
                    quote = Some(ch);
                } else if ch == '[' || ch == '{' {
                    depth += 1;
                } else if ch == ']' || ch == '}' {
                    depth = (depth - 1).max(0);
                } else if ch.is_whitespace() && depth == 0 {
                    if let Some(s) = start.take() {
                        spans[filled] = (s, i);
                        filled += 1;
                        if filled == limit {
                            return (spans, filled);
                        }
                    }
                }
                prev = Some(ch);
            }
            break;
        }
        let whitespace =
            matches!(b, b' ' | b'\t' | b'\n' | 0x0b | 0x0c | b'\r');
        if start.is_none() && !whitespace {
            start = Some(i);
        }
        if let Some(q) = quote {
            if escaped {
                escaped = false;
            } else if b == b'\\' {
                escaped = true;
            } else if b as char == q {
                quote = None;
            }
        } else if (b == b'"' || b == b'\'')
            && prev.is_none_or(|p| {
                p.is_whitespace() || matches!(p, ':' | '{' | '[' | ',' | '=' | '.')
            })
        {
            quote = Some(b as char);
        } else if b == b'[' || b == b'{' {
            depth += 1;
        } else if b == b']' || b == b'}' {
            depth = (depth - 1).max(0);
        } else if whitespace && depth == 0 {
            if let Some(s) = start.take() {
                spans[filled] = (s, i);
                filled += 1;
                if filled == limit {
                    return (spans, filled);
                }
            }
        }
        prev = Some(b as char);
        i += 1;
    }
    if let Some(s) = start {
        spans[filled] = (s, line.len());
        filled += 1;
    }
    (spans, filled)
}

/// The placeholder replacements [`harmonize_tokens`] collects, in
/// a fixed stack buffer: no branch placeholders more than nine
/// tokens (the particle delta tail: position, delta, speed,
/// count and viewers), so sixteen slots cover every branch with
/// margin. Collecting them in a `Vec` allocated on every
/// dispatch that needed a placeholder — and grew past its
/// initial capacity on the nine-replacement particle line —
/// for a list that is sorted, applied once and dropped.
struct ReplaceList {
    items: [(usize, usize, &'static str); 16],
    len: usize,
}

impl ReplaceList {
    fn new() -> Self {
        Self {
            items: [(0, 0, ""); 16],
            len: 0,
        }
    }

    fn push(&mut self, item: (usize, usize, &'static str)) {
        debug_assert!(self.len < self.items.len());
        if self.len < self.items.len() {
            self.items[self.len] = item;
            self.len += 1;
        }
    }

    fn is_empty(&self) -> bool {
        self.len == 0
    }

    fn sort_unstable(&mut self) {
        self.items[..self.len].sort_unstable();
    }
}

/// Placeholder harmonization for the Bedrock tokens the handlers
/// accept but the Java argument types would wrongly reject, at the
/// anchored token positions where each handler actually reads them
/// (the same split `tree_data::harmonize_tokens` and
/// `vanilla::bedrock_command_id` use): numeric spellings Brigadier's
/// reader cannot read (`+5`, `1e2`, `1f`, `~+2`) that the handlers
/// convert through the `args::bedrock_*` owners, float block
/// coordinates the handlers floor (`/fillbiome 10.5 ...`), a
/// `/spreadplayers` maxRange below Java's minimum of 1 (the Bedrock
/// handler takes any non-negative float), `^` coordinates in the
/// two-axis positions whose handlers read `^` as relative, and plain
/// target names over Java's 16-unit player-name cap or holding
/// characters its unquoted string rejects (the handlers resolve
/// Bedrock names however long). A numeric token is placeholdered
/// only when the handler's own converter accepts it in the
/// handler's range, so the gate neither rejects a live form nor
/// admits one the handler would refuse; the placeholder keeps the
/// token's class (`^`/`~`/absolute, a value inside the tree node's
/// range) and the tree still gates the whole shape around it.
/// The Java-only tails the handlers refuse honestly (spreadplayers
/// `under`, loot replace/insert/fish/kill/mine, place
/// jigsaw/template, particle delta/speed/count and viewers, swing
/// duration, worldborder `time`) are harmonized the same way at
/// their anchored positions, with the tree node's range as the
/// validity check: their plain spellings already reach the
/// handler's honest refusal, so a Bedrock spelling or a long
/// target name must not be usage-rejected at the gate instead.
/// A token already spelled the way the tree node reads it (a
/// plain decimal inside the node's range) is left in place
/// instead of placeholdered: placeholdering it anyway forced
/// an owned copy of the whole gate line on nearly every
/// dispatch (`damage alice 2 fall` became `damage alice 0
/// fall`), even though the tree parses the original token to
/// the same shape. Semantics see the original line, never the
/// placeholders.
fn harmonize_tokens<'a>(line: &'a str) -> std::borrow::Cow<'a, str> {
    use super::args::{
        bedrock_angle, bedrock_coord_f64, bedrock_double, bedrock_float,
        bedrock_int,
    };
    // Tokenize only as far as the matched branch below reads:
    // a fixed thirteen-token scan walked the whole inline
    // SNBT tail of `loot give alice loot {...}` (and any long
    // junk tail of a shallow branch) on every dispatch,
    // although that branch reads nothing past its source
    // keyword. The branch is picked off the space-split head
    // words first: a gate line separates tokens with single
    // spaces, and a head word that is exactly a command or
    // subcommand literal holds no quote or bracket, so no
    // quoted segment or bracket depth is open at its end and
    // the gate tokenization agrees on it and on every
    // anchored position after it. A head word that is not
    // exact (quoted, bracketed, unknown) reaches no anchored
    // read the limit could truncate, exactly as the match
    // below already treated it; an unknown command reads
    // nothing at all and borrows the line unscanned.
    const NO_LOOT_SOURCE: &[usize] = &[];
    const LOOT_GIVE_SOURCE: &[usize] = &[3];
    const LOOT_POS_SOURCE: &[usize] = &[5];
    const LOOT_REPLACE_ENTITY_SOURCES: &[usize] = &[5, 6];
    const LOOT_REPLACE_BLOCK_SOURCES: &[usize] = &[7, 8];
    let mut head = line
        .trim_start_matches(' ')
        .split(' ')
        .filter(|word| !word.is_empty());
    // For `loot` the first scan stops at the source keyword
    // (the shallowest candidate when an optional count may
    // shift it one token later); the extension loop below
    // rescans only when that keyword's own tail (the
    // fish/mine position, the kill target, or the
    // count-shifted source itself) is actually read, so an
    // inline SNBT table after a `loot` source is never
    // walked here at all.
    let (mut limit, loot_sources) = match head.next() {
        Some("stopsound") => (2, NO_LOOT_SOURCE),
        Some("recipe") => match head.next() {
            Some("give" | "take") => (3, NO_LOOT_SOURCE),
            _ => (2, NO_LOOT_SOURCE),
        },
        Some("worldborder") => match head.next() {
            Some("add" | "set" | "center" | "damage" | "warning") => {
                (4, NO_LOOT_SOURCE)
            }
            _ => (2, NO_LOOT_SOURCE),
        },
        Some("ride") => (4, NO_LOOT_SOURCE),
        Some("swing") => (5, NO_LOOT_SOURCE),
        Some("damage" | "rotate") => (6, NO_LOOT_SOURCE),
        Some("forceload") => match head.next() {
            Some("add" | "remove" | "query") => (6, NO_LOOT_SOURCE),
            _ => (2, NO_LOOT_SOURCE),
        },
        Some("fillbiome") => (7, NO_LOOT_SOURCE),
        Some("attribute") => (8, NO_LOOT_SOURCE),
        Some("spreadplayers") => (9, NO_LOOT_SOURCE),
        Some("playsound") => (10, NO_LOOT_SOURCE),
        Some("particle") => (12, NO_LOOT_SOURCE),
        Some("place") => match head.next() {
            Some("feature" | "structure") => (6, NO_LOOT_SOURCE),
            Some("jigsaw") => (8, NO_LOOT_SOURCE),
            Some("template") => (10, NO_LOOT_SOURCE),
            _ => (2, NO_LOOT_SOURCE),
        },
        Some("loot") => match head.next() {
            Some("give") => (4, LOOT_GIVE_SOURCE),
            Some("spawn" | "insert") => (6, LOOT_POS_SOURCE),
            Some("replace") => match head.next() {
                Some("entity") => (6, LOOT_REPLACE_ENTITY_SOURCES),
                Some("block") => (8, LOOT_REPLACE_BLOCK_SOURCES),
                _ => (3, NO_LOOT_SOURCE),
            },
            _ => (2, NO_LOOT_SOURCE),
        },
        _ => return std::borrow::Cow::Borrowed(line),
    };
    let (mut spans, mut filled) = token_spans(line, limit);
    loop {
        let required = loot_sources
            .iter()
            .map(|&s| {
                match spans
                    .get(s)
                    .filter(|_| s < filled)
                    .map(|&(a, b)| &line[a..b])
                {
                    Some("fish") => s + 5,
                    Some("mine") => s + 4,
                    Some("kill") => s + 2,
                    // The optional replace count shifts the
                    // source keyword one token later; read it
                    // before deciding on its tail.
                    Some(t)
                        if loot_sources.len() > 1
                            && s == loot_sources[0]
                            && bedrock_int(t, 0, i32::MAX).is_some() =>
                    {
                        s + 2
                    }
                    _ => 0,
                }
            })
            .max()
            .unwrap_or(0);
        // `filled < limit` means the scan already reached the
        // end of the line, so the spans are complete however
        // far the branch would have read.
        if required <= limit || filled < limit {
            break;
        }
        limit = required;
        (spans, filled) = token_spans(line, limit);
    }
    let spans = &spans[..filled];
    let tok = |i: usize| spans.get(i).map(|&(s, e)| &line[s..e]);
    let mut replace = ReplaceList::new();
    let placeholder = |i: usize, text: &'static str, replace: &mut ReplaceList| {
        if let Some(&(s, e)) = spans.get(i) {
            replace.push((s, e, text));
        }
    };
    // A plain Brigadier number spelling (`-12`, `3.5`): the
    // tree's number reader admits only `[0-9.-]` and parses
    // exactly this shape, so such a token needs no placeholder
    // when its value is inside the tree node's range (which
    // `valid` plus the checks below establish). Bedrock-only
    // spellings (`+5`, `1e2`, `1f`, `.5`, `5.`) are not plain
    // here and still placeholder.
    fn plain_number(t: &str) -> bool {
        let t = t.strip_prefix('-').unwrap_or(t);
        let (int, frac) = match t.split_once('.') {
            Some((int, frac)) => (int, Some(frac)),
            None => (t, None),
        };
        !int.is_empty()
            && int.bytes().all(|b| b.is_ascii_digit())
            && frac.is_none_or(|f| {
                !f.is_empty() && f.bytes().all(|b| b.is_ascii_digit())
            })
    }
    // Whether a coordinate token resolves, through the same
    // `bedrock_coord` owner the handlers use. A `^` token is
    // rewritten to its `~` form in a stack buffer first:
    // `bedrock_coord` itself rewrites `^` with `format!`, so
    // validating a local position (`^ ^ ^`, checked by
    // `is_pos`) allocated a fresh `String` per token per
    // check on every such dispatch.
    // A token too long for the buffer (a hundreds-of-digits
    // spelling) keeps the allocating owner path, so validity
    // is the owner's either way, byte for byte.
    fn coord_valid(t: &str) -> bool {
        use super::args::bedrock_coord;
        let Some(rest) = t.strip_prefix('^') else {
            return bedrock_coord(t, 0.0).is_some();
        };
        let mut buf = [0u8; 64];
        if rest.len() + 1 > buf.len() {
            return bedrock_coord(t, 0.0).is_some();
        }
        buf[0] = b'~';
        buf[1..=rest.len()].copy_from_slice(rest.as_bytes());
        // `~` plus a slice of the original token is valid UTF-8.
        let rewritten = std::str::from_utf8(&buf[..=rest.len()]).unwrap();
        bedrock_coord(rewritten, 0.0).is_some()
    }
    // A scalar the handler converts with `valid`: placeholdered
    // with a spelling inside the tree node's range, unless it
    // is already a plain spelling the node reads. The one
    // range gap between `valid` and its node is a placeholder
    // of `1` (spreadplayers maxRange, whose handler range
    // starts at 0 but whose node starts at 1; the other `1`
    // placeholders already validate from 1), so a plain token
    // below 1 still placeholders there instead of failing the
    // node's minimum. A leading `~` only reaches here for
    // rotate angles, whose Rotation node reads it natively.
    // The plain check runs before `valid`: a plain token was
    // never placeholdered whether the handler's converter
    // accepted it or not (accepted: the node reads it as-is;
    // refused: no placeholder either, and the node/handler
    // refuse it downstream exactly as before), so running the
    // converter parse on every plain scalar (`damage alice 2`,
    // spread distances, volumes) could not change the gate
    // line. Only a Bedrock spelling, and the plain-below-1
    // range gap above, still pay for the converter.
    let scalar = |i: usize,
                  valid: &dyn Fn(&str) -> bool,
                  text: &'static str,
                  replace: &mut ReplaceList| {
        let Some(t) = tok(i) else { return };
        let plain = t == "~"
            || plain_number(t.strip_prefix('~').unwrap_or(t));
        // A plain spelling is at least 1 exactly when it is
        // unsigned and its integer part holds a non-zero
        // digit (`01`, `1.0`); `0.5`, `00.5` and every
        // negative stay below. Reading that off the digits
        // keeps an `f64` parse off every plain maxRange /
        // count / depth token. A `~` spelling is not plain
        // here and still falls through to `valid`, exactly
        // as it did when the parse refused it.
        let plain_at_least_one = text == "1"
            && t.as_bytes().first().is_some_and(u8::is_ascii_digit)
            && t.split('.')
                .next()
                .is_some_and(|int| int.bytes().any(|b| (b'1'..=b'9').contains(&b)));
        if plain && (text != "1" || plain_at_least_one) {
            return;
        }
        if valid(t) {
            placeholder(i, text, replace);
        }
    };
    // A Java `Time` token (`5`, `5t`, `5s`, `5d`) in a spelling
    // Brigadier's float reader cannot read (`+5s`, `1e1`):
    // placeholdered only when the tick count it names is inside
    // the tree node's `min..=i32::MAX` range, mirroring the
    // `ArgType::Time` conversion (unit multiplier, rounded).
    let time = |i: usize, min: i32, text: &'static str, replace: &mut ReplaceList| {
        let Some(t) = tok(i) else { return };
        let (number, unit) = match t.strip_suffix(['t', 's', 'd']) {
            Some(number) => (
                number,
                match t.as_bytes().last() {
                    Some(b's') => 20.0,
                    Some(b'd') => 24000.0,
                    _ => 1.0,
                },
            ),
            None => (t, 1.0),
        };
        // A plain number (with its unit) is exactly what the
        // Time node reads and was never placeholdered, in or
        // out of the tick range, so it skips the converter
        // parse like a plain scalar; only Bedrock spellings
        // (`+5s`, `1e1`) need the placeholder check below.
        if plain_number(number) {
            return;
        }
        if let Some(v) = bedrock_float(number, f32::MIN, f32::MAX) {
            let ticks = f64::from(v) * unit;
            if ticks.round() >= f64::from(min) && ticks.round() <= f64::from(i32::MAX) {
                placeholder(i, text, replace);
            }
        }
    };
    // One coordinate token the handler resolves through
    // `bedrock_coord` (float block coordinates included: the
    // block-position handlers floor them). `local` is the
    // placeholder for a `^` token: `^` itself in three-axis
    // positions, so a mixed `^`/`~` line still rejects in the
    // tree exactly as the handler refuses it, and `~` in two-axis
    // positions, whose handlers read `^` as plain relative.
    // In a block/column position (`block`) an absolute token is
    // placeholdered only when its floored value is inside the
    // tree node's i32 range: a float/exponent spelling past it
    // (`3000000000.5`, `1e20`) used to placeholder through while
    // the same magnitude written as a plain int was rejected by
    // the node, and the handler then saturated the position to
    // i32::MAX and filled/placed there. Relative/local tokens
    // need no bound: their plain spellings already parse as
    // doubles in the tree, so the placeholder widens nothing.
    // `validated` is set only for the three tokens `is_pos`
    // just ran `coord_valid` on (the playsound/particle
    // position): re-running the owner's parse there, on top
    // of the position check, could not change the outcome,
    // it only re-parsed every non-plain coordinate token
    // (`~+1`, `^+1`, `1e2`) a second time per dispatch. The
    // plain check, the block bound and the placeholder
    // choice below are unchanged either way.
    let coord = |i: usize,
                 local: &'static str,
                 block: bool,
                 validated: bool,
                 replace: &mut ReplaceList| {
        let Some(t) = tok(i) else { return };
        // A plain spelling the node reads natively needs no
        // placeholder: relative/local parts are doubles in
        // every position (block included), an absolute part
        // is a double except in a block/column position,
        // where only a plain int stays (a float absolute
        // still placeholders to the floored shape). A `^`
        // token in a two-axis position still placeholders
        // to `~`, as the node has no local form there.
        // The plain check runs before `coord_valid`, as in
        // `scalar`: a plain token was never placeholdered
        // whether the coordinate owner accepted it or not,
        // so validating it here (and, for a plain block int,
        // re-parsing it through `bedrock_coord_f64` for a
        // bound the node's own i32 read already enforces)
        // could not change the gate line — it only re-parsed
        // every plain coordinate on every dispatch, on top
        // of the position check that already validated the
        // playsound/particle tokens. Only a spelling that
        // would actually placeholder pays for the owner.
        let plain = match t.as_bytes().first() {
            Some(b'^') => {
                local == "^" && (t == "^" || plain_number(&t[1..]))
            }
            Some(b'~') => t == "~" || plain_number(&t[1..]),
            _ => plain_number(t) && !(block && t.contains('.')),
        };
        if plain {
            return;
        }
        if !validated && !coord_valid(t) {
            return;
        }
        let absolute = !matches!(t.as_bytes().first(), Some(b'^' | b'~'));
        if block
            && absolute
            && !bedrock_coord_f64(t, Some(0.0)).is_some_and(|v| {
                (f64::from(i32::MIN)..=f64::from(i32::MAX))
                    .contains(&v.floor())
            })
        {
            return;
        }
        let text = match t.as_bytes().first() {
            Some(b'^') => local,
            Some(b'~') => "~",
            _ => "0",
        };
        placeholder(i, text, replace);
    };
    let coords = |first: usize, count: usize, local: &'static str, replace: &mut ReplaceList| {
        for i in first..first + count {
            coord(i, local, false, false, replace);
        }
    };
    // The position `is_pos` just validated token by token:
    // placeholder it without re-running `coord_valid`.
    let coords_validated =
        |first: usize, local: &'static str, replace: &mut ReplaceList| {
            for i in first..first + 3 {
                coord(i, local, false, true, replace);
            }
        };
    let block_coords = |first: usize,
                        count: usize,
                        local: &'static str,
                        replace: &mut ReplaceList| {
        for i in first..first + count {
            coord(i, local, true, false, replace);
        }
    };
    // Whether three tokens form a position the handler's
    // `pos_args_anchor` accepts: all-`^` local or no-`^` world.
    // `first_validated` is set when the caller already ran
    // `coord_valid` on the first token (the playsound
    // player-or-position check), so it is not parsed again
    // here; the other two tokens are always checked.
    let is_pos = |first: usize, first_validated: bool| {
        let tokens = [tok(first), tok(first + 1), tok(first + 2)];
        tokens.iter().all(Option::is_some)
            && (first_validated || tokens[0].is_some_and(coord_valid))
            && tokens[1..].iter().all(|t| t.is_some_and(coord_valid))
            && matches!(
                tokens
                    .iter()
                    .filter(|t| t.is_some_and(|t| t.starts_with('^')))
                    .count(),
                0 | 3
            )
    };
    // A plain target name the handler resolves (exact/prefix match,
    // however long) but the Java entity argument rejects.
    // Selector tokens are already `@s` from `gate_line`, and an
    // unknown `@word` is never placeholdered, so the tree still
    // rejects it.
    let target_name = |i: usize, replace: &mut ReplaceList| {
        let Some(name) = tok(i) else { return };
        if name.starts_with('@') {
            return;
        }
        // One pass over the name, stopping as soon as the
        // placeholder is decided: counting UTF-16 units and
        // then re-scanning for the unquoted charset walked
        // every target name twice per dispatch, and a long
        // name was counted to its end even though the cap
        // was passed near its start.
        let needs = if name.starts_with(['"', '\'']) {
            // Quoted: the cap is on the content; the token length
            // (quotes and escapes included) is its upper bound.
            let mut units = 0usize;
            for c in name.chars() {
                units += c.len_utf16();
                if units > 18 {
                    break;
                }
            }
            units > 18
        } else {
            // Brigadier's unquoted charset is Java
            // `Character.isLetterOrDigit` (BMP only) plus
            // `_-.+`, owned by `Reader::is_allowed_in_unquoted`.
            // Rust `is_alphanumeric` is not that set: it also
            // takes No/Nl numbers (`²`, `Ⅷ`) and
            // Other_Alphabetic marks, which the tree's entity
            // argument stops at, so a plain name holding one
            // (`Alice²`) was gate-rejected instead of
            // placeholdered for the handler that resolves it.
            let mut units = 0usize;
            let mut needs = false;
            for c in name.chars() {
                units += c.len_utf16();
                if units > 16 {
                    needs = true;
                    break;
                }
                // ASCII letters/digits and `_-.+` are in the
                // unquoted charset by definition, so the
                // common Bedrock name never pays the Java
                // character table behind
                // `is_allowed_in_unquoted`; anything else
                // still asks that owner, so the charset
                // decided here is byte-for-byte its charset.
                let allowed = c.is_ascii_alphanumeric()
                    || matches!(c, '_' | '-' | '.' | '+')
                    || super::Reader::is_allowed_in_unquoted(c);
                if !allowed {
                    needs = true;
                    break;
                }
            }
            needs
        };
        if needs {
            placeholder(i, "@s", replace);
        }
    };
    match tok(0) {
        Some("recipe") if matches!(tok(1), Some("give" | "take")) => {
            target_name(2, &mut replace);
        }
        Some("damage") => {
            target_name(1, &mut replace);
            // The Bedrock amount is an int; a float amount stays
            // unplaceholdered and the handler refuses it.
            scalar(
                2,
                &|t| bedrock_int(t, 0, i32::MAX).is_some(),
                "0",
                &mut replace,
            );
            if tok(4) == Some("entity") {
                target_name(5, &mut replace);
            }
        }
        Some("rotate") => {
            target_name(1, &mut replace);
            if tok(2) == Some("facing") {
                if tok(3) == Some("entity") {
                    target_name(4, &mut replace);
                } else {
                    coords(3, 3, "^", &mut replace);
                }
            } else {
                for i in [2, 3] {
                    scalar(
                        i,
                        &|t| bedrock_angle(t, 0.0).is_some(),
                        "0",
                        &mut replace,
                    );
                }
            }
        }
        Some("swing") => {
            target_name(1, &mut replace);
            // Java duration tail (handler refuses it honestly).
            if matches!(tok(2), Some("mainhand" | "offhand"))
                && matches!(tok(3), Some("none" | "whack" | "stab"))
            {
                time(4, 1, "1", &mut replace);
            }
        }
        Some("playsound") => {
            // Mirror the handler's reading: an optional source, an
            // optional player (a token that is not a coordinate),
            // an optional position, then the volume/pitch/
            // minimumVolume tail.
            let mut i = 2;
            if tok(i).is_some_and(handler_sound_source) {
                i += 1;
            }
            // The player-or-position check validates the
            // first position token; hand that result to
            // `is_pos`/`coords_validated` instead of parsing
            // the same token two more times. A player token
            // shifts the position start, so that shape still
            // validates its three tokens from scratch.
            let first_is_coord = tok(i).is_some_and(coord_valid);
            if tok(i).is_some() && !first_is_coord {
                target_name(i, &mut replace);
                i += 1;
                if is_pos(i, false) {
                    coords_validated(i, "^", &mut replace);
                    i += 3;
                }
            } else if first_is_coord && is_pos(i, true) {
                coords_validated(i, "^", &mut replace);
                i += 3;
            }
            for j in i..i + 3 {
                scalar(
                    j,
                    &|t| bedrock_float(t, 0.0, f32::MAX).is_some(),
                    "0",
                    &mut replace,
                );
            }
        }
        Some("stopsound") => target_name(1, &mut replace),
        Some("particle") => {
            if is_pos(2, false) {
                coords_validated(2, "^", &mut replace);
                if matches!(tok(5), Some("force" | "normal")) {
                    // Java mode tail off `<pos>` (handler refuses
                    // it honestly); viewers may be a long name.
                    target_name(6, &mut replace);
                } else if tok(6).is_some() {
                    // Java `<delta> <speed> <count>` tail (handler
                    // refuses it honestly), not the Bedrock count:
                    // a second token after the position can only
                    // start the delta in this tree.
                    coords(5, 3, "^", &mut replace);
                    scalar(
                        8,
                        &|t| bedrock_float(t, 0.0, f32::MAX).is_some(),
                        "0",
                        &mut replace,
                    );
                    scalar(
                        9,
                        &|t| bedrock_int(t, 0, i32::MAX).is_some(),
                        "0",
                        &mut replace,
                    );
                    if matches!(tok(10), Some("force" | "normal")) {
                        target_name(11, &mut replace);
                    }
                } else {
                    scalar(
                        5,
                        &|t| bedrock_int(t, 1, i32::MAX).is_some(),
                        "1",
                        &mut replace,
                    );
                }
            } else {
                scalar(
                    2,
                    &|t| bedrock_int(t, 1, i32::MAX).is_some(),
                    "1",
                    &mut replace,
                );
            }
        }
        Some("attribute") => {
            target_name(1, &mut replace);
            let value = |i: usize, replace: &mut ReplaceList| {
                scalar(
                    i,
                    &|t| bedrock_float(t, f32::MIN, f32::MAX).is_some(),
                    "0",
                    replace,
                );
            };
            match (tok(3), tok(4)) {
                (Some("get"), _) => value(4, &mut replace),
                (Some("base"), Some("get" | "set")) => value(5, &mut replace),
                (Some("modifier"), Some("add")) => value(6, &mut replace),
                (Some("modifier"), Some("value")) if tok(5) == Some("get") => {
                    value(7, &mut replace);
                }
                _ => {}
            }
        }
        Some("ride") => {
            target_name(1, &mut replace);
            if tok(2) == Some("mount") {
                target_name(3, &mut replace);
            }
        }
        Some("spreadplayers") => {
            coords(1, 2, "~", &mut replace);
            // Both distances are Java float arguments, so the
            // placeholder validity is the float range, not the
            // handler's f64 converter: an exponent spelling past
            // f32 (`1e100`) used to placeholder through while the
            // same magnitude written plainly was rejected by the
            // float node, and the handler then spread targets
            // over an f64 range whose teleport could overflow.
            scalar(
                3,
                &|t| bedrock_float(t, 0.0, f32::MAX).is_some(),
                "0",
                &mut replace,
            );
            // Java's maxRange minimum is 1; the Bedrock handler
            // takes any non-negative float, so the placeholder
            // sits inside the tree node's range.
            scalar(
                4,
                &|t| bedrock_float(t, 0.0, f32::MAX).is_some(),
                "1",
                &mut replace,
            );
            if matches!(tok(5), Some("true" | "false")) {
                target_name(6, &mut replace);
            } else if tok(5) == Some("under") {
                // Java `under <maxHeight>` branch (handler
                // refuses it honestly): the height and the
                // shifted respectTeams/targets tail.
                scalar(
                    6,
                    &|t| bedrock_int(t, i32::MIN, i32::MAX).is_some(),
                    "0",
                    &mut replace,
                );
                if matches!(tok(7), Some("true" | "false")) {
                    target_name(8, &mut replace);
                }
            }
        }
        Some("place") => match tok(1) {
            Some("feature" | "structure") => {
                block_coords(3, 3, "^", &mut replace)
            }
            Some("template") => {
                block_coords(3, 3, "^", &mut replace);
                // Java template tail (handler refuses it
                // honestly): integrity/seed after rotation/mirror.
                scalar(
                    8,
                    &|t| bedrock_float(t, 0.0, 1.0).is_some(),
                    "0",
                    &mut replace,
                );
                scalar(
                    9,
                    &|t| bedrock_int(t, i32::MIN, i32::MAX).is_some(),
                    "0",
                    &mut replace,
                );
            }
            Some("jigsaw") => {
                // Java jigsaw depth/position (handler refuses it
                // honestly).
                scalar(
                    4,
                    &|t| bedrock_int(t, 1, 20).is_some(),
                    "1",
                    &mut replace,
                );
                block_coords(5, 3, "^", &mut replace);
            }
            _ => {}
        },
        Some("loot") => {
            // Target anchor, then the source anchor after it.
            // Only give/spawn + `loot` have a live effect; the
            // other Java shapes reach the handler's honest
            // refusal, so their anchored tokens harmonize too.
            let source = match tok(1) {
                Some("give") => {
                    target_name(2, &mut replace);
                    Some(3)
                }
                // `spawn` takes a Vec3, `insert` a BlockPos.
                Some("spawn") => {
                    coords(2, 3, "^", &mut replace);
                    Some(5)
                }
                Some("insert") => {
                    block_coords(2, 3, "^", &mut replace);
                    Some(5)
                }
                Some("replace") => match tok(2) {
                    Some("entity") => {
                        target_name(3, &mut replace);
                        // Slot at 4, optional count at 5.
                        if tok(5).is_some_and(|t| {
                            bedrock_int(t, 0, i32::MAX).is_some()
                        }) {
                            scalar(
                                5,
                                &|t| bedrock_int(t, 0, i32::MAX).is_some(),
                                "0",
                                &mut replace,
                            );
                            Some(6)
                        } else {
                            Some(5)
                        }
                    }
                    Some("block") => {
                        block_coords(3, 3, "^", &mut replace);
                        // Slot at 6, optional count at 7.
                        if tok(7).is_some_and(|t| {
                            bedrock_int(t, 0, i32::MAX).is_some()
                        }) {
                            scalar(
                                7,
                                &|t| bedrock_int(t, 0, i32::MAX).is_some(),
                                "0",
                                &mut replace,
                            );
                            Some(8)
                        } else {
                            Some(7)
                        }
                    }
                    _ => None,
                },
                _ => None,
            };
            if let Some(s) = source {
                match tok(s) {
                    // fish <table> <pos>, mine <pos>: the pos is
                    // the only anchored numeric tail.
                    Some("fish") => block_coords(s + 2, 3, "^", &mut replace),
                    Some("mine") => block_coords(s + 1, 3, "^", &mut replace),
                    Some("kill") => target_name(s + 1, &mut replace),
                    _ => {}
                }
            }
        }
        Some("forceload") if matches!(tok(1), Some("add" | "remove" | "query")) => {
            block_coords(2, 2, "~", &mut replace);
            block_coords(4, 2, "~", &mut replace);
        }
        Some("fillbiome") => {
            block_coords(1, 3, "^", &mut replace);
            block_coords(4, 3, "^", &mut replace);
        }
        Some("worldborder") => match tok(1) {
            Some("add" | "set") => {
                // The placeholder is `0`, inside the distance
                // node's negative-to-positive range: a `1`
                // placeholder made `scalar` treat every plain
                // distance below 1 (`set 0`, `add -100`,
                // `set 0.5`) as needing a replacement, building
                // an owned copy of a line the node reads as-is.
                scalar(
                    2,
                    &|t| bedrock_double(t, -5.999_996_8e7, 5.999_996_8e7).is_some(),
                    "0",
                    &mut replace,
                );
                // Java `time` tail (handler refuses it honestly).
                time(3, 0, "0", &mut replace);
            }
            Some("center") => coords(2, 2, "~", &mut replace),
            // A Java float argument like spreadplayers above:
            // exponent spellings past f32 stay unplaceholdered
            // and fail the gate, as the plain spelling does.
            Some("damage") if matches!(tok(2), Some("amount" | "buffer")) => scalar(
                3,
                &|t| bedrock_float(t, 0.0, f32::MAX).is_some(),
                "0",
                &mut replace,
            ),
            Some("warning") if tok(2) == Some("distance") => scalar(
                3,
                &|t| bedrock_int(t, 0, i32::MAX).is_some(),
                "0",
                &mut replace,
            ),
            // `warning time` is a Java Time node: `+5s` reaches
            // the handler, which refuses the suffixed form
            // honestly instead of the gate usage-rejecting it.
            Some("warning") if tok(2) == Some("time") => {
                time(3, 0, "0", &mut replace)
            }
            _ => {}
        },
        _ => {}
    }
    if replace.is_empty() {
        // No placeholder needed (a plain line such as
        // `/damage alice 2 fall`): borrow the gate line instead
        // of cloning it per dispatch.
        return std::borrow::Cow::Borrowed(line);
    }
    replace.sort_unstable();
    let mut out = String::with_capacity(line.len());
    let mut at = 0;
    for &(s, e, text) in &replace.items[..replace.len] {
        out.push_str(&line[at..s]);
        out.push_str(text);
        at = e;
    }
    out.push_str(&line[at..]);
    std::borrow::Cow::Owned(out)
}

/// Byte index of the first whitespace the gate and the production
/// tokenizer disagree on splitting. The gate (as in [`gate_line`]
/// and [`token_spans`]) opens a quoted segment only where a string
/// can start and counts `[]`/`{}` depth outside it; the production
/// tokenizer (`tokenize_command`) toggles double quotes anywhere,
/// treats single quotes as ordinary characters, and counts depth
/// outside double quotes only. Either direction shifts the
/// handler's token indices under the shape the gate accepted:
/// `'Alice Bob'` is one string argument to the tree but two
/// tokens to the handler (the amount/action slot then reads the
/// second half of the name), while a mid-word double quote
/// (`damage Al"ice 2`, whose target the placeholder would widen
/// to `@s`) or a bracket opened inside a single-quoted segment
/// (`@e[name='a[b c'] dismount`, whose depth never falls back
/// for the tokenizer, so `dismount` merges into the selector
/// token) merges the following tokens for the handler while the
/// gate sees them separate. Whitespace both keep (inside a
/// synchronized quoted segment or bracket depth, e.g.
/// `{x:'a b'}`, `@e[name="a b"]`) and whitespace both split on
/// are not mismatches.
fn tokenizer_mismatch(line: &str) -> Option<usize> {
    // With no quote character anywhere, neither tokenizer ever
    // enters a quoted segment and both count `[]`/`{}` depth
    // (saturating) identically, so every whitespace splits or
    // holds for both: a byte scan settles the common quoteless
    // dispatch instead of the per-char state machine below.
    // Before the first quote the same argument holds token by
    // token — neither state machine is inside a segment, both
    // depths move identically, and no whitespace there can
    // mismatch — so the state machine starts at that quote
    // instead of re-walking the whole prefix as chars (a long
    // inline SNBT table before its first quoted string paid
    // that second walk on every such dispatch). Only the
    // shared bracket depth and the preceding char carry over;
    // both come off the prefix bytes, where a bracket byte
    // can never be part of a multi-byte char.
    let Some(first) = line.bytes().position(|b| matches!(b, b'"' | b'\'')) else {
        return None;
    };
    let mut depth = 0i32;
    for &b in &line.as_bytes()[..first] {
        match b {
            b'[' | b'{' => depth += 1,
            b']' | b'}' => depth = (depth - 1).max(0),
            _ => {}
        }
    }
    let mut gate_quote: Option<char> = None;
    let mut gate_escaped = false;
    let mut gate_depth = depth;
    let mut prod_double = false;
    let mut prod_escaped = false;
    let mut prod_depth = depth;
    let mut prev: Option<char> = line[..first].chars().next_back();
    for (offset, ch) in line[first..].char_indices() {
        let i = first + offset;
        if ch.is_whitespace() {
            let gate_splits = gate_quote.is_none() && gate_depth == 0;
            let prod_splits = !prod_double && prod_depth == 0;
            if gate_splits != prod_splits {
                return Some(i);
            }
        }
        // Production tokenizer state: a backslash escapes only
        // inside double quotes, every other `"` toggles them,
        // brackets count outside them.
        if prod_escaped {
            prod_escaped = false;
        } else if ch == '\\' && prod_double {
            prod_escaped = true;
        } else if ch == '"' {
            prod_double = !prod_double;
        } else if !prod_double {
            match ch {
                '[' | '{' => prod_depth += 1,
                ']' | '}' => prod_depth = (prod_depth - 1).max(0),
                _ => {}
            }
        }
        // Gate state: a quote opens only where a string can start
        // (an apostrophe inside a word stays a word character),
        // a backslash escapes inside the segment, and brackets
        // count outside it, saturating at zero.
        if let Some(q) = gate_quote {
            if gate_escaped {
                gate_escaped = false;
            } else if ch == '\\' {
                gate_escaped = true;
            } else if ch == q {
                gate_quote = None;
            }
        } else if (ch == '"' || ch == '\'')
            && prev.is_none_or(|p| {
                p.is_whitespace() || matches!(p, ':' | '{' | '[' | ',' | '=' | '.')
            })
        {
            gate_quote = Some(ch);
        } else {
            match ch {
                '[' | '{' => gate_depth += 1,
                ']' | '}' => gate_depth = (gate_depth - 1).max(0),
                _ => {}
            }
        }
        prev = Some(ch);
    }
    None
}

/// Whether the text before a [`tokenizer_mismatch`] already
/// reached an inline SNBT tail the handler rejoins from its
/// tokens (the `/loot ... loot <table>` tail, joined after the
/// source keyword, and the `/place feature <feature>` tail,
/// joined from the feature token), where a split inside the
/// tail reconstructs instead of shifting the handler's token
/// indices. A split before the tail never satisfies this: its
/// prefix is too short to hold the source/feature literal at
/// its anchored position with an inline (`{`-starting) tail
/// already started.
fn joined_snbt_tail(prefix: &str) -> bool {
    // Tokenize as the gate does, not `split_whitespace`: a quoted
    // target name (`"Alice Bob"`) or selector options with spaces
    // (`@e[family=mob, name=Alice]`, `@a[name="a b"]`) are one
    // token to both tokenizers, and splitting inside them shifted
    // the anchored `loot` source index, so a valid line whose
    // inline tail the handler rejoins was rejected at the gate.
    // Compare token slices case-insensitively in place: the
    // prefix can hold most of a long inline SNBT table, and
    // lower-casing every token into a fresh `String` copied all
    // of it just to check a few anchored literals. The deepest
    // position read is the replace-block inline table (token 9).
    let (spans, filled) = token_spans(prefix, 10);
    let spans = &spans[..filled];
    let tok = |i: usize| spans.get(i).map(|&(s, e)| &prefix[s..e]);
    let is = |i: usize, word: &str| {
        tok(i).is_some_and(|t| t.eq_ignore_ascii_case(word))
    };
    let bare = tok(0).map(|name| match name.split_once(':') {
        Some((ns, bare))
            if ["bukkit", "minecraft", "paper", "spigot"]
                .iter()
                .any(|known| ns.eq_ignore_ascii_case(known)) =>
        {
            bare
        }
        _ => name,
    });
    let inline_at = |i: usize| tok(i).is_some_and(|t| t.starts_with('{'));
    if bare.is_some_and(|b| b.eq_ignore_ascii_case("place")) {
        is(1, "feature") && inline_at(2)
    } else if bare.is_some_and(|b| b.eq_ignore_ascii_case("loot")) {
        // The anchored `loot` source position for each
        // target shape (replace's optional count shifts it).
        let sources: &[usize] = if is(1, "give") {
            &[3]
        } else if is(1, "spawn") || is(1, "insert") {
            &[5]
        } else if is(1, "replace") && is(2, "entity") {
            &[5, 6]
        } else if is(1, "replace") && is(2, "block") {
            &[7, 8]
        } else {
            &[]
        };
        sources
            .iter()
            .any(|&s| is(s, "loot") && inline_at(s + 1))
    } else {
        false
    }
}

/// Strip a namespace prefix on the command name only
/// (`minecraft:recipe ...`); a `:` later in the line (recipe
/// ids, loot tables) is untouched. Only the namespaces the
/// production dispatcher accepts are stripped — any other
/// `ns:name` is an unknown command there, so the gate must not
/// widen it (`None`). The bare name and the rest of the line
/// are already contiguous after the `:`, so the stripped line
/// is a slice of the gate line: rebuilding it with `format!`
/// allocated and copied the whole remainder (a long inline
/// SNBT tail included) on every namespaced dispatch. An owned
/// gate line drains the prefix in place, reusing its
/// allocation instead of building a second one.
fn strip_command_namespace<'a>(
    line: std::borrow::Cow<'a, str>,
) -> Option<std::borrow::Cow<'a, str>> {
    let name_end = line.find(' ').unwrap_or(line.len());
    let at = match line[..name_end].split_once(':') {
        Some((ns, bare))
            if matches!(ns, "bukkit" | "minecraft" | "paper" | "spigot")
                && !bare.is_empty()
                && !bare.contains(':') =>
        {
            ns.len() + 1
        }
        Some(_) => return None,
        None => return Some(line),
    };
    Some(match line {
        std::borrow::Cow::Borrowed(s) => std::borrow::Cow::Borrowed(&s[at..]),
        std::borrow::Cow::Owned(mut s) => {
            s.drain(..at);
            std::borrow::Cow::Owned(s)
        }
    })
}

/// Parse a production command line (with or without a leading `/`, and
/// with an optional `minecraft:`-style namespace on the command name)
/// against this tree alone and return its executable command id
/// (`recipe.give`, `spreadplayers`, `forceload.add`, `loot.loot`,
/// `place.structure`, ...), or `None` when the line is not a
/// syntactically valid invocation of one of this tree's commands.
/// This is the production gate `src/commands.rs` dispatches
/// `/recipe`, `/spreadplayers`, `/forceload`, `/loot`, `/place`,
/// `/ride`, `/stopsound`, `/damage`, `/playsound`, `/particle`,
/// `/worldborder`, `/attribute`, `/fillbiome`, `/rotate` and
/// `/swing` through;
/// permission is
/// already enforced by the Bedrock dispatcher,
/// so the parse runs at owner level.
pub fn command_id(line: &str) -> Option<&'static str> {
    let raw = line.trim().trim_start_matches('/');
    // A line already in gate form holds no quote character at
    // all (`gate_identity` rejects both), so the tokenizers
    // cannot disagree on it and `gate_line` would only borrow
    // it: the one identity scan settles both checks. Running
    // `tokenizer_mismatch` first, as before, scanned the whole
    // plain line for a quote and then `gate_line` scanned it
    // again for identity on every such dispatch. A non-plain
    // line still pays exactly the scans it paid before (the
    // identity check now stops at its first non-plain byte,
    // then the mismatch check, then the rewriting scan), and
    // a quoted mismatch or malformed shape still fails here.
    let line = if gate_identity(raw) {
        std::borrow::Cow::Borrowed(raw)
    } else {
        if let Some(split) = tokenizer_mismatch(raw)
            && !joined_snbt_tail(&raw[..split])
        {
            return None;
        }
        gate_line_slow(raw)?
    };
    let line = strip_command_namespace(line)?;
    let line = harmonize_tokens(&line);
    // Built once, like the vanilla/scoreboard/extra trees: this
    // gate runs on every production dispatch of these fifteen
    // commands, so rebuilding the whole tree (including the
    // ten sound-source tails) per call was pure overhead.
    // The tree is immutable after registration and `parse` only
    // reads it.
    static TREE: std::sync::OnceLock<Dispatcher> = std::sync::OnceLock::new();
    let d = TREE.get_or_init(|| {
        let mut d = Dispatcher::new();
        register(&mut d, 0);
        d
    });
    let reg = super::args::Registries {
        permission: 4,
        ..super::args::Registries::default()
    };
    let parsed = d.parse(&line, &reg);
    let (ctx, id) = parsed.executable().ok()?;
    // Foreign namespaces on the name arguments whose Bedrock
    // handlers strip everything before the last `:` (`attribute`,
    // `place feature|structure`): `foo:max_health` /
    // `foo:village` used to apply/place the vanilla namesake
    // instead of being rejected, as a datapack element the
    // handler cannot take. Bare and `minecraft:` ids (and an
    // inline SNBT feature, which the handler codec-decodes)
    // stay. Recipe/loot/fillbiome/particle names need no check
    // here: their handlers already refuse foreign namespaces.
    let foreign = |name: &str| {
        matches!(ctx.get(name), Some(Arg::Resource(v))
            if v.contains(':')
                && !v.starts_with("minecraft:")
                && !v.starts_with('{'))
    };
    // Each checked argument exists on exactly one command of
    // this tree (`attribute` on `attribute.*`, `feature` /
    // `structure` on their `place` ids, `name` on `particle`),
    // and `Context::get` is a linear scan of the parsed
    // arguments: guarding on the id keeps up to four such
    // scans off every other successful dispatch (`damage`,
    // `recipe`, `ride`, ...), where every lookup was
    // guaranteed to miss.
    let foreign = match id {
        "place.feature" => foreign("feature"),
        "place.structure" => foreign("structure"),
        _ if id.starts_with("attribute.") => foreign("attribute"),
        _ => false,
    };
    if foreign {
        return None;
    }
    // A Java particle with SNBT options (`dust{color:[...]}`):
    // the handler reads the whole token as the Bedrock particle
    // name and would claim a spawn under that bogus name, so
    // the gate refuses the form it cannot take.
    if id == "particle"
        && matches!(ctx.get("name"), Some(Arg::Str(v)) if v.contains('{'))
    {
        return None;
    }
    Some(id)
}

pub(crate) fn register(d: &mut Dispatcher, root: usize) {
    recipe(d, root);
    damage(d, root);
    rotate_swing(d, root);
    sounds(d, root);
    particle(d, root);
    attribute(d, root);

    // ride <target> (mount <vehicle> | dismount)
    // Bedrock harmonization: both selectors are multi-entity
    // (`/ride @e[type=zombie] mount @e[type=horse]` mounts every
    // rider on the first vehicle); Java's single-entity arguments
    // would reject those Bedrock lines at the production gate.
    let ride = d.literal(root, "ride");
    d.requires(ride, GAMEMASTERS);
    let target = d.argument(ride, "target", ENTITIES);
    let mount = d.literal(target, "mount");
    let vehicle = d.argument(mount, "vehicle", ENTITIES);
    d.executes(vehicle, "ride.mount");
    let dismount = d.literal(target, "dismount");
    d.executes(dismount, "ride.dismount");

    // spreadplayers <center> <spreadDistance> <maxRange> [under <maxHeight>] <respectTeams> <targets>
    let spread = d.literal(root, "spreadplayers");
    d.requires(spread, GAMEMASTERS);
    let center = d.argument(spread, "center", ArgType::Vec2);
    let dist = d.argument(center, "spreadDistance", float(0.0));
    let range = d.argument(dist, "maxRange", float(1.0));
    spread_tail(d, range);
    let under = d.literal(range, "under");
    let height = d.argument(under, "maxHeight", integer(i32::MIN));
    spread_tail(d, height);

    // place template <template> [<pos> [<rotation> [<mirror> [<integrity> [<seed> [strict]]]]]]
    let place = d.literal(root, "place");
    d.requires(place, GAMEMASTERS);
    let feature = d.literal(place, "feature");
    let f = d.argument(
        feature,
        "feature",
        ArgType::ResourceOrId("minecraft:worldgen/feature"),
    );
    d.executes(f, "place.feature");
    let pos = d.argument(f, "pos", ArgType::BlockPos);
    d.executes(pos, "place.feature");
    let jigsaw = d.literal(place, "jigsaw");
    let pool = d.argument(
        jigsaw,
        "pool",
        ArgType::ResKey("minecraft:worldgen/template_pool"),
    );
    let target = d.argument(pool, "target", ArgType::Id("none"));
    let depth = d.argument(target, "max_depth", ArgType::Integer { min: 1, max: 20 });
    d.executes(depth, "place.jigsaw");
    let position = d.argument(depth, "position", ArgType::BlockPos);
    d.executes(position, "place.jigsaw");
    let structure = d.literal(place, "structure");
    let st = d.argument(
        structure,
        "structure",
        ArgType::ResKey("minecraft:worldgen/structure"),
    );
    d.executes(st, "place.structure");
    let pos = d.argument(st, "pos", ArgType::BlockPos);
    d.executes(pos, "place.structure");
    let template = d.literal(place, "template");
    let id = d.argument(template, "template", ArgType::Id("templates"));
    d.executes(id, "place");
    let pos = d.argument(id, "pos", ArgType::BlockPos);
    d.executes(pos, "place");
    let rotation = d.argument(
        pos,
        "rotation",
        ArgType::StrEnum(
            &["none", "clockwise_90", "180", "counterclockwise_90"],
            "argument.enum.invalid",
        ),
    );
    d.executes(rotation, "place");
    let mirror = d.argument(
        rotation,
        "mirror",
        ArgType::StrEnum(
            &["none", "left_right", "front_back"],
            "argument.enum.invalid",
        ),
    );
    d.executes(mirror, "place");
    let integrity = d.argument(mirror, "integrity", ArgType::Float { min: 0.0, max: 1.0 });
    d.executes(integrity, "place");
    let seed = d.argument(integrity, "seed", integer(i32::MIN));
    d.executes(seed, "place");
    let strict = d.literal(seed, "strict");
    d.executes(strict, "place");

    forceload(d, root);
    fillbiome(d, root);
    worldborder(d, root);
    loot(d, root);
}

fn recipe(d: &mut Dispatcher, root: usize) {
    let recipe = d.literal(root, "recipe");
    d.requires(recipe, GAMEMASTERS);
    for (word, id) in [("give", "recipe.give"), ("take", "recipe.take")] {
        let w = d.literal(recipe, word);
        let t = d.argument(w, "targets", PLAYERS);
        let r = d.argument(t, "recipe", ArgType::ResKey("minecraft:recipe"));
        d.executes(r, id);
        let all = d.literal(t, "*");
        d.executes(all, id);
    }
}

/// Bedrock `DamageCause` enum values (Microsoft Learn "damage
/// Command"), the syntax owner for the Bedrock `/damage` branch
/// below; `src/commands.rs` keeps the same list only as
/// AvailableCommands enum data, not as validation.
const DAMAGE_CAUSES: &[&str] = &[
    "anvil",
    "block_explosion",
    "campfire",
    "charging",
    "contact",
    "drowning",
    "entity_attack",
    "entity_explosion",
    "fall",
    "falling_block",
    "fire",
    "fire_tick",
    "fireworks",
    "fly_into_wall",
    "freezing",
    "lava",
    "lightning",
    "mace_smash",
    "magic",
    "magma",
    "none",
    "override",
    "piston",
    "projectile",
    "ram_attack",
    "self_destruct",
    "sonic_boom",
    "soul_campfire",
    "stalactite",
    "stalagmite",
    "starve",
    "suffocation",
    "temperature",
    "thorns",
    "void",
    "wither",
];

fn damage(d: &mut Dispatcher, root: usize) {
    let damage = d.literal(root, "damage");
    d.requires(damage, GAMEMASTERS);
    // Bedrock harmonization: the target selector is multi-entity
    // (`/damage @e[type=zombie] 2` damages every match); Java's
    // single-entity argument would reject it at the gate. The
    // amount stays Java float here; Bedrock's int amount is a
    // handler semantic (a float line parses, then errors there).
    let target = d.argument(damage, "target", ENTITIES);
    let amount = d.argument(target, "amount", float(0.0));
    d.executes(amount, "damage");
    // Bedrock branch: `<cause:DamageCause> [entity <damager>]`
    // beside the Java damage-type branch below. The damager is
    // multi-entity syntactically; exactly-one is a handler
    // semantic, so `@e[type=zombie]` reaches it.
    let cause = d.argument(
        amount,
        "cause",
        ArgType::StrEnum(DAMAGE_CAUSES, "argument.enum.invalid"),
    );
    d.executes(cause, "damage");
    let entity = d.literal(cause, "entity");
    let damager = d.argument(entity, "damager", ENTITIES);
    d.executes(damager, "damage");
    // Bedrock harmonization: Java's `[<damageType>] [at <location> |
    // by <entity> [from <cause>]]` tail is deliberately absent.
    // This tree is the production syntax gate for `/damage`, and
    // the Bedrock handler reads token 3 as the DamageCause, so a
    // Java line (`/damage Alice 2 by Bob`, `… 2 minecraft:generic`)
    // used to apply damage with cause "by"/"minecraft:generic"
    // instead of being rejected at the gate.
}

fn rotate_swing(d: &mut Dispatcher, root: usize) {
    let rotate = d.literal(root, "rotate");
    d.requires(rotate, GAMEMASTERS);
    let target = d.argument(rotate, "target", ENTITY);
    let rot = d.argument(target, "rotation", ArgType::Rotation);
    d.executes(rot, "rotate");
    let facing = d.literal(target, "facing");
    let entity = d.literal(facing, "entity");
    let fe = d.argument(entity, "facingEntity", ENTITY);
    d.executes(fe, "rotate");
    let anchor = d.argument(fe, "facingAnchor", ArgType::Anchor);
    d.executes(anchor, "rotate");
    let loc = d.argument(facing, "facingLocation", ArgType::Vec3 { center: true });
    d.executes(loc, "rotate");

    let swing = d.literal(root, "swing");
    d.requires(swing, GAMEMASTERS);
    d.executes(swing, "swing");
    let targets = d.argument(swing, "targets", ENTITIES);
    d.executes(targets, "swing");
    for hand in ["mainhand", "offhand"] {
        let h = d.literal(targets, hand);
        d.executes(h, "swing");
        let animation = d.argument(
            h,
            "animation",
            ArgType::StrEnum(
                &["none", "whack", "stab"],
                "argument.swing_animation.invalid",
            ),
        );
        d.executes(animation, "swing");
        let duration = d.argument(animation, "duration", ArgType::Time { min: 1 });
        d.executes(duration, "swing");
    }
}

/// The shared `/playsound` tail after the sound, a source, or the
/// targets: an optional position and/or the
/// `[volume] [pitch] [minimumVolume]` chain, every step
/// executable. Pitch/minimumVolume carry no upper bound: the
/// Bedrock handler takes any non-negative value (Java caps them
/// at 2/1), so the gate must not reject handler-valid lines.
fn play_tail(d: &mut Dispatcher, parent: usize) {
    let pos = d.argument(parent, "pos", ArgType::Vec3 { center: true });
    d.executes(pos, "playsound");
    for node in [parent, pos] {
        let volume = d.argument(node, "volume", float(0.0));
        d.executes(volume, "playsound");
        let pitch = d.argument(volume, "pitch", float(0.0));
        d.executes(pitch, "playsound");
        let min = d.argument(pitch, "minVolume", float(0.0));
        d.executes(min, "playsound");
    }
}

fn sounds(d: &mut Dispatcher, root: usize) {
    let play = d.literal(root, "playsound");
    d.requires(play, GAMEMASTERS);
    let sound = d.argument(play, "sound", ArgType::Id("sounds"));
    d.executes(sound, "playsound");
    // Bedrock branch: `playsound <sound> [player] [position]
    // [volume] [pitch] [minimumVolume]` with no source argument,
    // beside the Java source branches below (the handler accepts
    // a typed source and discloses it as not applied). A token
    // that is also a source name parses either way; the handler
    // reads it as the source, as before.
    play_tail(d, sound);
    let play_targets = d.argument(sound, "targets", PLAYERS);
    d.executes(play_targets, "playsound");
    play_tail(d, play_targets);
    let stop = d.literal(root, "stopsound");
    d.requires(stop, GAMEMASTERS);
    // Vanilla `stopsound [<targets>] [<source>|*] [<sound>]`: every
    // argument is optional, so bare `/stopsound` executes (stops all
    // sounds for the executor), not only the `<targets>` form.
    d.executes(stop, "stopsound");
    let stop_targets = d.argument(stop, "targets", PLAYERS);
    d.executes(stop_targets, "stopsound");
    // Bedrock branch: `stopsound <player> [sound]` with no source
    // argument (e.g. `/stopsound Alice random.pop`), beside the
    // Java source/`*` branches below. A token that is also a
    // source name still parses (as the source branch) and the
    // handler refuses it semantically, as before.
    let bedrock_sound = d.argument(stop_targets, "sound", ArgType::Id("sounds"));
    d.executes(bedrock_sound, "stopsound");
    // Bedrock harmonization: Java's `stopsound <targets> * <sound>`
    // branch is deliberately absent; the Bedrock handler reads the
    // token after the player as the sound name, so it used to stop
    // a sound literally named "*" and claim success. The source
    // branches below stay (except `ui`, see
    // `handler_sound_source`): the handler refuses them honestly.
    for source in SOUND_SOURCES.into_iter().filter(|s| handler_sound_source(s)) {
        let s = d.literal(sound, source);
        d.executes(s, "playsound");
        play_tail(d, s);
        let targets = d.argument(s, "targets", PLAYERS);
        d.executes(targets, "playsound");
        play_tail(d, targets);

        let ls = d.literal(stop_targets, source);
        d.executes(ls, "stopsound");
        let lsound = d.argument(ls, "sound", ArgType::Id("sounds"));
        d.executes(lsound, "stopsound");
    }
}

/// The shared Java `/particle … (force|normal) [<viewers>]` tail:
/// vanilla `ParticleCommand` hangs it off both `<pos>` and
/// `<count>`, so one owner serves both shapes. The Bedrock
/// handler has no delta/speed/mode channel and refuses the tail
/// honestly; the gate owns only its shape.
fn particle_mode(d: &mut Dispatcher, parent: usize) {
    for mode in ["force", "normal"] {
        let m = d.literal(parent, mode);
        d.executes(m, "particle");
        let viewers = d.argument(m, "viewers", PLAYERS);
        d.executes(viewers, "particle");
    }
}

fn particle(d: &mut Dispatcher, root: usize) {
    let particle = d.literal(root, "particle");
    d.requires(particle, GAMEMASTERS);
    let name = d.argument(particle, "name", ArgType::Particle);
    d.executes(name, "particle");
    let pos = d.argument(name, "pos", ArgType::Vec3 { center: true });
    d.executes(pos, "particle");
    particle_mode(d, pos);
    let delta = d.argument(pos, "delta", ArgType::Vec3 { center: false });
    let speed = d.argument(delta, "speed", float(0.0));
    let count = d.argument(speed, "count", integer(0));
    d.executes(count, "particle");
    particle_mode(d, count);
    // Bedrock branch: `particle <particle> [position] [count]`
    // with Bedrock ids (`minecraft:heart_particle`) that are not
    // Java `ParticleType` names, so the registry-checked `name`
    // argument above would reject valid Bedrock lines. The count
    // is the handler's legacy single-count form (positive; a
    // Molang variable tail after the position parses nowhere
    // here and is refused at the gate, as the handler refuses
    // it). Name validity stays semantic: the handler qualifies
    // bare names and rejects foreign namespaces.
    let bedrock = d.argument(particle, "bedrockName", ArgType::Id("none"));
    d.executes(bedrock, "particle");
    let bpos = d.argument(bedrock, "pos", ArgType::Vec3 { center: true });
    d.executes(bpos, "particle");
    for node in [bedrock, bpos] {
        let bcount = d.argument(node, "count", integer(1));
        d.executes(bcount, "particle");
    }
}

fn attribute(d: &mut Dispatcher, root: usize) {
    let attribute = d.literal(root, "attribute");
    d.requires(attribute, GAMEMASTERS);
    // Bedrock harmonization: the handler resolves the target as
    // a multi-player selector and the attribute name against its
    // own list (bare or `minecraft:`-prefixed), so the target is
    // multi-player here and the name a plain id — the
    // registry-checked Java `Res` argument would reject every
    // valid line, as no Java `Registries` data is supplied on
    // the Bedrock side. Bare `<target> <attribute>` and
    // `... base` execute: the handler defaults both to `get`.
    let target = d.argument(attribute, "target", PLAYERS);
    let attr = d.argument(target, "attribute", ArgType::Id("none"));
    d.executes(attr, "attribute.get");
    let get = d.literal(attr, "get");
    d.executes(get, "attribute.get");
    let scale = d.argument(get, "scale", double());
    d.executes(scale, "attribute.get");
    let base = d.literal(attr, "base");
    d.executes(base, "attribute.base.get");
    let set = d.literal(base, "set");
    let value = d.argument(set, "value", double());
    d.executes(value, "attribute.base.set");
    let bget = d.literal(base, "get");
    d.executes(bget, "attribute.base.get");
    let bscale = d.argument(bget, "scale", double());
    d.executes(bscale, "attribute.base.get");
    // No `base reset` branch: vanilla `AttributeCommand` has
    // only `base get|set`, and the Bedrock handler has no reset
    // semantics, so the executable `attribute.base.reset` id
    // this tree used to register claimed a shape with no
    // production effect behind it. The gate now rejects it as
    // the usage error it is, like the handler always did.
    let modifier = d.literal(attr, "modifier");
    let add = d.literal(modifier, "add");
    let id = d.argument(add, "id", ArgType::Id("attribute_modifiers"));
    let value = d.argument(id, "value", double());
    for op in ["add_value", "add_multiplied_base", "add_multiplied_total"] {
        let o = d.literal(value, op);
        d.executes(o, "attribute.modifier.add");
    }
    let remove = d.literal(modifier, "remove");
    let rid = d.argument(remove, "id", ArgType::Id("attribute_modifiers"));
    d.executes(rid, "attribute.modifier.remove");
    let value_l = d.literal(modifier, "value");
    let vget = d.literal(value_l, "get");
    let vid = d.argument(vget, "id", ArgType::Id("attribute_modifiers"));
    d.executes(vid, "attribute.modifier.get");
    let vscale = d.argument(vid, "scale", double());
    d.executes(vscale, "attribute.modifier.get");
}

fn forceload(d: &mut Dispatcher, root: usize) {
    let f = d.literal(root, "forceload");
    d.requires(f, GAMEMASTERS);
    for (word, id) in [("add", "forceload.add"), ("remove", "forceload.remove")] {
        let w = d.literal(f, word);
        let from = d.argument(w, "from", ArgType::ColumnPos);
        d.executes(from, id);
        let to = d.argument(from, "to", ArgType::ColumnPos);
        d.executes(to, id);
        if word == "remove" {
            let all = d.literal(w, "all");
            d.executes(all, "forceload.remove.all");
        }
    }
    let query = d.literal(f, "query");
    d.executes(query, "forceload.query");
    let pos = d.argument(query, "pos", ArgType::ColumnPos);
    d.executes(pos, "forceload.query");
}

fn fillbiome(d: &mut Dispatcher, root: usize) {
    let f = d.literal(root, "fillbiome");
    d.requires(f, GAMEMASTERS);
    let from = d.argument(f, "from", ArgType::BlockPos);
    let to = d.argument(from, "to", ArgType::BlockPos);
    // Bedrock harmonization: the biome is a plain id, not the
    // registry-checked Java `Res` argument (no Java `Registries`
    // data on the Bedrock side); the handler's shared resolver
    // owns name validity (Bedrock definition names and Java
    // aliases). The `replace` filter below stays
    // registry-checked, so the gate rejects that form, which
    // the handler cannot take.
    let biome = d.argument(to, "biome", ArgType::Id("none"));
    d.executes(biome, "fillbiome");
    let replace = d.literal(biome, "replace");
    let filter = d.argument(
        replace,
        "filter",
        ArgType::ResOrTag("minecraft:worldgen/biome"),
    );
    d.executes(filter, "fillbiome");
}

fn worldborder(d: &mut Dispatcher, root: usize) {
    let w = d.literal(root, "worldborder");
    d.requires(w, GAMEMASTERS);
    // Bedrock harmonization: bare `/worldborder` executes as
    // `get`, as the handler treats it. The Java `time` tail on
    // `set`/`add` below stays; the handler refuses it honestly
    // (no effect), it is never silently dropped.
    d.executes(w, "worldborder.get");
    let dist = || ArgType::Double {
        min: -5.999_996_8e7,
        max: 5.999_996_8e7,
    };
    for word in ["add", "set"] {
        let l = d.literal(w, word);
        let distance = d.argument(l, "distance", dist());
        let id = if word == "add" {
            "worldborder.add"
        } else {
            "worldborder.set"
        };
        d.executes(distance, id);
        let time = d.argument(distance, "time", ArgType::Time { min: 0 });
        d.executes(time, id);
    }
    let center = d.literal(w, "center");
    let pos = d.argument(center, "pos", ArgType::Vec2);
    d.executes(pos, "worldborder.center");
    let damage = d.literal(w, "damage");
    let amount = d.literal(damage, "amount");
    let per = d.argument(amount, "damagePerBlock", float(0.0));
    d.executes(per, "worldborder.damage.amount");
    let buffer = d.literal(damage, "buffer");
    let b = d.argument(buffer, "distance", float(0.0));
    d.executes(b, "worldborder.damage.buffer");
    let get = d.literal(w, "get");
    d.executes(get, "worldborder.get");
    let warning = d.literal(w, "warning");
    let wd = d.literal(warning, "distance");
    let v = d.argument(wd, "distance", integer(0));
    d.executes(v, "worldborder.warning.distance");
    let wt = d.literal(warning, "time");
    let v = d.argument(wt, "time", ArgType::Time { min: 0 });
    d.executes(v, "worldborder.warning.time");
}

/// `loot (replace|insert|give|spawn) ... (fish|loot|kill|mine)`.
fn loot(d: &mut Dispatcher, root: usize) {
    let loot = d.literal(root, "loot");
    d.requires(loot, GAMEMASTERS);
    // Targets.
    let mut targets = Vec::new();
    let replace = d.literal(loot, "replace");
    for provider in ["entity", "block"] {
        let p = d.literal(replace, provider);
        let a = if provider == "entity" {
            d.argument(p, "entities", ENTITIES)
        } else {
            d.argument(p, "targetPos", ArgType::BlockPos)
        };
        let slot = d.argument(a, "slot", ArgType::Slot);
        targets.push(slot);
        let count = d.argument(slot, "count", integer(0));
        targets.push(count);
    }
    let insert = d.literal(loot, "insert");
    targets.push(d.argument(insert, "targetPos", ArgType::BlockPos));
    let give = d.literal(loot, "give");
    targets.push(d.argument(give, "players", PLAYERS));
    let spawn = d.literal(loot, "spawn");
    targets.push(d.argument(spawn, "targetPos", ArgType::Vec3 { center: true }));
    // Sources.
    for t in targets {
        let fish = d.literal(t, "fish");
        let table = d.argument(
            fish,
            "loot_table",
            ArgType::ResourceOrId("minecraft:loot_table"),
        );
        let pos = d.argument(table, "pos", ArgType::BlockPos);
        d.executes(pos, "loot.fish");
        hand_or_tool(d, pos, "loot.fish");
        let l = d.literal(t, "loot");
        let lt = d.argument(
            l,
            "loot_table",
            ArgType::ResourceOrId("minecraft:loot_table"),
        );
        d.executes(lt, "loot.loot");
        let kill = d.literal(t, "kill");
        let target = d.argument(kill, "target", ENTITY);
        d.executes(target, "loot.kill");
        let mine = d.literal(t, "mine");
        let pos = d.argument(mine, "pos", ArgType::BlockPos);
        d.executes(pos, "loot.mine");
        hand_or_tool(d, pos, "loot.mine");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tree() -> Dispatcher {
        let mut d = Dispatcher::new();
        register(&mut d, 0);
        d
    }

    fn child(d: &Dispatcher, parent: usize, name: &str) -> usize {
        d.nodes[parent]
            .children
            .iter()
            .copied()
            .find(|&c| d.nodes[c].name() == name)
            .unwrap_or_else(|| panic!("no child {name:?} under {:?}", d.nodes[parent].name()))
    }

    #[test]
    fn registers_exactly_the_world_commands_as_gamemasters() {
        let d = tree();
        let mut names: Vec<&str> = d.nodes[0]
            .children
            .iter()
            .map(|&c| d.nodes[c].name())
            .collect();
        names.sort_unstable();
        assert_eq!(
            names,
            [
                "attribute",
                "damage",
                "fillbiome",
                "forceload",
                "loot",
                "particle",
                "place",
                "playsound",
                "recipe",
                "ride",
                "rotate",
                "spreadplayers",
                "stopsound",
                "swing",
                "worldborder",
            ]
        );
        for &c in &d.nodes[0].children {
            assert_eq!(d.nodes[c].permission, GAMEMASTERS, "{}", d.nodes[c].name());
        }
    }

    #[test]
    fn shared_tails_keep_both_shapes_executable() {
        let d = tree();
        // spreadplayers with and without `under <maxHeight>`.
        let spread = child(&d, 0, "spreadplayers");
        let center = child(&d, spread, "center");
        let dist = child(&d, center, "spreadDistance");
        let range = child(&d, dist, "maxRange");
        let respect = child(&d, range, "respectTeams");
        let targets = child(&d, respect, "targets");
        assert_eq!(d.nodes[targets].command, Some("spreadplayers"));
        let under = child(&d, range, "under");
        let height = child(&d, under, "maxHeight");
        let respect = child(&d, height, "respectTeams");
        let targets = child(&d, respect, "targets");
        assert_eq!(d.nodes[targets].command, Some("spreadplayers"));
        // loot fish/mine hand-or-tool tails under every target shape.
        let loot = child(&d, 0, "loot");
        let give = child(&d, loot, "give");
        let players = child(&d, give, "players");
        for (source, id) in [("fish", "loot.fish"), ("mine", "loot.mine")] {
            let src = child(&d, players, source);
            let pos_parent = if source == "fish" {
                child(&d, src, "loot_table")
            } else {
                src
            };
            let pos = child(&d, pos_parent, "pos");
            assert_eq!(d.nodes[pos].command, Some(id));
            for tail in ["mainhand", "offhand", "tool"] {
                let node = child(&d, pos, tail);
                assert_eq!(d.nodes[node].command, Some(id), "{source} {tail}");
            }
        }
    }

    #[test]
    fn stopsound_has_no_star_branch_unlike_a_bare_source() {
        let d = tree();
        let stop = child(&d, 0, "stopsound");
        // Bare `/stopsound` executes: targets/source/sound all optional.
        assert_eq!(d.nodes[stop].command, Some("stopsound"));
        let targets = child(&d, stop, "targets");
        assert_eq!(d.nodes[targets].command, Some("stopsound"));
        // No Java `*` branch: the Bedrock handler would read `*`
        // as the sound name (see `sounds`).
        assert!(
            d.nodes[targets]
                .children
                .iter()
                .all(|&c| d.nodes[c].name() != "*")
        );
        assert_eq!(command_id("/stopsound Alice *"), None);
        assert_eq!(command_id("/stopsound Alice * random.pop"), None);
        // A bare source literal does execute, with or without a sound.
        for source in SOUND_SOURCES
            .into_iter()
            .filter(|s| handler_sound_source(s))
        {
            let s = child(&d, targets, source);
            assert_eq!(d.nodes[s].command, Some("stopsound"), "{source}");
            let sound = child(&d, s, "sound");
            assert_eq!(d.nodes[sound].command, Some("stopsound"), "{source}");
        }
        // `ui` is a Java SoundSource the production handlers do
        // not list (see `handler_sound_source`): no `ui` source
        // branch is registered, so the Java source shapes they
        // would misread fail the gate, while the Bedrock
        // readings (a player/sound literally named `ui`, with
        // the volume tail after it) still gate.
        assert!(
            d.nodes[targets]
                .children
                .iter()
                .all(|&c| d.nodes[c].name() != "ui")
        );
        assert_eq!(command_id("/stopsound Alice ui"), Some("stopsound"));
        assert_eq!(command_id("/stopsound Alice ui random.pop"), None);
        assert_eq!(command_id("/playsound random.pop ui"), Some("playsound"));
        assert_eq!(command_id("/playsound random.pop ui Alice"), None);
        assert_eq!(
            command_id("/playsound random.pop ui +1"),
            Some("playsound")
        );
        assert_eq!(
            command_id("/playsound random.pop master Alice"),
            Some("playsound")
        );
    }

    #[test]
    fn damage_has_no_java_tail_or_damage_type() {
        let d = tree();
        let damage = child(&d, 0, "damage");
        let target = child(&d, damage, "target");
        let amount = child(&d, target, "amount");
        assert_eq!(d.nodes[amount].command, Some("damage"));
        // Only the Bedrock cause branch hangs off `<amount>`; the
        // Java damageType/at/by tail would be misread as a cause
        // by the Bedrock handler (see `damage`).
        let names: Vec<&str> = d.nodes[amount]
            .children
            .iter()
            .map(|&c| d.nodes[c].name())
            .collect();
        assert_eq!(names, ["cause"]);
        assert_eq!(command_id("/damage Alice 2 by Bob"), None);
        assert_eq!(command_id("/damage Alice 2 at 0 64 0"), None);
        assert_eq!(command_id("/damage Alice 2 minecraft:generic"), None);
        assert_eq!(
            command_id("/damage Alice 2 generic by Bob"),
            None
        );
    }

    #[test]
    fn command_id_gates_the_bedrock_dispatched_shapes() {
        // The fifteen commands src/commands.rs gates through this tree.
        assert_eq!(command_id("/recipe give Alice stick"), Some("recipe.give"));
        assert_eq!(command_id("recipe give @a minecraft:crafting_table"), Some("recipe.give"));
        assert_eq!(command_id("/recipe take Bob *"), Some("recipe.take"));
        assert_eq!(
            command_id("/spreadplayers 0 0 1 10 true Alice"),
            Some("spreadplayers")
        );
        assert_eq!(command_id("/forceload query"), Some("forceload.query"));
        assert_eq!(command_id("/forceload add 0 0"), Some("forceload.add"));
        assert_eq!(
            command_id("/forceload remove 0 0 16 16"),
            Some("forceload.remove")
        );
        assert_eq!(
            command_id("/loot give Alice loot chests/simple_dungeon"),
            Some("loot.loot")
        );
        assert_eq!(
            command_id("loot spawn 0 64 0 loot fishing"),
            Some("loot.loot")
        );
        assert_eq!(command_id("/place structure village"), Some("place.structure"));
        assert_eq!(
            command_id("/place feature oak 1 64 2"),
            Some("place.feature")
        );
        // Bedrock multi-entity ride selectors.
        assert_eq!(
            command_id("/ride Alice mount @e[type=zombie]"),
            Some("ride.mount")
        );
        assert_eq!(
            command_id("/ride @e[type=zombie] dismount"),
            Some("ride.dismount")
        );
        // Bedrock stopsound: player plus bare sound id, no source.
        assert_eq!(command_id("/stopsound Alice"), Some("stopsound"));
        assert_eq!(
            command_id("/stopsound Alice random.pop"),
            Some("stopsound")
        );
        // Bedrock damage: multi-entity target, DamageCause enum,
        // optional `entity <damager>`.
        assert_eq!(command_id("/damage @e[type=zombie] 2"), Some("damage"));
        assert_eq!(
            command_id("/damage Alice 3 entity_attack entity Bob"),
            Some("damage")
        );
        assert_eq!(command_id("/damage Alice 3 fall"), Some("damage"));
        // Junk shapes the deleted local validation used to reject.
        assert_eq!(command_id("/recipe give Alice"), None);
        assert_eq!(command_id("/recipe bogus Alice stick"), None);
        assert_eq!(command_id("/spreadplayers 0 0 1 10 maybe Alice"), None);
        assert_eq!(command_id("/forceload bogus"), None);
        assert_eq!(command_id("/loot give Alice"), None);
        assert_eq!(command_id("/place bogus village"), None);
        assert_eq!(command_id("/ride Alice dismount extra"), None);
        assert_eq!(command_id("/ride Alice bogus"), None);
        assert_eq!(command_id("/stopsound Alice random.pop extra"), None);
        // Bare namespaced name with no arguments after it.
        assert_eq!(command_id("/minecraft:stopsound"), Some("stopsound"));
        assert_eq!(command_id("minecraft:stopsound Alice"), Some("stopsound"));
        assert_eq!(command_id("/damage Alice 2 boguscause"), None);
        assert_eq!(command_id("/damage Alice 2 fall entity"), None);
        assert_eq!(command_id("/damage Alice 2 fall by Bob"), None);
        // Bedrock surface the dispatcher/handlers already accept:
        // case-insensitive literals/enums, tab separators, and
        // Bedrock-only selector options / @initiator (selector
        // internals stay owned by the production resolver).
        assert_eq!(
            command_id("/RECIPE GIVE Alice stick"),
            Some("recipe.give")
        );
        assert_eq!(
            command_id("/damage\tAlice\t2\tFALL\tENTITY\tBob"),
            Some("damage")
        );
        assert_eq!(
            command_id("/damage @e[family=mob] 2"),
            Some("damage")
        );
        assert_eq!(
            command_id("/ride @initiator mount @E[hasitem={item=stone}]"),
            Some("ride.mount")
        );
        // Brackets inside a quoted selector option are text, not
        // nesting, so this stays a gated shape.
        assert_eq!(
            command_id("/ride @a[name=\"a]b\"] dismount"),
            Some("ride.dismount")
        );
        assert_eq!(
            command_id("/ride @a[name=don't] dismount"),
            Some("ride.dismount")
        );
        assert_eq!(
            command_id("/spreadplayers 0 0 1 10 TRUE @a[family=player]"),
            Some("spreadplayers")
        );
        assert_eq!(
            command_id("/stopsound @initiator"),
            Some("stopsound")
        );
        // Unknown selector kinds / namespaces are not widened by
        // the gate placeholder or namespace stripping.
        assert_eq!(command_id("/damage @foo 2"), None);
        // Malformed selector/SNBT shapes are not widened by the
        // `@s` placeholder or the SNBT copy: unbalanced or
        // mismatched selector brackets, an unterminated quote
        // inside selector options, and an unbalanced inline
        // compound all fail the gate instead of reaching a
        // handler as a gated shape.
        assert_eq!(command_id("/ride Alice mount @e[type=zombie"), None);
        assert_eq!(command_id("/ride Alice mount @e[family=mob}"), None);
        assert_eq!(
            command_id("/ride Alice mount @e[name=\"Alice]"),
            None
        );
        assert_eq!(command_id("/loot give Alice loot {pools:[]"), None);
        assert_eq!(command_id("/loot give Alice loot {pools:[]}}"), None);
        assert_eq!(command_id("/stopsound \"Alice"), None);
        // Whitespace the gate and the production tokenizer
        // disagree on splitting is rejected, not widened by a
        // placeholder: a single-quoted name is one string
        // argument to the tree but two handler tokens, a
        // mid-word double quote merges the following tokens
        // for the handler, and a bracket inside a single-quoted
        // selector option moves the tokenizer's depth so the
        // action merges into the selector token. An unmatched
        // closer likewise must not merge the rest of the line
        // into a target span the placeholder then swallows.
        assert_eq!(command_id("/damage 'Alice Bob' 2"), None);
        assert_eq!(command_id("/ride 'Alice Bob' dismount"), None);
        assert_eq!(command_id("/damage Al\"ice 2"), None);
        assert_eq!(command_id("/stopsound Al\"ice random.pop"), None);
        assert_eq!(
            command_id("/ride @e[name='a[b c'] dismount"),
            None
        );
        assert_eq!(command_id("/damage @e[name='a] b'] 2"), None);
        assert_eq!(
            command_id("/spreadplayers 0 0 1 10 true Alice] extra"),
            None
        );
        assert_eq!(command_id("/ride Alice mount Horse] extra"), None);
        // Whitespace both tokenizers keep still gates: a
        // double-quoted selector name, and a bracket inside a
        // single-quoted string in an inline SNBT tail the
        // handler rejoins.
        assert_eq!(
            command_id("/ride @a[name=\"a b\"] dismount"),
            Some("ride.dismount")
        );
        assert_eq!(
            command_id("/loot give Alice loot {pools:[{name:'a] b'}]}"),
            Some("loot.loot")
        );
        assert_eq!(
            command_id("/place feature {type:'a] b'}"),
            Some("place.feature")
        );
        // The rejoined-tail check tokenizes the prefix as the
        // gate does: a quoted target name or selector options
        // holding spaces both tokenizers keep must not shift
        // the anchored `loot` source index and falsely reject
        // the line. A mismatch before the tail (single-quoted
        // name, bracket inside a single-quoted selector option)
        // still rejects, as the handler's indices shift there.
        assert_eq!(
            command_id("/loot give \"Alice Bob\" loot {name:'a] b'}"),
            Some("loot.loot")
        );
        assert_eq!(
            command_id(
                "/loot give @e[family=mob, name=Alice] loot {name:'a] b'}"
            ),
            Some("loot.loot")
        );
        assert_eq!(
            command_id("/loot give @a[name=\"a b\"] loot {name:'a] b'}"),
            Some("loot.loot")
        );
        assert_eq!(
            command_id("/loot give 'Alice Bob' loot {name:'a] b'}"),
            None
        );
        assert_eq!(
            command_id("/loot give @e[name='a[b c'] loot {name:'a] b'}"),
            None
        );
        assert_eq!(command_id("/foo:recipe give Alice stick"), None);
        assert_eq!(
            command_id("/minecraft:recipe give Alice stick"),
            Some("recipe.give")
        );
        // Inline SNBT shapes the handlers decode keep passing.
        assert_eq!(
            command_id("/loot give Alice loot {pools:[]}"),
            Some("loot.loot")
        );
        assert_eq!(
            command_id("/place feature {type:\"minecraft:no_op\"}"),
            Some("place.feature")
        );
        // The five later gates: Bedrock playsound/particle
        // branches, bare worldborder, attribute defaults and
        // plain-id names, fillbiome plain-id biome.
        assert_eq!(command_id("/playsound random.pop"), Some("playsound"));
        assert_eq!(
            command_id("/playsound random.pop Alice 0 64 0 1 3 2"),
            Some("playsound")
        );
        assert_eq!(
            command_id("/playsound random.pop @a[family=player]"),
            Some("playsound")
        );
        assert_eq!(
            command_id("/playsound random.pop master Alice"),
            Some("playsound")
        );
        assert_eq!(command_id("/playsound random.pop Alice junk"), None);
        assert_eq!(
            command_id("/playsound random.pop Alice 0 64 0 1 1 1 extra"),
            None
        );
        assert_eq!(
            command_id("/particle minecraft:heart_particle 0 64 0"),
            Some("particle")
        );
        assert_eq!(
            command_id("/particle minecraft:heart_particle"),
            Some("particle")
        );
        assert_eq!(
            command_id("/particle minecraft:heart_particle 0 64 0 5"),
            Some("particle")
        );
        assert_eq!(
            command_id("/particle minecraft:heart_particle 0 64 0 variable.x=1"),
            None
        );
        // Vanilla Java mode tail hangs off `<pos>` as well as
        // `<count>`; the handler refuses it honestly, the gate
        // owns the shape. A bogus mode/viewer tail stays out.
        assert_eq!(
            command_id("/particle flame 0 64 0 force"),
            Some("particle")
        );
        assert_eq!(
            command_id("/particle flame 0 64 0 normal Alice"),
            Some("particle")
        );
        assert_eq!(
            command_id("/particle flame 0 64 0 0 0 0 1 10 force Alice"),
            Some("particle")
        );
        assert_eq!(command_id("/particle flame 0 64 0 bogus"), None);
        assert_eq!(
            command_id("/particle flame 0 64 0 force Alice extra"),
            None
        );
        assert_eq!(command_id("/worldborder"), Some("worldborder.get"));
        assert_eq!(
            command_id("/worldborder set 100"),
            Some("worldborder.set")
        );
        assert_eq!(command_id("/worldborder bogus"), None);
        assert_eq!(
            command_id("/attribute Alice max_health"),
            Some("attribute.get")
        );
        assert_eq!(
            command_id("/attribute @a minecraft:movement_speed base"),
            Some("attribute.base.get")
        );
        assert_eq!(
            command_id("/attribute Alice max_health base set 40"),
            Some("attribute.base.set")
        );
        // Vanilla has no `base reset` (only `base get|set`) and
        // the handler has no reset semantics: the gate rejects
        // it instead of registering an executable id with no
        // production effect behind it.
        assert_eq!(
            command_id("/attribute Alice max_health base reset"),
            None
        );
        assert_eq!(command_id("/attribute Alice"), None);
        assert_eq!(
            command_id("/fillbiome 0 0 0 10 10 10 plains"),
            Some("fillbiome")
        );
        assert_eq!(
            command_id("/fillbiome 0 0 0 10 10 10 minecraft:hell"),
            Some("fillbiome")
        );
        assert_eq!(
            command_id("/fillbiome 0 0 0 10 10 10 plains replace desert"),
            None
        );
        // Foreign namespaces the attribute/place handlers would
        // strip to the vanilla namesake, and Java particle SNBT
        // options the particle handler would read as the name:
        // refused at the gate, never applied under a wrong name.
        assert_eq!(command_id("/attribute Alice foo:max_health"), None);
        assert_eq!(
            command_id("/attribute Alice minecraft:max_health"),
            Some("attribute.get")
        );
        assert_eq!(command_id("/place structure foo:village"), None);
        assert_eq!(
            command_id("/place structure minecraft:village"),
            Some("place.structure")
        );
        assert_eq!(command_id("/place feature foo:oak"), None);
        assert_eq!(
            command_id("/particle minecraft:flame{}"),
            None
        );
        assert_eq!(
            command_id("/particle dust{color:[1,0,0]}"),
            None
        );
        // The id-guarded checks above skip their argument
        // scans on other commands without widening them: a
        // foreign-looking token on an unchecked command still
        // gates exactly as its own handler reads it.
        assert_eq!(command_id("/damage Alice 2 fall"), Some("damage"));
        assert_eq!(
            command_id("/place template foo:village"),
            Some("place")
        );
        // Rotate/swing: gated here, handled in production.
        assert_eq!(command_id("/rotate Alice 90 0"), Some("rotate"));
        assert_eq!(command_id("/rotate Alice ~10 ~-5"), Some("rotate"));
        assert_eq!(
            command_id("/rotate Alice facing entity Bob eyes"),
            Some("rotate")
        );
        assert_eq!(
            command_id("/rotate Alice facing 0 64 10"),
            Some("rotate")
        );
        assert_eq!(command_id("/rotate Alice 90"), None);
        assert_eq!(command_id("/rotate Alice facing entity Bob bogus"), None);
        assert_eq!(command_id("/swing"), Some("swing"));
        assert_eq!(command_id("/swing Alice mainhand"), Some("swing"));
        assert_eq!(command_id("/swing @e[type=zombie] offhand stab 10"), Some("swing"));
        assert_eq!(command_id("/swing Alice bogus"), None);
        // Bedrock token surface the handlers accept at their
        // anchored positions (harmonize_tokens): numeric
        // spellings Brigadier cannot read, float block
        // coordinates the handlers floor, maxRange below Java's
        // minimum of 1, `^` in two-axis positions, and plain
        // target names over Java's 16-unit cap. A token the
        // handler's own converter refuses is never placeholdered,
        // so those lines still fail the gate.
        assert_eq!(command_id("/damage Alice +2 fall"), Some("damage"));
        assert_eq!(command_id("/damage Alice +2.5"), None);
        assert_eq!(
            command_id("/spreadplayers +0 ^0 1e0 0.5 true Alice"),
            Some("spreadplayers")
        );
        assert_eq!(
            command_id("/spreadplayers 0 0 1 -1 true Alice"),
            None
        );
        // The float arguments' range binds every spelling: an
        // exponent past f32 does not placeholder through (the
        // plain spelling is rejected by the float node), while
        // an in-range exponent still gates.
        assert_eq!(
            command_id("/spreadplayers 0 0 1e100 10 true Alice"),
            None
        );
        assert_eq!(
            command_id("/spreadplayers 0 0 1 1e100 true Alice"),
            None
        );
        assert_eq!(
            command_id("/spreadplayers 0 0 1e30 1e30 true Alice"),
            Some("spreadplayers")
        );
        assert_eq!(
            command_id("/worldborder damage amount 1e100"),
            None
        );
        assert_eq!(
            command_id("/worldborder damage buffer 1e30"),
            Some("worldborder.damage.buffer")
        );
        assert_eq!(
            command_id("/fillbiome 10.5 0 0 20.9 10 10 plains"),
            Some("fillbiome")
        );
        // A block/column position's absolute coordinate keeps
        // the tree node's i32 range in every spelling: a
        // float/exponent magnitude past it does not placeholder
        // through (the plain int spelling is rejected by the
        // node, and the handler saturated the position to
        // i32::MAX), while a floored in-range value and a Vec3
        // position (whose plain exponent spelling the tree
        // already takes) still gate.
        assert_eq!(
            command_id("/fillbiome 3000000000.5 0 0 3000000000.5 10 10 plains"),
            None
        );
        assert_eq!(
            command_id("/place structure village 1e20 64 0"),
            None
        );
        assert_eq!(command_id("/forceload add 1e20 0"), None);
        assert_eq!(
            command_id("/loot insert 1e20 64 0 loot fishing"),
            None
        );
        assert_eq!(
            command_id("/fillbiome 2147483647.9 0 0 2147483647.9 10 10 plains"),
            Some("fillbiome")
        );
        assert_eq!(
            command_id("/loot spawn 1e20 64 0 loot fishing"),
            Some("loot.loot")
        );
        assert_eq!(command_id("/forceload add ^ ^"), Some("forceload.add"));
        assert_eq!(
            command_id("/place structure village +0 6.4e1 0"),
            Some("place.structure")
        );
        assert_eq!(
            command_id("/loot spawn +0 64 0 loot fishing"),
            Some("loot.loot")
        );
        assert_eq!(
            command_id("/attribute Alice max_health get 1e1"),
            Some("attribute.get")
        );
        assert_eq!(
            command_id("/attribute Alice max_health get 1e999"),
            None
        );
        assert_eq!(
            command_id("/playsound random.pop Alice 0 64 0 1e0 +1"),
            Some("playsound")
        );
        assert_eq!(
            command_id("/playsound random.pop Alice -1"),
            None
        );
        assert_eq!(
            command_id("/particle minecraft:heart_particle 0 64 0 +5"),
            Some("particle")
        );
        assert_eq!(
            command_id("/particle minecraft:heart_particle +0"),
            None
        );
        assert_eq!(
            command_id("/worldborder set 1e2"),
            Some("worldborder.set")
        );
        assert_eq!(
            command_id("/worldborder warning distance +5"),
            Some("worldborder.warning.distance")
        );
        assert_eq!(command_id("/rotate Alice +90 1e1"), Some("rotate"));
        assert_eq!(
            command_id("/recipe give averyverylongplayername stick"),
            Some("recipe.give")
        );
        assert_eq!(
            command_id("/ride don't mount @e[type=horse]"),
            Some("ride.mount")
        );
        // Java-only tails the handlers refuse honestly harmonize
        // at their anchored positions too: their plain spellings
        // already reach that refusal, so Bedrock spellings and
        // long target names must not usage-fail at the gate.
        // Values outside the tree node's range stay rejected.
        assert_eq!(
            command_id(
                "/spreadplayers 0 0 1 10 under +64 true averyverylongplayername"
            ),
            Some("spreadplayers")
        );
        assert_eq!(
            command_id("/spreadplayers 0 0 1 10 under junk true Alice"),
            None
        );
        assert_eq!(
            command_id(
                "/loot replace entity averyverylongplayername hotbar.0 +3 \
                 fish fishing +0 64.0 0"
            ),
            Some("loot.fish")
        );
        assert_eq!(
            command_id(
                "/loot replace block +0 64 0 container.5 +2 mine +1 64 1 mainhand"
            ),
            Some("loot.mine")
        );
        assert_eq!(
            command_id("/loot insert +0 64 0 kill averyverylongplayername"),
            Some("loot.kill")
        );
        assert_eq!(
            command_id("/loot give Alice fish fishing +0 64 0"),
            Some("loot.fish")
        );
        assert_eq!(
            command_id("/place jigsaw minecraft:pool target +5 +0 64 0"),
            Some("place.jigsaw")
        );
        assert_eq!(
            command_id("/place jigsaw minecraft:pool target +21"),
            None
        );
        assert_eq!(
            command_id(
                "/place template foo +0 64 0 none none +0.5 +7 strict"
            ),
            Some("place")
        );
        assert_eq!(
            command_id("/place template foo 0 64 0 none none +1.5"),
            None
        );
        assert_eq!(
            command_id(
                "/particle flame 0 64 0 +0 0.5 0 1e0 +10 force \
                 averyverylongplayername"
            ),
            Some("particle")
        );
        assert_eq!(
            command_id("/particle flame 0 64 0 force averyverylongplayername"),
            Some("particle")
        );
        assert_eq!(
            command_id("/particle flame 0 64 0 ^ ~ 0 1 10"),
            None
        );
        assert_eq!(
            command_id("/swing Alice mainhand whack +1s"),
            Some("swing")
        );
        assert_eq!(command_id("/swing Alice mainhand whack +0"), None);
        assert_eq!(
            command_id("/worldborder set 100 +5s"),
            Some("worldborder.set")
        );
        assert_eq!(
            command_id("/worldborder warning time +5s"),
            Some("worldborder.warning.time")
        );
        assert_eq!(command_id("/worldborder warning time -5"), None);
        // The placeholder keeps the coordinate class: a mixed
        // `^`/`~` position still fails, as the handler refuses it.
        assert_eq!(
            command_id("/particle minecraft:heart_particle ^ ~ 0"),
            None
        );
    }

    #[test]
    fn plain_names_outside_javas_unquoted_charset_still_gate() {
        // `²` (No) and `Ⅷ` (Nl) are Rust-alphanumeric but not
        // Java `Character.isLetterOrDigit`, so the tree's entity
        // argument stops at them; the placeholder must widen
        // such plain names (which the handlers resolve verbatim)
        // to `@s` instead of the gate rejecting the line.
        assert_eq!(command_id("/damage Alice\u{00b2} 2"), Some("damage"));
        assert_eq!(
            command_id("/ride Alice\u{2167} dismount"),
            Some("ride.dismount")
        );
        assert_eq!(
            command_id("/recipe give Alice\u{093e} stick"),
            Some("recipe.give")
        );
        // The placeholder widens only the name token: junk after
        // it still fails the gate.
        assert_eq!(command_id("/damage Alice\u{00b2} 2 boguscause"), None);
    }

    #[test]
    fn gate_scan_handles_deep_selectors_and_deep_token_anchors() {
        // Selector bracket nesting past the gate's fixed stack
        // buffer still has to nest properly: balanced deep
        // options gate, a mismatched deep closer does not widen
        // to the `@s` placeholder.
        let deep = format!(
            "/ride @e[{}1{}] dismount",
            "x={".repeat(20),
            "}".repeat(20)
        );
        assert_eq!(command_id(&deep), Some("ride.dismount"));
        let mismatched = format!(
            "/ride @e[{}1{}]] dismount",
            "x={".repeat(20),
            "}".repeat(19)
        );
        assert_eq!(command_id(&mismatched), None);
        // Selector kinds compare case-insensitively in place,
        // and a known kind with a suffix stays unknown.
        assert_eq!(
            command_id("/ride @INITIATOR[family=mob] dismount"),
            Some("ride.dismount")
        );
        assert_eq!(command_id("/damage @initiatorx 2"), None);
        assert_eq!(command_id("/damage @sx 2"), None);
        // The deepest joined-tail anchor (replace-block inline
        // table) and case-insensitive namespace/literals there.
        assert_eq!(
            command_id(
                "/loot replace block 0 64 0 container.5 2 loot {name:'a] b'}"
            ),
            Some("loot.loot")
        );
        assert_eq!(
            command_id("/MINECRAFT:LOOT GIVE Alice LOOT {name:'a] b'}"),
            Some("loot.loot")
        );
        // No placeholder needed: the borrowed gate line parses.
        assert_eq!(command_id("/ride Alice dismount"), Some("ride.dismount"));
    }

    #[test]
    fn token_spans_fill_the_fixed_buffer_without_overrunning_it() {
        // The fixed-buffer spans must slice exactly the tokens
        // the old `Vec` collected: quoted names and inline SNBT
        // stay one token, the scan stops at `limit`, and a
        // zero limit collects nothing instead of overrunning
        // the buffer on the final token.
        let line = "loot give \"Alice Bob\" loot {name:'a] b'} extra";
        let (spans, filled) = token_spans(line, 10);
        let tokens: Vec<&str> = spans[..filled]
            .iter()
            .map(|&(s, e)| &line[s..e])
            .collect();
        assert_eq!(
            tokens,
            [
                "loot",
                "give",
                "\"Alice Bob\"",
                "loot",
                "{name:'a] b'}",
                "extra"
            ]
        );
        let (spans, filled) = token_spans("a b c d", 2);
        assert_eq!(filled, 2);
        assert_eq!(&"a b c d"[spans[1].0..spans[1].1], "b");
        assert_eq!(token_spans("a b", 0).1, 0);
        // More tokens than the buffer holds: capped at the
        // deepest anchored position, never past it.
        let many = "x ".repeat(20);
        assert_eq!(token_spans(&many, 13).1, 13);
        assert_eq!(
            command_id("/loot give \"Alice Bob\" loot {name:'a] b'}"),
            Some("loot.loot")
        );
    }

    #[test]
    fn token_spans_byte_scan_matches_the_char_semantics() {
        // `token_spans` scans ASCII bytes and resumes the
        // char loop at the first non-ASCII byte. That must
        // slice exactly what the char loop sliced: every
        // ASCII whitespace byte separates (vertical tab and
        // form feed included, as `char::is_whitespace` has
        // them), an escaped quote does not end its segment,
        // bracket depth holds and saturates, and a Unicode
        // name, quoted segment or separator after the byte
        // prefix tokenizes through the resumed char loop
        // with its state (quote/depth/prev) carried over.
        let tokens = |line: &str, limit: usize| {
            let (spans, filled) = token_spans(line, limit);
            spans[..filled]
                .iter()
                .map(|&(s, e)| &line[s..e])
                .collect::<Vec<_>>()
        };
        assert_eq!(
            tokens("damage\talice\u{b}2\u{c}fall\rx\n", 13),
            ["damage", "alice", "2", "fall", "x"]
        );
        assert_eq!(
            tokens("stopsound \"a\\\" b\" c", 13),
            ["stopsound", "\"a\\\" b\"", "c"]
        );
        assert_eq!(
            tokens("ride alice] dismount", 13),
            ["ride", "alice]", "dismount"]
        );
        assert_eq!(
            tokens("damage \u{e1}lice\u{b2} 2", 13),
            ["damage", "\u{e1}lice\u{b2}", "2"]
        );
        assert_eq!(
            tokens("stopsound \"\u{e1} b\" x", 13),
            ["stopsound", "\"\u{e1} b\"", "x"]
        );
        assert_eq!(
            tokens("damage\u{a0}alice 2", 13),
            ["damage", "alice", "2"]
        );
        // The anchored-depth early stop still applies
        // before a non-ASCII tail, and the gate result on
        // such lines is unchanged end to end.
        assert_eq!(tokens("a b \u{e1} c", 2), ["a", "b"]);
        assert_eq!(command_id("/damage\u{a0}alice 2"), Some("damage"));
        assert_eq!(
            command_id("/damage \u{e1}lice\u{b2} 2"),
            Some("damage")
        );
    }

    #[test]
    fn harmonize_applies_every_placeholder_in_the_deepest_branch() {
        // The particle delta tail placeholders nine tokens
        // (position, delta, speed, count, viewers) — the most
        // of any branch — so the fixed replacement buffer must
        // hold and apply every one, in token order, instead of
        // dropping or overrunning past its slots. The line
        // still gates as the Java shape the handler refuses
        // honestly, and junk after the viewers still fails.
        let line = "particle flame +0 64 0 +0 +0 +0 +1 +10 \
                    force averyverylongplayername";
        assert_eq!(
            harmonize_tokens(line),
            "particle flame 0 64 0 0 0 0 0 0 force @s"
        );
        assert_eq!(command_id(&format!("/{line}")), Some("particle"));
        assert_eq!(command_id(&format!("/{line} extra")), None);
        // No placeholder needed: the gate line is borrowed,
        // not cloned, exactly as before the fixed buffer.
        assert!(matches!(
            harmonize_tokens("ride alice dismount"),
            std::borrow::Cow::Borrowed(_)
        ));
    }

    #[test]
    fn gate_line_borrows_plain_lines_and_rewrites_the_rest() {
        use std::borrow::Cow;
        // Already in gate form: borrowed byte for byte, no
        // allocation or copy per dispatch. Brackets outside a
        // selector and id punctuation are copied verbatim by
        // the slow path too, so they stay identity.
        for line in [
            "damage alice 2 fall",
            "ride alice dismount",
            "loot give alice loot chests/simple_dungeon",
            "particle minecraft:heart_particle 0 64 0",
            "damage alice] 2",
            "",
        ] {
            assert!(
                matches!(gate_line(line), Some(Cow::Borrowed(_))),
                "{line:?}"
            );
            assert_eq!(gate_line(line).as_deref(), Some(line));
        }
        // Anything the gate rewrites still goes through the
        // owned path and comes out exactly as before: case,
        // tab/double-space collapse, selector placeholder,
        // quoted text, inline SNBT. A vertical tab collapses
        // too (`char::is_whitespace`), so it must not borrow.
        for (line, gated) in [
            ("DAMAGE Alice 2 FALL", "damage alice 2 fall"),
            ("damage\talice  2", "damage alice 2"),
            ("damage\u{b}alice 2", "damage alice 2"),
            ("damage @e[type=zombie] 2", "damage @s 2"),
            ("stopsound \"Alice Bob\"", "stopsound \"Alice Bob\""),
            ("loot give alice loot {pools:[]}", "loot give alice loot {pools:[]}"),
            (" damage alice 2 ", "damage alice 2"),
        ] {
            assert!(
                matches!(gate_line(line), Some(Cow::Owned(_))),
                "{line:?}"
            );
            assert_eq!(gate_line(line).as_deref(), Some(gated), "{line:?}");
        }
        // Malformed shapes still fail instead of borrowing.
        assert_eq!(gate_line("stopsound \"alice"), None);
        assert_eq!(gate_line("loot give alice loot {pools:[]"), None);
        // The borrowed path gates identically end to end,
        // including the namespace strip and the
        // foreign-namespace refusal.
        assert_eq!(command_id("/damage alice 2 fall"), Some("damage"));
        assert_eq!(
            command_id("/minecraft:damage alice 2 fall"),
            Some("damage")
        );
        assert_eq!(command_id("/foo:damage alice 2 fall"), None);
        // Quoteless lines cannot mismatch the production
        // tokenizer, however their brackets nest; a quoted
        // mismatch is still found at its whitespace.
        assert_eq!(tokenizer_mismatch("ride @e[name=a[b] dismount"), None);
        assert_eq!(tokenizer_mismatch("damage alice] 2"), None);
        assert_eq!(
            tokenizer_mismatch("damage 'alice bob' 2"),
            Some("damage 'alice".len())
        );
        // The state machine starts at the first quote, so the
        // bracket depth and preceding char before it must
        // carry over exactly: depth from an inline SNBT `{`
        // holds the space for the production tokenizer too,
        // a saturating `]` before the quote leaves it free to
        // split inside the single-quoted segment, and an
        // apostrophe after a word char (ASCII or not) never
        // opens a gate segment in the first place.
        assert_eq!(
            tokenizer_mismatch("loot give alice loot {name:'a b'}"),
            None
        );
        assert_eq!(
            tokenizer_mismatch("damage alice] 'bob smith' 2"),
            Some("damage alice] 'bob".len())
        );
        assert_eq!(tokenizer_mismatch("damage don't stop 2"), None);
        assert_eq!(
            tokenizer_mismatch("damage \u{e1}lice' bob smith 2"),
            None
        );
    }

    #[test]
    fn namespace_strip_slices_the_gate_line_instead_of_copying_it() {
        use std::borrow::Cow;
        // A plain namespaced line is already borrowed from the
        // dispatch, and the bare name plus remainder are
        // contiguous after the `:`, so stripping borrows that
        // slice instead of allocating a copy of the whole line
        // (inline SNBT tail included) per dispatch.
        for (line, stripped) in [
            ("minecraft:damage alice 2 fall", "damage alice 2 fall"),
            ("minecraft:stopsound", "stopsound"),
            (
                "minecraft:loot give alice loot {pools:[]}",
                "loot give alice loot {pools:[]}",
            ),
            ("bukkit:damage alice 2", "damage alice 2"),
            ("paper:damage alice 2", "damage alice 2"),
            ("spigot:damage alice 2", "damage alice 2"),
            // A `:` past the command name is not a namespace:
            // the line passes through borrowed, untouched.
            (
                "damage alice 2 minecraft:generic",
                "damage alice 2 minecraft:generic",
            ),
            ("damage alice 2 fall", "damage alice 2 fall"),
        ] {
            let out = strip_command_namespace(Cow::Borrowed(line));
            assert!(matches!(out, Some(Cow::Borrowed(_))), "{line:?}");
            assert_eq!(out.as_deref(), Some(stripped), "{line:?}");
        }
        // An owned gate line (case/tab/selector rewrite) drains
        // the prefix in place and stays owned with the same
        // stripped text; end to end the uppercase namespaced
        // form still gates.
        let out = strip_command_namespace(Cow::Owned(
            "minecraft:damage alice 2 fall".to_owned(),
        ));
        assert!(matches!(out, Some(Cow::Owned(_))));
        assert_eq!(out.as_deref(), Some("damage alice 2 fall"));
        assert_eq!(
            command_id("/MINECRAFT:DAMAGE Alice 2 FALL"),
            Some("damage")
        );
        assert_eq!(
            command_id("/minecraft:loot give alice loot {pools:[]}"),
            Some("loot.loot")
        );
        // The slice widens nothing: a foreign namespace, a
        // second `:` in the name, and an empty bare name are
        // still refused instead of stripped.
        for line in [
            "foo:damage alice 2 fall",
            "minecraft:foo:damage alice 2",
            "minecraft: alice 2",
            "minecraft:",
        ] {
            assert_eq!(
                strip_command_namespace(Cow::Borrowed(line)),
                None,
                "{line:?}"
            );
            assert_eq!(command_id(&format!("/{line}")), None, "{line:?}");
        }
    }

    #[test]
    fn harmonize_borrows_plain_lines_and_placeholders_only_bedrock_spellings() {
        use std::borrow::Cow;
        // Plain spellings the tree nodes read natively are left
        // in place, so the gate line is borrowed instead of an
        // owned placeholder copy being built per dispatch:
        // scalars, absolute/relative/local coordinates (a
        // relative block part is a double in the tree), angles
        // and Time tokens alike.
        for line in [
            "damage alice 2 fall",
            "spreadplayers 0 0 1 10 true alice",
            "fillbiome 0 0 0 10 10 10 plains",
            "fillbiome ~1.5 ~ ~ 10 10 10 plains",
            "place structure village ^1.5 ^ ^",
            "particle minecraft:heart_particle 0 64 0 5",
            "rotate alice ~10 ~-5",
            "worldborder set 100 5s",
            // Plain worldborder distances below 1 borrow too:
            // the node range spans zero, so they need no
            // placeholder copy (regression: the placeholder
            // used to be `1`, forcing an owned line here).
            "worldborder set 0",
            "worldborder add -100",
            "worldborder set 0.5",
            "swing alice mainhand whack 5s",
            "attribute alice max_health get 1.5",
            "forceload add ~ ~2",
        ] {
            assert!(
                matches!(harmonize_tokens(line), Cow::Borrowed(_)),
                "{line:?}"
            );
            assert!(command_id(&format!("/{line}")).is_some(), "{line:?}");
        }
        // Bedrock spellings and the one range gap still
        // placeholder (owned), and still gate: `+`/exponent
        // scalars, a float absolute block coordinate, `^` in a
        // two-axis position, a suffixed Bedrock Time spelling,
        // and a spreadplayers maxRange below the node's
        // minimum of 1 (0 included: the handler takes it, so
        // skipping the placeholder there would usage-reject a
        // live line at the node).
        for (line, gated) in [
            ("damage alice +2 fall", "damage alice 0 fall"),
            (
                "spreadplayers 0 0 1 0.5 true alice",
                "spreadplayers 0 0 1 1 true alice",
            ),
            (
                "spreadplayers 0 0 1 0 true alice",
                "spreadplayers 0 0 1 1 true alice",
            ),
            (
                "spreadplayers ^0 ^0 1 10 true alice",
                "spreadplayers ~ ~ 1 10 true alice",
            ),
            (
                "fillbiome 10.5 0 0 20 10 10 plains",
                "fillbiome 0 0 0 20 10 10 plains",
            ),
            ("worldborder set 100 +5s", "worldborder set 100 0"),
            // Bedrock spellings of the distance still
            // placeholder, to `0` inside the node's range.
            ("worldborder set +100", "worldborder set 0"),
            ("worldborder add 1e2", "worldborder add 0"),
            (
                "particle minecraft:heart_particle 0 64 0 +5",
                "particle minecraft:heart_particle 0 64 0 1",
            ),
        ] {
            assert!(
                matches!(harmonize_tokens(line), Cow::Owned(_)),
                "{line:?}"
            );
            assert_eq!(harmonize_tokens(line), gated, "{line:?}");
            assert!(command_id(&format!("/{line}")).is_some(), "{line:?}");
        }
        // The skip widens nothing: values the handler/node
        // refuse in plain spelling still fail the gate, a
        // plain negative worldborder distance gates on the
        // borrowed line, and plain distances past the node's
        // range in either direction still fail.
        assert_eq!(command_id("/spreadplayers 0 0 1 -1 true alice"), None);
        // The plain-at-least-one digit check behind the
        // maxRange/count placeholders: leading zeros and a
        // zero fraction stay on the node's own reading at or
        // above 1, while `00.5` still placeholders through
        // the handler range and a plain count of `00` still
        // fails the count node's minimum.
        assert_eq!(
            command_id("/spreadplayers 0 0 1 01 true alice"),
            Some("spreadplayers")
        );
        assert_eq!(
            command_id("/spreadplayers 0 0 1 00.5 true alice"),
            Some("spreadplayers")
        );
        assert_eq!(
            command_id("/particle flame 0 64 0 01"),
            Some("particle")
        );
        assert_eq!(command_id("/particle flame 0 64 0 00"), None);
        assert_eq!(
            command_id("/fillbiome 3000000000 0 0 10 10 10 plains"),
            None
        );
        assert_eq!(
            command_id("/worldborder set -100"),
            Some("worldborder.set")
        );
        assert_eq!(command_id("/worldborder set 99999999"), None);
        assert_eq!(command_id("/worldborder set -99999999"), None);
        assert_eq!(
            command_id("/spreadplayers 0 0 1 1 true alice"),
            Some("spreadplayers")
        );
    }

    #[test]
    fn local_coord_validation_matches_the_owner_without_allocating() {
        use std::borrow::Cow;
        // A plain local position validates through the stack
        // rewrite and needs no placeholder, so the gate line
        // is borrowed; the playsound player check reads the
        // same `^` token as a position, not a player name.
        assert!(matches!(
            harmonize_tokens("particle flame ^1.5 ^ ^-2"),
            Cow::Borrowed(_)
        ));
        assert_eq!(
            command_id("/particle flame ^1.5 ^ ^-2"),
            Some("particle")
        );
        assert_eq!(
            command_id("/playsound random.pop ^ ^ ^"),
            Some("playsound")
        );
        // Bedrock spellings after `^` still placeholder, and
        // junk/overflow after `^` still fails the gate: the
        // rewrite widens nothing the owner would refuse.
        assert_eq!(
            harmonize_tokens("particle flame ^+1 ^ ^"),
            "particle flame ^ ^ ^"
        );
        assert_eq!(command_id("/particle flame ^junk ^ ^"), None);
        assert_eq!(command_id("/particle flame ^1e999 ^ ^"), None);
        assert_eq!(command_id("/particle flame ^ ^ ~"), None);
        // A `^` token past the stack buffer keeps the owner's
        // allocating path: a long zero spelling still gates,
        // a long overflow spelling still fails.
        let long_zero = format!("/particle flame ^{} ^ ^", "0".repeat(100));
        assert_eq!(command_id(&long_zero), Some("particle"));
        let long_huge = format!("/particle flame ^{} ^ ^", "9".repeat(100));
        assert_eq!(command_id(&long_huge), None);
    }

    #[test]
    fn position_validation_is_reused_without_changing_the_gate() {
        // The playsound/particle position is placeholdered
        // off the `is_pos` validation (and, for playsound,
        // the player-or-position check on its first token)
        // instead of re-parsing each coordinate. That must
        // change no placeholder: Bedrock spellings in every
        // position shape still placeholder and gate, with
        // and without a player/source before the position,
        // and the volume tail after it still harmonizes.
        for (line, gated) in [
            (
                "playsound random.pop ~+1 ~ ~",
                "playsound random.pop ~ ~ ~",
            ),
            (
                "playsound random.pop alice ~+1 ~ ~ +1",
                "playsound random.pop alice ~ ~ ~ 0",
            ),
            (
                "playsound random.pop master alice ^+1 ^ ^",
                "playsound random.pop master alice ^ ^ ^",
            ),
            (
                "particle flame ~+1 ~ ~",
                "particle flame ~ ~ ~",
            ),
            (
                "particle flame 1e2 64 0 +5",
                "particle flame 0 64 0 1",
            ),
        ] {
            assert_eq!(harmonize_tokens(line), gated, "{line:?}");
            assert!(command_id(&format!("/{line}")).is_some(), "{line:?}");
        }
        // Reuse widens nothing: a junk or mixed local/world
        // position still fails the gate in both branches,
        // and a first token that is a coordinate but does
        // not start a position is not read as a player.
        assert_eq!(command_id("/particle flame ~junk ~ ~"), None);
        assert_eq!(command_id("/particle flame ^+1 ~ ~"), None);
        assert_eq!(command_id("/playsound random.pop ^+1 ~ ~"), None);
        assert_eq!(command_id("/playsound random.pop alice ~junk ~ ~"), None);
    }

    #[test]
    fn plain_tokens_skip_the_converter_without_changing_the_gate() {
        use std::borrow::Cow;
        // A plain scalar/coordinate/Time token is never
        // placeholdered, so harmonize now returns it without
        // running the handler converter parse at all. That
        // must change nothing downstream: plain values the
        // node reads still gate on the borrowed line, plain
        // values outside the node/handler range still fail
        // (the converter refusing them used to leave the same
        // unplaceholdered token for the node to reject), and
        // the one plain range gap (spreadplayers maxRange
        // below 1) still placeholders through the converter.
        for line in [
            "damage alice -1",
            "spreadplayers 0 0 -1 10 true alice",
            "particle minecraft:heart_particle 0",
            "place jigsaw minecraft:pool target 21",
            "fillbiome 3000000000 0 0 10 10 10 plains",
            "worldborder set 99999999",
            "swing alice mainhand whack 0s",
            "worldborder warning time -5s",
        ] {
            assert!(
                matches!(harmonize_tokens(line), Cow::Borrowed(_)),
                "{line:?}"
            );
            assert_eq!(command_id(&format!("/{line}")), None, "{line:?}");
        }
        // In-range plain lines still gate borrowed, and the
        // spellings that do placeholder still do: a Bedrock
        // scalar, a float block coordinate, `^` in a two-axis
        // position, a suffixed Bedrock Time spelling, and a
        // plain maxRange below the node's minimum.
        assert_eq!(
            command_id("/fillbiome 0 0 0 10 10 10 plains"),
            Some("fillbiome")
        );
        for (line, gated) in [
            ("damage alice +2 fall", "damage alice 0 fall"),
            (
                "fillbiome 10.5 0 0 20 10 10 plains",
                "fillbiome 0 0 0 20 10 10 plains",
            ),
            ("forceload add ^ ^", "forceload add ~ ~"),
            ("worldborder set 100 +5s", "worldborder set 100 0"),
            (
                "spreadplayers 0 0 1 0.5 true alice",
                "spreadplayers 0 0 1 1 true alice",
            ),
        ] {
            assert_eq!(harmonize_tokens(line), gated, "{line:?}");
            assert!(command_id(&format!("/{line}")).is_some(), "{line:?}");
        }
        // The target-name scan decides in one pass now: a
        // long name, a name outside Java's unquoted charset
        // and a long quoted name still placeholder, while a
        // short quoted name stays on the borrowed line.
        assert_eq!(
            harmonize_tokens("damage averyverylongplayername 2"),
            "damage @s 2"
        );
        assert_eq!(
            harmonize_tokens("damage alice\u{00b2} 2"),
            "damage @s 2"
        );
        assert_eq!(
            harmonize_tokens("damage \"averyverylongplayername\" 2"),
            "damage @s 2"
        );
        assert!(matches!(
            harmonize_tokens("damage \"alice bob\" 2"),
            Cow::Borrowed(_)
        ));
        assert_eq!(command_id("/damage \"Alice Bob\" 2"), Some("damage"));
    }

    #[test]
    fn command_id_plain_fast_path_matches_the_slow_gate() {
        // `command_id` now lets the one `gate_identity` scan
        // settle both the tokenizer-mismatch check and the
        // gate copy on a plain line (identity excludes both
        // quote characters, so the tokenizers cannot disagree
        // there). That must change no result: plain lines gate
        // exactly as before, including the namespace strip and
        // its foreign-namespace refusal, and a plain line the
        // tree rejects still rejects instead of widening.
        assert_eq!(command_id("/damage alice 2 fall"), Some("damage"));
        assert_eq!(
            command_id("/loot give alice loot chests/simple_dungeon"),
            Some("loot.loot")
        );
        assert_eq!(
            command_id("  /minecraft:damage alice 2 fall  "),
            Some("damage")
        );
        assert_eq!(command_id("/foo:damage alice 2 fall"), None);
        assert_eq!(command_id("/damage alice 2 boguscause"), None);
        assert_eq!(command_id("/"), None);
        assert_eq!(command_id(""), None);
        // Non-plain lines still take the mismatch check plus
        // the rewriting gate: case, tabs, double spaces,
        // selectors and quoted names gate as before, a quoted
        // mismatch still fails, the rejoined SNBT tail still
        // passes, and malformed shapes still fail instead of
        // reaching a handler through the fast path.
        assert_eq!(command_id("/DAMAGE Alice 2 FALL"), Some("damage"));
        assert_eq!(command_id("/damage\talice\t2\tfall"), Some("damage"));
        assert_eq!(command_id("/damage  alice 2 fall"), Some("damage"));
        assert_eq!(command_id("/damage @e[type=zombie] 2"), Some("damage"));
        assert_eq!(command_id("/damage \"Alice Bob\" 2"), Some("damage"));
        assert_eq!(command_id("/damage 'Alice Bob' 2"), None);
        assert_eq!(command_id("/damage Al\"ice 2"), None);
        assert_eq!(
            command_id("/loot give alice loot {name:'a] b'}"),
            Some("loot.loot")
        );
        assert_eq!(command_id("/stopsound \"alice"), None);
        assert_eq!(command_id("/loot give alice loot {pools:[]"), None);
        assert_eq!(command_id("/ride alice mount @e[type=zombie"), None);
    }

    #[test]
    fn harmonize_scans_only_the_anchored_depth() {
        // `harmonize_tokens` now tokenizes only as far as the
        // matched branch reads (for `loot`, stopping at the
        // source keyword and extending only for that
        // keyword's tail), so a long inline SNBT or junk tail
        // is never walked. That must change no placeholder:
        // the shallow branches still placeholder their
        // anchored tokens and borrow when none is needed, the
        // count-shifted loot source and its fish/kill tails
        // still extend to the deepest anchored positions, and
        // an unknown command borrows unscanned.
        assert!(matches!(
            harmonize_tokens("loot give alice loot {pools:[{rolls:1}]}"),
            std::borrow::Cow::Borrowed(_)
        ));
        assert_eq!(
            harmonize_tokens("loot give alice fish chests/x +1 64 0"),
            "loot give alice fish chests/x 0 64 0"
        );
        assert_eq!(
            harmonize_tokens(
                "loot replace block 0 64 0 slot 1 fish chests/x +1 64 0"
            ),
            "loot replace block 0 64 0 slot 1 fish chests/x 0 64 0"
        );
        assert_eq!(
            harmonize_tokens(
                "loot replace entity alice slot kill averyverylongplayername"
            ),
            "loot replace entity alice slot kill @s"
        );
        assert_eq!(
            harmonize_tokens(
                "particle heart 0 64 0 0 0 0 1 1 force averyverylongplayername"
            ),
            "particle heart 0 64 0 0 0 0 1 1 force @s"
        );
        assert_eq!(
            harmonize_tokens("stopsound averyverylongplayername random.pop"),
            "stopsound @s random.pop"
        );
        assert!(matches!(
            harmonize_tokens("tellraw alice {text:\"hi there\"}"),
            std::borrow::Cow::Borrowed(_)
        ));
        assert_eq!(
            command_id("/loot give alice loot {name:'a b'}"),
            Some("loot.loot")
        );
    }

    #[test]
    fn registering_twice_merges_instead_of_duplicating() {
        let mut d = tree();
        let nodes = d.nodes.len();
        let roots = d.nodes[0].children.len();
        register(&mut d, 0);
        assert_eq!(d.nodes.len(), nodes);
        assert_eq!(d.nodes[0].children.len(), roots);
    }
}
