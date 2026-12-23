//! `SnbtGrammar`/`TagParser` over NbtOps, shared by commands and persistent codecs.
//!
//! Live production path: Bedrock `/data` in `src/commands.rs` (`cmd_data`)
//! calls `horizon_command::snbt::parse_fully`, which delegates here via
//! `parse_snbt_argument`; the parsed compound drives `Effect::DataStorage`
//! pairs and entity `CustomName`/`Health` effects, and malformed input is a
//! command error; plugin SNBT (`src/plugins.rs` `normalize_plugin_nbt`)
//! reaches the same `parse_fully` for item `nbt` and `data.snbt_to_json`.
//! The former local split/substring scans in `cmd_data` were
//! deleted, and the other SNBT entry points (`horizon-client-core`
//! component/`nbt_path`, loot, item data/NBT) delegate to `parse_snbt` /
//! `parse_snbt_utf16` here, so this is the single SNBT parser owner.
//! Every `pub` surface is caller-backed cross-crate (grep of src/ +
//! crates/): `parse_snbt_argument`/`snbt_suggestions` and the
//! `SnbtError` fields in horizon-command, `parse_snbt_utf16` in
//! horizon-items/-client-core, `snbt_whitespace` in horizon-client-core
//! (`item_predicate` trailing-text check), `parse_snbt` in
//! horizon-world/-items/-client-core, so no demotion applies.
//! `snbt_suggestions` has no Bedrock completion caller yet
//! (AvailableCommands has no SNBT suggestion UI); it is live only
//! through horizon-command argument suggestions. No PASS claim: that
//! needs a green snapshot check plus supervisor confirmation, and
//! EXBY's phone test for Bedrock behaviour.
use super::{Compound, JavaString, Tag};
use std::borrow::Cow;

/// A grammar failure, with an input-relative cursor and its completion suppliers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SnbtError {
    pub key: &'static str,
    pub args: Vec<String>,
    pub cursor: usize,
    // Module-private: the only reader is `snbt_suggestions` below (grep of
    // src/ + crates/ shows no production caller reading this field, and no
    // external `SnbtError` construction/destructuring); the remaining `pub`
    // surface is caller-backed cross-crate (`key`/`args`/`cursor` read in
    // horizon-command's `parse_tag_argument`, the five functions called from
    // horizon-command/-items/-client-core/-world production paths).
    suggestions: Vec<String>,
}
impl std::fmt::Display for SnbtError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} at {}", self.key, self.cursor)?;
        for arg in &self.args {
            write!(f, ": {arg}")?;
        }
        Ok(())
    }
}
impl std::error::Error for SnbtError {}

#[derive(Clone, Copy)]
enum Input<'a> {
    Utf8(&'a str),
    Utf16(&'a [u16]),
}
#[inline]
fn is_ascii_snbt_whitespace(b: u8) -> bool {
    matches!(b, 0x09..=0x0d | 0x1c..=0x20)
}

#[inline]
fn is_ascii_digit_radix(b: u8, radix: u32) -> bool {
    match radix {
        2 => matches!(b, b'0' | b'1'),
        10 => b.is_ascii_digit(),
        16 => b.is_ascii_hexdigit(),
        // Only the three grammar radices reach here; anything else is
        // not a digit rather than `char::is_digit`'s radix panic.
        _ => false,
    }
}

impl Input<'_> {
    #[inline]
    fn at(self, cursor: usize) -> Option<u32> {
        match self {
            Self::Utf8(text) => {
                let b = *text.as_bytes().get(cursor)?;
                if b < 0x80 {
                    Some(u32::from(b))
                } else {
                    text.get(cursor..)?.chars().next().map(u32::from)
                }
            }
            Self::Utf16(text) => text.get(cursor).copied().map(u32::from),
        }
    }
    #[inline]
    fn width(self, value: u32) -> usize {
        match self {
            // Width by range, not `char::from_u32(..).expect(..)`:
            // `at` only yields scalars on this branch, but the cursor
            // arithmetic stays total if that ever changes.
            Self::Utf8(_) => match value {
                0..=0x7f => 1,
                0x80..=0x7ff => 2,
                0x800..=0xffff => 3,
                _ => 4,
            },
            Self::Utf16(_) => 1,
        }
    }
}

/// `TagParser.parseAsArgument`: one value, preserving a byte cursor for UTF-8.
pub fn parse_snbt_argument(text: &str) -> Result<(Tag, usize), SnbtError> {
    Parser::new(Input::Utf8(text)).parse()
}

/// One value in a Java string; its cursor counts UTF-16 code units.
pub fn parse_snbt_utf16(text: &[u16]) -> Result<(Tag, usize), SnbtError> {
    Parser::new(Input::Utf16(text)).parse()
}

/// One value and its byte count, with a printable error for non-command callers.
pub fn parse_snbt(text: &str) -> Result<(Tag, usize), String> {
    parse_snbt_argument(text).map_err(|error| error.to_string())
}

/// `ParserBasedArgument.listSuggestions`: the grammar's longest-position suppliers.
pub fn snbt_suggestions(text: &str) -> (usize, Vec<String>) {
    let mut parser = Parser::new(Input::Utf8(text));
    parser.collect_suggestions = true;
    match parser.value() {
        Ok(_) if parser.cursor > parser.suggestion_cursor => {
            parser.suggestions.clear();
            parser.suggestion_cursor = parser.cursor;
        }
        Ok(_) => {}
        Err(error) => {
            // Record in place: collecting the error's suggestions into
            // an intermediate `Vec<&str>` first allocated on every
            // failed suggestion parse for no change in outcome.
            for value in &error.suggestions {
                parser.record(error.cursor, &[value.as_str()]);
            }
            // A failure past every recorded continuation with no
            // suppliers of its own (e.g. `{a:` awaiting a value, where
            // the only record is the key's quote alternative) must not
            // report those stale behind-cursor suggestions as the
            // longest position: the furthest failure is the error
            // cursor, and it offers nothing.
            if error.suggestions.is_empty() && error.cursor > parser.suggestion_cursor {
                parser.suggestion_cursor = error.cursor;
                parser.suggestions.clear();
            }
        }
    }
    (parser.suggestion_cursor, parser.suggestions)
}

/// `StringReader.skipWhitespace`, not Unicode's broader White_Space property.
pub fn snbt_whitespace(value: u32) -> bool {
    (value < 0x80 && is_ascii_snbt_whitespace(value as u8))
        || matches!(value, 0x1680 | 0x2000..=0x2006
            | 0x2008..=0x200a | 0x2028..=0x2029 | 0x205f | 0x3000)
}

struct IntegerLiteral<'a> {
    digits: Cow<'a, str>,
    radix: u32,
    minus: bool,
    signed: Option<bool>,
    kind: Option<u8>,
}

