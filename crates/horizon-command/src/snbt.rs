//! Command errors, completions and packrat integration for the shared SNBT parser.
//!
//! Bedrock status: `parse_fully`/`parse_compound_fully` (and through them
//! `parse_tag_argument`) are called from the Bedrock production command
//! path in `src/commands.rs` (`cmd_data`): `/data merge storage`
//! parses the compound into the stored pairs (`Effect::DataStorage`),
//! `/data modify storage <path> set value <tag>` parses the value tag
//! into that pair, and `/data merge|modify entity` reads
//! `CustomName`/`Health` from the compound/value
//! (`Effect::DataEntity`/`Effect::SetHealth`); malformed NBT is a
//! command error. It is also the plugin SNBT owner
//! (`src/plugins.rs` `normalize_plugin_nbt`: item `nbt` and
//! `data.snbt_to_json`). The former local split/substring scans and
//! the plugin parse-plus-trailing-check duplicate were deleted.
//! `parse_compound_argument` is also reached in production through
//! `block::parse` (Bedrock `parse_block_arg`: a valid trailing
//! compound is refused rather than dropped, a malformed one rejects
//! the block token) and through `selector::from_bedrock`'s canonical
//! re-parse of `nbt=` (a positive compound then fails the candidate
//! closed in `selector_filter`). `parse_tag_argument` is also
//! reached in production through `codec::inline_value` /
//! `inline_item_modifier` (`parse_resource_or_id`: `/execute if
//! predicate`, `/place feature`, `/loot ... loot {...}`,
//! `/item modify`), where the decoded tag gates the effect. The
//! remaining entry points are consumed by this crate's own
//! argument parsers: `suggest` by `args` for every SNBT argument
//! shape (component/style/`NbtTag` and the compound `Nbt`
//! argument, whose `NbtCompoundTagArgument.listSuggestions` is
//! this same grammar; it offered nothing while its parse went
//! through `parse_compound_argument`), `rule_in` by `item`'s
//! predicate grammar, and `parse_fully` by `horizon-gameplay`'s
//! `commands::data` (the vendored Java path; `parse_fully`'s
//! Bedrock production callers are the ones above). `suggest` and
//! `rule_in` have no separate Bedrock production caller yet
//! (Bedrock command completion is the AvailableCommands
//! soft-enum, with no SNBT suggestion UI).
//! Visibility is compile-enforced: `parse_tag_argument` is
//! `pub(crate)` — grep over `src/` + `crates/` finds no caller
//! outside this crate, only `args`/`codec`/`item` (and this
//! module's own entry points/tests), so it is not a vendored-only
//! `pub` surface. `parse_fully`/`parse_compound_fully` stay `pub`
//! for their external production callers: `src/commands.rs`
//! (plus `src/plugins.rs` and, via the `horizon_client::command`
//! re-export, `horizon-gameplay`'s `commands::data` for
//! `parse_fully`);
//! `parse_compound_argument`/`suggest`/`rule_in` are already
//! `pub(crate)`.
//! No PASS claim: that still needs a
//! green snapshot check containing this wiring plus supervisor
//! confirmation.
use super::packrat::{Reason, State, Sugg};
// `char_floor` is the crate root's single owner of the cursor guard:
// the reader's cursor and the suggestions builder's start are public
// fields fed by dispatcher ranges, and an offset inside a character
// (or past the end) made `remaining`/slicing panic and take the
// server thread down instead of failing the parse, so the parse
// entry points floor it first and `suggest` refuses a start the
// floor would move. The former local copy is deleted.
use super::{CmdResult, CommandError, Reader, SuggestionsBuilder, char_floor};
use horizon_core::nbt::{Compound, Tag, parse_snbt_argument, snbt_suggestions};
use std::rc::Rc;

