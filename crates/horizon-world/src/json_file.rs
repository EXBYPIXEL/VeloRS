//! Reading a prepared JSON file with the file named in the error.
//!
//! `serde_json` reports only where in the document it failed ("expected value at
//! line 1 column 1"), which says nothing about which of the prepared folder's
//! many files a player should prepare again. These helpers put the path in front
//! of that message.

use serde::de::{Deserialize, DeserializeOwned};
use std::{error::Error, fmt, fs, io, path::Path};

/// `path`'s bytes; an I/O error names the file.
///
/// Crate-only: its sole caller is `gameplay_facts::with_states`, which
/// keeps the buffer so validation and borrowed decoding can overlap.
/// Cross-crate callers use [`read`] / [`parse`].
pub(crate) fn read_bytes(path: &Path) -> io::Result<Vec<u8>> {
    fs::read(path).map_err(|e| {
        let kind = e.kind();
        named(path, kind, e)
    })
}

/// `bytes` as JSON; a parse error names `path`.
///
/// Valid UTF-8 — every prepared file — is checked once for the whole buffer
/// and parsed as `str`, so `serde_json` does not re-validate every string
/// token. Anything else takes the `from_slice` path, so invalid UTF-8 keeps
/// `serde_json`'s own error for it.
///
/// Exactly one parse is attempted. The previous shape retried a failed
/// `from_str` with `from_slice` only to reproduce its error text, which ran
/// `T`'s `Deserialize` twice on every malformed file: a second full pass
/// over multi-megabyte bundles, and a second run of any interning or
/// registering side effects in the impl, whose outcome could mask the first
/// attempt's error. For valid UTF-8 both readers report the same message
/// and position, so the single attempt's error is the one to name.
///
/// Bedrock harmonization: a leading UTF-8 BOM is stripped first. Prepared
/// bundles round-trip through Windows/Android editors (the same reason the
/// server strips a BOM from `server.properties` and its save files), and
/// `serde_json` would otherwise reject the whole file at column 1.
pub fn parse<'de, T: Deserialize<'de>>(path: &Path, bytes: &'de [u8]) -> io::Result<T> {
    let bytes = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes);
    let parsed = match std::str::from_utf8(bytes) {
        Ok(text) => serde_json::from_str(text),
        Err(_) => serde_json::from_slice(bytes),
    };
    parsed.map_err(|e| named(path, io::ErrorKind::InvalidData, e))
}

/// `path` as JSON; an I/O or parse error names the file.
pub fn read<T: DeserializeOwned>(path: &Path) -> io::Result<T> {
    parse(path, &read_bytes(path)?)
}

/// An error whose message starts with the path it happened to, with the
/// original error kept as its source.
///
/// Flattening to `format!("{path}: {error}")` alone dropped the source
/// chain (and, for I/O errors, any chance of inspecting the cause beyond
/// its text); callers that log `{error:#}` or walk `source()` saw only
/// the string. `kind` is passed through unchanged, so `NotFound`
/// checks on a missing prepared file keep working.
fn named<E>(path: &Path, kind: io::ErrorKind, source: E) -> io::Error
where
    E: Error + Send + Sync + 'static,
{
    io::Error::new(
        kind,
        Named {
            path: render_path(path),
            source,
        },
    )
}