struct Parser<'a> {
    input: Input<'a>,
    cursor: usize,
    depth: usize,
    literal_failure: Option<(usize, &'static str, &'static [&'static str])>,
    collect_suggestions: bool,
    suggestion_cursor: usize,
    suggestions: Vec<String>,
}
impl<'a> Parser<'a> {
    fn new(input: Input<'a>) -> Self {
        Self {
            input,
            cursor: 0,
            depth: 0,
            literal_failure: None,
            collect_suggestions: false,
            suggestion_cursor: 0,
            suggestions: Vec::new(),
        }
    }
    fn parse(mut self) -> Result<(Tag, usize), SnbtError> {
        let value = self.value().map_err(|error| {
            // Grammar.parseForCommands uses the first error at the furthest cursor,
            // including failures from alternatives or optional terms that backtracked.
            // The nesting refusal is not a grammar error: it aborts the parse as is.
            if let Some((cursor, expected, values)) = self.literal_failure
                && error.key != "arguments.nbtpath.too_deep"
                && cursor >= error.cursor
            {
                return SnbtError {
                    key: "argument.literal.incorrect",
                    args: vec![expected.to_owned()],
                    cursor,
                    suggestions: values.iter().map(|value| (*value).to_owned()).collect(),
                };
            }
            error
        })?;
        Ok((value, self.cursor))
    }
    fn error(&self, key: &'static str) -> SnbtError {
        SnbtError {
            key,
            args: Vec::new(),
            cursor: self.cursor,
            suggestions: Vec::new(),
        }
    }
    fn integer_error(
        &self,
        digits: &str,
        minus: bool,
        kind: u8,
        signed: bool,
        radix: u32,
        magnitude: Option<u64>,
    ) -> SnbtError {
        // The IntegerLiteral factories expose the Java numeric parser's detail.
        let text = if minus {
            format!("-{digits}")
        } else {
            digits.to_owned()
        };
        let for_input = || {
            if radix == 10 {
                format!("For input string: \"{text}\"")
            } else {
                format!("For input string: \"{text}\" under radix {radix}")
            }
        };
        let message = match magnitude {
            Some(value) if kind < 2 && value <= i32::MAX as u64 + u64::from(minus) => {
                if signed {
                    format!("Value out of range. Value:\"{text}\" Radix:{radix}")
                } else {
                    format!("out of range: {value}")
                }
            }
            Some(value) if !signed && kind == 2 && value <= i64::MAX as u64 => {
                format!("String value {text} exceeds range of unsigned int.")
            }
            None if !signed && kind == 3 => {
                format!("String value {text} exceeds range of unsigned long.")
            }
            _ => for_input(),
        };
        let mut error = self.error("snbt.parser.number_parse_failure");
        error.args.push(message);
        error
    }
    /// Advance the longest-only suggestion slot to `cursor`; false when
    /// not collecting or behind the furthest cursor already recorded.
    fn suggestion_slot(&mut self, cursor: usize) -> bool {
        if !self.collect_suggestions || cursor < self.suggestion_cursor {
            return false;
        }
        if cursor > self.suggestion_cursor {
            self.suggestion_cursor = cursor;
            self.suggestions.clear();
        }
        true
    }
    fn record(&mut self, cursor: usize, values: &[&str]) {
        if !self.suggestion_slot(cursor) {
            return;
        }
        for value in values {
            if !self.suggestions.iter().any(|present| present == value) {
                self.suggestions.push((*value).to_owned());
            }
        }
    }
    /// `record` for one terminal char, without allocating its
    /// one-char `String` first only for `record` to discard it behind
    /// the furthest cursor or as a duplicate: `eat` fails on most
    /// alternatives a suggestion parse tries.
    fn record_char(&mut self, cursor: usize, value: u8) {
        if !self.suggestion_slot(cursor) {
            return;
        }
        if !self
            .suggestions
            .iter()
            .any(|present| matches!(present.as_bytes(), [byte] if *byte == value))
        {
            self.suggestions.push(char::from(value).to_string());
        }
    }
    /// A failed terminal in an alternative or optional term still contributes to
    /// `ErrorCollector.LongestOnly`; keep the first such terminal at the furthest position.
    fn record_literal(&mut self, cursor: usize, expected: &'static str, values: &'static [&str]) {
        if self
            .literal_failure
            .is_none_or(|(previous, _, _)| cursor > previous)
        {
            self.literal_failure = Some((cursor, expected, values));
        }
        self.record(cursor, values);
    }
    fn eat_alternative(&mut self, expected: &'static str, values: &'static [&str]) -> bool {
        let start = self.cursor;
        self.skip();
        if self.peek().is_some_and(|c| {
            values
                .iter()
                .any(|value| c == u32::from(value.as_bytes()[0]))
        }) {
            self.bump();
            true
        } else {
            self.record_literal(self.cursor, expected, values);
            self.cursor = start;
            false
        }
    }
    #[inline]
    fn skip(&mut self) {
        if let Input::Utf8(text) = self.input {
            let bytes = text.as_bytes();
            while let Some(&b) = bytes.get(self.cursor) {
                if b < 0x80 {
                    if is_ascii_snbt_whitespace(b) {
                        self.cursor += 1;
                    } else {
                        return;
                    }
                } else {
                    let Some(c) = text[self.cursor..].chars().next() else {
                        return;
                    };
                    if snbt_whitespace(u32::from(c)) {
                        self.cursor += c.len_utf8();
                    } else {
                        return;
                    }
                }
            }
            return;
        }
        while self.peek().is_some_and(snbt_whitespace) {
            self.bump();
        }
    }
    fn peek(&self) -> Option<u32> {
        self.input.at(self.cursor)
    }
    fn bump(&mut self) -> Option<u32> {
        let value = self.peek()?;
        self.cursor += self.input.width(value);
        Some(value)
    }
    fn eat(&mut self, value: u8) -> bool {
        let start = self.cursor;
        self.skip();
        if self.peek() == Some(u32::from(value)) {
            self.bump();
            true
        } else {
            self.record_char(self.cursor, value);
            self.cursor = start;
            false
        }
    }
    fn expect(&mut self, value: u8) -> Result<(), SnbtError> {
        if self.eat(value) {
            Ok(())
        } else {
            self.skip();
            let text = char::from(value).to_string();
            let mut error = self.error("argument.literal.incorrect");
            error.args.push(text.clone());
            error.suggestions.push(text);
            Err(error)
        }
    }
    fn lower(&mut self) -> Option<u8> {
        self.skip();
        u8::try_from(self.peek()?)
            .ok()
            .map(|value| value.to_ascii_lowercase())
    }
    fn enter(&mut self) -> Result<(), SnbtError> {
        // The shared NBT boundary already limits containers to 512. Count builtin
        // calls too: deeply nested bool(...) must not overflow the native stack.
        if self.depth >= 512 {
            return Err(self.error("arguments.nbtpath.too_deep"));
        }
        self.depth += 1;
        Ok(())
    }
    fn value(&mut self) -> Result<Tag, SnbtError> {
        self.skip();
        match self.peek() {
            Some(0x7b) => {
                self.enter()?;
                let value = self.compound();
                self.depth -= 1;
                value
            }
            Some(0x5b) => {
                self.enter()?;
                let value = self.list();
                self.depth -= 1;
                value
            }
            Some(0x22 | 0x27) => self.string().map(Tag::String),
            Some(0x2b | 0x2d | 0x2e | 0x30..=0x39) => {
                let start = self.cursor;
                match self.float() {
                    Ok(Some(value)) => Ok(value),
                    Ok(None) => match self.integer_literal() {
                        Ok(integer) => match self.create_integer(integer, None) {
                            Ok(value) => Ok(value),
                            // A failed integer creation (overflow, a
                            // negative unsigned value) is a failed
                            // numeral like a non-finite float: it does
                            // not cut the unquoted-or-builtin
                            // alternative either, so `128bx` reaches
                            // further as a word than as a byte.
                            Err(error) => self.word_after_number_error(start, error),
                        },
                        Err(error) => self.word_after_number_error(start, error),
                    },
                    // A failed float lookahead does not cut the alternatives
                    // either: `.true` reaches further as an unquoted-or-builtin
                    // word than as a numeral missing its decimal digits.
                    Err(error) => self.word_after_number_error(start, error),
                }
            }
            _ => self.word(),
        }
    }
    /// The number lookahead does not cut the alternatives: the
    /// unquoted-or-builtin rule can advance further than a failed numeral.
    fn word_after_number_error(
        &mut self,
        start: usize,
        error: SnbtError,
    ) -> Result<Tag, SnbtError> {
        let number_literal_failure = self.literal_failure;
        self.cursor = start;
        self.word().map_err(|word_error| {
            // On a tie, a terminal from the later branch cannot
            // replace the earlier numeral error (e.g. a missing hex digit,
            // an incomplete exponent, or a non-finite float).
            if self
                .literal_failure
                .is_some_and(|(cursor, _, _)| cursor <= error.cursor)
            {
                self.literal_failure = number_literal_failure;
            }
            if word_error.cursor > error.cursor {
                word_error
            } else {
                error
            }
        })
    }
    fn unquoted(&mut self) -> Result<Cow<'a, str>, SnbtError> {
        self.skip();
        if let Input::Utf8(text) = self.input {
            let bytes = text.as_bytes();
            let start = self.cursor;
            let mut end = start;
            while let Some(&b) = bytes.get(end) {
                if !b.is_ascii_alphanumeric() && !matches!(b, b'_' | b'-' | b'.' | b'+') {
                    break;
                }
                end += 1;
            }
            self.cursor = end;
            return if start == end {
                Err(self.error("snbt.parser.expected_unquoted_string"))
            } else {
                Ok(Cow::Borrowed(&text[start..end]))
            };
        }
        let mut value = String::new();
        while let Some(c) = self.peek().and_then(|c| u8::try_from(c).ok()) {
            if !c.is_ascii_alphanumeric() && !matches!(c, b'_' | b'-' | b'.' | b'+') {
                break;
            }
            self.bump();
            value.push(char::from(c));
        }
        if value.is_empty() {
            Err(self.error("snbt.parser.expected_unquoted_string"))
        } else {
            Ok(Cow::Owned(value))
        }
    }
    fn string(&mut self) -> Result<JavaString, SnbtError> {
        self.skip();
        let Some(quote @ (0x22 | 0x27)) = self.peek() else {
            self.record_literal(self.cursor, "\"", &["\"", "'"]);
            return self.unquoted().map(|value| {
                // Unquoted strings are strictly ASCII.
                JavaString(value.as_bytes().iter().map(|&b| u16::from(b)).collect())
            });
        };
        self.cursor += 1;
        let mut units = Vec::new();
        if let Input::Utf8(text) = self.input {
            let bytes = text.as_bytes();
            let quote_byte = quote as u8;
            loop {
                let start = self.cursor;
                let mut i = start;
                while i < bytes.len() {
                    let b = bytes[i];
                    if b == quote_byte || b == b'\\' || b >= 0x80 {
                        break;
                    }
                    i += 1;
                }
                if i > start {
                    units.extend(bytes[start..i].iter().map(|&b| u16::from(b)));
                    self.cursor = i;
                }
                if i >= bytes.len() {
                    return Err(self.unterminated_string());
                }
                let b = bytes[i];
                if b == quote_byte {
                    self.cursor = i + 1;
                    return Ok(JavaString(units));
                }
                if b == b'\\' {
                    self.cursor = i + 1;
                    self.escape(&mut units)?;
                } else {
                    // `i` is a char boundary (the scan only crossed
                    // ASCII), but a missing char is an unterminated
                    // string, not a panic on player-supplied text.
                    let Some(c) = text[i..].chars().next() else {
                        return Err(self.unterminated_string());
                    };
                    self.cursor = i + c.len_utf8();
                    push_code_point(&mut units, u32::from(c));
                }
            }
        }
        // UTF-16 input, mirroring the UTF-8 run scan above: a run of
        // units that is neither the quote nor a backslash copies in
        // one `extend_from_slice` instead of a `bump` +
        // `push_code_point` per unit. Every unit is `<= 0xffff`, so
        // `push_code_point` pushed it unchanged (lone surrogates
        // included); the bulk copy is byte-for-byte the same result,
        // and quote/backslash/end handling is unchanged. The UTF-8
        // branch above always returns, so the `else` is unreachable
        // in practice and stays total rather than panicking.
        let Input::Utf16(text) = self.input else {
            return Err(self.unterminated_string());
        };
        let quote_unit = quote as u16;
        loop {
            let start = self.cursor;
            let mut i = start;
            while i < text.len() && text[i] != quote_unit && text[i] != 0x5c {
                i += 1;
            }
            if i > start {
                units.extend_from_slice(&text[start..i]);
                self.cursor = i;
            }
            if i >= text.len() {
                return Err(self.unterminated_string());
            }
            if text[i] == quote_unit {
                self.cursor = i + 1;
                return Ok(JavaString(units));
            }
            self.cursor = i + 1;
            self.escape(&mut units)?;
        }
    }
    fn unterminated_string(&self) -> SnbtError {
        // The contents rule fails first at the end; the closing quote, the
        // other quote and a backslash are what could continue the string.
        let mut error = self.error("snbt.parser.invalid_string_contents");
        error.suggestions = ["\"", "'", "\\"].map(str::to_owned).to_vec();
        error
    }
    fn escape(&mut self, units: &mut Vec<u16>) -> Result<(), SnbtError> {
        // StringReaderTerms terminals skip whitespace even after a backslash;
        // fixed-width hex runs and ordinary quoted contents do not.
        self.skip();
        self.record(
            self.cursor,
            &[
                "b", "s", "t", "n", "f", "r", "\\", "'", "\"", "x", "u", "U", "N",
            ],
        );
        let escape_cursor = self.cursor;
        let value = match self.bump() {
            Some(0x62) => 8,
            Some(0x73) => 32,
            Some(0x74) => 9,
            Some(0x6e) => 10,
            Some(0x66) => 12,
            Some(0x72) => 13,
            Some(c @ (0x5c | 0x27 | 0x22)) => c,
            Some(c @ (0x78 | 0x75 | 0x55)) => {
                let count = match c {
                    0x78 => 2,
                    0x75 => 4,
                    _ => 8,
                };
                let digits_cursor = self.cursor;
                let mut value = 0u32;
                for _ in 0..count {
                    let Some(digit) = self
                        .peek()
                        .and_then(char::from_u32)
                        .and_then(|c| c.to_digit(16))
                    else {
                        let mut error = self.error("snbt.parser.expected_hex_escape");
                        error.cursor = digits_cursor;
                        error.args.push(count.to_string());
                        return Err(error);
                    };
                    self.bump();
                    value = (value << 4) | digit;
                }
                if value > 0x10ffff {
                    let mut error = self.error("snbt.parser.invalid_codepoint");
                    error.args.push(format!("U+{value:08X}"));
                    return Err(error);
                }
                value
            }
            Some(0x4e) => {
                self.expect(b'{')?;
                // The parser only finds the closing brace;
                // `character_names::code_point_of` is the single
                // owner of what a name may contain. The former local
                // ASCII-only scan duplicated that validity table and
                // diverged from it: names Java resolves by trimming
                // (tabbed ends) or by root-locale uppercasing a
                // non-ASCII char to ASCII (`grınnıng face`,
                // `black ſtar`, `…glaß`, `ﬁsh`) never reached the
                // owner, and a name it rejects for its spelling
                // (`LOW_LINE`) reported a missing `}` instead of
                // `invalid_character_name`. A quote or backslash
                // inside the braces is name content for the owner to
                // reject the same way, not a terminator: the other
                // quote is ordinary content in a quoted string, and
                // the named escape is one grammar unit, so neither
                // ends the string (or the name) first.
                // On UTF-8 input the name is the borrowed slice up to
                // the first `}` byte: `}` is ASCII and cannot occur
                // inside a multibyte sequence, and the cursor sits on
                // a char boundary after `{`, so the slice is exactly
                // the text the per-char loop collected, without its
                // allocation and per-char decode/push. UTF-16 input
                // still builds the string unit by unit.
                let name: Cow<'a, str> = if let Input::Utf8(text) = self.input {
                    let start = self.cursor;
                    let end = text.as_bytes()[start..]
                        .iter()
                        .position(|&b| b == b'}')
                        .map(|offset| start + offset)
                        .unwrap_or(text.len());
                    self.cursor = end;
                    Cow::Borrowed(&text[start..end])
                } else {
                    let mut name = String::new();
                    while let Some(c) = self.peek() {
                        if c == 0x7d {
                            break;
                        }
                        self.bump();
                        // UTF-16 input can carry a lone surrogate here; no
                        // character name contains one, so a replacement
                        // char simply makes the owner's lookup miss.
                        name.push(char::from_u32(c).unwrap_or('\u{fffd}'));
                    }
                    Cow::Owned(name)
                };
                // No local empty-name pre-check: that duplicated the
                // owner's empty rejection and reported it at the `}`
                // instead of past it, where every other invalid name
                // (the grammar action runs after the closing brace)
                // reports. `\N{}` and `\N{ }` both reach the owner.
                self.expect(b'}')?;
                crate::character_names::code_point_of(&name)
                    .ok_or_else(|| self.error("snbt.parser.invalid_character_name"))?
            }
            _ => {
                // The first escape alternative is what a failed literal reports.
                let mut error = self.error("argument.literal.incorrect");
                error.cursor = escape_cursor;
                error.args.push("b".to_owned());
                return Err(error);
            }
        };
        push_code_point(units, value);
        Ok(())
    }
    fn compound(&mut self) -> Result<Tag, SnbtError> {
        self.expect(b'{')?;
        let mut values = Compound::new();
        if self.eat(b'}') {
            return Ok(Tag::Compound(values));
        }
        loop {
            let key = self.string()?;
            self.expect(b':')?;
            let value = self.value()?;
            // The empty-key rejection is the compound-entry action, so it
            // runs only once key, colon and value have all matched: a
            // missing colon or malformed value reports that failure first,
            // and for `{'':1}` the furthest literal failure inside the
            // value (the float `.` alternative at the closing brace)
            // outranks `empty_key` in the longest-only collector, exactly
            // as the grammar's action timing makes it.
            if key.0.is_empty() {
                return Err(self.error("snbt.parser.empty_key"));
            }
            values.insert(key, value);
            if self.eat(b'}') {
                return Ok(Tag::Compound(values));
            }
            self.expect(b',')?;
            if self.eat(b'}') {
                return Ok(Tag::Compound(values));
            }
        }
    }
    fn list(&mut self) -> Result<Tag, SnbtError> {
        self.expect(b'[')?;
        let start = self.cursor;
        self.skip();
        let typed = match self.peek() {
            Some(0x42) => Some(0),
            Some(0x49) => Some(2),
            Some(0x4c) => Some(3),
            _ => None,
        };
        let typed = match typed {
            Some(kind) => {
                self.bump();
                self.eat_alternative(";", &[";"]).then_some(kind)
            }
            None => {
                self.record_literal(self.cursor, "B", &["B", "L", "I"]);
                None
            }
        };
        if typed.is_none() {
            self.cursor = start;
        }
        if let Some(kind) = typed {
            // One backing Vec for the declared element type, not one per
            // kind: `[B;…]`/`[I;…]`/`[L;…]` each build exactly the tag
            // their marker names, so the other two arrays never exist.
            enum TypedArray {
                Bytes(Vec<u8>),
                Ints(Vec<i32>),
                Longs(Vec<i64>),
            }
            let mut array = match kind {
                0 => TypedArray::Bytes(Vec::new()),
                2 => TypedArray::Ints(Vec::new()),
                _ => TypedArray::Longs(Vec::new()),
            };
            if !self.eat(b']') {
                loop {
                    let integer = self.integer_literal()?;
                    let value = integer_value(self.create_integer(integer, Some(kind))?);
                    match &mut array {
                        TypedArray::Bytes(bytes) => bytes.push(value as u8),
                        TypedArray::Ints(ints) => ints.push(value as i32),
                        TypedArray::Longs(longs) => longs.push(value),
                    }
                    if self.eat(b']') {
                        break;
                    }
                    self.expect(b',')?;
                    if self.eat(b']') {
                        break;
                    }
                }
            }
            return Ok(match array {
                TypedArray::Bytes(bytes) => Tag::ByteArray(bytes),
                TypedArray::Ints(ints) => Tag::IntArray(ints),
                TypedArray::Longs(longs) => Tag::LongArray(longs),
            });
        }
        let mut values = Vec::new();
        if !self.eat(b']') {
            loop {
                values.push(self.value()?);
                if self.eat(b']') {
                    break;
                }
                self.expect(b',')?;
                if self.eat(b']') {
                    break;
                }
            }
        }
        Ok(Tag::List(values))
    }
    fn sign(&mut self) -> bool {
        self.eat(b'-') || {
            self.eat(b'+');
            false
        }
    }
    fn digits(&mut self, radix: u32) -> Result<Option<Cow<'a, str>>, SnbtError> {
        self.skip();
        if let Input::Utf8(text) = self.input {
            let bytes = text.as_bytes();
            let start = self.cursor;
            let mut end = start;
            while let Some(&b) = bytes.get(end) {
                if b != b'_' && !is_ascii_digit_radix(b, radix) {
                    break;
                }
                end += 1;
            }
            self.cursor = end;
            if start == end {
                return Ok(None);
            }
            let slice = &text[start..end];
            if slice.starts_with('_') || slice.ends_with('_') {
                return Err(self.error("snbt.parser.underscore_not_allowed"));
            }
            return Ok(Some(Cow::Borrowed(slice)));
        }
        // UTF-16 input, mirroring the UTF-8 scan above: a numeral
        // contains exactly `_` and the ASCII digits of `radix`
        // (`char::is_digit` accepts nothing else, and a lone
        // surrogate terminated the old per-unit loop just as a
        // non-digit unit ends this scan), so scan the slice
        // directly instead of a `peek`/`bump`/`push` per unit, and
        // check the underscore edges on the slice before allocating
        // the owned copy the `Cow` still needs. The UTF-8 branch
        // above always returns, so the `else` is unreachable in
        // practice and stays total rather than panicking.
        let Input::Utf16(text) = self.input else {
            return Ok(None);
        };
        let start = self.cursor;
        let mut end = start;
        while let Some(&unit) = text.get(end) {
            if unit != 0x5f
                && !(unit < 0x80 && is_ascii_digit_radix(unit as u8, radix))
            {
                break;
            }
            end += 1;
        }
        self.cursor = end;
        if start == end {
            return Ok(None);
        }
        if text[start] == 0x5f || text[end - 1] == 0x5f {
            return Err(self.error("snbt.parser.underscore_not_allowed"));
        }
        Ok(Some(Cow::Owned(
            text[start..end]
                .iter()
                .map(|&unit| unit as u8 as char)
                .collect(),
        )))
    }
    fn required_digits(&mut self, radix: u32) -> Result<Cow<'a, str>, SnbtError> {
        self.digits(radix)?.ok_or_else(|| {
            self.error(match radix {
                2 => "snbt.parser.expected_binary_numeral",
                16 => "snbt.parser.expected_hex_numeral",
                _ => "snbt.parser.expected_decimal_numeral",
            })
        })
    }
    fn parse_exponent(&mut self) -> Result<Option<(bool, Cow<'a, str>)>, SnbtError> {
        if !self.eat_alternative("e|E", &["e", "E"]) {
            return Ok(None);
        }
        let exp_minus = self.sign();
        let exp_digits = self.required_digits(10)?;
        Ok(Some((exp_minus, exp_digits)))
    }
    fn float(&mut self) -> Result<Option<Tag>, SnbtError> {
        let start = self.cursor;
        let minus = self.sign();
        let whole = self.digits(10)?;
        let dot = if whole.is_some() {
            self.eat_alternative(".", &["."])
        } else {
            self.eat(b'.')
        };
        let fraction = if dot {
            match self.digits(10)? {
                Some(fraction) => Some(fraction),
                None if whole.is_none() => {
                    return Err(self.error("snbt.parser.expected_decimal_numeral"));
                }
                None => None,
            }
        } else if whole.is_none() {
            self.cursor = start;
            return Ok(None);
        } else {
            None
        };
        let exponent = self.parse_exponent()?;
        let suffix_start = self.cursor;
        let suffix = self.lower().filter(|suffix| matches!(suffix, b'f' | b'd'));
        if suffix.is_none() {
            self.record(self.cursor, &["f", "F", "d", "D"]);
        }
        if suffix.is_some() {
            self.bump();
        } else {
            self.cursor = suffix_start;
        }
        if !dot && exponent.is_none() && suffix.is_none() {
            self.cursor = start;
            return Ok(None);
        }
        let mut stack = [0u8; 64];
        let mut len = 0usize;
        let mut heap = String::new();
        let mut push_bytes = |slice: &[u8]| {
            for &b in slice {
                if b == b'_' {
                    continue;
                }
                if !heap.is_empty() {
                    heap.push(char::from(b));
                } else if len < stack.len() {
                    stack[len] = b;
                    len += 1;
                } else {
                    heap.reserve(96);
                    heap.push_str(std::str::from_utf8(&stack[..len]).expect("ASCII float"));
                    heap.push(char::from(b));
                }
            }
        };
        if minus {
            push_bytes(b"-");
        }
        if let Some(whole) = &whole {
            push_bytes(whole.as_bytes());
        }
        if dot {
            push_bytes(b".");
            if let Some(fraction) = &fraction {
                push_bytes(fraction.as_bytes());
            }
        }
        if let Some((exp_minus, exp_digits)) = &exponent {
            push_bytes(if *exp_minus { b"e-" } else { b"e" });
            push_bytes(exp_digits.as_bytes());
        }
        let text = if !heap.is_empty() {
            heap.as_str()
        } else {
            std::str::from_utf8(&stack[..len]).expect("ASCII float")
        };
        if suffix == Some(b'f') {
            let value = text
                .parse::<f32>()
                .map_err(|_| self.error("snbt.parser.number_parse_failure"))?;
            if !value.is_finite() {
                return Err(self.error("snbt.parser.infinity_not_allowed"));
            }
            // Negative zero (and underflow to it) folds to +0 through
            // `Tag::float`/`Tag::double`, the single owners of that fold
            // (the network reader folds the same way), so a parsed
            // `-0.0f` equals the same tag loaded from the wire rather
            // than carrying a sign bit no other owner can produce.
            Ok(Some(Tag::float(value)))
        } else {
            let value = text
                .parse::<f64>()
                .map_err(|_| self.error("snbt.parser.number_parse_failure"))?;
            if !value.is_finite() {
                return Err(self.error("snbt.parser.infinity_not_allowed"));
            }
            Ok(Some(Tag::double(value)))
        }
    }
    fn integer_literal(&mut self) -> Result<IntegerLiteral<'a>, SnbtError> {
        let minus = self.sign();
        let (digits, radix) = if self.eat(b'0') {
            if self.eat(b'x') || self.eat(b'X') {
                (self.required_digits(16)?, 16)
            } else {
                let after_zero = self.cursor;
                let binary = if self.eat(b'b') || self.eat(b'B') {
                    self.digits(2)?
                } else {
                    None
                };
                if let Some(binary) = binary {
                    (binary, 2)
                } else {
                    self.cursor = after_zero;
                    if self.digits(10)?.is_some() {
                        return Err(self.error("snbt.parser.leading_zero_not_allowed"));
                    }
                    self.cursor = after_zero;
                    (Cow::Borrowed("0"), 10)
                }
            }
        } else {
            (self.required_digits(10)?, 10)
        };
        let suffix_start = self.cursor;
        let prefix = self.lower().filter(|c| matches!(c, b'u' | b's'));
        if prefix.is_none() {
            self.record_literal(self.cursor, "u|U", &["u", "U", "s", "S"]);
            self.cursor = suffix_start;
        }
        let mut signed = None;
        if let Some(prefix) = prefix {
            self.bump();
            let ty = self.lower();
            if ty.is_some_and(|ty| matches!(ty, b'b' | b's' | b'i' | b'l')) {
                signed = Some(prefix == b's');
            } else {
                self.record_literal(
                    self.cursor,
                    "b|B",
                    &["b", "B", "s", "S", "i", "I", "l", "L"],
                );
                self.cursor = suffix_start;
            }
        }
        let suffix_cursor = self.cursor;
        let kind = match self.lower() {
            Some(b'b') => Some(0),
            Some(b's') => Some(1),
            Some(b'i') => Some(2),
            Some(b'l') => Some(3),
            _ => None,
        };
        if kind.is_none() {
            self.record(self.cursor, &["b", "B", "s", "S", "i", "I", "l", "L"]);
        }
        if kind.is_some() {
            self.bump();
        } else {
            self.cursor = suffix_cursor;
        }
        Ok(IntegerLiteral {
            digits,
            radix,
            minus,
            signed,
            kind,
        })
    }

    fn create_integer(
        &self,
        integer: IntegerLiteral<'_>,
        array: Option<u8>,
    ) -> Result<Tag, SnbtError> {
        let IntegerLiteral {
            digits,
            radix,
            minus,
            signed,
            kind,
        } = integer;
        let kind = kind.unwrap_or(array.unwrap_or(2));
        if array.is_some_and(|array| kind > array) {
            return Err(self.error("snbt.parser.invalid_array_element_type"));
        }
        let signed = signed.unwrap_or(radix == 10);
        if minus && !signed {
            return Err(self.error("snbt.parser.expected_non_negative_number"));
        }
        // The underscore-free spelling is only needed for the error
        // message, so build it on that path alone: the success path
        // used to allocate a cleaned copy of every `1_000`-style
        // literal and then re-validate it in `u64::from_str_radix`,
        // although `digits` already validated every byte for `radix`.
        // `integer_magnitude` folds the bytes directly (skipping
        // underscores) and reports overflow past `u64` as `None`,
        // exactly the split `integer_error` expects.
        let cleaned = || -> Cow<'_, str> {
            if digits.as_bytes().contains(&b'_') {
                Cow::Owned(digits.chars().filter(|&c| c != '_').collect())
            } else {
                Cow::Borrowed(&digits)
            }
        };
        let bits = [8, 16, 32, 64][usize::from(kind)];
        let Some(magnitude) = integer_magnitude(&digits, radix) else {
            return Err(self.integer_error(&cleaned(), minus, kind, signed, radix, None));
        };
        let max = if signed {
            (1u64 << (bits - 1)) - 1 + u64::from(minus)
        } else if bits == 64 {
            u64::MAX
        } else {
            (1u64 << bits) - 1
        };
        if magnitude > max {
            return Err(
                self.integer_error(&cleaned(), minus, kind, signed, radix, Some(magnitude))
            );
        }
        let value = if minus {
            magnitude.wrapping_neg() as i64
        } else {
            magnitude as i64
        };
        Ok(match kind {
            0 => Tag::Byte(value as i8),
            1 => Tag::Short(value as i16),
            2 => Tag::Int(value as i32),
            _ => Tag::Long(value),
        })
    }
    fn word(&mut self) -> Result<Tag, SnbtError> {
        let word = self.unquoted()?;
        if self.eat_alternative("(", &["("]) {
            self.enter()?;
            let result = self.arguments(&word);
            self.depth -= 1;
            return result;
        }
        if word.eq_ignore_ascii_case("true") {
            Ok(Tag::Byte(1))
        } else if word.eq_ignore_ascii_case("false") {
            Ok(Tag::Byte(0))
        } else {
            if matches!(word.as_bytes()[0], b'+' | b'-' | b'.' | b'0'..=b'9') {
                return Err(self.error("snbt.parser.invalid_unquoted_start"));
            }
            Ok(Tag::String(word.as_ref().into()))
        }
    }
    fn arguments(&mut self, word: &str) -> Result<Tag, SnbtError> {
        // The only operations are the one-argument `bool`/`uuid`, so
        // keep just the first argument and the count: a `Vec<Tag>`
        // allocated on every builtin call and retained every extra
        // argument's tree until the arity check, although extras are
        // only parsed (a malformed one still errors first, as before)
        // and then dropped. Dropping each extra as soon as it parses
        // also caps what an over-long argument list can retain.
        let mut first = None;
        let mut count = 0usize;
        if !self.eat(b')') {
            loop {
                let value = self.value()?;
                if count == 0 {
                    first = Some(value);
                }
                count += 1;
                if self.eat(b')') {
                    break;
                }
                self.expect(b',')?;
                if self.eat(b')') {
                    break;
                }
            }
        }
        match (word, count, first) {
            ("bool", 1, Some(value)) => {
                let value = match &value {
                    Tag::Byte(v) => f64::from(*v),
                    Tag::Short(v) => f64::from(*v),
                    Tag::Int(v) => f64::from(*v),
                    Tag::Long(v) => *v as f64,
                    Tag::Float(v) => f64::from(f32::from_bits(*v)),
                    Tag::Double(v) => f64::from_bits(*v),
                    _ => return Err(self.error("snbt.parser.expected_number_or_boolean")),
                };
                Ok(Tag::Byte(i8::from(value != 0.0)))
            }
            ("uuid", 1, Some(Tag::String(value))) => {
                let value = value
                    .to_string()
                    .ok()
                    .and_then(|value| crate::text::parse_java_uuid(&value))
                    .ok_or_else(|| self.error("snbt.parser.expected_string_uuid"))?;
                Ok(Tag::IntArray(vec![
                    (value >> 96) as u32 as i32,
                    (value >> 64) as u32 as i32,
                    (value >> 32) as u32 as i32,
                    value as u32 as i32,
                ]))
            }
            ("uuid", 1, Some(_)) => Err(self.error("snbt.parser.expected_string_uuid")),
            _ => {
                let mut error = self.error("snbt.parser.no_such_operation");
                error.args.push(format!("{word}/{count}"));
                Err(error)
            }
        }
    }
}
/// Magnitude of a `digits`-validated literal, underscores skipped;
/// `None` on overflow past `u64` (or, defensively, on a byte that is
/// not a digit of `radix` or a literal with no digit at all, matching
/// the `u64::from_str_radix` failure this replaces). Overflow returns
/// at the first byte that crosses `u64::MAX` instead of scanning the
/// rest of an arbitrarily long numeral: the remaining bytes were
/// already validated by `digits`, and no later digit can bring the
/// magnitude back into range.
fn integer_magnitude(digits: &str, radix: u32) -> Option<u64> {
    let mut magnitude = 0u64;
    let mut seen_digit = false;
    for &byte in digits.as_bytes() {
        if byte == b'_' {
            continue;
        }
        let digit = match byte {
            b'0'..=b'9' => u32::from(byte - b'0'),
            b'a'..=b'f' => u32::from(byte - b'a') + 10,
            b'A'..=b'F' => u32::from(byte - b'A') + 10,
            _ => return None,
        };
        if digit >= radix {
            return None;
        }
        seen_digit = true;
        magnitude = magnitude
            .checked_mul(u64::from(radix))?
            .checked_add(u64::from(digit))?;
    }
    seen_digit.then_some(magnitude)
}
fn integer_value(value: Tag) -> i64 {
    match value {
        Tag::Byte(value) => i64::from(value),
        Tag::Short(value) => i64::from(value),
        Tag::Int(value) => i64::from(value),
        Tag::Long(value) => value,
        _ => unreachable!("integer array elements are validated before construction"),
    }
}
fn push_code_point(units: &mut Vec<u16>, value: u32) {
    if value <= 0xffff {
        units.push(value as u16);
    } else {
        let value = value - 0x10000;
        units.push(0xd800 | (value >> 10) as u16);
        units.push(0xdc00 | (value & 0x3ff) as u16);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn full_persistent_grammar_preserves_utf16_and_numeric_types() {
        let text = r#"{byte:0xffub,short:65535us,int:0xffffffff,long:0xffffffffffffffffL,signed:-0x80sb,binary:0b1111,float:1 . 25 f,array:[I;1b,2s,3],flags:[TRUE,FALSE,bool(256)],uuid:uuid('1-1-1-1-1'),text:'\x41\uD800\U0001F600\N{snowman}'}"#;
        let (tag, used) = parse_snbt_argument(text).unwrap();
        assert_eq!(used, text.len());
        assert_eq!(tag.get("byte"), Some(&Tag::Byte(-1)));
        assert_eq!(tag.get("short"), Some(&Tag::Short(-1)));
        assert_eq!(tag.get("int"), Some(&Tag::Int(-1)));
        assert_eq!(tag.get("long"), Some(&Tag::Long(-1)));
        assert_eq!(tag.get("signed"), Some(&Tag::Byte(-128)));
        assert_eq!(tag.get("binary"), Some(&Tag::Int(15)));
        assert_eq!(tag.get("float"), Some(&Tag::Float(1.25f32.to_bits())));
        assert_eq!(tag.get("array"), Some(&Tag::IntArray(vec![1, 2, 3])));
        // Each typed-array marker builds only its own tag kind: empty and
        // trailing-comma forms, narrower element suffixes widened into the
        // declared kind, and negative bytes stored as their raw bits.
        for (source, expected) in [
            ("[B;]", Tag::ByteArray(vec![])),
            ("[B;-1,0xff,2b,]", Tag::ByteArray(vec![255, 255, 2])),
            ("[I;]", Tag::IntArray(vec![])),
            ("[I;1b,2s,3,]", Tag::IntArray(vec![1, 2, 3])),
            ("[L;]", Tag::LongArray(vec![])),
            ("[L;1b,2s,3i,4L,]", Tag::LongArray(vec![1, 2, 3, 4])),
        ] {
            let (tag, used) = parse_snbt_argument(source).unwrap();
            assert_eq!(used, source.len(), "{source}");
            assert_eq!(tag, expected, "{source}");
        }
        // `0b` is ambiguous in the grammar: with binary digits it is a
        // binary numeral (and a trailing kind suffix still applies),
        // without them the `b` is the byte kind suffix on decimal zero.
        // The Bedrock `/data` path relies on both readings (`{n:0b}`
        // stores a byte, `{n:0b101}` an int), so pin them here.
        for (source, expected) in [
            ("0b", Tag::Byte(0)),
            ("{n:0b}", Tag::compound([("n", Tag::Byte(0))])),
            ("0b101", Tag::Int(5)),
            ("0B101L", Tag::Long(5)),
            ("0b101b", Tag::Byte(5)),
        ] {
            let (tag, used) = parse_snbt_argument(source).unwrap();
            assert_eq!(used, source.len(), "{source}");
            assert_eq!(tag, expected, "{source}");
        }
        assert_eq!(
            tag.get("flags"),
            Some(&Tag::List(vec![Tag::Byte(1), Tag::Byte(0), Tag::Byte(1)]))
        );
        assert_eq!(
            tag.get("uuid"),
            Some(&Tag::IntArray(vec![1, 65537, 65536, 1]))
        );
        assert_eq!(
            tag.get("text"),
            Some(&Tag::String(JavaString(vec![
                0x41, 0xd800, 0xd83d, 0xde00, 0x2603
            ]))),
        );
        assert_eq!(
            parse_snbt_argument(r"{v:'\N{LINE FEED (LF)}\N{NEXT LINE (NEL)}'}")
                .unwrap()
                .0
                .get("v"),
            Some(&Tag::String(JavaString(vec![0x0a, 0x85]))),
        );
        // The name scan must not pre-filter what
        // `character_names::code_point_of` resolves: Java trims the
        // name and uppercases it (root locale) before lookup, so
        // tabbed ends and the non-ASCII chars that uppercase to
        // plain ASCII (ı, ſ, ß, the ﬀ–ﬆ ligatures) are live
        // spellings, in UTF-8 and in the UTF-16 JavaString form
        // alike. A spelling the owner rejects reports
        // `invalid_character_name`, not a missing closing brace.
        for (source, expected) in [
            (r"{v:'\N{grınnıng face}'}", vec![0xd83d, 0xde00]),
            (r"{v:'\N{black ſtar}'}", vec![0x2605]),
            (r"{v:'\N{black ﬅar}'}", vec![0x2605]),
            (
                r"{v:'\N{left-pointing magnifying glaß}'}",
                vec![0xd83d, 0xdd0d],
            ),
            (r"{v:'\N{ﬁsh}'}", vec![0xd83d, 0xdc1f]),
            ("{v:'\\N{\tSNOWMAN\t}'}", vec![0x2603]),
        ] {
            assert_eq!(
                parse_snbt_argument(source).unwrap().0.get("v"),
                Some(&Tag::String(JavaString(expected))),
                "{source}"
            );
        }
        let units: Vec<u16> = r"'\N{grınnıng face}'".encode_utf16().collect();
        assert_eq!(
            parse_snbt_utf16(&units).unwrap(),
            (
                Tag::String(JavaString(vec![0xd83d, 0xde00])),
                units.len()
            ),
        );
        for source in [r"{v:'\N{LOW_LINE}'}", r"{v:'\N{SNOWMAN!}'}"] {
            assert_eq!(
                parse_snbt_argument(source).unwrap_err().key,
                "snbt.parser.invalid_character_name",
                "{source}"
            );
        }
        // A quote or backslash inside the braces is name content the
        // owner rejects, not a string/name terminator: the other
        // quote is ordinary content in a quoted string, and the
        // named escape is one grammar unit. Each reports
        // `invalid_character_name` past the closing brace, not a
        // missing `}` at the quote or backslash. An empty or
        // whitespace-only name is the owner's rejection too, at the
        // same past-the-brace cursor, not a local pre-check at `}`.
        for source in [
            r#"{v:'\N{SNOW"MAN}'}"#,
            r"{v:'\N{SNOW'MAN}'}",
            r#"{v:"\N{SNOW'MAN}"}"#,
            r"{v:'\N{SNOW\MAN}'}",
            r"{v:'\N{}'}",
            r"{v:'\N{ }'}",
        ] {
            let error = parse_snbt_argument(source).unwrap_err();
            assert_eq!(error.key, "snbt.parser.invalid_character_name", "{source}");
            assert_eq!(error.cursor, source.find('}').unwrap() + 1, "{source}");
        }
        // A named escape with no closing brace scans the name to the
        // end of input (the UTF-8 name is the borrowed slice up to
        // the first `}` byte, or to EOF when there is none) and then
        // reports the missing `}` there, not an invalid name.
        let source = r"'\N{SNOWMAN";
        let error = parse_snbt_argument(source).unwrap_err();
        assert_eq!(error.key, "argument.literal.incorrect");
        assert_eq!(error.args, ["}"]);
        assert_eq!(error.cursor, source.len());
        let units: Vec<u16> = "{'"
            .encode_utf16()
            .chain([0xd800])
            .chain("':'".encode_utf16())
            .chain([0xdc00])
            .chain("'}".encode_utf16())
            .collect();
        assert_eq!(
            parse_snbt_utf16(&units).unwrap(),
            (
                Tag::compound([(
                    JavaString(vec![0xd800]),
                    Tag::String(JavaString(vec![0xdc00]))
                )]),
                units.len()
            ),
        );
        for source in [
            "{v:128b}",
            "{v:65536us}",
            "{v:0xffsb}",
            "{v:-0xff}",
            "{v:1e400}",
            "{v:01}",
            "{v:[B;1s]}",
            "{v:[I;1L]}",
            "{v:'\\U00110000'}",
            "{v:'\\u123'}",
            "{v:'\\q'}",
            "{v:'\\N{LOW-LINE}'}",
            "{v:bool('true')}",
            "{v:uuid('invalid')}",
            "{v:unknown(1)}",
            "{'':1}",
        ] {
            assert!(parse_snbt_argument(source).is_err(), "{source}");
        }
        // A failed float lookahead still tries the unquoted-or-builtin
        // alternative, which advances past `.true`; numeral errors that
        // reach just as far (incomplete exponent, non-finite value) win.
        let error = parse_snbt_argument(".true").unwrap_err();
        assert_eq!(error.key, "argument.literal.incorrect");
        assert_eq!(error.cursor, ".true".len());
        for (source, key) in [
            ("1e", "snbt.parser.expected_decimal_numeral"),
            (".5e", "snbt.parser.expected_decimal_numeral"),
            ("1e400", "snbt.parser.infinity_not_allowed"),
        ] {
            assert_eq!(parse_snbt_argument(source).unwrap_err().key, key, "{source}");
        }
        // Negative zero folds to +0, as `Tag::float`/`Tag::double` and
        // the network reader fold it: `-0.0f` parsed from command text
        // equals the same tag loaded from the wire. Underflow to zero
        // folds the same way; nonzero values keep their exact bits.
        for (source, expected) in [
            ("-0.0f", Tag::Float(0)),
            ("-0e0f", Tag::Float(0)),
            ("-1e-50f", Tag::Float(0)),
            ("0.0f", Tag::Float(0)),
            ("-0.0", Tag::Double(0)),
            ("-0e0d", Tag::Double(0)),
            ("-1e-400", Tag::Double(0)),
            ("-1.25f", Tag::Float((-1.25f32).to_bits())),
            ("-1.25", Tag::Double((-1.25f64).to_bits())),
        ] {
            assert_eq!(parse_snbt_argument(source).unwrap().0, expected, "{source}");
        }
        assert_eq!(
            crate::text::parse_java_uuid("١-１-1-1-1"),
            Some(0x00000001_00010001_00010000_00000001)
        );
        // The empty-key check is the compound-entry action, after key,
        // colon and value match: `{'':1}` reports the furthest literal
        // failure inside the value (the float `.` alternative at the
        // closing brace), a missing colon or value reports that failure,
        // and only a value with no further literal failure surfaces
        // `empty_key` itself, at the cursor past the value.
        let error = parse_snbt_argument("{'':1}").unwrap_err();
        assert_eq!(error.key, "argument.literal.incorrect");
        assert_eq!(error.args, ["."]);
        assert_eq!(error.cursor, 5);
        let error = parse_snbt_argument("{''}").unwrap_err();
        assert_eq!(error.key, "argument.literal.incorrect");
        assert_eq!(error.args, [":"]);
        assert_eq!(error.cursor, 3);
        assert!(parse_snbt_argument("{'':}").is_err());
        let error = parse_snbt_argument("{'':'x'}").unwrap_err();
        assert_eq!(error.key, "snbt.parser.empty_key");
        assert_eq!(error.cursor, 7);
    }

    #[test]
    fn multibyte_utf8_cursors_count_bytes() {
        // Raw 2- and 4-byte chars in a quoted key/value, a
        // supplementary char inside a named escape (rejected by the
        // name owner past the brace), and Java whitespace that is
        // multibyte: cursors are byte offsets throughout, while a
        // non-breaking space is not SNBT whitespace.
        let source = "{'\u{e9}':'\u{1f600}'}";
        let (tag, used) = parse_snbt_argument(source).unwrap();
        assert_eq!(used, source.len());
        assert_eq!(
            tag.get("\u{e9}"),
            Some(&Tag::String(JavaString(vec![0xd83d, 0xde00])))
        );
        let source = "{v:'\\N{\u{1f600}}'}";
        let error = parse_snbt_argument(source).unwrap_err();
        assert_eq!(error.key, "snbt.parser.invalid_character_name");
        assert_eq!(error.cursor, source.find('}').unwrap() + 1);
        let source = "\u{3000}{a:1}";
        assert_eq!(parse_snbt_argument(source).unwrap().1, source.len());
        assert!(parse_snbt_argument("\u{a0}{}").is_err());
    }

    #[test]
    fn integer_creation_failure_still_tries_the_word_alternative() {
        // Like a non-finite float, a numeral whose creation fails
        // (byte overflow, negative unsigned) does not cut the
        // unquoted-or-builtin alternative: a trailing word character
        // advances past the numeral error, so the furthest failure is
        // the word's missing `(`. On a tie the numeral error itself
        // wins, exactly as for `1e400`.
        for (source, cursor) in [("128bx", 5), ("{v:128bx}", 8), ("-1ubx", 5)] {
            let error = parse_snbt_argument(source).unwrap_err();
            assert_eq!(error.key, "argument.literal.incorrect", "{source}");
            assert_eq!(error.args, ["("], "{source}");
            assert_eq!(error.cursor, cursor, "{source}");
        }
        for (source, key, cursor) in [
            ("128b", "snbt.parser.number_parse_failure", 4),
            ("{v:128b}", "snbt.parser.number_parse_failure", 7),
            ("-1ub", "snbt.parser.expected_non_negative_number", 4),
        ] {
            let error = parse_snbt_argument(source).unwrap_err();
            assert_eq!(error.key, key, "{source}");
            assert_eq!(error.cursor, cursor, "{source}");
        }
    }

    #[test]
    fn underscore_integer_literals_fold_without_changing_errors() {
        // Underscores are skipped while folding the magnitude in
        // every radix and kind, including the exact `u64`/`i64`
        // boundaries; no cleaned copy is built on this path.
        for (source, expected) in [
            ("1_000", Tag::Int(1000)),
            ("-1_28b", Tag::Byte(-128)),
            ("0b1111_1111", Tag::Int(255)),
            ("0xff_ffus", Tag::Short(-1)),
            ("9_223_372_036_854_775_807L", Tag::Long(i64::MAX)),
            ("-9_223_372_036_854_775_808L", Tag::Long(i64::MIN)),
            ("18_446_744_073_709_551_615ul", Tag::Long(-1)),
            ("[I;1_0,2_0]", Tag::IntArray(vec![10, 20])),
        ] {
            let (tag, used) = parse_snbt_argument(source).unwrap();
            assert_eq!(used, source.len(), "{source}");
            assert_eq!(tag, expected, "{source}");
        }
        // Overflow still reports the underscore-free spelling, both
        // past the kind's range (magnitude known) and past `u64`
        // itself (magnitude unknown), exactly as before.
        for (source, message) in [
            ("1_28b", "Value out of range. Value:\"128\" Radix:10"),
            (
                "4_294_967_296ui",
                "String value 4294967296 exceeds range of unsigned int.",
            ),
            (
                "18_446_744_073_709_551_616ul",
                "String value 18446744073709551616 exceeds range of unsigned long.",
            ),
            (
                "0x1_0000_0000_0000_0000L",
                "String value 10000000000000000 exceeds range of unsigned long.",
            ),
        ] {
            let error = parse_snbt_argument(source).unwrap_err();
            assert_eq!(error.key, "snbt.parser.number_parse_failure", "{source}");
            assert_eq!(error.args, [message], "{source}");
            assert_eq!(error.cursor, source.len(), "{source}");
        }
    }

    #[test]
    fn builtin_arguments_keep_first_and_count_only() {
        // `bool`/`uuid` are the only operations and both take one
        // argument, so the parser keeps the first argument plus the
        // count and drops extras as they parse instead of retaining
        // them all in a Vec. Arity errors still name the full count,
        // a malformed extra argument still errors before the arity
        // check, and the one-argument forms are unchanged.
        for (source, expected) in [
            ("bool(0)", Tag::Byte(0)),
            ("bool(2)", Tag::Byte(1)),
            ("bool(bool(0))", Tag::Byte(0)),
            ("bool(1,)", Tag::Byte(1)),
            (
                "uuid('1-1-1-1-1')",
                Tag::IntArray(vec![1, 65537, 65536, 1]),
            ),
        ] {
            let (tag, used) = parse_snbt_argument(source).unwrap();
            assert_eq!(used, source.len(), "{source}");
            assert_eq!(tag, expected, "{source}");
        }
        for (source, operation) in [
            ("bool()", "bool/0"),
            ("bool(1,2)", "bool/2"),
            ("uuid('1-1-1-1-1','x')", "uuid/2"),
            ("unknown(1,2,3)", "unknown/3"),
        ] {
            let error = parse_snbt_argument(source).unwrap_err();
            assert_eq!(error.key, "snbt.parser.no_such_operation", "{source}");
            assert_eq!(error.args, [operation], "{source}");
            assert_eq!(error.cursor, source.len(), "{source}");
        }
        assert_eq!(
            parse_snbt_argument("uuid(1)").unwrap_err().key,
            "snbt.parser.expected_string_uuid"
        );
        // The extra argument is parsed (and can fail) before arity
        // is judged, exactly as when all arguments were collected.
        assert!(parse_snbt_argument("bool(1,{)").is_err());
        assert!(parse_snbt_argument("bool(1,128b)").is_err());
    }

    #[test]
    fn suggestions_keep_only_the_furthest_continuations() {
        assert_eq!(snbt_suggestions("{a"), (2, vec![":".to_owned()]));
        // A value position with no terminal suppliers reports the
        // error cursor with no suggestions, not the key's stale
        // quote alternative recorded behind it.
        assert_eq!(snbt_suggestions("{a:"), (3, Vec::<String>::new()));
        assert_eq!(snbt_suggestions("{a: }"), (4, Vec::<String>::new()));
        assert_eq!(snbt_suggestions("[1,"), (3, vec!["]".to_owned()]));
        // Behind-cursor sign terminals and the duplicate suffix
        // letters from the float/integer alternatives collapse to
        // one each at the furthest cursor.
        assert_eq!(
            snbt_suggestions("1"),
            (
                1,
                [
                    ".", "e", "E", "f", "F", "d", "D", "u", "U", "s", "S", "b", "B", "i", "I",
                    "l", "L"
                ]
                .map(str::to_owned)
                .to_vec()
            )
        );
    }

    #[test]
    fn utf16_string_runs_copy_verbatim_between_escapes() {
        // The UTF-16 quoted-string scan copies each run between
        // quote/backslash in bulk; the result must stay unit-for-unit
        // what the per-unit loop produced: lone surrogates and the
        // other quote are ordinary run content, escapes still decode
        // at run boundaries, and an unterminated string still fails
        // at the end cursor.
        let run: Vec<u16> = (0..5000u32)
            .map(|i| match i % 4 {
                0 => 0x61,
                1 => 0xd800,
                2 => 0x22,
                _ => 0x2603,
            })
            .collect();
        let mut source = vec![0x27];
        source.extend_from_slice(&run);
        source.extend_from_slice(&[0x5c, 0x6e]);
        source.extend_from_slice(&run);
        source.push(0x27);
        let mut expected = run.clone();
        expected.push(0x0a);
        expected.extend_from_slice(&run);
        assert_eq!(
            parse_snbt_utf16(&source).unwrap(),
            (Tag::String(JavaString(expected)), source.len())
        );
        for (source, expected) in [
            (vec![0x27, 0x27], Vec::new()),
            (vec![0x22, 0x5c, 0x74, 0x22], vec![0x09]),
            (vec![0x27, 0x5c, 0x27, 0x27], vec![0x27]),
        ] {
            assert_eq!(
                parse_snbt_utf16(&source).unwrap(),
                (Tag::String(JavaString(expected)), source.len()),
                "{source:?}"
            );
        }
        let source: Vec<u16> = [0x27, 0x61, 0xd800].to_vec();
        let error = parse_snbt_utf16(&source).unwrap_err();
        assert_eq!(error.key, "snbt.parser.invalid_string_contents");
        assert_eq!(error.cursor, source.len());
    }

    #[test]
    fn utf16_numerals_scan_like_utf8() {
        // The UTF-16 numeral scan walks the unit slice directly
        // (only `_` and the radix's ASCII digits belong to a
        // numeral); it must stay unit-for-unit what the per-unit
        // loop produced, in every radix and in float parts, and
        // agree with the UTF-8 scan on the same ASCII source.
        for source in [
            "[I;1_000,0b1111_1111,0xff_ff,-2_147_483_648]",
            "1_0.5_0e1_0f",
            "0xFF_FFul",
            "-0b101_1010sb",
            "[L;9_223_372_036_854_775_807]",
        ] {
            let units: Vec<u16> = source.encode_utf16().collect();
            assert_eq!(
                parse_snbt_utf16(&units).unwrap(),
                parse_snbt_argument(source).unwrap(),
                "{source}"
            );
        }
        let units: Vec<u16> = "[I;1_000,0b1111_1111,0xff_ff,-2_147_483_648]"
            .encode_utf16()
            .collect();
        assert_eq!(
            parse_snbt_utf16(&units).unwrap(),
            (
                Tag::IntArray(vec![1000, 255, 65535, i32::MIN]),
                units.len()
            )
        );
        // Underscore edges and missing digits report the same key
        // at the same cursor as before the slice scan, without the
        // owned copy being built first.
        for (source, key, cursor) in [
            ("[I;_1]", "snbt.parser.underscore_not_allowed", 5),
            ("[I;1_]", "snbt.parser.underscore_not_allowed", 5),
            ("[I;0x_ff]", "snbt.parser.underscore_not_allowed", 8),
            ("[I;0b_101]", "snbt.parser.underscore_not_allowed", 9),
            ("[I;,]", "snbt.parser.expected_decimal_numeral", 3),
            ("[I;0x]", "snbt.parser.expected_hex_numeral", 5),
        ] {
            let units: Vec<u16> = source.encode_utf16().collect();
            let error = parse_snbt_utf16(&units).unwrap_err();
            assert_eq!(error.key, key, "{source}");
            assert_eq!(error.cursor, cursor, "{source}");
        }
        // No binary digits: `b` is the byte suffix on 0 and `2`
        // then fails the element separator.
        let units: Vec<u16> = "[I;0b2]".encode_utf16().collect();
        let error = parse_snbt_utf16(&units).unwrap_err();
        assert_eq!(error.key, "argument.literal.incorrect");
        assert_eq!(error.cursor, 5);
        // A lone surrogate and a non-ASCII digit terminate a
        // numeral exactly as a non-digit ASCII unit does.
        let mut units: Vec<u16> = "[I;12".encode_utf16().collect();
        units.push(0xd800);
        units.extend("]".encode_utf16());
        let error = parse_snbt_utf16(&units).unwrap_err();
        assert_eq!(error.key, "argument.literal.incorrect");
        assert_eq!(error.cursor, 5);
        let units: Vec<u16> = "[I;12\u{661}]".encode_utf16().collect();
        let error = parse_snbt_utf16(&units).unwrap_err();
        assert_eq!(error.key, "argument.literal.incorrect");
        assert_eq!(error.cursor, 5);
    }
}
