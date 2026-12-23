//! The `/compute`, `/data` and `/tag` command trees (DataCommands,
//! TagCommand, and the LootContextSources compute source).
//!
//! Bedrock status (honest, not a PASS claim): the Bedrock production
//! dispatcher in `src/commands.rs` gates `/data` and `/tag` through
//! [`command_id`] — a line this tree does not parse to an executable
//! `data.*`/`tag.*` id is rejected with a usage error before the local
//! semantic handlers run, and the handlers' duplicate shape validation
//! (arity/action/target-kind checks) was deleted in the same change, so
//! this tree is the single owner of those commands' syntax. The gate
//! harmonizes the Bedrock surface the dispatcher/handler already accept
//! (case-insensitive literals, tab separators, Bedrock-only selector
//! options such as `family=`/`hasitem=` and `@initiator`, whose
//! internals stay owned by the selector resolver, tag names and
//! storage ids as single Bedrock string tokens, plain target names
//! over Java's 16-unit player-name cap or holding characters its
//! unquoted string rejects (the handler resolves Bedrock names
//! however long, the same placeholder `vanilla::bedrock_command_id`
//! uses), path keys holding bracket/brace, dot-edge or other
//! characters outside Java's unquoted charset merge can create
//! (`{"a]b":1}`, `{"a:b":1}`) but the tree's path reader
//! stops at, float block
//! coordinates the handler floors, and Bedrock numeric spellings
//! Brigadier's reader cannot read (`+5` integers, `1e2`/`+2.5`/
//! `2.5f` scales, `~+1` coordinates — placeholdered only where the
//! `args::bedrock_*` owner the handler converts through accepts
//! them inside the tree node's range) before parsing; the
//! registered tree itself is the unmodified Java shape. One
//! tokenization mismatch is rejected outright instead of
//! harmonized: whitespace the gate and the production tokenizer
//! (double quotes and bracket depth only) disagree on splitting —
//! the tree reads `'my tag'` as one string argument but the
//! handler would see two tokens and silently store `'my` (or
//! shift the `/tag` action), and conversely a mid-word double
//! quote (`tag Al"ice list`) or a bracket inside a single-quoted
//! segment (`@e[name='a[b c'] list`) merges the following tokens
//! for the handler while the gate still sees them separate, so
//! the handler's token indices shift under a line the gate
//! accepted — except in the `/data merge`/`modify ... value`
//! NBT tail, which the handler rejoins, and there only where
//! the rejoin reconstructs the exact text: a whitespace run, a
//! tab or other non-space whitespace inside a single-quoted
//! bare `modify ... value` string would collapse to the one
//! space the handler joins its tokens with, silently changing
//! the stored string, so it is rejected too (whitespace inside
//! a compound/list stays in one production token at bracket
//! depth and is preserved exactly). A quoted
//! token the handler would store or compare verbatim (a `/tag`
//! name, a target player name, a `/data get|remove|modify` target
//! or modify-source path key — the production tokenizer keeps
//! the quotes and the handlers never unquote, so
//! `data get storage a:b "x"` would
//! silently report `None` for an existing `x`, and a quoted
//! target `"Alice"` never matches the resolver's verbatim
//! exact/prefix name compare) is likewise rejected
//! outright instead of storing the quotes as part of the name/key,
//! the same split `tree_extra` uses for verbatim-storing handlers;
//! the registered tree still parses the quoted Java forms. The local
//! handlers still own semantics (entity/storage resolution and the
//! resulting effects), and AvailableCommands still comes from the local
//! Bedrock table. The top-level `/compute` nodes remain not live: their
//! `"compute"` execution id has no handler or context-provider registry
//! anywhere in the workspace, so `/compute` is not dispatched in
//! production. Build/tests on a snapshot, supervisor confirmation and
//! phone verification are still owed before any PASS claim.
//!
//! Visibility audit (grep `src/` + `crates/`): the only `pub` surface
//! is [`command_id`], whose production callers are the `/tag` and
//! `/data` arms in `src/commands.rs`, so it cannot be demoted without
//! breaking that gate; `register` is already `pub(crate)` for its
//! `vanilla.rs` tree-assembly caller (and `command_id` itself), and
//! every other item here is private. No vendored-only `pub` surface
//! remains to demote.
use super::{
    Dispatcher,
    args::ArgType,
    vanilla::{ENTITIES, GAMEMASTERS},
};

const ENTITY: ArgType = ArgType::Entity {
    single: true,
    players: false,
};

/// `ArgProvider.wrap` for each of entity, block and storage: calls `then`
/// with the node holding the provider's argument.
fn providers(
    d: &mut Dispatcher,
    parent: usize,
    role: &str,
    mut then: impl FnMut(&mut Dispatcher, usize),
) {
    let e = d.literal(parent, "entity");
    let a = d.argument(e, role, ENTITY);
    then(d, a);
    let b = d.literal(parent, "block");
    let a = d.argument(b, &format!("{role}Pos"), ArgType::BlockPos);
    then(d, a);
    let s = d.literal(parent, "storage");
    let a = d.argument(s, role, ArgType::Id("storages"));
    then(d, a);
}

/// LootContextSources.addContextSources: `default`, `block <computePos>`
/// and `entity <computeTarget>`, each completed by `then`.
fn context_sources(
    d: &mut Dispatcher,
    node: usize,
    then: &mut dyn FnMut(&mut Dispatcher, usize),
) {
    let default = d.literal(node, "default");
    then(d, default);
    let block = d.literal(node, "block");
    let pos = d.argument(block, "computePos", ArgType::BlockPos);
    then(d, pos);
    let entity = d.literal(node, "entity");
    let target = d.argument(entity, "computeTarget", ENTITY);
    then(d, target);
}

/// The gate copy of a production line, harmonized to the Bedrock
/// surface the dispatcher and handlers already accept but the Java
/// tree would wrongly reject: literals are case-insensitive in
/// Bedrock dispatch (`/TAG @s ADD foo`, `/data GET ...`), any
/// whitespace separates tokens (the Bedrock tokenizer splits on tabs
/// too), and selector internals are owned by the Bedrock selector
/// resolver — Bedrock-only options (`family=`, `hasitem=`, `c=`,
/// `r=`) and `@initiator` have no Java selector form, so a selector
/// token is replaced by the `@s` placeholder (valid in both the
/// single-entity and multi-entity positions of this tree) and only
/// the command shape around it is gated here, the same split
/// `vanilla::bedrock_command_id` uses. Quoted text (tag names, NBT
/// strings) is copied verbatim; semantics still see the original
/// line, so lower-casing the copy cannot change an effect. A
/// malformed selector (unbalanced or mismatched brackets, or an
/// unterminated quote inside its options) returns `None`: the `@s`
/// placeholder must never hide that malformation from the tree,
/// or e.g. `data get entity @e[family=mob` would gate as the
/// valid `data get entity @s`.
/// Lazy [`gate_line`] output: while every emitted character is
/// the input character at the same byte position, the output is
/// just that borrowed prefix of the line and nothing allocates.
/// The first real change (an upper-case literal, a tab or space
/// run, a selector placeholder other than a bare `@s`) copies
/// the prefix into an owned `String` once and appends from
/// there. `prev` is the last emitted character — the only part
/// of the output the scan ever inspected (`is_empty` /
/// `ends_with`), so it is tracked instead of re-read.
struct GateOut<'a> {
    line: &'a str,
    owned: Option<String>,
    borrowed: usize,
    prev: Option<char>,
}

impl<'a> GateOut<'a> {
    fn new(line: &'a str) -> Self {
        Self {
            line,
            owned: None,
            borrowed: 0,
            prev: None,
        }
    }

    fn materialize(&mut self) {
        if self.owned.is_none() {
            let mut out = String::with_capacity(self.line.len());
            out.push_str(&self.line[..self.borrowed]);
            self.owned = Some(out);
        }
    }

    /// Emit `ch`, which is `line[at..]`'s first character.
    fn verbatim(&mut self, at: usize, ch: char) {
        if let Some(out) = &mut self.owned {
            out.push(ch);
        } else if at == self.borrowed {
            self.borrowed += ch.len_utf8();
        } else {
            // A gap before this character (a collapsed space run,
            // stripped leading whitespace): the output is no
            // longer a prefix of the line.
            self.materialize();
            self.owned.as_mut().expect("materialized").push(ch);
        }
        self.prev = Some(ch);
    }

    /// Emit a character that differs from the input at this
    /// position (lower-cased, or a space for other whitespace).
    fn transformed(&mut self, ch: char) {
        self.materialize();
        self.owned.as_mut().expect("materialized").push(ch);
        self.prev = Some(ch);
    }

    fn transformed_str(&mut self, text: &str) {
        self.materialize();
        self.owned.as_mut().expect("materialized").push_str(text);
        self.prev = text.chars().next_back();
    }

    fn finish(self) -> std::borrow::Cow<'a, str> {
        match self.owned {
            Some(out) => std::borrow::Cow::Owned(out),
            // Trailing whitespace is never emitted, so the
            // borrowed output may be a strict prefix.
            None => std::borrow::Cow::Borrowed(&self.line[..self.borrowed]),
        }
    }
}

fn gate_line(line: &str) -> Option<std::borrow::Cow<'_, str>> {
    // Iterator scan, no `Vec<char>` copy of the line and no
    // allocated selector-kind string: this gate runs on every
    // production `/data`/`/tag` dispatch, so the old collect
    // (4 bytes per char, plus two allocations per selector kind)
    // was pure per-call overhead. The selector-kind lookahead
    // clones the iterator (a pair of slice pointers) instead of
    // indexing a collected copy. The output itself borrows the
    // line when it is already in gate form (the common
    // `tag @s add foo` / `data get storage a:b x`), the same
    // split `harmonize_tokens` already uses — a `String` copy
    // per dispatch was the remaining per-call allocation.
    let mut chars = line.char_indices().peekable();
    let mut out = GateOut::new(line);
    let mut quote: Option<char> = None;
    let mut escaped = false;
    let mut pending_space: Option<(usize, char)> = None;
    while let Some((at, ch)) = chars.next() {
        if let Some(q) = quote {
            out.verbatim(at, ch);
            if escaped {
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else if ch == q {
                quote = None;
            }
            continue;
        }
        if ch.is_whitespace() {
            // Keep only the run's first whitespace: a lone plain
            // space stays verbatim (borrowed), anything else is
            // a change the lazy output materializes on.
            if pending_space.is_none() {
                pending_space = Some((at, ch));
            }
            continue;
        }
        if let Some((space_at, space_ch)) = pending_space.take()
            && out.prev.is_some()
        {
            if space_ch == ' ' {
                out.verbatim(space_at, ' ');
            } else {
                out.transformed(' ');
            }
        }
        let token_start = matches!(out.prev, None | Some(' '));
        // A selector token: `@` + kind word + optional balanced
        // `[...]` options (quotes inside may hold brackets/spaces).
        // Only the kinds the production resolver knows are replaced;
        // an unknown word (`@foo`, `@sfoo`) is copied through so the
        // tree rejects it instead of the placeholder silently
        // widening it to `@s`. The kind is matched case-insensitively
        // in a fixed 9-byte buffer (`initiator` is the longest known
        // kind); a longer alphabetic run is unknown by length alone.
        if ch == '@' && token_start {
            let mut kind = [0u8; 9];
            let mut kind_len = 0usize;
            for (_, c) in chars.clone() {
                if !c.is_ascii_alphabetic() {
                    break;
                }
                if kind_len == kind.len() {
                    // One letter past the longest known kind is
                    // already unknown by length alone; stop the
                    // lookahead instead of scanning the rest of a
                    // long alphabetic run only to rescan it as
                    // ordinary characters below.
                    kind_len += 1;
                    break;
                }
                kind[kind_len] = c.to_ascii_lowercase() as u8;
                kind_len += 1;
            }
            let known = kind_len <= kind.len()
                && [
                    b"a".as_slice(),
                    b"e".as_slice(),
                    b"n".as_slice(),
                    b"p".as_slice(),
                    b"r".as_slice(),
                    b"s".as_slice(),
                    b"initiator".as_slice(),
                ]
                .contains(&&kind[..kind_len]);
            if known {
                for _ in 0..kind_len {
                    chars.next();
                }
                // A bare lower-case `@s` placeholders to itself:
                // emit it verbatim so the line stays borrowed.
                let bare_self =
                    kind_len == 1 && line.as_bytes().get(at + 1) == Some(&b's');
                let has_options = matches!(chars.peek(), Some((_, '[')));
                if has_options {
                    // Bracket stack on the stack: selector options
                    // nest a level or two (`hasitem={...}`), so a
                    // heap `Vec` per bracketed selector was pure
                    // overhead; only deeper nesting spills.
                    let mut stack = [0u8; 16];
                    let mut stack_len = 0usize;
                    let mut spill: Vec<u8> = Vec::new();
                    let mut inner_quote: Option<char> = None;
                    let mut inner_escaped = false;
                    while let Some((_, c)) = chars.next() {
                        if let Some(q) = inner_quote {
                            if inner_escaped {
                                inner_escaped = false;
                            } else if c == '\\' {
                                inner_escaped = true;
                            } else if c == q {
                                inner_quote = None;
                            }
                        } else if c == '"' || c == '\'' {
                            inner_quote = Some(c);
                        } else if c == '[' || c == '{' {
                            if stack_len < stack.len() {
                                stack[stack_len] = c as u8;
                                stack_len += 1;
                            } else {
                                spill.push(c as u8);
                            }
                        } else if c == ']' || c == '}' {
                            let opener = if c == ']' { b'[' } else { b'{' };
                            let popped = match spill.pop() {
                                Some(open) => Some(open),
                                None if stack_len > 0 => {
                                    stack_len -= 1;
                                    Some(stack[stack_len])
                                }
                                None => None,
                            };
                            if popped != Some(opener) {
                                return None;
                            }
                            if stack_len == 0 && spill.is_empty() {
                                break;
                            }
                        }
                    }
                    if stack_len != 0 || !spill.is_empty() || inner_quote.is_some() {
                        return None;
                    }
                }
                if bare_self && !has_options {
                    out.verbatim(at, '@');
                    out.verbatim(at + 1, 's');
                } else {
                    out.transformed_str("@s");
                }
                continue;
            }
        }
        // A quote opens only where a string can start (token start or
        // after an NBT/selector separator), so an apostrophe inside a
        // word (`don't`) stays a word character.
        if (ch == '"' || ch == '\'')
            && (token_start
                || matches!(out.prev, Some(':' | '{' | '[' | ',' | '=' | '.')))
        {
            quote = Some(ch);
            out.verbatim(at, ch);
        } else if ch.to_ascii_lowercase() == ch {
            out.verbatim(at, ch);
        } else {
            out.transformed(ch.to_ascii_lowercase());
        }
    }
    Some(out.finish())
}

