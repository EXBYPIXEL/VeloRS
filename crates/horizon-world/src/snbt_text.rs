//! `StringTagVisitor` (compact SNBT, `Tag.toString`) and Java's number
//! formatting, below the text-component layer so that the protocol can hash
//! a tag's string form.
//!
//! Bedrock harmonization: this module is the single compact-SNBT writer.
//! UTF-8 callers (for example the Bedrock `/data` storage path in
//! `src/commands.rs`) use [`to_snbt`], where an unpaired UTF-16 surrogate
//! is written as a `\uXXXX` escape because Rust text cannot hold it.
//! Java-shaped saved data uses [`to_snbt_java_string`] instead, preserving
//! the exact UTF-16 units Java's `Tag.toString` would contain. The styled
//! command form in `horizon-client-core` re-exports this writer rather than
//! carrying a second compact implementation.
use horizon_core::java_number::{double_to_string, float_to_string};
use horizon_core::nbt::{JavaString, Tag};

/// One uppercase hex digit (`HexFormat.of().withUpperCase()`).
fn hex_digit(nibble: u32) -> char {
    char::from(b"0123456789ABCDEF"[(nibble & 0xf) as usize])
}

/// `00`..=`99` as byte pairs, so integer writing divides by 100 and
/// emits two digits per step instead of dividing by 10 per digit.
const DIGIT_PAIRS: [u8; 200] = {
    let mut table = [0u8; 200];
    let mut i = 0;
    while i < 100 {
        table[i * 2] = b'0' + (i / 10) as u8;
        table[i * 2 + 1] = b'0' + (i % 10) as u8;
        i += 1;
    }
    table
};