/// `TagParser.parseAsArgument`, adapting the canonical parser's relative cursor.
pub(crate) fn parse_tag_argument(reader: &mut Reader) -> CmdResult<Tag> {
    reader.cursor = char_floor(reader.string, reader.cursor);
    let start = reader.cursor;
    match parse_snbt_argument(reader.remaining()) {
        Ok((tag, used)) => {
            // Clamp like the entry cursor: a used/error offset past the
            // end or inside a character would leave the reader where the
            // next `remaining()`/slice panics instead of failing cleanly.
            reader.cursor = char_floor(reader.string, start.saturating_add(used));
            Ok(tag)
        }
        Err(error) => {
            reader.cursor = char_floor(reader.string, start.saturating_add(error.cursor));
            // The grammar's errors carry at most one argument today
            // (a literal name, a count, a detail message), and a
            // failed tag parse is a speculative alternative in the
            // enclosing grammars, so collecting the argument
            // references into a fresh `Vec` allocated on every
            // failure for a slice `tr_at` only reads. Pass the
            // common shapes from the stack; a future multi-argument
            // error still collects.
            let mut error = match error.args.as_slice() {
                [] => CommandError::tr_at(error.key, &[], reader),
                [arg] => CommandError::tr_at(
                    error.key,
                    &[arg as &dyn std::fmt::Display],
                    reader,
                ),
                args => {
                    let args: Vec<&dyn std::fmt::Display> = args
                        .iter()
                        .map(|arg| arg as &dyn std::fmt::Display)
                        .collect();
                    CommandError::tr_at(error.key, &args, reader)
                }
            };
            // The grammar's literal failures are Brigadier's
            // `BuiltInExceptions.literalIncorrect`, the same exception type
            // a literal node raises: type identity, not just the key, is
            // what vanilla callers (and the chat UI's summary) compare.
            // Dropping it here made an SNBT literal failure a different
            // type from every other literal failure in the crate.
            error.literal_incorrect = error.key == "argument.literal.incorrect";
            // A failed grammar parse consumes nothing: vanilla
            // `Grammar.parseForCommands` only advances the reader on
            // success, and this crate's packrat entry point and
            // `rule_in` below leave a failed parse at its mark. The
            // error keeps its own furthest cursor; leaving the
            // reader there instead made the same SNBT failure
            // position-dependent on which entry point a caller used,
            // so a caller retrying an alternative after catching the
            // error resumed mid-tag.
            reader.cursor = start;
            Err(error)
        }
    }
}
/// `TagParser.parseCompoundAsArgument`: a non-compound fails at the
/// reader's cursor past the tag. The failure itself consumes
/// nothing, like every other failed parse in this module: the
/// error keeps its past-the-tag cursor, but the reader returns to
/// its mark, so a caller retrying an alternative after catching
/// the error does not resume past a tag it refused.
pub(crate) fn parse_compound_argument(reader: &mut Reader) -> CmdResult<Compound> {
    let start = char_floor(reader.string, reader.cursor);
    match parse_tag_argument(reader)? {
        Tag::Compound(c) => Ok(c),
        _ => {
            let error = CommandError::tr_at("argument.nbt.expected.compound", &[], reader);
            reader.cursor = start;
            Err(error)
        }
    }
}
/// `TagParser.parseFully`.
pub fn parse_fully(text: &str) -> CmdResult<Tag> {
    let mut reader = Reader::new(text);
    let tag = parse_tag_argument(&mut reader)?;
    reader.skip_whitespace();
    if reader.can_read() {
        return Err(CommandError::tr_at("argument.nbt.trailing", &[], &reader));
    }
    Ok(tag)
}
/// `TagParser.parseCompoundFully`: the whole text is one compound,
/// trailing junk refused before the compound check. A non-compound
/// fails at the start of the text, as `TagParser` creates that error
/// with a fresh reader over the input; reporting it at the end
/// cursor instead pointed past the value that was the wrong shape.
/// The Bedrock `/data merge storage|entity` callers use this instead
/// of each re-matching `parse_fully`'s tag against `Tag::Compound`.
pub fn parse_compound_fully(text: &str) -> CmdResult<Compound> {
    match parse_fully(text)? {
        Tag::Compound(c) => Ok(c),
        _ => Err(CommandError::tr_at(
            "argument.nbt.expected.compound",
            &[],
            &Reader::new(text),
        )),
    }
}
/// `ParserBasedArgument.listSuggestions`, using the same grammar as decoding.
pub(crate) fn suggest(builder: &mut SuggestionsBuilder) {
    // A start inside a character (or past the end) suggests nothing,
    // as `suggest_at` refuses such a range; `char_floor` is the
    // single owner of that boundary test, not a local copy of it.
    if char_floor(builder.input, builder.start) != builder.start {
        return;
    }
    let (cursor, suggestions) = snbt_suggestions(builder.remaining());
    if suggestions.is_empty() {
        return;
    }
    let at = builder.start.saturating_add(cursor);
    if char_floor(builder.input, at) != at {
        return;
    }
    // `suggest_matching` lowercases the whole remaining text and
    // every candidate to filter by the typed text. At the usual
    // cursor-at-the-end position the remaining text is empty and
    // matches every candidate, so that work is pure waste on every
    // completion; offer the continuations directly, moving the
    // owned strings instead of cloning each one. The same holds
    // for a single typed character against the grammar's
    // single-character ASCII continuations: the shared filter's
    // substring match can then only be case-insensitive equality
    // (its after-a-separator arm has no second character to match
    // at), so compare bytes and move the matches instead of
    // allocating a lowercase copy of the remaining text and of
    // every candidate on each completion. That holds for a
    // multi-byte character too, not just a single byte: it can
    // only match when its lowercase form is exactly one ASCII
    // character (the Kelvin sign folding to `k` is the shape of
    // it), while a lowercase form that is non-ASCII or expands
    // to several characters matches no such continuation. A
    // remaining text with more characters than the longest
    // candidate's lowercase form
    // can match none of them either (a match needs the lowercased
    // remaining text to be a prefix of a lowercased candidate, and
    // lowercasing never drops a character), so long trailing junk
    // is refused after looking at only that many characters
    // instead of lowercasing all of it. When every candidate is a
    // single ASCII character (the grammar's continuations today)
    // that bound is one character, so a remaining text of two or
    // more characters is refused outright instead of measuring
    // every candidate's lowercase form to learn the same bound.
    // Anything in between keeps
    // the shared filter, unicode case folding included. The
    // direct paths offer into `builder` itself at `at`:
    // `suggest_at(at, …)` is exactly what an offset builder's
    // `suggest` did (same replacement range, same exact-typed
    // refusal), so routing them through a fresh offset builder
    // only allocated its `Vec` and copied every suggestion into
    // `builder` on each completion. At the empty-remaining
    // position every continuation is offered (a bare numeral
    // alone offers seventeen), so the builder's storage is grown
    // once for the whole batch instead of reallocating and
    // copying the entries it already holds at each doubling on
    // the way there; `reserve` keeps the amortised growth, so a
    // later batch into the same builder is no worse off.
    let input = builder.input;
    let remaining = &input[at..];
    if remaining.is_empty() {
        builder.out.reserve(suggestions.len());
        for suggestion in suggestions {
            builder.suggest_at(at, suggestion);
        }
    } else {
        let all_single_ascii = suggestions
            .iter()
            .all(|suggestion| suggestion.len() == 1 && suggestion.is_ascii());
        let mut chars = remaining.chars();
        let single = chars.next().filter(|_| chars.next().is_none());
        if single.is_none() && all_single_ascii {
            return;
        }
        if let Some(typed) = single
            && all_single_ascii
        {
            let mut lower = typed.to_lowercase();
            if let (Some(lower), None) = (lower.next(), lower.next())
                && lower.is_ascii()
            {
                let typed = lower as u8;
                for suggestion in suggestions {
                    if suggestion.as_bytes()[0].eq_ignore_ascii_case(&typed) {
                        builder.suggest_at(at, suggestion);
                    }
                }
            }
        } else {
            let longest = suggestions
                .iter()
                .map(|suggestion| suggestion.chars().flat_map(|c| c.to_lowercase()).count())
                .max()
                .unwrap_or(0);
            if remaining.chars().take(longest + 1).count() > longest {
                return;
            }
            let mut offset = builder.offset(at);
            offset.suggest_matching(suggestions.iter().map(String::as_str));
            builder.add(offset);
        }
    }
}
/// The expected-literal name of the first terminal that failed at a
/// successful scalar's continuation position. The first suggestion
/// alone understates an alternative-set terminal: after `1.5` the
/// exponent terminal failed as `e|E`, after `1s` the signed-type
/// terminal as `b|B`, after `0x10` the signedness terminal as
/// `u|U`, and naming only `e`/`b`/`u` made the enclosing grammar's
/// error disagree with the same tag's standalone parse error. The
/// canonical parser is the single owner of those names, so when the
/// first continuation is a case pair (the only shape an
/// alternative-set terminal takes here) it is asked directly, with
/// a junk `@` at the continuation position inside a compound, and
/// its first literal failure there is the name. The known shapes
/// are probed through a bounded representative scalar instead of
/// the typed one: copying the scalar plus any whitespace and
/// partial signedness prefix past its end (`1 u`, `1.5 `) into a
/// fresh `String` and re-parsing it made naming the terminal cost
/// time and allocation proportional to the typed text — a long
/// numeral or a long whitespace run before the junk — on every
/// successful scalar in the enclosing grammar, for a name that
/// depends only on which terminal failed. A representative still
/// asks the canonical parser, so the name it answers with is the
/// grammar's own, but only the first time each representative is
/// needed: its answer depends on the representative alone, so
/// re-parsing the same probe (and allocating its error and
/// suggestions) for every later scalar with that continuation
/// was pure repeated work, and the cached answer is reused. A
/// first continuation outside the known shapes
/// keeps the original probe over the typed text (which by
/// construction holds no braces or `@`). A probe answer that does
/// not start with the first suggestion is the compound's own `,`
/// expectation, meaning the continuation was a suffix the parser
/// records for suggestions without a literal failure of its own
/// (after `1e5`, after `1sb`); the first suggestion then stands.
fn first_literal_expected(
    input: &str,
    start: usize,
    cursor: usize,
    suggestions: &[String],
) -> String {
    let first = &suggestions[0];
    let case_pair = suggestions.get(1).is_some_and(|second| {
        first.len() == 1
            && second.len() == 1
            && first.as_bytes()[0].is_ascii_lowercase()
            && second.as_bytes()[0] == first.as_bytes()[0].to_ascii_uppercase()
    });
    if case_pair {
        // The representative for each known first continuation: the
        // exponent terminal after a fraction, the signedness
        // terminal after a hex integer (the shape where it is the
        // first continuation, the float terminals having failed
        // behind it), the recorded float suffix after an exponent,
        // and the signed-type terminal or the recorded kind suffix
        // after an integer, told apart by whether the typed text
        // already ends in a complete signedness-plus-type suffix.
        let representative = match first.as_str() {
            "e" => Some((0, "{a:1.5@}")),
            "u" => Some((1, "{a:0x1@}")),
            "f" => Some((2, "{a:1e5@}")),
            "b" if signedness_type_complete(&input[start..cursor]) => Some((3, "{a:1sb@}")),
            "b" => Some((4, "{a:1s@}")),
            _ => None,
        };
        if let Some((slot, probe)) = representative {
            // One cache slot per representative above, in the same
            // order: the probe's literal-failure name at its `@`
            // (or `None` when it has none there), asked of the
            // canonical parser only on first use.
            static PROBE_ANSWERS: [std::sync::OnceLock<Option<String>>; 5] = [
                std::sync::OnceLock::new(),
                std::sync::OnceLock::new(),
                std::sync::OnceLock::new(),
                std::sync::OnceLock::new(),
                std::sync::OnceLock::new(),
            ];
            let answer = PROBE_ANSWERS[slot].get_or_init(|| {
                match parse_snbt_argument(probe) {
                    Err(error)
                        if error.key == "argument.literal.incorrect"
                            && error.cursor == probe.len() - 2 =>
                    {
                        match error.args.as_slice() {
                            [expected] => Some(expected.clone()),
                            _ => None,
                        }
                    }
                    _ => None,
                }
            });
            if let Some(expected) = answer
                && expected.starts_with(first.as_str())
            {
                return expected.clone();
            }
            return first.clone();
        }
        let probe = format!("{{a:{}@}}", &input[start..cursor]);
        if let Err(error) = parse_snbt_argument(&probe)
            && error.key == "argument.literal.incorrect"
            && error.cursor == cursor - start + 3
            && let [expected] = error.args.as_slice()
            && expected.starts_with(first.as_str())
        {
            return expected.clone();
        }
    }
    first.clone()
}
/// Whether the typed scalar text up to its continuation position
/// ends in a complete signedness-plus-type suffix (`1sb`, `1 s b`,
/// `0x1ub`), as opposed to a signedness prefix still awaiting its
/// type letter (`1s`, `1 u`, `0xbs`, where the `b` is a hex digit
/// and the `s` the prefix). Only the tail is read: the scalar
/// itself is ASCII, so every non-ASCII byte in the text is part of
/// a whitespace character the terminals skipped, like the ASCII
/// whitespace bytes.
fn signedness_type_complete(text: &str) -> bool {
    let [_, previous, last] = significant_tail(text, 2);
    matches!(
        last,
        Some(b'b' | b'B' | b's' | b'S' | b'i' | b'I' | b'l' | b'L')
    ) && matches!(previous, Some(b'u' | b'U' | b's' | b'S'))
}
/// Whether the typed scalar text ends in a complete
/// signedness-plus-type-plus-kind suffix (`1sbs`, `1ssb`,
/// `0x1sbb`, spaced forms included): the three significant tail
/// bytes are prefix, type and kind. A signedness-plus-type
/// still awaiting its kind (`1sb`, `1ss`) fails the prefix
/// slot — the byte before its two suffix letters is a numeral
/// byte, never a signedness letter — as a hex digit before
/// the prefix (`0xbsb`, where the `b` before the `s` is a hex
/// digit and the final `b` the type) does.
fn signedness_type_kind_complete(text: &str) -> bool {
    let [prefix, kind_type, kind] = significant_tail(text, 3);
    matches!(prefix, Some(b'u' | b'U' | b's' | b'S'))
        && matches!(
            kind_type,
            Some(b'b' | b'B' | b's' | b'S' | b'i' | b'I' | b'l' | b'L')
        )
        && matches!(
            kind,
            Some(b'b' | b'B' | b's' | b'S' | b'i' | b'I' | b'l' | b'L')
        )
}
/// The last `count` significant bytes of `text`, oldest first in
/// the final `count` slots, whitespace (ASCII or the multi-byte
/// kind, whose bytes are all non-ASCII) aside. The scan stops at
/// the `count`-th significant byte, so a caller that needs only
/// the last two never crosses a further whitespace run to learn
/// a third it will not read.
fn significant_tail(text: &str, count: usize) -> [Option<u8>; 3] {
    let bytes = text.as_bytes();
    let mut tail = [None; 3];
    let mut found = 0;
    let mut index = bytes.len();
    while index > 0 && found < count {
        index -= 1;
        let byte = bytes[index];
        if byte >= 0x80 || matches!(byte, 0x09..=0x0d | 0x1c..=0x20) {
            continue;
        }
        tail[2 - found] = Some(byte);
        found += 1;
    }
    tail
}
/// Whether a successful scalar is a numeral whose closing suffix
/// leaves no grammar continuation at or past its end, so the
/// suggestion re-parse in `rule_in` can only record terminals
/// behind the tag and then discard them: a kind suffix without a
/// signedness prefix (`1b`, `1i`, `1l`), a kind letter after a
/// complete signedness-plus-type suffix (`1sbs`, `1uss`, `1ssb`,
/// `0x1sbb`, spaced `1 s b s` included — the kind term consumed
/// it, so it records nothing at the tag's end, unlike a bare
/// signedness prefix `1s` or a signedness-plus-type `1ss`,
/// whose kind term is still on offer there; the last two
/// significant bytes alone cannot tell `1ssb` (kind consumed)
/// from `1sb` (type awaiting its kind), nor a hex kind `b`
/// from a hex digit, so the three-byte tail decides), or a
/// float suffix (`1.5f`, `1e5d`). A complete signedness-plus-type
/// suffix (`1sb`, `1ul`) is not closed this way — the separate kind
/// term after it still records its letters at the tag's end, as
/// `first_literal_expected`'s recorded-suffix shape assumes — and
/// neither is a hex numeral ending in a digit that looks like a
/// suffix (`0x1b`, `0x1f`, spaced `0 x1f` included: the terminals
/// skip whitespace between the `0` and the `x`), whose signedness
/// terminal is still on offer at its end. A word ending in one of
/// these letters (`bool`) keeps its builtin `(` continuation, so
/// only a numeral start qualifies. Only the head and tail bytes
/// are read, however long the numeral or its inner whitespace.
fn suffix_leaves_no_continuation(text: &str) -> bool {
    let bytes = text.as_bytes();
    if !matches!(bytes.first(), Some(b'0'..=b'9' | b'+' | b'-' | b'.')) {
        return false;
    }
    match bytes.last() {
        // Closed only as the kind letter after a complete
        // signedness-plus-type suffix (see
        // `signedness_type_kind_complete`): a hex digit before
        // the prefix (`0xbss`, where the two `s` are prefix and
        // type and the kind term is still on offer) fails the
        // prefix slot, as a bare prefix (`1s`) and a
        // signedness-plus-type (`1ss`) do.
        Some(b's' | b'S') => signedness_type_kind_complete(text),
        Some(b'i' | b'I' | b'l' | b'L') => {
            !signedness_type_complete(text) || signedness_type_kind_complete(text)
        }
        Some(last @ (b'b' | b'B' | b'f' | b'F' | b'd' | b'D')) => {
            if signedness_type_complete(text) {
                // `1sb` still awaits its kind, `1ssb` has
                // consumed it; only the three-byte tail tells
                // them apart.
                return signedness_type_kind_complete(text);
            }
            // The first significant bytes, whitespace (ASCII or
            // the multi-byte kind, whose bytes are all non-ASCII)
            // aside: an optional sign, then the hex prefix.
            let mut significant = bytes.iter().copied().filter(|byte| {
                *byte < 0x80 && !matches!(byte, 0x09..=0x0d | 0x1c..=0x20)
            });
            let (zero, x) = match significant.next() {
                Some(b'+' | b'-') => (significant.next(), significant.next()),
                first => (first, significant.next()),
            };
            // A hex kind `b` after a signedness-plus-type
            // (`0x1sbb`) is closed like any other kind letter,
            // not a hex digit still awaiting its signedness
            // terminal.
            !(zero == Some(b'0') && matches!(x, Some(b'x' | b'X')))
                || (matches!(last, b'b' | b'B') && signedness_type_kind_complete(text))
        }
        _ => false,
    }
}
/// Whether a successful tag's own text is a closed form with no
/// grammar continuation at or past its end: a compound, list or
/// quoted string (its first byte is the opening delimiter), a
/// builtin call (the only scalar form ending in `)` — an unquoted
/// word or numeral cannot contain one, and a word tag stops
/// before it), or a numeral closed by its suffix (see
/// `suffix_leaves_no_continuation`). The delimiters are ASCII, so
/// the first and last bytes decide them exactly as the first and
/// last characters did — a multi-byte character's bytes are all
/// non-ASCII, so neither end byte can be part of one — without
/// decoding a character or pattern-matching the tail, and the
/// one tag slice is read instead of slicing the input afresh for
/// each arm of the test on every successful tag.
fn tag_leaves_no_continuation(text: &str) -> bool {
    let bytes = text.as_bytes();
    matches!(bytes.first(), Some(b'{' | b'[' | b'"' | b'\''))
        || bytes.last() == Some(&b')')
        || suffix_leaves_no_continuation(text)
}
/// Whether a successful tag is an unquoted word (`true`, `false`,
/// a bare string, `bool`/`uuid` without their call): the only
/// value form starting with a letter or `_` — compounds, lists,
/// quoted strings and numerals start with their delimiter or a
/// digit/sign/dot — and a successful builtin call ends in `)`,
/// which an unquoted word cannot contain. Such a word's only
/// grammar continuation is the builtin `(`, past any whitespace
/// the terminals skip, so `rule_in` files it directly instead of
/// re-parsing the whole word through `snbt_suggestions` at a cost
/// proportional to its length on every successful word tag.
fn word_builtin_continuation(text: &str) -> bool {
    let bytes = text.as_bytes();
    matches!(bytes.first(), Some(b'A'..=b'Z' | b'a'..=b'z' | b'_'))
        && bytes.last() != Some(&b')')
}
// The one-element `(` continuation list every word tag files in
// `rule_in`: the same list for every word, already shared behind
// the `Rc` `Sugg::Values` carries, so rebuilding that `Rc`, its
// `Vec` and the `String` inside it on every successful word tag
// was three allocations for a list that never changes. A cached
// `Rc` is cloned instead; the cache is per-thread because `Rc`
// is not `Sync`, so it cannot be a plain static like the probe
// answers in `first_literal_expected`.
thread_local! {
    static WORD_BUILTIN_SUGGESTIONS: Rc<Vec<String>> = Rc::new(vec!["(".to_owned()]);
}
/// Parse with an outer state (TagParseRule inside another grammar).
pub(crate) fn rule_in<V: super::packrat::Value>(
    state: &mut State<V>,
    wrap: impl Fn(Tag) -> V,
) -> Option<V> {
    // `state.reader()` already floors the cursor to a char
    // boundary (packrat's single owner of that guard), so no
    // local re-floor or state round-trip is needed here.
    let mut reader = state.reader();
    // A failed rule consumes nothing, whitespace included (the
    // packrat terminals' rule): the memoised failure for this
    // position leaves the cursor at this mark, so a first execution
    // that kept the skipped whitespace made the same parse
    // order-dependent for a caller not wrapped in Seq/Alt/Opt
    // backtracking.
    let mark = reader.cursor;
    reader.skip_whitespace();
    let start = reader.cursor;
    match parse_tag_argument(&mut reader) {
        Ok(t) => {
            let end = reader.cursor;
            state.set_reader(&reader);
            // A successful scalar still has grammar continuations at
            // or past its end (a numeral's `.`/exponent/suffix, a
            // word's builtin `(`): in vanilla the SNBT rule shares
            // the enclosing grammar's LongestOnly collector, so those
            // terminal failures stay filed for suggestions (and as
            // the first error if the enclosing parse then fails at
            // that position), exactly as the standalone argument's
            // `suggest` offers them. Dropping them here left the
            // item-predicate tag rule offering only the outer
            // grammar's `,`/`|`/`]` after e.g. `count=1`, never the
            // numeral suffixes. A closed tag (compound, list,
            // quoted string, builtin call, or a numeral closed by
            // a kind or float suffix — see
            // `tag_leaves_no_continuation` for the signedness and
            // hex shapes that are not) has no continuation at or
            // past its closing delimiter, theirs all sitting
            // behind it, so only open-ended numerals pay the
            // suggestion re-parse the failure path already pays
            // (a word's sole `(` is filed directly below):
            // re-parsing a closed tag only recorded the terminals
            // behind its delimiter and discarded them, at a cost
            // proportional to the tag and any whitespace inside
            // it.
            let text = &reader.string[start..end];
            if word_builtin_continuation(text) {
                // The word's sole continuation, filed at the
                // position past the whitespace the `(` terminal
                // skips, exactly as the suggestion re-parse
                // reported it; only that whitespace run is read,
                // however long the word itself is.
                let mut after = reader.clone();
                after.skip_whitespace();
                // Clone the cached continuation list (see
                // `WORD_BUILTIN_SUGGESTIONS`); the delayed reason
                // still owns its argument, as its type requires.
                let suggestions = WORD_BUILTIN_SUGGESTIONS.with(Rc::clone);
                state.store(
                    after.cursor,
                    Sugg::Values(suggestions),
                    Reason::Delayed("argument.literal.incorrect", vec!["(".to_owned()]),
                );
            } else if !tag_leaves_no_continuation(text) {
                let (suggestion_cursor, suggestions) =
                    snbt_suggestions(&reader.string[start..]);
                let suggestion_cursor =
                    char_floor(reader.string, start.saturating_add(suggestion_cursor));
                if !suggestions.is_empty() && suggestion_cursor >= end {
                    // The earliest continuation is the first terminal
                    // that failed at this position, so it names the
                    // literal failure the collector reports first.
                    let expected = first_literal_expected(
                        reader.string,
                        start,
                        suggestion_cursor,
                        &suggestions,
                    );
                    state.store(
                        suggestion_cursor,
                        Sugg::Values(Rc::new(suggestions)),
                        Reason::Delayed("argument.literal.incorrect", vec![expected]),
                    );
                }
            }
            Some(wrap(t))
        }
        Err(e) => {
            reader.cursor = mark;
            state.set_reader(&reader);
            // LongestOnly collector: file the failure at the error's own
            // (furthest) cursor, not at the tag's start mark, or a
            // shallower alternative branch would discard/replace it.
            // The SNBT grammar's own continuations ride along, as they do
            // for the standalone argument (`suggest`): filing `Sugg::Empty`
            // left an enclosing grammar (the item-predicate tag rule)
            // offering nothing where the tag value was being typed. Only
            // continuations at or past the error cursor attach, filed at
            // their own position; earlier ones belong to a position the
            // parse already passed and would complete the wrong text.
            let (suggestion_cursor, suggestions) =
                snbt_suggestions(&reader.string[start..]);
            let suggestion_cursor =
                char_floor(reader.string, start.saturating_add(suggestion_cursor));
            if !suggestions.is_empty() && suggestion_cursor >= e.cursor {
                state.store(
                    suggestion_cursor,
                    Sugg::Values(Rc::new(suggestions)),
                    Reason::Error(e),
                );
            } else {
                let cursor = e.cursor;
                state.store(cursor, Sugg::Empty, Reason::Error(e));
            }
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{
        Reader, parse_compound_argument, parse_compound_fully, parse_fully, parse_tag_argument,
    };

    /// The two entry points the Bedrock `/data` path relies on:
    /// `parse_fully` refuses trailing junk after the tag (whitespace
    /// aside), and `parse_compound_argument` refuses a non-compound
    /// tag at the cursor past it, as `TagParser` does.
    #[test]
    fn fully_and_compound_entry_points_refuse_the_wrong_shape() {
        assert!(parse_fully("  {a:1}  ").is_ok());
        let trailing = parse_fully("{a:1} x").unwrap_err();
        assert_eq!(trailing.key, "argument.nbt.trailing");
        assert_eq!(trailing.cursor, 6);
        let mut reader = Reader::new("[1] rest");
        let error = parse_compound_argument(&mut reader).unwrap_err();
        assert_eq!(error.key, "argument.nbt.expected.compound");
        assert_eq!(error.cursor, 3);
        assert_eq!(reader.cursor, 0);
        let mut reader = Reader::new("{a:1} rest");
        assert!(parse_compound_argument(&mut reader).is_ok());
        assert_eq!(reader.cursor, 5);
        // `parseCompoundFully` (the `/data merge` entry point): a
        // non-compound fails at the start of the text (the fresh
        // reader `TagParser` creates the error with), while
        // trailing junk still fails first at the junk.
        assert!(parse_compound_fully(" {a:1} ").is_ok());
        let error = parse_compound_fully("[1]").unwrap_err();
        assert_eq!(error.key, "argument.nbt.expected.compound");
        assert_eq!(error.cursor, 0);
        let error = parse_compound_fully("[1] x").unwrap_err();
        assert_eq!(error.key, "argument.nbt.trailing");
        assert_eq!(error.cursor, 4);
        // Leading/trailing whitespace does not move the
        // expected-compound cursor off the start of the text.
        let error = parse_compound_fully("  [1]  ").unwrap_err();
        assert_eq!(error.key, "argument.nbt.expected.compound");
        assert_eq!(error.cursor, 0);
    }

    /// A failed tag parse consumes nothing, leading whitespace
    /// included, matching `rule_in` and the packrat entry point;
    /// the error itself still points at its furthest cursor inside
    /// the tag. A successful parse still advances past the tag.
    #[test]
    fn failed_tag_argument_consumes_nothing() {
        let mut reader = Reader::new("  {a:x");
        let error = parse_tag_argument(&mut reader).unwrap_err();
        assert_eq!(error.cursor, 6);
        assert_eq!(reader.cursor, 0);
        let mut reader = Reader::new("data {a:x");
        reader.cursor = 5;
        let error = parse_tag_argument(&mut reader).unwrap_err();
        assert_eq!(error.cursor, 9);
        assert_eq!(reader.cursor, 5);
        let mut reader = Reader::new("data {a:1} rest");
        reader.cursor = 5;
        assert!(parse_tag_argument(&mut reader).is_ok());
        assert_eq!(reader.cursor, 10);
    }

    /// A refused non-compound consumes nothing either, leading
    /// whitespace included: the error still points past the tag,
    /// but the reader is back at its mark, so the same reader can
    /// retry the value as a plain tag.
    #[test]
    fn failed_compound_argument_consumes_nothing() {
        let mut reader = Reader::new("data [1] rest");
        reader.cursor = 5;
        let error = parse_compound_argument(&mut reader).unwrap_err();
        assert_eq!(error.key, "argument.nbt.expected.compound");
        assert_eq!(error.cursor, 8);
        assert_eq!(reader.cursor, 5);
        assert!(parse_tag_argument(&mut reader).is_ok());
        assert_eq!(reader.cursor, 8);
        let mut reader = Reader::new("  [1]");
        let error = parse_compound_argument(&mut reader).unwrap_err();
        assert_eq!(error.cursor, 5);
        assert_eq!(reader.cursor, 0);
    }

    /// A crafted over-deep value must be rejected, never overflow the stack.
    #[test]
    fn deeply_nested_compound_is_rejected_not_overflowed() {
        let mut deep = String::from("1");
        for _ in 0..513 {
            deep = format!("{{a:{deep}}}");
        }
        assert!(parse_fully(&deep).is_err());
    }

    /// The `extra` chain of a JSON text component is the same SNBT shape.
    #[test]
    fn deeply_nested_list_is_rejected_not_overflowed() {
        let mut deep = String::from("\"x\"");
        for _ in 0..513 {
            deep = format!("[{deep}]");
        }
        assert!(parse_fully(&deep).is_err());
    }

    /// Shallow, real command values must still parse (the cap is not too low).
    #[test]
    fn shallow_values_still_parse() {
        assert!(parse_fully("{a:{b:{c:1}}}").is_ok());
        assert!(parse_fully("[[1,2],[3,4]]").is_ok());
    }

    /// Deep but real values parse: 50 nested compounds, and an item whose
    /// `container` holds an item with a `container`, ten levels down.
    #[test]
    fn deep_real_values_still_parse() {
        let mut compound = String::from("1");
        for _ in 0..50 {
            compound = format!("{{a:{compound}}}");
        }
        assert!(parse_fully(&compound).is_ok());
        let mut item = String::from("{id:\"minecraft:stone\",count:1}");
        for _ in 0..10 {
            item = format!(
                "{{id:\"minecraft:shulker_box\",count:1,components:{{\"minecraft:container\":[{{slot:0,item:{item}}}]}}}}"
            );
        }
        assert!(parse_fully(&item).is_ok());
    }
}

#[cfg(test)]
mod floating_zero_tests {
    use super::*;
    use horizon_core::nbt::{Limits, read_network};

    fn cases() -> Vec<(&'static str, Tag)> {
        vec![
            ("0.0f", Tag::Float(0)),
            ("-0.0f", Tag::Float(0)),
            ("0e0f", Tag::Float(0)),
            ("-0e0f", Tag::Float(0)),
            ("0.0d", Tag::Double(0)),
            ("-0.0d", Tag::Double(0)),
            ("0e0d", Tag::Double(0)),
            ("-0e0d", Tag::Double(0)),
            ("0.0", Tag::Double(0)),
            ("-0.0", Tag::Double(0)),
            ("0e0", Tag::Double(0)),
            ("-0e0", Tag::Double(0)),
            ("1.25f", Tag::Float(0x3fa0_0000)),
            ("-1.25f", Tag::Float(0xbfa0_0000)),
            ("1.25d", Tag::Double(0x3ff4_0000_0000_0000)),
            ("-1.25d", Tag::Double(0xbff4_0000_0000_0000)),
            ("1e-45f", Tag::Float(1)),
            ("-1e-45f", Tag::Float(0x8000_0001)),
            ("5e-324d", Tag::Double(1)),
            ("-5e-324d", Tag::Double(0x8000_0000_0000_0001)),
            ("-0", Tag::Int(0)),
        ]
    }
    #[test]
    fn command_text_keeps_tag_factory_zero_and_nonzero_bits() {
        for (text, expected) in cases() {
            assert_eq!(parse_fully(text).unwrap(), expected, "{text}");
        }
    }
    #[test]
    fn world_text_keeps_tag_factory_zero_and_nonzero_bits() {
        for (text, expected) in cases() {
            let (actual, used) = horizon_core::nbt::parse_snbt(text).unwrap();
            assert_eq!(used, text.len(), "{text}");
            assert_eq!(actual, expected, "{text}");
        }
    }
    #[test]
    fn binary_decode_already_canonicalizes_only_zero() {
        for (bits, expected) in [
            (0u32, 0),
            (0x8000_0000, 0),
            (1, 1),
            (0x8000_0001, 0x8000_0001),
            (0x3fa0_0000, 0x3fa0_0000),
            (0xbfa0_0000, 0xbfa0_0000),
        ] {
            let mut bytes = vec![5];
            bytes.extend(bits.to_be_bytes());
            assert_eq!(
                read_network(&bytes, Limits::default()).unwrap(),
                (Tag::Float(expected), bytes.len())
            );
        }
        for (bits, expected) in [
            (0u64, 0),
            (0x8000_0000_0000_0000, 0),
            (1, 1),
            (0x8000_0000_0000_0001, 0x8000_0000_0000_0001),
            (0x3ff4_0000_0000_0000, 0x3ff4_0000_0000_0000),
            (0xbff4_0000_0000_0000, 0xbff4_0000_0000_0000),
        ] {
            let mut bytes = vec![6];
            bytes.extend(bits.to_be_bytes());
            assert_eq!(
                read_network(&bytes, Limits::default()).unwrap(),
                (Tag::Double(expected), bytes.len())
            );
        }
    }
}

#[cfg(test)]
mod suggestion_tests {
    use super::*;

    fn suggestions(input: &str) -> Vec<String> {
        let mut builder = SuggestionsBuilder::new(input, 0);
        suggest(&mut builder);
        let mut texts: Vec<String> = builder.out.into_iter().map(|s| s.text).collect();
        texts.sort();
        texts
    }

    /// A failed parse offers what could continue it at the furthest position.
    #[test]
    fn failed_parses_offer_their_continuations() {
        assert_eq!(suggestions("{a"), [":"]);
        assert_eq!(suggestions("[1,"), ["]"]);
        assert_eq!(suggestions("{\"a"), ["\"", "'", "\\"]);
    }

    #[test]
    fn a_short_suffix_can_continue_as_a_signed_integer_type() {
        let mut builder = SuggestionsBuilder::new("1s", 0);
        suggest(&mut builder);
        let (range, list) = crate::merge_suggestions(builder.input, builder.out);
        assert_eq!(range, (2, 2));
        let texts: Vec<_> = list
            .iter()
            .map(|suggestion| suggestion.text.as_str())
            .collect();
        assert_eq!(texts, ["b", "B", "i", "I", "l", "L", "s", "S"]);
    }

    /// The argument parsers call `suggest` with the builder already
    /// offset to the argument inside the full command input, so the
    /// continuation range is absolute, not relative to the tag.
    #[test]
    fn suggestions_are_offset_to_the_argument_start() {
        let mut builder = SuggestionsBuilder::new("data {a", 5);
        suggest(&mut builder);
        assert_eq!(builder.out.len(), 1);
        assert_eq!(builder.out[0].text, ":");
        assert_eq!(builder.out[0].range, (7, 7));
    }

    /// Offering directly into the caller's builder (no offset
    /// builder in between) still appends after suggestions the
    /// builder already holds, with the continuation's absolute
    /// range, on both the cursor-at-the-end path — a bare
    /// numeral's whole seventeen-continuation batch included,
    /// grown into the builder in one reserve — and the
    /// single-typed-character path.
    #[test]
    fn suggestions_append_after_existing_builder_entries() {
        let mut builder = SuggestionsBuilder::new("data {a", 5);
        builder.suggest("already");
        suggest(&mut builder);
        let texts: Vec<(&str, (usize, usize))> = builder
            .out
            .iter()
            .map(|suggestion| (suggestion.text.as_str(), suggestion.range))
            .collect();
        assert_eq!(texts, [("already", (5, 7)), (":", (7, 7))]);
        let mut builder = SuggestionsBuilder::new("data 1", 5);
        builder.suggest("already");
        suggest(&mut builder);
        assert_eq!(builder.out.len(), 18);
        assert_eq!(builder.out[0].text, "already");
        assert_eq!(builder.out[0].range, (5, 6));
        assert!(builder.out[1..].iter().all(|s| s.range == (6, 6)));
        let mut texts: Vec<&str> = builder.out[1..]
            .iter()
            .map(|suggestion| suggestion.text.as_str())
            .collect();
        texts.sort_unstable();
        assert_eq!(
            texts,
            [
                ".", "B", "D", "E", "F", "I", "L", "S", "U", "b", "d", "e", "f", "i", "l",
                "s", "u"
            ]
        );
        let mut builder = SuggestionsBuilder::new("\"\\B", 0);
        builder.suggest("already");
        suggest(&mut builder);
        let texts: Vec<(&str, (usize, usize))> = builder
            .out
            .iter()
            .map(|suggestion| (suggestion.text.as_str(), suggestion.range))
            .collect();
        assert_eq!(texts, [("already", (0, 3)), ("b", (2, 3))]);
    }

    /// Candidates must match the text typed at that position: nothing continues `\q`.
    #[test]
    fn candidates_are_filtered_by_the_typed_text() {
        assert_eq!(suggestions("\"\\q"), Vec::<String>::new());
    }

    /// A single typed character that only case-folds to a
    /// continuation offers that continuation over the typed
    /// character, as the shared matching filter does: `\B` is not
    /// an escape letter, but `b` is, and `\S` likewise offers `s`.
    /// The exact typed text itself is never re-offered.
    #[test]
    fn a_single_typed_character_offers_its_case_variant() {
        assert_eq!(suggestions("\"\\B"), ["b"]);
        assert_eq!(suggestions("\"\\S"), ["s"]);
        let mut builder = SuggestionsBuilder::new("\"\\B", 0);
        suggest(&mut builder);
        assert_eq!(builder.out.len(), 1);
        assert_eq!(builder.out[0].text, "b");
        assert_eq!(builder.out[0].range, (2, 3));
    }

    /// A single typed character that is not ASCII takes the same
    /// direct comparison instead of the allocating shared filter:
    /// it offers nothing against the grammar's ASCII continuations,
    /// including a character whose lowercase form expands (`İ`)
    /// or folds to an ASCII letter no continuation uses
    /// (`K` folds to `k`, which is not an escape letter).
    #[test]
    fn a_single_non_ascii_character_offers_no_ascii_continuation() {
        assert_eq!(suggestions("\"\\é"), Vec::<String>::new());
        assert_eq!(suggestions("\"\\İ"), Vec::<String>::new());
        assert_eq!(suggestions("\"\\K"), Vec::<String>::new());
        assert_eq!(suggestions("{aé"), Vec::<String>::new());
    }

    /// Long trailing text after the continuation position matches
    /// no one-character continuation, and a complete tag followed
    /// by trailing text offers nothing; the cursor-at-the-end
    /// position still offers every continuation.
    #[test]
    fn long_trailing_text_cannot_match_a_continuation() {
        assert_eq!(
            suggestions("1 xxxxxxxxxxxxxxxxxxxx"),
            Vec::<String>::new()
        );
        assert_eq!(
            suggestions("{a:1}xxxxxxxxxxxxxxxxxxxx"),
            Vec::<String>::new()
        );
        assert_eq!(suggestions("1 x"), Vec::<String>::new());
        // Two typed characters cannot match a one-character
        // continuation either, however short the trailing text.
        assert_eq!(suggestions("{axx"), Vec::<String>::new());
        assert_eq!(suggestions("{a"), [":"]);
    }

    /// The grammar's terminals skip whitespace, so a continuation
    /// can sit past the tag's own end: after `1 u` the signedness
    /// prefix is still awaiting its type letter, and after
    /// `true ` the builtin `(` is still on offer, both at the
    /// absolute position past the whitespace, not at the tag end
    /// the argument parse stopped at.
    #[test]
    fn suggestions_follow_whitespace_and_a_partial_signedness_prefix() {
        let mut builder = SuggestionsBuilder::new("data 1 u", 5);
        suggest(&mut builder);
        let mut texts: Vec<&str> =
            builder.out.iter().map(|s| s.text.as_str()).collect();
        texts.sort_unstable();
        assert_eq!(texts, ["B", "I", "L", "S", "b", "i", "l", "s"]);
        assert!(builder.out.iter().all(|s| s.range == (8, 8)));
        let mut builder = SuggestionsBuilder::new("data true ", 5);
        suggest(&mut builder);
        assert_eq!(builder.out.len(), 1);
        assert_eq!(builder.out[0].text, "(");
        assert_eq!(builder.out[0].range, (10, 10));
    }

    /// The compound argument (`ArgType::Nbt`, `/data merge … {`)
    /// completes through the same grammar as the tag argument, at
    /// its offset in the command, instead of offering nothing.
    #[test]
    fn compound_argument_suggests_through_the_same_grammar() {
        let context = crate::Context {
            root: 0,
            nodes: Vec::new(),
            args: Vec::new(),
            command: None,
            range: (0, 0),
            child: None,
            literals: Vec::new(),
        };
        let mut builder = SuggestionsBuilder::new("data merge storage x {a", 21);
        crate::ArgType::Nbt.suggest(
            &mut builder,
            &crate::Registries::default(),
            &context,
            "nbt",
        );
        assert_eq!(builder.out.len(), 1);
        assert_eq!(builder.out[0].text, ":");
        assert_eq!(builder.out[0].range, (23, 23));
    }
}

#[cfg(test)]
mod error_tests {
    use super::*;
    use std::fmt::Display;

    /// What `parse_fully` must report: the key, its arguments and the absolute cursor.
    fn assert_fails(text: &str, key: &str, args: &[&str], cursor: usize) {
        let args: Vec<&dyn Display> = args.iter().map(|arg| arg as &dyn Display).collect();
        let mut at = Reader::new(text);
        at.cursor = cursor;
        let mut expected = CommandError::tr_at(key, &args, &at);
        // Full equality also pins the exception type: a grammar literal
        // failure carries `literal_incorrect`, every other key does not.
        expected.literal_incorrect = key == "argument.literal.incorrect";
        assert_eq!(parse_fully(text).unwrap_err(), expected, "{text}");
    }

    /// The same full equality through `parse_tag_argument` at an
    /// offset, for both argument shapes the grammar produces: a
    /// one-argument literal failure and a zero-argument numeral
    /// failure keep their key, arguments, absolute cursor and
    /// exception type, and the reader returns to its mark.
    #[test]
    fn tag_argument_errors_keep_their_arguments_at_an_offset() {
        for (text, key, args, cursor) in [
            (
                "data {a:x",
                "argument.literal.incorrect",
                &["("] as &[&str],
                9,
            ),
            (
                "data {a:0x}",
                "snbt.parser.expected_hex_numeral",
                &[] as &[&str],
                10,
            ),
        ] {
            let mut reader = Reader::new(text);
            reader.cursor = 5;
            let error = parse_tag_argument(&mut reader).unwrap_err();
            assert_eq!(reader.cursor, 5, "{text}");
            let args: Vec<&dyn Display> =
                args.iter().map(|arg| arg as &dyn Display).collect();
            let mut at = Reader::new(text);
            at.cursor = cursor;
            let mut expected = CommandError::tr_at(key, &args, &at);
            expected.literal_incorrect = key == "argument.literal.incorrect";
            assert_eq!(error, expected, "{text}");
        }
    }

    #[test]
    fn grammar_errors_keep_the_first_failure_at_the_furthest_cursor() {
        for (text, literal, cursor) in [
            ("{", "\"", 1),
            ("{a:x", "(", 4),
            ("[", "B", 1),
            ("[1", ".", 2),
            ("[I;1.5]", "u|U", 4),
            ("{a:99999999999}", ".", 14),
            (r#"{"":1}"#, ".", 5),
            ("{a:1.2.3}", "e|E", 6),
            ("{a:--1}", "(", 6),
        ] {
            assert_fails(text, "argument.literal.incorrect", &[literal], cursor);
        }
    }

    #[test]
    fn a_later_branch_does_not_replace_a_numeral_error_at_the_same_cursor() {
        assert_fails("{a:0x}", "snbt.parser.expected_hex_numeral", &[], 5);
    }

    #[test]
    fn string_escape_errors_keep_their_key_and_cursor() {
        // An unknown escape fails as the first escape literal, at the letter.
        assert_fails("{v:'\\q'}", "argument.literal.incorrect", &["b"], 5);
        // A short or bad hex run is reported where the digits start.
        assert_fails("{v:'\\u12'}", "snbt.parser.expected_hex_escape", &["4"], 6);
        // A name the Unicode data lacks is reported after the closing brace; empty braces at it.
        assert_fails(
            "{v:'\\N{zzz}'}",
            "snbt.parser.invalid_character_name",
            &[],
            11,
        );
        assert_fails("{v:'\\N{}'}", "snbt.parser.invalid_character_name", &[], 7);
        // A string that never closes fails at the end of the input.
        assert_fails("{v:'abc", "snbt.parser.invalid_string_contents", &[], 7);
    }
}

#[cfg(test)]
mod rule_in_tests {
    use super::super::packrat::{Grammar, Value, alt, ch, seq};
    use super::*;

    #[derive(Clone, Debug, PartialEq)]
    enum V {
        Tag(Tag),
        List(Vec<V>),
    }
    impl Value for V {
        fn list(items: Vec<Self>) -> Self {
            V::List(items)
        }
    }

    fn grammar() -> Grammar<V> {
        let mut g = Grammar::<V>::new();
        g.put_custom("tag", |s| rule_in(s, V::Tag));
        let tag = g.named("tag");
        // Second branch fails shallower (cursor 2 on "{a:x") than the SNBT
        // error inside the tag (cursor 4).
        g.top = g.put_term(
            "top",
            alt(vec![
                seq(vec![tag]),
                seq(vec![ch('{'), ch('a'), ch('b')]),
            ]),
            |s| s.scope.get("tag"),
        );
        g
    }

    /// The SNBT failure is filed at its own furthest cursor, so the
    /// LongestOnly collector keeps it over a shallower branch failure
    /// instead of discarding it for starting at the tag's mark.
    #[test]
    fn rule_in_error_survives_shallower_alternative() {
        let g = grammar();
        let err = g
            .parse_for_commands(&mut Reader::new("{a:x"))
            .unwrap_err();
        assert_eq!(err.cursor, 4);
        assert_eq!(err.key, "argument.literal.incorrect");
        // The filed error keeps its Brigadier exception type through the
        // packrat collector, not just its key.
        assert!(err.literal_incorrect);
    }

    /// The tag rule's failure carries the SNBT grammar's continuations
    /// into the enclosing grammar's suggestions, at their own position,
    /// instead of filing an empty supplier at the furthest cursor.
    #[test]
    fn rule_in_failure_offers_snbt_continuations() {
        for (input, expected) in [("[1,", vec!["]"]), ("{\"a", vec!["\"", "'", "\\"])] {
            let g = grammar();
            let mut builder = SuggestionsBuilder::new(input, 0);
            g.parse_for_suggestions(&mut builder);
            let mut texts: Vec<&str> =
                builder.out.iter().map(|s| s.text.as_str()).collect();
            texts.sort_unstable();
            assert_eq!(texts, expected, "{input}");
            assert!(
                builder
                    .out
                    .iter()
                    .all(|s| s.range == (input.len(), input.len())),
                "{input}"
            );
        }
    }

    /// A successful scalar tag keeps its SNBT continuations in the
    /// enclosing grammar's collector, alongside the outer grammar's
    /// own continuation at the same position: after `1` the numeral
    /// suffixes (and `.`/exponent) are offered as the standalone
    /// argument offers them, after a word the builtin `(`, and a
    /// compound, list, quoted string (a `)` inside the quotes
    /// included) or builtin call offers nothing of its own past
    /// its closing delimiter. A continuation past the tag's end
    /// (`1u`, where only the type letters can still complete the
    /// signedness prefix) outranks the outer `]` filed behind it,
    /// while whitespace the terminals skip (`1 `, `true `) puts
    /// both at the same furthest position.
    #[test]
    fn rule_in_success_offers_scalar_continuations() {
        let mut g = Grammar::<V>::new();
        g.put_custom("tag", |s| rule_in(s, V::Tag));
        let tag = g.named("tag");
        g.top = g.put_term("top", seq(vec![tag, ch(']')]), |s| s.scope.get("tag"));
        for (input, expected) in [
            (
                "1",
                vec![
                    ".", "e", "E", "f", "F", "d", "D", "u", "U", "s", "S", "b", "B", "i", "I",
                    "l", "L", "]",
                ],
            ),
            ("true", vec!["(", "]"]),
            ("1u", vec!["b", "B", "s", "S", "i", "I", "l", "L"]),
            (
                "1 ",
                vec![
                    ".", "e", "E", "f", "F", "d", "D", "u", "U", "s", "S", "b", "B", "i", "I",
                    "l", "L", "]",
                ],
            ),
            ("true ", vec!["(", "]"]),
            ("{a:1}", vec!["]"]),
            ("[1,2]", vec!["]"]),
            ("'x)'", vec!["]"]),
            ("\"x)\"", vec!["]"]),
            ("bool(1)", vec!["]"]),
            ("uuid('1-1-1-1-1')", vec!["]"]),
        ] {
            let mut builder = SuggestionsBuilder::new(input, 0);
            g.parse_for_suggestions(&mut builder);
            let mut texts: Vec<&str> =
                builder.out.iter().map(|s| s.text.as_str()).collect();
            texts.sort_unstable();
            let mut expected = expected;
            expected.sort_unstable();
            assert_eq!(texts, expected, "{input}");
            assert!(
                builder
                    .out
                    .iter()
                    .all(|s| s.range == (input.len(), input.len())),
                "{input}"
            );
        }
        // The filed continuations do not break the enclosing parse:
        // a valid outer continuation still matches, and junk after
        // the scalar reports the first SNBT terminal at that
        // position, as the shared collector's first entry.
        let mut reader = Reader::new("1]");
        assert!(g.parse_for_commands(&mut reader).is_ok());
        assert_eq!(reader.cursor, 2);
        let err = g
            .parse_for_commands(&mut Reader::new("1x"))
            .unwrap_err();
        assert_eq!(err.key, "argument.literal.incorrect");
        assert_eq!(err.cursor, 1);
        assert!(err.literal_incorrect);
    }

    /// Junk after a successful scalar reports the first SNBT
    /// terminal that failed at that position by its full
    /// alternative-set name (`e|E`, `b|B`, `u|U`), as the same tag's
    /// standalone parse error does, not by its first suggestion
    /// alone. A suffix continuation with no literal failure of its
    /// own (`1e5`, `1sb`, `1ub`) keeps its first suggestion. The
    /// continuation position can sit past the tag's end — a
    /// partial signedness prefix (`1u`, `1 u`) or whitespace the
    /// terminals skip (`1.5 x`, `true x`) — and the filed failure
    /// still names that terminal at that furthest position, ahead
    /// of the outer grammar's own failure behind or beside it.
    #[test]
    fn rule_in_success_junk_names_the_first_terminal_in_full() {
        let mut g = Grammar::<V>::new();
        g.put_custom("tag", |s| rule_in(s, V::Tag));
        let tag = g.named("tag");
        g.top = g.put_term("top", seq(vec![tag, ch(']')]), |s| s.scope.get("tag"));
        for (input, expected, cursor) in [
            ("1x", ".", 1),
            ("1.5x", "e|E", 3),
            ("1sx", "b|B", 2),
            ("0x10x", "u|U", 4),
            ("1e5x", "f", 3),
            ("1sbx", "b", 3),
            ("1ux", "b|B", 2),
            ("1ubx", "b", 3),
            ("1 u]", "b|B", 3),
            ("1 x", ".", 2),
            ("1.5 x", "e|E", 4),
            ("truex", "(", 5),
            ("true x", "(", 5),
            // The bounded representative probe names the same
            // terminal as the typed text did, however the scalar
            // is spaced: whitespace inside the signedness suffix
            // (ASCII or not) still completes it, a hex digit
            // before the prefix is not a signedness letter, and a
            // binary integer's signedness terminal is the hex
            // representative's.
            ("1.5     x", "e|E", 8),
            ("1 s b x", "b", 6),
            ("1 s x", "b|B", 4),
            ("1 u b x", "b", 6),
            ("0x1sbx", "b", 5),
            ("0x1sx", "b|B", 4),
            ("0xbsx", "b|B", 4),
            ("0b101x", "u|U", 5),
            ("1e5 x", "f", 4),
            ("1 s\u{2003}b x", "b", 8),
            ("1.5\u{2003}x", "e|E", 6),
        ] {
            let err = g
                .parse_for_commands(&mut Reader::new(input))
                .unwrap_err();
            let mut at = Reader::new(input);
            at.cursor = cursor;
            let args: Vec<&dyn std::fmt::Display> =
                vec![expected as &dyn std::fmt::Display];
            let mut want = CommandError::tr_at("argument.literal.incorrect", &args, &at);
            want.literal_incorrect = true;
            assert_eq!(err, want, "{input}");
        }
        // A long whitespace run or a long numeral before the junk
        // names the same terminal at the junk: naming it no longer
        // copies and re-parses the typed text, and must not lose
        // the name for the length either.
        for (input, expected, cursor) in [
            (format!("1.5{}x", " ".repeat(4096)), "e|E", 4099),
            (format!("{}.5x", "1".repeat(100)), "e|E", 102),
            (format!("1{}s{}b x", " ".repeat(4096), " ".repeat(4096)), "b", 8196),
        ] {
            let err = g
                .parse_for_commands(&mut Reader::new(&input))
                .unwrap_err();
            let mut at = Reader::new(&input);
            at.cursor = cursor;
            let args: Vec<&dyn std::fmt::Display> =
                vec![expected as &dyn std::fmt::Display];
            let mut want = CommandError::tr_at("argument.literal.incorrect", &args, &at);
            want.literal_incorrect = true;
            assert_eq!(err, want, "{input}");
        }
    }

    /// The representative probe behind a case-pair continuation
    /// is asked once and its answer cached, so naming the same
    /// terminal on later scalars (the cache-hit path, including
    /// the recorded-suffix shape whose probe answer is the
    /// compound's `,` and therefore discarded) reports exactly
    /// the same full error as the first time, every time.
    #[test]
    fn rule_in_repeated_junk_names_the_same_terminal_from_the_cached_probe() {
        let mut g = Grammar::<V>::new();
        g.put_custom("tag", |s| rule_in(s, V::Tag));
        let tag = g.named("tag");
        g.top = g.put_term("top", seq(vec![tag, ch(']')]), |s| s.scope.get("tag"));
        for (input, expected, cursor) in [
            ("1.5x", "e|E", 3),
            ("0x10x", "u|U", 4),
            ("1e5x", "f", 3),
            ("1sx", "b|B", 2),
        ] {
            let mut at = Reader::new(input);
            at.cursor = cursor;
            let args: Vec<&dyn std::fmt::Display> =
                vec![expected as &dyn std::fmt::Display];
            let mut want = CommandError::tr_at("argument.literal.incorrect", &args, &at);
            want.literal_incorrect = true;
            for _ in 0..3 {
                let err = g
                    .parse_for_commands(&mut Reader::new(input))
                    .unwrap_err();
                assert_eq!(err, want, "{input}");
            }
        }
    }

    /// A numeral closed by a kind or float suffix offers no SNBT
    /// continuation of its own, so junk after it names the outer
    /// grammar's terminal and the outer continuation still
    /// parses, without the suggestion re-parse the open-ended
    /// scalars pay — however much whitespace sits inside the
    /// suffix. The shapes that only look closed keep their
    /// continuations: a hex numeral ending in a suffix-looking
    /// digit (`0x1f`, spaced `0 x1f`) still names its signedness
    /// terminal, and a word ending in a kind letter (`bool`)
    /// still names the builtin `(`.
    #[test]
    fn rule_in_closed_suffix_numeral_offers_no_continuation() {
        let mut g = Grammar::<V>::new();
        g.put_custom("tag", |s| rule_in(s, V::Tag));
        let tag = g.named("tag");
        g.top = g.put_term("top", seq(vec![tag, ch(']')]), |s| s.scope.get("tag"));
        for (input, expected, cursor) in [
            ("1bx".to_owned(), "]", 3),
            ("1ix".to_owned(), "]", 3),
            ("1lx".to_owned(), "]", 3),
            ("1.5fx".to_owned(), "]", 4),
            ("1e5dx".to_owned(), "]", 4),
            (format!("1{}l x", " ".repeat(4096)), "]", 4099),
            ("0x1fx".to_owned(), "u|U", 4),
            ("0 x1f x".to_owned(), "u|U", 6),
            ("boolx".to_owned(), "(", 5),
        ] {
            let err = g
                .parse_for_commands(&mut Reader::new(&input))
                .unwrap_err();
            let mut at = Reader::new(&input);
            at.cursor = cursor;
            let args: Vec<&dyn std::fmt::Display> =
                vec![expected as &dyn std::fmt::Display];
            let mut want = CommandError::tr_at("argument.literal.incorrect", &args, &at);
            want.literal_incorrect = true;
            assert_eq!(err, want, "{input}");
        }
        // The closed suffix does not break the enclosing parse,
        // and its suggestions are the outer grammar's alone.
        let mut reader = Reader::new("1l]");
        assert!(g.parse_for_commands(&mut reader).is_ok());
        assert_eq!(reader.cursor, 3);
        let mut builder = SuggestionsBuilder::new("1l", 0);
        g.parse_for_suggestions(&mut builder);
        let texts: Vec<&str> = builder.out.iter().map(|s| s.text.as_str()).collect();
        assert_eq!(texts, ["]"]);
        assert!(builder.out.iter().all(|s| s.range == (2, 2)));
        // A kind letter after a complete signedness-plus-type
        // suffix is closed the same way (spaced and hex shapes
        // included, and a kind `b`/`i`/`l` after a type `s`,
        // which the last two bytes alone read as a type still
        // awaiting its kind), so only the outer continuation
        // is offered; a signedness-plus-type without the kind
        // letter (`1ss`, `0x1sb`) still offers the kind letters
        // beside it.
        let mut reader = Reader::new("1sbs]");
        assert!(g.parse_for_commands(&mut reader).is_ok());
        assert_eq!(reader.cursor, 5);
        let mut reader = Reader::new("1ssb]");
        assert!(g.parse_for_commands(&mut reader).is_ok());
        assert_eq!(reader.cursor, 5);
        for input in [
            "1sbs", "1uss", "1SBS", "1 s b s", "0x1sbs", "1ssb", "1ssi", "1ssl", "1usb",
            "1SSB", "1 s s b", "0x1sbb", "0x1ssb",
        ] {
            let mut builder = SuggestionsBuilder::new(input, 0);
            g.parse_for_suggestions(&mut builder);
            let texts: Vec<&str> =
                builder.out.iter().map(|s| s.text.as_str()).collect();
            assert_eq!(texts, ["]"], "{input}");
            assert!(
                builder
                    .out
                    .iter()
                    .all(|s| s.range == (input.len(), input.len())),
                "{input}"
            );
        }
        for input in ["1ss", "0x1sb"] {
            let mut builder = SuggestionsBuilder::new(input, 0);
            g.parse_for_suggestions(&mut builder);
            let mut texts: Vec<&str> =
                builder.out.iter().map(|s| s.text.as_str()).collect();
            texts.sort_unstable();
            assert_eq!(
                texts,
                ["B", "I", "L", "S", "]", "b", "i", "l", "s"],
                "{input}"
            );
            assert!(
                builder
                    .out
                    .iter()
                    .all(|s| s.range == (input.len(), input.len())),
                "{input}"
            );
        }
    }

    /// An unquoted word tag files its sole builtin `(` continuation
    /// directly, at the position past the whitespace the terminal
    /// skips (a no-break space is not such whitespace), however
    /// long the word is; a successful builtin call, ending in
    /// `)`, is not a word tag and keeps only the outer grammar's
    /// continuation.
    #[test]
    fn rule_in_word_tag_keeps_builtin_continuation() {
        let mut g = Grammar::<V>::new();
        g.put_custom("tag", |s| rule_in(s, V::Tag));
        let tag = g.named("tag");
        g.top = g.put_term("top", seq(vec![tag, ch(']')]), |s| s.scope.get("tag"));
        for (input, expected, cursor) in [
            (format!("{}@", "a".repeat(4096)), "(", 4096),
            ("_a.b-c+d@".to_owned(), "(", 8),
            ("bool@".to_owned(), "(", 4),
            ("uuid@".to_owned(), "(", 4),
            ("false@".to_owned(), "(", 5),
            ("TRUE@".to_owned(), "(", 4),
            ("hello  @".to_owned(), "(", 7),
            ("hello\u{2003}@".to_owned(), "(", 8),
            ("hello\u{a0}@".to_owned(), "(", 5),
            ("bool(1)@".to_owned(), "]", 7),
        ] {
            let err = g
                .parse_for_commands(&mut Reader::new(&input))
                .unwrap_err();
            let mut at = Reader::new(&input);
            at.cursor = cursor;
            let args: Vec<&dyn std::fmt::Display> =
                vec![expected as &dyn std::fmt::Display];
            let mut want = CommandError::tr_at("argument.literal.incorrect", &args, &at);
            want.literal_incorrect = true;
            assert_eq!(err, want, "{input}");
        }
        let long = "a".repeat(4096);
        let mut builder = SuggestionsBuilder::new(&long, 0);
        g.parse_for_suggestions(&mut builder);
        let mut texts: Vec<&str> =
            builder.out.iter().map(|s| s.text.as_str()).collect();
        texts.sort_unstable();
        assert_eq!(texts, ["(", "]"]);
        assert!(builder.out.iter().all(|s| s.range == (4096, 4096)));
        // The filed `(` list is cached per thread and cloned, so
        // repeated word tags (the cache-hit path) file exactly
        // the same continuation and error as the first.
        for _ in 0..3 {
            let mut builder = SuggestionsBuilder::new("hello", 0);
            g.parse_for_suggestions(&mut builder);
            let mut texts: Vec<&str> =
                builder.out.iter().map(|s| s.text.as_str()).collect();
            texts.sort_unstable();
            assert_eq!(texts, ["(", "]"]);
            assert!(builder.out.iter().all(|s| s.range == (5, 5)));
            let err = g
                .parse_for_commands(&mut Reader::new("hello@"))
                .unwrap_err();
            assert_eq!(err.cursor, 5);
            assert_eq!(err.key, "argument.literal.incorrect");
            assert!(err.literal_incorrect);
        }
    }

    /// A failed tag rule consumes nothing, leading whitespace
    /// included, matching its memoised failure and the packrat
    /// terminals; the error itself still points inside the tag.
    #[test]
    fn rule_in_failure_consumes_no_whitespace() {
        let mut g = Grammar::<V>::new();
        g.top = g.put_custom("tag", |s| rule_in(s, V::Tag));
        let mut reader = Reader::new("  {a:x");
        let err = g.parse_for_commands(&mut reader).unwrap_err();
        assert_eq!(err.cursor, 6);
        assert_eq!(reader.cursor, 0);
        let mut reader = Reader::new("  {a:1}");
        assert!(matches!(
            g.parse_for_commands(&mut reader),
            Ok(V::Tag(Tag::Compound(_)))
        ));
        assert_eq!(reader.cursor, 7);
    }

    #[test]
    fn rule_in_still_parses_a_valid_tag() {
        let g = grammar();
        let mut reader = Reader::new("{a:1}");
        assert!(matches!(
            g.parse_for_commands(&mut reader),
            Ok(V::Tag(Tag::Compound(_)))
        ));
        assert_eq!(reader.cursor, 5);
    }
}

#[cfg(test)]
mod invalid_cursor_tests {
    use super::*;

    /// A cursor inside a character or past the end fails the parse
    /// instead of panicking on `remaining`/slicing.
    #[test]
    fn parse_tag_argument_floors_an_invalid_cursor() {
        let mut reader = Reader::new("é{a:1}");
        reader.cursor = 1;
        assert!(parse_tag_argument(&mut reader).is_err());
        let mut reader = Reader::new("{a:1}");
        reader.cursor = 99;
        assert!(parse_tag_argument(&mut reader).is_err());
        assert_eq!(reader.cursor, 5);
    }

    #[test]
    fn suggest_ignores_an_invalid_start() {
        let mut builder = SuggestionsBuilder::new("é{a", 0);
        builder.start = 1;
        suggest(&mut builder);
        assert!(builder.out.is_empty());
        builder.start = 99;
        suggest(&mut builder);
        assert!(builder.out.is_empty());
    }
}
