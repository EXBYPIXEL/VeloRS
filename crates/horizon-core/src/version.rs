//! DEMOTED / DO-NOT-WIRE (EXBY decision 2026-12-18 04:55 Tehran):
//! this module counts complete only as do-not-wire -- the copied Java
//! source identity, honestly demoted below -- not as a wired/live
//! system, and not PASS until a green Codespace snapshot binds it.
//! Do not wire any value here into the Bedrock wire,
//! MOTD, login check, or `/version` output; `src/config.rs` is the sole
//! Bedrock identity owner. The only production-relevant inputs are
//! `DATA_VERSION` (prepared-data guard) and `VANILLA_VERSION`
//! (prepared-data directory selector), detailed below; every other
//! constant is provenance (test-only or offline Java-format
//! converter readers), demoted `pub(crate)`/private where this file
//! alone allows it, else `#[doc(hidden)]` (blockers named below).
//!
//! Copied Horizon source identity: what Minecraft Java 26.3 states about
//! itself (the client jar's `version.json`,
//! `SharedConstants.getCurrentVersion()`), harmonized for Bedrock velors.
//!
//! Copy-first rule: the generated values below are Horizon's Java values,
//! unchanged. The one exception is `SERIES_ID`: Horizon's generated
//! `version.rs` (and its `version.json` source) has no such constant --
//! the value was a duplicated `"main"` literal in Horizon's gameplay
//! `commands::version` series line and its datafix `add_versions`
//! level.dat stamp. It is extracted and single-sourced here so the two
//! readers cannot drift apart; it must not be described as a copied
//! generated constant. All of these are provenance and prepared-data
//! identity, NOT the Bedrock wire identity. The one canonical owner of
//! the Bedrock identity is `src/config.rs` (`PROTOCOL_VERSION = 766`, `MINECRAFT_VERSION =
//! "1.21.50"`, `RAKNET_PROTOCOL = 11`); it is deliberately not duplicated
//! here, and no value in this module may be sent to a Bedrock client, put
//! in the MOTD, or used for the login protocol check.
//!
//! `VANILLA_VERSION` and `DATA_VERSION` keep their copied names and values
//! because they are load-bearing: prepared Java data is looked up under a
//! `26.3` directory and guarded by `DataVersion 5023` throughout
//! horizon-world. Renaming or revaluing them to Bedrock values would break
//! those lookups without changing anything a Bedrock client sees. Those two
//! are this module's live inputs, with distinct reach: `DATA_VERSION`
//! (via horizon-world's `DATA_VERSION` alias into `datafix::CURRENT`)
//! decides the stored-stats upgrade on the Bedrock production
//! player-load path
//! (`datafix::files::bedrock_stored_stats_json`, called from
//! `src/server.rs`) and guards/stamps horizon-world's Java-format data;
//! `VANILLA_VERSION` selects the prepared-data directory fallback
//! (`datafix::tables::root_from`) -- its only production-reachable
//! reader. Its `level.dat` name stamp (`datafix::files::VERSION_NAME`
//! via `add_versions`) is the same offline converter path as
//! `SERIES_ID` / `STABLE` below, with no Bedrock production caller;
//! neither reader is Bedrock wire output.
//!
//! The remaining constants are provenance only (`SERIES_ID` extracted, as
//! above; the rest copied). `SERIES_ID` and `STABLE`
//! additionally stamp the Java-format `level.dat` Version compound
//! (`datafix::files::add_versions`, Series/Snapshot — offline Java-world
//! converter output, not Bedrock wire). Otherwise their only reader is
//! horizon-gameplay's `commands::version::version_lines`, and that module
//! is now `#[cfg(test)] pub(crate)` in horizon-gameplay's
//! `commands/mod.rs` -- not compiled into production at all, with no
//! Bedrock production dispatcher and no `VersionHost` impl in `src/` or
//! `crates/` -- so they must not be described as live `/version` output
//! until a Bedrock path actually dispatches through it. The Bedrock
//! `/version` command reports `src/config.rs` values instead. The
//! generator tripwire (`src/live48/generator.rs`) aliases `VANILLA_VERSION`
//! and `JAVA_PROTOCOL_VERSION` from here rather than re-hardcoding them.
//!
//! Reachability, audited by grep over `src/` + `crates/` (no glob
//! imports of this module anywhere): `DATA_VERSION` is the only
//! constant with an unconditional Bedrock production effect (above).
//! It has further readers with no Bedrock output effect:
//! horizon-gameplay's `wandering_trader::Spawner::to_save` stamps it
//! into a Java-format `DataVersion` tag, but the Bedrock production
//! wrapper (`src/villager.rs` `TraderSpawnerState::to_save`, via
//! `save_pair`) extracts only `spawn_delay`/`spawn_chance` and
//! discards that tag, so the value never reaches Bedrock persistence
//! on that path; and the test-only gameplay `version_lines`
//! reports it on its `commands.version.data` line, which is not
//! compiled into production (above).
//! `VANILLA_VERSION` can also affect Bedrock production, but only
//! through the `root_from` fallback: with no explicit or env prepared
//! root set, it names the `.local/horizon-client/<version>` directory
//! `datafix::tables::path` reads the prepared tables from. It is also
//! re-exported at the horizon-core root (`pub use version::VANILLA_VERSION`
//! in horizon-core's `lib.rs`); its readers through that path are the
//! horizon-world tool binary's help text and prepared-data tests, not
//! Bedrock wire output. Its remaining readers likewise produce no
//! Bedrock output: the offline `VERSION_NAME` level.dat stamp
//! (above), the test-only gameplay `version_lines`
//! (`commands.version.name` line), and the generator tripwire's
//! test-asserted `VENDORED_JAVA_VERSION` alias.
//! `VERSION_ID`, `BUILD_TIME`, and the two `JAVA_*_PACK_FORMAT`s have
//! no production caller at all -- their only reader is the test-only
//! gameplay `version_lines` -- so they are demoted compile-enforced:
//! `pub(crate)` in production, `pub` only under `test`/`test-support`
//! (horizon-gameplay's dev-dependency enables `test-support`, the
//! density `is_pointwise` pattern); wiring any of them into Bedrock
//! production output fails to compile. `JAVA_PROTOCOL_VERSION` likewise
//! has no Bedrock production caller/effect, but the generator tripwire
//! aliases it in a production-compiled dead const, and `SERIES_ID` /
//! `STABLE` are read by the production-compiled offline converter
//! above, so those three cannot take the visibility demotion from
//! this file alone; they stay `#[doc(hidden)]` -- not part of
//! horizon-core's documented API, and their `pub` must not be read as
//! live output. Only the two live inputs, `VANILLA_VERSION` and
//! `DATA_VERSION`, stay documented.
//! `JAVA_VERSION` had zero callers
//! anywhere, so it is demoted to a private const below -- compile-
//! enforced, so nothing outside this module can report it as a velors
//! runtime requirement; the const pin below keeps it in the set.
//!
//! The formerly unprefixed `PROTOCOL_VERSION`, `RESOURCE_PACK_FORMAT`, and
//! `DATA_PACK_FORMAT` had no code callers and collided in name (and
//! diverged in value) with the Bedrock constants, so they are renamed
//! `JAVA_*` below. Horizon's `tools/gen_version_consts.py` generated only
//! the nine copied constants -- no `SERIES_ID`, no const pins, no tests,
//! none of this header -- and it is not present in this tree. Restoring
//! it verbatim would clobber the harmonization above and reintroduce the
//! name collision; it may only return adapted to emit this file's
//! `JAVA_*` names and preserve the extracted `SERIES_ID`.

