//! The "No AI" switch, copied from Horizon: one setting that turns off every AI feature (in
//! Horizon: the companion, agent control through the control socket, `horizon-ctl`, its MCP
//! server and the launcher's) and hides or greys out the controls that reach them. The launcher
//! and the game both read and write it here, so they always agree. This is not mob `NoAI`
//! (entity AI suppression lives with the mob code, not here).
//!
//! It is the `noAi` line of `horizon-extras.txt` in the home folder (in Horizon, beside
//! `options.txt`). Missing means off: AI features are available.
//!
//! Bedrock/velors harmonization: velors is a Bedrock server with no companion, control
//! socket, `horizon-ctl` or MCP surface yet, so there is no AI feature for the switch to
//! gate today. It is live as the operator switch: the desktop console's `noai` command
//! (src/main.rs `execute`) calls [`command`] against the server data directory, so
//! `noai on|off` persists `horizon-extras.txt` there and bare `noai` reports the state
//! (with `REFUSAL` while on). Any future velors AI surface must re-expose a
//! fail-closed gate over `read` and call it at its entry before enabling
//! itself; Horizon's `gate` (fail-closed) and `check` (fail-open) bodies are
//! kept below as `#[cfg(test)]` parity only and do not compile in production,
//! since nothing calls them today. The file format is byte-compatible
//! with Horizon's so the launcher settings and the server always agree; `REFUSAL`
//! is the one deliberate wording deviation, naming velors' console command instead
//! of Horizon's launcher settings, which velors does not have. A hand-edited
//! extras file saved as BOM'd UTF-16 (Windows Notepad's legacy encoding, the
//! editor a Bedrock operator on Windows reaches for) is decoded on read and
//! rewritten as UTF-8 by `set`, so `noai` reports and flips it instead of
//! calling a plainly-on switch unknown; any other encoding — a BOM-less
//! UTF-16 file included, whose NUL bytes are technically valid UTF-8 —
//! fails closed as unreadable rather than being guessed at as off. Invisible
//! format characters (BOM, zero-width space/non-joiner/joiner, word joiner,
//! bidi marks/controls, variation selectors, tag characters and the other
//! default-ignorable characters) and non-whitespace control characters
//! around or inside the key or around the value are likewise stripped on
//! read, so a pasted ZWNJ, right-to-left mark or stray control byte cannot
//! hide a plainly-on line and fail it open.
//! Reads are likewise bounded and regular-file-only, so a FIFO, device or
//! oversized extras file fails closed as unreadable instead of hanging or
//! exhausting the console;
//! the malformed line an error echoes is truncated for the same reason.
//!
//! Visibility audit (grep `src/` + `crates/`): [`command`] is the sole `pub` surface,
//! with the sole production caller above (`src/main.rs` `noai`); every other former
//! `pub` surface is demoted to private, compile-enforced. `FILE`/`KEY`/`REFUSAL` and
//! `decode`/`read_extras`/`read`/`with`/`set` are the internal chain behind `command` only.
//! `parse`/`is_on`/`check`/`gate` are vendored-only Horizon parity with no production
//! caller, so they are `#[cfg(test)]`-gated (exercised by this module's tests
//! only) instead of compiling dead in production; in particular no AI surface
//! calls `gate`/`check` today, so the switch gates nothing yet — it only
//! persists and reports its state via the console command, which is its live
//! production effect. Gating mob AI or plugins instead would invent semantics
//! Horizon does not have (this switch is not mob `NoAI`).
use std::{fs, io::{self, Read as _}, path::Path};

/// The game's extras file, beside `options.txt`.
const FILE: &str = "horizon-extras.txt";
/// The key No AI is kept under there.
const KEY: &str = "noAi";
/// The one line every AI surface answers with while No AI is on. Horizon's wording
/// points at the launcher's settings; velors has no launcher, so the harmonized line
/// points at the live console command that actually flips the switch.
const REFUSAL: &str = "AI features are off: turn off No AI with `noai off` in the server console";
/// Largest extras file read into memory. Horizon's file holds a handful of
/// settings lines; anything past this is not one, and reading it whole (or a
/// device/FIFO planted at its name, streaming forever) must not hang or
/// exhaust the console that reports the switch.
const MAX_BYTES: u64 = 1 << 20;

/// An invisible character: a non-whitespace control character (C0, DEL
/// or C1 — a stray control byte pasted or saved into the file is as
/// invisible in an editor as any format character, and one in front of
/// the key hid the line exactly as a ZWNJ did, while a NUL in the same
/// file already failed closed in [`decode`]), or one of Unicode's
/// default-ignorable code points — the UTF-8 BOM, a zero-width space /
/// non-joiner / joiner, a word joiner or invisible operator, a bidi mark
/// (left/right-to-left,
/// Arabic letter mark), embedding, override or isolate, a soft hyphen,
/// a combining grapheme joiner, a Mongolian free variation selector or
/// vowel separator, a Hangul filler, a variation selector, a tag
/// character, or one of their kin. None of them is whitespace to Rust,
/// so each one hides whatever it sits in front of — yet a hand-edited
/// or copy-pasted extras file can carry any of them (a ZWNJ or
/// right-to-left mark from a Persian keyboard or pasted text is
/// visually identical to nothing at all), and the line still reads to
/// a human as plainly `noAi:true`. They are therefore stripped exactly
/// where BOMs already were, around the key and the value, so none of
/// them can hide the switch and fail it open. The set is the whole
/// default-ignorable list, not just the common format characters: a
/// variation selector or tag character in front of the key hid the
/// line exactly as a ZWNJ did, and a partial list fails open on
/// whichever invisible character it forgot. The controls are likewise
/// all of them except the whitespace ones (tab, VT, FF and NEL stay
/// whitespace, so one between the key's letters is still not this key)
/// and NUL, which [`decode`] refuses whole-file instead of stripping.
fn is_invisible(c: char) -> bool {
    // Controls are the only invisibles below the soft hyphen, decided
    // by their ranges first; the comparison after them still rejects
    // every ASCII letter before the default-ignorable list is walked.
    matches!(
        c,
        '\u{1}'..='\u{8}'
            | '\u{e}'..='\u{1f}'
            | '\u{7f}'..='\u{84}'
            | '\u{86}'..='\u{9f}'
    ) || (c >= '\u{00ad}'
        && matches!(
            c,
            '\u{00ad}'
                | '\u{034f}'
                | '\u{061c}'
                | '\u{115f}'..='\u{1160}'
                | '\u{17b4}'..='\u{17b5}'
                | '\u{180b}'..='\u{180f}'
                | '\u{200b}'..='\u{200f}'
                | '\u{202a}'..='\u{202e}'
                | '\u{2060}'..='\u{206f}'
                | '\u{3164}'
                | '\u{fe00}'..='\u{fe0f}'
                | '\u{feff}'
                | '\u{ffa0}'
                | '\u{fff0}'..='\u{fff8}'
                | '\u{1bca0}'..='\u{1bca3}'
                | '\u{1d173}'..='\u{1d182}'
                | '\u{e0000}'..='\u{e0fff}'
        ))
}

/// `text` without its leading whitespace and invisible format characters
/// (see [`is_invisible`]), in any interleaving: a second BOM an editor
/// added to an already-BOM'd file can sit after whitespace
/// (`\u{feff} \u{feff}noAi:true`), where a single strip of each in turn
/// leaves it in front of the key and hides the line entirely. One union
/// predicate, so the prefix is consumed in a single pass however the two
/// kinds alternate — stripping each kind in turn in a loop re-enters both
/// trims once per alternating run, which a long pasted prefix of
/// space/invisible pairs turns into a run per character.
fn strip_invisible_and_space(text: &str) -> &str {
    text.trim_start_matches(|c: char| c.is_whitespace() || is_invisible(c))
}

/// [`strip_invisible_and_space`] at the other end, for invisible format
/// characters interleaved with whitespace after a value
/// (`noAi:true \u{feff}`), which `trim_end` alone leaves in front of the
/// terminator and hides the value behind.
fn strip_invisible_and_space_end(text: &str) -> &str {
    text.trim_end_matches(|c: char| c.is_whitespace() || is_invisible(c))
}

