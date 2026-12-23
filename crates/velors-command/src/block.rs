//! BlockStateParser: block states (`stone`, `oak_stairs[facing=up]{...}`)
//! and block predicates (`#logs[axis=y]`), with vanilla's suggestions.
//!
//! Bedrock wiring: `src/commands.rs` `parse_block_arg` (setblock /
//! fill / clone filter / testforblock / `execute if block`) parses
//! every Bedrock block token through [`parse`] against a `Registries`
//! built from the real Bedrock block registry (block ids, state keys
//! and their allowed values, plus the Java property aliases
//! axis/facing/half), and `parse_block_states_arg` parses Bedrock's
//! separate `[states]` token through [`parse_property_list`] and
//! validates it against the same registry through
//! [`validate_properties`] (unknown/duplicate/invalid states reject
//! the command instead of being dropped, and a trailing `{...}` NBT
//! compound the Bedrock caller cannot apply is refused there). The
//! parsed id/properties drive the world write / match test, so an
//! unknown block, property or value is now rejected here instead of
//! being shaped locally and silently coerced. The local token-shaping
//! duplicate (`block_input`) was deleted in the same change. The
//! predicate/tag form (`#logs[...]`, `for_testing`) and suggestions
//! still have no Bedrock production caller: Bedrock has no block-tag
//! command syntax and AvailableCommands carries the block soft-enum,
//! so `suggest` is `pub(crate)` (only the vendored Brigadier
//! `ArgType::suggest` path in `args.rs` reaches it).
use super::args::{BlockInput, Registries, read_identifier, suggest_resources};
use super::{CmdResult, CommandError, Reader, SuggestionsBuilder};

#[derive(Clone, Debug)]
enum Sugg {
    Nothing,
    Item,
    BlockIdOrTag,
    Tag,
    OpenVaguePropertiesOrNbt,
    OpenNbt,
    OpenPropertiesOrNbt,
    PropertyNameOrEnd,
    VaguePropertyNameOrEnd,
    PropertyName,
    VaguePropertyName,
    Equals,
    /// Index into the block definition: the typed key's canonical
    /// form is the definition entry's, so value suggestions need
    /// no owned copy of the key (the production parse path used
    /// to clone it per property for a suggestion state it never
    /// reads).
    PropertyValues(usize),
    NextPropertyOrEnd,
    /// Index into `vague`: the key is pushed there (with an empty
    /// placeholder value) before its value is read, so value
    /// suggestions read it back instead of the production parse
    /// path cloning it per property for a suggestion state it
    /// never reads — the same clone `PropertyValues` above
    /// already removed from the concrete path, left behind here
    /// on the Bedrock `[states]` path.
    VaguePropertyValue(usize),
}

type Props = Vec<(String, Vec<String>)>;

struct BlockParser<'r, 'a> {
    reader: &'r mut Reader<'a>,
    reg: &'r Registries,
    for_testing: bool,
    allow_nbt: bool,
    id: String,
    /// The block's state definition (properties and values).
    definition: Option<&'r Props>,
    properties: Vec<(String, String)>,
    vague: Vec<(String, String)>,
    tag: Option<String>,
    nbt: Option<String>,
    sugg: Sugg,
}

