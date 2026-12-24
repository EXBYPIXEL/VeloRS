//! Crash-safe persistence primitives + on-disk record formats.
//!
//! Why this module exists (phase-2 audit findings):
//! - Every save path used bare `std::fs::write`, which truncates the
//!   target first: a crash/power loss mid-write destroys the only
//!   copy. [`atomic_write`] writes a temp file in the same directory,
//!   fsyncs it, keeps the previous version as `<name>.bak`, then
//!   renames over the target and fsyncs the directory.
//! - Player files were written on disconnect but never loaded, and
//!   carried no inventory/XP/spawnpoint. [`PlayerRecord`] is the
//!   complete, versioned format (legacy v1 files still decode).
//! - Only structure-tagged mobs were saved, with a handful of fields;
//!   tamed animals, villager trades/gossip and owner identity were
//!   lost. [`EntityRecord`] covers them. Owners are stored by
//!   uuid+name, never by runtime id (runtime ids are per-session).
//! - Block edits were counted in the snapshot but never written.
//!   [`BlockEdit`] / [`BiomeOverride`] are the missing formats.
//! - A snapshot was several independent files with no commit point,
//!   so a crash left a mixed-generation set. [`write_snapshot_set`]
//!   writes data files first and a checksummed manifest last; the
//!   manifest rename is the commit point, [`verify_snapshot`] /
//!   [`recover_snapshot`] detect and heal a torn set.
//!
//! The NBT tag model and codec are single-owned by
//! `velors_core::nbt` (its Bedrock little-endian / network
//! encodings); the `nbt` shim below re-exports that owner surface
//! and keeps only the saved-state boundary policy (see its doc).
//! NBT/state harmonization (Velors tag model on Bedrock LE/varint
//! encodings, world-state + player NBT) lives at the end of this
//! file; the KV formats remain readable for migration. It is mounted as
//! `crate::config::persistence` from config.rs until lib.rs grows a
//! top-level `pub mod persistence;` (then delete the mount in
//! config.rs; do not keep both, the types would be distinct).
//!
//! `persistence-format` wiring (re-checked against
//! server.rs): the server now saves/loads players through
//! the combined [`save_player_format`] /
//! [`load_player_format`] entry points (NBT-first write,
//! newer `saved_unix` wins on load), and
//! [`save_world_state`] / [`load_world_state`] carry
//! `level-state.nbt` beside the KV snapshot.
//! [`save_player`] / [`load_player`] remain KV-only
//! primitives for migration tooling and the server's
//! corrupt-sibling probe; widening them to `both` would
//! double-write NBT and break `kv`-only exclusivity.
//! Caveat: the KV snapshot set
//! always writes, even in `nbt` mode. Entities,
//! block-edits/biome-overrides, containers and structure
//! records have NBT forms ([`save_entities_nbt`],
//! [`save_block_edits_nbt`], [`save_containers_nbt`],
//! [`save_structure_records_nbt`]) and server.rs commits
//! their encoded bytes in the manifest set via
//! [`write_snapshot_set_bytes`] and loads them NBT-first
//! with KV fallback, refusing on
//! [`is_save_version_refused`]. The server record
//! conversions now thread [`ItemRecord::patterns`] /
//! [`ItemRecord::nbt`] for player inventory and container
//! slots (bundle children included); entity held/armor/
//! piglin items remain name-only in the live mob model
//! (server owed, below).
//! Trial-spawner/vault RUNTIME state now also has an NBT
//! form ([`save_trial_vault_state_nbt`],
//! `trial-vault-state.nbt`): cooldown/phase/wave/reward
//! state and vault `unlocked_by`/eject queue, keyed by
//! stable player/mob identity, never runtime ids. It is
//! NOT yet committed or loaded by server.rs (server owed,
//! below), so until that lane lands a restart still resets
//! trial spawners and lets vaults be re-unlocked; this
//! file only stops being the blocker.
//! Scoreboard state likewise now has an NBT form
//! ([`save_scoreboard_nbt`], `scoreboard.nbt`): objectives,
//! scores (fake holders included), display slots, team
//! definitions/membership and enabled triggers, keyed by
//! holder name, never by the per-session Bedrock
//! `scoreboard_id`. It is NOT yet committed or loaded by
//! server.rs (server owed, below), so until that lane lands
//! a restart still wipes the scoreboard; this file only
//! stops being the blocker.
//!
//! Save-version axes (docs/SAVE_VERSION_AXES_SPEC.md): three
//! independent axes, never one proxy for another —
//! `FORMAT_VERSION` (KV envelope + payload `version=`),
//! `NBT_DATA_VERSION` (NBT `DataVersion`), and the live
//! `containers.txt` TSV (containers.rs, not this file). A
//! reader refuses any axis above its maximum with a
//! [`SAVE_VERSION_REFUSED_PREFIX`] error: no `.bak` rollback,
//! no KV fallback, no heal-rewrite, no quarantine, no
//! save-overwrite of a newer file (see
//! [`read_validated_checked`], [`load_player_format`],
//! [`write_snapshot_set_bytes`], [`quarantine`]). That
//! refusal also fires on torn shapes, in the decoders
//! themselves and not only in the save guard: an envelope
//! with a bad CRC whose payload still says `version=7`,
//! and unparseable NBT (torn, oversized, or duplicate
//! compound keys — a second `DataVersion` hiding the
//! first) still carrying a newer Int `DataVersion`, both
//! refuse instead of reading as generic corruption the
//! load path would heal over from an older `.bak`. Loot
//! provenance (`loot_source` / `loot_provenance` on
//! [`ContainerRecord`] / [`StructureLootRecord`]) bumped the
//! NBT axis 1 -> 2 with `FORMAT_VERSION` staying 2 (no
//! migration marker is written by this lane); absent
//! provenance means pre-step-0, exactly the migration
//! candidate set. [`ItemRecord::patterns`] /
//! [`ItemRecord::nbt`] then bump BOTH axes this file owns,
//! `FORMAT_VERSION` 2 -> 3 and `NBT_DATA_VERSION` 2 -> 3:
//! the fields ride KV item fields 8/9 and the NBT
//! `velors:patterns` / `velors:rawNbt` item tags, and a v2
//! binary would load either form, silently drop both
//! fields, and re-save — the exact silent-drop class the
//! axes exist to prevent, so additive does not mean
//! unbumped. Readers accept every older value (absent
//! fields decode as empty patterns / no raw NBT) and no
//! existing save is migrated or rewritten on load; a save
//! only advances when new code writes it. Shared-axis cost,
//! named honestly: the envelope/manifest/block-edits KV
//! payloads and the world/block-edits/structure NBT roots
//! are stamped 3 by the shared constants although their
//! own semantics did not change, so a v2 binary refuses
//! the whole set rather than part of it; splitting the
//! axes per payload is a future migration, not this lane.
//! [`ItemRecord::bundle_selected`] /
//! [`ItemRecord::stew_flower`] / [`ItemRecord::shulker`]
//! then bump BOTH axes again, 3 -> 4, for the same
//! silent-drop reason: they ride KV item fields 10/11/12
//! and the NBT `velors:bundleSelected` /
//! `velors:stewFlower` / `velors:shulkerItems` item tags,
//! absent in pre-v4 records (decode as no selection / no
//! flower / no contents). The `containers.txt` TSV axis
//! is untouched here (its marker/refusal lives in
//! containers.rs). The observable entity state that had
//! no [`EntityRecord`] field at all — painting/frame
//! attachment ([`EntityRecord::attached_face`] /
//! [`EntityRecord::motive`] /
//! [`EntityRecord::displayed_item`] /
//! [`EntityRecord::no_gravity`]), conversion/cure timers,
//! bee nectar, absorption, fire/freeze/air ticks and
//! loot pickup — then bumps BOTH axes again, 4 -> 5, for
//! the same silent-drop reason: placed paintings/frames
//! already saved as persistent mobs, but returned from a
//! restart with an empty motive, an empty frame and
//! gravity on. Absent in pre-v5 records (decode as
//! unattached / empty / none / zero / false). The
//! zombie-villager cure then bumps BOTH axes again,
//! 5 -> 6: live `conversion_ticks` is only the curing
//! flag (1) and the actual remaining time lived in the
//! brain `curing` memory, so a restart mid-cure re-rolled
//! a fresh 3600..=6000 instead of resuming. The remaining
//! ticks now ride [`EntityRecord::cure_ticks_remaining`]
//! (KV `cure-ticks-remaining` / NBT `CureTicksRemaining`);
//! absent in pre-v6 records, where it decodes as 0 =
//! remaining unknown (flag-only legacy cure), never as
//! the flag value itself.
//!
//! Server owed (this lane is persistence.rs only):
//! - Scoreboard: convert live objectives / `scores` /
//!   `score_display` / `teams` / per-player
//!   `trigger_enabled` to [`ScoreboardRecord`] (holders and
//!   members by username/fake-holder name; never persist
//!   `scoreboard_ids`/`next_scoreboard_id`, reallocate on
//!   load), commit [`encode_scoreboard_nbt`] bytes in the
//!   same manifest set as the other NBT forms, and load
//!   refusal-first on startup BEFORE players join, then
//!   re-send display objectives + scores to each joiner.
//!   Log decode `errors`, never ignore them, and decide
//!   orphan scores/display/triggers explicitly (kept +
//!   reported here). Reconcile `TeamRecord::members` with
//!   restored `PlayerRecord::team` (the live Leave arm
//!   clears the player but not `members`, so the two can
//!   disagree; pick one source of truth on load).
//!   `ScoreDisplayRecord::sort_order` descending cannot be
//!   honoured until the SetDisplay effect/packet carries
//!   it (today hardcoded ascending) -- persist it, do not
//!   claim it live.
//! - Trial/vault state: convert live
//!   `structures::TrialSpawnerState` / `VaultState` to
//!   [`TrialSpawnerStateRecord`] / [`VaultStateRecord`]
//!   (runtime ids -> stable player uuid/name and mob
//!   `stable_id` on save, back on load; unresolvable wave
//!   mobs dropped, offline detected/unlocked players kept
//!   by identity), commit
//!   [`encode_trial_vault_state_nbt`] bytes in the same
//!   manifest set as the other NBT forms, and load
//!   refusal-first on startup, merging by key over the
//!   freshly materialised `from_record` states (saved
//!   state wins; a spawner/vault with no saved entry keeps
//!   its fresh state). Log decode `errors`, never ignore
//!   them: a skipped eject stack is a lost reward.
//! - The v5 entity fields round-trip in KV + NBT here,
//!   but the live wiring is server work: the exhaustive
//!   `EntityRecord` literal in the entity snapshot must
//!   supply them from the live mob (`attached_face`,
//!   `motive`, `displayed_item`, `no_gravity`,
//!   `conversion_ticks`, `weakness_ticks`, `has_nectar`,
//!   `absorption`, `fire_ticks`, `freeze_ticks`,
//!   `air_ticks`, `can_pick_up_loot`), and the restore
//!   path must write them back onto the spawned mob
//!   (re-arming the brain `curing` memory when a
//!   zombie villager restores mid-cure, or the cure
//!   completes on the first tick). For the cure the save
//!   literal must also supply `cure_ticks_remaining` from
//!   the brain `curing` memory (`expires - now`, clamped
//!   to 1..=6000 while curing; 0 when not curing) -- the
//!   record cannot derive it from the `conversion_ticks`
//!   flag -- and restore must re-arm `curing` with that
//!   exact remaining when it is > 0, falling back to the
//!   fresh vanilla-range roll only for a pre-v6 flag-only
//!   record (`conversion_ticks > 0`, remaining 0). Until
//!   that lane lands paintings/frames still come back
//!   empty/unattached
//!   in the live server; this file only stops being the
//!   blocker.
//! - Entity held/armor/piglin literals use
//!   `..ItemRecord::default()` and compile, but identity
//!   is genuinely absent there (the live mob model keeps
//!   only item names); filling it is server work before
//!   any mob-held banner/shield claim.
//! - Bundle `selected` index, suspicious-stew flower and
//!   held/dropped shulker contents now have [`ItemRecord`]
//!   fields ([`ItemRecord::bundle_selected`] /
//!   [`ItemRecord::stew_flower`] / [`ItemRecord::shulker`])
//!   and round-trip in KV + NBT here, but the live wiring
//!   is still server/containers work: exhaustive
//!   `ItemRecord` literals there must supply the new
//!   fields (from `BundleData::selected`, the
//!   `stew_flowers` / `shulker_contents` side maps), and
//!   the restore paths must read them back instead of
//!   `selected: -1` / base-only stew / runtime-only
//!   shulker contents. Until that coordinated lane lands
//!   those three still do not survive a restart in the
//!   live server; this file only stops being the blocker.
//!   Same-second paired saves tie on `saved_unix` and
//!   keep the NBT preference, so the NBT-first write
//!   order in [`save_player_format`] covers that window.
//! - Separate per-representation SAVE calls now guard both
//!   copies (plus the legacy player name) inside
//!   [`save_player_kv`] / [`save_player_nbt`] themselves, so
//!   the server's gated one-representation writes cannot
//!   downgrade the sibling; separate LOAD calls still must
//!   refusal-check both copies (or use
//!   [`load_player_format`], which does), and quarantine
//!   only on a non-refusal error. [`quarantine`] itself
//!   refuses enveloped-KV (envelope AND payload axes, torn
//!   or truncated header included), NBT, and headerless
//!   plain-KV `.txt` newer saves — except the known
//!   non-KV-axis names (`seed.txt`, `containers.txt`,
//!   `structure-records.txt`, `level-snapshot.txt`), whose
//!   version discipline lives with their owners; a legacy
//!   player literally named `seed` therefore still relies
//!   on the caller's load-error check. Generic
//!   [`atomic_write`] cannot version-guard non-save files
//!   (seed.txt, server.properties) — the `save_*` guards
//!   are the contract there.

use std::collections::{BTreeMap, BTreeSet};
use std::fs::OpenOptions;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

/// KV axis maximum (envelope header + payload `version=`).
/// 2 -> 3: [`ItemRecord::patterns`] / [`ItemRecord::nbt`]
/// as item fields 8/9. 3 -> 4:
/// [`ItemRecord::bundle_selected`] /
/// [`ItemRecord::stew_flower`] / [`ItemRecord::shulker`]
/// as item fields 10/11/12. 4 -> 5: the v5
/// [`EntityRecord`] observable-state fields
/// (`attached-face` .. `can-pick-up-loot` KV keys).
/// 5 -> 6: [`EntityRecord::cure_ticks_remaining`]
/// (`cure-ticks-remaining` KV key).
/// Readers accept 1..=6 (and
/// headerless legacy payloads with no `version=`); writers
/// always stamp 6, so an older binary refuses instead of
/// dropping the new fields on re-save. See the module doc
/// for the shared-axis cost.
pub const FORMAT_VERSION: u32 = 6;

/// Prefix of every save-version refusal error (axis above the
/// supported maximum, or a version field of the wrong shape).
/// String-typed errors keep the existing API, but callers MUST
/// distinguish this class via [`is_save_version_refused`]:
/// falling back to an older `.bak` / KV copy, healing main
/// from it, or saving over it would silently downgrade and
/// destroy the newer save.
pub const SAVE_VERSION_REFUSED_PREFIX: &str =
    "save-version-refused: ";

/// True when `error` is a save-version refusal: the save is
/// newer than (or not readable as) any axis this binary
/// supports and must be left byte-identical.
pub fn is_save_version_refused(error: &str) -> bool {
    error.starts_with(SAVE_VERSION_REFUSED_PREFIX)
}

/// Alias naming the common case (found > supported).
pub fn is_version_too_new(error: &str) -> bool {
    is_save_version_refused(error)
}

fn version_refused(axis: &str, found: &str, supported: u32) -> String {
    format!(
        "{SAVE_VERSION_REFUSED_PREFIX}{axis} version {found} is          newer than supported {supported}; refusing to load or          downgrade, save not modified"
    )
}

fn version_malformed(axis: &str, detail: &str) -> String {
    format!(
        "{SAVE_VERSION_REFUSED_PREFIX}{axis} version is          malformed ({detail}); refusing to load or downgrade,          save not modified"
    )
}

/// Check a KV payload `version=` line (player / entities /
/// block-edits / manifest). Enveloped payloads must carry it
/// (our writer always has); legacy headerless payloads may
/// omit it (pre-versioning = oldest shape). Duplicate lines
/// must agree, so a `version=99` cannot hide behind a later
/// `version=3` in the BTreeMap parse.
fn check_kv_payload_version(
    payload: &str,
    legacy: bool,
    what: &str,
) -> Result<(), String> {
    let payload =
        payload.strip_prefix('\u{feff}').unwrap_or(payload);
    let mut found: Option<u64> = None;
    for line in payload.lines() {
        let Some((k, v)) = line.split_once('=') else { continue };
        if k.trim() != "version" {
            continue;
        }
        let v = v.trim();
        let parsed: u64 = v.parse().map_err(|_| {
            version_malformed(
                &format!("{what} FORMAT_VERSION"),
                &format!("version={v:?} is not an integer"),
            )
        })?;
        if parsed == 0 {
            return Err(version_malformed(
                &format!("{what} FORMAT_VERSION"),
                "version=0 was never written",
            ));
        }
        if parsed > u64::from(FORMAT_VERSION) {
            return Err(version_refused(
                &format!("{what} FORMAT_VERSION"),
                &parsed.to_string(),
                FORMAT_VERSION,
            ));
        }
        if let Some(prev) = found {
            if prev != parsed {
                return Err(version_malformed(
                    &format!("{what} FORMAT_VERSION"),
                    &format!(
                        "conflicting version= lines {prev} and {parsed}"
                    ),
                ));
            }
        }
        found = Some(parsed);
    }
    if found.is_none() && !legacy {
        return Err(version_malformed(
            &format!("{what} FORMAT_VERSION"),
            "enveloped payload has no version= line",
        ));
    }
    Ok(())
}

/// `kind=` value from an envelope header (the lines before
/// `---`, first line is the version banner), if present.
/// Lenient on purpose: the torn-save probes below need the
/// kind even when the rest of the header does not validate.
fn envelope_kind_hint(header: &str) -> Option<&str> {
    header
        .lines()
        .skip(1)
        .take_while(|line| *line != "---" && *line != "---\r")
        .find_map(|line| {
            line.strip_prefix("kind=").map(|v| v.trim())
        })
}

/// The part of a KV payload that carries the `version=`
/// axis: the whole payload, except entities, where only
/// the header before the first `[entity]` section counts
/// (a `version=` line inside a section is record data —
/// a legacy raw extra key — not the file's axis; this
/// mirrors [`decode_entities`]).
fn kv_payload_version_portion<'a>(
    payload: &'a str,
    kind: Option<&str>,
) -> &'a str {
    if kind != Some("entities") {
        return payload;
    }
    // The marker test must match decode_entities'
    // section split (`line.trim() == "[entity]"`), not
    // an exact "\n[entity]" substring: an indented first
    // marker (`  [entity]  `, which the splitter accepts)
    // hid the boundary from the substring split, so a
    // section `version=99` extra leaked into the header
    // axis check and a current save refused as too-new
    // (and a headerless payload could borrow the
    // section's `version=` to pass as enveloped).
    let mut offset = 0usize;
    for raw in payload.split_inclusive('\n') {
        if raw.trim() == "[entity]" {
            return &payload[..offset];
        }
        offset += raw.len();
    }
    payload
}

/// Which on-disk representation(s) a save writes; the
/// `persistence-format` server property (config.rs). Loads
/// always try NBT first, then KV, regardless of this setting,
/// so switching formats never strands an existing save.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PersistenceFormat {
    /// KV text + NBT side by side (the default).
    #[default]
    Both,
    /// NBT only (`players/<name>-<uuid8>.nbt`,
    /// `worlds/<level>/level-state.nbt`).
    Nbt,
    /// Legacy KV text only.
    Kv,
}

impl PersistenceFormat {
    /// Parse a property value; `None` for anything else
    /// (config.rs rejects those at apply time and clamp()
    /// coerces direct field writes back to `Both`).
    pub fn parse(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "both" => Some(Self::Both),
            "nbt" => Some(Self::Nbt),
            "kv" => Some(Self::Kv),
            _ => None,
        }
    }
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Both => "both",
            Self::Nbt => "nbt",
            Self::Kv => "kv",
        }
    }
    pub fn writes_nbt(self) -> bool {
        self != Self::Kv
    }
    pub fn writes_kv(self) -> bool {
        self != Self::Nbt
    }
}

// ---------------------------------------------------------------------------
// Small helpers
// ---------------------------------------------------------------------------

fn now_unix() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn unique_suffix() -> String {
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let n = COUNTER.fetch_add(1, Ordering::Relaxed);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0);
    format!("{}-{}-{}", std::process::id(), nanos, n)
}

/// CRC-32 (IEEE) of `data`; detects torn/corrupted saves. This is an
/// integrity check against crashes and bit-rot, not a MAC.
pub fn crc32(data: &[u8]) -> u32 {
    !crc32_update(0xFFFF_FFFF, data)
}

/// Running CRC-32 state (pre-final-xor), so snapshot
/// verify/recover can checksum a member by streaming it
/// instead of slurping a possibly huge crafted file whole.
fn crc32_update(mut crc: u32, data: &[u8]) -> u32 {
    // Slicing-by-8: the byte-at-a-time table loop is a
    // serial dependency chain (each step waits on the
    // previous table load) over every save envelope and
    // every streamed snapshot member. Processing 8 bytes
    // per step makes the 8 table loads independent, so
    // they pipeline. Same polynomial (0xEDB8_8320
    // reflected), same pre/post-xor contract, identical
    // results at every length and chunk split; tables
    // are built at compile time, so no runtime init or
    // dependency. Pinned by crc32_known_vector, which
    // also checks every length 0..=65 against an
    // independent bit-at-a-time reference.
    const TABLES: [[u32; 256]; 8] = {
        let mut tables = [[0u32; 256]; 8];
        let mut i = 0;
        while i < 256 {
            let mut c = i as u32;
            let mut k = 0;
            while k < 8 {
                c = if c & 1 != 0 {
                    (c >> 1) ^ 0xEDB8_8320
                } else {
                    c >> 1
                };
                k += 1;
            }
            tables[0][i] = c;
            i += 1;
        }
        // Table t holds the effect of a byte followed by
        // t further bytes: advance table t-1 by one byte.
        let mut t = 1;
        while t < 8 {
            let mut i = 0;
            while i < 256 {
                let c = tables[t - 1][i];
                tables[t][i] =
                    (c >> 8) ^ tables[0][(c & 0xFF) as usize];
                i += 1;
            }
            t += 1;
        }
        tables
    };
    let mut chunks = data.chunks_exact(8);
    for ch in &mut chunks {
        crc ^= u32::from_le_bytes([ch[0], ch[1], ch[2], ch[3]]);
        crc = TABLES[7][(crc & 0xFF) as usize]
            ^ TABLES[6][((crc >> 8) & 0xFF) as usize]
            ^ TABLES[5][((crc >> 16) & 0xFF) as usize]
            ^ TABLES[4][(crc >> 24) as usize]
            ^ TABLES[3][usize::from(ch[4])]
            ^ TABLES[2][usize::from(ch[5])]
            ^ TABLES[1][usize::from(ch[6])]
            ^ TABLES[0][usize::from(ch[7])];
    }
    for &b in chunks.remainder() {
        crc = TABLES[0][((crc ^ u32::from(b)) & 0xFF) as usize]
            ^ (crc >> 8);
    }
    crc
}

/// FNV-1a 64, for short stable file-name suffixes only.
pub fn fnv1a64(data: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for &b in data {
        h ^= b as u64;
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    h
}

/// Make `name` safe as a single path component on Linux, Windows and
/// Android: separators/control/Windows-illegal chars become `_`,
/// `.`/`..`/empty become `fallback`, trailing dots/spaces (stripped
/// by Windows, causing collisions) are trimmed, reserved Windows
/// device names (CON, PRN, AUX, NUL, COM0-9, LPT0-9) are prefixed,
/// and the result is capped at 64 chars and 255 bytes. Unicode
/// letters (e.g. a Persian level name) are kept.
pub fn safe_component(name: &str, fallback: &str) -> String {
    let mut out: String = name
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || matches!(c, '-' | '_' | '.' | ' ') {
                c
            } else {
                '_'
            }
        })
        .collect();
    out = out.trim_matches(|c| c == ' ' || c == '.').to_string();
    if out.is_empty() {
        return fallback.to_string();
    }
    // Single owner: velors-core `level_id`'s device-name table (the
    // hand-rolled copy here missed the zero-numbered COM0/LPT0 ports).
    if velors_core::level_id::is_windows_device_name(&out) {
        out = format!("_{}", out);
    }
    if out.chars().count() > 64 || out.len() > 255 {
        out = out.chars().take(64).collect();
        // The char cap alone is not a safe component:
        // 64 four-byte alphanumeric chars (e.g. U+1D7CF)
        // are 256 bytes, past the 255-byte NAME_MAX on
        // Linux/Android, so creating the folder/file
        // failed with ENAMETOOLONG. Drop whole chars
        // until it fits; only that previously
        // uncreatable shape changes name.
        while out.len() > 255 {
            out.pop();
        }
        out = out.trim_end_matches(|c| c == ' ' || c == '.').to_string();
        if out.is_empty() {
            return fallback.to_string();
        }
        // Truncation + trim can CREATE a device name the
        // check above never saw: "aux" + 61 spaces + "x"
        // is no device name whole (the stem carries the
        // trailing "x"), but the 64-char cut leaves
        // "aux" + spaces, which trims to bare "aux" --
        // uncreatable as a level folder on Windows,
        // exactly what this function promises to prevent.
        // (Dot padding cannot do this: the stem check
        // above already sees "CON....x" as "CON".) The
        // result here is a bare device name, so the
        // prefix stays far under the 64-char cap.
        if velors_core::level_id::is_windows_device_name(&out) {
            out = format!("_{}", out);
        }
    }
    out
}

/// True when `name` is already a single safe component (used to
/// validate snapshot file names before joining them to a directory).
pub fn is_safe_component(name: &str) -> bool {
    !name.is_empty()
        && name != "."
        && name != ".."
        && !name.contains(['/', '\\', '\0'])
        && Path::new(name).components().count() == 1
}

// ---------------------------------------------------------------------------
// Atomic writes, backups, recovery reads
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug)]
pub struct AtomicOptions {
    /// Keep the previous contents as `<path>.bak` before replacing.
    pub backup: bool,
}

impl Default for AtomicOptions {
    fn default() -> Self {
        AtomicOptions { backup: true }
    }
}

pub fn backup_path(path: &Path) -> PathBuf {
    let mut s = path.as_os_str().to_os_string();
    s.push(".bak");
    PathBuf::from(s)
}

/// Where atomic_write actually put the backup: next to the real
/// file when `path` is a symlink.
fn resolved_backup_path(path: &Path) -> PathBuf {
    resolve_symlink_target(path)
        .map(|t| backup_path(&t))
        .unwrap_or_else(|_| backup_path(path))
}

/// Every place a `.bak` for `path` can legitimately sit:
/// next to the resolved real file (where [`atomic_write`]
/// puts it now) and next to the path as given (where a
/// pre-symlink-following writer, or an operator copying a
/// save pair by hand, left it). Save guards already probed
/// both; recovery reads must too, or a valid link-side
/// `.bak` was invisible and a torn main read as "neither
/// copy decodes" beside a perfectly good backup.
/// Resolved first: it is the canonical current location.
fn backup_candidates(path: &Path) -> Vec<PathBuf> {
    let mut out = vec![resolved_backup_path(path), backup_path(path)];
    out.dedup();
    out
}

fn sync_dir(dir: &Path) {
    // One output owner: velors-world's fs_sync (directory fsync makes
    // the rename itself durable on Unix; no-op where unsupported).
    // Best-effort here, as before: callers already committed the rename.
    let _ = velors_world::fs_sync::sync_dir(dir);
}

/// Resolve a symlinked target to the file it points at, so an
/// atomic rename replaces the destination's contents instead of
/// silently replacing the operator's symlink with a regular file
/// (the old behaviour: a symlinked server.properties / player file
/// stopped being a symlink after the first save, and the real file
/// elsewhere went stale). Broken links resolve lexically so the
/// destination is created; link loops are an error.
fn resolve_symlink_target(path: &Path) -> std::io::Result<PathBuf> {
    let mut current = path.to_path_buf();
    for _ in 0..16 {
        let Ok(meta) = std::fs::symlink_metadata(&current) else {
            return Ok(current);
        };
        if !meta.file_type().is_symlink() {
            return Ok(current);
        }
        let dest = std::fs::read_link(&current)?;
        current = if dest.is_absolute() {
            dest
        } else {
            match current.parent() {
                Some(parent) if !parent.as_os_str().is_empty() => {
                    parent.join(dest)
                }
                _ => dest,
            }
        };
    }
    Err(std::io::Error::new(
        std::io::ErrorKind::InvalidInput,
        format!("too many symlinks resolving {}", path.display()),
    ))
}

fn write_temp_then_rename(
    dir: &Path,
    target: &Path,
    bytes: &[u8],
    // File whose permissions the replacement inherits (the
    // target itself, or the source file for a `.bak` copy: a
    // first-time backup of a chmod-600 file must not be created
    // world/group-readable).
    preserve_permissions_from: &Path,
) -> std::io::Result<()> {
    // Preserve the replaced file's permissions: a fresh temp file
    // gets the umask default, so a chmod-600 properties/player
    // file silently became world-readable after every save.
    let existing_permissions = std::fs::metadata(
        preserve_permissions_from,
    )
    .ok()
    .map(|m| m.permissions());
    stage_temp_then_rename(
        dir,
        target,
        existing_permissions,
        |f| f.write_all(bytes),
    )
}

/// Staging path for an atomic write of `target` in `dir`.
/// The staging name must fit NAME_MAX (255 bytes) too:
/// `.<name>.tmp-<pid>-<nanos>-<n>` adds ~34 bytes, so a
/// long-but-legal target name (a wide-char player file
/// near the cap) staged under an uncreatable temp name
/// and every save failed ENAMETOOLONG before writing a
/// byte. Shorten only the staging stem, whole chars at
/// a time; the unique suffix still distinguishes this
/// staging file, and the `.<name>.tmp-<digits>-...`
/// shape [`cleanup_stale_tmp`] recognises is kept.
fn staging_tmp_path(dir: &Path, target: &Path) -> PathBuf {
    let mut file_name = target
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "velors".to_string());
    let suffix = unique_suffix();
    // Leading '.' + ".tmp-" is 6 bytes around the stem.
    while file_name.len() + suffix.len() + 6 > 255 {
        if file_name.pop().is_none() {
            break;
        }
    }
    dir.join(format!(".{}.tmp-{}", file_name, suffix))
}

/// Shared staging for [`write_temp_then_rename`] and the
/// streaming `.bak` copy: create the temp file, apply the
/// inherited permissions BEFORE any save bytes land in it
/// (writing first left a chmod-600 save world/group-readable
/// in the temp file for the whole write), let `fill` write
/// the contents, fsync, rename over `target`, fsync the
/// directory. A failure at any step removes the temp file
/// and leaves `target` untouched.
fn stage_temp_then_rename(
    dir: &Path,
    target: &Path,
    existing_permissions: Option<std::fs::Permissions>,
    fill: impl FnOnce(&mut std::fs::File) -> std::io::Result<()>,
) -> std::io::Result<()> {
    let tmp = staging_tmp_path(dir, target);
    let result = (|| -> std::io::Result<()> {
        let mut f = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&tmp)?;
        if let Some(permissions) = existing_permissions {
            f.set_permissions(permissions)?;
        }
        fill(&mut f)?;
        f.sync_all()?;
        drop(f);
        std::fs::rename(&tmp, target)?;
        sync_dir(dir);
        Ok(())
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    result
}

/// Preserve `source` as its `.bak`, streaming the copy
/// instead of slurping the previous save whole: a large
/// entities/containers file was duplicated in memory on
/// every save, and a corrupt/oversized main file could OOM
/// the phone before the new save was even attempted.
/// A missing previous file is not an error: there is
/// simply nothing to preserve yet.
///
/// Fail-closed on a torn/corrupt previous file, like every
/// bounded read in this file: this was the last bare
/// `File::open` + unbounded `io::copy` on a save path, so a
/// previous file replaced by a FIFO hung the save forever
/// (opening a FIFO for reading blocks until a writer
/// appears) and a crafted multi-GB previous file was
/// duplicated whole into `.bak` — filling the disk before
/// the new save was even attempted. A non-regular previous
/// file is refused before opening, and the copy is capped
/// at the saved-NBT limit plus the new contents' length:
/// no save copy this binary writes passes that limit on
/// load (`read_save_copy`), and the new-length headroom
/// keeps a legitimately large file (a snapshot member past
/// the limit, written by `write_snapshot_set_bytes`)
/// back-up-able while it stays near its previous size.
/// Refusing leaves both the target and any existing `.bak`
/// byte-identical; the caller surfaces the error instead
/// of destroying the only previous copy or hanging.
fn backup_previous(
    source: &Path,
    dir: &Path,
    new_len: usize,
) -> std::io::Result<()> {
    let meta = match std::fs::metadata(source) {
        Ok(meta) => meta,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            return Ok(())
        }
        Err(e) => return Err(e),
    };
    if !meta.is_file() {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            format!("{} is not a regular file", source.display()),
        ));
    }
    let cap = (nbt::Limits::saved().max_bytes as u64)
        .saturating_add(new_len as u64);
    if meta.len() > cap {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            format!(
                "{} is {} bytes, past the {cap}-byte backup cap; \
                 not preserving it as .bak",
                source.display(),
                meta.len()
            ),
        ));
    }
    let permissions = Some(meta.permissions());
    let previous = std::fs::File::open(source)?;
    // Re-check the opened handle, like read_capped_regular:
    // a swap between the metadata check and the open must
    // not smuggle a non-regular or oversized file into the
    // copy (the copy itself is also capped below, so a
    // file growing mid-copy cannot pass the cap either).
    let handle_meta = previous.metadata()?;
    if !handle_meta.is_file() || handle_meta.len() > cap {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            format!(
                "{} changed while opening for backup; \
                 not preserving it as .bak",
                source.display()
            ),
        ));
    }
    stage_temp_then_rename(
        dir,
        &backup_path(source),
        permissions,
        |f| {
            use std::io::Read as _;
            let copied =
                std::io::copy(&mut previous.take(cap + 1), f)?;
            if copied > cap {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::InvalidData,
                    format!(
                        "{} grew past the {cap}-byte backup \
                         cap while copying",
                        source.display()
                    ),
                ));
            }
            Ok(())
        },
    )
}

/// Replace `path` with `bytes` crash-safely: temp file in the same
/// directory + fsync + atomic rename + directory fsync. With
/// `options.backup`, the previous contents are first preserved as
/// `<path>.bak` (also atomically); if the backup fails, the target
/// is left untouched and the error is returned. Parent directories
/// are created as needed (a missing `players/` used to silently
/// swallow player saves).
pub fn atomic_write(
    path: &Path,
    bytes: &[u8],
    options: AtomicOptions,
) -> std::io::Result<()> {
    // A symlinked target is written through the link (the `.bak`
    // then sits next to the real file, where recovery reads it
    // only via the same resolution in read_validated callers that
    // pass the link path — see backup_path note below).
    let target = resolve_symlink_target(path)?;
    let dir = match target.parent() {
        Some(p) if !p.as_os_str().is_empty() => p.to_path_buf(),
        _ => PathBuf::from("."),
    };
    std::fs::create_dir_all(&dir)?;
    if options.backup {
        backup_previous(&target, &dir, bytes.len())?;
    }
    write_temp_then_rename(&dir, &target, bytes, &target)
}

/// Create `path` with `bytes` only if it does not exist yet,
/// crash-safely: the contents are written+fsynced to a temp file
/// first, then hard-linked into place (link creation fails if the
/// target appeared meanwhile, so an existing file is never
/// overwritten). The old create-new-then-write shape left a
/// truncated server.properties/README behind after a crash, and
/// "exists" then meant it was never completed. Returns true when
/// written. Falls back to create-new+write where hard links are
/// unavailable (some Android/shared filesystems).
pub fn write_if_missing_atomic(
    path: &Path,
    bytes: &[u8],
) -> std::io::Result<bool> {
    let target = resolve_symlink_target(path)?;
    if target.exists() {
        return Ok(false);
    }
    let dir = match target.parent() {
        Some(p) if !p.as_os_str().is_empty() => p.to_path_buf(),
        _ => PathBuf::from("."),
    };
    std::fs::create_dir_all(&dir)?;
    let tmp = staging_tmp_path(&dir, &target);
    let staged = (|| -> std::io::Result<()> {
        let mut f = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&tmp)?;
        f.write_all(bytes)?;
        f.sync_all()
    })();
    if let Err(e) = staged {
        let _ = std::fs::remove_file(&tmp);
        return Err(e);
    }
    let linked = std::fs::hard_link(&tmp, &target);
    let _ = std::fs::remove_file(&tmp);
    match linked {
        Ok(()) => {
            sync_dir(&dir);
            Ok(true)
        }
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
            Ok(false)
        }
        Err(_) => {
            // No hard links here: create-new is still race-free
            // w.r.t. overwriting, just not crash-atomic.
            match OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&target)
            {
                Ok(mut f) => {
                    // A failed write/sync must not leave the
                    // partial file behind: "exists" would
                    // then block every later completion
                    // attempt, exactly the truncated-
                    // server.properties trap this function
                    // exists to avoid. The file is provably
                    // ours (create_new just made it).
                    let written = f
                        .write_all(bytes)
                        .and_then(|()| f.sync_all());
                    drop(f);
                    match written {
                        Ok(()) => {
                            sync_dir(&dir);
                            Ok(true)
                        }
                        Err(e) => {
                            let _ = std::fs::remove_file(&target);
                            sync_dir(&dir);
                            Err(e)
                        }
                    }
                }
                Err(e)
                    if e.kind() == std::io::ErrorKind::AlreadyExists =>
                {
                    Ok(false)
                }
                Err(e) => Err(e),
            }
        }
    }
}

/// Refusal carried by the raw disk encoding of an Int
/// `DataVersion` entry (type 3, u16-LE name length, name,
/// i32-LE value) anywhere in `bytes`, when its value is
/// newer than this binary supports. Only for bytes that
/// did NOT parse as NBT (torn, duplicate-keyed, or past
/// the saved-size cap): the structured scan proves
/// nothing there, so without this a newer save in that
/// shape read as ordinary corruption and could be healed
/// over from an older `.bak`, quarantined, or overwritten.
/// Fail-closed: a torn current save whose string payload
/// happens to contain that byte pattern with a large
/// following value refuses instead of healing, which is
/// the safe side of the downgrade line. Never run this on
/// bytes that parsed — a legit string/ByteArray payload
/// (raw item NBT) may contain the pattern as data, and
/// the structured `DataVersion` check already decided.
fn raw_data_version_refusal(bytes: &[u8]) -> Option<String> {
    const NEEDLE: &[u8] = b"\x03\x0b\x00DataVersion";
    for window in bytes.windows(NEEDLE.len() + 4) {
        if window.starts_with(NEEDLE) {
            let value = i32::from_le_bytes([
                window[NEEDLE.len()],
                window[NEEDLE.len() + 1],
                window[NEEDLE.len() + 2],
                window[NEEDLE.len() + 3],
            ]);
            if value > NBT_DATA_VERSION {
                return Some(version_refused(
                    "save NBT DataVersion",
                    &value.to_string(),
                    NBT_DATA_VERSION as u32,
                ));
            }
        }
    }
    None
}

/// Version refusal carried by existing save bytes, if any:
/// KV envelope version AND its payload `version=` axis,
/// plain-KV payload `version=` (only where the caller
/// knows that shape), or NBT root/entry `DataVersion`.
/// Best-effort on torn bytes (an unparseable file carries
/// no provable version), exact on intact ones: the
/// envelope version is parsed before the header separator
/// and CRC, and a torn envelope still yields its payload
/// axis when the payload is present, so a too-new save is
/// caught even when its header or payload is torn. (Wave 5
/// closed the intact-envelope/payload-v4, truncated-v4
/// header, and BOM-prefixed shapes, which previously
/// probed clean and could be quarantined/overwritten.)
fn refusal_in_save_bytes(
    bytes: &[u8],
    nbt_name: bool,
    plain_kv: bool,
) -> Option<String> {
    if let Ok(text) = std::str::from_utf8(bytes) {
        // A BOM (operator editor round-trip) must not hide
        // the envelope shape from the probe.
        let text = text.strip_prefix('\u{feff}').unwrap_or(text);
        if text.starts_with("# velors-persistence v") {
            let kind = envelope_kind_hint(text);
            match unwrap_envelope_for(text, None) {
                Ok((payload, _)) => {
                    // Intact envelope: the payload axis is
                    // strict, exactly as every decoder checks
                    // it (missing `version=` is malformed).
                    // Entities check the header portion only
                    // (see kv_payload_version_portion); every
                    // other kind checks the whole payload, so
                    // a conflicting `version=` hiding behind
                    // an `[entity]` line in a player payload
                    // cannot probe clean here while the
                    // player decoder refuses it.
                    let portion =
                        kv_payload_version_portion(&payload, kind);
                    if let Err(e) = check_kv_payload_version(
                        portion, false, "save",
                    ) {
                        return Some(e);
                    }
                }
                Err(e) if is_save_version_refused(&e) => {
                    return Some(e);
                }
                Err(_) => {
                    // Torn envelope (crc/length/kind): only
                    // positive payload evidence refuses — a
                    // present newer/conflicting/malformed
                    // `version=` — so ordinary corruption
                    // whose payload lost the line can still
                    // heal/quarantine instead of deadlocking.
                    // unwrap_envelope_for already probes this
                    // way; repeating it here keeps the guard
                    // correct even if that ever changes.
                    if let Some((_, payload)) = text
                        .split_once("\n---\r\n")
                        .or_else(|| text.split_once("\n---\n"))
                    {
                        // Borrow the LF form as-is; only a
                        // CRLF payload pays the replace copy.
                        let payload: std::borrow::Cow<'_, str> =
                            if payload.contains("\r\n") {
                                std::borrow::Cow::Owned(
                                    payload.replace("\r\n", "\n"),
                                )
                            } else {
                                std::borrow::Cow::Borrowed(payload)
                            };
                        let portion = kv_payload_version_portion(
                            &payload, kind,
                        );
                        if let Err(e) =
                            check_kv_payload_version(
                                portion, true, "save",
                            )
                        {
                            return Some(e);
                        }
                    }
                }
            }
            return None;
        }
        if plain_kv {
            if let Err(e) =
                check_kv_payload_version(text, true, "save")
            {
                return Some(e);
            }
        }
    }
    if nbt_name {
        if let Ok((_, tag, _)) =
            nbt::read_named(bytes, nbt::Limits::saved())
        {
            // Root and entry compounds alike: overwriting a
            // file whose container/entity/loot entry carries
            // a newer DataVersion drops that entry's fields.
            fn scan(tag: &nbt::Tag, depth: usize) -> Option<String> {
                if depth > 16 {
                    return None;
                }
                match tag {
                    nbt::Tag::Compound(map) => {
                        if let Err(e) =
                            check_data_version(map, "save")
                        {
                            return Some(e);
                        }
                        map.values().find_map(|v| scan(v, depth + 1))
                    }
                    nbt::Tag::List(list) => {
                        list.iter().find_map(|v| scan(v, depth + 1))
                    }
                    _ => None,
                }
            }
            if let Some(e) = scan(&tag, 0) {
                return Some(e);
            }
        } else {
            // Unparseable NBT (torn, duplicate-keyed, or
            // past the saved-size cap the bounded probe
            // read truncated): see raw_data_version_refusal.
            if let Some(e) = raw_data_version_refusal(bytes) {
                return Some(e);
            }
        }
    }
    None
}

/// True when `path` (following symlinks) is a regular
/// file. Checked before every probe/read of an on-disk
/// save copy: opening a FIFO/device blocks or misbehaves,
/// and a directory is never a save.
fn is_regular_file(path: &Path) -> bool {
    std::fs::metadata(path)
        .map(|m| m.is_file())
        .unwrap_or(false)
}

/// Read at most `cap + 1` bytes of a regular file (the
/// extra byte lets the caller tell "exactly at cap" from
/// "past cap" without slurping the rest). Non-regular
/// files are refused before opening — opening a FIFO for
/// reading blocks until a writer appears — and the type
/// is re-checked on the opened handle so a swap between
/// the metadata check and the open cannot smuggle a
/// FIFO/device in either.
fn read_capped_regular(
    path: &Path,
    cap: usize,
) -> std::io::Result<Vec<u8>> {
    let meta = std::fs::metadata(path)?;
    if !meta.is_file() {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            format!("{} is not a regular file", path.display()),
        ));
    }
    use std::io::Read as _;
    let file = std::fs::File::open(path)?;
    if !file.metadata().map(|m| m.is_file()).unwrap_or(false) {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            format!("{} is not a regular file", path.display()),
        ));
    }
    let mut bytes = Vec::new();
    file.take(cap as u64 + 1).read_to_end(&mut bytes)?;
    Ok(bytes)
}

/// Read one save copy (main or `.bak`) for
/// [`read_validated_checked`], bounded like every other
/// save read in this file. That path used bare
/// `fs::read`: a copy replaced by a FIFO hung the load
/// forever and a crafted multi-GB copy OOMed the phone
/// before validation could reject it. The cap is the
/// saved-NBT limit — no copy this binary writes passes
/// it (NBT decoders, the manifest and the save guard
/// already enforce the same bound). A copy past the cap
/// is unreadable, never partially validated; but if the
/// bounded prefix still proves a newer save version,
/// the error is the refusal class, so an oversized
/// newer copy is never healed over from an older `.bak`
/// (or masked by a valid older main) just because its
/// size hid it from the validator.
fn read_save_copy(path: &Path) -> Result<Vec<u8>, String> {
    let cap = nbt::Limits::saved().max_bytes;
    let bytes =
        read_capped_regular(path, cap).map_err(|e| e.to_string())?;
    if bytes.len() > cap {
        // Judge the shape by the name under any `.bak`
        // suffix, like quarantine: a newer `player.txt.bak`
        // / `level-state.nbt.bak` keeps its probe.
        let shape_name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default()
            .to_ascii_lowercase();
        let shape_name = shape_name
            .strip_suffix(".bak")
            .unwrap_or(&shape_name)
            .to_string();
        let nbt_name = shape_name.ends_with(".nbt");
        // Same plain-KV exemptions as quarantine: a
        // `version=` line in those names is data under
        // another owner's axis, not this file's.
        let plain_kv = shape_name.ends_with(".txt")
            && !matches!(
                shape_name.as_str(),
                "seed.txt"
                    | "containers.txt"
                    | "structure-records.txt"
                    | "level-snapshot.txt"
            );
        if let Some(refusal) =
            refusal_in_save_bytes(&bytes, nbt_name, plain_kv)
        {
            return Err(refusal);
        }
        return Err(format!(
            "{} exceeds {cap} bytes; not a save this binary wrote",
            path.display()
        ));
    }
    Ok(bytes)
}

/// Refuse to overwrite `path` (or its `.bak`, which
/// [`atomic_write`] would replace with the current main)
/// when either copy is version-refused. Without this, a
/// caller that fell back to an older representation and
/// then saved would silently downgrade the newer file even
/// though every load path refused it.
fn guard_no_newer_save(
    path: &Path,
    plain_kv: bool,
) -> std::io::Result<()> {
    // Case-insensitive: a save renamed `.NBT` on Windows
    // must keep its DataVersion probe, not probe clean.
    let nbt_name = path
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("nbt"));
    let mut candidates = vec![path.to_path_buf()];
    candidates.extend(backup_candidates(path));
    candidates.sort();
    candidates.dedup();
    for candidate in candidates {
        // Never open a non-regular file: opening a FIFO
        // for reading blocks until a writer appears, so a
        // crafted save path hung the guard (and with it
        // startup/save) forever instead of probing clean
        // and letting the writer preflight refuse it.
        if !is_regular_file(&candidate) {
            continue;
        }
        // Bounded read: a save past the NBT saved limit is
        // not one this binary wrote; do not slurp it whole.
        let Ok(file) = std::fs::File::open(&candidate) else {
            continue;
        };
        use std::io::Read as _;
        let mut bytes = Vec::new();
        if file
            .take((nbt::Limits::saved().max_bytes + 1) as u64)
            .read_to_end(&mut bytes)
            .is_err()
        {
            continue;
        }
        if let Some(refusal) =
            refusal_in_save_bytes(&bytes, nbt_name, plain_kv)
        {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                format!("{refusal} [{}]", candidate.display()),
            ));
        }
    }
    Ok(())
}

pub fn atomic_write_str(
    path: &Path,
    text: &str,
    options: AtomicOptions,
) -> std::io::Result<()> {
    atomic_write(path, text.as_bytes(), options)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RecoverySource {
    Main,
    Backup,
}

#[derive(Clone, Debug)]
pub struct Recovered {
    pub bytes: Vec<u8>,
    pub source: RecoverySource,
    /// Why the main file was rejected, when the backup was used.
    pub main_error: Option<String>,
}

/// Read `path`, validating the contents; on a torn/missing
/// main file fall back to `<path>.bak`, but never over a
/// version-refused copy. Returns `None` when neither copy
/// validates — including a version refusal, which this
/// form collapses into the same `None` as a missing file.
/// MUST NOT be used for save files: a caller that treats
/// `None` as "fresh save" would then overwrite the newer
/// save. Use [`read_validated_checked`] there.
pub fn read_validated<F>(
    path: &Path,
    validate: F,
) -> Option<Recovered>
where
    F: Fn(&[u8]) -> Result<(), String>,
{
    // Never roll back over a version-refused copy (see
    // read_validated_checked); callers that need the refusal
    // surfaced use that form.
    read_validated_checked(path, validate).ok().flatten()
}

/// [`read_validated`] with the failure classes distinguished
/// (SAVE_VERSION_AXES_SPEC §4): a version-refused main file
/// is an `Err` and the `.bak` is never healed from or
/// allowed to replace it; a torn/missing main with a
/// version-refused `.bak` is likewise an `Err` naming both
/// facts; and a valid older main beside a version-refused
/// `.bak` is also an `Err` — loading the older main would
/// run a downgraded session whose every save then fails
/// the [`guard_no_newer_save`] check on that `.bak`.
/// Torn main + valid `.bak` still recovers. `Ok(None)`
/// only when neither copy exists; copies that exist but
/// neither validates are an `Err` with both errors, so no
/// caller can mistake them for a fresh save.
pub fn read_validated_checked<F>(
    path: &Path,
    validate: F,
) -> Result<Option<Recovered>, String>
where
    F: Fn(&[u8]) -> Result<(), String>,
{
    Ok(read_decoded_checked(path, validate)?.map(|found| {
        Recovered {
            bytes: found.bytes,
            source: found.source,
            main_error: found.main_error,
        }
    }))
}

/// A recovered copy plus the value its decoder produced
/// for it, so a loader never pays a second full decode
/// of the copy it just validated.
struct DecodedRecovered<T> {
    value: T,
    bytes: Vec<u8>,
    source: RecoverySource,
    main_error: Option<String>,
}

/// [`read_validated_checked`] keeping the decoded value:
/// every loader here used to validate by decoding the
/// whole copy (entities/containers/structure records,
/// a player on join, world state), discard the record,
/// then decode the same bytes again to return it —
/// twice the parse work and allocation on every load,
/// three times when a `.bak` probe also ran. The
/// refusal/recovery semantics are exactly
/// [`read_validated_checked`]'s (that form is this one
/// with a unit value): a `.bak` beside a valid main is
/// still decoded once for the refusal probe, and every
/// `.bak` is probed before a recovered one is returned.
fn read_decoded_checked<T, F>(
    path: &Path,
    decode: F,
) -> Result<Option<DecodedRecovered<T>>, String>
where
    F: Fn(&[u8]) -> Result<T, String>,
{
    // The .bak sits next to the real file when `path` is a
    // symlink (atomic_write resolves before writing it),
    // but a link-side `.bak` from an older writer / manual
    // copy is probed too (see backup_candidates): recovery
    // must see every copy the save guard sees.
    let baks = backup_candidates(path);
    let main_exists = path.exists();
    // Bounded regular-file reads only (read_save_copy):
    // bare fs::read here hung on a FIFO copy and slurped
    // a crafted multi-GB copy whole before validation.
    let main_error = match read_save_copy(path) {
        Ok(bytes) => match decode(&bytes) {
            Ok(value) => {
                // A version-refused .bak beside a valid main
                // still refuses (see the doc above): each
                // .bak is only probed for that class, a torn
                // .bak beside a valid main stays ignorable.
                // An oversized .bak whose bounded prefix
                // proves a newer version refuses the same
                // way, via read_save_copy's refusal error.
                for bak in &baks {
                    match read_save_copy(bak) {
                        Ok(bak_bytes) => {
                            if let Err(e) = decode(&bak_bytes) {
                                if is_save_version_refused(&e) {
                                    return Err(format!(
                                        "{e} [{}: main copy loads but .bak is newer; refusing to load either]",
                                        path.display()
                                    ));
                                }
                            }
                        }
                        Err(e) if is_save_version_refused(&e) => {
                            return Err(format!(
                                "{e} [{}: main copy loads but .bak is newer; refusing to load either]",
                                path.display()
                            ));
                        }
                        Err(_) => {}
                    }
                }
                return Ok(Some(DecodedRecovered {
                    value,
                    bytes,
                    source: RecoverySource::Main,
                    main_error: None,
                }));
            }
            Err(e) => e,
        },
        Err(e) => e,
    };
    if is_save_version_refused(&main_error) {
        return Err(format!("{main_error} [{}]", path.display()));
    }
    // Probe every .bak before recovering from any of them:
    // a valid older .bak must not mask a version-refused
    // one in the other location (that pair is a downgrade
    // waiting for the next save to destroy the newer copy).
    let mut bak_exists = false;
    let mut bak_errors: Vec<String> = Vec::new();
    let mut recovered: Option<(T, Vec<u8>)> = None;
    for bak in &baks {
        bak_exists |= bak.exists();
        match read_save_copy(bak) {
            Ok(bytes) => match decode(&bytes) {
                Ok(value) => {
                    if recovered.is_none() {
                        recovered = Some((value, bytes));
                    }
                }
                Err(e) if is_save_version_refused(&e) => {
                    return Err(format!(
                        "{e} [{}: main copy unusable ({main_error}); refusing to load either]",
                        path.display()
                    ));
                }
                Err(e) => bak_errors.push(e),
            },
            // An oversized .bak proving a newer version
            // refuses like a validated one; any other
            // bounded-read failure (missing, FIFO,
            // oversized-without-proof) is just unusable.
            Err(e) if is_save_version_refused(&e) => {
                return Err(format!(
                    "{e} [{}: main copy unusable ({main_error}); refusing to load either]",
                    path.display()
                ));
            }
            Err(e) => bak_errors.push(e),
        }
    }
    if let Some((value, bytes)) = recovered {
        return Ok(Some(DecodedRecovered {
            value,
            bytes,
            source: RecoverySource::Backup,
            main_error: Some(main_error),
        }));
    }
    if main_exists || bak_exists {
        return Err(format!(
            "{} exists but neither it nor its .bak decodes              (main: {main_error}; bak: {})",
            path.display(),
            if bak_errors.is_empty() {
                "unreadable".to_string()
            } else {
                bak_errors.join("; ")
            }
        ));
    }
    Ok(None)
}

pub fn any_copy_exists(path: &Path) -> bool {
    path.exists()
        || backup_candidates(path)
            .iter()
            .any(|bak| bak.exists())
}

/// Move a corrupt file aside as `<path>.corrupt-<unix>` instead of
/// overwriting it, so the operator can inspect/repair it. Returns
/// the quarantine path.
///
/// A version-refused save is never quarantined: moving a
/// newer save aside is the first half of replacing it with
/// a fresh older one. Enveloped-KV (envelope and payload
/// axes), NBT, and headerless plain-KV `.txt` shapes are
/// provable here and refused with the
/// [`SAVE_VERSION_REFUSED_PREFIX`] error, bytes untouched.
/// The known non-KV-axis `.txt` names (`seed.txt`,
/// `containers.txt`, `structure-records.txt`,
/// `level-snapshot.txt`) are exempt from the plain-KV
/// probe: a `version=` line there is data under another
/// owner's axis, not this file's. Callers must still check
/// [`is_save_version_refused`] on the load error first and
/// only quarantine non-refusal failures (that check is
/// what covers e.g. a legacy player file named `seed.txt`).
pub fn quarantine(path: &Path) -> std::io::Result<PathBuf> {
    // Move the real file, not a symlink pointing at it (renaming
    // the link would leave the corrupt contents in place).
    let target = resolve_symlink_target(path)?;
    // `.bak` copies quarantine through here too (the server
    // moves main + .bak together), so judge the shape by
    // the name under the suffix.
    let shape_name = target
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let shape_name = shape_name.to_ascii_lowercase();
    let shape_name = shape_name
        .strip_suffix(".bak")
        .unwrap_or(&shape_name)
        .to_string();
    let nbt_name = shape_name.ends_with(".nbt");
    // Headerless plain-KV saves (legacy player files,
    // snapshot members) carry their axis as a `version=`
    // line; without this probe quarantine moved a newer
    // plain-KV save aside whenever a caller skipped its
    // load-error check. Exempt names: see the doc above.
    let plain_kv = shape_name.ends_with(".txt")
        && !matches!(
            shape_name.as_str(),
            "seed.txt"
                | "containers.txt"
                | "structure-records.txt"
                | "level-snapshot.txt"
        );
    // Regular files only, like guard_no_newer_save:
    // opening a FIFO here blocked quarantine forever;
    // a non-regular corrupt entry is simply renamed aside.
    if is_regular_file(&target) {
        if let Ok(file) = std::fs::File::open(&target) {
        use std::io::Read as _;
        let mut bytes = Vec::new();
        // Bounded like guard_no_newer_save: a save past the
        // NBT saved limit is not one this binary wrote.
        if file
            .take((nbt::Limits::saved().max_bytes + 1) as u64)
            .read_to_end(&mut bytes)
            .is_ok()
        {
            if let Some(refusal) =
                refusal_in_save_bytes(&bytes, nbt_name, plain_kv)
            {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::InvalidData,
                    format!(
                        "{refusal} [{}: not quarantined]",
                        target.display()
                    ),
                ));
            }
        }
        }
    }
    // Unique suffix: two quarantines in the same second used to
    // rename over each other, destroying the first corrupt file
    // this function exists to preserve.
    let mut s = target.as_os_str().to_os_string();
    s.push(format!(".corrupt-{}-{}", now_unix(), unique_suffix()));
    let dst = PathBuf::from(s);
    std::fs::rename(&target, &dst)?;
    match target.parent() {
        Some(dir) if !dir.as_os_str().is_empty() => sync_dir(dir),
        _ => sync_dir(Path::new(".")),
    }
    Ok(dst)
}

/// Remove leftover `.<name>.tmp-*` files from crashed atomic writes
/// in `dir` older than `max_age_seconds`. Call once at startup;
/// returns how many were removed. Never touches other files.
pub fn cleanup_stale_tmp(dir: &Path, max_age_seconds: u64) -> usize {
    let mut removed = 0;
    let Ok(entries) = std::fs::read_dir(dir) else {
        return 0;
    };
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        // Only our own staging shape `.<name>.tmp-<pid>-<nanos>-<n>`:
        // a bare ".tmp-" substring match also deleted operator
        // files like `.notes.tmp-backup` once they aged out.
        let Some((_, suffix)) = name
            .strip_prefix('.')
            .and_then(|rest| rest.rsplit_once(".tmp-"))
        else {
            continue;
        };
        let ours = {
            let parts: Vec<&str> = suffix.split('-').collect();
            parts.len() == 3
                && parts.iter().all(|part| {
                    !part.is_empty()
                        && part.bytes().all(|b| b.is_ascii_digit())
                })
        };
        if !ours {
            continue;
        }
        // symlink_metadata, not metadata: the age/type judged
        // must be the entry itself, not whatever a stray
        // symlink of that name points at (a fresh target made
        // a stale link immortal; an old target condemned a
        // fresh link). Directories are never removed.
        let Ok(meta) = entry.path().symlink_metadata() else {
            continue;
        };
        if meta.is_dir() {
            continue;
        }
        let old_enough = meta
            .modified()
            .map(|t| {
                t.elapsed().map(|d| d.as_secs() >= max_age_seconds)
                    .unwrap_or(false)
            })
            .unwrap_or(false);
        if old_enough && std::fs::remove_file(entry.path()).is_ok() {
            removed += 1;
        }
    }
    removed
}

// ---------------------------------------------------------------------------
// Single-instance lock (two servers on one world corrupt each other)
// ---------------------------------------------------------------------------

/// Held while the server runs. The lock file itself is left in
/// place on drop: unlinking the name while the OS lock is still
/// held would let a successor create and lock a fresh file and
/// overlap this holder. The OS lock, not the file's existence,
/// is the exclusion, and the next start reuses the stale file.
pub struct InstanceLock {
    _lock: velors_world::session_lock::SessionLock,
}

/// Acquire `<dir>/velors.lock` through the Velors session-lock
/// owner (`velors_world::session_lock`): an OS file lock held for
/// the server's lifetime, harmonized to the Bedrock data directory
/// and lock name. A leftover file from a crashed holder no longer
/// bricks startup -- only a live holder refuses us. On contention
/// the error names the recorded pid/start time.
pub fn acquire_instance_lock(dir: &Path) -> std::io::Result<InstanceLock> {
    let path = dir.join("velors.lock");
    let token = unique_suffix();
    let body = format!(
        "pid={}\nstarted-unix={}\ntoken={}\n",
        std::process::id(),
        now_unix(),
        token
    );
    match velors_world::session_lock::SessionLock::acquire_bedrock_instance(dir, &body) {
        Ok(lock) => Ok(InstanceLock { _lock: lock }),
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
            // Bounded: a FIFO/huge lock file must not hang or OOM
            // the contention error that exists to explain the lock.
            let holder = read_capped_regular(&path, 4096)
                .map(|bytes| {
                    String::from_utf8_lossy(&bytes).into_owned()
                })
                .unwrap_or_else(|_| "<unreadable>".to_string());
            Err(std::io::Error::new(
                std::io::ErrorKind::AlreadyExists,
                format!(
                    "another velors instance holds {} ({}); stop that \
                     instance before starting another on this data directory",
                    path.display(),
                    holder.replace('\n', " ")
                ),
            ))
        }
        Err(e) => Err(e),
    }
}

// ---------------------------------------------------------------------------
// Checksummed text envelope
// ---------------------------------------------------------------------------

/// Wrap a text payload with kind/version/length/CRC32 header lines.
pub fn wrap_envelope(kind: &str, payload: &str) -> String {
    format!(
        "# velors-persistence v{}\nkind={}\nbytes={}\ncrc32={:08x}\n---\n{}",
        FORMAT_VERSION,
        kind,
        payload.len(),
        crc32(payload.as_bytes()),
        payload
    )
}

/// Verify and unwrap. A payload without our header is returned as
/// legacy (`legacy = true`) so pre-envelope files keep loading;
/// a header with a bad length/checksum is an error (torn write),
/// which is what makes [`read_validated`] fall back to `.bak`.
pub fn unwrap_envelope(text: &str) -> Result<(String, bool), String> {
    unwrap_envelope_for(text, None)
}

/// Like [`unwrap_envelope`], but an enveloped payload whose
/// `kind=` is not `expected` is an error: a player file copied
/// over entities.txt (or vice versa) used to decode as a
/// half-empty record of the wrong type instead of falling back
/// to `.bak`. Legacy (headerless) payloads still pass, flagged.
/// A torn envelope (bad kind/bytes/crc) whose payload
/// still carries a newer/conflicting/malformed `version=`
/// is a save-version refusal, not generic corruption:
/// callers heal generic corruption from an older `.bak`,
/// which would silently downgrade the newer save.
pub fn unwrap_envelope_for(
    text: &str,
    expected: Option<&str>,
) -> Result<(String, bool), String> {
    // A BOM must not demote an enveloped save to "legacy"
    // (header lines would land in `extra` and a newer
    // envelope would load instead of refusing).
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let Some(rest) = text.strip_prefix("# velors-persistence v") else {
        return Ok((text.to_string(), true));
    };
    // Version first, before the header separator and
    // kind/bytes/crc: a too-new file reports too-new even
    // if its header scheme also changed or the header is
    // truncated before `---` (a generic "truncated" error
    // there read as ordinary corruption and let callers
    // roll back / quarantine over the newer save), and is
    // never treated as legacy/oldest. The envelope has
    // always carried this line, so an unparseable one is
    // malformed, not pre-versioning.
    let version_line = rest.lines().next().unwrap_or("");
    let version: u64 = version_line.trim().parse().map_err(|_| {
        version_malformed(
            "envelope FORMAT_VERSION",
            &format!("header version {version_line:?}"),
        )
    })?;
    if version == 0 {
        return Err(version_malformed(
            "envelope FORMAT_VERSION",
            "v0 was never written",
        ));
    }
    if version > u64::from(FORMAT_VERSION) {
        return Err(version_refused(
            "envelope FORMAT_VERSION",
            &version.to_string(),
            FORMAT_VERSION,
        ));
    }
    // An editor/transfer round-trip through Windows turns
    // every LF into CRLF (the BOM case above is the same
    // trip): accept the CRLF separator and normalise the
    // payload back before the length/CRC check, which were
    // computed over the LF form. Payload values escape CR
    // as %0D, so a literal CRLF in the payload can only be
    // that conversion, never writer output.
    let (header, payload) = match rest.split_once("\n---\r\n") {
        Some(found) => found,
        None => match rest.split_once("\n---\n") {
            Some(found) => found,
            None => {
                return Err(
                    "envelope header truncated".to_string()
                )
            }
        },
    };
    // `str::replace` allocates and copies the whole
    // payload even when nothing matches, so the common
    // LF save paid a full extra copy (on top of the
    // owned payload returned below) on every load.
    // Borrow it as-is; only a payload that actually
    // carries CRLF (including the mixed LF-separator
    // shape) pays the normalising copy.
    let payload: std::borrow::Cow<'_, str> =
        if payload.contains("\r\n") {
            std::borrow::Cow::Owned(
                payload.replace("\r\n", "\n"),
            )
        } else {
            std::borrow::Cow::Borrowed(payload)
        };
    let payload = &*payload;
    // Header validation as a closure so every failure
    // below can first be checked for a newer payload axis
    // (see the match after it): a torn envelope whose
    // payload says version=7 must refuse as too-new, not
    // read as ordinary CRC corruption the caller heals
    // over from an older .bak.
    let checked = (|| -> Result<(String, bool), String> {
    let mut bytes: Option<usize> = None;
    let mut crc: Option<u32> = None;
    let mut kind: Option<&str> = None;
    // First header line is the version, checked above.
    for line in header.lines().skip(1) {
        if let Some(v) = line.strip_prefix("bytes=") {
            if bytes.is_some() {
                return Err("envelope header duplicate bytes=".into());
            }
            bytes = v.trim().parse().ok();
            if bytes.is_none() {
                return Err("envelope header bad bytes=".into());
            }
        } else if let Some(v) = line.strip_prefix("crc32=") {
            if crc.is_some() {
                return Err("envelope header duplicate crc32=".into());
            }
            crc = u32::from_str_radix(v.trim(), 16).ok();
            if crc.is_none() {
                return Err("envelope header bad crc32=".into());
            }
        } else if let Some(v) = line.strip_prefix("kind=") {
            if kind.is_some() {
                return Err("envelope header duplicate kind=".into());
            }
            kind = Some(v.trim());
        } else {
            // An unknown header line is a header scheme this
            // binary does not understand; ignoring it could
            // drop a future required field. Refuse, do not
            // guess (a future writer bumps the version first).
            return Err(format!(
                "envelope header unknown line {line:?}"
            ));
        }
    }
    if let Some(expected) = expected {
        if kind != Some(expected) {
            return Err(format!(
                "envelope kind mismatch: expected {} got {}",
                expected,
                kind.unwrap_or("<none>")
            ));
        }
    }
    let (Some(bytes), Some(crc)) = (bytes, crc) else {
        return Err("envelope header missing bytes/crc32".to_string());
    };
    if payload.len() != bytes {
        return Err(format!(
            "envelope length mismatch: header {} actual {}",
            bytes,
            payload.len()
        ));
    }
    let actual = crc32(payload.as_bytes());
    if actual != crc {
        return Err(format!(
            "envelope crc32 mismatch: header {:08x} actual {:08x}",
            crc, actual
        ));
    }
    Ok((payload.to_string(), false))
    })();
    match checked {
        Ok(found) => Ok(found),
        Err(e) if is_save_version_refused(&e) => Err(e),
        Err(e) => {
            // Only positive payload evidence refuses (a
            // present newer/conflicting/malformed
            // `version=`), exactly like the save guard's
            // torn-envelope probe: ordinary corruption
            // whose payload lost the line still heals from
            // `.bak` instead of deadlocking. The kind that
            // decides the checked portion is the file's
            // own `kind=` when it has one, else the
            // caller's expected kind.
            let kind = envelope_kind_hint(header).or(expected);
            let portion =
                kv_payload_version_portion(payload, kind);
            match check_kv_payload_version(portion, true, "save") {
                Err(refusal) => Err(refusal),
                Ok(()) => Err(e),
            }
        }
    }
}

// ---------------------------------------------------------------------------
// key=value codec (shared by all records)
// ---------------------------------------------------------------------------

fn escape(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    escape_into(&mut out, value);
    out
}

/// Append `escape(value)` to `out` without a temporary
/// String. Every escaped char is ASCII and UTF-8
/// continuation bytes never collide with ASCII, so scan
/// bytes and copy the runs between specials as slices
/// instead of pushing char by char (the old loop paid a
/// decode + push for every byte of long values such as
/// stats JSON, and callers like `render_kv` then copied
/// the temporary again into the output).
fn escape_into(out: &mut String, value: &str) {
    escape_into_inner(out, value, false, false);
}

fn escape_into_inner(
    out: &mut String,
    value: &str,
    equals: bool,
    twice: bool,
) {
    let bytes = value.as_bytes();
    let mut run = 0;
    for (i, &b) in bytes.iter().enumerate() {
        // Bundle contents join on ';' (ItemRecord 7th
        // field), so a literal ';' in any field must not
        // survive. parse_kv trims each value, so escaping
        // every space keeps leading/trailing (and
        // all-space) values exact; legacy files with
        // literal spaces still decode as before.
        let code = match b {
            b'%' => "%25",
            b'\n' => "%0A",
            b'\r' => "%0D",
            b'\t' => "%09",
            b',' => "%2C",
            b'|' => "%7C",
            b';' => "%3B",
            b' ' => "%20",
            b'=' if equals => "%3D",
            _ => continue,
        };
        out.push_str(&value[run..i]);
        if twice {
            // Second layer, in the same pass (see
            // escape_into_twice): only the '%' the first
            // layer introduced is itself escaped.
            out.push_str("%25");
            out.push_str(&code[1..]);
        } else {
            out.push_str(code);
        }
        run = i + 1;
    }
    out.push_str(&value[run..]);
}

/// Escape a string that will sit in the *key* half of a
/// key=value line (gossip uuid suffix): `escape` plus `=`,
/// which would otherwise split the line early and let the
/// remainder overwrite/corrupt sibling keys. Done in the
/// same pass: the old `escape(..).replace('=', ..)` built
/// a second String and rescanned it for every extra key.
fn escape_key(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    escape_into_inner(&mut out, value, true, false);
    out
}

/// Append `escape(escape(value))` to `out` in one pass,
/// without the temporary String the nested call built
/// for every list item on save. Byte-identical: the
/// first layer escapes every special, so the only
/// special left in its output is the '%' starting each
/// `%XX` code, and the second layer maps exactly that
/// '%' to `%25` (`,` -> `%2C` -> `%252C`); non-specials
/// pass through both layers unchanged.
fn escape_into_twice(out: &mut String, value: &str) {
    escape_into_inner(out, value, false, true);
}

fn unescape(value: &str) -> String {
    // Byte-wise hex check, never a str slice: a corrupt
    // value like "%aé" put the old `&value[i + 1..i + 3]`
    // end inside the multibyte char and panicked the
    // whole decode instead of keeping the literal '%'.
    fn hex_val(b: u8) -> Option<u8> {
        match b {
            b'0'..=b'9' => Some(b - b'0'),
            b'a'..=b'f' => Some(b - b'a' + 10),
            b'A'..=b'F' => Some(b - b'A' + 10),
            _ => None,
        }
    }
    // Fast path: most values carry no escape at all, so
    // skip the byte Vec + lossy re-scan parse_kv would
    // otherwise pay for every key in every record.
    if !value.contains('%') {
        return value.to_string();
    }
    let bytes = value.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let (Some(hi), Some(lo)) =
                (hex_val(bytes[i + 1]), hex_val(bytes[i + 2]))
            {
                out.push((hi << 4) | lo);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

type Kv = BTreeMap<String, String>;

fn parse_kv(text: &str) -> Kv {
    // A BOM on a legacy headerless payload must not eat
    // the first key (usually `version=` or `username=`).
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut map = Kv::new();
    for line in text.lines() {
        let line = line.trim_end_matches('\r');
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if let Some((k, v)) = line.split_once('=') {
            map.insert(k.trim().to_string(), unescape(v.trim()));
        }
    }
    map
}

fn render_kv(pairs: &[(String, String)]) -> String {
    // Pre-size to the unescaped length (+2/line for '='
    // and '\n'); escapes only grow it from there, so the
    // common case never reallocates mid-render.
    let cap = pairs
        .iter()
        .fold(0usize, |acc, (k, v)| {
            acc.saturating_add(k.len() + v.len() + 2)
        });
    let mut out = String::with_capacity(cap);
    for (k, v) in pairs {
        out.push_str(k);
        out.push('=');
        escape_into(&mut out, v);
        out.push('\n');
    }
    out
}

fn get_f64(map: &Kv, key: &str) -> Option<f64> {
    map.get(key)
        .and_then(|v| v.parse::<f64>().ok())
        .filter(|v| v.is_finite())
}
fn get_i64(map: &Kv, key: &str) -> Option<i64> {
    map.get(key).and_then(|v| v.parse().ok())
}
/// Saturating i64 -> i32 for record fields stored as
/// i32 but decoded from a wider source (KV integer /
/// NBT Long): a bare `as i32` wrapped an out-of-range
/// corrupt value into a plausible small/negative one
/// (4294967297 -> 1), silently inventing state.
fn clamp_i32(v: i64) -> i32 {
    v.clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32
}
fn get_bool(map: &Kv, key: &str) -> Option<bool> {
    map.get(key).map(|v| v == "1" || v.eq_ignore_ascii_case("true"))
}
fn get_pos(map: &Kv, key: &str) -> Option<[f64; 3]> {
    let v = map.get(key)?;
    let mut it = v.split(',');
    let pos = [
        it.next()?.parse::<f64>().ok()?,
        it.next()?.parse::<f64>().ok()?,
        it.next()?.parse::<f64>().ok()?,
    ];
    // Exactly three components, like `nbt_block_pos` and
    // the villager gossip quintuple: a fourth component
    // (or a trailing comma) is a corrupt triple, not a
    // position to silently truncate -- the player decoder
    // already refuses a present-but-invalid `position=`
    // so the `.bak` copy can heal it, and truncation
    // bypassed that refusal with the first three numbers.
    if it.next().is_some() {
        return None;
    }
    pos.iter().all(|n| n.is_finite()).then_some(pos)
}
fn fmt_pos(p: [f64; 3]) -> String {
    format!("{},{},{}", p[0], p[1], p[2])
}
fn fmt_block_pos(p: [i32; 3]) -> String {
    format!("{},{},{}", p[0], p[1], p[2])
}
fn parse_block_pos(v: &str) -> Option<[i32; 3]> {
    let mut it = v.split(',');
    let pos = [
        it.next()?.parse().ok()?,
        it.next()?.parse().ok()?,
        it.next()?.parse().ok()?,
    ];
    // Exactly three, as in `get_pos`: a villager bed /
    // workstation / bell with a fourth component is
    // corrupt and must decode as absent, not truncated.
    if it.next().is_some() {
        return None;
    }
    Some(pos)
}

/// Lists need their items' commas to survive both render_kv's and
/// parse_kv's escape layers, so each item is escaped twice here
/// (three layers total on disk) and unescaped twice in take_list.
fn push_list(pairs: &mut Vec<(String, String)>, key: &str, items: &[String]) {
    // Build the joined value in place: collecting a
    // Vec<String> only to join it allocated once per
    // item plus the join copy on every list save, and
    // the double escape below likewise writes both
    // layers straight into `joined` instead of a
    // temporary String per item.
    let mut joined = String::with_capacity(
        items.iter().fold(0usize, |acc, s| {
            acc.saturating_add(s.len() + 1)
        }),
    );
    for (i, s) in items.iter().enumerate() {
        if i > 0 {
            joined.push(',');
        }
        escape_into_twice(&mut joined, s);
    }
    pairs.push((key.to_string(), joined));
    // A lone empty item joins to "" — indistinguishable from
    // an empty list on decode. Mark just that ambiguous case
    // with a count key (absent in legacy files, which keep
    // decoding "" as an empty list).
    if items.len() == 1 && items[0].is_empty() {
        pairs.push((format!("{}.count", key), "1".to_string()));
    }
}
fn take_list(map: &Kv, key: &str) -> Vec<String> {
    match map.get(key) {
        Some(v) if !v.is_empty() => {
            v.split(',').map(|s| unescape(&unescape(s))).collect()
        }
        Some(_) if map.get(&format!("{}.count", key))
            .is_some_and(|c| c == "1") =>
        {
            vec![String::new()]
        }
        _ => Vec::new(),
    }
}

// ---------------------------------------------------------------------------
// Items (shared by player inventory and entity equipment)
// ---------------------------------------------------------------------------

/// Deepest bundle nesting kept on disk, in both KV and NBT:
/// an item at this depth (top-level item = depth 0) is written
/// and read with an empty `bundle`, so a hostile/corrupt save
/// (or a bundle-in-bundle cycle built in memory) cannot recurse
/// without bound. Contents past the cap are dropped, not an
/// error, matching this module's field-by-field tolerance.
pub const MAX_BUNDLE_DEPTH: usize = 8;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ItemRecord {
    pub name: String,
    pub count: i32,
    pub meta: u32,
    /// Side-table damage (Inventory.damage), 0 = undamaged.
    pub damage: i64,
    /// (enchant name, level) from Inventory.enchantments.
    pub enchants: Vec<(String, i32)>,
    /// Anvil custom name (server item_names side table).
    pub custom_name: Option<String>,
    /// Banner patterns (loom), (pattern id, dye meta) in
    /// application/display order. Empty = none. Mirrors
    /// `containers::StackRecordParts::patterns`
    /// field-for-field. Persisted as KV field 8 /
    /// NBT `velors:patterns`; absent in pre-v3 records,
    /// which decode as empty. A malformed entry (no `:`,
    /// unparseable dye, empty id) is skipped on decode,
    /// like malformed enchants — never a whole-record drop.
    pub patterns: Vec<(String, u32)>,
    /// Raw LE item NBT, byte-identical to the live stack's
    /// `nbt` (`packets::ItemStack` / `containers::Stack`).
    /// `None` = no NBT; `Some(vec![])` encodes as absent
    /// and decodes back as `None`, never `Some(vec![])`.
    /// Mirrors `containers::StackRecordParts::nbt`.
    /// Persisted as KV field 9 (lowercase hex) /
    /// NBT `velors:rawNbt` ByteArray; absent in pre-v3
    /// records, which decode as `None`. Malformed or
    /// odd-length hex decodes as `None` for that record
    /// only, matching this module's field-by-field
    /// tolerance.
    pub nbt: Option<Vec<u8>>,
    /// Bundle contents, recursively: a contained item may itself
    /// be a bundle. Empty for non-bundle items. Persisted as the
    /// KV 7th field / NBT `BundleItems` list (see encode/decode).
    pub bundle: Vec<ItemRecord>,
    /// Bundle selected index into `bundle` (live
    /// `BundleData::selected` / `BundleContents::selected`:
    /// -1 = none, else the highlighted child). `None` is
    /// the -1 form, so `..ItemRecord::default()` can never
    /// invent a selection of child 0. Persisted as KV
    /// field 10 / NBT `velors:bundleSelected`; absent in
    /// pre-v4 records. A selection that is negative, past
    /// the decoded contents, or on an item whose contents
    /// were dropped at the nesting cap decodes as `None`,
    /// never a guessed child.
    pub bundle_selected: Option<i32>,
    /// Suspicious-stew flower (live server `stew_flowers`
    /// side map, e.g. `minecraft:poppy`): the effect
    /// carrier a crafted stew eats with. `None` = no
    /// flower (base-only stew, or any non-stew item).
    /// Persisted as KV field 11 / NBT
    /// `velors:stewFlower`; absent in pre-v4 records,
    /// empty string normalises to `None`.
    pub stew_flower: Option<String>,
    /// Held/dropped shulker-box contents, slot-exact:
    /// canonical form is empty (no contents / empty box /
    /// non-shulker item) or exactly [`SHULKER_SLOTS`]
    /// entries with `None` holes, so a stack keeps its
    /// slot across a restart instead of compacting.
    /// Children are full records (bundle children,
    /// patterns, raw NBT, their own shulker contents),
    /// bounded by the same nesting cap as `bundle`.
    /// Persisted as KV field 12 (`slot:child` entries) /
    /// NBT `velors:shulkerItems` (item compounds with a
    /// `Slot` byte); absent in pre-v4 records. Entries
    /// past slot 26, duplicate slots (first wins) and
    /// malformed children are skipped on decode, matching
    /// `containers::decode_shulker_contents` tolerance.
    pub shulker: Vec<Option<ItemRecord>>,
}

/// Slots in a shulker box; [`ItemRecord::shulker`]
/// canonical length when non-empty.
pub const SHULKER_SLOTS: usize = 27;

/// Lowercase hex for [`ItemRecord::nbt`] in KV field 9
/// (raw bytes are not UTF-8-safe, and the KV codec is
/// text). Empty bytes encode as the empty field.
fn encode_hex(bytes: &[u8]) -> String {
    // Lookup-table digits, not format!("{b:02x}") per byte:
    // that allocated a fresh String for every byte of raw
    // item NBT on each save.
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        out.push(char::from(HEX[usize::from(b >> 4)]));
        out.push(char::from(HEX[usize::from(b & 0x0F)]));
    }
    out
}

/// Inverse of [`encode_hex`]: empty, odd-length, or
/// non-hex input is `None` (absent/malformed raw NBT,
/// never `Some(vec![])`).
fn decode_hex(value: &str) -> Option<Vec<u8>> {
    if value.is_empty() || value.len() % 2 != 0 {
        return None;
    }
    let bytes = value.as_bytes();
    let mut out = Vec::with_capacity(value.len() / 2);
    for pair in bytes.chunks_exact(2) {
        let hi = char::from(pair[0]).to_digit(16)?;
        let lo = char::from(pair[1]).to_digit(16)?;
        out.push(((hi << 4) | lo) as u8);
    }
    Some(out)
}

/// A bundle child both decoders keep: KV `decode_depth`
/// and NBT `item_from_nbt_depth` drop an empty name or a
/// non-positive count. Writing such a child anyway
/// shifted every later child down one slot on load, so
/// `bundle_selected` highlighted a different item than
/// the one selected (its range check on decode cannot
/// see the shift). Encoders therefore write only
/// decodable children and remap the selection onto the
/// written list; valid bundles are byte-identical.
fn bundle_child_decodable(item: &ItemRecord) -> bool {
    !item.name.is_empty() && item.count > 0
}

/// `selected` as an index into the decodable children
/// of `bundle` (the list actually written), or `None`
/// when it is absent, out of range, or points at a
/// child that will not be written.
fn remapped_bundle_selected(
    bundle: &[ItemRecord],
    selected: Option<i32>,
) -> Option<i32> {
    let sel = usize::try_from(selected?).ok()?;
    if !bundle_child_decodable(bundle.get(sel)?) {
        return None;
    }
    let kept_before = bundle[..sel]
        .iter()
        .filter(|child| bundle_child_decodable(child))
        .count();
    i32::try_from(kept_before).ok()
}

impl ItemRecord {
    fn encode(&self) -> String {
        self.encode_depth(0)
    }
    fn encode_depth(&self, depth: usize) -> String {
        // Enchants, bundle and patterns are built in place:
        // the collect::<Vec<_>>().join(..) shape allocated a
        // format!/escape() String per entry, the Vec, and
        // then copied every entry again into the join, on
        // every item of every save. escape_into + write!
        // append straight to the field String; the bytes
        // are identical (same escapes, separators, order
        // and filtering).
        use std::fmt::Write as _;
        let mut ench = String::with_capacity(
            self.enchants.iter().fold(0usize, |acc, (n, _)| {
                acc.saturating_add(n.len() + 4)
            }),
        );
        for (i, (n, l)) in self.enchants.iter().enumerate() {
            if i > 0 {
                ench.push(',');
            }
            escape_into(&mut ench, n);
            let _ = write!(ench, ":{l}");
        }
        // 7th field: bundle contents, each child encoded then
        // escaped whole (its '|' ',' ';' become %7C %2C %3B),
        // joined on literal ';'. Empty when no contents (or past
        // MAX_BUNDLE_DEPTH), so pre-bundle 6-field readers just
        // see one extra empty field they ignore.
        let mut bundle = String::new();
        if depth < MAX_BUNDLE_DEPTH {
            let mut first = true;
            for item in self
                .bundle
                .iter()
                .filter(|item| bundle_child_decodable(item))
            {
                if !first {
                    bundle.push(';');
                }
                first = false;
                escape_into(
                    &mut bundle,
                    &item.encode_depth(depth + 1),
                );
            }
        }
        // 8th field: banner patterns, `escape(id):dye`
        // comma-joined like enchants (rsplit on decode, so
        // a `minecraft:` id prefix survives). 9th field:
        // raw NBT as lowercase hex, empty = None. Bundle
        // children recurse through encode_depth, so child
        // patterns/nbt ride inside the escaped bundle field.
        // Pre-v3 readers ignore both extra fields, which is
        // exactly why FORMAT_VERSION bumped to 3: they must
        // refuse the file, not load-and-drop.
        let mut patterns = String::with_capacity(
            self.patterns.iter().fold(0usize, |acc, (id, _)| {
                acc.saturating_add(id.len() + 4)
            }),
        );
        let mut first_pattern = true;
        for (id, dye) in self
            .patterns
            .iter()
            .filter(|(id, _)| !id.is_empty())
        {
            if !first_pattern {
                patterns.push(',');
            }
            first_pattern = false;
            escape_into(&mut patterns, id);
            let _ = write!(patterns, ":{dye}");
        }
        let nbt = self
            .nbt
            .as_deref()
            .map(encode_hex)
            .unwrap_or_default();
        // 10th/11th/12th fields (v4): bundle selected
        // index (empty = none; only a valid index into the
        // contents actually written, so a selection cannot
        // outlive contents dropped at the nesting cap),
        // stew flower (escaped), and shulker contents as
        // `slot:escaped(child)` entries joined on ';' like
        // bundle children. Pre-v4 readers ignore all three,
        // which is exactly why FORMAT_VERSION bumped to 4.
        let bundle_selected = if depth < MAX_BUNDLE_DEPTH {
            remapped_bundle_selected(
                &self.bundle,
                self.bundle_selected,
            )
            .map(|sel| sel.to_string())
            .unwrap_or_default()
        } else {
            String::new()
        };
        let stew_flower = escape(
            self.stew_flower.as_deref().unwrap_or(""),
        );
        // Slot selection is Velors's
        // (`item_nbt::encode_slot_list`), the same owner as the
        // NBT shulker list; only the first SHULKER_SLOTS entries
        // have a saved form, written `slot:escaped(child)`.
        let shulker = if depth >= MAX_BUNDLE_DEPTH {
            String::new()
        } else {
            velors_items::item_nbt::encode_slot_list(
                &self.shulker[..self.shulker.len().min(SHULKER_SLOTS)],
                |item| Some(escape(&item.encode_depth(depth + 1))),
                |child, slot| format!("{slot}:{child}"),
            )
            .join(";")
        };
        // Fields are escaped individually; render_kv escapes the
        // whole value again, parse_kv undoes one layer.
        format!(
            "{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}",
            escape(&self.name),
            self.count,
            self.meta,
            self.damage,
            ench,
            escape(self.custom_name.as_deref().unwrap_or("")),
            bundle,
            patterns,
            nbt,
            bundle_selected,
            stew_flower,
            shulker
        )
    }
    fn decode(value: &str) -> Option<ItemRecord> {
        Self::decode_depth(value, 0)
    }
    fn decode_depth(value: &str, depth: usize) -> Option<ItemRecord> {
        // Legacy tolerance: a bare item name means count 1.
        let mut f = value.split('|');
        let name = unescape(f.next()?);
        if name.is_empty() {
            return None;
        }
        let count: i32 = f.next().and_then(|v| v.parse().ok()).unwrap_or(1);
        if count <= 0 {
            return None;
        }
        let meta: u32 = f.next().and_then(|v| v.parse().ok()).unwrap_or(0);
        let damage: i64 =
            f.next().and_then(|v| v.parse().ok()).unwrap_or(0);
        let enchants = f
            .next()
            .map(|v| {
                v.split(',')
                    .filter(|s| !s.is_empty())
                    .filter_map(|s| {
                        let (n, l) = s.rsplit_once(':')?;
                        Some((unescape(n), l.parse().ok()?))
                    })
                    .collect()
            })
            .unwrap_or_default();
        let custom = f.next().map(unescape).filter(|s| !s.is_empty());
        // 7th field (absent in legacy 6-field records): bundle
        // contents joined on ';', each child escaped whole, so
        // unescape once and decode recursively.
        let bundle = match f.next() {
            Some(v) if depth < MAX_BUNDLE_DEPTH && !v.is_empty() => v
                .split(';')
                .filter(|s| !s.is_empty())
                .filter_map(|s| {
                    Self::decode_depth(&unescape(s), depth + 1)
                })
                .collect(),
            _ => Vec::new(),
        };
        // 8th/9th fields (absent in legacy 6/7-field
        // records): patterns and raw-NBT hex. Malformed
        // entries are skipped / decode as None for this
        // record only (see the field docs).
        let patterns = f
            .next()
            .map(|v| {
                v.split(',')
                    .filter(|s| !s.is_empty())
                    .filter_map(|s| {
                        let (id, dye) = s.rsplit_once(':')?;
                        let id = unescape(id);
                        if id.is_empty() {
                            return None;
                        }
                        Some((id, dye.parse().ok()?))
                    })
                    .collect()
            })
            .unwrap_or_default();
        let nbt = f.next().and_then(decode_hex);
        // 10th/11th/12th fields (absent in pre-v4 records):
        // selected index (validated against the decoded
        // contents: a malformed child skipped above can
        // shrink them, and a dangling selection must not
        // highlight a different child), stew flower, and
        // slot-exact shulker contents. Malformed entries
        // skip field-locally, never the whole record.
        let bundle_selected = f
            .next()
            .and_then(|v| v.parse::<i32>().ok())
            .filter(|sel| {
                *sel >= 0 && (*sel as usize) < bundle.len()
            });
        let stew_flower = f
            .next()
            .map(unescape)
            .filter(|v| !v.is_empty());
        let mut shulker: Vec<Option<ItemRecord>> = Vec::new();
        if depth < MAX_BUNDLE_DEPTH {
            if let Some(v) = f.next() {
                // Slot validation is Velors's
                // (`item_nbt::decode_slot_list_first`), the same
                // owner as the NBT shulker list: explicit
                // in-range slot only, first decodable entry
                // wins, never overwritten (containers parity).
                // Slot digits precede the first ':'; the escaped
                // child may carry later ':'s (namespaced ids)
                // untouched.
                let entries: Vec<&str> =
                    v.split(';').filter(|e| !e.is_empty()).collect();
                shulker =
                    velors_items::item_nbt::decode_slot_list_first(
                        Some(&entries),
                        SHULKER_SLOTS,
                        false,
                        |entry| {
                            entry
                                .split_once(':')
                                .and_then(|(slot, _)| {
                                    slot.parse::<usize>().ok()
                                })
                                .map(Some)
                        },
                        |entry| {
                            let (_, child) = entry.split_once(':')?;
                            Self::decode_depth(
                                &unescape(child),
                                depth + 1,
                            )
                        },
                    );
                // All-malformed contents are the empty
                // canonical form, not 27 holes.
                if shulker.iter().all(Option::is_none) {
                    shulker = Vec::new();
                }
            }
        }
        Some(ItemRecord {
            name,
            count,
            meta,
            damage,
            enchants,
            custom_name: custom,
            patterns,
            nbt,
            bundle,
            bundle_selected,
            stew_flower,
            shulker,
        })
    }
}

fn push_slots(
    pairs: &mut Vec<(String, String)>,
    prefix: &str,
    slots: &[Option<ItemRecord>],
) {
    for (i, slot) in slots.iter().enumerate() {
        if let Some(item) = slot {
            pairs.push((format!("{}.{}", prefix, i), item.encode()));
        }
    }
}

fn take_slots(map: &Kv, prefix: &str, count: usize) -> Vec<Option<ItemRecord>> {
    let mut out = vec![None; count];
    for (i, slot) in out.iter_mut().enumerate() {
        if let Some(v) = map.get(&format!("{}.{}", prefix, i)) {
            *slot = ItemRecord::decode(v);
        }
    }
    out
}

// ---------------------------------------------------------------------------
// Player record
// ---------------------------------------------------------------------------

/// Complete player state. Mirrors `Player` + `PlayerState` +
/// `Inventory` side tables; session-only state (windows, chunk
/// queues, riding, blocking) is deliberately absent.
#[derive(Clone, Debug, PartialEq)]
pub struct PlayerRecord {
    pub username: String,
    /// 32 lowercase hex chars; empty/all-zero for offline legacy.
    pub uuid_hex: String,
    pub gamemode: i32,
    pub dimension: i32,
    pub position: [f64; 3],
    pub yaw: f64,
    pub pitch: f64,
    pub head_yaw: f64,
    pub flying: bool,
    pub health: f64,
    pub hunger: f64,
    pub saturation: f64,
    pub exhaustion: f64,
    pub absorption: f64,
    pub xp_total: i64,
    pub air_ticks: i32,
    pub fire_ticks: i64,
    pub selected_slot: usize,
    pub spawnpoint: Option<([f64; 3], i32)>,
    pub spawnpoint_kind: i32,
    pub dimension_positions: Vec<(i32, [f64; 3])>,
    /// (effect name, amplifier, ticks left)
    pub effects: Vec<(String, i32, i64)>,
    pub tags: Vec<String>,
    pub team: Option<String>,
    pub advancements: Vec<String>,
    pub recipes: Vec<String>,
    pub enchant_seed: i64,
    /// Velors statistics JSON (`Stats::to_json` shape), the
    /// persisted form of `Player::stats`; empty = none saved.
    /// Legacy `time-since-rest` / `timeSinceRest` saves migrate
    /// into its `minecraft:time_since_rest` counter on decode.
    pub stats_json: String,
    pub inventory: Vec<Option<ItemRecord>>, // 36
    pub armor: Vec<Option<ItemRecord>>,     // 4
    pub offhand: Vec<Option<ItemRecord>>,   // 1
    pub cursor: Option<ItemRecord>,
    pub crafting: Vec<Option<ItemRecord>>, // 4
    /// Legacy player-level bundle contents: decode-only. Old
    /// saves carry `bundle.<i>` KV keys / a player-level NBT
    /// `BundleItems` list and still load into here, but neither
    /// encoder writes it any more — bundle contents now live on
    /// the bundle item itself ([`ItemRecord::bundle`]), so the
    /// caller must migrate these into that item on load or they
    /// are dropped on the next save.
    pub bundle: Vec<ItemRecord>,
    pub saved_unix: u64,
    /// Unknown keys from a newer format, preserved on re-save.
    pub extra: Vec<(String, String)>,
}

impl Default for PlayerRecord {
    fn default() -> Self {
        PlayerRecord {
            username: String::new(),
            uuid_hex: String::new(),
            gamemode: 0,
            dimension: 0,
            position: [0.5, 64.0, 0.5],
            yaw: 0.0,
            pitch: 0.0,
            head_yaw: 0.0,
            flying: false,
            health: 20.0,
            hunger: 20.0,
            saturation: 5.0,
            exhaustion: 0.0,
            absorption: 0.0,
            xp_total: 0,
            air_ticks: 300,
            fire_ticks: 0,
            selected_slot: 0,
            spawnpoint: None,
            spawnpoint_kind: 0,
            dimension_positions: Vec::new(),
            effects: Vec::new(),
            tags: Vec::new(),
            team: None,
            advancements: Vec::new(),
            recipes: Vec::new(),
            enchant_seed: 0,
            stats_json: String::new(),
            inventory: vec![None; 36],
            armor: vec![None; 4],
            offhand: vec![None; 1],
            cursor: None,
            crafting: vec![None; 4],
            bundle: Vec::new(),
            saved_unix: 0,
            extra: Vec::new(),
        }
    }
}

/// Known-key test for forward-compat `extra` preservation: entries
/// ending in `.` are prefixes (`inventory.`), the rest are exact
/// keys. Plain `starts_with` used to swallow unknown future keys
/// like `team-name`/`cursor-style`/`tags-v2` as if they were the
/// known `team`/`cursor`/`tags`, dropping them on re-save.
fn is_known_key(known: &[&str], key: &str) -> bool {
    known.iter().any(|pre| {
        if pre.ends_with('.') {
            key.starts_with(pre)
        } else {
            key == *pre
        }
    })
}

const PLAYER_KNOWN_PREFIXES: &[&str] = &[
    "version", "username", "uuid", "gamemode", "dimension", "position",
    "yaw", "pitch", "head-yaw", "flying", "health", "hunger",
    "saturation", "exhaustion", "absorption", "xp-total", "air-ticks",
    "fire-ticks", "selected-slot", "spawnpoint", "spawnpoint-dimension", "spawnpoint-kind",
    "dimension-position.", "effect.", "tags", "tags.count", "team",
    "advancements", "advancements.count", "recipes", "recipes.count",
    "enchant-seed", "time-since-rest", "stats", "inventory.",
    "armor.", "offhand.", "cursor", "crafting.", "bundle.",
    "saved-unix", "extra.",
];

/// Legacy `time-since-rest`/`timeSinceRest` value as Velors
/// statistics JSON, clamped to the i32 counter range.
fn legacy_stats_json(rest: u64) -> String {
    let mut stats = velors_gameplay::stats::Stats::default();
    stats.set_received(
        "custom".into(),
        "time_since_rest".into(),
        rest.min(i32::MAX as u64) as i32,
    );
    stats.to_json().to_string()
}

impl PlayerRecord {
    pub fn encode(&self) -> String {
        let mut p: Vec<(String, String)> = Vec::new();
        let mut kv = |k: &str, v: String| p.push((k.to_string(), v));
        kv("version", FORMAT_VERSION.to_string());
        kv("username", self.username.clone());
        kv("uuid", self.uuid_hex.clone());
        kv("gamemode", self.gamemode.to_string());
        kv("dimension", self.dimension.to_string());
        kv("position", fmt_pos(self.position));
        kv("yaw", self.yaw.to_string());
        kv("pitch", self.pitch.to_string());
        kv("head-yaw", self.head_yaw.to_string());
        kv("flying", (self.flying as u8).to_string());
        kv("health", self.health.to_string());
        kv("hunger", self.hunger.to_string());
        kv("saturation", self.saturation.to_string());
        kv("exhaustion", self.exhaustion.to_string());
        kv("absorption", self.absorption.to_string());
        kv("xp-total", self.xp_total.to_string());
        kv("air-ticks", self.air_ticks.to_string());
        kv("fire-ticks", self.fire_ticks.to_string());
        kv("selected-slot", self.selected_slot.to_string());
        if let Some((pos, dim)) = self.spawnpoint {
            kv("spawnpoint", fmt_pos(pos));
            kv("spawnpoint-dimension", dim.to_string());
            kv("spawnpoint-kind", self.spawnpoint_kind.to_string());
        }
        for (dim, pos) in &self.dimension_positions {
            kv(&format!("dimension-position.{}", dim), fmt_pos(*pos));
        }
        for (i, (name, amp, ticks)) in self.effects.iter().enumerate() {
            kv(
                &format!("effect.{}", i),
                format!("{}|{}|{}", escape(name), amp, ticks),
            );
        }
        kv("enchant-seed", self.enchant_seed.to_string());
        if !self.stats_json.is_empty() {
            kv("stats", self.stats_json.clone());
        }
        kv("saved-unix", self.saved_unix.to_string());
        if let Some(team) = &self.team {
            kv("team", team.clone());
        }
        push_list(&mut p, "tags", &self.tags);
        push_list(&mut p, "advancements", &self.advancements);
        push_list(&mut p, "recipes", &self.recipes);
        // Fixed slot counts (see the field docs), capped
        // like entity armor / piglin inventory: slots past
        // the cap were written, ignored by decode, and
        // swallowed as known keys instead of reaching
        // `extra` — silent loss either way, so never write
        // them.
        push_slots(&mut p, "inventory",
            &self.inventory[..self.inventory.len().min(36)]);
        push_slots(&mut p, "armor",
            &self.armor[..self.armor.len().min(4)]);
        push_slots(&mut p, "offhand",
            &self.offhand[..self.offhand.len().min(1)]);
        push_slots(&mut p, "crafting",
            &self.crafting[..self.crafting.len().min(4)]);
        if let Some(cursor) = &self.cursor {
            p.push(("cursor".to_string(), cursor.encode()));
        }
        // Legacy `bundle.<i>` keys are decode-only (see the
        // field doc): contents ride on the bundle item now.
        // "bundle." stays in PLAYER_KNOWN_PREFIXES so a loaded
        // legacy key is not resurrected via `extra`.
        // Extra pairs ride indexed (`extra.<i>=<key>|<value>`,
        // both halves escaped), exactly like EntityRecord:
        // raw key=value lines let an extra key collide with
        // a real field (`health`, `version` — a conflicting
        // duplicate `version=` made our own save refuse),
        // inject lines via an embedded newline/`=`, and
        // collapsed duplicates/order in the BTreeMap. This
        // matters beyond hand-crafted records: NBT
        // `velors:extra` entries reach here verbatim, so a
        // crafted player NBT could poison the KV copy on
        // the next paired save. Legacy raw unknown keys
        // still decode into `extra` (see decode) and
        // re-save in this form.
        for (i, (k, v)) in self.extra.iter().enumerate() {
            p.push((
                format!("extra.{}", i),
                format!("{}|{}", escape_key(k), escape(v)),
            ));
        }
        wrap_envelope("player", &render_kv(&p))
    }

    /// Decode v3 (enveloped; v1/v2 envelopes still load) and
    /// legacy v1 (plain key=value with
    /// username/uuid/gamemode/health/hunger/dimension/position).
    /// Invalid numbers fall back to defaults field-by-field; a
    /// missing username or a non-finite position is an error.
    pub fn decode(text: &str) -> Result<PlayerRecord, String> {
        let (payload, legacy) =
            unwrap_envelope_for(text, Some("player"))?;
        check_kv_payload_version(&payload, legacy, "player")?;
        let map = parse_kv(&payload);
        let username = map
            .get("username")
            .cloned()
            .filter(|s| !s.is_empty())
            .ok_or_else(|| "player record missing username".to_string())?;
        let mut rec = PlayerRecord {
            username,
            uuid_hex: map.get("uuid").cloned().unwrap_or_default(),
            ..PlayerRecord::default()
        };
        rec.gamemode = velors_core::game_mode::GameMode::from_id_clamped(
            get_i64(&map, "gamemode")
                .unwrap_or(0)
                .clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32,
        )
        .id();
        rec.dimension =
            get_i64(&map, "dimension").unwrap_or(0).clamp(0, 2) as i32;
        if let Some(pos) = get_pos(&map, "position") {
            rec.position = pos;
        } else if map.contains_key("position") {
            return Err("player record position is not finite".to_string());
        }
        rec.yaw = get_f64(&map, "yaw").unwrap_or(0.0);
        rec.pitch = get_f64(&map, "pitch").unwrap_or(0.0).clamp(-90.0, 90.0);
        rec.head_yaw = get_f64(&map, "head-yaw").unwrap_or(rec.yaw);
        rec.flying = get_bool(&map, "flying").unwrap_or(false);
        rec.health = get_f64(&map, "health").unwrap_or(20.0).clamp(0.0, 1024.0);
        rec.hunger = get_f64(&map, "hunger").unwrap_or(20.0).clamp(0.0, 20.0);
        rec.saturation =
            get_f64(&map, "saturation").unwrap_or(5.0).clamp(0.0, 20.0);
        rec.exhaustion =
            get_f64(&map, "exhaustion").unwrap_or(0.0).clamp(0.0, 40.0);
        rec.absorption =
            get_f64(&map, "absorption").unwrap_or(0.0).clamp(0.0, 1024.0);
        rec.xp_total = get_i64(&map, "xp-total").unwrap_or(0).max(0);
        rec.air_ticks =
            get_i64(&map, "air-ticks").unwrap_or(300).clamp(-20, 300) as i32;
        rec.fire_ticks = get_i64(&map, "fire-ticks").unwrap_or(0).max(0);
        rec.selected_slot = (get_i64(&map, "selected-slot").unwrap_or(0)
            .clamp(0, 8)) as usize;
        if let Some(pos) = get_pos(&map, "spawnpoint") {
            let dim = get_i64(&map, "spawnpoint-dimension")
                .unwrap_or(0)
                .clamp(0, 2) as i32;
            rec.spawnpoint = Some((pos, dim));
            rec.spawnpoint_kind = get_i64(&map, "spawnpoint-kind")
                .unwrap_or(0).clamp(0, 2) as i32;
        }
        for dim in 0..3 {
            if let Some(pos) =
                get_pos(&map, &format!("dimension-position.{}", dim))
            {
                rec.dimension_positions.push((dim, pos));
            }
        }
        // No fixed cap: the loop breaks at the first
        // missing index, so it is bounded by the map size;
        // the old 256 cap silently dropped further effects
        // that encode had written (and that the NBT form
        // keeps), so the paired copies diverged.
        for i in 0usize.. {
            let Some(v) = map.get(&format!("effect.{}", i)) else {
                break;
            };
            let mut f = v.split('|');
            if let (Some(name), Some(amp), Some(ticks)) = (
                f.next().map(unescape),
                f.next().and_then(|s| s.parse::<i32>().ok()),
                f.next().and_then(|s| s.parse::<i64>().ok()),
            ) {
                if ticks > 0 {
                    rec.effects.push((name, amp.clamp(0, 255), ticks));
                }
            }
        }
        rec.tags = take_list(&map, "tags");
        rec.advancements = take_list(&map, "advancements");
        rec.recipes = take_list(&map, "recipes");
        rec.team = map.get("team").cloned().filter(|s| !s.is_empty());
        rec.enchant_seed = get_i64(&map, "enchant-seed").unwrap_or(0);
        // Full u64 range (like entity growth / piglin
        // deadlines): get_i64 turned values past i64::MAX
        // into 0 — for `saved-unix` that also broke
        // load_player_format's newer-copy comparison.
        // Negative/corrupt still reads as 0.
        let get_u64 = |key: &str| {
            map.get(key)
                .and_then(|v| v.parse::<u64>().ok())
                .unwrap_or(0)
        };
        rec.stats_json = map.get("stats").cloned().unwrap_or_default();
        if rec.stats_json.is_empty() {
            // Legacy save: only the rest counter was persisted.
            let rest = get_u64("time-since-rest");
            if rest > 0 {
                rec.stats_json = legacy_stats_json(rest);
            }
        }
        rec.saved_unix = get_u64("saved-unix");
        rec.inventory = take_slots(&map, "inventory", 36);
        rec.armor = take_slots(&map, "armor", 4);
        rec.offhand = take_slots(&map, "offhand", 1);
        rec.crafting = take_slots(&map, "crafting", 4);
        rec.cursor = map.get("cursor").and_then(|v| ItemRecord::decode(v));
        for i in 0..1024 {
            let Some(v) = map.get(&format!("bundle.{}", i)) else {
                break;
            };
            if let Some(item) = ItemRecord::decode(v) {
                rec.bundle.push(item);
            }
        }
        // Indexed extra pairs first, in written order
        // (duplicates intact); a corrupt entry (no `|`) is
        // skipped, not fatal. Then legacy raw unknown
        // keys, in BTreeMap (sorted) order as before.
        let mut extra: Vec<(String, String)> = Vec::new();
        for i in 0usize.. {
            let Some(raw) = map.get(&format!("extra.{}", i)) else {
                break;
            };
            if let Some((k, v)) = raw.split_once('|') {
                extra.push((unescape(k), unescape(v)));
            }
        }
        extra.extend(
            map.iter()
                .filter(|(k, _)| {
                    !is_known_key(PLAYER_KNOWN_PREFIXES, k)
                })
                .map(|(k, v)| (k.clone(), v.clone())),
        );
        rec.extra = extra;
        Ok(rec)
    }
}

/// Collision-free player file name: sanitised username + 8 hex of
/// the uuid (or of a username hash for offline/legacy players).
/// The old `<sanitised>.txt` scheme collided for names differing
/// only in punctuation or case (the latter on Windows/macOS).
pub fn player_file_name(username: &str, uuid_hex: &str) -> String {
    let uuid_clean: String = uuid_hex
        .chars()
        .filter(|c| c.is_ascii_hexdigit())
        .collect::<String>()
        .to_ascii_lowercase();
    let suffix = if uuid_clean.len() >= 8
        && uuid_clean.chars().any(|c| c != '0')
    {
        uuid_clean[..8].to_string()
    } else {
        format!(
            "{:08x}",
            (fnv1a64(username.to_ascii_lowercase().as_bytes()) >> 32) as u32
        )
    };
    let mut stem = safe_component(username, "player");
    // `safe_component` caps the stem alone at 255 bytes,
    // but the composed name must fit NAME_MAX with its
    // `.bak` copy beside it: 63 four-byte chars are a
    // 252-byte stem, so `-<8 hex>.txt` made a 265-byte
    // file name (269 as `.bak`) and every save of such a
    // player failed ENAMETOOLONG. Trim whole chars until
    // stem + `-<8 hex>.txt` + `.bak` fits; only names
    // that were already uncreatable change, and the
    // suffix (uuid / full-username hash) still separates
    // players whose stems now share a prefix.
    while stem.len() > 255 - 13 - 4 {
        stem.pop();
    }
    format!("{}-{}.txt", stem, suffix)
}

/// Pre-v2 file name, for migration reads.
pub fn legacy_player_file_name(username: &str) -> String {
    let safe: String = username
        .chars()
        .map(|c| if c.is_alphanumeric() || c == '_' { c } else { '_' })
        .collect();
    format!("{}.txt", safe)
}

/// Refuse a player save when ANY existing copy (KV, NBT,
/// or the legacy KV name, each with its `.bak`) is
/// version-refused. Guarding only the representation being
/// written left the server's gated one-representation
/// saves able to strand/downgrade a newer sibling: the
/// pair then loads as the older copy forever.
fn guard_player_copies(
    players_dir: &Path,
    record: &PlayerRecord,
) -> std::io::Result<()> {
    guard_no_newer_save(
        &players_dir.join(player_file_name(
            &record.username,
            &record.uuid_hex,
        )),
        true,
    )?;
    guard_no_newer_save(
        &players_dir.join(player_nbt_file_name(
            &record.username,
            &record.uuid_hex,
        )),
        false,
    )?;
    guard_no_newer_save(
        &players_dir
            .join(legacy_player_file_name(&record.username)),
        true,
    )
}

/// Write only the legacy KV text file. Prefer
/// [`save_player_format`]; this stays for migration tooling
/// and tests that exercise the KV heal path in isolation.
/// Still refusal-guards the NBT and legacy copies (see
/// [`guard_player_copies`]): writing one representation
/// beside a newer sibling is a downgrade either way.
pub fn save_player_kv(
    players_dir: &Path,
    record: &PlayerRecord,
    options: AtomicOptions,
) -> std::io::Result<PathBuf> {
    let path = players_dir
        .join(player_file_name(&record.username, &record.uuid_hex));
    guard_player_copies(players_dir, record)?;
    atomic_write_str(&path, &record.encode(), options)?;
    Ok(path)
}

/// Save a player in the representation(s) `format` selects.
/// `Both` writes NBT first — it is the load-preferred
/// copy, so a crash between the two writes leaves the
/// newer record in the copy a plain NBT-first load
/// returns, never a newer KV masked by a stale NBT — and
/// attempts both writes even if the first fails (the
/// two files cannot commit atomically together; a torn pair
/// still loads, newer `saved_unix` first) and returns the
/// first error — except a version-refused existing copy on
/// either axis, which refuses the whole save before any
/// write, so the older representation cannot downgrade the
/// newer one. Both copies are guarded even when `format`
/// writes only one: a kv-only save beside a newer NBT copy
/// would still leave a downgraded pair behind. The
/// returned path is the KV file when KV is written, else
/// the NBT file.
pub fn save_player_format(
    players_dir: &Path,
    record: &PlayerRecord,
    options: AtomicOptions,
    format: PersistenceFormat,
) -> std::io::Result<PathBuf> {
    // All copies, legacy included, before any write: the
    // per-representation saves re-guard, but discovering a
    // refused legacy copy only inside a later write would
    // leave an earlier representation already saved
    // beside the refused copy.
    guard_player_copies(players_dir, record)?;
    let mut first_error: Option<std::io::Error> = None;
    let mut written: Option<PathBuf> = None;
    // NBT first (see the doc above); the returned path
    // stays the KV file when KV is written.
    if format.writes_nbt() {
        match save_player_nbt(players_dir, record, options) {
            Ok(path) => written = Some(path),
            Err(e) => first_error = Some(e),
        }
    }
    if format.writes_kv() {
        match save_player_kv(players_dir, record, options) {
            Ok(path) => written = Some(path),
            Err(e) => {
                if first_error.is_none() {
                    first_error = Some(e);
                }
            }
        }
    }
    match (written, first_error) {
        (Some(path), None) => Ok(path),
        (_, Some(e)) => Err(e),
        // Both/Nbt/Kv each write at least one representation.
        (None, None) => unreachable!("format writes nothing"),
    }
}

/// Save a player as legacy KV text only (migration /
/// tooling primitive; the server saves through
/// [`save_player_format`]). Do NOT widen this to `both`:
/// `kv`-only exclusivity depends on it staying KV-only.
pub fn save_player(
    players_dir: &Path,
    record: &PlayerRecord,
    options: AtomicOptions,
) -> std::io::Result<PathBuf> {
    save_player_kv(players_dir, record, options)
}

/// Load a player from the legacy KV text file only, healing
/// from `.bak` when the main file is torn, and falling back
/// to the legacy file name (itself checked the same way:
/// `.bak` recovery and version refusal included, where the
/// old bare read had neither). `Ok(None)` = no save exists
/// (new player); `Err` = a save exists but neither copy
/// decodes (caller quarantines only when the error is not
/// a version refusal, never silently resets). Prefer
/// [`load_player_format`], which tries NBT first.
pub fn load_player_kv(
    players_dir: &Path,
    username: &str,
    uuid_hex: &str,
) -> Result<Option<(PlayerRecord, RecoverySource)>, String> {
    let path = players_dir.join(player_file_name(username, uuid_hex));
    let decode = |bytes: &[u8]| -> Result<PlayerRecord, String> {
        let text = std::str::from_utf8(bytes)
            .map_err(|_| "not utf-8".to_string())?;
        PlayerRecord::decode(text)
    };
    // Checked form: a version-refused copy is an Err here,
    // never a .bak/legacy rollback over the newer save.
    if let Some(found) = read_decoded_checked(&path, &decode)? {
        if found.source == RecoverySource::Backup {
            // Heal the main file so the next crash still has a bak.
            let _ = atomic_write(&path, &found.bytes, AtomicOptions {
                backup: false,
            });
        }
        return Ok(Some((found.value, found.source)));
    }
    let legacy = players_dir.join(legacy_player_file_name(username));
    if legacy != path {
        if let Some(found) =
            read_decoded_checked(&legacy, &decode)?
        {
            if found.source == RecoverySource::Backup {
                let _ = atomic_write(
                    &legacy,
                    &found.bytes,
                    AtomicOptions { backup: false },
                );
            }
            return Ok(Some((found.value, found.source)));
        }
    }
    Ok(None)
}

/// Load a player from whichever representation holds the
/// newer record, independent of the configured save
/// format, so switching `persistence-format` never
/// strands a save or resurrects a stale copy: both copies
/// are probed, a strictly newer KV `saved_unix` beats the
/// NBT copy (a crash between the paired saves, or a
/// kv-only period before switching back, otherwise left
/// the stale NBT copy masking the newer KV one), and a
/// tie keeps the historical NBT preference (the paired
/// save writes NBT first, so a same-second torn pair
/// already holds the newer record in NBT). A corrupt copy
/// falls back to the valid one instead of failing the
/// join; a version-refused copy on EITHER axis never
/// falls back and is never masked by the other copy's
/// error (loading the older copy and re-saving would
/// downgrade the newer one, and a combined error string
/// would hide the refusal prefix callers branch on).
/// `Err` when every existing copy is undecodable or any
/// copy is version-refused (caller quarantines only
/// non-refusal errors, never silently resets). The
/// `format` argument is accepted for call-site symmetry
/// with [`save_player_format`] and future strictness; it
/// does not restrict which representations may be read.
pub fn load_player_format(
    players_dir: &Path,
    username: &str,
    uuid_hex: &str,
    _format: PersistenceFormat,
) -> Result<Option<(PlayerRecord, RecoverySource)>, String> {
    let nbt = load_player_nbt(players_dir, username, uuid_hex);
    let kv = load_player_kv(players_dir, username, uuid_hex);
    // A refusal on either axis refuses the load, with its
    // prefix at the head of the error (see the doc above).
    for result in [&nbt, &kv] {
        if let Err(e) = result {
            if is_save_version_refused(e) {
                return Err(e.clone());
            }
        }
    }
    match (nbt, kv) {
        (Ok(Some(nbt_found)), Ok(Some(kv_found))) => {
            if kv_found.0.saved_unix > nbt_found.0.saved_unix {
                Ok(Some(kv_found))
            } else {
                Ok(Some(nbt_found))
            }
        }
        (Ok(Some(found)), _) | (_, Ok(Some(found))) => {
            Ok(Some(found))
        }
        (Ok(None), Ok(None)) => Ok(None),
        (Err(nbt_error), Ok(None)) => Err(nbt_error),
        (Ok(None), Err(kv_error)) => Err(kv_error),
        (Err(nbt_error), Err(kv_error)) => Err(format!(
            "{nbt_error}; KV fallback also failed: {kv_error}"
        )),
    }
}

/// Load a player from legacy KV text only (the server
/// loads through [`load_player_format`]); widening this
/// to NBT-first would defeat `kv`-only mode.
pub fn load_player(
    players_dir: &Path,
    username: &str,
    uuid_hex: &str,
) -> Result<Option<(PlayerRecord, RecoverySource)>, String> {
    load_player_kv(players_dir, username, uuid_hex)
}

// ---------------------------------------------------------------------------
// Entity / villager / tamed records
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, Default, PartialEq)]
pub struct TradeOfferRecord {
    pub level: u8,
    pub buy: String,
    pub buy_count: i32,
    pub buy_b: Option<String>,
    pub buy_b_count: i32,
    pub sell: String,
    pub sell_count: i32,
    pub enchant: Option<(String, i32)>,
    pub uses: i32,
    pub max_uses: i32,
    pub demand: i32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct VillagerRecord {
    pub profession: String,
    pub level: u8,
    pub xp: i32,
    pub locked: bool,
    pub bed: Option<[i32; 3]>,
    pub workstation: Option<[i32; 3]>,
    pub bell: Option<[i32; 3]>,
    pub seeds: i32,
    pub trade_seed: u64,
    /// 072-villager-skins (legacy files: plains / seed roll).
    pub biome: String,
    pub skin_id: i32,
    pub food_level: i32,
    /// Wheat carried (farmer harvest/pickup, spent baking bread
    /// at the composter; entities::VillagerState::wheat). Kept
    /// apart from `food_level`: wheat is not food until baked.
    /// Legacy saves lack `villager.wheat` and decode as 0.
    pub wheat: i32,
    /// Bone meal carried (composter output;
    /// entities::VillagerState::bone_meal). Legacy saves lack
    /// `villager.bone-meal` and decode as 0.
    pub bone_meal: i32,
    pub restocks_today: u8,
    pub last_restock_day: i64,
    pub offers: Vec<TradeOfferRecord>,
    /// (player uuid hex, gossip values by GossipType index)
    pub gossips: Vec<(String, [i32; 5])>,
}

impl Default for VillagerRecord {
    fn default() -> Self {
        VillagerRecord {
            profession: "none".to_string(),
            level: 1,
            xp: 0,
            locked: false,
            bed: None,
            workstation: None,
            bell: None,
            seeds: 0,
            trade_seed: 0,
            biome: "plains".to_string(),
            skin_id: 0,
            food_level: 0,
            wheat: 0,
            bone_meal: 0,
            restocks_today: 0,
            last_restock_day: -1,
            offers: Vec::new(),
            gossips: Vec::new(),
        }
    }
}

/// Piglin admire/barter state (`entities::PiglinState` plus
/// `Mob::admire_until`, the admire deadline that lives on the
/// mob, not in `PiglinState`). Deadlines are absolute server
/// ticks, exactly as in memory: they only stay meaningful
/// across a restart while the world tick count is restored
/// with them (level-state `Time` / snapshot total-ticks), and
/// a deadline already in the past on load simply reads as
/// expired, matching the in-memory comparisons. `inventory`
/// is the 8-slot `SimpleContainer`, slot-preserving (holes
/// stay holes); callers converting the dense in-memory
/// `Vec<(String, u32)>` fill slots in order and read back the
/// occupied slots in order. Legacy entity records carry no
/// `piglin.*` KV keys and decode as `piglin: None`.
pub const PIGLIN_INVENTORY_SLOTS: usize = 8;

#[derive(Clone, Debug, PartialEq)]
pub struct PiglinRecord {
    /// Admired stack held in the off hand, if any.
    pub offhand: Option<ItemRecord>,
    /// 8 slots; shorter vecs are padded on decode and only
    /// the first [`PIGLIN_INVENTORY_SLOTS`] are ever written.
    pub inventory: Vec<Option<ItemRecord>>,
    /// `Mob::admire_until`: barter finishes at this tick.
    pub admire_until: u64,
    pub seen_admire_until: u64,
    pub admire_disabled_until: u64,
    pub ate_recently_until: u64,
    pub walk_off_until: u64,
    /// Tick the current reach-for-item started, if reaching.
    pub reach_since: Option<u64>,
    /// Hit while admiring: barter barred, currency consumed
    /// at finish (Velors `hit_stop`).
    pub hit_stop: bool,
}

impl Default for PiglinRecord {
    fn default() -> Self {
        PiglinRecord {
            offhand: None,
            inventory: vec![None; PIGLIN_INVENTORY_SLOTS],
            admire_until: 0,
            seen_admire_until: 0,
            admire_disabled_until: 0,
            ate_recently_until: 0,
            walk_off_until: 0,
            reach_since: None,
            hit_stop: false,
        }
    }
}

impl PiglinRecord {
    /// Holding anything observable (off hand or inventory).
    /// Deadlines alone are transient brain state and do not
    /// make an otherwise plain natural piglin persist-worthy,
    /// mirroring vanilla persistence-required on item pickup.
    pub fn has_items(&self) -> bool {
        self.offhand.is_some()
            || self.inventory.iter().any(Option::is_some)
    }
}

/// One persisted mob. Transient AI (path, target, goal, brain
/// memories, cooldowns) is intentionally not stored; everything a
/// player can observe or own is.
#[derive(Clone, Debug, PartialEq)]
pub struct EntityRecord {
    /// Stable across restarts (caller-minted, e.g. uuid hex).
    /// Runtime ids must never be persisted.
    pub stable_id: String,
    pub kind: String,
    pub dimension: i32,
    pub position: [f64; 3],
    pub velocity: [f64; 3],
    pub yaw: f64,
    pub pitch: f64,
    pub head_yaw: f64,
    pub health: f64,
    pub max_health: f64,
    pub baby: bool,
    pub growth: u64,
    pub persistent: bool,
    pub natural: bool,
    pub custom_name: Option<String>,
    pub tags: Vec<String>,
    pub team: Option<String>,
    pub color: i32,
    pub variant: i32,
    pub size: i32,
    pub scale: f64,
    pub sheared: bool,
    pub angry: bool,
    pub sitting: bool,
    pub saddled: bool,
    pub chested: bool,
    pub armored: bool,
    pub charged: bool,
    pub temper: i32,
    pub move_speed_mult: f64,
    pub jump_strength: f64,
    pub held_item: Option<ItemRecord>,
    pub armor: Vec<Option<ItemRecord>>, // 4
    pub held_block: Option<String>,
    pub xp_value: i32,
    pub home: [f64; 3],
    /// Tamed/broken owner by uuid+name (never runtime id).
    pub owner_uuid: Option<String>,
    pub owner_name: Option<String>,
    pub leashed_by_uuid: Option<String>,
    pub leashed_by_name: Option<String>,
    /// `velors:struct=<key>` materialisation key, when any.
    pub structure_key: Option<String>,
    /// Painting/item-frame attachment face (live
    /// `Mob::attached_face`: 2 north, 3 south, 4 west,
    /// 5 east, 0 down, 1 up); -1 = not attached.
    /// Persisted as KV `attached-face` / NBT
    /// `AttachedFace`; absent in pre-v5 records.
    pub attached_face: i32,
    /// Painting motive title, or boat/chest-boat wood
    /// variant for the drop item (live `Mob::motive`);
    /// empty for everything else. KV `motive` / NBT
    /// `Motive`; absent in pre-v5 records.
    pub motive: String,
    /// Item-frame displayed item (live
    /// `Mob::displayed_item`): (item name, meta, rotation
    /// 0-7). KV `displayed-item` (`name|meta|rotation`) /
    /// NBT `DisplayedItem` compound; absent in pre-v5
    /// records. An empty name decodes as `None`, never a
    /// nameless display; rotation wraps into 0..=7.
    pub displayed_item: Option<(String, u32, i32)>,
    /// Live `Mob::no_gravity` (attached paintings/frames,
    /// command-set). KV `no-gravity` / NBT `NoGravity`.
    pub no_gravity: bool,
    /// Ticks accumulated toward a conversion (live
    /// `Mob::conversion_ticks`: zombify/drown/stray, and
    /// >0 marks a zombie villager mid-cure); 0 = not
    /// converting. KV `conversion-ticks` / NBT
    /// `ConversionTicks`; absent in pre-v5 records.
    pub conversion_ticks: i64,
    /// Zombie-villager cure ticks REMAINING (live brain
    /// `curing` memory: `expires - now` at save time).
    /// `conversion_ticks` alone is only the curing flag
    /// (1) for a zombie villager -- the elapsed/remaining
    /// split lives in the brain, not that field -- so
    /// saving the flag restarted the cure from a fresh
    /// 3600..=6000 roll. 0 = not curing, or a pre-v6
    /// flag-only record whose remaining is unknown
    /// (restore falls back to a fresh roll for those);
    /// a curing save must write 1..=6000. KV
    /// `cure-ticks-remaining` / NBT `CureTicksRemaining`;
    /// absent in pre-v6 records. Decoders clamp to
    /// 0..=6000 (the vanilla cure-roll maximum).
    pub cure_ticks_remaining: i64,
    /// Weakness ticks left (live `Mob::weakness_ticks`,
    /// the zombie-villager curing gate). KV
    /// `weakness-ticks` / NBT `WeaknessTicks`.
    pub weakness_ticks: i64,
    /// Bee carrying nectar (live `Mob::has_nectar`).
    /// KV `has-nectar` / NBT `HasNectar`.
    pub has_nectar: bool,
    /// Absorption hearts pool (live `Mob::absorption`).
    /// KV `absorption` / NBT `AbsorptionAmount`.
    pub absorption: f64,
    /// Burning ticks left (live `Mob::fire_ticks`).
    /// KV `fire-ticks` / NBT `Fire`.
    pub fire_ticks: i64,
    /// Powder-snow freeze timer (live `Mob::freeze_ticks`,
    /// 0..=140 in the live model). KV `freeze-ticks` /
    /// NBT `FreezeTicks`.
    pub freeze_ticks: i64,
    /// Ticks out of water (live `Mob::air_ticks`; air
    /// left is 300 minus this, drowning past 300). KV
    /// `air-ticks` / NBT `AirTicks`.
    pub air_ticks: i64,
    /// Loot-pickup eligibility rolled at spawn (live
    /// `Mob::can_pick_up_loot`). KV `can-pick-up-loot` /
    /// NBT `CanPickUpLoot`.
    pub can_pick_up_loot: bool,
    pub villager: Option<VillagerRecord>,
    pub piglin: Option<PiglinRecord>,
    pub extra: Vec<(String, String)>,
}

impl Default for EntityRecord {
    fn default() -> Self {
        EntityRecord {
            stable_id: String::new(),
            kind: String::new(),
            dimension: 0,
            position: [0.0; 3],
            velocity: [0.0; 3],
            yaw: 0.0,
            pitch: 0.0,
            head_yaw: 0.0,
            health: 20.0,
            max_health: 20.0,
            baby: false,
            growth: 0,
            persistent: false,
            natural: false,
            custom_name: None,
            tags: Vec::new(),
            team: None,
            color: 0,
            variant: 0,
            size: 2,
            scale: 1.0,
            sheared: false,
            angry: false,
            sitting: false,
            saddled: false,
            chested: false,
            armored: false,
            charged: false,
            temper: 0,
            move_speed_mult: 1.0,
            jump_strength: 0.7,
            held_item: None,
            armor: vec![None; 4],
            held_block: None,
            xp_value: 0,
            home: [0.0; 3],
            owner_uuid: None,
            owner_name: None,
            leashed_by_uuid: None,
            leashed_by_name: None,
            structure_key: None,
            attached_face: -1,
            motive: String::new(),
            displayed_item: None,
            no_gravity: false,
            conversion_ticks: 0,
            cure_ticks_remaining: 0,
            weakness_ticks: 0,
            has_nectar: false,
            absorption: 0.0,
            fire_ticks: 0,
            freeze_ticks: 0,
            air_ticks: 0,
            can_pick_up_loot: false,
            villager: None,
            piglin: None,
            extra: Vec::new(),
        }
    }
}

impl EntityRecord {
    pub fn is_tamed(&self) -> bool {
        self.owner_uuid.is_some()
            || self.owner_name.is_some()
            || self.tags.iter().any(|t| t == "velors:tamed")
    }

    /// Vanilla-ish persistence gate: named, tamed, leashed, saddled,
    /// villager, structure and explicitly persistent mobs survive;
    /// plain natural spawns despawn instead of bloating the save.
    pub fn persist_worthy(&self) -> bool {
        self.persistent
            || self.is_tamed()
            || self.custom_name.is_some()
            || self.leashed_by_uuid.is_some()
            || self.leashed_by_name.is_some()
            || self.saddled
            || self.chested
            || self.villager.is_some()
            || self.piglin.as_ref().is_some_and(|p| p.has_items())
            || self.structure_key.is_some()
            // Placed paintings/frames are player-built
            // state even if a caller forgot `persistent`.
            || self.attached_face >= 0
            || self.displayed_item.is_some()
            // A zombie villager mid-cure is player-caused
            // state (weakness + golden apple): dropping it
            // on restart loses the cure outright.
            || self.cure_ticks_remaining > 0
    }

    fn encode_pairs(&self) -> Vec<(String, String)> {
        let mut p: Vec<(String, String)> = Vec::new();
        macro_rules! kv { ($k:expr, $v:expr $(,)?) => { p.push(($k.to_string(), $v)) } }
        kv!("stable-id", self.stable_id.clone());
        kv!("kind", self.kind.clone());
        kv!("dimension", self.dimension.to_string());
        kv!("position", fmt_pos(self.position));
        kv!("velocity", fmt_pos(self.velocity));
        kv!("yaw", self.yaw.to_string());
        kv!("pitch", self.pitch.to_string());
        kv!("head-yaw", self.head_yaw.to_string());
        kv!("health", self.health.to_string());
        kv!("max-health", self.max_health.to_string());
        kv!("baby", (self.baby as u8).to_string());
        kv!("growth", self.growth.to_string());
        kv!("persistent", (self.persistent as u8).to_string());
        kv!("natural", (self.natural as u8).to_string());
        if let Some(n) = &self.custom_name {
            kv!("custom-name", n.clone());
        }
        if let Some(t) = &self.team {
            kv!("team", t.clone());
        }
        kv!("color", self.color.to_string());
        kv!("variant", self.variant.to_string());
        kv!("size", self.size.to_string());
        kv!("scale", self.scale.to_string());
        kv!("sheared", (self.sheared as u8).to_string());
        kv!("angry", (self.angry as u8).to_string());
        kv!("sitting", (self.sitting as u8).to_string());
        kv!("saddled", (self.saddled as u8).to_string());
        kv!("chested", (self.chested as u8).to_string());
        kv!("armored", (self.armored as u8).to_string());
        kv!("charged", (self.charged as u8).to_string());
        kv!("temper", self.temper.to_string());
        kv!("move-speed-mult", self.move_speed_mult.to_string());
        kv!("jump-strength", self.jump_strength.to_string());
        if let Some(item) = &self.held_item {
            p.push(("held-item".to_string(), item.encode()));
        }
        // Armor is a fixed 4 slots (entities::Mob::armor);
        // never write slots past the 4th that decode ignores.
        push_slots(&mut p, "armor",
            &self.armor[..self.armor.len().min(4)]);
        if let Some(b) = &self.held_block {
            kv!("held-block", b.clone());
        }
        kv!("xp-value", self.xp_value.to_string());
        kv!("home", fmt_pos(self.home));
        if let Some(v) = &self.owner_uuid {
            kv!("owner-uuid", v.clone());
        }
        if let Some(v) = &self.owner_name {
            kv!("owner-name", v.clone());
        }
        if let Some(v) = &self.leashed_by_uuid {
            kv!("leashed-by-uuid", v.clone());
        }
        if let Some(v) = &self.leashed_by_name {
            kv!("leashed-by-name", v.clone());
        }
        if let Some(v) = &self.structure_key {
            kv!("structure-key", v.clone());
        }
        // v5 observable state: written unconditionally
        // (like the other scalar fields) so a pre-v5
        // reader ignoring them is exactly why the axis
        // bumped; `displayed-item` only when present.
        kv!("attached-face", self.attached_face.to_string());
        kv!("motive", self.motive.clone());
        if let Some((name, meta, rotation)) =
            &self.displayed_item
        {
            p.push((
                "displayed-item".to_string(),
                format!(
                    "{}|{}|{}",
                    escape(name),
                    meta,
                    rotation.rem_euclid(8)
                ),
            ));
        }
        kv!("no-gravity", (self.no_gravity as u8).to_string());
        kv!("conversion-ticks", self.conversion_ticks.to_string());
        kv!("cure-ticks-remaining",
            self.cure_ticks_remaining.to_string());
        kv!("weakness-ticks", self.weakness_ticks.to_string());
        kv!("has-nectar", (self.has_nectar as u8).to_string());
        kv!("absorption", self.absorption.to_string());
        kv!("fire-ticks", self.fire_ticks.to_string());
        kv!("freeze-ticks", self.freeze_ticks.to_string());
        kv!("air-ticks", self.air_ticks.to_string());
        kv!("can-pick-up-loot",
            (self.can_pick_up_loot as u8).to_string());
        push_list(&mut p, "tags", &self.tags);
        if let Some(v) = &self.villager {
            kv!("villager.profession", v.profession.clone());
            kv!("villager.level", v.level.to_string());
            kv!("villager.xp", v.xp.to_string());
            kv!("villager.locked", (v.locked as u8).to_string());
            if let Some(b) = v.bed {
                kv!("villager.bed", fmt_block_pos(b));
            }
            if let Some(b) = v.workstation {
                kv!("villager.workstation", fmt_block_pos(b));
            }
            if let Some(b) = v.bell {
                kv!("villager.bell", fmt_block_pos(b));
            }
            kv!("villager.seeds", v.seeds.to_string());
            kv!("villager.trade-seed", v.trade_seed.to_string());
            kv!("villager.biome", v.biome.clone());
            kv!("villager.skin-id", v.skin_id.to_string());
            kv!("villager.food-level", v.food_level.to_string());
            kv!("villager.wheat", v.wheat.to_string());
            kv!("villager.bone-meal", v.bone_meal.to_string());
            kv!("villager.restocks-today", v.restocks_today.to_string());
            kv!("villager.last-restock-day", v.last_restock_day.to_string());
            for (i, o) in v.offers.iter().enumerate() {
                let ench = o
                    .enchant
                    .as_ref()
                    .map(|(n, l)| format!("{}:{}", escape(n), l))
                    .unwrap_or_default();
                p.push((
                    format!("villager.offer.{}", i),
                    format!(
                        "{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}",
                        o.level,
                        escape(&o.buy),
                        o.buy_count,
                        escape(o.buy_b.as_deref().unwrap_or("")),
                        o.buy_b_count,
                        escape(&o.sell),
                        o.sell_count,
                        ench,
                        o.uses,
                        o.max_uses,
                        o.demand
                    ),
                ));
            }
            for (uuid, values) in &v.gossips {
                kv!(
                    &format!("villager.gossip.{}", escape_key(uuid)),
                    values
                        .iter()
                        .map(|n| n.to_string())
                        .collect::<Vec<_>>()
                        .join(","),
                );
            }
        }
        if let Some(pg) = &self.piglin {
            if let Some(item) = &pg.offhand {
                p.push(("piglin.offhand".to_string(), item.encode()));
            }
            let slots = &pg.inventory
                [..pg.inventory.len().min(PIGLIN_INVENTORY_SLOTS)];
            push_slots(&mut p, "piglin.inventory", slots);
            // Deadline keys are written even when 0: their
            // presence is what marks a piglin sub-record on
            // decode (legacy records have no piglin.* keys).
            kv!("piglin.admire-until", pg.admire_until.to_string());
            kv!("piglin.seen-admire-until",
                pg.seen_admire_until.to_string());
            kv!("piglin.admire-disabled-until",
                pg.admire_disabled_until.to_string());
            kv!("piglin.ate-recently-until",
                pg.ate_recently_until.to_string());
            kv!("piglin.walk-off-until",
                pg.walk_off_until.to_string());
            if let Some(since) = pg.reach_since {
                kv!("piglin.reach-since", since.to_string());
            }
            kv!("piglin.hit-stop", (pg.hit_stop as u8).to_string());
        }
        // Extra pairs ride indexed (`extra.<i>=<key>|<value>`,
        // both halves escaped), never as raw key=value lines:
        // a raw extra key could collide with a real field
        // (`kind`, `health`, `villager.*`, `armor.9`) and
        // overwrite it on decode (last line wins in parse_kv),
        // inject whole lines via an embedded newline/`=`, and
        // duplicate keys / pair order collapsed in the BTreeMap.
        // Indexed form preserves duplicates and order exactly.
        // Legacy files' raw unknown keys still decode into
        // `extra` (see decode_map) and re-save in this form.
        for (i, (k, v)) in self.extra.iter().enumerate() {
            p.push((
                format!("extra.{}", i),
                format!("{}|{}", escape_key(k), escape(v)),
            ));
        }
        p
    }

    fn decode_map(map: &Kv) -> Result<EntityRecord, String> {
        let kind = map
            .get("kind")
            .cloned()
            .filter(|s| !s.is_empty())
            .ok_or_else(|| "entity record missing kind".to_string())?;
        let position = get_pos(map, "position")
            .ok_or_else(|| "entity record position invalid".to_string())?;
        let mut rec = EntityRecord {
            kind,
            position,
            home: position,
            ..EntityRecord::default()
        };
        rec.stable_id = map.get("stable-id").cloned().unwrap_or_default();
        rec.dimension =
            get_i64(map, "dimension").unwrap_or(0).clamp(0, 2) as i32;
        rec.velocity = get_pos(map, "velocity").unwrap_or([0.0; 3]);
        rec.yaw = get_f64(map, "yaw").unwrap_or(0.0);
        rec.pitch = get_f64(map, "pitch").unwrap_or(0.0);
        rec.head_yaw = get_f64(map, "head-yaw").unwrap_or(rec.yaw);
        rec.max_health =
            get_f64(map, "max-health").unwrap_or(20.0).clamp(1.0, 100_000.0);
        rec.health =
            get_f64(map, "health").unwrap_or(rec.max_health)
                .clamp(0.0, rec.max_health);
        rec.baby = get_bool(map, "baby").unwrap_or(false);
        // Full u64 range (like trade-seed / piglin deadlines):
        // get_i64 here turned growth > i64::MAX into 0.
        rec.growth = map.get("growth")
            .and_then(|v| v.parse::<u64>().ok())
            .unwrap_or(0);
        rec.persistent = get_bool(map, "persistent").unwrap_or(false);
        rec.natural = get_bool(map, "natural").unwrap_or(false);
        // Presence of the key means Some, even when empty:
        // filtering "" here turned Some("") into None.
        rec.custom_name = map.get("custom-name").cloned();
        rec.team = map.get("team").cloned();
        rec.color = clamp_i32(get_i64(map, "color").unwrap_or(0));
        rec.variant = clamp_i32(get_i64(map, "variant").unwrap_or(0));
        rec.size = get_i64(map, "size").unwrap_or(2).clamp(1, 64) as i32;
        rec.scale = get_f64(map, "scale").unwrap_or(1.0).clamp(0.01, 100.0);
        rec.sheared = get_bool(map, "sheared").unwrap_or(false);
        rec.angry = get_bool(map, "angry").unwrap_or(false);
        rec.sitting = get_bool(map, "sitting").unwrap_or(false);
        rec.saddled = get_bool(map, "saddled").unwrap_or(false);
        rec.chested = get_bool(map, "chested").unwrap_or(false);
        rec.armored = get_bool(map, "armored").unwrap_or(false);
        rec.charged = get_bool(map, "charged").unwrap_or(false);
        rec.temper = get_i64(map, "temper").unwrap_or(0).clamp(0, 100) as i32;
        rec.move_speed_mult =
            get_f64(map, "move-speed-mult").unwrap_or(1.0).clamp(0.01, 10.0);
        rec.jump_strength =
            get_f64(map, "jump-strength").unwrap_or(0.7).clamp(0.0, 10.0);
        rec.held_item =
            map.get("held-item").and_then(|v| ItemRecord::decode(v));
        rec.armor = take_slots(map, "armor", 4);
        rec.held_block = map.get("held-block").cloned();
        rec.xp_value = clamp_i32(get_i64(map, "xp-value").unwrap_or(0));
        rec.home = get_pos(map, "home").unwrap_or(position);
        rec.owner_uuid = map.get("owner-uuid").cloned();
        rec.owner_name = map.get("owner-name").cloned();
        rec.leashed_by_uuid = map.get("leashed-by-uuid").cloned();
        rec.leashed_by_name = map.get("leashed-by-name").cloned();
        rec.structure_key = map.get("structure-key").cloned();
        // v5 fields: absent in pre-v5 records, decode as
        // the legacy unattached/empty/zero meaning.
        rec.attached_face = get_i64(map, "attached-face")
            .unwrap_or(-1)
            .clamp(-1, 5) as i32;
        rec.motive = map.get("motive").cloned().unwrap_or_default();
        rec.displayed_item = map.get("displayed-item").and_then(|v| {
            let mut f = v.split('|');
            let name = unescape(f.next()?);
            if name.is_empty() {
                return None;
            }
            let meta: u32 =
                f.next().and_then(|v| v.parse().ok()).unwrap_or(0);
            let rotation: i32 =
                f.next().and_then(|v| v.parse().ok()).unwrap_or(0);
            Some((name, meta, rotation.rem_euclid(8)))
        });
        rec.no_gravity =
            get_bool(map, "no-gravity").unwrap_or(false);
        rec.conversion_ticks = get_i64(map, "conversion-ticks")
            .unwrap_or(0)
            .max(0);
        // Absent (pre-v6 flag-only cure) = 0 unknown, not
        // the conversion_ticks flag value.
        rec.cure_ticks_remaining =
            get_i64(map, "cure-ticks-remaining")
                .unwrap_or(0)
                .clamp(0, 6000);
        rec.weakness_ticks = get_i64(map, "weakness-ticks")
            .unwrap_or(0)
            .max(0);
        rec.has_nectar =
            get_bool(map, "has-nectar").unwrap_or(false);
        rec.absorption = get_f64(map, "absorption")
            .unwrap_or(0.0)
            .clamp(0.0, 1024.0);
        rec.fire_ticks =
            get_i64(map, "fire-ticks").unwrap_or(0).max(0);
        rec.freeze_ticks = get_i64(map, "freeze-ticks")
            .unwrap_or(0)
            .clamp(0, 140);
        rec.air_ticks = get_i64(map, "air-ticks")
            .unwrap_or(0)
            .clamp(0, i64::from(i32::MAX));
        rec.can_pick_up_loot =
            get_bool(map, "can-pick-up-loot").unwrap_or(false);
        rec.tags = take_list(map, "tags");
        if map.contains_key("villager.profession") {
            let mut v = VillagerRecord {
                profession: map
                    .get("villager.profession")
                    .cloned()
                    .unwrap_or_else(|| "none".to_string()),
                ..VillagerRecord::default()
            };
            v.level = get_i64(map, "villager.level")
                .unwrap_or(1)
                .clamp(1, 5) as u8;
            v.xp = clamp_i32(get_i64(map, "villager.xp").unwrap_or(0));
            v.locked = get_bool(map, "villager.locked").unwrap_or(false);
            v.bed = map.get("villager.bed").and_then(|s| parse_block_pos(s));
            v.workstation = map
                .get("villager.workstation")
                .and_then(|s| parse_block_pos(s));
            v.bell =
                map.get("villager.bell").and_then(|s| parse_block_pos(s));
            v.seeds = clamp_i32(get_i64(map, "villager.seeds").unwrap_or(0));
            v.trade_seed = map
                .get("villager.trade-seed")
                .and_then(|s| s.parse::<u64>().ok())
                .unwrap_or(0);
            v.biome = map.get("villager.biome").cloned()
                .unwrap_or_else(|| "plains".to_string());
            v.skin_id = clamp_i32(
                get_i64(map, "villager.skin-id").unwrap_or(0));
            v.food_level = clamp_i32(
                get_i64(map, "villager.food-level").unwrap_or(0));
            // Added after food-level: absent in legacy saves.
            v.wheat = get_i64(map, "villager.wheat")
                .unwrap_or(0)
                .clamp(0, i64::from(i32::MAX)) as i32;
            v.bone_meal = get_i64(map, "villager.bone-meal")
                .unwrap_or(0)
                .clamp(0, i64::from(i32::MAX)) as i32;
            v.restocks_today = get_i64(map, "villager.restocks-today")
                .unwrap_or(0)
                .clamp(0, 255) as u8;
            v.last_restock_day =
                get_i64(map, "villager.last-restock-day").unwrap_or(-1);
            // No fixed cap: the loop breaks at the first
            // missing index, so it is bounded by the map size;
            // a 1024 cap silently dropped further offers.
            for i in 0usize.. {
                let Some(raw) = map.get(&format!("villager.offer.{}", i))
                else {
                    break;
                };
                let f: Vec<&str> = raw.split('|').collect();
                if f.len() < 11 {
                    continue;
                }
                let enchant = f[7].rsplit_once(':').and_then(|(n, l)| {
                    l.parse::<i64>().ok().map(|l| (unescape(n), clamp_i32(l)))
                });
                v.offers.push(TradeOfferRecord {
                    level: f[0].parse().unwrap_or(1),
                    buy: unescape(f[1]),
                    buy_count: f[2].parse::<i64>().map(clamp_i32).unwrap_or(1),
                    buy_b: Some(unescape(f[3])).filter(|s| !s.is_empty()),
                    buy_b_count: f[4].parse::<i64>().map(clamp_i32).unwrap_or(0),
                    sell: unescape(f[5]),
                    sell_count: f[6].parse::<i64>().map(clamp_i32).unwrap_or(1),
                    enchant,
                    uses: f[8].parse::<i64>().map(clamp_i32).unwrap_or(0),
                    max_uses: f[9].parse::<i64>().map(clamp_i32).unwrap_or(0),
                    demand: f[10].parse::<i64>().map(clamp_i32).unwrap_or(0),
                });
            }
            for (k, raw) in map.iter() {
                if let Some(uuid) = k.strip_prefix("villager.gossip.") {
                    let values: Vec<i32> = raw
                        .split(',')
                        .map(|s| s.parse::<i64>().map(clamp_i32).unwrap_or(0))
                        .collect();
                    if values.len() == 5 {
                        v.gossips.push((
                            unescape(uuid),
                            [values[0], values[1], values[2], values[3],
                             values[4]],
                        ));
                    }
                }
            }
            v.gossips.sort();
            rec.villager = Some(v);
        }
        if map.keys().any(|k| k.starts_with("piglin.")) {
            // Absolute tick deadlines: corrupt/negative values
            // fall back to 0 (already expired), never to a
            // wrapped-around far-future tick.
            let deadline = |key: &str| {
                map.get(key)
                    .and_then(|v| v.parse::<u64>().ok())
                    .unwrap_or(0)
            };
            rec.piglin = Some(PiglinRecord {
                offhand: map.get("piglin.offhand")
                    .and_then(|v| ItemRecord::decode(v)),
                // Slots past the 8th are dropped (the piglin.
                // prefix is a known key, so they cannot
                // resurrect via `extra` either).
                inventory: take_slots(
                    map, "piglin.inventory", PIGLIN_INVENTORY_SLOTS),
                admire_until: deadline("piglin.admire-until"),
                seen_admire_until: deadline("piglin.seen-admire-until"),
                admire_disabled_until:
                    deadline("piglin.admire-disabled-until"),
                ate_recently_until:
                    deadline("piglin.ate-recently-until"),
                walk_off_until: deadline("piglin.walk-off-until"),
                // Absent or corrupt means not reaching; a
                // corrupt value must not become Some(0), which
                // would read as reaching since tick 0.
                reach_since: map.get("piglin.reach-since")
                    .and_then(|v| v.parse::<u64>().ok()),
                hit_stop: get_bool(map, "piglin.hit-stop")
                    .unwrap_or(false),
            });
        }
        const KNOWN: &[&str] = &[
            "stable-id", "kind", "dimension", "position", "velocity",
            "yaw", "pitch", "head-yaw", "health", "max-health", "baby",
            "growth", "persistent", "natural", "custom-name", "team",
            "color", "variant", "size", "scale", "sheared", "angry",
            "sitting", "saddled", "chested", "armored", "charged",
            "temper", "move-speed-mult", "jump-strength", "held-item",
            "armor.", "held-block", "xp-value", "home", "owner-uuid",
            "owner-name", "leashed-by-uuid", "leashed-by-name",
            "structure-key", "attached-face", "motive",
            "displayed-item", "no-gravity", "conversion-ticks",
            "cure-ticks-remaining",
            "weakness-ticks", "has-nectar", "absorption",
            "fire-ticks", "freeze-ticks", "air-ticks",
            "can-pick-up-loot",
            "tags", "tags.count", "villager.",
            "piglin.", "extra.",
        ];
        // Indexed extra pairs first, in written order
        // (duplicates intact); a corrupt entry (no `|`) is
        // skipped, not fatal. Then any legacy raw unknown
        // keys, in BTreeMap (sorted) order as before.
        let mut extra: Vec<(String, String)> = Vec::new();
        for i in 0usize.. {
            let Some(raw) = map.get(&format!("extra.{}", i)) else {
                break;
            };
            if let Some((k, v)) = raw.split_once('|') {
                extra.push((unescape(k), unescape(v)));
            }
        }
        extra.extend(
            map.iter()
                .filter(|(k, _)| !is_known_key(KNOWN, k))
                .map(|(k, v)| (k.clone(), v.clone())),
        );
        rec.extra = extra;
        Ok(rec)
    }
}

pub fn encode_entities(records: &[EntityRecord]) -> String {
    let mut payload = format!("version={}\ncount={}\n", FORMAT_VERSION, records.len());
    for rec in records {
        payload.push_str("[entity]\n");
        payload.push_str(&render_kv(&rec.encode_pairs()));
    }
    wrap_envelope("entities", &payload)
}

/// Decode an entities file. Bad records are skipped and reported,
/// never fatal to the rest; a torn envelope is fatal, and a
/// newer version on either KV axis is a version refusal (no
/// `.bak` rollback over it).
pub fn decode_entities(
    text: &str,
) -> Result<(Vec<EntityRecord>, Vec<String>), String> {
    let (payload, legacy) =
        unwrap_envelope_for(text, Some("entities"))?;
    if legacy {
        // Pre-v2 structure-mobs.txt TSV. A headerless file
        // still may not claim a newer payload version.
        check_kv_payload_version(&payload, true, "entities")?;
        return Ok((decode_legacy_structure_mobs(&payload), Vec::new()));
    }
    // Same boundary helper as the torn-save probes, so
    // the header axis check and the section split below
    // can never disagree on where the first section
    // starts (indented marker included).
    let header =
        kv_payload_version_portion(&payload, Some("entities"));
    check_kv_payload_version(header, false, "entities")?;
    // Sections borrow `payload` instead of copying every
    // line into a fresh String per entity: the old buffer
    // was a second full copy of the file plus one
    // allocation per record on every load, before
    // parse_kv copies keys/values again. Boundaries
    // mirror that buffer exactly: before any [entity]
    // marker a section starts at the first line carrying
    // '=' (earlier lines are dropped; none of them can
    // contain "kind="), after a flushed section any line
    // starts one, and a section runs to the next marker
    // line (trimmed) or EOF. Adjacent markers yield no
    // section, while a blank-lines-only section still
    // decodes (and errors) as before; parse_kv trims the
    // CR of a CRLF legacy payload line by line, exactly
    // as it did the reconstructed LF buffer. Header
    // lines (version/count, version already checked
    // above) land in the first section and are ignored
    // by decode_map; guard below.
    let mut sections: Vec<&str> = Vec::new();
    let mut section_start: Option<usize> = None;
    let mut offset = 0usize;
    for raw in payload.split_inclusive('\n') {
        let line_start = offset;
        offset += raw.len();
        let line = raw.strip_suffix('\n').unwrap_or(raw);
        let line = line.strip_suffix('\r').unwrap_or(line);
        if line.trim() == "[entity]" {
            if let Some(start) = section_start.take() {
                sections.push(&payload[start..line_start]);
            }
        } else if section_start.is_some()
            || !sections.is_empty()
            || line.contains('=')
        {
            if section_start.is_none() {
                section_start = Some(line_start);
            }
        }
    }
    if let Some(start) = section_start {
        sections.push(&payload[start..]);
    }
    // First section may be just the file header. Skip it
    // by index; remove(0) shifted every section slice.
    let skip = usize::from(
        sections
            .first()
            .is_some_and(|first| !first.contains("kind=")),
    );
    let mut records =
        Vec::with_capacity(sections.len() - skip);
    let mut errors = Vec::new();
    for (i, sec) in sections[skip..].iter().enumerate() {
        match EntityRecord::decode_map(&parse_kv(sec)) {
            Ok(rec) => records.push(rec),
            Err(e) => errors.push(format!("entity {}: {}", i, e)),
        }
    }
    Ok((records, errors))
}

/// Migrate the old TSV `structure-mobs.txt`
/// (key, kind, dim, x, y, z, baby, persistent, profession, home,
/// work, bell) into records.
pub fn decode_legacy_structure_mobs(text: &str) -> Vec<EntityRecord> {
    let mut out = Vec::new();
    for line in text.lines() {
        if line.starts_with('#') || line.trim().is_empty() {
            continue;
        }
        let f: Vec<&str> = line.split('\t').collect();
        if f.len() < 8 {
            continue;
        }
        // Empty kind is a bad line, like every other
        // decoder here (KV `decode_map` and NBT
        // `from_nbt` both refuse a missing/empty kind):
        // keeping it built a persist-worthy record
        // (structure_key is set) with no mob type, which
        // then errored/vanished on the next save's
        // decode instead of being skipped at migration.
        if f[1].is_empty() {
            continue;
        }
        let (Ok(dim), Ok(x), Ok(y), Ok(z)) = (
            f[2].parse::<i32>(),
            f[3].parse::<f64>(),
            f[4].parse::<f64>(),
            f[5].parse::<f64>(),
        ) else {
            continue;
        };
        if ![x, y, z].iter().all(|n| n.is_finite()) {
            continue;
        }
        let mut rec = EntityRecord {
            kind: f[1].to_string(),
            dimension: dim.clamp(0, 2),
            position: [x, y, z],
            home: [x, y, z],
            baby: f[6] == "1",
            persistent: f[7] == "1",
            structure_key: Some(f[0].to_string()),
            tags: vec![format!("velors:struct={}", f[0])],
            ..EntityRecord::default()
        };
        let profession = f.get(8).copied().unwrap_or("");
        if !profession.is_empty() || f.len() > 9 {
            rec.villager = Some(VillagerRecord {
                profession: if profession.is_empty() {
                    "none".to_string()
                } else {
                    profession.to_string()
                },
                bed: f.get(9).and_then(|s| parse_block_pos(s)),
                workstation: f.get(10).and_then(|s| parse_block_pos(s)),
                bell: f.get(11).and_then(|s| parse_block_pos(s)),
                ..VillagerRecord::default()
            });
        }
        out.push(rec);
    }
    out
}

// ---------------------------------------------------------------------------
// Block edits + biome overrides (previously never persisted)
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct BlockEdit {
    pub dimension: i32,
    pub x: i32,
    pub y: i32,
    pub z: i32,
    pub runtime_id: i32,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct BiomeOverride {
    pub dimension: i32,
    pub x: i32,
    pub y: i32,
    pub z: i32,
    pub biome: i32,
}

pub fn encode_block_edits(
    edits: &[BlockEdit],
    biomes: &[BiomeOverride],
) -> String {
    use std::fmt::Write as _;
    let mut sorted: Vec<&BlockEdit> = edits.iter().collect();
    sorted.sort();
    let mut sorted_b: Vec<&BiomeOverride> = biomes.iter().collect();
    sorted_b.sort();
    // Write in place into a pre-sized payload: a world can
    // carry tens of thousands of edits, and the old loop
    // allocated a format! String plus an escape() String
    // per edit (two allocations and two copies each) on
    // top of the payload's doubling reallocations. The
    // estimate covers the fixed text and the unescaped
    // name; escapes only grow it from there. Output bytes
    // are unchanged (pinned by
    // block_edits_encode_exact_bytes_and_legacy_name).
    let cap = edits
        .iter()
        .fold(16usize, |acc, e| {
            acc.saturating_add(32 + e.name.len())
        })
        .saturating_add(biomes.len().saturating_mul(32));
    let mut payload = String::with_capacity(cap);
    let _ = write!(payload, "version={}\n", FORMAT_VERSION);
    for e in sorted {
        let _ = write!(
            payload,
            "edit={},{},{},{},{},",
            e.dimension, e.x, e.y, e.z, e.runtime_id
        );
        escape_into(&mut payload, &e.name);
        payload.push('\n');
    }
    for b in sorted_b {
        let _ = write!(
            payload,
            "biome={},{},{},{},{}\n",
            b.dimension, b.x, b.y, b.z, b.biome
        );
    }
    wrap_envelope("block-edits", &payload)
}

pub fn decode_block_edits(
    text: &str,
) -> Result<(Vec<BlockEdit>, Vec<BiomeOverride>, Vec<String>), String> {
    let (payload, legacy) =
        unwrap_envelope_for(text, Some("block-edits"))?;
    check_kv_payload_version(&payload, legacy, "block-edits")?;
    let mut edits = Vec::new();
    let mut biomes = Vec::new();
    let mut errors = Vec::new();
    for (i, line) in payload.lines().enumerate() {
        if let Some(v) = line.strip_prefix("edit=") {
            // Iterator form, like the biome branch below:
            // collecting splitn into a Vec allocated once
            // per edit line on every load. splitn(6) keeps
            // the name field whole, so a legacy unescaped
            // comma inside it still survives intact.
            let mut f = v.splitn(6, ',');
            let parsed = (|| -> Option<BlockEdit> {
                Some(BlockEdit {
                    dimension: f.next()?.parse().ok()?,
                    x: f.next()?.parse().ok()?,
                    y: f.next()?.parse().ok()?,
                    z: f.next()?.parse().ok()?,
                    runtime_id: f.next()?.parse().ok()?,
                    name: unescape(f.next()?),
                })
            })();
            match parsed {
                Some(mut e) => {
                    e.dimension = e.dimension.clamp(0, 2);
                    edits.push(e);
                }
                None => errors.push(format!("line {}: bad edit", i + 1)),
            }
        } else if let Some(v) = line.strip_prefix("biome=") {
            // Exactly five numeric fields, like `get_pos` /
            // `parse_block_pos`: the writer never emits a
            // sixth, so `biome=0,1,64,-2,7,999` (or a
            // trailing comma) is a corrupt line to report,
            // not an override to silently truncate to the
            // first five numbers. Iterator form also drops
            // the per-line Vec the collect built.
            let mut f = v.split(',');
            let parsed = (|| -> Option<BiomeOverride> {
                let parsed = BiomeOverride {
                    dimension: f.next()?.parse().ok()?,
                    x: f.next()?.parse().ok()?,
                    y: f.next()?.parse().ok()?,
                    z: f.next()?.parse().ok()?,
                    biome: f.next()?.parse().ok()?,
                };
                if f.next().is_some() {
                    return None;
                }
                Some(parsed)
            })();
            match parsed {
                Some(mut b) => {
                    b.dimension = b.dimension.clamp(0, 2);
                    biomes.push(b);
                }
                None => errors.push(format!("line {}: bad biome", i + 1)),
            }
        }
    }
    Ok((edits, biomes, errors))
}

// ---------------------------------------------------------------------------
// World snapshot set (manifest = commit point)
// ---------------------------------------------------------------------------

/// Most members one snapshot set may list. A real set is
/// a dozen-odd files (entities/block-edits/containers/
/// structure records, their NBT forms, level state); the
/// cap is two orders of magnitude past that, and it is
/// what bounds the corrupt-input work a crafted manifest
/// can cause: the 32 MiB manifest size cap alone still
/// admits ~1M short `file.` lines, and decode's duplicate
/// check plus verify/recover's per-member refusal probe
/// and streamed match (several opens each, `.bak` copies
/// included) turned that into quadratic decode time and
/// millions of startup file probes from one planted
/// manifest. The writer refuses past the same cap, so it
/// never writes a set its own decoder would reject.
pub const MAX_SNAPSHOT_FILES: usize = 1024;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct SnapshotManifest {
    pub generation: u64,
    pub created_unix: u64,
    pub reason: String,
    pub level_name: String,
    pub seed: i64,
    /// (file name, crc32, byte length), sorted by name.
    pub files: Vec<(String, u32, u64)>,
}

impl SnapshotManifest {
    pub fn encode(&self) -> String {
        let mut payload = format!(
            "version={}\ngeneration={}\ncreated-unix={}\nreason={}\nlevel-name={}\nseed={}\n",
            FORMAT_VERSION,
            self.generation,
            self.created_unix,
            escape(&self.reason),
            escape(&self.level_name),
            self.seed
        );
        for (name, crc, len) in &self.files {
            payload.push_str(&format!(
                "file.{}={:08x},{}\n",
                name, crc, len
            ));
        }
        wrap_envelope("snapshot-manifest", &payload)
    }

    pub fn decode(text: &str) -> Result<SnapshotManifest, String> {
        let (payload, legacy) =
            unwrap_envelope_for(text, Some("snapshot-manifest"))?;
        if legacy {
            return Err("snapshot manifest has no envelope".to_string());
        }
        // The manifest is the snapshot commit point: refuse a
        // newer set here, before any member file is loaded.
        check_kv_payload_version(
            &payload, false, "snapshot-manifest")?;
        let mut manifest = SnapshotManifest::default();
        let mut seen_generation = false;
        // Duplicate scalar lines refuse, like duplicate
        // `generation` (and duplicate NBT compound keys):
        // last-wins let a second `seed=`/`level-name=`
        // silently overwrite the first, so the manifest
        // that verified was not the manifest that was
        // read. The writer emits each exactly once.
        // Unknown keys stay ignored (forward compat).
        let mut seen_scalars: BTreeSet<&str> = BTreeSet::new();
        // Lowercased member names seen so far: a set, not
        // a scan of `manifest.files` per line — that scan
        // made decode quadratic in the member count.
        let mut seen_files: BTreeSet<String> = BTreeSet::new();
        for line in payload.lines() {
            if let Some((k, v)) = line.split_once('=') {
                if matches!(
                    k,
                    "created-unix" | "reason" | "level-name" | "seed"
                ) && !seen_scalars.insert(k)
                {
                    return Err(format!("duplicate {k}"));
                }
                match k {
                    "generation" => {
                        if seen_generation {
                            return Err(
                                "duplicate generation".to_string());
                        }
                        seen_generation = true;
                        manifest.generation =
                            v.parse().map_err(|_| "bad generation")?;
                        if manifest.generation == 0 {
                            return Err("bad generation".to_string());
                        }
                    }
                    "version" => {} // checked above
                    "created-unix" => {
                        manifest.created_unix = v.parse().unwrap_or(0)
                    }
                    "reason" => manifest.reason = unescape(v),
                    "level-name" => manifest.level_name = unescape(v),
                    "seed" => manifest.seed = v.parse().unwrap_or(0),
                    _ => {
                        if let Some(name) = k.strip_prefix("file.") {
                            // Member-count cap first, before
                            // any per-member work: see
                            // MAX_SNAPSHOT_FILES.
                            if manifest.files.len()
                                >= MAX_SNAPSHOT_FILES
                            {
                                return Err(format!(
                                    "too many snapshot files \
                                     (over {MAX_SNAPSHOT_FILES})"
                                ));
                            }
                            // The writer has always refused the
                            // manifest itself and `.bak` names
                            // as members, so no legitimate set
                            // lists them; the decoder must
                            // refuse them too. It used to accept
                            // both, and recover then healed
                            // *over* them: a crafted manifest
                            // listing itself with the `.bak`
                            // copy's crc/len rolled the commit
                            // point back a generation and
                            // reported the set consistent, and
                            // one listing `entities.txt.bak`
                            // overwrote the previous
                            // generation's backup from
                            // `entities.txt.bak.bak`. Case-
                            // insensitive, like the writer: on
                            // Windows/Android storage
                            // `SNAPSHOT-MANIFEST.TXT` IS the
                            // manifest. Other Linux-only names
                            // the writer now rejects (reserved
                            // stems, trailing dot/space) still
                            // decode, so existing Linux sets
                            // keep loading.
                            let lower = name.to_ascii_lowercase();
                            if !is_safe_component(name)
                                || lower == MANIFEST_NAME
                                || lower.ends_with(".bak")
                            {
                                return Err(format!(
                                    "unsafe snapshot file name {}",
                                    name
                                ));
                            }
                            let (crc, len) = v
                                .split_once(',')
                                .ok_or("bad file entry")?;
                            // Case-insensitive, like the
                            // writer: `Entities.txt` +
                            // `entities.txt` are one file on
                            // Windows/Android storage, so a
                            // crafted manifest listing both
                            // aliased one member under two
                            // crc/len entries and verify/
                            // recover chased its own tail.
                            if !seen_files.insert(lower) {
                                return Err(format!(
                                    "duplicate snapshot file {}",
                                    name
                                ));
                            }
                            manifest.files.push((
                                name.to_string(),
                                u32::from_str_radix(crc, 16)
                                    .map_err(|_| "bad file crc")?,
                                len.parse().map_err(|_| "bad file len")?,
                            ));
                        }
                    }
                }
            }
        }
        if !seen_generation {
            return Err(
                "snapshot manifest has no generation".to_string());
        }
        manifest.files.sort();
        Ok(manifest)
    }
}

pub const MANIFEST_NAME: &str = "snapshot-manifest.txt";

/// Snapshot members whose headerless form is a plain-KV
/// payload with a `version=` axis, so the downgrade guard
/// must check that shape too, not only the envelope. The
/// other text members (`containers.txt` TSV,
/// `structure-records.txt` key lines, `level-snapshot.txt`)
/// carry no such axis in this file — a `version=` line
/// there is data, and guessing would false-refuse the set;
/// their version discipline lives with their owners.
fn snapshot_member_plain_kv(name: &str) -> bool {
    // Case-insensitive like every other name rule in the
    // snapshot writer: a set may legitimately carry
    // `Entities.txt` (only duplicates/manifest/`.bak` are
    // case-folded there), and on Windows/Android storage
    // that IS `entities.txt` — an exact match here let a
    // headerless newer `Entities.txt` probe clean in the
    // save guard, verify and recover alike.
    [MANIFEST_NAME, "entities.txt", "block-edits.txt"]
        .iter()
        .any(|known| name.eq_ignore_ascii_case(known))
}

/// Bounded refusal probe of one on-disk copy, the same
/// shape [`guard_no_newer_save`] / [`quarantine`] use: a
/// copy past the NBT saved limit is not one this binary
/// wrote, so only its prefix (where every version axis
/// lives) is read.
fn refusal_in_file(
    path: &Path,
    nbt_name: bool,
    plain_kv: bool,
) -> Option<String> {
    if !is_regular_file(path) {
        return None;
    }
    use std::io::Read as _;
    let file = std::fs::File::open(path).ok()?;
    let mut bytes = Vec::new();
    file.take((nbt::Limits::saved().max_bytes + 1) as u64)
        .read_to_end(&mut bytes)
        .ok()?;
    refusal_in_save_bytes(&bytes, nbt_name, plain_kv)
}

/// Read a snapshot manifest with a hard size cap and a
/// regular-file check. Verify/recover/write used bare
/// `read_to_string`: a crafted multi-GB (or FIFO)
/// manifest OOMed/hung the phone at startup before any
/// version check ran. The cap is the saved-NBT limit —
/// far above any manifest this writer produces (member
/// names are capped at 200 bytes and the writer refuses
/// a set whose manifest could pass the cap) — and a
/// manifest past it is unreadable, never partially used.
fn read_manifest_text(path: &Path) -> std::io::Result<String> {
    let meta = std::fs::metadata(path)?;
    if !meta.is_file() {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            format!("{} is not a regular file", path.display()),
        ));
    }
    let cap = nbt::Limits::saved().max_bytes;
    use std::io::Read as _;
    let mut bytes = Vec::new();
    std::fs::File::open(path)?
        .take((cap + 1) as u64)
        .read_to_end(&mut bytes)?;
    if bytes.len() > cap {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            format!(
                "snapshot manifest exceeds {cap} bytes [{}]",
                path.display()
            ),
        ));
    }
    String::from_utf8(bytes).map_err(|e| {
        std::io::Error::new(std::io::ErrorKind::InvalidData, e)
    })
}

/// Does the snapshot member at `path` still match the
/// manifest's (`expected_crc`, `expected_len`)? Streamed
/// in bounded chunks. Verify/recover used `fs::read`: the
/// manifest already states the expected length, yet a
/// member replaced by a huge file was slurped whole
/// before the length check could reject it. Streaming
/// alone still hashed a crafted multi-GB member end to
/// end at startup, so a length mismatch on the opened
/// handle now rejects without reading a byte, and the
/// stream itself stops one byte past the manifest
/// length: a file that grows (or is swapped) mid-check
/// reads as torn, never as a match. No fixed size cap:
/// a legitimately large member past the saved-NBT limit
/// (written by [`write_snapshot_set_bytes`]) still
/// verifies against its own manifest entry. Non-regular
/// files (FIFO/dir/device) are refused before opening.
fn stream_matches_manifest(
    path: &Path,
    expected_crc: u32,
    expected_len: u64,
) -> std::io::Result<bool> {
    if !is_regular_file(path) {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            format!("{} is not a regular file", path.display()),
        ));
    }
    use std::io::Read as _;
    let mut file = std::fs::File::open(path)?;
    let handle_meta = file.metadata()?;
    if !handle_meta.is_file() {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            format!("{} is not a regular file", path.display()),
        ));
    }
    if handle_meta.len() != expected_len {
        return Ok(false);
    }
    let mut crc: u32 = 0xFFFF_FFFF;
    let mut len: u64 = 0;
    let mut buf = [0u8; 64 * 1024];
    loop {
        // One byte past the manifest length proves growth
        // past the entry being verified; never read more.
        let want = (expected_len - len)
            .saturating_add(1)
            .min(buf.len() as u64) as usize;
        let n = file.read(&mut buf[..want])?;
        if n == 0 {
            break;
        }
        len += n as u64;
        if len > expected_len {
            return Ok(false);
        }
        crc = crc32_update(crc, &buf[..n]);
    }
    Ok(len == expected_len && !crc == expected_crc)
}

/// Restore `source` (a matching `.bak`) over `target`
/// crash-safely, streaming the copy: recover used to
/// slurp the whole backup into memory for
/// [`atomic_write`], so healing a large member needed
/// its size in RAM on top of everything else. Symlinked
/// targets are written through, permissions inherited
/// from the target (else the backup), exactly as
/// `atomic_write` with `backup: false` behaved.
///
/// Fail-closed against the manifest entry, not just the
/// caller's earlier match check: that check and this
/// copy are two opens, so a `.bak` swapped, truncated
/// or grown between them (or a torn copy whose bytes no
/// longer match) was copied whole over the target and
/// reported restored — an oversized swap filled the
/// disk, a corrupt one destroyed the member it was
/// healing. The opened handle must still be a regular
/// file of exactly `expected_len`, the copy is capped
/// one byte past it, and the staged temp is renamed
/// only when its length and CRC match the manifest; any
/// mismatch discards the temp and leaves `target`
/// byte-identical.
fn restore_file_atomic(
    source: &Path,
    target: &Path,
    expected_crc: u32,
    expected_len: u64,
) -> std::io::Result<()> {
    if !is_regular_file(source) {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            format!("{} is not a regular file", source.display()),
        ));
    }
    let resolved = resolve_symlink_target(target)?;
    let dir = match resolved.parent() {
        Some(p) if !p.as_os_str().is_empty() => p.to_path_buf(),
        _ => PathBuf::from("."),
    };
    std::fs::create_dir_all(&dir)?;
    let permissions = std::fs::metadata(&resolved)
        .or_else(|_| std::fs::metadata(source))
        .ok()
        .map(|m| m.permissions());
    let mut input = std::fs::File::open(source)?;
    let handle_meta = input.metadata()?;
    if !handle_meta.is_file() {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            format!("{} is not a regular file", source.display()),
        ));
    }
    if handle_meta.len() != expected_len {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            format!(
                "{} is {} bytes, not the {expected_len}-byte \
                 manifest entry; not restoring it",
                source.display(),
                handle_meta.len()
            ),
        ));
    }
    stage_temp_then_rename(&dir, &resolved, permissions, |f| {
        use std::io::Read as _;
        let mut crc: u32 = 0xFFFF_FFFF;
        let mut len: u64 = 0;
        let mut buf = [0u8; 64 * 1024];
        loop {
            let want = (expected_len - len)
                .saturating_add(1)
                .min(buf.len() as u64) as usize;
            let n = input.read(&mut buf[..want])?;
            if n == 0 {
                break;
            }
            len += n as u64;
            if len > expected_len {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::InvalidData,
                    format!(
                        "{} grew past the {expected_len}-byte \
                         manifest entry while restoring; \
                         target untouched",
                        source.display()
                    ),
                ));
            }
            crc = crc32_update(crc, &buf[..n]);
            f.write_all(&buf[..n])?;
        }
        if len != expected_len || !crc != expected_crc {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                format!(
                    "{} no longer matches the manifest entry \
                     (torn or corrupt backup); target untouched",
                    source.display()
                ),
            ));
        }
        Ok(())
    })
}

/// Write a consistent snapshot set into `dir`: every data file
/// atomically (with `.bak`), then the manifest atomically last.
/// A crash before the manifest rename leaves the previous
/// generation's manifest pointing at files whose `.bak` copies
/// still match it — [`recover_snapshot`] restores that state.
/// File names must be single safe components. With
/// `options.backup == false` (operator disabled save-backups)
/// there is no previous generation to restore, so a torn set is
/// detected by [`verify_snapshot`] but cannot be healed.
pub fn write_snapshot_set(
    dir: &Path,
    reason: &str,
    level_name: &str,
    seed: i64,
    files: &[(&str, &str)],
    options: AtomicOptions,
) -> std::io::Result<SnapshotManifest> {
    let bytes: Vec<(&str, &[u8])> = files
        .iter()
        .map(|(name, contents)| (*name, contents.as_bytes()))
        .collect();
    write_snapshot_set_bytes(dir, reason, level_name, seed, &bytes, options)
}

/// Binary form of [`write_snapshot_set`]: same manifest commit
/// point, CRC/length entries and `.bak` recovery (verify/recover
/// were already byte-based), so Bedrock-NBT snapshot files
/// (`entities.nbt`, `block-edits.nbt`, `level-state.nbt`) can
/// commit atomically with the KV text files instead of landing
/// beside the set where a crash could mix generations.
/// Same name rules: single safe component, no manifest name,
/// no `.bak`, no duplicates.
pub fn write_snapshot_set_bytes(
    dir: &Path,
    reason: &str,
    level_name: &str,
    seed: i64,
    files: &[(&str, &[u8])],
    options: AtomicOptions,
) -> std::io::Result<SnapshotManifest> {
    // Member-count cap before touching the directory,
    // symmetric with the decoder (MAX_SNAPSHOT_FILES):
    // writing a set past it would produce a manifest
    // this binary then refuses to read back, and the
    // name loop below must not run quadratic duplicate
    // scans over an unbounded caller list either.
    if files.len() > MAX_SNAPSHOT_FILES {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            format!(
                "too many snapshot files (over {MAX_SNAPSHOT_FILES})"
            ),
        ));
    }
    std::fs::create_dir_all(dir)?;
    let mut seen_files: BTreeSet<String> = BTreeSet::new();
    for (name, _) in files.iter() {
        // Reject duplicates (the manifest would list both CRCs for
        // one file and verify could never pass) and `.bak` names
        // (writing `x.bak` as data destroys the previous
        // generation's backup of `x` that recovery depends on;
        // `snapshot-manifest.txt.bak` likewise). All three
        // checks are ASCII case-insensitive: on Windows (and
        // case-insensitive Android storage) `Entities.txt`
        // and `entities.txt` are one file, so a set that
        // looks distinct on Linux overwrote itself there and
        // could never verify. Names must also round-trip
        // Windows exactly (reserved device stems, trailing
        // dot/space that Windows strips into a collision,
        // `<>:"|?*`/control chars) and leave room for the
        // staging temp name, so a set written on one OS is
        // the same set read on another; rejecting here,
        // before any member is written, keeps a bad name
        // from tearing the previous generation mid-set.
        // (Existing Linux-only sets still load: the manifest
        // decoder refuses only the manifest/`.bak` member
        // names this writer never produced, not the
        // Windows-illegal names below.)
        let lower = name.to_ascii_lowercase();
        // Single owner: velors-core `level_id`'s device-name table (the
        // hand-rolled copy here exempted COM0/LPT0 and missed
        // CONIN$/CONOUT$, superscript ports and space-padded stems).
        let reserved =
            velors_core::level_id::is_windows_device_name(name);
        if !is_safe_component(name)
            || lower == MANIFEST_NAME
            || lower.ends_with(".bak")
            || reserved
            || name.ends_with(['.', ' '])
            || name.chars().any(|c| {
                c.is_control()
                    // '=' too: manifest entries are
                    // `file.<name>=<crc>,<len>` split on the
                    // first '=', so `a=b.txt` wrote a set
                    // whose manifest could never decode
                    // (verify/recover/generation all blind).
                    || matches!(c, '<' | '>' | ':' | '"' | '|' | '?' | '*' | '=')
            })
            || name.len() > 200
            // Case-insensitive duplicate, via the seen
            // set: scanning every earlier name per file
            // made validation quadratic in the set size.
            || !seen_files.insert(lower.clone())
        {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                format!("unsafe snapshot file name {}", name),
            ));
        }
    }
    // The manifest itself must stay readable by
    // read_manifest_text's cap: refuse, before writing
    // any member, a set whose reason/level/member list
    // could encode past it (escape expands a byte to at
    // most %XX, hence the x3 upper bound).
    let manifest_upper = 256
        + reason.len() * 3
        + level_name.len() * 3
        + files
            .iter()
            .map(|(name, _)| name.len() + 32)
            .sum::<usize>();
    if manifest_upper > nbt::Limits::saved().max_bytes {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "snapshot manifest would exceed the readable size cap",
        ));
    }
    // Preflight the targets themselves: a member (or the
    // manifest) whose existing path is a directory used to
    // fail only when its turn came, after earlier members
    // had already replaced the previous generation.
    // Refusing before the first write keeps the old set
    // byte-identical. Broken symlinks are fine (the save
    // creates their destination, as atomic_write does).
    // Any other non-regular target (directory, FIFO,
    // device) refuses too: the downgrade guard and the
    // `.bak` copy open the previous member, and opening
    // a FIFO there hung the save instead of failing it.
    for name in files
        .iter()
        .map(|(name, _)| *name)
        .chain([MANIFEST_NAME])
    {
        let path = dir.join(name);
        let target = resolve_symlink_target(&path)?;
        if std::fs::metadata(&target)
            .map(|m| !m.is_file())
            .unwrap_or(false)
        {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                format!(
                    "snapshot target {} is not a regular file",
                    path.display()
                ),
            ));
        }
    }
    // Downgrade guard, before writing anything: an existing
    // manifest/member (or its .bak) stamped newer than this
    // binary supports refuses the whole set. This is what
    // stops a caller that fell back to older KV data from
    // re-saving over a newer NBT member.
    guard_no_newer_save(
        &dir.join(MANIFEST_NAME),
        snapshot_member_plain_kv(MANIFEST_NAME),
    )?;
    for (name, _) in files {
        guard_no_newer_save(
            &dir.join(name),
            snapshot_member_plain_kv(name),
        )?;
    }
    // Generation must never regress: if the main manifest is torn
    // but its .bak (a later generation) is readable, counting
    // only the main file restarted numbering at 1 and made two
    // different snapshots share a generation.
    let manifest_path = dir.join(MANIFEST_NAME);
    let mut generation_candidates = vec![manifest_path.clone()];
    generation_candidates.extend(backup_candidates(&manifest_path));
    let previous_generation = generation_candidates
        .iter()
        .filter_map(|p| read_manifest_text(p).ok())
        .filter_map(|t| SnapshotManifest::decode(&t).ok())
        .map(|m| m.generation)
        .max()
        .unwrap_or(0);
    // A crafted/corrupt manifest at u64::MAX must refuse,
    // not wrap to generation 0 (release) or panic (debug)
    // halfway through replacing the set.
    let generation = previous_generation.checked_add(1).ok_or_else(|| {
        std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            "snapshot generation exhausted",
        )
    })?;
    let mut entries: Vec<(String, u32, u64)> = Vec::new();
    for (name, contents) in files {
        atomic_write(&dir.join(name), contents, options)?;
        entries.push((
            name.to_string(),
            crc32(contents),
            contents.len() as u64,
        ));
    }
    entries.sort();
    let manifest = SnapshotManifest {
        generation,
        created_unix: now_unix(),
        reason: reason.to_string(),
        level_name: level_name.to_string(),
        seed,
        files: entries,
    };
    atomic_write_str(
        &dir.join(MANIFEST_NAME),
        &manifest.encode(),
        options,
    )?;
    Ok(manifest)
}

/// Problems with the snapshot set in `dir` (empty = consistent).
/// A missing manifest is reported, not treated as fresh, so the
/// caller can distinguish a new world from a torn one.
/// Version refusals (manifest or member) are returned with
/// the [`SAVE_VERSION_REFUSED_PREFIX`] at the head of the
/// problem string, never wrapped behind a generic label:
/// callers branch on [`is_save_version_refused`], and a
/// wrapped refusal reads as ordinary corruption they may
/// heal/quarantine over. A version-refused `.bak` (either
/// location, manifest or member) is a problem even beside
/// a main copy that matches the manifest, exactly as in
/// [`read_validated_checked`]: reporting the set
/// consistent would start a downgraded session whose
/// saves then fail the [`guard_no_newer_save`] check on
/// that `.bak` — or, if the caller quarantines first,
/// destroy the newer copy.
pub fn verify_snapshot(dir: &Path) -> Vec<String> {
    let manifest_path = dir.join(MANIFEST_NAME);
    // Probe the manifest `.bak` copies first, so a refused
    // one is never hidden behind an unreadable/invalid
    // main manifest's generic label.
    let mut problems = Vec::new();
    for bak in backup_candidates(&manifest_path) {
        if let Some(refusal) = refusal_in_file(
            &bak,
            false,
            snapshot_member_plain_kv(MANIFEST_NAME),
        ) {
            problems.push(format!("{refusal} [{}]", bak.display()));
        }
    }
    let text = match read_manifest_text(&manifest_path) {
        Ok(t) => t,
        Err(e) => {
            problems.push(format!("manifest unreadable: {}", e));
            return problems;
        }
    };
    let manifest = match SnapshotManifest::decode(&text) {
        Ok(m) => m,
        Err(e) if is_save_version_refused(&e) => {
            problems.push(format!("{e} [{}]", manifest_path.display()));
            return problems;
        }
        Err(e) => {
            problems.push(format!("manifest invalid: {}", e));
            return problems;
        }
    };
    for (name, crc, len) in &manifest.files {
        let nbt_name =
            name.to_ascii_lowercase().ends_with(".nbt");
        let plain_kv = snapshot_member_plain_kv(name);
        // Refusal probe first (bounded prefix, as the
        // save guard), then a streamed manifest match: a
        // member replaced by a huge or non-regular file
        // is reported, never slurped, hashed whole, or
        // opened blocking.
        if let Some(refusal) = refusal_in_file(
            &dir.join(name),
            nbt_name,
            plain_kv,
        ) {
            problems.push(format!(
                "{refusal} [{}]",
                dir.join(name).display()
            ));
        } else {
            match stream_matches_manifest(&dir.join(name), *crc, *len)
            {
                Ok(true) => {}
                Ok(false) => problems.push(format!(
                    "{} does not match manifest generation {}",
                    name, manifest.generation
                )),
                Err(e) => problems
                    .push(format!("{} unreadable: {}", name, e)),
            }
        }
        for bak in backup_candidates(&dir.join(name)) {
            if let Some(refusal) =
                refusal_in_file(&bak, nbt_name, plain_kv)
            {
                problems.push(format!(
                    "{refusal} [{}]",
                    bak.display()
                ));
            }
        }
    }
    problems
}

/// Heal a torn snapshot set: for each file that does not match the
/// manifest, restore its `.bak` if that matches. Returns
/// (restored names, remaining problems). If the manifest itself is
/// torn, its `.bak` is restored first.
pub fn recover_snapshot(dir: &Path) -> (Vec<String>, Vec<String>) {
    let mut restored = Vec::new();
    let manifest_path = dir.join(MANIFEST_NAME);
    // A version-refused manifest (main or .bak) is never
    // healed over from the older copy: that rollback is
    // exactly the silent downgrade the refusal exists for.
    let mut manifest_candidates = vec![manifest_path.clone()];
    manifest_candidates.extend(backup_candidates(&manifest_path));
    for candidate in &manifest_candidates {
        if let Ok(text) = read_manifest_text(candidate) {
            if let Err(e) = SnapshotManifest::decode(&text) {
                if is_save_version_refused(&e) {
                    return (restored, vec![format!(
                        "{e} [{}]", candidate.display())]);
                }
            }
        }
    }
    // A main manifest whose envelope is intact (kind,
    // length and CRC all check out) but whose payload
    // does not decode — e.g. it lists itself or a `.bak`
    // file as a member — is not torn: it is exactly the
    // bytes some writer produced, just not a set this
    // binary understands. Healing the older `.bak`
    // manifest over it would roll the commit point back
    // a generation, the same silent downgrade the
    // version refusal above exists to prevent, so report
    // it and touch nothing. A torn envelope (CRC/length
    // mismatch, truncated header, wrong kind, legacy
    // headerless text) still heals from `.bak` below.
    if let Ok(text) = read_manifest_text(&manifest_path) {
        if let Err(e) = SnapshotManifest::decode(&text) {
            if matches!(
                unwrap_envelope_for(
                    &text,
                    Some("snapshot-manifest"),
                ),
                Ok((_, false))
            ) {
                return (restored, vec![format!(
                    "manifest invalid: {e} [{}]",
                    manifest_path.display())]);
            }
        }
    }
    let manifest = read_manifest_text(&manifest_path)
        .ok()
        .and_then(|t| SnapshotManifest::decode(&t).ok())
        .or_else(|| {
            // Either .bak location (see backup_candidates);
            // when both decode, the higher generation is
            // the newer commit point and wins the heal.
            let mut best: Option<(String, SnapshotManifest)> = None;
            for bak in backup_candidates(&manifest_path) {
                let Ok(text) = read_manifest_text(&bak)
                else {
                    continue;
                };
                let Ok(candidate) = SnapshotManifest::decode(&text)
                else {
                    continue;
                };
                if best
                    .as_ref()
                    .map(|(_, m)| candidate.generation > m.generation)
                    .unwrap_or(true)
                {
                    best = Some((text, candidate));
                }
            }
            let (text, manifest) = best?;
            atomic_write_str(
                &manifest_path,
                &text,
                AtomicOptions { backup: false },
            )
            .ok()?;
            restored.push(MANIFEST_NAME.to_string());
            Some(manifest)
        });
    let Some(manifest) = manifest else {
        return (restored, vec!["no readable manifest or manifest.bak".into()]);
    };
    let mut refusals: Vec<String> = Vec::new();
    for (name, crc, len) in &manifest.files {
        let path = dir.join(name);
        // Streamed manifest match, never slurped or
        // hashed past the manifest length: a huge or
        // non-regular member is simply "not ok" and
        // heals from `.bak`.
        let ok = stream_matches_manifest(&path, *crc, *len)
            .unwrap_or(false);
        if ok {
            continue;
        }
        // Never restore an older .bak over a version-refused
        // member main, whatever the manifest says.
        if let Err(e) = guard_no_newer_save(
            &path,
            snapshot_member_plain_kv(name),
        ) {
            refusals.push(e.to_string());
            continue;
        }
        // Either .bak location may hold the generation the
        // manifest describes (guard_no_newer_save above has
        // already refused if either is version-refused).
        for bak in backup_candidates(&path) {
            let matches =
                stream_matches_manifest(&bak, *crc, *len)
                    .unwrap_or(false);
            if matches {
                // The restore re-proves length+CRC on its
                // own handle; if the copy changed since
                // the match above it refuses and leaves
                // the member untouched, so the other
                // `.bak` location still gets its chance
                // instead of this one ending the heal.
                if restore_file_atomic(&bak, &path, *crc, *len)
                    .is_ok()
                {
                    restored.push(name.clone());
                    break;
                }
            }
        }
    }
    let mut remaining = verify_snapshot(dir);
    remaining.extend(refusals);
    (restored, remaining)
}

// ---------------------------------------------------------------------------
// Per-OS data directories
// ---------------------------------------------------------------------------

/// Platform data directory for a fresh install, or `None` when the
/// platform needs a caller-supplied path (Android: the JNI
/// `getFilesDir()` hint; guessing a package path would be wrong).
/// Pure over `env` so every OS branch is unit-testable anywhere.
pub fn platform_data_dir<F>(os: &str, env: F) -> Option<PathBuf>
where
    F: Fn(&str) -> Option<String>,
{
    // Only absolute env paths count: a relative
    // XDG_DATA_HOME/HOME/APPDATA (the XDG spec says to
    // ignore a relative value outright) made the data
    // directory depend on the launch directory, so a
    // fresh install launched from elsewhere looked lost
    // -- exactly what this function exists to prevent.
    // Checked lexically per target OS, not via
    // Path::is_absolute: this pure function is unit-tested
    // for every OS on any host, where `C:\...` is not an
    // absolute Unix path.
    let absolute = |v: Option<String>| {
        v.filter(|s| {
            if os == "windows" {
                let b = s.as_bytes();
                (b.len() >= 3
                    && b[0].is_ascii_alphabetic()
                    && b[1] == b':'
                    && matches!(b[2], b'\\' | b'/'))
                    || s.starts_with("\\\\")
            } else {
                s.starts_with('/')
            }
        })
    };
    match os {
        "windows" => absolute(env("APPDATA"))
            .or_else(|| absolute(env("LOCALAPPDATA")))
            .map(|d| PathBuf::from(d).join("velors")),
        "macos" => absolute(env("HOME")).map(|d| {
            PathBuf::from(d)
                .join("Library")
                .join("Application Support")
                .join("velors")
        }),
        "android" | "ios" => None,
        // Linux and other Unix: XDG Base Directory spec.
        _ => {
            if let Some(xdg) = absolute(env("XDG_DATA_HOME")) {
                Some(PathBuf::from(xdg).join("velors"))
            } else {
                absolute(env("HOME")).map(|d| {
                    PathBuf::from(d).join(".local").join("share").join("velors")
                })
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DataDirSource {
    Cli,
    Env,
    /// Android JNI app-storage hint.
    PlatformHint,
    /// Existing install in the working directory (back-compat).
    ExistingWorkingDir,
    /// Install beside the executable (the shipped zip layout:
    /// velors[.exe] + server.properties + sidecars in one folder),
    /// found even when the launch directory is elsewhere
    /// (double-click, shortcut, panel, systemd unit).
    ExistingExecutableDir,
    /// Fresh install beside the executable: a portable server
    /// folder. Running the binary in an empty folder creates
    /// server.properties, worlds/, plugins/, logs/ and the rest
    /// of the layout right there, like BDS/Paper -- the operator
    /// sees the folders where they put the server instead of
    /// hunting a per-OS app-data directory.
    ExecutableDir,
    /// Executable folder unusable (system bin dir, Program
    /// Files, macOS .app bundle, or not writable): per-OS data
    /// directory.
    PlatformDefault,
    /// Nothing else available: working directory.
    WorkingDirFallback,
}

impl DataDirSource {
    pub fn describe(&self) -> &'static str {
        match self {
            DataDirSource::Cli => "--data-dir",
            DataDirSource::Env => "VELORS_DATA_DIR",
            DataDirSource::PlatformHint => "app storage (JNI)",
            DataDirSource::ExistingWorkingDir => {
                "existing install in working directory"
            }
            DataDirSource::ExistingExecutableDir => {
                "existing install beside the executable"
            }
            DataDirSource::ExecutableDir => {
                "beside the executable (portable server folder)"
            }
            DataDirSource::PlatformDefault => {
                "per-OS data directory (executable folder not usable)"
            }
            DataDirSource::WorkingDirFallback => {
                "working directory (no platform data dir)"
            }
        }
    }
}

/// Precedence: CLI > env > platform hint (Android) > existing
/// working-directory install > existing install beside the
/// executable > fresh portable folder beside the executable >
/// per-OS default > working directory.
///
/// `executable_dir` is the vetted portable candidate (see
/// [`portable_executable_dir`] + [`dir_is_writable`]); `None` on
/// Android/iOS (the hint owns the path) and when the executable
/// sits in a system location or a read-only folder. An existing
/// install is never silently abandoned: a working-directory
/// install keeps winning exactly as before, and the shipped zip
/// (properties beside the exe) is found from any launch
/// directory. Only a truly fresh desktop run changed: it now
/// creates its folders beside the binary instead of in a hidden
/// per-OS app-data directory the operator never asked for.
pub fn resolve_data_dir(
    cli: Option<PathBuf>,
    env: Option<PathBuf>,
    platform_hint: Option<PathBuf>,
    working_dir_has_install: bool,
    executable_dir: Option<PathBuf>,
    executable_dir_has_install: bool,
    platform_default: Option<PathBuf>,
) -> (PathBuf, DataDirSource) {
    if let Some(d) = cli {
        (d, DataDirSource::Cli)
    } else if let Some(d) = env {
        (d, DataDirSource::Env)
    } else if let Some(d) = platform_hint {
        (d, DataDirSource::PlatformHint)
    } else if working_dir_has_install {
        (PathBuf::from("."), DataDirSource::ExistingWorkingDir)
    } else if let Some(d) = executable_dir {
        if executable_dir_has_install {
            (d, DataDirSource::ExistingExecutableDir)
        } else {
            (d, DataDirSource::ExecutableDir)
        }
    } else if let Some(d) = platform_default {
        (d, DataDirSource::PlatformDefault)
    } else {
        (PathBuf::from("."), DataDirSource::WorkingDirFallback)
    }
}

/// Is `exe_dir` a folder a portable server may claim as its data
/// directory? Pure/lexical over `os` so every branch is
/// unit-testable anywhere (same reasoning as
/// [`platform_data_dir`]). System bin directories, Windows
/// Program Files / Windows itself, and a macOS `.app` bundle's
/// `Contents/MacOS` are refused: a binary installed there is a
/// system install, and its data belongs in the per-OS directory
/// (writability is probed separately by [`dir_is_writable`] --
/// an admin shell can write Program Files, and still must not
/// grow a world in it).
pub fn portable_executable_dir(
    os: &str,
    exe_dir: &Path,
) -> Option<PathBuf> {
    if exe_dir.as_os_str().is_empty() {
        return None;
    }
    // Normalise separators + case for the lexical checks; the
    // returned path keeps its original spelling.
    let norm = exe_dir
        .to_string_lossy()
        .replace('\\', "/")
        .to_lowercase();
    let norm = norm.trim_end_matches('/');
    let refused = match os {
        "windows" => {
            norm.contains("/program files/")
                || norm.ends_with("/program files")
                || norm.contains("/program files (x86)/")
                || norm.ends_with("/program files (x86)")
                || norm.contains("/windows/")
                || norm.ends_with("/windows")
        }
        "macos" => {
            norm.ends_with(".app/contents/macos")
                || norm.contains(".app/contents/")
        }
        "android" | "ios" => true,
        // Linux and other Unix.
        _ => matches!(
            norm,
            "/bin" | "/sbin" | "/usr/bin" | "/usr/sbin"
                | "/usr/local/bin" | "/usr/local/sbin"
        ) || norm.starts_with("/usr/lib/")
            || norm.starts_with("/snap/"),
    };
    if refused {
        None
    } else {
        Some(exe_dir.to_path_buf())
    }
}

/// Can this process actually create files in `dir`? One probe
/// file, created and removed; a leftover from a crash between
/// the two is a recognisable name the operator can delete, and
/// the pid suffix keeps two first-runs from colliding. Used to
/// vet a fresh portable folder: an unwritable executable folder
/// (read-only mount, Program Files without admin) falls back to
/// the per-OS directory instead of booting into layout errors.
pub fn dir_is_writable(dir: &Path) -> bool {
    if std::fs::create_dir_all(dir).is_err() {
        return false;
    }
    let probe = dir.join(format!(
        ".velors-write-probe-{}",
        std::process::id()
    ));
    match std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&probe)
    {
        Ok(file) => {
            drop(file);
            let _ = std::fs::remove_file(&probe);
            true
        }
        Err(_) => false,
    }
}

/// Does `dir` look like an existing velors install?
pub fn looks_like_install(dir: &Path) -> bool {
    dir.join("server.properties").is_file()
        || dir.join("worlds").is_dir()
        || dir.join("players").is_dir()
}


// ---------------------------------------------------------------------------
// Velors-harmonized NBT + world state (lane12)
//
// Velors (crates/velors-core/src/nbt.rs) is Java NBT: big-endian,
// modified-UTF-8/UTF-16 strings, Tag ids 0..=12, `Limits::saved()`
// (32 MiB / 2^22 nodes / depth 512) for `.dat` state, and a
// `DataVersion` int in saved compounds (gamerules.rs codec shape
// `{data: {...}, DataVersion}`). Bedrock disk NBT keeps the same tag
// ids and compound/list/array model but is little-endian with plain
// UTF-8 strings (u16 LE length); Bedrock *network* NBT instead uses
// zigzag-varint ints/lengths and unsigned-varint string lengths.
// This section harmonizes the model + limits + DataVersion
// discipline onto those Bedrock encodings so player/entity/world
// state can move off the legacy KV text without changing tag
// semantics. Neither model nor codec is reimplemented here:
// records build/read `velors_core::nbt::Tag` directly through
// the `nbt` shim below, whose read/write wrappers delegate every
// byte to that single owner. It is additive:
// every existing KV format above keeps decoding unchanged, and
// `persistence-format` (config.rs) chooses which representation
// a save writes: server.rs gates save_player (KV) /
// save_player_nbt / save_world_state on writes_kv_state() /
// writes_nbt_state(); save_player_format / load_player_format
// above are the one-call equivalents. Unknown compound keys are preserved
// in `extra_nbt` on records below, mirroring Velors's lossless
// round-trip of tags it does not interpret.
// ---------------------------------------------------------------------------

pub mod nbt {
    //! The single NBT owner surface, re-exported: records in this
    //! file build and read `velors_core::nbt::Tag` directly (no
    //! local record tag model, no conversion tree). The wrappers
    //! below keep only the saved-state boundary policy the old
    //! conversion applied, so save bytes/output do not change:
    //! -0.0 folds to +0.0 on read and write, disk NaNs
    //! canonicalize (network NaN bits are kept), compound `End`
    //! entries are stripped on write (the owner writer refuses
    //! them as named values), and the old node/depth refusal
    //! (depth past `max_depth`, stripped `End`s uncounted) fires
    //! before the owner writer's own limits.
    //!
    //! Explicit semantic deltas of the owner model, handled
    //! fail-closed rather than lossily: strings/keys are
    //! `JavaString` (UTF-16), so a hand-built tag holding an
    //! unpaired surrogate cannot be written as Bedrock UTF-8
    //! (owner writer refuses) and cannot enter the `String`-keyed
    //! record fields (`extra_nbt`, gamerule names, unknown-key
    //! extras skip/refuse it; Bedrock disk bytes are validated
    //! UTF-8 on read and can never produce one). Compound entry
    //! order is UTF-16 code-unit order, not UTF-8 byte order:
    //! written bytes can differ only for keys mixing
    //! supplementary-plane and U+E000..=U+FFFF characters (all
    //! saved keys are ASCII); readers are map-based. `Tag`
    //! equality is bitwise for floats: NaN tags now equal
    //! themselves, and -0.0/+0.0 differ unless built via
    //! `Tag::float`/`double` or passed through these wrappers,
    //! which fold it as before.
    pub use velors_core::nbt::{
        Compound, CompoundExt, Error, JavaString, Limits, NamedTag,
        Tag,
    };

    /// Saved-state write policy (see module doc), applied to a
    /// clone exactly as the deleted conversion tree was built:
    /// recursion is bounded by the depth refusal at entry.
    fn normalize(
        tag: &Tag,
        disk: bool,
        limits: Limits,
        depth: usize,
        nodes: &mut usize,
    ) -> Result<Tag, Error> {
        *nodes += 1;
        if *nodes > limits.max_nodes || depth > limits.max_depth {
            return Err(Error {
                offset: 0,
                reason: "node/depth limit exceeded",
            });
        }
        Ok(match tag {
            Tag::Float(bits) => {
                let v = f32::from_bits(*bits);
                Tag::Float(if v == 0.0 {
                    0
                } else if disk && v.is_nan() {
                    f32::NAN.to_bits()
                } else {
                    *bits
                })
            }
            Tag::Double(bits) => {
                let v = f64::from_bits(*bits);
                Tag::Double(if v == 0.0 {
                    0
                } else if disk && v.is_nan() {
                    f64::NAN.to_bits()
                } else {
                    *bits
                })
            }
            Tag::List(values) => Tag::List(
                values
                    .iter()
                    .map(|t| {
                        normalize(t, disk, limits, depth + 1, nodes)
                    })
                    .collect::<Result<_, _>>()?,
            ),
            Tag::Compound(map) => Tag::Compound(
                map.iter()
                    .filter(|(_, v)| !matches!(v, Tag::End))
                    .map(|(k, v)| {
                        Ok((
                            k.clone(),
                            normalize(
                                v,
                                disk,
                                limits,
                                depth + 1,
                                nodes,
                            )?,
                        ))
                    })
                    .collect::<Result<_, Error>>()?,
            ),
            other => other.clone(),
        })
    }

    /// Load normalization the saved formats rely on: -0.0 folds
    /// to +0.0 (Velors/vanilla). Depth is already bounded by
    /// the codec reader limits.
    fn fold_zero(tag: Tag) -> Tag {
        match tag {
            Tag::Float(bits) if f32::from_bits(bits) == 0.0 => {
                Tag::Float(0)
            }
            Tag::Double(bits) if f64::from_bits(bits) == 0.0 => {
                Tag::Double(0)
            }
            Tag::List(values) => {
                Tag::List(values.into_iter().map(fold_zero).collect())
            }
            Tag::Compound(map) => Tag::Compound(
                map.into_iter()
                    .map(|(k, v)| (k, fold_zero(v)))
                    .collect(),
            ),
            other => other,
        }
    }

    fn check_byte_limit(
        bytes: &[u8],
        limits: Limits,
    ) -> Result<(), Error> {
        if bytes.len() > limits.max_bytes {
            return Err(Error {
                offset: limits.max_bytes,
                reason: "byte limit exceeded",
            });
        }
        Ok(())
    }

    /// Bedrock disk NBT named root (`level.dat`-style state
    /// files), decoded by the Velors codec owner. Returns
    /// (root name, tag, bytes consumed); callers that require
    /// an exact file use [`read_named_exact`]. Duplicate
    /// compound keys are refused by the owner, never last-wins:
    /// a second `DataVersion` silently overwriting the first is
    /// how a newer save hid behind an older-looking value.
    pub fn read_named(
        bytes: &[u8],
        limits: Limits,
    ) -> Result<(String, Tag, usize), Error> {
        check_byte_limit(bytes, limits)?;
        let (root, used) =
            velors_core::nbt::read_bedrock_named(bytes, limits)?;
        // Bedrock names are validated UTF-8 by the reader, so
        // this cannot fail on disk bytes; kept explicit because
        // the record API carries the root name as `String`.
        let name = root.name.to_string().map_err(|_| Error {
            offset: 0,
            reason: "invalid utf-8 string",
        })?;
        Ok((name, fold_zero(root.tag), used))
    }
    pub fn read_named_exact(
        bytes: &[u8],
        limits: Limits,
    ) -> Result<(String, Tag), Error> {
        let (name, tag, used) = read_named(bytes, limits)?;
        if used != bytes.len() {
            return Err(Error {
                offset: used,
                reason: "trailing bytes after root tag",
            });
        }
        Ok((name, tag))
    }
    /// Bedrock network NBT (named root, usually empty name;
    /// zigzag-varint ints/lengths), as the Bedrock protocol
    /// carries NBT. Decoded by the Velors codec owner.
    pub fn read_network(
        bytes: &[u8],
        limits: Limits,
    ) -> Result<(Tag, usize), Error> {
        check_byte_limit(bytes, limits)?;
        let (root, used) =
            velors_core::nbt::read_bedrock_network(bytes, limits)?;
        Ok((fold_zero(root.tag), used))
    }
    pub fn write_named(
        name: &str,
        tag: &Tag,
        limits: Limits,
    ) -> Result<Vec<u8>, Error> {
        let mut nodes = 0;
        let root = NamedTag {
            name: name.into(),
            tag: normalize(tag, true, limits, 0, &mut nodes)?,
        };
        velors_core::nbt::write_bedrock_named(&root, limits)
    }
    pub fn write_network(
        tag: &Tag,
        limits: Limits,
    ) -> Result<Vec<u8>, Error> {
        let mut nodes = 0;
        let root = NamedTag {
            name: "".into(),
            tag: normalize(tag, false, limits, 0, &mut nodes)?,
        };
        velors_core::nbt::write_bedrock_network(&root, limits)
    }
}

use nbt::CompoundExt as _;

/// Saved-state schema version written as `DataVersion` (Velors
/// discipline: bump on any incompatible field change, never reuse).
/// Distinct from Velors's Java DATA_VERSION (5023): Bedrock state
/// must not claim a Java data version it does not implement.
/// 1 -> 2: loot provenance fields (`LootSource` /
/// `LootProvenance` on container + structure-loot records).
/// 2 -> 3: item identity fields (`velors:patterns` /
/// `velors:rawNbt` on item compounds, see
/// [`ItemRecord::patterns`]). 3 -> 4: bundle selected /
/// stew flower / shulker contents (`velors:bundleSelected`
/// / `velors:stewFlower` / `velors:shulkerItems`, see
/// [`ItemRecord::bundle_selected`]). 4 -> 5: the v5
/// entity observable-state tags (`AttachedFace` ..
/// `CanPickUpLoot`, see [`EntityRecord::attached_face`]).
/// 5 -> 6: `CureTicksRemaining` (see
/// [`EntityRecord::cure_ticks_remaining`]).
/// Additive fields still bump: an older binary must refuse
/// a newer save rather than load it, drop the fields, and
/// re-save. Readers accept 0 (absent, pre-versioning)
/// through 6; existing saves are not rewritten or migrated
/// on load, and absent fields decode as their legacy
/// empty/None meaning.
pub const NBT_DATA_VERSION: i32 = 6;
pub const LEVEL_STATE_NAME: &str = "level-state.nbt";
pub const PLAYER_NBT_SUFFIX: &str = ".nbt";

#[derive(Clone, Debug, PartialEq)]
pub enum GameRuleScalar {
    Bool(bool),
    Int(i64),
}

/// World/level state: the `level.dat` equivalent the KV snapshot
/// never carried (time/weather/gamerules reset every restart).
/// Field names follow Velors/vanilla saved data (`Time`,
/// `DayTime`, `raining`, `rainTime`, `thundering`, `thunderTime`,
/// `GameType`, `Difficulty`, `hardcore`, `SpawnX/Y/Z`,
/// `LastPlayed`, gamerules under `data` + `DataVersion`).
#[derive(Clone, Debug, PartialEq)]
pub struct WorldStateRecord {
    pub level_name: String,
    pub seed: i64,
    pub gamemode: i32,
    pub difficulty: i32,
    pub hardcore: bool,
    pub spawn: [i32; 3],
    /// Total ticks since world creation (vanilla `Time`).
    pub time_ticks: i64,
    /// Time of day 0..24000 (vanilla `DayTime`).
    pub day_time: i64,
    pub raining: bool,
    pub rain_time: i32,
    pub thundering: bool,
    pub thunder_time: i32,
    pub clear_weather_time: i32,
    pub last_played_unix: u64,
    pub gamerules: Vec<(String, GameRuleScalar)>,
    /// Unknown top-level keys from a newer schema, preserved.
    pub extra_nbt: Vec<(String, nbt::Tag)>,
}

impl Default for WorldStateRecord {
    fn default() -> Self {
        Self {
            level_name: String::new(),
            seed: 0,
            gamemode: 0,
            difficulty: 1,
            hardcore: false,
            spawn: [0, 64, 0],
            time_ticks: 0,
            day_time: 6000,
            raining: false,
            rain_time: 0,
            thundering: false,
            thunder_time: 0,
            clear_weather_time: 0,
            last_played_unix: 0,
            gamerules: Vec::new(),
            extra_nbt: Vec::new(),
        }
    }
}

const WORLD_STATE_KEYS: &[&str] = &[
    "DataVersion", "LevelName", "RandomSeed", "GameType",
    "Difficulty", "hardcore", "SpawnX", "SpawnY", "SpawnZ", "Time",
    "DayTime", "raining", "rainTime", "thundering", "thunderTime",
    "clearWeatherTime", "LastPlayed", "data",
];

impl WorldStateRecord {
    pub fn to_nbt(&self) -> nbt::Tag {
        let mut map: nbt::Compound =
            self.extra_nbt
                .iter()
                .map(|(k, v)| (k.as_str().into(), v.clone()))
                .collect();
        let mut put = |k: &str, v: nbt::Tag| {
            map.insert(k.into(), v);
        };
        put("DataVersion", nbt::Tag::Int(NBT_DATA_VERSION));
        put("LevelName", nbt::Tag::string(&self.level_name));
        put("RandomSeed", nbt::Tag::Long(self.seed));
        put(
            "GameType",
            nbt::Tag::Int(
                velors_core::game_mode::GameMode::from_id_clamped(
                    self.gamemode,
                )
                .id(),
            ),
        );
        put("Difficulty", nbt::Tag::Int(self.difficulty.clamp(0, 3)));
        put("hardcore", nbt::Tag::Byte(i8::from(self.hardcore)));
        put("SpawnX", nbt::Tag::Int(self.spawn[0]));
        put("SpawnY", nbt::Tag::Int(self.spawn[1]));
        put("SpawnZ", nbt::Tag::Int(self.spawn[2]));
        put("Time", nbt::Tag::Long(self.time_ticks.max(0)));
        put(
            "DayTime",
            nbt::Tag::Long(self.day_time.rem_euclid(24000)),
        );
        put("raining", nbt::Tag::Byte(i8::from(self.raining)));
        put("rainTime", nbt::Tag::Int(self.rain_time.max(0)));
        put(
            "thundering",
            nbt::Tag::Byte(i8::from(self.thundering)),
        );
        put("thunderTime", nbt::Tag::Int(self.thunder_time.max(0)));
        put(
            "clearWeatherTime",
            nbt::Tag::Int(self.clear_weather_time.max(0)),
        );
        put(
            "LastPlayed",
            nbt::Tag::Long(
                i64::try_from(self.last_played_unix).unwrap_or(i64::MAX),
            ),
        );
        // Velors gamerule codec shape: {data:{rule:value}}.
        let rules = self
            .gamerules
            .iter()
            .map(|(name, value)| {
                let tag = match value {
                    GameRuleScalar::Bool(b) => {
                        nbt::Tag::Byte(i8::from(*b))
                    }
                    GameRuleScalar::Int(i) => nbt::Tag::Long(*i),
                };
                (name.as_str().into(), tag)
            })
            .collect();
        put("data", nbt::Tag::Compound(rules));
        nbt::Tag::Compound(map)
    }

    pub fn from_nbt(tag: &nbt::Tag) -> Result<Self, String> {
        let map = tag
            .as_compound()
            .ok_or("world state root is not a compound")?;
        check_data_version(map, "world state")?;
        // A root carrying no payload field at all (only
        // DataVersion and/or unknown keys) is unreadable,
        // never a default world: Ok(default) suppressed
        // the server's KV fallback and the .bak heal, and
        // the next save overwrote seed/time/spawn/gamerules
        // with defaults (same class as nbt_root_list for
        // the collection roots). Absent individual fields
        // still default (partial legacy roots load); a
        // present field of the wrong shape is likewise an
        // error, not a silent default. Neither error is a
        // version refusal, so heal/KV fallback stay open.
        if !WORLD_STATE_KEYS[1..]
            .iter()
            .any(|k| map.contains_str(k))
        {
            return Err(
                "world state root has no payload fields".into(),
            );
        }
        let bad = |k: &str, tag: &nbt::Tag| {
            format!(
                "world state field {k} is tag id {}, \
                 not its saved shape",
                tag.id()
            )
        };
        let i64_of = |k: &str| -> Result<Option<i64>, String> {
            match map.get_str(k) {
                None => Ok(None),
                Some(tag) => tag
                    .as_i64()
                    .map(Some)
                    .ok_or_else(|| bad(k, tag)),
            }
        };
        let bool_of = |k: &str| -> Result<bool, String> {
            match map.get_str(k) {
                None => Ok(false),
                Some(tag) => {
                    tag.as_bool().ok_or_else(|| bad(k, tag))
                }
            }
        };
        // i32 fields clamp instead of wrapping: a crafted
        // Long past 2^32 wrapped back into a plausible
        // spawn/weather timer under bare `as i32`.
        let i32_of = |v: Option<i64>, fallback: i64| {
            v.unwrap_or(fallback)
                .clamp(i64::from(i32::MIN), i64::from(i32::MAX))
                as i32
        };
        let mut rec = WorldStateRecord {
            level_name: match map.get_str("LevelName") {
                None => String::new(),
                Some(tag) => tag
                    .as_string()
                    .ok_or_else(|| bad("LevelName", tag))?,
            },
            seed: i64_of("RandomSeed")?.unwrap_or(0),
            gamemode: velors_core::game_mode::GameMode::from_id_clamped(
                i64_of("GameType")?
                    .unwrap_or(0)
                    .clamp(i64::from(i32::MIN), i64::from(i32::MAX))
                    as i32,
            )
            .id(),
            difficulty: i64_of("Difficulty")?
                .unwrap_or(1)
                .clamp(0, 3) as i32,
            hardcore: bool_of("hardcore")?,
            spawn: [
                i32_of(i64_of("SpawnX")?, 0),
                i32_of(i64_of("SpawnY")?, 64),
                i32_of(i64_of("SpawnZ")?, 0),
            ],
            time_ticks: i64_of("Time")?.unwrap_or(0).max(0),
            day_time: i64_of("DayTime")?
                .unwrap_or(6000)
                .rem_euclid(24000),
            raining: bool_of("raining")?,
            rain_time: i32_of(i64_of("rainTime")?, 0).max(0),
            thundering: bool_of("thundering")?,
            thunder_time: i32_of(i64_of("thunderTime")?, 0).max(0),
            clear_weather_time: i32_of(
                i64_of("clearWeatherTime")?,
                0,
            )
            .max(0),
            last_played_unix: i64_of("LastPlayed")?
                .unwrap_or(0)
                .max(0) as u64,
            gamerules: Vec::new(),
            // A key with an unpaired surrogate has no
            // `String` form and is skipped (Bedrock disk keys
            // are validated UTF-8, so only a hand-built tag
            // can carry one).
            extra_nbt: map
                .iter()
                .filter(|(k, _)| {
                    !WORLD_STATE_KEYS.iter().any(|known| k == known)
                })
                .filter_map(|(k, v)| {
                    Some((k.to_string().ok()?, v.clone()))
                })
                .collect(),
        };
        // `data` present but not a compound, or a rule
        // value that is neither Byte (bool) nor an integer
        // tag (int), is unreadable: silently dropping it
        // reset every gamerule on the next save. Absent
        // `data` still loads (partial legacy root).
        if let Some(data) = map.get_str("data") {
            let rules = data
                .as_compound()
                .ok_or_else(|| bad("data", data))?;
            for (name, value) in rules {
                let Ok(name) = name.to_string() else {
                    return Err(
                        "world state gamerule name is not                          valid UTF-8"
                            .into(),
                    );
                };
                let scalar = match value {
                    nbt::Tag::Byte(b) => {
                        GameRuleScalar::Bool(*b != 0)
                    }
                    nbt::Tag::Short(v) => {
                        GameRuleScalar::Int(i64::from(*v))
                    }
                    nbt::Tag::Int(v) => {
                        GameRuleScalar::Int(i64::from(*v))
                    }
                    nbt::Tag::Long(v) => GameRuleScalar::Int(*v),
                    other => {
                        return Err(format!(
                            "world state gamerule {name:?} is \
                             tag id {}, not byte/integer",
                            other.id()
                        ));
                    }
                };
                rec.gamerules.push((name, scalar));
            }
        }
        Ok(rec)
    }

    pub fn encode_nbt(&self) -> Result<Vec<u8>, String> {
        nbt::write_named("", &self.to_nbt(), nbt::Limits::saved())
            .map_err(|e| e.to_string())
    }
    pub fn decode_nbt(bytes: &[u8]) -> Result<Self, String> {
        Self::from_nbt(&read_saved_nbt(bytes)?)
    }
}

/// Atomically save world state into `world_dir/level-state.nbt`
/// (`.bak` previous generation via [`atomic_write`]).
pub fn save_world_state(
    world_dir: &Path,
    record: &WorldStateRecord,
    options: AtomicOptions,
) -> std::io::Result<()> {
    let bytes = record
        .encode_nbt()
        .map_err(std::io::Error::other)?;
    let path = world_dir.join(LEVEL_STATE_NAME);
    guard_no_newer_save(&path, false)?;
    atomic_write(&path, &bytes, options)
}

/// Load world state, healing from `.bak` on a torn main file.
/// `Ok(None)` = no state file yet (fresh world); `Err` = files
/// exist but neither copy decodes (caller quarantines, never
/// silently resets time/weather/gamerules).
pub fn load_world_state(
    world_dir: &Path,
) -> Result<Option<(WorldStateRecord, RecoverySource)>, String> {
    let path = world_dir.join(LEVEL_STATE_NAME);
    match read_decoded_checked(
        &path,
        WorldStateRecord::decode_nbt,
    )? {
        Some(found) => {
            if found.source == RecoverySource::Backup {
                // Heal the main file so the next crash still
                // has a .bak (same as the KV player load).
                let _ = atomic_write(&path, &found.bytes,
                    AtomicOptions { backup: false });
            }
            Ok(Some((found.value, found.source)))
        }
        None => Ok(None),
    }
}

fn item_to_nbt(item: &ItemRecord) -> nbt::Tag {
    item_to_nbt_depth(item, 0)
}

fn item_to_nbt_depth(item: &ItemRecord, depth: usize) -> nbt::Tag {
    let mut map = std::collections::BTreeMap::new();
    map.insert(
        "id".into(),
        nbt::Tag::string(&item.name),
    );
    map.insert("Count".into(), nbt::Tag::Int(item.count));
    map.insert(
        "Damage".into(),
        nbt::Tag::Long(item.damage),
    );
    map.insert(
        "meta".into(),
        nbt::Tag::Long(i64::from(item.meta)),
    );
    if !item.enchants.is_empty() {
        map.insert(
            "ench".into(),
            nbt::Tag::List(
                item.enchants
                    .iter()
                    .map(|(name, level)| {
                        nbt::Tag::compound([
                            ("id", nbt::Tag::string(&name)),
                            ("lvl", nbt::Tag::Int(*level)),
                        ])
                    })
                    .collect(),
            ),
        );
    }
    if let Some(name) = &item.custom_name {
        map.insert(
            "CustomName".into(),
            nbt::Tag::string(&name),
        );
    }
    // Item identity (DataVersion 3), namespaced so a future
    // vanilla-shaped tag cannot collide with the raw bytes:
    // patterns as {id, dye} compounds (dye Long so the full
    // u32 range round-trips), raw NBT as a ByteArray.
    // Omitted when empty/None, like `ench` above, so
    // pre-v3 compounds are byte-identical in shape.
    if item.patterns.iter().any(|(id, _)| !id.is_empty()) {
        map.insert(
            "velors:patterns".into(),
            nbt::Tag::List(
                item.patterns
                    .iter()
                    .filter(|(id, _)| !id.is_empty())
                    .map(|(id, dye)| {
                        nbt::Tag::compound([
                            ("id", nbt::Tag::string(&id)),
                            ("dye", nbt::Tag::Long(i64::from(*dye))),
                        ])
                    })
                    .collect(),
            ),
        );
    }
    if let Some(raw) = &item.nbt {
        if !raw.is_empty() {
            map.insert(
                "velors:rawNbt".into(),
                nbt::Tag::ByteArray(raw.clone()),
            );
        }
    }
    // Bundle contents recursively, as a `BundleItems` list of
    // item compounds on the bundle item itself (the player-level
    // list of the same name is legacy decode-only). Omitted when
    // empty / past MAX_BUNDLE_DEPTH, like `ench` above.
    if depth < MAX_BUNDLE_DEPTH
        && item.bundle.iter().any(bundle_child_decodable)
    {
        map.insert(
            "BundleItems".into(),
            nbt::Tag::List(
                item.bundle
                    .iter()
                    .filter(|child| bundle_child_decodable(child))
                    .map(|child| item_to_nbt_depth(child, depth + 1))
                    .collect(),
            ),
        );
    }
    // Bundle selected / stew flower / shulker contents
    // (DataVersion 4), namespaced like the identity tags
    // and omitted when absent/empty/invalid, so pre-v4
    // compounds are byte-identical in shape. The selected
    // index is only written when it points into the
    // contents actually written (see the KV encoder).
    if depth < MAX_BUNDLE_DEPTH {
        if let Some(sel) = remapped_bundle_selected(
            &item.bundle,
            item.bundle_selected,
        ) {
            map.insert(
                "velors:bundleSelected".into(),
                nbt::Tag::Int(sel),
            );
        }
        // Slot selection is Velors's (`item_nbt::encode_slot_list`),
        // same owner as `slots_to_nbt` below; only the first
        // SHULKER_SLOTS entries have a saved form.
        let shulker: Vec<nbt::Tag> = velors_items::item_nbt::encode_slot_list(
            &item.shulker[..item.shulker.len().min(SHULKER_SLOTS)],
            |child| match item_to_nbt_depth(child, depth + 1) {
                nbt::Tag::Compound(map) => Some(map),
                _ => None,
            },
            |mut child_map, slot| {
                child_map.insert("Slot".into(), nbt::Tag::Byte(slot));
                nbt::Tag::Compound(child_map)
            },
        );
        if !shulker.is_empty() {
            map.insert(
                "velors:shulkerItems".into(),
                nbt::Tag::List(shulker),
            );
        }
    }
    if let Some(flower) = &item.stew_flower {
        if !flower.is_empty() {
            map.insert(
                "velors:stewFlower".into(),
                nbt::Tag::string(&flower),
            );
        }
    }
    nbt::Tag::Compound(map)
}

fn item_from_nbt(tag: &nbt::Tag) -> Option<ItemRecord> {
    item_from_nbt_depth(tag, 0)
}

fn item_from_nbt_depth(tag: &nbt::Tag, depth: usize) -> Option<ItemRecord> {
    let name = tag.get("id")?.as_string()?;
    if name.is_empty() {
        return None;
    }
    let count = tag.get("Count").and_then(nbt::Tag::as_i64).unwrap_or(1);
    if count <= 0 {
        return None;
    }
    let enchants = tag
        .get("ench")
        .and_then(nbt::Tag::as_list)
        .map(|list| {
            list.iter()
                .filter_map(|e| {
                    Some((
                        e.get("id")?.as_string()?,
                        e.get("lvl")
                            .and_then(nbt::Tag::as_i64)
                            .unwrap_or(1)
                            .clamp(
                                i64::from(i32::MIN),
                                i64::from(i32::MAX),
                            ) as i32,
                    ))
                })
                .collect()
        })
        .unwrap_or_default();
    // Identity tags (absent in pre-v3 compounds): malformed
    // entries are skipped and a wrong-typed/empty rawNbt
    // decodes as None, same field-by-field tolerance as KV.
    let patterns = tag
        .get("velors:patterns")
        .and_then(nbt::Tag::as_list)
        .map(|list| {
            list.iter()
                .filter_map(|e| {
                    let id = e.get("id")?.as_string()?;
                    if id.is_empty() {
                        return None;
                    }
                    // Missing/wrong-typed dye skips the
                    // entry (like KV), never invents dye 0;
                    // an out-of-range numeric dye clamps.
                    let dye = e
                        .get("dye")
                        .and_then(nbt::Tag::as_i64)?
                        .clamp(0, i64::from(u32::MAX))
                        as u32;
                    Some((id.to_string(), dye))
                })
                .collect()
        })
        .unwrap_or_default();
    let nbt = match tag.get("velors:rawNbt") {
        Some(nbt::Tag::ByteArray(raw)) if !raw.is_empty() => {
            Some(raw.clone())
        }
        _ => None,
    };
    // Selected / stew flower / shulker tags (absent in
    // pre-v4 compounds): wrong-typed or dangling values
    // decode as absent, field-locally, like KV. A shulker
    // entry needs a valid `Slot` byte -- no index fallback,
    // this tag has no legacy shape and inventing a slot
    // would move the stack; duplicate slots keep the
    // first entry (containers parity).
    let bundle: Vec<ItemRecord> = if depth < MAX_BUNDLE_DEPTH {
        tag.get("BundleItems")
            .and_then(nbt::Tag::as_list)
            .map(|list| {
                list.iter()
                    .filter_map(|child| {
                        item_from_nbt_depth(child, depth + 1)
                    })
                    .collect()
            })
            .unwrap_or_default()
    } else {
        Vec::new()
    };
    let bundle_selected = tag
        .get("velors:bundleSelected")
        .and_then(nbt::Tag::as_i64)
        .and_then(|sel| i32::try_from(sel).ok())
        .filter(|sel| *sel >= 0 && (*sel as usize) < bundle.len());
    let stew_flower = tag
        .get("velors:stewFlower")
        .and_then(nbt::Tag::as_string)
        .filter(|v| !v.is_empty());
    let mut shulker: Vec<Option<ItemRecord>> = Vec::new();
    if depth < MAX_BUNDLE_DEPTH {
        // Slot validation is Velors's
        // (`item_nbt::decode_slot_list_first`): explicit in-range
        // `Slot` only, first decodable entry wins.
        shulker = velors_items::item_nbt::decode_slot_list_first(
            tag.get("velors:shulkerItems")
                .and_then(nbt::Tag::as_list),
            SHULKER_SLOTS,
            false,
            |entry| {
                velors_items::item_nbt::explicit_slot_tag(
                    entry.get("Slot"),
                )
            },
            |entry| item_from_nbt_depth(entry, depth + 1),
        );
        if shulker.iter().all(Option::is_none) {
            shulker = Vec::new();
        }
    }
    Some(ItemRecord {
        name,
        // Clamp, never wrap: a crafted Count/meta past the
        // field width used to cast around to a small or
        // negative value (Count 2^32+1 loaded as 1).
        count: count.clamp(1, i64::from(i32::MAX)) as i32,
        meta: tag
            .get("meta")
            .and_then(nbt::Tag::as_i64)
            .unwrap_or(0)
            .clamp(0, i64::from(u32::MAX)) as u32,
        damage: tag
            .get("Damage")
            .and_then(nbt::Tag::as_i64)
            .unwrap_or(0),
        enchants,
        custom_name: tag
            .get("CustomName")
            .and_then(nbt::Tag::as_string)
            .filter(|s| !s.is_empty()),
        patterns,
        nbt,
        bundle,
        bundle_selected,
        stew_flower,
        shulker,
    })
}

fn slots_to_nbt(slots: &[Option<ItemRecord>]) -> nbt::Tag {
    // Slot selection is Velors's (`item_nbt::encode_slot_list`,
    // `ContainerHelper.saveAllItems`): only occupied slots are written and
    // an index past the signed-byte `Slot` range is omitted instead of
    // wrapping onto another slot. The payload stays the lossless Bedrock
    // `ItemRecord` compound above; Java component NBT is not substituted
    // for fields it cannot hold (meta, patterns, raw NBT, count past 99).
    nbt::Tag::List(velors_items::item_nbt::encode_slot_list(
        slots,
        |item| match item_to_nbt(item) {
            nbt::Tag::Compound(map) => Some(map),
            _ => None,
        },
        |mut map, slot| {
            map.insert("Slot".into(), nbt::Tag::Byte(slot));
            nbt::Tag::Compound(map)
        },
    ))
}

fn slots_from_nbt(tag: Option<&nbt::Tag>, count: usize) -> Vec<Option<ItemRecord>> {
    // Slot validation is Velors's (`item_nbt::decode_slot_list`,
    // `ContainerHelper.loadAllItems`): a present-but-corrupt `Slot` skips
    // the entry rather than falling back to the list index, an absent
    // `Slot` keeps the legacy index fallback, and only a decodable item
    // overwrites a slot. Payload decoding stays the Bedrock `ItemRecord`
    // reader above, preserving its field-by-field tolerance.
    velors_items::item_nbt::decode_slot_list(
        tag.and_then(nbt::Tag::as_list),
        count,
        true,
        |entry| velors_items::item_nbt::slot_tag(entry.get("Slot")),
        item_from_nbt,
    )
}

impl PiglinRecord {
    /// NBT form of the piglin sub-record, embedded as the
    /// `Piglin` compound of an entity compound
    /// ([`EntityRecord::to_nbt`]), in
    /// the same shapes as the player record: `Inventory` /
    /// `OffhandItems` slot lists, deadlines as `Long` ticks
    /// (saturating at `i64::MAX`, like player `timeSinceRest`;
    /// the KV form keeps the full `u64`). `ReachSince` is
    /// omitted when not reaching, so absence and `Some(0)`
    /// stay distinct, as in KV.
    pub fn to_nbt(&self) -> nbt::Tag {
        let tick = |v: u64| {
            nbt::Tag::Long(i64::try_from(v).unwrap_or(i64::MAX))
        };
        let mut map = std::collections::BTreeMap::new();
        let mut put = |k: &str, v: nbt::Tag| {
            map.insert(k.into(), v);
        };
        put("OffhandItems",
            slots_to_nbt(std::slice::from_ref(&self.offhand)));
        let slots = &self.inventory
            [..self.inventory.len().min(PIGLIN_INVENTORY_SLOTS)];
        put("Inventory", slots_to_nbt(slots));
        put("AdmireUntil", tick(self.admire_until));
        put("SeenAdmireUntil", tick(self.seen_admire_until));
        put("AdmireDisabledUntil", tick(self.admire_disabled_until));
        put("AteRecentlyUntil", tick(self.ate_recently_until));
        put("WalkOffUntil", tick(self.walk_off_until));
        if let Some(since) = self.reach_since {
            put("ReachSince", tick(since));
        }
        put("HitStop", nbt::Tag::Byte(i8::from(self.hit_stop)));
        nbt::Tag::Compound(map)
    }

    /// Decode a `Piglin` compound. `None` only when the tag
    /// is not a compound at all; missing keys (a legacy or
    /// partial compound) default field-by-field, negative
    /// deadlines clamp to 0 (expired), inventory slots past
    /// the 8th are dropped, and a negative/absent
    /// `ReachSince` means not reaching.
    pub fn from_nbt(tag: &nbt::Tag) -> Option<PiglinRecord> {
        let map = tag.as_compound()?;
        let deadline = |key: &str| {
            map.get_str(key)
                .and_then(nbt::Tag::as_i64)
                .unwrap_or(0)
                .max(0) as u64
        };
        Some(PiglinRecord {
            offhand: slots_from_nbt(map.get_str("OffhandItems"), 1)
                .into_iter().next().flatten(),
            inventory: slots_from_nbt(
                map.get_str("Inventory"), PIGLIN_INVENTORY_SLOTS),
            admire_until: deadline("AdmireUntil"),
            seen_admire_until: deadline("SeenAdmireUntil"),
            admire_disabled_until: deadline("AdmireDisabledUntil"),
            ate_recently_until: deadline("AteRecentlyUntil"),
            walk_off_until: deadline("WalkOffUntil"),
            reach_since: map.get_str("ReachSince")
                .and_then(nbt::Tag::as_i64)
                .filter(|v| *v >= 0)
                .map(|v| v as u64),
            hit_stop: map.get_str("HitStop")
                .and_then(nbt::Tag::as_bool)
                .unwrap_or(false),
        })
    }
}

impl EntityRecord {
    /// The `Piglin` compound for an entity NBT form, when
    /// this record carries piglin state.
    pub fn piglin_to_nbt(&self) -> Option<nbt::Tag> {
        self.piglin.as_ref().map(PiglinRecord::to_nbt)
    }

    /// Restore piglin state from an entity compound's
    /// `Piglin` value; a missing or non-compound value
    /// (legacy entity NBT) clears it to `None`.
    pub fn set_piglin_from_nbt(&mut self, tag: Option<&nbt::Tag>) {
        self.piglin = tag.and_then(PiglinRecord::from_nbt);
    }
}

const PLAYER_NBT_KEYS: &[&str] = &[
    "DataVersion", "username", "uuid", "playerGameType",
    "Dimension", "Pos", "Rotation", "headYaw", "flying",
    "Health", "foodLevel", "foodSaturationLevel",
    "foodExhaustionLevel", "AbsorptionAmount", "XpTotal",
    "Air", "Fire", "SelectedItemSlot", "SpawnX", "SpawnY",
    "SpawnZ", "SpawnDimension", "velors:spawnpointKind",
    "dimensionPositions",
    "ActiveEffects", "Tags", "Team", "advancements",
    "recipes", "XpSeed", "timeSinceRest", "velors:stats", "Inventory",
    "ArmorItems", "OffhandItems", "cursor", "CraftingItems",
    "BundleItems", "savedUnix", "velors:extra",
];

impl PlayerRecord {
    /// Velors/vanilla-shaped player compound (`Pos`, `Rotation`,
    /// `Health`, `foodLevel`, `XpTotal`, `Inventory`+`Slot`,
    /// `EnderItems`-style armor/offhand lists, `SpawnX/Y/Z`...).
    /// KV `extra` rides along as `velors:extra` so a format switch
    /// never drops forward-compat keys.
    pub fn to_nbt(&self) -> nbt::Tag {
        let mut map = std::collections::BTreeMap::new();
        let mut put = |k: &str, v: nbt::Tag| {
            map.insert(k.into(), v);
        };
        put("DataVersion", nbt::Tag::Int(NBT_DATA_VERSION));
        put("username", nbt::Tag::string(&self.username));
        put("uuid", nbt::Tag::string(&self.uuid_hex));
        put("playerGameType", nbt::Tag::Int(self.gamemode));
        put("Dimension", nbt::Tag::Int(self.dimension));
        put(
            "Pos",
            nbt::Tag::List(
                self.position
                    .iter()
                    .map(|v| nbt::Tag::double(*v))
                    .collect(),
            ),
        );
        // Float fields clamp/saturate before the cast:
        // a finite f64 past f32::MAX cast to infinity,
        // which the decoder's finite filter then read
        // back as the 0.0 / 20.0 fallback (KV keeps the
        // value, clamped to the same decoder bounds).
        let f32_of = |v: f64| {
            v.clamp(f64::from(f32::MIN), f64::from(f32::MAX))
                as f32
        };
        put(
            "Rotation",
            nbt::Tag::List(vec![
                nbt::Tag::float(f32_of(self.yaw)),
                nbt::Tag::float(
                    f32_of(self.pitch.clamp(-90.0, 90.0))),
            ]),
        );
        put("headYaw", nbt::Tag::float(f32_of(self.head_yaw)));
        put("flying", nbt::Tag::Byte(i8::from(self.flying)));
        put("Health", nbt::Tag::float(
            f32_of(self.health.clamp(0.0, 1024.0))));
        put("AbsorptionAmount", nbt::Tag::double(self.absorption));
        put("XpTotal", nbt::Tag::Long(self.xp_total));
        put("Air", nbt::Tag::Int(self.air_ticks));
        put("Fire", nbt::Tag::Long(self.fire_ticks));
        // Clamp like both decoders (0..=8): the bare
        // `as i32` wrapped a huge usize back into a
        // plausible slot (2^32+5 loaded as 5, KV as 8).
        put(
            "SelectedItemSlot",
            nbt::Tag::Int(self.selected_slot.min(8) as i32),
        );
        if let Some((pos, dim)) = self.spawnpoint {
            put("SpawnX", nbt::Tag::double(pos[0]));
            put("SpawnY", nbt::Tag::double(pos[1]));
            put("SpawnZ", nbt::Tag::double(pos[2]));
            put("SpawnDimension", nbt::Tag::Int(dim));
            put(
                "velors:spawnpointKind",
                nbt::Tag::Int(self.spawnpoint_kind.clamp(0, 2)),
            );
        }
        put(
            "dimensionPositions",
            nbt::Tag::List(
                self.dimension_positions
                    .iter()
                    .map(|(dim, pos)| {
                        nbt::Tag::compound([
                            ("dim", nbt::Tag::Int(*dim)),
                            (
                                "pos",
                                nbt::Tag::List(
                                    pos.iter()
                                        .map(|v| nbt::Tag::double(*v))
                                        .collect(),
                                ),
                            ),
                        ])
                    })
                    .collect(),
            ),
        );
        put(
            "ActiveEffects",
            nbt::Tag::List(
                self.effects
                    .iter()
                    .map(|(name, amp, ticks)| {
                        nbt::Tag::compound([
                            ("id", nbt::Tag::string(&name)),
                            ("Amplifier", nbt::Tag::Int(*amp)),
                            ("Duration", nbt::Tag::Long(*ticks)),
                        ])
                    })
                    .collect(),
            ),
        );
        put(
            "Tags",
            nbt::Tag::List(
                self.tags
                    .iter()
                    .map(|t| nbt::Tag::string(&t))
                    .collect(),
            ),
        );
        if let Some(team) = &self.team {
            put("Team", nbt::Tag::string(&team));
        }
        put(
            "advancements",
            nbt::Tag::List(
                self.advancements
                    .iter()
                    .map(|t| nbt::Tag::string(&t))
                    .collect(),
            ),
        );
        put(
            "recipes",
            nbt::Tag::List(
                self.recipes
                    .iter()
                    .map(|t| nbt::Tag::string(&t))
                    .collect(),
            ),
        );
        put("XpSeed", nbt::Tag::Long(self.enchant_seed));
        if !self.stats_json.is_empty() {
            put(
                "velors:stats",
                nbt::Tag::string(&self.stats_json),
            );
        }
        // Same fixed caps as the KV form: an over-long
        // vec wrote Slot bytes past the decode count
        // (wrapping negative past 127) that load dropped.
        put("Inventory", slots_to_nbt(
            &self.inventory[..self.inventory.len().min(36)]));
        put("ArmorItems", slots_to_nbt(
            &self.armor[..self.armor.len().min(4)]));
        put("OffhandItems", slots_to_nbt(
            &self.offhand[..self.offhand.len().min(1)]));
        if let Some(cursor) = &self.cursor {
            put("cursor", item_to_nbt(cursor));
        }
        put("CraftingItems", slots_to_nbt(
            &self.crafting[..self.crafting.len().min(4)]));
        // No player-level `BundleItems`: legacy decode-only
        // (see PlayerRecord::bundle); contents ride on the
        // bundle item's own `BundleItems` list.
        put(
            "savedUnix",
            nbt::Tag::Long(
                i64::try_from(self.saved_unix).unwrap_or(i64::MAX),
            ),
        );
        if !self.extra.is_empty() {
            // List of {k, v} compounds, like entity /
            // container extra: the old Compound form
            // collapsed duplicate keys and sorted order
            // away on every NBT round-trip. from_nbt
            // still accepts the legacy Compound shape.
            put("velors:extra", extra_to_nbt(&self.extra));
        }
        nbt_extra_into_map(&self.extra, &mut map);
        // Hunger/saturation/exhaustion keys, defaults, ranges and
        // sanitize-on-write are single-owned by velors-world's
        // food_storage (Velors FoodData keys harmonized to Bedrock
        // f64 attributes); do not open-code them here again.
        velors_world::food_storage::write_bedrock_food(
            &mut map,
            velors_world::food_storage::BedrockFood {
                hunger: self.hunger,
                saturation: self.saturation,
                exhaustion: self.exhaustion,
            },
        );
        nbt::Tag::Compound(map)
    }

    pub fn from_nbt(tag: &nbt::Tag) -> Result<Self, String> {
        let map = tag
            .as_compound()
            .ok_or("player root is not a compound")?;
        check_data_version(map, "player")?;
        let username = map
            .get_str("username")
            .and_then(nbt::Tag::as_string)
            .filter(|s| !s.is_empty())
            .ok_or("player NBT has no username")?
            .to_string();
        let pos = map.get_str("Pos").and_then(nbt::Tag::as_list);
        let coord = |i: usize, fallback: f64| {
            pos.and_then(|l| l.get(i))
                .and_then(nbt::Tag::as_f64)
                .filter(|v| v.is_finite())
                .unwrap_or(fallback)
        };
        let rot = map.get_str("Rotation").and_then(nbt::Tag::as_list);
        let angle = |i: usize| {
            rot.and_then(|l| l.get(i))
                .and_then(nbt::Tag::as_f64)
                .filter(|v| v.is_finite())
                .unwrap_or(0.0)
        };
        // Field reading is owned by velors-world's Dynamic
        // harmonization layer (same widen/finite/-0 policy).
        let f64_of = |k: &str, fallback: f64| {
            velors_world::datafix::dynamic::bedrock_field_f64(
                map, k, fallback,
            )
        };
        let i64_of = |k: &str| {
            velors_world::datafix::dynamic::bedrock_field_i64(map, k)
        };
        let strings = |k: &str| -> Vec<String> {
            map.get_str(k)
                .and_then(nbt::Tag::as_list)
                .map(|l| {
                    l.iter()
                        .filter_map(|t| t.as_string())
                        .collect()
                })
                .unwrap_or_default()
        };
        let spawnpoint = match (
            map.get_str("SpawnX").and_then(nbt::Tag::as_f64),
            map.get_str("SpawnY").and_then(nbt::Tag::as_f64),
            map.get_str("SpawnZ").and_then(nbt::Tag::as_f64),
        ) {
            (Some(x), Some(y), Some(z))
                if x.is_finite() && y.is_finite() && z.is_finite() =>
            {
                Some((
                    [x, y, z],
                    i64_of("SpawnDimension")
                        .unwrap_or(0)
                        .clamp(0, 2) as i32,
                ))
            }
            _ => None,
        };
        // Current list-of-{k,v} form first; the legacy
        // Compound form (string values only) still loads.
        let mut extra: Vec<(String, String)> =
            extra_from_nbt(map.get_str("velors:extra"));
        if extra.is_empty() {
            extra = map
                .get_str("velors:extra")
                .and_then(nbt::Tag::as_compound)
                .map(|extra| {
                    extra
                        .iter()
                        .filter_map(|(k, v)| {
                            Some((
                                k.to_string().ok()?,
                                v.as_string()?,
                            ))
                        })
                        .collect()
                })
                .unwrap_or_default();
        }
        nbt_unknown_to_extra(map, PLAYER_NBT_KEYS, &mut extra);
        let food =
            velors_world::food_storage::read_bedrock_food(map);
        Ok(PlayerRecord {
            username,
            uuid_hex: map
                .get_str("uuid")
                .and_then(nbt::Tag::as_string)
                .unwrap_or_default(),
            // Same bounds as the KV decoder: bare `as i32`
            // wrapped a crafted Long past 2^32 back into a
            // plausible gamemode/dimension, and unclamped
            // vitals disagreed with the KV copy of the
            // same player.
            gamemode: i64_of("playerGameType")
                .unwrap_or(0)
                .clamp(0, 3) as i32,
            dimension: i64_of("Dimension")
                .unwrap_or(0)
                .clamp(0, 2) as i32,
            position: [coord(0, 0.5), coord(1, 64.0), coord(2, 0.5)],
            yaw: angle(0),
            pitch: angle(1).clamp(-90.0, 90.0),
            head_yaw: f64_of("headYaw", angle(0)),
            flying: map
                .get_str("flying")
                .and_then(nbt::Tag::as_bool)
                .unwrap_or(false),
            health: f64_of("Health", 20.0).clamp(0.0, 1024.0),
            hunger: food.hunger,
            saturation: food.saturation,
            exhaustion: food.exhaustion,
            absorption: f64_of("AbsorptionAmount", 0.0)
                .clamp(0.0, 1024.0),
            xp_total: i64_of("XpTotal").unwrap_or(0).max(0),
            air_ticks: i64_of("Air")
                .unwrap_or(300)
                .clamp(-20, 300) as i32,
            fire_ticks: i64_of("Fire").unwrap_or(0).max(0),
            selected_slot: i64_of("SelectedItemSlot")
                .unwrap_or(0)
                .clamp(0, 8) as usize,
            spawnpoint,
            spawnpoint_kind: i64_of("velors:spawnpointKind")
                .unwrap_or(0)
                .clamp(0, 2) as i32,
            dimension_positions: map
                .get_str("dimensionPositions")
                .and_then(nbt::Tag::as_list)
                .map(|l| {
                    l.iter()
                        .filter_map(|e| {
                            let dim = e.get("dim")?.as_i64()?;
                            if !(0..=2).contains(&dim) {
                                return None;
                            }
                            let dim = dim as i32;
                            let p = e.get("pos")?.as_list()?;
                            let c = |i: usize| {
                                p.get(i)?.as_f64().filter(|v| {
                                    v.is_finite()
                                })
                            };
                            Some((dim, [c(0)?, c(1)?, c(2)?]))
                        })
                        .collect()
                })
                .unwrap_or_default(),
            effects: map
                .get_str("ActiveEffects")
                .and_then(nbt::Tag::as_list)
                .map(|l| {
                    l.iter()
                        .filter_map(|e| {
                            let ticks = e
                                .get("Duration")
                                .and_then(nbt::Tag::as_i64)
                                .unwrap_or(0);
                            if ticks <= 0 {
                                return None;
                            }
                            Some((
                                e.get("id")?.as_string()?,
                                e.get("Amplifier")
                                    .and_then(nbt::Tag::as_i64)
                                    .unwrap_or(0)
                                    .clamp(0, 255)
                                    as i32,
                                ticks,
                            ))
                        })
                        .collect()
                })
                .unwrap_or_default(),
            tags: strings("Tags"),
            team: map
                .get_str("Team")
                .and_then(nbt::Tag::as_string)
                .filter(|s| !s.is_empty()),
            advancements: strings("advancements"),
            recipes: strings("recipes"),
            enchant_seed: i64_of("XpSeed").unwrap_or(0),
            stats_json: match map
                .get_str("velors:stats")
                .and_then(nbt::Tag::as_string)
                .filter(|s| !s.is_empty())
            {
                Some(s) => s.to_string(),
                // Legacy NBT: only the rest counter was persisted.
                None => {
                    let rest = i64_of("timeSinceRest")
                        .unwrap_or(0)
                        .max(0) as u64;
                    if rest > 0 {
                        legacy_stats_json(rest)
                    } else {
                        String::new()
                    }
                }
            },
            inventory: slots_from_nbt(map.get_str("Inventory"), 36),
            armor: slots_from_nbt(map.get_str("ArmorItems"), 4),
            offhand: slots_from_nbt(map.get_str("OffhandItems"), 1),
            cursor: map.get_str("cursor").and_then(item_from_nbt),
            crafting: slots_from_nbt(map.get_str("CraftingItems"), 4),
            // Legacy player-level list, decode-only (to_nbt no
            // longer writes it; see PlayerRecord::bundle).
            bundle: map
                .get_str("BundleItems")
                .and_then(nbt::Tag::as_list)
                .map(|l| {
                    l.iter().filter_map(item_from_nbt).collect()
                })
                .unwrap_or_default(),
            saved_unix: i64_of("savedUnix").unwrap_or(0).max(0) as u64,
            extra,
        })
    }

    pub fn encode_nbt(&self) -> Result<Vec<u8>, String> {
        nbt::write_named("", &self.to_nbt(), nbt::Limits::saved())
            .map_err(|e| e.to_string())
    }
    pub fn decode_nbt(bytes: &[u8]) -> Result<Self, String> {
        Self::from_nbt(&read_saved_nbt(bytes)?)
    }
}

/// NBT player file name: same collision-safe stem as the KV file
/// ([`player_file_name`]) with `.nbt` instead of `.txt`, so both
/// representations of one player sit side by side during migration.
pub fn player_nbt_file_name(username: &str, uuid_hex: &str) -> String {
    let kv = player_file_name(username, uuid_hex);
    format!(
        "{}{}",
        kv.strip_suffix(".txt").unwrap_or(&kv),
        PLAYER_NBT_SUFFIX
    )
}

/// Write only the NBT player file; refusal-guards the KV
/// and legacy copies too (see [`guard_player_copies`]).
pub fn save_player_nbt(
    players_dir: &Path,
    record: &PlayerRecord,
    options: AtomicOptions,
) -> std::io::Result<PathBuf> {
    let path =
        players_dir.join(player_nbt_file_name(
            &record.username,
            &record.uuid_hex,
        ));
    guard_player_copies(players_dir, record)?;
    let bytes = record.encode_nbt().map_err(std::io::Error::other)?;
    atomic_write(&path, &bytes, options)?;
    Ok(path)
}

/// Load a player from NBT, healing from `.bak`; `Ok(None)` when no
/// NBT copy exists (caller falls back to the legacy KV file).
pub fn load_player_nbt(
    players_dir: &Path,
    username: &str,
    uuid_hex: &str,
) -> Result<Option<(PlayerRecord, RecoverySource)>, String> {
    let path = players_dir
        .join(player_nbt_file_name(username, uuid_hex));
    match read_decoded_checked(&path, PlayerRecord::decode_nbt)? {
        Some(found) => {
            if found.source == RecoverySource::Backup {
                let _ = atomic_write(&path, &found.bytes,
                    AtomicOptions { backup: false });
            }
            Ok(Some((found.value, found.source)))
        }
        None => Ok(None),
    }
}

// ---------------------------------------------------------------------------
// Entities + block edits NBT (BH200/BH201, Velors-harmonized)
// Velors entity save shape (crates/velors-client-lib/src/
// entity_nbt.rs + save.rs): compound with `id`, `Pos`/`Motion`
// double lists, `Rotation`, `Health`, `CustomName`, `Tags`,
// `PersistenceRequired`, owner/leash identity, embedded
// sub-compounds (here `Villager`/`Piglin`), `DataVersion`
// discipline and `Limits::saved()` caps — on this module's
// Bedrock disk encoding (LE, u16-LE strings), NOT Java BE/gzip
// `.dat` and NOT Bedrock LevelDB: the Bedrock boundary stays
// velors' own files until a LevelDB store exists. Two deliberate
// fidelity deviations from vanilla tag types, both readable by
// numeric coercion: `Health`/`Rotation`/`scale` etc. are Double
// (vanilla Float would lose bits the KV form keeps), and u64
// fields (`Growth`, villager `TradeSeed`) ride as Long bit
// patterns so the full range round-trips. Field clamps mirror
// the KV decoder exactly, so a record means the same thing in
// either representation. Unknown top-level keys are NOT kept
// (no `extra_nbt` field on EntityRecord; adding one would
// break struct literals in server.rs) — forward-compat pairs
// ride the explicit `velors:extra` list, duplicates and order
// intact, like the KV indexed `extra.<i>` form.
// ---------------------------------------------------------------------------

pub const ENTITIES_NBT_NAME: &str = "entities.nbt";
pub const BLOCK_EDITS_NBT_NAME: &str = "block-edits.nbt";

fn nbt_doubles(values: &[f64]) -> nbt::Tag {
    nbt::Tag::List(values.iter().map(|v| nbt::Tag::double(*v)).collect())
}
fn nbt_pos3(tag: Option<&nbt::Tag>) -> Option<[f64; 3]> {
    let list = tag?.as_list()?;
    // Exactly three, matching `nbt_block_pos` below and
    // the KV triple parsers: a four-element Pos/Motion/
    // HomePos list is corrupt, not a position to
    // silently truncate to its first three entries.
    if list.len() != 3 {
        return None;
    }
    let c = |i: usize| {
        list.get(i)?.as_f64().filter(|v| v.is_finite())
    };
    Some([c(0)?, c(1)?, c(2)?])
}
fn nbt_block_pos(tag: Option<&nbt::Tag>) -> Option<[i32; 3]> {
    match tag {
        Some(nbt::Tag::IntArray(v)) if v.len() == 3 => {
            Some([v[0], v[1], v[2]])
        }
        _ => None,
    }
}
fn nbt_strings(tag: Option<&nbt::Tag>) -> Vec<String> {
    tag.and_then(nbt::Tag::as_list)
        .map(|l| {
            l.iter()
                .filter_map(|t| t.as_string())
                .collect()
        })
        .unwrap_or_default()
}
/// A collection root's payload list, required present and
/// list-typed. Every encoder here always writes these keys
/// (empty list included), so a missing or wrong-typed one
/// is not an empty save: decoding it as empty returned
/// `Ok(Some(empty))` to the server's NBT-first loaders,
/// which suppresses their KV fallback, and the next save
/// then overwrote both copies with the empty set — silent
/// loss of every entity/edit/container/structure key.
/// An `Err` here instead heals from `.bak`
/// ([`load_nbt_file`]) or falls back to KV in server.rs,
/// exactly like a torn file. Bad *entries* inside a
/// present list keep the established skip-and-report rule.
fn nbt_root_list<'a>(
    map: &'a nbt::Compound,
    key: &str,
    what: &str,
) -> Result<&'a [nbt::Tag], String> {
    match map.get_str(key) {
        Some(nbt::Tag::List(list)) => Ok(list),
        Some(other) => Err(format!(
            "{what} root {key} is tag id {}, not a list",
            other.id()
        )),
        None => Err(format!("{what} root has no {key} list")),
    }
}
/// `DataVersion` gate for every NBT root AND entry compound.
/// Absent = 0 (pre-versioning, the established rule). Present
/// must be exactly an `Int` in `0..=NBT_DATA_VERSION`: a
/// `String`/`Float`/`Long`/negative version used to coerce
/// or default to 0 and load a save this binary cannot prove
/// it understands, then drop unknown fields on re-save.
fn check_data_version(
    map: &nbt::Compound,
    what: &str,
) -> Result<(), String> {
    match map.get_str("DataVersion") {
        None => Ok(()),
        Some(nbt::Tag::Int(v)) if (0..=NBT_DATA_VERSION).contains(v) => {
            Ok(())
        }
        Some(nbt::Tag::Int(v)) if *v > NBT_DATA_VERSION => Err(
            version_refused(
                &format!("{what} NBT DataVersion"),
                &v.to_string(),
                NBT_DATA_VERSION as u32,
            ),
        ),
        Some(other) => Err(version_malformed(
            &format!("{what} NBT DataVersion"),
            &format!(
                "tag id {} is not an Int in 0..={NBT_DATA_VERSION}",
                other.id()
            ),
        )),
    }
}

/// Read a saved-state NBT file's root tag, exact-length.
/// A parse failure (torn, duplicate-keyed, oversized,
/// trailing bytes) that still carries a newer Int
/// `DataVersion` in the raw bytes is a save-version
/// refusal, not generic corruption: the load paths heal
/// generic corruption from an older `.bak` (rewriting the
/// main file), and fall back to the older KV copy, either
/// of which silently downgrades the newer save. This is
/// the decoder-side twin of the save guard's torn probe
/// ([`raw_data_version_refusal`]); the guard alone could
/// not stop the heal, which writes without it.
fn read_saved_nbt(bytes: &[u8]) -> Result<nbt::Tag, String> {
    nbt::read_named_exact(bytes, nbt::Limits::saved())
        .map(|(_, tag)| tag)
        .map_err(|e| {
            raw_data_version_refusal(bytes).unwrap_or_else(|| {
                // Velors NBT diagnostics, Bedrock-harmonized: name the
                // tag holding the refused byte, not just its offset.
                format!(
                    "{e} at {}",
                    velors_core::nbt::path_at_bedrock_named(bytes, e.offset)
                )
            })
        })
}

impl VillagerRecord {
    /// `Villager` sub-compound of an entity compound. Offers
    /// keep the KV field set (no item compounds: buy/sell are
    /// item names + counts in this record, as in KV).
    pub fn to_nbt(&self) -> nbt::Tag {
        let mut map = std::collections::BTreeMap::new();
        let mut put = |k: &str, v: nbt::Tag| {
            map.insert(k.into(), v);
        };
        put("Profession", nbt::Tag::string(&self.profession));
        put("Level", nbt::Tag::Int(i32::from(self.level)));
        put("Xp", nbt::Tag::Int(self.xp));
        put("Locked", nbt::Tag::Byte(i8::from(self.locked)));
        if let Some(b) = self.bed {
            put("Bed", nbt::Tag::IntArray(b.to_vec()));
        }
        if let Some(b) = self.workstation {
            put("Workstation", nbt::Tag::IntArray(b.to_vec()));
        }
        if let Some(b) = self.bell {
            put("Bell", nbt::Tag::IntArray(b.to_vec()));
        }
        put("Seeds", nbt::Tag::Int(self.seeds));
        put("TradeSeed", nbt::Tag::Long(self.trade_seed as i64));
        put("Biome", nbt::Tag::string(&self.biome));
        put("SkinId", nbt::Tag::Int(self.skin_id));
        put("FoodLevel", nbt::Tag::Int(self.food_level));
        put("Wheat", nbt::Tag::Int(self.wheat));
        put("BoneMeal", nbt::Tag::Int(self.bone_meal));
        put("RestocksToday",
            nbt::Tag::Int(i32::from(self.restocks_today)));
        put("LastRestockDay", nbt::Tag::Long(self.last_restock_day));
        put("Offers", nbt::Tag::List(self.offers.iter().map(|o| {
            let mut m = std::collections::BTreeMap::new();
            m.insert("Level".into(),
                nbt::Tag::Int(i32::from(o.level)));
            m.insert("Buy".into(), nbt::Tag::string(&o.buy));
            m.insert("BuyCount".into(), nbt::Tag::Int(o.buy_count));
            if let Some(b) = &o.buy_b {
                m.insert("BuyB".into(), nbt::Tag::string(&b));
            }
            m.insert("BuyBCount".into(), nbt::Tag::Int(o.buy_b_count));
            m.insert("Sell".into(), nbt::Tag::string(&o.sell));
            m.insert("SellCount".into(), nbt::Tag::Int(o.sell_count));
            if let Some((name, level)) = &o.enchant {
                m.insert("Enchant".into(), nbt::Tag::compound([
                    ("id", nbt::Tag::string(&name)),
                    ("lvl", nbt::Tag::Int(*level)),
                ]));
            }
            m.insert("Uses".into(), nbt::Tag::Int(o.uses));
            m.insert("MaxUses".into(), nbt::Tag::Int(o.max_uses));
            m.insert("Demand".into(), nbt::Tag::Int(o.demand));
            nbt::Tag::Compound(m)
        }).collect()));
        put("Gossips", nbt::Tag::List(self.gossips.iter().map(
            |(uuid, values)| nbt::Tag::compound([
                ("UUID", nbt::Tag::string(&uuid)),
                ("Values", nbt::Tag::IntArray(values.to_vec())),
            ])).collect()));
        nbt::Tag::Compound(map)
    }

    /// Decode a `Villager` compound; `None` only when not a
    /// compound. Clamps mirror the KV decoder (level 1..=5,
    /// wheat/bone-meal >= 0, restocks 0..=255); gossip entries
    /// without exactly 5 values are dropped, as in KV, and the
    /// result is sorted by uuid like the KV decode.
    pub fn from_nbt(tag: &nbt::Tag) -> Option<VillagerRecord> {
        let map = tag.as_compound()?;
        let i64_of = |k: &str| map.get_str(k).and_then(nbt::Tag::as_i64);
        let mut v = VillagerRecord {
            profession: map.get_str("Profession")
                .and_then(nbt::Tag::as_string)
                .unwrap_or_else(|| "none".to_string()),
            ..VillagerRecord::default()
        };
        v.level = i64_of("Level").unwrap_or(1).clamp(1, 5) as u8;
        v.xp = clamp_i32(i64_of("Xp").unwrap_or(0));
        v.locked = map.get_str("Locked")
            .and_then(nbt::Tag::as_bool).unwrap_or(false);
        v.bed = nbt_block_pos(map.get_str("Bed"));
        v.workstation = nbt_block_pos(map.get_str("Workstation"));
        v.bell = nbt_block_pos(map.get_str("Bell"));
        v.seeds = clamp_i32(i64_of("Seeds").unwrap_or(0));
        v.trade_seed = i64_of("TradeSeed").unwrap_or(0) as u64;
        v.biome = map.get_str("Biome").and_then(nbt::Tag::as_string)
            .unwrap_or_else(|| "plains".to_string());
        v.skin_id = clamp_i32(i64_of("SkinId").unwrap_or(0));
        v.food_level = clamp_i32(i64_of("FoodLevel").unwrap_or(0));
        v.wheat = i64_of("Wheat").unwrap_or(0)
            .clamp(0, i64::from(i32::MAX)) as i32;
        v.bone_meal = i64_of("BoneMeal").unwrap_or(0)
            .clamp(0, i64::from(i32::MAX)) as i32;
        v.restocks_today =
            i64_of("RestocksToday").unwrap_or(0).clamp(0, 255) as u8;
        v.last_restock_day = i64_of("LastRestockDay").unwrap_or(-1);
        v.offers = map.get_str("Offers").and_then(nbt::Tag::as_list)
            .map(|l| l.iter().filter_map(|o| {
                let g = |k: &str| {
                    o.get(k).and_then(nbt::Tag::as_i64)
                };
                Some(TradeOfferRecord {
                    level: g("Level").unwrap_or(1).clamp(0, 255) as u8,
                    buy: o.get("Buy")?.as_string()?,
                    buy_count: clamp_i32(g("BuyCount").unwrap_or(1)),
                    buy_b: o.get("BuyB").and_then(nbt::Tag::as_string)
                        .filter(|s| !s.is_empty()),
                    buy_b_count: clamp_i32(g("BuyBCount").unwrap_or(0)),
                    sell: o.get("Sell")?.as_string()?,
                    sell_count: clamp_i32(g("SellCount").unwrap_or(1)),
                    enchant: o.get("Enchant").and_then(|e| Some((
                        e.get("id")?.as_string()?,
                        clamp_i32(e.get("lvl")
                            .and_then(nbt::Tag::as_i64)
                            .unwrap_or(1)),
                    ))),
                    uses: clamp_i32(g("Uses").unwrap_or(0)),
                    max_uses: clamp_i32(g("MaxUses").unwrap_or(0)),
                    demand: clamp_i32(g("Demand").unwrap_or(0)),
                })
            }).collect())
            .unwrap_or_default();
        v.gossips = map.get_str("Gossips").and_then(nbt::Tag::as_list)
            .map(|l| l.iter().filter_map(|g| {
                let uuid = g.get("UUID")?.as_string()?;
                match g.get("Values") {
                    Some(nbt::Tag::IntArray(vals))
                        if vals.len() == 5 =>
                    {
                        Some((uuid,
                            [vals[0], vals[1], vals[2], vals[3],
                             vals[4]]))
                    }
                    _ => None,
                }
            }).collect())
            .unwrap_or_default();
        v.gossips.sort();
        Some(v)
    }
}

const ENTITY_NBT_KEYS: &[&str] = &[
    "DataVersion", "id", "UUID", "Dimension", "Pos", "Motion",
    "Rotation", "HeadYaw", "Health", "MaxHealth", "IsBaby",
    "Growth", "PersistenceRequired", "Natural", "CustomName",
    "Tags", "Team", "Color", "Variant", "Size", "Scale",
    "Sheared", "Angry", "Sitting", "Saddled", "Chested",
    "Armored", "Charged", "Temper", "MoveSpeedMult",
    "JumpStrength", "HeldItem", "ArmorItems", "HeldBlock",
    "XpValue", "HomePos", "OwnerUUID", "OwnerName",
    "LeashedByUUID", "LeashedByName", "StructureKey",
    "AttachedFace", "Motive", "DisplayedItem", "NoGravity",
    "ConversionTicks", "CureTicksRemaining",
    "WeaknessTicks", "HasNectar",
    "AbsorptionAmount", "Fire", "FreezeTicks", "AirTicks",
    "CanPickUpLoot",
    "Villager", "Piglin", "velors:extra",
];

impl EntityRecord {
    /// Full entity compound (see section header). Optional
    /// strings are omitted when `None` and kept when `Some("")`,
    /// matching KV key-presence semantics.
    pub fn to_nbt(&self) -> nbt::Tag {
        let mut map = std::collections::BTreeMap::new();
        let mut put = |k: &str, v: nbt::Tag| {
            map.insert(k.into(), v);
        };
        put("id", nbt::Tag::string(&self.kind));
        put("UUID", nbt::Tag::string(&self.stable_id));
        put("Dimension", nbt::Tag::Int(self.dimension));
        put("Pos", nbt_doubles(&self.position));
        put("Motion", nbt_doubles(&self.velocity));
        put("Rotation", nbt_doubles(&[self.yaw, self.pitch]));
        put("HeadYaw", nbt::Tag::double(self.head_yaw));
        put("Health", nbt::Tag::double(self.health));
        put("MaxHealth", nbt::Tag::double(self.max_health));
        put("IsBaby", nbt::Tag::Byte(i8::from(self.baby)));
        put("Growth", nbt::Tag::Long(self.growth as i64));
        put("PersistenceRequired",
            nbt::Tag::Byte(i8::from(self.persistent)));
        put("Natural", nbt::Tag::Byte(i8::from(self.natural)));
        if let Some(n) = &self.custom_name {
            put("CustomName", nbt::Tag::string(&n));
        }
        put("Tags", nbt::Tag::List(self.tags.iter()
            .map(|t| nbt::Tag::string(&t)).collect()));
        if let Some(t) = &self.team {
            put("Team", nbt::Tag::string(&t));
        }
        put("Color", nbt::Tag::Int(self.color));
        put("Variant", nbt::Tag::Int(self.variant));
        put("Size", nbt::Tag::Int(self.size));
        put("Scale", nbt::Tag::double(self.scale));
        for (k, flag) in [
            ("Sheared", self.sheared), ("Angry", self.angry),
            ("Sitting", self.sitting), ("Saddled", self.saddled),
            ("Chested", self.chested), ("Armored", self.armored),
            ("Charged", self.charged),
        ] {
            put(k, nbt::Tag::Byte(i8::from(flag)));
        }
        put("Temper", nbt::Tag::Int(self.temper));
        put("MoveSpeedMult", nbt::Tag::double(self.move_speed_mult));
        put("JumpStrength", nbt::Tag::double(self.jump_strength));
        if let Some(item) = &self.held_item {
            put("HeldItem", item_to_nbt(item));
        }
        // Fixed 4 armor slots, as in KV.
        put("ArmorItems",
            slots_to_nbt(&self.armor[..self.armor.len().min(4)]));
        if let Some(b) = &self.held_block {
            put("HeldBlock", nbt::Tag::string(&b));
        }
        put("XpValue", nbt::Tag::Int(self.xp_value));
        put("HomePos", nbt_doubles(&self.home));
        if let Some(v) = &self.owner_uuid {
            put("OwnerUUID", nbt::Tag::string(&v));
        }
        if let Some(v) = &self.owner_name {
            put("OwnerName", nbt::Tag::string(&v));
        }
        if let Some(v) = &self.leashed_by_uuid {
            put("LeashedByUUID", nbt::Tag::string(&v));
        }
        if let Some(v) = &self.leashed_by_name {
            put("LeashedByName", nbt::Tag::string(&v));
        }
        if let Some(v) = &self.structure_key {
            put("StructureKey", nbt::Tag::string(&v));
        }
        // v5 observable state (KV parity: scalars always
        // written, displayed item only when present).
        put("AttachedFace", nbt::Tag::Int(self.attached_face));
        put("Motive", nbt::Tag::string(&self.motive));
        if let Some((name, meta, rotation)) =
            &self.displayed_item
        {
            put("DisplayedItem", nbt::Tag::compound([
                ("Name", nbt::Tag::string(&name)),
                // Long, like item `meta` / pattern `dye`:
                // an Int cast wrapped meta past i32::MAX
                // negative, and the decoder's clamp then
                // loaded it back as 0 (KV kept full u32).
                ("Meta", nbt::Tag::Long(i64::from(*meta))),
                ("Rotation",
                    nbt::Tag::Int(rotation.rem_euclid(8))),
            ]));
        }
        put("NoGravity",
            nbt::Tag::Byte(i8::from(self.no_gravity)));
        put("ConversionTicks",
            nbt::Tag::Long(self.conversion_ticks));
        put("CureTicksRemaining",
            nbt::Tag::Long(self.cure_ticks_remaining));
        put("WeaknessTicks",
            nbt::Tag::Long(self.weakness_ticks));
        put("HasNectar",
            nbt::Tag::Byte(i8::from(self.has_nectar)));
        put("AbsorptionAmount",
            nbt::Tag::double(self.absorption));
        put("Fire", nbt::Tag::Long(self.fire_ticks));
        put("FreezeTicks", nbt::Tag::Long(self.freeze_ticks));
        put("AirTicks", nbt::Tag::Long(self.air_ticks));
        put("CanPickUpLoot",
            nbt::Tag::Byte(i8::from(self.can_pick_up_loot)));
        if let Some(v) = &self.villager {
            put("Villager", v.to_nbt());
        }
        if let Some(pg) = &self.piglin {
            put("Piglin", pg.to_nbt());
        }
        if !self.extra.is_empty() {
            put("velors:extra", nbt::Tag::List(self.extra.iter()
                .map(|(k, v)| nbt::Tag::compound([
                    ("k", nbt::Tag::string(&k)),
                    ("v", nbt::Tag::string(&v)),
                ])).collect()));
        }
        nbt_extra_into_map(&self.extra, &mut map);
        nbt::Tag::Compound(map)
    }

    /// Decode an entity compound. `Err` only for a missing
    /// kind or invalid `Pos` (the KV decoder's two hard
    /// failures); everything else defaults/clamps field by
    /// field with the KV decoder's exact bounds.
    pub fn from_nbt(tag: &nbt::Tag) -> Result<EntityRecord, String> {
        let map = tag.as_compound()
            .ok_or("entity root is not a compound")?;
        check_data_version(map, "entity")?;
        for sub in ["Villager", "Piglin"] {
            if let Some(sub_map) =
                map.get_str(sub).and_then(nbt::Tag::as_compound)
            {
                check_data_version(sub_map, sub)?;
            }
        }
        let kind = map.get_str("id").and_then(nbt::Tag::as_string)
            .filter(|s| !s.is_empty())
            .ok_or("entity record missing kind")?;
        let position = nbt_pos3(map.get_str("Pos"))
            .ok_or("entity record position invalid")?;
        let i64_of = |k: &str| map.get_str(k).and_then(nbt::Tag::as_i64);
        let f64_of = |k: &str| {
            map.get_str(k).and_then(nbt::Tag::as_f64)
                .filter(|v| v.is_finite())
        };
        let bool_of = |k: &str| {
            map.get_str(k).and_then(nbt::Tag::as_bool).unwrap_or(false)
        };
        let opt_str = |k: &str| {
            map.get_str(k).and_then(nbt::Tag::as_string)
        };
        let rot = map.get_str("Rotation").and_then(nbt::Tag::as_list);
        let angle = |i: usize| {
            rot.and_then(|l| l.get(i))
                .and_then(nbt::Tag::as_f64)
                .filter(|v| v.is_finite()).unwrap_or(0.0)
        };
        let max_health = f64_of("MaxHealth").unwrap_or(20.0)
            .clamp(1.0, 100_000.0);
        let mut extra = extra_from_nbt(map.get_str("velors:extra"));
        nbt_unknown_to_extra(map, ENTITY_NBT_KEYS, &mut extra);
        Ok(EntityRecord {
            stable_id: opt_str("UUID").unwrap_or_default(),
            kind,
            dimension: i64_of("Dimension").unwrap_or(0)
                .clamp(0, 2) as i32,
            position,
            velocity: nbt_pos3(map.get_str("Motion"))
                .unwrap_or([0.0; 3]),
            yaw: angle(0),
            pitch: angle(1),
            head_yaw: f64_of("HeadYaw").unwrap_or_else(|| angle(0)),
            health: f64_of("Health").unwrap_or(max_health)
                .clamp(0.0, max_health),
            max_health,
            baby: bool_of("IsBaby"),
            growth: i64_of("Growth").unwrap_or(0) as u64,
            persistent: bool_of("PersistenceRequired"),
            natural: bool_of("Natural"),
            custom_name: opt_str("CustomName"),
            tags: nbt_strings(map.get_str("Tags")),
            team: opt_str("Team"),
            color: clamp_i32(i64_of("Color").unwrap_or(0)),
            variant: clamp_i32(i64_of("Variant").unwrap_or(0)),
            size: i64_of("Size").unwrap_or(2).clamp(1, 64) as i32,
            scale: f64_of("Scale").unwrap_or(1.0).clamp(0.01, 100.0),
            sheared: bool_of("Sheared"),
            angry: bool_of("Angry"),
            sitting: bool_of("Sitting"),
            saddled: bool_of("Saddled"),
            chested: bool_of("Chested"),
            armored: bool_of("Armored"),
            charged: bool_of("Charged"),
            temper: i64_of("Temper").unwrap_or(0).clamp(0, 100)
                as i32,
            move_speed_mult: f64_of("MoveSpeedMult").unwrap_or(1.0)
                .clamp(0.01, 10.0),
            jump_strength: f64_of("JumpStrength").unwrap_or(0.7)
                .clamp(0.0, 10.0),
            held_item: map.get_str("HeldItem").and_then(item_from_nbt),
            armor: slots_from_nbt(map.get_str("ArmorItems"), 4),
            held_block: opt_str("HeldBlock"),
            xp_value: clamp_i32(i64_of("XpValue").unwrap_or(0)),
            home: nbt_pos3(map.get_str("HomePos")).unwrap_or(position),
            owner_uuid: opt_str("OwnerUUID"),
            owner_name: opt_str("OwnerName"),
            leashed_by_uuid: opt_str("LeashedByUUID"),
            leashed_by_name: opt_str("LeashedByName"),
            structure_key: opt_str("StructureKey"),
            // v5 fields, KV decoder's exact defaults/clamps.
            attached_face: i64_of("AttachedFace")
                .unwrap_or(-1)
                .clamp(-1, 5) as i32,
            motive: opt_str("Motive").unwrap_or_default(),
            displayed_item: map.get_str("DisplayedItem")
                .and_then(nbt::Tag::as_compound)
                .and_then(|d| {
                    let name = d.get_str("Name")
                        .and_then(nbt::Tag::as_string)
                        .filter(|s| !s.is_empty())?
                        .to_string();
                    let meta = d.get_str("Meta")
                        .and_then(nbt::Tag::as_i64)
                        .unwrap_or(0)
                        .clamp(0, i64::from(u32::MAX)) as u32;
                    let rotation = d.get_str("Rotation")
                        .and_then(nbt::Tag::as_i64)
                        .unwrap_or(0)
                        .rem_euclid(8) as i32;
                    Some((name, meta, rotation))
                }),
            no_gravity: bool_of("NoGravity"),
            conversion_ticks: i64_of("ConversionTicks")
                .unwrap_or(0)
                .max(0),
            cure_ticks_remaining: i64_of("CureTicksRemaining")
                .unwrap_or(0)
                .clamp(0, 6000),
            weakness_ticks: i64_of("WeaknessTicks")
                .unwrap_or(0)
                .max(0),
            has_nectar: bool_of("HasNectar"),
            absorption: f64_of("AbsorptionAmount")
                .unwrap_or(0.0)
                .clamp(0.0, 1024.0),
            fire_ticks: i64_of("Fire").unwrap_or(0).max(0),
            freeze_ticks: i64_of("FreezeTicks")
                .unwrap_or(0)
                .clamp(0, 140),
            air_ticks: i64_of("AirTicks")
                .unwrap_or(0)
                .clamp(0, i64::from(i32::MAX)),
            can_pick_up_loot: bool_of("CanPickUpLoot"),
            villager: map.get_str("Villager")
                .and_then(VillagerRecord::from_nbt),
            piglin: map.get_str("Piglin")
                .and_then(PiglinRecord::from_nbt),
            extra,
        })
    }
}

/// `entities.nbt` bytes: root `{DataVersion, Entities: [...]}`.
pub fn encode_entities_nbt(
    records: &[EntityRecord],
) -> Result<Vec<u8>, String> {
    let root = nbt::Tag::compound([
        ("DataVersion", nbt::Tag::Int(NBT_DATA_VERSION)),
        ("Entities", nbt::Tag::List(
            records.iter().map(EntityRecord::to_nbt).collect())),
    ]);
    nbt::write_named("", &root, nbt::Limits::saved())
        .map_err(|e| e.to_string())
}

/// Decode `entities.nbt`. Bad records are skipped and
/// reported, never fatal to the rest (KV parity); a torn
/// file is fatal; a newer `DataVersion` is a version
/// refusal (no `.bak` / KV fallback, save not modified).
pub fn decode_entities_nbt(
    bytes: &[u8],
) -> Result<(Vec<EntityRecord>, Vec<String>), String> {
    let tag = read_saved_nbt(bytes)?;
    let map = tag.as_compound()
        .ok_or("entities root is not a compound")?;
    check_data_version(map, "entities")?;
    let list = nbt_root_list(map, "Entities", "entities")?;
    let mut records = Vec::new();
    let mut errors = Vec::new();
    for (i, entry) in list.iter().enumerate() {
        match EntityRecord::from_nbt(entry) {
            Ok(rec) => records.push(rec),
            Err(e) if is_save_version_refused(&e) => {
                return Err(e)
            }
            Err(e) => errors.push(format!("entity {i}: {e}")),
        }
    }
    Ok((records, errors))
}

/// `block-edits.nbt` bytes: root `{DataVersion, BlockEdits:
/// [{Dimension, Pos: IntArray, RuntimeId, Name}],
/// BiomeOverrides: [{Dimension, Pos, Biome}]}`. Sorted like
/// the KV form, so equal worlds encode byte-identically.
/// `Name` is authoritative on load (runtime ids are
/// registry-version-local); both are kept, as in KV.
pub fn encode_block_edits_nbt(
    edits: &[BlockEdit],
    biomes: &[BiomeOverride],
) -> Result<Vec<u8>, String> {
    let mut sorted: Vec<&BlockEdit> = edits.iter().collect();
    sorted.sort();
    let mut sorted_b: Vec<&BiomeOverride> = biomes.iter().collect();
    sorted_b.sort();
    let root = nbt::Tag::compound([
        ("DataVersion", nbt::Tag::Int(NBT_DATA_VERSION)),
        ("BlockEdits", nbt::Tag::List(sorted.iter().map(|e| {
            nbt::Tag::compound([
                ("Dimension", nbt::Tag::Int(e.dimension)),
                ("Pos", nbt::Tag::IntArray(vec![e.x, e.y, e.z])),
                ("RuntimeId", nbt::Tag::Int(e.runtime_id)),
                ("Name", nbt::Tag::string(&e.name)),
            ])
        }).collect())),
        ("BiomeOverrides", nbt::Tag::List(sorted_b.iter().map(|b| {
            nbt::Tag::compound([
                ("Dimension", nbt::Tag::Int(b.dimension)),
                ("Pos", nbt::Tag::IntArray(vec![b.x, b.y, b.z])),
                ("Biome", nbt::Tag::Int(b.biome)),
            ])
        }).collect())),
    ]);
    nbt::write_named("", &root, nbt::Limits::saved())
        .map_err(|e| e.to_string())
}

/// Decode `block-edits.nbt`; bad entries are skipped and
/// reported (KV parity), dimension clamped 0..=2.
pub fn decode_block_edits_nbt(
    bytes: &[u8],
) -> Result<(Vec<BlockEdit>, Vec<BiomeOverride>, Vec<String>), String> {
    let tag = read_saved_nbt(bytes)?;
    let map = tag.as_compound()
        .ok_or("block-edits root is not a compound")?;
    check_data_version(map, "block-edits")?;
    // Both lists required up front (see nbt_root_list):
    // a root carrying only one half is unreadable, not a
    // half-empty world that suppresses the KV fallback.
    let edit_list = nbt_root_list(map, "BlockEdits", "block-edits")?;
    let biome_list =
        nbt_root_list(map, "BiomeOverrides", "block-edits")?;
    let mut edits = Vec::new();
    let mut biomes = Vec::new();
    let mut errors = Vec::new();
    {
        for (i, e) in edit_list.iter().enumerate() {
            if let Some(entry_map) = e.as_compound() {
                check_data_version(entry_map, "block-edit entry")?;
            }
            let parsed = (|| -> Option<BlockEdit> {
                let pos = nbt_block_pos(e.get("Pos"))?;
                Some(BlockEdit {
                    dimension: e.get("Dimension")?.as_i64()?
                        .clamp(0, 2) as i32,
                    x: pos[0], y: pos[1], z: pos[2],
                    runtime_id: clamp_i32(e.get("RuntimeId")?.as_i64()?),
                    name: e.get("Name")?.as_string()?,
                })
            })();
            match parsed {
                Some(edit) => edits.push(edit),
                None => errors.push(format!("edit {i}: bad entry")),
            }
        }
    }
    {
        for (i, b) in biome_list.iter().enumerate() {
            if let Some(entry_map) = b.as_compound() {
                check_data_version(
                    entry_map, "biome-override entry")?;
            }
            let parsed = (|| -> Option<BiomeOverride> {
                let pos = nbt_block_pos(b.get("Pos"))?;
                Some(BiomeOverride {
                    dimension: b.get("Dimension")?.as_i64()?
                        .clamp(0, 2) as i32,
                    x: pos[0], y: pos[1], z: pos[2],
                    biome: clamp_i32(b.get("Biome")?.as_i64()?),
                })
            })();
            match parsed {
                Some(biome) => biomes.push(biome),
                None => errors.push(format!("biome {i}: bad entry")),
            }
        }
    }
    Ok((edits, biomes, errors))
}

/// Shared atomic NBT load: validate main, heal from `.bak`
/// (rewriting main without touching the backup), `Ok(None)`
/// when no copy exists, `Err` when copies exist but neither
/// decodes or either is version-refused (caller quarantines;
/// a version refusal must NOT fall back to KV and re-save).
/// Same contract as [`load_player_nbt`].
fn load_nbt_file<T>(
    path: &Path,
    decode: impl Fn(&[u8]) -> Result<T, String>,
) -> Result<Option<(T, RecoverySource)>, String> {
    match read_decoded_checked(path, decode)? {
        Some(found) => {
            if found.source == RecoverySource::Backup {
                let _ = atomic_write(path, &found.bytes,
                    AtomicOptions { backup: false });
            }
            Ok(Some((found.value, found.source)))
        }
        None => Ok(None),
    }
}
/// Atomically save `world_dir/entities.nbt` (`.bak` previous
/// generation). For a manifest-committed set, pass
/// [`encode_entities_nbt`] bytes to [`write_snapshot_set_bytes`]
/// instead; this standalone form is for migration tooling.
pub fn save_entities_nbt(
    world_dir: &Path,
    records: &[EntityRecord],
    options: AtomicOptions,
) -> std::io::Result<PathBuf> {
    let path = world_dir.join(ENTITIES_NBT_NAME);
    guard_no_newer_save(&path, false)?;
    let bytes = encode_entities_nbt(records)
        .map_err(std::io::Error::other)?;
    atomic_write(&path, &bytes, options)?;
    Ok(path)
}

pub fn load_entities_nbt(
    world_dir: &Path,
) -> Result<Option<((Vec<EntityRecord>, Vec<String>), RecoverySource)>,
            String> {
    load_nbt_file(&world_dir.join(ENTITIES_NBT_NAME),
        decode_entities_nbt)
}

/// Atomically save `world_dir/block-edits.nbt`; see
/// [`save_entities_nbt`] for the manifest-set alternative.
pub fn save_block_edits_nbt(
    world_dir: &Path,
    edits: &[BlockEdit],
    biomes: &[BiomeOverride],
    options: AtomicOptions,
) -> std::io::Result<PathBuf> {
    let path = world_dir.join(BLOCK_EDITS_NBT_NAME);
    guard_no_newer_save(&path, false)?;
    let bytes = encode_block_edits_nbt(edits, biomes)
        .map_err(std::io::Error::other)?;
    atomic_write(&path, &bytes, options)?;
    Ok(path)
}

pub fn load_block_edits_nbt(
    world_dir: &Path,
) -> Result<Option<(
    (Vec<BlockEdit>, Vec<BiomeOverride>, Vec<String>),
    RecoverySource,
)>, String> {
    load_nbt_file(&world_dir.join(BLOCK_EDITS_NBT_NAME),
        decode_block_edits_nbt)
}

// ---------------------------------------------------------------------------
// Containers + structure records NBT (BH wave2, Velors-harmonized)
// The last two KV snapshot files without an NBT form:
// `containers.txt` (containers.rs `ContainerStore::serialize`,
// tab-separated BE/ENDER lines, v6 appended fields) and
// `structure-records.txt` (server.rs materialised-record keys,
// one per line). Same discipline as entities/block-edits above:
// Bedrock disk encoding (LE, u16-LE strings), `DataVersion`,
// `Limits::saved()`, bad entries skipped + reported, torn file
// fatal, newer DataVersion a version refusal (no `.bak` / KV
// fallback). Records here are persistence mirrors (owned strings),
// not the live types: `ContainerRecord` mirrors
// `containers::BlockEntity`, `EnderChestRecord` one
// `ContainerStore::ender_chests` entry, and `StructureRecordSet`
// mirrors `structures::StructureRecords` (the generated
// spawns/POIs/loot/spawners/... beside the blocks) so a future
// server lane can persist generated structure state itself, not
// only the materialised keys. Conversion to/from the live types
// is that lane's wiring; this file stays std-only and does not
// import containers.rs/structures.rs.
//
// Deliberate deviations from the KV/TSV forms, all documented
// at the field: unknown container kinds and `Some("")` optional
// strings survive verbatim (TSV `parse_kind` collapses unknown
// kinds to Chest and empty fields to None); `cook_input`, which
// the TSV form drops, is kept; u32 fields ride as Long (full
// range, like u64-as-Long above); dimension clamps 0..=2 like
// every other NBT record here. Slot items reuse `ItemRecord`
// (a superset of `containers::Stack`: damage/enchants/custom
// name ride along; the server conversion drops what `Stack`
// cannot carry, exactly as it does for player side tables).
// ---------------------------------------------------------------------------

pub const CONTAINERS_NBT_NAME: &str = "containers.nbt";
pub const STRUCTURE_RECORDS_NBT_NAME: &str = "structure-records.nbt";
/// Ender-chest slot count (`ContainerKind::EnderChest`).
pub const ENDER_CHEST_SLOTS: usize = 27;
/// Most slots a container record keeps: slot indices ride in
/// the vanilla `Slot` byte (see `slots_to_nbt`), and no live
/// kind exceeds 27, so 128 is generous headroom, not a limit
/// any real container can hit. Extra slots are dropped on
/// encode and `SlotCount` clamps to this on decode.
pub const MAX_CONTAINER_SLOTS: usize = 128;

/// Known `loot_source` values: which assignment path
/// claimed the table. Stored verbatim as a string so an
/// unknown future source survives a round-trip; absence
/// (`None`) means pre-step-0 / unclaimed, never "normal".
pub const LOOT_SOURCES: &[&str] =
    &["records", "scan", "command", "plugin"];
/// Known `loot_provenance` values: migration audit trail.
/// Absence means not yet migrated (the candidate set);
/// a stamped value makes re-runs skip finished work.
pub const LOOT_PROVENANCES: &[&str] = &[
    "emitted",
    "verified_generic",
    "migrated_rederived",
    "ambiguous_left_generic",
];

/// One persisted block entity / container. Field-for-field
/// mirror of `containers::BlockEntity` minus session state
/// (`viewers`, `dirty`); `kind` is the `ContainerKind` debug
/// name the TSV form writes (`"Chest"`, `"Furnace"`, ...),
/// kept verbatim even when unknown to this build.
#[derive(Clone, Debug, PartialEq)]
pub struct ContainerRecord {
    pub kind: String,
    pub dimension: i32,
    pub x: i32,
    pub y: i32,
    pub z: i32,
    /// Slot-preserving inventory; length is the kind's slot
    /// count (0 for sign/bed/banner), holes stay holes.
    pub slots: Vec<Option<ItemRecord>>,
    pub custom_name: Option<String>,
    pub lock: Option<String>,
    pub loot_table: Option<String>,
    pub loot_seed: i64,
    pub loot_filled: bool,
    /// Assignment path that claimed `loot_table`
    /// ([`LOOT_SOURCES`]); `None` = pre-step-0 save.
    pub loot_source: Option<String>,
    /// Migration audit stamp ([`LOOT_PROVENANCES`]);
    /// `None` = not yet migrated.
    pub loot_provenance: Option<String>,
    pub burn_ticks_left: u32,
    pub burn_ticks_total: u32,
    pub cook_progress: u32,
    pub cook_total: u32,
    /// Furnace input currently cooking. The TSV form drops
    /// this (a restart forgets a mid-cook swap); NBT keeps it.
    pub cook_input: Option<String>,
    pub xp_stored: f32,
    pub brew_ticks_left: u32,
    pub brew_fuel: u8,
    pub brew_ingredient: Option<String>,
    pub transfer_cooldown: u32,
    pub facing: [i32; 3],
    pub sign_lines: [String; 4],
    pub sign_back_lines: [String; 4],
    pub color: u8,
    pub page: u32,
    pub book_pages: u32,
    /// Double-chest partner position (same dimension).
    pub paired_with: Option<[i32; 3]>,
    pub enchant_seed: i64,
    pub beacon_primary: i32,
    pub beacon_secondary: i32,
    pub beacon_levels: u8,
    pub disabled_slots: u16,
    /// Banner patterns (pattern id, dye colour).
    pub patterns: Vec<(String, u32)>,
    pub is_movable: bool,
    pub campfire_timers: [u32; 4],
    pub last_interacted_slot: Option<usize>,
    pub crafting_ticks: i32,
    pub crafter_triggered: bool,
    /// Forward-compat pairs, like `EntityRecord::extra`.
    pub extra: Vec<(String, String)>,
}

impl Default for ContainerRecord {
    /// `BlockEntity::new` defaults: facing down, cook total
    /// 200, movable. Kind/position are the caller's to set.
    fn default() -> Self {
        ContainerRecord {
            kind: String::new(),
            dimension: 0,
            x: 0,
            y: 0,
            z: 0,
            slots: Vec::new(),
            custom_name: None,
            lock: None,
            loot_table: None,
            loot_seed: 0,
            loot_filled: false,
            loot_source: None,
            loot_provenance: None,
            burn_ticks_left: 0,
            burn_ticks_total: 0,
            cook_progress: 0,
            cook_total: 200,
            cook_input: None,
            xp_stored: 0.0,
            brew_ticks_left: 0,
            brew_fuel: 0,
            brew_ingredient: None,
            transfer_cooldown: 0,
            facing: [0, -1, 0],
            sign_lines: Default::default(),
            sign_back_lines: Default::default(),
            color: 0,
            page: 0,
            book_pages: 0,
            paired_with: None,
            enchant_seed: 0,
            beacon_primary: 0,
            beacon_secondary: 0,
            beacon_levels: 0,
            disabled_slots: 0,
            patterns: Vec::new(),
            is_movable: true,
            campfire_timers: [0; 4],
            last_interacted_slot: None,
            crafting_ticks: 0,
            crafter_triggered: false,
            extra: Vec::new(),
        }
    }
}

/// One player's ender-chest contents (27 slots), keyed by the
/// same player name string the TSV `ENDER` line carries.
#[derive(Clone, Debug, PartialEq)]
pub struct EnderChestRecord {
    pub player: String,
    pub slots: Vec<Option<ItemRecord>>,
}

fn nbt_u32(
    map: &nbt::Compound,
    key: &str,
    default: u32,
) -> u32 {
    map.get_str(key)
        .and_then(nbt::Tag::as_i64)
        .map(|v| v.clamp(0, i64::from(u32::MAX)) as u32)
        .unwrap_or(default)
}

fn extra_to_nbt(extra: &[(String, String)]) -> nbt::Tag {
    nbt::Tag::List(extra.iter().map(|(k, v)| {
        nbt::Tag::compound([
            ("k", nbt::Tag::string(&k)),
            ("v", nbt::Tag::string(&v)),
        ])
    }).collect())
}

fn extra_from_nbt(tag: Option<&nbt::Tag>) -> Vec<(String, String)> {
    tag.and_then(nbt::Tag::as_list)
        .map(|l| l.iter().filter_map(|e| Some((
            e.get("k")?.as_string()?,
            e.get("v")?.as_string()?,
        ))).collect())
        .unwrap_or_default()
}

/// Prefix of `extra` keys carrying an unknown top-level NBT
/// key losslessly: key is `velors:nbt-extra:<hex(key)>`,
/// value is hex of the named-root disk encoding of the tag.
/// This keeps Velors-style unknown tags through a
/// load/re-save (and across the KV form, whose `extra`
/// round-trips) without adding an `extra_nbt` field that
/// would break struct literals in server.rs. Known fields
/// always win on re-emit; preservation is not a substitute
/// for the DataVersion refusal.
pub const NBT_EXTRA_PREFIX: &str = "velors:nbt-extra:";

fn hex_encode(bytes: &[u8]) -> String {
    // One hex encoder for the module (see encode_hex);
    // this copy allocated one String per byte via format!.
    encode_hex(bytes)
}
fn hex_decode(text: &str) -> Option<Vec<u8>> {
    // Byte-wise, never a str slice: a crafted extra
    // key/value like "aéx" (even byte length, multibyte
    // char straddling the pair boundary) put the old
    // `&text[i..i + 2]` end inside the char and panicked
    // the whole save instead of skipping the malformed
    // entry (same class as unescape's "%aé").
    if text.len() % 2 != 0 {
        return None;
    }
    text.as_bytes()
        .chunks_exact(2)
        .map(|pair| {
            let hi = char::from(pair[0]).to_digit(16)?;
            let lo = char::from(pair[1]).to_digit(16)?;
            Some(((hi << 4) | lo) as u8)
        })
        .collect()
}

/// Append every top-level key not in `known` to `extra`
/// (skipping ones already represented there).
fn nbt_unknown_to_extra(
    map: &nbt::Compound,
    known: &[&str],
    extra: &mut Vec<(String, String)>,
) {
    // Seen-key set, not a scan of `extra` per unknown key:
    // a crafted compound with tens of thousands of unknown
    // keys beside a long `velors:extra` list made decode
    // quadratic in the entry count (the manifest-member
    // duplicate scan had the same shape). Semantics are
    // unchanged: first representation wins, order kept.
    let mut seen: BTreeSet<String> =
        extra.iter().map(|(k, _)| k.clone()).collect();
    for (key, tag) in map {
        if known.iter().any(|known| key == known) {
            continue;
        }
        // An unpaired-surrogate key has no UTF-8 hex form to
        // preserve it under; skip it (disk keys are validated
        // UTF-8, so only a hand-built tag can carry one).
        let Ok(key_text) = key.to_string() else {
            continue;
        };
        let extra_key = format!(
            "{NBT_EXTRA_PREFIX}{}",
            hex_encode(key_text.as_bytes()));
        if seen.contains(&extra_key) {
            continue;
        }
        if let Ok(bytes) =
            nbt::write_named("", tag, nbt::Limits::saved())
        {
            seen.insert(extra_key.clone());
            extra.push((extra_key, hex_encode(&bytes)));
        }
    }
}

/// Re-emit `velors:nbt-extra:` entries into `map`, never
/// overwriting a known field already present.
fn nbt_extra_into_map(
    extra: &[(String, String)],
    map: &mut nbt::Compound,
) {
    for (key, value) in extra {
        let Some(hex_key) = key.strip_prefix(NBT_EXTRA_PREFIX)
        else {
            continue;
        };
        let Some(key_bytes) = hex_decode(hex_key) else {
            continue;
        };
        let Ok(key) = String::from_utf8(key_bytes) else {
            continue;
        };
        if map.contains_str(&key) {
            continue;
        }
        let Some(bytes) = hex_decode(value) else { continue };
        if let Ok((_, tag)) =
            nbt::read_named_exact(&bytes, nbt::Limits::saved())
        {
            map.insert(key.into(), tag);
        }
    }
}

/// Container slot list with its exact length: `Items` in the
/// vanilla occupied-slot shape plus `SlotCount`, because a
/// trailing run of empty slots (or a 0-slot sign) is otherwise
/// indistinguishable from a shorter container.
fn container_slots_to_nbt(
    map: &mut nbt::Compound,
    slots: &[Option<ItemRecord>],
) {
    let kept = &slots[..slots.len().min(MAX_CONTAINER_SLOTS)];
    map.insert("SlotCount".into(),
        nbt::Tag::Int(kept.len() as i32));
    map.insert("Items".into(), slots_to_nbt(kept));
}

fn container_slots_from_nbt(
    map: &nbt::Compound,
    default_count: usize,
) -> Vec<Option<ItemRecord>> {
    let count = map.get_str("SlotCount")
        .and_then(nbt::Tag::as_i64)
        .map(|v| v.clamp(0, MAX_CONTAINER_SLOTS as i64) as usize)
        .unwrap_or_else(|| default_count.min(MAX_CONTAINER_SLOTS));
    let mut slots = slots_from_nbt(map.get_str("Items"), count);
    // containers::Stack treats air as empty (parse_slots drops
    // it); ItemRecord alone would keep it as a real item.
    for slot in &mut slots {
        if slot.as_ref().is_some_and(|i| i.name == "minecraft:air") {
            *slot = None;
        }
    }
    slots
}

const CONTAINER_NBT_KEYS: &[&str] = &[
    "DataVersion", "Kind", "Dimension", "Pos", "SlotCount",
    "Items", "CustomName", "Lock", "LootTable", "LootSource",
    "LootProvenance", "CookInput", "BrewIngredient",
    "LootSeed", "LootFilled", "BurnTicksLeft",
    "BurnTicksTotal", "CookProgress", "CookTotal",
    "BrewTicksLeft", "TransferCooldown", "Page", "BookPages",
    "XpStored", "BrewFuel", "Facing", "SignLines",
    "SignBackLines", "Color", "PairedWith", "EnchantSeed",
    "BeaconPrimary", "BeaconSecondary", "BeaconLevels",
    "DisabledSlots", "Patterns", "IsMovable",
    "CampfireTimers", "LastInteractedSlot", "CraftingTicks",
    "CrafterTriggered", "velors:extra",
];

impl ContainerRecord {
    pub fn to_nbt(&self) -> nbt::Tag {
        let mut map = std::collections::BTreeMap::new();
        map.insert("Kind".into(),
            nbt::Tag::string(&self.kind));
        map.insert("Dimension".into(),
            nbt::Tag::Int(self.dimension));
        map.insert("Pos".into(),
            nbt::Tag::IntArray(vec![self.x, self.y, self.z]));
        container_slots_to_nbt(&mut map, &self.slots);
        let mut put = |k: &str, v: nbt::Tag| {
            map.insert(k.into(), v);
        };
        // Optional strings: omitted when None, kept when
        // Some("") — the TSV form cannot tell those apart.
        for (k, v) in [
            ("CustomName", &self.custom_name),
            ("Lock", &self.lock),
            ("LootTable", &self.loot_table),
            ("LootSource", &self.loot_source),
            ("LootProvenance", &self.loot_provenance),
            ("CookInput", &self.cook_input),
            ("BrewIngredient", &self.brew_ingredient),
        ] {
            if let Some(v) = v {
                put(k, nbt::Tag::string(&v));
            }
        }
        put("LootSeed", nbt::Tag::Long(self.loot_seed));
        put("LootFilled", nbt::Tag::Byte(i8::from(self.loot_filled)));
        // u32 timers as Long: full range round-trips.
        for (k, v) in [
            ("BurnTicksLeft", self.burn_ticks_left),
            ("BurnTicksTotal", self.burn_ticks_total),
            ("CookProgress", self.cook_progress),
            ("CookTotal", self.cook_total),
            ("BrewTicksLeft", self.brew_ticks_left),
            ("TransferCooldown", self.transfer_cooldown),
            ("Page", self.page),
            ("BookPages", self.book_pages),
        ] {
            put(k, nbt::Tag::Long(i64::from(v)));
        }
        put("XpStored", nbt::Tag::float(self.xp_stored));
        put("BrewFuel", nbt::Tag::Int(i32::from(self.brew_fuel)));
        put("Facing", nbt::Tag::IntArray(self.facing.to_vec()));
        put("SignLines", nbt::Tag::List(self.sign_lines.iter()
            .map(|l| nbt::Tag::string(&l)).collect()));
        put("SignBackLines", nbt::Tag::List(self.sign_back_lines
            .iter().map(|l| nbt::Tag::string(&l)).collect()));
        put("Color", nbt::Tag::Int(i32::from(self.color)));
        if let Some(p) = self.paired_with {
            put("PairedWith", nbt::Tag::IntArray(p.to_vec()));
        }
        put("EnchantSeed", nbt::Tag::Long(self.enchant_seed));
        put("BeaconPrimary", nbt::Tag::Int(self.beacon_primary));
        put("BeaconSecondary", nbt::Tag::Int(self.beacon_secondary));
        put("BeaconLevels",
            nbt::Tag::Int(i32::from(self.beacon_levels)));
        put("DisabledSlots",
            nbt::Tag::Int(i32::from(self.disabled_slots)));
        put("Patterns", nbt::Tag::List(self.patterns.iter()
            .filter(|(pat, _)| !pat.is_empty())
            .map(|(pat, c)| nbt::Tag::compound([
                ("Pattern", nbt::Tag::string(&pat)),
                ("Color", nbt::Tag::Long(i64::from(*c))),
            ])).collect()));
        put("IsMovable", nbt::Tag::Byte(i8::from(self.is_movable)));
        put("CampfireTimers", nbt::Tag::LongArray(
            self.campfire_timers.iter().map(|v| i64::from(*v))
                .collect()));
        // -1 = never touched, the TSV sentinel. Saturate
        // like the piglin/player u64 deadlines: `as i64`
        // wrapped a huge usize negative, which decodes
        // back as None (never touched).
        put("LastInteractedSlot", nbt::Tag::Long(
            self.last_interacted_slot
                .map(|i| i64::try_from(i).unwrap_or(i64::MAX))
                .unwrap_or(-1)));
        put("CraftingTicks", nbt::Tag::Int(self.crafting_ticks));
        put("CrafterTriggered",
            nbt::Tag::Byte(i8::from(self.crafter_triggered)));
        if !self.extra.is_empty() {
            put("velors:extra", extra_to_nbt(&self.extra));
        }
        nbt_extra_into_map(&self.extra, &mut map);
        nbt::Tag::Compound(map)
    }

    /// Decode one container compound. `Err` only for a missing
    /// kind or position (the two fields with no sane default);
    /// everything else defaults/clamps field by field, with
    /// `BlockEntity::new` defaults for absent keys so a legacy
    /// or partial compound means what a fresh block entity
    /// would. Unknown kinds are kept verbatim.
    pub fn from_nbt(tag: &nbt::Tag) -> Result<ContainerRecord, String> {
        let map = tag.as_compound()
            .ok_or("container root is not a compound")?;
        check_data_version(map, "container")?;
        let kind = map.get_str("Kind").and_then(nbt::Tag::as_string)
            .filter(|s| !s.is_empty())
            .ok_or("container record missing kind")?;
        let pos = nbt_block_pos(map.get_str("Pos"))
            .ok_or("container record position invalid")?;
        let i64_of = |k: &str| map.get_str(k).and_then(nbt::Tag::as_i64);
        let bool_of = |k: &str, default: bool| {
            map.get_str(k).and_then(nbt::Tag::as_bool).unwrap_or(default)
        };
        let opt_str = |k: &str| {
            map.get_str(k).and_then(nbt::Tag::as_string)
        };
        let lines = |k: &str| {
            let mut out: [String; 4] = Default::default();
            for (i, l) in nbt_strings(map.get_str(k))
                .into_iter().take(4).enumerate()
            {
                out[i] = l;
            }
            out
        };
        let mut campfire_timers = [0u32; 4];
        if let Some(nbt::Tag::LongArray(vals)) =
            map.get_str("CampfireTimers")
        {
            for (i, v) in vals.iter().take(4).enumerate() {
                campfire_timers[i] =
                    (*v).clamp(0, i64::from(u32::MAX)) as u32;
            }
        }
        let mut extra = extra_from_nbt(map.get_str("velors:extra"));
        nbt_unknown_to_extra(map, CONTAINER_NBT_KEYS, &mut extra);
        Ok(ContainerRecord {
            kind,
            dimension: i64_of("Dimension").unwrap_or(0)
                .clamp(0, 2) as i32,
            x: pos[0],
            y: pos[1],
            z: pos[2],
            slots: container_slots_from_nbt(map, 0),
            custom_name: opt_str("CustomName"),
            lock: opt_str("Lock"),
            loot_table: opt_str("LootTable"),
            loot_seed: i64_of("LootSeed").unwrap_or(0),
            loot_filled: bool_of("LootFilled", false),
            loot_source: opt_str("LootSource"),
            loot_provenance: opt_str("LootProvenance"),
            burn_ticks_left: nbt_u32(map, "BurnTicksLeft", 0),
            burn_ticks_total: nbt_u32(map, "BurnTicksTotal", 0),
            cook_progress: nbt_u32(map, "CookProgress", 0),
            cook_total: nbt_u32(map, "CookTotal", 200),
            cook_input: opt_str("CookInput"),
            // Clamp to the f32 range: a crafted finite
            // Double past f32::MAX cast to infinity,
            // which the next encode/decode then dropped
            // to 0.0 via this same finite filter.
            xp_stored: map.get_str("XpStored")
                .and_then(nbt::Tag::as_f64)
                .filter(|v| v.is_finite())
                .map(|v| v.clamp(
                    f64::from(f32::MIN), f64::from(f32::MAX)))
                .unwrap_or(0.0) as f32,
            brew_ticks_left: nbt_u32(map, "BrewTicksLeft", 0),
            brew_fuel: i64_of("BrewFuel").unwrap_or(0)
                .clamp(0, 255) as u8,
            brew_ingredient: opt_str("BrewIngredient"),
            transfer_cooldown: nbt_u32(map, "TransferCooldown", 0),
            facing: nbt_block_pos(map.get_str("Facing"))
                .unwrap_or([0, -1, 0]),
            sign_lines: lines("SignLines"),
            sign_back_lines: lines("SignBackLines"),
            color: i64_of("Color").unwrap_or(0).clamp(0, 255) as u8,
            page: nbt_u32(map, "Page", 0),
            book_pages: nbt_u32(map, "BookPages", 0),
            paired_with: nbt_block_pos(map.get_str("PairedWith")),
            enchant_seed: i64_of("EnchantSeed").unwrap_or(0),
            beacon_primary: clamp_i32(
                i64_of("BeaconPrimary").unwrap_or(0)),
            beacon_secondary: clamp_i32(
                i64_of("BeaconSecondary").unwrap_or(0)),
            beacon_levels: i64_of("BeaconLevels").unwrap_or(0)
                .clamp(0, 255) as u8,
            disabled_slots: i64_of("DisabledSlots").unwrap_or(0)
                .clamp(0, 65_535) as u16,
            // Same tolerance as ItemRecord patterns: an
            // empty id or a missing/wrong-typed colour
            // skips the entry, never invents dye 0.
            patterns: map.get_str("Patterns")
                .and_then(nbt::Tag::as_list)
                .map(|l| l.iter().filter_map(|p| {
                    let id = p.get("Pattern")?.as_string()?;
                    if id.is_empty() {
                        return None;
                    }
                    Some((
                        id.to_string(),
                        p.get("Color")
                            .and_then(nbt::Tag::as_i64)?
                            .clamp(0, i64::from(u32::MAX))
                            as u32,
                    ))
                }).collect())
                .unwrap_or_default(),
            is_movable: bool_of("IsMovable", true),
            campfire_timers,
            last_interacted_slot: i64_of("LastInteractedSlot")
                .filter(|v| *v >= 0)
                .map(|v| v as usize),
            crafting_ticks: clamp_i32(
                i64_of("CraftingTicks").unwrap_or(0)),
            crafter_triggered: bool_of("CrafterTriggered", false),
            extra,
        })
    }
}

impl EnderChestRecord {
    pub fn to_nbt(&self) -> nbt::Tag {
        let mut map = std::collections::BTreeMap::new();
        map.insert("Player".into(),
            nbt::Tag::string(&self.player));
        container_slots_to_nbt(&mut map, &self.slots);
        nbt::Tag::Compound(map)
    }

    /// `Err` only for a missing player key; slots default to
    /// the 27-slot ender shape when `SlotCount` is absent.
    pub fn from_nbt(tag: &nbt::Tag) -> Result<EnderChestRecord, String> {
        let map = tag.as_compound()
            .ok_or("ender chest root is not a compound")?;
        check_data_version(map, "ender chest")?;
        let player = map.get_str("Player").and_then(nbt::Tag::as_string)
            .filter(|s| !s.is_empty())
            .ok_or("ender chest record missing player")?;
        Ok(EnderChestRecord {
            player,
            slots: container_slots_from_nbt(map, ENDER_CHEST_SLOTS),
        })
    }
}

/// `containers.nbt` bytes: root `{DataVersion, Containers:
/// [...], EnderChests: [...]}`. Sorted by position/player, so
/// equal stores encode byte-identically (the TSV form iterates
/// a HashMap and does not).
pub fn encode_containers_nbt(
    containers: &[ContainerRecord],
    ender_chests: &[EnderChestRecord],
) -> Result<Vec<u8>, String> {
    let mut sorted: Vec<&ContainerRecord> = containers.iter().collect();
    sorted.sort_by(|a, b| {
        (a.dimension, a.x, a.y, a.z, &a.kind)
            .cmp(&(b.dimension, b.x, b.y, b.z, &b.kind))
    });
    let mut sorted_e: Vec<&EnderChestRecord> =
        ender_chests.iter().collect();
    sorted_e.sort_by(|a, b| a.player.cmp(&b.player));
    let root = nbt::Tag::compound([
        ("DataVersion", nbt::Tag::Int(NBT_DATA_VERSION)),
        ("Containers", nbt::Tag::List(
            sorted.iter().map(|c| c.to_nbt()).collect())),
        ("EnderChests", nbt::Tag::List(
            sorted_e.iter().map(|c| c.to_nbt()).collect())),
    ]);
    nbt::write_named("", &root, nbt::Limits::saved())
        .map_err(|e| e.to_string())
}

/// Decode `containers.nbt`. Bad entries are skipped and
/// reported; a duplicate position/player keeps the last entry
/// (TSV deserialize inserts into a map, last wins) and is
/// reported too, so a torn merge is never silent.
pub fn decode_containers_nbt(
    bytes: &[u8],
) -> Result<(Vec<ContainerRecord>, Vec<EnderChestRecord>,
             Vec<String>), String> {
    let tag = read_saved_nbt(bytes)?;
    let map = tag.as_compound()
        .ok_or("containers root is not a compound")?;
    check_data_version(map, "containers")?;
    // Both lists required up front (see nbt_root_list).
    let container_list =
        nbt_root_list(map, "Containers", "containers")?;
    let ender_list =
        nbt_root_list(map, "EnderChests", "containers")?;
    let mut containers: Vec<ContainerRecord> = Vec::new();
    let mut ender_chests: Vec<EnderChestRecord> = Vec::new();
    let mut errors = Vec::new();
    // Duplicate identity -> index maps, not a scan of the
    // records decoded so far per entry: that scan made
    // decode quadratic, and the saved-NBT node cap still
    // admits enough small entries for a crafted file to
    // hang startup (same shape as the manifest-member
    // scan). Last still wins in the first occurrence's
    // slot, and the error text/order are unchanged.
    let mut container_index: BTreeMap<(i32, i32, i32, i32), usize> =
        BTreeMap::new();
    {
        for (i, entry) in container_list.iter().enumerate() {
            match ContainerRecord::from_nbt(entry) {
                Ok(rec) => {
                    let key =
                        (rec.dimension, rec.x, rec.y, rec.z);
                    if let Some(&idx) =
                        container_index.get(&key)
                    {
                        errors.push(format!(
                            "container {i}: duplicate position \
                             {},{},{},{} (last wins)",
                            rec.dimension, rec.x, rec.y, rec.z));
                        containers[idx] = rec;
                    } else {
                        container_index
                            .insert(key, containers.len());
                        containers.push(rec);
                    }
                }
                Err(e) if is_save_version_refused(&e) => {
                    return Err(e)
                }
                Err(e) => errors.push(format!("container {i}: {e}")),
            }
        }
    }
    let mut ender_index: BTreeMap<String, usize> =
        BTreeMap::new();
    {
        for (i, entry) in ender_list.iter().enumerate() {
            match EnderChestRecord::from_nbt(entry) {
                Ok(rec) => {
                    if let Some(&idx) =
                        ender_index.get(rec.player.as_str())
                    {
                        errors.push(format!(
                            "ender chest {i}: duplicate player \
                             {:?} (last wins)", rec.player));
                        ender_chests[idx] = rec;
                    } else {
                        ender_index.insert(
                            rec.player.clone(),
                            ender_chests.len());
                        ender_chests.push(rec);
                    }
                }
                Err(e) if is_save_version_refused(&e) => {
                    return Err(e)
                }
                Err(e) => {
                    errors.push(format!("ender chest {i}: {e}"))
                }
            }
        }
    }
    Ok((containers, ender_chests, errors))
}

/// Atomically save `world_dir/containers.nbt`; see
/// [`save_entities_nbt`] for the manifest-set alternative
/// (pass [`encode_containers_nbt`] bytes to
/// [`write_snapshot_set_bytes`]).
pub fn save_containers_nbt(
    world_dir: &Path,
    containers: &[ContainerRecord],
    ender_chests: &[EnderChestRecord],
    options: AtomicOptions,
) -> std::io::Result<PathBuf> {
    let path = world_dir.join(CONTAINERS_NBT_NAME);
    guard_no_newer_save(&path, false)?;
    let bytes = encode_containers_nbt(containers, ender_chests)
        .map_err(std::io::Error::other)?;
    atomic_write(&path, &bytes, options)?;
    Ok(path)
}

pub fn load_containers_nbt(
    world_dir: &Path,
) -> Result<Option<(
    (Vec<ContainerRecord>, Vec<EnderChestRecord>, Vec<String>),
    RecoverySource,
)>, String> {
    load_nbt_file(&world_dir.join(CONTAINERS_NBT_NAME),
        decode_containers_nbt)
}

// --- Structure records -----------------------------------------------------
// Owned mirrors of structures.rs record types (`&'static str`
// fields become String; `BlockPos3` becomes [i32; 3]).

/// Mirror of `structures::StructureSpawn`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct StructureSpawnRecord {
    pub key: String,
    /// Bedrock actor id, e.g. `minecraft:villager`.
    pub kind: String,
    pub pos: [f64; 3],
    pub profession: Option<String>,
    pub biome_variant: Option<String>,
    pub color: Option<String>,
    pub home_bed: Option<[i32; 3]>,
    pub workstation: Option<[i32; 3]>,
    pub meeting: Option<[i32; 3]>,
    pub baby: bool,
    pub persistent: bool,
    pub captain: bool,
    pub piece: String,
}

/// Mirror of `structures::PoiRecord`. `kind` is the POI id
/// (`PoiKind::id`): `minecraft:home`, `minecraft:meeting`, or
/// `minecraft:<profession>` for a job site.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct StructurePoiRecord {
    pub key: String,
    pub kind: String,
    pub pos: [i32; 3],
    pub block: String,
    pub color: Option<String>,
    pub piece: String,
}

/// Mirror of `structures::LootRecord`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct StructureLootRecord {
    pub key: String,
    pub pos: [i32; 3],
    pub block: String,
    pub loot_table: String,
    pub loot_seed: i64,
    pub piece: String,
    /// Assignment path ([`LOOT_SOURCES`]); `None` =
    /// pre-step-0 record.
    pub loot_source: Option<String>,
    /// Migration audit stamp ([`LOOT_PROVENANCES`]);
    /// `None` = not yet migrated.
    pub loot_provenance: Option<String>,
}

/// Mirror of `structures::SpawnerRecord`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct StructureSpawnerRecord {
    pub key: String,
    pub pos: [i32; 3],
    pub mob: String,
    pub spawn_count: i32,
    pub spawn_range: i32,
    pub min_spawn_delay: i32,
    pub max_spawn_delay: i32,
    pub required_player_range: i32,
    pub max_nearby_entities: i32,
    pub piece: String,
}

/// Mirror of `structures::TrialSpawnerRecord`. `category` is
/// `melee` / `small_melee` / `ranged` / `breeze`
/// (`TrialCategory`); unknown values survive verbatim.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct StructureTrialSpawnerRecord {
    pub key: String,
    pub pos: [i32; 3],
    pub category: String,
    pub mob: String,
    pub piece: String,
}

/// Mirror of `structures::VaultRecord`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct StructureVaultRecord {
    pub key: String,
    pub pos: [i32; 3],
    pub ominous: bool,
    pub facing: String,
    pub piece: String,
}

/// Mirror of `structures::BlockEntityRecord` (generated
/// banner/bed/skull block-actor data).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct StructureBlockEntityRecord {
    pub key: String,
    pub pos: [i32; 3],
    /// `banner`, `bed` or `skull`.
    pub kind: String,
    pub color: Option<String>,
    pub piece: String,
}

/// Mirror of `structures::VillageInfo`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct StructureVillageRecord {
    pub village_type: String,
    pub centre: [i32; 3],
    pub meeting: Option<[i32; 3]>,
    pub radius: i32,
    pub beds: usize,
    pub workstations: usize,
    pub pieces: usize,
}

/// Mirror of `structures::StructureRecords`: everything one
/// generated structure carries beside its blocks.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct StructureRecordSet {
    pub structure: String,
    pub origin: [i32; 2],
    pub village: Option<StructureVillageRecord>,
    pub spawns: Vec<StructureSpawnRecord>,
    pub pois: Vec<StructurePoiRecord>,
    pub loot: Vec<StructureLootRecord>,
    pub spawners: Vec<StructureSpawnerRecord>,
    pub trial_spawners: Vec<StructureTrialSpawnerRecord>,
    pub vaults: Vec<StructureVaultRecord>,
    pub block_entities: Vec<StructureBlockEntityRecord>,
    pub waterlogged: Vec<[i32; 3]>,
}

fn opt_str_tag(
    map: &mut nbt::Compound,
    key: &str,
    value: &Option<String>,
) {
    if let Some(v) = value {
        map.insert(key.into(), nbt::Tag::string(&v));
    }
}

fn opt_pos_tag(
    map: &mut nbt::Compound,
    key: &str,
    value: Option<[i32; 3]>,
) {
    if let Some(p) = value {
        map.insert(key.into(),
            nbt::Tag::IntArray(p.to_vec()));
    }
}

impl StructureRecordSet {
    pub fn to_nbt(&self) -> nbt::Tag {
        let mut map = std::collections::BTreeMap::new();
        let mut put = |k: &str, v: nbt::Tag| {
            map.insert(k.into(), v);
        };
        put("Structure", nbt::Tag::string(&self.structure));
        put("Origin", nbt::Tag::IntArray(self.origin.to_vec()));
        if let Some(v) = &self.village {
            let mut m = std::collections::BTreeMap::new();
            m.insert("VillageType".into(),
                nbt::Tag::string(&v.village_type));
            m.insert("Centre".into(),
                nbt::Tag::IntArray(v.centre.to_vec()));
            opt_pos_tag(&mut m, "Meeting", v.meeting);
            m.insert("Radius".into(), nbt::Tag::Int(v.radius));
            for (k, n) in [("Beds", v.beds),
                           ("Workstations", v.workstations),
                           ("Pieces", v.pieces)] {
                // Saturate, never wrap: `as i64` turned
                // a huge usize count negative, which the
                // decoder's max(0) read back as 0.
                m.insert(k.into(), nbt::Tag::Long(
                    i64::try_from(n).unwrap_or(i64::MAX)));
            }
            put("Village", nbt::Tag::Compound(m));
        }
        put("Spawns", nbt::Tag::List(self.spawns.iter().map(|s| {
            let mut m = std::collections::BTreeMap::new();
            m.insert("Key".into(), nbt::Tag::string(&s.key));
            m.insert("Kind".into(),
                nbt::Tag::string(&s.kind));
            m.insert("Pos".into(), nbt_doubles(&s.pos));
            opt_str_tag(&mut m, "Profession", &s.profession);
            opt_str_tag(&mut m, "BiomeVariant", &s.biome_variant);
            opt_str_tag(&mut m, "Color", &s.color);
            opt_pos_tag(&mut m, "HomeBed", s.home_bed);
            opt_pos_tag(&mut m, "Workstation", s.workstation);
            opt_pos_tag(&mut m, "Meeting", s.meeting);
            m.insert("Baby".into(),
                nbt::Tag::Byte(i8::from(s.baby)));
            m.insert("Persistent".into(),
                nbt::Tag::Byte(i8::from(s.persistent)));
            m.insert("Captain".into(),
                nbt::Tag::Byte(i8::from(s.captain)));
            m.insert("Piece".into(),
                nbt::Tag::string(&s.piece));
            nbt::Tag::Compound(m)
        }).collect()));
        put("Pois", nbt::Tag::List(self.pois.iter().map(|p| {
            let mut m = std::collections::BTreeMap::new();
            m.insert("Key".into(), nbt::Tag::string(&p.key));
            m.insert("Kind".into(),
                nbt::Tag::string(&p.kind));
            m.insert("Pos".into(),
                nbt::Tag::IntArray(p.pos.to_vec()));
            m.insert("Block".into(),
                nbt::Tag::string(&p.block));
            opt_str_tag(&mut m, "Color", &p.color);
            m.insert("Piece".into(),
                nbt::Tag::string(&p.piece));
            nbt::Tag::Compound(m)
        }).collect()));
        put("Loot", nbt::Tag::List(self.loot.iter().map(|l| {
            let mut m = std::collections::BTreeMap::new();
            m.insert("Key".into(), nbt::Tag::string(&l.key));
            m.insert("Pos".into(),
                nbt::Tag::IntArray(l.pos.to_vec()));
            m.insert("Block".into(),
                nbt::Tag::string(&l.block));
            m.insert("LootTable".into(),
                nbt::Tag::string(&l.loot_table));
            m.insert("LootSeed".into(), nbt::Tag::Long(l.loot_seed));
            m.insert("Piece".into(),
                nbt::Tag::string(&l.piece));
            opt_str_tag(&mut m, "LootSource", &l.loot_source);
            opt_str_tag(
                &mut m, "LootProvenance", &l.loot_provenance);
            nbt::Tag::Compound(m)
        }).collect()));
        put("Spawners", nbt::Tag::List(self.spawners.iter()
            .map(|s| nbt::Tag::compound([
                ("Key", nbt::Tag::string(&s.key)),
                ("Pos", nbt::Tag::IntArray(s.pos.to_vec())),
                ("Mob", nbt::Tag::string(&s.mob)),
                ("SpawnCount", nbt::Tag::Int(s.spawn_count)),
                ("SpawnRange", nbt::Tag::Int(s.spawn_range)),
                ("MinSpawnDelay",
                    nbt::Tag::Int(s.min_spawn_delay)),
                ("MaxSpawnDelay",
                    nbt::Tag::Int(s.max_spawn_delay)),
                ("RequiredPlayerRange",
                    nbt::Tag::Int(s.required_player_range)),
                ("MaxNearbyEntities",
                    nbt::Tag::Int(s.max_nearby_entities)),
                ("Piece", nbt::Tag::string(&s.piece)),
            ])).collect()));
        put("TrialSpawners", nbt::Tag::List(self.trial_spawners
            .iter().map(|s| nbt::Tag::compound([
                ("Key", nbt::Tag::string(&s.key)),
                ("Pos", nbt::Tag::IntArray(s.pos.to_vec())),
                ("Category",
                    nbt::Tag::string(&s.category)),
                ("Mob", nbt::Tag::string(&s.mob)),
                ("Piece", nbt::Tag::string(&s.piece)),
            ])).collect()));
        put("Vaults", nbt::Tag::List(self.vaults.iter()
            .map(|v| nbt::Tag::compound([
                ("Key", nbt::Tag::string(&v.key)),
                ("Pos", nbt::Tag::IntArray(v.pos.to_vec())),
                ("Ominous", nbt::Tag::Byte(i8::from(v.ominous))),
                ("Facing", nbt::Tag::string(&v.facing)),
                ("Piece", nbt::Tag::string(&v.piece)),
            ])).collect()));
        put("BlockEntities", nbt::Tag::List(self.block_entities
            .iter().map(|b| {
                let mut m = std::collections::BTreeMap::new();
                m.insert("Key".into(),
                    nbt::Tag::string(&b.key));
                m.insert("Pos".into(),
                    nbt::Tag::IntArray(b.pos.to_vec()));
                m.insert("Kind".into(),
                    nbt::Tag::string(&b.kind));
                opt_str_tag(&mut m, "Color", &b.color);
                m.insert("Piece".into(),
                    nbt::Tag::string(&b.piece));
                nbt::Tag::Compound(m)
            }).collect()));
        put("Waterlogged", nbt::Tag::List(self.waterlogged.iter()
            .map(|p| nbt::Tag::IntArray(p.to_vec())).collect()));
        nbt::Tag::Compound(map)
    }

    /// Decode one structure compound, appending a message to
    /// `errors` for every skipped sub-entry. `Err` only when
    /// the compound itself is unusable (not a compound, or no
    /// `Structure` name); a bad `Origin` defaults to `[0, 0]`
    /// and bad sub-entries (missing kind/mob/position) are
    /// dropped, never fatal to the rest of the set.
    pub fn from_nbt(
        tag: &nbt::Tag,
        errors: &mut Vec<String>,
    ) -> Result<StructureRecordSet, String> {
        let map = tag.as_compound()
            .ok_or("structure root is not a compound")?;
        check_data_version(map, "structure")?;
        // Sub-entry version refusals are fatal to the set,
        // not skipped entries: dropping a newer loot/spawn
        // entry and re-saving is a silent downgrade.
        for list_key in [
            "Spawns", "Pois", "Loot", "Spawners",
            "TrialSpawners", "Vaults", "BlockEntities",
        ] {
            if let Some(list) =
                map.get_str(list_key).and_then(nbt::Tag::as_list)
            {
                for entry in list {
                    if let Some(entry_map) = entry.as_compound() {
                        check_data_version(
                            entry_map,
                            &format!("structure {list_key} entry"),
                        )?;
                    }
                }
            }
        }
        if let Some(village_map) =
            map.get_str("Village").and_then(nbt::Tag::as_compound)
        {
            check_data_version(village_map, "structure Village")?;
        }
        let structure = map.get_str("Structure")
            .and_then(nbt::Tag::as_string)
            .filter(|s| !s.is_empty())
            .ok_or("structure record missing name")?;
        let origin = match map.get_str("Origin") {
            Some(nbt::Tag::IntArray(v)) if v.len() == 2 => {
                [v[0], v[1]]
            }
            _ => [0, 0],
        };
        // Per-entry field readers over a sub-compound.
        fn str_of(e: &nbt::Tag, k: &str) -> String {
            e.get(k).and_then(nbt::Tag::as_string).unwrap_or_default()
        }
        fn opt_str_of(e: &nbt::Tag, k: &str) -> Option<String> {
            e.get(k).and_then(nbt::Tag::as_string)
        }
        fn bool_of(e: &nbt::Tag, k: &str) -> bool {
            e.get(k).and_then(nbt::Tag::as_bool).unwrap_or(false)
        }
        fn i32_of(e: &nbt::Tag, k: &str) -> i32 {
            clamp_i32(e.get(k).and_then(nbt::Tag::as_i64).unwrap_or(0))
        }
        let list = |k: &str| {
            map.get_str(k).and_then(nbt::Tag::as_list)
                .map(<[nbt::Tag]>::to_vec).unwrap_or_default()
        };
        let mut set = StructureRecordSet {
            structure,
            origin,
            ..Default::default()
        };
        if let Some(v) = map.get_str("Village") {
            if v.as_compound().is_some() {
                let count = |k: &str| {
                    v.get(k).and_then(nbt::Tag::as_i64)
                        .unwrap_or(0).max(0) as usize
                };
                set.village = Some(StructureVillageRecord {
                    village_type: str_of(v, "VillageType"),
                    centre: nbt_block_pos(v.get("Centre"))
                        .unwrap_or([0, 0, 0]),
                    meeting: nbt_block_pos(v.get("Meeting")),
                    radius: i32_of(v, "Radius"),
                    beds: count("Beds"),
                    workstations: count("Workstations"),
                    pieces: count("Pieces"),
                });
            }
        }
        for (i, e) in list("Spawns").iter().enumerate() {
            let parsed = (|| -> Option<StructureSpawnRecord> {
                let kind = e.get("Kind")?.as_string()
                    .filter(|s| !s.is_empty())?;
                Some(StructureSpawnRecord {
                    key: str_of(e, "Key"),
                    kind,
                    pos: nbt_pos3(e.get("Pos"))?,
                    profession: opt_str_of(e, "Profession"),
                    biome_variant: opt_str_of(e, "BiomeVariant"),
                    color: opt_str_of(e, "Color"),
                    home_bed: nbt_block_pos(e.get("HomeBed")),
                    workstation: nbt_block_pos(e.get("Workstation")),
                    meeting: nbt_block_pos(e.get("Meeting")),
                    baby: bool_of(e, "Baby"),
                    persistent: bool_of(e, "Persistent"),
                    captain: bool_of(e, "Captain"),
                    piece: str_of(e, "Piece"),
                })
            })();
            match parsed {
                Some(rec) => set.spawns.push(rec),
                None => errors.push(format!(
                    "structure {} spawn {i}: bad entry",
                    set.structure)),
            }
        }
        for (i, e) in list("Pois").iter().enumerate() {
            let parsed = (|| -> Option<StructurePoiRecord> {
                Some(StructurePoiRecord {
                    key: str_of(e, "Key"),
                    kind: e.get("Kind")?.as_string()
                        .filter(|s| !s.is_empty())?,
                    pos: nbt_block_pos(e.get("Pos"))?,
                    block: str_of(e, "Block"),
                    color: opt_str_of(e, "Color"),
                    piece: str_of(e, "Piece"),
                })
            })();
            match parsed {
                Some(rec) => set.pois.push(rec),
                None => errors.push(format!(
                    "structure {} poi {i}: bad entry",
                    set.structure)),
            }
        }
        for (i, e) in list("Loot").iter().enumerate() {
            let parsed = (|| -> Option<StructureLootRecord> {
                Some(StructureLootRecord {
                    key: str_of(e, "Key"),
                    pos: nbt_block_pos(e.get("Pos"))?,
                    block: str_of(e, "Block"),
                    loot_table: str_of(e, "LootTable"),
                    loot_seed: e.get("LootSeed")
                        .and_then(nbt::Tag::as_i64).unwrap_or(0),
                    piece: str_of(e, "Piece"),
                    loot_source: opt_str_of(e, "LootSource"),
                    loot_provenance:
                        opt_str_of(e, "LootProvenance"),
                })
            })();
            match parsed {
                Some(rec) => set.loot.push(rec),
                None => errors.push(format!(
                    "structure {} loot {i}: bad entry",
                    set.structure)),
            }
        }
        for (i, e) in list("Spawners").iter().enumerate() {
            let parsed = (|| -> Option<StructureSpawnerRecord> {
                Some(StructureSpawnerRecord {
                    key: str_of(e, "Key"),
                    pos: nbt_block_pos(e.get("Pos"))?,
                    mob: e.get("Mob")?.as_string()
                        .filter(|s| !s.is_empty())?,
                    spawn_count: i32_of(e, "SpawnCount"),
                    spawn_range: i32_of(e, "SpawnRange"),
                    min_spawn_delay: i32_of(e, "MinSpawnDelay"),
                    max_spawn_delay: i32_of(e, "MaxSpawnDelay"),
                    required_player_range:
                        i32_of(e, "RequiredPlayerRange"),
                    max_nearby_entities:
                        i32_of(e, "MaxNearbyEntities"),
                    piece: str_of(e, "Piece"),
                })
            })();
            match parsed {
                Some(rec) => set.spawners.push(rec),
                None => errors.push(format!(
                    "structure {} spawner {i}: bad entry",
                    set.structure)),
            }
        }
        for (i, e) in list("TrialSpawners").iter().enumerate() {
            let parsed =
                (|| -> Option<StructureTrialSpawnerRecord> {
                    Some(StructureTrialSpawnerRecord {
                        key: str_of(e, "Key"),
                        pos: nbt_block_pos(e.get("Pos"))?,
                        category: str_of(e, "Category"),
                        mob: e.get("Mob")?.as_string()
                            .filter(|s| !s.is_empty())?,
                        piece: str_of(e, "Piece"),
                    })
                })();
            match parsed {
                Some(rec) => set.trial_spawners.push(rec),
                None => errors.push(format!(
                    "structure {} trial spawner {i}: bad entry",
                    set.structure)),
            }
        }
        for (i, e) in list("Vaults").iter().enumerate() {
            let parsed = (|| -> Option<StructureVaultRecord> {
                Some(StructureVaultRecord {
                    key: str_of(e, "Key"),
                    pos: nbt_block_pos(e.get("Pos"))?,
                    ominous: bool_of(e, "Ominous"),
                    facing: str_of(e, "Facing"),
                    piece: str_of(e, "Piece"),
                })
            })();
            match parsed {
                Some(rec) => set.vaults.push(rec),
                None => errors.push(format!(
                    "structure {} vault {i}: bad entry",
                    set.structure)),
            }
        }
        for (i, e) in list("BlockEntities").iter().enumerate() {
            let parsed =
                (|| -> Option<StructureBlockEntityRecord> {
                    Some(StructureBlockEntityRecord {
                        key: str_of(e, "Key"),
                        pos: nbt_block_pos(e.get("Pos"))?,
                        kind: e.get("Kind")?.as_string()
                            .filter(|s| !s.is_empty())?,
                        color: opt_str_of(e, "Color"),
                        piece: str_of(e, "Piece"),
                    })
                })();
            match parsed {
                Some(rec) => set.block_entities.push(rec),
                None => errors.push(format!(
                    "structure {} block entity {i}: bad entry",
                    set.structure)),
            }
        }
        for (i, e) in list("Waterlogged").iter().enumerate() {
            match nbt_block_pos(Some(e)) {
                Some(pos) => set.waterlogged.push(pos),
                None => errors.push(format!(
                    "structure {} waterlogged {i}: bad entry",
                    set.structure)),
            }
        }
        Ok(set)
    }
}

/// `structure-records.nbt` bytes: root `{DataVersion,
/// Materialised: [key...], Structures: [...]}`.
/// `materialised` is the once-only key set the KV form stores
/// one-per-line (sorted + de-duplicated here, empty keys
/// dropped, matching the KV loader's filter); `structures`
/// carries the full generated record sets. Either half may be
/// empty: keys-only is the direct KV migration, sets-only is
/// a generated-state cache.
pub fn encode_structure_records_nbt(
    materialised: &[String],
    structures: &[StructureRecordSet],
) -> Result<Vec<u8>, String> {
    let mut keys: Vec<&String> = materialised.iter()
        .filter(|k| !k.is_empty()).collect();
    keys.sort();
    keys.dedup();
    let mut sorted: Vec<&StructureRecordSet> =
        structures.iter().collect();
    sorted.sort_by(|a, b| {
        (&a.structure, a.origin).cmp(&(&b.structure, b.origin))
    });
    let root = nbt::Tag::compound([
        ("DataVersion", nbt::Tag::Int(NBT_DATA_VERSION)),
        ("Materialised", nbt::Tag::List(keys.iter()
            .map(|k| nbt::Tag::string(k)).collect())),
        ("Structures", nbt::Tag::List(
            sorted.iter().map(|s| s.to_nbt()).collect())),
    ]);
    nbt::write_named("", &root, nbt::Limits::saved())
        .map_err(|e| e.to_string())
}

/// Decode `structure-records.nbt`: (materialised keys sorted +
/// de-duplicated, structure sets, per-entry errors). Bad
/// entries are skipped and reported; a torn file or newer
/// `DataVersion` is a version refusal (no fallback).
pub fn decode_structure_records_nbt(
    bytes: &[u8],
) -> Result<(Vec<String>, Vec<StructureRecordSet>,
             Vec<String>), String> {
    let tag = read_saved_nbt(bytes)?;
    let map = tag.as_compound()
        .ok_or("structure-records root is not a compound")?;
    check_data_version(map, "structure-records")?;
    // Both lists required up front (see nbt_root_list),
    // and every Materialised entry must be a string: the
    // keys are the once-only materialisation guard, so a
    // silently filtered non-string entry would let that
    // structure materialise (and loot) a second time.
    let key_list =
        nbt_root_list(map, "Materialised", "structure-records")?;
    let structure_list =
        nbt_root_list(map, "Structures", "structure-records")?;
    let mut keys: Vec<String> = Vec::new();
    for (i, entry) in key_list.iter().enumerate() {
        let key = entry.as_string().ok_or_else(|| {
            format!(
                "structure-records Materialised entry {i} \
                 is tag id {}, not a string",
                entry.id()
            )
        })?;
        if !key.is_empty() {
            keys.push(key);
        }
    }
    keys.sort();
    keys.dedup();
    let mut structures = Vec::new();
    let mut errors = Vec::new();
    {
        for (i, entry) in structure_list.iter().enumerate() {
            match StructureRecordSet::from_nbt(entry, &mut errors) {
                Ok(set) => structures.push(set),
                Err(e) if is_save_version_refused(&e) => {
                    return Err(e)
                }
                Err(e) => {
                    errors.push(format!("structure {i}: {e}"))
                }
            }
        }
    }
    Ok((keys, structures, errors))
}

/// Atomically save `world_dir/structure-records.nbt`; see
/// [`save_entities_nbt`] for the manifest-set alternative.
pub fn save_structure_records_nbt(
    world_dir: &Path,
    materialised: &[String],
    structures: &[StructureRecordSet],
    options: AtomicOptions,
) -> std::io::Result<PathBuf> {
    let path = world_dir.join(STRUCTURE_RECORDS_NBT_NAME);
    guard_no_newer_save(&path, false)?;
    let bytes = encode_structure_records_nbt(materialised, structures)
        .map_err(std::io::Error::other)?;
    atomic_write(&path, &bytes, options)?;
    Ok(path)
}

pub fn load_structure_records_nbt(
    world_dir: &Path,
) -> Result<Option<(
    (Vec<String>, Vec<StructureRecordSet>, Vec<String>),
    RecoverySource,
)>, String> {
    load_nbt_file(&world_dir.join(STRUCTURE_RECORDS_NBT_NAME),
        decode_structure_records_nbt)
}
// --- Trial spawner / vault runtime state -----------------------------------
// Owned mirrors of the LIVE state machines
// (`structures::TrialSpawnerState` / `structures::VaultState`),
// as opposed to the generated records above
// (`StructureTrialSpawnerRecord` / `StructureVaultRecord`,
// which carry only key/pos/category/mob/ominous/facing/piece).
// Until now nothing persisted the runtime half: a restart
// reset every trial spawner to WaitingForPlayers (the
// 30-minute cooldown, an in-flight wave and the reward
// ejection queue all forgotten) and emptied every vault's
// `unlocked_by`, so the same player could unlock the same
// vault again after each restart. This section is the save
// format + wiring surface for that state; conversion to/from
// the live types is the server lane's wiring (this file stays
// std-only and does not import structures.rs), exactly like
// the container/structure mirrors above.
//
// Identity rule (the one conversion trap): the live
// `detected`, `current_mobs` and `unlocked_by` are i64
// RUNTIME ids, which are per-session and must never be
// persisted (see `EntityRecord::stable_id`). The records
// below therefore carry stable identity strings instead:
// players by uuid hex (falling back to username, the same
// identity `PlayerRecord` keys on) and wave mobs by
// `EntityRecord::stable_id`. The server conversion maps
// runtime id -> stable string on save and back on load;
// a detected/unlocked player who is offline at load stays
// in the list by identity (reward ejection / already-
// unlocked must still know them), and a wave mob whose
// stable id no longer resolves is dropped from
// `current_mob_ids` by the caller, never resurrected.
// Tick deadlines are absolute world ticks
// (`cooldown_ends_tick` runs even while unloaded), so they
// round-trip verbatim against the persisted world time.
//
// No `NBT_DATA_VERSION` bump: this is a whole new file an
// older binary never reads or rewrites, not an additive
// field inside a file it re-saves and would silently drop
// (the bump rule above). The named cost: a downgrade run
// orphans `trial-vault-state.nbt` stale beside the set, so
// the server wiring must commit it in the same manifest
// set (`write_snapshot_set_bytes`) as the other NBT forms
// and load it refusal-first like them.

pub const TRIAL_VAULT_STATE_NBT_NAME: &str =
    "trial-vault-state.nbt";
/// Mirror of `structures::VAULT_MAX_REMEMBERED`: a vault
/// remembers at most this many unlockers, oldest evicted
/// first. Decode keeps the newest this-many, so a crafted
/// or merged file cannot resurrect an evicted unlocker.
pub const VAULT_MAX_REMEMBERED: usize = 128;
/// `TrialPhase` state ints (`trial_spawner_state`):
/// 0 inactive, 1 waiting_for_players, 2 active,
/// 3 waiting_for_reward_ejection, 4 ejecting_reward,
/// 5 cooldown. Stored as the raw int so an unknown future
/// phase survives a round-trip verbatim; the live mapping
/// (`TrialPhase::from_state_int`) collapses unknown to
/// inactive at conversion time, not in the save.
pub const TRIAL_PHASE_INACTIVE: i32 = 0;
pub const TRIAL_PHASE_WAITING_FOR_PLAYERS: i32 = 1;
pub const TRIAL_PHASE_ACTIVE: i32 = 2;
pub const TRIAL_PHASE_WAITING_FOR_REWARD_EJECTION: i32 = 3;
pub const TRIAL_PHASE_EJECTING_REWARD: i32 = 4;
pub const TRIAL_PHASE_COOLDOWN: i32 = 5;

/// Mirror of `structures::RolledLoot` (one vault eject-queue
/// stack with its loot-function intent). Intent must survive
/// the save exactly as it survives the queue: dropping
/// `flags`/`damage_permille`/`map_*` here would turn an
/// enchanted/map/damaged reward into a plain stack across a
/// restart, the same silent-drop the rolled queue exists to
/// prevent. `flags` is the raw `LOOT_*` bitmask (1 ench
/// random, 2 ench levels, 4 exploration map, 8 set damage,
/// 16 enchant book); unknown bits survive verbatim.
/// `map_target` is the `LootMapTarget` name (`buried_treasure`
/// today), unknown values verbatim; `map_destination` is the
/// resolved (x, z), `None` = still unresolved intent.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RolledLootRecord {
    pub item: String,
    pub count: i32,
    pub meta: i32,
    pub flags: u8,
    /// Enchant-level range for flag 2; `(0, 0)` otherwise.
    pub ench_levels: [i32; 2],
    /// `set_damage` remaining-durability permille (flag 8).
    pub damage_permille: Option<i32>,
    pub map_target: Option<String>,
    pub map_destination: Option<[i32; 2]>,
}

impl RolledLootRecord {
    pub fn to_nbt(&self) -> nbt::Tag {
        let mut map = BTreeMap::new();
        let mut put = |k: &str, v: nbt::Tag| {
            map.insert(k.into(), v);
        };
        put("Item", nbt::Tag::string(&self.item));
        put("Count", nbt::Tag::Int(self.count));
        put("Meta", nbt::Tag::Int(self.meta));
        put("Flags", nbt::Tag::Int(i32::from(self.flags)));
        put("EnchLevels",
            nbt::Tag::IntArray(self.ench_levels.to_vec()));
        if let Some(d) = self.damage_permille {
            put("DamagePermille", nbt::Tag::Int(d));
        }
        if let Some(target) = &self.map_target {
            put("MapTarget", nbt::Tag::string(&target));
        }
        if let Some(dest) = self.map_destination {
            put("MapDestination",
                nbt::Tag::IntArray(dest.to_vec()));
        }
        nbt::Tag::Compound(map)
    }

    /// `Err` only for a missing/empty item or a non-positive
    /// count (no sane default stack); intent fields default
    /// to none/(0,0) when absent, like a plain roll.
    pub fn from_nbt(tag: &nbt::Tag) -> Result<RolledLootRecord, String> {
        let map = tag.as_compound()
            .ok_or("rolled loot root is not a compound")?;
        check_data_version(map, "rolled loot")?;
        let item = map.get_str("Item").and_then(nbt::Tag::as_string)
            .filter(|s| !s.is_empty())
            .ok_or("rolled loot record missing item")?;
        let count = map.get_str("Count")
            .and_then(nbt::Tag::as_i64).unwrap_or(0);
        if count <= 0 {
            return Err("rolled loot record count invalid".into());
        }
        let ench_levels = match map.get_str("EnchLevels") {
            Some(nbt::Tag::IntArray(v)) if v.len() == 2 => {
                [v[0], v[1]]
            }
            _ => [0, 0],
        };
        Ok(RolledLootRecord {
            item,
            count: count.min(i64::from(i32::MAX)) as i32,
            meta: clamp_i32(map.get_str("Meta")
                .and_then(nbt::Tag::as_i64).unwrap_or(0)),
            flags: map.get_str("Flags").and_then(nbt::Tag::as_i64)
                .unwrap_or(0).clamp(0, 255) as u8,
            ench_levels,
            damage_permille: map.get_str("DamagePermille")
                .and_then(nbt::Tag::as_i64).map(clamp_i32),
            map_target: map.get_str("MapTarget")
                .and_then(nbt::Tag::as_string),
            map_destination: match map.get_str("MapDestination") {
                Some(nbt::Tag::IntArray(v)) if v.len() == 2 => {
                    Some([v[0], v[1]])
                }
                _ => None,
            },
        })
    }
}

/// Mirror of `structures::TrialSpawnerState`. `category` is
/// `melee` / `small_melee` / `ranged` / `breeze`, unknown
/// values verbatim (same rule as the generated record).
/// `detected_players` order is reward-ejection order and is
/// preserved; `key_roll` is the shared reward key roll,
/// `None` = not rolled yet this trial.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TrialSpawnerStateRecord {
    pub key: String,
    pub pos: [i32; 3],
    pub category: String,
    pub mob: String,
    /// Raw `TrialPhase` int (see `TRIAL_PHASE_*`).
    pub phase: i32,
    pub ominous: bool,
    /// Stable player identities (uuid hex / username),
    /// never runtime ids.
    pub detected_players: Vec<String>,
    /// `EntityRecord::stable_id`s of live wave mobs,
    /// never runtime ids.
    pub current_mob_ids: Vec<String>,
    pub total_spawned: i32,
    pub peak_players: i32,
    pub next_spawn_tick: i64,
    pub eject_at_tick: i64,
    pub cooldown_ends_tick: i64,
    pub next_item_spawner_tick: i64,
    pub key_roll: Option<bool>,
    /// Forward-compat pairs, like `ContainerRecord::extra`.
    pub extra: Vec<(String, String)>,
}

/// Mirror of `structures::VaultState`. `unlocked_by` is
/// oldest-first (eviction order), stable player identities
/// only; `eject_queue` is ejection order, head first.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct VaultStateRecord {
    pub key: String,
    pub pos: [i32; 3],
    pub ominous: bool,
    pub unlocked_by: Vec<String>,
    pub eject_queue: Vec<RolledLootRecord>,
    pub next_eject_tick: i64,
    /// Forward-compat pairs, like `ContainerRecord::extra`.
    pub extra: Vec<(String, String)>,
}

const TRIAL_SPAWNER_STATE_NBT_KEYS: &[&str] = &[
    "DataVersion", "Key", "Pos", "Category", "Mob", "Phase",
    "Ominous", "DetectedPlayers", "CurrentMobIds",
    "TotalSpawned", "PeakPlayers", "NextSpawnTick",
    "EjectAtTick", "CooldownEndsTick", "NextItemSpawnerTick",
    "KeyRoll", "velors:extra",
];
const VAULT_STATE_NBT_KEYS: &[&str] = &[
    "DataVersion", "Key", "Pos", "Ominous", "UnlockedBy",
    "EjectQueue", "NextEjectTick", "velors:extra",
];

fn nbt_string_list(values: &[String]) -> nbt::Tag {
    nbt::Tag::List(values.iter()
        .map(|v| nbt::Tag::string(&v)).collect())
}

/// Identity list decode: empty strings dropped (they are
/// not an identity; keeping one would block/reward a
/// nobody), order and duplicates otherwise verbatim --
/// the live lists never duplicate, and silently
/// de-duplicating a merged file would hide the merge.
fn nbt_identity_list(tag: Option<&nbt::Tag>) -> Vec<String> {
    nbt_strings(tag).into_iter()
        .filter(|s| !s.is_empty()).collect()
}

impl TrialSpawnerStateRecord {
    pub fn to_nbt(&self) -> nbt::Tag {
        let mut map = BTreeMap::new();
        let mut put = |k: &str, v: nbt::Tag| {
            map.insert(k.into(), v);
        };
        put("Key", nbt::Tag::string(&self.key));
        put("Pos", nbt::Tag::IntArray(self.pos.to_vec()));
        put("Category", nbt::Tag::string(&self.category));
        put("Mob", nbt::Tag::string(&self.mob));
        put("Phase", nbt::Tag::Int(self.phase));
        put("Ominous", nbt::Tag::Byte(i8::from(self.ominous)));
        put("DetectedPlayers",
            nbt_string_list(&self.detected_players));
        put("CurrentMobIds",
            nbt_string_list(&self.current_mob_ids));
        put("TotalSpawned", nbt::Tag::Int(self.total_spawned));
        put("PeakPlayers", nbt::Tag::Int(self.peak_players));
        put("NextSpawnTick", nbt::Tag::Long(self.next_spawn_tick));
        put("EjectAtTick", nbt::Tag::Long(self.eject_at_tick));
        put("CooldownEndsTick",
            nbt::Tag::Long(self.cooldown_ends_tick));
        put("NextItemSpawnerTick",
            nbt::Tag::Long(self.next_item_spawner_tick));
        if let Some(roll) = self.key_roll {
            put("KeyRoll", nbt::Tag::Byte(i8::from(roll)));
        }
        if !self.extra.is_empty() {
            put("velors:extra", extra_to_nbt(&self.extra));
        }
        nbt_extra_into_map(&self.extra, &mut map);
        nbt::Tag::Compound(map)
    }

    /// `Err` only for a missing key/mob/position (the fields
    /// with no sane default, same rule as the generated
    /// record); absent state fields decode as a fresh
    /// `from_record` spawner would look (waiting, not
    /// ominous, zeroed counters/deadlines, no key roll).
    pub fn from_nbt(
        tag: &nbt::Tag,
    ) -> Result<TrialSpawnerStateRecord, String> {
        let map = tag.as_compound()
            .ok_or("trial spawner state root is not a compound")?;
        check_data_version(map, "trial spawner state")?;
        let key = map.get_str("Key").and_then(nbt::Tag::as_string)
            .filter(|s| !s.is_empty())
            .ok_or("trial spawner state record missing key")?
            .to_string();
        let mob = map.get_str("Mob").and_then(nbt::Tag::as_string)
            .filter(|s| !s.is_empty())
            .ok_or("trial spawner state record missing mob")?
            .to_string();
        let pos = nbt_block_pos(map.get_str("Pos"))
            .ok_or("trial spawner state position invalid")?;
        let i64_of = |k: &str| {
            map.get_str(k).and_then(nbt::Tag::as_i64).unwrap_or(0)
        };
        let mut extra = extra_from_nbt(map.get_str("velors:extra"));
        nbt_unknown_to_extra(
            map, TRIAL_SPAWNER_STATE_NBT_KEYS, &mut extra);
        Ok(TrialSpawnerStateRecord {
            key,
            pos,
            category: map.get_str("Category")
                .and_then(nbt::Tag::as_string).unwrap_or_default(),
            mob,
            phase: map.get_str("Phase")
                .and_then(nbt::Tag::as_i64)
                .map(clamp_i32)
                .unwrap_or(TRIAL_PHASE_WAITING_FOR_PLAYERS),
            ominous: map.get_str("Ominous")
                .and_then(nbt::Tag::as_bool).unwrap_or(false),
            detected_players:
                nbt_identity_list(map.get_str("DetectedPlayers")),
            current_mob_ids:
                nbt_identity_list(map.get_str("CurrentMobIds")),
            total_spawned: clamp_i32(i64_of("TotalSpawned")),
            peak_players: clamp_i32(i64_of("PeakPlayers")),
            next_spawn_tick: i64_of("NextSpawnTick"),
            eject_at_tick: i64_of("EjectAtTick"),
            cooldown_ends_tick: i64_of("CooldownEndsTick"),
            next_item_spawner_tick: i64_of("NextItemSpawnerTick"),
            key_roll: map.get_str("KeyRoll")
                .and_then(nbt::Tag::as_bool),
            extra,
        })
    }
}

impl VaultStateRecord {
    pub fn to_nbt(&self) -> nbt::Tag {
        let mut map = BTreeMap::new();
        let mut put = |k: &str, v: nbt::Tag| {
            map.insert(k.into(), v);
        };
        put("Key", nbt::Tag::string(&self.key));
        put("Pos", nbt::Tag::IntArray(self.pos.to_vec()));
        put("Ominous", nbt::Tag::Byte(i8::from(self.ominous)));
        // Newest VAULT_MAX_REMEMBERED only, oldest evicted
        // first -- the live cap, applied on encode too so a
        // caller that built the list by hand cannot write a
        // file decode would then trim differently.
        let unlocked = if self.unlocked_by.len()
            > VAULT_MAX_REMEMBERED
        {
            &self.unlocked_by
                [self.unlocked_by.len() - VAULT_MAX_REMEMBERED..]
        } else {
            &self.unlocked_by[..]
        };
        put("UnlockedBy", nbt_string_list(unlocked));
        put("EjectQueue", nbt::Tag::List(self.eject_queue
            .iter().map(RolledLootRecord::to_nbt).collect()));
        put("NextEjectTick", nbt::Tag::Long(self.next_eject_tick));
        if !self.extra.is_empty() {
            put("velors:extra", extra_to_nbt(&self.extra));
        }
        nbt_extra_into_map(&self.extra, &mut map);
        nbt::Tag::Compound(map)
    }

    /// `Err` only for a missing key/position. Bad eject-queue
    /// entries are skipped and reported in `errors` (a
    /// dropped reward stack must never be silent); a newer
    /// `DataVersion` anywhere is a refusal, not a skip.
    pub fn from_nbt(
        tag: &nbt::Tag,
        errors: &mut Vec<String>,
    ) -> Result<VaultStateRecord, String> {
        let map = tag.as_compound()
            .ok_or("vault state root is not a compound")?;
        check_data_version(map, "vault state")?;
        let key = map.get_str("Key").and_then(nbt::Tag::as_string)
            .filter(|s| !s.is_empty())
            .ok_or("vault state record missing key")?;
        let pos = nbt_block_pos(map.get_str("Pos"))
            .ok_or("vault state position invalid")?;
        let mut unlocked_by =
            nbt_identity_list(map.get_str("UnlockedBy"));
        if unlocked_by.len() > VAULT_MAX_REMEMBERED {
            unlocked_by.drain(
                ..unlocked_by.len() - VAULT_MAX_REMEMBERED);
        }
        let mut eject_queue = Vec::new();
        if let Some(list) = map.get_str("EjectQueue")
            .and_then(nbt::Tag::as_list)
        {
            for (i, entry) in list.iter().enumerate() {
                match RolledLootRecord::from_nbt(entry) {
                    Ok(rec) => eject_queue.push(rec),
                    Err(e) if is_save_version_refused(&e) => {
                        return Err(e)
                    }
                    Err(e) => errors.push(format!(
                        "vault {key} eject queue {i}: {e}")),
                }
            }
        }
        let mut extra = extra_from_nbt(map.get_str("velors:extra"));
        nbt_unknown_to_extra(map, VAULT_STATE_NBT_KEYS, &mut extra);
        Ok(VaultStateRecord {
            key,
            pos,
            ominous: map.get_str("Ominous")
                .and_then(nbt::Tag::as_bool).unwrap_or(false),
            unlocked_by,
            eject_queue,
            next_eject_tick: map.get_str("NextEjectTick")
                .and_then(nbt::Tag::as_i64).unwrap_or(0),
            extra,
        })
    }
}

/// `trial-vault-state.nbt` bytes: root `{DataVersion,
/// TrialSpawners: [...], Vaults: [...]}`. Sorted by key, so
/// equal stores encode byte-identically. Duplicate keys in
/// the input encode as given; decode keeps the last and
/// reports it (containers rule).
pub fn encode_trial_vault_state_nbt(
    trial_spawners: &[TrialSpawnerStateRecord],
    vaults: &[VaultStateRecord],
) -> Result<Vec<u8>, String> {
    let mut sorted_t: Vec<&TrialSpawnerStateRecord> =
        trial_spawners.iter().collect();
    sorted_t.sort_by(|a, b| a.key.cmp(&b.key));
    let mut sorted_v: Vec<&VaultStateRecord> =
        vaults.iter().collect();
    sorted_v.sort_by(|a, b| a.key.cmp(&b.key));
    let root = nbt::Tag::compound([
        ("DataVersion", nbt::Tag::Int(NBT_DATA_VERSION)),
        ("TrialSpawners", nbt::Tag::List(
            sorted_t.iter().map(|s| s.to_nbt()).collect())),
        ("Vaults", nbt::Tag::List(
            sorted_v.iter().map(|v| v.to_nbt()).collect())),
    ]);
    nbt::write_named("", &root, nbt::Limits::saved())
        .map_err(|e| e.to_string())
}

/// Decode `trial-vault-state.nbt`. Both lists required up
/// front (see `nbt_root_list`); bad entries are skipped and
/// reported, duplicate keys keep the last and are reported,
/// and a torn file or newer `DataVersion` (root or entry)
/// is a version refusal with no fallback.
pub fn decode_trial_vault_state_nbt(
    bytes: &[u8],
) -> Result<(Vec<TrialSpawnerStateRecord>,
             Vec<VaultStateRecord>, Vec<String>), String> {
    let tag = read_saved_nbt(bytes)?;
    let map = tag.as_compound()
        .ok_or("trial-vault-state root is not a compound")?;
    check_data_version(map, "trial-vault-state")?;
    let trial_list =
        nbt_root_list(map, "TrialSpawners", "trial-vault-state")?;
    let vault_list =
        nbt_root_list(map, "Vaults", "trial-vault-state")?;
    let mut trials: Vec<TrialSpawnerStateRecord> = Vec::new();
    let mut vaults: Vec<VaultStateRecord> = Vec::new();
    let mut errors = Vec::new();
    // Key -> index maps instead of per-entry scans of the
    // records decoded so far (quadratic on a crafted list;
    // see decode_containers_nbt). Last wins in the first
    // occurrence's slot, errors unchanged.
    let mut trial_index: BTreeMap<String, usize> =
        BTreeMap::new();
    for (i, entry) in trial_list.iter().enumerate() {
        match TrialSpawnerStateRecord::from_nbt(entry) {
            Ok(rec) => {
                if let Some(&idx) =
                    trial_index.get(rec.key.as_str())
                {
                    errors.push(format!(
                        "trial spawner {i}: duplicate key \
                         {:?} (last wins)", rec.key));
                    trials[idx] = rec;
                } else {
                    trial_index
                        .insert(rec.key.clone(), trials.len());
                    trials.push(rec);
                }
            }
            Err(e) if is_save_version_refused(&e) => return Err(e),
            Err(e) => errors.push(
                format!("trial spawner {i}: {e}")),
        }
    }
    let mut vault_index: BTreeMap<String, usize> =
        BTreeMap::new();
    for (i, entry) in vault_list.iter().enumerate() {
        match VaultStateRecord::from_nbt(entry, &mut errors) {
            Ok(rec) => {
                if let Some(&idx) =
                    vault_index.get(rec.key.as_str())
                {
                    errors.push(format!(
                        "vault {i}: duplicate key {:?} \
                         (last wins)", rec.key));
                    vaults[idx] = rec;
                } else {
                    vault_index
                        .insert(rec.key.clone(), vaults.len());
                    vaults.push(rec);
                }
            }
            Err(e) if is_save_version_refused(&e) => return Err(e),
            Err(e) => errors.push(format!("vault {i}: {e}")),
        }
    }
    Ok((trials, vaults, errors))
}

/// Atomically save `world_dir/trial-vault-state.nbt`; see
/// [`save_entities_nbt`] for the manifest-set alternative
/// (pass [`encode_trial_vault_state_nbt`] bytes to
/// [`write_snapshot_set_bytes`]).
pub fn save_trial_vault_state_nbt(
    world_dir: &Path,
    trial_spawners: &[TrialSpawnerStateRecord],
    vaults: &[VaultStateRecord],
    options: AtomicOptions,
) -> std::io::Result<PathBuf> {
    let path = world_dir.join(TRIAL_VAULT_STATE_NBT_NAME);
    guard_no_newer_save(&path, false)?;
    let bytes = encode_trial_vault_state_nbt(
        trial_spawners, vaults)
        .map_err(std::io::Error::other)?;
    atomic_write(&path, &bytes, options)?;
    Ok(path)
}

pub fn load_trial_vault_state_nbt(
    world_dir: &Path,
) -> Result<Option<(
    (Vec<TrialSpawnerStateRecord>, Vec<VaultStateRecord>,
     Vec<String>),
    RecoverySource,
)>, String> {
    load_nbt_file(&world_dir.join(TRIAL_VAULT_STATE_NBT_NAME),
        decode_trial_vault_state_nbt)
}



// --- Scoreboard state -------------------------------------------------------
// Owned mirrors of the LIVE scoreboard (`commands::Objective`,
// the server's `scores` / `score_display` / `teams` vectors and
// each player's `trigger_enabled` set). Until now none of it
// persisted at all: objectives, scores, display slots, team
// definitions/membership and enabled triggers were in-memory
// only, so every restart wiped the scoreboard (and a restored
// `PlayerRecord::team` named a team that no longer existed).
// This section is the save format + wiring surface; conversion
// to/from the live types is the server lane's wiring (this
// file stays std-only and does not import commands.rs), exactly
// like the trial/vault mirrors above.
//
// Identity rule: holders/members are stable name strings,
// verbatim -- a real username, a fake-player holder (`#coins`,
// any non-empty string the commands accepted) alike. The
// Bedrock `scoreboard_id`s the server allocates per
// (objective, holder) are per-session packet identities, like
// runtime ids: never persisted, reallocated on load/join.
// `trigger_enabled` lives here, not on `PlayerRecord`, because
// it is scoreboard state keyed by (objective, holder) and must
// survive for offline holders exactly like their scores do.
//
// No `NBT_DATA_VERSION` bump: a whole new file an older binary
// never reads or rewrites, not an additive field inside a file
// it re-saves and would silently drop (the trial/vault rule).
// Named cost: a downgrade run orphans `scoreboard.nbt` stale
// beside the set, so the server wiring must commit it in the
// same manifest set (`write_snapshot_set_bytes`) as the other
// NBT forms and load it refusal-first like them.

pub const SCOREBOARD_NBT_NAME: &str = "scoreboard.nbt";
/// `ScoreDisplayRecord::sort_order` values (Bedrock
/// SetDisplayObjective): ascending / descending.
pub const SCORE_SORT_ASCENDING: i32 = 0;
pub const SCORE_SORT_DESCENDING: i32 = 1;

/// Mirror of `commands::Objective`. `criteria` is verbatim
/// (`dummy` / `trigger` today; unknown future criteria survive
/// the round-trip and the command layer stays the one that
/// refuses to track what it cannot update).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ObjectiveRecord {
    pub name: String,
    pub criteria: String,
    pub display: String,
    /// Forward-compat pairs, like `ContainerRecord::extra`.
    pub extra: Vec<(String, String)>,
}

/// One tracked score. `holder` verbatim (username or fake
/// holder); `value` is the full i32 the commands clamp to.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ScoreRecord {
    pub objective: String,
    pub holder: String,
    pub value: i32,
    pub extra: Vec<(String, String)>,
}

/// One display slot binding (`sidebar` / `list` / `belowname`,
/// unknown slots verbatim). A cleared slot is the absence of a
/// record, never an empty objective.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ScoreDisplayRecord {
    pub slot: String,
    pub objective: String,
    /// [`SCORE_SORT_ASCENDING`] / [`SCORE_SORT_DESCENDING`];
    /// unknown values verbatim.
    pub sort_order: i32,
    pub extra: Vec<(String, String)>,
}

/// Mirror of `commands::Team`. `members` are usernames in join
/// order. Options the live model does not carry yet (collision
/// / nametag visibility / death-message visibility) ride
/// `extra` until the live type grows them.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TeamRecord {
    pub name: String,
    pub display: String,
    pub members: Vec<String>,
    pub prefix: String,
    pub suffix: String,
    pub color: String,
    pub friendly_fire: bool,
    pub extra: Vec<(String, String)>,
}

/// One enabled trigger: `holder` may `/trigger objective`
/// until it fires. Keyed by holder name like scores, so an
/// offline holder's enable survives the restart too.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TriggerEnableRecord {
    pub objective: String,
    pub holder: String,
    pub extra: Vec<(String, String)>,
}

/// The whole persisted scoreboard (`scoreboard.nbt` root).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ScoreboardRecord {
    pub objectives: Vec<ObjectiveRecord>,
    pub scores: Vec<ScoreRecord>,
    pub display: Vec<ScoreDisplayRecord>,
    pub teams: Vec<TeamRecord>,
    pub trigger_enabled: Vec<TriggerEnableRecord>,
    /// Unknown root tags, forward-compat like entry `extra`.
    pub extra: Vec<(String, String)>,
}

const OBJECTIVE_NBT_KEYS: &[&str] = &[
    "DataVersion", "Name", "Criteria", "DisplayName",
    "velors:extra",
];
const SCORE_NBT_KEYS: &[&str] = &[
    "DataVersion", "Objective", "Holder", "Value",
    "velors:extra",
];
const SCORE_DISPLAY_NBT_KEYS: &[&str] = &[
    "DataVersion", "Slot", "Objective", "SortOrder",
    "velors:extra",
];
const TEAM_NBT_KEYS: &[&str] = &[
    "DataVersion", "Name", "DisplayName", "Members", "Prefix",
    "Suffix", "Color", "FriendlyFire", "velors:extra",
];
const TRIGGER_ENABLE_NBT_KEYS: &[&str] = &[
    "DataVersion", "Objective", "Holder", "velors:extra",
];
const SCOREBOARD_ROOT_NBT_KEYS: &[&str] = &[
    "DataVersion", "Objectives", "Scores", "Display", "Teams",
    "TriggerEnabled", "velors:extra",
];

fn scoreboard_extra(
    map: &nbt::Compound,
    known: &[&str],
) -> Vec<(String, String)> {
    let mut extra = extra_from_nbt(map.get_str("velors:extra"));
    nbt_unknown_to_extra(map, known, &mut extra);
    extra
}

fn scoreboard_put_extra(
    extra: &[(String, String)],
    map: &mut nbt::Compound,
) {
    if !extra.is_empty() {
        map.insert(
            "velors:extra".into(), extra_to_nbt(extra));
    }
    nbt_extra_into_map(extra, map);
}

fn scoreboard_name(
    map: &nbt::Compound,
    key: &str,
    what: &str,
) -> Result<String, String> {
    map.get_str(key)
        .and_then(nbt::Tag::as_string)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| format!("{what} record missing {key}"))
}

impl ObjectiveRecord {
    pub fn to_nbt(&self) -> nbt::Tag {
        let mut map = BTreeMap::new();
        map.insert("Name".into(),
            nbt::Tag::string(&self.name));
        map.insert("Criteria".into(),
            nbt::Tag::string(&self.criteria));
        map.insert("DisplayName".into(),
            nbt::Tag::string(&self.display));
        scoreboard_put_extra(&self.extra, &mut map);
        nbt::Tag::Compound(map)
    }

    /// `Err` only for a missing name. Absent criteria decodes
    /// as `dummy` and absent display as the name -- the shapes
    /// `objectives add <name> dummy` with no display creates.
    pub fn from_nbt(tag: &nbt::Tag) -> Result<Self, String> {
        let map = tag.as_compound()
            .ok_or("objective root is not a compound")?;
        check_data_version(map, "objective")?;
        let name = scoreboard_name(map, "Name", "objective")?;
        Ok(ObjectiveRecord {
            display: map.get_str("DisplayName")
                .and_then(nbt::Tag::as_string)
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| name.clone()),
            criteria: map.get_str("Criteria")
                .and_then(nbt::Tag::as_string)
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| "dummy".to_string()),
            name,
            extra: scoreboard_extra(map, OBJECTIVE_NBT_KEYS),
        })
    }
}

impl ScoreRecord {
    pub fn to_nbt(&self) -> nbt::Tag {
        let mut map = BTreeMap::new();
        map.insert("Objective".into(),
            nbt::Tag::string(&self.objective));
        map.insert("Holder".into(),
            nbt::Tag::string(&self.holder));
        map.insert("Value".into(), nbt::Tag::Int(self.value));
        scoreboard_put_extra(&self.extra, &mut map);
        nbt::Tag::Compound(map)
    }

    /// `Err` for a missing objective/holder, and for a missing
    /// or out-of-i32 value: defaulting either to 0 would
    /// fabricate a tracked score the holder never had.
    pub fn from_nbt(tag: &nbt::Tag) -> Result<Self, String> {
        let map = tag.as_compound()
            .ok_or("score root is not a compound")?;
        check_data_version(map, "score")?;
        let value = map.get_str("Value")
            .and_then(nbt::Tag::as_i64)
            .and_then(|v| i32::try_from(v).ok())
            .ok_or("score record value missing or out of range")?;
        Ok(ScoreRecord {
            objective: scoreboard_name(map, "Objective", "score")?,
            holder: scoreboard_name(map, "Holder", "score")?,
            value,
            extra: scoreboard_extra(map, SCORE_NBT_KEYS),
        })
    }
}

impl ScoreDisplayRecord {
    pub fn to_nbt(&self) -> nbt::Tag {
        let mut map = BTreeMap::new();
        map.insert("Slot".into(),
            nbt::Tag::string(&self.slot));
        map.insert("Objective".into(),
            nbt::Tag::string(&self.objective));
        map.insert("SortOrder".into(),
            nbt::Tag::Int(self.sort_order));
        scoreboard_put_extra(&self.extra, &mut map);
        nbt::Tag::Compound(map)
    }

    pub fn from_nbt(tag: &nbt::Tag) -> Result<Self, String> {
        let map = tag.as_compound()
            .ok_or("score display root is not a compound")?;
        check_data_version(map, "score display")?;
        Ok(ScoreDisplayRecord {
            slot: scoreboard_name(map, "Slot", "score display")?,
            objective: scoreboard_name(
                map, "Objective", "score display")?,
            sort_order: map.get_str("SortOrder")
                .and_then(nbt::Tag::as_i64)
                .map(clamp_i32)
                .unwrap_or(SCORE_SORT_ASCENDING),
            extra: scoreboard_extra(map, SCORE_DISPLAY_NBT_KEYS),
        })
    }
}

impl TeamRecord {
    pub fn to_nbt(&self) -> nbt::Tag {
        let mut map = BTreeMap::new();
        map.insert("Name".into(),
            nbt::Tag::string(&self.name));
        map.insert("DisplayName".into(),
            nbt::Tag::string(&self.display));
        map.insert("Members".into(),
            nbt_string_list(&self.members));
        map.insert("Prefix".into(),
            nbt::Tag::string(&self.prefix));
        map.insert("Suffix".into(),
            nbt::Tag::string(&self.suffix));
        map.insert("Color".into(),
            nbt::Tag::string(&self.color));
        map.insert("FriendlyFire".into(),
            nbt::Tag::Byte(i8::from(self.friendly_fire)));
        scoreboard_put_extra(&self.extra, &mut map);
        nbt::Tag::Compound(map)
    }

    /// `Err` only for a missing name. Absent display decodes
    /// as the name and absent friendly-fire as false, matching
    /// the live `Team::default()` an `add` starts from.
    pub fn from_nbt(tag: &nbt::Tag) -> Result<Self, String> {
        let map = tag.as_compound()
            .ok_or("team root is not a compound")?;
        check_data_version(map, "team")?;
        let name = scoreboard_name(map, "Name", "team")?;
        let text = |k: &str| {
            map.get_str(k).and_then(nbt::Tag::as_string).unwrap_or_default()
        };
        Ok(TeamRecord {
            display: map.get_str("DisplayName")
                .and_then(nbt::Tag::as_string)
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| name.clone()),
            members: nbt_identity_list(map.get_str("Members")),
            prefix: text("Prefix"),
            suffix: text("Suffix"),
            color: text("Color"),
            friendly_fire: map.get_str("FriendlyFire")
                .and_then(nbt::Tag::as_bool).unwrap_or(false),
            name,
            extra: scoreboard_extra(map, TEAM_NBT_KEYS),
        })
    }
}

impl TriggerEnableRecord {
    pub fn to_nbt(&self) -> nbt::Tag {
        let mut map = BTreeMap::new();
        map.insert("Objective".into(),
            nbt::Tag::string(&self.objective));
        map.insert("Holder".into(),
            nbt::Tag::string(&self.holder));
        scoreboard_put_extra(&self.extra, &mut map);
        nbt::Tag::Compound(map)
    }

    pub fn from_nbt(tag: &nbt::Tag) -> Result<Self, String> {
        let map = tag.as_compound()
            .ok_or("trigger enable root is not a compound")?;
        check_data_version(map, "trigger enable")?;
        Ok(TriggerEnableRecord {
            objective: scoreboard_name(
                map, "Objective", "trigger enable")?,
            holder: scoreboard_name(
                map, "Holder", "trigger enable")?,
            extra: scoreboard_extra(
                map, TRIGGER_ENABLE_NBT_KEYS),
        })
    }
}

/// `scoreboard.nbt` bytes: root `{DataVersion, Objectives,
/// Scores, Display, Teams, TriggerEnabled}`. Each list is
/// sorted by its key, so equal stores encode byte-identically
/// regardless of live vector order (team member order is data
/// and is preserved). Duplicate keys in the input encode as
/// given; decode keeps the last and reports it.
pub fn encode_scoreboard_nbt(
    board: &ScoreboardRecord,
) -> Result<Vec<u8>, String> {
    let mut objectives: Vec<&ObjectiveRecord> =
        board.objectives.iter().collect();
    objectives.sort_by(|a, b| a.name.cmp(&b.name));
    let mut scores: Vec<&ScoreRecord> =
        board.scores.iter().collect();
    scores.sort_by(|a, b| {
        (&a.objective, &a.holder).cmp(&(&b.objective, &b.holder))
    });
    let mut display: Vec<&ScoreDisplayRecord> =
        board.display.iter().collect();
    display.sort_by(|a, b| a.slot.cmp(&b.slot));
    let mut teams: Vec<&TeamRecord> =
        board.teams.iter().collect();
    teams.sort_by(|a, b| a.name.cmp(&b.name));
    let mut triggers: Vec<&TriggerEnableRecord> =
        board.trigger_enabled.iter().collect();
    triggers.sort_by(|a, b| {
        (&a.objective, &a.holder).cmp(&(&b.objective, &b.holder))
    });
    let mut map = BTreeMap::new();
    map.insert("DataVersion".into(),
        nbt::Tag::Int(NBT_DATA_VERSION));
    map.insert("Objectives".into(), nbt::Tag::List(
        objectives.iter().map(|o| o.to_nbt()).collect()));
    map.insert("Scores".into(), nbt::Tag::List(
        scores.iter().map(|s| s.to_nbt()).collect()));
    map.insert("Display".into(), nbt::Tag::List(
        display.iter().map(|d| d.to_nbt()).collect()));
    map.insert("Teams".into(), nbt::Tag::List(
        teams.iter().map(|t| t.to_nbt()).collect()));
    map.insert("TriggerEnabled".into(), nbt::Tag::List(
        triggers.iter().map(|t| t.to_nbt()).collect()));
    scoreboard_put_extra(&board.extra, &mut map);
    nbt::write_named(
        "", &nbt::Tag::Compound(map), nbt::Limits::saved())
        .map_err(|e| e.to_string())
}

/// Decode `scoreboard.nbt`. All five lists required up front
/// (see `nbt_root_list`); bad entries are skipped and
/// reported, duplicate keys keep the last and are reported,
/// and a torn file or newer `DataVersion` (root or entry) is
/// a version refusal with no fallback. Scores/display/
/// triggers naming an objective that is not in the file are
/// KEPT and reported, never silently dropped: the objective
/// entry may itself have been the bad one, and dropping the
/// scores would turn one bad entry into total loss. The
/// server wiring decides whether to resurrect or prune them.
pub fn decode_scoreboard_nbt(
    bytes: &[u8],
) -> Result<(ScoreboardRecord, Vec<String>), String> {
    let tag = read_saved_nbt(bytes)?;
    let map = tag.as_compound()
        .ok_or("scoreboard root is not a compound")?;
    check_data_version(map, "scoreboard")?;
    let objective_list =
        nbt_root_list(map, "Objectives", "scoreboard")?;
    let score_list = nbt_root_list(map, "Scores", "scoreboard")?;
    let display_list =
        nbt_root_list(map, "Display", "scoreboard")?;
    let team_list = nbt_root_list(map, "Teams", "scoreboard")?;
    let trigger_list =
        nbt_root_list(map, "TriggerEnabled", "scoreboard")?;
    let mut board = ScoreboardRecord {
        extra: scoreboard_extra(map, SCOREBOARD_ROOT_NBT_KEYS),
        ..Default::default()
    };
    let mut errors = Vec::new();
    // Identity -> index maps for every list, plus a
    // name -> criteria map for the orphan pass below,
    // instead of per-entry scans of the records decoded
    // so far: those scans made decode quadratic (scores
    // x objectives in the orphan pass included), and the
    // saved-NBT node cap still admits enough small
    // entries for a crafted file to hang startup (see
    // decode_containers_nbt). Last wins in the first
    // occurrence's slot (triggers kept once), and the
    // error text/order are unchanged.
    let mut objective_index: BTreeMap<String, usize> =
        BTreeMap::new();
    for (i, entry) in objective_list.iter().enumerate() {
        match ObjectiveRecord::from_nbt(entry) {
            Ok(rec) => {
                if let Some(&idx) =
                    objective_index.get(rec.name.as_str())
                {
                    errors.push(format!(
                        "objective {i}: duplicate name {:?} \
                         (last wins)", rec.name));
                    board.objectives[idx] = rec;
                } else {
                    objective_index.insert(
                        rec.name.clone(),
                        board.objectives.len());
                    board.objectives.push(rec);
                }
            }
            Err(e) if is_save_version_refused(&e) => return Err(e),
            Err(e) => errors.push(format!("objective {i}: {e}")),
        }
    }
    // (objective, holder) as nested maps so lookups borrow
    // both strings instead of cloning a tuple key.
    let mut score_index: BTreeMap<
        String, BTreeMap<String, usize>> = BTreeMap::new();
    for (i, entry) in score_list.iter().enumerate() {
        match ScoreRecord::from_nbt(entry) {
            Ok(rec) => {
                let dup = score_index
                    .get(rec.objective.as_str())
                    .and_then(|holders| {
                        holders.get(rec.holder.as_str())
                    })
                    .copied();
                if let Some(idx) = dup {
                    errors.push(format!(
                        "score {i}: duplicate ({:?}, {:?}) \
                         (last wins)", rec.objective, rec.holder));
                    board.scores[idx] = rec;
                } else {
                    score_index
                        .entry(rec.objective.clone())
                        .or_default()
                        .insert(
                            rec.holder.clone(),
                            board.scores.len());
                    board.scores.push(rec);
                }
            }
            Err(e) if is_save_version_refused(&e) => return Err(e),
            Err(e) => errors.push(format!("score {i}: {e}")),
        }
    }
    let mut display_index: BTreeMap<String, usize> =
        BTreeMap::new();
    for (i, entry) in display_list.iter().enumerate() {
        match ScoreDisplayRecord::from_nbt(entry) {
            Ok(rec) => {
                if let Some(&idx) =
                    display_index.get(rec.slot.as_str())
                {
                    errors.push(format!(
                        "display {i}: duplicate slot {:?} \
                         (last wins)", rec.slot));
                    board.display[idx] = rec;
                } else {
                    display_index.insert(
                        rec.slot.clone(), board.display.len());
                    board.display.push(rec);
                }
            }
            Err(e) if is_save_version_refused(&e) => return Err(e),
            Err(e) => errors.push(format!("display {i}: {e}")),
        }
    }
    let mut team_index: BTreeMap<String, usize> =
        BTreeMap::new();
    for (i, entry) in team_list.iter().enumerate() {
        match TeamRecord::from_nbt(entry) {
            Ok(rec) => {
                if let Some(&idx) =
                    team_index.get(rec.name.as_str())
                {
                    errors.push(format!(
                        "team {i}: duplicate name {:?} \
                         (last wins)", rec.name));
                    board.teams[idx] = rec;
                } else {
                    team_index.insert(
                        rec.name.clone(), board.teams.len());
                    board.teams.push(rec);
                }
            }
            Err(e) if is_save_version_refused(&e) => return Err(e),
            Err(e) => errors.push(format!("team {i}: {e}")),
        }
    }
    let mut trigger_seen: BTreeMap<
        String, BTreeSet<String>> = BTreeMap::new();
    for (i, entry) in trigger_list.iter().enumerate() {
        match TriggerEnableRecord::from_nbt(entry) {
            Ok(rec) => {
                let dup = trigger_seen
                    .get(rec.objective.as_str())
                    .is_some_and(|holders| {
                        holders.contains(rec.holder.as_str())
                    });
                if dup {
                    errors.push(format!(
                        "trigger {i}: duplicate ({:?}, {:?}) \
                         (kept once)", rec.objective, rec.holder));
                } else {
                    trigger_seen
                        .entry(rec.objective.clone())
                        .or_default()
                        .insert(rec.holder.clone());
                    board.trigger_enabled.push(rec);
                }
            }
            Err(e) if is_save_version_refused(&e) => return Err(e),
            Err(e) => errors.push(format!("trigger {i}: {e}")),
        }
    }
    // Orphans: kept (see the doc above), but never silent.
    // Objectives are de-duplicated above, so name ->
    // criteria is exact (the old linear find returned
    // that same sole entry).
    let criteria: BTreeMap<&str, &str> = board.objectives
        .iter()
        .map(|o| (o.name.as_str(), o.criteria.as_str()))
        .collect();
    for score in &board.scores {
        if !criteria.contains_key(score.objective.as_str()) {
            errors.push(format!(
                "score ({:?}, {:?}): unknown objective, kept",
                score.objective, score.holder));
        }
    }
    for slot in &board.display {
        if !criteria.contains_key(slot.objective.as_str()) {
            errors.push(format!(
                "display {:?}: unknown objective {:?}, kept",
                slot.slot, slot.objective));
        }
    }
    for trigger in &board.trigger_enabled {
        match criteria.get(trigger.objective.as_str()) {
            None => errors.push(format!(
                "trigger ({:?}, {:?}): unknown objective, kept",
                trigger.objective, trigger.holder)),
            Some(found) if *found != "trigger" => {
                errors.push(format!(
                    "trigger ({:?}, {:?}): criteria is {:?}, \
                     not trigger, kept",
                    trigger.objective, trigger.holder,
                    found));
            }
            Some(_) => {}
        }
    }
    Ok((board, errors))
}

/// Atomically save `world_dir/scoreboard.nbt`; see
/// [`save_entities_nbt`] for the manifest-set alternative
/// (pass [`encode_scoreboard_nbt`] bytes to
/// [`write_snapshot_set_bytes`]).
pub fn save_scoreboard_nbt(
    world_dir: &Path,
    board: &ScoreboardRecord,
    options: AtomicOptions,
) -> std::io::Result<PathBuf> {
    let path = world_dir.join(SCOREBOARD_NBT_NAME);
    guard_no_newer_save(&path, false)?;
    let bytes = encode_scoreboard_nbt(board)
        .map_err(std::io::Error::other)?;
    atomic_write(&path, &bytes, options)?;
    Ok(path)
}

pub fn load_scoreboard_nbt(
    world_dir: &Path,
) -> Result<Option<(
    (ScoreboardRecord, Vec<String>),
    RecoverySource,
)>, String> {
    load_nbt_file(
        &world_dir.join(SCOREBOARD_NBT_NAME),
        decode_scoreboard_nbt)
}


#[cfg(all(test, feature = "core-tests"))]
mod tests {
    use super::*;

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "velors-persistence-{}-{}",
            tag,
            unique_suffix()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn crc32_known_vector() {
        assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
        assert_eq!(crc32(b""), 0);
        // Streaming (snapshot verify/recover) must agree
        // with the one-shot form at every chunk split.
        let data: Vec<u8> = (0..=255u8).collect();
        for split in [0, 1, 7, 128, 255, 256] {
            let crc = crc32_update(0xFFFF_FFFF, &data[..split]);
            assert_eq!(!crc32_update(crc, &data[split..]), crc32(&data));
        }
        // Slicing-by-8 regression: every length around
        // the 8-byte block boundary (and several blocks
        // past it) against an independent bit-at-a-time
        // reference, so a wrong table index/order cannot
        // hide behind self-consistent streaming checks.
        fn reference(data: &[u8]) -> u32 {
            let mut crc = 0xFFFF_FFFFu32;
            for &b in data {
                crc ^= u32::from(b);
                for _ in 0..8 {
                    crc = if crc & 1 != 0 {
                        (crc >> 1) ^ 0xEDB8_8320
                    } else {
                        crc >> 1
                    };
                }
            }
            !crc
        }
        let pattern: Vec<u8> = (0..65u32)
            .map(|i| (i.wrapping_mul(167).wrapping_add(13)) as u8)
            .collect();
        for len in 0..=pattern.len() {
            assert_eq!(
                crc32(&pattern[..len]),
                reference(&pattern[..len]),
                "len {len}"
            );
        }
        assert_eq!(encode_hex(&[0x00, 0x0f, 0xa5, 0xff]), "000fa5ff");
        assert_eq!(hex_encode(&[0xde, 0xad]), "dead");
    }

    #[test]
    fn unescape_corrupt_percent_multibyte_no_panic() {
        // Valid escapes still decode (either hex case);
        // a '%' not followed by two hex digits stays
        // literal -- including when a multibyte char
        // straddles where the old str slice ended
        // ("%aé" panicked on a non-char-boundary).
        assert_eq!(unescape("%20%2c%2C"), " ,,");
        assert_eq!(unescape("%aé"), "%aé");
        assert_eq!(unescape("%éx"), "%éx");
        assert_eq!(unescape("100%"), "100%");
        assert_eq!(unescape("%2"), "%2");
        // Same through the KV layer a corrupt save hits.
        let map = parse_kv("username=%aé\n");
        assert_eq!(map.get("username").unwrap(), "%aé");
    }

    #[test]
    fn hex_decode_corrupt_multibyte_no_panic() {
        assert_eq!(hex_decode("00Ff"), Some(vec![0, 255]));
        assert_eq!(hex_decode(""), Some(Vec::new()));
        assert_eq!(hex_decode("abc"), None);
        // Even byte length, but a multibyte char straddles
        // the 2-byte pair boundary: the old str slice
        // panicked instead of rejecting the entry.
        assert_eq!(hex_decode("aéx"), None);
        assert_eq!(hex_decode("éé"), None);
        // Same through the re-emit path a crafted
        // velors:extra entry hits on save: malformed
        // key/value entries skip, a valid one still lands.
        let mut map: nbt::Compound =
            std::collections::BTreeMap::new();
        let future_key = format!(
            "{NBT_EXTRA_PREFIX}{}", hex_encode(b"Future"));
        let extra = vec![
            (format!("{NBT_EXTRA_PREFIX}aéx"),
             "00".to_string()),
            (future_key.clone(), "aéx".to_string()),
            (future_key, hex_encode(&nbt::write_named(
                "", &nbt::Tag::Int(7),
                nbt::Limits::saved()).unwrap())),
        ];
        nbt_extra_into_map(&extra, &mut map);
        assert_eq!(map.len(), 1);
        assert_eq!(
            map.values().collect::<Vec<_>>(),
            vec![&nbt::Tag::Int(7)]);
    }

    #[test]
    fn safe_component_cases() {
        assert_eq!(safe_component("world", "world"), "world");
        assert_eq!(safe_component("..", "world"), "world");
        assert_eq!(safe_component(".", "world"), "world");
        assert_eq!(safe_component("", "world"), "world");
        assert_eq!(safe_component("../etc", "world"), "_etc");
        assert_eq!(safe_component("a/b\\c:d", "world"), "a_b_c_d");
        assert_eq!(safe_component("CON", "world"), "_CON");
        assert_eq!(safe_component("con.txt", "world"), "_con.txt");
        assert_eq!(safe_component("COM1", "world"), "_COM1");
        assert_eq!(safe_component("COM0", "world"), "_COM0");
        assert_eq!(safe_component("lpt0.txt", "world"), "_lpt0.txt");
        assert_eq!(safe_component("name... ", "world"), "name");
        assert_eq!(safe_component("دنیای من", "world"), "دنیای من");
        assert!(safe_component(&"x".repeat(200), "world").len() <= 64);
        // 64 four-byte alphanumeric chars pass the char
        // cap but are 256 bytes -- past the 255-byte
        // NAME_MAX, so the component was uncreatable on
        // Linux/Android despite the safe promise.
        let wide = safe_component(&"𝟏".repeat(64), "world");
        assert_eq!(wide, "𝟏".repeat(63));
        assert!(wide.len() <= 255);
        assert_eq!(
            safe_component(&"𝟏".repeat(200), "world"),
            "𝟏".repeat(63)
        );
        // Truncation must not manufacture a device name:
        // space padding past the 64-char cut trims away,
        // leaving the bare reserved name unless re-checked.
        assert_eq!(
            safe_component(&format!("aux{}x", " ".repeat(61)), "world"),
            "_aux"
        );
        assert_eq!(
            safe_component(&format!("COM1{}x", " ".repeat(60)), "world"),
            "_COM1"
        );
        assert_eq!(
            safe_component(&format!("con{}x", " ".repeat(61)), "world"),
            "_con"
        );
    }

    #[test]
    fn atomic_write_backup_and_recovery() {
        let dir = temp_dir("atomic");
        let path = dir.join("nested").join("save.txt");
        atomic_write_str(&path, "one", AtomicOptions::default()).unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "one");
        atomic_write_str(&path, "two", AtomicOptions::default()).unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "two");
        assert_eq!(
            std::fs::read_to_string(backup_path(&path)).unwrap(),
            "one"
        );
        // Torn main file: validation rejects, backup wins.
        std::fs::write(&path, "torn").unwrap();
        let found = read_validated(&path, |b| {
            if b == b"one" || b == b"two" {
                Ok(())
            } else {
                Err("bad".into())
            }
        })
        .unwrap();
        assert_eq!(found.source, RecoverySource::Backup);
        assert_eq!(found.bytes, b"one");
        assert!(found.main_error.is_some());
        // No temp litter.
        let litter: Vec<_> = std::fs::read_dir(path.parent().unwrap())
            .unwrap()
            .flatten()
            .filter(|e| e.file_name().to_string_lossy().contains(".tmp-"))
            .collect();
        assert!(litter.is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn envelope_detects_torn_write_and_accepts_legacy() {
        let wrapped = wrap_envelope("player", "username=Zuri\n");
        let (payload, legacy) = unwrap_envelope(&wrapped).unwrap();
        assert_eq!(payload, "username=Zuri\n");
        assert!(!legacy);
        let torn = &wrapped[..wrapped.len() - 3];
        assert!(unwrap_envelope(torn).is_err());
        let flipped = wrapped.replace("Zuri", "Zxri");
        assert!(unwrap_envelope(&flipped).is_err());
        let (payload, legacy) =
            unwrap_envelope("username=Zuri\n").unwrap();
        assert!(legacy);
        assert_eq!(payload, "username=Zuri\n");
    }

    #[test]
    fn player_roundtrip_full() {
        let mut rec = PlayerRecord {
            username: "Zuri,|%\n".to_string(),
            uuid_hex: "0123456789abcdef0123456789abcdef".to_string(),
            gamemode: 1,
            dimension: 1,
            position: [10.5, 70.0, -3.25],
            yaw: 90.0,
            health: 17.5,
            hunger: 18.0,
            xp_total: 1234,
            selected_slot: 4,
            spawnpoint: Some(([1.5, 64.0, 2.5], 0)),
            dimension_positions: vec![(0, [1.0, 2.0, 3.0])],
            effects: vec![("speed".into(), 1, 600)],
            tags: vec!["a,b".into(), "c|d".into()],
            team: Some("red".into()),
            advancements: vec!["minecraft:story/root".into()],
            saved_unix: 42,
            extra: vec![("future-key".into(), "future,value".into())],
            ..PlayerRecord::default()
        };
        rec.inventory[0] = Some(ItemRecord {
            name: "minecraft:diamond_sword".into(),
            count: 1,
            meta: 0,
            damage: 12,
            enchants: vec![("sharpness".into(), 5)],
            custom_name: Some("Excalibur, the | best".into()),
            ..ItemRecord::default()
        });
        rec.armor[0] = Some(ItemRecord {
            name: "minecraft:iron_helmet".into(),
            count: 1,
            ..ItemRecord::default()
        });
        let back = PlayerRecord::decode(&rec.encode()).unwrap();
        assert_eq!(back, rec);
    }

    #[test]
    fn nested_bundle_roundtrip_kv_and_nbt() {
        // Bundle in bundle in bundle, with every separator the
        // KV codec escapes (';' '|' ',' '%') inside names.
        let item = |name: &str, count: i32| ItemRecord {
            name: name.into(),
            count,
            ..ItemRecord::default()
        };
        let mut deepest = item("minecraft:bundle", 1);
        deepest.bundle = vec![item("minecraft:emerald", 3)];
        let mut inner = item("minecraft:bundle", 1);
        inner.custom_name = Some("inner;|,%".into());
        inner.bundle = vec![item("minecraft:dirt", 64), deepest];
        let mut outer = item("minecraft:bundle", 1);
        outer.enchants = vec![("unbreaking".into(), 2)];
        outer.bundle = vec![
            ItemRecord {
                custom_name: Some("a;b|c,d%e".into()),
                ..item("minecraft:apple", 5)
            },
            inner,
        ];
        // Item-level KV codec.
        assert_eq!(
            ItemRecord::decode(&outer.encode()).unwrap(),
            outer
        );
        // Legacy 6-field and bare-name items decode bundle-less.
        assert!(ItemRecord::decode("minecraft:dirt|64|0|0||")
            .unwrap()
            .bundle
            .is_empty());
        assert_eq!(
            ItemRecord::decode("minecraft:dirt").unwrap().count,
            1
        );
        // Player KV + NBT both carry the nesting on the item.
        let mut rec = PlayerRecord {
            username: "Zuri".into(),
            ..PlayerRecord::default()
        };
        rec.inventory[0] = Some(outer.clone());
        rec.cursor = Some(outer.clone());
        let kv = rec.encode();
        assert!(!kv.contains("bundle.0="), "legacy key written");
        assert_eq!(PlayerRecord::decode(&kv).unwrap(), rec);
        let back =
            PlayerRecord::decode_nbt(&rec.encode_nbt().unwrap())
                .unwrap();
        assert_eq!(back.inventory[0], Some(outer.clone()));
        assert_eq!(back.cursor, Some(outer));
        assert!(back.bundle.is_empty());
        // Legacy player-level bundle: still decodes (KV keys and
        // NBT list), but neither encoder writes it back.
        let legacy_kv = "username=Zuri\nbundle.0=minecraft:dirt\
                         %7C64%7C0%7C0%7C%7C\nbundle.1=minecraft\
                         :apple%7C2%7C0%7C0%7C%7C\n";
        let legacy = PlayerRecord::decode(legacy_kv).unwrap();
        assert_eq!(legacy.bundle.len(), 2);
        assert_eq!(legacy.bundle[0].count, 64);
        assert!(PlayerRecord::decode(&legacy.encode())
            .unwrap()
            .bundle
            .is_empty());
        let mut tag = rec.to_nbt();
        if let nbt::Tag::Compound(map) = &mut tag {
            map.insert(
                "BundleItems".into(),
                nbt::Tag::List(vec![item_to_nbt(&item(
                    "minecraft:dirt",
                    64,
                ))]),
            );
        }
        let legacy_nbt = PlayerRecord::from_nbt(&tag).unwrap();
        assert_eq!(legacy_nbt.bundle.len(), 1);
        assert!(PlayerRecord::decode_nbt(
            &legacy_nbt.encode_nbt().unwrap()
        )
        .unwrap()
        .bundle
        .is_empty());
        // Depth cap: a 12-deep chain keeps MAX_BUNDLE_DEPTH
        // nesting levels (top item + 8) in both codecs, the
        // deepest kept item bundle-less, instead of recursing.
        let mut chain = item("minecraft:emerald", 1);
        for _ in 0..12 {
            let mut wrap = item("minecraft:bundle", 1);
            wrap.bundle = vec![chain];
            chain = wrap;
        }
        let depth_of = |mut cur: &ItemRecord| {
            let mut depth = 0;
            while let Some(next) = cur.bundle.first() {
                depth += 1;
                cur = next;
            }
            assert!(cur.bundle.is_empty());
            depth
        };
        assert_eq!(
            depth_of(&ItemRecord::decode(&chain.encode()).unwrap()),
            MAX_BUNDLE_DEPTH
        );
        assert_eq!(
            depth_of(
                &item_from_nbt(&item_to_nbt(&chain)).unwrap()
            ),
            MAX_BUNDLE_DEPTH
        );
    }

    #[test]
    fn item_encode_exact_bytes_ench_bundle_patterns() {
        // Pins the on-disk bytes of the in-place field
        // builders in encode_depth: escapes, separators,
        // empty-pattern / undecodable-child filtering and
        // the bundle-selected remap onto written children
        // (original index 2, written index 1) must not
        // drift from the collect+join form they replaced.
        let item = ItemRecord {
            name: "minecraft:bundle".into(),
            count: 1,
            enchants: vec![
                ("sharp ness".into(), 5),
                ("mending".into(), 1),
            ],
            patterns: vec![
                ("".into(), 3),
                ("minecraft:cross".into(), 15),
                ("a b".into(), 0),
            ],
            bundle: vec![
                ItemRecord {
                    name: "minecraft:dirt".into(),
                    count: 64,
                    ..ItemRecord::default()
                },
                ItemRecord {
                    name: "minecraft:stone".into(),
                    count: 0,
                    ..ItemRecord::default()
                },
                ItemRecord {
                    name: "minecraft:apple".into(),
                    count: 5,
                    custom_name: Some("a;b".into()),
                    ..ItemRecord::default()
                },
            ],
            bundle_selected: Some(2),
            ..ItemRecord::default()
        };
        assert_eq!(
            item.encode(),
            "minecraft:bundle|1|0|0|sharp%20ness:5,mending:1||\
             minecraft:dirt%7C64%7C0%7C0%7C%7C%7C%7C%7C%7C%7C%7C;\
             minecraft:apple%7C5%7C0%7C0%7C%7Ca%253Bb%7C%7C%7C%7C%7C%7C|\
             minecraft:cross:15,a%20b:0||1||"
        );
    }

    #[test]
    fn player_legacy_v1_decodes() {
        let legacy = "username=Zuri\nuuid=abcd\ngamemode=0\nhealth=20\n\
                      hunger=19\ndimension=0\nposition=0.50,88.00,-23.50\n";
        let rec = PlayerRecord::decode(legacy).unwrap();
        assert_eq!(rec.username, "Zuri");
        assert_eq!(rec.position, [0.5, 88.0, -23.5]);
        assert_eq!(rec.hunger, 19.0);
        assert!(PlayerRecord::decode("position=NaN,0,0\nusername=X\n")
            .is_err());
    }

    #[test]
    fn player_file_names_do_not_collide() {
        let a = player_file_name("Zuri", "aaaa1111bbbb2222cccc3333dddd4444");
        let b = player_file_name("zuri", "eeee5555ffff66660000111122223333");
        assert_ne!(a.to_ascii_lowercase(), b.to_ascii_lowercase());
        let c = player_file_name("Zuri!", "");
        let d = player_file_name("Zuri?", "");
        assert_ne!(c, d);
        assert_eq!(legacy_player_file_name("Zuri!"), "Zuri_.txt");
        // A wide-char username: `safe_component` alone
        // caps the stem at 252 bytes (63 four-byte chars),
        // so the composed `-<8 hex>.txt` name was 265
        // bytes -- past NAME_MAX, and its staging temp
        // name longer still -- and every save failed
        // ENAMETOOLONG. The composed name, its `.bak`,
        // and the staging name must all fit 255 bytes,
        // and the save must actually round-trip twice
        // (the second save writes the `.bak`).
        let wide = "𝟏".repeat(64);
        let wide_name = player_file_name(&wide, "");
        assert!(wide_name.len() <= 255, "{}", wide_name.len());
        assert!(wide_name.len() + 4 <= 255, "{}", wide_name.len());
        assert!(player_nbt_file_name(&wide, "").len() + 4 <= 255);
        let dir = temp_dir("player-wide-name");
        let players = dir.join("players");
        let staging = staging_tmp_path(
            &players, &players.join(&wide_name));
        assert!(
            staging.file_name().unwrap().len() <= 255,
            "{}",
            staging.display()
        );
        let mut rec = PlayerRecord {
            username: wide.clone(),
            health: 20.0,
            ..PlayerRecord::default()
        };
        save_player_format(&players, &rec,
            AtomicOptions::default(), PersistenceFormat::Kv)
            .unwrap();
        rec.health = 5.0;
        let path = save_player_format(&players, &rec,
            AtomicOptions::default(), PersistenceFormat::Kv)
            .unwrap();
        assert_eq!(
            path.file_name().unwrap().to_str().unwrap(),
            wide_name.as_str()
        );
        assert!(backup_path(&path).exists());
        let (loaded, _) = load_player(&players, &wide, "")
            .unwrap()
            .unwrap();
        assert_eq!(loaded.username, wide);
        assert_eq!(loaded.health, 5.0);
    }

    #[test]
    fn save_load_player_heals_from_backup() {
        // KV-only path in isolation: torn main heals from .bak.
        let dir = temp_dir("player");
        let players = dir.join("players");
        let mut rec = PlayerRecord {
            username: "Zuri".into(),
            uuid_hex: "0123456789abcdef0123456789abcdef".into(),
            health: 20.0,
            ..PlayerRecord::default()
        };
        save_player_format(&players, &rec,
            AtomicOptions::default(), PersistenceFormat::Kv)
            .unwrap();
        assert!(!players.join(player_nbt_file_name(
            "Zuri", &rec.uuid_hex)).exists());
        rec.health = 5.0;
        let path = save_player_format(&players, &rec,
            AtomicOptions::default(), PersistenceFormat::Kv)
            .unwrap();
        std::fs::write(&path, "garbage torn write").unwrap();
        let (loaded, source) =
            load_player(&players, "Zuri", &rec.uuid_hex)
                .unwrap()
                .unwrap();
        assert_eq!(source, RecoverySource::Backup);
        assert_eq!(loaded.health, 20.0);
        // Healed: next load comes from main.
        let (_, source2) =
            load_player(&players, "Zuri", &rec.uuid_hex)
                .unwrap()
                .unwrap();
        assert_eq!(source2, RecoverySource::Main);
        // Unknown player is None, not an error.
        assert!(load_player(&players, "Nobody", "").unwrap().is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn persistence_format_both_nbt_kv_wiring() {
        assert_eq!(PersistenceFormat::parse("both"),
            Some(PersistenceFormat::Both));
        assert_eq!(PersistenceFormat::parse(" NBT "),
            Some(PersistenceFormat::Nbt));
        assert_eq!(PersistenceFormat::parse("kv"),
            Some(PersistenceFormat::Kv));
        assert_eq!(PersistenceFormat::parse("yaml"), None);
        assert!(PersistenceFormat::Both.writes_nbt());
        assert!(PersistenceFormat::Both.writes_kv());
        assert!(!PersistenceFormat::Kv.writes_nbt());
        assert!(!PersistenceFormat::Nbt.writes_kv());

        let dir = temp_dir("format");
        let players = dir.join("players");
        let rec = PlayerRecord {
            username: "Zuri".into(),
            uuid_hex: "0123456789abcdef0123456789abcdef".into(),
            health: 13.0,
            ..PlayerRecord::default()
        };
        // save_player stays KV-only (server.rs contract);
        // format Both writes KV + NBT side by side.
        let kv_path = save_player_format(&players, &rec,
            AtomicOptions::default(), PersistenceFormat::Both)
            .unwrap();
        let nbt_path = players.join(player_nbt_file_name(
            "Zuri", &rec.uuid_hex));
        assert!(kv_path.exists() && nbt_path.exists());
        // Torn KV does not lose the player: NBT loads first.
        std::fs::write(&kv_path, "torn").unwrap();
        let (loaded, source) = load_player_format(
            &players, "Zuri", &rec.uuid_hex,
            PersistenceFormat::Both).unwrap().unwrap();
        assert_eq!(source, RecoverySource::Main);
        assert_eq!(loaded.health, 13.0);
        // Torn NBT (and its .bak) falls back to a valid KV.
        save_player_format(&players, &rec,
            AtomicOptions::default(), PersistenceFormat::Both)
            .unwrap();
        std::fs::write(&nbt_path, b"torn").unwrap();
        std::fs::write(backup_path(&nbt_path), b"torn").unwrap();
        let (loaded, _) = load_player_format(
            &players, "Zuri", &rec.uuid_hex,
            PersistenceFormat::Both).unwrap().unwrap();
        assert_eq!(loaded.health, 13.0);
        // nbt-only writes no KV file in a fresh directory, and
        // still loads through the format-agnostic loader.
        let players2 = dir.join("players-nbt");
        let path = save_player_format(&players2, &rec,
            AtomicOptions::default(), PersistenceFormat::Nbt)
            .unwrap();
        assert_eq!(path.extension().and_then(|e| e.to_str()),
            Some("nbt"));
        assert!(!players2.join(player_file_name(
            "Zuri", &rec.uuid_hex)).exists());
        let (loaded, _) = load_player_format(
            &players2, "Zuri", &rec.uuid_hex,
            PersistenceFormat::Kv).unwrap().unwrap();
        assert_eq!(loaded.health, 13.0);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn entity_roundtrip_villager_and_tamed() {
        let villager = EntityRecord {
            stable_id: "v1".into(),
            kind: "minecraft:villager".into(),
            position: [100.5, 64.0, 200.5],
            home: [100.5, 64.0, 200.5],
            persistent: true,
            structure_key: Some("village:1,2".into()),
            villager: Some(VillagerRecord {
                profession: "farmer".into(),
                level: 3,
                xp: 42,
                locked: true,
                bed: Some([101, 64, 200]),
                workstation: Some([102, 64, 200]),
                bell: Some([100, 65, 200]),
                seeds: 7,
                wheat: 11,
                bone_meal: 4,
                trade_seed: u64::MAX - 1,
                offers: vec![TradeOfferRecord {
                    level: 1,
                    buy: "minecraft:wheat".into(),
                    buy_count: 20,
                    sell: "minecraft:emerald".into(),
                    sell_count: 1,
                    uses: 3,
                    max_uses: 16,
                    demand: 2,
                    ..TradeOfferRecord::default()
                }],
                gossips: vec![(
                    "0123456789abcdef0123456789abcdef".into(),
                    [1, 2, 3, 4, 5],
                )],
                ..VillagerRecord::default()
            }),
            ..EntityRecord::default()
        };
        let wolf = EntityRecord {
            stable_id: "w1".into(),
            kind: "minecraft:wolf".into(),
            position: [1.0, 64.0, 1.0],
            home: [1.0, 64.0, 1.0],
            health: 30.0,
            max_health: 40.0,
            sitting: true,
            custom_name: Some("Rex,|".into()),
            tags: vec!["velors:tamed".into()],
            owner_uuid: Some("0123456789abcdef0123456789abcdef".into()),
            owner_name: Some("Zuri".into()),
            ..EntityRecord::default()
        };
        assert!(villager.persist_worthy());
        assert!(wolf.persist_worthy());
        assert!(wolf.is_tamed());
        let text = encode_entities(&[villager.clone(), wolf.clone()]);
        assert!(text.contains("villager.wheat=11"), "{}", text);
        assert!(text.contains("villager.bone-meal=4"), "{}", text);
        let (back, errors) = decode_entities(&text).unwrap();
        assert!(errors.is_empty(), "{:?}", errors);
        assert_eq!(back, vec![villager, wolf]);
        // Torn envelope is fatal, not a partial load.
        assert!(decode_entities(&text[..text.len() - 5]).is_err());
        // Legacy villager map (pre wheat/bone-meal keys):
        // both default to 0, and corrupt negatives clamp to 0
        // instead of resurrecting via `extra` (villager. prefix
        // is a known key).
        let legacy = EntityRecord::decode_map(&parse_kv(
            "kind=minecraft:villager\nposition=0,64,0\n\
             villager.profession=farmer\n",
        ))
        .unwrap();
        let lv = legacy.villager.as_ref().unwrap();
        assert_eq!((lv.wheat, lv.bone_meal), (0, 0));
        assert!(legacy.extra.is_empty());
        let corrupt = EntityRecord::decode_map(&parse_kv(
            "kind=minecraft:villager\nposition=0,64,0\n\
             villager.profession=farmer\n\
             villager.wheat=-3\nvillager.bone-meal=999999999999\n",
        ))
        .unwrap();
        let cv = corrupt.villager.as_ref().unwrap();
        assert_eq!((cv.wheat, cv.bone_meal), (0, i32::MAX));
    }

    #[test]
    fn entity_roundtrip_maximal_and_hostile_strings() {
        let item = |name: &str| ItemRecord {
            name: name.into(),
            count: 3,
            meta: 2,
            damage: 7,
            enchants: vec![("minecraft:sharpness".into(), 5)],
            custom_name: Some(" Blade |,;=% ".into()),
            bundle: vec![ItemRecord {
                name: "minecraft:dirt".into(), count: 64,
                ..ItemRecord::default()
            }],
            ..ItemRecord::default()
        };
        // >1024 offers: the old decode cap dropped the rest.
        let offers: Vec<TradeOfferRecord> = (0..1030)
            .map(|i| TradeOfferRecord {
                level: 2,
                buy: "minecraft:emerald".into(),
                buy_count: 1,
                buy_b: Some("minecraft:book".into()),
                buy_b_count: 1,
                sell: format!("minecraft:item{}", i),
                sell_count: 1,
                enchant: Some(("minecraft:mending".into(), 1)),
                uses: i,
                max_uses: 12,
                demand: -i,
            })
            .collect();
        let rec = EntityRecord {
            stable_id: " id 1 ".into(),
            kind: "minecraft:villager".into(),
            dimension: 2,
            position: [1.5, 64.25, -2.5],
            velocity: [0.1, -0.2, 0.3],
            yaw: 179.5,
            pitch: -45.25,
            head_yaw: -179.5,
            health: 17.5,
            max_health: 20.0,
            baby: true,
            growth: u64::MAX - 1,
            persistent: true,
            natural: true,
            custom_name: Some(" Rex |,;=%\n ".into()),
            tags: vec![" a ".into(), String::new(), "b=c".into()],
            team: Some(" red ".into()),
            color: -3,
            variant: 9,
            size: 4,
            scale: 1.5,
            sheared: true,
            angry: true,
            sitting: true,
            saddled: true,
            chested: true,
            armored: true,
            charged: true,
            temper: 42,
            move_speed_mult: 1.25,
            jump_strength: 0.9,
            held_item: Some(item("minecraft:diamond_sword")),
            armor: vec![
                Some(item("minecraft:diamond_helmet")), None,
                Some(item("minecraft:diamond_leggings")), None,
            ],
            held_block: Some(" minecraft:tnt ".into()),
            xp_value: -5,
            home: [1.0, 64.0, -2.0],
            owner_uuid: Some("0123456789abcdef".into()),
            owner_name: Some(" Zuri ".into()),
            leashed_by_uuid: Some("fedcba9876543210".into()),
            leashed_by_name: Some(" Zuri ".into()),
            structure_key: Some(" village:1 ".into()),
            attached_face: 5,
            motive: " wanderer |,;=%\n ".into(),
            displayed_item: Some((
                " minecraft:clock |,;=%\n ".into(), 3, 7)),
            no_gravity: true,
            conversion_ticks: 299,
            cure_ticks_remaining: 4321,
            weakness_ticks: 1234,
            has_nectar: true,
            absorption: 6.5,
            fire_ticks: 87,
            freeze_ticks: 140,
            air_ticks: 319,
            can_pick_up_loot: true,
            villager: Some(VillagerRecord {
                profession: " farmer ".into(),
                level: 5,
                xp: 250,
                locked: true,
                bed: Some([1, 64, 2]),
                workstation: Some([3, 64, 4]),
                bell: Some([5, 65, 6]),
                seeds: 12,
                trade_seed: u64::MAX,
                biome: " snowy ".into(),
                skin_id: 3,
                food_level: 9,
                wheat: 11,
                bone_meal: 4,
                restocks_today: 2,
                last_restock_day: 12345,
                offers,
                // Sorted: decode canonicalises gossip order.
                // Hostile uuid must not split/inject key lines.
                gossips: vec![
                    ("a=b c\nd".into(), [1, -2, 3, -4, 5]),
                    ("zzzz".into(), [5, 4, 3, 2, 1]),
                ],
            }),
            piglin: Some(PiglinRecord {
                offhand: Some(item("minecraft:gold_ingot")),
                inventory: vec![Some(item("minecraft:emerald"))],
                admire_until: u64::MAX - 2,
                seen_admire_until: 10,
                admire_disabled_until: 11,
                ate_recently_until: 12,
                walk_off_until: 13,
                reach_since: Some(9),
                hit_stop: true,
            }),
            // Duplicates, unsorted order, known-field collision
            // and line injection: all must survive verbatim
            // without touching real fields.
            extra: vec![
                ("kind".into(), "minecraft:creeper".into()),
                ("dup".into(), " first ".into()),
                ("dup".into(), "second".into()),
                ("x\nkind=minecraft:creeper".into(), "v=1".into()),
                ("villager.profession".into(), "nitwit".into()),
                ("armor.9".into(), "minecraft:bedrock|1".into()),
                (" future key ".into(), "  ".into()),
            ],
        };
        // Piglin inventory pads to 8 slots on decode.
        let mut expected = rec.clone();
        expected.piglin.as_mut().unwrap().inventory =
            vec![Some(item("minecraft:emerald")), None, None, None,
                 None, None, None, None];
        let text = encode_entities(std::slice::from_ref(&rec));
        assert!(!text.contains("\nkind=minecraft:creeper"), "{}", text);
        let (back, errors) = decode_entities(&text).unwrap();
        assert!(errors.is_empty(), "{:?}", errors);
        assert_eq!(back, vec![expected]);

        // Empty-string optionals and a lone empty tag.
        let empty = EntityRecord {
            kind: "minecraft:wolf".into(),
            position: [0.0, 64.0, 0.0],
            home: [0.0, 64.0, 0.0],
            custom_name: Some(String::new()),
            tags: vec![String::new()],
            team: Some(String::new()),
            held_block: Some(String::new()),
            owner_uuid: Some(String::new()),
            structure_key: Some(String::new()),
            ..EntityRecord::default()
        };
        let (back, _) =
            decode_entities(&encode_entities(&[empty.clone()]))
                .unwrap();
        assert_eq!(back, vec![empty]);

        // Legacy raw unknown keys still land in `extra`
        // (sorted), legacy empty tags decode as no tags, and
        // a legacy literal-space name keeps its inner space.
        let legacy = EntityRecord::decode_map(&parse_kv(
            "kind=minecraft:wolf\nposition=0,64,0\ntags=\n\
             custom-name=John Doe\nfuture-key=1\nanother=2\n",
        ))
        .unwrap();
        assert!(legacy.tags.is_empty());
        assert_eq!(legacy.custom_name.as_deref(), Some("John Doe"));
        assert_eq!(legacy.extra, vec![
            ("another".to_string(), "2".to_string()),
            ("future-key".to_string(), "1".to_string()),
        ]);
        let (back, _) =
            decode_entities(&encode_entities(&[legacy.clone()]))
                .unwrap();
        assert_eq!(back, vec![legacy]);
    }

    #[test]
    fn entity_observable_state_v5_roundtrip_and_legacy() {
        // Placed painting/frame state plus the other
        // observable timers that had no record field:
        // KV and NBT must agree field for field.
        let rec = EntityRecord {
            kind: "minecraft:item_frame".into(),
            position: [1.5, 64.5, 2.5],
            home: [1.5, 64.5, 2.5],
            attached_face: 4,
            motive: "wanderer".into(),
            displayed_item: Some((
                "minecraft:clock".into(), 3, 7)),
            no_gravity: true,
            conversion_ticks: 299,
            weakness_ticks: 1234,
            has_nectar: true,
            absorption: 6.5,
            fire_ticks: 87,
            freeze_ticks: 140,
            air_ticks: 319,
            can_pick_up_loot: true,
            // An extra pair naming a v5 key must survive
            // verbatim without touching the real field.
            extra: vec![
                ("motive".into(), "creeper".into()),
                ("attached-face".into(), "0".into()),
            ],
            ..EntityRecord::default()
        };
        assert!(rec.persist_worthy());
        let (back, errors) =
            decode_entities(&encode_entities(&[rec.clone()]))
                .unwrap();
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(back, vec![rec.clone()]);
        let (back, errors) = decode_entities_nbt(
            &encode_entities_nbt(&[rec.clone()]).unwrap())
            .unwrap();
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(back, vec![rec.clone()]);
        // Displayed meta is a full u32 (KV field): past
        // i32::MAX it must not wrap negative in NBT and
        // clamp back to 0 on load.
        let wide_meta = EntityRecord {
            displayed_item: Some((
                "minecraft:clock".into(), u32::MAX, 7)),
            ..rec.clone()
        };
        let (back, errors) = decode_entities(
            &encode_entities(&[wide_meta.clone()])).unwrap();
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(back, vec![wide_meta.clone()]);
        let (back, errors) = decode_entities_nbt(
            &encode_entities_nbt(&[wide_meta.clone()])
                .unwrap())
            .unwrap();
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(back, vec![wide_meta]);
        // Attachment/display alone make a record worthy,
        // even without the persistent flag.
        let frame = EntityRecord {
            kind: "minecraft:painting".into(),
            attached_face: 2,
            ..EntityRecord::default()
        };
        assert!(frame.persist_worthy());
        let plain = EntityRecord {
            kind: "minecraft:cow".into(),
            ..EntityRecord::default()
        };
        assert!(!plain.persist_worthy());

        // Pre-v5 records (no v5 keys/tags) decode as
        // unattached/empty/zero, in both forms.
        let legacy = EntityRecord::decode_map(&parse_kv(
            "kind=minecraft:painting\nposition=0,64,0\n",
        ))
        .unwrap();
        assert_eq!(legacy.attached_face, -1);
        assert!(legacy.motive.is_empty());
        assert_eq!(legacy.displayed_item, None);
        assert!(!legacy.no_gravity && !legacy.has_nectar);
        assert_eq!(legacy.conversion_ticks, 0);
        assert_eq!(legacy.absorption, 0.0);
        let legacy_nbt = EntityRecord::from_nbt(
            &nbt::Tag::compound([
                ("id", nbt::Tag::string("minecraft:painting")),
                ("Pos", nbt_doubles(&[0.0, 64.0, 0.0])),
            ]))
            .unwrap();
        assert_eq!(legacy_nbt.attached_face, -1);
        assert_eq!(legacy_nbt.displayed_item, None);
        assert!(!legacy_nbt.can_pick_up_loot);

        // Hostile values clamp/wrap identically in KV and
        // NBT; a nameless display is no display.
        let hostile = EntityRecord::decode_map(&parse_kv(
            "kind=minecraft:item_frame\nposition=0,64,0\n\
             attached-face=99\ndisplayed-item=|3|9\n\
             conversion-ticks=-5\nweakness-ticks=-1\n\
             absorption=-2\nfire-ticks=-9\n\
             freeze-ticks=9999\nair-ticks=-3\n",
        ))
        .unwrap();
        assert_eq!(hostile.attached_face, 5);
        assert_eq!(hostile.displayed_item, None);
        assert_eq!(hostile.conversion_ticks, 0);
        assert_eq!(hostile.weakness_ticks, 0);
        assert_eq!(hostile.absorption, 0.0);
        assert_eq!(hostile.fire_ticks, 0);
        assert_eq!(hostile.freeze_ticks, 140);
        assert_eq!(hostile.air_ticks, 0);
        let wrapped = EntityRecord::decode_map(&parse_kv(
            "kind=minecraft:item_frame\nposition=0,64,0\n\
             attached-face=-9\n\
             displayed-item=minecraft:clock|3|-1\n",
        ))
        .unwrap();
        assert_eq!(wrapped.attached_face, -1);
        assert_eq!(
            wrapped.displayed_item,
            Some(("minecraft:clock".to_string(), 3, 7)));
        let hostile_nbt = EntityRecord::from_nbt(
            &nbt::Tag::compound([
                ("id", nbt::Tag::string("minecraft:item_frame")),
                ("Pos", nbt_doubles(&[0.0, 64.0, 0.0])),
                ("AttachedFace", nbt::Tag::Int(99)),
                ("DisplayedItem", nbt::Tag::compound([
                    ("Name", nbt::Tag::string("minecraft:clock")),
                    ("Meta", nbt::Tag::Int(-4)),
                    ("Rotation", nbt::Tag::Int(9)),
                ])),
                ("FreezeTicks", nbt::Tag::Long(9999)),
                ("AbsorptionAmount",
                    nbt::Tag::double(f64::NAN)),
            ]))
            .unwrap();
        assert_eq!(hostile_nbt.attached_face, 5);
        assert_eq!(
            hostile_nbt.displayed_item,
            Some(("minecraft:clock".to_string(), 0, 1)));
        assert_eq!(hostile_nbt.freeze_ticks, 140);
        assert_eq!(hostile_nbt.absorption, 0.0);
    }

    #[test]
    fn cure_ticks_remaining_v6_roundtrip_and_legacy_flag() {
        // Mid-cure zombie villager: conversion_ticks is
        // only the flag (1); the remaining cure time must
        // round-trip exactly in KV and NBT, not collapse
        // back to the flag (restart used to re-roll a
        // fresh 3600..=6000 cure).
        let rec = EntityRecord {
            kind: "minecraft:zombie_villager".into(),
            position: [1.5, 64.0, 2.5],
            home: [1.5, 64.0, 2.5],
            conversion_ticks: 1,
            cure_ticks_remaining: 4321,
            weakness_ticks: 123,
            // An extra pair naming the v6 key must survive
            // verbatim without touching the real field.
            extra: vec![
                ("cure-ticks-remaining".into(), "9".into()),
            ],
            ..EntityRecord::default()
        };
        // Mid-cure alone is persist-worthy (player-caused
        // state), even with no name/persistent flag.
        assert!(rec.persist_worthy());
        let text = encode_entities(&[rec.clone()]);
        assert!(text.contains("cure-ticks-remaining=4321"),
            "{text}");
        let (back, errors) = decode_entities(&text).unwrap();
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(back, vec![rec.clone()]);
        assert_eq!(back[0].cure_ticks_remaining, 4321);
        assert_eq!(back[0].conversion_ticks, 1);
        let (back, errors) = decode_entities_nbt(
            &encode_entities_nbt(&[rec.clone()]).unwrap())
            .unwrap();
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(back, vec![rec.clone()]);
        // Boundary values survive: 1 (last tick, distinct
        // from the flag) and 6000 (vanilla roll maximum).
        for remaining in [1, 6000] {
            let edge = EntityRecord {
                cure_ticks_remaining: remaining,
                ..rec.clone()
            };
            let (back, _) =
                decode_entities(&encode_entities(&[edge.clone()]))
                    .unwrap();
            assert_eq!(back, vec![edge.clone()]);
            let (back, _) = decode_entities_nbt(
                &encode_entities_nbt(&[edge.clone()]).unwrap())
                .unwrap();
            assert_eq!(back, vec![edge]);
        }
        // Pre-v6 flag-only records: remaining decodes as
        // 0 = unknown (restore re-rolls), never as the
        // flag value 1 (which would cure on tick one).
        let legacy = EntityRecord::decode_map(&parse_kv(
            "kind=minecraft:zombie_villager\n\
             position=0,64,0\nconversion-ticks=1\n",
        ))
        .unwrap();
        assert_eq!(legacy.conversion_ticks, 1);
        assert_eq!(legacy.cure_ticks_remaining, 0);
        let legacy_nbt = EntityRecord::from_nbt(
            &nbt::Tag::compound([
                ("id", nbt::Tag::string("minecraft:zombie_villager")),
                ("Pos", nbt_doubles(&[0.0, 64.0, 0.0])),
                ("ConversionTicks", nbt::Tag::Long(1)),
            ]))
            .unwrap();
        assert_eq!(legacy_nbt.conversion_ticks, 1);
        assert_eq!(legacy_nbt.cure_ticks_remaining, 0);
        // Hostile values clamp identically in KV and NBT.
        let hostile = EntityRecord::decode_map(&parse_kv(
            "kind=minecraft:zombie_villager\n\
             position=0,64,0\nconversion-ticks=1\n\
             cure-ticks-remaining=999999\n",
        ))
        .unwrap();
        assert_eq!(hostile.cure_ticks_remaining, 6000);
        let hostile_nbt = EntityRecord::from_nbt(
            &nbt::Tag::compound([
                ("id", nbt::Tag::string("minecraft:zombie_villager")),
                ("Pos", nbt_doubles(&[0.0, 64.0, 0.0])),
                ("CureTicksRemaining", nbt::Tag::Long(-5)),
            ]))
            .unwrap();
        assert_eq!(hostile_nbt.cure_ticks_remaining, 0);
    }

    #[test]
    fn piglin_record_kv_and_nbt_roundtrip_legacy_safe() {
        let item = |name: &str, count: i32| ItemRecord {
            name: name.into(), count, ..ItemRecord::default()
        };
        let mut inventory = vec![None; PIGLIN_INVENTORY_SLOTS];
        inventory[0] = Some(item("minecraft:golden_carrot", 2));
        inventory[7] = Some(item("minecraft:ender_pearl", 4));
        let piglin = PiglinRecord {
            offhand: Some(item("minecraft:gold_ingot", 3)),
            inventory,
            admire_until: 12_160,
            seen_admire_until: 12_200,
            admire_disabled_until: 13_000,
            ate_recently_until: 12_400,
            walk_off_until: 12_600,
            reach_since: Some(11_990),
            hit_stop: true,
        };
        let rec = EntityRecord {
            stable_id: "p1".into(),
            kind: "minecraft:piglin".into(),
            position: [8.5, 64.0, -8.5],
            home: [8.5, 64.0, -8.5],
            natural: true,
            piglin: Some(piglin.clone()),
            ..EntityRecord::default()
        };
        // Holding items is persist-worthy even for a plain
        // natural spawn; deadlines alone are not.
        assert!(rec.persist_worthy());
        let mut deadlines_only = rec.clone();
        deadlines_only.piglin = Some(PiglinRecord {
            admire_until: 99,
            ..PiglinRecord::default()
        });
        assert!(!deadlines_only.persist_worthy());

        // KV round-trip, slot holes and deadlines intact.
        let text = encode_entities(std::slice::from_ref(&rec));
        for key in ["piglin.offhand=", "piglin.inventory.0=",
                    "piglin.inventory.7=", "piglin.admire-until=12160",
                    "piglin.reach-since=11990", "piglin.hit-stop=1"] {
            assert!(text.contains(key), "missing {key} in {text}");
        }
        assert!(!text.contains("piglin.inventory.1="));
        let (back, errors) = decode_entities(&text).unwrap();
        assert!(errors.is_empty(), "{:?}", errors);
        assert_eq!(back, vec![rec.clone()]);

        // KV keeps the full u64 deadline range.
        let mut far = rec.clone();
        far.piglin.as_mut().unwrap().admire_until = u64::MAX - 1;
        let (back, _) =
            decode_entities(&encode_entities(&[far.clone()])).unwrap();
        assert_eq!(back, vec![far]);

        // An explicitly empty piglin sub-record survives KV
        // (deadline keys mark its presence).
        let empty = EntityRecord {
            kind: "minecraft:piglin".into(),
            position: [0.0, 64.0, 0.0],
            piglin: Some(PiglinRecord::default()),
            ..EntityRecord::default()
        };
        let (back, _) =
            decode_entities(&encode_entities(&[empty.clone()]))
                .unwrap();
        assert_eq!(back, vec![empty]);

        // Legacy record: no piglin.* keys at all.
        let legacy = EntityRecord::decode_map(&parse_kv(
            "kind=minecraft:piglin\nposition=0,64,0\n",
        ))
        .unwrap();
        assert_eq!(legacy.piglin, None);
        assert!(legacy.extra.is_empty());

        // Corrupt values clamp/drop field-by-field and never
        // resurrect via `extra` (piglin. is a known prefix):
        // negative/garbage deadlines expire, a corrupt
        // reach-since is not-reaching (not Some(0)), slot 8
        // and a zero-count stack are dropped.
        let corrupt = EntityRecord::decode_map(&parse_kv(
            "kind=minecraft:piglin\nposition=0,64,0\n\
             piglin.admire-until=-5\n\
             piglin.seen-admire-until=banana\n\
             piglin.reach-since=-1\npiglin.hit-stop=true\n\
             piglin.inventory.0=minecraft:dirt|0\n\
             piglin.inventory.8=minecraft:emerald|1\n",
        ))
        .unwrap();
        let cp = corrupt.piglin.as_ref().unwrap();
        assert_eq!(cp.admire_until, 0);
        assert_eq!(cp.seen_admire_until, 0);
        assert_eq!(cp.reach_since, None);
        assert!(cp.hit_stop);
        assert_eq!(cp.inventory.len(), PIGLIN_INVENTORY_SLOTS);
        assert!(cp.inventory.iter().all(Option::is_none));
        assert!(corrupt.extra.is_empty());

        // NBT round-trip, in memory and over the wire.
        assert_eq!(PiglinRecord::from_nbt(&piglin.to_nbt()),
                   Some(piglin.clone()));
        let bytes = nbt::write_named(
            "Piglin", &piglin.to_nbt(), nbt::Limits::saved())
            .unwrap();
        let (name, tag) =
            nbt::read_named_exact(&bytes, nbt::Limits::saved())
                .unwrap();
        assert_eq!(name, "Piglin");
        let mut restored = EntityRecord::default();
        restored.set_piglin_from_nbt(Some(&tag));
        assert_eq!(restored.piglin, Some(piglin.clone()));
        assert_eq!(rec.piglin_to_nbt(), Some(piglin.to_nbt()));

        // Legacy/partial NBT: empty compound defaults, a
        // missing Piglin value clears, non-compound is None,
        // negative deadlines clamp, slot 9 is dropped.
        assert_eq!(
            PiglinRecord::from_nbt(
                &nbt::Tag::Compound(std::collections::BTreeMap::new())),
            Some(PiglinRecord::default()));
        restored.set_piglin_from_nbt(None);
        assert_eq!(restored.piglin, None);
        assert_eq!(PiglinRecord::from_nbt(&nbt::Tag::Int(1)), None);
        let mut bad = piglin.to_nbt();
        if let nbt::Tag::Compound(map) = &mut bad {
            map.insert("AdmireUntil".into(), nbt::Tag::Long(-9));
            map.insert("ReachSince".into(), nbt::Tag::Long(-1));
            if let Some(nbt::Tag::List(list)) =
                map.get_mut(&nbt::JavaString::from("Inventory"))
            {
                let mut extra = item_to_nbt(
                    &item("minecraft:emerald", 1));
                if let nbt::Tag::Compound(entry) = &mut extra {
                    entry.insert("Slot".into(), nbt::Tag::Byte(9));
                }
                list.push(extra);
            }
        }
        let bp = PiglinRecord::from_nbt(&bad).unwrap();
        assert_eq!(bp.admire_until, 0);
        assert_eq!(bp.reach_since, None);
        assert_eq!(bp.inventory, piglin.inventory);
    }

    #[test]
    fn legacy_structure_mobs_migrate() {
        let tsv = "# key\tkind\tdim\tx\ty\tz\tbaby\tpersistent\tprofession\thome\twork\tbell\n\
                   village:0\tminecraft:villager\t0\t10.50\t64.00\t-3.50\t0\t1\tfarmer\t11,64,-3\t12,64,-3\t10,65,-3\n\
                   bad line\n";
        let (records, _) = decode_entities(tsv).unwrap();
        assert_eq!(records.len(), 1);
        assert_eq!(records[0].structure_key.as_deref(), Some("village:0"));
        let v = records[0].villager.as_ref().unwrap();
        assert_eq!(v.profession, "farmer");
        assert_eq!(v.bed, Some([11, 64, -3]));
    }

    #[test]
    fn legacy_structure_mobs_empty_kind_skipped_valid_kept() {
        // An empty-kind TSV line used to migrate into a
        // persist-worthy record both current decoders
        // refuse (missing kind), so it vanished with an
        // error on re-save; skip it at migration like
        // any other bad legacy line, keep the valid one.
        let tsv = "village:0\t\t0\t10.50\t64.00\t-3.50\t0\t1\n\
                   village:1\tminecraft:pig\t0\t1.50\t64.00\t2.50\t0\t1\n";
        let (records, errors) = decode_entities(tsv).unwrap();
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(records.len(), 1);
        assert_eq!(records[0].kind, "minecraft:pig");
        assert_eq!(
            records[0].structure_key.as_deref(),
            Some("village:1"));
    }

    #[test]
    fn block_edits_roundtrip() {
        let edits = vec![
            BlockEdit {
                dimension: 0,
                x: 1,
                y: 64,
                z: -2,
                runtime_id: 123,
                name: "minecraft:stone".into(),
            },
            BlockEdit {
                dimension: 1,
                x: 0,
                y: 32,
                z: 0,
                runtime_id: 0,
                name: "minecraft:air".into(),
            },
        ];
        let biomes = vec![BiomeOverride {
            dimension: 0,
            x: 1,
            y: 64,
            z: -2,
            biome: 7,
        }];
        let (back_e, back_b, errors) =
            decode_block_edits(&encode_block_edits(&edits, &biomes))
                .unwrap();
        assert!(errors.is_empty());
        assert_eq!(back_e.len(), 2);
        assert!(back_e.contains(&edits[0]));
        assert_eq!(back_b, biomes);
    }

    #[test]
    fn block_edits_biome_extra_field_is_reported_not_truncated() {
        // A sixth field (or trailing comma) is corrupt:
        // it must land in `errors` with no override kept,
        // while the well-formed line beside it still loads.
        let payload = format!(
            "version={FORMAT_VERSION}\n\
             biome=0,1,64,-2,7,999\n\
             biome=0,2,64,-2,7,\n\
             biome=0,3,64,-2,7\n"
        );
        let text = wrap_envelope("block-edits", &payload);
        let (edits, biomes, errors) =
            decode_block_edits(&text).unwrap();
        assert!(edits.is_empty());
        assert_eq!(biomes, vec![BiomeOverride {
            dimension: 0,
            x: 3,
            y: 64,
            z: -2,
            biome: 7,
        }]);
        assert_eq!(errors.len(), 2, "{errors:?}");
        assert!(errors.iter().all(|e| e.contains("bad biome")),
            "{errors:?}");
    }

    #[test]
    fn block_edits_encode_exact_bytes_and_legacy_name() {
        // The in-place encoder must stay byte-identical:
        // sorted order, escape set, and line shape are the
        // on-disk format, not an implementation detail.
        let edits = vec![
            BlockEdit {
                dimension: 1,
                x: -3,
                y: 64,
                z: 10,
                runtime_id: 7,
                name: "minecraft:oak log,50%;x".into(),
            },
            BlockEdit {
                dimension: 0,
                x: 1,
                y: -64,
                z: -2,
                runtime_id: 123,
                name: "minecraft:stone".into(),
            },
        ];
        let biomes = vec![BiomeOverride {
            dimension: 2,
            x: 1,
            y: 64,
            z: -2,
            biome: 7,
        }];
        let expected_payload = format!(
            "version={FORMAT_VERSION}\n\
             edit=0,1,-64,-2,123,minecraft:stone\n\
             edit=1,-3,64,10,7,minecraft:oak%20log%2C50%25%3Bx\n\
             biome=2,1,64,-2,7\n"
        );
        assert_eq!(
            encode_block_edits(&edits, &biomes),
            wrap_envelope("block-edits", &expected_payload)
        );
        // Legacy name carrying a literal comma: splitn(6)
        // must keep it whole (not truncate at the comma),
        // and a short line beside it is reported, not kept.
        let legacy = format!(
            "version={FORMAT_VERSION}\n\
             edit=0,1,64,-2,123,legacy,name\n\
             edit=0,1,64\n"
        );
        let (back, back_b, errors) = decode_block_edits(
            &wrap_envelope("block-edits", &legacy),
        )
        .unwrap();
        assert!(back_b.is_empty());
        assert_eq!(back.len(), 1);
        assert_eq!(back[0].name, "legacy,name");
        assert_eq!(errors.len(), 1, "{errors:?}");
        assert!(errors[0].contains("bad edit"), "{errors:?}");
    }

    #[test]
    fn snapshot_set_commit_verify_recover() {
        let dir = temp_dir("snapshot");
        let m1 = write_snapshot_set(
            &dir,
            "autosave",
            "world",
            42,
            &[("containers.txt", "gen1"), ("entities.txt", "e1")],
            AtomicOptions::default(),
        )
        .unwrap();
        assert_eq!(m1.generation, 1);
        assert!(verify_snapshot(&dir).is_empty());
        let m2 = write_snapshot_set(
            &dir,
            "autosave",
            "world",
            42,
            &[("containers.txt", "gen2"), ("entities.txt", "e2")],
            AtomicOptions::default(),
        )
        .unwrap();
        assert_eq!(m2.generation, 2);
        assert!(verify_snapshot(&dir).is_empty());
        // Simulate a crash mid-next-save: one file from gen3, the
        // manifest still gen2. Verify flags it, recover restores
        // the gen2 copy from .bak.
        atomic_write_str(
            &dir.join("containers.txt"),
            "gen3",
            AtomicOptions::default(),
        )
        .unwrap();
        assert_eq!(verify_snapshot(&dir).len(), 1);
        let (restored, remaining) = recover_snapshot(&dir);
        assert_eq!(restored, vec!["containers.txt".to_string()]);
        assert!(remaining.is_empty(), "{:?}", remaining);
        assert_eq!(
            std::fs::read_to_string(dir.join("containers.txt")).unwrap(),
            "gen2"
        );
        // Path traversal in a file name is refused.
        assert!(write_snapshot_set(
            &dir,
            "x",
            "world",
            1,
            &[("../evil.txt", "x")],
            AtomicOptions::default()
        )
        .is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn instance_lock_excludes_second_holder() {
        let dir = temp_dir("lock");
        let first = acquire_instance_lock(&dir).unwrap();
        assert!(acquire_instance_lock(&dir).is_err());
        drop(first);
        let second = acquire_instance_lock(&dir).unwrap();
        drop(second);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn platform_data_dirs() {
        let env = |pairs: &[(&str, &str)]| {
            let owned: Vec<(String, String)> = pairs
                .iter()
                .map(|(k, v)| (k.to_string(), v.to_string()))
                .collect();
            move |key: &str| {
                owned
                    .iter()
                    .find(|(k, _)| k == key)
                    .map(|(_, v)| v.clone())
            }
        };
        assert_eq!(
            platform_data_dir(
                "windows",
                env(&[("APPDATA", "C:\\Users\\x\\AppData\\Roaming")])
            ),
            Some(
                PathBuf::from("C:\\Users\\x\\AppData\\Roaming").join("velors")
            )
        );
        assert_eq!(
            platform_data_dir("macos", env(&[("HOME", "/Users/x")])),
            Some(PathBuf::from(
                "/Users/x/Library/Application Support/velors"
            ))
        );
        assert_eq!(
            platform_data_dir("linux", env(&[("HOME", "/home/x")])),
            Some(PathBuf::from("/home/x/.local/share/velors"))
        );
        assert_eq!(
            platform_data_dir(
                "linux",
                env(&[("HOME", "/home/x"), ("XDG_DATA_HOME", "/data")])
            ),
            Some(PathBuf::from("/data/velors"))
        );
        assert_eq!(
            platform_data_dir("android", env(&[("HOME", "/data")])),
            None
        );
        assert_eq!(platform_data_dir("linux", env(&[])), None);
        // Relative env paths are invalid (XDG spec) and
        // must not make the data dir launch-dir-relative:
        // a relative XDG_DATA_HOME falls back to HOME, a
        // relative HOME/APPDATA counts as unset.
        assert_eq!(
            platform_data_dir(
                "linux",
                env(&[
                    ("HOME", "/home/x"),
                    ("XDG_DATA_HOME", "relative/data"),
                ])
            ),
            Some(PathBuf::from("/home/x/.local/share/velors"))
        );
        assert_eq!(
            platform_data_dir("linux", env(&[("HOME", "relative")])),
            None
        );
        assert_eq!(
            platform_data_dir("macos", env(&[("HOME", "relative")])),
            None
        );
        assert_eq!(
            platform_data_dir(
                "windows",
                env(&[
                    ("APPDATA", "relative\\Roaming"),
                    (
                        "LOCALAPPDATA",
                        "C:\\Users\\x\\AppData\\Local",
                    ),
                ])
            ),
            Some(
                PathBuf::from("C:\\Users\\x\\AppData\\Local")
                    .join("velors")
            )
        );
        assert_eq!(
            platform_data_dir(
                "windows",
                env(&[("APPDATA", "\\\\server\\share\\Roaming")])
            ),
            Some(
                PathBuf::from("\\\\server\\share\\Roaming")
                    .join("velors")
            )
        );
    }

    #[test]
    fn data_dir_precedence() {
        let p = |s: &str| Some(PathBuf::from(s));
        // CLI > env > hint, whatever else exists.
        assert_eq!(
            resolve_data_dir(
                p("/cli"), p("/env"), p("/hint"), true,
                p("/exe"), true, p("/os"))
                .1,
            DataDirSource::Cli
        );
        assert_eq!(
            resolve_data_dir(
                None, p("/env"), p("/hint"), true,
                p("/exe"), true, p("/os"))
                .1,
            DataDirSource::Env
        );
        assert_eq!(
            resolve_data_dir(
                None, None, p("/hint"), true,
                p("/exe"), true, p("/os"))
                .1,
            DataDirSource::PlatformHint
        );
        // Existing working-directory install still wins
        // (back-compat: cd into the server folder, run it).
        assert_eq!(
            resolve_data_dir(
                None, None, None, true, p("/exe"), true, p("/os")),
            (PathBuf::from("."), DataDirSource::ExistingWorkingDir)
        );
        // Shipped zip launched from elsewhere: the install
        // beside the executable is found.
        assert_eq!(
            resolve_data_dir(
                None, None, None, false, p("/exe"), true, p("/os")),
            (PathBuf::from("/exe"),
             DataDirSource::ExistingExecutableDir)
        );
        // Fresh run, binary alone in an empty folder: the
        // folders are created beside the binary, not in a
        // hidden per-OS directory.
        assert_eq!(
            resolve_data_dir(
                None, None, None, false, p("/exe"), false, p("/os")),
            (PathBuf::from("/exe"), DataDirSource::ExecutableDir)
        );
        // Executable folder unusable: per-OS, then cwd.
        assert_eq!(
            resolve_data_dir(
                None, None, None, false, None, false, p("/os"))
                .1,
            DataDirSource::PlatformDefault
        );
        assert_eq!(
            resolve_data_dir(
                None, None, None, false, None, false, None)
                .1,
            DataDirSource::WorkingDirFallback
        );
    }

    #[test]
    fn portable_executable_dirs() {
        let ok = |os: &str, dir: &str| {
            portable_executable_dir(os, Path::new(dir))
                .map(|d| d.to_string_lossy().into_owned())
        };
        // Portable folders on every desktop OS.
        assert_eq!(ok("linux", "/home/x/velors").as_deref(),
                   Some("/home/x/velors"));
        assert_eq!(ok("linux", "/opt/velors").as_deref(),
                   Some("/opt/velors"));
        assert_eq!(ok("macos", "/Users/x/velors").as_deref(),
                   Some("/Users/x/velors"));
        assert_eq!(
            ok("windows", "C:\\Users\\x\\velors").as_deref(),
            Some("C:\\Users\\x\\velors"));
        assert_eq!(ok("windows", "D:\\velors").as_deref(),
                   Some("D:\\velors"));
        // System locations are refused on each OS.
        assert_eq!(ok("linux", "/usr/local/bin"), None);
        assert_eq!(ok("linux", "/usr/bin"), None);
        assert_eq!(ok("linux", "/bin"), None);
        assert_eq!(
            ok("windows",
               "C:\\Program Files\\velors"),
            None);
        assert_eq!(
            ok("windows",
               "C:\\Program Files (x86)\\velors"),
            None);
        assert_eq!(ok("windows", "C:\\Windows\\System32"), None);
        assert_eq!(
            ok("macos",
               "/Applications/velors.app/Contents/MacOS"),
            None);
        // Mobile never claims the executable folder.
        assert_eq!(ok("android", "/data/app/velors"), None);
        assert_eq!(ok("ios", "/var/containers/velors"), None);
    }

    #[test]
    fn bh_o_atomic_write_preserves_permissions() {
        let dir = temp_dir("bh-o-perms");
        let path = dir.join("save.txt");
        atomic_write_str(&path, "one", AtomicOptions::default())
            .unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(
                &path,
                std::fs::Permissions::from_mode(0o600),
            )
            .unwrap();
            atomic_write_str(&path, "two", AtomicOptions::default())
                .unwrap();
            let mode = std::fs::metadata(&path)
                .unwrap()
                .permissions()
                .mode()
                & 0o777;
            assert_eq!(mode, 0o600, "save widened file permissions");
            let bak_mode = std::fs::metadata(backup_path(&path))
                .unwrap()
                .permissions()
                .mode()
                & 0o777;
            assert_eq!(bak_mode, 0o600);
        }
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "two");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    #[test]
    fn bh_o_atomic_write_follows_symlink() {
        let dir = temp_dir("bh-o-symlink");
        let real = dir.join("real.txt");
        let link = dir.join("link.txt");
        std::fs::write(&real, "one").unwrap();
        std::os::unix::fs::symlink(&real, &link).unwrap();
        atomic_write_str(&link, "two", AtomicOptions::default())
            .unwrap();
        assert!(
            std::fs::symlink_metadata(&link)
                .unwrap()
                .file_type()
                .is_symlink(),
            "atomic save replaced the symlink with a regular file"
        );
        assert_eq!(std::fs::read_to_string(&real).unwrap(), "two");
        assert_eq!(
            std::fs::read_to_string(backup_path(&real)).unwrap(),
            "one"
        );
        // Recovery through the link finds the real file's .bak.
        std::fs::write(&real, "torn").unwrap();
        let found = read_validated(&link, |b| {
            if b == b"one" || b == b"two" {
                Ok(())
            } else {
                Err("bad".into())
            }
        })
        .unwrap();
        assert_eq!(found.source, RecoverySource::Backup);
        assert_eq!(found.bytes, b"one");
        assert!(any_copy_exists(&link));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn bh_o_write_if_missing_atomic_never_overwrites() {
        let dir = temp_dir("bh-o-if-missing");
        let path = dir.join("nested").join("server.properties");
        assert!(write_if_missing_atomic(&path, b"motd=x\n").unwrap());
        assert!(!write_if_missing_atomic(&path, b"motd=y\n").unwrap());
        assert_eq!(
            std::fs::read_to_string(&path).unwrap(),
            "motd=x\n"
        );
        let litter: Vec<_> =
            std::fs::read_dir(path.parent().unwrap())
                .unwrap()
                .flatten()
                .filter(|e| {
                    e.file_name().to_string_lossy().contains(".tmp-")
                })
                .collect();
        assert!(litter.is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn bh_o_quarantine_never_overwrites_previous() {
        let dir = temp_dir("bh-o-quarantine");
        let path = dir.join("seed.txt");
        std::fs::write(&path, "corrupt-1").unwrap();
        let first = quarantine(&path).unwrap();
        std::fs::write(&path, "corrupt-2").unwrap();
        let second = quarantine(&path).unwrap();
        assert_ne!(first, second);
        assert_eq!(std::fs::read_to_string(&first).unwrap(), "corrupt-1");
        assert_eq!(
            std::fs::read_to_string(&second).unwrap(),
            "corrupt-2"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn bh_o_envelope_kind_mismatch_rejected() {
        let player = PlayerRecord {
            username: "Zuri".into(),
            ..PlayerRecord::default()
        };
        let text = player.encode();
        assert!(PlayerRecord::decode(&text).is_ok());
        // Same bytes fed to the wrong decoder must error (so the
        // caller falls back to .bak), not half-decode.
        assert!(decode_entities(&text).is_err());
        assert!(decode_block_edits(&text).is_err());
        assert!(SnapshotManifest::decode(&text).is_err());
        assert!(unwrap_envelope_for(&text, Some("player")).is_ok());
        assert!(unwrap_envelope_for(&text, Some("entities")).is_err());
        // Legacy headerless payloads still decode.
        assert!(decode_entities("").is_ok());
    }

    #[test]
    fn bh_o_extra_keys_with_known_prefixes_preserved() {
        let mut rec = PlayerRecord {
            username: "Zuri".into(),
            // Sorted: decode collects extras from a BTreeMap.
            extra: vec![
                ("cursor-style".into(), "x".into()),
                ("future.thing".into(), "y".into()),
                ("team-name".into(), "red".into()),
            ],
            ..PlayerRecord::default()
        };
        rec.tags = vec!["a".into()];
        let back = PlayerRecord::decode(&rec.encode()).unwrap();
        assert_eq!(back.extra, rec.extra);
    }

    #[test]
    fn bh_o_snapshot_rejects_duplicates_and_bak_names() {
        let dir = temp_dir("bh-o-snapshot-names");
        for files in [
            vec![("a.txt", "1"), ("a.txt", "2")],
            vec![("a.txt", "1"), ("a.txt.bak", "2")],
            vec![("snapshot-manifest.txt.bak", "1")],
        ] {
            assert!(
                write_snapshot_set(
                    &dir,
                    "x",
                    "world",
                    1,
                    &files,
                    AtomicOptions::default()
                )
                .is_err(),
                "{files:?} must be rejected"
            );
        }
        // Generation never regresses when only the .bak manifest
        // (a later generation) is readable.
        let m1 = write_snapshot_set(
            &dir,
            "x",
            "world",
            1,
            &[("a.txt", "gen1")],
            AtomicOptions::default(),
        )
        .unwrap();
        let m2 = write_snapshot_set(
            &dir,
            "x",
            "world",
            1,
            &[("a.txt", "gen2")],
            AtomicOptions::default(),
        )
        .unwrap();
        assert_eq!((m1.generation, m2.generation), (1, 2));
        std::fs::write(dir.join(MANIFEST_NAME), "torn").unwrap();
        let m3 = write_snapshot_set(
            &dir,
            "x",
            "world",
            1,
            &[("a.txt", "gen3")],
            AtomicOptions::default(),
        )
        .unwrap();
        // .bak holds generation 1, main is torn: next is 2, not 1.
        assert_eq!(m3.generation, 2);
        assert!(verify_snapshot(&dir).is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn stale_tmp_cleanup_only_our_files() {
        let dir = temp_dir("tmp");
        std::fs::write(dir.join(".save.txt.tmp-1-2-3"), "x").unwrap();
        std::fs::write(dir.join("keep.txt"), "x").unwrap();
        assert_eq!(cleanup_stale_tmp(&dir, 0), 1);
        assert!(dir.join("keep.txt").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn nbt_disk_and_network_roundtrip_all_tag_ids() {
        let tag = nbt::Tag::compound([
            ("byte", nbt::Tag::Byte(-5)),
            ("short", nbt::Tag::Short(-300)),
            ("int", nbt::Tag::Int(70000)),
            ("long", nbt::Tag::Long(-9_000_000_000)),
            ("float", nbt::Tag::float(1.5)),
            ("double", nbt::Tag::double(-0.0)),
            ("bytes", nbt::Tag::ByteArray(vec![0, 1, 255])),
            ("text", nbt::Tag::string("دنیا")),
            ("list", nbt::Tag::List(vec![nbt::Tag::Int(1), nbt::Tag::Int(2)])),
            ("ints", nbt::Tag::IntArray(vec![3, -4])),
            ("longs", nbt::Tag::LongArray(vec![5, -6])),
            ("nested", nbt::Tag::compound([("x", nbt::Tag::Byte(1))])),
        ]);
        let disk = nbt::write_named("", &tag, nbt::Limits::saved()).unwrap();
        assert_eq!(disk[0], 10);
        let (_, back) = nbt::read_named_exact(&disk, nbt::Limits::saved()).unwrap();
        // -0.0 normalizes to +0.0 on load (Velors/vanilla).
        assert_eq!(back.get("double"), Some(&nbt::Tag::double(0.0)));
        assert_eq!(back.get("text").and_then(nbt::Tag::as_string), Some("دنیا".to_string()));
        let net = nbt::write_network(&tag, nbt::Limits::network()).unwrap();
        let (back, used) = nbt::read_network(&net, nbt::Limits::network()).unwrap();
        assert_eq!(used, net.len());
        assert_eq!(back.get("long").and_then(nbt::Tag::as_i64), Some(-9_000_000_000));
        // Torn / hostile inputs are refused, never partially loaded.
        assert!(nbt::read_named_exact(&disk[..disk.len() - 1], nbt::Limits::saved()).is_err());
        let mut deep = nbt::Tag::Byte(1);
        for _ in 0..600 { deep = nbt::Tag::List(vec![deep]); }
        assert!(nbt::write_named("", &deep, nbt::Limits::saved()).is_err());
        let mixed = nbt::Tag::List(vec![nbt::Tag::Int(1), nbt::Tag::string("x")]);
        assert!(nbt::write_named("", &mixed, nbt::Limits::saved()).is_err());
    }

    #[test]
    fn world_state_and_player_nbt_roundtrip_and_heal() {
        let dir = temp_dir("nbt-state");
        let state = WorldStateRecord {
            level_name: "world".into(), seed: -42, day_time: 18000,
            time_ticks: 123_456, raining: true, rain_time: 600,
            gamerules: vec![
                ("keepinventory".into(), GameRuleScalar::Bool(true)),
                ("randomtickspeed".into(), GameRuleScalar::Int(3)),
            ],
            extra_nbt: vec![("future".into(), nbt::Tag::string("kept"))],
            ..WorldStateRecord::default()
        };
        save_world_state(&dir, &state, AtomicOptions::default()).unwrap();
        save_world_state(&dir, &state, AtomicOptions::default()).unwrap();
        std::fs::write(dir.join(LEVEL_STATE_NAME), b"torn").unwrap();
        let (back, source) = load_world_state(&dir).unwrap().unwrap();
        assert_eq!(source, RecoverySource::Backup);
        assert_eq!(back, state);
        assert_eq!(load_world_state(&dir.join("fresh")).unwrap(), None);

        let mut player = PlayerRecord {
            username: "Zuri".into(),
            uuid_hex: "0123456789abcdef0123456789abcdef".into(),
            position: [1.5, 70.0, -2.5], health: 17.5, xp_total: 99,
            extra: vec![("future-key".into(), "v".into())],
            ..PlayerRecord::default()
        };
        player.inventory[4] = Some(ItemRecord {
            name: "minecraft:diamond_sword".into(), count: 1, damage: 3,
            enchants: vec![("sharpness".into(), 5)],
            custom_name: Some("Excalibur".into()), ..ItemRecord::default()
        });
        let bytes = player.encode_nbt().unwrap();
        let back = PlayerRecord::decode_nbt(&bytes).unwrap();
        assert_eq!(back.username, "Zuri");
        assert_eq!(back.position, player.position);
        assert_eq!(back.inventory[4], player.inventory[4]);
        assert_eq!(back.extra, player.extra);
        assert!(player_nbt_file_name("Zuri", &player.uuid_hex).ends_with(".nbt"));
        let _ = std::fs::remove_dir_all(&dir);
    }
    #[test]
    fn entities_and_block_edits_nbt_roundtrip_and_heal() {
        let item = |name: &str, count: i32| ItemRecord {
            name: name.into(), count, ..ItemRecord::default()
        };
        let villager = VillagerRecord {
            profession: "farmer".into(),
            level: 3,
            xp: 40,
            locked: true,
            bed: Some([1, 64, 2]),
            workstation: Some([3, 64, 4]),
            bell: Some([0, 65, 0]),
            seeds: 12,
            trade_seed: u64::MAX - 7,
            biome: "desert".into(),
            skin_id: 5,
            food_level: 9,
            wheat: 4,
            bone_meal: 2,
            restocks_today: 1,
            last_restock_day: 123,
            offers: vec![TradeOfferRecord {
                level: 1,
                buy: "minecraft:wheat".into(),
                buy_count: 20,
                buy_b: Some("minecraft:emerald".into()),
                buy_b_count: 1,
                sell: "minecraft:bread".into(),
                sell_count: 1,
                enchant: Some(("mending".into(), 1)),
                uses: 2,
                max_uses: 16,
                demand: -3,
            }],
            gossips: vec![
                ("uuid-b".into(), [1, 2, 3, 4, 5]),
                ("uuid-a".into(), [5, 4, 3, 2, 1]),
            ],
        };
        let mut armor = vec![None; 4];
        armor[0] = Some(item("minecraft:iron_helmet", 1));
        let rec = EntityRecord {
            stable_id: "stable-1".into(),
            kind: "minecraft:villager".into(),
            dimension: 2,
            position: [10.5, 70.25, -3.125],
            velocity: [0.1, -0.2, 0.3],
            yaw: 123.456,
            pitch: -12.5,
            head_yaw: 124.0,
            health: 17.5,
            max_health: 20.0,
            baby: true,
            growth: u64::MAX - 1,
            persistent: true,
            natural: true,
            custom_name: Some(String::new()),
            tags: vec!["a,b".into(), "velors:tamed".into()],
            team: Some("red".into()),
            color: 14,
            variant: 3,
            size: 4,
            scale: 1.5,
            sheared: true,
            angry: true,
            sitting: true,
            saddled: true,
            chested: true,
            armored: true,
            charged: true,
            temper: 80,
            move_speed_mult: 1.25,
            jump_strength: 0.9,
            held_item: Some(item("minecraft:emerald", 2)),
            armor,
            held_block: Some("minecraft:grass_block".into()),
            xp_value: 5,
            home: [10.0, 70.0, -3.0],
            owner_uuid: Some("owner-uuid".into()),
            owner_name: Some("Zuri".into()),
            leashed_by_uuid: Some("leash-uuid".into()),
            leashed_by_name: Some("Zuri".into()),
            structure_key: Some("village:0".into()),
            attached_face: 0,
            motive: "kebab".into(),
            displayed_item: Some((
                "minecraft:compass".into(), 2, 5)),
            no_gravity: true,
            conversion_ticks: 42,
            cure_ticks_remaining: 1234,
            weakness_ticks: 99,
            has_nectar: true,
            absorption: 4.25,
            fire_ticks: 12,
            freeze_ticks: 33,
            air_ticks: 250,
            can_pick_up_loot: true,
            villager: Some(villager),
            piglin: Some(PiglinRecord {
                admire_until: 99,
                reach_since: Some(0),
                hit_stop: true,
                ..PiglinRecord::default()
            }),
            extra: vec![
                ("dup".into(), "1".into()),
                ("dup".into(), "2".into()),
            ],
        };
        // Gossips sort on decode (KV parity); normalize first.
        let mut expected = rec.clone();
        expected.villager.as_mut().unwrap().gossips.sort();
        let bytes = encode_entities_nbt(&[rec]).unwrap();
        let (back, errors) = decode_entities_nbt(&bytes).unwrap();
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(back, vec![expected.clone()]);
        // Torn bytes and a newer DataVersion are fatal, not
        // half-loaded; a bad record is skipped + reported.
        assert!(decode_entities_nbt(&bytes[..bytes.len() - 3]).is_err());
        let future = nbt::write_named("", &nbt::Tag::compound([
            ("DataVersion", nbt::Tag::Int(NBT_DATA_VERSION + 1)),
            ("Entities", nbt::Tag::List(Vec::<nbt::Tag>::new())),
        ]), nbt::Limits::saved()).unwrap();
        assert!(decode_entities_nbt(&future).is_err());
        let mixed = nbt::write_named("", &nbt::Tag::compound([
            ("DataVersion", nbt::Tag::Int(NBT_DATA_VERSION)),
            ("Entities", nbt::Tag::List(vec![
                nbt::Tag::compound([("Pos", nbt_doubles(&[0.0; 3]))]),
                expected.to_nbt(),
            ])),
        ]), nbt::Limits::saved()).unwrap();
        let (back, errors) = decode_entities_nbt(&mixed).unwrap();
        assert_eq!(back.len(), 1);
        assert_eq!(errors.len(), 1);

        // Block edits + biomes, sorted byte-stable encoding.
        let edits = vec![
            BlockEdit { dimension: 1, x: 0, y: 32, z: 0,
                runtime_id: 0, name: "minecraft:air".into() },
            BlockEdit { dimension: 0, x: 1, y: 64, z: -2,
                runtime_id: 123, name: "minecraft:stone".into() },
        ];
        let biomes = vec![BiomeOverride {
            dimension: 0, x: 1, y: 64, z: -2, biome: 7,
        }];
        let bytes = encode_block_edits_nbt(&edits, &biomes).unwrap();
        let mut reversed = edits.clone();
        reversed.reverse();
        assert_eq!(
            encode_block_edits_nbt(&reversed, &biomes).unwrap(),
            bytes);
        let (back_e, back_b, errors) =
            decode_block_edits_nbt(&bytes).unwrap();
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(back_b, biomes);
        assert!(back_e.contains(&edits[0])
            && back_e.contains(&edits[1]));

        // Atomic save/load + .bak heal for both files.
        let dir = temp_dir("entities-nbt");
        assert_eq!(load_entities_nbt(&dir).unwrap(), None);
        save_entities_nbt(&dir, &[expected.clone()],
            AtomicOptions::default()).unwrap();
        save_entities_nbt(&dir, &[], AtomicOptions::default())
            .unwrap();
        std::fs::write(dir.join(ENTITIES_NBT_NAME), b"torn")
            .unwrap();
        let ((back, _), source) =
            load_entities_nbt(&dir).unwrap().unwrap();
        assert_eq!(source, RecoverySource::Backup);
        assert_eq!(back, vec![expected]);
        save_block_edits_nbt(&dir, &edits, &biomes,
            AtomicOptions::default()).unwrap();
        let ((back_e, back_b, _), source) =
            load_block_edits_nbt(&dir).unwrap().unwrap();
        assert_eq!(source, RecoverySource::Main);
        assert_eq!(back_e.len(), 2);
        assert_eq!(back_b, biomes);
        // Binary NBT commits inside the manifest snapshot set.
        let entities_bytes =
            encode_entities_nbt(&[]).unwrap();
        let manifest = write_snapshot_set_bytes(
            &dir, "autosave", "world", 42,
            &[(ENTITIES_NBT_NAME, &entities_bytes),
              ("containers.txt", b"gen1".as_slice())],
            AtomicOptions::default()).unwrap();
        assert_eq!(manifest.files.len(), 2);
        // Second identical generation: .bak now matches the
        // manifest, which is what recover_snapshot restores.
        write_snapshot_set_bytes(
            &dir, "autosave", "world", 42,
            &[(ENTITIES_NBT_NAME, &entities_bytes),
              ("containers.txt", b"gen1".as_slice())],
            AtomicOptions::default()).unwrap();
        assert!(verify_snapshot(&dir).is_empty());
        std::fs::write(dir.join(ENTITIES_NBT_NAME), b"gen2-torn")
            .unwrap();
        assert_eq!(verify_snapshot(&dir).len(), 1);
        let (restored, remaining) = recover_snapshot(&dir);
        assert!(restored.iter().any(|n| n == ENTITIES_NBT_NAME),
            "{restored:?}");
        assert!(remaining.is_empty(), "{remaining:?}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn containers_nbt_roundtrip_maximal_and_heal() {
        let mut chest_slots = vec![None; 27];
        chest_slots[0] = Some(ItemRecord {
            name: "minecraft:bundle".into(),
            count: 1,
            bundle: vec![ItemRecord {
                name: "minecraft:diamond".into(),
                count: 3,
                ..ItemRecord::default()
            }],
            ..ItemRecord::default()
        });
        chest_slots[26] = Some(ItemRecord {
            name: "minecraft:apple".into(),
            count: 64,
            meta: 7,
            ..ItemRecord::default()
        });
        let chest = ContainerRecord {
            kind: "Chest".into(),
            dimension: 0,
            x: -3,
            y: 70,
            z: 9,
            slots: chest_slots,
            custom_name: Some("صندوق\tمن\n".into()),
            // Some("") must stay distinct from None (TSV cannot).
            lock: Some(String::new()),
            loot_table: Some(
                "minecraft:chests/village/village_armorer".into()),
            loot_seed: -42,
            loot_filled: true,
            loot_source: Some("records".into()),
            loot_provenance: Some("emitted".into()),
            paired_with: Some([-2, 70, 9]),
            patterns: vec![("stripe_top".into(), u32::MAX)],
            extra: vec![("future".into(), "v,1".into())],
            ..ContainerRecord::default()
        };
        let furnace = ContainerRecord {
            kind: "Furnace".into(),
            dimension: 0,
            x: 5,
            y: 64,
            z: 5,
            slots: vec![None, None, None],
            burn_ticks_left: u32::MAX,
            burn_ticks_total: 1600,
            cook_progress: 199,
            cook_total: 200,
            cook_input: Some("minecraft:raw_iron".into()),
            xp_stored: 1.25,
            brew_ticks_left: 400,
            brew_fuel: 19,
            brew_ingredient: Some("minecraft:nether_wart".into()),
            transfer_cooldown: 8,
            facing: [1, 0, 0],
            sign_lines: ["a".into(), "".into(), "c".into(),
                         "d".into()],
            sign_back_lines: ["w".into(), "x".into(), "y".into(),
                              "z".into()],
            color: 14,
            page: 3,
            book_pages: 12,
            enchant_seed: i64::MIN,
            beacon_primary: 1,
            beacon_secondary: 5,
            beacon_levels: 4,
            disabled_slots: 0b101,
            is_movable: false,
            campfire_timers: [600, 0, u32::MAX, 1],
            last_interacted_slot: Some(5),
            crafting_ticks: -1,
            crafter_triggered: true,
            ..ContainerRecord::default()
        };
        // 0-slot kind + unknown kind verbatim, other dimension.
        let sign = ContainerRecord {
            kind: "FutureKind9000".into(),
            dimension: 2,
            x: 0,
            y: 80,
            z: 0,
            ..ContainerRecord::default()
        };
        let mut ender_slots = vec![None; ENDER_CHEST_SLOTS];
        ender_slots[13] = Some(ItemRecord {
            name: "minecraft:netherite_ingot".into(),
            count: 2,
            ..ItemRecord::default()
        });
        let ender = EnderChestRecord {
            player: "Zuri".into(),
            slots: ender_slots,
        };
        // Encode sorts: chest (-3) < furnace (5) < sign (dim 2).
        let expected = vec![chest.clone(), furnace.clone(),
                            sign.clone()];
        let bytes = encode_containers_nbt(
            &[sign, furnace, chest], &[ender.clone()]).unwrap();
        let mut reversed = expected.clone();
        reversed.reverse();
        assert_eq!(
            encode_containers_nbt(&reversed, &[ender.clone()])
                .unwrap(),
            bytes);
        let (back, back_ender, errors) =
            decode_containers_nbt(&bytes).unwrap();
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(back, expected);
        assert_eq!(back_ender, vec![ender]);

        // Bad + duplicate entries: skipped/reported, last wins;
        // newer DataVersion is fatal.
        let bad_root = nbt::Tag::compound([
            ("DataVersion", nbt::Tag::Int(NBT_DATA_VERSION)),
            ("Containers", nbt::Tag::List(vec![
                expected[0].to_nbt(),
                expected[0].to_nbt(),
                nbt::Tag::compound([(
                    "Kind", nbt::Tag::string("Chest"))]),
            ])),
            ("EnderChests", nbt::Tag::List(vec![
                nbt::Tag::Compound(Default::default()),
            ])),
        ]);
        let bad_bytes = nbt::write_named(
            "", &bad_root, nbt::Limits::saved()).unwrap();
        let (back, back_ender, errors) =
            decode_containers_nbt(&bad_bytes).unwrap();
        assert_eq!(back, vec![expected[0].clone()]);
        assert!(back_ender.is_empty());
        assert_eq!(errors.len(), 3, "{errors:?}");
        let future = nbt::Tag::compound([(
            "DataVersion",
            nbt::Tag::Int(NBT_DATA_VERSION + 1))]);
        assert!(decode_containers_nbt(
            &nbt::write_named("", &future, nbt::Limits::saved())
                .unwrap()).is_err());
        assert!(decode_containers_nbt(b"torn").is_err());

        // Atomic save/load + .bak heal.
        let dir = temp_dir("containers-nbt");
        assert_eq!(load_containers_nbt(&dir).unwrap(), None);
        save_containers_nbt(&dir, &expected, &[],
            AtomicOptions::default()).unwrap();
        save_containers_nbt(&dir, &[], &[],
            AtomicOptions::default()).unwrap();
        std::fs::write(dir.join(CONTAINERS_NBT_NAME), b"torn")
            .unwrap();
        let ((back, _, _), source) =
            load_containers_nbt(&dir).unwrap().unwrap();
        assert_eq!(source, RecoverySource::Backup);
        assert_eq!(back, expected);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn structure_records_nbt_roundtrip_and_heal() {
        let village = StructureRecordSet {
            structure: "village".into(),
            origin: [160, -320],
            village: Some(StructureVillageRecord {
                village_type: "plains".into(),
                centre: [168, 64, -312],
                meeting: Some([168, 65, -312]),
                radius: 48,
                beds: 9,
                workstations: 7,
                pieces: 14,
            }),
            spawns: vec![StructureSpawnRecord {
                key: "village@160,-320:spawn:0".into(),
                kind: "minecraft:villager".into(),
                pos: [165.5, 64.0, -310.25],
                profession: Some("farmer".into()),
                biome_variant: Some("plains".into()),
                color: None,
                home_bed: Some([164, 64, -311]),
                workstation: Some([166, 64, -309]),
                meeting: Some([168, 65, -312]),
                baby: true,
                persistent: true,
                captain: false,
                piece: "village/plains/houses/plains_small_house_1"
                    .into(),
            }],
            pois: vec![
                StructurePoiRecord {
                    key: "k-home".into(),
                    kind: "minecraft:home".into(),
                    pos: [164, 64, -311],
                    block: "minecraft:bed".into(),
                    color: Some("red".into()),
                    piece: "house".into(),
                },
                StructurePoiRecord {
                    key: "k-job".into(),
                    kind: "minecraft:farmer".into(),
                    pos: [166, 64, -309],
                    block: "minecraft:composter".into(),
                    color: None,
                    piece: "farm".into(),
                },
            ],
            loot: vec![StructureLootRecord {
                key: "k-loot".into(),
                pos: [170, 64, -308],
                block: "minecraft:chest".into(),
                loot_table:
                    "minecraft:chests/village/village_armorer"
                        .into(),
                loot_seed: i64::MAX,
                piece: "armorer".into(),
                loot_source: Some("records".into()),
                loot_provenance:
                    Some("migrated_rederived".into()),
            }],
            spawners: vec![StructureSpawnerRecord {
                key: "k-spawner".into(),
                pos: [1, 30, 2],
                mob: "minecraft:zombie".into(),
                spawn_count: 4,
                spawn_range: 4,
                min_spawn_delay: 200,
                max_spawn_delay: 800,
                required_player_range: 16,
                max_nearby_entities: 6,
                piece: "dungeon".into(),
            }],
            trial_spawners: vec![StructureTrialSpawnerRecord {
                key: "k-trial".into(),
                pos: [3, -20, 4],
                category: "small_melee".into(),
                mob: "minecraft:zombie".into(),
                piece: "trial_chambers".into(),
            }],
            vaults: vec![StructureVaultRecord {
                key: "k-vault".into(),
                pos: [5, -20, 6],
                ominous: true,
                facing: "north".into(),
                piece: "trial_chambers".into(),
            }],
            block_entities: vec![StructureBlockEntityRecord {
                key: "k-banner".into(),
                pos: [7, 64, 8],
                kind: "banner".into(),
                color: Some("white".into()),
                piece: "pillager_outpost".into(),
            }],
            waterlogged: vec![[9, 62, 10], [9, 62, 11]],
        };
        let keys = vec![
            "village@160,-320:spawn:0".to_string(),
            "k-loot".to_string(),
            "k-loot".to_string(), // duplicate: de-duplicated
            String::new(),        // empty: dropped (KV parity)
        ];
        let bytes = encode_structure_records_nbt(
            &keys, &[village.clone()]).unwrap();
        let (back_keys, back, errors) =
            decode_structure_records_nbt(&bytes).unwrap();
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(back_keys, vec![
            "k-loot".to_string(),
            "village@160,-320:spawn:0".to_string(),
        ]);
        assert_eq!(back, vec![village.clone()]);

        // Keys-only (direct KV migration) + bad sub-entry
        // skipped and reported, set survives.
        let mut broken = village.clone();
        broken.spawns.push(StructureSpawnRecord {
            kind: String::new(), // missing kind: dropped
            pos: [0.0, 64.0, 0.0],
            ..Default::default()
        });
        let bytes = encode_structure_records_nbt(
            &keys, &[broken]).unwrap();
        let (_, back, errors) =
            decode_structure_records_nbt(&bytes).unwrap();
        assert_eq!(back, vec![village.clone()]);
        assert_eq!(errors.len(), 1, "{errors:?}");
        let (back_keys, back, errors) = decode_structure_records_nbt(
            &encode_structure_records_nbt(&keys, &[]).unwrap())
            .unwrap();
        assert_eq!(back_keys.len(), 2);
        assert!(back.is_empty() && errors.is_empty());
        assert!(decode_structure_records_nbt(b"torn").is_err());

        // Atomic save/load + .bak heal.
        let dir = temp_dir("structure-records-nbt");
        assert_eq!(load_structure_records_nbt(&dir).unwrap(), None);
        save_structure_records_nbt(&dir, &keys, &[village.clone()],
            AtomicOptions::default()).unwrap();
        save_structure_records_nbt(&dir, &[], &[],
            AtomicOptions::default()).unwrap();
        std::fs::write(
            dir.join(STRUCTURE_RECORDS_NBT_NAME), b"torn").unwrap();
        let ((back_keys, back, _), source) =
            load_structure_records_nbt(&dir).unwrap().unwrap();
        assert_eq!(source, RecoverySource::Backup);
        assert_eq!(back_keys.len(), 2);
        assert_eq!(back, vec![village]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn trial_vault_state_nbt_round_trip_and_refusals() {
        // Mid-cooldown ominous spawner + mid-eject ominous
        // vault: every runtime field, stable identities only.
        let trial = TrialSpawnerStateRecord {
            key: "trial_chambers@0,0/trial_spawner/3,-20,4".into(),
            pos: [3, -20, 4],
            category: "small_melee".into(),
            mob: "minecraft:cave_spider".into(),
            phase: TRIAL_PHASE_COOLDOWN,
            ominous: true,
            detected_players: vec![
                "0123456789abcdef0123456789abcdef".into(),
                "Zuri".into(),
            ],
            current_mob_ids: vec!["mob-stable-1".into()],
            total_spawned: 9,
            peak_players: 2,
            next_spawn_tick: 12_345,
            eject_at_tick: 12_400,
            cooldown_ends_tick: 48_000,
            next_item_spawner_tick: 12_500,
            key_roll: Some(true),
            extra: Vec::new(),
        };
        // Unknown phase/category survive verbatim.
        let odd = TrialSpawnerStateRecord {
            key: "k-odd".into(),
            pos: [0, 0, 0],
            category: "future_category".into(),
            mob: "minecraft:zombie".into(),
            phase: 99,
            key_roll: Some(false),
            ..Default::default()
        };
        let vault = VaultStateRecord {
            key: "trial_chambers@0,0/vault/5,-20,6".into(),
            pos: [5, -20, 6],
            ominous: true,
            unlocked_by: vec![
                "0123456789abcdef0123456789abcdef".into(),
                "Zuri".into(),
            ],
            eject_queue: vec![
                RolledLootRecord {
                    item: "minecraft:ominous_trial_key".into(),
                    count: 1,
                    meta: 0,
                    flags: 0,
                    ench_levels: [0, 0],
                    damage_permille: None,
                    map_target: None,
                    map_destination: None,
                },
                // Intent stack: ench levels + set_damage +
                // unresolved exploration map all survive.
                RolledLootRecord {
                    item: "minecraft:shield".into(),
                    count: 1,
                    meta: 0,
                    flags: 2 | 8 | 4,
                    ench_levels: [5, 15],
                    damage_permille: Some(750),
                    map_target: Some("buried_treasure".into()),
                    map_destination: None,
                },
                RolledLootRecord {
                    item: "minecraft:filled_map".into(),
                    count: 1,
                    meta: 3,
                    flags: 4,
                    ench_levels: [0, 0],
                    damage_permille: None,
                    map_target: Some("buried_treasure".into()),
                    map_destination: Some([128, -256]),
                },
            ],
            next_eject_tick: 12_420,
            extra: Vec::new(),
        };
        // Sorted by key on encode; input order irrelevant.
        let bytes = encode_trial_vault_state_nbt(
            &[trial.clone(), odd.clone()],
            std::slice::from_ref(&vault)).unwrap();
        assert_eq!(bytes, encode_trial_vault_state_nbt(
            &[odd.clone(), trial.clone()],
            std::slice::from_ref(&vault)).unwrap());
        let (trials, vaults, errors) =
            decode_trial_vault_state_nbt(&bytes).unwrap();
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(trials, vec![odd.clone(), trial.clone()]);
        assert_eq!(vaults, vec![vault.clone()]);

        // Empty store round-trips; absent lists are an Err,
        // never a silent empty store.
        let (t, v, e) = decode_trial_vault_state_nbt(
            &encode_trial_vault_state_nbt(&[], &[]).unwrap())
            .unwrap();
        assert!(t.is_empty() && v.is_empty() && e.is_empty());
        let root_only = nbt::write_named(
            "", &nbt::Tag::compound([
                ("DataVersion", nbt::Tag::Int(NBT_DATA_VERSION)),
            ]), nbt::Limits::saved()).unwrap();
        assert!(decode_trial_vault_state_nbt(&root_only).is_err());
        assert!(decode_trial_vault_state_nbt(b"torn").is_err());

        // Bad entries skipped + reported, set survives;
        // duplicate key keeps last + reported; a bad eject
        // stack is reported, not silently dropped.
        let mut bad_vault = vault.clone();
        bad_vault.eject_queue.push(RolledLootRecord {
            item: String::new(), count: 1,
            ..Default::default()
        });
        let mut dup = trial.clone();
        dup.phase = TRIAL_PHASE_ACTIVE;
        let bytes = encode_trial_vault_state_nbt(
            &[TrialSpawnerStateRecord {
                key: String::new(),
                mob: "minecraft:zombie".into(),
                ..Default::default()
            }, trial.clone(), dup.clone()],
            &[bad_vault]).unwrap();
        let (trials, vaults, errors) =
            decode_trial_vault_state_nbt(&bytes).unwrap();
        assert_eq!(trials, vec![dup]);
        assert_eq!(vaults[0].eject_queue.len(), 3);
        assert_eq!(errors.len(), 3, "{errors:?}");

        // Vault memory cap: newest 128 win on both sides.
        let mut many = vault.clone();
        many.unlocked_by = (0..130)
            .map(|i| format!("player-{i}")).collect();
        let (_, vaults, errors) = decode_trial_vault_state_nbt(
            &encode_trial_vault_state_nbt(&[], &[many]).unwrap())
            .unwrap();
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(vaults[0].unlocked_by.len(),
            VAULT_MAX_REMEMBERED);
        assert_eq!(vaults[0].unlocked_by[0], "player-2");
        assert_eq!(vaults[0].unlocked_by[127], "player-129");

        // Newer DataVersion: root and per-entry both refuse.
        for root in [
            nbt::Tag::compound([
                ("DataVersion",
                 nbt::Tag::Int(NBT_DATA_VERSION + 1)),
                ("TrialSpawners",
                 nbt::Tag::List(Vec::<nbt::Tag>::new())),
                ("Vaults",
                 nbt::Tag::List(Vec::<nbt::Tag>::new())),
            ]),
            nbt::Tag::compound([
                ("DataVersion", nbt::Tag::Int(NBT_DATA_VERSION)),
                ("TrialSpawners", nbt::Tag::List(vec![
                    nbt::Tag::compound([
                        ("DataVersion",
                         nbt::Tag::Int(NBT_DATA_VERSION + 1)),
                        ("Key", nbt::Tag::string("k")),
                        ("Mob",
                         nbt::Tag::string("minecraft:zombie")),
                        ("Pos", nbt::Tag::IntArray(vec![0, 0, 0])),
                    ]),
                ])),
                ("Vaults",
                 nbt::Tag::List(Vec::<nbt::Tag>::new())),
            ]),
        ] {
            let bytes = nbt::write_named(
                "", &root, nbt::Limits::saved()).unwrap();
            let err = decode_trial_vault_state_nbt(&bytes)
                .unwrap_err();
            assert!(is_save_version_refused(&err), "{err}");
        }

        // Unknown future tag survives via extra, known
        // fields still win on re-emit.
        let mut future = vault.clone();
        future.extra.push((
            format!("{NBT_EXTRA_PREFIX}{}",
                hex_encode(b"FutureField")),
            hex_encode(&nbt::write_named(
                "", &nbt::Tag::Int(7),
                nbt::Limits::saved()).unwrap()),
        ));
        let (_, vaults, _) = decode_trial_vault_state_nbt(
            &encode_trial_vault_state_nbt(&[], &[future.clone()])
                .unwrap()).unwrap();
        assert_eq!(vaults, vec![future]);

        // Atomic save/load + .bak heal.
        let dir = temp_dir("trial-vault-state-nbt");
        assert_eq!(load_trial_vault_state_nbt(&dir).unwrap(),
            None);
        save_trial_vault_state_nbt(&dir,
            std::slice::from_ref(&trial),
            std::slice::from_ref(&vault),
            AtomicOptions::default()).unwrap();
        save_trial_vault_state_nbt(&dir, &[], &[],
            AtomicOptions::default()).unwrap();
        std::fs::write(
            dir.join(TRIAL_VAULT_STATE_NBT_NAME), b"torn")
            .unwrap();
        let ((trials, vaults, _), source) =
            load_trial_vault_state_nbt(&dir).unwrap().unwrap();
        assert_eq!(source, RecoverySource::Backup);
        assert_eq!(trials, vec![trial]);
        assert_eq!(vaults, vec![vault]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn scoreboard_nbt_round_trip_and_refusals() {
        let board = ScoreboardRecord {
            objectives: vec![
                ObjectiveRecord {
                    name: "coins".into(),
                    criteria: "dummy".into(),
                    display: "Coins §6".into(),
                    extra: Vec::new(),
                },
                ObjectiveRecord {
                    name: "warp".into(),
                    criteria: "trigger".into(),
                    display: "warp".into(),
                    extra: Vec::new(),
                },
                // Unknown criteria survives verbatim.
                ObjectiveRecord {
                    name: "future".into(),
                    criteria: "future_criteria".into(),
                    display: "Future".into(),
                    extra: Vec::new(),
                },
            ],
            scores: vec![
                ScoreRecord {
                    objective: "coins".into(),
                    holder: "Zuri".into(),
                    value: i32::MIN,
                    extra: Vec::new(),
                },
                // Fake holder, extreme value.
                ScoreRecord {
                    objective: "coins".into(),
                    holder: "#bank".into(),
                    value: i32::MAX,
                    extra: Vec::new(),
                },
                ScoreRecord {
                    objective: "warp".into(),
                    holder: "Zuri".into(),
                    value: 3,
                    extra: Vec::new(),
                },
            ],
            display: vec![
                ScoreDisplayRecord {
                    slot: "sidebar".into(),
                    objective: "coins".into(),
                    sort_order: SCORE_SORT_DESCENDING,
                    extra: Vec::new(),
                },
                ScoreDisplayRecord {
                    slot: "belowname".into(),
                    objective: "warp".into(),
                    sort_order: SCORE_SORT_ASCENDING,
                    extra: Vec::new(),
                },
            ],
            teams: vec![TeamRecord {
                name: "red".into(),
                display: "Red Team".into(),
                members: vec!["Zuri".into(), "Alex".into()],
                prefix: "[R] ".into(),
                suffix: "!".into(),
                color: "red".into(),
                friendly_fire: true,
                extra: Vec::new(),
            }],
            trigger_enabled: vec![TriggerEnableRecord {
                objective: "warp".into(),
                holder: "Zuri".into(),
                extra: Vec::new(),
            }],
            extra: Vec::new(),
        };
        // Sorted on encode; shuffled input, same bytes.
        let bytes = encode_scoreboard_nbt(&board).unwrap();
        let mut shuffled = board.clone();
        shuffled.objectives.reverse();
        shuffled.scores.reverse();
        shuffled.display.reverse();
        assert_eq!(bytes,
            encode_scoreboard_nbt(&shuffled).unwrap());
        let (decoded, errors) =
            decode_scoreboard_nbt(&bytes).unwrap();
        assert!(errors.is_empty(), "{errors:?}");
        let mut expected = board.clone();
        expected.objectives.sort_by(|a, b| a.name.cmp(&b.name));
        expected.scores.sort_by(|a, b| {
            (&a.objective, &a.holder)
                .cmp(&(&b.objective, &b.holder))
        });
        expected.display.sort_by(|a, b| a.slot.cmp(&b.slot));
        assert_eq!(decoded, expected);

        // Empty board round-trips; absent lists are an Err,
        // never a silent empty board; torn bytes Err.
        let (empty, errors) = decode_scoreboard_nbt(
            &encode_scoreboard_nbt(&ScoreboardRecord::default())
                .unwrap()).unwrap();
        assert_eq!(empty, ScoreboardRecord::default());
        assert!(errors.is_empty());
        let root_only = nbt::write_named(
            "", &nbt::Tag::compound([
                ("DataVersion", nbt::Tag::Int(NBT_DATA_VERSION)),
            ]), nbt::Limits::saved()).unwrap();
        assert!(decode_scoreboard_nbt(&root_only).is_err());
        assert!(decode_scoreboard_nbt(b"torn").is_err());

        // Bad entries skipped + reported; duplicates last
        // wins + reported; orphans kept + reported.
        let mut messy = board.clone();
        messy.objectives.push(ObjectiveRecord::default());
        let mut dup = board.scores[0].clone();
        dup.value = 42;
        messy.scores.push(dup);
        messy.scores.push(ScoreRecord {
            objective: "ghost".into(),
            holder: "Zuri".into(),
            value: 1,
            extra: Vec::new(),
        });
        messy.trigger_enabled.push(TriggerEnableRecord {
            objective: "coins".into(),
            holder: "Alex".into(),
            extra: Vec::new(),
        });
        let (decoded, errors) = decode_scoreboard_nbt(
            &encode_scoreboard_nbt(&messy).unwrap()).unwrap();
        assert_eq!(decoded.objectives.len(), 3);
        assert!(decoded.scores.iter().any(
            |s| s.holder == "Zuri" && s.objective == "coins"
                && s.value == 42));
        assert!(decoded.scores.iter().any(
            |s| s.objective == "ghost"));
        assert_eq!(decoded.trigger_enabled.len(), 2);
        // bad objective + duplicate score + ghost orphan +
        // non-trigger trigger.
        assert_eq!(errors.len(), 4, "{errors:?}");

        // Newer DataVersion: root and per-entry both refuse.
        let empty_lists = |version: i32| {
            nbt::Tag::compound([
                ("DataVersion", nbt::Tag::Int(version)),
                ("Objectives",
                 nbt::Tag::List(Vec::<nbt::Tag>::new())),
                ("Scores",
                 nbt::Tag::List(Vec::<nbt::Tag>::new())),
                ("Display",
                 nbt::Tag::List(Vec::<nbt::Tag>::new())),
                ("Teams",
                 nbt::Tag::List(Vec::<nbt::Tag>::new())),
                ("TriggerEnabled",
                 nbt::Tag::List(Vec::<nbt::Tag>::new())),
            ])
        };
        for root in [
            empty_lists(NBT_DATA_VERSION + 1),
            nbt::Tag::compound([
                ("DataVersion", nbt::Tag::Int(NBT_DATA_VERSION)),
                ("Objectives", nbt::Tag::List(vec![
                    nbt::Tag::compound([
                        ("DataVersion",
                         nbt::Tag::Int(NBT_DATA_VERSION + 1)),
                        ("Name", nbt::Tag::string("coins")),
                    ]),
                ])),
                ("Scores",
                 nbt::Tag::List(Vec::<nbt::Tag>::new())),
                ("Display",
                 nbt::Tag::List(Vec::<nbt::Tag>::new())),
                ("Teams",
                 nbt::Tag::List(Vec::<nbt::Tag>::new())),
                ("TriggerEnabled",
                 nbt::Tag::List(Vec::<nbt::Tag>::new())),
            ]),
        ] {
            let bytes = nbt::write_named(
                "", &root, nbt::Limits::saved()).unwrap();
            let err = decode_scoreboard_nbt(&bytes).unwrap_err();
            assert!(is_save_version_refused(&err), "{err}");
        }

        // Unknown future tag on an entry and on the root
        // survives via extra.
        let mut future = board.clone();
        future.teams[0].extra.push((
            format!("{NBT_EXTRA_PREFIX}{}",
                hex_encode(b"CollisionRule")),
            hex_encode(&nbt::write_named(
                "", &nbt::Tag::string("never"),
                nbt::Limits::saved()).unwrap()),
        ));
        future.extra.push((
            format!("{NBT_EXTRA_PREFIX}{}",
                hex_encode(b"FutureRoot")),
            hex_encode(&nbt::write_named(
                "", &nbt::Tag::Int(7),
                nbt::Limits::saved()).unwrap()),
        ));
        let (decoded, errors) = decode_scoreboard_nbt(
            &encode_scoreboard_nbt(&future).unwrap()).unwrap();
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(decoded.teams, future.teams);
        assert_eq!(decoded.extra, future.extra);

        // Atomic save/load + .bak heal; a newer save on disk
        // refuses both load and overwrite, bytes untouched.
        let dir = temp_dir("scoreboard-nbt");
        assert_eq!(load_scoreboard_nbt(&dir).unwrap(), None);
        save_scoreboard_nbt(&dir, &board,
            AtomicOptions::default()).unwrap();
        save_scoreboard_nbt(&dir, &ScoreboardRecord::default(),
            AtomicOptions::default()).unwrap();
        std::fs::write(dir.join(SCOREBOARD_NBT_NAME), b"torn")
            .unwrap();
        let ((healed, _), source) =
            load_scoreboard_nbt(&dir).unwrap().unwrap();
        assert_eq!(source, RecoverySource::Backup);
        assert_eq!(healed.objectives.len(), 3);
        let newer = nbt::write_named(
            "", &empty_lists(NBT_DATA_VERSION + 1),
            nbt::Limits::saved()).unwrap();
        std::fs::write(dir.join(SCOREBOARD_NBT_NAME), &newer)
            .unwrap();
        let err = load_scoreboard_nbt(&dir).unwrap_err();
        assert!(is_save_version_refused(&err), "{err}");
        assert!(save_scoreboard_nbt(&dir, &board,
            AtomicOptions::default()).is_err());
        assert_eq!(
            std::fs::read(dir.join(SCOREBOARD_NBT_NAME)).unwrap(),
            newer);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn save_version_axes_refuse_newer_without_touching_bytes() {
        assert_eq!(FORMAT_VERSION, 6);
        // KV envelope axis: v6 with valid CRC refused before
        // kind/crc; unparseable version is malformed, not legacy.
        // v2 (pre-patterns/nbt), v3 (pre-bundle-selected/
        // stew/shulker) and v4 (pre-entity-state) envelopes
        // still load.
        let v2 = wrap_envelope("player", "version=2\nusername=Zuri\n")
            .replacen("v6", "v2", 1);
        assert!(PlayerRecord::decode(&v2).is_ok());
        let v3 = wrap_envelope("player", "version=3\nusername=Zuri\n")
            .replacen("v6", "v3", 1);
        assert!(PlayerRecord::decode(&v3).is_ok());
        let future = wrap_envelope("player", "version=6\nusername=Zuri\n")
            .replacen("v6", "v7", 1);
        let err = PlayerRecord::decode(&future).unwrap_err();
        assert!(is_save_version_refused(&err), "{err}");
        assert!(err.contains('7') && err.contains('6'), "{err}");
        let bad = wrap_envelope("player", "version=6\nusername=Zuri\n")
            .replacen("v6", "vx", 1);
        assert!(is_save_version_refused(
            &PlayerRecord::decode(&bad).unwrap_err()));
        // Payload axis: envelope v6, payload version=7; and a
        // duplicate hiding behind version=6.
        for payload in [
            "version=7\nusername=Zuri\n",
            "version=7\nversion=6\nusername=Zuri\n",
            "username=Zuri\n",
        ] {
            let text = wrap_envelope("player", payload);
            assert!(is_save_version_refused(
                &PlayerRecord::decode(&text).unwrap_err()),
                "{payload:?}");
        }
        // Legacy headerless v1..v6 still load; v7 refuses.
        for v in [1, 2, 3, 4, 5, 6] {
            assert!(PlayerRecord::decode(
                &format!("version={v}\nusername=Zuri\n")).is_ok());
        }
        assert!(is_save_version_refused(&PlayerRecord::decode(
            "version=7\nusername=Zuri\n").unwrap_err()));
        // Entities / block-edits / manifest payload axes.
        assert!(is_save_version_refused(&decode_entities(
            &wrap_envelope("entities", "version=7\ncount=0\n"))
            .unwrap_err()));
        assert!(is_save_version_refused(&decode_block_edits(
            &wrap_envelope("block-edits", "version=7\n"))
            .unwrap_err()));
        let manifest = {
            let (payload, _) = unwrap_envelope(
                &SnapshotManifest {
                    generation: 1, ..Default::default()
                }.encode()).unwrap();
            wrap_envelope("snapshot-manifest",
                &payload.replace("version=6", "version=7"))
        };
        assert!(is_save_version_refused(
            &SnapshotManifest::decode(&manifest).unwrap_err()));
        // Manifest with no version= is malformed.
        assert!(SnapshotManifest::decode(&wrap_envelope(
            "snapshot-manifest", "generation=1\n")).is_err());
    }

    #[test]
    fn nbt_data_version_strict_and_entry_fatal() {
        assert_eq!(NBT_DATA_VERSION, 6);
        let root = |dv: nbt::Tag| nbt::write_named(
            "", &nbt::Tag::compound([
                ("DataVersion", dv),
                ("Containers", nbt::Tag::List(Vec::<nbt::Tag>::new())),
                ("EnderChests", nbt::Tag::List(Vec::<nbt::Tag>::new())),
            ]), nbt::Limits::saved()).unwrap();
        // Absent = 0 and 1..=6 load (no migration on read).
        for v in [1, 2, 3, 4, 5, 6] {
            assert!(decode_containers_nbt(&root(
                nbt::Tag::Int(v))).is_ok());
        }
        for dv in [
            nbt::Tag::Int(7),
            nbt::Tag::Int(-1),
            nbt::Tag::string("5"),
            nbt::Tag::Long(3),
            nbt::Tag::double(1.5),
            nbt::Tag::Byte(1),
        ] {
            let err = decode_containers_nbt(&root(dv)).unwrap_err();
            assert!(is_save_version_refused(&err), "{err}");
        }
        // Entry-level newer version is fatal, not a skipped
        // entry that re-save would silently drop.
        let mut entry = ContainerRecord {
            kind: "Chest".into(), ..Default::default()
        }.to_nbt();
        if let nbt::Tag::Compound(map) = &mut entry {
            map.insert("DataVersion".into(),
                nbt::Tag::Int(NBT_DATA_VERSION + 1));
        }
        let bytes = nbt::write_named("", &nbt::Tag::compound([
            ("DataVersion", nbt::Tag::Int(NBT_DATA_VERSION)),
            ("Containers", nbt::Tag::List(vec![entry])),
            ("EnderChests", nbt::Tag::List(Vec::<nbt::Tag>::new())),
        ]), nbt::Limits::saved()).unwrap();
        assert!(is_save_version_refused(
            &decode_containers_nbt(&bytes).unwrap_err()));
    }

    #[test]
    fn newer_main_never_rolls_back_to_bak_or_kv() {
        let dir = temp_dir("version-rollback");
        let rec = PlayerRecord {
            username: "Zuri".into(), ..Default::default()
        };
        save_player_format(&dir, &rec, AtomicOptions::default(),
            PersistenceFormat::Both).unwrap();
        save_player_format(&dir, &rec, AtomicOptions::default(),
            PersistenceFormat::Both).unwrap();
        // Newer NBT main + older valid .bak and KV copy.
        let nbt_path = dir.join(
            player_nbt_file_name("Zuri", ""));
        let future = nbt::write_named("", &nbt::Tag::compound([
            ("DataVersion",
                nbt::Tag::Int(NBT_DATA_VERSION + 1)),
            ("username", nbt::Tag::string("Zuri")),
        ]), nbt::Limits::saved()).unwrap();
        std::fs::write(&nbt_path, &future).unwrap();
        let err = load_player_format(&dir, "Zuri", "",
            PersistenceFormat::Both).unwrap_err();
        assert!(is_save_version_refused(&err), "{err}");
        // Bytes untouched: no heal, no rollback.
        assert_eq!(std::fs::read(&nbt_path).unwrap(), future);
        // Save-overwrite guard: neither representation writes.
        assert!(save_player_format(&dir, &rec,
            AtomicOptions::default(), PersistenceFormat::Both)
            .is_err());
        assert_eq!(std::fs::read(&nbt_path).unwrap(), future);
        // Torn main + newer .bak also refuses.
        std::fs::write(&nbt_path, b"torn").unwrap();
        std::fs::write(backup_path(&nbt_path), &future).unwrap();
        let err = load_player_nbt(&dir, "Zuri", "").unwrap_err();
        assert!(is_save_version_refused(&err), "{err}");
        assert_eq!(std::fs::read(&nbt_path).unwrap(), b"torn");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn snapshot_set_refuses_newer_member_and_manifest() {
        let dir = temp_dir("snapshot-version");
        write_snapshot_set(&dir, "test", "world", 7,
            &[("entities.txt", "old")],
            AtomicOptions::default()).unwrap();
        // Newer member file appears (e.g. written by a newer
        // binary); a snapshot save must not overwrite it.
        let future = wrap_envelope("entities", "version=7\n")
            .replacen("v6", "v7", 1);
        std::fs::write(dir.join("entities.txt"), &future).unwrap();
        assert!(write_snapshot_set(&dir, "test", "world", 7,
            &[("entities.txt", "new")],
            AtomicOptions::default()).is_err());
        assert_eq!(
            std::fs::read_to_string(dir.join("entities.txt"))
                .unwrap(),
            future);
        // Recover must not restore the older .bak over it.
        let (restored, problems) = recover_snapshot(&dir);
        assert!(!restored.contains(&"entities.txt".to_string()));
        assert!(!problems.is_empty());
        assert_eq!(
            std::fs::read_to_string(dir.join("entities.txt"))
                .unwrap(),
            future);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn loot_provenance_and_unknown_nbt_keys_roundtrip() {
        // Absent provenance = pre-step-0, distinct from stamped.
        let legacy = ContainerRecord::from_nbt(
            &nbt::Tag::compound([
                ("Kind", nbt::Tag::string("Chest")),
                ("Pos", nbt::Tag::IntArray(vec![0, 64, 0])),
                ("LootTable",
                    nbt::Tag::string("village")),
            ])).unwrap();
        assert_eq!(legacy.loot_source, None);
        assert_eq!(legacy.loot_provenance, None);
        // Unknown source/provenance values survive verbatim,
        // as do unknown top-level NBT keys (player/entity/
        // container), without overriding known fields.
        let mut rec = legacy.clone();
        rec.loot_source = Some("future-path".into());
        rec.loot_provenance = Some("ambiguous_left_generic".into());
        let mut tag = rec.to_nbt();
        if let nbt::Tag::Compound(map) = &mut tag {
            map.insert("FutureField".into(),
                nbt::Tag::Long(-9));
        }
        let back = ContainerRecord::from_nbt(&tag).unwrap();
        assert_eq!(back.loot_source.as_deref(),
            Some("future-path"));
        assert_eq!(back.loot_provenance.as_deref(),
            Some("ambiguous_left_generic"));
        let re = back.to_nbt();
        assert_eq!(re.get("FutureField"),
            Some(&nbt::Tag::Long(-9)));
        assert_eq!(ContainerRecord::from_nbt(&re).unwrap(), back);

        let player = PlayerRecord {
            username: "Zuri".into(), ..Default::default()
        };
        let mut tag = player.to_nbt();
        if let nbt::Tag::Compound(map) = &mut tag {
            map.insert("FutureField".into(),
                nbt::Tag::string("kept"));
        }
        let back = PlayerRecord::from_nbt(&tag).unwrap();
        assert_eq!(back.to_nbt().get("FutureField"),
            Some(&nbt::Tag::string("kept")));
        // And through the KV form's extra round-trip.
        let kv_back = PlayerRecord::decode(&back.encode()).unwrap();
        assert_eq!(kv_back.to_nbt().get("FutureField"),
            Some(&nbt::Tag::string("kept")));
    }

    #[test]
    fn item_patterns_and_raw_nbt_roundtrip_kv_and_nbt() {
        // Non-UTF8 raw bytes, namespaced pattern ids, full
        // u32 dye range, and a bundle child carrying its own
        // patterns/nbt.
        let child = ItemRecord {
            name: "minecraft:white_banner".into(),
            count: 1,
            patterns: vec![
                ("minecraft:stripe_top".into(), 14),
                ("creeper".into(), u32::MAX),
            ],
            nbt: Some(vec![0x0a, 0x00, 0xff, 0xfe, 0x00]),
            ..ItemRecord::default()
        };
        let item = ItemRecord {
            name: "minecraft:bundle".into(),
            count: 1,
            custom_name: Some("هویت |,;=%".into()),
            patterns: vec![("border".into(), 0)],
            nbt: Some(vec![0x01, 0x80, 0x7f]),
            bundle: vec![child],
            ..ItemRecord::default()
        };
        // Item-level KV codec (fields 8/9, child inside the
        // escaped bundle field).
        assert_eq!(
            ItemRecord::decode(&item.encode()).unwrap(),
            item
        );
        // Player KV + NBT forms carry it on the item.
        let mut rec = PlayerRecord {
            username: "Zuri".into(),
            ..PlayerRecord::default()
        };
        rec.inventory[0] = Some(item.clone());
        assert_eq!(
            PlayerRecord::decode(&rec.encode()).unwrap(),
            rec
        );
        let back =
            PlayerRecord::decode_nbt(&rec.encode_nbt().unwrap())
                .unwrap();
        assert_eq!(back.inventory[0], Some(item.clone()));
        // Container NBT mirror (slots_to_nbt path).
        let chest = ContainerRecord {
            kind: "Chest".into(),
            slots: vec![Some(item.clone())],
            ..ContainerRecord::default()
        };
        let bytes =
            encode_containers_nbt(&[chest.clone()], &[]).unwrap();
        let (containers, _, errors) =
            decode_containers_nbt(&bytes).unwrap();
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(containers, vec![chest]);
        // Legacy 6-field and 7-field KV records decode with
        // empty patterns / no raw NBT.
        for legacy in [
            "minecraft:dirt|64|0|0||",
            "minecraft:dirt|64|0|0|||",
        ] {
            let back = ItemRecord::decode(legacy).unwrap();
            assert!(back.patterns.is_empty(), "{legacy}");
            assert_eq!(back.nbt, None, "{legacy}");
        }
        // Pre-v3 NBT compound (no identity tags) likewise.
        let legacy_tag = nbt::Tag::compound([
            ("id", nbt::Tag::string("minecraft:dirt")),
            ("Count", nbt::Tag::Int(64)),
        ]);
        let back = item_from_nbt(&legacy_tag).unwrap();
        assert!(back.patterns.is_empty());
        assert_eq!(back.nbt, None);
        // Empty raw NBT normalises to None in both forms,
        // never Some(vec![]).
        let empty = ItemRecord {
            name: "minecraft:stone".into(),
            count: 1,
            nbt: Some(Vec::new()),
            ..ItemRecord::default()
        };
        assert_eq!(
            ItemRecord::decode(&empty.encode()).unwrap().nbt,
            None
        );
        assert_eq!(item_from_nbt(&item_to_nbt(&empty))
            .unwrap().nbt, None);
        // Malformed identity fields are field-level
        // tolerance, not a whole-record drop: bad pattern
        // entries skip, bad hex / wrong-typed tags are None.
        let back = ItemRecord::decode(
            "minecraft:banner|1|0|0||||stripe_top:14,broken,\
             :3,creeper:xyz|zz",
        )
        .unwrap();
        assert_eq!(
            back.patterns,
            vec![("stripe_top".to_string(), 14)]
        );
        assert_eq!(back.nbt, None);
        let back = ItemRecord::decode(
            "minecraft:banner|1|0|0|||||abc",
        )
        .unwrap();
        assert_eq!(back.nbt, None);
        let mut tag = item_to_nbt(&item);
        if let nbt::Tag::Compound(map) = &mut tag {
            map.insert(
                "velors:rawNbt".into(),
                nbt::Tag::string("not-bytes"),
            );
            map.insert(
                "velors:patterns".into(),
                nbt::Tag::List(vec![
                    nbt::Tag::compound([
                        ("id", nbt::Tag::string("")),
                        ("dye", nbt::Tag::Long(1)),
                    ]),
                    nbt::Tag::compound([
                        ("id", nbt::Tag::string("cross")),
                        ("dye", nbt::Tag::Long(-5)),
                    ]),
                ]),
            );
        }
        let back = item_from_nbt(&tag).unwrap();
        assert_eq!(back.nbt, None);
        assert_eq!(
            back.patterns,
            vec![("cross".to_string(), 0)]
        );
    }

    #[test]
    fn item_bundle_selected_stew_shulker_roundtrip_kv_and_nbt() {
        // Bundle with a selection, stew with its flower,
        // and a slot-exact shulker whose child is itself a
        // selected bundle carrying a stew: every carrier
        // (item KV, player KV/NBT, container NBT) must
        // round-trip all three, holes included.
        let plain = |name: &str, count: i32| ItemRecord {
            name: name.into(), count, ..ItemRecord::default()
        };
        let stew = ItemRecord {
            name: "minecraft:suspicious_stew".into(),
            count: 1,
            stew_flower: Some("minecraft:wither_rose".into()),
            ..ItemRecord::default()
        };
        let inner_bundle = ItemRecord {
            name: "minecraft:bundle".into(),
            count: 1,
            bundle: vec![plain("minecraft:emerald", 3), stew],
            bundle_selected: Some(1),
            ..ItemRecord::default()
        };
        let mut shulker_slots = vec![None; SHULKER_SLOTS];
        shulker_slots[0] = Some(plain("minecraft:dirt", 64));
        shulker_slots[13] = Some(inner_bundle);
        shulker_slots[26] = Some(plain("minecraft:diamond", 2));
        let box_item = ItemRecord {
            name: "minecraft:red_shulker_box".into(),
            count: 1,
            custom_name: Some("جعبه |,;=%".into()),
            shulker: shulker_slots,
            ..ItemRecord::default()
        };
        let bundle = ItemRecord {
            name: "minecraft:bundle".into(),
            count: 1,
            bundle: vec![plain("minecraft:stone", 1), box_item.clone()],
            bundle_selected: Some(1),
            ..ItemRecord::default()
        };
        for item in [&bundle, &box_item] {
            assert_eq!(
                ItemRecord::decode(&item.encode()).unwrap(),
                *item
            );
            assert_eq!(
                item_from_nbt(&item_to_nbt(item)).unwrap(),
                *item
            );
        }
        let mut rec = PlayerRecord {
            username: "Zuri".into(),
            ..PlayerRecord::default()
        };
        rec.inventory[0] = Some(bundle.clone());
        rec.inventory[1] = Some(box_item.clone());
        assert_eq!(
            PlayerRecord::decode(&rec.encode()).unwrap(),
            rec
        );
        let back =
            PlayerRecord::decode_nbt(&rec.encode_nbt().unwrap())
                .unwrap();
        assert_eq!(back.inventory[0], Some(bundle.clone()));
        assert_eq!(back.inventory[1], Some(box_item.clone()));
        let chest = ContainerRecord {
            kind: "Chest".into(),
            slots: vec![Some(box_item.clone())],
            ..ContainerRecord::default()
        };
        let bytes =
            encode_containers_nbt(&[chest.clone()], &[]).unwrap();
        let (containers, _, errors) =
            decode_containers_nbt(&bytes).unwrap();
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(containers, vec![chest]);

        // Pre-v4 records (9-field KV, tag-less NBT) decode
        // with no selection / flower / contents.
        let legacy = ItemRecord::decode(
            "minecraft:bundle|1|0|0|||minecraft%3Adirt%7C64||",
        )
        .unwrap();
        assert_eq!(legacy.bundle.len(), 1);
        assert_eq!(legacy.bundle_selected, None);
        assert_eq!(legacy.stew_flower, None);
        assert!(legacy.shulker.is_empty());
        let legacy_tag = nbt::Tag::compound([
            ("id", nbt::Tag::string("minecraft:suspicious_stew")),
            ("Count", nbt::Tag::Int(1)),
        ]);
        let back = item_from_nbt(&legacy_tag).unwrap();
        assert_eq!(back.stew_flower, None);
        assert!(back.shulker.is_empty());

        // Dangling / malformed values are field-local
        // absence, never a guessed child or slot: selected
        // past the contents, negative selected, empty
        // flower, duplicate shulker slot (first wins),
        // slot past 26, malformed shulker child.
        let mut dangling = bundle.clone();
        dangling.bundle_selected = Some(9);
        assert_eq!(
            ItemRecord::decode(&dangling.encode()).unwrap()
                .bundle_selected,
            None
        );
        assert_eq!(
            item_from_nbt(&item_to_nbt(&dangling)).unwrap()
                .bundle_selected,
            None
        );
        let back = ItemRecord::decode(
            "minecraft:bundle|1|0|0|||minecraft%3Adirt%7C64\
             |||-1||0:minecraft%3Astone%7C1;0:minecraft%3A\
             dirt%7C2;27:minecraft%3Adiamond%7C1;5:broken%7C0",
        )
        .unwrap();
        assert_eq!(back.bundle_selected, None);
        assert_eq!(back.stew_flower, None);
        assert_eq!(back.shulker.len(), SHULKER_SLOTS);
        assert_eq!(
            back.shulker[0].as_ref().unwrap().name,
            "minecraft:stone"
        );
        assert!(back.shulker[5].is_none());
        assert!(back.shulker[26].is_none());
        // Wrong-typed NBT tags likewise.
        let mut tag = item_to_nbt(&bundle);
        if let nbt::Tag::Compound(map) = &mut tag {
            map.insert("velors:bundleSelected".into(),
                nbt::Tag::string("1"));
            map.insert("velors:stewFlower".into(),
                nbt::Tag::Int(3));
            map.insert("velors:shulkerItems".into(),
                nbt::Tag::List(vec![nbt::Tag::compound([
                    ("id", nbt::Tag::string("minecraft:stone")),
                    ("Count", nbt::Tag::Int(1)),
                    // No Slot: no invented position.
                ])]));
        }
        let back = item_from_nbt(&tag).unwrap();
        assert_eq!(back.bundle_selected, None);
        assert_eq!(back.stew_flower, None);
        assert!(back.shulker.is_empty());
        assert_eq!(back.bundle.len(), 2);
    }

    #[test]
    fn bundle_selected_survives_undecodable_siblings() {
        // Regression: an undecodable bundle child (empty
        // name / non-positive count, both dropped by the
        // KV and NBT decoders) used to be written anyway,
        // shifting later children down one slot on load
        // so the selection highlighted the wrong item.
        // Encoders now skip such children and remap the
        // selection onto the written list; a selection
        // pointing at the undecodable child itself is
        // absent, never moved to a neighbour.
        let plain = |name: &str, count: i32| ItemRecord {
            name: name.into(), count, ..ItemRecord::default()
        };
        let bundle = ItemRecord {
            name: "minecraft:bundle".into(),
            count: 1,
            bundle: vec![
                plain("", 1),
                plain("minecraft:stone", 0),
                plain("minecraft:dirt", 64),
                plain("minecraft:diamond", 2),
            ],
            bundle_selected: Some(2),
            ..ItemRecord::default()
        };
        for back in [
            ItemRecord::decode(&bundle.encode()).unwrap(),
            item_from_nbt(&item_to_nbt(&bundle)).unwrap(),
        ] {
            assert_eq!(back.bundle.len(), 2);
            assert_eq!(back.bundle[0].name, "minecraft:dirt");
            assert_eq!(back.bundle_selected, Some(0));
            assert_eq!(
                back.bundle[back.bundle_selected.unwrap() as usize]
                    .name,
                "minecraft:dirt"
            );
        }
        let mut on_invalid = bundle.clone();
        on_invalid.bundle_selected = Some(1);
        assert_eq!(
            ItemRecord::decode(&on_invalid.encode()).unwrap()
                .bundle_selected,
            None
        );
        assert_eq!(
            item_from_nbt(&item_to_nbt(&on_invalid)).unwrap()
                .bundle_selected,
            None
        );
    }

    #[test]
    fn player_pair_newer_copy_wins_and_item_fields_clamp() {
        // Torn pair: a kv-only save after a both save (or a
        // crash between the paired writes) must not be
        // masked by the stale NBT copy on load, and vice
        // versa. saved_unix decides; ties keep NBT.
        let dir = temp_dir("player-pair-newer");
        let mut rec = PlayerRecord {
            username: "Zuri".into(),
            health: 20.0,
            saved_unix: 100,
            ..PlayerRecord::default()
        };
        save_player_format(&dir, &rec, AtomicOptions::default(),
            PersistenceFormat::Both).unwrap();
        rec.health = 5.0;
        rec.saved_unix = 200;
        save_player_kv(&dir, &rec, AtomicOptions::default())
            .unwrap();
        let (loaded, _) = load_player_format(
            &dir, "Zuri", "", PersistenceFormat::Both)
            .unwrap().unwrap();
        assert_eq!(loaded.health, 5.0);
        rec.health = 7.0;
        rec.saved_unix = 300;
        save_player_nbt(&dir, &rec, AtomicOptions::default())
            .unwrap();
        let (loaded, _) = load_player_format(
            &dir, "Zuri", "", PersistenceFormat::Both)
            .unwrap().unwrap();
        assert_eq!(loaded.health, 7.0);
        let _ = std::fs::remove_dir_all(&dir);

        // Crafted NBT item fields clamp instead of wrapping
        // (Count 2^32+1 used to load as 1); empty pattern
        // ids are dropped canonically in both encodings.
        let tag = nbt::Tag::compound([
            ("id", nbt::Tag::string("minecraft:banner")),
            ("Count", nbt::Tag::Long(4_294_967_297)),
            ("meta", nbt::Tag::Long(8_589_934_592)),
            ("ench", nbt::Tag::List(vec![nbt::Tag::compound([
                ("id", nbt::Tag::string("sharpness")),
                ("lvl", nbt::Tag::Long(8_589_934_592)),
            ])])),
        ]);
        let back = item_from_nbt(&tag).unwrap();
        assert_eq!(back.count, i32::MAX);
        assert_eq!(back.meta, u32::MAX);
        assert_eq!(back.enchants[0].1, i32::MAX);
        let item = ItemRecord {
            name: "minecraft:white_banner".into(),
            count: 1,
            patterns: vec![
                (String::new(), 3),
                ("border".into(), 1),
            ],
            ..ItemRecord::default()
        };
        assert_eq!(
            ItemRecord::decode(&item.encode()).unwrap().patterns,
            vec![("border".to_string(), 1)]
        );
        assert_eq!(
            item_from_nbt(&item_to_nbt(&item)).unwrap().patterns,
            vec![("border".to_string(), 1)]
        );
        // Container banner patterns: empty id / missing
        // colour entries skip, never invent dye 0.
        let chest = nbt::Tag::compound([
            ("Kind", nbt::Tag::string("Banner")),
            ("Pos", nbt::Tag::IntArray(vec![1, 2, 3])),
            ("Patterns", nbt::Tag::List(vec![
                nbt::Tag::compound([
                    ("Pattern", nbt::Tag::string("")),
                    ("Color", nbt::Tag::Long(1)),
                ]),
                nbt::Tag::compound([
                    ("Pattern",
                        nbt::Tag::string("cross")),
                ]),
                nbt::Tag::compound([
                    ("Pattern",
                        nbt::Tag::string("border")),
                    ("Color", nbt::Tag::Long(2)),
                ]),
            ])),
        ]);
        let back = ContainerRecord::from_nbt(&chest).unwrap();
        assert_eq!(
            back.patterns,
            vec![("border".to_string(), 2)]
        );
    }

    #[test]
    fn quarantine_and_fallback_never_move_or_mask_refusal() {
        let dir = temp_dir("version-quarantine");
        let rec = PlayerRecord {
            username: "Zuri".into(), ..Default::default()
        };
        save_player_format(&dir, &rec, AtomicOptions::default(),
            PersistenceFormat::Both).unwrap();
        save_player_format(&dir, &rec, AtomicOptions::default(),
            PersistenceFormat::Both).unwrap();
        let kv_path = dir.join(player_file_name("Zuri", ""));
        let nbt_path = dir.join(player_nbt_file_name("Zuri", ""));
        // Quarantine refuses a newer enveloped KV save and
        // a newer NBT save (main and .bak shapes), bytes
        // untouched; a plain corrupt file still quarantines.
        let future_kv =
            wrap_envelope("player", "version=7\nusername=Zuri\n")
                .replacen("v6", "v7", 1);
        std::fs::write(&kv_path, &future_kv).unwrap();
        let err = quarantine(&kv_path).unwrap_err();
        assert!(
            is_save_version_refused(&err.to_string()),
            "{err}"
        );
        assert_eq!(
            std::fs::read_to_string(&kv_path).unwrap(),
            future_kv
        );
        let future_nbt = nbt::write_named(
            "",
            &nbt::Tag::compound([
                ("DataVersion",
                    nbt::Tag::Int(NBT_DATA_VERSION + 1)),
                ("username", nbt::Tag::string("Zuri")),
            ]),
            nbt::Limits::saved(),
        )
        .unwrap();
        std::fs::write(&nbt_path, &future_nbt).unwrap();
        std::fs::write(backup_path(&nbt_path), &future_nbt)
            .unwrap();
        assert!(quarantine(&nbt_path).is_err());
        assert!(quarantine(&backup_path(&nbt_path)).is_err());
        assert_eq!(std::fs::read(&nbt_path).unwrap(), future_nbt);
        let corrupt = dir.join("seed.txt");
        std::fs::write(&corrupt, "corrupt").unwrap();
        assert!(quarantine(&corrupt).is_ok());
        // Valid older NBT beside refused KV: load_player_format
        // refuses instead of returning the downgraded record,
        // and a kv-only save beside the newer NBT copy also
        // refuses before writing.
        save_player_nbt(&dir, &rec, AtomicOptions::default())
            .unwrap_err();
        std::fs::write(&nbt_path, rec.encode_nbt().unwrap())
            .unwrap();
        std::fs::write(backup_path(&nbt_path),
            rec.encode_nbt().unwrap()).unwrap();
        let err = load_player_format(&dir, "Zuri", "",
            PersistenceFormat::Both).unwrap_err();
        assert!(is_save_version_refused(&err), "{err}");
        // Corrupt NBT + refused KV: the refusal keeps its
        // prefix instead of hiding behind the NBT error.
        std::fs::write(&nbt_path, b"torn").unwrap();
        std::fs::write(backup_path(&nbt_path), b"torn").unwrap();
        let err = load_player_format(&dir, "Zuri", "",
            PersistenceFormat::Both).unwrap_err();
        assert!(is_save_version_refused(&err), "{err}");
        // Valid main beside a refused .bak refuses too.
        std::fs::write(&kv_path, rec.encode()).unwrap();
        std::fs::write(backup_path(&kv_path), &future_kv)
            .unwrap();
        let err = load_player_kv(&dir, "Zuri", "").unwrap_err();
        assert!(is_save_version_refused(&err), "{err}");
        assert_eq!(
            std::fs::read_to_string(&kv_path).unwrap(),
            rec.encode()
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn snapshot_plain_kv_refusal_and_verify_prefix() {
        let dir = temp_dir("snapshot-plain-kv");
        write_snapshot_set(&dir, "test", "world", 7,
            &[("entities.txt", "old")],
            AtomicOptions::default()).unwrap();
        // Headerless plain-KV member stamped newer: the
        // snapshot guard must refuse, not overwrite it.
        let future = "version=7\ncount=0\n";
        std::fs::write(dir.join("entities.txt"), future).unwrap();
        assert!(write_snapshot_set(&dir, "test", "world", 7,
            &[("entities.txt", "new")],
            AtomicOptions::default()).is_err());
        assert_eq!(
            std::fs::read_to_string(dir.join("entities.txt"))
                .unwrap(),
            future
        );
        // verify_snapshot surfaces the refusal with its
        // prefix, member and manifest alike.
        let problems = verify_snapshot(&dir);
        assert!(
            problems.iter().any(|p| is_save_version_refused(p)),
            "{problems:?}"
        );
        let (restored, problems) = recover_snapshot(&dir);
        assert!(!restored.contains(&"entities.txt".to_string()));
        assert!(
            problems.iter().any(|p| is_save_version_refused(p)),
            "{problems:?}"
        );
        assert_eq!(
            std::fs::read_to_string(dir.join("entities.txt"))
                .unwrap(),
            future
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn quarantine_refuses_payload_axis_truncated_and_plain_kv() {
        let dir = temp_dir("version-quarantine-wave5");
        let rec = PlayerRecord {
            username: "Zuri".into(), ..Default::default()
        };
        let kv_path = dir.join(player_file_name("Zuri", ""));
        // Intact envelope v6, payload version=7: the probe
        // used to return clean here, so quarantine moved the
        // newer save and a save overwrote it.
        let future_payload = wrap_envelope(
            "player", "version=7\nusername=Zuri\n");
        std::fs::write(&kv_path, &future_payload).unwrap();
        let err = quarantine(&kv_path).unwrap_err();
        assert!(is_save_version_refused(&err.to_string()), "{err}");
        assert_eq!(std::fs::read_to_string(&kv_path).unwrap(),
            future_payload);
        let err = save_player(&dir, &rec,
            AtomicOptions::default()).unwrap_err();
        assert!(is_save_version_refused(&err.to_string()), "{err}");
        assert_eq!(std::fs::read_to_string(&kv_path).unwrap(),
            future_payload);
        // Torn envelope (crc mismatch) with a newer payload
        // still refuses; ordinary torn corruption below
        // still quarantines.
        let torn = future_payload.replace("Zuri", "Xuri");
        std::fs::write(&kv_path, &torn).unwrap();
        assert!(quarantine(&kv_path).is_err());
        assert_eq!(std::fs::read_to_string(&kv_path).unwrap(), torn);
        // Header truncated before `---`: v7 is a refusal,
        // not generic corruption a caller may roll back over.
        let truncated = "# velors-persistence v7\nkind=player\n";
        assert!(is_save_version_refused(
            &PlayerRecord::decode(truncated).unwrap_err()));
        std::fs::write(&kv_path, truncated).unwrap();
        assert!(quarantine(&kv_path).is_err());
        assert_eq!(std::fs::read_to_string(&kv_path).unwrap(),
            truncated);
        // BOM must not demote a newer envelope to legacy.
        let bom = format!("\u{feff}{}",
            wrap_envelope("player", "version=6\nusername=Zuri\n")
                .replacen("v6", "v7", 1));
        assert!(is_save_version_refused(
            &PlayerRecord::decode(&bom).unwrap_err()));
        std::fs::write(&kv_path, &bom).unwrap();
        assert!(quarantine(&kv_path).is_err());
        assert_eq!(std::fs::read_to_string(&kv_path).unwrap(), bom);
        // Headerless plain-KV player save, main and .bak.
        let plain = "version=7\nusername=Zuri\n";
        std::fs::write(&kv_path, plain).unwrap();
        assert!(quarantine(&kv_path).is_err());
        assert_eq!(std::fs::read_to_string(&kv_path).unwrap(), plain);
        std::fs::write(backup_path(&kv_path), plain).unwrap();
        assert!(quarantine(&backup_path(&kv_path)).is_err());
        // Exempt non-KV-axis name and ordinary corruption
        // still quarantine (moved, not destroyed).
        let seed = dir.join("seed.txt");
        std::fs::write(&seed, "version=7\n").unwrap();
        assert!(quarantine(&seed).is_ok());
        std::fs::write(&kv_path, "garbage").unwrap();
        assert!(quarantine(&kv_path).is_ok());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn one_representation_save_guards_newer_sibling_and_legacy() {
        let dir = temp_dir("version-sibling-guard");
        let rec = PlayerRecord {
            username: "Zuri".into(), ..Default::default()
        };
        let kv_path = dir.join(player_file_name("Zuri", ""));
        let nbt_path = dir.join(player_nbt_file_name("Zuri", ""));
        let legacy_path = dir.join(legacy_player_file_name("Zuri"));
        // KV-only save beside a newer NBT copy refuses and
        // writes nothing.
        let future_nbt = nbt::write_named("", &nbt::Tag::compound([
            ("DataVersion", nbt::Tag::Int(NBT_DATA_VERSION + 1)),
            ("username", nbt::Tag::string("Zuri")),
        ]), nbt::Limits::saved()).unwrap();
        std::fs::write(&nbt_path, &future_nbt).unwrap();
        let err = save_player(&dir, &rec,
            AtomicOptions::default()).unwrap_err();
        assert!(is_save_version_refused(&err.to_string()), "{err}");
        assert!(!kv_path.exists());
        assert_eq!(std::fs::read(&nbt_path).unwrap(), future_nbt);
        std::fs::remove_file(&nbt_path).unwrap();
        // NBT-only save beside a newer KV copy refuses.
        std::fs::write(&kv_path, "version=7\nusername=Zuri\n")
            .unwrap();
        let err = save_player_nbt(&dir, &rec,
            AtomicOptions::default()).unwrap_err();
        assert!(is_save_version_refused(&err.to_string()), "{err}");
        assert!(!nbt_path.exists());
        std::fs::remove_file(&kv_path).unwrap();
        // A newer legacy-name copy blocks both, so the new
        // main file cannot strand it as the downgraded pair.
        std::fs::write(&legacy_path, "version=7\nusername=Zuri\n")
            .unwrap();
        assert!(save_player(&dir, &rec,
            AtomicOptions::default()).is_err());
        assert!(save_player_nbt(&dir, &rec,
            AtomicOptions::default()).is_err());
        assert!(!kv_path.exists() && !nbt_path.exists());
        // An older legacy copy is migration, not refusal.
        std::fs::write(&legacy_path, "version=2\nusername=Zuri\n")
            .unwrap();
        save_player(&dir, &rec, AtomicOptions::default()).unwrap();
        assert!(kv_path.exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn item_identity_survives_every_record_carrier() {
        // Separator-heavy pattern id plus non-UTF8 raw NBT,
        // carried by entity held/armor, piglin offhand and
        // inventory, and an ender chest: every ItemRecord
        // carrier in this file, KV and NBT alike.
        let item = ItemRecord {
            name: "minecraft:white_banner".into(),
            count: 1,
            patterns: vec![
                ("a,b|c;d=e f%g:tail".into(), 9),
                ("minecraft:creeper".into(), u32::MAX),
            ],
            nbt: Some(vec![0x0a, 0x00, 0xff, 0x00]),
            ..ItemRecord::default()
        };
        let mut piglin_inventory =
            vec![None; PIGLIN_INVENTORY_SLOTS];
        piglin_inventory[0] = Some(item.clone());
        let mut armor = vec![None; 4];
        armor[1] = Some(item.clone());
        let rec = EntityRecord {
            stable_id: "e1".into(),
            kind: "minecraft:piglin".into(),
            position: [1.5, 64.0, -2.5],
            home: [1.5, 64.0, -2.5],
            held_item: Some(item.clone()),
            armor,
            piglin: Some(PiglinRecord {
                offhand: Some(item.clone()),
                inventory: piglin_inventory,
                admire_until: 100,
                ..PiglinRecord::default()
            }),
            ..EntityRecord::default()
        };
        let (back, errors) =
            decode_entities(&encode_entities(&[rec.clone()]))
                .unwrap();
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(back, vec![rec.clone()]);
        let (back, errors) = decode_entities_nbt(
            &encode_entities_nbt(&[rec.clone()]).unwrap()).unwrap();
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(back, vec![rec]);
        let ender = EnderChestRecord {
            player: "Zuri".into(),
            slots: vec![Some(item)],
        };
        let (containers, back, errors) = decode_containers_nbt(
            &encode_containers_nbt(&[], &[ender.clone()]).unwrap())
            .unwrap();
        assert!(containers.is_empty() && errors.is_empty(),
            "{errors:?}");
        assert_eq!(back, vec![ender]);
        // NBT pattern entry with missing/wrong-typed dye is
        // skipped, never decoded with an invented dye 0.
        let tag = nbt::Tag::compound([
            ("id", nbt::Tag::string("minecraft:banner")),
            ("Count", nbt::Tag::Int(1)),
            ("velors:patterns", nbt::Tag::List(vec![
                nbt::Tag::compound([
                    ("id", nbt::Tag::string("cross")),
                ]),
                nbt::Tag::compound([
                    ("id", nbt::Tag::string("stripe")),
                    ("dye", nbt::Tag::string("red")),
                ]),
            ])),
        ]);
        assert!(item_from_nbt(&tag).unwrap().patterns.is_empty());
    }

    #[cfg(unix)]
    #[test]
    fn bh_atomic_link_side_bak_recovers_and_refusal_wins() {
        // A .bak left beside the symlink (older writer /
        // manual copy) must be visible to recovery, exactly
        // as it already was to the save guard; and a
        // version-refused .bak in either location must
        // refuse even beside a valid one in the other.
        let dir = temp_dir("bh-link-side-bak");
        let real = dir.join("real.txt");
        let link = dir.join("link.txt");
        std::fs::write(&real, "torn").unwrap();
        std::os::unix::fs::symlink(&real, &link).unwrap();
        std::fs::write(backup_path(&link), "one").unwrap();
        let validate = |b: &[u8]| -> Result<(), String> {
            if b == b"one" {
                Ok(())
            } else if b == b"newer" {
                Err(format!(
                    "{SAVE_VERSION_REFUSED_PREFIX}test newer"
                ))
            } else {
                Err("bad".into())
            }
        };
        let found =
            read_validated_checked(&link, &validate)
                .unwrap()
                .unwrap();
        assert_eq!(found.source, RecoverySource::Backup);
        assert_eq!(found.bytes, b"one");
        // Valid link-side .bak + refused resolved .bak:
        // refusal wins, no rollback over the newer copy.
        std::fs::write(backup_path(&real), "newer").unwrap();
        let err = read_validated_checked(&link, &validate)
            .unwrap_err();
        assert!(is_save_version_refused(&err), "{err}");
        // Valid main + refused link-side .bak also refuses.
        std::fs::write(&real, "one").unwrap();
        std::fs::remove_file(backup_path(&real)).unwrap();
        std::fs::write(backup_path(&link), "newer").unwrap();
        let err = read_validated_checked(&link, &validate)
            .unwrap_err();
        assert!(is_save_version_refused(&err), "{err}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn bh_atomic_crlf_bom_envelope_and_plain_kv_load() {
        // Windows editor/transfer round-trip: BOM + CRLF
        // must load the same record, not demote the save
        // to torn/legacy and fall back or fail.
        let rec = PlayerRecord {
            username: "Zuri".into(),
            ..PlayerRecord::default()
        };
        let text = rec.encode();
        let crlf = format!(
            "\u{feff}{}",
            text.replace('\n', "\r\n")
        );
        let back = PlayerRecord::decode(&crlf).unwrap();
        assert_eq!(back.username, "Zuri");
        // Legacy headerless payload with BOM: first key
        // (version=) survives, and a newer plain version
        // still refuses instead of hiding behind the BOM.
        let legacy = "\u{feff}version=1\nusername=Zuri\n";
        assert_eq!(
            PlayerRecord::decode(legacy).unwrap().username,
            "Zuri"
        );
        let newer = format!(
            "\u{feff}version={}\nusername=Zuri\n",
            FORMAT_VERSION + 1
        );
        let err = PlayerRecord::decode(&newer).unwrap_err();
        assert!(is_save_version_refused(&err), "{err}");
        // Torn CRLF envelope with a newer payload axis:
        // the quarantine/save probe still sees the refusal.
        let torn = format!(
            "# velors-persistence v{}\r\nkind=player\r\nbytes=1\r\ncrc32=00000000\r\n---\r\nversion={}\r\nusername=Zuri\r\n",
            FORMAT_VERSION,
            FORMAT_VERSION + 1
        );
        assert!(
            refusal_in_save_bytes(torn.as_bytes(), false, true)
                .is_some_and(|e| is_save_version_refused(&e))
        );
    }

    #[test]
    fn bh_atomic_snapshot_case_and_windows_names_rejected() {
        let dir = temp_dir("bh-snapshot-case");
        for files in [
            vec![("Entities.txt", "1"), ("entities.txt", "2")],
            vec![("SNAPSHOT-MANIFEST.TXT", "1")],
            vec![("a.TXT.BAK", "1")],
            vec![("CON.txt", "1")],
            vec![("trailing. ", "1")],
            vec![("bad:name.txt", "1")],
        ] {
            assert!(
                write_snapshot_set(
                    &dir,
                    "x",
                    "world",
                    1,
                    &files,
                    AtomicOptions::default()
                )
                .is_err(),
                "{files:?} must be rejected before any write"
            );
        }
        // Nothing was written by the rejected sets.
        assert!(!dir.join(MANIFEST_NAME).exists());
        // A member path that is a directory refuses the
        // whole set before earlier members are replaced.
        write_snapshot_set(
            &dir,
            "x",
            "world",
            1,
            &[("a.txt", "gen1")],
            AtomicOptions::default(),
        )
        .unwrap();
        std::fs::create_dir(dir.join("b.txt")).unwrap();
        assert!(write_snapshot_set(
            &dir,
            "x",
            "world",
            1,
            &[("a.txt", "gen2"), ("b.txt", "x")],
            AtomicOptions::default(),
        )
        .is_err());
        assert_eq!(
            std::fs::read_to_string(dir.join("a.txt")).unwrap(),
            "gen1",
            "preflight failure must leave the old set intact"
        );
        assert!(verify_snapshot(&dir).is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn bh_atomic_tmp_cleanup_shape_and_torn_nbt_probe() {
        let dir = temp_dir("bh-tmp-shape");
        std::fs::write(dir.join(".save.txt.tmp-1-2-3"), "x")
            .unwrap();
        std::fs::write(dir.join(".notes.tmp-backup"), "keep")
            .unwrap();
        assert_eq!(cleanup_stale_tmp(&dir, 0), 1);
        assert!(dir.join(".notes.tmp-backup").exists());
        // Torn/unparseable NBT carrying a newer Int
        // DataVersion still probes as a refusal.
        let mut bytes = vec![10u8, 0, 0];
        bytes.extend_from_slice(b"\x03\x0b\x00DataVersion");
        bytes.extend_from_slice(
            &(NBT_DATA_VERSION + 1).to_le_bytes(),
        );
        bytes.extend_from_slice(b"\xff\xff torn");
        assert!(
            refusal_in_save_bytes(&bytes, true, false)
                .is_some_and(|e| is_save_version_refused(&e))
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn bh_player_extra_indexed_no_injection_or_collision() {
        // Raw extra lines used to collide with real fields,
        // inject lines, and collapse duplicates/order; a
        // `version` extra even made our own save refuse.
        let rec = PlayerRecord {
            username: "Zuri".into(),
            health: 13.0,
            extra: vec![
                ("version".into(), "99".into()),
                ("health".into(), "1".into()),
                ("dup".into(), "first".into()),
                ("dup".into(), "second".into()),
                ("evil\nusername=Hax".into(), "v=1|x".into()),
                ("#comment".into(), "kept".into()),
                ("".into(), "empty-key".into()),
            ],
            ..PlayerRecord::default()
        };
        let back = PlayerRecord::decode(&rec.encode()).unwrap();
        assert_eq!(back.username, "Zuri");
        assert_eq!(back.health, 13.0);
        assert_eq!(back.extra, rec.extra);
        // Legacy raw unknown keys still decode into extra
        // and re-save indexed without loss.
        let legacy = PlayerRecord::decode(
            "username=Zuri\nfuture-key=old\n",
        )
        .unwrap();
        assert_eq!(
            legacy.extra,
            vec![("future-key".to_string(), "old".to_string())]
        );
        let back = PlayerRecord::decode(&legacy.encode()).unwrap();
        assert_eq!(back.extra, legacy.extra);
    }

    #[test]
    fn bh_player_extra_nbt_list_and_legacy_compound() {
        let rec = PlayerRecord {
            username: "Zuri".into(),
            extra: vec![
                ("dup".into(), "first".into()),
                ("dup".into(), "second".into()),
                ("a".into(), "1".into()),
            ],
            ..PlayerRecord::default()
        };
        let back = PlayerRecord::decode_nbt(
            &rec.encode_nbt().unwrap(),
        )
        .unwrap();
        assert_eq!(back.extra, rec.extra);
        // Legacy Compound-shaped velors:extra still loads.
        let mut tag = rec.to_nbt();
        if let nbt::Tag::Compound(map) = &mut tag {
            map.insert(
                "velors:extra".into(),
                nbt::Tag::compound([(
                    "old",
                    nbt::Tag::string("kept"),
                )]),
            );
        }
        let back = PlayerRecord::from_nbt(&tag).unwrap();
        assert_eq!(
            back.extra,
            vec![("old".to_string(), "kept".to_string())]
        );
        // Crafted Longs must clamp like KV, never wrap.
        if let nbt::Tag::Compound(map) = &mut tag {
            map.insert(
                "playerGameType".into(),
                nbt::Tag::Long(i64::from(i32::MAX) + 2),
            );
            map.insert(
                "Dimension".into(),
                nbt::Tag::Long(1 << 32),
            );
            map.insert(
                "Health".into(),
                nbt::Tag::double(1.0e9),
            );
        }
        let back = PlayerRecord::from_nbt(&tag).unwrap();
        assert_eq!(back.gamemode, 3);
        assert_eq!(back.dimension, 2);
        assert_eq!(back.health, 1024.0);
    }

    #[test]
    fn bh_player_u64_fields_and_slot_caps() {
        let mut rec = PlayerRecord {
            username: "Zuri".into(),
            saved_unix: u64::MAX,
            stats_json: legacy_stats_json(72_001),
            ..PlayerRecord::default()
        };
        rec.inventory = vec![
            Some(ItemRecord {
                name: "minecraft:stone".into(),
                count: 1,
                ..ItemRecord::default()
            });
            40
        ];
        let back = PlayerRecord::decode(&rec.encode()).unwrap();
        assert_eq!(back.saved_unix, u64::MAX);
        assert_eq!(back.stats_json, rec.stats_json);
        assert!(back.stats_json.contains("time_since_rest"));
        assert_eq!(back.inventory.len(), 36);
        assert!(back.inventory.iter().all(Option::is_some));
        let back = PlayerRecord::decode_nbt(
            &rec.encode_nbt().unwrap(),
        )
        .unwrap();
        assert_eq!(back.inventory.len(), 36);
        assert!(back.inventory.iter().all(Option::is_some));
    }

    #[test]
    fn bh_nbt_list_of_end_and_slot_entry_robustness() {
        // Non-empty List<End> must refuse at write, not
        // produce bytes the reader rejects.
        let bad = nbt::Tag::compound([(
            "x",
            nbt::Tag::List(vec![nbt::Tag::End]),
        )]);
        assert!(nbt::write_named(
            "", &bad, nbt::Limits::saved()).is_err());
        assert!(nbt::write_network(
            &bad, nbt::Limits::saved()).is_err());
        let empty = nbt::Tag::compound([(
            "x",
            nbt::Tag::List(Vec::new()),
        )]);
        let bytes = nbt::write_named(
            "", &empty, nbt::Limits::saved()).unwrap();
        assert!(nbt::read_named_exact(
            &bytes, nbt::Limits::saved()).is_ok());
        // Duplicate corrupt slot entry must not erase the
        // valid item; corrupt Slot must not fall back to
        // the list index.
        let item = |slot: nbt::Tag, id: &str| {
            nbt::Tag::compound([
                ("Slot", slot),
                ("id", nbt::Tag::string(id)),
                ("Count", nbt::Tag::Int(1)),
            ])
        };
        let list = nbt::Tag::List(vec![
            item(nbt::Tag::Byte(0), "minecraft:stone"),
            item(nbt::Tag::Byte(0), ""),
            item(nbt::Tag::Byte(-1), "minecraft:dirt"),
            item(
                nbt::Tag::string("1"),
                "minecraft:sand",
            ),
        ]);
        let slots = slots_from_nbt(Some(&list), 4);
        assert_eq!(
            slots[0].as_ref().map(|i| i.name.as_str()),
            Some("minecraft:stone")
        );
        assert!(slots[1].is_none());
    }

    #[test]
    fn bh_snapshot_rejects_equals_in_member_name() {
        let dir = temp_dir("bh-snapshot-equals");
        write_snapshot_set(
            &dir,
            "gen1",
            "world",
            1,
            &[("a.txt", "gen1")],
            AtomicOptions::default(),
        )
        .unwrap();
        assert!(write_snapshot_set(
            &dir,
            "gen2",
            "world",
            1,
            &[("a=b.txt", "x")],
            AtomicOptions::default(),
        )
        .is_err());
        assert!(!dir.join("a=b.txt").exists());
        assert!(verify_snapshot(&dir).is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn bh_snapshot_verify_refuses_newer_bak_and_case_variant() {
        let future = FORMAT_VERSION + 1;
        let dir = temp_dir("bh-snapshot-bak-refusal");
        write_snapshot_set(
            &dir,
            "gen1",
            "world",
            1,
            &[("entities.txt", "gen1")],
            AtomicOptions::default(),
        )
        .unwrap();
        write_snapshot_set(
            &dir,
            "gen2",
            "world",
            1,
            &[("entities.txt", "gen2")],
            AtomicOptions::default(),
        )
        .unwrap();
        assert!(verify_snapshot(&dir).is_empty());
        // Main member matches the manifest, but its .bak is
        // a newer plain-KV save: verify used to call the
        // set consistent and recover a no-op, starting a
        // downgraded session over the newer copy.
        let future_kv = format!("version={future}\ncount=0\n");
        let member_bak = backup_path(&dir.join("entities.txt"));
        std::fs::write(&member_bak, &future_kv).unwrap();
        let problems = verify_snapshot(&dir);
        assert!(
            problems.iter().any(|p| is_save_version_refused(p)),
            "{problems:?}"
        );
        let (restored, problems) = recover_snapshot(&dir);
        assert!(restored.is_empty(), "{restored:?}");
        assert!(
            problems.iter().any(|p| is_save_version_refused(p)),
            "{problems:?}"
        );
        assert_eq!(
            std::fs::read_to_string(&member_bak).unwrap(),
            future_kv
        );
        assert_eq!(
            std::fs::read_to_string(dir.join("entities.txt"))
                .unwrap(),
            "gen2"
        );
        // Same for the manifest .bak beside a valid main
        // manifest (recover already refused this shape;
        // verify hid it behind the consistent main set).
        std::fs::write(&member_bak, "gen1").unwrap();
        let future_manifest = wrap_envelope(
            "snapshot-manifest",
            &format!(
                "version={future}\ngeneration=9\ncreated-unix=0\n\
                 reason=x\nlevel-name=world\nseed=1\n"
            ),
        );
        let manifest_bak = backup_path(&dir.join(MANIFEST_NAME));
        std::fs::write(&manifest_bak, &future_manifest).unwrap();
        let problems = verify_snapshot(&dir);
        assert!(
            problems.iter().any(|p| is_save_version_refused(p)),
            "{problems:?}"
        );
        let (restored, problems) = recover_snapshot(&dir);
        assert!(restored.is_empty(), "{restored:?}");
        assert!(
            problems.iter().any(|p| is_save_version_refused(p)),
            "{problems:?}"
        );
        assert_eq!(
            std::fs::read_to_string(&manifest_bak).unwrap(),
            future_manifest
        );
        let _ = std::fs::remove_dir_all(&dir);

        // Case variant: `Entities.txt` is a legal member
        // name, so its headerless newer form must refuse
        // in the save guard and verify, not probe clean.
        let dir = temp_dir("bh-snapshot-case-plain-kv");
        write_snapshot_set(
            &dir,
            "gen1",
            "world",
            1,
            &[("Entities.txt", "gen1")],
            AtomicOptions::default(),
        )
        .unwrap();
        std::fs::write(dir.join("Entities.txt"), &future_kv)
            .unwrap();
        assert!(write_snapshot_set(
            &dir,
            "gen2",
            "world",
            1,
            &[("Entities.txt", "gen2")],
            AtomicOptions::default(),
        )
        .is_err());
        assert_eq!(
            std::fs::read_to_string(dir.join("Entities.txt"))
                .unwrap(),
            future_kv
        );
        let problems = verify_snapshot(&dir);
        assert!(
            problems.iter().any(|p| is_save_version_refused(p)),
            "{problems:?}"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn bh_nbt_collection_root_lists_required() {
        // A collection root missing its payload list (or
        // carrying it wrong-typed) is unreadable, never an
        // empty save: Ok(empty) suppressed the server's KV
        // fallback and the next save overwrote both copies.
        // The error must NOT be a version refusal, so the
        // KV fallback / .bak heal stays available.
        let root = |entries: Vec<(&str, nbt::Tag)>| {
            let mut all = vec![(
                "DataVersion",
                nbt::Tag::Int(NBT_DATA_VERSION),
            )];
            all.extend(entries);
            nbt::write_named(
                "",
                &nbt::Tag::compound(all),
                nbt::Limits::saved(),
            )
            .unwrap()
        };
        let empty =
            || nbt::Tag::List(Vec::<nbt::Tag>::new());
        // Fully concrete empty compound: no generic
        // `Tag::compound([])` for inference to stall on
        // (check7 all-targets type-inference error here).
        let wrong = || {
            nbt::Tag::Compound(nbt::Compound::new())
        };
        for bytes in [
            root(vec![]),
            root(vec![("Entities", wrong())]),
        ] {
            let err = decode_entities_nbt(&bytes).unwrap_err();
            assert!(!is_save_version_refused(&err), "{err}");
        }
        for bytes in [
            root(vec![("BlockEdits", empty())]),
            root(vec![("BiomeOverrides", empty())]),
            root(vec![
                ("BlockEdits", empty()),
                ("BiomeOverrides", wrong()),
            ]),
        ] {
            let err =
                decode_block_edits_nbt(&bytes).unwrap_err();
            assert!(!is_save_version_refused(&err), "{err}");
        }
        for bytes in [
            root(vec![("Containers", empty())]),
            root(vec![("EnderChests", empty())]),
            root(vec![
                ("Containers", wrong()),
                ("EnderChests", empty()),
            ]),
        ] {
            let err =
                decode_containers_nbt(&bytes).unwrap_err();
            assert!(!is_save_version_refused(&err), "{err}");
        }
        for bytes in [
            root(vec![("Materialised", empty())]),
            root(vec![("Structures", empty())]),
            // A non-string materialised key is not filtered
            // away: losing it re-materialises the structure.
            root(vec![
                (
                    "Materialised",
                    nbt::Tag::List(vec![nbt::Tag::Int(1)]),
                ),
                ("Structures", empty()),
            ]),
        ] {
            let err = decode_structure_records_nbt(&bytes)
                .unwrap_err();
            assert!(!is_save_version_refused(&err), "{err}");
        }
        // Present-but-empty lists are a real empty save.
        assert!(decode_entities_nbt(&root(vec![
            ("Entities", empty())
        ]))
        .is_ok());
        assert!(decode_block_edits_nbt(&root(vec![
            ("BlockEdits", empty()),
            ("BiomeOverrides", empty()),
        ]))
        .is_ok());
        assert!(decode_containers_nbt(&root(vec![
            ("Containers", empty()),
            ("EnderChests", empty()),
        ]))
        .is_ok());
        assert!(decode_structure_records_nbt(&root(vec![
            ("Materialised", empty()),
            ("Structures", empty()),
        ]))
        .is_ok());

        // Live path: a main entities.nbt in that shape
        // heals from the valid .bak instead of loading as
        // zero entities (load_nbt_file validation).
        let dir = temp_dir("bh-root-list-heal");
        let rec = EntityRecord {
            kind: "minecraft:cow".into(),
            position: [1.0, 64.0, 2.0],
            ..EntityRecord::default()
        };
        save_entities_nbt(
            &dir,
            std::slice::from_ref(&rec),
            AtomicOptions::default(),
        )
        .unwrap();
        save_entities_nbt(
            &dir,
            std::slice::from_ref(&rec),
            AtomicOptions::default(),
        )
        .unwrap();
        std::fs::write(
            dir.join(ENTITIES_NBT_NAME),
            root(vec![]),
        )
        .unwrap();
        let ((back, errors), source) =
            load_entities_nbt(&dir).unwrap().unwrap();
        assert_eq!(source, RecoverySource::Backup);
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(back.len(), 1);
        assert_eq!(back[0].kind, "minecraft:cow");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn bh_torn_newer_save_refuses_instead_of_healing() {
        // KV: envelope v6 intact, payload version=7, CRC
        // broken. The payload axis must refuse, not the
        // generic CRC error callers heal over from .bak.
        let torn_kv = wrap_envelope(
            "player", "version=7\nusername=Zuri\n")
            .replace("Zuri", "Zxri");
        let err = PlayerRecord::decode(&torn_kv).unwrap_err();
        assert!(is_save_version_refused(&err), "{err}");
        // Same for entities (header axis) and the manifest
        // commit point.
        let torn_entities = wrap_envelope(
            "entities", "version=7\ncount=0\n")
            .replace("count=0", "count=1");
        assert!(is_save_version_refused(
            &decode_entities(&torn_entities).unwrap_err()));
        let torn_manifest = SnapshotManifest {
            generation: 1, ..Default::default()
        }.encode().replace("version=6", "version=7");
        assert!(is_save_version_refused(
            &SnapshotManifest::decode(&torn_manifest)
                .unwrap_err()));
        // But a `version=` line inside an entity section
        // is record data: torn current entities still read
        // as generic corruption (healable), not a refusal.
        let torn_current = wrap_envelope(
            "entities",
            "version=6\ncount=1\n[entity]\n\
             kind=minecraft:cow\nposition=0,64,0\nversion=99\n",
        ).replace("cow", "cox");
        let err = decode_entities(&torn_current).unwrap_err();
        assert!(!is_save_version_refused(&err), "{err}");
        // Same with an indented first marker, which the
        // section splitter accepts (`trim`): the header
        // boundary must be found there too, or the
        // section `version=99` leaks into the axis check
        // and a current save (intact or torn) falsely
        // refuses as too-new instead of loading/healing.
        let spaced = wrap_envelope(
            "entities",
            "version=6\ncount=1\n  [entity]  \n\
             kind=minecraft:cow\nposition=0,64,0\nversion=99\n",
        );
        let (records, errors) =
            decode_entities(&spaced).unwrap();
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(records.len(), 1);
        assert_eq!(records[0].kind, "minecraft:cow");
        let err = decode_entities(
            &spaced.replace("cow", "cox"),
        )
        .unwrap_err();
        assert!(!is_save_version_refused(&err), "{err}");
        // And the mirror image: no header `version=` at
        // all must not borrow the section's to pass the
        // enveloped-payload check.
        let headerless = wrap_envelope(
            "entities",
            "count=1\n  [entity]\n\
             kind=minecraft:cow\nposition=0,64,0\nversion=6\n",
        );
        let err =
            decode_entities(&headerless).unwrap_err();
        assert!(is_save_version_refused(&err), "{err}");

        // NBT: newer DataVersion, then torn (truncated /
        // trailing bytes). Every saved decoder refuses.
        let future = nbt::write_named(
            "", &nbt::Tag::compound([
                ("DataVersion",
                    nbt::Tag::Int(NBT_DATA_VERSION + 1)),
                ("username",
                    nbt::Tag::string("Zuri")),
                ("Entities", nbt::Tag::List(Vec::<nbt::Tag>::new())),
            ]), nbt::Limits::saved()).unwrap();
        for torn in [
            future[..future.len() - 2].to_vec(),
            [future.clone(), b"torn".to_vec()].concat(),
        ] {
            assert!(is_save_version_refused(
                &PlayerRecord::decode_nbt(&torn).unwrap_err()));
            assert!(is_save_version_refused(
                &WorldStateRecord::decode_nbt(&torn)
                    .unwrap_err()));
            assert!(is_save_version_refused(
                &decode_entities_nbt(&torn).unwrap_err()));
            assert!(is_save_version_refused(
                &decode_containers_nbt(&torn).unwrap_err()));
        }
        // Duplicate compound keys: a second DataVersion=6
        // must not hide the first DataVersion=99
        // (last-wins loaded it as a current save).
        let mut dup = vec![10u8, 0, 0];
        for value in [99i32, NBT_DATA_VERSION] {
            dup.extend_from_slice(b"\x03\x0b\x00DataVersion");
            dup.extend_from_slice(&value.to_le_bytes());
        }
        dup.extend_from_slice(b"\x08\x08\x00username\x04\x00Zuri");
        dup.push(0);
        let err = PlayerRecord::decode_nbt(&dup).unwrap_err();
        assert!(is_save_version_refused(&err), "{err}");
        assert!(nbt::read_named_exact(
            &dup, nbt::Limits::saved())
            .unwrap_err().to_string()
            .contains("duplicate compound key"));
        // A duplicate ordinary key is generic corruption,
        // not a version refusal.
        let mut dup_name = vec![10u8, 0, 0];
        for _ in 0..2 {
            dup_name.extend_from_slice(
                b"\x08\x08\x00username\x04\x00Zuri");
        }
        dup_name.push(0);
        let err = PlayerRecord::decode_nbt(&dup_name)
            .unwrap_err();
        assert!(!is_save_version_refused(&err), "{err}");

        // Live heal paths: torn newer main + valid older
        // .bak refuses and leaves main byte-identical, in
        // both representations; ordinary torn main still
        // heals from the .bak.
        let dir = temp_dir("bh-torn-newer-heal");
        let rec = PlayerRecord {
            username: "Zuri".into(), ..Default::default()
        };
        save_player_kv(&dir, &rec, AtomicOptions::default())
            .unwrap();
        save_player_kv(&dir, &rec, AtomicOptions::default())
            .unwrap();
        let kv_path = dir.join(player_file_name("Zuri", ""));
        std::fs::write(&kv_path, &torn_kv).unwrap();
        let err = load_player_kv(&dir, "Zuri", "").unwrap_err();
        assert!(is_save_version_refused(&err), "{err}");
        assert_eq!(
            std::fs::read_to_string(&kv_path).unwrap(),
            torn_kv);
        std::fs::write(&kv_path, "torn").unwrap();
        let (_, source) =
            load_player_kv(&dir, "Zuri", "").unwrap().unwrap();
        assert_eq!(source, RecoverySource::Backup);

        save_player_nbt(&dir, &rec, AtomicOptions::default())
            .unwrap();
        save_player_nbt(&dir, &rec, AtomicOptions::default())
            .unwrap();
        let nbt_path = dir.join(player_nbt_file_name("Zuri", ""));
        let torn_nbt = future[..future.len() - 2].to_vec();
        std::fs::write(&nbt_path, &torn_nbt).unwrap();
        let err = load_player_nbt(&dir, "Zuri", "").unwrap_err();
        assert!(is_save_version_refused(&err), "{err}");
        assert_eq!(std::fs::read(&nbt_path).unwrap(), torn_nbt);
        std::fs::write(&nbt_path, b"torn").unwrap();
        let (_, source) =
            load_player_nbt(&dir, "Zuri", "").unwrap().unwrap();
        assert_eq!(source, RecoverySource::Backup);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn bh_world_state_root_payload_required() {
        // Empty / unknown-only / wrong-typed world roots
        // are unreadable, never a default world that
        // suppresses the KV fallback and .bak heal and
        // then overwrites seed/time/spawn/gamerules.
        // Errors must NOT be version refusals.
        let root = |entries: Vec<(&str, nbt::Tag)>| {
            let mut all = vec![(
                "DataVersion",
                nbt::Tag::Int(NBT_DATA_VERSION),
            )];
            all.extend(entries);
            nbt::write_named(
                "",
                &nbt::Tag::compound(all),
                nbt::Limits::saved(),
            )
            .unwrap()
        };
        for bytes in [
            root(vec![]),
            root(vec![(
                "future",
                nbt::Tag::string("kept"),
            )]),
            root(vec![(
                "RandomSeed",
                nbt::Tag::string("-42"),
            )]),
            root(vec![("LevelName", nbt::Tag::Int(1))]),
            root(vec![("raining", nbt::Tag::string("y"))]),
            root(vec![("data", nbt::Tag::List(Vec::new()))]),
            root(vec![(
                "data",
                nbt::Tag::compound([(
                    "keepinventory",
                    nbt::Tag::string("true"),
                )]),
            )]),
            root(vec![(
                "data",
                nbt::Tag::compound([(
                    "randomtickspeed",
                    nbt::Tag::double(3.0),
                )]),
            )]),
        ] {
            let err =
                WorldStateRecord::decode_nbt(&bytes).unwrap_err();
            assert!(!is_save_version_refused(&err), "{err}");
        }
        // Partial legacy root: absent fields still default,
        // present integer gamerules of any width load, and
        // oversized i32 fields clamp instead of wrapping.
        let partial = WorldStateRecord::decode_nbt(&root(vec![
            ("RandomSeed", nbt::Tag::Long(-42)),
            ("SpawnX", nbt::Tag::Long(i64::from(i32::MAX) + 5)),
            (
                "data",
                nbt::Tag::compound([
                    ("keepinventory", nbt::Tag::Byte(1)),
                    ("randomtickspeed", nbt::Tag::Int(3)),
                ]),
            ),
        ]))
        .unwrap();
        assert_eq!(partial.seed, -42);
        assert_eq!(partial.spawn, [i32::MAX, 64, 0]);
        assert_eq!(
            partial.gamerules,
            vec![
                (
                    "keepinventory".to_string(),
                    GameRuleScalar::Bool(true),
                ),
                (
                    "randomtickspeed".to_string(),
                    GameRuleScalar::Int(3),
                ),
            ]
        );

        // Live path: empty-root main heals from the valid
        // .bak instead of loading as a default world.
        let dir = temp_dir("bh-world-root-heal");
        let state = WorldStateRecord {
            seed: -42,
            ..WorldStateRecord::default()
        };
        save_world_state(&dir, &state, AtomicOptions::default())
            .unwrap();
        save_world_state(&dir, &state, AtomicOptions::default())
            .unwrap();
        std::fs::write(dir.join(LEVEL_STATE_NAME), root(vec![]))
            .unwrap();
        let (back, source) =
            load_world_state(&dir).unwrap().unwrap();
        assert_eq!(source, RecoverySource::Backup);
        assert_eq!(back.seed, -42);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn bh_nbt_usize_and_float_narrowing_never_wraps() {
        // Same class as the DisplayedItem meta Long fix:
        // encode-side narrowing must clamp/saturate to
        // what the KV form + decoders produce, never
        // wrap into a plausible small/negative value.
        // Player: selected_slot past 2^32, finite f64
        // vitals/angles past f32::MAX.
        let player = PlayerRecord {
            username: "Zuri".into(),
            selected_slot: (1usize << 32) + 5,
            yaw: 1.0e300,
            pitch: 1.0e300,
            head_yaw: -1.0e300,
            health: 1.0e300,
            ..PlayerRecord::default()
        };
        let kv = PlayerRecord::decode(&player.encode()).unwrap();
        let nbt = PlayerRecord::decode_nbt(
            &player.encode_nbt().unwrap()).unwrap();
        assert_eq!(kv.selected_slot, 8);
        assert_eq!(nbt.selected_slot, kv.selected_slot);
        assert_eq!(kv.pitch, 90.0);
        assert_eq!(nbt.pitch, kv.pitch);
        assert_eq!(kv.health, 1024.0);
        assert_eq!(nbt.health, kv.health);
        // Yaw/head-yaw saturate at the Float bounds
        // instead of infinity -> decoder fallback 0.0.
        assert_eq!(nbt.yaw, f64::from(f32::MAX));
        assert_eq!(nbt.head_yaw, f64::from(f32::MIN));

        // Container: huge last-interacted slot saturates
        // (was: wrapped negative, decoded as None);
        // crafted Double XpStored clamps to f32::MAX
        // (was: infinity, dropped to 0.0 next round).
        let container = ContainerRecord {
            kind: "Crafter".into(),
            last_interacted_slot: Some(usize::MAX),
            ..ContainerRecord::default()
        };
        let back = ContainerRecord::from_nbt(
            &container.to_nbt()).unwrap();
        assert_eq!(
            back.last_interacted_slot,
            Some(i64::MAX as usize));
        let crafted = nbt::Tag::compound([
            ("Kind", nbt::Tag::string("Furnace")),
            ("Pos", nbt::Tag::IntArray(vec![0, 64, 0])),
            ("XpStored", nbt::Tag::double(1.0e300)),
        ]);
        let back = ContainerRecord::from_nbt(&crafted).unwrap();
        assert_eq!(back.xp_stored, f32::MAX);
        let back = ContainerRecord::from_nbt(
            &back.to_nbt()).unwrap();
        assert_eq!(back.xp_stored, f32::MAX);

        // Village counts: huge usize saturates (was:
        // wrapped negative, decoded as 0).
        let set = StructureRecordSet {
            structure: "village".into(),
            village: Some(StructureVillageRecord {
                beds: usize::MAX,
                workstations: (i64::MAX as usize) + 1,
                pieces: 3,
                ..StructureVillageRecord::default()
            }),
            ..StructureRecordSet::default()
        };
        let bytes =
            encode_structure_records_nbt(&[], &[set]).unwrap();
        let (_, sets, errors) =
            decode_structure_records_nbt(&bytes).unwrap();
        assert!(errors.is_empty(), "{errors:?}");
        let village = sets[0].village.as_ref().unwrap();
        assert_eq!(village.beds, i64::MAX as usize);
        assert_eq!(
            village.workstations, i64::MAX as usize);
        assert_eq!(village.pieces, 3);
    }

    #[test]
    fn bh_player_effects_past_256_roundtrip_kv_and_nbt() {
        // KV decode used to stop at effect.255 while KV
        // encode and both NBT directions are uncapped:
        // effects past the 256th were written, then
        // silently dropped on load, diverging the pair.
        let effects: Vec<(String, i32, i64)> = (0..300)
            .map(|i| (format!("effect_{i}"), i % 256, 600 + i as i64))
            .collect();
        let player = PlayerRecord {
            username: "Zuri".into(),
            effects: effects.clone(),
            ..PlayerRecord::default()
        };
        let kv = PlayerRecord::decode(&player.encode()).unwrap();
        assert_eq!(kv.effects, effects);
        let nbt = PlayerRecord::decode_nbt(
            &player.encode_nbt().unwrap()).unwrap();
        assert_eq!(nbt.effects, effects);
    }

    #[test]
    fn bh_entity_i32_fields_saturate_never_wrap_kv_and_nbt() {
        // Entity/villager/offer i32 fields decoded from a
        // wider KV integer / NBT Long used a bare `as i32`:
        // 4294967297 wrapped to a plausible 1 (and the KV
        // offer parser instead fell back to its default),
        // inventing state and diverging the pair. Both
        // forms must saturate at the i32 bounds; in-range
        // values are untouched.
        let big = i64::from(i32::MAX) + 2_147_483_650; // wraps to 1
        let small = i64::from(i32::MIN) - 2_147_483_649; // wraps to -1
        let kv = EntityRecord::decode_map(&parse_kv(&format!(
            "kind=minecraft:villager\nposition=0,64,0\n\
             color={big}\nvariant={small}\nxp-value={big}\n\
             villager.profession=farmer\nvillager.xp={big}\n\
             villager.seeds={small}\nvillager.skin-id={big}\n\
             villager.food-level={small}\n\
             villager.offer.0=1|wheat|{big}||{small}|emerald|{big}|\
             sharpness:{big}|{small}|{big}|{small}\n\
             villager.gossip.u1={big},{small},3,-4,5\n"
        ))).unwrap();
        let nbt = EntityRecord::from_nbt(&nbt::Tag::compound([
            ("id", nbt::Tag::string("minecraft:villager")),
            ("Pos", nbt::Tag::List(vec![
                nbt::Tag::double(0.0), nbt::Tag::double(64.0),
                nbt::Tag::double(0.0)])),
            ("Color", nbt::Tag::Long(big)),
            ("Variant", nbt::Tag::Long(small)),
            ("XpValue", nbt::Tag::Long(big)),
            ("Villager", nbt::Tag::compound([
                ("Profession",
                 nbt::Tag::string("farmer")),
                ("Xp", nbt::Tag::Long(big)),
                ("Seeds", nbt::Tag::Long(small)),
                ("SkinId", nbt::Tag::Long(big)),
                ("FoodLevel", nbt::Tag::Long(small)),
                ("Offers", nbt::Tag::List(vec![
                    nbt::Tag::compound([
                        ("Level", nbt::Tag::Int(1)),
                        ("Buy", nbt::Tag::string("wheat")),
                        ("BuyCount", nbt::Tag::Long(big)),
                        ("BuyBCount", nbt::Tag::Long(small)),
                        ("Sell",
                         nbt::Tag::string("emerald")),
                        ("SellCount", nbt::Tag::Long(big)),
                        ("Enchant", nbt::Tag::compound([
                            ("id", nbt::Tag::string("sharpness")),
                            ("lvl", nbt::Tag::Long(big)),
                        ])),
                        ("Uses", nbt::Tag::Long(small)),
                        ("MaxUses", nbt::Tag::Long(big)),
                        ("Demand", nbt::Tag::Long(small)),
                    ])])),
            ])),
        ])).unwrap();
        for rec in [&kv, &nbt] {
            assert_eq!(rec.color, i32::MAX);
            assert_eq!(rec.variant, i32::MIN);
            assert_eq!(rec.xp_value, i32::MAX);
            let v = rec.villager.as_ref().unwrap();
            assert_eq!(v.xp, i32::MAX);
            assert_eq!(v.seeds, i32::MIN);
            assert_eq!(v.skin_id, i32::MAX);
            assert_eq!(v.food_level, i32::MIN);
            let o = &v.offers[0];
            assert_eq!(o.buy_count, i32::MAX);
            assert_eq!(o.buy_b_count, i32::MIN);
            assert_eq!(o.sell_count, i32::MAX);
            assert_eq!(o.enchant.as_ref().unwrap().1, i32::MAX);
            assert_eq!(o.uses, i32::MIN);
            assert_eq!(o.max_uses, i32::MAX);
            assert_eq!(o.demand, i32::MIN);
        }
        assert_eq!(kv.villager.as_ref().unwrap().gossips,
            vec![("u1".to_string(),
                  [i32::MAX, i32::MIN, 3, -4, 5])]);
        // In-range values pass through exactly.
        assert_eq!(clamp_i32(-7), -7);
        assert_eq!(clamp_i32(i64::from(i32::MAX)), i32::MAX);
    }

    #[test]
    fn bh_nbt_i32_fields_saturate_never_wrap_rest() {
        // Remaining bare `as i32` decoders (block edits,
        // container beacon/crafter, structure i32_of,
        // rolled loot, trial spawner, score display): a
        // crafted Long past 2^32 wrapped to a plausible
        // small/negative value (4294967297 -> 1). All must
        // saturate like the entity/villager fields; the
        // KV block-edit form rejects out-of-i32 outright,
        // so NBT must never invent the wrapped value.
        let big = i64::from(i32::MAX) + 2_147_483_650; // wraps to 1
        let small = i64::from(i32::MIN) - 2_147_483_649; // wraps to -1
        let root = nbt::Tag::compound([
            ("DataVersion", nbt::Tag::Int(NBT_DATA_VERSION)),
            ("BlockEdits", nbt::Tag::List(vec![
                nbt::Tag::compound([
                    ("Dimension", nbt::Tag::Int(0)),
                    ("Pos", nbt::Tag::IntArray(vec![1, 64, 2])),
                    ("RuntimeId", nbt::Tag::Long(big)),
                    ("Name", nbt::Tag::string("minecraft:stone")),
                ])])),
            ("BiomeOverrides", nbt::Tag::List(vec![
                nbt::Tag::compound([
                    ("Dimension", nbt::Tag::Int(0)),
                    ("Pos", nbt::Tag::IntArray(vec![1, 64, 2])),
                    ("Biome", nbt::Tag::Long(small)),
                ])])),
        ]);
        let bytes = nbt::write_named(
            "", &root, nbt::Limits::saved()).unwrap();
        let (edits, biomes, errors) =
            decode_block_edits_nbt(&bytes).unwrap();
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(edits[0].runtime_id, i32::MAX);
        assert_eq!(biomes[0].biome, i32::MIN);

        let container = ContainerRecord::from_nbt(
            &nbt::Tag::compound([
                ("Kind", nbt::Tag::string("Beacon")),
                ("Pos", nbt::Tag::IntArray(vec![0, 64, 0])),
                ("BeaconPrimary", nbt::Tag::Long(big)),
                ("BeaconSecondary", nbt::Tag::Long(small)),
                ("CraftingTicks", nbt::Tag::Long(big)),
            ])).unwrap();
        assert_eq!(container.beacon_primary, i32::MAX);
        assert_eq!(container.beacon_secondary, i32::MIN);
        assert_eq!(container.crafting_ticks, i32::MAX);

        let mut errors = Vec::new();
        let set = StructureRecordSet::from_nbt(
            &nbt::Tag::compound([
                ("Structure",
                 nbt::Tag::string("village")),
                ("Village", nbt::Tag::compound([
                    ("Radius", nbt::Tag::Long(big)),
                ])),
            ]), &mut errors).unwrap();
        assert_eq!(set.village.unwrap().radius, i32::MAX);

        let loot = RolledLootRecord::from_nbt(
            &nbt::Tag::compound([
                ("Item",
                 nbt::Tag::string("minecraft:diamond")),
                ("Count", nbt::Tag::Int(1)),
                ("Meta", nbt::Tag::Long(small)),
                ("DamagePermille", nbt::Tag::Long(big)),
            ])).unwrap();
        assert_eq!(loot.meta, i32::MIN);
        assert_eq!(loot.damage_permille, Some(i32::MAX));

        let trial = TrialSpawnerStateRecord::from_nbt(
            &nbt::Tag::compound([
                ("Key", nbt::Tag::string("k")),
                ("Mob",
                 nbt::Tag::string("minecraft:zombie")),
                ("Pos", nbt::Tag::IntArray(vec![0, 64, 0])),
                ("Phase", nbt::Tag::Long(big)),
                ("TotalSpawned", nbt::Tag::Long(small)),
                ("PeakPlayers", nbt::Tag::Long(big)),
            ])).unwrap();
        assert_eq!(trial.phase, i32::MAX);
        assert_eq!(trial.total_spawned, i32::MIN);
        assert_eq!(trial.peak_players, i32::MAX);

        let display = ScoreDisplayRecord::from_nbt(
            &nbt::Tag::compound([
                ("Slot", nbt::Tag::string("sidebar")),
                ("Objective", nbt::Tag::string("kills")),
                ("SortOrder", nbt::Tag::Long(small)),
            ])).unwrap();
        assert_eq!(display.sort_order, i32::MIN);
        // In-range values pass through exactly.
        assert_eq!(clamp_i32(7), 7);
    }

    #[test]
    fn bh_snapshot_manifest_rejects_self_and_bak_members() {
        // The writer never lists the manifest itself or a
        // `.bak` file as a member, but the decoder used to
        // accept both — and recover_snapshot then healed
        // over them (see decode). A crafted generation-2
        // manifest listing itself with its `.bak` copy's
        // crc/len rolled the commit point back to
        // generation 1 and reported the set consistent; one
        // listing `entities.txt.bak` overwrote the previous
        // generation's backup. Both must now refuse at
        // decode, so verify/recover touch nothing.
        let manifest_with = |name: &str| {
            SnapshotManifest {
                generation: 2,
                created_unix: 0,
                reason: "crafted".into(),
                level_name: "world".into(),
                seed: 1,
                files: vec![(name.to_string(), crc32(b"x"), 1)],
            }
            .encode()
        };
        for name in [
            MANIFEST_NAME,
            "SNAPSHOT-MANIFEST.TXT",
            "snapshot-manifest.txt.bak",
            "entities.txt.bak",
            "Entities.TXT.BAK",
        ] {
            assert!(
                SnapshotManifest::decode(&manifest_with(name))
                    .is_err(),
                "member {name} must refuse"
            );
        }
        // Normal members — and Linux-only names the writer
        // rejects but existing sets may carry — still decode.
        for name in ["entities.txt", "Entities.txt", "CON.txt"] {
            assert!(
                SnapshotManifest::decode(&manifest_with(name))
                    .is_ok(),
                "member {name} must still decode"
            );
        }

        // Self-listing manifest: no rollback, nothing healed.
        let dir = temp_dir("bh-snapshot-self-member");
        let old = SnapshotManifest {
            generation: 1,
            created_unix: 0,
            reason: "old".into(),
            level_name: "world".into(),
            seed: 1,
            files: vec![],
        }
        .encode();
        std::fs::write(
            dir.join("snapshot-manifest.txt.bak"),
            &old,
        )
        .unwrap();
        let crafted = SnapshotManifest {
            generation: 2,
            created_unix: 0,
            reason: "crafted".into(),
            level_name: "world".into(),
            seed: 1,
            files: vec![(
                MANIFEST_NAME.to_string(),
                crc32(old.as_bytes()),
                old.len() as u64,
            )],
        }
        .encode();
        std::fs::write(dir.join(MANIFEST_NAME), &crafted)
            .unwrap();
        assert!(!verify_snapshot(&dir).is_empty());
        let (restored, remaining) = recover_snapshot(&dir);
        assert!(restored.is_empty(), "{restored:?}");
        assert!(!remaining.is_empty(), "{remaining:?}");
        assert_eq!(
            std::fs::read_to_string(dir.join(MANIFEST_NAME))
                .unwrap(),
            crafted
        );
        assert_eq!(
            std::fs::read_to_string(
                dir.join("snapshot-manifest.txt.bak")
            )
            .unwrap(),
            old
        );
        let _ = std::fs::remove_dir_all(&dir);

        // `.bak` member: the backup is not a heal target.
        let dir = temp_dir("bh-snapshot-bak-member");
        std::fs::write(dir.join("entities.txt"), "gen2")
            .unwrap();
        std::fs::write(
            dir.join("entities.txt.bak"),
            "gen1-backup",
        )
        .unwrap();
        std::fs::write(
            dir.join("entities.txt.bak.bak"),
            "attacker",
        )
        .unwrap();
        std::fs::write(
            dir.join(MANIFEST_NAME),
            SnapshotManifest {
                generation: 2,
                created_unix: 0,
                reason: "crafted".into(),
                level_name: "world".into(),
                seed: 1,
                files: vec![(
                    "entities.txt.bak".to_string(),
                    crc32(b"attacker"),
                    8,
                )],
            }
            .encode(),
        )
        .unwrap();
        assert!(!verify_snapshot(&dir).is_empty());
        let (restored, remaining) = recover_snapshot(&dir);
        assert!(restored.is_empty(), "{restored:?}");
        assert!(!remaining.is_empty(), "{remaining:?}");
        assert_eq!(
            std::fs::read_to_string(
                dir.join("entities.txt.bak")
            )
            .unwrap(),
            "gen1-backup"
        );
        let _ = std::fs::remove_dir_all(&dir);

        // A genuinely torn main manifest (envelope CRC no
        // longer checks out) still heals from `.bak`:
        // only the intact-but-undecodable shape above is
        // refused.
        let dir = temp_dir("bh-snapshot-torn-manifest");
        write_snapshot_set(
            &dir,
            "gen1",
            "world",
            1,
            &[("entities.txt", "gen1")],
            AtomicOptions::default(),
        )
        .unwrap();
        write_snapshot_set(
            &dir,
            "gen2",
            "world",
            1,
            &[("entities.txt", "gen2")],
            AtomicOptions::default(),
        )
        .unwrap();
        let torn = std::fs::read_to_string(
            dir.join(MANIFEST_NAME),
        )
        .unwrap()
        .replace("generation=2", "generation=9");
        std::fs::write(dir.join(MANIFEST_NAME), torn).unwrap();
        let (restored, remaining) = recover_snapshot(&dir);
        assert!(
            restored.iter().any(|n| n == MANIFEST_NAME),
            "{restored:?}"
        );
        assert!(remaining.is_empty(), "{remaining:?}");
        assert!(verify_snapshot(&dir).is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn bh_snapshot_oversized_manifest_and_member_bounded() {
        // Verify/recover/write slurped the manifest and
        // every member whole: a crafted huge manifest or
        // member OOMed the phone before the manifest's
        // own length check could reject it. The manifest
        // is now capped, members are streamed.
        let cap = nbt::Limits::saved().max_bytes as u64;
        let dir = temp_dir("bh-snapshot-oversized");
        write_snapshot_set(
            &dir,
            "gen1",
            "world",
            1,
            &[("entities.txt", "gen1")],
            AtomicOptions::default(),
        )
        .unwrap();
        // A matching .bak to heal from, then the member
        // becomes a sparse file far past the manifest len.
        std::fs::copy(
            dir.join("entities.txt"),
            backup_path(&dir.join("entities.txt")),
        )
        .unwrap();
        let huge = std::fs::File::create(dir.join("entities.txt"))
            .unwrap();
        huge.set_len(cap * 2).unwrap();
        drop(huge);
        let problems = verify_snapshot(&dir);
        assert_eq!(problems.len(), 1, "{problems:?}");
        assert!(
            problems[0].contains("does not match"),
            "{problems:?}"
        );
        let (restored, remaining) = recover_snapshot(&dir);
        assert_eq!(restored, vec!["entities.txt".to_string()]);
        assert!(remaining.is_empty(), "{remaining:?}");
        assert_eq!(
            std::fs::read_to_string(dir.join("entities.txt"))
                .unwrap(),
            "gen1"
        );
        assert!(verify_snapshot(&dir).is_empty());
        let _ = std::fs::remove_dir_all(&dir);

        // Oversized manifest: unreadable, never partially
        // used, bytes untouched; recover heals nothing.
        let dir = temp_dir("bh-snapshot-huge-manifest");
        let manifest = std::fs::File::create(
            dir.join(MANIFEST_NAME),
        )
        .unwrap();
        manifest.set_len(cap + 1).unwrap();
        drop(manifest);
        let problems = verify_snapshot(&dir);
        assert!(
            problems.iter().any(|p| p.contains("exceeds")),
            "{problems:?}"
        );
        let (restored, remaining) = recover_snapshot(&dir);
        assert!(restored.is_empty(), "{restored:?}");
        assert!(!remaining.is_empty(), "{remaining:?}");
        assert_eq!(
            std::fs::metadata(dir.join(MANIFEST_NAME))
                .unwrap()
                .len(),
            cap + 1
        );
        let _ = std::fs::remove_dir_all(&dir);

        // Case-aliased duplicate members refuse at decode,
        // like the writer already refused to write them.
        let aliased = SnapshotManifest {
            generation: 2,
            created_unix: 0,
            reason: "crafted".into(),
            level_name: "world".into(),
            seed: 1,
            files: vec![
                ("Entities.txt".to_string(), crc32(b"a"), 1),
                ("entities.txt".to_string(), crc32(b"b"), 1),
            ],
        }
        .encode();
        assert!(SnapshotManifest::decode(&aliased).is_err());
    }

    #[cfg(unix)]
    #[test]
    fn bh_snapshot_non_regular_member_never_blocks() {
        // Opening a FIFO for reading blocks until a writer
        // appears: a snapshot member/manifest replaced by
        // a FIFO hung verify/recover/write forever.
        let mkfifo = |path: &Path| {
            assert!(std::process::Command::new("mkfifo")
                .arg(path)
                .status()
                .unwrap()
                .success());
        };
        let dir = temp_dir("bh-snapshot-fifo");
        write_snapshot_set(
            &dir,
            "gen1",
            "world",
            1,
            &[("a.txt", "gen1"), ("entities.txt", "gen1")],
            AtomicOptions::default(),
        )
        .unwrap();
        std::fs::copy(
            dir.join("entities.txt"),
            backup_path(&dir.join("entities.txt")),
        )
        .unwrap();
        std::fs::remove_file(dir.join("entities.txt")).unwrap();
        mkfifo(&dir.join("entities.txt"));
        // Verify reports it; recover heals over it.
        assert!(!verify_snapshot(&dir).is_empty());
        let (restored, remaining) = recover_snapshot(&dir);
        assert_eq!(restored, vec!["entities.txt".to_string()]);
        assert!(remaining.is_empty(), "{remaining:?}");
        assert_eq!(
            std::fs::read_to_string(dir.join("entities.txt"))
                .unwrap(),
            "gen1"
        );
        // Writer preflight refuses a FIFO member before
        // earlier members are replaced.
        std::fs::remove_file(dir.join("entities.txt")).unwrap();
        mkfifo(&dir.join("entities.txt"));
        assert!(write_snapshot_set(
            &dir,
            "gen2",
            "world",
            1,
            &[("a.txt", "gen2"), ("entities.txt", "gen2")],
            AtomicOptions::default(),
        )
        .is_err());
        assert_eq!(
            std::fs::read_to_string(dir.join("a.txt")).unwrap(),
            "gen1",
            "preflight failure must leave the old set intact"
        );
        let _ = std::fs::remove_dir_all(&dir);

        // FIFO manifest: reported unreadable, not hung on.
        let dir = temp_dir("bh-snapshot-fifo-manifest");
        mkfifo(&dir.join(MANIFEST_NAME));
        assert!(!verify_snapshot(&dir).is_empty());
        let (restored, remaining) = recover_snapshot(&dir);
        assert!(restored.is_empty(), "{restored:?}");
        assert!(!remaining.is_empty(), "{remaining:?}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn bh_read_validated_oversized_and_non_regular_bounded() {
        // read_validated_checked (every player/world/NBT
        // load) used bare fs::read on main and .bak: a
        // FIFO copy hung the load, a multi-GB copy OOMed
        // before validation. Copies are now bounded
        // regular-file reads at the saved-NBT cap.
        use std::io::Write as _;
        let cap = nbt::Limits::saved().max_bytes as u64;
        let validate = |bytes: &[u8]| -> Result<(), String> {
            if bytes == b"gen1" {
                Ok(())
            } else {
                Err("not gen1".to_string())
            }
        };
        let sparse_past_cap = |path: &Path, prefix: &[u8]| {
            let mut file =
                std::fs::File::create(path).unwrap();
            file.write_all(prefix).unwrap();
            file.set_len(cap + 1).unwrap();
        };

        // Oversized main, no version proof: unreadable,
        // heals from the valid .bak.
        let dir = temp_dir("bh-read-validated-oversized");
        let path = dir.join("player.txt");
        sparse_past_cap(&path, b"garbage");
        std::fs::write(backup_path(&path), b"gen1").unwrap();
        let found =
            read_validated_checked(&path, &validate)
                .unwrap()
                .unwrap();
        assert_eq!(found.source, RecoverySource::Backup);
        assert_eq!(found.bytes, b"gen1");
        let _ = std::fs::remove_dir_all(&dir);

        // Oversized main proving a newer version: the
        // refusal class survives the size cap, so the
        // valid older .bak must not heal over it.
        let dir = temp_dir("bh-read-validated-oversized-newer");
        let path = dir.join("player.txt");
        sparse_past_cap(&path, b"version=99\n");
        std::fs::write(backup_path(&path), b"gen1").unwrap();
        let err = read_validated_checked(&path, &validate)
            .unwrap_err();
        assert!(is_save_version_refused(&err), "{err}");
        assert_eq!(
            std::fs::metadata(&path).unwrap().len(),
            cap + 1,
            "refused copy untouched"
        );
        let _ = std::fs::remove_dir_all(&dir);

        // Valid main beside an oversized newer .bak:
        // refuses instead of running the downgraded main.
        let dir = temp_dir("bh-read-validated-oversized-bak");
        let path = dir.join("player.txt");
        std::fs::write(&path, b"gen1").unwrap();
        sparse_past_cap(&backup_path(&path), b"version=99\n");
        let err = read_validated_checked(&path, &validate)
            .unwrap_err();
        assert!(is_save_version_refused(&err), "{err}");
        let _ = std::fs::remove_dir_all(&dir);

        // FIFO main heals from .bak and a FIFO lock file
        // errors instead of hanging either path.
        #[cfg(unix)]
        {
            let mkfifo = |path: &Path| {
                assert!(std::process::Command::new("mkfifo")
                    .arg(path)
                    .status()
                    .unwrap()
                    .success());
            };
            let dir = temp_dir("bh-read-validated-fifo");
            let path = dir.join("player.txt");
            mkfifo(&path);
            std::fs::write(backup_path(&path), b"gen1")
                .unwrap();
            let found =
                read_validated_checked(&path, &validate)
                    .unwrap()
                    .unwrap();
            assert_eq!(found.source, RecoverySource::Backup);
            assert_eq!(found.bytes, b"gen1");
            let _ = std::fs::remove_dir_all(&dir);

            let dir = temp_dir("bh-lock-fifo");
            mkfifo(&dir.join("velors.lock"));
            assert!(acquire_instance_lock(&dir).is_err());
            let _ = std::fs::remove_dir_all(&dir);
        }
    }

    #[test]
    fn bh_atomic_write_backup_refuses_non_regular_and_oversized_previous(
    ) {
        // backup_previous was the last bare File::open +
        // unbounded io::copy on a save path: a previous
        // file replaced by a FIFO hung atomic_write
        // forever, and a crafted oversized previous file
        // was duplicated whole into .bak (disk-fill)
        // before the new save was attempted. Both now
        // refuse, leaving target and existing .bak
        // byte-identical and no temp litter.
        let cap = nbt::Limits::saved().max_bytes as u64;
        let no_litter = |dir: &Path| {
            std::fs::read_dir(dir)
                .unwrap()
                .flatten()
                .all(|e| {
                    !e.file_name()
                        .to_string_lossy()
                        .contains(".tmp-")
                })
        };

        // Oversized previous (sparse, past cap + new
        // length): refused, nothing touched.
        let dir = temp_dir("bh-backup-oversized");
        let path = dir.join("entities.txt");
        let huge = std::fs::File::create(&path).unwrap();
        huge.set_len(cap + 1024).unwrap();
        drop(huge);
        std::fs::write(backup_path(&path), b"old-bak").unwrap();
        let err = atomic_write_str(
            &path,
            "gen2",
            AtomicOptions::default(),
        )
        .unwrap_err();
        assert!(
            err.to_string().contains("backup cap"),
            "{err}"
        );
        assert_eq!(
            std::fs::metadata(&path).unwrap().len(),
            cap + 1024,
            "oversized previous untouched"
        );
        assert_eq!(
            std::fs::read(backup_path(&path)).unwrap(),
            b"old-bak",
            "existing .bak untouched"
        );
        assert!(no_litter(&dir));
        let _ = std::fs::remove_dir_all(&dir);

        // Directory previous: refused before staging.
        let dir = temp_dir("bh-backup-dir");
        let path = dir.join("entities.txt");
        std::fs::create_dir(&path).unwrap();
        assert!(atomic_write_str(
            &path,
            "gen2",
            AtomicOptions::default(),
        )
        .is_err());
        assert!(path.is_dir());
        assert!(!backup_path(&path).exists());
        assert!(no_litter(&dir));
        let _ = std::fs::remove_dir_all(&dir);

        // FIFO previous: refused promptly instead of
        // hanging on open; with backup off the rename
        // still heals over it, like snapshot recover.
        #[cfg(unix)]
        {
            let dir = temp_dir("bh-backup-fifo");
            let path = dir.join("entities.txt");
            assert!(std::process::Command::new("mkfifo")
                .arg(&path)
                .status()
                .unwrap()
                .success());
            let err = atomic_write_str(
                &path,
                "gen2",
                AtomicOptions::default(),
            )
            .unwrap_err();
            assert!(
                err.to_string()
                    .contains("not a regular file"),
                "{err}"
            );
            assert!(!path.is_file(), "FIFO untouched");
            assert!(!backup_path(&path).exists());
            assert!(no_litter(&dir));
            atomic_write_str(
                &path,
                "gen2",
                AtomicOptions { backup: false },
            )
            .unwrap();
            assert_eq!(
                std::fs::read_to_string(&path).unwrap(),
                "gen2"
            );
            let _ = std::fs::remove_dir_all(&dir);
        }

        // A previous file at the cap still backs up
        // normally (sparse zeros), and the new contents
        // land: the cap refuses crafted growth, not
        // legitimate saves at the bound.
        let dir = temp_dir("bh-backup-at-cap");
        let path = dir.join("entities.txt");
        let at_cap = std::fs::File::create(&path).unwrap();
        at_cap.set_len(cap).unwrap();
        drop(at_cap);
        atomic_write_str(
            &path,
            "gen2",
            AtomicOptions::default(),
        )
        .unwrap();
        assert_eq!(
            std::fs::read_to_string(&path).unwrap(),
            "gen2"
        );
        assert_eq!(
            std::fs::metadata(backup_path(&path))
                .unwrap()
                .len(),
            cap
        );
        assert!(no_litter(&dir));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn bh_snapshot_verify_recover_torn_oversized_fail_closed() {
        // Verify/recover streamed the member CRC with no
        // length bound (a crafted multi-GB member was
        // hashed end to end at startup), and the heal
        // copy was a bare unbounded io::copy trusted on
        // the strength of an earlier, separate match
        // check: a `.bak` swapped/grown/corrupted between
        // check and copy was copied whole over the member
        // and reported restored. The match now rejects on
        // handle length before reading and stops one byte
        // past the manifest entry; the restore re-proves
        // length+CRC on its own handle and only renames
        // the staged temp on an exact match.
        let cap = nbt::Limits::saved().max_bytes as u64;
        let no_litter = |dir: &Path| {
            std::fs::read_dir(dir)
                .unwrap()
                .flatten()
                .all(|e| {
                    !e.file_name()
                        .to_string_lossy()
                        .contains(".tmp-")
                })
        };
        let dir = temp_dir("bh-snapshot-match-bounds");
        let member = dir.join("entities.txt");
        let good_crc = crc32(b"gen1");

        // Exact match only: same-length corruption,
        // truncation and oversized all read as torn.
        std::fs::write(&member, b"gen1").unwrap();
        assert!(
            stream_matches_manifest(&member, good_crc, 4)
                .unwrap()
        );
        std::fs::write(&member, b"genX").unwrap();
        assert!(
            !stream_matches_manifest(&member, good_crc, 4)
                .unwrap(),
            "same-length corrupt member must not match"
        );
        std::fs::write(&member, b"gen").unwrap();
        assert!(
            !stream_matches_manifest(&member, good_crc, 4)
                .unwrap(),
            "truncated member must not match"
        );
        // Sparse far past the manifest entry: rejected on
        // handle length, never hashed whole.
        let huge = std::fs::File::create(&member).unwrap();
        huge.set_len(cap * 2).unwrap();
        drop(huge);
        assert!(
            !stream_matches_manifest(&member, good_crc, 4)
                .unwrap(),
            "oversized member must not match"
        );
        assert_eq!(
            std::fs::metadata(&member).unwrap().len(),
            cap * 2,
            "oversized member untouched"
        );
        let _ = std::fs::remove_dir_all(&dir);

        // Restore refuses a source that no longer matches
        // the manifest entry (corrupt same-length,
        // truncated, oversized), leaving the target
        // byte-identical and no temp litter; an exact
        // source still restores.
        let dir = temp_dir("bh-snapshot-restore-bounds");
        let source = dir.join("entities.txt.bak");
        let target = dir.join("entities.txt");
        for (label, bytes) in [
            ("corrupt", &b"genX"[..]),
            ("truncated", &b"gen"[..]),
            ("oversized", &b"gen1-and-more"[..]),
        ] {
            std::fs::write(&target, b"torn-main").unwrap();
            std::fs::write(&source, bytes).unwrap();
            let err = restore_file_atomic(
                &source,
                &target,
                good_crc,
                4,
            )
            .unwrap_err();
            assert!(
                err.to_string().contains("manifest entry"),
                "{label}: {err}"
            );
            assert_eq!(
                std::fs::read(&target).unwrap(),
                b"torn-main",
                "{label}: target untouched"
            );
            assert!(no_litter(&dir), "{label}: temp litter");
        }
        std::fs::write(&source, b"gen1").unwrap();
        restore_file_atomic(&source, &target, good_crc, 4)
            .unwrap();
        assert_eq!(std::fs::read(&target).unwrap(), b"gen1");
        assert!(no_litter(&dir));
        let _ = std::fs::remove_dir_all(&dir);

        // Public path: torn main beside an oversized
        // `.bak` heals nothing and reports the problem,
        // main byte-identical; the exact `.bak` then
        // still heals it.
        let dir = temp_dir("bh-snapshot-oversized-bak");
        write_snapshot_set(
            &dir,
            "gen1",
            "world",
            1,
            &[("entities.txt", "gen1")],
            AtomicOptions::default(),
        )
        .unwrap();
        let member = dir.join("entities.txt");
        std::fs::write(&member, b"torn").unwrap();
        let bak = backup_path(&member);
        let huge_bak = std::fs::File::create(&bak).unwrap();
        huge_bak.set_len(1024 * 1024).unwrap();
        drop(huge_bak);
        let problems = verify_snapshot(&dir);
        assert!(
            problems
                .iter()
                .any(|p| p.contains("does not match")),
            "{problems:?}"
        );
        let (restored, remaining) = recover_snapshot(&dir);
        assert!(restored.is_empty(), "{restored:?}");
        assert!(!remaining.is_empty(), "{remaining:?}");
        assert_eq!(
            std::fs::read(&member).unwrap(),
            b"torn",
            "oversized .bak must not overwrite the member"
        );
        assert!(no_litter(&dir));
        std::fs::write(&bak, b"gen1").unwrap();
        let (restored, remaining) = recover_snapshot(&dir);
        assert_eq!(restored, vec!["entities.txt".to_string()]);
        assert!(remaining.is_empty(), "{remaining:?}");
        assert_eq!(std::fs::read(&member).unwrap(), b"gen1");
        assert!(verify_snapshot(&dir).is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn bh_snapshot_manifest_member_count_and_duplicate_scalars_bounded(
    ) {
        // The 32 MiB manifest cap still admitted ~1M
        // short `file.` lines: decode's per-line scan of
        // the members seen so far made that quadratic
        // (startup hang from one planted manifest), and
        // verify/recover then ran several file probes per
        // listed member. Members are now capped
        // (MAX_SNAPSHOT_FILES, far past a real set) with
        // a set-based duplicate check on both sides, and
        // duplicate scalar lines refuse instead of
        // last-wins overwriting seed/level-name/reason.
        let manifest_with = |count: usize| {
            SnapshotManifest {
                generation: 2,
                created_unix: 0,
                reason: "crafted".into(),
                level_name: "world".into(),
                seed: 1,
                files: (0..count)
                    .map(|i| {
                        (
                            format!("f{i:04}.txt"),
                            crc32(b"x"),
                            1,
                        )
                    })
                    .collect(),
            }
            .encode()
        };
        // Exactly at the cap still decodes; one past it
        // refuses as too many, not as generic corruption
        // a caller might heal over.
        let at_cap =
            SnapshotManifest::decode(&manifest_with(
                MAX_SNAPSHOT_FILES,
            ))
            .unwrap();
        assert_eq!(at_cap.files.len(), MAX_SNAPSHOT_FILES);
        let err = SnapshotManifest::decode(&manifest_with(
            MAX_SNAPSHOT_FILES + 1,
        ))
        .unwrap_err();
        assert!(err.contains("too many snapshot files"), "{err}");
        assert!(!is_save_version_refused(&err), "{err}");

        // Case-insensitive duplicate members still refuse
        // (now via the seen set).
        let dup = SnapshotManifest {
            generation: 2,
            created_unix: 0,
            reason: "crafted".into(),
            level_name: "world".into(),
            seed: 1,
            files: vec![
                ("Entities.txt".to_string(), crc32(b"x"), 1),
                ("entities.txt".to_string(), crc32(b"x"), 1),
            ],
        }
        .encode();
        assert!(
            SnapshotManifest::decode(&dup)
                .unwrap_err()
                .contains("duplicate snapshot file")
        );

        // Duplicate scalar lines refuse; a single set of
        // scalars (and unknown forward-compat keys) still
        // decodes.
        for key in
            ["created-unix", "reason", "level-name", "seed"]
        {
            let payload = format!(
                "version={FORMAT_VERSION}\ngeneration=1\n\
                 {key}=1\n{key}=2\n"
            );
            let text =
                wrap_envelope("snapshot-manifest", &payload);
            let err =
                SnapshotManifest::decode(&text).unwrap_err();
            assert!(
                err.contains(&format!("duplicate {key}")),
                "{key}: {err}"
            );
        }
        let payload = format!(
            "version={FORMAT_VERSION}\ngeneration=1\n\
             created-unix=5\nreason=save\nlevel-name=world\n\
             seed=7\nfuture-key=whatever\nfuture-key=again\n"
        );
        let decoded = SnapshotManifest::decode(
            &wrap_envelope("snapshot-manifest", &payload),
        )
        .unwrap();
        assert_eq!(decoded.seed, 7);
        assert_eq!(decoded.level_name, "world");

        // On disk: an over-cap manifest is reported by
        // verify and heals nothing in recover; the
        // manifest and the member stay byte-identical.
        let dir = temp_dir("bh-snapshot-over-cap");
        std::fs::write(dir.join("entities.txt"), b"gen1")
            .unwrap();
        let crafted = manifest_with(MAX_SNAPSHOT_FILES + 1);
        std::fs::write(dir.join(MANIFEST_NAME), &crafted)
            .unwrap();
        let problems = verify_snapshot(&dir);
        assert!(
            problems
                .iter()
                .any(|p| p.contains("too many snapshot files")),
            "{problems:?}"
        );
        let (restored, remaining) = recover_snapshot(&dir);
        assert!(restored.is_empty(), "{restored:?}");
        assert!(!remaining.is_empty(), "{remaining:?}");
        assert_eq!(
            std::fs::read_to_string(dir.join(MANIFEST_NAME))
                .unwrap(),
            crafted
        );
        assert_eq!(
            std::fs::read(dir.join("entities.txt")).unwrap(),
            b"gen1"
        );
        let _ = std::fs::remove_dir_all(&dir);

        // Writer side: a set past the cap refuses before
        // writing anything, leaving the previous
        // generation byte-identical and creating none of
        // the new members.
        let dir = temp_dir("bh-snapshot-write-over-cap");
        write_snapshot_set(
            &dir,
            "gen1",
            "world",
            1,
            &[("entities.txt", "gen1")],
            AtomicOptions::default(),
        )
        .unwrap();
        let manifest_before =
            std::fs::read(dir.join(MANIFEST_NAME)).unwrap();
        let names: Vec<String> = (0..=MAX_SNAPSHOT_FILES)
            .map(|i| format!("f{i:04}.txt"))
            .collect();
        let files: Vec<(&str, &str)> = names
            .iter()
            .map(|n| (n.as_str(), "x"))
            .collect();
        let err = write_snapshot_set(
            &dir,
            "gen2",
            "world",
            1,
            &files,
            AtomicOptions::default(),
        )
        .unwrap_err();
        assert!(
            err.to_string()
                .contains("too many snapshot files"),
            "{err}"
        );
        assert_eq!(
            std::fs::read(dir.join(MANIFEST_NAME)).unwrap(),
            manifest_before
        );
        assert_eq!(
            std::fs::read(dir.join("entities.txt")).unwrap(),
            b"gen1"
        );
        assert!(!dir.join("f0000.txt").exists());
        assert!(verify_snapshot(&dir).is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn bh_nbt_collection_duplicate_scans_indexed() {
        // Every NBT collection decoder resolved duplicate
        // identities by scanning the records decoded so
        // far (containers, ender chests, trial/vault,
        // all five scoreboard lists, the scoreboard
        // orphan pass, and unknown-key extra
        // preservation): quadratic decode from one
        // crafted file, well inside the saved-NBT node
        // cap. Index maps now do the lookup; this pins
        // the semantics at a scale where the old scans
        // were the cost: last wins in the first slot,
        // triggers kept once, orphans kept + reported,
        // error count/order unchanged.
        const N: i32 = 3000;

        // Containers + ender chests.
        let mut containers: Vec<ContainerRecord> = (0..N)
            .map(|i| ContainerRecord {
                kind: "Chest".into(),
                x: i,
                ..ContainerRecord::default()
            })
            .collect();
        containers.push(ContainerRecord {
            kind: "Furnace".into(),
            x: 0,
            custom_name: Some("last".into()),
            ..ContainerRecord::default()
        });
        let mut ender: Vec<EnderChestRecord> = (0..N)
            .map(|i| EnderChestRecord {
                player: format!("p{i:05}"),
                slots: Vec::new(),
            })
            .collect();
        ender.push(EnderChestRecord {
            player: "p00000".into(),
            slots: vec![None, None],
        });
        let bytes =
            encode_containers_nbt(&containers, &ender).unwrap();
        let (got_c, got_e, errors) =
            decode_containers_nbt(&bytes).unwrap();
        assert_eq!(got_c.len(), N as usize);
        assert_eq!(got_c[0].kind, "Furnace");
        assert_eq!(got_c[0].custom_name.as_deref(), Some("last"));
        assert_eq!(got_e.len(), N as usize);
        assert_eq!(got_e[0].slots.len(), 2);
        assert_eq!(errors.len(), 2, "{errors:?}");
        assert!(errors[0].contains("duplicate position"));
        assert!(errors[1].contains("duplicate player"));

        // Trial spawners + vaults.
        let mut trials: Vec<TrialSpawnerStateRecord> = (0..N)
            .map(|i| TrialSpawnerStateRecord {
                key: format!("t{i:05}"),
                mob: "zombie".into(),
                phase: TRIAL_PHASE_WAITING_FOR_PLAYERS,
                ..TrialSpawnerStateRecord::default()
            })
            .collect();
        trials.push(TrialSpawnerStateRecord {
            key: "t00000".into(),
            mob: "zombie".into(),
            phase: TRIAL_PHASE_COOLDOWN,
            ..TrialSpawnerStateRecord::default()
        });
        let mut vaults: Vec<VaultStateRecord> = (0..N)
            .map(|i| VaultStateRecord {
                key: format!("v{i:05}"),
                ..VaultStateRecord::default()
            })
            .collect();
        vaults.push(VaultStateRecord {
            key: "v00000".into(),
            ominous: true,
            ..VaultStateRecord::default()
        });
        let bytes =
            encode_trial_vault_state_nbt(&trials, &vaults)
                .unwrap();
        let (got_t, got_v, errors) =
            decode_trial_vault_state_nbt(&bytes).unwrap();
        assert_eq!(got_t.len(), N as usize);
        assert_eq!(got_t[0].phase, TRIAL_PHASE_COOLDOWN);
        assert_eq!(got_v.len(), N as usize);
        assert!(got_v[0].ominous);
        assert_eq!(errors.len(), 2, "{errors:?}");

        // Scoreboard: all five lists + orphan pass.
        let mut board = ScoreboardRecord::default();
        for i in 0..N {
            board.objectives.push(ObjectiveRecord {
                name: format!("o{i:05}"),
                criteria: "dummy".into(),
                ..ObjectiveRecord::default()
            });
            board.scores.push(ScoreRecord {
                objective: format!("o{i:05}"),
                holder: "h".into(),
                value: i,
                ..ScoreRecord::default()
            });
            board.display.push(ScoreDisplayRecord {
                slot: format!("s{i:05}"),
                objective: "o00000".into(),
                ..ScoreDisplayRecord::default()
            });
            board.teams.push(TeamRecord {
                name: format!("team{i:05}"),
                ..TeamRecord::default()
            });
            board.trigger_enabled.push(TriggerEnableRecord {
                objective: "o00000".into(),
                holder: format!("p{i:05}"),
                ..TriggerEnableRecord::default()
            });
        }
        board.objectives.push(ObjectiveRecord {
            name: "o00000".into(),
            criteria: "trigger".into(),
            display: "last".into(),
            ..ObjectiveRecord::default()
        });
        board.scores.push(ScoreRecord {
            objective: "o00000".into(),
            holder: "h".into(),
            value: -7,
            ..ScoreRecord::default()
        });
        board.scores.push(ScoreRecord {
            objective: "ghost".into(),
            holder: "g".into(),
            value: 1,
            ..ScoreRecord::default()
        });
        board.display.push(ScoreDisplayRecord {
            slot: "s00000".into(),
            objective: "o00001".into(),
            ..ScoreDisplayRecord::default()
        });
        board.teams.push(TeamRecord {
            name: "team00000".into(),
            display: "last".into(),
            ..TeamRecord::default()
        });
        board.trigger_enabled.push(TriggerEnableRecord {
            objective: "o00000".into(),
            holder: "p00000".into(),
            ..TriggerEnableRecord::default()
        });
        board.trigger_enabled.push(TriggerEnableRecord {
            objective: "o00001".into(),
            holder: "p00000".into(),
            ..TriggerEnableRecord::default()
        });
        board.trigger_enabled.push(TriggerEnableRecord {
            objective: "ghost".into(),
            holder: "g".into(),
            ..TriggerEnableRecord::default()
        });
        let bytes = encode_scoreboard_nbt(&board).unwrap();
        let (got, errors) = decode_scoreboard_nbt(&bytes).unwrap();
        assert_eq!(got.objectives.len(), N as usize);
        assert_eq!(got.objectives[0].criteria, "trigger");
        assert_eq!(got.objectives[0].display, "last");
        assert_eq!(got.scores.len(), N as usize + 1);
        assert_eq!(
            got.scores.iter()
                .find(|s| s.objective == "o00000")
                .map(|s| s.value),
            Some(-7));
        assert_eq!(got.display.len(), N as usize);
        assert_eq!(got.display[0].objective, "o00001");
        assert_eq!(got.teams.len(), N as usize);
        assert_eq!(got.teams[0].display, "last");
        assert_eq!(got.trigger_enabled.len(), N as usize + 2);
        // 5 duplicate reports, then orphan score, then
        // orphan trigger + trigger criteria (the encode
        // sort puts "ghost" before "o00001"), in order.
        assert_eq!(errors.len(), 8, "{errors:?}");
        assert!(errors[0].contains("objective"), "{errors:?}");
        assert!(errors[1].contains("score"), "{errors:?}");
        assert!(errors[2].contains("display"), "{errors:?}");
        assert!(errors[3].contains("team"), "{errors:?}");
        assert!(errors[4].contains("trigger"), "{errors:?}");
        assert!(errors[5].contains("unknown objective"));
        assert!(errors[6].contains("unknown objective"));
        assert!(errors[7].contains("not trigger"));

        // Unknown-key extra preservation: an already
        // represented key is kept once, verbatim, and
        // the rest append in map order.
        let map: nbt::Compound = (0..N)
            .map(|i| {
                (format!("k{i:05}").into(), nbt::Tag::Int(i))
            })
            .collect();
        let represented = format!(
            "{NBT_EXTRA_PREFIX}{}",
            hex_encode(b"k00000"));
        let mut extra: Vec<(String, String)> =
            vec![(represented.clone(), "keep".into())];
        for i in 0..N {
            extra.push((format!("unrelated-{i:05}"), "x".into()));
        }
        nbt_unknown_to_extra(&map, &[], &mut extra);
        assert_eq!(extra.len(), 2 * N as usize);
        assert_eq!(
            extra.iter()
                .filter(|(k, _)| *k == represented)
                .count(),
            1);
        assert_eq!(extra[0].1, "keep");
    }

    #[test]
    fn bh_position_triples_reject_extra_component() {
        // A position is exactly three components in every
        // representation the writer emits. A fourth
        // component (or trailing comma) used to be
        // silently truncated, so a corrupt player
        // `position=` loaded its first three numbers
        // instead of refusing and healing from `.bak`,
        // and a corrupt entity/villager/NBT position
        // likewise invented a plausible triple.
        let map = parse_kv("position=1,2,3\n");
        assert_eq!(get_pos(&map, "position"), Some([1.0, 2.0, 3.0]));
        for bad in ["1,2,3,4", "1,2,3,", "1,2"] {
            let map = parse_kv(&format!("position={bad}\n"));
            assert_eq!(get_pos(&map, "position"), None, "{bad}");
        }
        assert!(PlayerRecord::decode(
            "username=X\nposition=1,2,3,4\n")
            .is_err());
        assert_eq!(parse_block_pos("1,64,-3"), Some([1, 64, -3]));
        assert_eq!(parse_block_pos("1,64,-3,9"), None);
        assert_eq!(parse_block_pos("1,64,-3,"), None);
        let three = nbt_doubles(&[1.0, 64.0, -3.0]);
        assert_eq!(nbt_pos3(Some(&three)), Some([1.0, 64.0, -3.0]));
        let four = nbt_doubles(&[1.0, 64.0, -3.0, 9.0]);
        assert_eq!(nbt_pos3(Some(&four)), None);
        let two = nbt_doubles(&[1.0, 64.0]);
        assert_eq!(nbt_pos3(Some(&two)), None);
    }

    #[test]
    fn bh_load_decodes_recovered_copy_once() {
        // Every loader validated by decoding the whole
        // copy, discarded the record, then decoded the
        // same bytes again to return it (twice the parse
        // on each player/world/entities/containers load,
        // three times with a `.bak` probe). The decoded
        // value is kept now; a counting decoder pins the
        // call count per shape, and the refusal/recovery
        // semantics stay exactly as before.
        let dir = temp_dir("decode-once");
        let path = dir.join("records.nbt");
        let bak = backup_path(&path);
        let calls = std::cell::Cell::new(0usize);
        let decode = |bytes: &[u8]| -> Result<&'static str, String> {
            calls.set(calls.get() + 1);
            match bytes {
                b"main" => Ok("main"),
                b"bak" => Ok("bak"),
                b"newer" => Err(format!(
                    "{SAVE_VERSION_REFUSED_PREFIX}test axis"
                )),
                _ => Err("torn".to_string()),
            }
        };

        // Main only: one decode, not validate + re-decode.
        std::fs::write(&path, b"main").unwrap();
        let found = load_nbt_file(&path, &decode)
            .unwrap()
            .unwrap();
        assert_eq!(found, ("main", RecoverySource::Main));
        assert_eq!(calls.get(), 1);

        // Valid main + valid .bak: main decode + the
        // .bak refusal probe, no third decode.
        calls.set(0);
        std::fs::write(&bak, b"bak").unwrap();
        let found = load_nbt_file(&path, &decode)
            .unwrap()
            .unwrap();
        assert_eq!(found, ("main", RecoverySource::Main));
        assert_eq!(calls.get(), 2);

        // Torn main + valid .bak: each copy decoded
        // once, backup value returned and main healed.
        calls.set(0);
        std::fs::write(&path, b"torn").unwrap();
        let found = load_nbt_file(&path, &decode)
            .unwrap()
            .unwrap();
        assert_eq!(found, ("bak", RecoverySource::Backup));
        assert_eq!(calls.get(), 2);
        assert_eq!(std::fs::read(&path).unwrap(), b"bak");

        // Valid main + version-refused .bak still
        // refuses, after exactly the two probes.
        calls.set(0);
        std::fs::write(&path, b"main").unwrap();
        std::fs::write(&bak, b"newer").unwrap();
        let err = load_nbt_file(&path, &decode).unwrap_err();
        assert!(is_save_version_refused(&err), "{err}");
        assert_eq!(calls.get(), 2);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn bh_escape_into_byte_scan_exact() {
        // Byte-scan escape_into / one-pass escape_key /
        // in-place render_kv + push_list must stay
        // byte-identical to the old char loop, including
        // multibyte runs around specials and '=' staying
        // literal outside keys.
        let raw = "a b,c|d;e%f\tg\nh\ri=jé k";
        assert_eq!(
            escape(raw),
            "a%20b%2Cc%7Cd%3Be%25f%09g%0Ah%0Di=jé%20k"
        );
        assert_eq!(
            escape_key(raw),
            "a%20b%2Cc%7Cd%3Be%25f%09g%0Ah%0Di%3Djé%20k"
        );
        let mut out = String::from("pre:");
        escape_into(&mut out, raw);
        assert_eq!(out, format!("pre:{}", escape(raw)));
        assert_eq!(escape(""), "");
        assert_eq!(escape("éé"), "éé");
        let pairs = vec![
            ("k".to_string(), raw.to_string()),
            ("empty".to_string(), String::new()),
        ];
        assert_eq!(
            render_kv(&pairs),
            format!("k={}\nempty=\n", escape(raw))
        );
        let items: Vec<String> = ["a,b", " c ", "", "é;x=y", "%20"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        let mut list_pairs = Vec::new();
        push_list(&mut list_pairs, "tags", &items);
        // Exact double-escaped bytes, not just the
        // round-trip below: ',' -> %252C, ' ' -> %2520,
        // ';' -> %253B, a literal "%20" -> %252520, and
        // '=' stays literal outside keys.
        assert_eq!(
            list_pairs[0].1,
            "a%252Cb,%2520c%2520,,é%253Bx=y,%252520"
        );
        let map = parse_kv(&render_kv(&list_pairs));
        assert_eq!(take_list(&map, "tags"), items);
    }

    #[test]
    fn bh_entities_borrowed_sections_and_envelope_crlf() {
        // Borrowed section slices in decode_entities and
        // the Cow payload in unwrap_envelope_for must keep
        // the exact old semantics: preamble lines without
        // '=' dropped, header section skipped, a
        // blank-lines-only section errors at its index,
        // adjacent markers consume no index, a spaced
        // marker still splits, a final line without a
        // newline still decodes, and CRLF (whole file or
        // payload-only under an LF separator) normalises
        // to the LF payload the header checksummed.
        let payload = format!(
            "preamble without equals\n\
             version={FORMAT_VERSION}\ncount=4\n\
             [entity]\nkind=minecraft:cow\nposition=1,64,2\n\
             [entity]\n\n\
             [entity]\n  [entity]  \n\
             kind=minecraft:pig\nposition=3,64,4"
        );
        let text = wrap_envelope("entities", &payload);
        assert_eq!(
            unwrap_envelope(&text).unwrap(),
            (payload.clone(), false)
        );
        let (records, errors) =
            decode_entities(&text).unwrap();
        let kinds: Vec<&str> =
            records.iter().map(|r| r.kind.as_str()).collect();
        assert_eq!(
            kinds,
            vec!["minecraft:cow", "minecraft:pig"]
        );
        assert_eq!(records[0].position, [1.0, 64.0, 2.0]);
        assert_eq!(records[1].position, [3.0, 64.0, 4.0]);
        assert_eq!(
            errors,
            vec!["entity 1: entity record missing kind"]
        );

        let crlf = text.replace('\n', "\r\n");
        assert_eq!(
            unwrap_envelope(&crlf).unwrap(),
            (payload.clone(), false)
        );
        assert_eq!(
            decode_entities(&crlf).unwrap(),
            (records.clone(), errors.clone())
        );
        let (head, tail) = text.split_once("---\n").unwrap();
        let mixed = format!(
            "{head}---\n{}",
            tail.replace('\n', "\r\n")
        );
        assert_eq!(
            unwrap_envelope(&mixed).unwrap(),
            (payload, false)
        );
        assert_eq!(
            decode_entities(&mixed).unwrap(),
            (records, errors)
        );

        // No marker at all: a kind-bearing first section
        // is a record, never skipped as the file header.
        let bare = wrap_envelope(
            "entities",
            &format!(
                "version={FORMAT_VERSION}\n\
                 kind=minecraft:cow\nposition=5,64,6\n"
            ),
        );
        let (records, errors) =
            decode_entities(&bare).unwrap();
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(records.len(), 1);
        assert_eq!(records[0].position, [5.0, 64.0, 6.0]);
    }
}