/// `SnbtGrammar.escapeControlCharacters`: the named escapes, and for any
/// other character below a space, `x` plus two uppercase hex digits.
/// Written straight into the output: a string full of control characters
/// (or a large typed array below) must not allocate once per element on
/// the live `/data` and hashing paths that call this writer.
fn escape_control(out: &mut Output<'_>, c: char) -> bool {
    let named = match c {
        '\u{8}' => "\\b",
        '\u{c}' => "\\f",
        '\n' => "\\n",
        '\r' => "\\r",
        '\t' => "\\t",
        c if c < ' ' => {
            out.push_str("\\x");
            out.push(hex_digit(c as u32 >> 4));
            out.push(hex_digit(c as u32));
            return true;
        }
        _ => return false,
    };
    out.push_str(named);
    true
}
/// Java can append a lone surrogate directly. UTF-8 text must use an SNBT
/// escape instead; hashing that escape would give a different Java string.
enum Output<'a> {
    Text(&'a mut String),
    Units(&'a mut Vec<u16>),
}
impl Output<'_> {
    fn push(&mut self, c: char) {
        match self {
            Self::Text(text) => text.push(c),
            // Nearly every character this writer emits is ASCII syntax,
            // whose UTF-16 unit is the byte itself.
            Self::Units(units) if c.is_ascii() => units.push(c as u16),
            Self::Units(units) => units.extend_from_slice(c.encode_utf16(&mut [0; 2])),
        }
    }

    fn push_str(&mut self, s: &str) {
        match self {
            Self::Text(text) => text.push_str(s),
            Self::Units(units) => {
                // UTF-16 units never outnumber UTF-8 bytes, so this
                // reserve covers the whole append.
                units.reserve(s.len());
                if s.is_ascii() {
                    units.extend(s.bytes().map(u16::from));
                } else {
                    units.extend(s.encode_utf16());
                }
            }
        }
    }

    /// A signed integer and its type suffix, written digit by digit.
    /// `write!` here would run the whole `fmt` machinery once per scalar
    /// and once per typed-array element on the live `/data`/hashing
    /// paths, for output that is at most twenty ASCII characters.
    fn push_i64(&mut self, value: i64, suffix: Option<char>) {
        let mut digits = [0u8; 19];
        let mut pos = digits.len();
        let mut magnitude = value.unsigned_abs();
        while magnitude >= 100 {
            let pair = (magnitude % 100) as usize;
            magnitude /= 100;
            pos -= 2;
            digits[pos] = DIGIT_PAIRS[pair * 2];
            digits[pos + 1] = DIGIT_PAIRS[pair * 2 + 1];
        }
        if magnitude >= 10 {
            pos -= 2;
            digits[pos] = DIGIT_PAIRS[magnitude as usize * 2];
            digits[pos + 1] = DIGIT_PAIRS[magnitude as usize * 2 + 1];
        } else {
            pos -= 1;
            digits[pos] = b'0' + magnitude as u8;
        }
        if value < 0 {
            self.push('-');
        }
        // The buffer holds only ASCII digits by construction.
        self.push_str(std::str::from_utf8(&digits[pos..]).expect("ASCII digits"));
        if let Some(suffix) = suffix {
            self.push(suffix);
        }
    }

    /// Opening delimiter of `StringTag.quoteAndEscape`; the closing one
    /// (and this one, if the first quote in the input is `"`) is only
    /// known once the input has been scanned, so it starts as `"`.
    fn begin_quoted(&mut self) -> usize {
        let start = match self {
            Self::Text(text) => text.len(),
            Self::Units(units) => units.len(),
        };
        self.push('"');
        start
    }

    fn finish_quoted(&mut self, start: usize, quote: Option<char>) {
        if quote == Some('\'') {
            match self {
                Self::Text(text) => text.replace_range(start..start + 1, "'"),
                Self::Units(units) => units[start] = u16::from(b'\''),
            }
        }
        self.push(quote.unwrap_or('"'));
    }

    /// One character that cannot ride in a plain run: a quote (the
    /// delimiter is chosen opposite the first one seen), a backslash, or
    /// a control character.
    fn quoted_special(&mut self, c: char, quote: &mut Option<char>) {
        match c {
            '"' | '\'' => {
                let delimiter = quote.get_or_insert(if c == '"' { '\'' } else { '"' });
                if c == *delimiter {
                    self.push('\\');
                }
                self.push(c);
            }
            '\\' => self.push_str("\\\\"),
            _ => {
                debug_assert!(c < ' ');
                escape_control(self, c);
            }
        }
    }

    /// A run of UTF-16 units with no quote, backslash, control character
    /// or surrogate in it, copied in one append instead of one `push`
    /// (with its capacity check and re-encoding) per character. Long
    /// plain strings and keys are the common case on the live
    /// `/data`/hashing paths.
    fn push_plain_units(&mut self, run: &[u16]) {
        match self {
            Self::Units(units) => units.extend_from_slice(run),
            Self::Text(text) if run.iter().all(|&unit| unit < 0x80) => {
                // SAFETY: every unit was just checked to be ASCII, so
                // the bytes appended are valid UTF-8, as `as_mut_vec`
                // requires the caller to maintain.
                text.extend(run.iter().map(|&unit| unit as u8 as char));
            }
            Self::Text(text) => {
                text.reserve(run.len());
                for &unit in run {
                    // No surrogates in a plain run, so every unit is a
                    // valid BMP scalar value.
                    text.push(char::from_u32(u32::from(unit)).expect("BMP unit"));
                }
            }
        }
    }

    /// `StringTag.quoteAndEscape` over UTF-8 text. Only ASCII bytes can
    /// be special, and they never occur inside a multi-byte UTF-8
    /// sequence, so scanning bytes finds exactly the characters the
    /// per-character form did, and the plain text between them is
    /// appended as one slice.
    fn quoted_str(&mut self, input: &str) {
        let start = self.begin_quoted();
        let mut quote = None;
        let bytes = input.as_bytes();
        let mut run_start = 0;
        for (i, &byte) in bytes.iter().enumerate() {
            if matches!(byte, b'"' | b'\'' | b'\\') || byte < b' ' {
                if run_start < i {
                    self.push_str(&input[run_start..i]);
                }
                self.quoted_special(char::from(byte), &mut quote);
                run_start = i + 1;
            }
        }
        if run_start < bytes.len() {
            self.push_str(&input[run_start..]);
        }
        self.finish_quoted(start, quote);
    }

    /// `StringTag.quoteAndEscape` over Java UTF-16 units, including
    /// isolated surrogates. Plain runs go through
    /// [`Self::push_plain_units`]; only quotes, backslashes, control
    /// characters and surrogates are handled one at a time.
    fn quoted_units(&mut self, input: &[u16]) {
        let start = self.begin_quoted();
        let mut quote = None;
        let mut run_start = 0;
        let mut i = 0;
        while i < input.len() {
            let unit = input[i];
            if matches!(unit, 0x22 | 0x27 | 0x5c) || unit < 0x20 {
                if run_start < i {
                    self.push_plain_units(&input[run_start..i]);
                }
                self.quoted_special(char::from(unit as u8), &mut quote);
                i += 1;
                run_start = i;
            } else if (0xd800..0xdc00).contains(&unit)
                && input
                    .get(i + 1)
                    .is_some_and(|next| (0xdc00..0xe000).contains(next))
            {
                // A valid surrogate pair is one supplementary character,
                // written as itself in both output forms.
                if run_start < i {
                    self.push_plain_units(&input[run_start..i]);
                }
                match self {
                    Self::Units(units) => units.extend_from_slice(&input[i..i + 2]),
                    Self::Text(text) => {
                        let scalar = 0x1_0000
                            + ((u32::from(unit) - 0xd800) << 10)
                            + (u32::from(input[i + 1]) - 0xdc00);
                        text.push(char::from_u32(scalar).expect("surrogate pair"));
                    }
                }
                i += 2;
                run_start = i;
            } else if (0xd800..0xe000).contains(&unit) {
                if run_start < i {
                    self.push_plain_units(&input[run_start..i]);
                }
                if let Self::Units(units) = self {
                    units.push(unit);
                } else {
                    self.push_str("\\u");
                    for shift in [12, 8, 4, 0] {
                        self.push(hex_digit(u32::from(unit) >> shift));
                    }
                }
                i += 1;
                run_start = i;
            } else {
                i += 1;
            }
        }
        if run_start < input.len() {
            self.push_plain_units(&input[run_start..]);
        }
        self.finish_quoted(start, quote);
    }

    /// `StringTagVisitor.handleKeyEscape`: only plain ASCII names can go unquoted.
    fn key(&mut self, key: &JavaString) {
        if unquoted_key(key) {
            // An unquoted key is plain ASCII, copied in one append.
            self.push_plain_units(&key.0);
        } else {
            self.quoted_units(&key.0);
        }
    }
}