/// The one state a property key names, across its spellings: the
/// Bedrock caller registers the Java aliases `axis`/`half`/`facing`
/// beside `pillar_axis`/`vertical_half`/
/// `minecraft:cardinal_direction` and maps the aliases back onto
/// those keys after parsing, so the two spellings are the same
/// property downstream. The caller likewise resolves a bare key
/// and its `minecraft:`-prefixed spelling onto whichever spelling
/// the block's state table carries (only four Bedrock keys are
/// prefixed, and no block carries both spellings of one state),
/// so the prefix is not part of the property's identity either.
/// Duplicate detection and suggestions must compare this canonical
/// key, or `[axis=y,pillar_axis=x]` — or
/// `[open_bit=true,"minecraft:open_bit"=false]`, or
/// `[axis=y,"minecraft:pillar_axis"=x]` — parses as two properties
/// and one silently wins when the caller maps both onto the same
/// state (its runtime-id lookup is last-one-wins on duplicates).
fn canonical_property_key(key: &str) -> &str {
    match key.strip_prefix("minecraft:").unwrap_or(key) {
        "axis" | "pillar_axis" => "pillar_axis",
        "half" | "vertical_half" => "vertical_half",
        "facing" | "cardinal_direction" => "cardinal_direction",
        bare => bare,
    }
}
/// `s.to_lowercase()` without allocating for the registry's
/// usual already-lowercase ASCII names (the common suggestion
/// path): only a name that can actually change allocates.
fn lower_cow(s: &str) -> std::borrow::Cow<'_, str> {
    if s.is_ascii() && !s.bytes().any(|b| b.is_ascii_uppercase()) {
        std::borrow::Cow::Borrowed(s)
    } else {
        std::borrow::Cow::Owned(s.to_lowercase())
    }
}
/// The spelling of a definition property to suggest for the typed
/// prefix. Parsing accepts every respelling of one property — the
/// definition's own key, its bare/`minecraft:`-prefixed form, and
/// the Java alias (`axis`/`half`/`facing`) beside the Bedrock key
/// (see [`canonical_property_key`] and [`find_property`]) — so a
/// half-typed `card`, `fac` or `minecraft:o` must complete to
/// `cardinal_direction=`/`facing=`/`minecraft:open_bit=` instead of
/// suggesting nothing for input the parser itself accepts. The
/// definition's own spelling wins whenever it matches the prefix
/// (including the empty prefix), so untyped suggestions are
/// unchanged. When no spelling starts with the prefix, vanilla's
/// `SharedSuggestionProvider.matchesSubStr` segment rule applies
/// (the same owner resource suggestions use): a prefix matching
/// at a `_`/`.`/`/` segment boundary completes too, so `[dir`
/// offers `cardinal_direction=` and `[bit` offers `open_bit=`
/// instead of nothing for a property the parser accepts. The same
/// segment rule applies after a typed `minecraft:` prefix
/// (`minecraft:dir`, `minecraft:bit`): parsing accepts the
/// namespaced spelling, so completion must not go silent just
/// because the segment match is behind the namespace.
/// One candidate spelling for [`property_spelling`]:
/// `Namespaced(s)` is the spelling `minecraft:{s}`, kept as its
/// borrowed pieces instead of a formatted string. The lazy
/// candidate list this replaced still formatted every namespaced
/// candidate a pass reached and dropped it when it did not match
/// (`fac` allocated `minecraft:cardinal_direction` before the
/// `facing` alias matched; a prefix matching nothing allocated
/// the namespaced candidates again in the segment pass), on
/// every property of every suggestion request. Matching the
/// pieces in place allocates nothing; only the chosen spelling
/// is materialised, as the returned suggestion itself.
#[derive(Clone, Copy)]
enum SpellingCandidate<'a> {
    Plain(&'a str),
    Namespaced(&'a str),
}
impl<'a> SpellingCandidate<'a> {
    fn materialize(self) -> String {
        // Reserve room for the caller's suffix (an optional quote
        // pair plus `=`, see `suggest_property_name`): formatting
        // `"{spelling}="` allocated a second string and dropped
        // this one for every suggested property name, and a plain
        // `push('=')` on an exact-capacity string would only move
        // that copy into a reallocation.
        match self {
            Self::Plain(s) => {
                let mut out = String::with_capacity(s.len() + 3);
                out.push_str(s);
                out
            }
            Self::Namespaced(s) => {
                let mut out = String::with_capacity("minecraft:".len() + s.len() + 3);
                out.push_str("minecraft:");
                out.push_str(s);
                out
            }
        }
    }
    /// Whether two candidates are the same spelling text, so a
    /// duplicate (`bare` beside an already-bare `name`, the alias
    /// beside a definition carrying only the Java spelling, the
    /// canonical key beside `bare`) is checked once, at its first
    /// occurrence, instead of in every pass.
    fn same_spelling(self, other: Self) -> bool {
        match (self, other) {
            (Self::Plain(a), Self::Plain(b))
            | (Self::Namespaced(a), Self::Namespaced(b)) => a == b,
            (Self::Plain(a), Self::Namespaced(b))
            | (Self::Namespaced(b), Self::Plain(a)) => {
                a.strip_prefix("minecraft:") == Some(b)
            }
        }
    }
    /// `lower_cow(spelling).starts_with(prefix)` on the pieces:
    /// the lowercased namespaced spelling is `minecraft:` beside
    /// the lowercased piece (the namespace is already lowercase
    /// and its `:` breaks any context-sensitive lowercasing at
    /// the piece's start), so a prefix that cannot reach past
    /// the namespace never lowercases the piece at all.
    fn starts_with(self, prefix: &str) -> bool {
        match self {
            Self::Plain(s) => lower_cow(s).starts_with(prefix),
            Self::Namespaced(s) => {
                if prefix.len() <= "minecraft:".len() {
                    "minecraft:".starts_with(prefix)
                } else if let Some(rest) = prefix.strip_prefix("minecraft:") {
                    lower_cow(s).starts_with(rest)
                } else {
                    false
                }
            }
        }
    }
    /// `matches_sub_str(prefix, lower_cow(spelling))` on the
    /// pieces. For a namespaced spelling the segment starts are
    /// the spelling's own start and the positions after a
    /// `_`/`.`/`/` inside the piece — the `:` is not a segment
    /// separator, so a match at the piece's start alone
    /// (`open` against `minecraft:open_bit`) does not count,
    /// exactly as matching the formatted spelling behaved.
    fn matches_segment(self, prefix: &str) -> bool {
        match self {
            Self::Plain(s) => {
                super::args::matches_sub_str(prefix, &lower_cow(s))
            }
            Self::Namespaced(s) => {
                if prefix.len() <= "minecraft:".len()
                    && "minecraft:".starts_with(prefix)
                {
                    return true;
                }
                let lower = lower_cow(s);
                if let Some(rest) = prefix.strip_prefix("minecraft:") {
                    if lower.starts_with(rest) {
                        return true;
                    }
                }
                let mut index = 0;
                while let Some(i) = lower[index..].find(['.', '_', '/']) {
                    index += i + 1;
                    if lower[index..].starts_with(prefix) {
                        return true;
                    }
                }
                false
            }
        }
    }
    fn bare(self) -> &'a str {
        match self {
            Self::Plain(s) => s.strip_prefix("minecraft:").unwrap_or(s),
            Self::Namespaced(s) => s,
        }
    }
}
fn property_spelling<'a>(name: &'a str, prefix: &str) -> Option<String> {
    let bare = name.strip_prefix("minecraft:").unwrap_or(name);
    let canonical = canonical_property_key(name);
    let alias = match canonical {
        "pillar_axis" => Some("axis"),
        "vertical_half" => Some("half"),
        "cardinal_direction" => Some("facing"),
        _ => None,
    };
    // Candidate spellings in order, as borrowed pieces (see
    // `SpellingCandidate`), duplicates dropped at their first
    // occurrence so the order — and therefore every chosen
    // spelling — is unchanged.
    let mut candidates: [Option<SpellingCandidate<'a>>; 7] = [None; 7];
    let mut count = 0;
    let mut push = |candidate: SpellingCandidate<'a>| {
        if !candidates[..count]
            .iter()
            .any(|c| c.is_some_and(|c| c.same_spelling(candidate)))
        {
            candidates[count] = Some(candidate);
            count += 1;
        }
    };
    push(SpellingCandidate::Plain(name));
    push(SpellingCandidate::Plain(bare));
    push(SpellingCandidate::Namespaced(bare));
    if let Some(alias) = alias {
        push(SpellingCandidate::Plain(alias));
        push(SpellingCandidate::Namespaced(alias));
        // The alias's Bedrock counterpart when the definition
        // itself carries only the Java spelling (`axis` defined,
        // `pillar_axis` typed): canonical parsing accepts it.
        push(SpellingCandidate::Plain(canonical));
        push(SpellingCandidate::Namespaced(canonical));
    }
    let candidates = &candidates[..count];
    // Behind a typed `minecraft:` prefix, a segment match on the
    // definition's own name wins over the namespaced Java alias:
    // `minecraft:hal` completes to `minecraft:vertical_half=`, not
    // `minecraft:half=` — the typed namespace already chose the
    // Bedrock spelling family, so the alias must not shadow the
    // real state key it merely abbreviates. (Bare `hal` still
    // completes to the `half` alias, and `minecraft:fac`, which
    // segment-matches no part of `cardinal_direction`, still
    // completes to `minecraft:facing=` below.)
    if let Some(segment_prefix) = prefix.strip_prefix("minecraft:") {
        if !segment_prefix.is_empty()
            && super::args::matches_sub_str(segment_prefix, &lower_cow(bare))
        {
            return Some(SpellingCandidate::Namespaced(bare).materialize());
        }
    }
    // Exact-prefix spellings first, in candidate order, so every
    // completion that worked before keeps its spelling; only then
    // the segment-boundary match, again in candidate order (the
    // definition's own spelling first).
    if let Some(spelling) = candidates
        .iter()
        .copied()
        .flatten()
        .find(|c| c.starts_with(prefix))
    {
        return Some(spelling.materialize());
    }
    if let Some(spelling) = candidates
        .iter()
        .copied()
        .flatten()
        .find(|c| c.matches_segment(prefix))
    {
        return Some(spelling.materialize());
    }
    let segment_prefix = prefix.strip_prefix("minecraft:")?;
    if segment_prefix.is_empty() {
        return None;
    }
    candidates.iter().copied().flatten().find_map(|c| {
        let bare = c.bare();
        super::args::matches_sub_str(segment_prefix, &lower_cow(bare))
            .then(|| SpellingCandidate::Namespaced(bare).materialize())
    })
}
/// Suggest one property name in the quoting it was typed in,
/// appending the quote pair and `=` to the spelling's own
/// allocation (which reserves room for exactly this suffix, see
/// `SpellingCandidate::materialize`) instead of formatting a
/// second string per suggestion. Shared by the concrete and
/// vague name branches so the two cannot drift.
fn suggest_property_name(
    builder: &mut SuggestionsBuilder,
    mut spelling: String,
    quote: Option<char>,
) {
    if let Some(q) = quote {
        spelling.insert(0, q);
        spelling.push(q);
    }
    spelling.push('=');
    builder.suggest(spelling);
}
/// The typed property-name prefix inside the remaining text, with
/// the quote a Bedrock-style key was typed in (`["minecraft:o`,
/// `["ax"`): parsing accepts the quoted spelling, so completion
/// matches the unquoted prefix and re-suggests in the same quoting
/// instead of suggesting nothing for input the parser accepts. A
/// closing quote is part of the typed token, not the prefix; text
/// after it (`"ax"=y]`) keeps the prefix unmatchable, as a complete
/// input gets no name completion.
fn typed_property_prefix(remaining_lower: &str) -> (Option<char>, &str) {
    for quote in ['"', '\''] {
        if let Some(rest) = remaining_lower.strip_prefix(quote) {
            return (Some(quote), rest.strip_suffix(quote).unwrap_or(rest));
        }
    }
    (None, remaining_lower)
}
/// The property's values as ints when it is a pure int property
/// (non-empty, every value parses), for integer suggestions.
/// Collecting the parse here means `add_values` parses each value
/// once instead of once to classify the property and again to
/// suggest it; the first value gates the allocation, so the usual
/// enum/bool property (whose first value is no int) allocates
/// nothing on this path.
fn int_property_values(values: &[impl AsRef<str>]) -> Option<Vec<i32>> {
    let mut iter = values.iter();
    let first = AsRef::<str>::as_ref(iter.next()?).parse::<i32>().ok()?;
    let mut ints = Vec::with_capacity(values.len());
    ints.push(first);
    for v in iter {
        ints.push(AsRef::<str>::as_ref(v).parse::<i32>().ok()?);
    }
    Some(ints)
}
/// Property.getValue. Borrowed from the definition: every
/// result is a registry spelling, so cloning it per property
/// was pure overhead on the production parse path — the
/// callers own the typed raw/value and move it when it already
/// is the registry spelling, owning a copy only when the
/// spelling canonicalises (`01` onto `1`, `east` onto `5`).
fn property_value<'a>(values: &'a [String], raw: &str) -> Option<&'a str> {
    if let Some(v) = values.iter().find(|v| *v == raw) {
        return Some(v);
    }
    // Numeric spellings canonicalise onto the registry spelling:
    // a pure int property (`age=01`/`age=+1`) and the Bedrock
    // caller's bool states, which register `true`/`false` beside
    // the stored `0`/`1` so the property is not all-int and
    // `[open_bit=01]` was rejected inline while the separate
    // `[states]` list shaped it and the caller applied it. The
    // exact match above runs first, so a registry spelling that
    // is itself non-canonical (`01`) still matches itself.
    let n: i32 = super::args::java_parse_int(raw)?;
    values
        .iter()
        .find(|v| v.parse::<i32>().is_ok_and(|m| m == n))
        .map(String::as_str)
}
/// The definition entry a typed property key names. An exact
/// spelling wins (so the registered Java aliases `axis`/`half`/
/// `facing` keep their own entry), then the canonical key, so the
/// inline form accepts the same bare/`minecraft:`-prefixed
/// respellings the separate `[states]` validation accepts instead
/// of rejecting `[cardinal_direction=east]` on a block whose state
/// table spells it `minecraft:cardinal_direction` (or
/// `[minecraft:open_bit=true]` on one spelling it `open_bit`).
fn find_property<'a>(
    definition: &'a [(String, Vec<String>)],
    key: &str,
) -> Option<(usize, &'a (String, Vec<String>))> {
    // One pass, not two: remember the first canonical match while
    // still seeking an exact spelling later in the definition (an
    // exact alias entry wins over an earlier canonical entry, and
    // the typed key's canonical form is computed once, not per
    // entry).
    let canonical_key = canonical_property_key(key);
    let mut canonical_match = None;
    for (index, entry) in definition.iter().enumerate() {
        if entry.0 == key {
            return Some((index, entry));
        }
        if canonical_match.is_none()
            && canonical_property_key(&entry.0) == canonical_key
        {
            canonical_match = Some((index, entry));
        }
    }
    canonical_match
}
/// The six direction names in Bedrock facing-id order, shared by
/// [`normalized_property_value`] and value suggestions.
const DIRECTIONS: [&str; 6] = ["down", "up", "north", "south", "west", "east"];
/// The facing ids as text, in the same order: a direction value's
/// alternate spelling is always one of these or one of
/// [`DIRECTIONS`], so value suggestions borrow the static spelling
/// instead of formatting `index.to_string()` / cloning the name
/// for every value on every request.
const DIRECTION_IDS: [&str; 6] = ["0", "1", "2", "3", "4", "5"];
/// [`property_value`] plus the Bedrock caller's direction spelling
/// for `facing_direction`/`cardinal_direction`/`block_face` (int
/// `5` beside string `east`), which its runtime-id lookup has
/// always accepted: those three are the registry's pure
/// six-direction states, in int and string form alike, so
/// `[minecraft:block_face=1]` must not reject while
/// `[minecraft:facing_direction=1]` applies. (Other direction-ish
/// states keep their own encodings — `weirdo_direction`,
/// `rail_direction`, `torch_facing_direction`'s `top`/`unknown` —
/// and are not coerced.) Shared by the inline parser and the
/// separate `[states]` validation so `[facing_direction=east]`
/// inline is not rejected while the same state in the separate
/// token applies.
fn normalized_property_value<'a>(
    key: &str,
    values: &'a [String],
    raw: &str,
) -> Option<&'a str> {
    property_value(values, raw).or_else(|| {
        if !matches!(
            canonical_property_key(key),
            "facing_direction" | "cardinal_direction" | "block_face"
        ) {
            return None;
        }
        if let Some(n) = super::args::java_parse_int(raw) {
            DIRECTIONS
                .get(usize::try_from(n).ok()?)
                .filter(|d| values.iter().any(|v| v == *d))
                .copied()
        } else {
            let index = DIRECTIONS.iter().position(|d| *d == raw)?;
            // Numeric match on the registry entry, not an exact
            // `index.to_string()` lookup: a registry spelling the
            // int `5` canonicalises onto (`05`, `+5`, see
            // [`property_value`]) must resolve the name `east`
            // onto that same entry instead of rejecting it, and
            // borrowing the entry drops the per-call allocation
            // the formatted text needed.
            values
                .iter()
                .find(|v| {
                    v.parse::<i32>()
                        .is_ok_and(|m| usize::try_from(m).ok() == Some(index))
                })
                .map(String::as_str)
        }
    })
}
/// One pass over the bytes (the shape check used to scan a name
/// three times: all-bytes, first byte, last byte).
fn is_valid_name_shape(s: &str) -> bool {
    let mut bytes = s.bytes();
    let Some(first) = bytes.next() else {
        return false;
    };
    if !(first.is_ascii_alphanumeric() || first == b'_') {
        return false;
    }
    let mut last = first;
    for b in bytes {
        if !(b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.')) {
            return false;
        }
        last = b;
    }
    last.is_ascii_alphanumeric() || last == b'_'
}
/// A vague property key's shape: a plain name or one namespaced
/// `ns:name`, each segment alphanumeric/`_` with interior `-`/`.`
/// separators. Every real Bedrock state key (and Java property name)
/// has this shape; anything else (`:`, `a:b:c`, `minecraft:`, `..`,
/// a quoted `"a b"`) is malformed syntax, not an unknown-but-shaped
/// state the Bedrock caller would silently drop while applying the
/// rest of the list.
fn is_valid_property_key(key: &str) -> bool {
    let mut segments = key.split(':');
    match (segments.next(), segments.next(), segments.next()) {
        (Some(name), None, None) => is_valid_name_shape(name),
        (Some(ns), Some(name), None) => {
            is_valid_name_shape(ns) && is_valid_name_shape(name)
        }
        _ => false,
    }
}
/// A vague property value's shape: an enum/bool name (the key
/// segment shape above, without a namespace) or a signed integer
/// (`+1`, `-1`, `01` — the spellings `property_value`'s Java int
/// parse accepts for a concrete property). Every real block-state
/// value has this shape; anything else (`"a b"`, `"a:b"`, `..`,
/// `-`, `a+b`, a quoted `" "`) can never match a state, so shaping
/// it would hand the Bedrock caller a bogus state it silently
/// drops/coerces to the default while applying the rest of the
/// list — the same silent-drop the key-shape check prevents. The
/// integer spellings are the Java parse's own, not an ASCII-only
/// copy of it: `Integer.parseInt` takes BMP decimal digits, so
/// the inline form and [`validate_properties`] accept `[age=١]`
/// while an ASCII shape check rejected the same state in the
/// separate `[states]` token.
fn is_valid_property_value(value: &str) -> bool {
    // The common enum/bool/unsigned-int spellings pass the shape
    // check, so the Java int parse (a full scan with digit-value
    // lookups) only runs as the fallback for the spellings the
    // shape rejects: signed ints (`+1`, and the overflowing
    // `+9999999999` the Java parse itself refuses) and BMP-digit
    // ints (`١`, `+١`).
    if is_valid_name_shape(value) {
        return true;
    }
    if let Some(digits) = value.strip_prefix(['-', '+']) {
        if !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit()) {
            return true;
        }
    }
    super::args::java_parse_int(value).is_some()
}
/// Property key: quoted (`"minecraft:cardinal_direction"`) or bare.
/// Bedrock state keys are namespaced, and the registries built by the
/// Bedrock caller carry that spelling, so a bare key must keep its
/// `:` instead of stopping at it (`read_string`'s unquoted charset
/// has no colon, which made `[minecraft:cardinal_direction=east]`
/// an unknown property inline and dropped the whole separate
/// `[states]` token as malformed). Java property names never contain
/// a colon, so this only accepts input that previously errored. A
/// malformed quoted key (unterminated, bad escape) rewinds to the
/// opening quote, as the unknown/duplicate key errors rewind to the
/// key start: suggestions offset from the reader cursor, so leaving
/// it at the end of the half-typed `"minecraft:o` appended the
/// completion after it (`["minecraft:oopen_bit=`) instead of
/// replacing the partial key.
fn read_property_key(reader: &mut Reader) -> CmdResult<String> {
    if reader.can_read() && matches!(reader.peek(), '"' | '\'') {
        let start = reader.cursor;
        return match reader.read_string() {
            Ok(key) => Ok(key),
            Err(e) => {
                reader.cursor = start;
                Err(e)
            }
        };
    }
    let start = reader.cursor;
    while reader.can_read() {
        let c = reader.peek();
        if !(c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.' | '+' | ':')) {
            break;
        }
        reader.skip();
    }
    Ok(reader.string[start..reader.cursor].to_owned())
}
/// addSuggestions: every value (integers as integer suggestions), each
/// once, unfiltered by the typed text. Vanilla's `addSuggestions`
/// suggests the property's whole value set; Brigadier's
/// `SuggestionsBuilder.suggest` drops only a suggestion exactly equal
/// to the remaining text (the prefix filtering in vanilla suggestions
/// is `SharedSuggestionProvider`'s, used for property names and
/// resources, not values). So a half-typed `facing=n` still suggests
/// `south` beside `north`, and `facing=NORTH` re-suggests `north`
/// (the equal-drop is case-sensitive).
fn add_values(
    builder: &mut SuggestionsBuilder,
    key: &str,
    values: &[impl AsRef<str>],
) {
    let remaining = builder.remaining();
    // Borrowed for the usual already-lowercase ASCII remainder:
    // `remaining_lower()` allocated a fresh `String` on every
    // value-suggestion request even when nothing could change.
    let remaining_lower = lower_cow(remaining);
    // The direction states parse in either spelling (see
    // [`normalized_property_value`]: int `5` beside string `east`),
    // so a half-typed alternate spelling must complete too:
    // `facing_direction=ea` on the int-registered state suggested
    // nothing for input the parser itself accepts. Only the
    // alternate of a value the block actually takes is offered,
    // and only once something is typed — untyped suggestions keep
    // the definition's own spellings, as property names do.
    // A quoted value (`facing_direction="ea`, the Bedrock spelling)
    // completes against its unquoted text; the quote itself is part
    // of the token the suggestion replaces, so an exactly-typed
    // quoted alternate (`"east`) is still suggested, unlike the
    // complete unquoted spelling. That drop is the builder's own
    // case-sensitive exact-remaining rule (see the doc comment
    // above), so it must not be pre-applied on the lowercased
    // text: `facing_direction=EAST` re-suggests `east` to replace
    // the upper-case spelling, exactly as `facing=NORTH`
    // re-suggests `north` among the definition's values. The
    // numeric alternate canonicalises the same way: the parser
    // accepts the quoted Bedrock spelling `block_face="01"`/`"+1"`
    // (Java int spellings, see [`property_value`]) on the
    // string-registered state, so a half-typed `"01` re-suggests
    // the canonical `1` to replace it, as the integer path
    // re-suggests `1` for `age="01`. A closing quote is part of
    // the typed token, not the prefix (as for property names in
    // [`typed_property_prefix`]): `facing_direction="ea"` must
    // complete to `east` exactly as the unterminated `"ea` does,
    // instead of matching against `ea"` and offering no alternate.
    // Text after the closing quote (`"ea"x`, a mismatched `'`)
    // keeps the prefix unmatchable.
    let typed_lower = match remaining_lower.strip_prefix(['"', '\'']) {
        Some(rest) => {
            let quote = remaining_lower.as_bytes()[0] as char;
            rest.strip_suffix(quote).unwrap_or(rest)
        }
        None => &*remaining_lower,
    };
    // Borrowed static spellings (see `DIRECTION_IDS`): the
    // alternate of every value used to be materialised as a fresh
    // `String` before the prefix/duplicate checks dropped most of
    // them, on every direction value-suggestion request.
    let mut alternates: Vec<&'static str> = Vec::new();
    if !typed_lower.is_empty()
        && matches!(
            canonical_property_key(key),
            "facing_direction" | "cardinal_direction" | "block_face"
        )
    {
        // Parsed once, not per value. The alternates are already
        // lowercase ASCII, so they match `typed_lower` directly.
        let typed_int = super::args::java_parse_int(typed_lower);
        for v in values {
            let alternate = if let Some(index) =
                DIRECTIONS
                    .iter()
                    .position(|d| *d == AsRef::<str>::as_ref(v))
            {
                Some(DIRECTION_IDS[index])
            } else if let Some(n) =
                super::args::java_parse_int(AsRef::<str>::as_ref(v))
            {
                usize::try_from(n)
                    .ok()
                    .and_then(|i| DIRECTIONS.get(i).copied())
            } else {
                None
            };
            if let Some(alternate) = alternate {
                // A non-canonical numeric spelling of the alternate
                // (`01`, `+1`, a BMP digit) completes to its
                // canonical form, as in the comment above; a name
                // alternate never parses as an int, so this only
                // fires for the numeric spelling.
                let canonical_numeric = typed_int
                    .is_some_and(|n| alternate.parse::<i32>().is_ok_and(|m| m == n));
                // Case-sensitive against the actual remaining text
                // (quote included), not `typed_lower`: see above.
                if alternate != remaining
                    && (alternate.starts_with(typed_lower) || canonical_numeric)
                    && !alternates.contains(&alternate)
                    && !values
                        .iter()
                        .any(|v| AsRef::<str>::as_ref(v) == alternate)
                {
                    alternates.push(alternate);
                }
            }
        }
    }
    // An alternate spelling beside the definition's values is a
    // string suggestion; the pure-int path only applies when no
    // alternate is being completed.
    if alternates.is_empty() {
        if let Some(ints) = int_property_values(values) {
            // Deduped by value: integer values are suggested in
            // canonical form, so distinct registry spellings of
            // one value (`01` beside `1`, `+1` beside `1`) must
            // not suggest it twice. Brigadier's exact-remaining
            // drop applies to that canonical text, not the
            // registry spelling — and `suggest_int` does not apply
            // it itself — so only a remaining text that already is
            // the canonical spelling (`1`, not `01`/`+1`/`-0`)
            // drops its value, which is re-suggested to replace a
            // non-canonical spelling. Comparing the parsed ints
            // does both checks without formatting every value into
            // a throwaway string just to dedupe and compare it.
            let exact_remaining = match remaining.as_bytes() {
                [b'0'] => Some(0),
                [b'-', b'1'..=b'9', ..] | [b'1'..=b'9', ..] => {
                    remaining.parse::<i32>().ok()
                }
                _ => None,
            };
            for (index, &n) in ints.iter().enumerate() {
                if ints[..index].contains(&n) {
                    continue;
                }
                if exact_remaining != Some(n) {
                    builder.suggest_int(n);
                }
            }
            return;
        }
    }
    // No `seen` set: the alternates above are already
    // deduplicated and checked disjoint from `values`, so only
    // the values themselves can repeat, and each is deduped
    // against the earlier entries in place. The set this
    // replaced allocated a `Vec` (and grew it) on every
    // string-value suggestion request to re-derive that.
    // The builder drops a suggestion exactly equal to the
    // remaining text; every other value is suggested,
    // typed prefix or not (see the doc comment above).
    for (index, v) in values.iter().enumerate() {
        let v = AsRef::<str>::as_ref(v);
        if values[..index]
            .iter()
            .any(|earlier| AsRef::<str>::as_ref(earlier) == v)
        {
            continue;
        }
        builder.suggest(v.to_owned());
    }
    for alternate in alternates {
        builder.suggest(alternate.to_owned());
    }
}

impl<'r, 'a> BlockParser<'r, 'a> {
    fn new(
        reader: &'r mut Reader<'a>,
        reg: &'r Registries,
        for_testing: bool,
        allow_nbt: bool,
    ) -> Self {
        Self {
            reader,
            reg,
            for_testing,
            allow_nbt,
            id: String::new(),
            definition: None,
            properties: Vec::new(),
            vague: Vec::new(),
            tag: None,
            nbt: None,
            sugg: Sugg::Nothing,
        }
    }

