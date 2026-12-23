//! Resource identifiers that can safely name a world's level folders.
//!
//! This is the folder-safety layer over [`Identifier`], not a second
//! identifier parser: the character sets are `Identifier`'s alone
//! (`[a-z0-9_.-]` in the namespace, plus `/` in the path), and this module
//! only adds what naming a folder needs on top. Vanilla `Identifier` still
//! accepts a namespace of `.` and paths such as `..`, `/abs`, `a//b` or
//! `a/../b`; none of those may become a folder, because a level's folder
//! must stay inside the world's `dimensions` folder
//! (`LevelStorageAccess.getDimensionPath`, which resolves the id against
//! that folder). Bedrock's three built-in dimensions need no such check;
//! this guards custom/multi-world level ids before they name storage.
//!
//! Unlike `Identifier::parse` (and `LevelKey::parse`), a bare id with no
//! namespace is refused here rather than read as `minecraft`'s: a caller
//! holding a possibly-bare id normalizes it through those first, then
//! checks the full `namespace:path` here. The surface is Horizon's
//! (`valid_level_namespace`/`valid_level_path`/`valid_level_id`, the id
//! check composed from the other two), harmonized with the Bedrock
//! folder rules in `safe_segment` and the `dimension_path`/
//! `is_windows_device_name` owners below.
//!
//! Bedrock status: the duplicate unchecked `dimension_path` in vendored
//! `horizon-world` datafix (`world_upgrader`) is deleted, but that adapter
//! delegates here only under `#[cfg(test)]` (bare ids normalized to
//! `minecraft:` at the caller, unsafe ids naming the sentinel folder); its
//! production arm names that sentinel for every id, so no vendored
//! production path reaches `dimension_path` here either. This module is
//! still the one folder-safety owner, and `valid_level_id` also has its
//! `#[cfg(test)]` consumer in worldgen overrides. In the shipped server,
//! `src/persistence.rs::safe_component`
//! (the sanitizer behind `config::world_dir`'s level-name folder and player
//! file names) delegates its Windows device-name check to
//! [`is_windows_device_name`] here; its hand-rolled duplicate, which missed
//! the zero-numbered `COM0`/`LPT0` ports, is deleted, so those names are now
//! prefixed like every other reserved name instead of naming a folder/file
//! Windows cannot create. The server's stale-tmp cleanup, snapshot
//! recovery and structure-mob restore likewise name that folder through
//! `config::world_dir` now; their raw `worlds/<level_name>` joins, which
//! bypassed the sanitizer (and this table) on a direct field write, are
//! deleted, so every shipped world-folder path is the one sanitized
//! component. The snapshot writer in the same file
//! (`write_snapshot_set_bytes`, reached from `src/server.rs`'s save path)
//! likewise delegates its reserved-stem rejection here; its second
//! hand-rolled copy, which explicitly exempted `COM0`/`LPT0` and missed
//! `CONIN$`/`CONOUT$`, the superscript ports and space-padded stems
//! (`con .txt`, ` con.txt`), is deleted, so such a member name is now
//! refused before any file of the set is written instead of tearing
//! the set on Windows.
//! `dimension_path`/`valid_level_id` themselves still
//! have no `src/` caller: Bedrock's three built-in dimensions use fixed
//! storage and no custom/multi-world level id is accepted from `src/` yet, so
//! that half guards no shipped path until custom level registration (or a
//! datafix/world-import entry point) routes folder naming through here;
//! both are therefore absent in production and public only under
//! `test`/`test-support`, compile-enforced (see the audit below).
//!
//! Visibility audit (grep of `src/`, `crates/`, `tests/`, `examples/`):
//! `is_windows_device_name` (shipped `src/persistence.rs`) and
//! `valid_level_namespace` (`horizon-items` datapack discovery, reached
//! from `src/config.rs`) have production callers and stay `pub`.
//! `valid_level_path` had no caller outside this module -- only
//! `valid_level_id`'s composition and this file's tests -- so it is
//! private and compiled only with that caller, compile-enforced.
//! `valid_level_id`'s only external consumer
//! is `#[cfg(test)]` in `horizon-world`'s worldgen overrides, and
//! `dimension_path`'s only caller was vendored `horizon-world` datafix
//! (`world_upgrader`, reached from that crate's `optimize-world`
//! binary, not from `src/`). Both are now absent in production (a
//! `pub(crate)` stub would be dead code: nothing in this crate calls
//! them either) and public only under `test`/`test-support`,
//! compile-enforced:
//! `horizon-world` wires the `horizon-core/test-support`
//! dev-dependency, so its tests keep the real surfaces, while the
//! vendored datafix adapter's production arm names the sentinel
//! folder (no level folder at all) instead of delegating here. A
//! shipped custom-level entry point must re-promote these surfaces
//! deliberately when it routes folder naming through them.

use crate::identifier::Identifier;
#[cfg(any(test, feature = "test-support"))]
use std::path::{Path, PathBuf};