// Single source for both visibility arms of `VERSION_ID` below: a
// given build compiles only one arm (a test snapshot enables
// `test-support` through dev-dependencies, so the production arm
// is not even type-checked there), and two literals could drift
// apart with each build's pin checking only the arm it compiled.
// Same for the pack formats and `BUILD_TIME` below.
const VERSION_ID_COPIED: &str = "26.3";
/// Java `WorldVersion.id()` of the copied Horizon source.
/// Demoted compile-enforced (module docs): `pub(crate)` in
/// production, `pub` only for tests/`test-support` readers.
#[cfg(any(test, feature = "test-support"))]
#[doc(hidden)]
pub const VERSION_ID: &str = VERSION_ID_COPIED;
#[cfg(not(any(test, feature = "test-support")))]
pub(crate) const VERSION_ID: &str = VERSION_ID_COPIED;
/// Java `WorldVersion.name()`: prepared-data directory name here; in the
/// copied source also its level.dat/crash-report identity, but no
/// crash-report reader in this tree uses it (the offline level.dat
/// stamp is detailed in the module docs). Not the Bedrock version
/// string (`src/config.rs` `MINECRAFT_VERSION`). Single-sourced from
/// `VERSION_ID`: in the copied source id and name are the same string, so
/// the literal exists once, above.
pub const VANILLA_VERSION: &str = VERSION_ID;
/// Java `SharedConstants.getProtocolVersion()` of the copied source.
/// Provenance only (see the module docs). The Bedrock wire protocol is
/// 766, owned by `src/config.rs`; never use this value on the wire.
#[doc(hidden)]
pub const JAVA_PROTOCOL_VERSION: i32 = 777;
/// Java `WorldVersion.dataVersion()`: the DataVersion of the copied
/// source's saved chunks, entities and level.dat, and of the prepared data
/// horizon-world guards on. Distinct from velors' own Bedrock persistence
/// `NBT_DATA_VERSION` in `src/persistence.rs`.
pub const DATA_VERSION: i32 = 5023;
/// The Java version series (`WorldVersion.seriesId()` in vanilla terms),
/// as Horizon hardcoded it: not a generated constant in Horizon's
/// `version.rs`, but the duplicated `"main"` literal in its gameplay
/// version lines and datafix level.dat stamp, extracted here as the
/// single owner for both readers. Provenance only; it must not be
/// re-hardcoded in either reader.
#[doc(hidden)]
pub const SERIES_ID: &str = "main";
const JAVA_RESOURCE_PACK_FORMAT_COPIED: (i64, i64) = (97, 1);
/// Java `WorldVersion.packVersion(PackType.CLIENT_RESOURCES)`:
/// (major, minor). Provenance only; Bedrock resource packs do not use Java
/// pack formats. Demoted compile-enforced like `VERSION_ID`.
#[cfg(any(test, feature = "test-support"))]
#[doc(hidden)]
pub const JAVA_RESOURCE_PACK_FORMAT: (i64, i64) = JAVA_RESOURCE_PACK_FORMAT_COPIED;
#[cfg(not(any(test, feature = "test-support")))]
pub(crate) const JAVA_RESOURCE_PACK_FORMAT: (i64, i64) = JAVA_RESOURCE_PACK_FORMAT_COPIED;
const JAVA_DATA_PACK_FORMAT_COPIED: (i64, i64) = (121, 0);
/// Java `WorldVersion.packVersion(PackType.SERVER_DATA)`: (major, minor).
/// Provenance only; Bedrock data packs do not use Java pack formats.
/// Demoted compile-enforced like `VERSION_ID`.
#[cfg(any(test, feature = "test-support"))]
#[doc(hidden)]
pub const JAVA_DATA_PACK_FORMAT: (i64, i64) = JAVA_DATA_PACK_FORMAT_COPIED;
#[cfg(not(any(test, feature = "test-support")))]
pub(crate) const JAVA_DATA_PACK_FORMAT: (i64, i64) = JAVA_DATA_PACK_FORMAT_COPIED;
/// The Java major version the copied source runs on (Horizon
/// `JAVA_VERSION`). Provenance only: velors is a Rust Bedrock server, so
/// this must not be reported as a runtime requirement or sent to a
/// Bedrock client; Horizon's only readers are its Java Realms
/// user-agent strings, which have no Bedrock counterpart here. Restored
/// because the earlier harmonization dropped it from the copied set,
/// leaving the identity incomplete against the source `version.json`.
/// Private (demoted from `pub`): zero callers in `src/` + `crates/`, so
/// visibility itself now prevents the misuse above.
const JAVA_VERSION: u32 = 25;
/// Java `WorldVersion.stable()`: false for snapshots and pre-releases.
/// Provenance only.
#[doc(hidden)]
pub const STABLE: bool = true;
const BUILD_TIME_COPIED: &str = "Tue Sep 15 11:20:48 UTC 2026";
/// Java `WorldVersion.buildTime()` as `Date.toString()` prints it in UTC.
/// Build time of the copied Java source, not of velors. Provenance only.
/// Demoted compile-enforced like `VERSION_ID`.
#[cfg(any(test, feature = "test-support"))]
#[doc(hidden)]
pub const BUILD_TIME: &str = BUILD_TIME_COPIED;
#[cfg(not(any(test, feature = "test-support")))]
pub(crate) const BUILD_TIME: &str = BUILD_TIME_COPIED;