/// Token spans of a gate line, held on the stack: the gate runs
/// on every production `/data`/`/tag` dispatch, and
/// [`harmonize_tokens`] only ever anchors placeholders at fixed
/// token positions (the furthest is the `end` of a
/// `data modify block … insert … string block …` line, index
/// 16), so a heap `Vec` per call was pure overhead. Spans past
/// the buffer are counted but not stored — `len` stays exact
/// for the shape checks, and the tree still parses the whole
/// line, so trailing junk past the buffer still rejects there.
struct TokenSpans {
    buf: [(usize, usize); 24],
    stored: usize,
    len: usize,
}

impl TokenSpans {
    fn push(&mut self, span: (usize, usize)) {
        if self.stored < self.buf.len() {
            self.buf[self.stored] = span;
            self.stored += 1;
        }
        self.len += 1;
    }

    fn get(&self, i: usize) -> Option<&(usize, usize)> {
        self.buf.get(i).filter(|_| i < self.stored)
    }

    fn len(&self) -> usize {
        self.len
    }
}

/// Split on spaces outside quotes and `[]`/`{}` depth, mirroring
/// the production tokenizer (a quote opens only where a string
/// can start, as in [`gate_line`], and depth saturates at zero:
/// an unmatched closer in a plain token such as the storage id
/// `a]` must not merge the rest of the line into that token's
/// span, or the id placeholder would swallow the `/data merge`
/// NBT tail and reject a line the handler runs).
fn token_spans(line: &str) -> TokenSpans {
    let mut spans = TokenSpans {
        buf: [(0, 0); 24],
        stored: 0,
        len: 0,
    };
    let mut start: Option<usize> = None;
    let mut quote: Option<char> = None;
    let mut escaped = false;
    let mut depth = 0i32;
    let mut prev: Option<char> = None;
    for (i, ch) in line.char_indices() {
        if start.is_none() && ch != ' ' {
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
            && matches!(prev, None | Some(' ' | ':' | '{' | '[' | ',' | '=' | '.'))
        {
            quote = Some(ch);
        } else if ch == '[' || ch == '{' {
            depth += 1;
        } else if ch == ']' || ch == '}' {
            depth = (depth - 1).max(0);
        } else if ch == ' ' && depth == 0 {
            if let Some(s) = start.take() {
                spans.push((s, i));
            }
        }
        prev = Some(ch);
    }
    if let Some(s) = start {
        spans.push((s, line.len()));
    }
    spans
}

/// Placeholder replacements for [`harmonize_tokens`], held on
/// the stack: the anchored positions number at most eleven (a
/// block-target `data modify … insert … string block …` line:
/// three target coordinates, target path, insert index, three
/// source coordinates, source path, string start and end), so
/// the heap `Vec` this replaces allocated on every dispatch
/// whose line needed any placeholder at all — a storage id
/// other than the literal `a:b`, plain block coordinates, and
/// the like. Pushes arrive in token order in every branch
/// (target, then path, then source, then start/end), so the
/// entries are already byte-ordered and need no sort; entries
/// past the buffer spill to a `Vec` that stays unallocated
/// unless a future anchor set outgrows the buffer, and spill
/// entries still follow the buffered ones in push order, so
/// no replacement is ever dropped or reordered.
struct Replacements {
    buf: [(usize, usize, &'static str); 16],
    len: usize,
    spill: Vec<(usize, usize, &'static str)>,
}

impl Replacements {
    fn new() -> Self {
        Self {
            buf: [(0, 0, ""); 16],
            len: 0,
            spill: Vec::new(),
        }
    }

    fn push(&mut self, entry: (usize, usize, &'static str)) {
        if self.len < self.buf.len() {
            self.buf[self.len] = entry;
            self.len += 1;
        } else {
            self.spill.push(entry);
        }
    }

    fn is_empty(&self) -> bool {
        self.len == 0 && self.spill.is_empty()
    }

    fn iter(&self) -> impl Iterator<Item = (usize, usize, &'static str)> + '_ {
        self.buf[..self.len]
            .iter()
            .copied()
            .chain(self.spill.iter().copied())
    }
}

/// Whether a block-coordinate token is already in the exact form
/// the tree's BlockPos reader consumes whole: an absolute i32
/// (`-3`, `007`), a bare `~`/`^`, or `~`/`^` plus a plain decimal
/// (`~1.5`, `^-2.5`, `~.5`, `~5.`) — the reader's number text is
/// digits, `.` and `-` only, read as an int absolute and as a
/// double after `~`/`^`. Such a token needs no placeholder: the
/// tree accepts it in place, in its own class, exactly as it
/// accepted the class placeholder, so the common
/// `data get block 10 64 -3` line borrows instead of rebuilding
/// an owned copy with `0 0 0`, and no `bedrock_coord` parse is
/// paid for it. Anything else (`10.5`, `+64`, `~+1`, `~2.5f`,
/// past-i32 absolutes, non-ASCII digits) is not decided here:
/// it falls through to the `bedrock_coord` owner in
/// [`harmonize_tokens`], which placeholders it or leaves it for
/// the tree to reject, exactly as before.
fn tree_form_coord(token: &str) -> bool {
    let bytes = token.as_bytes();
    let (relative, rest) = match bytes.first() {
        Some(b'~' | b'^') => (true, &bytes[1..]),
        _ => (false, bytes),
    };
    let (negative, digits) = match rest.first() {
        Some(b'-') => (true, &rest[1..]),
        _ => (false, rest),
    };
    if relative {
        if rest.is_empty() {
            return true;
        }
        let mut seen_digit = false;
        let mut seen_dot = false;
        for &b in digits {
            match b {
                b'0'..=b'9' => seen_digit = true,
                b'.' if !seen_dot => seen_dot = true,
                _ => return false,
            }
        }
        seen_digit
    } else {
        if digits.is_empty() {
            return false;
        }
        let limit: u64 = if negative { 2_147_483_648 } else { 2_147_483_647 };
        let mut value: u64 = 0;
        for &b in digits {
            if !b.is_ascii_digit() {
                return false;
            }
            value = value * 10 + u64::from(b - b'0');
            if value > limit {
                return false;
            }
        }
        true
    }
}

/// Whether an integer argument token is already in the exact
/// form the tree's Integer reader consumes whole: an absolute
/// i32, which is exactly [`tree_form_coord`]'s absolute form.
/// Such a token needs no placeholder and no `bedrock_int`
/// parse: placeholdering a plain insert index or string
/// start/end (`insert 5`, `... x 1 3`) to `0` forced an owned
/// rebuild of a line the tree already accepts as written, the
/// same overhead [`tree_form_coord`] removed for coordinates.
/// Anything else (`+5`, non-ASCII digits, past-i32 absolutes)
/// falls through to the `bedrock_int` owner in
/// [`harmonize_tokens`], which placeholders it or leaves it
/// for the tree to reject, exactly as before.
fn tree_form_int(token: &str) -> bool {
    !matches!(token.as_bytes().first(), Some(b'~' | b'^')) && tree_form_coord(token)
}

/// Whether a scale token is already in a plain decimal form
/// the tree's Double/Float reader consumes whole: an optional
/// `-`, digits, and an optional fraction with digits on both
/// sides of the dot (`2`, `-2.5`, `007.500`). Such a token
/// needs no placeholder and no `bedrock_double`/`bedrock_float`
/// parse: placeholdering a plain `data get ... x 2.5` scale to
/// `1` forced an owned rebuild of a line the tree already
/// accepts as written. No range check is needed here: the
/// only verdict this changes is a token the `bedrock_*` owner
/// accepts inside the node range, whose plain-decimal value
/// the tree parses identically; a plain decimal past the node
/// range was already left verbatim for the tree to reject
/// when the owner refused it. Anything else (`+2.5`, `1e2`,
/// `2.5f`, `.5`, `5.`) falls through to the owner in
/// [`harmonize_tokens`], which placeholders it or leaves it
/// for the tree to reject, exactly as before.
fn tree_form_decimal(token: &str) -> bool {
    let bytes = token.as_bytes();
    let mut i = usize::from(bytes.first() == Some(&b'-'));
    let int_start = i;
    while i < bytes.len() && bytes[i].is_ascii_digit() {
        i += 1;
    }
    if i == int_start {
        return false;
    }
    if i < bytes.len() && bytes[i] == b'.' {
        i += 1;
        let frac_start = i;
        while i < bytes.len() && bytes[i].is_ascii_digit() {
            i += 1;
        }
        if i == frac_start {
            return false;
        }
    }
    i == bytes.len()
}

/// Placeholder harmonization for the Bedrock tokens the handlers take
/// as single string/coordinate arguments but the Java argument types
/// would wrongly reject: a `/tag` name is a Bedrock string token
/// (`my:tag`, `don't`), a storage id is whatever single token the
/// handler keys on, a plain target name may exceed Java's 16-unit
/// player-name cap or hold characters its unquoted string rejects,
/// and block coordinates may be floats the handler
/// floors (`10.5`, `~1.5`, `1e2`). Only the anchored token positions
/// are replaced, quoted tokens are left for the tree, and the tree
/// still gates the whole shape around them, so an invalid line stays
/// invalid. Semantics see the original line, never the placeholders.
/// `None` rejects a quoted token a handler would store or
/// compare verbatim (see the module header). The result borrows
/// the line when no token actually changes: this runs on every
/// production `/data`/`/tag` dispatch, and the common line
/// (`tag @s add foo`, `data get storage a:b x`) needed no
/// placeholder, yet still paid a full copy — or a rebuild
/// replacing a token with its own placeholder text (`a:b`).
fn harmonize_tokens(line: &str) -> Option<std::borrow::Cow<'_, str>> {
    use super::args::{bedrock_coord, bedrock_double, bedrock_float, bedrock_int};
    let spans = token_spans(line);
    let tok = |i: usize| spans.get(i).map(|&(s, e)| &line[s..e]);
    let mut replace = Replacements::new();
    let placeholder = |i: usize,
                       text: &'static str,
                       replace: &mut Replacements| {
        if let Some(&(s, e)) = spans.get(i)
            && &line[s..e] != text
        {
            replace.push((s, e, text));
        }
    };
    // Numeric placeholders are gated by the same `args::bedrock_*`
    // owners the handlers convert through (the split
    // `tree_world::harmonize_tokens` uses), never a local re-parse:
    // spellings Brigadier's reader cannot read (`+5`, `1e2`, `2.5f`,
    // `0x1.8p1`, non-ASCII integer digits) placeholder only when
    // the owner accepts them inside the tree node's range, so the
    // gate neither rejects a live form nor admits one past the
    // node (a compute float scale of `1e100` stays rejected, as
    // its plain spelling is). Non-finite spellings never resolve
    // through the owners, so they never placeholder.
    // A token already in tree form ([`tree_form_int`] /
    // [`tree_form_decimal`]) is left verbatim, with no owner
    // parse: placeholdering a plain `insert 5` index or a
    // plain `2.5` scale forced an owned rebuild of a line the
    // tree already accepts as written, exactly as with the
    // block coordinates below.
    let int_arg = |i: usize, replace: &mut Replacements| {
        if tok(i).is_some_and(|t| {
            !tree_form_int(t) && bedrock_int(t, i32::MIN, i32::MAX).is_some()
        }) {
            placeholder(i, "0", replace);
        }
    };
    // `data get`'s scale is a Double node; `compute`'s is a Float
    // node, so each placeholders under its own owner's range.
    let scale_double = |i: usize, replace: &mut Replacements| {
        if tok(i).is_some_and(|t| {
            !tree_form_decimal(t) && bedrock_double(t, f64::MIN, f64::MAX).is_some()
        }) {
            placeholder(i, "1", replace);
        }
    };
    let scale_float = |i: usize, replace: &mut Replacements| {
        if tok(i).is_some_and(|t| {
            !tree_form_decimal(t) && bedrock_float(t, f32::MIN, f32::MAX).is_some()
        }) {
            placeholder(i, "1", replace);
        }
    };
    // Block coordinates the handler floors through `bedrock_coord`
    // (floats, `+`-signed and past-i32 absolutes included, which
    // BlockPos rejects). A token already in tree form
    // ([`tree_form_coord`]) is left verbatim — placeholdering
    // `10 64 -3` to `0 0 0` forced an owned rebuild of a line
    // the tree already accepts as written. The placeholder keeps
    // the token's class (`^`/`~`/absolute), so a mixed
    // `^1.5 ~ ~` line still rejects in the tree exactly as
    // `pos_args_anchor` refuses it, instead of being flattened
    // to `~ ~ ~`.
    let coords = |first: usize, replace: &mut Replacements| {
        for i in first..first + 3 {
            if let Some(t) = tok(i)
                && !tree_form_coord(t)
                && bedrock_coord(t, 0.0).is_some()
            {
                let text = match t.as_bytes().first() {
                    Some(b'^') => "^",
                    Some(b'~') => "~",
                    _ => "0",
                };
                placeholder(i, text, replace);
            }
        }
    };
    // A plain target name the handler resolves (exact/prefix match,
    // however long) but the Java entity argument rejects: over its
    // 16-UTF-16-unit player-name cap, or holding a character its
    // unquoted string rejects (`don't`, `alice:bob`, a supplementary
    // letter). Placeholdered with `@s` (valid in both the single-
    // and multi-entity positions of this tree), the same split
    // `vanilla::bedrock_command_id` uses for its targets. Selector
    // tokens are already `@s` from `gate_line`, and an unknown
    // `@word` is never placeholdered, so the tree still rejects it.
    // A quoted target returns `true`: the production resolver
    // compares the token verbatim, quotes included, against player
    // names, so `"Alice"` (however long) can never match and the
    // gate must not claim the shape valid — the same verbatim
    // split as a quoted `/tag` name or path key above.
    let target_name = |i: usize, replace: &mut Replacements| -> bool {
        let Some(name) = tok(i) else { return false };
        if name.starts_with(['"', '\'']) {
            return true;
        }
        if name.starts_with('@') {
            return false;
        }
        // One pass, stopping at the first trigger: the old form
        // counted UTF-16 units over the whole name and then
        // rescanned it for the charset, although either trigger
        // alone already decides the placeholder.
        let mut units = 0usize;
        let mut needs = false;
        for ch in name.chars() {
            units += ch.len_utf16();
            if units > 16 || !super::Reader::is_allowed_in_unquoted(ch) {
                needs = true;
                break;
            }
        }
        if needs {
            placeholder(i, "@s", replace);
        }
        false
    };
    // A get/remove/modify path (or modify sourcePath) token: a quote
    // that opens a quoted segment (token start, or after a path/NBT
    // separator) returns `true` — the handler compares the token
    // verbatim, quotes included, so `"x"`/`x.'y'` would silently
    // miss the existing unquoted key. A quote inside a name segment
    // (`don't`, creatable by merge as `{"don't":1}`) is a verbatim
    // key character the handler compares exactly, the same form
    // the tag/target/storage placeholders above already accept;
    // only the tree's path reader stops at it, so the anchored
    // token placeholders instead of rejecting a live key. The same
    // holds for the other characters that reader stops at or
    // reinterprets: a bracket/brace key merge can create
    // (`{"a]b":1}`, `{"a[foo]":1}`), a dot-edge key (`.a`,
    // `a.`, `a..b`), and any other character outside Java's
    // unquoted charset (`{"a:b":1}`, `{"a@b":1}`, a supplementary
    // letter — the same single-owner `Reader::is_allowed_in_unquoted`
    // check the tag/target placeholders use, which this scan
    // previously omitted, so such a live key was gate-rejected)
    // are single verbatim handler tokens, but the path reader
    // rejects them (unmatched closer, non-integer index, empty
    // node, stopped word), so they placeholder too; a well-formed
    // index/compound path (`Items[0]`) placeholdering to the same
    // single path node changes nothing around it. A tree-form
    // path (`Health`, `x.y`, `a+b`) holds only allowed characters
    // and stays verbatim, so the common line still borrows.
    let path_arg = |i: usize, replace: &mut Replacements| -> bool {
        let Some(path) = tok(i) else { return false };
        let mut prev: Option<char> = None;
        // The `..` empty-node check folds into the scan below
        // (adjacent dots) instead of a separate `contains` pass
        // over the token before it.
        let mut verbatim_key = path.starts_with('.') || path.ends_with('.');
        for ch in path.chars() {
            if ch == '.' && prev == Some('.') {
                verbatim_key = true;
            }
            if ch == '"' || ch == '\'' {
                if prev.is_none_or(|p| matches!(p, '.' | '{' | '[' | ',' | ':' | '=')) {
                    return true;
                }
                verbatim_key = true;
            } else if matches!(ch, '[' | ']' | '{' | '}')
                || !super::Reader::is_allowed_in_unquoted(ch)
            {
                verbatim_key = true;
            }
            prev = Some(ch);
        }
        if verbatim_key {
            placeholder(i, "x", replace);
        }
        false
    };
    match tok(0) {
        Some("tag") => {
            if matches!(tok(2), Some("add" | "remove" | "list"))
                && target_name(1, &mut replace)
            {
                return None;
            }
            // tag <targets> add|remove <name>: exactly four tokens,
            // so trailing junk still rejects in the tree.
            if spans.len() == 4 && matches!(tok(2), Some("add" | "remove")) {
                if let Some(name) = tok(3) {
                    // Quoted name: the handler stores the token
                    // verbatim, quotes included (see module header).
                    if name.starts_with(['"', '\'']) {
                        return None;
                    }
                    // Brigadier's unquoted charset is BMP-only
                    // (`char_is_letter_or_digit` via the single-owner
                    // `Reader::is_allowed_in_unquoted`), so a
                    // supplementary letter the Bedrock handler accepts
                    // as a plain string token still needs the
                    // placeholder. Rust `is_alphanumeric` is not that
                    // set: it also takes No/Nl numbers (\u{00B2},
                    // \u{2167}) and Other_Alphabetic marks
                    // (\u{093E}), which the tree's word argument
                    // stops at, so such a tag name was gate-rejected
                    // instead of placeholdered.
                    let java_word = name
                        .chars()
                        .all(super::Reader::is_allowed_in_unquoted);
                    if !java_word && !name.starts_with(['"', '\'']) {
                        placeholder(3, "tagname", &mut replace);
                    }
                }
            }
        }
        Some("data") if matches!(tok(1), Some("get" | "merge" | "remove" | "modify")) => {
            let width = match tok(2) {
                Some("storage") => {
                    if tok(3).is_some_and(|t| !t.starts_with(['"', '\''])) {
                        placeholder(3, "a:b", &mut replace);
                    }
                    1
                }
                Some("block") => {
                    coords(3, &mut replace);
                    3
                }
                Some("entity") => {
                    if target_name(3, &mut replace) {
                        return None;
                    }
                    1
                }
                _ => 1,
            };
            // A quoted path key in get/remove/modify would be
            // stored or compared verbatim, quotes included (see
            // module header): modify-storage would create the
            // quoted key, get-storage would silently report `None`
            // for the unquoted key that exists. Merge has no path
            // (its NBT keys are unquoted by the SNBT owner).
            if matches!(tok(1), Some("get" | "remove" | "modify"))
                && path_arg(3 + width, &mut replace)
            {
                return None;
            }
            if tok(1) == Some("get") {
                // <target> <path> <scale>
                scale_double(3 + width + 1, &mut replace);
            }
            if tok(1) == Some("modify") {
                // <target> <path> (insert <index>|prepend|append|set|
                // merge) <source...>: anchor the source literal.
                let path = 3 + width;
                let source = if tok(path + 1) == Some("insert") {
                    // insert <index> <source...>
                    int_arg(path + 2, &mut replace);
                    path + 3
                } else {
                    path + 2
                };
                match tok(source) {
                    Some(kind @ ("from" | "string")) => {
                        let source_width = match tok(source + 1) {
                            Some("storage") => {
                                if tok(source + 2)
                                    .is_some_and(|t| !t.starts_with(['"', '\'']))
                                {
                                    placeholder(source + 2, "a:b", &mut replace);
                                }
                                1
                            }
                            Some("block") => {
                                coords(source + 2, &mut replace);
                                3
                            }
                            Some("entity") => {
                                if target_name(source + 2, &mut replace) {
                                    return None;
                                }
                                1
                            }
                            _ => 1,
                        };
                        // A quoted sourcePath is compared verbatim,
                        // quotes included, exactly like the target
                        // path above: `... set from storage c:d "y"`
                        // would silently read a nonexistent `"y"`
                        // key instead of the existing `y`, so it
                        // rejects at the gate too.
                        if path_arg(source + 2 + source_width, &mut replace) {
                            return None;
                        }
                        if kind == "string" {
                            // string <target> <sourcePath> [<start>
                            // [<end>]]: start/end sit after the
                            // sourcePath token; junk in either slot
                            // still rejects in the tree.
                            let start = source + 2 + source_width + 1;
                            int_arg(start, &mut replace);
                            int_arg(start + 1, &mut replace);
                        }
                    }
                    Some("compute") if tok(source + 1) == Some("block") => {
                        coords(source + 2, &mut replace)
                    }
                    Some("compute") if tok(source + 1) == Some("entity") => {
                        if target_name(source + 2, &mut replace) {
                            return None;
                        }
                    }
                    _ => {}
                }
            }
        }
        Some("compute") => match tok(1) {
            // Same target/coordinate harmonization as the modify
            // compute source, anchored on the float/integer literal;
            // the float form's optional <scale> gets the same
            // exponent/`+` harmonization as `data get`'s.
            Some("default") if tok(2) == Some("float") => scale_float(4, &mut replace),
            Some("entity") if matches!(tok(3), Some("float" | "integer")) => {
                if target_name(2, &mut replace) {
                    return None;
                }
                if tok(3) == Some("float") {
                    scale_float(5, &mut replace);
                }
            }
            Some("block") if matches!(tok(5), Some("float" | "integer")) => {
                coords(2, &mut replace);
                if tok(5) == Some("float") {
                    scale_float(7, &mut replace);
                }
            }
            _ => {}
        },
        _ => {}
    }
    if replace.is_empty() {
        return Some(std::borrow::Cow::Borrowed(line));
    }
    // Pushes are already in token (hence byte) order; see
    // [`Replacements`].
    let mut out = String::with_capacity(line.len());
    let mut at = 0;
    for (s, e, text) in replace.iter() {
        out.push_str(&line[at..s]);
        out.push_str(text);
        at = e;
    }
    out.push_str(&line[at..]);
    Some(std::borrow::Cow::Owned(out))
}

/// Visit the byte index of every whitespace the gate and the
/// production tokenizer disagree on splitting, in order, until
/// `visit` returns `false`; the scan then stops and returns
/// `false` (a full scan returns `true`). Streaming instead of
/// collecting a `Vec` first: the gate runs on every production
/// `/data`/`/tag` dispatch, and a mismatch the caller rejects
/// on (a whitespace run/tab, or a split before the joined NBT
/// tail) decides the whole line, so scanning and allocating
/// for the rest of a long line after it was pure overhead.
/// The gate (as in [`gate_line`]
/// and [`token_spans`]) opens a quoted segment only where a string
/// can start and counts `[]`/`{}` depth outside it; the production
/// tokenizer (`tokenize_command`) toggles double quotes anywhere,
/// treats single quotes as ordinary characters, and counts depth
/// outside double quotes only. Either direction shifts the
/// handler's token indices under the shape the gate accepted:
/// `'my tag'` is one string argument to the tree but two tokens
/// to the handler (truncated name, shifted `/tag` action), while
/// a mid-word double quote (`tag Al"ice list`,
/// `data merge storage a"b {x:1}`) or a bracket opened inside a
/// single-quoted segment (`@e[name='a[b c'] list`, whose depth
/// never falls back for the tokenizer) merges the following
/// tokens for the handler while the gate sees them separate.
/// Whitespace both keep (inside a synchronized quoted segment or
/// bracket depth, e.g. `{x:'a b'}`, `@e[name="a b"]`) and
/// whitespace both split on are not mismatches. Every mismatch
/// is visited, not just the first, while the caller accepts
/// them: in the rejoined NBT tail a later whitespace run/tab
/// still collapses under the handler's join even when an
/// earlier mismatch reconstructs exactly.
fn scan_tokenizer_mismatches(line: &str, mut visit: impl FnMut(usize) -> bool) -> bool {
    // No quote anywhere: the gate quote never opens and the
    // production double-quote state never toggles, so both
    // bracket depths evolve identically (same openers, same
    // saturating closers) and every whitespace splits, or
    // not, the same way for both tokenizers — there is no
    // mismatch to visit. The common quoteless dispatch
    // (`tag @s add foo`, an unquoted NBT merge however long)
    // therefore skips this per-character state machine for
    // two ASCII `contains` scans; a quoted line pays those
    // scans before the state machine it still needs.
    if !line.contains('\'') && !line.contains('"') {
        return true;
    }
    let mut gate_quote: Option<char> = None;
    let mut gate_escaped = false;
    let mut gate_depth = 0i32;
    let mut prod_double = false;
    let mut prod_escaped = false;
    let mut prod_depth = 0i32;
    let mut prev: Option<char> = None;
    for (i, ch) in line.char_indices() {
        if ch.is_whitespace() {
            let gate_splits = gate_quote.is_none() && gate_depth == 0;
            let prod_splits = !prod_double && prod_depth == 0;
            if gate_splits != prod_splits && !visit(i) {
                return false;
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
    true
}

/// Whether the text before a [`scan_tokenizer_mismatches`] entry already
/// reached the NBT tail the `/data` handler rejoins from its
/// tokens (`merge <target> <nbt>`, `modify <target> <path> <op>
/// value <nbt>`), where a split inside the tail reconstructs
/// instead of shifting the handler's token indices. A split in the
/// target/path/op before the tail never satisfies this: its
/// prefix is too short to hold the tail literal at its anchored
/// position.
fn joined_nbt_tail(prefix: &str) -> bool {
    // Tokenize as the gate does (quotes where a string can start,
    // `[]`/`{}` depth), not `split_whitespace`: a selector holding
    // whitespace (`@e[name="a b"]`, `@e[family=mob, name=x]`) is one
    // production token, and splitting it shifted the anchored
    // `value` position so a reconstructible modify tail was
    // wrongly rejected. Span scan on the stack, no allocation:
    // this runs on every `/data` line whose single-quoted NBT tail
    // mismatches the production tokenizer, and the old scan built
    // a `Vec<String>` lower-casing and copying every character of
    // the prefix, although only the anchored literals (the
    // furthest is `value` at index 9, block target plus `insert`)
    // and the exact token count are ever read — both fit the
    // stack [`TokenSpans`] buffer, whose count stays exact past
    // its stored prefix. Anchored literals compare with
    // `eq_ignore_ascii_case`, the same ASCII folding the old
    // lower-cased copies compared under.
    let mut spans = TokenSpans {
        buf: [(0, 0); 24],
        stored: 0,
        len: 0,
    };
    let mut start: Option<usize> = None;
    let mut quote: Option<char> = None;
    let mut escaped = false;
    let mut depth = 0i32;
    let mut prev: Option<char> = None;
    for (i, ch) in prefix.char_indices() {
        if let Some(q) = quote {
            if start.is_none() {
                start = Some(i);
            }
            if escaped {
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else if ch == q {
                quote = None;
            }
        } else if ch.is_whitespace() && depth == 0 {
            if let Some(s) = start.take() {
                spans.push((s, i));
            }
        } else {
            if start.is_none() {
                start = Some(i);
            }
            if (ch == '"' || ch == '\'')
                && prev.is_none_or(|p| {
                    p.is_whitespace()
                        || matches!(p, ':' | '{' | '[' | ',' | '=' | '.')
                })
            {
                quote = Some(ch);
            } else {
                match ch {
                    '[' | '{' => depth += 1,
                    ']' | '}' => depth = (depth - 1).max(0),
                    _ => {}
                }
            }
        }
        prev = Some(ch);
    }
    if let Some(s) = start {
        spans.push((s, prefix.len()));
    }
    let tok = |i: usize| spans.get(i).map(|&(s, e)| &prefix[s..e]);
    let tok_eq =
        |i: usize, lit: &str| tok(i).is_some_and(|t| t.eq_ignore_ascii_case(lit));
    let Some(name) = tok(0) else {
        return false;
    };
    let bare = match name.split_once(':') {
        Some((ns, bare))
            if ["bukkit", "minecraft", "paper", "spigot"]
                .iter()
                .any(|known| ns.eq_ignore_ascii_case(known)) =>
        {
            bare
        }
        _ => name,
    };
    if !bare.eq_ignore_ascii_case("data") {
        return false;
    }
    let width = if tok_eq(2, "storage") || tok_eq(2, "entity") {
        1
    } else if tok_eq(2, "block") {
        3
    } else {
        return false;
    };
    if tok_eq(1, "merge") {
        // merge <target> <nbt...>: the tail token must have started.
        spans.len() > 3 + width
    } else if tok_eq(1, "modify") {
        let path = 3 + width;
        let value_at = if tok_eq(path + 1, "insert") {
            path + 3
        } else {
            path + 2
        };
        tok_eq(value_at, "value") && spans.len() > value_at + 1
    } else {
        false
    }
}

/// Parse a production command line (with or without a leading `/`, and
/// with an optional `minecraft:`-style namespace on the command name)
/// against this tree alone and return its executable command id
/// (`data.get`, `tag.add`, `compute`, ...), or `None` when the line is
/// not a syntactically valid `/compute`, `/data` or `/tag` invocation.
/// This is the production gate `src/commands.rs` dispatches `/data` and
/// `/tag` through; permission is already enforced by the Bedrock
/// dispatcher, so the parse runs at owner level.
pub fn command_id(line: &str) -> Option<&'static str> {
    // At most one leading `/`: `trim_start_matches` stripped
    // every leading slash, widening `//tag @s list` — not a
    // valid invocation — into the gated `tag @s list`.
    let trimmed = line.trim();
    let raw = trimmed.strip_prefix('/').unwrap_or(trimmed);
    // Reaching the joined NBT tail is monotone in the prefix: the
    // anchored tokens before the tail are already terminated once
    // the tail token has started, so a longer prefix is still in
    // the tail. Checking once keeps a long single-quoted value
    // (one mismatch per space) linear instead of re-tokenizing
    // the whole prefix, with its allocations, at every space.
    let mut in_joined_tail = false;
    // Streamed, so the first rejecting mismatch stops the scan:
    // collecting every mismatch first scanned (and allocated
    // for) the rest of the line after the verdict was decided.
    let mismatches_ok = scan_tokenizer_mismatches(raw, |split| {
        // The joined-tail exemption holds only where the handler's
        // `join(" ")` reconstructs the exact text: one plain space
        // between non-whitespace. A run, tab or other whitespace
        // inside a single-quoted bare value (`'a  b'`, `'a\tb'`)
        // would silently collapse to that one space in the stored
        // string, so it rejects even in the tail.
        let reconstructible = raw[split..].starts_with(' ')
            && !raw[..split]
                .chars()
                .next_back()
                .is_some_and(char::is_whitespace)
            && !raw[split + 1..]
                .chars()
                .next()
                .is_some_and(char::is_whitespace);
        if !reconstructible {
            return false;
        }
        if !in_joined_tail {
            if !joined_nbt_tail(&raw[..split]) {
                return false;
            }
            in_joined_tail = true;
        }
        true
    });
    if !mismatches_ok {
        return None;
    }
    let line = gate_line(raw)?;
    // Strip a namespace prefix on the command name only (`minecraft:tag
    // ...`); a `:` later in the line (storage ids, NBT) is untouched.
    // Only the namespaces the production dispatcher accepts are
    // stripped — any other `ns:name` is an unknown command there, so
    // the gate must not widen it into this tree.
    let name = match line.split_once(' ') {
        Some((name, _)) => name,
        None => &*line,
    };
    // The bare name and everything after it are already one
    // contiguous suffix of the gate line (`minecraft:tag @s` ->
    // `tag @s`), so stripping is a slice offset, not the
    // `format!`/`to_owned` rebuild (a fresh allocation on every
    // namespaced dispatch) this replaces.
    let start = match name.split_once(':') {
        Some((ns, bare))
            if matches!(ns, "bukkit" | "minecraft" | "paper" | "spigot")
                && !bare.is_empty()
                && !bare.contains(':') =>
        {
            ns.len() + 1
        }
        Some(_) => return None,
        None => 0,
    };
    let line = harmonize_tokens(&line[start..])?;
    let reg = super::args::Registries {
        permission: 4,
        ..super::args::Registries::default()
    };
    gate_tree()
        .parse(&line, &reg)
        .executable()
        .ok()
        .map(|(_, id)| id)
}

/// The gate tree, built once like the vanilla/extra/world trees:
/// this gate runs on every production `/data`/`/tag` dispatch, so
/// rebuilding the whole compute/data/tag tree (hundreds of nodes
/// with their allocations) per call was pure overhead. The tree is
/// immutable after registration and `parse` only reads it, so one
/// shared instance serves every caller, including concurrently.
fn gate_tree() -> &'static Dispatcher {
    static TREE: std::sync::OnceLock<Dispatcher> = std::sync::OnceLock::new();
    TREE.get_or_init(|| {
        let mut d = Dispatcher::new();
        register(&mut d, 0);
        d
    })
}

pub(crate) fn register(d: &mut Dispatcher, root: usize) {
    // compute (default | block <pos> | entity <target>) (float <provider> [<scale>] | integer <provider>)
    let compute = d.literal(root, "compute");
    d.requires(compute, GAMEMASTERS);
    context_sources(d, compute, &mut |d, node| {
        let f = d.literal(node, "float");
        let p = d.argument(
            f,
            "provider",
            ArgType::ResourceOrId("minecraft:context_float_provider"),
        );
        d.executes(p, "compute");
        let scale = d.argument(
            p,
            "scale",
            ArgType::Float {
                min: f32::MIN,
                max: f32::MAX,
            },
        );
        d.executes(scale, "compute");
        let i = d.literal(node, "integer");
        let p = d.argument(
            i,
            "provider",
            ArgType::ResourceOrId("minecraft:context_int_provider"),
        );
        d.executes(p, "compute");
    });

    let data = d.literal(root, "data");
    d.requires(data, GAMEMASTERS);

    let merge = d.literal(data, "merge");
    providers(d, merge, "target", |d, a| {
        let nbt = d.argument(a, "nbt", ArgType::Nbt);
        d.executes(nbt, "data.merge");
    });
    let get = d.literal(data, "get");
    providers(d, get, "target", |d, a| {
        d.executes(a, "data.get");
        let path = d.argument(a, "path", ArgType::NbtPath);
        d.executes(path, "data.get");
        let scale = d.argument(
            path,
            "scale",
            ArgType::Double {
                min: f64::MIN,
                max: f64::MAX,
            },
        );
        d.executes(scale, "data.get");
    });
    let remove = d.literal(data, "remove");
    providers(d, remove, "target", |d, a| {
        let path = d.argument(a, "path", ArgType::NbtPath);
        d.executes(path, "data.remove");
    });
    let modify = d.literal(data, "modify");
    providers(d, modify, "target", |d, a| {
        let target_path = d.argument(a, "targetPath", ArgType::NbtPath);
        // insert <index> | prepend | append | set | merge, then the source.
        let mut ops = Vec::new();
        let insert = d.literal(target_path, "insert");
        let index = d.argument(
            insert,
            "index",
            ArgType::Integer {
                min: i32::MIN,
                max: i32::MAX,
            },
        );
        ops.push(index);
        for op in ["prepend", "append", "set", "merge"] {
            ops.push(d.literal(target_path, op));
        }
        for op in ops {
            let from = d.literal(op, "from");
            providers(d, from, "source", |d, s| {
                d.executes(s, "data.modify");
                let sp = d.argument(s, "sourcePath", ArgType::NbtPath);
                d.executes(sp, "data.modify");
            });
            let string = d.literal(op, "string");
            providers(d, string, "source", |d, s| {
                d.executes(s, "data.modify");
                let sp = d.argument(s, "sourcePath", ArgType::NbtPath);
                d.executes(sp, "data.modify");
                let int = || ArgType::Integer {
                    min: i32::MIN,
                    max: i32::MAX,
                };
                let start = d.argument(sp, "start", int());
                d.executes(start, "data.modify");
                let end = d.argument(start, "end", int());
                d.executes(end, "data.modify");
            });
            let compute = d.literal(op, "compute");
            context_sources(d, compute, &mut |d, node| {
                for (kind, registry) in [
                    ("float", "minecraft:context_float_provider"),
                    ("integer", "minecraft:context_int_provider"),
                ] {
                    let k = d.literal(node, kind);
                    let p = d.argument(k, "provider", ArgType::ResourceOrId(registry));
                    d.executes(p, "data.modify");
                }
            });
            let value = d.literal(op, "value");
            let v = d.argument(value, "value", ArgType::NbtTag);
            d.executes(v, "data.modify");
        }
    });

    // tag <targets> add|remove <name> | list
    let tag = d.literal(root, "tag");
    d.requires(tag, GAMEMASTERS);
    let targets = d.argument(tag, "targets", ENTITIES);
    for word in ["add", "remove"] {
        let w = d.literal(targets, word);
        // TagCommand uses StringArgumentType.string() (quotable phrase),
        // not word(): `tag @s add "my tag"` is valid vanilla in this
        // tree; the Bedrock gate rejects the quoted form until the
        // production handler unquotes it (see module header).
        let name = d.argument(w, "name", ArgType::Str);
        // TagCommand: only `remove` completes from the targets' own tags.
        if word == "remove" {
            d.suggests(name, super::Suggests::EntityTags);
        }
        d.executes(
            name,
            if word == "add" {
                "tag.add"
            } else {
                "tag.remove"
            },
        );
    }
    let list = d.literal(targets, "list");
    d.executes(list, "tag.list");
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

    fn child(d: &Dispatcher, parent: usize, name: &str) -> usize {
        d.nodes[parent]
            .children
            .iter()
            .copied()
            .find(|&c| d.nodes[c].name() == name)
            .unwrap_or_else(|| panic!("no child {name:?} under {:?}", d.nodes[parent].name()))
    }

    fn child_names(d: &Dispatcher, parent: usize) -> Vec<&str> {
        let mut names: Vec<&str> = d.nodes[parent]
            .children
            .iter()
            .map(|&c| d.nodes[c].name())
            .collect();
        names.sort_unstable();
        names
    }

    fn run(d: &Dispatcher, line: &str) -> Option<String> {
        let reg = Registries {
            permission: 4,
            ..Registries::default()
        };
        let parse = d.parse(line, &reg);
        parse.executable().ok().map(|(_, id)| id.to_owned())
    }

    #[test]
    fn command_id_gates_production_lines() {
        for (line, id) in [
            ("tag Alice list", "tag.list"),
            ("/tag @s add foo", "tag.add"),
            ("minecraft:tag @e remove foo", "tag.remove"),
            ("data get storage foo", "data.get"),
            ("data merge entity @e[type=zombie] {Health:5}", "data.merge"),
            ("data remove storage a:b x.y", "data.remove"),
            // A mid-word quote in a path key is a verbatim key
            // character (merge creates it as {"don't":1}), like
            // the tag/target `don't` forms below; only a quote
            // opening a quoted segment rejects (see the reject
            // list). The get form also pins the path and scale
            // placeholders coexisting.
            ("data get storage a:b don't 1e2", "data.get"),
            ("data remove storage a:b don't", "data.remove"),
            (
                "data modify storage a:b don't set value 1",
                "data.modify",
            ),
            // Bedrock surface the dispatcher/handler accept: literals
            // are case-insensitive, tabs separate tokens, and
            // Bedrock-only selector options / @initiator are owned by
            // the selector resolver, not this tree.
            ("/TAG @s ADD foo", "tag.add"),
            ("tag\t@s\tlist", "tag.list"),
            ("tag @e[family=undead] add foo", "tag.add"),
            ("tag @a[hasitem={item=stone,quantity=2..}] remove foo", "tag.remove"),
            ("tag @initiator list", "tag.list"),
            ("data GET entity @e[family=mob,c=1] Health", "data.get"),
            (
                "data modify storage a:b x set from entity @e[r=5] Pos",
                "data.modify",
            ),
            ("MINECRAFT:Tag @s add MyTag", "tag.add"),
            ("bukkit:tag @n list", "tag.list"),
            // Bedrock string tokens the handlers accept: tag names
            // and storage ids outside the Java word/id charsets, and
            // float block coordinates the handler floors.
            ("tag @s add my:tag", "tag.add"),
            ("tag @s remove don't", "tag.remove"),
            ("data get storage a:b:c x", "data.get"),
            (
                "data modify storage a:b x set from storage c:d:e y",
                "data.modify",
            ),
            ("data get block 10.5 64 ~1.5", "data.get"),
            ("data get block 1e2 ~1.5 -3.25 Items", "data.get"),
            ("data get block ^1.5 ^ ^-2.5", "data.get"),
            // Exponent/plus scale and a supplementary-plane tag
            // name (BMP-only Java unquoted charset) are
            // Bedrock-accepted tokens.
            ("data get storage a:b x 1e2", "data.get"),
            ("data get block 1 2 3 Items +2.5", "data.get"),
            ("tag @s add \u{10348}", "tag.add"),
            (
                "data modify storage a:b x set from block 1.5 2 3",
                "data.modify",
            ),
            // Plain Bedrock target names the handler resolves however
            // long: over Java's 16-unit cap, or holding characters
            // its unquoted string rejects. Placeholdered in every
            // anchored entity position of this tree.
            ("tag VeryLongPlayerName17 list", "tag.list"),
            ("tag don't add foo", "tag.add"),
            ("tag alice:bob remove foo", "tag.remove"),
            ("data get entity VeryLongPlayerName17 Health", "data.get"),
            (
                "data modify storage a:b x set from entity VeryLongPlayerName17 Pos",
                "data.modify",
            ),
            (
                "data modify storage a:b x set compute entity don't float minecraft:foo",
                "data.modify",
            ),
            ("compute entity VeryLongPlayerName17 float minecraft:foo", "compute"),
            ("compute block 1.5 2 3 integer minecraft:foo", "compute"),
            // Bedrock numeric spellings Brigadier's reader cannot
            // read: exponent/`+` scales (data get and compute),
            // `+` integers (insert index, string start/end) and
            // `+`-signed block coordinates.
            ("compute default float minecraft:foo 1e2", "compute"),
            ("compute entity @s float minecraft:foo +2.5", "compute"),
            ("compute block ~+1 +64 ^+2 float minecraft:foo 1e-2", "compute"),
            ("data get block ~+1 +64 10", "data.get"),
            (
                "data modify storage a:b x insert +1 from storage c:d y",
                "data.modify",
            ),
            (
                "data modify storage a:b x set string storage c:d y +1 +3",
                "data.modify",
            ),
            (
                "data modify storage a:b x set string block 1 2 3 y +1",
                "data.modify",
            ),
            // The bedrock_* owners also take `f`-suffixed and hex
            // float spellings and non-ASCII integer digits, and
            // block coordinates past i32 that the handler floors;
            // the placeholder predicates are those owners, not a
            // local re-parse.
            ("data get storage a:b x 2.5f", "data.get"),
            ("data get storage a:b x 0x1.8p1", "data.get"),
            ("compute default float minecraft:foo 2.5f", "compute"),
            ("data get block ~2.5f 64 10", "data.get"),
            ("data get block 9999999999 64 10", "data.get"),
            ("data get block ^1.5 ^2.5 ^3.5", "data.get"),
            (
                "data modify storage a:b x insert +\u{665} from storage c:d y",
                "data.modify",
            ),
            // Single-quoted whitespace the production tokenizer
            // keeps (bracket depth) or the handler rejoins (the
            // merge/modify-value NBT tail) stays valid.
            ("data modify storage a:b x set value 1", "data.modify"),
            ("data merge storage a:b {x:'a b'}", "data.merge"),
            (
                "data modify storage a:b x set value 'a b'",
                "data.modify",
            ),
            // Several single spaces inside one bare single-quoted
            // value: every space is a tokenizer mismatch the tail
            // exemption covers (the handler's join reconstructs
            // each one), not just the first.
            (
                "data modify storage a:b x set value 'a b c d'",
                "data.modify",
            ),
            // Whitespace inside a compound stays in one production
            // token at bracket depth, so a run there is preserved
            // exactly by the handler's rejoin, unlike a bare
            // single-quoted value (rejected below).
            ("data merge storage a:b {x:'a  b'}", "data.merge"),
            (
                "data modify storage a:b x set value {x:'a  b'}",
                "data.modify",
            ),
            // An unmatched closer in a plain storage id saturates
            // the production tokenizer's depth at zero, so the
            // tokens after it stay separate: the id placeholder
            // must not swallow the merge NBT tail, the modify
            // path/op, or the get path/scale anchoring.
            ("data merge storage a] {x:1}", "data.merge"),
            ("data modify storage a} x set value 1", "data.modify"),
            ("data get storage a] x 1e2", "data.get"),
            // Whitespace both tokenizers keep (synchronized quoted
            // segment / bracket depth) is not a mismatch.
            ("tag @e[name=\"a b\"] list", "tag.list"),
            ("data merge storage a:b {x:'say \"hi\" there'}", "data.merge"),
            (
                "data modify storage a:b x set value \"a b\"",
                "data.modify",
            ),
            // Whitespace inside the target selector is one
            // production token; it must not shift the anchored
            // `value` position when the joined tail is checked.
            (
                "data modify entity @e[name=\"a b\"] x set value 'a b'",
                "data.modify",
            ),
            (
                "data modify entity @e[family=mob, name=x] x set value 'a b'",
                "data.modify",
            ),
        ] {
            assert_eq!(command_id(line), Some(id), "{line}");
        }
        for line in [
            "tag Alice list extra",
            "tag Alice add",
            "tag Alice explode foo",
            "data get nowhere @s",
            "data modify storage a:b x 1",
            "data",
            "say hi",
            // Harmonization must not widen the shape: unknown actions
            // and trailing junk still reject, selector or not.
            "tag @e[family=undead] explode foo",
            "TAG @s ADD",
            "data get entity @e[family=mob] Pos 2.5 extra",
            // Unknown selector words and namespaces must not be
            // widened into this tree by the placeholder/strip.
            "tag @foo list",
            "tag @sfoo list",
            "foo:tag @s list",
            "a:b:tag @s list",
            // Placeholder harmonization must not widen the shape:
            // trailing junk, a missing name/id and non-coordinate
            // block tokens still reject.
            "tag @s add my:tag extra",
            "tag @s explode my:tag",
            "data get storage",
            "data get block 1.5.2 64 10",
            "data get block nan 64 10",
            "data modify storage a:b x set from storage",
            "data get storage a:b x 1e999",
            "data get storage a:b x +nan",
            // Target-name placeholder must not widen the shape:
            // unknown action, missing name and trailing junk still
            // reject, and an unknown selector word is never
            // placeholdered into `@s`.
            "tag VeryLongPlayerName17 explode foo",
            "tag VeryLongPlayerName17 add",
            "tag VeryLongPlayerName17 list extra",
            "tag @verylongselectorword list",
            "data get entity VeryLongPlayerName17 Health 2.5 extra",
            "compute entity VeryLongPlayerName17 bogus minecraft:foo",
            "compute block 1.5 2 3 bogus minecraft:foo",
            // Numeric placeholders must not widen: non-finite scales,
            // overflowing `+` integers, an integer-provider scale
            // and junk in the string start slot still reject.
            "compute default float minecraft:foo 1e999",
            "compute default float minecraft:foo +nan",
            "compute default integer minecraft:foo +2",
            "data modify storage a:b x insert +9999999999 from storage c:d y",
            "data modify storage a:b x set string storage c:d y junk +3",
            "data get block ~+x 64 10",
            // A compute scale past the Float node's range and a
            // mixed local/world block position (refused by
            // pos_args_anchor) stay rejected: placeholders keep
            // the node's range and the coordinate's class.
            "compute default float minecraft:foo 1e100",
            "data get block ^1.5 ~ ~",
            "data get storage a:b x 2.5x",
            // Single-quoted whitespace the production tokenizer
            // splits: the tree would read one string argument, the
            // handler two tokens (truncated tag name, shifted
            // action, wrong path/target) — rejected, including
            // when a bracket inside the segment drops the
            // tokenizer depth back to zero, and before the joined
            // NBT tail of merge/modify.
            "tag @s add 'my tag'",
            "tag 'Alice Bob' list",
            "tag @e[name='a] b'] list",
            "data get storage a:b x.'a b'",
            "data remove entity @s 'Custom Name'",
            "data merge entity 'Alice Bob' {CustomName:\"x\"}",
            "data modify storage 'a b' x set value 1",
            // The converse mismatch: a mid-word double quote (or a
            // bracket opened inside a single-quoted segment) merges
            // the following tokens for the production tokenizer
            // while the gate sees them separate, shifting the
            // handler's token indices under an accepted shape.
            "tag Al\"ice list",
            "data get entity Al\"ice Health",
            "data merge storage a\"b {x:1}",
            "tag @e[name='a[b c'] list",
            "tag 'Al[b Bob' list",
            // In the rejoined NBT tail only a single plain space
            // reconstructs exactly under the handler's join(" "):
            // a run (even after an earlier reconstructible space),
            // a tab or a non-breaking space inside a single-quoted
            // bare value would silently collapse to one space in
            // the stored string.
            "data modify storage a:b x set value 'a  b'",
            "data modify storage a:b x set value 'a b  c'",
            "data modify storage a:b x set value 'a\tb'",
            "data modify storage a:b x set value 'a\u{a0}b'",
            // A selector holding whitespace does not widen the
            // tail exemption: a run inside the bare value still
            // collapses, and a split in the path before the tail
            // still shifts the handler's indices.
            "data modify entity @e[name=\"a b\"] x set value 'a  b'",
            "data modify entity @e[name=\"a b\"] 'x y' set value 1",
            // Quoted tokens the handlers would store or compare
            // verbatim, quotes included: tag names and
            // get/remove/modify path keys reject at the gate (the
            // tree itself still parses them; see
            // data_and_tag_shapes_parse_and_reject). Get-storage
            // is the silent one: it would report `None` success
            // for the existing unquoted key.
            "tag @s add \"My Tag\"",
            "tag @s remove 'mytag'",
            // Quoted target names likewise: the resolver compares
            // the token verbatim, quotes included, so these could
            // never match a player however valid the tree shape.
            "tag \"Alice\" list",
            "tag \"Very Long Player Name\" list",
            "tag 'Alice' list",
            "data get entity \"Alice\" Health",
            "data modify storage a:b x set from entity \"Alice\" Pos",
            "compute entity \"Alice\" float minecraft:foo",
            "data modify storage a:b \"x\" set value 1",
            "data modify storage a:b x.'a b' set value 1",
            "data get storage a:b \"x\"",
            "data get storage a:b x.\"a b\"",
            "data get entity @s \"Health\"",
            "data remove storage a:b 'x'",
            "data modify entity @s \"CustomName\" set value \"Bob\"",
            "data get block 1 2 3 \"x\"",
            // Depth saturation must not widen the shape either:
            // trailing junk after an unmatched-closer storage id
            // still rejects in the tree.
            "data merge storage a] {x:1} extra",
            "data get storage a] x 1e2 extra",
        ] {
            assert_eq!(command_id(line), None, "{line}");
        }
    }

    // Pins the registration shape; the production gate is command_id
    // above (see the module header for what is and is not live).
    #[test]
    fn registers_exactly_compute_data_tag_as_gamemasters() {
        let d = tree();
        assert_eq!(child_names(&d, 0), ["compute", "data", "tag"]);
        for &c in &d.nodes[0].children {
            assert_eq!(d.nodes[c].permission, GAMEMASTERS, "{}", d.nodes[c].name());
            assert_eq!(d.nodes[c].command, None, "{}", d.nodes[c].name());
        }
        let compute = child(&d, 0, "compute");
        assert_eq!(child_names(&d, compute), ["block", "default", "entity"]);
        let data = child(&d, 0, "data");
        assert_eq!(
            child_names(&d, data),
            ["get", "merge", "modify", "remove"]
        );
        for op in ["get", "merge", "modify", "remove"] {
            let node = child(&d, data, op);
            assert_eq!(
                child_names(&d, node),
                ["block", "entity", "storage"],
                "{op}"
            );
        }
        let tag = child(&d, 0, "tag");
        let targets = child(&d, tag, "targets");
        assert_eq!(child_names(&d, targets), ["add", "list", "remove"]);
        // Only `remove` completes from the targets' own tags.
        let add_name = child(&d, child(&d, targets, "add"), "name");
        assert_eq!(d.nodes[add_name].suggests, None);
        assert_eq!(d.nodes[add_name].command, Some("tag.add"));
        let remove_name = child(&d, child(&d, targets, "remove"), "name");
        assert_eq!(
            d.nodes[remove_name].suggests,
            Some(super::super::Suggests::EntityTags)
        );
        assert_eq!(d.nodes[remove_name].command, Some("tag.remove"));
        let list = child(&d, targets, "list");
        assert_eq!(d.nodes[list].command, Some("tag.list"));
    }

    #[test]
    fn compute_and_modify_compute_shapes_parse() {
        let d = tree();
        for line in [
            "compute default float minecraft:foo",
            "compute default float minecraft:foo 2.5",
            "compute block ~ ~ ~ integer minecraft:foo",
            "compute entity @s float minecraft:foo",
            "data modify storage a:b x set compute default float minecraft:foo",
            "data modify storage a:b x append compute entity @s integer minecraft:foo",
        ] {
            let id = run(&d, line);
            assert!(id.is_some(), "{line}");
        }
        assert_eq!(
            run(&d, "compute default float minecraft:foo").as_deref(),
            Some("compute")
        );
        assert_eq!(
            run(
                &d,
                "data modify storage a:b x set compute default float minecraft:foo"
            )
            .as_deref(),
            Some("data.modify")
        );
        // Integer providers take no scale; unknown context sources and
        // a missing provider do not parse.
        for line in [
            "compute default integer minecraft:foo 2",
            "compute nowhere float minecraft:foo",
            "compute default float",
            "compute default",
        ] {
            assert_eq!(run(&d, line), None, "{line}");
        }
    }

    #[test]
    fn data_and_tag_shapes_parse_and_reject() {
        let d = tree();
        for (line, id) in [
            ("data get entity @s", "data.get"),
            ("data get block ~ ~ ~ Items[0] 2.5", "data.get"),
            ("data merge entity @s {x:1}", "data.merge"),
            ("data remove storage a:b x.y", "data.remove"),
            // Quoted path keys parse in the registered tree; only
            // the Bedrock gate rejects them (verbatim handler).
            ("data get storage a:b \"x\"", "data.get"),
            ("data get storage a:b x.\"a b\"", "data.get"),
            (
                "data modify entity @s x insert -1 string storage a:b y 1 3",
                "data.modify",
            ),
            ("data modify storage a:b x set string entity @s", "data.modify"),
            ("tag @s add \"my tag\"", "tag.add"),
            ("tag @e remove foo", "tag.remove"),
            ("tag @s list", "tag.list"),
        ] {
            assert_eq!(run(&d, line).as_deref(), Some(id), "{line}");
        }
        for line in [
            "data remove storage a:b",
            "data merge storage a:b",
            "data get entity @s Pos 2.5 extra",
            "data modify storage a:b x insert from entity @s",
            "tag @s add",
            "tag @s explode foo",
        ] {
            assert_eq!(run(&d, line), None, "{line}");
        }
    }

    #[test]
    fn command_id_rejects_quoted_modify_source_path() {
        // The unquoted source paths gate as before.
        for line in [
            "data modify storage a:b x set from storage c:d y",
            "data modify storage a:b x set from entity @s Pos",
            "data modify storage a:b x set string block 1 2 3 y +1",
            "data modify storage a:b x insert 0 from storage c:d y",
            // Mid-word-quote source key, verbatim like the target
            // path `don't` above.
            "data modify storage a:b x set from storage c:d don't",
        ] {
            assert_eq!(command_id(line), Some("data.modify"), "{line}");
        }
        // A quoted sourcePath would be compared verbatim, quotes
        // included, like the target path: it must not gate as a
        // valid modify that silently reads a nonexistent key.
        for line in [
            "data modify storage a:b x set from storage c:d \"y\"",
            "data modify storage a:b x set from entity @s Pos.\"a b\"",
            "data modify storage a:b x set string storage c:d 'y'",
            "data modify storage a:b x set string block 1 2 3 \"y\" +1",
            "data modify storage a:b x insert 0 from storage c:d \"y\"",
            "data modify storage a:b x set from storage c:d x.'y'",
        ] {
            assert_eq!(command_id(line), None, "{line}");
        }
    }

    #[test]
    fn command_id_accepts_verbatim_bracket_and_dot_path_keys() {
        // Merge can create these keys (`{"a]b":1}`) and the
        // handlers compare the path token verbatim, but the
        // tree's path reader stops at the bracket/brace or the
        // empty dot node: the anchored token must placeholder
        // like the mid-word-quote `don't` key, in the target
        // path and the modify sourcePath alike, without
        // disturbing the scale/start anchoring after it.
        for (line, id) in [
            ("data get storage a:b a]b 1e2", "data.get"),
            ("data remove storage a:b a}b", "data.remove"),
            ("data modify storage a:b .a set value 1", "data.modify"),
            ("data modify storage a:b a. set value 1", "data.modify"),
            ("data get storage a:b a..b", "data.get"),
            (
                "data modify storage a:b x set from storage c:d a[foo]",
                "data.modify",
            ),
            (
                "data modify storage a:b x set string storage c:d a{x:} +1",
                "data.modify",
            ),
            // A well-formed index path gates as before.
            ("data get block 1 2 3 Items[0] 2.5", "data.get"),
        ] {
            assert_eq!(command_id(line), Some(id), "{line}");
        }
        // The placeholder must not widen the shape: trailing junk
        // still rejects, and a quote opening a quoted segment
        // inside the brackets still rejects verbatim.
        for line in [
            "data remove storage a:b a]b extra",
            "data get storage a:b a]b 1e2 extra",
            "data get storage a:b a['b']",
        ] {
            assert_eq!(command_id(line), None, "{line}");
        }
    }

    #[test]
    fn command_id_accepts_verbatim_path_keys_outside_unquoted_charset() {
        use std::borrow::Cow;
        // Merge can create these keys (`{"a:b":1}`) and the
        // handlers compare the path token verbatim, but the
        // tree's path reader stops at a character outside Java's
        // unquoted charset: like the bracket/dot keys above, the
        // anchored token must placeholder (target path and
        // modify sourcePath alike) instead of gate-rejecting a
        // live key, without disturbing the scale anchoring.
        for (line, id) in [
            ("data get storage a:b a:b 1e2", "data.get"),
            ("data remove storage a:b a@b", "data.remove"),
            ("data modify storage a:b a#b set value 1", "data.modify"),
            ("data get storage a:b a/b", "data.get"),
            ("data get storage a:b \u{10348}", "data.get"),
            ("data get storage a:b a\u{b2}b", "data.get"),
            (
                "data modify storage a:b x set from storage c:d a:b",
                "data.modify",
            ),
            (
                "data modify storage a:b x set string storage c:d a@b +1",
                "data.modify",
            ),
        ] {
            assert_eq!(command_id(line), Some(id), "{line}");
        }
        assert_eq!(
            harmonize_tokens("data get storage a:b a:b").as_deref(),
            Some("data get storage a:b x")
        );
        // Tree-form paths hold only allowed characters and stay
        // verbatim: no placeholder, no owned rebuild.
        for line in [
            "data get storage a:b Health",
            "data get storage a:b x.y",
            "data get storage a:b a+b",
            "data get storage a:b a-b_c",
            "data get storage a:b caf\u{e9}",
        ] {
            assert!(
                matches!(harmonize_tokens(line), Some(Cow::Borrowed(gated)) if gated == line),
                "{line}"
            );
            assert_eq!(command_id(line), Some("data.get"), "{line}");
        }
        // The placeholder must not widen the shape: trailing
        // junk still rejects, and a quote opening a quoted
        // segment after the separator still rejects verbatim.
        for line in [
            "data remove storage a:b a@b extra",
            "data get storage a:b a:b 1e2 extra",
            "data get storage a:b a:\"b\"",
        ] {
            assert_eq!(command_id(line), None, "{line}");
        }
    }

    #[test]
    fn gate_tree_is_built_once_and_shared() {
        // The production gate must reuse one immutable tree instead
        // of rebuilding compute/data/tag on every dispatch, and
        // sharing it must not change what the gate accepts.
        assert!(std::ptr::eq(gate_tree(), gate_tree()));
        assert_eq!(child_names(gate_tree(), 0), ["compute", "data", "tag"]);
        for _ in 0..3 {
            assert_eq!(command_id("tag @s add foo"), Some("tag.add"));
            assert_eq!(command_id("data get storage a:b x"), Some("data.get"));
            assert_eq!(command_id("tag @s explode foo"), None);
        }
        assert!(std::ptr::eq(gate_tree(), gate_tree()));
    }

    #[test]
    fn gate_line_iterator_scan_matches_selector_and_quote_rules() {
        // Regression pin for the allocation-free iterator scan:
        // known selector kinds (any case, longest `initiator`)
        // placeholder with their balanced options, quoted text is
        // copied verbatim, and whitespace collapses to one space.
        for (line, gated) in [
            ("TAG\t@E[family=mob, name=\"a b\"]  ADD Foo", "tag @s add foo"),
            ("tag @INITIATOR list", "tag @s list"),
            ("tag @s[hasitem={item=stone}] list", "tag @s list"),
            (
                "data merge storage a:b {x:'A B'}",
                "data merge storage a:b {x:'A B'}",
            ),
            ("tag don't add foo", "tag don't add foo"),
            // Unknown selector words are copied through, never
            // widened to `@s`: a longer alphabetic run than the
            // longest known kind, and a known prefix with a suffix.
            ("tag @initiatorx list", "tag @initiatorx list"),
            ("tag @sfoo list", "tag @sfoo list"),
            ("tag @foo[bar] list", "tag @foo[bar] list"),
        ] {
            assert_eq!(gate_line(line).as_deref(), Some(gated), "{line}");
        }
        // Malformed selector options still return `None` instead
        // of being hidden behind the `@s` placeholder.
        for line in [
            "data get entity @e[family=mob",
            "tag @e[name=\"a] list",
            "tag @e[} list",
        ] {
            assert_eq!(gate_line(line), None, "{line}");
        }
    }

    #[test]
    fn gate_line_borrows_when_already_in_gate_form() {
        use std::borrow::Cow;
        // Already lower-case, single-spaced, bare `@s` or no
        // selector, quoted text verbatim: the gate output is the
        // line itself, with no per-dispatch `String` copy.
        for line in [
            "tag @s add foo",
            "data get storage a:b x",
            "data merge storage a:b {x:'A B'}",
            "tag don't add foo",
            "tag @sfoo list",
            "tag @s add \u{10348}",
        ] {
            assert!(
                matches!(gate_line(line), Some(Cow::Borrowed(gated)) if gated == line),
                "{line}"
            );
        }
        // Trailing whitespace is never emitted, so the borrowed
        // output is the line's prefix, still without a copy.
        assert!(matches!(
            gate_line("tag @s list "),
            Some(Cow::Borrowed("tag @s list"))
        ));
        // The first real change materializes an owned line with
        // exactly the old gate output: case folding, whitespace
        // collapsing (run, tab, leading), and every selector
        // placeholder other than a bare lower-case `@s`.
        for (line, gated) in [
            ("TAG @s add foo", "tag @s add foo"),
            ("tag  @s add foo", "tag @s add foo"),
            ("tag\t@s\tadd\tfoo", "tag @s add foo"),
            (" tag @s list", "tag @s list"),
            ("tag @S list", "tag @s list"),
            ("tag @e list", "tag @s list"),
            ("tag @s[family=mob] list", "tag @s list"),
            // A change late in the line keeps the verbatim
            // prefix (quoted text included) intact.
            (
                "data merge storage a:b {x:'A B'} EXTRA",
                "data merge storage a:b {x:'A B'} extra",
            ),
        ] {
            assert!(
                matches!(gate_line(line), Some(Cow::Owned(ref out)) if out == gated),
                "{line}"
            );
        }
        // Bracket nesting past the stack buffer spills without
        // changing the verdict, balanced or mismatched.
        let deep = format!("tag @e[a={}] list", "{".repeat(20) + &"}".repeat(20));
        assert_eq!(gate_line(&deep).as_deref(), Some("tag @s list"));
        let deep_bad = format!("tag @e[a={}] list", "{".repeat(20) + &"}".repeat(19));
        assert_eq!(gate_line(&deep_bad), None);
        // The gate verdicts built on the borrowed/owned split
        // are unchanged.
        assert_eq!(command_id("tag @s add foo"), Some("tag.add"));
        assert_eq!(command_id("TAG  @E[family=mob] ADD Foo"), Some("tag.add"));
        assert_eq!(command_id("data get storage a:b x"), Some("data.get"));
        assert_eq!(command_id("tag @s explode foo"), None);
    }

    #[test]
    fn harmonize_tokens_borrows_when_no_token_changes() {
        use std::borrow::Cow;
        // No placeholder needed, and a placeholder identical to
        // the token it would replace (`a:b`, `0`, `1`): the gate
        // line is borrowed, not copied or rebuilt per dispatch.
        for line in [
            "tag @s add foo",
            "data get entity @s Health",
            "data get storage a:b x",
            "data get storage a:b x 1",
            "data get block 0 0 0",
            "data modify storage a:b x insert 0 from storage a:b x",
        ] {
            assert!(
                matches!(harmonize_tokens(line), Some(Cow::Borrowed(_))),
                "{line}"
            );
        }
        // A token that really changes still placeholders into an
        // owned line, and the gate verdict is unchanged either way.
        assert_eq!(
            harmonize_tokens("data get storage a:b:c x").as_deref(),
            Some("data get storage a:b x")
        );
        assert!(matches!(
            harmonize_tokens("data get storage a:b:c x"),
            Some(Cow::Owned(_))
        ));
        assert_eq!(command_id("data get storage a:b x"), Some("data.get"));
        assert_eq!(command_id("data get storage a:b:c x"), Some("data.get"));
        assert_eq!(command_id("tag @s add foo"), Some("tag.add"));
    }

    #[test]
    fn harmonize_tokens_borrows_tree_form_block_coords() {
        use std::borrow::Cow;
        // Coordinates already in the tree's BlockPos form are
        // left verbatim: no placeholder, no owned rebuild, and
        // the gate verdict is the one the placeholder produced.
        for line in [
            "data get block 10 64 -3",
            "data get block -2147483648 2147483647 -0",
            "data get block ~1.5 ~ ~-2.5",
            "data get block ^1.5 ^ ^-2.5",
            "data get block ~.5 ~5. ~-0.",
            "data modify block 1 2 3 x set from block 4 5 6",
        ] {
            assert!(
                matches!(harmonize_tokens(line), Some(Cow::Borrowed(gated)) if gated == line),
                "{line}"
            );
        }
        assert_eq!(command_id("data get block 10 64 -3"), Some("data.get"));
        assert_eq!(command_id("data get block ~1.5 ~ ~-2.5"), Some("data.get"));
        assert_eq!(command_id("data get block ^1.5 ^ ^-2.5"), Some("data.get"));
        // Bedrock-only spellings still placeholder through the
        // `bedrock_coord` owner, class preserved, into an owned
        // line with exactly the old output.
        for (line, gated) in [
            ("data get block 10.5 +64 9999999999", "data get block 0 0 0"),
            ("data get block ~+1 ~2.5f ~1e2", "data get block ~ ~ ~"),
            ("data get block 2147483648 64 10", "data get block 0 64 10"),
        ] {
            assert!(
                matches!(harmonize_tokens(line), Some(Cow::Owned(ref out)) if out == gated),
                "{line}"
            );
            assert_eq!(command_id(line), Some("data.get"), "{line}");
        }
        // Keeping the token verbatim must not widen the shape:
        // mixed local/world classes and malformed decimals the
        // placeholder path left for the tree still reject.
        assert_eq!(command_id("data get block ^1.5 ~ ~"), None);
        assert_eq!(command_id("data get block ~. ~ ~"), None);
        assert_eq!(command_id("data get block 1.5.2 64 10"), None);
    }

    #[test]
    fn harmonize_tokens_borrows_tree_form_numeric_args() {
        use std::borrow::Cow;
        // Plain integer/decimal arguments are already in the
        // tree's Integer/Double/Float form, so they are left
        // verbatim: no placeholder, no owned rebuild, and the
        // gate verdict is the one the placeholder produced.
        for line in [
            "data get storage a:b x 2.5",
            "data get storage a:b x -2.5",
            "data get block 1 2 3 Items 2.5",
            "data modify storage a:b x insert 5 from storage a:b x",
            "data modify storage a:b x insert -5 from storage a:b x",
            "data modify storage a:b x set string storage a:b x 1 3",
            "compute default float minecraft:foo 2.5",
        ] {
            assert!(
                matches!(harmonize_tokens(line), Some(Cow::Borrowed(gated)) if gated == line),
                "{line}"
            );
        }
        assert_eq!(command_id("data get storage a:b x 2.5"), Some("data.get"));
        assert_eq!(
            command_id("data modify storage a:b x insert 5 from storage a:b x"),
            Some("data.modify")
        );
        assert_eq!(
            command_id("compute default float minecraft:foo 2.5"),
            Some("compute")
        );
        // Bedrock-only spellings still placeholder through the
        // `bedrock_*` owners into an owned line with exactly
        // the old output.
        for (line, gated) in [
            ("data get storage a:b x +2.5", "data get storage a:b x 1"),
            ("data get storage a:b x 1e2", "data get storage a:b x 1"),
            (
                "compute default float minecraft:foo 2.5f",
                "compute default float minecraft:foo 1",
            ),
            (
                "data modify storage a:b x insert +5 from storage a:b x",
                "data modify storage a:b x insert 0 from storage a:b x",
            ),
        ] {
            assert!(
                matches!(harmonize_tokens(line), Some(Cow::Owned(ref out)) if out == gated),
                "{line}"
            );
        }
        // Keeping the token verbatim must not widen the shape:
        // a plain integer past the Integer node's range and
        // junk in a scale slot still reject.
        assert_eq!(
            command_id("data modify storage a:b x insert 9999999999 from storage a:b x"),
            None
        );
        assert_eq!(command_id("data get storage a:b x 2.5x"), None);
    }

    #[test]
    fn harmonize_replacements_stack_buffer_keeps_push_order() {
        // Regression pin for the stack `Replacements`: the
        // widest anchored line (block target, insert, string
        // block source) placeholders eleven tokens, and with
        // no sort the rebuilt line must still apply them in
        // token order, byte for byte as the old sorted `Vec`
        // did. Ordinary placeholder lines (a storage id other
        // than `a:b`, float block coordinates) rebuild exactly
        // too, and the gate verdicts are unchanged.
        assert_eq!(
            harmonize_tokens(
                "data modify block 1.5 2.5 3.5 a]b insert +1 string block 4.5 5.5 6.5 c]d +1 +3"
            )
            .as_deref(),
            Some("data modify block 0 0 0 x insert 0 string block 0 0 0 x 0 0")
        );
        assert_eq!(
            command_id(
                "data modify block 1.5 2.5 3.5 a]b insert +1 string block 4.5 5.5 6.5 c]d +1 +3"
            ),
            Some("data.modify")
        );
        assert_eq!(
            harmonize_tokens("data get storage foo x").as_deref(),
            Some("data get storage a:b x")
        );
        assert_eq!(
            harmonize_tokens("data get block 1.5 2.5 3.5").as_deref(),
            Some("data get block 0 0 0")
        );
        // Past the stack buffer nothing is dropped or
        // reordered: spill entries follow the buffered ones in
        // push order.
        let mut replace = Replacements::new();
        assert!(replace.is_empty());
        for i in 0..20 {
            replace.push((i * 2, i * 2 + 1, "x"));
        }
        assert!(!replace.is_empty());
        assert_eq!(
            replace.iter().collect::<Vec<_>>(),
            (0..20).map(|i| (i * 2, i * 2 + 1, "x")).collect::<Vec<_>>()
        );
    }

    #[test]
    fn token_spans_stack_buffer_counts_past_capacity() {
        // Spans past the stack buffer are counted, not stored:
        // `len` stays exact for shape checks while `get` past
        // the stored prefix is `None`, and the stored spans are
        // the line's first tokens verbatim.
        let line = (0..30)
            .map(|i| format!("t{i}"))
            .collect::<Vec<_>>()
            .join(" ");
        let spans = token_spans(&line);
        assert_eq!(spans.len(), 30);
        assert_eq!(spans.get(0), Some(&(0, 2)));
        let &(s, e) = spans.get(23).expect("last stored span");
        assert_eq!(&line[s..e], "t23");
        assert_eq!(spans.get(24), None);
        assert_eq!(spans.get(29), None);
        // The furthest anchored placeholder (the string `end`
        // at index 16 of a block-target insert line) still
        // harmonizes, and trailing junk past it still rejects
        // in the tree even though no span is stored for it.
        assert_eq!(
            command_id(
                "data modify block 1 2 3 x insert +1 string block 4 5 6 y +1 +3"
            ),
            Some("data.modify")
        );
        assert_eq!(
            command_id(
                "data modify block 1 2 3 x insert +1 string block 4 5 6 y +1 +3 extra"
            ),
            None
        );
        assert_eq!(
            command_id("tag @s add foo a b c d e f g h i j k l m n o p q r s t u"),
            None
        );
    }

    #[test]
    fn joined_nbt_tail_span_scan_matches_anchored_shapes() {
        // Regression pin for the allocation-free span scan: the
        // anchored literals compare case-insensitively (namespace
        // included), tabs separate tokens, a selector holding
        // whitespace stays one token, and the token count stays
        // exact past the stored span prefix.
        for prefix in [
            "data merge storage a:b {x:'a",
            // Furthest anchor: block target plus `insert` puts
            // `value` at index 9.
            "MINECRAFT:DATA\tMODIFY\tBLOCK 1 2 3 x INSERT 0 VALUE 'a",
            "data modify entity @e[name=\"a b\"] x set value 'a",
            "data modify entity @e[family=mob, name=x] x set value 'a",
            "data modify block 1 2 3 x set value 'a",
            // More tokens than the span buffer stores: counted,
            // not stored, and the tail verdict is unchanged.
            "data merge storage a:b {x:1} a b c d e f g h i j k l m n o p q r s t u v w x y z 'a",
        ] {
            assert!(joined_nbt_tail(prefix), "{prefix}");
        }
        for prefix in [
            "tag @s add 'my",
            // The tail token has not started yet.
            "data merge storage a:b",
            "data modify storage a:b x set value",
            "data modify block 1 2 3 x set value",
            // Unknown namespace and non-value sources never reach
            // the joined tail, however the prefix is cased.
            "foo:data merge storage a:b {x:'a",
            "data modify storage a:b x insert 0 from storage c:d 'a",
            "data get storage a:b x 'a",
        ] {
            assert!(!joined_nbt_tail(prefix), "{prefix}");
        }
        // The gate verdicts built on the scan are unchanged.
        assert_eq!(
            command_id("data modify storage a:b x set value 'a b'"),
            Some("data.modify")
        );
        assert_eq!(
            command_id("data modify storage a:b x set value 'a  b'"),
            None
        );
    }

    #[test]
    fn mismatch_scan_streams_and_stops_at_first_rejection() {
        // Regression pin for the streaming scan: every mismatch
        // is visited in order while the caller accepts them
        // (the joined-tail rule needs the later ones), and a
        // rejection stops the scan instead of collecting the
        // rest of the line first.
        let mut seen = Vec::new();
        assert!(scan_tokenizer_mismatches("'a b c'", |split| {
            seen.push(split);
            true
        }));
        assert_eq!(seen, [2, 4]);
        let mut visited = 0;
        assert!(!scan_tokenizer_mismatches("'a b c d e'", |_| {
            visited += 1;
            false
        }));
        assert_eq!(visited, 1);
        // No mismatch visits nothing and completes.
        assert!(scan_tokenizer_mismatches("tag @s add foo", |_| false));
        // The gate verdicts built on the scan are unchanged: a
        // reconstructible tail still passes space by space, and
        // the first non-reconstructible split still rejects.
        assert_eq!(
            command_id("data modify storage a:b x set value 'a b c'"),
            Some("data.modify")
        );
        assert_eq!(
            command_id("data modify storage a:b x set value 'a b  c'"),
            None
        );
        assert_eq!(command_id("tag @s add 'my tag'"), None);
    }

    #[test]
    fn mismatch_scan_skips_quoteless_lines() {
        // Regression pin for the quoteless fast path: with no
        // quote anywhere, the gate quote never opens and the
        // production double-quote state never toggles, so both
        // bracket depths evolve identically and no whitespace
        // can mismatch — the scan returns without visiting,
        // balanced brackets or not. A quoted line still scans
        // and visits exactly as before.
        for line in [
            "tag @s add foo",
            "data get entity @e[family=mob, name=x] Health",
            "data merge storage a:b {x:[1, 2], y:{z:3}}",
            "tag @e[family=mob list",
            "a ] b } c [ d { e",
        ] {
            assert!(scan_tokenizer_mismatches(line, |_| false), "{line}");
        }
        let mut seen = Vec::new();
        assert!(scan_tokenizer_mismatches("'a b c'", |split| {
            seen.push(split);
            true
        }));
        assert_eq!(seen, [2, 4]);
        let mut seen = Vec::new();
        assert!(scan_tokenizer_mismatches("tag Al\"ice list", |split| {
            seen.push(split);
            true
        }));
        assert_eq!(seen, [10]);
        // Gate verdicts are unchanged on both paths.
        assert_eq!(command_id("tag @s add foo"), Some("tag.add"));
        assert_eq!(
            command_id("data merge storage a:b {x:{y:1, z:2}}"),
            Some("data.merge")
        );
        assert_eq!(command_id("tag @s add 'my tag'"), None);
        assert_eq!(
            command_id("data modify storage a:b x set value 'a b'"),
            Some("data.modify")
        );
    }

    #[test]
    fn namespace_strip_slices_without_widening() {
        // Regression pin for the slice-offset namespace strip:
        // known namespaces gate exactly as before (with and
        // without arguments after the name), unknown or doubled
        // namespaces still reject, and a `:` later in the line
        // (storage id) is untouched.
        assert_eq!(
            command_id("minecraft:data get storage a:b x"),
            Some("data.get")
        );
        assert_eq!(command_id("/paper:tag @s list"), Some("tag.list"));
        assert_eq!(command_id("minecraft:tag"), None);
        assert_eq!(command_id("foo:tag @s list"), None);
        assert_eq!(command_id("minecraft:foo:tag @s list"), None);
        assert_eq!(command_id(":tag @s list"), None);
        // A long unknown selector word is copied through whole,
        // never placeholdered, however far past the longest
        // known kind the lookahead would have scanned.
        assert_eq!(
            gate_line("tag @aaaaaaaaaaaaaaaaaaaaaaaa list").as_deref(),
            Some("tag @aaaaaaaaaaaaaaaaaaaaaaaa list")
        );
        assert_eq!(command_id("tag @aaaaaaaaaaaaaaaaaaaaaaaa list"), None);
    }

    #[test]
    fn command_id_strips_at_most_one_leading_slash() {
        // Regression pin: one optional leading `/` gates as
        // before, but a doubled slash is not a valid invocation
        // and must not widen into one.
        assert_eq!(command_id("tag @s list"), Some("tag.list"));
        assert_eq!(command_id("/tag @s list"), Some("tag.list"));
        assert_eq!(command_id("//tag @s list"), None);
        assert_eq!(command_id("///data get storage a:b x"), None);
        assert_eq!(command_id("//minecraft:tag @s list"), None);
    }
}