/// The text after the key when `line` is a `noAi` setting (any casing,
/// invisible format characters and whitespace before the key, invisible
/// format characters between its letters, and either between it and its
/// separator or value, then `:`/`=`, a value, or end of line), else
/// `None`. One shared test for [`line_state`] and [`is_key_line`], so the
/// lines [`parse`] reads and the lines [`with`] replaces can never drift
/// apart — a spelling one recognised and the other kept would survive a
/// write and contradict the new line. A longer key that merely starts
/// with `noAi` (`noAiZoom:true`, `noAi-zoom:true`, `no\u{200c}AiZoom:true`)
/// is a different setting; an invisible format character between the key
/// and a following word (`noAi\u{feff}true`, `noAi\u{200c}true`) is a
/// separator, not part of a longer key, so the word is the value
/// (unrecognised words stay malformed and fail closed rather than being
/// ignored as another setting).
fn key_rest(line: &str) -> Option<&str> {
    // Fast reject for the common non-key line (`fps:true`, `#noAi:true`):
    // a printable ASCII first byte is neither whitespace nor invisible
    // (controls sit below 0x21 and from DEL up, the rest from U+00AD),
    // so it survives the
    // strip below and must be the key's first letter — anything but
    // `n`/`N` is a different setting, decided on one byte instead of a
    // trim, a strip and a letter loop. Whitespace (VT/FF included),
    // control and non-ASCII first bytes take the full path below.
    if let Some(&first) = line.as_bytes().first() {
        if matches!(first, 0x21..=0x7e) && !matches!(first, b'n' | b'N') {
            return None;
        }
    }
    // No `trim_end` first: it scanned a trailing whitespace run whole
    // (up to [`MAX_BYTES`]) before the key letters below could reject
    // an `n`-led non-key line on its second letter, and scanned it a
    // second time on a key line. Nothing needs it — the strip after
    // the key consumes whitespace/invisibles before a separator or
    // value (a bare `noAi` plus trailing whitespace strips to empty),
    // and [`line_state`] strips the value's end the same way.
    let mut rest = strip_invisible_and_space(line);
    // The key's letters, skipping invisible format characters between
    // them (`no\u{200c}Ai:true`): one pasted inside the word hid the
    // whole line exactly as one in front of it did. Whitespace between
    // letters is not skipped — `no Ai:true` is not this key. Each
    // character is consumed once, and a non-key line still leaves on
    // its first mismatching letter.
    for expected in KEY.chars() {
        rest = rest.trim_start_matches(is_invisible);
        let mut chars = rest.chars();
        match chars.next() {
            Some(c) if c.eq_ignore_ascii_case(&expected) => rest = chars.as_str(),
            _ => return None,
        }
    }
    let stripped = strip_invisible_and_space(rest);
    match stripped.chars().next() {
        None => Some(stripped),
        Some(c) if c == ':' || c == '=' => Some(stripped),
        // A value directly after whitespace or an invisible format
        // character (`noAi true`, `noAi\u{feff}true`); with neither, the
        // word continues the key itself (`noAiZoom`) and the line is a
        // different setting.
        Some(_) if stripped.len() != rest.len() => Some(stripped),
        Some(_) => None,
    }
}

/// The state one `noAi` line states: `Some(true)`/`Some(false)` for a recognised value,
/// `None` when the line is not a `noAi` setting at all, and `Err(())` when it is one but
/// its value is unrecognised (a typo like `noAi:ture`, a bare `noAi`, trailing junk) — the
/// caller must not guess that as "off". The written form is Horizon's `noAi:true`; on
/// read, `noAi=true` and `noAi true` (the `server.properties` spellings a Bedrock
/// operator would reach for — Java properties separate key and value with whitespace
/// just as legally as with `=`/`:`), any key/value casing, invisible format
/// characters around and inside the key (see [`key_rest`]) and around the
/// value, and the common boolean
/// spellings `yes`/`on`/`1` (and their negatives) are also accepted, never
/// written — an operator who wrote `NoAi:YES` meant the switch on, and
/// reading it as off would fail this switch open.
fn line_state(line: &str) -> Result<Option<bool>, ()> {
    let Some(rest) = key_rest(line) else {
        return Ok(None);
    };
    // One optional `:`/`=` separator, properties-style; a second one (`noAi:=true`,
    // even behind an invisible format character) stays in the value and is
    // unrecognised rather than guessed at. Invisible format characters
    // interleaved with whitespace around the value itself
    // (`noAi: \u{feff}true \u{feff}`) are stripped like the ones around the
    // key, so they cannot hide a plainly-on switch; one inside the value
    // stays and is unrecognised.
    let value = rest
        .strip_prefix([':', '='])
        .map_or(rest, strip_invisible_and_space);
    let value = strip_invisible_and_space_end(value);
    // Compared in place, never lower-cased into a fresh string: a malformed
    // value can run to MAX_BYTES, and copying it whole just to reject it
    // would undo the bounded-read care in `read`'s truncated error echo.
    if ["true", "yes", "on", "1"]
        .iter()
        .any(|known| value.eq_ignore_ascii_case(known))
    {
        Ok(Some(true))
    } else if ["false", "no", "off", "0"]
        .iter()
        .any(|known| value.eq_ignore_ascii_case(known))
    {
        Ok(Some(false))
    } else {
        Err(())
    }
}

/// `text` split into lines, each keeping its terminator: `\r\n`, `\n`, or a lone
/// `\r`. `str::lines`/`split_inclusive('\n')` miss the lone-`\r` form (a legal
/// Java-properties terminator, and what some editors still write), which would
/// glue `fps:true\rnoAi:true\r` into one non-`noAi` line and fail this switch
/// open. Terminators are ASCII, so byte scanning never splits a UTF-8 sequence.
/// An iterator, not a collected `Vec`: a MAX_BYTES file of tiny lines would
/// otherwise allocate a slice per line (several times the file's own size)
/// before `scan`/`with` looked at even the first one, and `find` on the two
/// terminator bytes is a memchr scan instead of a byte-at-a-time loop.
struct LineChunks<'a> {
    rest: &'a str,
}

fn line_chunks(text: &str) -> LineChunks<'_> {
    LineChunks { rest: text }
}

impl<'a> Iterator for LineChunks<'a> {
    type Item = &'a str;

    fn next(&mut self) -> Option<&'a str> {
        if self.rest.is_empty() {
            return None;
        }
        let end = match self.rest.find(['\r', '\n']) {
            Some(at)
                if self.rest.as_bytes()[at] == b'\r'
                    && self.rest.as_bytes().get(at + 1) == Some(&b'\n') =>
            {
                at + 2
            }
            Some(at) => at + 1,
            None => self.rest.len(),
        };
        let (chunk, rest) = self.rest.split_at(end);
        self.rest = rest;
        Some(chunk)
    }
}

/// One scan of an extras file: whether any `noAi` line positively says true, and the
/// first `noAi` line whose value is unrecognised, if any. The single owner of the
/// any-true rule, so `parse`, [`read`] and `is_on` can never disagree about a file
/// that mixes a true line with a malformed one. Stops at the first true line: every
/// caller ignores a malformed line beside a proven-on switch, so scanning the rest
/// of the file (up to [`MAX_BYTES`]) after one could not change any verdict — the
/// malformed line reported is therefore the first one seen before that stop, and
/// with no true line the scan still runs to the end, exactly as before.
fn scan(text: &str) -> (bool, Option<&str>) {
    let mut malformed = None;
    for chunk in line_chunks(text) {
        let line = chunk
            .strip_suffix("\r\n")
            .or_else(|| chunk.strip_suffix(['\r', '\n']))
            .unwrap_or(chunk);
        match line_state(line) {
            Ok(Some(true)) => return (true, malformed),
            Ok(Some(false)) | Ok(None) => {}
            Err(()) => {
                malformed.get_or_insert(line);
            }
        }
    }
    (false, malformed)
}

/// Whether `text` (an extras file) says No AI. Copied Horizon gate semantics: any `noAi`
/// line saying true turns it on, so a hand-appended `noAi:false` does not override an
/// earlier `noAi:true` — turning it off goes through [`set`]/[`with`], which remove every
/// `noAi` line before writing the new one. An unrecognised `noAi` value does not count as
/// on here; [`read`] is the form that refuses to guess at one.
#[cfg(test)] // vendored-only Horizon parity; no production caller
fn parse(text: &str) -> bool {
    scan(text).0
}