/// `path` as it should appear in an error message.
///
/// The ordinary case is the path itself, unchanged. `Path::display` is
/// lossy, though: every non-UTF-8 byte becomes the same replacement
/// character, so two different prepared files can produce identical
/// errors — defeating the point of naming the file — and a control
/// character in a name (a newline, say) splits the message and can
/// forge a second log line. Those paths take the `Debug` rendering,
/// which escapes both, at the cost of surrounding quotes.
///
/// The unquoted rendering also has to keep the name's boundary in
/// the `{path}: {source}` message unambiguous: an empty path named
/// nothing at all, a leading or trailing space is lost against the
/// message's edges, and a `: ` inside the name is indistinguishable
/// from the separator before the source, so the error appears to
/// name a shorter file followed by a different failure. Those take
/// the quoted rendering too.
///
/// Which characters need that treatment is not hand-listed for the
/// fast path: [`plain`] asks `char::escape_debug` — the same oracle
/// `Debug` itself uses — so space look-alikes (U+00A0 and the other
/// Unicode spaces, indistinguishable from an ASCII space raw),
/// combining marks (an NFD `cafe\u{301}.json` renders exactly like
/// the precomposed name), and private-use / unassigned /
/// noncharacter code points (blank or tofu in a log) all take the
/// escaped rendering without enumerating their ranges here.
///
/// `Debug` alone is still not quite enough: it leaves a few
/// misleading characters raw — the braille blank (U+2800) and the
/// object/replacement characters (U+FFFC/U+FFFD, the latter looking
/// exactly like a lossy decode) — and [`misleads`] keeps naming the
/// bidi/format controls and default-ignorable characters (a U+202E
/// override visually reorders the name so the error appears to name
/// a different file; an invisible tag character makes two different
/// names render identically) in case a future `Debug` stops escaping
/// them. Those characters are escaped as `\u{...}` on top of the
/// `Debug` rendering.
fn render_path(path: &Path) -> String {
    match path.to_str() {
        Some(text)
            if !text.is_empty()
                && !text.starts_with(' ')
                && !text.ends_with(' ')
                && !text.contains(": ")
                && text.chars().all(plain) =>
        {
            text.to_owned()
        }
        _ => {
            use std::fmt::Write as _;
            let rendered = format!("{path:?}");
            // `Debug` already escapes most misleading characters, so
            // the common escaped name (a newline, a look-alike space)
            // needs no second buffer: only a character it leaves raw
            // pays for the rewrite below. Scanning the rendering is
            // allocation-free, unlike copying it character by character.
            if !rendered.chars().any(misleads) {
                return rendered;
            }
            let mut escaped = String::with_capacity(rendered.len());
            for c in rendered.chars() {
                if misleads(c) {
                    // Most reach here already escaped by `Debug`, so
                    // only the ones it leaves raw are rewritten.
                    let _ = write!(escaped, "\\u{{{:x}}}", c as u32);
                } else {
                    escaped.push(c);
                }
            }
            escaped
        }
    }
}

/// A character that may appear raw in an error message: not
/// [`misleads`], and `escape_debug` leaves it as itself. The two
/// exemptions are characters `escape_debug` escapes for string
/// syntax, not legibility: a backslash is every Windows path
/// separator, and an apostrophe in a name is unambiguous raw —
/// exempting them keeps the ordinary path unquoted and undoubled.
/// A double quote is deliberately not exempt: it is the delimiter
/// of the escaped rendering, so a plain name carrying one could
/// forge that rendering exactly — the literal name
/// `"bad\nname.json"` (quote, backslash, `n`) produced the same
/// error as the name with a real newline in it, naming neither
/// file. With quotes always escaped, a raw rendering never
/// contains one and the two shapes cannot collide.
fn plain(c: char) -> bool {
    if misleads(c) {
        return false;
    }
    if matches!(c, '\\' | '\'') {
        return true;
    }
    let mut escaped = c.escape_debug();
    escaped.next() == Some(c) && escaped.next().is_none()
}

/// A character that must not appear raw in an error message: a control
/// character, a Unicode line/paragraph separator, or a bidi/format
/// control that can reorder or hide parts of the rendered name.
///
/// The format ranges are Unicode's default-ignorable code points (plus
/// the blank-rendering fillers and braille blank): variation selectors,
/// tag characters, the combining grapheme joiner and their kin render
/// as nothing, so a name carrying one (`bad\u{e0041}.json`, say, from a
/// pack file) produced an error identical to the plain name's — the
/// same defeat of naming the file as the lossy rendering above, through
/// characters neither `is_control` nor `Debug` reliably catches.
fn misleads(c: char) -> bool {
    c.is_control()
        || matches!(
            c,
            '\u{00ad}'
                | '\u{034f}'
                | '\u{061c}'
                | '\u{115f}'..='\u{1160}'
                | '\u{17b4}'..='\u{17b5}'
                | '\u{180b}'..='\u{180f}'
                | '\u{200b}'..='\u{200f}'
                | '\u{2028}'..='\u{202e}'
                | '\u{2060}'..='\u{206f}'
                | '\u{2800}'
                | '\u{3164}'
                | '\u{fe00}'..='\u{fe0f}'
                | '\u{feff}'
                | '\u{ffa0}'
                | '\u{fff0}'..='\u{fffd}'
                | '\u{1bca0}'..='\u{1bca3}'
                | '\u{1d173}'..='\u{1d17a}'
                | '\u{e0000}'..='\u{e0fff}'
        )
}

#[derive(Debug)]
struct Named<E> {
    path: String,
    source: E,
}

impl<E: fmt::Display> fmt::Display for Named<E> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.path, self.source)
    }
}

impl<E: Error + 'static> Error for Named<E> {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        Some(&self.source)
    }
}