/// Byte equality usable in const context (`str` `PartialEq` is not const).
const fn same(a: &str, b: &str) -> bool {
    let (a, b) = (a.as_bytes(), b.as_bytes());
    if a.len() != b.len() {
        return false;
    }
    let mut i = 0;
    while i < a.len() {
        if a[i] != b[i] {
            return false;
        }
        i += 1;
    }
    true
}

/// Whether the stem of `s` (up to its first dot) is a Windows
/// reserved device name, case-insensitively: `CON`, `PRN`, `AUX`,
/// `NUL`, `COM0`-`COM9`, `LPT0`-`LPT9`. Windows reserves these with
/// any extension too (`NUL.3` still names the device), so a copied
/// id with such a stem is not a plain directory name there -- the
/// prepared-data lookup would hit the device, not a directory.
const fn is_windows_reserved_stem(s: &str) -> bool {
    let b = s.as_bytes();
    // Every reserved stem is 3 or 4 bytes, so the stem length is
    // decided by the first five bytes alone -- no full scan for the
    // first dot and no 24-entry table walk in const evaluation. A
    // dot inside those bytes needs no special case: it cannot equal
    // any reserved name's alphanumeric byte at that position, so
    // e.g. `c.n`/`co.` simply fail the comparisons below.
    let stem_len = if b.len() == 3 || (b.len() > 3 && b[3] == b'.') {
        3
    } else if b.len() == 4 || (b.len() > 4 && b[4] == b'.') {
        4
    } else {
        return false;
    };
    let (c0, c1, c2) = (
        b[0].to_ascii_lowercase(),
        b[1].to_ascii_lowercase(),
        b[2].to_ascii_lowercase(),
    );
    if stem_len == 3 {
        matches!(
            (c0, c1, c2),
            (b'c', b'o', b'n') | (b'p', b'r', b'n') | (b'a', b'u', b'x') | (b'n', b'u', b'l')
        )
    } else {
        // `COM0`-`COM9` / `LPT0`-`LPT9`; `b[3]` is not `.` here
        // (that case took the stem-3 arm above).
        matches!((c0, c1, c2), (b'c', b'o', b'm') | (b'l', b'p', b't')) && b[3].is_ascii_digit()
    }
}