/// The extras file's text: UTF-8 as Horizon writes it, or BOM'd UTF-16LE/BE
/// as a Windows editor may save it by hand. The flag says the file was
/// UTF-16, so [`set`] rewrites it as UTF-8 (Horizon's byte form) even when
/// the state already agrees. A UTF-32 BOM, a truncated UTF-16 unit, an
/// unpaired surrogate, bytes that are not UTF-8, or a NUL anywhere (the
/// mark of a BOM-less UTF-16 or binary file masquerading as UTF-8 — its
/// `noAi` line would otherwise scan as absent and guess the switch off)
/// are `InvalidData`: fail closed, never guess a switch that cannot be
/// read as off.
fn decode(bytes: Vec<u8>) -> io::Result<(String, bool)> {
    fn invalid(why: &str) -> io::Error {
        io::Error::new(io::ErrorKind::InvalidData, format!("{why} in {FILE}"))
    }
    // Owned buffer in, so the common UTF-8 path reuses the allocation
    // `read_extras` just filled instead of copying the whole file again.
    if bytes.starts_with(&[0xFF, 0xFE, 0, 0]) || bytes.starts_with(&[0, 0, 0xFE, 0xFF]) {
        return Err(invalid("unsupported UTF-32 encoding"));
    }
    let big_endian = if bytes.starts_with(&[0xFF, 0xFE]) {
        false
    } else if bytes.starts_with(&[0xFE, 0xFF]) {
        true
    } else {
        let text = String::from_utf8(bytes).map_err(|_| invalid("not valid UTF-8"))?;
        return if text.as_bytes().contains(&0) {
            Err(invalid("NUL byte (BOM-less UTF-16 or binary data)"))
        } else {
            Ok((text, false))
        };
    };
    let rest = &bytes[2..];
    if rest.len() % 2 != 0 {
        return Err(invalid("truncated UTF-16"));
    }
    let units = rest.chunks_exact(2).map(|pair| {
        if big_endian {
            u16::from_be_bytes([pair[0], pair[1]])
        } else {
            u16::from_le_bytes([pair[0], pair[1]])
        }
    });
    // Three bytes per unit is the UTF-8 upper bound (a BMP char is at
    // most three bytes; a surrogate pair is four bytes for two units),
    // so this capacity never regrows. Reserving one byte per unit, as
    // before, under-counted every non-ASCII char: a two-byte char
    // regrew the buffer once, a three-byte char twice, recopying the
    // decoded text each time. The over-reservation on an all-ASCII
    // file is bounded by the read bound (`MAX_BYTES` in, at most
    // 1.5 MiB reserved) and transient. The NUL test rides the same
    // pass instead of rescanning the decoded text, but an unpaired
    // surrogate still reports first, as before.
    let mut text = String::with_capacity(rest.len() / 2 * 3);
    let mut saw_nul = false;
    for ch in char::decode_utf16(units) {
        let ch = ch.map_err(|_| invalid("unpaired UTF-16 surrogate"))?;
        saw_nul |= ch == '\0';
        text.push(ch);
    }
    if saw_nul {
        Err(invalid("NUL byte (BOM-less UTF-16 or binary data)"))
    } else {
        Ok((text, true))
    }
}

/// The extras file at `path`, decoded: a link there is followed deliberately
/// ([`set`] carries its target's other settings over), but only a regular
/// file of at most [`MAX_BYTES`] is read — a directory, FIFO or device at
/// the name, or an oversized file, is `InvalidData` instead of a hang, an
/// endless stream or an unbounded allocation in the console. The regular-
/// file test is on the opened handle (opened non-blocking on Unix, so a
/// FIFO cannot hang the open itself before the test), never a path check a
/// swap could race. `NotFound` (no file, or a dangling link) propagates
/// as-is for the callers' defaults.
fn read_extras(path: &Path) -> io::Result<(String, bool)> {
    let mut options = fs::OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(rustix::fs::OFlags::NONBLOCK.bits() as i32);
    }
    let file = options.open(path)?;
    let meta = file.metadata()?;
    if !meta.is_file() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!("{FILE} is not a regular file"),
        ));
    }
    // Sized from the handle just checked (capped at the read bound, so a
    // sparse or still-growing file cannot force a huge allocation), instead
    // of `read_to_end` regrowing its buffer from empty.
    let mut bytes = Vec::with_capacity(meta.len().min(MAX_BYTES + 1) as usize);
    file.take(MAX_BYTES + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MAX_BYTES {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!("{FILE} is larger than {MAX_BYTES} bytes"),
        ));
    }
    decode(bytes)
}

/// Whether No AI is on for the home folder `home`: `Ok(false)` when there is no extras file,
/// and the read error otherwise (unreadable, not a regular file or over
/// [`MAX_BYTES`], neither UTF-8 nor BOM'd UTF-16, or a `noAi` line whose value
/// is unrecognised), so a caller that must fail closed can refuse on `Err` instead of
/// treating a broken file — or a typo'd `noAi:ture` — as "AI allowed". The one exception
/// needs no guessing: a line positively saying true is on under Horizon's any-true rule
/// (the same verdict `parse`/`is_on`/`check` give that file), so a malformed line
/// beside it does not demote a proven-on switch to "unknown".
fn read(home: &Path) -> io::Result<bool> {
    match read_extras(&home.join(FILE)) {
        Ok((text, _)) => match scan(&text) {
            (true, _) => Ok(true),
            (false, Some(line)) => {
                // Bounded like the read itself: a malformed line can run to
                // MAX_BYTES, and Debug-escaping its control bytes expands it
                // several-fold, so echoing it whole would flood the console
                // the read bound exists to protect. The head still names
                // the typo.
                let mut shown: String = line.chars().take(80).collect();
                if shown.len() < line.len() {
                    shown.push('\u{2026}');
                }
                Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    format!("unrecognised {KEY} value in {FILE}: {shown:?}"),
                ))
            }
            (false, None) => Ok(false),
        },
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e),
    }
}

/// Whether No AI is on for the home folder `home`. Copied Horizon semantics: fail-open, so a
/// missing or unreadable extras file means off — but a readable file with any true `noAi`
/// line is on even if another `noAi` line is malformed (Horizon's `parse` any-true rule,
/// which [`read`] now shares, so this is exactly its fail-open form). Use
/// [`read`]/[`gate`] where fail-open is not acceptable.
#[cfg(test)] // vendored-only Horizon parity; no production caller
fn is_on(home: &Path) -> bool {
    read(home).unwrap_or(false)
}

/// Whether `line` is a `noAi` setting in any spelling `parse` accepts, or a bare `noAi`
/// with no value: exactly the lines [`with`] replaces, so no stale spelling survives a write
/// to contradict the new line.
fn is_key_line(line: &str) -> bool {
    key_rest(line).is_some()
}

/// `text` with its `noAi` line set to `on`, every other line kept byte for byte as it was
/// (line endings and trailing blank lines included), the new line appended last in the
/// file's own line ending (CRLF when the file uses it, CR for a lone-`\r` file, else LF).
/// The one inserted byte is a CR before a blank LF line that a dropped `noAi` line had
/// separated from a CR-terminated line: without it the two terminators would merge into
/// one CRLF on re-read, the blank line would vanish, and the result would not be a
/// fixed point of `with` — so `set` would rewrite an already-agreeing file once more
/// instead of taking its no-write skip.
fn with(text: &str, on: bool) -> String {
    // The file's own line ending, noted in the same single pass that copies
    // the kept lines — terminators only ever occur as chunk endings, so the
    // flags say exactly what three whole-text `contains` scans used to,
    // including endings on `noAi` lines being dropped. CRLF anywhere wins;
    // a lone CR with no LF anywhere keeps CR; everything else is LF.
    let (mut saw_crlf, mut saw_cr, mut saw_lf) = (false, false, false);
    // Capacity for the kept copy plus the longest appended tail: a CRLF
    // separator before the new line, `noAi:false`, and a CRLF after it
    // (2 + KEY + 1 + 5 + 2). The old `KEY.len() + 8` fell three bytes
    // short of that tail, so a CRLF file with no final newline and no
    // dropped line regrew (and recopied the whole text) at the append.
    // The inserted CRs below cannot push the kept copy past `text.len()`:
    // each one needs its own dropped key line, at least five bytes
    // (`noAi\n`), between the CR line and the blank LF line.
    let mut out = String::with_capacity(text.len() + KEY.len() + 11);
    for line in line_chunks(text) {
        if line.ends_with("\r\n") {
            saw_crlf = true;
        } else if line.ends_with('\r') {
            saw_cr = true;
        } else if line.ends_with('\n') {
            saw_lf = true;
        }
        if !is_key_line(line) {
            // A kept CR terminator directly before a kept blank LF line
            // (only reachable once a dropped `noAi` line between them is
            // gone) would re-read as one CRLF terminator, swallowing the
            // blank line; the extra CR keeps both lines, and counts as
            // the CRLF it creates so the appended line already takes the
            // ending the next `with` would choose.
            if out.ends_with('\r') && line.starts_with('\n') {
                out.push('\r');
                saw_crlf = true;
            }
            out.push_str(line);
        }
    }
    let eol = if saw_crlf {
        "\r\n"
    } else if saw_cr && !saw_lf {
        "\r"
    } else {
        "\n"
    };
    if !out.is_empty() && !out.ends_with(['\n', '\r']) {
        out.push_str(eol);
    }
    out.push_str(KEY);
    out.push(':');
    out.push_str(if on { "true" } else { "false" });
    out.push_str(eol);
    out
}