    fn tag_members(&self) -> &'r [String] {
        match &self.tag {
            Some(t) => self
                .reg
                .block_tag_members
                .get(t)
                .map(Vec::as_slice)
                .unwrap_or(&[]),
            None => &[],
        }
    }
    fn block_props(&self, id: &str) -> &'r [(String, Vec<String>)] {
        self.reg.blocks.get(id).map(Vec::as_slice).unwrap_or(&[])
    }

    fn parse_inner(&mut self) -> CmdResult<()> {
        self.sugg = if self.for_testing {
            Sugg::BlockIdOrTag
        } else {
            Sugg::Item
        };
        if self.reader.can_read() && self.reader.peek() == '#' {
            self.read_tag()?;
            self.sugg = Sugg::OpenVaguePropertiesOrNbt;
            if self.reader.can_read() && self.reader.peek() == '[' {
                self.read_vague_properties()?;
                self.sugg = Sugg::OpenNbt;
            }
        } else {
            self.read_block()?;
            self.sugg = Sugg::OpenPropertiesOrNbt;
            if self.reader.can_read() && self.reader.peek() == '[' {
                self.read_properties()?;
                self.sugg = Sugg::OpenNbt;
            }
        }
        if self.allow_nbt && self.reader.can_read() && self.reader.peek() == '{' {
            self.sugg = Sugg::Nothing;
            let start = self.reader.cursor;
            super::snbt::parse_compound_argument(self.reader)?;
            self.nbt = Some(self.reader.string[start..self.reader.cursor].to_owned());
        }
        Ok(())
    }

    /// The single owner of the tag-vs-block result decision for
    /// the consuming parse entry point.
    fn build_input(
        id: String,
        properties: Vec<(String, String)>,
        tag: Option<String>,
        vague: Vec<(String, String)>,
        nbt: Option<String>,
    ) -> BlockInput {
        match tag {
            Some(t) => BlockInput {
                id: t,
                properties: vague,
                tag: true,
                nbt,
            },
            None => BlockInput {
                id,
                properties,
                tag: false,
                nbt,
            },
        }
    }

    fn parse_owned(mut self) -> CmdResult<BlockInput> {
        self.parse_inner()?;
        Ok(Self::build_input(
            self.id,
            self.properties,
            self.tag,
            self.vague,
            self.nbt,
        ))
    }

    fn read_block(&mut self) -> CmdResult<()> {
        let start = self.reader.cursor;
        self.id = read_identifier(self.reader)?;
        match self.reg.blocks.get(&self.id) {
            Some(props) => {
                self.definition = Some(props);
                Ok(())
            }
            None => {
                self.reader.cursor = start;
                Err(CommandError::tr_at(
                    "argument.block.id.invalid",
                    &[&self.id],
                    self.reader,
                ))
            }
        }
    }
    fn read_tag(&mut self) -> CmdResult<()> {
        if !self.for_testing {
            return Err(CommandError::tr_at(
                "argument.block.tag.disallowed",
                &[],
                self.reader,
            ));
        }
        let start = self.reader.cursor;
        self.reader.expect('#')?;
        self.sugg = Sugg::Tag;
        // `read_identifier` rewinds only to just past '#'; rewind to the
        // '#' itself, as the unknown-tag branch below does, so the
        // suggestion offset/remaining text still include the prefix
        // `suggest_resources` matches against. The error keeps its own
        // cursor at the identifier start.
        let id = match read_identifier(self.reader) {
            Ok(id) => id,
            Err(e) => {
                self.reader.cursor = start;
                return Err(e);
            }
        };
        if !self.reg.tags("minecraft:block").contains(&id) {
            self.reader.cursor = start;
            return Err(CommandError::tr_at(
                "arguments.block.tag.unknown",
                &[&id],
                self.reader,
            ));
        }
        self.tag = Some(id);
        Ok(())
    }
    fn read_properties(&mut self) -> CmdResult<()> {
        self.reader.skip();
        self.sugg = Sugg::PropertyNameOrEnd;
        self.reader.skip_whitespace();
        let definition = self.definition.map(Vec::as_slice).unwrap_or(&[]);
        // A comma must be followed by another property: `[facing=north,]`
        // is not a closed list with a stray comma, it is a missing
        // property (vanilla reads an empty key there and rejects it as
        // unknown). Only the initial `[]` may close immediately.
        let mut after_comma = false;
        while self.reader.can_read() && (self.reader.peek() != ']' || after_comma) {
            after_comma = false;
            self.reader.skip_whitespace();
            let key_start = self.reader.cursor;
            let key = read_property_key(self.reader)?;
            let Some((index, (name, values))) = find_property(definition, &key) else {
                self.reader.cursor = key_start;
                return Err(CommandError::tr_at(
                    "argument.block.property.unknown",
                    &[&self.id, &key],
                    self.reader,
                ));
            };
            let canonical_key = canonical_property_key(&key);
            if self
                .properties
                .iter()
                .any(|(n, _)| canonical_property_key(n) == canonical_key)
            {
                self.reader.cursor = key_start;
                return Err(CommandError::tr_at(
                    "argument.block.property.duplicate",
                    &[&key, &self.id],
                    self.reader,
                ));
            }
            self.reader.skip_whitespace();
            self.sugg = Sugg::Equals;
            if !self.reader.can_read() || self.reader.peek() != '=' {
                return Err(CommandError::tr_at(
                    "argument.block.property.novalue",
                    &[&key, &self.id],
                    self.reader,
                ));
            }
            self.reader.skip();
            self.reader.skip_whitespace();
            self.sugg = Sugg::PropertyValues(index);
            let start = self.reader.cursor;
            // A malformed quoted value rewinds to its opening
            // quote, as the invalid-value error below does, so
            // value suggestions replace the half-typed `"nor`
            // instead of appending after it (`facing="nornorth`).
            let raw = match self.reader.read_string() {
                Ok(raw) => raw,
                Err(e) => {
                    self.reader.cursor = start;
                    return Err(e);
                }
            };
            match normalized_property_value(&key, values, &raw) {
                // The definition's own spelling, so a bare/prefixed
                // respelling reaches the caller under the state
                // table's key (an exact alias keeps its spelling
                // and the caller maps it back as before). The
                // common exact spelling moves the typed key
                // instead of cloning the definition name and
                // dropping the key; the value does the same when
                // the typed spelling already is the registry
                // spelling, and only a canonicalised spelling
                // (`01` onto `1`, `east` onto `5`) owns a copy
                // of the borrowed registry form.
                Some(v) => {
                    let property = if key == *name { key } else { name.clone() };
                    let value = if v == raw { raw } else { v.to_owned() };
                    self.properties.push((property, value));
                }
                None => {
                    self.reader.cursor = start;
                    return Err(CommandError::tr_at(
                        "argument.block.property.invalid",
                        &[&self.id, &raw, &key],
                        self.reader,
                    ));
                }
            }
            self.sugg = Sugg::NextPropertyOrEnd;
            self.reader.skip_whitespace();
            if self.reader.can_read() {
                if self.reader.peek() != ',' {
                    if self.reader.peek() != ']' {
                        return Err(CommandError::tr_at(
                            "argument.block.property.unclosed",
                            &[],
                            self.reader,
                        ));
                    }
                    break;
                }
                self.reader.skip();
                after_comma = true;
                self.sugg = Sugg::PropertyName;
            }
        }
        if self.reader.can_read() {
            self.reader.skip();
            Ok(())
        } else {
            Err(CommandError::tr_at(
                "argument.block.property.unclosed",
                &[],
                self.reader,
            ))
        }
    }
    fn read_vague_properties(&mut self) -> CmdResult<()> {
        // Vague-property errors name the tag being tested
        // (`self.tag`, else `self.id`), never a placeholder.
        self.reader.skip();
        self.sugg = Sugg::VaguePropertyNameOrEnd;
        let mut value_start: Option<usize> = None;
        self.reader.skip_whitespace();
        // Same trailing-comma rule as `read_properties`: after a comma
        // a property is required, so `[axis=y,]` is malformed instead
        // of silently shaping the states before the comma.
        let mut after_comma = false;
        while self.reader.can_read() && (self.reader.peek() != ']' || after_comma) {
            after_comma = false;
            self.reader.skip_whitespace();
            let key_start = self.reader.cursor;
            let key = read_property_key(self.reader)?;
            if !is_valid_property_key(&key)
                && (!key.is_empty()
                    || (self.reader.can_read() && self.reader.peek() == '='))
            {
                // `[=true]` / `[""=true]` / `[:=true]` / `[a:b:c=1]`:
                // no state has an empty or malformed name; shaping it
                // would hand the caller a bogus state it silently
                // drops instead of rejecting the whole list. (An empty
                // key not followed by `=` falls through to the novalue
                // error below, as in vanilla.)
                self.reader.cursor = key_start;
                return Err(CommandError::tr_at(
                    "argument.block.property.unknown",
                    &[&self.tag.as_deref().unwrap_or(&self.id), &key],
                    self.reader,
                ));
            }
            let canonical_key = canonical_property_key(&key);
            if self
                .vague
                .iter()
                .any(|(n, _)| canonical_property_key(n) == canonical_key)
            {
                self.reader.cursor = key_start;
                return Err(CommandError::tr_at(
                    "argument.block.property.duplicate",
                    &[&key, &self.tag.as_deref().unwrap_or(&self.id)],
                    self.reader,
                ));
            }
            self.reader.skip_whitespace();
            if !self.reader.can_read() || self.reader.peek() != '=' {
                self.reader.cursor = key_start;
                return Err(CommandError::tr_at(
                    "argument.block.property.novalue",
                    &[&key, &self.tag.as_deref().unwrap_or(&self.id)],
                    self.reader,
                ));
            }
            self.reader.skip();
            self.reader.skip_whitespace();
            // Push the key now (empty placeholder value, filled in
            // below once validated) so the suggestion state can
            // index it instead of cloning it; see
            // `Sugg::VaguePropertyValue`. The placeholder is never
            // observable as a shaped state: every error below
            // returns before the caller can take `vague`, and
            // `fill_suggestions` excludes this entry from its
            // used-property set, as it did when the key was not
            // pushed until after its value.
            let index = self.vague.len();
            self.vague.push((key, String::new()));
            self.sugg = Sugg::VaguePropertyValue(index);
            value_start = Some(self.reader.cursor);
            // Same quoted-value rewind as `read_properties`: the
            // unclosed-list path below already rewinds to the value
            // start, but a quote error returned with the cursor at
            // the end, so suggestions appended after `"y`.
            let value = match self.reader.read_string() {
                Ok(value) => value,
                Err(e) => {
                    self.reader.cursor = value_start.unwrap_or(self.reader.cursor);
                    return Err(e);
                }
            };
            // Whitespace may sit between the value and its
            // terminator (`[axis=y ]`), so skip it before the
            // terminated-empty check below: checking the immediate
            // peek let `[axis= ]` / `["axis"="" ,...]` slip past
            // (peek is the space) and shape a bogus empty state.
            self.reader.skip_whitespace();
            if value.is_empty()
                && self.reader.can_read()
                && matches!(self.reader.peek(), ',' | ']')
            {
                // `["open_bit"=]`: a terminated empty value is
                // malformed, not a state the caller coerces to the
                // default. An empty value at end of input keeps the
                // unclosed-list path below, whose rewind to the value
                // start is what value suggestions rely on.
                self.reader.cursor = value_start.unwrap_or(self.reader.cursor);
                return Err(CommandError::tr_at(
                    "argument.block.property.novalue",
                    &[
                        &self.vague[index].0,
                        &self.tag.as_deref().unwrap_or(&self.id),
                    ],
                    self.reader,
                ));
            }
            if !value.is_empty() && !is_valid_property_value(&value) {
                // `["axis"="a b"]` / `[axis=..]` / `[axis=a+b]`: no
                // state takes a malformed value; shaping it would
                // let the caller drop that state (coercing to the
                // default) and apply the rest. Rewind to the value
                // start, as the concrete invalid-value error does,
                // so value suggestions see the typed text. (An empty
                // value at end of input keeps the unclosed-list
                // path below.)
                self.reader.cursor = value_start.unwrap_or(self.reader.cursor);
                return Err(CommandError::tr_at(
                    "argument.block.property.invalid",
                    &[
                        &self.tag.as_deref().unwrap_or(&self.id),
                        &value,
                        &self.vague[index].0,
                    ],
                    self.reader,
                ));
            }
            self.vague[index].1 = value;
            self.reader.skip_whitespace();
            if self.reader.can_read() {
                value_start = None;
                if self.reader.peek() != ',' {
                    if self.reader.peek() != ']' {
                        return Err(CommandError::tr_at(
                            "argument.block.property.unclosed",
                            &[],
                            self.reader,
                        ));
                    }
                    break;
                }
                self.reader.skip();
                after_comma = true;
                self.sugg = Sugg::VaguePropertyName;
            }
        }
        if self.reader.can_read() {
            self.reader.skip();
            Ok(())
        } else {
            if let Some(v) = value_start {
                self.reader.cursor = v;
            }
            Err(CommandError::tr_at(
                "argument.block.property.unclosed",
                &[],
                self.reader,
            ))
        }
    }

    fn has_block_entity(&self) -> bool {
        if self.tag.is_none() {
            return self.reg.block_entities.contains(&self.id);
        }
        self.tag_members()
            .iter()
            .any(|b| self.reg.block_entities.contains(b))
    }

    fn fill_suggestions(&self, builder: &mut SuggestionsBuilder) {
        let mut b = builder.offset(self.reader.cursor);
        let empty = b.remaining().is_empty();
        let definition = self.definition.map(Vec::as_slice).unwrap_or(&[]);
        match &self.sugg {
            Sugg::Nothing => {}
            Sugg::Item => {
                suggest_resources(&mut b, self.reg.blocks.keys(), "");
            }
            Sugg::Tag => suggest_resources(&mut b, self.reg.tags("minecraft:block"), "#"),
            Sugg::BlockIdOrTag => {
                suggest_resources(&mut b, self.reg.tags("minecraft:block"), "#");
                suggest_resources(&mut b, self.reg.blocks.keys(), "");
            }
            Sugg::OpenVaguePropertiesOrNbt => {
                if empty && self.tag.is_some() {
                    let members = self.tag_members();
                    if members.iter().any(|m| !self.block_props(m).is_empty()) {
                        b.suggest("[");
                    }
                    if self.allow_nbt && self.has_block_entity() {
                        b.suggest("{");
                    }
                }
            }
            Sugg::OpenNbt => {
                if empty && self.allow_nbt && self.has_block_entity() {
                    b.suggest("{");
                }
            }
            Sugg::OpenPropertiesOrNbt => {
                if empty {
                    if !definition.is_empty() {
                        b.suggest("[");
                    }
                    if self.allow_nbt && self.has_block_entity() {
                        b.suggest("{");
                    }
                }
            }
            Sugg::PropertyNameOrEnd | Sugg::PropertyName => {
                if matches!(self.sugg, Sugg::PropertyNameOrEnd) && empty {
                    b.suggest("]");
                }
                // Borrowed when already lowercase (see `add_values`).
                let remaining_lower = lower_cow(b.remaining());
                let (quote, prefix) = typed_property_prefix(&remaining_lower);
                // One suggestion per canonical property: the alias
                // spelling of an already-used (or already-suggested)
                // property would only parse as a duplicate. The
                // used canonical forms are computed once, not
                // re-derived per definition entry. A canonical
                // property is marked seen even when no spelling
                // matches the prefix: every spelling of one
                // canonical property shares the same candidate set
                // in `property_spelling`, so a duplicate entry
                // (alias or prefixed) could only repeat the same
                // no-match check.
                let used: Vec<&str> = self
                    .properties
                    .iter()
                    .map(|(n, _)| canonical_property_key(n))
                    .collect();
                let mut seen: Vec<&str> = Vec::new();
                for (name, _) in definition {
                    let canonical = canonical_property_key(name);
                    if !seen.contains(&canonical) && !used.contains(&canonical) {
                        seen.push(canonical);
                        if let Some(spelling) = property_spelling(name, prefix) {
                            suggest_property_name(&mut b, spelling, quote);
                        }
                    }
                }
            }
            Sugg::VaguePropertyNameOrEnd | Sugg::VaguePropertyName => {
                if matches!(self.sugg, Sugg::VaguePropertyNameOrEnd) && empty {
                    b.suggest("]");
                }
                // Borrowed when already lowercase (see `add_values`).
                let remaining_lower = lower_cow(b.remaining());
                let (quote, prefix) = typed_property_prefix(&remaining_lower);
                // Tag members commonly share property names; suggest each once.
                // Used canonical forms once, not per member property.
                // As in the concrete branch above, a canonical
                // property is marked seen even on no match, so a
                // prefix matching nothing is not re-checked
                // against the same property of every tag member.
                let used: Vec<&str> = self
                    .vague
                    .iter()
                    .map(|(n, _)| canonical_property_key(n))
                    .collect();
                let mut seen: Vec<&str> = Vec::new();
                for m in self.tag_members() {
                    for (name, _) in self.block_props(m) {
                        let canonical = canonical_property_key(name);
                        if !seen.contains(&canonical) && !used.contains(&canonical) {
                            seen.push(canonical);
                            if let Some(spelling) = property_spelling(name, prefix) {
                                suggest_property_name(&mut b, spelling, quote);
                            }
                        }
                    }
                }
            }
            Sugg::Equals => {
                if empty {
                    b.suggest("=");
                }
            }
            Sugg::PropertyValues(index) => {
                // The definition entry the typed key resolved to:
                // its canonical form is the typed key's, so the
                // direction-alternate check in `add_values` sees
                // the same property a respelled key named.
                if let Some((name, values)) = definition.get(*index) {
                    add_values(&mut b, name, values);
                }
            }
            Sugg::NextPropertyOrEnd => {
                if empty {
                    b.suggest("]");
                    // Alias spellings are one property, so the comma
                    // is only offered while a canonical property
                    // remains. Only whether the distinct count
                    // exceeds the properties already given matters,
                    // so stop at the first canonical property past
                    // that count instead of scanning the whole
                    // definition into an allocated distinct set on
                    // every such request; duplicates are recognised
                    // against the earlier entries in place, as
                    // `add_values` dedupes its values.
                    let mut distinct = 0;
                    for (index, (name, _)) in definition.iter().enumerate() {
                        let canonical = canonical_property_key(name);
                        if definition[..index]
                            .iter()
                            .any(|(earlier, _)| {
                                canonical_property_key(earlier) == canonical
                            })
                        {
                            continue;
                        }
                        distinct += 1;
                        if distinct > self.properties.len() {
                            b.suggest(",");
                            break;
                        }
                    }
                }
            }
            Sugg::VaguePropertyValue(index) => {
                // The key was pushed before its value was read (see
                // `read_vague_properties`); it is not a used
                // property yet, so exclude its own entry or the
                // "," offered beside the values of a tag whose
                // members carry only this property would vanish.
                let key = self
                    .vague
                    .get(*index)
                    .map_or("", |(name, _)| name.as_str());
                let used: Vec<&str> = self
                    .vague
                    .iter()
                    .enumerate()
                    .filter(|(i, _)| i != index)
                    .map(|(_, (n, _))| canonical_property_key(n))
                    .collect();
                let canonical_key = canonical_property_key(key);
                let mut more = false;
                // Collect each distinct value once across all tag members
                // instead of re-suggesting shared values per member.
                // Borrowed from the registry: cloning every distinct
                // value on every suggestion request was pure overhead,
                // as `add_values` only reads them.
                let mut values: Vec<&str> = Vec::new();
                for m in self.tag_members() {
                    let props = self.block_props(m);
                    // Alias/prefixed spellings are the same property
                    // (`axis` typed, `pillar_axis` registered), so
                    // match canonically or no values are suggested.
                    if let Some((_, member_values)) = props
                        .iter()
                        .find(|(n, _)| canonical_property_key(n) == canonical_key)
                    {
                        for v in member_values {
                            if !values.contains(&v.as_str()) {
                                values.push(v.as_str());
                            }
                        }
                    }
                    if !more {
                        more = props
                            .iter()
                            .any(|(n, _)| !used.contains(&canonical_property_key(n)));
                    }
                }
                add_values(&mut b, key, &values);
                // The unclosed-list rewind leaves the typed value as the
                // remaining text, so ","/"]" would replace that value
                // (e.g. `axis=y` -> `axis=]`) instead of appending after
                // it. Like every other punctuation branch, only offer
                // them when nothing remains to replace.
                if empty {
                    if more {
                        b.suggest(",");
                    }
                    b.suggest("]");
                }
            }
        }
        builder.add(b);
    }
}