/// `StringTag.quoteAndEscape`.
pub fn quote_and_escape(input: &str) -> String {
    let mut out = String::with_capacity(input.len() + 2);
    Output::Text(&mut out).quoted_str(input);
    out
}

/// `StringTag.quoteAndEscape` for an NBT key or value, including isolated UTF-16 units.
pub fn quote_java_string(input: &JavaString) -> String {
    let mut out = String::with_capacity(input.0.len() + 2);
    Output::Text(&mut out).quoted_units(&input.0);
    out
}

/// `[A-Za-z_][A-Za-z0-9._+-]*`, except booleans.
///
/// The first character may not be one the grammar rejects as an unquoted
/// start (`snbt.parser.invalid_unquoted_start`: a digit, `+`, `-` or `.`),
/// so a dot-leading key is quoted like a digit- or sign-leading one; a dot
/// anywhere later in the key stays unquoted.
fn unquoted_key(key: &JavaString) -> bool {
    if key.0.is_empty() {
        return false;
    }
    for (i, &unit) in key.0.iter().enumerate() {
        match u8::try_from(unit) {
            Ok(b'A'..=b'Z' | b'a'..=b'z' | b'_') => {}
            Ok(b'0'..=b'9' | b'.' | b'+' | b'-') if i > 0 => {}
            _ => return false,
        }
    }
    let lower = key.0.iter().map(|&u| (u as u8).to_ascii_lowercase());
    match key.0.len() {
        4 => !lower.eq(b"true".iter().copied()),
        5 => !lower.eq(b"false".iter().copied()),
        _ => true,
    }
}
pub fn string_of(t: &horizon_core::nbt::JavaString) -> String {
    t.to_string_lossy()
}

/// `Tag.toString` (StringTagVisitor).
pub fn to_snbt(tag: &Tag) -> String {
    let mut out = String::new();
    visit(tag, &mut Output::Text(&mut out));
    out
}

/// `StringTagVisitor`'s exact Java string, for codecs hashing UTF-16 rather than UTF-8 text.
pub fn to_snbt_utf16(tag: &Tag) -> Vec<u16> {
    let mut out = Vec::new();
    visit(tag, &mut Output::Units(&mut out));
    out
}