/// Turns No AI on or off for `home`, keeping the file's other settings (a BOM'd
/// UTF-16 file is rewritten as UTF-8 even when the state already agrees, so it
/// returns to Horizon's byte form instead of staying in the editor's encoding). Turning it off where
/// there is no file (and no link at its name) writes nothing (off is the default), and
/// setting the state the file already canonically holds writes nothing either, so a
/// read-only extras file that already
/// agrees is not an error. An update whose result would exceed [`MAX_BYTES`]
/// is refused before writing, leaving the file untouched: writing it would
/// put the switch past the read bound, unreadable and unflippable through
/// the console that just set it. `home` is the trusted root and may itself be a link; a link at the
/// extras file's own name is replaced, never written through ([`crate::no_follow`]), carrying
/// its target's other settings over — so a link whose target cannot be read (a directory,
/// oversized, unreadable) is an error, not a silent drop of those settings. A hard link at
/// the name is broken the same way even when the content already agrees (on Unix, where
/// std exposes the link count): leaving the alias standing would let a later in-place
/// write through the other name flip the switch back against this call, exactly as a
/// left-standing symbolic link would.
fn set(home: &Path, on: bool) -> io::Result<()> {
    let path = home.join(FILE);
    // A link at the extras name is replaced even when what it points at already agrees (or,
    // dangling, points at nothing yet): leaving it would let a later change to its target flip
    // the switch back against this call.
    // `no_follow`'s own link test (on Windows any reparse point, elsewhere a symbolic
    // link), not a local copy of it.
    let meta = fs::symlink_metadata(&path).ok();
    let linked = meta
        .as_ref()
        .is_some_and(|meta| crate::no_follow::is_link(meta));
    // A hard link at the name is the same hazard with no link to see: the
    // canonical-content skip below would leave the alias standing, and a
    // later in-place write through the other name would flip the switch
    // back against this call. Force the rename-replace (which breaks the
    // alias, the other name keeping the old bytes) whenever the file has
    // another name. Unix only: that is where std exposes the link count.
    #[cfg(unix)]
    let hard_linked = meta.as_ref().is_some_and(|meta| {
        use std::os::unix::fs::MetadataExt;
        meta.is_file() && meta.nlink() > 1
    });
    #[cfg(not(unix))]
    let hard_linked = false;
    let (text, was_utf16) = match read_extras(&path) {
        Ok(decoded) => decoded,
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            if !on && !linked {
                return Ok(());
            }
            (String::new(), false)
        }
        Err(e) => return Err(e),
    };
    let wanted = with(&text, on);
    // Never write past the read bound: a file at MAX_BYTES (or a UTF-16
    // one whose UTF-8 rewrite expands past it) plus the appended line
    // would be unreadable by `read` and unrepairable by `set` itself,
    // whose first step is that same bounded read. Refuse the update and
    // leave the readable file standing instead.
    if wanted.len() as u64 > MAX_BYTES {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!("{FILE} would exceed {MAX_BYTES} bytes"),
        ));
    }
    if wanted == text && !linked && !hard_linked && !was_utf16 {
        return Ok(());
    }
    fs::create_dir_all(home)?;
    crate::no_follow::write(&path, wanted.as_bytes(), true)
}

/// `Err(REFUSAL)` while No AI is on in `home`.
#[cfg(test)] // vendored-only Horizon parity; no production caller
fn check(home: &Path) -> Result<(), &'static str> {
    if is_on(home) { Err(REFUSAL) } else { Ok(()) }
}

/// Fail-closed gate for an AI surface's entry point: `Ok(())` only when the extras file
/// positively says No AI is off (or does not exist). While on, `Err` is [`REFUSAL`]; an
/// unreadable/malformed extras file is also `Err` (naming the file), never silently
/// treated as "AI allowed" the way Horizon's fail-open [`check`] treats it.
#[cfg(test)] // vendored-only Horizon parity; no production caller
fn gate(home: &Path) -> Result<(), String> {
    match read(home) {
        Ok(false) => Ok(()),
        Ok(true) => Err(REFUSAL.to_string()),
        Err(e) => Err(format!(
            "AI features are off: cannot read {} ({e}); fix or remove it, or turn off No AI",
            home.join(FILE).display()
        )),
    }
}