/// A path for tests: a fresh folder under the system temporary directory.
#[cfg(test)]
fn test_dir(tag: &str) -> std::path::PathBuf {
    // A counter as well as the pid: tests run in parallel threads of one
    // process, so pid+tag alone collides if a tag is ever reused.
    static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!(
        "horizon-json-file-{tag}-{}-{n}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_parse_error_names_the_file() {
        let dir = test_dir("parse");
        let empty = dir.join("gameplay-facts.json");
        fs::write(&empty, b"").unwrap();
        let error = read::<serde_json::Value>(&empty).unwrap_err().to_string();
        assert!(error.contains("gameplay-facts.json"), "{error}");

        let broken = dir.join("block-tags.json");
        fs::write(&broken, br#"{"a": "#).unwrap();
        let error = read::<serde_json::Value>(&broken).unwrap_err().to_string();
        assert!(error.contains("block-tags.json"), "{error}");

        let invalid = dir.join("invalid-utf8.json");
        fs::write(&invalid, b"{\"a\":\"\xff\"}").unwrap();
        let error = read::<serde_json::Value>(&invalid).unwrap_err().to_string();
        assert!(error.contains("invalid-utf8.json"), "{error}");

        let missing = dir.join("attributes.json");
        let error = read::<serde_json::Value>(&missing).unwrap_err().to_string();
        assert!(error.contains("attributes.json"), "{error}");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_failed_parse_deserializes_exactly_once() {
        use serde::de::{Error as _, Visitor};
        use std::sync::atomic::{AtomicUsize, Ordering};

        static ATTEMPTS: AtomicUsize = AtomicUsize::new(0);

        struct Counted;
        impl<'de> Deserialize<'de> for Counted {
            fn deserialize<D: serde::Deserializer<'de>>(
                deserializer: D,
            ) -> Result<Self, D::Error> {
                ATTEMPTS.fetch_add(1, Ordering::SeqCst);
                struct Reject;
                impl Visitor<'_> for Reject {
                    type Value = Counted;
                    fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                        f.write_str("nothing; this type always rejects")
                    }
                    fn visit_i64<E: serde::de::Error>(self, _: i64) -> Result<Counted, E> {
                        Err(E::custom("rejected"))
                    }
                }
                deserializer.deserialize_any(Reject)
            }
        }

        ATTEMPTS.store(0, Ordering::SeqCst);
        let error = parse::<Counted>(Path::new("counted.json"), b"1")
            .err()
            .unwrap()
            .to_string();
        assert!(error.contains("counted.json"), "{error}");
        assert!(error.contains("rejected"), "{error}");
        assert_eq!(ATTEMPTS.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn a_utf8_bom_does_not_reject_the_file() {
        let dir = test_dir("bom");
        let bom = dir.join("block-behaviours.json");
        fs::write(&bom, b"\xef\xbb\xbf{\"a\":1}").unwrap();
        let value: serde_json::Value = read(&bom).unwrap();
        assert_eq!(value["a"], 1);

        // A BOM in front of a broken document still names the file.
        let broken = dir.join("gameplay-facts.json");
        fs::write(&broken, b"\xef\xbb\xbf{\"a\": ").unwrap();
        let error = read::<serde_json::Value>(&broken).unwrap_err().to_string();
        assert!(error.contains("gameplay-facts.json"), "{error}");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn naming_preserves_error_kind_and_source() {
        use std::error::Error as _;

        // Missing file: kind stays NotFound (callers branch on it) and
        // the OS error remains reachable as the source.
        let dir = test_dir("kinds");
        let missing = dir.join("damage-catalog.json");
        let error = read_bytes(&missing).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::NotFound);
        assert!(error.to_string().contains("damage-catalog.json"), "{error}");
        assert!(error.source().is_some(), "{error:?}");
        let error = read::<serde_json::Value>(&missing).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::NotFound);
        assert!(error.source().is_some(), "{error:?}");

        // Parse failure: InvalidData, serde_json's error (with its
        // line/column) as source.
        let error = parse::<serde_json::Value>(Path::new("block-tags.json"), b"{").unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::InvalidData);
        let source = error.source().expect("serde_json error kept").to_string();
        assert!(source.contains("at line"), "{source}");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn read_bytes_returns_the_file_contents() {
        // The gameplay_facts wiring: bytes kept for two parses.
        let dir = test_dir("bytes");
        let file = dir.join("gameplay-facts.json");
        fs::write(&file, b"{\"states\":[]}").unwrap();
        assert_eq!(read_bytes(&file).unwrap(), br#"{"states":[]}"#);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn borrowed_values_parse_after_a_bom() {
        // Borrowed decoding is the wired shape (gameplay facts'
        // `Gameplay<'_>`, damage types' `RawValue` map): stripping the
        // BOM must not disturb the slices borrowed from the buffer.
        let text: &str = parse(Path::new("name.json"), b"\xef\xbb\xbf\"facts\"").unwrap();
        assert_eq!(text, "facts");
        let map: std::collections::BTreeMap<String, &serde_json::value::RawValue> =
            parse(Path::new("damage.json"), b"\xef\xbb\xbf{\"a\":1}").unwrap();
        assert_eq!(map["a"].get(), "1");
    }

    #[test]
    fn trailing_data_and_a_lone_or_doubled_bom_are_named_errors() {
        let cases: [&[u8]; 3] = [b"{} {}", b"\xef\xbb\xbf", b"\xef\xbb\xbf\xef\xbb\xbf{}"];
        for bytes in cases {
            let error = parse::<serde_json::Value>(Path::new("items.json"), bytes).unwrap_err();
            assert_eq!(error.kind(), io::ErrorKind::InvalidData);
            assert!(error.to_string().contains("items.json"), "{error}");
        }
    }

    #[test]
    fn a_path_with_control_characters_is_escaped_in_the_error() {
        // A newline in a file name must not split the message (or forge
        // a second log line); the ordinary path stays unquoted.
        let error = parse::<serde_json::Value>(Path::new("bad\nname.json"), b"{")
            .unwrap_err()
            .to_string();
        assert!(!error.contains('\n'), "{error:?}");
        assert!(error.contains(r"bad\nname.json"), "{error}");

        let error = parse::<serde_json::Value>(Path::new("items.json"), b"{")
            .unwrap_err()
            .to_string();
        assert!(error.starts_with("items.json: "), "{error}");
    }

    #[test]
    fn a_quoted_literal_name_cannot_forge_an_escaped_name() {
        // The escaped rendering is double-quoted, so a plain name
        // that itself starts and ends with a quote and spells an
        // escape literally (`"bad\nname.json"` with a backslash and
        // an `n`) used to produce byte-identical errors to the name
        // carrying the real newline — two different files, one
        // error naming neither. The quote must itself be escaped.
        let literal = parse::<serde_json::Value>(Path::new("\"bad\\nname.json\""), b"{")
            .unwrap_err()
            .to_string();
        let newline = parse::<serde_json::Value>(Path::new("bad\nname.json"), b"{")
            .unwrap_err()
            .to_string();
        assert_ne!(literal, newline);
        assert!(literal.contains(r#"\"bad\\nname.json\""#), "{literal}");
        assert!(newline.contains(r#""bad\nname.json""#), "{newline}");
    }

    #[test]
    fn unicode_separators_and_bidi_controls_are_escaped_in_the_error() {
        // Neither is `char::is_control`, and `Path`'s `Debug` leaves
        // both raw: U+2028 would split the message in a log viewer,
        // and U+202E would visually reorder the name it reports.
        for (name, escaped) in [
            ("bad\u{2028}name.json", r"bad\u{2028}name.json"),
            ("bad\u{2029}name.json", r"bad\u{2029}name.json"),
            ("bad\u{202e}name.json", r"bad\u{202e}name.json"),
            ("bad\u{2066}name.json", r"bad\u{2066}name.json"),
            ("bad\u{200b}name.json", r"bad\u{200b}name.json"),
            ("bad\u{feff}name.json", r"bad\u{feff}name.json"),
            // Default-ignorable / blank-rendering characters: each of
            // these names rendered identically to `badname.json` (or
            // with a blank where the character sits) before.
            ("bad\u{034f}name.json", r"bad\u{34f}name.json"),
            ("bad\u{180b}name.json", r"bad\u{180b}name.json"),
            ("bad\u{fe0f}name.json", r"bad\u{fe0f}name.json"),
            ("bad\u{e0041}name.json", r"bad\u{e0041}name.json"),
            ("bad\u{e0100}name.json", r"bad\u{e0100}name.json"),
            ("bad\u{115f}name.json", r"bad\u{115f}name.json"),
            ("bad\u{2800}name.json", r"bad\u{2800}name.json"),
        ] {
            let error = parse::<serde_json::Value>(Path::new(name), b"{")
                .unwrap_err()
                .to_string();
            assert!(!error.chars().any(misleads), "{error:?}");
            assert!(error.contains(escaped), "{error}");
        }
    }

    #[test]
    fn look_alike_and_unprintable_names_are_escaped_in_the_error() {
        // None of these is a control or default-ignorable character,
        // so the hand-listed ranges alone let them through raw: a
        // no-break space reads as an ordinary space, a combining
        // acute makes the NFD name render exactly like the
        // precomposed one, private-use and replacement characters
        // render blank/tofu or like a lossy decode — two different
        // files, one identical-looking error.
        for (name, escaped) in [
            ("bad\u{a0}name.json", r"bad\u{a0}name.json"),
            ("bad\u{2003}name.json", r"bad\u{2003}name.json"),
            ("bad\u{3000}name.json", r"bad\u{3000}name.json"),
            ("cafe\u{301}.json", r"cafe\u{301}.json"),
            ("bad\u{e000}name.json", r"bad\u{e000}name.json"),
            ("bad\u{fffc}name.json", r"bad\u{fffc}name.json"),
            ("bad\u{fffd}name.json", r"bad\u{fffd}name.json"),
        ] {
            let error = parse::<serde_json::Value>(Path::new(name), b"{")
                .unwrap_err()
                .to_string();
            assert!(error.contains(escaped), "{error}");
            assert!(
                !name
                    .chars()
                    .filter(|c| !c.is_ascii())
                    .any(|c| error.contains(c)),
                "{error:?}"
            );
        }
        // The look-alikes really are distinct from their twins now.
        let nfd = parse::<serde_json::Value>(Path::new("cafe\u{301}.json"), b"{")
            .unwrap_err()
            .to_string();
        let nfc = parse::<serde_json::Value>(Path::new("caf\u{e9}.json"), b"{")
            .unwrap_err()
            .to_string();
        assert_ne!(nfd, nfc);
        assert!(nfc.starts_with("caf\u{e9}.json: "), "{nfc}");

        // Ordinary punctuation stays raw and unquoted, Windows
        // separators included.
        for name in ["my file.json", r"dir\items.json", "it's.json"] {
            let error = parse::<serde_json::Value>(Path::new(name), b"{")
                .unwrap_err()
                .to_string();
            assert!(error.starts_with(&format!("{name}: ")), "{error}");
        }
    }

    #[test]
    fn render_path_output_is_unchanged_for_each_rendering_shape() {
        // Plain names stay raw and unquoted.
        assert_eq!(render_path(Path::new("items.json")), "items.json");
        // Names `Debug` already escapes fully take its rendering
        // as-is, with no rewrite pass.
        assert_eq!(render_path(Path::new("bad\nname.json")), r#""bad\nname.json""#);
        assert_eq!(render_path(Path::new("bad\u{a0}name.json")), r#""bad\u{a0}name.json""#);
        // Characters `Debug` leaves raw are still rewritten.
        assert_eq!(render_path(Path::new("bad\u{2800}name.json")), r#""bad\u{2800}name.json""#);
        assert_eq!(render_path(Path::new("bad\u{fffd}name.json")), r#""bad\u{fffd}name.json""#);
        // Names whose boundary the unquoted `{path}: {source}`
        // message would blur take the quoted rendering: empty, a
        // leading/trailing space, or the separator itself inside.
        assert_eq!(render_path(Path::new("")), r#""""#);
        assert_eq!(render_path(Path::new(" items.json")), r#"" items.json""#);
        assert_eq!(render_path(Path::new("items.json ")), r#""items.json ""#);
        assert_eq!(render_path(Path::new("bad: name.json")), r#""bad: name.json""#);
        let error = parse::<serde_json::Value>(Path::new("bad: name.json"), b"{")
            .unwrap_err()
            .to_string();
        assert!(error.starts_with(r#""bad: name.json": "#), "{error}");
    }

    #[cfg(unix)]
    #[test]
    fn non_utf8_paths_stay_distinguishable_in_the_error() {
        use std::{ffi::OsStr, os::unix::ffi::OsStrExt};

        // `Path::display` would render both names with the same
        // replacement character, naming neither file.
        let mut errors = Vec::new();
        for name in [&b"bad-\xff.json"[..], &b"bad-\xfe.json"[..]] {
            let error = parse::<serde_json::Value>(Path::new(OsStr::from_bytes(name)), b"{")
                .unwrap_err()
                .to_string();
            assert!(!error.contains('\u{fffd}'), "{error}");
            assert!(error.contains("bad-"), "{error}");
            assert!(error.contains(".json"), "{error}");
            errors.push(error);
        }
        assert_ne!(errors[0], errors[1]);
    }
}