/// Whether one `/`-separated segment is a safe folder name on every
/// platform velors ships (Android/Linux/Windows exe): it names something
/// and is neither `.` nor `..`; it fits one folder name (255 bytes, the
/// ext4/NTFS component limit — the charset is ASCII, so bytes are
/// chars); it does not end in `.`, which Windows silently strips, so
/// `a.` and `a` would name the same folder and two levels would share
/// storage; and its stem before any `.` is not a Windows device name
/// (`con`, `aux.txt`, `com0`–`com9`, `lpt0`–`lpt9`), which cannot be
/// created as a folder there at all. It runs before the charset
/// check in `valid_level_namespace`, so it must stay panic-free on
/// arbitrary text; a segment outside the charset is refused by
/// that check whatever this returns, and within the charset
/// lowercase-only device names suffice.
fn safe_segment(segment: &str) -> bool {
    if matches!(segment, "" | "." | "..")
        || segment.len() > 255
        || segment.ends_with('.')
    {
        return false;
    }
    // Within the known-valid charset there is no separator, space,
    // `:` or `$`, so the segment is its own final component and its
    // stem before any `.` is the whole device judgement (outside
    // that charset this bounded head judgement can only refuse
    // early or defer to the charset check, never admit): consulting
    // the shared table directly skips `is_windows_device_name`'s path-resolution
    // scan, which could only rediscover this same stem. That charset
    // also admits no superscript, so no stem longer than four bytes
    // (`com9`/`lpt9`) can be a device here: scanning only the first
    // five bytes keeps the judgement -- a `.` inside them ends the
    // stem exactly, and no `.` there means a stem of five bytes or
    // more, never a device -- without walking a long segment to its
    // end just to rediscover its length class. The head is floored
    // to a char boundary, never widened to the whole segment when
    // the fifth byte splits a multi-byte char (`aaaaé…`): that
    // fallback walked the segment (up to the 255-byte cap) looking
    // for a `.` the bounded head already proves absent from the
    // only bytes that can end a device stem. Flooring can only
    // refuse early outside the charset (`com1é`, whose stem the
    // charset refuses anyway); a `.` ending a device stem of four
    // bytes or fewer stays inside the floored head (`con.é…`), and
    // within the ASCII charset the head is never floored at all.
    let mut head_end = segment.len().min(5);
    while !segment.is_char_boundary(head_end) {
        head_end -= 1;
    }
    let head = &segment[..head_end];
    !is_windows_device_stem(head.split('.').next().unwrap_or(head))
}

/// Whether `stem` (already cut at any `.`/`:` and space-trimmed by
/// the caller) is a Windows device name: `con`, `prn`, `aux`, `nul`,
/// `conin$`, `conout$`, `clock$`, `com0`–`com9`, `lpt0`–`lpt9` and
/// the superscript `com¹`–`com³`/`lpt¹`–`lpt³`, in any ASCII case.
/// The one owner of that table, shared by `safe_segment` above and
/// `is_windows_device_name` below. Dispatched on the stem's byte
/// length first -- each length admits at most two spellings -- so an
/// ordinary stem (`minecraft`, `console`) is refused by its length
/// alone instead of being compared against every name in the table.
fn is_windows_device_stem(stem: &str) -> bool {
    match stem.len() {
        3 => ["con", "prn", "aux", "nul"]
            .iter()
            .any(|name| stem.eq_ignore_ascii_case(name)),
        4 => {
            stem.is_ascii()
                && (stem[..3].eq_ignore_ascii_case("com")
                    || stem[..3].eq_ignore_ascii_case("lpt"))
                && stem.as_bytes()[3].is_ascii_digit()
        }
        // `com`/`lpt` plus a two-byte superscript digit.
        5 => {
            stem.get(..3).is_some_and(|prefix| {
                prefix.eq_ignore_ascii_case("com") || prefix.eq_ignore_ascii_case("lpt")
            }) && matches!(stem.get(3..), Some("¹" | "²" | "³"))
        }
        6 => stem.eq_ignore_ascii_case("conin$") || stem.eq_ignore_ascii_case("clock$"),
        7 => stem.eq_ignore_ascii_case("conout$"),
        _ => false,
    }
}

/// Whether one path component vanishes or cancels under Windows'
/// trailing dot/space stripping, judged by its alternate-data-stream
/// host (the text before any `:`): `Some(true)` for exactly `..`
/// (space-padded or not), which cancels the component before it;
/// `Some(false)` for any other non-empty dots/spaces-only host
/// (`...`, `. `, `   `), which vanishes and names the folder before
/// it; `None` for an ordinary component. An ADS suffix does not
/// rescue either spelling -- `con/...:stream` still names the `con`
/// folder (with a stream) and `con/foo/..:stream` still cancels
/// `foo` back onto it, just as `con:stream` still names the device
/// -- so the host, not the whole component, is classified. Only the
/// dots/spaces prefix is scanned: the first other byte decides (a
/// `:` ends a vanishing/cancelling host, anything else -- the `t` of
/// `.txt:stream`, the `c` of `con:stream` -- is ordinary), so an
/// ordinary component is refused at its first byte and a long
/// extension or stream name is never walked for this judgement.
/// The scan records the first and last dot as it goes, so the
/// classification needs no second walk to trim the host's space
/// padding: the host holds only dots/spaces, so its space-trimmed
/// form is exactly `..` precisely when those two dots are adjacent
/// (no dot before the first, after the last, or between them, and
/// everything else padding), however long that padding runs.
fn vanishing_or_cancelling(part: &str) -> Option<bool> {
    let bytes = part.as_bytes();
    let mut host_end = 0;
    let mut first_dot = usize::MAX;
    let mut last_dot = 0;
    while host_end < bytes.len() && matches!(bytes[host_end], b' ' | b'.') {
        if bytes[host_end] == b'.' {
            first_dot = first_dot.min(host_end);
            last_dot = host_end;
        }
        host_end += 1;
    }
    if host_end == 0 || (host_end < bytes.len() && bytes[host_end] != b':') {
        return None;
    }
    Some(first_dot != usize::MAX && last_dot == first_dot + 1)
}

