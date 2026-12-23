//! JSON data kept as its text and read into a [`Value`] the first time it is
//! used. A `Value` holds a B-tree node (~0.5 KB) per object: data packs'
//! small, many files (loot tables, advancement criteria) took ~10× their
//! JSON's size, most of it never read.
//!
//! Wired caller: loot tables (`loot::LootTables` builds one per table with
//! [`LazyJson::new`], rolls through [`LazyJson::get`], and the holder-set
//! snapshot pass reads every table through [`LazyJson::read`] and clones
//! the table map). The remaining surface (`from_json_text`, `json`,
//! `into_value`, `is_materialized`) has no production caller yet and is
//! `pub(crate)` until one lands; there is no `Deref`/`From<Value>` shortcut,
//! so materializing is always the explicit `get`/`read` above.
//!
//! Bedrock harmonization: behaviour-pack files (loot tables and friends)
//! arrive as JSON text, so `LazyJson::from_json_text` keeps that text
//! verbatim — key order and number spelling included — instead of forcing
//! a parse-and-reserialize round trip through a `Value` at load. The text
//! is still validated once, fail-closed, so first use cannot panic on a
//! malformed pack file.
use serde_json::Value;
use std::sync::{Arc, OnceLock};

/// Nesting past which the kept `Value` is retained alongside its text.
/// `serde_json`'s parser refuses nesting deeper than its recursion limit
/// (128), but a `Value` built in code can nest deeper than that and still
/// serialize: keeping only its text would make first use panic on a value
/// construction accepted. 100 stays safely under the parser's limit, and
/// real loot tables nest a handful of levels, so they stay lazy.
const KEEP_VALUE_DEPTH: usize = 100;

/// Deepest `{`/`[` nesting in `json`, ignoring brackets inside strings,
/// capped just past [`KEEP_VALUE_DEPTH`]: both callers only compare
/// against that threshold, so once it is passed the rest of a long text
/// (a deep value's whole tail) is not scanned for an exact depth nobody
/// reads.
fn json_nesting_depth(json: &str) -> usize {
    let (mut depth, mut deepest, mut in_string, mut escaped) = (0usize, 0usize, false, false);
    for byte in json.bytes() {
        if in_string {
            match byte {
                _ if escaped => escaped = false,
                b'\\' => escaped = true,
                b'"' => in_string = false,
                _ => {}
            }
        } else {
            match byte {
                b'"' => in_string = true,
                b'{' | b'[' => {
                    depth += 1;
                    if depth > KEEP_VALUE_DEPTH {
                        return depth;
                    }
                    deepest = deepest.max(depth);
                }
                b'}' | b']' => depth = depth.saturating_sub(1usize),
                _ => {}
            }
        }
    }
    deepest
}

/// The four hex digits at `start` as a code unit, if they are all hex.
fn hex_escape_value(bytes: &[u8], start: usize) -> Option<u16> {
    let digits = bytes.get(start..start + 4)?;
    digits.iter().try_fold(0u16, |value, digit| {
        let digit = match digit {
            b'0'..=b'9' => digit - b'0',
            b'a'..=b'f' => digit - b'a' + 10,
            b'A'..=b'F' => digit - b'A' + 10,
            _ => return None,
        };
        Some((value << 4) | u16::from(digit))
    })
}

/// `serde_json`'s own refusal of the lone-surrogate escape at
/// `json[start..end]`, by parsing just that escape as a string.
fn lone_surrogate_error(json: &str, start: usize, end: usize) -> serde_json::Error {
    serde_json::from_str::<Value>(&format!("\"{}\"", &json[start..end]))
        .expect_err("a lone surrogate escape is refused by the Value parse")
}