/// Whether `s` is one plain, portable directory name: ASCII
/// alphanumerics plus `.`/`-`/`_`, at most 255 bytes (the single-
/// component limit on ext4, NTFS and APFS alike, so a longer copied
/// id could never name a directory there and the lookup would fail
/// instead of finding the prepared data), no leading or trailing
/// dot, no leading `-` (a leading hyphen is read as an option by
/// shell/CLI tooling, and a bare `-` is the stdin/stdout
/// convention, so neither is a plain directory name there), no
/// `..` run, and no Windows reserved device stem (above).
/// `VANILLA_VERSION` is joined onto the prepared-data root
/// (`datafix::tables::root_from`), so anything else -- a separator, a
/// `:` (Windows drive/ADS syntax), a `$` (legacy `CONIN$`/`CONOUT$`
/// device names, outside the reserved-stem list above), whitespace
/// or a trailing dot/space
/// (stripped by Windows, desyncing the directory from the `level.dat`
/// name stamp), a control/NUL byte, or a non-ASCII byte (copied Java
/// version ids are ASCII) -- could silently repoint that lookup.
/// Const so the pin below enforces it in every build, not only tests.
const fn is_safe_path_component(s: &str) -> bool {
    let b = s.as_bytes();
    if b.is_empty()
        || b.len() > 255
        || b[0] == b'.'
        || b[0] == b'-'
        || b[b.len() - 1] == b'.'
        || is_windows_reserved_stem(s)
    {
        return false;
    }
    let mut i = 0;
    while i < b.len() {
        let c = b[i];
        if !(c.is_ascii_alphanumeric() || c == b'.' || c == b'-' || c == b'_') {
            return false;
        }
        if c == b'.' && i + 1 < b.len() && b[i + 1] == b'.' {
            return false;
        }
        i += 1;
    }
    true
}