/// Whether the final component of `component` -- one component, or a
/// Windows path spelling judged by the component it resolves to
/// (`dir/con.txt`, `con/`, `dir/con/.`, spellings whose final
/// component is only dots/spaces Windows strips from a last
/// component, such as `con/...` or `con/. `, and spellings whose
/// trailing `..` cancels a child back onto the folder itself, such
/// as `con/foo/..` or `con/foo/../...`, which likewise name the
/// folder itself -- but not `con/..`, which names the parent, nor
/// `con/foo/../..`, which names the folder holding it; an
/// alternate-data-stream suffix on that final component changes
/// neither, so `con/...:stream` and `con/foo/..:stream` name the
/// folder itself too, while `con/..:stream` names its parent),
/// including a
/// drive-relative spelling
/// (`c:con.txt`, where the single letter before `:` is a drive, not an
/// alternate-data-stream host; leading spaces Windows strips do not
/// hide that drive either, so ` c:con.txt` is the same spelling) --
/// has a stem (before any `.`, or before
/// the `:` that opens an alternate data stream) that is a Windows device
/// name — `con`, `prn`, `aux`, `nul`, `conin$`, `conout$`, `clock$`
/// (the system-clock device MSDN lists as reserved on Windows NT,
/// beside the console pair), `com0`–`com9`,
/// `lpt0`–`lpt9` and the superscript `com¹`–`com³`/`lpt¹`–`lpt³`, in any
/// ASCII case, with or without an extension (`aux.txt`) — which cannot be
/// created as a file or folder on Windows at all: an ADS suffix does not
/// rescue it either (`con:foo`, `aux.txt:stream` and `nul::$DATA` still
/// resolve to the device, not to a file with a stream). Spaces around
/// the stem count for nothing there either: trailing ones (`con .txt`
/// still names the console) and leading ones, which Windows likewise
/// strips when a name is created (` con.txt` is stored as `con.txt`,
/// the device), so both are trimmed before the table is consulted. Only
/// the component the spelling resolves to can be a device, so a device
/// word that stays intermediate (`con/foo.txt`) is not flagged here --
/// path safety for intermediates stays with the caller's separator
/// checks -- and a
/// multi-letter ADS host (`file.txt:con`, `ab:con`) stays ordinary.
/// The table itself lives in `is_windows_device_stem` above, shared
/// with `safe_segment` for level ids (already lowercase, and its
/// charset admits none of `$`/superscripts/spaces/`:`); this surface
/// serves the Bedrock server's `persistence::safe_component` for arbitrary
/// level/player names, whose hand-rolled copy missed the zero-numbered
/// ports.
pub fn is_windows_device_name(component: &str) -> bool {
    // Judge the component the spelling resolves to, scanning from
    // the end with no allocation: trailing separators name the
    // folder itself, not a child of it, so `con/` and `con\` still
    // name the console device the way Windows resolves them. A
    // component of only dots/spaces (`con/...`, `con/. `, `con/   `)
    // vanishes under Windows' trailing dot/space stripping, so the
    // spelling names the folder before it. Exactly `..`
    // (space-padded or not) is the parent instead: it cancels the
    // ordinary component before it, so `con/..` names the parent
    // and is not the device, while `con/foo/..` cancels `foo` and
    // names the device folder itself again (and a further `..`,
    // `con/foo/../..`, cancels that folder too). Both judgements
    // read the component's ADS host (`vanishing_or_cancelling`), so
    // a stream suffix on a vanishing/cancelling component -- final
    // or intermediate, as in `con/...:stream/foo/..` -- neither
    // keeps it alive as an ordinary component nor stops it
    // cancelling. The common case --
    // one ordinary final component -- breaks out of the scan at
    // once, so no component stack is ever built. That common case is
    // taken directly: the bounded last-separator search below finds
    // the final component, and an ordinary one is exactly what
    // the general scan below would resolve first, with nothing
    // cancelled yet. Only a final component that vanishes or cancels
    // (a dots/spaces-only ADS host) falls through to it, and its
    // classification is carried into that scan instead of being
    // recomputed there: the scan runs over the prefix before the
    // final component, so a long dots/spaces tail is walked once,
    // not once to classify it and again to step over it. Nothing at
    // all (an empty spelling, or only separators) names no
    // component, so it is refused before either scan. Locating that
    // final component is bounded the same way: a backward byte scan
    // of only the last 64 bytes finds the last separator for a short
    // spelling or a separator near the end -- the common case, with
    // no search setup paid -- and no separator there means the
    // final component runs at least 64 bytes, so the last separator
    // is instead found with std's memchr-backed single-char `rfind`
    // for each separator over an expanding tail window (512 bytes,
    // then fourfold), never walking a long final component byte by
    // byte and never scanning a huge prefix whole when that
    // component is only just past the scalar bound. The scalar
    // tail's start is a byte offset and may split a multi-byte
    // char, which is harmless there -- only bytes are scanned, and
    // a separator byte found is ASCII, so the index after it is a
    // char boundary; the window's start is floored to a char
    // boundary for its `str` slice, widening it by under four bytes
    // into a char none of whose bytes is a separator, so the last
    // separator found is the spelling's either way. Each window
    // searches only the bytes no earlier scan has proven
    // separator-free, so the proven tail is never rescanned for
    // either separator as the window expands.
    let bytes = component.as_bytes();
    let mut path_end = bytes.len();
    while path_end > 0 && matches!(bytes[path_end - 1], b'/' | b'\\') {
        path_end -= 1;
    }
    let path = &component[..path_end];
    let tail_start = path.len().saturating_sub(64);
    let final_start = match path.as_bytes()[tail_start..]
        .iter()
        .rposition(|b| matches!(b, b'/' | b'\\'))
    {
        Some(index) => tail_start + index + 1,
        None if tail_start == 0 => 0,
        None => {
            // Bytes from `clean_start` on are already proven
            // separator-free (the scalar tail, then each failed
            // window), so a window searches only before them
            // instead of rescanning that tail for both separators
            // on every expansion. `clean_start` is floored to a
            // char boundary for the `str` slice: the bytes it
            // widens over belong to one multi-byte char, none of
            // which is a separator, so the proven tail only grows.
            let mut clean_start = tail_start;
            while !path.is_char_boundary(clean_start) {
                clean_start -= 1;
            }
            let mut window = 512usize;
            loop {
                let mut start = path.len().saturating_sub(window);
                while !path.is_char_boundary(start) {
                    start -= 1;
                }
                let slice = &path[start..clean_start];
                // A backslash before the last slash cannot be the
                // last separator, so that search runs only after
                // it instead of rescanning the whole window.
                match slice.rfind('/') {
                    Some(slash) => {
                        break match slice[slash + 1..].rfind('\\') {
                            Some(backslash) => start + slash + 1 + backslash + 1,
                            None => start + slash + 1,
                        }
                    }
                    None => match slice.rfind('\\') {
                        Some(backslash) => break start + backslash + 1,
                        None if start == 0 => break 0,
                        None => {
                            clean_start = start;
                            window = window.saturating_mul(4);
                        }
                    },
                }
            }
        }
    };
    let final_part = &path[final_start..];
    if final_part.is_empty() {
        return false;
    }
    let (start, component) = match vanishing_or_cancelling(final_part) {
        None => (final_start, final_part),
        Some(cancels) => {
            let mut cancelled = usize::from(cancels);
            // The components before the final one; the byte before
            // it is the separator `final_start` stepped over.
            let prefix = if final_start > 0 {
                &path[..final_start - 1]
            } else {
                ""
            };
            let mut end = prefix.len();
            let mut resolved = None;
            for part in prefix.rsplit(['/', '\\']) {
                let start = end - part.len();
                end = start.saturating_sub(1);
                if part.is_empty() {
                    continue;
                }
                if let Some(cancels) = vanishing_or_cancelling(part) {
                    if cancels {
                        cancelled += 1;
                    }
                    continue;
                }
                if cancelled > 0 {
                    cancelled -= 1;
                    continue;
                }
                resolved = Some((start, part));
                break;
            }
            // No ordinary component survives (`..`, `con/..`, `...`):
            // the spelling names a current/parent folder, never a
            // device.
            let Some(resolved) = resolved else {
                return false;
            };
            resolved
        }
    };
    // A drive-relative spelling (`c:con.txt`, and likewise
    // `c:con/foo/..`, which resolves back onto that component) is
    // judged by what follows the drive; the same colon inside a
    // subfolder component (`dir/c:con.txt`) opens an alternate data
    // stream on `c` instead, so the prefix is stripped only when
    // the resolved component opens the whole spelling. Leading
    // spaces are stripped first for that opening component: they
    // are dropped when a name is created (see above), so
    // ` c:con.txt` is the drive-relative spelling, not an
    // alternate-data-stream host named ` c` -- checking the raw
    // first bytes read the space, missed the drive, and judged
    // the stem as `c`, letting the device through.
    let component = if start == 0 {
        component.trim_start_matches(' ')
    } else {
        component
    };
    let component = if start == 0
        && component.len() > 2
        && component.as_bytes()[0].is_ascii_alphabetic()
        && component.as_bytes()[1] == b':'
    {
        &component[2..]
    } else {
        component
    };
    // The stem ends at the first `.` or `:` (both ASCII, so the byte
    // index is a char boundary). No device stem is longer than
    // seven bytes, so only the first eight bytes past any leading
    // spaces need scanning for that end: a `.`/`:` inside them ends
    // the stem exactly, and eight bytes with none of `.`/`:`/space
    // are a stem of eight bytes or more, never a device, however
    // long the component runs on. A space inside those bytes is the
    // one ambiguous case (`con     .txt` still names the console,
    // `con     x.txt` does not), but it needs no scan to the
    // `.`/`:`: no device name contains a space, so the word before
    // that first space is the only possible stem -- if it is not a
    // device, the trimmed stem is either that word (spaces, then
    // `.`/`:`/end) or a longer stem with the space inside it,
    // neither a device; if it is a device, only the space run
    // after it decides, and the first byte past that run must be
    // the `.`/`:` (or the end). A long tail after an early space
    // (`my world...`, `con x...`) is therefore never walked. One
    // pass over the window records both the stem end and the first
    // space before it, instead of rescanning the window for each:
    // with a stem end the space is irrelevant, and without one the
    // recorded space is the window's first, exactly what the
    // space arm below judges.
    let bytes = component.as_bytes();
    let core_start = bytes.iter().position(|b| *b != b' ').unwrap_or(bytes.len());
    let window_end = component.len().min(core_start.saturating_add(8));
    let window = &bytes[core_start..window_end];
    let mut stem_len = None;
    let mut first_space = None;
    for (index, byte) in window.iter().enumerate() {
        match byte {
            b'.' | b':' => {
                stem_len = Some(index);
                break;
            }
            b' ' if first_space.is_none() => first_space = Some(index),
            _ => {}
        }
    }
    match (stem_len, first_space) {
        (Some(stem_len), _) => is_windows_device_stem(
            component[core_start..core_start + stem_len].trim_end_matches(' '),
        ),
        (None, _) if window_end == component.len() => {
            is_windows_device_stem(component[core_start..].trim_end_matches(' '))
        }
        (None, Some(word_len)) => {
            // The word before the first space (the window holds no
            // `.`/`:` in this arm, so it holds no stem end either).
            is_windows_device_stem(&component[core_start..core_start + word_len])
                && match bytes[core_start + word_len..].iter().position(|b| *b != b' ') {
                    None => true,
                    Some(offset) => matches!(bytes[core_start + word_len + offset], b'.' | b':'),
                }
        }
        (None, None) => false,
    }
}