/// Range-check every number token and surrogate-pair every `\u` escape in
/// already syntax-validated `json`, ignoring digits inside strings. The
/// `RawValue` scan in [`LazyJson::from_json_text`] only checks number
/// *syntax* (`ignore_integer`) and that a `\u` escape is four hex digits
/// (`ignore_escape`), so a syntactically valid but out-of-range number
/// (`1e999`, a 400-digit integer) or a lone surrogate escape (`\ud800`
/// with no low half after it, a bare `\udc00`) passed load validation and
/// then panicked on first use, when the `Value` parse refused it.
/// Parsing each number token as a bare [`serde_json::Number`] runs the
/// same range check the `Value` parse would, without building the
/// `Value`; a high surrogate must be followed immediately by a
/// `\uDC00`–`\uDFFF` escape, exactly as that parse requires.
fn validate_number_ranges_and_surrogates(json: &str) -> Result<(), serde_json::Error> {
    let bytes = json.as_bytes();
    let (mut i, mut in_string) = (0usize, false);
    while i < bytes.len() {
        let byte = bytes[i];
        if in_string {
            match byte {
                b'"' => {
                    in_string = false;
                    i += 1;
                }
                b'\\' if bytes.get(i + 1) == Some(&b'u') => {
                    // The `RawValue` scan already refused a `\u` not
                    // followed by four hex digits.
                    let unit = hex_escape_value(bytes, i + 2).unwrap_or(0);
                    if (0xD800..=0xDBFF).contains(&unit) {
                        let paired = bytes.get(i + 6) == Some(&b'\\')
                            && bytes.get(i + 7) == Some(&b'u')
                            && hex_escape_value(bytes, i + 8)
                                .is_some_and(|low| (0xDC00..=0xDFFF).contains(&low));
                        if !paired {
                            return Err(lone_surrogate_error(json, i, i + 6));
                        }
                        i += 12;
                    } else if (0xDC00..=0xDFFF).contains(&unit) {
                        return Err(lone_surrogate_error(json, i, i + 6));
                    } else {
                        i += 6;
                    }
                }
                // Any other escape is two bytes; the scan already
                // refused an invalid one.
                b'\\' => i += 2,
                _ => i += 1,
            }
            continue;
        }
        match byte {
            b'"' => {
                in_string = true;
                i += 1;
            }
            b'-' | b'0'..=b'9' => {
                let start = i;
                let (mut digits, mut exponent) = (0usize, false);
                // Validated syntax: a number token is exactly this byte
                // set, ended by a delimiter, whitespace, or end of input.
                while i < bytes.len()
                    && matches!(bytes[i], b'0'..=b'9' | b'.' | b'e' | b'E' | b'+' | b'-')
                {
                    match bytes[i] {
                        b'0'..=b'9' => digits += 1,
                        b'e' | b'E' => exponent = true,
                        _ => {}
                    }
                    i += 1;
                }
                // A token with no exponent and at most 18 digits is
                // always in range: an integer that size fits an `i64`
                // (999,999,999,999,999,999 < `i64::MAX`) and a plain
                // fraction that size is under 1e18, a finite `f64`.
                // Its syntax is already validated, so the range-check
                // parse below could only succeed: skip it for the small
                // weights, rolls, and chances that fill pack files.
                // Longer tokens and every exponent token keep the exact
                // `Number` parse, so out-of-range refusals (`1e999`, a
                // 400-digit integer or fraction) are unchanged.
                if exponent || digits > 18 {
                    let _: serde_json::Number = serde_json::from_str(&json[start..i])?;
                }
            }
            _ => i += 1,
        }
    }
    Ok(())
}