/// The console `noai` command against `home` (the server data directory): bare/`status`
/// reports the switch, `on`/`off` (also `true`/`false`) persist it via `set` and
/// report the state read back. Invisible format or control characters in or
/// around the verb (a ZWNJ or right-to-left mark from a Persian keyboard or
/// pasted text, exactly the characters the file reader strips around the
/// key) do not hide it, and a
/// word of nothing but them is not an extra argument. Anything else is a usage
/// error and changes nothing.
/// Read/write failures are reported as what they are, never swallowed into a false
/// "off" — including a read-back failure after a successful write.
pub fn command(home: &Path, args: &str) -> String {
    // The one status wording, for bare/`status` and for the read-back after a write;
    // only the unknown-state prefix differs (a write just succeeded there).
    fn report(home: &Path, unknown: &str) -> String {
        match read(home) {
            Ok(true) => format!("No AI is on. {REFUSAL}"),
            Ok(false) => "No AI is off: AI features are allowed.".to_string(),
            Err(e) => format!("{unknown}: cannot read {} ({e})", home.join(FILE).display()),
        }
    }
    // The verb is compared in place, not lower-cased or stripped into a
    // copy: a pasted megabyte-long first word is a usage error, not an
    // allocation. Invisible format characters are skipped in the
    // comparison, mirroring the key letters in `key_rest`, so one typed
    // or pasted into `on` cannot leave the switch unflipped behind a
    // usage error; the letter sequence itself must still match exactly.
    fn verb_is(word: &str, expected: &str) -> bool {
        let mut letters = word.chars().filter(|&c| !is_invisible(c));
        expected.chars().all(|want| {
            letters
                .next()
                .is_some_and(|got| got.eq_ignore_ascii_case(&want))
        }) && letters.next().is_none()
    }
    // A word of nothing but invisible format characters carries no verb
    // and is not an extra argument either (`on \u{200c}` still means on).
    let mut words = args
        .split_whitespace()
        .filter(|word| !word.chars().all(is_invisible));
    let (verb, extra) = (words.next(), words.next());
    if extra.is_some() {
        return "Usage: /noai [on|off|status]".to_string();
    }
    let on = match verb {
        None => return report(home, "No AI state unknown"),
        Some(verb) if verb_is(verb, "status") => {
            return report(home, "No AI state unknown");
        }
        Some(verb) if verb_is(verb, "on") || verb_is(verb, "true") => true,
        Some(verb) if verb_is(verb, "off") || verb_is(verb, "false") => false,
        Some(_) => return "Usage: /noai [on|off|status]".to_string(),
    };
    if let Err(e) = set(home, on) {
        return format!(
            "No AI unchanged: cannot update {} ({e})",
            home.join(FILE).display()
        );
    }
    report(home, "No AI set, but state unknown")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_and_writes_the_extras_line_keeping_the_others() {
        assert!(!parse(""));
        assert!(!parse("noAi:false\nzoom:true\n"));
        assert!(parse("zoom:true\nnoAi: true\n"));
        assert_eq!(
            with("zoom:true\nnoAi:false\nfps:true", true),
            "zoom:true\nfps:true\nnoAi:true\n"
        );
        assert_eq!(with("", false), "noAi:false\n");
        // Read-lenient spellings an operator might write by hand must not fail open,
        // and `with` must replace them so no stale line contradicts the new one.
        assert!(parse("\u{feff}noAi:true\n"));
        assert!(parse("NoAi:TRUE\n"));
        assert!(parse("noai = True\n"));
        // Common boolean spellings an operator might write mean on, never off.
        assert!(parse("noAi:yes\n"));
        assert!(parse("noAi=on\n"));
        assert!(parse("noAi:1\n"));
        assert!(!parse("noAi:no\nnoAi:off\nnoAi:0\n"));
        // An unrecognised value is not "on" for parse, and read/gate refuse to
        // guess it as off (covered in gate_fails_closed_and_command_persists).
        assert!(!parse("noAi:ture\n"));
        assert_eq!(
            with("noAi:ture\nfps:true\n", true),
            "fps:true\nnoAi:true\n",
            "set/with repair a typo'd line instead of keeping it"
        );
        // Horizon gate semantics: any true line keeps it on; only `with`/`set` (which
        // remove every key line) turn it back off.
        assert!(parse("noAi:TRUE\nnoAi:false\n"));
        assert_eq!(with("noAi:true\nnoAi:false\n", false), "noAi:false\n");
        assert_eq!(
            with("\u{feff}NoAi:TRUE\nfps:true\n", false),
            "fps:true\nnoAi:false\n"
        );
        // Java-properties whitespace separator: `noAi true` is a setting, not a line
        // to ignore (fail-open) or keep through a write (contradicting the new line).
        assert!(parse("noAi true\n"));
        assert!(parse("noAi\ttrue\n"));
        assert!(!parse("noAi false\n"));
        assert_eq!(with("noAi true\nfps:true\n", false), "fps:true\nnoAi:false\n");
        assert_eq!(with("noAi\nfps:true\n", true), "fps:true\nnoAi:true\n");
        // A longer key merely starting with `noAi` is a different setting: never
        // parsed as the switch, never dropped by a write.
        assert!(!parse("noAiZoom:true\nnoAi-zoom:true\n"));
        assert_eq!(
            with("noAiZoom:true\nnoAi-zoom:true\n", true),
            "noAiZoom:true\nnoAi-zoom:true\nnoAi:true\n"
        );
        // The appended line takes the file's own line ending.
        assert_eq!(
            with("fps:true\r\nnoAi:false\r\n", true),
            "fps:true\r\nnoAi:true\r\n"
        );
        assert_eq!(with("fps:true\r\nlast:1", false), "fps:true\r\nlast:1\r\nnoAi:false\r\n");
        // Lone-CR terminators (legal Java-properties style) are lines too:
        // `str::lines` would glue this into one non-`noAi` line and fail open,
        // and `with` must drop the hidden true line, keeping the CR endings.
        assert!(parse("fps:true\rnoAi:true\r"));
        assert!(!parse("fps:true\rnoAi:false\r"));
        assert_eq!(with("fps:true\rnoAi:true\r", false), "fps:true\rnoAi:false\r");
        assert_eq!(with("fps:true\rlast:1", false), "fps:true\rlast:1\rnoAi:false\r");
    }

    /// The chunk iterator keeps every terminator form byte for byte (and
    /// invents no trailing empty line), the single-pass ending choice in
    /// `with` matches the old whole-text scans on mixed endings, and a long
    /// malformed value is still unrecognised and still replaced.
    #[test]
    fn line_chunks_and_mixed_endings_keep_their_bytes() {
        assert_eq!(line_chunks("").collect::<Vec<_>>(), Vec::<&str>::new());
        assert_eq!(
            line_chunks("a\nb\r\nc\rd").collect::<Vec<_>>(),
            ["a\n", "b\r\n", "c\r", "d"]
        );
        assert_eq!(line_chunks("a\n\n").collect::<Vec<_>>(), ["a\n", "\n"]);
        assert_eq!(line_chunks("\r\n").collect::<Vec<_>>(), ["\r\n"]);
        // Lone CR and LF side by side (no CRLF anywhere) appends LF;
        // CRLF anywhere wins over a lone LF, even on a dropped key line.
        assert_eq!(
            with("fps:true\rlast:1\n", true),
            "fps:true\rlast:1\nnoAi:true\n"
        );
        assert_eq!(
            with("fps:true\r\nlast:1\n", true),
            "fps:true\r\nlast:1\nnoAi:true\r\n"
        );
        assert_eq!(
            with("noAi:false\r\nlast:1\n", true),
            "last:1\nnoAi:true\r\n"
        );
        let long = format!("noAi:{}\nfps:true\n", "x".repeat(10_000));
        assert!(!parse(&long));
        assert_eq!(with(&long, true), "fps:true\nnoAi:true\n");
        // The owned-buffer decode returns UTF-8 as-is and flags UTF-16.
        assert_eq!(
            decode(b"fps:true\n".to_vec()).unwrap(),
            ("fps:true\n".to_string(), false)
        );
        assert_eq!(
            decode(vec![0xFF, 0xFE, b'n', 0]).unwrap(),
            ("n".to_string(), true)
        );
    }

    /// Regression: `with` reserved only twelve bytes past the text, but
    /// the longest appended tail is fifteen (CRLF separator + `noAi:false`
    /// + CRLF), so a CRLF file with no final newline and no dropped line
    /// regrew its buffer and recopied the whole text at the append. The
    /// result now fits the reservation: its capacity stays within a few
    /// bytes of its length instead of doubling past it.
    #[test]
    fn with_capacity_covers_the_appended_tail_without_regrowing() {
        let text = format!("{}last:1", "fps:true\r\n".repeat(1_000));
        let out = with(&text, false);
        assert_eq!(out, format!("{text}\r\nnoAi:false\r\n"));
        assert!(
            out.capacity() <= out.len() + 64,
            "capacity {} regrew past length {}",
            out.capacity(),
            out.len()
        );
        // The inserted-CR case still fits too: the dropped key line pays
        // for the CR that keeps the blank line from merging.
        let out = with("zoom:1\rnoAi:false\n\n", true);
        assert_eq!(out, "zoom:1\r\r\nnoAi:true\r\n");
        assert!(out.capacity() <= out.len() + 64);
    }

    /// Regression: `decode` reserved one byte per UTF-16 unit, but a
    /// unit is not a byte of UTF-8 — a three-byte char (CJK below)
    /// regrew the buffer twice (1,000 -> 2,000 -> 4,000 bytes for a
    /// 3,000-byte text), recopying the decoded text each time, despite
    /// the comment claiming the capacity never regrew. The reservation
    /// is now the UTF-8 upper bound, three bytes per unit, so the
    /// decoded text fits it exactly here instead of doubling past it.
    #[test]
    fn decode_utf16_capacity_covers_three_byte_chars_without_regrowing() {
        let want = "\u{4e2d}".repeat(1_000);
        let mut bytes = vec![0xFF, 0xFE];
        for unit in want.encode_utf16() {
            bytes.extend(unit.to_le_bytes());
        }
        let (text, was_utf16) = decode(bytes).unwrap();
        assert!(was_utf16);
        assert_eq!(text, want);
        assert!(
            text.capacity() <= text.len() + 64,
            "capacity {} regrew past length {}",
            text.capacity(),
            text.len()
        );
    }

    /// Regression: `scan` stops at the first true line instead of walking
    /// the whole file after the verdict is already proven on (every caller
    /// ignores a malformed line beside a true one). A malformed line before
    /// the true one, or beside only a false one, is still reported, so the
    /// fail-closed verdicts are unchanged.
    #[test]
    fn scan_stops_at_the_first_true_line() {
        assert_eq!(scan("noAi:true\nnoAi:ture\n"), (true, None));
        assert_eq!(scan("noAi:ture\nnoAi:true\n"), (true, Some("noAi:ture")));
        assert_eq!(
            scan("noAi:false\nnoAi:ture\n"),
            (false, Some("noAi:ture"))
        );
        let tail = format!("noAi:true\n{}", "fps:true\n".repeat(10_000));
        assert_eq!(scan(&tail), (true, None));
    }

    /// The printable-ASCII fast reject in `key_rest` decides only lines
    /// whose first byte cannot be stripped and is not the key's first
    /// letter; whitespace-led (VT/FF included), invisible-led and
    /// uppercase spellings still take the full path and read as the
    /// switch, and a long prefix/suffix alternating whitespace with
    /// invisible characters is stripped whole by the one-pass union
    /// predicate instead of hiding the line run by run.
    #[test]
    fn fast_reject_and_alternating_strips_keep_their_verdicts() {
        assert_eq!(line_state("fps:true"), Ok(None));
        assert_eq!(line_state("#noAi:true"), Ok(None));
        assert_eq!(line_state("xnoAi:true"), Ok(None));
        assert_eq!(
            with("#noAi:true\nfps:true\n", false),
            "#noAi:true\nfps:true\nnoAi:false\n",
            "fast-rejected lines are kept byte for byte"
        );
        assert!(parse("\u{b}noAi:true\n"), "VT-led");
        assert!(parse("\u{c}noAi:true\n"), "FF-led");
        assert!(parse("NoAi:true\n"));
        let prefix = " \u{200c}".repeat(1_000);
        assert!(parse(&format!("{prefix}noAi:true\n")));
        assert!(parse(&format!("noAi:true{prefix}\n")));
        assert_eq!(
            with(&format!("{prefix}noAi:true\nfps:true\n"), false),
            "fps:true\nnoAi:false\n",
            "the alternating-prefix line is replaced, not kept"
        );
    }

    /// Regression: `key_rest` trimmed the line's end whole before
    /// checking the key letters, so an `n`-led non-key line with a long
    /// trailing whitespace run was scanned to its end before being
    /// rejected on its second letter (and a key line's run was scanned
    /// twice). The trim is gone; every verdict below — non-key, longer
    /// key, bare key, and values behind trailing whitespace/invisibles
    /// interleaved either way — is the one the trimmed form gave, and
    /// `with` still keeps the non-key line byte for byte.
    #[test]
    fn long_trailing_whitespace_does_not_change_verdicts() {
        let tail = " ".repeat(10_000);
        assert_eq!(line_state(&format!("name:true{tail}")), Ok(None));
        assert_eq!(line_state(&format!("noAiZoom:true{tail}")), Ok(None));
        assert_eq!(line_state(&format!("noAi{tail}")), Err(()));
        assert_eq!(
            line_state(&format!("noAi:true{tail}\u{200c} {tail}")),
            Ok(Some(true))
        );
        assert_eq!(
            line_state(&format!("noAi false{tail}")),
            Ok(Some(false))
        );
        assert!(parse(&format!("fps:true\nnoAi:true{tail}\n")));
        assert_eq!(
            with(&format!("name:true{tail}\nnoAi:true{tail}\n"), false),
            format!("name:true{tail}\nnoAi:false\n")
        );
    }

    /// Regression: dropping a `noAi` line between a CR-terminated line and
    /// a blank LF line must not let the CR and LF merge into one CRLF
    /// terminator on re-read — the blank line vanished, and the result was
    /// not a fixed point of `with`, so `set` rewrote an already-agreeing
    /// file instead of taking its no-write skip.
    #[test]
    fn with_keeps_a_blank_line_a_dropped_key_line_separated_from_a_cr() {
        let once = with("zoom:1\rnoAi:false\n\n", true);
        assert_eq!(once, "zoom:1\r\r\nnoAi:true\r\n");
        assert!(parse(&once));
        assert_eq!(with(&once, true), once, "fixed point of with");
        // A blank CR line before the dropped key line is kept the same way.
        let once = with("\rnoAi:true\n\n", false);
        assert_eq!(once, "\r\r\nnoAi:false\r\n");
        assert!(!parse(&once));
        assert_eq!(with(&once, false), once, "fixed point of with");
    }

    /// Regression: BOMs interleaved with whitespace before the key, or a
    /// BOM between the key and its separator/value, hid the line entirely
    /// (`line_state` returned `Ok(None)`), so a plainly-on switch read as
    /// off and `with` kept the hidden line through a write. The same
    /// spellings now read as the switch they state, a malformed value
    /// behind them still fails closed, and a longer key with no BOM or
    /// whitespace in it is still a different setting.
    #[test]
    fn boms_around_the_key_do_not_hide_the_switch() {
        assert!(parse("\u{feff} \u{feff}noAi:true\n"));
        assert!(parse(" \u{feff}\t\u{feff}noAi:true\n"));
        assert!(parse("noAi\u{feff}:true\n"));
        assert!(parse("noAi \u{feff}:true\n"));
        assert!(parse("noAi\u{feff}true\n"));
        assert_eq!(line_state("noAi\u{feff}false"), Ok(Some(false)));
        assert_eq!(line_state("\u{feff} \u{feff}noAi:ture"), Err(()));
        assert_eq!(
            with("\u{feff} \u{feff}noAi:true\nfps:true\n", false),
            "fps:true\nnoAi:false\n",
            "the once-hidden line is replaced, not kept"
        );
        assert_eq!(line_state("noAiZoom:true"), Ok(None));
        assert_eq!(line_state("\u{feff} \u{feff}zoom:true"), Ok(None));
    }

    /// Regression: BOMs interleaved with whitespace after the separator or
    /// after the value hid a plainly-on switch the same way BOMs around the
    /// key once did — `read` called it malformed/unknown and the fail-open
    /// `is_on`/`check` form read it as off. They are stripped around the
    /// value only: a BOM inside the value, or before a second separator,
    /// stays malformed rather than being guessed at.
    #[test]
    fn boms_around_the_value_do_not_hide_the_switch() {
        assert!(parse("noAi:\u{feff}true\n"));
        assert!(parse("noAi= \u{feff} true\n"));
        assert!(parse("noAi:true\u{feff}\n"));
        assert!(parse("noAi:true \u{feff} \n"));
        assert_eq!(line_state("noAi: \u{feff}false \u{feff}"), Ok(Some(false)));
        assert_eq!(line_state("noAi:tr\u{feff}ue"), Err(()));
        assert_eq!(line_state("noAi:\u{feff}=true"), Err(()));
        assert_eq!(
            with("noAi:\u{feff}true\nfps:true\n", false),
            "fps:true\nnoAi:false\n",
            "the once-hidden line is replaced, not kept"
        );
    }

    /// Regression: zero-width format characters hid the switch the same
    /// way BOMs once did, but worse — one before the key, between its
    /// letters, or between the key and its value made the line no
    /// setting at all (`scan` reported `(false, None)`), so `read`
    /// positively reported a plainly-on switch as off and `with` kept
    /// the hidden line through a write; one around the value was
    /// malformed instead. A ZWNJ pasted from Persian text or typed on a
    /// Persian keyboard is visually nothing, so every spelling below
    /// reads as the switch it states. One inside the value, or before a
    /// second separator, stays malformed; a longer key is still a
    /// different setting, and a non-key line carrying one is kept byte
    /// for byte.
    #[test]
    fn zero_width_characters_do_not_hide_the_switch() {
        for invisible in ['\u{200b}', '\u{200c}', '\u{200d}', '\u{2060}'] {
            assert!(parse(&format!("{invisible}noAi:true\n")), "{invisible:?} before key");
            assert!(parse(&format!("no{invisible}Ai:true\n")), "{invisible:?} inside key");
            assert!(parse(&format!("noAi{invisible}true\n")), "{invisible:?} before value");
            assert!(parse(&format!("noAi:{invisible}true\n")), "{invisible:?} after separator");
            assert!(parse(&format!("noAi:true{invisible}\n")), "{invisible:?} after value");
        }
        assert!(parse(" \u{200c}\t\u{200b}noAi:true\n"));
        assert_eq!(line_state("no\u{200c}Ai:false"), Ok(Some(false)));
        assert_eq!(line_state("\u{200c}noAi:ture"), Err(()));
        assert_eq!(line_state("noAi:tr\u{200c}ue"), Err(()));
        assert_eq!(line_state("noAi:\u{200c}=true"), Err(()));
        assert_eq!(line_state("no\u{200c}AiZoom:true"), Ok(None));
        assert_eq!(line_state("no Ai:true"), Ok(None));
        assert_eq!(
            with("\u{200c}no\u{200c}Ai:true\nfps:true\n", false),
            "fps:true\nnoAi:false\n",
            "the once-hidden line is replaced, not kept"
        );
        assert_eq!(
            with("\u{200c}zoom:true\n", true),
            "\u{200c}zoom:true\nnoAi:true\n",
            "a non-key line keeps its bytes"
        );
    }

    /// Regression: bidi marks/controls and the other invisible format
    /// characters hid the switch the same way zero-width characters once
    /// did — one before the key, between its letters, or between the key
    /// and its value made the line no setting at all (`scan` reported
    /// `(false, None)`), so `read` positively reported a plainly-on
    /// switch as off and `with` kept the hidden line through a write. A
    /// right-to-left mark pasted from Persian/Arabic text is visually
    /// nothing, exactly like the ZWNJ above, so every spelling below
    /// reads as the switch it states. One inside the value stays
    /// malformed, a longer key is still a different setting, and a
    /// non-key line carrying one is kept byte for byte.
    #[test]
    fn bidi_and_other_format_characters_do_not_hide_the_switch() {
        for invisible in [
            '\u{00ad}', '\u{061c}', '\u{180e}', '\u{200e}', '\u{200f}', '\u{202a}',
            '\u{202e}', '\u{2061}', '\u{2066}', '\u{206f}',
        ] {
            assert!(parse(&format!("{invisible}noAi:true\n")), "{invisible:?} before key");
            assert!(parse(&format!("no{invisible}Ai:true\n")), "{invisible:?} inside key");
            assert!(parse(&format!("noAi{invisible}true\n")), "{invisible:?} before value");
            assert!(parse(&format!("noAi:{invisible}true\n")), "{invisible:?} after separator");
            assert!(parse(&format!("noAi:true{invisible}\n")), "{invisible:?} after value");
        }
        assert_eq!(line_state("no\u{200f}Ai:false"), Ok(Some(false)));
        assert_eq!(line_state("\u{200f}noAi:ture"), Err(()));
        assert_eq!(line_state("noAi:tr\u{200f}ue"), Err(()));
        assert_eq!(line_state("no\u{200f}AiZoom:true"), Ok(None));
        assert_eq!(
            with("\u{200f}noAi:true\nfps:true\n", false),
            "fps:true\nnoAi:false\n",
            "the once-hidden line is replaced, not kept"
        );
        assert_eq!(
            with("\u{200f}zoom:true\n", true),
            "\u{200f}zoom:true\nnoAi:true\n",
            "a non-key line keeps its bytes"
        );
    }

    /// Regression: default-ignorable characters beyond the common format
    /// characters — a combining grapheme joiner, a Hangul filler, a
    /// Mongolian free variation selector, a variation selector, a tag
    /// character and their kin — hid the switch the same way zero-width
    /// characters once did: one before the key, between its letters, or
    /// between the key and its value made the line no setting at all
    /// (`scan` reported `(false, None)`), so `read` positively reported
    /// a plainly-on switch as off and `with` kept the hidden line
    /// through a write. Every spelling below reads as the switch it
    /// states; one inside the value stays malformed, a longer key is
    /// still a different setting, and a non-key line carrying one is
    /// kept byte for byte.
    #[test]
    fn default_ignorable_characters_do_not_hide_the_switch() {
        for invisible in [
            '\u{034f}', '\u{115f}', '\u{1160}', '\u{17b4}', '\u{17b5}', '\u{180b}',
            '\u{180f}', '\u{2065}', '\u{3164}', '\u{fe0f}', '\u{ffa0}', '\u{fff8}',
            '\u{1bca0}', '\u{1d173}', '\u{e0001}', '\u{e0020}', '\u{e0100}',
        ] {
            assert!(parse(&format!("{invisible}noAi:true\n")), "{invisible:?} before key");
            assert!(parse(&format!("no{invisible}Ai:true\n")), "{invisible:?} inside key");
            assert!(parse(&format!("noAi{invisible}true\n")), "{invisible:?} before value");
            assert!(parse(&format!("noAi:{invisible}true\n")), "{invisible:?} after separator");
            assert!(parse(&format!("noAi:true{invisible}\n")), "{invisible:?} after value");
        }
        assert_eq!(line_state("no\u{034f}Ai:false"), Ok(Some(false)));
        assert_eq!(line_state("\u{fe0f}noAi:ture"), Err(()));
        assert_eq!(line_state("noAi:tr\u{e0020}ue"), Err(()));
        assert_eq!(line_state("no\u{034f}AiZoom:true"), Ok(None));
        assert_eq!(
            with("\u{034f}noAi:true\nfps:true\n", false),
            "fps:true\nnoAi:false\n",
            "the once-hidden line is replaced, not kept"
        );
        assert_eq!(
            with("\u{fe0f}zoom:true\n", true),
            "\u{fe0f}zoom:true\nnoAi:true\n",
            "a non-key line keeps its bytes"
        );
    }

    /// Regression: a non-whitespace control character hid the switch the
    /// same way zero-width characters once did — one before the key,
    /// between its letters, or between the key and its value made the
    /// line no setting at all (`scan` reported `(false, None)`), so
    /// `read` positively reported a plainly-on switch as off and `with`
    /// kept the hidden line through a write; one around the value was
    /// malformed instead. A NUL in the same file already failed closed,
    /// so guessing the other controls off was the inconsistent half.
    /// Every spelling below reads as the switch it states; one inside
    /// the value stays malformed, a longer key is still a different
    /// setting, whitespace controls between the key's letters are still
    /// not this key, and a non-key line carrying one is kept byte for
    /// byte.
    #[test]
    fn control_characters_do_not_hide_the_switch() {
        for invisible in [
            '\u{1}', '\u{8}', '\u{e}', '\u{1f}', '\u{7f}', '\u{84}', '\u{86}', '\u{9f}',
        ] {
            assert!(parse(&format!("{invisible}noAi:true\n")), "{invisible:?} before key");
            assert!(parse(&format!("no{invisible}Ai:true\n")), "{invisible:?} inside key");
            assert!(parse(&format!("noAi{invisible}true\n")), "{invisible:?} before value");
            assert!(parse(&format!("noAi:{invisible}true\n")), "{invisible:?} after separator");
            assert!(parse(&format!("noAi:true{invisible}\n")), "{invisible:?} after value");
        }
        assert_eq!(line_state("no\u{1}Ai:false"), Ok(Some(false)));
        assert_eq!(line_state("\u{1}noAi:ture"), Err(()));
        assert_eq!(line_state("noAi:tr\u{1}ue"), Err(()));
        assert_eq!(line_state("no\u{1}AiZoom:true"), Ok(None));
        assert_eq!(line_state("no\tAi:true"), Ok(None));
        assert_eq!(line_state("no\u{85}Ai:true"), Ok(None));
        assert_eq!(
            with("\u{1}noAi:true\nfps:true\n", false),
            "fps:true\nnoAi:false\n",
            "the once-hidden line is replaced, not kept"
        );
        assert_eq!(
            with("\u{1}zoom:true\n", true),
            "\u{1}zoom:true\nnoAi:true\n",
            "a non-key line keeps its bytes"
        );
    }

    #[test]
    fn set_writes_only_when_needed() {
        let home = std::env::temp_dir().join(format!("horizon-no-ai-{}", std::process::id()));
        let _ = fs::remove_dir_all(&home);
        set(&home, false).unwrap();
        assert!(!home.join(FILE).exists(), "off needs no file");
        assert!(check(&home).is_ok());
        set(&home, true).unwrap();
        assert!(is_on(&home));
        assert_eq!(check(&home), Err(REFUSAL));
        fs::write(home.join(FILE), "fps:true\nnoAi:true\n").unwrap();
        set(&home, false).unwrap();
        assert_eq!(
            fs::read_to_string(home.join(FILE)).unwrap(),
            "fps:true\nnoAi:false\n"
        );
        let _ = fs::remove_dir_all(&home);
    }

    /// A link at the extras name is replaced even when its target already holds the wanted
    /// state, and a dangling link does not survive `set(home, false)`: either left standing
    /// would let the target flip the switch against the call.
    #[cfg(unix)]
    #[test]
    fn set_replaces_a_link_at_the_extras_name() {
        let home = std::env::temp_dir().join(format!("horizon-no-ai-link-{}", std::process::id()));
        let _ = fs::remove_dir_all(&home);
        fs::create_dir_all(&home).unwrap();
        fs::write(home.join("outside"), "fps:true\nnoAi:true\n").unwrap();
        std::os::unix::fs::symlink(home.join("outside"), home.join(FILE)).unwrap();
        set(&home, true).unwrap();
        let meta = fs::symlink_metadata(home.join(FILE)).unwrap();
        assert!(meta.is_file(), "canonical link replaced, not left standing");
        assert_eq!(
            fs::read_to_string(home.join(FILE)).unwrap(),
            "fps:true\nnoAi:true\n"
        );
        fs::remove_file(home.join(FILE)).unwrap();
        std::os::unix::fs::symlink(home.join("missing"), home.join(FILE)).unwrap();
        set(&home, false).unwrap();
        let meta = fs::symlink_metadata(home.join(FILE)).unwrap();
        assert!(meta.is_file(), "dangling link replaced, not left standing");
        assert!(!is_on(&home));
        assert!(!home.join("missing").exists(), "target never created");
        let _ = fs::remove_dir_all(&home);
    }

    /// A hard link at the extras name is broken even when the content
    /// already canonically holds the wanted state: the no-write skip
    /// would otherwise leave the alias standing, and a later in-place
    /// write through the other name would flip the switch back against
    /// the `set` call — the same hazard the symbolic-link replacement
    /// above exists for, with no link to see.
    #[cfg(unix)]
    #[test]
    fn set_breaks_a_hard_link_at_the_extras_name() {
        use std::os::unix::fs::MetadataExt;
        let home =
            std::env::temp_dir().join(format!("horizon-no-ai-hardlink-{}", std::process::id()));
        let _ = fs::remove_dir_all(&home);
        fs::create_dir_all(&home).unwrap();
        for (on, canonical, flipped) in [
            (true, "fps:true\nnoAi:true\n", "noAi:false\n"),
            (false, "fps:true\nnoAi:false\n", "noAi:true\n"),
        ] {
            let _ = fs::remove_file(home.join("alias"));
            fs::write(home.join(FILE), canonical).unwrap();
            fs::hard_link(home.join(FILE), home.join("alias")).unwrap();
            set(&home, on).unwrap();
            assert_ne!(
                fs::symlink_metadata(home.join(FILE)).unwrap().ino(),
                fs::symlink_metadata(home.join("alias")).unwrap().ino(),
                "canonical hard link broken, not left standing"
            );
            // The alias keeps the old bytes and can no longer flip the switch.
            assert_eq!(fs::read_to_string(home.join("alias")).unwrap(), canonical);
            fs::write(home.join("alias"), flipped).unwrap();
            assert_eq!(is_on(&home), on);
            assert_eq!(fs::read_to_string(home.join(FILE)).unwrap(), canonical);
        }
        let _ = fs::remove_dir_all(&home);
    }

    #[test]
    fn gate_fails_closed_and_command_persists() {
        let home = std::env::temp_dir().join(format!("horizon-no-ai-cmd-{}", std::process::id()));
        let _ = fs::remove_dir_all(&home);
        fs::create_dir_all(&home).unwrap();
        assert!(gate(&home).is_ok());
        assert!(command(&home, "").contains("off"));
        assert!(command(&home, "ON").contains("on"));
        assert!(is_on(&home));
        assert_eq!(gate(&home), Err(REFUSAL.to_string()));
        assert!(command(&home, "bogus").starts_with("Usage:"));
        assert!(is_on(&home), "usage error changes nothing");
        assert!(command(&home, "off now").starts_with("Usage:"));
        assert!(is_on(&home));
        assert!(command(&home, "off").contains("off"));
        assert!(gate(&home).is_ok());
        // `true`/`false` verbs, and the refusal names the console command that
        // flips the switch (velors has no launcher settings to point at).
        assert!(command(&home, "true").contains("noai off"));
        assert!(is_on(&home));
        assert!(command(&home, "false").contains("off"));
        assert!(gate(&home).is_ok());
        // A typo'd value fails the gate closed and reports unknown, never "off";
        // `noai off` repairs the line through set/with.
        fs::write(home.join(FILE), "noAi:ture\n").unwrap();
        assert!(gate(&home).unwrap_err().contains("cannot read"));
        assert!(command(&home, "status").contains("unknown"));
        assert!(command(&home, "off").contains("off"));
        assert!(gate(&home).is_ok());
        // A true line beside a malformed one is still on (Horizon any-true):
        // is_on/check must not fail open just because of the typo, and
        // read/gate/status must report the proven-on switch as on — not
        // "unknown / cannot read" — in either line order. A malformed line
        // beside only a false one stays unknown (no guessing it as off).
        for text in ["noAi:true\nnoAi:ture\n", "noAi:ture\nnoAi:true\n"] {
            fs::write(home.join(FILE), text).unwrap();
            assert!(is_on(&home));
            assert_eq!(check(&home), Err(REFUSAL));
            assert_eq!(read(&home).unwrap(), true);
            assert_eq!(gate(&home), Err(REFUSAL.to_string()));
            assert!(command(&home, "status").contains("No AI is on"));
        }
        fs::write(home.join(FILE), "noAi:false\nnoAi:ture\n").unwrap();
        assert!(read(&home).is_err());
        assert!(command(&home, "status").contains("unknown"));
        assert!(command(&home, "off").contains("off"));
        assert!(gate(&home).is_ok());
        // A lone-CR extras file reports on, and `noai off` repairs it in place.
        fs::write(home.join(FILE), "fps:true\rnoAi:true\r").unwrap();
        assert!(is_on(&home));
        assert!(command(&home, "status").contains("No AI is on"));
        assert!(command(&home, "off").contains("off"));
        assert_eq!(
            fs::read_to_string(home.join(FILE)).unwrap(),
            "fps:true\rnoAi:false\r"
        );
        assert!(gate(&home).is_ok());
        // Unreadable extras (a directory at its name) fails the gate closed.
        fs::remove_file(home.join(FILE)).unwrap();
        fs::create_dir(home.join(FILE)).unwrap();
        assert!(gate(&home).unwrap_err().contains("cannot read"));
        assert!(command(&home, "status").contains("unknown"));
        let _ = fs::remove_dir_all(&home);
    }

    /// A hand-edited extras file in BOM'd UTF-16 (Windows Notepad) reads as
    /// the switch it plainly states, and `set` rewrites it as UTF-8 keeping
    /// the other settings; a truncated UTF-16 file fails closed.
    #[test]
    fn utf16_extras_read_and_are_rewritten_as_utf8() {
        let home = std::env::temp_dir().join(format!("horizon-no-ai-utf16-{}", std::process::id()));
        let _ = fs::remove_dir_all(&home);
        fs::create_dir_all(&home).unwrap();
        let utf16 = |text: &str, big_endian: bool| {
            let mut bytes = if big_endian { vec![0xFE, 0xFF] } else { vec![0xFF, 0xFE] };
            for unit in text.encode_utf16() {
                bytes.extend(if big_endian { unit.to_be_bytes() } else { unit.to_le_bytes() });
            }
            bytes
        };
        fs::write(home.join(FILE), utf16("fps:true\r\nnoAi:true\r\n", false)).unwrap();
        assert!(is_on(&home));
        assert!(command(&home, "status").contains("No AI is on"));
        // Already on, but the encoding is canonicalised back to UTF-8.
        assert!(command(&home, "on").contains("No AI is on"));
        assert_eq!(
            fs::read_to_string(home.join(FILE)).unwrap(),
            "fps:true\r\nnoAi:true\r\n"
        );
        fs::write(home.join(FILE), utf16("noAi:false\n", true)).unwrap();
        assert!(gate(&home).is_ok());
        assert!(command(&home, "off").contains("off"));
        assert_eq!(fs::read_to_string(home.join(FILE)).unwrap(), "noAi:false\n");
        // Truncated UTF-16 and a UTF-32 BOM are unknown, never guessed off.
        fs::write(home.join(FILE), [0xFF, 0xFE, b'n']).unwrap();
        assert!(read(&home).is_err());
        assert!(command(&home, "status").contains("unknown"));
        fs::write(home.join(FILE), [0xFF, 0xFE, 0, 0]).unwrap();
        assert!(read(&home).is_err());
        // BOM-less UTF-16 is not guessed at as off either: its NUL bytes
        // are valid UTF-8, but no text extras file contains a NUL, and
        // the big-endian form's `noAi` line would otherwise scan as
        // absent. A plain NUL in a UTF-8 file is the same refusal.
        for big_endian in [false, true] {
            let bomless: Vec<u8> = "noAi:true\n"
                .encode_utf16()
                .flat_map(|unit| {
                    if big_endian {
                        unit.to_be_bytes()
                    } else {
                        unit.to_le_bytes()
                    }
                })
                .collect();
            fs::write(home.join(FILE), bomless).unwrap();
            assert!(read(&home).is_err());
            assert!(gate(&home).unwrap_err().contains("cannot read"));
            assert!(command(&home, "status").contains("unknown"));
        }
        fs::write(home.join(FILE), "fps:true\nnoAi:true\0\n").unwrap();
        assert!(read(&home).is_err());
        let _ = fs::remove_dir_all(&home);
    }

    /// An oversized extras file fails closed instead of being read whole
    /// into memory (or guessed at), and `set` leaves it untouched; a file
    /// exactly at the bound still reads, and an update that would cross
    /// the bound is refused untouched instead of writing an unreadable file.
    #[test]
    fn oversized_extras_fail_closed_and_are_left_untouched() {
        let home = std::env::temp_dir().join(format!("horizon-no-ai-big-{}", std::process::id()));
        let _ = fs::remove_dir_all(&home);
        fs::create_dir_all(&home).unwrap();
        fs::write(home.join(FILE), vec![b'a'; MAX_BYTES as usize]).unwrap();
        assert_eq!(read(&home).unwrap(), false);
        // Turning it on there must refuse rather than write past the read
        // bound: the written file would be unreadable, and `set` could not
        // repair it either (its own first step is the bounded read).
        assert!(command(&home, "on").contains("unchanged"));
        assert_eq!(
            fs::read(home.join(FILE)).unwrap(),
            vec![b'a'; MAX_BYTES as usize]
        );
        assert_eq!(read(&home).unwrap(), false);
        assert!(command(&home, "status").contains("off"));
        let mut oversized = vec![b'a'; MAX_BYTES as usize];
        oversized.extend_from_slice(b"\nnoAi:true\n");
        fs::write(home.join(FILE), &oversized).unwrap();
        assert!(read(&home).is_err());
        assert!(command(&home, "status").contains("unknown"));
        assert!(command(&home, "off").contains("unchanged"));
        assert_eq!(fs::read(home.join(FILE)).unwrap(), oversized);
        let _ = fs::remove_dir_all(&home);
    }

    /// A malformed `noAi` line is echoed truncated in the error, not whole:
    /// Debug-escaping a long line of control bytes would otherwise turn the
    /// bounded read into a multi-megabyte console flood on `noai status`.
    #[test]
    fn malformed_value_error_echoes_only_the_line_head() {
        let home = std::env::temp_dir().join(format!("horizon-no-ai-echo-{}", std::process::id()));
        let _ = fs::remove_dir_all(&home);
        fs::create_dir_all(&home).unwrap();
        let mut text = String::from("noAi:");
        text.push_str(&"\u{1}".repeat(10_000));
        text.push('\n');
        fs::write(home.join(FILE), &text).unwrap();
        let error = read(&home).unwrap_err().to_string();
        assert!(error.contains("unrecognised noAi value"), "{error}");
        assert!(error.contains('\u{2026}'), "{error}");
        assert!(error.len() < 600, "error echoes {} bytes", error.len());
        assert!(command(&home, "status").len() < 800);
        let _ = fs::remove_dir_all(&home);
    }

    /// Regression: an invisible format character in or around the console
    /// verb (a ZWNJ or right-to-left mark from a Persian keyboard or
    /// pasted text) made `noai on` a usage error and left the switch
    /// unflipped, even though the file reader strips the same characters
    /// around the key. The verb now reads through them, a word of nothing
    /// but them is not an extra argument, and a genuinely different word
    /// is still a usage error that changes nothing.
    #[test]
    fn command_verb_ignores_invisible_format_characters() {
        let home = std::env::temp_dir().join(format!("horizon-no-ai-verb-{}", std::process::id()));
        let _ = fs::remove_dir_all(&home);
        fs::create_dir_all(&home).unwrap();
        assert!(command(&home, "\u{200c}on").contains("No AI is on"));
        assert!(is_on(&home));
        assert!(command(&home, "status\u{200f}").contains("No AI is on"));
        assert!(command(&home, "o\u{200c}ff").contains("off"));
        assert!(!is_on(&home));
        assert!(command(&home, "on \u{200c}").contains("No AI is on"));
        assert!(is_on(&home));
        assert!(command(&home, "\u{feff} off").contains("off"));
        assert!(!is_on(&home));
        // Invisible-only args are bare `noai`: report, change nothing.
        assert!(command(&home, "\u{200c}").contains("off"));
        // Control characters in or around the verb likewise do not hide it.
        assert!(command(&home, "\u{1}on").contains("No AI is on"));
        assert!(command(&home, "o\u{7f}ff").contains("off"));
        assert!(command(&home, "\u{1}").contains("off"));
        // A different letter sequence is still usage, invisibles or not.
        for args in ["o\u{200c}nx", "on\u{200c}off", "on off"] {
            assert!(command(&home, args).starts_with("Usage:"), "{args:?}");
            assert!(!is_on(&home), "{args:?} changes nothing");
        }
        let _ = fs::remove_dir_all(&home);
    }
}