/// Whether `namespace` is a resource location namespace (`[a-z0-9_.-]`,
/// `Identifier`'s charset) that is also one safe folder name (see
/// `safe_segment`): not empty, not `.` or `..`, no trailing `.`, within
/// one folder name, and no Windows device name. Horizon's
/// `valid_level_namespace`, harmonized with the Bedrock folder rules
/// above; `horizon-items`' `content_namespaces` (`decode_namespaces`
/// and the `datapack_namespaces` directory scan) delegates here (its
/// hand-spelled duplicate is deleted), so datapack namespace
/// discovery -- read at startup and on `/reload` via `src/config.rs`,
/// and by the tag/recipe loaders -- drops a namespace that cannot name
/// one folder under `data/` through this check.
pub fn valid_level_namespace(namespace: &str) -> bool {
    // `safe_segment` first: it is bounded (length, last byte, first
    // five bytes) and panic-free on arbitrary text -- its head slice
    // is floored to a char boundary and the stem table guards its
    // slices -- so a long, device-named or
    // trailing-dot namespace is refused without scanning its whole
    // length for the charset, which only a namespace that can name
    // a folder ever pays for. The conjunction is unchanged.
    safe_segment(namespace) && Identifier::is_valid_namespace(namespace)
}

/// Whether `path` is a resource location path (`[a-z0-9_.-/]`) a level
/// can be stored under: every `/`-separated segment is a safe folder
/// name, so no empty segment (a leading, trailing or doubled `/`) and
/// no `.` or `..`. Horizon's `valid_level_path` composition unchanged,
/// over the harmonized segment check. Private, and compiled only
/// under `test`/`test-support` with its sole caller: no caller
/// outside this module (grep of `src/`/`crates/`/`tests/`/
/// `examples/`), only [`valid_level_id`]'s composition and this
/// file's tests, so the demotion is compile-enforced rather than a
/// comment.
#[cfg(any(test, feature = "test-support"))]
fn valid_level_path(path: &str) -> bool {
    !path.is_empty() && path.split('/').all(valid_level_namespace)
}