pub struct LazyJson {
    json: Arc<str>,
    value: OnceLock<Value>,
    /// Whether a clone must carry the kept value because the text alone
    /// cannot be read back (only a `Value` built past
    /// [`KEEP_VALUE_DEPTH`] in [`LazyJson::new`]). Decided once at
    /// construction so `clone` neither rescans the whole text to
    /// re-derive it nor deep-copies a kept value whose text was
    /// validated parseable.
    keep_value: bool,
}
impl LazyJson {
    /// `value`'s JSON, read back on first use. A value nested past
    /// [`KEEP_VALUE_DEPTH`] is kept as well as written, since its text
    /// alone could not be read back (see the constant).
    pub fn new(value: &Value) -> Self {
        let json: Arc<str> = Arc::from(value.to_string().into_boxed_str());
        let kept = OnceLock::new();
        let keep_value = json_nesting_depth(&json) > KEEP_VALUE_DEPTH;
        if keep_value {
            let _ = kept.set(value.clone());
        }
        Self {
            json,
            value: kept,
            keep_value,
        }
    }
    /// JSON text as read from a pack file, kept verbatim and read back on
    /// first use. Validated now so a malformed file is a load error, never
    /// a panic on first roll; trailing content after the value is likewise
    /// refused. Validation is a borrowed `RawValue` scan, not a parsed
    /// `Value`: building the B-tree this type exists to avoid, only to drop
    /// it, would spike load-time memory for every pack file. `RawValue`
    /// skips the parser's depth, number-range, and surrogate-pairing
    /// checks, so text nested past [`KEEP_VALUE_DEPTH`] falls back to a
    /// `Value` parse (dropped, not kept) and over-deep text stays a load
    /// error, while shallower text has each number token range-checked
    /// and each `\u` escape surrogate-paired separately
    /// ([`validate_number_ranges_and_surrogates`]) so `1e999` and a lone
    /// `\ud800` are likewise load errors, never a first-use panic. No
    /// production caller yet: pack loading still hands over parsed
    /// `Value`s.
    #[allow(dead_code)]
    pub(crate) fn from_json_text(json: impl Into<Box<str>>) -> Result<Self, serde_json::Error> {
        let json = json.into();
        if json_nesting_depth(&json) > KEEP_VALUE_DEPTH {
            let _: Value = serde_json::from_str(&json)?;
        } else {
            let _: &serde_json::value::RawValue = serde_json::from_str(&json)?;
            validate_number_ranges_and_surrogates(&json)?;
        }
        // The text was just validated parseable (the deep fallback
        // included), so a clone never has to carry a kept value for it,
        // however deep it nests.
        Ok(Self {
            json: Arc::from(json),
            value: OnceLock::new(),
            keep_value: false,
        })
    }
    /// Whether the value has been read and is being kept.
    #[allow(dead_code)]
    pub(crate) fn is_materialized(&self) -> bool {
        self.value.get().is_some()
    }
    /// The value, taking the kept one if it was already read instead of
    /// reading the text again.
    #[allow(dead_code)]
    pub(crate) fn into_value(self) -> Value {
        match self.value.into_inner() {
            Some(value) => value,
            None => serde_json::from_str(&self.json).expect("validated on construction"),
        }
    }
    /// The value, read once and kept.
    pub fn get(&self) -> &Value {
        self.value
            .get_or_init(|| serde_json::from_str(&self.json).expect("validated on construction"))
    }
    /// The JSON text as written, without reading it.
    #[allow(dead_code)]
    pub(crate) fn json(&self) -> &str {
        &self.json
    }
    /// The value without keeping it: for a pass over every entry (an
    /// index) that would otherwise keep them all.
    pub fn read(&self) -> std::borrow::Cow<'_, Value> {
        match self.value.get() {
            Some(value) => std::borrow::Cow::Borrowed(value),
            None => std::borrow::Cow::Owned(
                serde_json::from_str(&self.json).expect("validated on construction"),
            ),
        }
    }
}
impl Clone for LazyJson {
    /// The immutable text is shared, not copied, and the kept value is
    /// dropped: a snapshot clone of a whole table map (holder-set
    /// binding) must neither deep-copy every table that happened to be
    /// rolled already, re-allocate every table's JSON text, nor rescan
    /// that text to decide. The clone reads its value back on first
    /// use, exactly as the original did — except a value built past
    /// [`KEEP_VALUE_DEPTH`], whose text alone cannot be read back and
    /// whose kept value is cloned with it. Pack text validated
    /// parseable at load is never in that case, however deep it nests.
    fn clone(&self) -> Self {
        let value = OnceLock::new();
        if self.keep_value {
            if let Some(kept) = self.value.get() {
                let _ = value.set(kept.clone());
            }
        }
        Self {
            json: self.json.clone(),
            value,
            keep_value: self.keep_value,
        }
    }
}
impl std::fmt::Debug for LazyJson {
    /// The JSON text, as `LootTables`' derived `Debug` shows each table.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.json)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Read back as written: floats, integers past 2^53, escapes, nesting,
    /// and `read` gives the same value without keeping it. This is the
    /// wired path: `LootTables` builds with `new` and rolls with `get`.
    #[test]
    fn reads_back_as_written() {
        let value: Value = serde_json::from_str(
            r#"{"rolls": 1.5, "min": -2.25e-7, "max": 1e300, "weight": 9007199254740993,
            "name": "é\n\"", "z": null, "a": [true, false, {"b": []}]}"#,
        )
        .unwrap();
        let lazy = LazyJson::new(&value);
        assert!(!lazy.is_materialized());
        assert_eq!(*lazy.read(), value);
        assert!(lazy.value.get().is_none());
        assert_eq!(lazy.get(), &value);
        assert_eq!(lazy.get()["a"][2]["b"], Value::Array(vec![]));
        assert_eq!(lazy.clone().get(), &value);
        assert_eq!(format!("{lazy:?}"), lazy.json());
    }

    /// Pack text is kept verbatim (order, number spelling, spacing) and
    /// stays unread until first use; malformed or trailing text is a
    /// load error, not a first-use panic.
    #[test]
    fn from_json_text_keeps_pack_text_verbatim() {
        let text = r#"{ "pools": [ { "rolls": 1.0, "weight": 9007199254740993 } ] }"#;
        let lazy = LazyJson::from_json_text(text).unwrap();
        assert_eq!(lazy.json(), text);
        assert!(!lazy.is_materialized());
        assert_eq!(lazy.get()["pools"][0]["weight"], 9007199254740993u64);
        assert!(lazy.is_materialized());
        assert!(LazyJson::from_json_text("{").is_err());
        assert!(LazyJson::from_json_text("{} {}").is_err());
        assert!(LazyJson::from_json_text("").is_err());
    }

    /// A clone shares the text (same allocation), even of a materialized
    /// original, without keeping its value; `into_value` reuses the kept
    /// value or reads the text. The holder-set snapshot clones the whole
    /// table map this way.
    #[test]
    fn clone_drops_the_kept_value() {
        let lazy = LazyJson::from_json_text(r#"{"a": [1, 2]}"#).unwrap();
        assert_eq!(lazy.get()["a"][1], 2);
        let clone = lazy.clone();
        assert!(Arc::ptr_eq(&lazy.json, &clone.json));
        assert!(!clone.is_materialized());
        assert_eq!(clone.into_value(), lazy.into_value());
        let unread = LazyJson::from_json_text("[true]").unwrap();
        assert_eq!(unread.into_value(), Value::Array(vec![Value::Bool(true)]));
    }

    /// A `Value` nested past the parser's recursion limit serializes but
    /// its text cannot be parsed back, so `new` keeps it (and a clone
    /// keeps its copy) instead of panicking on first use.
    #[test]
    fn deep_value_is_kept_not_reparsed() {
        let mut value = Value::from(1);
        for _ in 0..200 {
            value = Value::Array(vec![value]);
        }
        let lazy = LazyJson::new(&value);
        assert!(lazy.is_materialized());
        assert!(lazy.get() == &value);
        assert!(matches!(lazy.read(), std::borrow::Cow::Borrowed(_)));
        let clone = lazy.clone();
        assert!(clone.is_materialized());
        assert!(clone.get() == &value);
        assert!(lazy.into_value() == value);
    }

    /// Pack text nested past [`KEEP_VALUE_DEPTH`] was still validated
    /// parseable at load, so a clone of it drops the kept value like
    /// any other table instead of deep-copying it: only a `Value`
    /// built past that depth, whose text cannot be read back, is
    /// carried. The clone re-reads the shared text on first use.
    #[test]
    fn clone_of_deep_pack_text_drops_the_kept_value() {
        let deep = format!("{}1{}", "[".repeat(120), "]".repeat(120));
        let lazy = LazyJson::from_json_text(deep).unwrap();
        assert!(lazy.get() == &serde_json::from_str::<Value>(lazy.json()).unwrap());
        assert!(lazy.is_materialized());
        let clone = lazy.clone();
        assert!(Arc::ptr_eq(&lazy.json, &clone.json));
        assert!(!clone.is_materialized());
        assert!(clone.get() == lazy.get());
    }

    /// Brackets inside strings (escaped quotes included) are not nesting.
    #[test]
    fn nesting_depth_ignores_strings() {
        assert_eq!(json_nesting_depth("[[[]]]"), 3);
        assert_eq!(json_nesting_depth(r#"{"a": "[[[\"}"}"#), 1);
        assert_eq!(json_nesting_depth(r#""[[[""#), 0);
        // Past the threshold the scan stops and reports just past it:
        // callers only compare against `KEEP_VALUE_DEPTH`.
        assert_eq!(json_nesting_depth(&"[".repeat(200)), KEEP_VALUE_DEPTH + 1);
    }

    /// `get` materializes once and shares that one value across threads
    /// (the table map is shared behind an `Arc`); after that, the
    /// snapshot pass's `read` borrows instead of parsing again.
    #[test]
    fn get_materializes_once_across_threads() {
        let lazy = LazyJson::new(&serde_json::json!({"pools": [1]}));
        assert!(matches!(lazy.read(), std::borrow::Cow::Owned(_)));
        assert!(!lazy.is_materialized());
        let first = lazy.get() as *const Value as usize;
        std::thread::scope(|scope| {
            let handles: Vec<_> = (0..4)
                .map(|_| scope.spawn(|| lazy.get() as *const Value as usize))
                .collect();
            for handle in handles {
                assert_eq!(handle.join().unwrap(), first);
            }
        });
        assert!(matches!(lazy.read(), std::borrow::Cow::Borrowed(_)));
    }

    /// Validation without building a `Value` refuses exactly what the old
    /// `Value` parse refused — bad escapes, lone surrogates, control
    /// characters, malformed or out-of-range numbers, trailing content —
    /// and deep text
    /// still goes through the depth-checked fallback: parseable depth is
    /// accepted and reads back, past the parser limit is a load error,
    /// never a first-use panic.
    #[test]
    fn from_json_text_validation_matches_value_parse() {
        for malformed in [
            r#""\x""#,
            // Lone surrogates: the `RawValue` scan only hex-checks a
            // `\u` escape, so these passed load validation and first
            // use panicked when the `Value` parse refused them.
            r#""\ud800""#,
            r#""\udc00""#,
            r#""\ud800\ud800""#,
            r#""\ud800x""#,
            r#""\ud800\n""#,
            r#""\ud800\u0041""#,
            r#"{"\ud800": 1}"#,
            "\"a\u{1}b\"",
            "01",
            "1.",
            "1e",
            "+1",
            ".5",
            "[1,]",
            r#"{"a":}"#,
            // Syntactically valid, but the `Value` parse refuses these as
            // out of range; the `RawValue` scan alone accepted them and
            // first use panicked.
            "1e999",
            "-1e999",
            r#"{"weight": 1e999}"#,
        ] {
            assert!(
                LazyJson::from_json_text(malformed).is_err(),
                "accepted malformed {malformed:?}"
            );
        }
        let huge_integer = format!("1{}", "0".repeat(400));
        assert!(LazyJson::from_json_text(huge_integer).is_err());
        // In-range extremes stay accepted, and digits inside a string are
        // not a number token.
        let lazy =
            LazyJson::from_json_text(r#"{"name": "1e999", "zero": 0e999, "max": 1e308}"#)
                .unwrap();
        assert_eq!(lazy.get()["name"], "1e999");
        assert_eq!(lazy.get()["zero"].as_f64(), Some(0.0));
        assert_eq!(lazy.get()["max"].as_f64(), Some(1e308));
        // Integer boundaries around the skipped range-check parse: the
        // largest 18-digit integer, and 19-digit values that still go
        // through the `Number` parse, all read back exactly.
        let lazy = LazyJson::from_json_text(
            "[999999999999999999, -999999999999999999, 9223372036854775807, \
             -9223372036854775808, 18446744073709551615]",
        )
        .unwrap();
        assert_eq!(lazy.get()[0].as_i64(), Some(999_999_999_999_999_999));
        assert_eq!(lazy.get()[1].as_i64(), Some(-999_999_999_999_999_999));
        assert_eq!(lazy.get()[2].as_i64(), Some(i64::MAX));
        assert_eq!(lazy.get()[3].as_i64(), Some(i64::MIN));
        assert_eq!(lazy.get()[4].as_u64(), Some(u64::MAX));
        // Plain fractions within the skipped range check read back
        // exactly, while exponent and long-fraction overflows still go
        // through the `Number` parse and stay load errors.
        let lazy = LazyJson::from_json_text("[1.0, -0.25, 1234567890123456.5]").unwrap();
        assert_eq!(lazy.get()[0].as_f64(), Some(1.0));
        assert_eq!(lazy.get()[1].as_f64(), Some(-0.25));
        assert_eq!(lazy.get()[2].as_f64(), Some(1234567890123456.5));
        assert!(LazyJson::from_json_text("1.0e999").is_err());
        let huge_fraction = format!("{}.0", "9".repeat(400));
        assert!(LazyJson::from_json_text(huge_fraction).is_err());
        // A paired surrogate reads back as its character, and an escaped
        // backslash before `ud800` is literal text, not an escape.
        let lazy =
            LazyJson::from_json_text(r#"{"pair": "\ud83d\ude00", "literal": "\\ud800"}"#)
                .unwrap();
        assert_eq!(lazy.get()["pair"], "\u{1f600}");
        assert_eq!(lazy.get()["literal"], "\\ud800");
        let deep_ok = format!("{}1{}", "[".repeat(120), "]".repeat(120));
        let lazy = LazyJson::from_json_text(deep_ok).unwrap();
        assert!(!lazy.is_materialized());
        let mut innermost = lazy.get();
        for _ in 0..120 {
            innermost = &innermost[0];
        }
        assert_eq!(innermost, &Value::from(1));
        let too_deep = format!("{}1{}", "[".repeat(200), "]".repeat(200));
        assert!(LazyJson::from_json_text(too_deep).is_err());
    }
}