// The copied identity is one set, pinned exactly at compile time — not
// only in a `#[cfg(test)]` test, which a production `cargo check`/build
// never runs — so a partial re-copy (one field regenerated, the rest
// stale) fails every build instead of silently desyncing the live
// prepared-data directory (`VANILLA_VERSION`) from the `DataVersion`
// guards (`DATA_VERSION`) keyed to the same source. Re-copying a newer
// Horizon source must update every value above and every pin below in
// the same change.
const _: () = assert!(
    same(VERSION_ID, "26.3"),
    "VERSION_ID drifted from the copied Horizon source; re-copy the whole identity set together"
);
// `VANILLA_VERSION` is pinned in its own right, not only transitively
// through its `= VERSION_ID` alias: redefining it as a divergent literal
// (e.g. the Bedrock `"1.21.50"`) would otherwise slip past the
// `VERSION_ID` pin above while silently repointing the prepared-data
// directory and the `level.dat` name stamp.
const _: () = assert!(
    same(VANILLA_VERSION, "26.3"),
    "VANILLA_VERSION drifted from the copied Horizon source; re-copy the whole identity set together"
);
// Path safety is production-relevant (the `root_from` join above),
// so it is const-enforced like the identity pins, not left to the
// `#[cfg(test)]` test alone: a re-copy whose id is not one plain
// directory name fails every build. The exact-value pin above is
// self-referential on a re-copy (constant and pin move together);
// this invariant is the independent check it cannot provide.
const _: () = assert!(
    is_safe_path_component(VANILLA_VERSION),
    "VANILLA_VERSION is not a single safe path component; it must stay one plain directory name under .local/horizon-client/"
);
const _: () = assert!(
    DATA_VERSION == 5023,
    "DATA_VERSION drifted from the copied Horizon source; re-copy the whole identity set together"
);
const _: () = assert!(
    JAVA_PROTOCOL_VERSION == 777,
    "JAVA_PROTOCOL_VERSION drifted from the copied Horizon source; re-copy the whole identity set together"
);
const _: () = assert!(
    same(SERIES_ID, "main"),
    "SERIES_ID drifted from Horizon's duplicated \"main\" literal; update both readers through this single owner"
);
const _: () = assert!(
    STABLE,
    "STABLE drifted from the copied Horizon source; re-copy the whole identity set together"
);
const _: () = assert!(
    JAVA_RESOURCE_PACK_FORMAT.0 == 97 && JAVA_RESOURCE_PACK_FORMAT.1 == 1,
    "JAVA_RESOURCE_PACK_FORMAT drifted from the copied Horizon source; re-copy the whole identity set together"
);
const _: () = assert!(
    JAVA_DATA_PACK_FORMAT.0 == 121 && JAVA_DATA_PACK_FORMAT.1 == 0,
    "JAVA_DATA_PACK_FORMAT drifted from the copied Horizon source; re-copy the whole identity set together"
);
const _: () = assert!(
    JAVA_VERSION == 25,
    "JAVA_VERSION drifted from the copied Horizon source; re-copy the whole identity set together"
);
const _: () = assert!(
    same(BUILD_TIME, "Tue Sep 15 11:20:48 UTC 2026"),
    "BUILD_TIME drifted from the copied Horizon source; re-copy the whole identity set together"
);
// Non-conflation, const-enforced in every build (not only the
// `#[cfg(test)]` tripwire below): the exact pins above are
// self-referential on a re-copy, so a harmonization that rewrote
// the Java identity to the Bedrock wire identity (`src/config.rs`:
// protocol 766, version "1.21.50"; `src/persistence.rs`
// `NBT_DATA_VERSION` 6) and moved the pins with it would pass
// them. These inequalities are the independent check; update
// them only if the Bedrock target itself moves.
const _: () = assert!(
    JAVA_PROTOCOL_VERSION != 766,
    "JAVA_PROTOCOL_VERSION equals the Bedrock wire protocol; the Java identity must not be wired or conflated"
);
const _: () = assert!(
    !same(VANILLA_VERSION, "1.21.50") && !same(VERSION_ID, "1.21.50"),
    "Java version id equals the Bedrock version string; the Java identity must not be wired or conflated"
);
const _: () = assert!(
    DATA_VERSION != 6,
    "DATA_VERSION equals velors' Bedrock NBT_DATA_VERSION; prepared-data guards key on the copied Java value"
);