/// Whether `id` (`namespace:path`) names a level whose folder stays inside
/// the world's `dimensions` folder: a valid identifier whose namespace is
/// one safe folder name and whose every path segment is one too, so no
/// empty segment (a leading, trailing or doubled `/`), no `.` or `..`,
/// and no segment a shipped filesystem cannot create or would alias
/// onto another level's folder (see `safe_segment`). Horizon's
/// composition (`valid_level_namespace` + `valid_level_path` over the
/// first `:`); a second `:` lands in a path segment, whose charset
/// refuses it, and a bare id has no `:` to split on. Absent in
/// production, public only under `test`/`test-support`: its only
/// external consumer is a `horizon-world` test (see the module audit).
#[cfg(any(test, feature = "test-support"))]
pub fn valid_level_id(id: &str) -> bool {
    id.split_once(':').is_some_and(|(namespace, path)| {
        valid_level_namespace(namespace) && valid_level_path(path)
    })
}

/// `LevelStorageAccess.getDimensionPath`: the level folder for `id` under
/// `base`, `dimensions/<namespace>/<path segments>`, or `None` when `id`
/// is not a safe level id (see `valid_level_id`). There is deliberately
/// no fallback folder: an unsafe id names no storage, and the caller must
/// skip or refuse that level rather than write somewhere else. Segments
/// are joined one at a time, never as one unchecked path, so no segment
/// can replace or climb out of the folder built so far. Absent in
/// production, public only under `test`/`test-support`: no shipped
/// `src/` path names a custom level folder yet (see the module audit).
#[cfg(any(test, feature = "test-support"))]
pub fn dimension_path(base: &Path, id: &str) -> Option<PathBuf> {
    if !valid_level_id(id) {
        return None;
    }
    let (namespace, path) = id.split_once(':')?;
    let mut folder = base.join("dimensions").join(namespace);
    for segment in path.split('/') {
        folder.push(segment);
    }
    Some(folder)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dimension_path_joins_namespace_and_each_segment_under_dimensions() {
        let base = Path::new("world");
        assert_eq!(
            dimension_path(base, "minecraft:overworld"),
            Some(base.join("dimensions").join("minecraft").join("overworld"))
        );
        assert_eq!(
            dimension_path(base, "my_mod.2:deep/pocket-1.x"),
            Some(
                base.join("dimensions")
                    .join("my_mod.2")
                    .join("deep")
                    .join("pocket-1.x")
            )
        );
    }

    #[test]
    fn builtin_dimensions_name_their_folders_and_case_aliases_do_not() {
        let base = Path::new("world");
        for (id, folder) in [
            ("minecraft:overworld", "overworld"),
            ("minecraft:the_nether", "the_nether"),
            ("minecraft:the_end", "the_end"),
        ] {
            assert!(valid_level_id(id), "{id}");
            assert_eq!(
                dimension_path(base, id),
                Some(base.join("dimensions").join("minecraft").join(folder)),
                "{id}"
            );
        }
        // Ids are lowercase-only, so a case variant scanned off a
        // case-insensitive filesystem can never alias a built-in folder.
        for id in ["Minecraft:overworld", "minecraft:Overworld", "MINECRAFT:THE_END"] {
            assert!(!valid_level_id(id), "{id}");
            assert_eq!(dimension_path(base, id), None, "{id}");
        }
    }

    #[test]
    fn unsafe_ids_name_no_folder() {
        let base = Path::new("world");
        for id in [
            "test:../minecraft/overworld",
            "test:/abs",
            "test:a//b",
            "test:trailing/",
            "pocket",
            // Windows would strip the trailing dot and alias `a`'s folder.
            "test:a.",
            "test:a./b",
            "a.:pocket",
            // Windows device names, with or without an extension.
            "con:pocket",
            "test:aux",
            "test:nul.txt",
            "test:com1",
            "test:deep/lpt9.x",
            // The zero-numbered ports are reserved on Windows too.
            "com0:pocket",
            "test:lpt0",
            "test:deep/com0.txt",
        ] {
            assert!(!valid_level_id(id), "{id}");
            assert_eq!(dimension_path(base, id), None, "{id}");
        }
        // Near-misses stay valid: device-like stems and inner dots.
        for id in [
            "test:console",
            "test:com10",
            "test:com00",
            "test:lpt00",
            "test:com",
            "test:a.b/c",
        ] {
            assert!(valid_level_id(id), "{id}");
        }
    }

    #[test]
    fn windows_device_names_match_in_any_case_with_extension() {
        for name in [
            "CON",
            "PRN",
            "prn.txt",
            "con.txt",
            // Dots and spaces interleaved after the stem are all
            // stripped by Windows, so this still names the console.
            "con . .txt",
            "Aux",
            "NUL",
            "COM0",
            "com9",
            "Lpt0.txt",
            // Console input/output devices, superscript ports, and a
            // stem padded with spaces Windows strips.
            "CONIN$",
            "conout$.txt",
            // The system-clock device MSDN lists as reserved on
            // Windows NT, with extension, space padding and an
            // alternate-data-stream suffix like the console pair.
            "CLOCK$",
            "clock$.txt",
            "clock$ .txt",
            "clock$ :stream",
            "COM¹",
            "lpt³.txt",
            "con ",
            "con .txt",
            "COM1 .txt",
            "lpt² .txt",
            // An alternate-data-stream suffix does not rescue a device
            // stem: Windows still resolves these to the device.
            "con:foo",
            "aux.txt:stream",
            "nul::$DATA",
            "COM1 :x",
            "com¹ :stream",
            "lpt²:stream",
            "conin$:x",
            // Path spellings are judged by their final component: a
            // drive-relative prefix, a parent folder, a trailing
            // separator and a trailing `/.` all still name the device.
            "c:con.txt",
            "C:aux",
            "dir/con.txt",
            "dir\\lpt1",
            "con/",
            "con\\",
            "dir/con/.",
            "./nul.txt",
            // Leading ASCII spaces are stripped on creation too, so
            // these are stored under the device name itself.
            " con",
            "  aux.txt",
            " COM1 .txt",
            " lpt².txt",
            " conin$.txt",
            "dir/ con.txt",
            "c: con.txt",
            " con/",
            " con/.",
            // Leading spaces do not hide a drive-relative opening
            // either: stripped on creation, these are `c:con.txt`
            // and friends, not an ADS host named ` c`.
            " c:con.txt",
            "  C:aux",
            " c: con.txt",
            " c:con/foo/..",
            " c:con/...",
            // A final component of only dots/spaces vanishes under
            // Windows' trailing dot/space stripping, so these name
            // the device folder itself, like `dir/con/.` above.
            "con/...",
            "dir/con/. ",
            "con/ .",
            "con/   ",
            "con/./ ",
            "aux/. .",
            "c:con/...",
            "con\\...",
            // A trailing `..` cancels a child back onto the device
            // folder itself, through vanishing components and a
            // drive-relative opening alike, so these name the
            // device just as `con/.` does.
            "con/foo/..",
            "dir/con/foo/..",
            "c:con/foo/..",
            "con/foo/../...",
            "con/.../foo/..",
            "con/foo/bar/../..",
            "../con/foo/..",
            "aux.txt/foo/ .. ",
            // An ADS suffix does not rescue a vanishing or
            // cancelling final component either: its dots/spaces
            // host still vanishes/cancels, so these name the device
            // folder (with a stream) like `con/...`/`con/foo/..`.
            "con/...:stream",
            "con/.:stream",
            "dir/con/. :stream",
            "con/   :stream",
            "con/foo/..:stream",
            "con/foo/ .. :stream",
            "c:con/foo/..:stream",
            // The same host judgement applies to an intermediate
            // component the general scan walks past.
            "con/...:stream/...",
            "con/...:stream/foo/..",
            "con/foo/..:stream/...",
        ] {
            assert!(is_windows_device_name(name), "{name}");
        }
        // Near-misses and non-ASCII names are ordinary components; a
        // device word as the stream name is not the stem and stays
        // ordinary.
        for name in [
            "console",
            "com10",
            "com",
            "com⁴",
            "conin",
            "clock",
            "clock$1",
            "myclock$",
            "دنیای من",
            "éé",
            "file.txt:con",
            "console:foo",
            "dir/console.txt",
            // Only the final component resolves to a device; an
            // intermediate spelling, a multi-letter ADS host, a
            // non-letter drive prefix and a colon inside a subfolder
            // component stay ordinary here.
            "con/foo.txt",
            "ab:con",
            "1:con",
            "dir/c:con.txt",
            // A space-padded opening that is no drive stays
            // ordinary: a multi-letter or non-letter host, a space
            // before the colon (an ADS host `c`), an ordinary name
            // after a real drive, and a colon component that does
            // not open the spelling (root- or dot-relative, so the
            // colon opens a stream on `c`).
            " ab:con",
            " 1:con",
            " c :con",
            " c:console.txt",
            "/c:con.txt",
            "./c:con.txt",
            "console/",
            "coé",
            "cóm1",
            "comé",
            // A leading space before an ordinary stem, or before a
            // leading dot Windows keeps, stays ordinary.
            " console.txt",
            " conin",
            " .con.txt",
            // `..` names the parent, not the device before it, and a
            // vanishing final component after an ordinary folder (or
            // with no folder at all) stays ordinary.
            "con/..",
            "dir/con/..",
            "con/ .. ",
            // One `..` too many cancels the device folder itself,
            // and a cancelled child over an ordinary folder (or an
            // alternate-data-stream host) stays ordinary.
            "con/foo/../..",
            "console/foo/..",
            "foo/con/..",
            "dir/c:con/foo/..",
            "con/../foo",
            "console/...",
            "...",
            "   ",
            // A cancelling ADS host names the parent, not the
            // device before it, and one cancellation too many
            // cancels the device folder itself; a dots-led host
            // with real text after the dots is an ordinary file in
            // the device folder, stream or not.
            "con/..:stream",
            "con/foo/../..:stream",
            "console/...:stream",
            "con/.txt:stream",
            "con/...txt:stream",
            "con/..txt:stream",
            "...:stream",
            "..:stream",
        ] {
            assert!(!is_windows_device_name(name), "{name}");
        }
    }

    #[test]
    fn namespace_and_path_checks_compose_the_id_check() {
        for namespace in ["minecraft", "my_mod.2", "a-b_c0"] {
            assert!(valid_level_namespace(namespace), "{namespace}");
        }
        for namespace in [
            "", ".", "..", "a.", "con", "prn", "com0", "nul.txt", "A", "a/b", "a:b", "é",
        ] {
            assert!(!valid_level_namespace(namespace), "{namespace}");
        }
        for path in ["overworld", "deep/pocket-1.x"] {
            assert!(valid_level_path(path), "{path}");
        }
        for path in ["", "/abs", "a//b", "trailing/", "..", "a/../b", "aux", "a:b"] {
            assert!(!valid_level_path(path), "{path}");
        }
        // A second colon is path text, and the segment charset refuses it.
        assert!(!valid_level_id("test:a:b"));
        assert!(!valid_level_id(":pocket"));
        assert!(!valid_level_id("test:"));
    }

    #[test]
    fn device_stem_length_classes_and_segment_fast_path_agree() {
        // The stem table dispatches on byte length (3/4/5/6/7), so
        // pin every class and its near-misses: a stem one byte off a
        // class, or in a class with the wrong spelling, is ordinary.
        for stem in [
            "con", "prn", "aux", "nul", // 3
            "com0", "com9", "lpt0", "lpt9", // 4
            "com¹", "com²", "lpt³", // 5 bytes: prefix + superscript
            "conin$", "clock$", // 6
            "conout$", // 7
        ] {
            assert!(is_windows_device_stem(stem), "{stem}");
            assert!(is_windows_device_name(stem), "{stem}");
        }
        for stem in [
            "co", "conx", "com", "lpt", // beside the 3/4 classes
            "comx", "lptx", "xom1", "có1", // in 4, wrong spelling
            "com⁴", "comé", "ab¹", "lptx¹", // in/beside 5, no superscript port
            "conin", "coninx", "clock", "clockx", "conout", "conoutx",
            "conin$x", "minecraft", "console", // 6/7/8+, ordinary
        ] {
            assert!(!is_windows_device_stem(stem), "{stem}");
            assert!(!is_windows_device_name(stem), "{stem}");
        }
        // `safe_segment` consults the stem table directly, skipping
        // path resolution on the strength of the namespace charset;
        // for every segment in that charset it must agree with the
        // general surface it bypasses.
        for segment in [
            "minecraft", "overworld", "my_mod.2", "console", "com10", "auxiliary",
            "pocket-1.x", "a-b_c0", "con", "prn", "aux", "nul", "aux.txt", "com0",
            "com9", "lpt0.txt", "con.txt", "nul.x", "deep", "the_nether",
        ] {
            assert_eq!(
                valid_level_namespace(segment),
                !is_windows_device_name(segment),
                "{segment}"
            );
        }
        // The ordinary-final-component fast path and the vanishing/
        // cancelling fallback judge the same spellings as before:
        // a device only counts when it is what the path resolves to.
        for (spelling, device) in [
            ("dir/con", true),
            ("dir/console", false),
            ("con/foo", false),
            ("con/foo/..", true),
            ("con/...", true),
            ("con/..", false),
            ("console/...", false),
            ("dir/aux.txt", true),
            ("c:con.txt", true),
            ("dir/c:con.txt", false),
        ] {
            assert_eq!(is_windows_device_name(spelling), device, "{spelling}");
        }
    }

    #[test]
    fn a_segment_longer_than_one_folder_name_is_refused() {
        let longest = "a".repeat(255);
        assert!(valid_level_id(&format!("test:{longest}")));
        let too_long = "a".repeat(256);
        assert!(!valid_level_id(&format!("test:{too_long}")));
        assert!(!valid_level_id(&format!("{too_long}:pocket")));
    }

    #[test]
    fn safe_segment_stem_scan_cap_keeps_long_segment_judgement() {
        // `safe_segment` scans only the first five bytes for the stem
        // (no device stem in this charset is longer than four), so
        // pin the boundary: a device word that continues past four
        // bytes, or is followed by more stem before any `.`, is an
        // ordinary long segment, while a device stem ended by `.`
        // within those bytes stays refused however long the rest is.
        for segment in [
            format!("con{}", "a".repeat(252)),
            format!("com1{}", "a".repeat(251)),
            format!("conx.{}", "a".repeat(250)),
            format!("com10.{}", "a".repeat(249)),
            "console".to_string(),
        ] {
            assert!(valid_level_namespace(&segment), "{segment}");
        }
        for segment in [
            format!("con.{}", "a".repeat(251)),
            format!("com1.{}", "a".repeat(250)),
            "con.txt".to_string(),
            "com1.txt".to_string(),
        ] {
            assert!(!valid_level_namespace(&segment), "{segment}");
        }
    }

    #[test]
    fn safe_segment_head_floored_to_char_boundary_keeps_judgement() {
        // The five-byte head is floored to a char boundary instead
        // of widening to the whole segment when the fifth byte
        // splits a multi-byte char, so the bounded scan stays
        // bounded on arbitrary text. A `.` ending a device stem
        // stays inside the floored head however long the multi-byte
        // tail runs, an ordinary multi-byte segment still defers to
        // the charset check, and a device word continued by a
        // multi-byte char is refused early -- outside the charset
        // either way, so `valid_level_namespace` is unchanged.
        for segment in [
            format!("con.{}", "é".repeat(100)),
            format!("aux.{}", "é".repeat(100)),
            format!("con.{}", "😀".repeat(50)),
            format!("com1{}", "é".repeat(100)),
        ] {
            assert!(!safe_segment(&segment), "{segment}");
            assert!(!valid_level_namespace(&segment), "{segment}");
        }
        for segment in [
            format!("aaaa{}", "é".repeat(125)),
            format!("aaaa{}", "😀".repeat(50)),
            "é".repeat(127),
        ] {
            assert!(safe_segment(&segment), "{segment}");
            assert!(!valid_level_namespace(&segment), "{segment}");
        }
        // Within the ASCII charset the head is never floored, so
        // the ordinary judgement is exactly as before.
        assert!(valid_level_namespace("console"));
        assert!(!valid_level_namespace("com1.txt"));
    }

    #[test]
    fn bounded_stem_and_namespace_checks_keep_long_name_judgement() {
        // `is_windows_device_name` scans only eight bytes past any
        // leading spaces for the stem end; an early space is judged
        // by the word before it and the space run after it, never by
        // walking the tail, so pin long ordinary names, a device
        // stem with a long extension, padded stems on both sides of
        // the window, and long tails after an early space (a device
        // word followed by more stem text, and an ordinary word
        // whose `.` only arrives after the long tail).
        for name in [
            format!("{}.txt", "a".repeat(200)),
            format!("dir/{}", "console".repeat(30)),
            format!("con{}x.txt", " ".repeat(20)),
            format!("con x{}", "a".repeat(200)),
            format!("my world.{}", "a".repeat(200)),
            format!("console {}", "a".repeat(200)),
            format!("lpt² x{}", "a".repeat(200)),
            format!("conout$x{}", "a".repeat(100)),
            // The eight-byte window ends inside a multi-byte char.
            "a\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}.txt".to_string(),
        ] {
            assert!(!is_windows_device_name(&name), "{name}");
        }
        for name in [
            format!("con.{}", "a".repeat(200)),
            format!("con{}.txt", " ".repeat(20)),
            format!("con{}", " ".repeat(200)),
            format!("conout${}.txt", " ".repeat(20)),
            format!("conout$ :{}", "a".repeat(200)),
            format!("{}con.txt", " ".repeat(20)),
            format!("dir/con:{}", "a".repeat(200)),
        ] {
            assert!(is_windows_device_name(&name), "{name}");
        }
        // `valid_level_namespace` runs the bounded folder check
        // before the charset scan, so arbitrary text must be
        // refused without panicking on a char boundary, and a long
        // valid namespace stays valid.
        for namespace in [
            "\u{e9}\u{e9}\u{e9}",
            "con\u{e9}",
            "c\u{f3}1",
            "con/foo",
            "con .txt",
            "CON",
            "Con.txt",
        ] {
            assert!(!valid_level_namespace(namespace), "{namespace}");
        }
        assert!(valid_level_namespace(&"a".repeat(255)));
        assert!(!valid_level_namespace(&"a".repeat(256)));
    }

    #[test]
    fn carried_final_classification_and_window_scan_keep_judgement() {
        // The final component's vanishing/cancelling classification
        // is carried into the prefix scan (the final component is
        // not rescanned there), and an empty or separators-only
        // spelling names no component at all; pin both, including a
        // drive-relative opening resolved through the prefix and a
        // long vanishing component in the middle of the spelling.
        for name in ["", "/", "///", r"\", r"\\"] {
            assert!(!is_windows_device_name(name), "{name}");
        }
        for name in [
            format!("con/{}", ".".repeat(200)),
            format!("aux/{}", " ".repeat(200)),
            format!("con/foo/..{}", " ".repeat(200)),
            format!("c:con/foo/..{}", " ".repeat(50)),
            format!("con/{}/foo/..", ".".repeat(200)),
        ] {
            assert!(is_windows_device_name(&name), "{name}");
        }
        for name in [
            format!("console/{}", ".".repeat(200)),
            format!("con/..{}", " ".repeat(200)),
        ] {
            assert!(!is_windows_device_name(&name), "{name}");
        }
        // The stem window is scanned once for both its stem end and
        // its first space: a stem end before any space judges the
        // stem alone, and a first space with the stem end at or
        // past the window's edge is judged by the word before it
        // and the space run after it.
        for name in [
            "con. x".to_string(),
            format!("con{}.txt", " ".repeat(5)),
            "conout$ .txt".to_string(),
        ] {
            assert!(is_windows_device_name(&name), "{name}");
        }
        for name in [
            "console. x".to_string(),
            "ab cd.efgh".to_string(),
            format!("con{}x.txt", " ".repeat(5)),
        ] {
            assert!(!is_windows_device_name(&name), "{name}");
        }
    }

    #[test]
    fn space_padded_cancelling_and_vanishing_components_keep_judgement() {
        // `vanishing_or_cancelling` classifies its dots/spaces host
        // in the scan itself, by whether the first and last dots
        // are adjacent, instead of rescanning the space padding to
        // trim it; pin that judgement with padding on both sides:
        // exactly two adjacent dots cancel, while one dot, three
        // dots, separated dots or a trailing extra dot vanish,
        // with an alternate-data-stream suffix or not.
        let pad = " ".repeat(200);
        for name in [
            format!("con/foo/{pad}..{pad}"),
            format!("con/foo/{pad}..{pad}:stream"),
            format!("con/{pad}...{pad}"),
            format!("con/{pad}.{pad}"),
            format!("con/{pad}. .{pad}"),
            format!("con/..{pad}."),
        ] {
            assert!(is_windows_device_name(&name), "{name}");
        }
        for name in [
            format!("con/{pad}..{pad}"),
            format!("con/{pad}..{pad}:stream"),
            format!("console/foo/{pad}..{pad}"),
            format!("con/foo/{pad}. .{pad}"),
            format!("con/foo/{pad}...{pad}"),
            format!("con/foo/..{pad}."),
        ] {
            assert!(!is_windows_device_name(&name), "{name}");
        }
    }

    #[test]
    fn long_final_component_separator_search_keeps_judgement() {
        // The last separator is found by a backward scan of only
        // the last 64 bytes, falling back to a memchr-backed search
        // over an expanding tail window when the final component
        // runs past that bound; pin the judgement on both sides of
        // each boundary -- a separator inside the scalar tail, a
        // final component past it with and without a separator, a
        // final component past the first 512-byte window, and
        // multi-byte text split by both the tail offset and the
        // window start. Each expanding window searches only the
        // bytes not already proven separator-free, and the
        // backslash search is bounded after the last slash, so
        // also pin a final component exactly at the 64/512-byte
        // bounds, mixed separators past the first window (the
        // later separator, whichever it is, decides), a
        // backslash-only spelling past that window, and a
        // multi-byte char split by the proven tail's start.
        for name in [
            format!("{}/con.txt", "a".repeat(200)),
            format!("{}\\aux.txt", "a".repeat(200)),
            format!("dir/con.{}", "a".repeat(200)),
            format!("con.{}", "a".repeat(200)),
            format!("{}/con.{}", "a".repeat(100), "b".repeat(600)),
            format!("con/{}", ".".repeat(200)),
            format!("dir/con.{}", "a".repeat(60)),
            format!("dir/con.{}", "a".repeat(61)),
            format!("dir/con.{}", "a".repeat(508)),
            format!("dir/con.{}", "a".repeat(509)),
            format!("dir/{}\\con.txt", "a".repeat(600)),
            format!("dir\\{}/con.txt", "a".repeat(600)),
            format!("dir\\con.{}", "a".repeat(600)),
            format!("dir/con.{}b{}", "😀".repeat(30), "b".repeat(10)),
        ] {
            assert!(is_windows_device_name(&name), "{name}");
        }
        for name in [
            format!("dir/{}", "a".repeat(200)),
            format!("dir\\{}", "a".repeat(200)),
            "a".repeat(250),
            format!("{}/{}", "a".repeat(100), "b".repeat(600)),
            format!("dir/{}a", "é".repeat(100)),
            format!("{}/{}", "é".repeat(300), "b".repeat(100)),
            format!("console/{}", ".".repeat(200)),
            format!("{}/con\\{}", "a".repeat(600), "b".repeat(600)),
            format!("dir/{}\\console.txt", "a".repeat(600)),
            format!("dir/console.{}", "a".repeat(508)),
        ] {
            assert!(!is_windows_device_name(&name), "{name}");
        }
    }
}