/// `Tag.toString` as the Java string a saved component carries.
///
/// Unlike [`to_snbt`], this does not escape unpaired surrogates for UTF-8:
/// they remain the same UTF-16 units in the resulting string tag value.
pub fn to_snbt_java_string(tag: &Tag) -> JavaString {
    JavaString(to_snbt_utf16(tag))
}

/// `StringTagVisitor.visitCompound`, `visitString` and the other tag visits.
///
/// Iterative with an explicit work stack: the SNBT parser and the binary
/// reader bound nesting at 512, but a programmatically built tag (plugin or
/// command data on the live `/data`/hashing paths) has no such bound, and a
/// recursive walk would overflow the stack on it. Output is byte-identical
/// to the recursive form.
fn visit(root: &Tag, out: &mut Output<'_>) {
    enum Work<'a> {
        Tag(&'a Tag),
        // Resumable container frames. Pushing every child up front would
        // make the work stack O(breadth): a flat list or compound with
        // millions of entries (plugin or command data) would allocate
        // several stack slots per entry before writing anything. A frame
        // holds only the remaining slice/iterator, so the stack stays
        // O(depth) however wide the container is.
        List {
            items: &'a [Tag],
            next: usize,
        },
        Compound {
            entries: std::collections::btree_map::Iter<'a, JavaString, Tag>,
            first: bool,
        },
    }
    let mut stack = vec![Work::Tag(root)];
    while let Some(work) = stack.pop() {
        let tag = match work {
            // Separators, keys and colons are known the moment a frame
            // resumes, so they are written immediately instead of being
            // pushed as their own work items: only the child tag, which
            // may itself be a container, needs the stack. That removes
            // one push/pop per list element and three per compound
            // entry on the live `/data`/hashing paths, with the output
            // order unchanged (separator, key, colon, then the value
            // the resumed frame waits below on the stack).
            Work::List { items, next } => {
                match items.get(next) {
                    None => out.push(']'),
                    Some(item) => {
                        if next > 0 {
                            out.push(',');
                        }
                        stack.push(Work::List {
                            items,
                            next: next + 1,
                        });
                        stack.push(Work::Tag(item));
                    }
                }
                continue;
            }
            Work::Compound { mut entries, first } => {
                match entries.next() {
                    None => out.push('}'),
                    Some((key, value)) => {
                        if !first {
                            out.push(',');
                        }
                        out.key(key);
                        out.push(':');
                        stack.push(Work::Compound {
                            entries,
                            first: false,
                        });
                        stack.push(Work::Tag(value));
                    }
                }
                continue;
            }
            Work::Tag(tag) => tag,
        };
        match tag {
            Tag::End => out.push_str("END"),
            Tag::Byte(v) => out.push_i64(i64::from(*v), Some('b')),
            Tag::Short(v) => out.push_i64(i64::from(*v), Some('s')),
            Tag::Int(v) => out.push_i64(i64::from(*v), None),
            Tag::Long(v) => out.push_i64(*v, Some('L')),
            Tag::Float(v) => {
                out.push_str(&float_to_string(f32::from_bits(*v)));
                out.push('f');
            }
            Tag::Double(v) => {
                out.push_str(&double_to_string(f64::from_bits(*v)));
                out.push('d');
            }
            Tag::String(s) => out.quoted_units(&s.0),
            Tag::ByteArray(a) => {
                out.push_str("[B;");
                for (i, v) in a.iter().enumerate() {
                    if i > 0 {
                        out.push(',');
                    }
                    out.push_i64(i64::from(*v as i8), Some('B'));
                }
                out.push(']');
            }
            Tag::IntArray(a) => {
                out.push_str("[I;");
                for (i, v) in a.iter().enumerate() {
                    if i > 0 {
                        out.push(',');
                    }
                    out.push_i64(i64::from(*v), None);
                }
                out.push(']');
            }
            Tag::LongArray(a) => {
                out.push_str("[L;");
                for (i, v) in a.iter().enumerate() {
                    if i > 0 {
                        out.push(',');
                    }
                    out.push_i64(*v, Some('L'));
                }
                out.push(']');
            }
            Tag::List(l) => {
                out.push('[');
                stack.push(Work::List { items: l, next: 0 });
            }
            Tag::Compound(c) => {
                out.push('{');
                // JavaString keys already follow StringTagVisitor's UTF-16 order.
                // Sorting converted Rust strings would put supplementary keys last.
                stack.push(Work::Compound {
                    entries: c.iter(),
                    first: true,
                });
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn control_characters_escape_named_or_as_hex() {
        // `SnbtGrammar.escapeControlCharacters`: b/t/n/f/r by name, any
        // other character below a space as `\x` plus two uppercase hex
        // digits (`HexFormat.of().withUpperCase()`).
        assert_eq!(
            quote_and_escape("\u{8}\t\n\u{c}\r\u{1}\u{b}\u{1f}"),
            "\"\\b\\t\\n\\f\\r\\x01\\x0B\\x1F\""
        );
        assert_eq!(to_snbt(&Tag::String("\u{0}end".into())), "\"\\x00end\"");
    }

    #[test]
    fn scientific_text_selects_the_closest_two_digit_decimal() {
        for (bits, expected) in [
            (1, "1.4E-45"),
            (2, "2.8E-45"),
            (7, "9.8E-45"),
            (71, "9.9E-44"),
            (100, "1.4E-43"),
        ] {
            for (sign, prefix) in [(0, ""), (1 << 31, "-")] {
                let bits = bits | sign;
                assert_eq!(
                    float_to_string(f32::from_bits(bits)),
                    format!("{prefix}{expected}")
                );
                assert_eq!(to_snbt(&Tag::Float(bits)), format!("{prefix}{expected}f"));
            }
        }
        for (bits, expected) in [
            (1, "4.9E-324"),
            (2, "9.9E-324"),
            (12, "5.9E-323"),
            (100, "4.94E-322"),
        ] {
            for (sign, prefix) in [(0, ""), (1 << 63, "-")] {
                let bits = bits | sign;
                assert_eq!(
                    double_to_string(f64::from_bits(bits)),
                    format!("{prefix}{expected}")
                );
                assert_eq!(to_snbt(&Tag::Double(bits)), format!("{prefix}{expected}d"));
            }
        }
    }

    #[test]
    fn compound_keys_arrays_and_quote_choice_follow_string_tag_visitor() {
        let tag = Tag::compound([
            ("true", Tag::Byte(1)),
            ("1x", Tag::String("it's \"x\"".into())),
            (
                "plain-1",
                Tag::List(vec![
                    Tag::ByteArray(vec![0, 255]),
                    Tag::IntArray(vec![-2, 3]),
                    Tag::LongArray(vec![4, -5]),
                    Tag::Short(-6),
                    Tag::Long(7),
                ]),
            ),
        ]);
        assert_eq!(
            to_snbt(&tag),
            "{\"1x\":\"it's \\\"x\\\"\",plain-1:[[B;0B,-1B],[I;-2,3],[L;4L,-5L],-6s,7L],\"true\":1b}"
        );
        assert_eq!(quote_and_escape("say \"hi\""), "'say \"hi\"'");
        assert_eq!(quote_and_escape("it's"), "\"it's\"");

        // Every invalid unquoted start is quoted, dot included, while a
        // dot later in the key (or a leading underscore) stays unquoted.
        let tag = Tag::compound([
            (".5", Tag::Int(1)),
            (".foo", Tag::Int(2)),
            ("_foo", Tag::Int(3)),
            ("a.", Tag::Int(4)),
            ("a.b", Tag::Int(5)),
        ]);
        assert_eq!(
            to_snbt(&tag),
            "{\".5\":1,\".foo\":2,_foo:3,a.:4,a.b:5}"
        );
        let tag = Tag::compound([("+a", Tag::Int(1)), ("-a", Tag::Int(2))]);
        assert_eq!(to_snbt(&tag), "{\"+a\":1,\"-a\":2}");
    }

    #[test]
    fn large_typed_arrays_stream_without_changing_output() {
        let bytes: Vec<u8> = (0..=255).collect();
        let text = to_snbt(&Tag::ByteArray(bytes));
        assert!(text.starts_with("[B;0B,1B,2B,"));
        assert!(text.contains(",126B,127B,-128B,-127B,"));
        assert!(text.ends_with(",-2B,-1B]"));
        assert_eq!(text.matches(',').count(), 255);
        assert_eq!(
            to_snbt(&Tag::LongArray(vec![i64::MIN, 0, i64::MAX])),
            "[L;-9223372036854775808L,0L,9223372036854775807L]"
        );
        assert_eq!(to_snbt(&Tag::IntArray(vec![])), "[I;]");
    }

    #[test]
    fn large_flat_containers_write_in_order_from_resumable_frames() {
        // Breadth must not be pre-queued on the work stack: these write
        // from one resumable frame each, in exact order, with the
        // separators between (not around) the entries.
        let n = 100_000;
        let text = to_snbt(&Tag::List((0..n).map(Tag::Int).collect()));
        assert!(text.starts_with("[0,1,2,"));
        assert!(text.ends_with(",99998,99999]"));
        assert_eq!(text.matches(',').count(), (n - 1) as usize);
        let digits: usize = (0..n).map(|i| i.to_string().len()).sum();
        assert_eq!(text.len(), digits + (n - 1) as usize + 2);

        // Zero-padded keys sort in numeric order in the compound map.
        let tag = Tag::compound((0..n).map(|i| (format!("k{i:06}"), Tag::Int(i))));
        let text = to_snbt(&tag);
        assert!(text.starts_with("{k000000:0,k000001:1,"));
        assert!(text.ends_with(",k099999:99999}"));
        assert_eq!(text.matches(',').count(), (n - 1) as usize);

        // Frames resume correctly after nested and empty containers.
        assert_eq!(
            to_snbt(&Tag::List(vec![
                Tag::List(vec![Tag::Int(1), Tag::Int(2)]),
                Tag::List(vec![]),
                Tag::List(vec![Tag::Int(3)]),
            ])),
            "[[1,2],[],[3]]"
        );
        assert_eq!(
            to_snbt(&Tag::compound([
                ("a", Tag::compound([] as [(&str, Tag); 0])),
                ("b", Tag::compound([("c", Tag::Int(1))])),
            ])),
            "{a:{},b:{c:1}}"
        );
    }

    #[test]
    fn utf8_escapes_unpaired_surrogates_but_java_string_preserves_them() {
        let tag = Tag::compound([(
            "custom",
            Tag::String(JavaString(vec![0x61, 0xd800, 0x62])),
        )]);
        assert_eq!(to_snbt(&tag), "{custom:\"a\\uD800b\"}");
        assert_eq!(
            to_snbt_java_string(&tag).0,
            "{custom:\"a".encode_utf16().chain([0xd800]).chain("b\"}".encode_utf16()).collect::<Vec<_>>()
        );
    }

    #[test]
    fn plain_runs_stay_exact_around_every_special() {
        // Plain runs are copied as one slice; the boundaries around a
        // quote, backslash, control character, BMP character, valid
        // surrogate pair and unpaired surrogate must not drop, duplicate
        // or reorder anything, in either output form.
        let long = "plain-".repeat(64);
        let input = format!("{long}é\u{1f600}say \"hi\"\\it's\n{long}");
        let expected = format!("'{long}é\u{1f600}say \"hi\"\\\\it\\'s\\n{long}'");
        assert_eq!(quote_and_escape(&input), expected);
        assert_eq!(quote_java_string(&JavaString(input.encode_utf16().collect())), expected);
        assert_eq!(to_snbt(&Tag::String(input.clone().into())), expected);
        assert_eq!(
            to_snbt_utf16(&Tag::String(input.into())),
            expected.encode_utf16().collect::<Vec<_>>()
        );

        // First quote is `'`, so the delimiter stays `"` and a later `"`
        // is escaped; specials at both ends leave no empty-run residue.
        assert_eq!(quote_and_escape("'a\"b'"), "\"'a\\\"b'\"");
        assert_eq!(quote_and_escape("\\\u{1}"), "\"\\\\\\x01\"");
        assert_eq!(quote_and_escape(""), "\"\"");

        // Unpaired low and high surrogates between plain runs: escaped
        // for UTF-8, preserved as units for the Java string, while the
        // valid pair between them stays a single character.
        let tag = Tag::String(JavaString(vec![
            0x61, 0x62, 0xdc00, 0x63, 0xd83d, 0xde00, 0x64, 0xd800, 0x65, 0x66,
        ]));
        assert_eq!(to_snbt(&tag), "\"ab\\uDC00c\u{1f600}d\\uD800ef\"");
        assert_eq!(
            to_snbt_utf16(&tag),
            [0x22, 0x61, 0x62, 0xdc00, 0x63, 0xd83d, 0xde00, 0x64, 0xd800, 0x65, 0x66, 0x22]
        );

        // A quoted key with a plain run and a supplementary character.
        let tag = Tag::compound([("a b\u{1f600}c", Tag::Int(1))]);
        assert_eq!(to_snbt(&tag), "{\"a b\u{1f600}c\":1}");
    }

    #[test]
    fn deeply_nested_tags_write_without_recursing() {
        // Far past the parser/reader depth bound of 512: a recursive walk
        // would overflow the stack here.
        let depth = 100_000;
        let mut tag = Tag::Int(1);
        for _ in 0..depth {
            tag = Tag::List(vec![tag]);
        }
        let text = to_snbt(&tag);
        assert_eq!(text.len(), depth * 2 + 1);
        assert!(text.starts_with("[[[") && text.ends_with("]]]"));
        assert_eq!(&text[depth..depth + 1], "1");
        // Dropping the tag would recurse through nested Vec<Tag>; the writer
        // is what is under test, not the destructor.
        std::mem::forget(tag);

        let mut tag = Tag::Int(2);
        for _ in 0..depth {
            tag = Tag::compound([("a", tag)]);
        }
        let text = to_snbt(&tag);
        assert_eq!(text.len(), depth * 4 + 1);
        assert!(text.starts_with("{a:{a:{a:"));
        std::mem::forget(tag);
    }

    #[test]
    fn integer_boundaries_write_exactly_in_text_and_utf16() {
        // The digit-by-digit integer writer must spell every boundary
        // (including `i64::MIN`, whose magnitude needs all 19 digits)
        // exactly as `fmt` did, in both output forms, and the ASCII
        // fast paths must not alter a long unquoted key or string.
        let long_key = "k".repeat(64);
        let tag = Tag::compound([
            (long_key.as_str(), Tag::String("x".repeat(256).into())),
            ("a_byte", Tag::Byte(i8::MIN)),
            ("b_short", Tag::Short(i16::MIN)),
            ("c_int", Tag::Int(i32::MIN)),
            ("d_long", Tag::Long(i64::MIN)),
            ("e_zero", Tag::Long(0)),
            ("f_max", Tag::Long(i64::MAX)),
            ("g_bytes", Tag::ByteArray(vec![0, 127, 128, 255])),
            ("h_ints", Tag::IntArray(vec![i32::MIN, -1, 0, i32::MAX])),
            ("i_longs", Tag::LongArray(vec![i64::MIN, i64::MAX])),
        ]);
        let expected = format!(
            "{{a_byte:-128b,b_short:-32768s,c_int:-2147483648,\
             d_long:-9223372036854775808L,e_zero:0L,\
             f_max:9223372036854775807L,g_bytes:[B;0B,127B,-128B,-1B],\
             h_ints:[I;-2147483648,-1,0,2147483647],\
             i_longs:[L;-9223372036854775808L,9223372036854775807L],\
             {long_key}:\"{}\"}}",
            "x".repeat(256)
        );
        assert_eq!(to_snbt(&tag), expected);
        assert_eq!(
            to_snbt_utf16(&tag),
            expected.encode_utf16().collect::<Vec<_>>()
        );
    }

    #[test]
    fn separators_keys_and_colons_stay_ordered_around_nested_values() {
        // Separators, keys and colons are written when a container
        // frame resumes rather than queued as work items; they must
        // still land exactly between entries, before each key, and
        // after it, even when the value is itself a container whose
        // frame resumes in between, and in both output forms.
        let tag = Tag::compound([
            (
                "a",
                Tag::List(vec![
                    Tag::Int(1),
                    Tag::compound([("x", Tag::Int(2)), ("y", Tag::List(vec![]))]),
                    Tag::Int(3),
                ]),
            ),
            ("b", Tag::compound([] as [(&str, Tag); 0])),
            ("c d", Tag::List(vec![Tag::compound([("e", Tag::Int(4))])])),
        ]);
        let expected = "{a:[1,{x:2,y:[]},3],b:{},\"c d\":[{e:4}]}";
        assert_eq!(to_snbt(&tag), expected);
        assert_eq!(
            to_snbt_utf16(&tag),
            expected.encode_utf16().collect::<Vec<_>>()
        );
        assert_eq!(to_snbt(&Tag::List(vec![])), "[]");
        assert_eq!(to_snbt(&Tag::compound([] as [(&str, Tag); 0])), "{}");
    }
}