#[cfg(test)]
mod tests {
    use super::*;

    // No runtime re-assert of the copied values here: the const pins
    // above already enforce the whole set (incl. private JAVA_VERSION)
    // and the Java/Bedrock non-conflation inequalities in every
    // build. The tripwire below restates those inequalities at
    // reader level only, naming the Bedrock owners they guard
    // against; the const asserts are the enforcement.

    #[test]
    fn java_identity_never_equals_bedrock_wire_identity() {
        // Bedrock wire identity (`src/config.rs`): protocol 766,
        // version "1.21.50". No value copied from the Java source
        // may equal either, however the identity set is re-copied.
        assert_ne!(JAVA_PROTOCOL_VERSION, 766);
        assert_ne!(VANILLA_VERSION, "1.21.50");
        assert_ne!(VERSION_ID, "1.21.50");
        // Same conflation on the data side: velors' own Bedrock
        // persistence version is `NBT_DATA_VERSION = 6`
        // (`src/persistence.rs`). "Harmonizing" the Java
        // `DATA_VERSION` down to it (and updating its const pin to
        // match) would silently break every prepared-data guard
        // keyed to the copied source; the pin alone cannot catch
        // that, this inequality can.
        assert_ne!(DATA_VERSION, 6);
    }

    #[test]
    fn demoted_provenance_reachable_only_as_test_surface() {
        // This test compiling proves the `test` arm of the demoted
        // constants; production visibility is `pub(crate)` (module
        // docs), so no Bedrock production caller can name them.
        // Resource/data pack formats are distinct sets: swapping the
        // two copied tuples is the one transposition the exact pins
        // would also catch, kept here as reader-level evidence.
        assert_ne!(JAVA_RESOURCE_PACK_FORMAT, JAVA_DATA_PACK_FORMAT);
        assert!(!BUILD_TIME.is_empty());
        assert_eq!(VERSION_ID, VANILLA_VERSION);
        // Both visibility arms alias the single copied value (see
        // `VERSION_ID_COPIED`): re-hardcoding a literal in either
        // arm breaks this in the test arm and is visible against
        // the alias in the production arm, which a test build
        // never compiles.
        assert_eq!(VERSION_ID, VERSION_ID_COPIED);
        assert_eq!(JAVA_RESOURCE_PACK_FORMAT, JAVA_RESOURCE_PACK_FORMAT_COPIED);
        assert_eq!(JAVA_DATA_PACK_FORMAT, JAVA_DATA_PACK_FORMAT_COPIED);
        assert_eq!(BUILD_TIME, BUILD_TIME_COPIED);
    }