/// BlockStateParser.parseForBlock / parseForTesting (the reader is rewound on errors).
pub fn parse(reader: &mut Reader, reg: &Registries, for_testing: bool) -> CmdResult<BlockInput> {
    let cursor = reader.cursor;
    let r = BlockParser::new(reader, reg, for_testing, true).parse_owned();
    if r.is_err() {
        reader.cursor = cursor;
    }
    r
}
/// The shared empty `Registries` for [`parse_property_list`]: the
/// vague-property reader never consults the registry (it shapes
/// keys/values only; validation is the caller's), so building a
/// fresh default — dozens of empty collections — on every
/// separate Bedrock `[states]` token was pure overhead on the
/// command path. One immutable shared instance serves every call
/// (the same pattern `args.rs` uses for its registry-free
/// adapters).
fn empty_registries() -> &'static Registries {
    static EMPTY: std::sync::OnceLock<Registries> = std::sync::OnceLock::new();
    EMPTY.get_or_init(Registries::default)
}
/// A standalone `[key=value,...]` property list with no block
/// definition to validate against: Bedrock's separate block-states
/// token (`["open_bit"=true,"facing"="east"]`), whose keys are
/// validated/coerced against the target block's state table by the
/// caller. This is the vague-property reader of the tag-predicate
/// path, so quoted keys/values, duplicate keys and unclosed lists
/// behave exactly as in `parse`; the reader is rewound on errors.
pub fn parse_property_list(reader: &mut Reader) -> CmdResult<Vec<(String, String)>> {
    let cursor = reader.cursor;
    let mut parser = BlockParser::new(reader, empty_registries(), true, false);
    let r = if parser.reader.can_read() && parser.reader.peek() == '[' {
        match parser.read_vague_properties() {
            Ok(()) => Ok(std::mem::take(&mut parser.vague)),
            Err(e) => Err(e),
        }
    } else {
        Err(CommandError::tr_at(
            "argument.block.property.unclosed",
            &[],
            parser.reader,
        ))
    };
    if r.is_err() {
        reader.cursor = cursor;
    }
    r
}
/// Validate a separately parsed `[states]` list (see
/// [`parse_property_list`]) against one block's registered state
/// definition, returning the properties under the definition's own
/// key spelling with registry-spelled values (an alias spelling
/// normalises onto the real definition key, whichever of the two
/// entries the registry listed first). A key the block does
/// not carry, a value it does not take, or a property already given
/// inline (`existing`, or earlier in the list, under any alias /
/// `minecraft:`-prefixed spelling) is an error: shaping such a list
/// and letting the caller drop the bogus entries would apply the
/// rest (or the default state) while claiming success. The one
/// coercion kept is the Bedrock caller's direction spelling for
/// `facing_direction`/`cardinal_direction`/`block_face` (int `5`
/// beside string `east`), shared with the inline parser through
/// [`normalized_property_value`].
pub fn validate_properties(
    reg: &Registries,
    block_id: &str,
    existing: &[(String, String)],
    properties: Vec<(String, String)>,
) -> CmdResult<Vec<(String, String)>> {
    let Some(definition) = reg.blocks.get(block_id) else {
        return Err(CommandError::tr(
            "argument.block.id.invalid",
            &[&block_id],
        ));
    };
    let mut out: Vec<(String, String)> = Vec::with_capacity(properties.len());
    for (key, value) in properties {
        let canonical = canonical_property_key(&key);
        if existing
            .iter()
            .chain(out.iter())
            .any(|(n, _)| canonical_property_key(n) == canonical)
        {
            return Err(CommandError::tr(
                "argument.block.property.duplicate",
                &[&key, &block_id],
            ));
        }
        // Prefer the real definition entry over its Java alias
        // entry (`pillar_axis` over `axis`, `minecraft:vertical_half`
        // over `half`) regardless of registration order: taking the
        // first canonical match returned the alias itself when a
        // registry listed the alias first, contradicting the
        // normalisation above. (The inline parser keeps the exact
        // typed spelling instead and lets its caller map aliases
        // back; this entry point promises no such second step.)
        // One pass: the first preferred (real-key) entry wins
        // outright; otherwise the first canonical entry is the
        // fallback (the two scans this replaced re-derived every
        // entry's canonical form).
        let mut fallback = None;
        let mut chosen = None;
        for entry in definition {
            if canonical_property_key(&entry.0) != canonical {
                continue;
            }
            if entry.0.strip_prefix("minecraft:").unwrap_or(&entry.0) == canonical {
                chosen = Some(entry);
                break;
            }
            if fallback.is_none() {
                fallback = Some(entry);
            }
        }
        let Some((name, values)) = chosen.or(fallback) else {
            return Err(CommandError::tr(
                "argument.block.property.unknown",
                &[&block_id, &key],
            ));
        };
        let normalized = normalized_property_value(&key, values, &value);
        let Some(normalized) = normalized else {
            return Err(CommandError::tr(
                "argument.block.property.invalid",
                &[&block_id, &value, &key],
            ));
        };
        // Exact key/value spellings move the owned pair instead
        // of cloning the definition's copies and dropping them,
        // as the inline parser already did for the key; only a
        // respelled key or canonicalised value owns a copy.
        let property = if key == *name { key } else { name.clone() };
        let value = if normalized == value {
            value
        } else {
            normalized.to_owned()
        };
        out.push((property, value));
    }
    Ok(out)
}
/// BlockStateParser.fillSuggestions.
pub(crate) fn suggest(builder: &mut SuggestionsBuilder, reg: &Registries, for_testing: bool) {
    let mut reader = Reader {
        string: builder.input,
        cursor: builder.start,
    };
    let mut parser = BlockParser::new(&mut reader, reg, for_testing, true);
    let _ = parser.parse_inner();
    parser.fill_suggestions(builder);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reg() -> Registries {
        let mut r = Registries::default();
        let axis = || vec![("axis".to_owned(), vec!["x".into(), "y".into(), "z".into()])];
        r.blocks.insert("minecraft:oak_log".into(), axis());
        r.blocks.insert("minecraft:spruce_log".into(), axis());
        r.blocks.insert(
            "minecraft:oak_stairs".into(),
            vec![("facing".into(), vec!["north".into(), "south".into()])],
        );
        r.block_tags = vec!["minecraft:logs".into()];
        r.block_tag_members.insert(
            "minecraft:logs".into(),
            vec!["minecraft:oak_log".into(), "minecraft:spruce_log".into()],
        );
        r
    }

    #[test]
    fn parses_block_and_tag_through_shared_result_owner() {
        let r = reg();
        let mut reader = Reader::new("minecraft:oak_stairs[facing=north]");
        let input = parse(&mut reader, &r, false).unwrap();
        assert_eq!(input.id, "minecraft:oak_stairs");
        assert_eq!(input.properties, [("facing".into(), "north".into())]);
        assert!(!input.tag);

        let mut reader = Reader::new("#minecraft:logs[axis=y]");
        let input = parse(&mut reader, &r, true).unwrap();
        assert_eq!(input.id, "minecraft:logs");
        assert_eq!(input.properties, [("axis".into(), "y".into())]);
        assert!(input.tag);
    }

    #[test]
    fn property_list_parses_bedrock_quoted_states() {
        // Bedrock separate [states] token: quoted keys/values, no
        // block definition to validate against.
        let mut reader = Reader::new("[\"open_bit\"=true,\"facing\"=\"east\"]");
        assert_eq!(
            parse_property_list(&mut reader).unwrap(),
            [
                ("open_bit".into(), "true".into()),
                ("facing".into(), "east".into())
            ]
        );
        assert_eq!(reader.cursor, reader.string.len());
        // Duplicate key and missing bracket rewind the reader.
        for bad in ["[axis=y,axis=x]", "axis=y", "[axis=y"] {
            let mut reader = Reader::new(bad);
            assert!(parse_property_list(&mut reader).is_err(), "{bad}");
            assert_eq!(reader.cursor, 0, "{bad}");
        }
    }

    #[test]
    fn namespaced_state_keys_parse_bare_and_quoted() {
        // Bedrock registries carry namespaced state keys; the bare
        // spelling must not stop at the ':' (inline form), and the
        // separate [states] token must not be dropped as malformed.
        let mut r = reg();
        r.blocks.insert(
            "minecraft:oak_door".into(),
            vec![(
                "minecraft:cardinal_direction".into(),
                vec!["north".into(), "east".into()],
            )],
        );
        for input in [
            "minecraft:oak_door[minecraft:cardinal_direction=east]",
            "minecraft:oak_door[\"minecraft:cardinal_direction\"=east]",
        ] {
            let mut reader = Reader::new(input);
            let parsed = parse(&mut reader, &r, false).unwrap();
            assert_eq!(
                parsed.properties,
                [("minecraft:cardinal_direction".into(), "east".into())],
                "{input}"
            );
        }
        let mut reader = Reader::new("[minecraft:cardinal_direction=east]");
        assert_eq!(
            parse_property_list(&mut reader).unwrap(),
            [("minecraft:cardinal_direction".into(), "east".into())]
        );
    }

    #[test]
    fn trailing_comma_and_empty_key_or_value_are_malformed() {
        let r = reg();
        // Concrete list: a comma requires another property.
        for bad in [
            "minecraft:oak_stairs[facing=north,]",
            "minecraft:oak_stairs[facing=north, ]",
            "minecraft:oak_stairs[,]",
        ] {
            let mut reader = Reader::new(bad);
            assert!(parse(&mut reader, &r, false).is_err(), "{bad}");
            assert_eq!(reader.cursor, 0, "{bad}");
        }
        // Vague / Bedrock [states] list: trailing comma, empty key
        // and terminated empty value reject the whole list instead
        // of shaping bogus states the caller silently drops.
        for bad in [
            "[axis=y,]",
            "[axis=y, ]",
            "[=true]",
            "[\"\"=true]",
            "[\"open_bit\"=]",
            "[axis=,facing=east]",
            // Malformed key shapes: shaping these would let the
            // caller drop the bogus state and apply the rest.
            "[:=true]",
            "[a:b:c=1]",
            "[minecraft:=east]",
            "[:east=1]",
            "[\"a b\"=1]",
            "[..=1]",
            "[-=1]",
            "[axis-=y]",
            "#minecraft:logs[axis=y,]",
        ] {
            if bad.starts_with('#') {
                let mut reader = Reader::new(bad);
                assert!(parse(&mut reader, &r, true).is_err(), "{bad}");
                assert_eq!(reader.cursor, 0, "{bad}");
            } else {
                let mut reader = Reader::new(bad);
                assert!(parse_property_list(&mut reader).is_err(), "{bad}");
                assert_eq!(reader.cursor, 0, "{bad}");
            }
        }
        // The well-formed neighbours still parse, including `[]`.
        for good in ["[]", "[axis=y]", "[ axis = y ]"] {
            let mut reader = Reader::new(good);
            assert!(parse_property_list(&mut reader).is_ok(), "{good}");
        }
        let mut reader = Reader::new("minecraft:oak_stairs[]");
        assert!(parse(&mut reader, &r, false).is_ok());
    }

    #[test]
    fn vague_duplicate_error_rewinds_reader() {
        let r = reg();
        let mut reader = Reader::new("#minecraft:logs[axis=y,axis=x]");
        let e = parse(&mut reader, &r, true).unwrap_err();
        assert_eq!(e.key, "argument.block.property.duplicate");
        assert_eq!(reader.cursor, 0);
    }

    #[test]
    fn vague_malformed_values_are_rejected_not_shaped() {
        let r = reg();
        // No state takes these values; shaping them would let the
        // Bedrock caller drop that state and apply the rest.
        for bad in [
            "[\"axis\"=\"a b\"]",
            "[\"axis\"=\"a:b\"]",
            "[axis=\" \"]",
            "[axis=..]",
            "[axis=-]",
            "[axis=a+b]",
            "[axis=.east]",
            "[axis=east-]",
            "#minecraft:logs[axis=\"a b\"]",
        ] {
            if bad.starts_with('#') {
                let mut reader = Reader::new(bad);
                let e = parse(&mut reader, &r, true).unwrap_err();
                assert_eq!(e.key, "argument.block.property.invalid", "{bad}");
                assert_eq!(reader.cursor, 0, "{bad}");
            } else {
                let mut reader = Reader::new(bad);
                assert!(parse_property_list(&mut reader).is_err(), "{bad}");
                assert_eq!(reader.cursor, 0, "{bad}");
            }
        }
        // The well-formed neighbours still parse, including the
        // signed/zero-padded integer spellings a concrete int
        // property accepts and hyphenated enum-style values.
        for good in [
            "[axis=y]",
            "[age=+1]",
            "[age=-1]",
            "[age=01]",
            // Java `Integer.parseInt` digit spelling the inline
            // form accepts; the separate list must shape it too.
            "[age=١]",
            "[direction=east-west]",
            "[\"open_bit\"=true]",
        ] {
            let mut reader = Reader::new(good);
            assert!(parse_property_list(&mut reader).is_ok(), "{good}");
        }
    }

    #[test]
    fn tag_identifier_error_rewinds_to_hash() {
        let r = reg();
        // Second ':' makes the identifier invalid; the reader must
        // rewind to the '#' (offset 2), not stop just past it, matching
        // the unknown-tag branch. The error cursor stays at the
        // identifier start.
        let mut reader = Reader {
            string: "x #minecraft:logs:extra",
            cursor: 2,
        };
        let mut parser = BlockParser::new(&mut reader, &r, true, true);
        let e = parser.parse_inner().unwrap_err();
        assert_eq!(e.key, "argument.id.invalid");
        assert_eq!(e.cursor, 3);
        assert_eq!(reader.cursor, 2);
    }

    #[test]
    fn vague_suggestions_are_not_duplicated_per_tag_member() {
        let r = reg();
        for input in ["#minecraft:logs[", "#minecraft:logs[axis="] {
            let mut builder = SuggestionsBuilder::new(input, 0);
            suggest(&mut builder, &r, true);
            let texts: Vec<&str> = builder.out.iter().map(|s| s.text.as_str()).collect();
            for expected in ["axis=", "x", "y", "z"] {
                assert!(
                    texts.iter().filter(|t| **t == expected).count() <= 1,
                    "{input}: {expected} suggested more than once in {texts:?}"
                );
            }
        }
        let mut builder = SuggestionsBuilder::new("#minecraft:logs[axis=", 0);
        suggest(&mut builder, &r, true);
        let texts: Vec<&str> = builder.out.iter().map(|s| s.text.as_str()).collect();
        assert_eq!(texts.iter().filter(|t| **t == "y").count(), 1);
    }

    #[test]
    fn int_value_suggestions_drop_exact_remaining_and_duplicates() {
        let mut r = reg();
        r.blocks.insert(
            "minecraft:wheat".into(),
            vec![(
                "age".into(),
                vec![
                    "0".into(),
                    "0".into(),
                    "1".into(),
                    "01".into(),
                    "10".into(),
                    "2".into(),
                    "+2".into(),
                ],
            )],
        );
        r.block_tags.push("minecraft:crops".into());
        r.block_tag_members
            .insert("minecraft:crops".into(), vec!["minecraft:wheat".into()]);
        // Unclosed vague list: the reader rewinds to the value, so the
        // remaining text is exactly "1": it must not be re-suggested,
        // but vanilla's addSuggestions does not prefix-filter, so the
        // values not starting with "1" (0, 2) are still suggested.
        let mut builder = SuggestionsBuilder::new("#minecraft:crops[age=1", 0);
        suggest(&mut builder, &r, true);
        let texts: Vec<&str> = builder.out.iter().map(|s| s.text.as_str()).collect();
        assert_eq!(texts, ["0", "10", "2"], "{texts:?}");
        // Only the canonical spelling is exact-remaining-dropped:
        // a non-canonical typed spelling (`01`, `+1`, `-0`) is
        // re-suggested in canonical form to replace it, as the
        // formatted-text comparison this replaced behaved.
        for (typed, expected) in [
            ("0", ["1", "10", "2"].as_slice()),
            ("01", ["0", "1", "10", "2"].as_slice()),
            ("+1", ["0", "1", "10", "2"].as_slice()),
            ("-0", ["0", "1", "10", "2"].as_slice()),
        ] {
            let input = format!("#minecraft:crops[age={typed}");
            let mut builder = SuggestionsBuilder::new(&input, 0);
            suggest(&mut builder, &r, true);
            let texts: Vec<&str> =
                builder.out.iter().map(|s| s.text.as_str()).collect();
            assert_eq!(texts, expected, "{input}: {texts:?}");
        }
        // Nothing typed: every distinct value once, duplicates dropped.
        let mut builder = SuggestionsBuilder::new("#minecraft:crops[age=", 0);
        suggest(&mut builder, &r, true);
        let texts: Vec<&str> = builder.out.iter().map(|s| s.text.as_str()).collect();
        assert_eq!(texts.iter().filter(|t| **t == "0").count(), 1, "{texts:?}");
        // Canonical duplicates (`01`, `+2`) suggest their value once.
        assert_eq!(texts.iter().filter(|t| **t == "1").count(), 1, "{texts:?}");
        assert_eq!(texts.iter().filter(|t| **t == "2").count(), 1, "{texts:?}");
        for expected in ["1", "10", "2"] {
            assert!(texts.contains(&expected), "{texts:?}");
        }
    }

    #[test]
    fn value_suggestions_are_unfiltered_like_vanilla() {
        let r = reg();
        // Vanilla's addSuggestions suggests every value of the
        // property whatever is typed (only an exact match with the
        // remaining text is dropped, case-sensitively): a half-typed,
        // upper-case or non-matching value still gets the whole set.
        for input in [
            "minecraft:oak_stairs[facing=nor",
            "minecraft:oak_stairs[facing=NOR",
            "minecraft:oak_stairs[facing=NORTH",
            "minecraft:oak_stairs[facing=xyz",
            "minecraft:oak_stairs[facing=",
        ] {
            let mut builder = SuggestionsBuilder::new(input, 0);
            suggest(&mut builder, &r, false);
            let texts: Vec<&str> = builder.out.iter().map(|s| s.text.as_str()).collect();
            assert_eq!(texts, ["north", "south"], "{input}: {texts:?}");
        }
        // The exactly-typed value is the one suggestion dropped
        // (the vague path rewinds to the value, so it is the
        // remaining text the builder compares against).
        let mut builder = SuggestionsBuilder::new("#minecraft:logs[axis=y", 0);
        suggest(&mut builder, &r, true);
        let texts: Vec<&str> = builder.out.iter().map(|s| s.text.as_str()).collect();
        assert_eq!(texts, ["x", "z"], "{texts:?}");
    }

    #[test]
    fn alias_spellings_of_one_property_are_duplicates() {
        // The Bedrock caller registers `axis` beside `pillar_axis`
        // and maps both onto `pillar_axis` after parsing, so giving
        // both spellings is one property twice, not two properties
        // of which one silently wins downstream.
        let mut r = reg();
        r.blocks.insert(
            "minecraft:oak_log".into(),
            vec![
                ("pillar_axis".into(), vec!["x".into(), "y".into()]),
                ("axis".into(), vec!["x".into(), "y".into()]),
            ],
        );
        for bad in [
            "minecraft:oak_log[axis=y,pillar_axis=x]",
            "minecraft:oak_log[pillar_axis=y,axis=x]",
        ] {
            let mut reader = Reader::new(bad);
            let e = parse(&mut reader, &r, false).unwrap_err();
            assert_eq!(e.key, "argument.block.property.duplicate", "{bad}");
            assert_eq!(reader.cursor, 0, "{bad}");
        }
        // The separate Bedrock [states] list has the same collision
        // for every alias pair the caller maps back.
        for bad in [
            "[axis=y,pillar_axis=x]",
            "[half=top,vertical_half=bottom]",
            "[facing=east,\"minecraft:cardinal_direction\"=west]",
            "[cardinal_direction=east,facing=west]",
            // The caller also resolves a bare key and its
            // `minecraft:`-prefixed spelling onto the one state
            // the block carries, last-one-wins: every prefixed
            // respelling of an already-given property is the
            // same duplicate, alias or not.
            "[open_bit=true,\"minecraft:open_bit\"=false]",
            "[axis=y,\"minecraft:pillar_axis\"=x]",
            "[\"minecraft:axis\"=y,pillar_axis=x]",
            "[half=top,\"minecraft:vertical_half\"=bottom]",
            "[facing_direction=1,\"minecraft:facing_direction\"=2]",
        ] {
            let mut reader = Reader::new(bad);
            assert!(parse_property_list(&mut reader).is_err(), "{bad}");
            assert_eq!(reader.cursor, 0, "{bad}");
        }
        // Distinct properties keep coexisting across spellings.
        let mut reader =
            Reader::new("[\"minecraft:cardinal_direction\"=east,open_bit=true]");
        assert!(parse_property_list(&mut reader).is_ok());
        // One spelling alone still parses, and suggestions offer
        // neither spelling again once the property is used (nor a
        // comma when no canonical property remains).
        let mut reader = Reader::new("minecraft:oak_log[axis=y]");
        assert!(parse(&mut reader, &r, false).is_ok());
        for input in ["minecraft:oak_log[axis=y", "minecraft:oak_log[axis=y,"] {
            let mut builder = SuggestionsBuilder::new(input, 0);
            suggest(&mut builder, &r, false);
            let texts: Vec<&str> = builder.out.iter().map(|s| s.text.as_str()).collect();
            assert!(
                !texts.iter().any(|t| t.contains("axis")),
                "{input}: {texts:?}"
            );
            assert!(!texts.contains(&","), "{input}: {texts:?}");
        }
    }

    #[test]
    fn vague_value_punctuation_never_replaces_typed_value() {
        let mut r = reg();
        // A member with a second property makes "," offerable at all.
        r.blocks.insert(
            "minecraft:oak_wood".into(),
            vec![
                ("axis".into(), vec!["x".into(), "y".into(), "z".into()]),
                ("stripped".into(), vec!["true".into(), "false".into()]),
            ],
        );
        r.block_tag_members
            .get_mut("minecraft:logs")
            .unwrap()
            .push("minecraft:oak_wood".into());

        // Typed value remains to be replaced: vanilla's unfiltered
        // value suggestions still offer x/z (only the exact y is
        // dropped), but ","/"]" must never appear (they would yield
        // `axis=,` / `axis=]`).
        let mut builder = SuggestionsBuilder::new("#minecraft:logs[axis=y", 0);
        suggest(&mut builder, &r, true);
        let texts: Vec<&str> = builder.out.iter().map(|s| s.text.as_str()).collect();
        assert_eq!(texts, ["x", "z"], "{texts:?}");

        // Nothing typed yet: values plus the append punctuation.
        let mut builder = SuggestionsBuilder::new("#minecraft:logs[axis=", 0);
        suggest(&mut builder, &r, true);
        let texts: Vec<&str> = builder.out.iter().map(|s| s.text.as_str()).collect();
        assert!(texts.contains(&"y"), "{texts:?}");
        assert!(texts.contains(&","), "{texts:?}");
        assert!(texts.contains(&"]"), "{texts:?}");
    }

    #[test]
    fn numeric_spellings_match_mixed_bool_and_registry_spelling() {
        // Bedrock bool states register true/false beside stored
        // 0/1: inline numeric spellings must parse like the
        // separate [states] list the caller applies, not reject.
        let mut r = reg();
        r.blocks.insert(
            "minecraft:oak_door".into(),
            vec![(
                "open_bit".into(),
                vec!["0".into(), "1".into(), "true".into(), "false".into()],
            )],
        );
        for (input, expected) in [
            ("minecraft:oak_door[open_bit=01]", "1"),
            ("minecraft:oak_door[open_bit=+1]", "1"),
            ("minecraft:oak_door[open_bit=-0]", "0"),
            ("minecraft:oak_door[open_bit=true]", "true"),
        ] {
            let mut reader = Reader::new(input);
            let parsed = parse(&mut reader, &r, false).unwrap();
            assert_eq!(
                parsed.properties,
                [("open_bit".into(), expected.into())],
                "{input}"
            );
        }
        let mut reader = Reader::new("minecraft:oak_door[open_bit=2]");
        assert!(parse(&mut reader, &r, false).is_err());
        // The Java int parse's BMP-digit spelling parses inline,
        // shapes in the separate [states] list, and validates to
        // the same registry value in both forms.
        let mut reader = Reader::new("minecraft:oak_door[open_bit=١]");
        let parsed = parse(&mut reader, &r, false).unwrap();
        assert_eq!(parsed.properties, [("open_bit".into(), "1".into())]);
        let mut reader = Reader::new("[open_bit=١]");
        let shaped = parse_property_list(&mut reader).unwrap();
        let validated =
            validate_properties(&r, "minecraft:oak_door", &[], shaped).unwrap();
        assert_eq!(validated, [("open_bit".into(), "1".into())]);
        // A non-canonical registry spelling matches itself and
        // its canonical respelling, returning the registry form.
        r.blocks.insert(
            "minecraft:wheat".into(),
            vec![("age".into(), vec!["01".into()])],
        );
        for input in ["minecraft:wheat[age=01]", "minecraft:wheat[age=1]"] {
            let mut reader = Reader::new(input);
            let parsed = parse(&mut reader, &r, false).unwrap();
            assert_eq!(parsed.properties, [("age".into(), "01".into())], "{input}");
        }
        // Exact value typed in another case is re-suggested:
        // Brigadier's equal-drop is case-sensitive and vanilla's
        // addSuggestions does not prefix-filter.
        let mut builder = SuggestionsBuilder::new("minecraft:oak_stairs[facing=NORTH", 0);
        suggest(&mut builder, &reg(), false);
        let texts: Vec<&str> = builder.out.iter().map(|s| s.text.as_str()).collect();
        assert_eq!(texts, ["north", "south"], "{texts:?}");
    }

    #[test]
    fn separate_states_validate_against_the_block() {
        // Bedrock separate [states]: alias spelling normalises to
        // the definition key; unknown key/value and a repeat of an
        // inline property reject instead of being silently dropped.
        let mut r = reg();
        r.blocks.insert(
            "minecraft:oak_log".into(),
            vec![
                ("pillar_axis".into(), vec!["x".into(), "y".into()]),
                ("axis".into(), vec!["x".into(), "y".into()]),
            ],
        );
        r.blocks.insert(
            "minecraft:piston".into(),
            vec![(
                "facing_direction".into(),
                vec!["0".into(), "1".into(), "2".into(), "3".into(), "4".into(), "5".into()],
            )],
        );
        let ok = validate_properties(
            &r,
            "minecraft:oak_log",
            &[],
            vec![("axis".into(), "y".into())],
        )
        .unwrap();
        assert_eq!(ok, [("pillar_axis".into(), "y".into())]);
        // Direction spelling the Bedrock runtime lookup accepts.
        let ok = validate_properties(
            &r,
            "minecraft:piston",
            &[],
            vec![("facing_direction".into(), "east".into())],
        )
        .unwrap();
        assert_eq!(ok, [("facing_direction".into(), "5".into())]);
        for (existing, bad) in [
            (vec![], ("bogus".into(), "y".into())),
            (vec![], ("axis".into(), "w".into())),
            (
                vec![("pillar_axis".into(), "x".into())],
                ("axis".into(), "y".into()),
            ),
        ] {
            assert!(
                validate_properties(&r, "minecraft:oak_log", &existing, vec![bad]).is_err()
            );
        }
        assert!(validate_properties(&r, "minecraft:nope", &[], vec![]).is_err());
        // Registration order must not matter: with the alias entry
        // listed first, both spellings still normalise onto the
        // real definition key instead of returning the alias.
        r.blocks.insert(
            "minecraft:oak_log".into(),
            vec![
                ("axis".into(), vec!["x".into(), "y".into()]),
                ("pillar_axis".into(), vec!["x".into(), "y".into()]),
                ("half".into(), vec!["top".into(), "bottom".into()]),
                (
                    "minecraft:vertical_half".into(),
                    vec!["top".into(), "bottom".into()],
                ),
            ],
        );
        for (key, value, expected) in [
            ("axis", "y", "pillar_axis"),
            ("pillar_axis", "y", "pillar_axis"),
            ("half", "top", "minecraft:vertical_half"),
            ("minecraft:vertical_half", "top", "minecraft:vertical_half"),
        ] {
            let ok = validate_properties(
                &r,
                "minecraft:oak_log",
                &[],
                vec![(key.into(), value.into())],
            )
            .unwrap();
            assert_eq!(ok, [(expected.into(), value.into())], "{key}");
        }
    }

    #[test]
    fn inline_states_accept_the_separate_list_spellings() {
        // The separate Bedrock [states] validation resolves a bare
        // key onto its `minecraft:`-prefixed state (and back) and
        // accepts the direction int/string spellings; the inline
        // form of the same command must not reject them.
        let mut r = reg();
        r.blocks.insert(
            "minecraft:oak_door".into(),
            vec![
                (
                    "minecraft:cardinal_direction".into(),
                    vec!["north".into(), "east".into()],
                ),
                (
                    "open_bit".into(),
                    vec!["0".into(), "1".into(), "true".into(), "false".into()],
                ),
            ],
        );
        r.blocks.insert(
            "minecraft:piston".into(),
            vec![(
                "facing_direction".into(),
                vec!["0".into(), "1".into(), "2".into(), "3".into(), "4".into(), "5".into()],
            )],
        );
        for (input, expected) in [
            (
                "minecraft:oak_door[cardinal_direction=east]",
                ("minecraft:cardinal_direction", "east"),
            ),
            (
                "minecraft:oak_door[minecraft:cardinal_direction=5]",
                ("minecraft:cardinal_direction", "east"),
            ),
            (
                "minecraft:oak_door[\"minecraft:open_bit\"=true]",
                ("open_bit", "true"),
            ),
            (
                "minecraft:piston[facing_direction=east]",
                ("facing_direction", "5"),
            ),
            (
                "minecraft:piston[\"minecraft:facing_direction\"=east]",
                ("facing_direction", "5"),
            ),
        ] {
            let mut reader = Reader::new(input);
            let parsed = parse(&mut reader, &r, false).unwrap();
            assert_eq!(
                parsed.properties,
                [(expected.0.into(), expected.1.into())],
                "{input}"
            );
        }
        // A direction the block does not take still rejects, in
        // either spelling, as does an unknown respelled key.
        for bad in [
            "minecraft:oak_door[cardinal_direction=0]",
            "minecraft:piston[facing_direction=sideways]",
            "minecraft:oak_door[minecraft:bogus_bit=true]",
        ] {
            let mut reader = Reader::new(bad);
            assert!(parse(&mut reader, &r, false).is_err(), "{bad}");
            assert_eq!(reader.cursor, 0, "{bad}");
        }
        // Value suggestions follow the respelled key too.
        let mut builder = SuggestionsBuilder::new("minecraft:oak_door[cardinal_direction=", 0);
        suggest(&mut builder, &r, false);
        let texts: Vec<&str> = builder.out.iter().map(|s| s.text.as_str()).collect();
        assert!(texts.contains(&"east") && texts.contains(&"north"), "{texts:?}");
    }

    #[test]
    fn vague_value_suggestions_follow_alias_spelling() {
        // Members register `pillar_axis`; typing the `axis` alias
        // must still suggest its values.
        let mut r = reg();
        for id in ["minecraft:oak_log", "minecraft:spruce_log"] {
            r.blocks.insert(
                id.into(),
                vec![(
                    "pillar_axis".into(),
                    vec!["x".into(), "y".into(), "z".into()],
                )],
            );
        }
        let mut builder = SuggestionsBuilder::new("#minecraft:logs[axis=", 0);
        suggest(&mut builder, &r, true);
        let texts: Vec<&str> = builder.out.iter().map(|s| s.text.as_str()).collect();
        assert!(texts.contains(&"y"), "{texts:?}");
    }

    #[test]
    fn block_face_accepts_the_direction_int_spelling() {
        // `minecraft:block_face` is the registry's third pure
        // six-direction state (amethyst buds/cluster), string-typed
        // like `minecraft:facing_direction`: the Bedrock caller's
        // runtime-id lookup converts an int there to the direction
        // name, so both the inline form and the separate [states]
        // list must accept it instead of rejecting the command.
        let mut r = reg();
        r.blocks.insert(
            "minecraft:amethyst_cluster".into(),
            vec![(
                "minecraft:block_face".into(),
                vec![
                    "down".into(),
                    "up".into(),
                    "north".into(),
                    "south".into(),
                    "west".into(),
                    "east".into(),
                ],
            )],
        );
        for (input, expected) in [
            ("minecraft:amethyst_cluster[minecraft:block_face=1]", "up"),
            ("minecraft:amethyst_cluster[block_face=5]", "east"),
            ("minecraft:amethyst_cluster[block_face=east]", "east"),
        ] {
            let mut reader = Reader::new(input);
            let parsed = parse(&mut reader, &r, false).unwrap();
            assert_eq!(
                parsed.properties,
                [("minecraft:block_face".into(), expected.into())],
                "{input}"
            );
        }
        let ok = validate_properties(
            &r,
            "minecraft:amethyst_cluster",
            &[],
            vec![("block_face".into(), "0".into())],
        )
        .unwrap();
        assert_eq!(ok, [("minecraft:block_face".into(), "down".into())]);
        // Out-of-range ints still reject in both forms, and a
        // non-direction string state is never coerced from an int.
        let mut reader = Reader::new("minecraft:amethyst_cluster[block_face=6]");
        assert!(parse(&mut reader, &r, false).is_err());
        assert_eq!(reader.cursor, 0);
        assert!(validate_properties(
            &r,
            "minecraft:amethyst_cluster",
            &[],
            vec![("block_face".into(), "6".into())],
        )
        .is_err());
        r.blocks.insert(
            "minecraft:lever".into(),
            vec![(
                "attachment".into(),
                vec!["hanging".into(), "side".into(), "standing".into()],
            )],
        );
        let mut reader = Reader::new("minecraft:lever[attachment=5]");
        assert!(parse(&mut reader, &r, false).is_err());
    }

    #[test]
    fn property_name_suggestions_follow_accepted_respellings() {
        // Parsing accepts the bare, `minecraft:`-prefixed and Java
        // alias spellings of one property, so completing a
        // half-typed respelling must suggest that spelling instead
        // of nothing.
        let mut r = reg();
        r.blocks.insert(
            "minecraft:oak_door".into(),
            vec![
                (
                    "minecraft:cardinal_direction".into(),
                    vec!["north".into(), "east".into()],
                ),
                ("open_bit".into(), vec!["true".into(), "false".into()]),
            ],
        );
        for (input, expected) in [
            ("minecraft:oak_door[card", "cardinal_direction="),
            ("minecraft:oak_door[fac", "facing="),
            ("minecraft:oak_door[minecraft:o", "minecraft:open_bit="),
            ("minecraft:oak_door[minecraft:c", "minecraft:cardinal_direction="),
        ] {
            let mut builder = SuggestionsBuilder::new(input, 0);
            suggest(&mut builder, &r, false);
            let texts: Vec<&str> = builder.out.iter().map(|s| s.text.as_str()).collect();
            assert_eq!(texts, [expected], "{input}: {texts:?}");
        }
        // Nothing typed: the definition's own spellings, once each,
        // never an alias beside its Bedrock key.
        let mut builder = SuggestionsBuilder::new("minecraft:oak_door[", 0);
        suggest(&mut builder, &r, false);
        let texts: Vec<&str> = builder.out.iter().map(|s| s.text.as_str()).collect();
        assert!(texts.contains(&"minecraft:cardinal_direction="), "{texts:?}");
        assert!(texts.contains(&"open_bit="), "{texts:?}");
        assert!(!texts.contains(&"facing="), "{texts:?}");
        // The vague/tag path completes respellings the same way:
        // members carry `minecraft:vertical_half`, typed `hal`
        // completes to the `half` alias parsing accepts.
        for id in ["minecraft:oak_log", "minecraft:spruce_log"] {
            r.blocks.insert(
                id.into(),
                vec![(
                    "minecraft:vertical_half".into(),
                    vec!["top".into(), "bottom".into()],
                )],
            );
        }
        for (input, expected) in [
            ("#minecraft:logs[hal", "half="),
            ("#minecraft:logs[vertical", "vertical_half="),
        ] {
            let mut builder = SuggestionsBuilder::new(input, 0);
            suggest(&mut builder, &r, true);
            let texts: Vec<&str> = builder.out.iter().map(|s| s.text.as_str()).collect();
            assert_eq!(texts, [expected], "{input}: {texts:?}");
        }
    }

    #[test]
    fn direction_value_suggestions_complete_the_alternate_spelling() {
        // `facing_direction` registers ints but parses direction
        // names, so a half-typed name completes beside the
        // definition's (unfiltered, vanilla-style) int spellings;
        // untyped suggestions keep the int spellings only, and a
        // direction the block does not take is never completed.
        let mut r = reg();
        r.blocks.insert(
            "minecraft:piston".into(),
            vec![(
                "facing_direction".into(),
                vec!["0".into(), "1".into(), "2".into(), "5".into()],
            )],
        );
        for (input, expected) in [
            (
                "minecraft:piston[facing_direction=ea",
                vec!["0", "1", "2", "5", "east"],
            ),
            (
                "minecraft:piston[facing_direction=EA",
                vec!["0", "1", "2", "5", "east"],
            ),
            // Exactly typed in another case: the exact-remaining
            // drop is case-sensitive, so `east` is re-suggested to
            // replace `EAST`, as `north` is for `facing=NORTH`.
            (
                "minecraft:piston[facing_direction=EAST",
                vec!["0", "1", "2", "5", "east"],
            ),
            (
                "minecraft:piston[facing_direction=nor",
                vec!["0", "1", "2", "5", "north"],
            ),
            (
                "minecraft:piston[facing_direction=so",
                vec!["0", "1", "2", "5"],
            ),
            (
                "minecraft:piston[facing_direction=",
                vec!["0", "1", "2", "5"],
            ),
        ] {
            let mut builder = SuggestionsBuilder::new(input, 0);
            suggest(&mut builder, &r, false);
            let texts: Vec<&str> = builder.out.iter().map(|s| s.text.as_str()).collect();
            assert_eq!(texts, expected, "{input}: {texts:?}");
        }
        // The vague/tag path completes the alternate spelling too.
        r.block_tags.push("minecraft:pistons".into());
        r.block_tag_members
            .insert("minecraft:pistons".into(), vec!["minecraft:piston".into()]);
        let mut builder = SuggestionsBuilder::new("#minecraft:pistons[facing_direction=ea", 0);
        suggest(&mut builder, &r, true);
        let texts: Vec<&str> = builder.out.iter().map(|s| s.text.as_str()).collect();
        assert_eq!(texts, ["0", "1", "2", "5", "east"], "{texts:?}");
        // The vague path re-suggests the upper-case exact spelling
        // too (the unclosed list rewinds to the typed value).
        let mut builder = SuggestionsBuilder::new("#minecraft:pistons[facing_direction=EAST", 0);
        suggest(&mut builder, &r, true);
        let texts: Vec<&str> = builder.out.iter().map(|s| s.text.as_str()).collect();
        assert_eq!(texts, ["0", "1", "2", "5", "east"], "{texts:?}");
        // The string-registered direction state parses the numeric
        // alternate in its quoted Java int spellings (`"01"`,
        // `"+1"`), so a half-typed quoted spelling re-suggests the
        // canonical `1` beside the definition's names, as `east`
        // replaces `"ea` above.
        r.blocks.insert(
            "minecraft:amethyst_cluster".into(),
            vec![(
                "minecraft:block_face".into(),
                vec!["down".into(), "up".into(), "east".into()],
            )],
        );
        for (input, expected) in [
            (
                "minecraft:amethyst_cluster[block_face=\"01",
                vec!["down", "up", "east", "1"],
            ),
            (
                "minecraft:amethyst_cluster[block_face=\"+1",
                vec!["down", "up", "east", "1"],
            ),
            (
                "minecraft:amethyst_cluster[block_face=\"1",
                vec!["down", "up", "east", "1"],
            ),
        ] {
            let mut builder = SuggestionsBuilder::new(input, 0);
            suggest(&mut builder, &r, false);
            let texts: Vec<&str> = builder.out.iter().map(|s| s.text.as_str()).collect();
            assert_eq!(texts, expected, "{input}: {texts:?}");
        }
    }

    #[test]
    fn quoted_partial_key_and_value_suggestions_replace_the_token() {
        // Bedrock's canonical state spelling is quoted
        // (`["open_bit"=true]`), and the parser accepts it inline,
        // so a half-typed quoted key/value must complete by
        // replacing that token — the quote error used to leave the
        // reader at the end, appending the completion after the
        // partial text (`["axaxis=`, `[facing="nornorth`) and
        // offering `]`/`,` there.
        let mut r = reg();
        r.blocks.insert(
            "minecraft:oak_door".into(),
            vec![
                (
                    "minecraft:cardinal_direction".into(),
                    vec!["north".into(), "east".into()],
                ),
                ("open_bit".into(), vec!["true".into(), "false".into()]),
            ],
        );
        r.blocks.insert(
            "minecraft:piston".into(),
            vec![(
                "facing_direction".into(),
                vec!["0".into(), "1".into(), "2".into(), "3".into(), "4".into(), "5".into()],
            )],
        );
        for (input, for_testing, expected) in [
            (
                "minecraft:oak_door[\"minecraft:o",
                false,
                vec!["\"minecraft:open_bit\"="],
            ),
            ("minecraft:oak_log[\"ax", false, vec!["\"axis\"="]),
            // Closed quote, no `=` yet: still the typed key token.
            ("minecraft:oak_log[\"ax\"", false, vec!["\"axis\"="]),
            ("#minecraft:logs[\"ax", true, vec!["\"axis\"="]),
            (
                "minecraft:oak_stairs[facing=\"nor",
                false,
                vec!["north", "south"],
            ),
            // Exactly-typed quoted value: the quote must still be
            // replaced, so the value itself is suggested (the
            // unquoted exact spelling is the one dropped).
            ("#minecraft:logs[axis=\"y", true, vec!["x", "y", "z"]),
            (
                "minecraft:piston[facing_direction=\"ea",
                false,
                vec!["0", "1", "2", "3", "4", "5", "east"],
            ),
            (
                "minecraft:piston[facing_direction=\"east",
                false,
                vec!["0", "1", "2", "3", "4", "5", "east"],
            ),
        ] {
            let mut builder = SuggestionsBuilder::new(input, 0);
            suggest(&mut builder, &r, for_testing);
            let texts: Vec<&str> = builder.out.iter().map(|s| s.text.as_str()).collect();
            assert_eq!(texts, expected, "{input}: {texts:?}");
            // Every suggestion replaces from the opening quote,
            // never appends at the end of the partial token.
            let quote = input.find('"').unwrap();
            assert!(
                builder.out.iter().all(|s| s.range.0 == quote),
                "{input}: {:?}",
                builder.out
            );
        }
        // The malformed quoted forms still reject as a whole, with
        // the public entry points rewinding the reader.
        let mut reader = Reader::new("minecraft:oak_log[\"axis=y]");
        assert!(parse(&mut reader, &r, false).is_err());
        assert_eq!(reader.cursor, 0);
        let mut reader = Reader::new("[\"axis\"=\"y]");
        assert!(parse_property_list(&mut reader).is_err());
        assert_eq!(reader.cursor, 0);
    }

    #[test]
    fn property_name_suggestions_match_at_segment_boundaries() {
        // Vanilla property-name completion uses
        // `SharedSuggestionProvider.matchesSubStr`: a prefix at a
        // `_` segment boundary completes, not only a prefix of the
        // whole name. `[dir`/`[bit` used to suggest nothing for
        // properties the parser accepts.
        let mut r = reg();
        r.blocks.insert(
            "minecraft:oak_door".into(),
            vec![
                (
                    "minecraft:cardinal_direction".into(),
                    vec!["north".into(), "east".into()],
                ),
                ("open_bit".into(), vec!["true".into(), "false".into()]),
            ],
        );
        for (input, expected) in [
            // Segment match returns the definition's own spelling.
            ("minecraft:oak_door[dir", "minecraft:cardinal_direction="),
            ("minecraft:oak_door[direction", "minecraft:cardinal_direction="),
            ("minecraft:oak_door[bit", "open_bit="),
            // Quoted Bedrock spelling completes the same way, in
            // the same quoting.
            ("minecraft:oak_door[\"dir", "\"minecraft:cardinal_direction\"="),
            // An exact-prefix spelling still wins over a segment
            // match, so earlier completions keep their spelling:
            // `hal` completes to the `half` alias, not to
            // `minecraft:vertical_half` by its `half` segment.
            ("minecraft:oak_door[card", "cardinal_direction="),
            ("minecraft:oak_door[fac", "facing="),
            // The segment rule also applies behind a typed
            // `minecraft:` prefix, in the same quoting: parsing
            // accepts the namespaced spelling, so completion must
            // not go silent there.
            (
                "minecraft:oak_door[minecraft:dir",
                "minecraft:cardinal_direction=",
            ),
            ("minecraft:oak_door[minecraft:bit", "minecraft:open_bit="),
            (
                "minecraft:oak_door[\"minecraft:dir",
                "\"minecraft:cardinal_direction\"=",
            ),
            // The namespaced alias still completes when the typed
            // segment matches no part of the real key (`fac` is no
            // segment of `cardinal_direction`).
            (
                "minecraft:oak_door[minecraft:fac",
                "minecraft:facing=",
            ),
        ] {
            let mut builder = SuggestionsBuilder::new(input, 0);
            suggest(&mut builder, &r, false);
            let texts: Vec<&str> = builder.out.iter().map(|s| s.text.as_str()).collect();
            assert_eq!(texts, [expected], "{input}: {texts:?}");
        }
        // The vague/tag path segment-matches too: members carry
        // `minecraft:vertical_half`, typed `ver` is an exact prefix
        // of the bare spelling while `hal` keeps the alias.
        for id in ["minecraft:oak_log", "minecraft:spruce_log"] {
            r.blocks.insert(
                id.into(),
                vec![(
                    "minecraft:vertical_half".into(),
                    vec!["top".into(), "bottom".into()],
                )],
            );
        }
        for (input, expected) in [
            ("#minecraft:logs[hal", "half="),
            ("#minecraft:logs[ver", "vertical_half="),
            ("#minecraft:logs[minecraft:hal", "minecraft:vertical_half="),
        ] {
            let mut builder = SuggestionsBuilder::new(input, 0);
            suggest(&mut builder, &r, true);
            let texts: Vec<&str> = builder.out.iter().map(|s| s.text.as_str()).collect();
            assert_eq!(texts, [expected], "{input}: {texts:?}");
        }
        // A prefix matching no segment still suggests nothing.
        let mut builder = SuggestionsBuilder::new("minecraft:oak_door[xyz", 0);
        suggest(&mut builder, &r, false);
        assert!(builder.out.is_empty(), "{:?}", builder.out);
    }

    #[test]
    fn vague_empty_value_before_whitespace_terminator_is_malformed() {
        // Whitespace between an empty value and its `]`/`,`
        // terminator must not slip past the terminated-empty
        // check: `[axis= ]` used to shape a bogus empty state the
        // caller silently drops/coerces, while `[axis=]` rejected.
        let r = reg();
        for bad in [
            "[axis= ]",
            "[axis=\t]",
            "[axis= ,facing=east]",
            "[\"axis\"=\"\" ]",
            "[\"axis\"=\"\" ,facing=east]",
        ] {
            let mut reader = Reader::new(bad);
            let e = parse_property_list(&mut reader).unwrap_err();
            assert_eq!(e.key, "argument.block.property.novalue", "{bad}");
            assert_eq!(reader.cursor, 0, "{bad}");
        }
        let mut reader = Reader::new("#minecraft:logs[axis= ]");
        assert!(parse(&mut reader, &r, true).is_err());
        assert_eq!(reader.cursor, 0);
        // The well-formed neighbours still parse: whitespace after
        // a real value, before `]` and before the next property.
        for good in ["[axis=y ]", "[axis=y , facing=east]", "[ axis = y ]"] {
            let mut reader = Reader::new(good);
            assert!(parse_property_list(&mut reader).is_ok(), "{good}");
        }
        // An empty value at end of input (whitespace or not) keeps
        // rejecting as an unclosed list, never shaping the state.
        for bad in ["[axis=", "[axis= "] {
            let mut reader = Reader::new(bad);
            assert!(parse_property_list(&mut reader).is_err(), "{bad}");
            assert_eq!(reader.cursor, 0, "{bad}");
        }
    }

    #[test]
    fn property_spelling_lazy_candidates_keep_case_semantics() {
        // The lazy/borrowed candidate generation must keep the
        // exact candidate order and case handling of the list it
        // replaced: the definition's own (mixed-case) spelling
        // wins on an exact or segment match, a typed namespace
        // re-spells it namespaced, and non-ASCII upper-case still
        // lowercases for the comparison (never borrowed as-is).
        assert_eq!(
            property_spelling("Open_Bit", "open").as_deref(),
            Some("Open_Bit")
        );
        assert_eq!(
            property_spelling("Open_Bit", "bit").as_deref(),
            Some("Open_Bit")
        );
        assert_eq!(
            property_spelling("Open_Bit", "minecraft:bit").as_deref(),
            Some("minecraft:Open_Bit")
        );
        assert_eq!(property_spelling("ÄXIS", "äx").as_deref(), Some("ÄXIS"));
        assert_eq!(
            property_spelling("Open_Äbit", "äb").as_deref(),
            Some("Open_Äbit")
        );
        // Alias/counterpart candidates keep their order behind
        // the definition's own spellings.
        assert_eq!(
            property_spelling("axis", "pillar").as_deref(),
            Some("pillar_axis")
        );
        assert_eq!(
            property_spelling("axis", "minecraft:pillar").as_deref(),
            Some("minecraft:pillar_axis")
        );
        assert_eq!(property_spelling("open_bit", "xyz"), None);
    }

    #[test]
    fn closed_quoted_alternate_value_suggestions_complete() {
        // A closing quote is part of the typed value token, not
        // its prefix: `facing_direction="ea"` must complete the
        // alternate spelling exactly as the unterminated `"ea`
        // does (property names already strip it, see
        // `typed_property_prefix`), instead of matching against
        // `ea"` and offering only the definition's int spellings.
        let mut r = reg();
        r.blocks.insert(
            "minecraft:piston".into(),
            vec![(
                "facing_direction".into(),
                vec!["0".into(), "1".into(), "2".into(), "3".into(), "4".into(), "5".into()],
            )],
        );
        r.blocks.insert(
            "minecraft:amethyst_cluster".into(),
            vec![(
                "minecraft:block_face".into(),
                vec!["down".into(), "up".into(), "east".into()],
            )],
        );
        r.block_tags.push("minecraft:pistons".into());
        r.block_tag_members
            .insert("minecraft:pistons".into(), vec!["minecraft:piston".into()]);
        r.block_tags.push("minecraft:clusters".into());
        r.block_tag_members.insert(
            "minecraft:clusters".into(),
            vec!["minecraft:amethyst_cluster".into()],
        );
        for (input, for_testing, expected) in [
            (
                "minecraft:piston[facing_direction=\"ea\"",
                false,
                vec!["0", "1", "2", "3", "4", "5", "east"],
            ),
            (
                "minecraft:piston[facing_direction='ea'",
                false,
                vec!["0", "1", "2", "3", "4", "5", "east"],
            ),
            // Exactly typed in another case, quotes closed: the
            // case-sensitive exact-remaining drop does not apply
            // to the quoted token, so `east` replaces `"EAST"`.
            (
                "minecraft:piston[facing_direction=\"EAST\"",
                false,
                vec!["0", "1", "2", "3", "4", "5", "east"],
            ),
            // The vague/tag path rewinds to the value the same way.
            (
                "#minecraft:pistons[facing_direction=\"ea\"",
                true,
                vec!["0", "1", "2", "3", "4", "5", "east"],
            ),
            // Closed quoted non-canonical numeric alternate on the
            // string-registered state re-suggests its canonical
            // form, as the unterminated `"01` does.
            (
                "#minecraft:clusters[block_face=\"01\"",
                true,
                vec!["down", "up", "east", "1"],
            ),
            // Text after the closing quote (or a mismatched one)
            // keeps the prefix unmatchable: no alternate is offered
            // for a token that is not the quoted spelling.
            (
                "minecraft:piston[facing_direction=\"ea\"x",
                false,
                vec!["0", "1", "2", "3", "4", "5"],
            ),
            (
                "minecraft:piston[facing_direction=\"ea'",
                false,
                vec!["0", "1", "2", "3", "4", "5"],
            ),
        ] {
            let mut builder = SuggestionsBuilder::new(input, 0);
            suggest(&mut builder, &r, for_testing);
            let texts: Vec<&str> = builder.out.iter().map(|s| s.text.as_str()).collect();
            assert_eq!(texts, expected, "{input}: {texts:?}");
        }
    }

    #[test]
    fn value_suggestions_resolve_through_the_definition_entry() {
        // Value suggestions are keyed by the definition entry the
        // typed key resolved to, not by an owned copy of the key:
        // a respelled direction key must still complete the
        // alternate spelling (the entry's canonical form is the
        // typed key's), and parsing must keep returning the
        // definition's own name for a respelling and the exact
        // name for an exact spelling.
        let mut r = reg();
        r.blocks.insert(
            "minecraft:piston".into(),
            vec![(
                "facing_direction".into(),
                vec!["0".into(), "1".into(), "2".into(), "3".into(), "4".into(), "5".into()],
            )],
        );
        r.blocks.insert(
            "minecraft:oak_door".into(),
            vec![(
                "minecraft:cardinal_direction".into(),
                vec!["north".into(), "east".into()],
            )],
        );
        for input in [
            "minecraft:piston[facing_direction=ea",
            "minecraft:piston[minecraft:facing_direction=ea",
            "minecraft:piston[\"minecraft:facing_direction\"=ea",
        ] {
            let mut builder = SuggestionsBuilder::new(input, 0);
            suggest(&mut builder, &r, false);
            let texts: Vec<&str> = builder.out.iter().map(|s| s.text.as_str()).collect();
            assert_eq!(texts, ["0", "1", "2", "3", "4", "5", "east"], "{input}");
        }
        for (input, expected) in [
            (
                "minecraft:piston[facing_direction=east]",
                ("facing_direction", "5"),
            ),
            (
                "minecraft:oak_door[minecraft:cardinal_direction=east]",
                ("minecraft:cardinal_direction", "east"),
            ),
            (
                "minecraft:oak_door[cardinal_direction=east]",
                ("minecraft:cardinal_direction", "east"),
            ),
            (
                "minecraft:oak_door[facing=east]",
                ("minecraft:cardinal_direction", "east"),
            ),
        ] {
            let mut reader = Reader::new(input);
            let parsed = parse(&mut reader, &r, false).unwrap();
            assert_eq!(
                parsed.properties,
                [(expected.0.into(), expected.1.into())],
                "{input}"
            );
        }
    }
    #[test]
    fn single_pass_lookups_keep_exact_and_preferred_spellings() {
        // The single-pass definition lookups must keep the
        // two-scan semantics: inline, an exact alias entry wins
        // over an earlier canonical entry (its values, not the
        // canonical entry's); a respelling with no exact entry
        // falls back to the first canonical entry. In
        // `validate_properties` the real-key entry is preferred
        // over an earlier alias entry, values included, with no
        // fallback to the alias entry's values.
        let mut r = reg();
        r.blocks.insert(
            "minecraft:oak_log".into(),
            vec![
                ("pillar_axis".into(), vec!["x".into()]),
                ("axis".into(), vec!["y".into()]),
            ],
        );
        let mut reader = Reader::new("minecraft:oak_log[axis=y]");
        assert_eq!(
            parse(&mut reader, &r, false).unwrap().properties,
            [("axis".into(), "y".into())]
        );
        let mut reader = Reader::new("minecraft:oak_log[axis=x]");
        assert!(parse(&mut reader, &r, false).is_err());
        let mut reader = Reader::new("minecraft:oak_log[minecraft:axis=x]");
        assert_eq!(
            parse(&mut reader, &r, false).unwrap().properties,
            [("pillar_axis".into(), "x".into())]
        );
        r.blocks.insert(
            "minecraft:oak_log".into(),
            vec![
                ("axis".into(), vec!["y".into()]),
                ("pillar_axis".into(), vec!["x".into()]),
            ],
        );
        assert_eq!(
            validate_properties(
                &r,
                "minecraft:oak_log",
                &[],
                vec![("axis".into(), "x".into())],
            )
            .unwrap(),
            [("pillar_axis".into(), "x".into())]
        );
        assert!(validate_properties(
            &r,
            "minecraft:oak_log",
            &[],
            vec![("axis".into(), "y".into())],
        )
        .is_err());
        // The shape-first vague-value check keeps every spelling
        // the Java-parse-first order accepted: signed ints past
        // the Java int range and signed BMP-digit ints shape,
        // while a BMP digit mixed with a letter still rejects.
        for good in ["[age=+9999999999]", "[age=-9999999999]", "[age=+١]"] {
            let mut reader = Reader::new(good);
            assert!(parse_property_list(&mut reader).is_ok(), "{good}");
        }
        let mut reader = Reader::new("[age=١a]");
        assert!(parse_property_list(&mut reader).is_err());
        assert_eq!(reader.cursor, 0);
        // The hoisted typed-int parse still completes a
        // non-canonical numeric alternate on the string-registered
        // direction state.
        r.blocks.insert(
            "minecraft:amethyst_cluster".into(),
            vec![(
                "minecraft:block_face".into(),
                vec!["down".into(), "up".into(), "east".into()],
            )],
        );
        for input in [
            "minecraft:amethyst_cluster[block_face=\"05",
            "minecraft:amethyst_cluster[block_face=\"+05",
        ] {
            let mut builder = SuggestionsBuilder::new(input, 0);
            suggest(&mut builder, &r, false);
            let texts: Vec<&str> = builder.out.iter().map(|s| s.text.as_str()).collect();
            assert_eq!(texts, ["down", "up", "east", "5"], "{input}: {texts:?}");
        }
    }

    #[test]
    fn property_list_reuses_one_shared_empty_registries() {
        // The vague reader never consults the registry, so every
        // separate [states] parse shares one immutable empty
        // Registries instead of building a fresh default (dozens
        // of empty collections) per token; sharing must not leak
        // state between parses, including after an error rewind.
        assert!(std::ptr::eq(empty_registries(), empty_registries()));
        for _ in 0..2 {
            let mut reader = Reader::new("[\"open_bit\"=true]");
            assert_eq!(
                parse_property_list(&mut reader).unwrap(),
                [("open_bit".into(), "true".into())]
            );
            assert_eq!(reader.cursor, reader.string.len());
            let mut reader = Reader::new("[axis=y,axis=x]");
            assert!(parse_property_list(&mut reader).is_err());
            assert_eq!(reader.cursor, 0);
        }
    }

    #[test]
    fn suggestion_lowercase_borrows_and_borrowed_vague_values_keep_order() {
        // The suggestion paths lowercase the remaining text through
        // `lower_cow`: the usual already-lowercase ASCII remainder
        // must borrow (no allocation), while upper-case and
        // non-ASCII text still lowercases for real.
        assert!(matches!(
            lower_cow("fac"),
            std::borrow::Cow::Borrowed("fac")
        ));
        assert!(matches!(
            lower_cow("FAC"),
            std::borrow::Cow::Owned(ref s) if s == "fac"
        ));
        assert!(matches!(
            lower_cow("ÄX"),
            std::borrow::Cow::Owned(ref s) if s == "äx"
        ));
        // Case handling is unchanged on both name paths: a typed
        // upper-case prefix completes exactly as its lowercase form.
        let mut r = reg();
        r.blocks.insert(
            "minecraft:oak_door".into(),
            vec![(
                "minecraft:cardinal_direction".into(),
                vec!["north".into(), "east".into()],
            )],
        );
        for input in [
            "minecraft:oak_door[fac",
            "minecraft:oak_door[FAC",
            "#minecraft:logs[AX",
        ] {
            let for_testing = input.starts_with('#');
            let mut builder = SuggestionsBuilder::new(input, 0);
            suggest(&mut builder, &r, for_testing);
            let texts: Vec<&str> =
                builder.out.iter().map(|s| s.text.as_str()).collect();
            let expected = if for_testing { "axis=" } else { "facing=" };
            assert_eq!(texts, [expected], "{input}: {texts:?}");
        }
        // Vague values are borrowed from the registry, not cloned:
        // first-seen order and dedup across members are unchanged,
        // including a value only a later member carries.
        r.blocks.insert(
            "minecraft:spruce_log".into(),
            vec![(
                "axis".into(),
                vec!["y".into(), "w".into(), "x".into()],
            )],
        );
        let mut builder = SuggestionsBuilder::new("#minecraft:logs[axis=", 0);
        suggest(&mut builder, &r, true);
        let texts: Vec<&str> = builder.out.iter().map(|s| s.text.as_str()).collect();
        assert_eq!(texts, ["x", "y", "z", "w", ",", "]"], "{texts:?}");
    }

    #[test]
    fn vague_value_suggestion_state_indexes_the_pushed_key() {
        // The vague reader used to clone every property key into
        // its suggestion state, which the production `[states]`
        // parse never reads; the state now indexes the key pushed
        // into `vague` before its value is read, as the concrete
        // path's `PropertyValues` already did.
        let r = reg();
        let mut reader = Reader::new("#minecraft:logs[axis=");
        let mut parser = BlockParser::new(&mut reader, &r, true, true);
        assert!(parser.parse_inner().is_err());
        assert!(matches!(parser.sugg, Sugg::VaguePropertyValue(0)));
        assert_eq!(parser.vague[0].0, "axis");
        // Suggestions are unchanged, including the "," beside the
        // values of a tag whose members carry only this property
        // (the pushed key is not a used property yet).
        let mut builder = SuggestionsBuilder::new("#minecraft:logs[axis=", 0);
        suggest(&mut builder, &r, true);
        let texts: Vec<&str> =
            builder.out.iter().map(|s| s.text.as_str()).collect();
        assert_eq!(texts, ["x", "y", "z", ",", "]"], "{texts:?}");
        // The placeholder value is filled in place: a multi-state
        // list shapes every value under its own key, and the
        // malformed-value errors still name the pushed key and
        // rewind the whole list.
        let mut reader =
            Reader::new("[\"open_bit\"=true,axis=y,\"facing\"=\"east\"]");
        assert_eq!(
            parse_property_list(&mut reader).unwrap(),
            [
                ("open_bit".into(), "true".into()),
                ("axis".into(), "y".into()),
                ("facing".into(), "east".into()),
            ]
        );
        for bad in ["[axis=\"a b\"]", "[\"open_bit\"=]"] {
            let mut reader = Reader::new(bad);
            assert!(parse_property_list(&mut reader).is_err(), "{bad}");
            assert_eq!(reader.cursor, 0, "{bad}");
        }
    }

    #[test]
    fn borrowed_property_values_keep_exact_and_canonical_spellings() {
        // The registry spelling is borrowed, not cloned per
        // property, and a direction name resolves onto a
        // non-canonical registry int (`05`/`00`) exactly as the
        // int spelling `5` canonicalises onto it — the name
        // form used to reject there while the int form applied.
        let values = vec!["00".to_owned(), "05".to_owned()];
        assert!(std::ptr::eq(
            normalized_property_value("block_face", &values, "east").unwrap(),
            values[1].as_str()
        ));
        assert!(std::ptr::eq(
            property_value(&values, "05").unwrap(),
            values[1].as_str()
        ));
        let mut r = reg();
        r.blocks.insert(
            "minecraft:amethyst_cluster".into(),
            vec![
                ("minecraft:block_face".into(), values),
                ("open_bit".into(), vec!["true".into(), "false".into()]),
            ],
        );
        for (input, expected) in [
            (
                "minecraft:amethyst_cluster[open_bit=true]",
                ("open_bit", "true"),
            ),
            (
                "minecraft:amethyst_cluster[block_face=5]",
                ("minecraft:block_face", "05"),
            ),
            (
                "minecraft:amethyst_cluster[block_face=east]",
                ("minecraft:block_face", "05"),
            ),
            (
                "minecraft:amethyst_cluster[minecraft:block_face=down]",
                ("minecraft:block_face", "00"),
            ),
        ] {
            let mut reader = Reader::new(input);
            let parsed = parse(&mut reader, &r, false).unwrap();
            assert_eq!(
                parsed.properties,
                [(expected.0.into(), expected.1.into())],
                "{input}"
            );
        }
        // The separate [states] validation keeps the same
        // spellings, exact pair and canonicalised pair alike.
        assert_eq!(
            validate_properties(
                &r,
                "minecraft:amethyst_cluster",
                &[],
                vec![
                    ("open_bit".into(), "true".into()),
                    ("block_face".into(), "east".into()),
                ],
            )
            .unwrap(),
            [
                ("open_bit".into(), "true".into()),
                ("minecraft:block_face".into(), "05".into()),
            ]
        );
        // A direction the block does not take still rejects in
        // both forms, name and int alike.
        let mut reader = Reader::new("minecraft:amethyst_cluster[block_face=up]");
        assert!(parse(&mut reader, &r, false).is_err());
        assert_eq!(reader.cursor, 0);
        assert!(validate_properties(
            &r,
            "minecraft:amethyst_cluster",
            &[],
            vec![("block_face".into(), "1".into())],
        )
        .is_err());
    }

    #[test]
    fn property_spelling_piecewise_namespaced_candidates_keep_spellings() {
        // Namespaced candidates are matched as borrowed pieces
        // and duplicates are dropped at their first occurrence,
        // instead of formatting `minecraft:{bare}` (and the alias
        // and canonical forms) in the exact pass and again in the
        // segment pass only to drop the ones that do not match.
        // Every chosen spelling must stay the one the formatted
        // candidate list chose, in the same candidate order:
        // exact before segment, definition spelling before bare
        // before namespaced before alias before canonical.
        for (name, prefix, expected) in [
            ("open_bit", "m", Some("minecraft:open_bit")),
            ("open_bit", "mine", Some("minecraft:open_bit")),
            ("open_bit", "open", Some("open_bit")),
            ("open_bit", "bit", Some("open_bit")),
            ("open_bit", "minecraft:bit", Some("minecraft:open_bit")),
            ("minecraft:open_bit", "open", Some("open_bit")),
            ("minecraft:open_bit", "bit", Some("minecraft:open_bit")),
            ("minecraft:cardinal_direction", "fac", Some("facing")),
            (
                "minecraft:cardinal_direction",
                "card",
                Some("cardinal_direction"),
            ),
            (
                "minecraft:cardinal_direction",
                "dir",
                Some("minecraft:cardinal_direction"),
            ),
            ("facing", "card", Some("cardinal_direction")),
            ("facing", "minecraft:card", Some("minecraft:cardinal_direction")),
            ("facing", "minecraft:dir", Some("minecraft:cardinal_direction")),
            ("half", "minecraft:vert", Some("minecraft:vertical_half")),
            ("pillar_axis", "ax", Some("axis")),
            ("axis", "pillar", Some("pillar_axis")),
            ("Open_Bit", "mine", Some("minecraft:Open_Bit")),
            // The `:` is not a segment separator: a prefix
            // matching only across the namespace boundary, or
            // nothing at all, still completes to nothing.
            ("open_bit", "craft:open", None),
            ("open_bit", "xyz", None),
            ("axis", "xyz", None),
            ("open_bit", "minecraft:xyz", None),
        ] {
            assert_eq!(
                property_spelling(name, prefix).as_deref(),
                expected,
                "{name} / {prefix}"
            );
        }
    }

    #[test]
    fn direction_alternate_suggestions_borrow_static_spellings() {
        // The alternate spelling of a direction value is always a
        // static name or facing-id text (`DIRECTIONS` /
        // `DIRECTION_IDS`), borrowed instead of materialised per
        // value before the prefix/duplicate checks. Every one of
        // the six must still complete in both directions, in
        // definition order, and a mixed/non-canonical registry
        // must not gain a duplicate alternate.
        let mut r = reg();
        r.blocks.insert(
            "minecraft:piston".into(),
            vec![(
                "facing_direction".into(),
                DIRECTION_IDS.iter().map(|s| s.to_string()).collect(),
            )],
        );
        r.blocks.insert(
            "minecraft:amethyst_cluster".into(),
            vec![(
                "minecraft:block_face".into(),
                DIRECTIONS.iter().map(|s| s.to_string()).collect(),
            )],
        );
        for (index, name) in DIRECTIONS.iter().enumerate() {
            // One letter: each direction's initial is unique, and
            // `up` typed whole would be exact-remaining-dropped.
            let input = format!("minecraft:piston[facing_direction={}", &name[..1]);
            let mut builder = SuggestionsBuilder::new(&input, 0);
            suggest(&mut builder, &r, false);
            let texts: Vec<&str> = builder.out.iter().map(|s| s.text.as_str()).collect();
            let mut expected: Vec<&str> = DIRECTION_IDS.to_vec();
            expected.push(name);
            assert_eq!(texts, expected, "{input}: {texts:?}");

            let input = format!(
                "minecraft:amethyst_cluster[block_face=\"{}",
                DIRECTION_IDS[index]
            );
            let mut builder = SuggestionsBuilder::new(&input, 0);
            suggest(&mut builder, &r, false);
            let texts: Vec<&str> = builder.out.iter().map(|s| s.text.as_str()).collect();
            let mut expected: Vec<&str> = DIRECTIONS.to_vec();
            expected.push(DIRECTION_IDS[index]);
            assert_eq!(texts, expected, "{input}: {texts:?}");
        }
        // `east` is already a definition value (beside its
        // canonical and non-canonical ids), and `5` already is
        // one beside `east`: no alternate is suggested twice.
        r.blocks.insert(
            "minecraft:piston".into(),
            vec![(
                "facing_direction".into(),
                vec!["5".into(), "05".into(), "east".into()],
            )],
        );
        let mut builder = SuggestionsBuilder::new("minecraft:piston[facing_direction=ea", 0);
        suggest(&mut builder, &r, false);
        let texts: Vec<&str> = builder.out.iter().map(|s| s.text.as_str()).collect();
        assert_eq!(texts, ["5", "05", "east"], "{texts:?}");
        r.blocks.insert(
            "minecraft:amethyst_cluster".into(),
            vec![(
                "minecraft:block_face".into(),
                vec!["east".into(), "5".into()],
            )],
        );
        let mut builder =
            SuggestionsBuilder::new("minecraft:amethyst_cluster[block_face=\"05", 0);
        suggest(&mut builder, &r, false);
        let texts: Vec<&str> = builder.out.iter().map(|s| s.text.as_str()).collect();
        assert_eq!(texts, ["east", "5"], "{texts:?}");
    }

    #[test]
    fn property_name_suggestions_append_suffix_in_one_allocation() {
        // The chosen spelling reserves room for the quote pair
        // plus `=` its suggestion appends, on every return path
        // (plain, namespaced candidate, and the namespaced
        // segment shortcut), so suggesting a property name is
        // one allocation instead of a formatted second string.
        for (name, prefix, expected) in [
            ("axis", "ax", "axis"),
            ("open_bit", "mine", "minecraft:open_bit"),
            ("vertical_half", "minecraft:hal", "minecraft:vertical_half"),
        ] {
            let spelling = property_spelling(name, prefix).unwrap();
            assert_eq!(spelling, expected, "{name} / {prefix}");
            assert!(
                spelling.capacity() >= spelling.len() + 3,
                "{name} / {prefix}: capacity {} for len {}",
                spelling.capacity(),
                spelling.len()
            );
        }
        // The appended suffix is unchanged on both name paths,
        // quoted and unquoted alike.
        let r = reg();
        for (input, for_testing, expected) in [
            ("minecraft:oak_log[ax", false, "axis="),
            ("minecraft:oak_log[\"ax", false, "\"axis\"="),
            ("minecraft:oak_log['ax", false, "'axis'="),
            ("#minecraft:logs[ax", true, "axis="),
            ("#minecraft:logs[\"ax", true, "\"axis\"="),
        ] {
            let mut builder = SuggestionsBuilder::new(input, 0);
            suggest(&mut builder, &r, for_testing);
            let texts: Vec<&str> = builder.out.iter().map(|s| s.text.as_str()).collect();
            assert_eq!(texts, [expected], "{input}: {texts:?}");
        }
    }

    #[test]
    fn value_suggestions_dedupe_values_and_alternates_once() {
        // `add_values` dedupes the definition's values against
        // their earlier entries in place (no `seen` set): a
        // repeated registry value is suggested once, in
        // first-occurrence order, and a direction alternate —
        // already deduplicated and disjoint from the values
        // where it is built — still follows them exactly once.
        let mut r = reg();
        r.blocks.insert(
            "minecraft:piston".into(),
            vec![(
                "facing_direction".into(),
                vec!["5".into(), "5".into(), "2".into()],
            )],
        );
        let mut builder = SuggestionsBuilder::new("minecraft:piston[facing_direction=ea", 0);
        suggest(&mut builder, &r, false);
        let texts: Vec<&str> = builder.out.iter().map(|s| s.text.as_str()).collect();
        assert_eq!(texts, ["5", "2", "east"], "{texts:?}");

        r.blocks.insert(
            "minecraft:oak_log".into(),
            vec![("axis".into(), vec!["x".into(), "x".into(), "y".into()])],
        );
        let mut builder = SuggestionsBuilder::new("minecraft:oak_log[axis=", 0);
        suggest(&mut builder, &r, false);
        let texts: Vec<&str> = builder.out.iter().map(|s| s.text.as_str()).collect();
        assert_eq!(texts, ["x", "y"], "{texts:?}");
    }

    #[test]
    fn next_property_comma_counts_distinct_canonical_properties_only() {
        // The comma after a complete property is offered while a
        // canonical property remains, counting alias/prefixed
        // spellings of one property once — the early-stop count
        // must agree with the full distinct count at, below and
        // above the boundary.
        let mut r = reg();
        r.blocks.insert(
            "minecraft:oak_door".into(),
            vec![
                ("pillar_axis".into(), vec!["x".into(), "y".into()]),
                ("axis".into(), vec!["x".into(), "y".into()]),
                ("open_bit".into(), vec!["true".into(), "false".into()]),
                (
                    "minecraft:open_bit".into(),
                    vec!["true".into(), "false".into()],
                ),
                ("half".into(), vec!["top".into(), "bottom".into()]),
                (
                    "vertical_half".into(),
                    vec!["top".into(), "bottom".into()],
                ),
            ],
        );
        for (input, expected) in [
            ("minecraft:oak_door[axis=y", vec!["]", ","]),
            (
                "minecraft:oak_door[axis=y,open_bit=true",
                vec!["]", ","],
            ),
            (
                "minecraft:oak_door[axis=y,open_bit=true,half=top",
                vec!["]"],
            ),
        ] {
            let mut builder = SuggestionsBuilder::new(input, 0);
            suggest(&mut builder, &r, false);
            let texts: Vec<&str> =
                builder.out.iter().map(|s| s.text.as_str()).collect();
            assert_eq!(texts, expected, "{input}: {texts:?}");
        }
    }

    #[test]
    fn property_name_suggestions_examine_each_canonical_property_once() {
        // A canonical property is marked seen even when no
        // spelling matches the prefix, instead of re-running
        // `property_spelling` for its alias/prefixed duplicate
        // entries and for the same property of every tag member.
        // That is only sound because every spelling of one
        // canonical property shares the same candidate set: a
        // no-match stays a no-match under any spelling or member
        // order, and a match still returns the first examined
        // entry's spelling.
        let mut r = reg();
        r.blocks.insert(
            "minecraft:oak_door".into(),
            vec![
                ("axis".into(), vec!["x".into(), "y".into()]),
                ("pillar_axis".into(), vec!["x".into(), "y".into()]),
                ("minecraft:open_bit".into(), vec!["true".into()]),
                ("open_bit".into(), vec!["true".into()]),
                ("half".into(), vec!["top".into()]),
                ("minecraft:vertical_half".into(), vec!["top".into()]),
            ],
        );
        for (input, expected) in [
            ("minecraft:oak_door[xyz", Vec::<&str>::new()),
            ("minecraft:oak_door[ax", vec!["axis="]),
            ("minecraft:oak_door[pill", vec!["pillar_axis="]),
            ("minecraft:oak_door[bit", vec!["minecraft:open_bit="]),
            ("minecraft:oak_door[open", vec!["open_bit="]),
            ("minecraft:oak_door[hal", vec!["half="]),
            // The first examined spelling wins behind a typed
            // namespace too, exactly as before the seen marking
            // moved ahead of the match check.
            (
                "minecraft:oak_door[minecraft:hal",
                vec!["minecraft:half="],
            ),
        ] {
            let mut builder = SuggestionsBuilder::new(input, 0);
            suggest(&mut builder, &r, false);
            let texts: Vec<&str> =
                builder.out.iter().map(|s| s.text.as_str()).collect();
            assert_eq!(texts, expected, "{input}: {texts:?}");
        }
        // The vague/tag path: members carry different spellings
        // of the same canonical properties, in either order.
        for (oak, spruce) in [
            ("axis", "pillar_axis"),
            ("pillar_axis", "axis"),
        ] {
            r.blocks.insert(
                "minecraft:oak_log".into(),
                vec![
                    (oak.into(), vec!["x".into(), "y".into()]),
                    ("minecraft:open_bit".into(), vec!["true".into()]),
                ],
            );
            r.blocks.insert(
                "minecraft:spruce_log".into(),
                vec![
                    (spruce.into(), vec!["x".into(), "y".into()]),
                    ("open_bit".into(), vec!["true".into()]),
                ],
            );
            for (input, expected) in [
                ("#minecraft:logs[xyz", Vec::<&str>::new()),
                ("#minecraft:logs[ax", vec!["axis="]),
                ("#minecraft:logs[pill", vec!["pillar_axis="]),
                ("#minecraft:logs[bit", vec!["minecraft:open_bit="]),
                ("#minecraft:logs[open", vec!["open_bit="]),
            ] {
                let mut builder = SuggestionsBuilder::new(input, 0);
                suggest(&mut builder, &r, true);
                let texts: Vec<&str> =
                    builder.out.iter().map(|s| s.text.as_str()).collect();
                assert_eq!(texts, expected, "{oak}/{spruce} {input}: {texts:?}");
            }
        }
    }
}