    #[test]
    fn vanilla_version_is_a_single_safe_path_component() {
        // The const pin above enforces this in every build; here the
        // helper itself is pinned at its edges, including the cases
        // the previous separator-only check let through (`:` ADS/drive
        // syntax, trailing dot/space Windows strips, whitespace and
        // control bytes), each of which would desync or repoint the
        // prepared-data directory lookup.
        assert!(is_safe_path_component(VANILLA_VERSION));
        assert!(is_safe_path_component("26.3"));
        assert!(is_safe_path_component("26.3-pre1_rc"));
        // Near-misses of the reserved stems stay plain names: only
        // the exact stem (before the first dot) is reserved.
        assert!(is_safe_path_component("console"));
        assert!(is_safe_path_component("com10"));
        assert!(is_safe_path_component("nul26.3"));
        assert!(is_safe_path_component("26.3-con"));
        // Stem-length boundaries of the O(1) reserved check: 3/4-byte
        // near-misses and dot-inside stems stay plain names, while
        // every reserved stem (bare, upper-case, and with an
        // extension) is rejected -- the full set, not a sample, so
        // the pattern form cannot silently drop one table entry.
        for safe in [
            "co", "com", "lpt", "comm", "comx", "lptx", "conx", "aux1", "c.n", "co.n", "com.x",
            "lpt.x", "conx.3",
        ] {
            assert!(is_safe_path_component(safe), "{safe:?} must be accepted");
        }
        for reserved in [
            "con", "prn", "aux", "nul", "com0", "com1", "com2", "com3", "com4", "com5", "com6",
            "com7", "com8", "com9", "lpt0", "lpt1", "lpt2", "lpt3", "lpt4", "lpt5", "lpt6",
            "lpt7", "lpt8", "lpt9",
        ] {
            assert!(!is_safe_path_component(reserved), "{reserved:?} must be rejected");
            assert!(
                !is_safe_path_component(&reserved.to_ascii_uppercase()),
                "{reserved:?} upper-case must be rejected"
            );
            assert!(
                !is_safe_path_component(&format!("{reserved}.3")),
                "{reserved:?} with extension must be rejected"
            );
        }
        // Portable component-length boundary: 255 bytes is the
        // ext4/NTFS/APFS single-component limit, so exactly 255
        // stays a plain name and 256 can never name a directory
        // there (the charset check alone let any length through).
        assert!(is_safe_path_component(&"a".repeat(255)));
        assert!(!is_safe_path_component(&"a".repeat(256)));
        for bad in [
            "",
            ".",
            "..",
            "../26.3",
            "26.3/..",
            "26.3\\x",
            "26:3",
            "26.3 ",
            " 26.3",
            "26.3.",
            ".26.3",
            // Leading hyphen: passed the charset check before, yet
            // shell/CLI tooling reads it as an option (and a bare
            // `-` as stdin/stdout), not a plain directory name.
            "-",
            "-26.3",
            "26..3",
            "26.3\0",
            "26.3\n",
            // Windows reserved device stems, with and without an
            // extension and in any case: these passed the charset
            // check before, yet name a device, not a directory.
            "CON",
            "con",
            "Nul.3",
            "aux",
            "prn.26",
            "COM1",
            "lpt9.x",
            // Legacy Windows device names beyond the stem list
            // above (`CONIN$`/`CONOUT$` console devices, and the
            // superscript-digit `COM¹`/`LPT²` forms Windows also
            // reserves): neither is in `is_windows_reserved_stem`,
            // so their rejection rests entirely on the charset
            // check (`$`/non-ASCII). Pin it here so widening the
            // charset for a future copied id cannot silently
            // admit a device name as a directory.
            "CONIN$",
            "conout$",
            "COM¹",
            "lpt²",
        ] {
            assert!(!is_safe_path_component(bad), "{bad:?} must be rejected");
        }
    }

    #[test]
    fn same_is_exact_byte_equality() {
        assert!(same("26.3", "26.3"));
        assert!(same("", ""));
        assert!(!same("26.3", "26.30"));
        // Prefix in the other direction: the pins compare the copied
        // value first, so a truncated copy must fail too, not only an
        // extended one.
        assert!(!same("26.30", "26.3"));
        assert!(!same("26.3", "26.4"));
        assert!(!same("", "main"));
        assert!(!same("main", ""));
        // Byte equality, not case folding: `SERIES_ID` is written into
        // level.dat verbatim, so "Main" is a different series.
        assert!(!same("main", "Main"));
        // First and middle byte: the cases above differ only at the
        // last byte (or in length), so a loop that skipped either
        // end of the string would still pass them.
        assert!(!same("26.3", "36.3"));
        assert!(!same("26.3", "2x.3"));
        // Byte equality over UTF-8, not char equality: these differ
        // only in the second byte of a two-byte sequence.
        assert!(same("é", "é"));
        assert!(!same("é", "è"));
        // An embedded or trailing NUL is data, not a terminator:
        // equality must not stop at it (C-string semantics would
        // wrongly call both pairs below equal).
        assert!(same("a\0b", "a\0b"));
        assert!(!same("a\0b", "a\0c"));
        assert!(!same("a", "a\0"));
    }
}
