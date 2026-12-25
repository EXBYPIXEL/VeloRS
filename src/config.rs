//! velors server configuration: `server.properties` + data-directory
//! layout (plugins/, datapacks/, worlds/, ...).
//!
//! Loading order (later wins): built-in defaults, then
//! `<data-dir>/server.properties` (created with comments on first run),
//! then `VELORS_*` env vars — `VELORS_<KEY>` (`-` -> `_`) for every
//! property, legacy `POCKETRUST_*` fallback, short aliases
//! VELORS_PORT/SEED/THREADS/NAME last — then CLI
//! `velors [port] [--data-dir <path>]`.
//!
//! Data directory precedence: `--data-dir` CLI, then
//! `VELORS_DATA_DIR`, then the Android app-private storage hint
//! (Java passes `getFilesDir()` via JNI, see lib.rs), then an
//! existing install in the working directory (back-compat), then
//! the folder beside the executable -- an existing install
//! there (the shipped zip), or a fresh portable server folder
//! created there on first run, so running the binary in an
//! empty folder creates server.properties, worlds/, plugins/,
//! logs/ and the rest right beside it on Windows, Linux and
//! macOS alike. Only when the executable folder is unusable
//! (system bin dir, Program Files, macOS .app bundle, not
//! writable) does a fresh desktop install fall back to the
//! per-OS data directory (Windows `%APPDATA%\velors`, macOS
//! `~/Library/Application Support/velors`, Linux
//! `$XDG_DATA_HOME/velors` or `~/.local/share/velors`); see
//! [`persistence::resolve_data_dir`]. `/reload` re-reads
//! server.properties live; properties that need a restart (port,
//! threads, seed...) are reported by name instead of silently ignored.
//!
//! [`PROPERTIES`] in this file is the single table for the
//! rendered default file and the env-var names; the `apply` /
//! `value_of` match arms below are hand-maintained in this
//! same file (there is no generator) and must change with
//! the table -- the round-trip tests pin them together.
//!
//! The 25 BDS keys velors once lacked ([`BDS_KEYS`]:
//! server-portv6, texturepack-required,
//! enable-lan-visibility, server-authoritative-movement +
//! player-movement-*, correct-player-movement,
//! server-authoritative-block-breaking, chat-restriction,
//! disable-player-interaction,
//! client-side-chunk-generation-enabled, block-network-ids-
//! are-hashes, compression-algorithm, emit-server-telemetry,
//! allow-*-script-debugging, content-log-*, disable-persona,
//! disable-custom-skins, server-build-radius-ratio,
//! script-debugger-auto-attach) parse/render/env/reload at
//! their BDS vanilla defaults, so a pasted BDS file's
//! uncommented keys no longer error here. (Commented BDS
//! keys -- script-watchdog-*, diagnostics-capture-*,
//! script-debugger-passcode/address/timeout,
//! force-inbound-debug-port -- are NOT modelled; uncommenting
//! one still errors as unknown rather than being silently
//! swallowed. No key is invented: every [`BDS_KEYS`] entry
//! is a real BDS `server.properties` key, and velors-only
//! keys are never labelled BDS.) Server-ready API: server.rs
//! consumes them through the typed [`Config::bds_settings`]
//! snapshot ([`BdsSettings`] +
//! [`ServerAuthoritativeMovement`] / [`ChatRestriction`] /
//! [`CompressionAlgorithm`] / [`ContentLogLevel`] /
//! [`ScriptDebuggerAutoAttach`]), never by re-parsing the
//! stored strings; the snapshot normalises even direct field
//! writes. Only server-portv6 needs a restart
//! ([`BDS_RESTART_KEYS`]); the other 24 are live on /reload.
//! Consumption census (re-grepped this lane, src/ outside
//! this file): wired = server-portv6 (v6 bind),
//! enable-lan-visibility (LAN pong gate + StartGame),
//! chat-restriction /
//! client-side-chunk-generation-enabled (wire value +
//! the server-build-radius-ratio gate below) via
//! packets::StartGameConfig::from_config,
//! texturepack-required / disable-player-interaction /
//! block-network-ids-are-hashes /
//! server-authoritative-movement /
//! server-authoritative-block-breaking (wire value
//! only, enforcement parse-only, see below) via the
//! same StartGame snapshot,
//! chat-restriction again via [`Config::chat_allowed`],
//! compression-algorithm via
//! [`Config::effective_compression_algorithm`] (snappy
//! falls back to zlib in server.rs, logged there), and
//! server-build-radius-ratio via server.rs
//! server_build_radius in send_chunks (narrows the
//! streamed radius, floor 2, only when client-side
//! chunk generation is on; Disabled = unchanged).
//! Parse-only but warned by name in server.rs
//! log_bds_snapshot when non-default:
//! texturepack-required=true (no packs are sent, the
//! pack info/stack packets are empty, so nothing is
//! delivered or rejected), block-network-ids-are-
//! hashes=false (the encoder always produces hash
//! runtime ids; false only flips the advertised
//! byte), the movement thresholds +
//! correct-player-movement,
//! server-authoritative-block-breaking enforcement,
//! disable-player-interaction enforcement,
//! emit-server-telemetry, allow-*-script-debugging and
//! script-debugger-auto-attach (cross-validated against
//! the allow-* keys and warned there, but no script
//! engine/debugger attaches and no socket opens).
//! Zero consumers anywhere (stored/typed only): the
//! five [`BDS_UNCONSUMED_KEYS`] (content-log-*,
//! disable-persona, disable-custom-skins). They are
//! still named when non-default: log_bds_snapshot calls
//! [`Config::bds_unconsumed_non_default_keys`] and
//! [`Config::parse_only_non_default_keys`] at startup
//! and on /reload (re-grepped this lane; the ratio and
//! script-debugger filters there are now no-ops).
//! Owed, server/packets lanes: wire those five,
//! movement/block-breaking enforcement, telemetry,
//! script-debugger attach, resource-pack delivery
//! behind texturepack-required, and a non-hash
//! runtime-id encoder behind
//! block-network-ids-are-hashes=false.
//!
//! Full-key census (150 PROPERTIES, re-grepped this lane
//! src/ outside this file, field + typed-getter uses):
//! every key reaches a consumer except the five above.
//! `flat-biome` / `checkerboard-biomes` are routed by
//! server.rs into production chunk generation (flat
//! install + checkerboard chunk seam, below), so they
//! are no longer in the parse-only census.
//! Indirect-but-live: generation/structures/caves/ores/
//! trees/decoration via [`Config::gen_options`] (World
//! apply_config on /reload), chat-enabled via
//! [`Config::chat_allowed`], network-compression-enabled
//! via [`Config::effective_compression_algorithm`],
//! save-backups via [`Config::atomic_options`],
//! persistence-format via writes/reads_*_state, and
//! datapacks/resource-packs/behavior-packs-enabled via
//! ensure_layout's scan gate in this file (count only;
//! pack loading/sending still a later phase, as their
//! comments say). Those three scan gates,
//! client-side-chunk-generation-enabled and (found by
//! the description audit, re-grepped this lane)
//! command-blocks-enabled are deliberately NOT in the
//! parse-only census: their default is true and the
//! non-default false is the honoured direction (scan
//! off; client-gen byte off + ratio narrowing off,
//! full stream; operator interaction with command
//! blocks off -- server.rs can_interact is its only
//! consumer, and the redstone command-block trigger
//! has no server execution consumer anywhere in src/,
//! so true does not make command blocks run), so
//! census membership would warn exactly the value
//! that works and stay silent on the default-true
//! limit. That limit is labelled scan-only /
//! does-not-reduce-streaming / interaction-gate-only
//! in their rendered comments instead, and pinned by
//! test. allow-cheats is likewise live but narrower
//! than its old comment claimed: false refuses
//! non-ops built-in in-game commands only (operators
//! unaffected; /plugins + plugin commands run before
//! the gate in server.rs execute_command).
//! Warn/wire-only, not enforced:
//! online-mode=true is rejected fail-closed by
//! [`Config::apply`] with
//! [`ONLINE_MODE_AUTH_UNVERIFIED_ERROR`] (Xbox Live
//! authentication is not implemented/unverified, so
//! accepting it would describe offline, unverified
//! logins as secure); it stays in the census below
//! only so a direct field write is still named by
//! [`Config::parse_only_non_default_keys`] and
//! [`Config::online_mode_insecure_warning`]. The
//! offline default (false) is unchanged. End-to-end
//! fail-closed is NOT yet wired: this file only
//! refuses true on apply/file/env/reload and names
//! it in the returned config errors; a caller that
//! merely logs those errors and starts anyway (or
//! ignores [`Config::validate_online_mode`] on a
//! direct field write) still serves offline logins.
//! The integrator must abort startup/reload on
//! that named error / validation `Err` -- until
//! then do not claim online-mode is enforced.
//! hardcore (LevelSettings bool only), the movement
//! thresholds, server-authoritative-block-breaking and
//! disable-player-interaction enforcement, telemetry and
//! script-debugging incl. script-debugger-auto-attach.
//! Same class, found by the gamerule-forwarding audit:
//! six gamerule properties are forwarded into the
//! gamerule set sent to clients (server.rs
//! gamerules_from_config) but no server code enforces
//! them -- do-entity-drops (entity drops never gated),
//! command-block-output, send-command-feedback,
//! spawn-radius (respawn is exact world_spawn, no
//! scatter), max-command-chain-length and
//! function-command-limit (no chain/function cap read
//! anywhere in src/). The client-HUD gamerules
//! (show-coordinates/border-effect/days-played/tags,
//! immediate-respawn) stay live: the wire value is
//! what the client itself enforces. Those plus the
//! five are pinned as data
//! in [`PARSE_ONLY_KEYS`] / [`BDS_UNCONSUMED_KEYS`] so a
//! startup/reload warning can name every non-default
//! value that is not fully live in one call
//! ([`Config::parse_only_non_default_keys`] over the
//! 27-key [`ALL_PARSE_ONLY_KEYS`] union, compared
//! semantically through the typed snapshot so direct
//! non-canonical field writes are not falsely named);
//! server.rs log_bds_snapshot calls it (and the
//! unconsumed subset) at startup and on /reload.
//! Startup-precedence census (re-grepped this lane):
//! `difficulty` + the 35 [`GAMERULE_PROPERTY_KEYS`]
//! are enforced, so they stay OUT of the 27-key
//! parse-only census -- but on an EXISTING world a
//! server.properties edit + restart does not apply
//! them: server.rs Game::new seeds gamerules from
//! config, then overwrites them with the persisted
//! `level-state.nbt` gamerules, and takes difficulty
//! from the persisted record (NBT, or the KV
//! fallback; gamerules are NBT-only, so
//! persistence-format=kv has no gamerule shadow).
//! Config seeds a fresh world, and /reload re-seeds
//! difficulty + all 35 from the file (stomping any
//! runtime /gamerule change). Seven keys are
//! double-gated ([`CONFIG_VETO_GAMERULE_KEYS`]: pvp,
//! fall/fire/drowning/freeze-damage,
//! show-death-messages, mob-spawning-enabled --
//! server.rs reads cfg AND the gamerule), so false
//! in the file always blocks while true can still
//! be vetoed by the persisted gamerule at startup;
//! command-blocks-enabled interaction reads cfg
//! only (its persisted gamerule is wire-only, see
//! above). The rendered comments say this per key,
//! pinned by test. Same audit, one-direction
//! numerics: mob-cap-multiplier only ever truncates
//! the spawn list below 1.0 (server.rs has no >1.0
//! branch, so 2-10 spawn exactly like 1), and
//! random-tick-speed parses/clamps to 4096 here but
//! server.rs re-clamps the gamerule to 1000 when
//! feeding block_tick, so 1001-4096 all run as 1000.
//! Clamp census: every numeric key is bounded except
//! the intentionally vanilla-open ones (spawn-
//! protection, max-world-size, function-command-limit,
//! max-command-chain-length, players-sleeping-
//! percentage, spawn/weather intervals -- compare-only
//! or (function/chain caps) not-yet-enforced consumers,
//! huge = never/always); player-idle-timeout
//! gained a 1_000_000-minute ceiling because server.rs
//! multiplies it by 60 in i64, and server-name/motd a
//! 512-char ceiling (per-pong amplifier). The BDS
//! movement thresholds gained `MOVEMENT_*_MAX` ceilings
//! (score/duration 1e12, distance 1e9, in both clamp()
//! and `BdsSettings::normalised`) so the future wiring
//! lane's arithmetic cannot overflow, and -0.0 is
//! canonicalised in the stored fields/ratio string, not
//! only in the snapshot. Reload census (re-grepped):
//! log-*/log-to-file/crash-reports, gamerules,
//! difficulty/gamemode/whitelist, idle/tick/autosave,
//! world gen toggles + max-cached-chunks and the pack
//! scan all re-apply on /reload in server.rs;
//! max-world-size re-applies only when the key itself
//! changed (worldborder_size_on_reload), so returning
//! to 0 restores the huge border and an unrelated
//! reload does not stomp a /worldborder size. The rendered
//! server.properties comments say the same per key
//! (parse-only: NOT enforced/wired/sent yet; unconsumed:
//! stored/typed only), pinned by test so the file an
//! operator actually reads cannot overclaim either.
//! Dead helpers (zero callers, kept for API compat, do
//! NOT treat as wiring): network/chunk/entity_thread_count
//! disagree with server.rs perf::pool_plan auto budget
//! (entity 0 = tick thread there); apply_bds_settings,
//! reads_nbt/kv_state, set_persistence_format,
//! level_state_path, from_env_args likewise unused.
//! Direct-write/operator guards (this lane):
//! [`Config::world_dir`] sanitises level-name itself, so
//! a direct field write cannot escape worlds/ (one
//! direct `worlds.join(&config.level_name)` cleanup in
//! server.rs remains, owed that lane); an empty
//! `VELORS_*` no longer shadows a legacy `POCKETRUST_*`
//! value and env errors name the variable actually
//! read; [`Config::gen_options`] normalises a direct
//! `world_type` write (`FLAT`/`superflat`/` VOID `) the
//! same way value_of renders it, and the legacy
//! thread-count helpers apply the documented 256 cap
//! to direct writes/auto budgets, not only clamp();
//! [`parse_cli`] mirrors main.rs argv validation
//! (unknown/duplicate/port-0/flag-like or
//! space-padded data-dir are errors, a value-less
//! `--port` no longer eats the
//! next flag, `--nogui` accepted) instead of silently
//! ignoring typos; a valid BOM seed.txt holding the
//! manual seed is no longer rewritten every start; and
//! the rendered comments now state the silent clamps
//! (chunk budgets 12-64/9-128, max-players, tick-rate,
//! session-timeout, packet size, thread caps, spawn/
//! weather interval floors, entity visibility,
//! autosave cap) instead of letting an operator value
//! change without a word. A repeated property line
//! (aliases included) still applies last-wins but is
//! named with both line numbers, so an appended
//! override cannot silently shadow an earlier edit;
//! exact-semantics Java/Velors spellings
//! (generate-structures, allow-end,
//! minecraft:normal/flat level types) parse, while
//! Java keys with no velors consumer stay unknown
//! errors; name-list dedup is hash-based with
//! whitespace collapsed to the single-spaced form
//! joining names are compared in; and a whitespace-
//! padded `VELORS_DATA_DIR` is trimmed like every
//! other env value instead of creating a space-named
//! data directory. Reload guards (this lane): a key
//! whose only file line(s) fail to parse keeps its
//! running value on /reload (named, not changed)
//! instead of resetting to the built-in default the
//! fresh config starts from, and a non-default file
//! value shadowed by a `VELORS_*` env var or `--port`
//! is named on load and /reload with its shadower --
//! it applies neither live nor on restart while the
//! override stands, and used to vanish silently
//! (generated default lines shadowed by env stay
//! silent, so the warning means a real edit). The
//! rendered `texturepack-required` and
//! `compression-algorithm` comments now say what is
//! not wired there either (no packs are sent yet;
//! snappy falls back to zlib), matching the
//! parse-only comments. Tracked-set completeness:
//! a malformed line naming a real key (missing `=`,
//! `key: value` / `key value`, junk after the key,
//! including punctuation attached to it such as
//! `gamemode?=survival`) pins that key on /reload
//! like a bad value does, instead of resetting it to
//! the default beside the error; an extended unknown
//! key (`gamemode-extra`) still pins nothing. And
//! the one apply-only alias
//! (`default-player-permission-level`) is tracked as
//! `op-all-players` everywhere -- duplicate lines in
//! either spelling are named, and
//! `VELORS_DEFAULT_PLAYER_PERMISSION_LEVEL` (legacy
//! `POCKETRUST_*` too) is honoured and named as the
//! shadower, with canonical `VELORS_OP_ALL_PLAYERS`
//! winning when both are set. No new property: the
//! alias was already accepted in the file, it was
//! only second-class in tracking/env.
//!
//! Bonus chest: `bonus-chest` ([`BONUS_CHEST_KEY`], default
//! `false`) is a BDS-*style* world-creation key, NOT a real
//! BDS `server.properties` key -- BDS has no such property;
//! in vanilla Bedrock the bonus chest is a world-creation
//! toggle (default off) carried in LevelSettings. This lane
//! parses/renders/env/reloads it and exposes the typed
//! [`Config::bonus_chest_enabled`] getter for the
//! `structures::place_bonus_chest_if_enabled` gate.
//! Wiring status (re-grepped this lane): server.rs DOES
//! stamp it -- fresh world only (no loaded level state,
//! no block edits, no prior fact), before warmup
//! pre-generation, cells through the real edit overlay,
//! loot stored exactly once on the chest block entity,
//! and a `bonus-chest.txt` creation fact persisted on a
//! successful stamp. The fact is now total and read back
//! (re-grepped this lane): server.rs persists it
//! write-if-absent even for disabled/failed/non-fresh
//! creations, reads `bonus-chest.txt` at startup, and
//! send_pre_spawn overrides StartGameConfig.bonus_chest
//! with [`Config::level_settings_bonus_chest_bool`] of
//! that persisted fact -- NOT the live key packets.rs
//! from_config seeds it with. So flipping the key on an
//! existing world (reload pinned, restart included) can
//! no longer advertise a chest the world never got;
//! `None`/false fact advertises `false`.
//! The key is restart-only ([`RESTART_PROPERTIES`]) for
//! the same reason: a `/reload` flip must not desync the
//! live LevelSettings bool from the world that was
//! created.
//!
//! Village siege: `village-siege` ([`VILLAGE_SIEGE_KEY`],
//! default `false`) is velors' own opt-in for the
//! Java/Velors zombie village siege, which Bedrock
//! vanilla does not have -- neither BDS nor Java
//! `server.properties` has this key, and it is not a
//! gamerule. EXBY picked option A (2026-12-18): off by
//! default, live only when an operator explicitly sets
//! `village-siege=true` (env `VELORS_VILLAGE_SIEGE`).
//! This lane parses/renders/env/reloads it (live on
//! /reload, NOT restart-only: the siege gate is built
//! for toggling) and exposes the typed
//! [`Config::village_siege_enabled`] getter; server.rs
//! `SiegeAdapter::siege_config` feeds it to
//! `VillageSiegeConfig::opt_in(..)`, so the production
//! default is the gate's off state and no midnight roll
//! is consumed while off. Never claimed vanilla.
//!
//! Worldgenerator: `worldgenerator`
//! ([`WORLDGENERATOR_KEY`]; aliases `generation-engine`
//! and `generation.engine`; env `VELORS_WORLDGENERATOR`,
//! legacy `VELORS_GENERATION_ENGINE` still honoured)
//! selects the terrain generation engine: `bedrock`
//! (default, the Bedrock Go engine) or `java` (the
//! in-process Velors-copy Rust generation). The old
//! value spellings still parse: `bedrock-go` = `bedrock`,
//! `velors-rust` = `java`. Velors' own key, neither
//! BDS nor Java has it. Restart-only
//! ([`RESTART_PROPERTIES`]): a `/reload` flip is pinned
//! to the running engine and reported changed, never
//! swapped mid-world. This file parses/validates/
//! renders/env/reload-pins it and exposes the typed
//! [`Config::worldgenerator`] getter (plus the
//! [`Config::generation_engine`] alias); server.rs
//! routes it live: `resolve_worldgenerator` reads the
//! getter at startup, stamps `worldgenerator.txt` in
//! the world folder (warning when the selection
//! switches over an existing world -- only chunks
//! generated after the restart use the new engine),
//! and the `World` chunk seam sends normal generation
//! to the Bedrock sidecar under `bedrock` (flat/void/
//! checkerboard and disabled dimensions stay on the
//! java path that defines them; a missing/crashed/
//! timed-out sidecar falls back to java with a loud
//! log and a retry cooldown, never silently) while
//! `java` takes the in-process Velors path. A
//! `/reload` flip is named there and the running
//! engine stays. The PROPERTIES comment is
//! [`WORLDGENERATOR_PROMPT`], EXBY's exact one-line
//! text with nothing added (the renderer's
//! usual ` (restart)` suffix is suppressed for this
//! key only; the restart-only behaviour is unchanged).
//! Invalid values are config errors naming the value,
//! never a silent fallback. A failed first save of
//! `server.properties` (write error, or a non-file
//! squatting on the path) is an [`ensure_layout`]
//! error naming the path and the unsaved
//! `worldgenerator=<value>` selection, never a silent
//! success that reverts on the next restart.
//!
//! Flat biome: `flat-biome` ([`FLAT_BIOME_KEY`], default
//! `plains` = the biome flat worlds have always used, so
//! the default changes nothing) names the biome for
//! `level-type=flat` worlds -- a biome name (`desert`,
//! `minecraft:desert`, the `hell`/`soulsand_valley`
//! aliases) or a decimal Bedrock biome id (`2`), exactly
//! the forms `crate::live48::biome_source::
//! BedrockBiomeSource::flat_from_config` accepts; every
//! value is validated through that constructor here, at
//! parse time, and stored in canonical bare-name form
//! (`minecraft:desert`/`2` -> `desert`, `1` -> `plains`).
//! An invalid value (empty, unknown/foreign-namespace/
//! wrongly-cased name, unknown id) is a clear config
//! error naming the value and keeps the previous value;
//! it never silently becomes plains. The one deliberate
//! exception to clamp()/value_of canonicalisation: a
//! direct field write of an invalid value is preserved
//! verbatim (trimmed), not reset to plains, so
//! [`Config::flat_biome_source`] /
//! [`Config::flat_biome_id`] error on it and the rendered
//! file re-parses with that error named. Restart-only
//! like `level-type` (world-creation option; /reload
//! reports the flip, keeps the running value).
//! Server-routed: server.rs installs
//! [`Config::flat_biome_id`] at its production chunk
//! seam (install/generate/restore on the cached Gen,
//! plus the dimension flat fallback), propagating its
//! error fail-closed instead of substituting plains,
//! so it is out of [`PARSE_ONLY_KEYS`] and a
//! non-default value is no longer named parse-only at
//! startup/reload. Restart-only semantics above are
//! unchanged. `level-type`
//! semantics are otherwise unchanged: setting
//! `flat-biome` alone never makes a world flat.
//!
//! Checkerboard biomes: `checkerboard-biomes`
//! ([`CHECKERBOARD_BIOMES_KEY`], default empty = no
//! checkerboard selected, so the default changes
//! nothing) selects a vanilla checkerboard biome source
//! as `scale=<scale>;<member>[,<member>...]`, e.g.
//! `scale=2;desert,plains`. The scale is required and
//! explicit: a bare member list is refused rather than
//! silently taking the vanilla codec's absent-field
//! default `2`. Members are biome names
//! (`desert`, `minecraft:desert`, the
//! `hell`/`soulsand_valley` aliases) or decimal Bedrock
//! biome ids (`2`), exactly the forms
//! `flat_from_config` accepts; each is resolved to its
//! Bedrock id here, at parse/load time, and the
//! resolved members + scale are passed to
//! `crate::live48::biome_source::
//! validate_checkerboard_config_entry` before anything
//! is stored. Its typed refusal (scale outside
//! `0..=62`, empty member list, unknown member id) and
//! any unknown member name propagate to the config
//! author as a config error naming the value, keeping
//! the previous value -- never clamped, defaulted, or
//! silently dropped. Valid values are stored canonical
//! (`scale=2;desert,plains`: bare names, board order
//! and repeats preserved, since repeats weight the
//! board). Restart-only like `level-type`/`flat-biome`
//! (world-creation option; /reload reports the flip,
//! keeps the running value). Server-routed: server.rs
//! snapshots the value, rebuilds
//! [`Config::checkerboard_source`] per chunk and
//! routes it through the worldgen checkerboard seam
//! at its production chunk entry (spawn search sees
//! the same selection), propagating its error
//! fail-closed instead of substituting a default
//! board, so it is out of [`PARSE_ONLY_KEYS`] and a
//! non-default value is no longer named parse-only at
//! startup/reload. Restart-only semantics above are
//! unchanged. Setting it alone does not change
//! `level-type` semantics.

use std::path::{Path, PathBuf};

/// Crash-safe persistence (atomic writes, backups, player/entity/
/// snapshot formats, per-OS data dirs). Mounted here until lib.rs
/// grows `pub mod persistence;`; then remove this mount so there is
/// exactly one copy of the types.
#[path = "persistence.rs"]
pub mod persistence;

/// User-visible software name (binary, app label, MOTD, banner).
pub const SOFTWARE_NAME: &str = "velors";
/// velors release version: the `VELORS_VERSION` stamp a release
/// build sets from its tag (velors-core `release`, the single
/// owner of release naming), or this package's Cargo version for a
/// build from source.
pub const SOFTWARE_VERSION: &str =
    velors_core::release::version_or(env!("CARGO_PKG_VERSION"));

/// [`SOFTWARE_VERSION`] as operators should read it: a nightly or
/// snapshot build names its date and commit (`Nightly 2026-12-17 ·
/// 0c02067`) so reports say which build they come from.
pub fn software_version_label() -> String {
    velors_core::release::nightly_label()
        .unwrap_or_else(|| SOFTWARE_VERSION.to_owned())
}
pub const PROTOCOL_VERSION: u32 = 766;
pub const MINECRAFT_VERSION: &str = "1.21.50";
pub const RAKNET_PROTOCOL: u8 = 11;
pub const MAGIC: [u8; 16] = [
    0x00, 0xff, 0xff, 0x00, 0xfe, 0xfe, 0xfe, 0xfe,
    0xfd, 0xfd, 0xfd, 0xfd, 0x12, 0x34, 0x56, 0x78,
];
pub const SEA_LEVEL: i32 = 63;
pub const WORLD_SEED: i64 = 20261214;

/// World-generation module toggles passed into worldgen/structures.
/// All default on (full vanilla-style generation); turning one off
/// removes exactly that stage from newly generated chunks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GenOptions {
    pub generation: bool,
    pub structures: bool,
    pub caves: bool,
    pub ores: bool,
    pub trees: bool,
    pub decoration: bool,
    pub flat: bool,
    pub void: bool,
    /// Superflat decoration toggle (vanilla flat
    /// generator settings `decoration`); default off,
    /// matching the classic flat preset. Config key
    /// `flat-decoration` (restart-only).
    pub flat_decoration: bool,
    /// Superflat lakes toggle (vanilla flat generator
    /// settings `lakes`); default off. Config key
    /// `flat-lakes` (restart-only); lake roots dispatch
    /// to the Velors lake body in worldgen.
    pub flat_lakes: bool,
}
impl Default for GenOptions {
    fn default() -> Self {
        GenOptions { generation: true, structures: true, caves: true,
            ores: true, trees: true, decoration: true,
            flat: false, void: false,
            flat_decoration: false, flat_lakes: false }
    }
}
impl GenOptions {
    pub fn is_flat_or_void(&self) -> bool {
        !self.generation || self.flat || self.void
    }
}

/// `server.properties` key for the spawn bonus chest
/// (world-creation option). BDS-style name only: BDS itself
/// has no such property (see the module docs); vanilla
/// Bedrock exposes this as a world-creation toggle, off by
/// default, carried in LevelSettings.
pub const BONUS_CHEST_KEY: &str = "bonus-chest";
/// Vanilla world-creation default: no bonus chest.
pub const BONUS_CHEST_DEFAULT: bool = false;

/// `server.properties` key opting into the Java/Velors
/// zombie village siege (velors' own key -- Bedrock
/// vanilla has no village siege, and neither BDS nor
/// Java `server.properties` has this property; see the
/// module docs). EXBY option A: off by default, only an
/// explicit `village-siege=true` enables it.
pub const VILLAGE_SIEGE_KEY: &str = "village-siege";
/// Option A resting state: siege off, no opt-in given.
pub const VILLAGE_SIEGE_DEFAULT: bool = false;

/// `server.properties` key for the flat-world biome
/// (world-creation option, velors' own key -- neither BDS
/// nor Java server.properties has it; vanilla superflat
/// carries the biome in the generator settings instead).
/// Validated through
/// `crate::live48::biome_source::BedrockBiomeSource::
/// flat_from_config`; server.rs routes the id into
/// flat chunk generation (see the module docs).
pub const FLAT_BIOME_KEY: &str = "flat-biome";
/// Flat worlds have always sampled plains; the default
/// keeps that exactly.
pub const FLAT_BIOME_DEFAULT: &str = "plains";

/// `server.properties` key selecting a checkerboard
/// biome source (world-creation option, velors' own
/// key -- neither BDS nor Java server.properties has
/// it; vanilla carries it in the dimension's biome
/// source instead). Grammar
/// `scale=<scale>;<member>[,<member>...]`; validated
/// through `crate::live48::biome_source::
/// validate_checkerboard_config_entry` at parse/load;
/// server.rs routes the source through its chunk seam
/// (see the module docs).
pub const CHECKERBOARD_BIOMES_KEY: &str =
    "checkerboard-biomes";
/// Empty = no checkerboard selected; the default
/// changes nothing.
pub const CHECKERBOARD_BIOMES_DEFAULT: &str = "";

/// `server.properties` key selecting the terrain
/// generation engine (velors' own key; aliases
/// `generation-engine` and `generation.engine`).
/// Restart-only: see module docs.
pub const WORLDGENERATOR_KEY: &str = "worldgenerator";
/// Resting state: `bedrock`, the Bedrock Go engine.
pub const WORLDGENERATOR_DEFAULT: &str = "bedrock";
/// EXBY's exact one-line prompt/comment for
/// [`WORLDGENERATOR_KEY`], verbatim with nothing added
/// (no space before `(faster)`, no `(restart)` suffix).
/// This const is the single source: the [`PROPERTIES`]
/// comment uses it, and any first-run prompt elsewhere
/// must reference it instead of copying the literal, so
/// the settings file and the prompt cannot drift apart.
pub const WORLDGENERATOR_PROMPT: &str =
    "Select worldgenerator 'bedrock' or 'java'(faster): (default bedrock)";
/// `server.properties` key selecting the mob AI engine,
/// same pattern as [`WORLDGENERATOR_KEY`] (EXBY
/// 2026-12-18: mob AI like generation). Restart-only.
pub const MOBAI_KEY: &str = "mobai";
/// Resting state: `bedrock`, the Bedrock entity engine.
pub const MOBAI_DEFAULT: &str = "bedrock";
/// One-line prompt/comment for [`MOBAI_KEY`], same style
/// as [`WORLDGENERATOR_PROMPT`] with nothing added.
pub const MOBAI_PROMPT: &str =
    "Select mobai 'bedrock' or 'java'(faster): (default bedrock)";
/// Compatibility alias for [`WORLDGENERATOR_KEY`]:
/// the pre-rename constant name, same key.
pub const GENERATION_ENGINE_KEY: &str = WORLDGENERATOR_KEY;
/// Compatibility alias for [`WORLDGENERATOR_DEFAULT`].
pub const GENERATION_ENGINE_DEFAULT: &str =
    WORLDGENERATOR_DEFAULT;

/// Terrain generation engine selected by
/// [`WORLDGENERATOR_KEY`]. Typed so a direct field
/// write cannot hold garbage: the only values are the
/// two engines, and `value_of` renders [`Self::as_str`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GenerationEngine {
    /// Bedrock Go generation engine (default).
    Bedrock,
    /// In-process Velors-copy Rust generation.
    Java,
}

/// Allocation-free equivalent of matching
/// `value.trim().to_ascii_lowercase()` against lowercase
/// `options`: ASCII case-insensitive compare on the
/// trimmed slice, no `String` built per parse. The small
/// enum/bool/difficulty parsers below run per bool/enum
/// key on load/`/reload` and per typed snapshot.
fn eq_any_ascii_case(value: &str, options: &[&str]) -> bool {
    let value = value.trim();
    options
        .iter()
        .any(|option| value.eq_ignore_ascii_case(option))
}

/// Store `canonical` in `field` only when it differs:
/// `clamp()` runs on every `apply()` (once per
/// properties/env line), and the enum-like fields are
/// already canonical after the first pass, so the old
/// unconditional `field = canonical.into()` re-allocated
/// every one of them on every line for no change.
fn set_canonical(field: &mut String, canonical: &str) {
    if field != canonical {
        *field = canonical.to_owned();
    }
}

impl GenerationEngine {
    /// Canonical `server.properties` spelling.
    pub fn as_str(self) -> &'static str {
        match self {
            GenerationEngine::Bedrock => "bedrock",
            GenerationEngine::Java => "java",
        }
    }

    /// Parse a config value (case/space/underscore
    /// tolerant, like every other key); `None` for
    /// anything that is not one of the two engines, so
    /// the caller errors naming the value instead of
    /// silently falling back.
    pub fn parse(value: &str) -> Option<Self> {
        // Canonical spellings, plus the pre-rename value
        // spellings as aliases. The `_` forms are exactly
        // what the old `replace('_', "-")` normalisation
        // accepted for these two hyphenated aliases.
        if eq_any_ascii_case(
            value,
            &["bedrock", "bedrock-go", "bedrock_go"],
        ) {
            Some(GenerationEngine::Bedrock)
        } else if eq_any_ascii_case(
            value,
            &["java", "velors-rust", "velors_rust"],
        ) {
            Some(GenerationEngine::Java)
        } else {
            None
        }
    }
}

impl Default for GenerationEngine {
    fn default() -> Self {
        GenerationEngine::Bedrock
    }
}

/// Platform performance profile (EXBY 2026-12-23):
/// Windows/Linux desktop optimisation is separate from
/// Android. The phone caps exist because the Bedrock
/// client renders on the same SoC (cores reserved for
/// client + tick, low view distance, conservative chunk
/// budgets, capped sidecars); none of them apply on
/// desktop, where pools and sidecars use every core
/// `available_parallelism` reports (see
/// `perf::pool_plan` and the sidecar `GOMAXPROCS` set)
/// and the chunk/view budgets below are desktop-sized.
/// Android values are exactly the previous phone
/// defaults, unchanged. Explicit `server.properties`
/// values always win over these defaults.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PlatformProfile {
    pub name: &'static str,
    pub view_distance: i32,
    pub simulation_distance: i32,
    pub chunk_send_budget: usize,
    pub join_chunk_budget: usize,
    pub max_cached_chunks: usize,
    pub entity_visibility_distance: f64,
    pub mob_cap_multiplier: f64,
}

/// The profile for a platform, split out so both sides
/// are testable on either build target.
pub fn platform_profile(android: bool) -> PlatformProfile {
    if android {
        PlatformProfile {
            name: "android",
            view_distance: 3,
            simulation_distance: 4,
            chunk_send_budget: 12,
            join_chunk_budget: 9,
            max_cached_chunks: 384,
            entity_visibility_distance: 64.0,
            mob_cap_multiplier: 0.7,
        }
    } else {
        PlatformProfile {
            name: "desktop",
            view_distance: 12,
            simulation_distance: 6,
            chunk_send_budget: 32,
            join_chunk_budget: 24,
            max_cached_chunks: 4096,
            entity_visibility_distance: 128.0,
            mob_cap_multiplier: 1.0,
        }
    }
}

/// This build's profile.
pub fn current_platform_profile() -> PlatformProfile {
    platform_profile(cfg!(target_os = "android"))
}

// ---------------------------------------------------------------------------
// BDS 1.21.50 keys: server-ready typed API
// ---------------------------------------------------------------------------

/// The 25 BDS `server.properties` keys added for BDS-file
/// compatibility, in [`PROPERTIES`] order. Every one is a
/// real BDS key (none invented; `bonus-chest` is velors'
/// own and deliberately absent), parses, renders, takes a
/// `VELORS_*` env override and reloads; defaults are the
/// BDS vanilla values (see [`BdsSettings::default`]).
pub const BDS_KEYS: [&str; 25] = [
    "server-portv6",
    "texturepack-required",
    "enable-lan-visibility",
    "server-authoritative-movement",
    "player-movement-score-threshold",
    "player-movement-action-direction-threshold",
    "player-movement-distance-threshold",
    "player-movement-duration-threshold-in-ms",
    "correct-player-movement",
    "server-authoritative-block-breaking",
    "chat-restriction",
    "disable-player-interaction",
    "client-side-chunk-generation-enabled",
    "block-network-ids-are-hashes",
    "compression-algorithm",
    "emit-server-telemetry",
    "allow-outbound-script-debugging",
    "allow-inbound-script-debugging",
    "content-log-file-enabled",
    "content-log-console-output-enabled",
    "content-log-level",
    "disable-persona",
    "disable-custom-skins",
    "server-build-radius-ratio",
    "script-debugger-auto-attach",
];

/// Of [`BDS_KEYS`], only the IPv6 bind port needs a restart;
/// the other 24 apply live on `/reload`. Kept in sync with
/// [`RESTART_PROPERTIES`] by test.
pub const BDS_RESTART_KEYS: [&str; 1] = ["server-portv6"];

/// Of [`BDS_KEYS`], the five with zero consumers anywhere
/// in src/ outside this file (re-grepped this lane): they
/// parse/render/env/reload and type-check through
/// [`BdsSettings`], but nothing enforces them yet.
/// server.rs log_bds_snapshot does name them when
/// non-default, via
/// [`Config::bds_unconsumed_non_default_keys`], so a
/// changed value is never silently believed live.
/// (server-build-radius-ratio left this list when
/// send_chunks started narrowing by it, and
/// script-debugger-auto-attach moved to
/// [`PARSE_ONLY_KEYS`] when log_bds_snapshot started
/// cross-validating/warning it.) Remove a key here only
/// when a real consumer lands.
pub const BDS_UNCONSUMED_KEYS: [&str; 5] = [
    "content-log-file-enabled",
    "content-log-console-output-enabled",
    "content-log-level",
    "disable-persona",
    "disable-custom-skins",
];

/// Named fail-closed error for `online-mode=true`:
/// Xbox Live authentication is not implemented or
/// verified anywhere in velors yet, and logins are
/// offline (identity is taken from the client's
/// claimed name/uuid). Accepting `true` would let an
/// operator believe logins are authenticated/secure
/// when they are not, so [`Config::apply`] refuses it
/// and keeps the previous value; `online-mode=false`
/// (the default) remains the explicit offline mode.
/// Remove this refusal only when real authentication
/// verification is wired into the login path.
pub const ONLINE_MODE_AUTH_UNVERIFIED_ERROR: &str =
    "online-mode=true is not supported: Xbox Live \
     authentication is not implemented/unverified, \
     so logins would remain offline and insecure \
     (identity not verified); refusing to enable \
     online-mode -- set online-mode=false for \
     explicit offline mode";

/// Explicit insecure warning for a config whose
/// `online_mode` field is true despite the
/// [`Config::apply`] refusal (only reachable by a
/// direct field write bypassing apply, or a reload
/// pinning a previously-true running value). Returned
/// by [`Config::online_mode_insecure_warning`]; a
/// caller that sees it must not describe logins as
/// authenticated/secure and should fail closed.
pub const ONLINE_MODE_INSECURE_WARNING: &str =
    "INSECURE: online-mode=true but Xbox Live \
     authentication is not implemented/unverified; \
     logins are offline and identity is not verified";

/// Keys that parse/render/env/reload and may ride the
/// wire (StartGame, or the gamerule set sent to
/// clients) or a startup warning, but whose
/// *enforcement* is
/// not wired yet (full census in the module docs).
/// Distinct from [`BDS_UNCONSUMED_KEYS`] (zero consumers
/// at all): these have a wire/warning/validation
/// consumer, and server.rs log_bds_snapshot names them
/// when non-default. Remove a key only when enforcement
/// lands; [`Config::parse_only_non_default_keys`] is the
/// one-call warning list for startup/reload.
pub const PARSE_ONLY_KEYS: [&str; 22] = [
    "online-mode",
    "hardcore",
    "server-authoritative-movement",
    "player-movement-score-threshold",
    "player-movement-action-direction-threshold",
    "player-movement-distance-threshold",
    "player-movement-duration-threshold-in-ms",
    "correct-player-movement",
    "server-authoritative-block-breaking",
    "disable-player-interaction",
    "emit-server-telemetry",
    "allow-outbound-script-debugging",
    "allow-inbound-script-debugging",
    "script-debugger-auto-attach",
    // Wire byte only: no packs are sent behind
    // texturepack-required=true, and the encoder
    // always produces hash runtime ids behind
    // block-network-ids-are-hashes=false.
    "texturepack-required",
    "block-network-ids-are-hashes",
    // Gamerule-forwarded to clients, server enforcement
    // not wired (see module census).
    "do-entity-drops",
    "command-block-output",
    "send-command-feedback",
    "spawn-radius",
    "max-command-chain-length",
    "function-command-limit",
];

/// Every not-fully-live key in one list:
/// [`PARSE_ONLY_KEYS`] (warn/wire-only) followed by
/// [`BDS_UNCONSUMED_KEYS`] (zero consumers), 27 total.
/// This is the list a startup/reload warning should
/// iterate; [`Config::parse_only_non_default_keys`]
/// filters it to the values an operator actually
/// changed. Order/duplication vs the two source lists
/// is pinned by test, so adding a key to either list
/// without adding it here fails loudly.
pub const ALL_PARSE_ONLY_KEYS: [&str; 27] = [
    "online-mode",
    "hardcore",
    "server-authoritative-movement",
    "player-movement-score-threshold",
    "player-movement-action-direction-threshold",
    "player-movement-distance-threshold",
    "player-movement-duration-threshold-in-ms",
    "correct-player-movement",
    "server-authoritative-block-breaking",
    "disable-player-interaction",
    "emit-server-telemetry",
    "allow-outbound-script-debugging",
    "allow-inbound-script-debugging",
    "script-debugger-auto-attach",
    "texturepack-required",
    "block-network-ids-are-hashes",
    "do-entity-drops",
    "command-block-output",
    "send-command-feedback",
    "spawn-radius",
    "max-command-chain-length",
    "function-command-limit",
    "content-log-file-enabled",
    "content-log-console-output-enabled",
    "content-log-level",
    "disable-persona",
    "disable-custom-skins",
];

/// Compile-time parse-only census pin: `flat-biome` /
/// `checkerboard-biomes` are server-routed into chunk
/// generation, so neither may re-enter the parse-only
/// census; the census is exactly 22 warn/wire-only keys
/// plus the 5 unconsumed keys = the 27-key union, with
/// no duplicates in any list, the two source lists
/// disjoint, and both subsets of the union. A stale
/// census edit fails the build instead of drifting.
/// Census literal-count pin: every count the module
/// census states in prose is asserted here against the
/// literal it names -- 148 [`PROPERTIES`] (the census
/// denominator, previously only a `>= 90` test bound),
/// 25 [`BDS_KEYS`] with 1 restart-only and 24 live on
/// /reload, 35 [`GAMERULE_PROPERTY_KEYS`], 7
/// [`CONFIG_VETO_GAMERULE_KEYS`], and the six
/// gamerule-forwarded keys inside [`PARSE_ONLY_KEYS`]
/// (22 = 14 BDS warn/wire-only + 6 gamerule-forwarded
/// + `online-mode`/`hardcore`). Every census/BDS/
/// gamerule key must also be a real [`PROPERTIES`]
/// key, so a renamed property cannot leave a census
/// entry naming nothing while the counts still match.
/// Arithmetic/exclusion pin (same block): every list
/// is duplicate-free (PROPERTIES keys included), the
/// union is the exact concatenation, each partition
/// sums to its whole (25 BDS = 14 parse-only + 5
/// unconsumed + 6 wired/excluded; 35 gamerules = 6
/// parse-only + 29 live, 7 veto disjoint from the
/// census; 150 = 27 census + 123 excluded; 22
/// restart = 1 BDS + 21 non-BDS, disjoint from the
/// census), and every deliberately excluded key
/// (wired BDS six, reverse-class five, difficulty,
/// bonus-chest, village-siege) stays out of the census
/// by name.
/// Exact-partition pin (same block): membership is
/// checked elementwise, not only by counts, so a
/// same-size swap between classes (wired BDS key into
/// the census, forwarded gamerule swapped for a veto
/// key, census key swapped for an excluded property)
/// fails the build even when every sum still adds up.
const _: () = {
    const fn key_eq(a: &str, b: &str) -> bool {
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
    const fn contains(keys: &[&str], key: &str) -> bool {
        let mut i = 0;
        while i < keys.len() {
            if key_eq(keys[i], key) {
                return true;
            }
            i += 1;
        }
        false
    }
    const fn no_duplicates(keys: &[&str]) -> bool {
        let mut i = 0;
        while i < keys.len() {
            let mut j = i + 1;
            while j < keys.len() {
                if key_eq(keys[i], keys[j]) {
                    return false;
                }
                j += 1;
            }
            i += 1;
        }
        true
    }
    const fn is_subset(sub: &[&str], sup: &[&str]) -> bool {
        let mut i = 0;
        while i < sub.len() {
            if !contains(sup, sub[i]) {
                return false;
            }
            i += 1;
        }
        true
    }
    const fn disjoint(a: &[&str], b: &[&str]) -> bool {
        let mut i = 0;
        while i < a.len() {
            if contains(b, a[i]) {
                return false;
            }
            i += 1;
        }
        true
    }
    assert!(PARSE_ONLY_KEYS.len() == 22);
    assert!(BDS_UNCONSUMED_KEYS.len() == 5);
    assert!(ALL_PARSE_ONLY_KEYS.len() == 27);
    assert!(
        PARSE_ONLY_KEYS.len() + BDS_UNCONSUMED_KEYS.len()
            == ALL_PARSE_ONLY_KEYS.len()
    );
    assert!(!contains(&PARSE_ONLY_KEYS, FLAT_BIOME_KEY));
    assert!(!contains(&BDS_UNCONSUMED_KEYS, FLAT_BIOME_KEY));
    assert!(!contains(&ALL_PARSE_ONLY_KEYS, FLAT_BIOME_KEY));
    assert!(!contains(
        &PARSE_ONLY_KEYS,
        CHECKERBOARD_BIOMES_KEY
    ));
    assert!(!contains(
        &BDS_UNCONSUMED_KEYS,
        CHECKERBOARD_BIOMES_KEY
    ));
    assert!(!contains(
        &ALL_PARSE_ONLY_KEYS,
        CHECKERBOARD_BIOMES_KEY
    ));
    assert!(no_duplicates(&PARSE_ONLY_KEYS));
    assert!(no_duplicates(&BDS_UNCONSUMED_KEYS));
    assert!(no_duplicates(&ALL_PARSE_ONLY_KEYS));
    assert!(disjoint(&PARSE_ONLY_KEYS, &BDS_UNCONSUMED_KEYS));
    assert!(is_subset(&PARSE_ONLY_KEYS, &ALL_PARSE_ONLY_KEYS));
    assert!(is_subset(
        &BDS_UNCONSUMED_KEYS,
        &ALL_PARSE_ONLY_KEYS
    ));
    const fn intersection_count(a: &[&str], b: &[&str]) -> usize {
        let mut n = 0;
        let mut i = 0;
        while i < a.len() {
            if contains(b, a[i]) {
                n += 1;
            }
            i += 1;
        }
        n
    }
    const fn is_property(key: &str) -> bool {
        let mut i = 0;
        while i < PROPERTIES.len() {
            if key_eq(PROPERTIES[i].1, key) {
                return true;
            }
            i += 1;
        }
        false
    }
    const fn all_properties(keys: &[&str]) -> bool {
        let mut i = 0;
        while i < keys.len() {
            if !is_property(keys[i]) {
                return false;
            }
            i += 1;
        }
        true
    }
    // Literal counts named in the module census prose.
    assert!(PROPERTIES.len() == 150);
    assert!(BDS_KEYS.len() == 25);
    assert!(BDS_RESTART_KEYS.len() == 1);
    assert!(BDS_KEYS.len() - BDS_RESTART_KEYS.len() == 24);
    assert!(GAMERULE_PROPERTY_KEYS.len() == 35);
    assert!(CONFIG_VETO_GAMERULE_KEYS.len() == 7);
    assert!(is_subset(
        &BDS_RESTART_KEYS,
        &BDS_KEYS
    ));
    assert!(is_subset(
        &BDS_UNCONSUMED_KEYS,
        &BDS_KEYS
    ));
    assert!(is_subset(
        &CONFIG_VETO_GAMERULE_KEYS,
        &GAMERULE_PROPERTY_KEYS
    ));
    // 22 = 14 BDS warn/wire-only + 6 gamerule-forwarded
    // + online-mode/hardcore (in neither source list).
    assert!(
        intersection_count(&PARSE_ONLY_KEYS, &BDS_KEYS) == 14
    );
    assert!(
        intersection_count(
            &PARSE_ONLY_KEYS,
            &GAMERULE_PROPERTY_KEYS
        ) == 6
    );
    assert!(contains(&PARSE_ONLY_KEYS, "online-mode"));
    assert!(contains(&PARSE_ONLY_KEYS, "hardcore"));
    assert!(!contains(&BDS_KEYS, "online-mode"));
    assert!(!contains(&BDS_KEYS, "hardcore"));
    assert!(!contains(
        &GAMERULE_PROPERTY_KEYS,
        "online-mode"
    ));
    assert!(!contains(
        &GAMERULE_PROPERTY_KEYS,
        "hardcore"
    ));
    // No census entry may name a non-property.
    assert!(all_properties(&ALL_PARSE_ONLY_KEYS));
    assert!(all_properties(&BDS_KEYS));
    assert!(all_properties(&GAMERULE_PROPERTY_KEYS));
    // --- Arithmetic/exclusion pin, all lists ---
    const fn no_duplicate_properties() -> bool {
        let mut i = 0;
        while i < PROPERTIES.len() {
            let mut j = i + 1;
            while j < PROPERTIES.len() {
                if key_eq(PROPERTIES[i].1, PROPERTIES[j].1) {
                    return false;
                }
                j += 1;
            }
            i += 1;
        }
        true
    }
    const fn union_is_concat() -> bool {
        let mut i = 0;
        while i < PARSE_ONLY_KEYS.len() {
            if !key_eq(ALL_PARSE_ONLY_KEYS[i], PARSE_ONLY_KEYS[i]) {
                return false;
            }
            i += 1;
        }
        let mut j = 0;
        while j < BDS_UNCONSUMED_KEYS.len() {
            if !key_eq(
                ALL_PARSE_ONLY_KEYS[PARSE_ONLY_KEYS.len() + j],
                BDS_UNCONSUMED_KEYS[j],
            ) {
                return false;
            }
            j += 1;
        }
        true
    }
    assert!(no_duplicates(&BDS_KEYS));
    assert!(no_duplicates(&BDS_RESTART_KEYS));
    assert!(no_duplicates(&GAMERULE_PROPERTY_KEYS));
    assert!(no_duplicates(&CONFIG_VETO_GAMERULE_KEYS));
    assert!(no_duplicates(RESTART_PROPERTIES));
    assert!(no_duplicate_properties());
    assert!(union_is_concat());
    assert!(all_properties(&PARSE_ONLY_KEYS));
    assert!(all_properties(&BDS_UNCONSUMED_KEYS));
    assert!(all_properties(&BDS_RESTART_KEYS));
    assert!(all_properties(&CONFIG_VETO_GAMERULE_KEYS));
    assert!(all_properties(RESTART_PROPERTIES));
    // Partitions sum to their wholes; no double-count
    // (BDS and gamerule lists are themselves disjoint).
    assert!(disjoint(&BDS_KEYS, &GAMERULE_PROPERTY_KEYS));
    assert!(
        intersection_count(&PARSE_ONLY_KEYS, &BDS_KEYS)
            + intersection_count(
                &PARSE_ONLY_KEYS,
                &GAMERULE_PROPERTY_KEYS
            )
            + 2
            == PARSE_ONLY_KEYS.len()
    );
    assert!(
        intersection_count(&BDS_KEYS, &ALL_PARSE_ONLY_KEYS) == 19
    );
    assert!(
        intersection_count(&PARSE_ONLY_KEYS, &BDS_KEYS)
            + BDS_UNCONSUMED_KEYS.len()
            + 6
            == BDS_KEYS.len()
    );
    assert!(
        intersection_count(
            &GAMERULE_PROPERTY_KEYS,
            &ALL_PARSE_ONLY_KEYS
        ) == 6
    );
    assert!(GAMERULE_PROPERTY_KEYS.len() - 6 == 29);
    assert!(disjoint(
        &CONFIG_VETO_GAMERULE_KEYS,
        &ALL_PARSE_ONLY_KEYS
    ));
    assert!(
        GAMERULE_PROPERTY_KEYS.len()
            - CONFIG_VETO_GAMERULE_KEYS.len()
            == 28
    );
    assert!(PROPERTIES.len() - ALL_PARSE_ONLY_KEYS.len() == 123);
    assert!(RESTART_PROPERTIES.len() == 23);
    assert!(
        intersection_count(RESTART_PROPERTIES, &BDS_KEYS) == 1
    );
    assert!(RESTART_PROPERTIES.len() - 1 == 22);
    assert!(disjoint(
        RESTART_PROPERTIES,
        &ALL_PARSE_ONLY_KEYS
    ));
    assert!(is_subset(&BDS_RESTART_KEYS, RESTART_PROPERTIES));
    // Excluded by name: the six wired BDS keys are in
    // BDS_KEYS but must never enter the census.
    let wired_bds = [
        "server-portv6",
        "enable-lan-visibility",
        "chat-restriction",
        "client-side-chunk-generation-enabled",
        "compression-algorithm",
        "server-build-radius-ratio",
    ];
    let mut i = 0;
    while i < wired_bds.len() {
        assert!(contains(&BDS_KEYS, wired_bds[i]));
        assert!(!contains(&ALL_PARSE_ONLY_KEYS, wired_bds[i]));
        i += 1;
    }
    // Reverse class + difficulty: real properties,
    // honoured/enforced, so census membership would
    // warn exactly the working value.
    let excluded = [
        "client-side-chunk-generation-enabled",
        "datapacks-enabled",
        "resource-packs-enabled",
        "behavior-packs-enabled",
        "command-blocks-enabled",
        "difficulty",
    ];
    let mut i = 0;
    while i < excluded.len() {
        assert!(is_property(excluded[i]));
        assert!(!contains(&ALL_PARSE_ONLY_KEYS, excluded[i]));
        i += 1;
    }
    // bonus-chest is velors' own, never a BDS key and
    // never census; flat/checkerboard are restart-only
    // generation keys, likewise census-excluded above.
    assert!(is_property(BONUS_CHEST_KEY));
    assert!(!contains(&BDS_KEYS, BONUS_CHEST_KEY));
    assert!(!contains(&ALL_PARSE_ONLY_KEYS, BONUS_CHEST_KEY));
    assert!(contains(RESTART_PROPERTIES, BONUS_CHEST_KEY));
    // village-siege is velors' own opt-in (EXBY option
    // A), never a BDS/gamerule key, never census, and
    // live on /reload (not restart-only): the siege
    // gate toggles without a restart.
    assert!(is_property(VILLAGE_SIEGE_KEY));
    assert!(!contains(&BDS_KEYS, VILLAGE_SIEGE_KEY));
    assert!(!contains(
        &GAMERULE_PROPERTY_KEYS,
        VILLAGE_SIEGE_KEY
    ));
    assert!(!contains(&ALL_PARSE_ONLY_KEYS, VILLAGE_SIEGE_KEY));
    assert!(!contains(RESTART_PROPERTIES, VILLAGE_SIEGE_KEY));
    // worldgenerator is velors' own restart-only
    // selection, never a BDS/gamerule key and never
    // census (census and restart are disjoint above;
    // the restart pin is the safety property).
    assert!(is_property(WORLDGENERATOR_KEY));
    assert!(!contains(&BDS_KEYS, WORLDGENERATOR_KEY));
    assert!(!contains(
        &GAMERULE_PROPERTY_KEYS,
        WORLDGENERATOR_KEY
    ));
    assert!(!contains(
        &ALL_PARSE_ONLY_KEYS,
        WORLDGENERATOR_KEY
    ));
    assert!(contains(
        RESTART_PROPERTIES,
        WORLDGENERATOR_KEY
    ));
    assert!(contains(RESTART_PROPERTIES, FLAT_BIOME_KEY));
    assert!(contains(
        RESTART_PROPERTIES,
        CHECKERBOARD_BIOMES_KEY
    ));
    // --- Exact elementwise partitions ---
    // Counts alone let a same-size swap between two
    // classes pass; membership-per-key does not.
    const fn memberships(
        key: &str,
        a: &[&str],
        b: &[&str],
        c: &[&str],
    ) -> usize {
        contains(a, key) as usize
            + contains(b, key) as usize
            + contains(c, key) as usize
    }
    // 25 BDS = 14 parse-only + 5 unconsumed + 6 wired,
    // each BDS key in exactly one of the three classes.
    let mut i = 0;
    while i < BDS_KEYS.len() {
        assert!(
            memberships(
                BDS_KEYS[i],
                &PARSE_ONLY_KEYS,
                &BDS_UNCONSUMED_KEYS,
                &wired_bds,
            ) == 1
        );
        i += 1;
    }
    // 22 parse-only = 14 BDS + 6 gamerule-forwarded
    // + online-mode/hardcore, exactly one class each
    // (BDS/gamerule disjointness is asserted above).
    let own_pair = ["online-mode", "hardcore"];
    let mut i = 0;
    while i < PARSE_ONLY_KEYS.len() {
        assert!(
            memberships(
                PARSE_ONLY_KEYS[i],
                &BDS_KEYS,
                &GAMERULE_PROPERTY_KEYS,
                &own_pair,
            ) == 1
        );
        i += 1;
    }
    // 35 gamerules = 6 forwarded-but-unenforced (the
    // only gamerules in the census) + 7 config-veto
    // + 22 runtime-only. Forwarded/veto are pinned
    // by exact name, and census membership of every
    // gamerule key is exactly forwarded membership.
    let forwarded = [
        "do-entity-drops",
        "command-block-output",
        "send-command-feedback",
        "spawn-radius",
        "max-command-chain-length",
        "function-command-limit",
    ];
    let veto = [
        "pvp",
        "fall-damage",
        "fire-damage",
        "drowning-damage",
        "freeze-damage",
        "show-death-messages",
        "mob-spawning-enabled",
    ];
    assert!(no_duplicates(&forwarded));
    assert!(no_duplicates(&veto));
    assert!(disjoint(&forwarded, &veto));
    assert!(is_subset(&forwarded, &PARSE_ONLY_KEYS));
    assert!(is_subset(
        &forwarded,
        &GAMERULE_PROPERTY_KEYS
    ));
    assert!(is_subset(
        &veto,
        &CONFIG_VETO_GAMERULE_KEYS
    ));
    assert!(veto.len() == CONFIG_VETO_GAMERULE_KEYS.len());
    assert!(
        forwarded.len() + veto.len() + 22
            == GAMERULE_PROPERTY_KEYS.len()
    );
    let mut i = 0;
    while i < GAMERULE_PROPERTY_KEYS.len() {
        assert!(
            contains(
                &ALL_PARSE_ONLY_KEYS,
                GAMERULE_PROPERTY_KEYS[i],
            ) == contains(&forwarded, GAMERULE_PROPERTY_KEYS[i])
        );
        i += 1;
    }
    // 150 PROPERTIES = 27 census + 123 excluded,
    // counted elementwise over PROPERTIES itself, so
    // the census cannot trade a member for a
    // non-property or a duplicate and keep the sum.
    let mut in_census = 0;
    let mut i = 0;
    while i < PROPERTIES.len() {
        if contains(&ALL_PARSE_ONLY_KEYS, PROPERTIES[i].1) {
            in_census += 1;
        }
        i += 1;
    }
    assert!(in_census == 27);
    assert!(PROPERTIES.len() - in_census == 123);
    // The one BDS restart key is server-portv6 by
    // name (already pinned wired + restart above),
    // not merely some single BDS key.
    assert!(key_eq(BDS_RESTART_KEYS[0], "server-portv6"));
    // Remaining named exclusions: velors' own
    // generation/bonus keys and difficulty are in
    // neither source list nor the census; the three
    // pack scan gates likewise (client-gen is BDS
    // and command-blocks-enabled is a gamerule, both
    // already census-excluded by name above).
    let neither = [
        FLAT_BIOME_KEY,
        CHECKERBOARD_BIOMES_KEY,
        BONUS_CHEST_KEY,
        VILLAGE_SIEGE_KEY,
        "difficulty",
        "datapacks-enabled",
        "resource-packs-enabled",
        "behavior-packs-enabled",
    ];
    let mut i = 0;
    while i < neither.len() {
        assert!(is_property(neither[i]));
        assert!(!contains(&BDS_KEYS, neither[i]));
        assert!(!contains(
            &GAMERULE_PROPERTY_KEYS,
            neither[i]
        ));
        assert!(!contains(&ALL_PARSE_ONLY_KEYS, neither[i]));
        i += 1;
    }
};

/// The 35 Bedrock gamerules that also have a
/// `server.properties` property, in PROPERTIES
/// order. Enforced (or, for the six in
/// [`PARSE_ONLY_KEYS`], forwarded) through the
/// runtime gamerule set server.rs seeds from config
/// via gamerules_from_config -- but at startup on an
/// existing world the persisted `level-state.nbt`
/// gamerules overwrite that seed, so an edit +
/// restart does not apply until /reload re-seeds
/// from the file (module census). `difficulty`
/// behaves the same way via the persisted record.
/// Pinned by test so this list, the rendered
/// comments and docs/CONFIGURATION.md cannot drift
/// back to claiming plain restart-live.
pub const GAMERULE_PROPERTY_KEYS: [&str; 35] = [
    "mob-spawning-enabled",
    "pvp",
    "fall-damage",
    "fire-damage",
    "drowning-damage",
    "freeze-damage",
    "natural-regeneration",
    "keep-inventory",
    "mob-griefing",
    "do-mob-loot",
    "do-tile-drops",
    "do-entity-drops",
    "tnt-explodes",
    "respawn-blocks-explode",
    "show-coordinates",
    "show-death-messages",
    "command-block-output",
    "send-command-feedback",
    "do-insomnia",
    "do-daylight-cycle",
    "do-weather-cycle",
    "do-fire-tick",
    "immediate-respawn",
    "do-limited-crafting",
    "recipes-unlock",
    "show-border-effect",
    "show-days-played",
    "show-recipe-messages",
    "show-tags",
    "function-command-limit",
    "players-sleeping-percentage",
    "random-tick-speed",
    "spawn-radius",
    "max-command-chain-length",
    "command-blocks-enabled",
];

/// Of [`GAMERULE_PROPERTY_KEYS`], the seven server.rs
/// double-gates on cfg AND the runtime gamerule
/// (re-grepped this lane): `false` in
/// server.properties always blocks, while `true`
/// can still be vetoed at startup by a persisted
/// gamerule of false on an existing world. The
/// other gamerule properties read the runtime
/// gamerule only (command-blocks-enabled
/// interaction reads cfg only), so for them the
/// persisted value simply wins at startup.
pub const CONFIG_VETO_GAMERULE_KEYS: [&str; 7] = [
    "pvp",
    "fall-damage",
    "fire-damage",
    "drowning-damage",
    "freeze-damage",
    "show-death-messages",
    "mob-spawning-enabled",
];

/// `server-authoritative-movement` (BDS default
/// `server-auth`). Legacy BDS booleans parse too:
/// `true` = server-auth, `false` = client-auth.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ServerAuthoritativeMovement {
    ClientAuth,
    #[default]
    ServerAuth,
    ServerAuthWithRewind,
}
impl ServerAuthoritativeMovement {
    pub fn parse(v: &str) -> Option<Self> {
        if eq_any_ascii_case(v, &["client-auth", "false"]) {
            Some(Self::ClientAuth)
        } else if eq_any_ascii_case(v, &["server-auth", "true"]) {
            Some(Self::ServerAuth)
        } else if eq_any_ascii_case(
            v,
            &["server-auth-with-rewind"],
        ) {
            Some(Self::ServerAuthWithRewind)
        } else {
            None
        }
    }
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::ClientAuth => "client-auth",
            Self::ServerAuth => "server-auth",
            Self::ServerAuthWithRewind =>
                "server-auth-with-rewind",
        }
    }
    /// Server validates player movement (both server-auth
    /// modes); false only for client-auth.
    pub fn is_server_authoritative(&self) -> bool {
        !matches!(self, Self::ClientAuth)
    }
    /// Movement history is kept so corrections can rewind.
    pub fn uses_rewind(&self) -> bool {
        matches!(self, Self::ServerAuthWithRewind)
    }
}

/// `chat-restriction` (BDS default `None`, spelling kept).
/// `dropped`: chat messages are silently dropped;
/// `disabled`: chat is disabled for clients entirely.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ChatRestriction {
    #[default]
    None,
    Dropped,
    Disabled,
}
impl ChatRestriction {
    pub fn parse(v: &str) -> Option<Self> {
        if eq_any_ascii_case(v, &["none"]) {
            Some(Self::None)
        } else if eq_any_ascii_case(v, &["dropped"]) {
            Some(Self::Dropped)
        } else if eq_any_ascii_case(v, &["disabled"]) {
            Some(Self::Disabled)
        } else {
            None
        }
    }
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::None => "None",
            Self::Dropped => "dropped",
            Self::Disabled => "disabled",
        }
    }
    /// Chat may be broadcast (still gated by `chat-enabled`).
    pub fn allows_chat(&self) -> bool {
        matches!(self, Self::None)
    }
}

/// `compression-algorithm` (BDS default `zlib`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CompressionAlgorithm {
    #[default]
    Zlib,
    Snappy,
    None,
}
impl CompressionAlgorithm {
    pub fn parse(v: &str) -> Option<Self> {
        if eq_any_ascii_case(v, &["zlib"]) {
            Some(Self::Zlib)
        } else if eq_any_ascii_case(v, &["snappy"]) {
            Some(Self::Snappy)
        } else if eq_any_ascii_case(v, &["none"]) {
            Some(Self::None)
        } else {
            None
        }
    }
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Zlib => "zlib",
            Self::Snappy => "snappy",
            Self::None => "none",
        }
    }
}

/// `content-log-level` (BDS default `info`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ContentLogLevel {
    Error,
    Warning,
    #[default]
    Info,
    Verbose,
}
impl ContentLogLevel {
    pub fn parse(v: &str) -> Option<Self> {
        if eq_any_ascii_case(v, &["error"]) {
            Some(Self::Error)
        } else if eq_any_ascii_case(v, &["warning"]) {
            Some(Self::Warning)
        } else if eq_any_ascii_case(v, &["info"]) {
            Some(Self::Info)
        } else if eq_any_ascii_case(v, &["verbose"]) {
            Some(Self::Verbose)
        } else {
            None
        }
    }
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Error => "error",
            Self::Warning => "warning",
            Self::Info => "info",
            Self::Verbose => "verbose",
        }
    }
}

/// `script-debugger-auto-attach` (BDS default `disabled`).
/// `connect`/`listen` also need the matching
/// allow-*-script-debugging key in BDS; that cross-check is
/// the consuming lane's, not config's.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ScriptDebuggerAutoAttach {
    #[default]
    Disabled,
    Connect,
    Listen,
}
impl ScriptDebuggerAutoAttach {
    pub fn parse(v: &str) -> Option<Self> {
        if eq_any_ascii_case(v, &["disabled"]) {
            Some(Self::Disabled)
        } else if eq_any_ascii_case(v, &["connect"]) {
            Some(Self::Connect)
        } else if eq_any_ascii_case(v, &["listen"]) {
            Some(Self::Listen)
        } else {
            None
        }
    }
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Disabled => "disabled",
            Self::Connect => "connect",
            Self::Listen => "listen",
        }
    }
}

/// Typed snapshot of the 25 [`BDS_KEYS`], ready for
/// server.rs to consume in one call:
/// `let bds = config.bds_settings();`
/// Enum-like keys are enums (no string re-parsing at call
/// sites), thresholds are finite/clamped and `port_v6` is
/// never 0, even after direct field writes on [`Config`].
/// `Default` is exactly the BDS 1.21.50 vanilla values.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BdsSettings {
    pub port_v6: u16,
    pub texturepack_required: bool,
    pub enable_lan_visibility: bool,
    pub server_authoritative_movement:
        ServerAuthoritativeMovement,
    pub player_movement_score_threshold: i64,
    pub player_movement_action_direction_threshold: f64,
    pub player_movement_distance_threshold: f64,
    pub player_movement_duration_threshold_in_ms: i64,
    pub correct_player_movement: bool,
    pub server_authoritative_block_breaking: bool,
    pub chat_restriction: ChatRestriction,
    pub disable_player_interaction: bool,
    pub client_side_chunk_generation_enabled: bool,
    pub block_network_ids_are_hashes: bool,
    pub compression_algorithm: CompressionAlgorithm,
    pub emit_server_telemetry: bool,
    pub allow_outbound_script_debugging: bool,
    pub allow_inbound_script_debugging: bool,
    pub content_log_file_enabled: bool,
    pub content_log_console_output_enabled: bool,
    pub content_log_level: ContentLogLevel,
    pub disable_persona: bool,
    pub disable_custom_skins: bool,
    /// `server-build-radius-ratio`: `None` = BDS `Disabled`
    /// (server decides dynamically); `Some(r)` in 0.0..=1.0.
    pub server_build_radius_ratio: Option<f64>,
    pub script_debugger_auto_attach: ScriptDebuggerAutoAttach,
}
impl Default for BdsSettings {
    fn default() -> Self {
        Self {
            port_v6: 19133,
            texturepack_required: false,
            enable_lan_visibility: true,
            server_authoritative_movement:
                ServerAuthoritativeMovement::ServerAuth,
            player_movement_score_threshold: 20,
            player_movement_action_direction_threshold: 0.85,
            player_movement_distance_threshold: 0.3,
            player_movement_duration_threshold_in_ms: 500,
            correct_player_movement: false,
            server_authoritative_block_breaking: false,
            chat_restriction: ChatRestriction::None,
            disable_player_interaction: false,
            client_side_chunk_generation_enabled: true,
            block_network_ids_are_hashes: true,
            compression_algorithm: CompressionAlgorithm::Zlib,
            emit_server_telemetry: false,
            allow_outbound_script_debugging: false,
            allow_inbound_script_debugging: false,
            content_log_file_enabled: false,
            content_log_console_output_enabled: false,
            content_log_level: ContentLogLevel::Info,
            disable_persona: false,
            disable_custom_skins: false,
            server_build_radius_ratio: None,
            script_debugger_auto_attach:
                ScriptDebuggerAutoAttach::Disabled,
        }
    }
}
/// Ceilings for the BDS movement thresholds. They are
/// parse-only today, but the wiring lane will do
/// arithmetic on them (score accumulation, ms -> ticks/
/// `Duration`, squared distance); an `i64::MAX`/`1e308`
/// operator value must not overflow that arithmetic
/// (debug panic / release wrap = instant correction of
/// every player). The caps stay "effectively never" --
/// 1e12 score, ~31 years of ms, 1e9 blocks -- so no
/// plausible BDS file changes meaning.
pub const MOVEMENT_SCORE_THRESHOLD_MAX: i64 = 1_000_000_000_000;
pub const MOVEMENT_DURATION_THRESHOLD_MS_MAX: i64 =
    1_000_000_000_000;
pub const MOVEMENT_DISTANCE_THRESHOLD_MAX: f64 = 1.0e9;

impl BdsSettings {
    /// Normalise in place (same rules as `Config::clamp`):
    /// port 0 -> 19133, thresholds finite and within
    /// 0..=their `MOVEMENT_*_MAX` ceiling, direction
    /// threshold within 0.0..=1.0.
    pub fn normalised(mut self) -> Self {
        if self.port_v6 == 0 {
            self.port_v6 = 19133;
        }
        self.player_movement_score_threshold = self
            .player_movement_score_threshold
            .clamp(0, MOVEMENT_SCORE_THRESHOLD_MAX);
        self.player_movement_duration_threshold_in_ms = self
            .player_movement_duration_threshold_in_ms
            .clamp(0, MOVEMENT_DURATION_THRESHOLD_MS_MAX);
        if !self.player_movement_action_direction_threshold
            .is_finite()
        {
            self.player_movement_action_direction_threshold =
                0.85;
        }
        self.player_movement_action_direction_threshold = self
            .player_movement_action_direction_threshold
            .clamp(0.0, 1.0);
        if !self.player_movement_distance_threshold.is_finite() {
            self.player_movement_distance_threshold = 0.3;
        }
        self.player_movement_distance_threshold = self
            .player_movement_distance_threshold
            .clamp(0.0, MOVEMENT_DISTANCE_THRESHOLD_MAX);
        // -0.0 is a valid threshold but renders/compares
        // as "-0"; canonicalise the sign away.
        if self.player_movement_action_direction_threshold == 0.0 {
            self.player_movement_action_direction_threshold = 0.0;
        }
        if self.player_movement_distance_threshold == 0.0 {
            self.player_movement_distance_threshold = 0.0;
        }
        // Non-finite ratio is not a ratio: fall back to
        // BDS `Disabled`, never propagate NaN to chunk logic.
        self.server_build_radius_ratio =
            self.server_build_radius_ratio
                .filter(|r| r.is_finite())
                .map(|r| {
                    let r = r.clamp(0.0, 1.0);
                    if r == 0.0 { 0.0 } else { r }
                });
        self
    }
    /// Snap-to-server correction actually applies: BDS only
    /// corrects under server-authoritative movement, so
    /// `correct-player-movement=true` with client-auth is a
    /// no-op rather than a client fight.
    pub fn movement_correction_enabled(&self) -> bool {
        self.correct_player_movement
            && self.server_authoritative_movement
                .is_server_authoritative()
    }
    /// Either script-debugger direction is allowed.
    pub fn script_debugging_allowed(&self) -> bool {
        self.allow_outbound_script_debugging
            || self.allow_inbound_script_debugging
    }
    /// True when every key still holds its BDS vanilla
    /// default (startup-log / support-report helper).
    pub fn is_vanilla_default(&self) -> bool {
        *self == Self::default()
    }
}

#[derive(Clone, Debug)]
pub struct Config {
    // -- Server identity & access
    pub server_name: String,
    pub motd: String,
    pub max_players: u32,
    /// Requested Xbox Live authentication. NOT
    /// implemented/unverified: [`Config::apply`]
    /// rejects `online-mode=true` fail-closed with
    /// [`ONLINE_MODE_AUTH_UNVERIFIED_ERROR`], so this
    /// is false on every file/env/reload path and the
    /// default. A direct write of true is not secure
    /// or authenticated -- see
    /// [`Config::online_mode_insecure_warning`].
    pub online_mode: bool,
    pub white_list: bool,
    pub op_all_players: bool,
    pub allow_cheats: bool,
    // -- World
    pub level_name: String,
    pub world_seed: i64,
    /// True when level-seed was set manually (properties/env).
    /// Empty level-seed parses to a random i64 seed (vanilla);
    /// resolve_world_seed persists it in
    /// worlds/<level-name>/seed.txt for a new world and reuses
    /// the persisted seed on later starts.
    pub seed_specified: bool,
    /// How world_seed was resolved: manual|persisted|random|default.
    pub seed_source: String,
    pub world_type: String,
    /// Biome for `level-type=flat` worlds (`flat-biome`,
    /// default `plains` = unchanged flat biome), stored
    /// in canonical bare-name form. Read it through
    /// [`Config::flat_biome_source`] /
    /// [`Config::flat_biome_id`], which re-validate via
    /// `flat_from_config` and error on an invalid direct
    /// field write instead of substituting plains.
    /// Restart-only; server.rs routes it into flat
    /// chunk generation (module docs).
    pub flat_biome: String,
    /// Checkerboard biome source selection
    /// (`checkerboard-biomes`, default empty = none),
    /// stored canonical as
    /// `scale=<scale>;<bare-name>[,<bare-name>...]`.
    /// Read it through [`Config::checkerboard_entry`] /
    /// [`Config::checkerboard_source`], which re-resolve
    /// and re-validate via
    /// `validate_checkerboard_config_entry` and error on
    /// an invalid direct field write instead of
    /// substituting a default board. Restart-only;
    /// server.rs routes it through its chunk seam
    /// (module docs).
    pub checkerboard_biomes: String,
    /// Superflat decoration (`flat-decoration`, default
    /// false = classic preset). Restart-only
    /// world-creation option; routed via
    /// [`Config::gen_options`] into flat decoration.
    pub flat_decoration: bool,
    /// Superflat lakes (`flat-lakes`, default false).
    /// Restart-only; routed via [`Config::gen_options`].
    pub flat_lakes: bool,
    pub gamemode: i32,
    pub force_gamemode: bool,
    pub difficulty: i32,
    pub hardcore: bool,
    /// Spawn bonus chest at world creation (`bonus-chest`,
    /// default false = vanilla creation default; BDS has no
    /// such server.properties key, see [`BONUS_CHEST_KEY`]).
    /// Read it through [`Config::bonus_chest_enabled`], the
    /// typed gate for
    /// `structures::place_bonus_chest_if_enabled`.
    /// Restart-only and fresh-world-only: flipping it for an
    /// existing world must neither place a chest nor flip
    /// the LevelSettings bool (server.rs stamps, persists
    /// a total creation fact, reads it back and overrides
    /// the StartGame bool from it; module docs).
    pub bonus_chest: bool,
    pub view_distance: i32,
    pub simulation_distance: i32,
    pub tick_rate: f64,
    pub spawn_protection: i32,
    pub max_world_size: i32,
    pub player_idle_timeout: i64,
    // -- Modules (modular toggles)
    pub generation_enabled: bool,
    /// Terrain generation engine (`worldgenerator`,
    /// aliases `generation-engine`/`generation.engine`);
    /// restart-only, see [`WORLDGENERATOR_KEY`] and the
    /// module docs.
    pub generation_engine: GenerationEngine,
    /// Mob AI engine (`mobai`): bedrock = Bedrock entity
    /// sidecar (default), java = in-process Velors-copy
    /// mob AI. Restart-only, see [`MOBAI_KEY`].
    pub mobai_engine: GenerationEngine,
    pub structures_enabled: bool,
    pub caves_enabled: bool,
    pub ores_enabled: bool,
    pub trees_enabled: bool,
    pub decoration_enabled: bool,
    pub mob_ai_enabled: bool,
    pub mob_spawning_enabled: bool,
    pub lighting_enabled: bool,
    pub weather_enabled: bool,
    pub autosave_enabled: bool,
    pub entities_enabled: bool,
    pub nether_enabled: bool,
    pub end_enabled: bool,
    pub plugins_enabled: bool,
    pub datapacks_enabled: bool,
    pub resource_packs_enabled: bool,
    pub behavior_packs_enabled: bool,
    // -- Gameplay
    pub pvp: bool,
    pub hunger_enabled: bool,
    pub fall_damage: bool,
    pub fire_damage: bool,
    pub drowning_damage: bool,
    pub freeze_damage: bool,
    pub natural_regeneration: bool,
    pub keep_inventory: bool,
    pub mob_griefing: bool,
    pub do_mob_loot: bool,
    pub do_tile_drops: bool,
    pub do_entity_drops: bool,
    pub tnt_explodes: bool,
    pub respawn_blocks_explode: bool,
    pub show_coordinates: bool,
    pub show_death_messages: bool,
    pub command_block_output: bool,
    pub send_command_feedback: bool,
    pub do_insomnia: bool,
    pub do_daylight_cycle: bool,
    pub do_weather_cycle: bool,
    pub do_fire_tick: bool,
    pub immediate_respawn: bool,
    // Bedrock gamerules with no field before that audit
    // (defaults = Bedrock 1.21.50 vanilla; server.rs
    // gamerules_from_config now forwards all of them,
    // re-grepped this lane).
    pub do_limited_crafting: bool,
    pub recipes_unlock: bool,
    pub show_border_effect: bool,
    pub show_days_played: bool,
    pub show_recipe_messages: bool,
    pub show_tags: bool,
    pub function_command_limit: i64,
    pub players_sleeping_percentage: i64,
    pub spawn_animals: bool,
    pub spawn_monsters: bool,
    pub spawn_npcs: bool,
    /// Zombie village siege opt-in (`village-siege`,
    /// default false; velors' own key, see
    /// [`VILLAGE_SIEGE_KEY`]). Java/Velors behaviour,
    /// not Bedrock vanilla: EXBY option A, off unless
    /// explicitly opted in. Read it through
    /// [`Config::village_siege_enabled`]; server.rs
    /// `SiegeAdapter::siege_config` feeds it to
    /// `VillageSiegeConfig::opt_in(..)` every tick, so
    /// a /reload flip applies live (toggling off
    /// mid-siege clears it, no fresh roll is bought).
    pub village_siege: bool,
    pub natural_spawn_interval_ticks: u64,
    pub mob_cap_multiplier: f64,
    pub random_tick_speed: i64,
    pub spawn_radius: i64,
    pub max_command_chain_length: i64,
    pub weather_cycle_interval_ticks: u64,
    pub allow_flight: bool,
    pub chat_enabled: bool,
    pub command_blocks_enabled: bool,
    pub entity_visibility_distance: f64,
    pub item_despawn_seconds: u64,
    // -- Storage & logging (Pumpkin-style console, docs/CONSOLE_SPEC.md)
    pub log_level: String,
    pub log_color: bool,
    pub log_timestamp: bool,
    pub log_timestamp_format: String,
    pub log_threads: bool,
    pub log_thread_ids: bool,
    pub log_target: bool,
    /// Opt-in inbound game-packet log (id + length only,
    /// never payload). Default false: a public server must
    /// not spam packet lines (or leak traffic shape) unless
    /// the operator explicitly turns it on for debugging.
    pub packet_log: bool,
    pub console_tty: bool,
    pub console_enabled: bool,
    // -- Network
    pub max_packet_size: usize,
    // -- World
    pub initial_time_of_day: i64,
    // -- Network
    pub port: u16,
    pub server_ip: String,
    pub max_mtu: u16,
    pub compression_enabled: bool,
    pub compression_threshold: u16,
    pub session_timeout_seconds: u64,
    pub chunk_send_budget: usize,
    pub join_chunk_budget: usize,
    // -- BDS 1.21.50 keys (defaults vanilla; server.rs
    // consumes via bds_settings(), see BDS_KEYS)
    pub port_v6: u16,
    pub texturepack_required: bool,
    pub enable_lan_visibility: bool,
    /// client-auth | server-auth | server-auth-with-rewind
    pub server_authoritative_movement: String,
    pub player_movement_score_threshold: i64,
    pub player_movement_action_direction_threshold: f64,
    pub player_movement_distance_threshold: f64,
    pub player_movement_duration_threshold_in_ms: i64,
    pub correct_player_movement: bool,
    pub server_authoritative_block_breaking: bool,
    /// None | dropped | disabled (BDS spelling kept)
    pub chat_restriction: String,
    pub disable_player_interaction: bool,
    pub client_side_chunk_generation_enabled: bool,
    pub block_network_ids_are_hashes: bool,
    /// zlib | snappy | none
    pub compression_algorithm: String,
    pub emit_server_telemetry: bool,
    pub allow_outbound_script_debugging: bool,
    pub allow_inbound_script_debugging: bool,
    pub content_log_file_enabled: bool,
    pub content_log_console_output_enabled: bool,
    /// error | warning | info | verbose
    pub content_log_level: String,
    pub disable_persona: bool,
    pub disable_custom_skins: bool,
    /// Disabled | 0.0-1.0 (BDS spelling kept)
    pub server_build_radius_ratio: String,
    /// disabled | connect | listen
    pub script_debugger_auto_attach: String,
    // -- Threads & performance
    pub threads: usize,
    pub network_threads: usize,
    pub chunk_generation_threads: usize,
    pub entity_threads: usize,
    pub max_cached_chunks: usize,
    // -- Storage & logging
    pub autosave_interval_seconds: u64,
    pub log_to_file: bool,
    pub player_data_saving: bool,
    pub crash_reports_enabled: bool,
    /// Keep `<file>.bak` previous-generation copies on save.
    pub save_backups: bool,
    /// Snapshot + save online players on clean shutdown.
    pub save_on_shutdown: bool,
    /// Persist entities (villagers, tamed, named, ...) in snapshots.
    pub entity_persistence: bool,
    /// Refuse to start when another instance holds the data dir.
    pub world_lock: bool,
    /// Save representation: `both` (default, KV text + Velors-
    /// harmonized Bedrock NBT side by side), `nbt`, or `kv`
    /// (legacy only). Loads always try NBT first, then KV, so
    /// switching never strands a player saved either way.
    /// Wiring status (BH PERSIST-ANIM audit, re-checked
    /// against BH-hooks server.rs): parsing/render/env/
    /// reload complete here; server.rs gates player KV/NBT
    /// and `level-state.nbt` save/load on
    /// [`Config::writes_kv_state`] / [`Config::writes_nbt_state`]
    /// (load: NBT first, KV fallback, each only when the
    /// format allows it — so `kv`-only will not read a stale
    /// `.nbt` and vice versa). Caveat: the KV snapshot set
    /// (containers/entities/block-edits, no NBT form yet)
    /// always writes, even in `nbt` mode.
    pub persistence_format: String,
    /// Data directory (not a server.properties key; CLI/env/JNI).
    pub data_dir: PathBuf,
    /// How data_dir was chosen (for the startup log).
    pub data_dir_source: String,
    /// Port pinned by CLI (`velors 19133` / `--port`); survives
    /// /reload, unlike a server.properties edit.
    pub cli_port: Option<u16>,
}

impl Default for Config {
    fn default() -> Self {
        // Android phone caps vs desktop budgets: one
        // profile owner (see PlatformProfile).
        let profile = current_platform_profile();
        Self {
            server_name: "velors".into(),
            motd: "velors Server".into(),
            max_players: 10, // BDS vanilla (Java's 20 was wrong here)
            // Secure public defaults (EXBY 2026-12-24:
            // the project is public, only real ops in
            // ops.txt get operator access): permission=
            // member and allow-cheats=false, matching BDS.
            // op-all-players=true stays available as an
            // explicit opt-in for a private phone server,
            // never the default. Remaining intentional
            // deviation: offline-only logins (online-mode
            // auth is not implemented; true is rejected
            // fail-closed) and the phone chunk budget.
            online_mode: false,
            white_list: false,
            op_all_players: false,
            allow_cheats: false,
            level_name: "world".into(),
            world_seed: WORLD_SEED,
            seed_specified: false,
            seed_source: "default".into(),
            world_type: "vanilla".into(),
            flat_biome: FLAT_BIOME_DEFAULT.into(),
            checkerboard_biomes:
                CHECKERBOARD_BIOMES_DEFAULT.into(),
            flat_decoration: false,
            flat_lakes: false,
            gamemode: 0,
            force_gamemode: false,
            difficulty: 1,
            hardcore: false,
            bonus_chest: BONUS_CHEST_DEFAULT,
            view_distance: profile.view_distance,
            simulation_distance: profile.simulation_distance,
            tick_rate: 20.0,
            spawn_protection: 0,
            max_world_size: 0,
            player_idle_timeout: 30, // BDS vanilla minutes; 0 = never
            generation_enabled: true,
            generation_engine: GenerationEngine::default(),
            mobai_engine: GenerationEngine::default(),
            structures_enabled: true,
            caves_enabled: true,
            ores_enabled: true,
            trees_enabled: true,
            decoration_enabled: true,
            mob_ai_enabled: true,
            mob_spawning_enabled: true,
            lighting_enabled: true,
            weather_enabled: true,
            autosave_enabled: true,
            entities_enabled: true,
            nether_enabled: true,
            end_enabled: true,
            plugins_enabled: true,
            datapacks_enabled: true,
            resource_packs_enabled: true,
            behavior_packs_enabled: true,
            pvp: true,
            hunger_enabled: true,
            fall_damage: true,
            fire_damage: true,
            drowning_damage: true,
            freeze_damage: true,
            natural_regeneration: true,
            keep_inventory: false,
            mob_griefing: true,
            do_mob_loot: true,
            do_tile_drops: true,
            do_entity_drops: true,
            tnt_explodes: true,
            respawn_blocks_explode: true,
            show_coordinates: true, // Bedrock 1.21 default (was false)
            show_death_messages: true,
            command_block_output: true,
            send_command_feedback: true,
            do_insomnia: true,
            do_daylight_cycle: true,
            do_weather_cycle: true,
            do_fire_tick: true,
            immediate_respawn: false,
            do_limited_crafting: false,
            recipes_unlock: true,
            show_border_effect: true,
            show_days_played: false,
            show_recipe_messages: true,
            show_tags: true,
            function_command_limit: 10000,
            players_sleeping_percentage: 100,
            spawn_animals: true,
            spawn_monsters: true,
            spawn_npcs: true,
            village_siege: VILLAGE_SIEGE_DEFAULT,
            natural_spawn_interval_ticks: 20,
            mob_cap_multiplier: profile.mob_cap_multiplier,
            random_tick_speed: 1,
            spawn_radius: 5,
            max_command_chain_length: 65536,
            weather_cycle_interval_ticks: 12000,
            allow_flight: true,
            chat_enabled: true,
            command_blocks_enabled: true,
            entity_visibility_distance: profile.entity_visibility_distance,
            item_despawn_seconds: 300,
            log_level: "info".into(),
            log_color: true,
            log_timestamp: true,
            log_timestamp_format: "time".into(),
            log_threads: false,
            log_thread_ids: false,
            log_target: false,
            packet_log: false,
            console_tty: true,
            console_enabled: true,
            max_packet_size: 1048576,
            initial_time_of_day: 6000,
            port: 19132,
            server_ip: String::new(),
            max_mtu: 1492,
            compression_enabled: true,
            compression_threshold: 1,
            session_timeout_seconds: 15,
            chunk_send_budget: profile.chunk_send_budget,
            join_chunk_budget: profile.join_chunk_budget,
            port_v6: 19133,
            texturepack_required: false,
            enable_lan_visibility: true,
            server_authoritative_movement: "server-auth".into(),
            player_movement_score_threshold: 20,
            player_movement_action_direction_threshold: 0.85,
            player_movement_distance_threshold: 0.3,
            player_movement_duration_threshold_in_ms: 500,
            correct_player_movement: false,
            server_authoritative_block_breaking: false,
            chat_restriction: "None".into(),
            disable_player_interaction: false,
            client_side_chunk_generation_enabled: true,
            block_network_ids_are_hashes: true,
            compression_algorithm: "zlib".into(),
            emit_server_telemetry: false,
            allow_outbound_script_debugging: false,
            allow_inbound_script_debugging: false,
            content_log_file_enabled: false,
            content_log_console_output_enabled: false,
            content_log_level: "info".into(),
            disable_persona: false,
            disable_custom_skins: false,
            server_build_radius_ratio: "Disabled".into(),
            script_debugger_auto_attach: "disabled".into(),
            threads: 0,
            network_threads: 0,
            chunk_generation_threads: 0,
            entity_threads: 0,
            max_cached_chunks: profile.max_cached_chunks,
            autosave_interval_seconds: 300,
            log_to_file: true,
            player_data_saving: true,
            crash_reports_enabled: true,
            save_backups: true,
            save_on_shutdown: true,
            entity_persistence: true,
            world_lock: true,
            persistence_format: "both".into(),
            data_dir: PathBuf::from("."),
            data_dir_source: "working directory".into(),
            cli_port: None,
        }
    }
}

/// (section, key, comment) for every server.properties entry.
pub const PROPERTIES: &[(&str, &str, &str)] = &[
    ("Server identity & access", "server-name", "Name shown in the server list / StartGame world name. Semicolons are stripped (BDS forbids them; they would corrupt the RakNet pong fields); capped at 512 chars."),
    ("Server identity & access", "motd", "Message of the day shown under the server name (capped at 512 chars)."),
    ("Server identity & access", "max-players", "Maximum simultaneous players; extra logins are refused (clamped 1-1000; BDS vanilla default 10)."),
    ("Server identity & access", "online-mode", "Xbox Live authentication is NOT implemented/unverified: online-mode=true is rejected fail-closed with a named config error, because logins would stay offline and identity would not be verified. false (the default) is explicit offline mode and must not be described as secure/authenticated."),
    ("Server identity & access", "white-list", "Only players in whitelist.txt (or ops) may join. BDS name allow-list is accepted as an alias."),
    ("Server identity & access", "op-all-players", "Give every joining player operator permission. Default false: only players listed in ops.txt (or opped by an operator/console) are operators. true is an explicit opt-in for a private server only -- on a public server it hands creative and every operator command to anyone who joins. BDS default-player-permission-level=operator|member|visitor is accepted and maps onto this."),
    ("Server identity & access", "allow-cheats", "In-game commands for non-operators (false = non-ops are refused built-in in-game commands; operators are NOT affected and can still run in-game commands, and /plugins + plugin commands are handled before this gate). Per-command permission still applies when true: this key alone does not grant operator commands."),
    ("World", "level-name", "World folder name under worlds/ (autosave snapshot lives there)."),
    ("World", "level-seed", "World generation seed. Empty = random i64 seed for a new world, persisted in worlds/<level-name>/seed.txt and reused on later starts (delete seed.txt + keep empty for a fresh random world). A value (number, or text hashed like vanilla) pins that exact world. Changing it needs a restart + fresh chunks."),
    ("World", "level-type", "vanilla | flat | void (BDS DEFAULT/FLAT and Java minecraft:normal/minecraft:flat accepted). Flat = bedrock/dirt/grass with the flat-biome biome (default plains), void = empty + spawn platform."),
    ("World", "flat-biome", "Biome for level-type=flat worlds: a biome name (desert, minecraft:desert, hell/soulsand_valley aliases) or a decimal Bedrock biome id (2); default plains, the biome flat worlds have always used. Invalid values are config errors naming the value, never silently plains. Routed by server.rs into flat chunk generation (flat install at the chunk seam, error fail-closed, never a substituted plains chunk); setting it alone does not make a world flat. Needs a restart (world-creation option)."),
    ("World", "checkerboard-biomes", "Checkerboard biome source: scale=<scale>;<member>[,<member>...] (e.g. scale=2;desert,plains), or empty (default) for no checkerboard. Scale is required, 0-62; members are biome names (desert, minecraft:desert, hell/soulsand_valley aliases) or decimal Bedrock biome ids (2), order/repeats preserved. Invalid scale/members are config errors naming the value, never clamped/defaulted/dropped. Routed by server.rs through the chunk seam into biome-source selection (error fail-closed, never a substituted default board); setting it alone does not change level-type. Needs a restart (world-creation option)."),
    ("World", "flat-decoration", "Superflat decoration: run the flat biome's decoration features in level-type=flat worlds; default false, the classic flat preset. Needs a restart (world-creation option); setting it alone does not make a world flat."),
    ("World", "flat-lakes", "Superflat lakes: add the vanilla flat lava-lake roots (underground + surface) in level-type=flat worlds; default false. Needs a restart (world-creation option); setting it alone does not make a world flat."),
    ("World", "gamemode", "Default game mode: survival|creative|adventure|spectator (or 0-3)."),
    ("World", "force-gamemode", "Force the default gamemode on every join, ignoring the saved one."),
    ("World", "difficulty", "peaceful|easy|normal|hard (or 0-3). Peaceful also stops hostile spawning. Startup: on an existing world the persisted world state wins over this key; /reload re-seeds it from this file."),
    ("World", "hardcore", "Hardcore flag sent to clients (death handling is not hardcore yet)."),
    ("World", "bonus-chest", "Place a bonus chest (starter loot + torches) near spawn when a NEW world is created; default false, the vanilla Bedrock world-creation default. BDS has no such server.properties key (bonus chest is a creation toggle there); this BDS-style key is velors' spelling of it. Existing worlds are never retro-fitted. Server fresh-world stamp/persist is wired; the LevelSettings bool is sourced from the persisted bonus-chest.txt creation fact, not this live key, so flipping it on for an existing world neither places nor advertises a chest."),
    ("World", "view-distance", "Chunk radius sent to clients (clamped 2-32). Higher = more RAM/bandwidth."),
    ("World", "simulation-distance", "Chunk radius around players where mobs tick / spawn (clamped 2-12; BDS tick-distance, vanilla range 4-12, min kept at 2 for phone perf). tick-distance is accepted as an alias."),
    ("World", "tick-rate", "Game ticks per second (vanilla 20; clamped 1-100, non-finite falls back to 20)."),
    ("World", "spawn-protection", "Radius around world spawn where non-ops cannot break/place blocks (0=off)."),
    ("World", "max-world-size", "World-border diameter in blocks (0 = vanilla huge border). /reload re-applies it only when the key itself changed: returning to 0 restores the huge border, and an unrelated reload does not stomp a /worldborder size."),
    ("World", "player-idle-timeout", "Kick players idle this many minutes (BDS vanilla default 30; 0 = never; clamped 0-1000000)."),
    ("World", "initial-time-of-day", "Time of day at startup (0-23999; 6000 = noon). Read once for a fresh world; changing it needs a restart."),
    ("Modules (modular toggles)", "generation-enabled", "Master terrain generation. Off = flat world (void if level-type=void)."),
    ("Modules (modular toggles)", WORLDGENERATOR_KEY, WORLDGENERATOR_PROMPT),
    ("Modules (modular toggles)", "structures-enabled", "Villages, temples, strongholds, dungeons and other structures. Java name generate-structures is accepted as an alias."),
    ("Modules (modular toggles)", "caves-enabled", "Cave carvers, density caves, cheese chambers, cave-biome decoration."),
    ("Modules (modular toggles)", "ores-enabled", "Ore veins/batches and amethyst geodes underground."),
    ("Modules (modular toggles)", "trees-enabled", "Trees and giant mushrooms during decoration."),
    ("Modules (modular toggles)", "decoration-enabled", "Surface plants: grass, flowers, coral, kelp, snow layers, cactus..."),
    ("Modules (modular toggles)", MOBAI_KEY, MOBAI_PROMPT),
    ("Modules (modular toggles)", "mob-ai-enabled", "Mob AI ticking. Off = mobs freeze (no movement, targeting or attacks)."),
    ("Modules (modular toggles)", "mob-spawning-enabled", "Natural mob spawning (also gated by gamerule domobspawning). Double-gated (this key AND the gamerule): false here always blocks, true can be vetoed by the persisted gamerule at startup on an existing world; /reload re-seeds from this file."),
    ("Modules (modular toggles)", "lighting-enabled", "Light-level calculation for spawning. Off = everywhere counts as full daylight."),
    ("Modules (modular toggles)", "weather-enabled", "Weather system. Off = weather locked to clear, /weather refused."),
    ("Modules (modular toggles)", "autosave-enabled", "Periodic autosave snapshot to worlds/<level-name>/."),
    ("Modules (modular toggles)", "entities-enabled", "Item/projectile/XP-orb entity ticking (mob AI has its own toggle)."),
    ("Modules (modular toggles)", "nether-enabled", "Nether dimension. Off = nether chunks generate as void."),
    ("Modules (modular toggles)", "end-enabled", "The End dimension. Off = end chunks generate as void. allow-end is accepted as an alias."),
    ("Modules (modular toggles)", "plugins-enabled", "Load plugins from plugins/ at startup (Rust/Python/Go/PHP, see docs/PLUGINS.md). Manage with /plugins. Changing it needs a restart (/reload does not load/unload the plugin manager)."),
    ("Modules (modular toggles)", "datapacks-enabled", "Scan-only: count datapacks/ entries at startup/reload; datapacks are NOT loaded yet (later phase). false disables the scan."),
    ("Modules (modular toggles)", "resource-packs-enabled", "Scan-only: count resource_packs/ entries at startup/reload; packs are NOT sent to clients yet (later phase). false disables the scan."),
    ("Modules (modular toggles)", "behavior-packs-enabled", "Scan-only: count behavior_packs/ entries at startup/reload; packs are NOT loaded yet (later phase). false disables the scan."),
    ("Gameplay", "pvp", "Players can damage each other (also gamerule pvp). Double-gated (this key AND the gamerule): false here always blocks, true can be vetoed by the persisted gamerule at startup on an existing world; /reload re-seeds from this file."),
    ("Gameplay", "hunger-enabled", "Hunger/saturation drain and starvation. Off = hunger stays full."),
    ("Gameplay", "fall-damage", "Fall damage (also gamerule falldamage). Double-gated (this key AND the gamerule): false here always blocks, true can be vetoed by the persisted gamerule at startup on an existing world; /reload re-seeds from this file."),
    ("Gameplay", "fire-damage", "Fire/lava damage gamerule (firedamage). Double-gated (this key AND the gamerule): false here always blocks, true can be vetoed by the persisted gamerule at startup on an existing world; /reload re-seeds from this file."),
    ("Gameplay", "drowning-damage", "Drowning damage gamerule (drowningdamage). Double-gated (this key AND the gamerule): false here always blocks, true can be vetoed by the persisted gamerule at startup on an existing world; /reload re-seeds from this file."),
    ("Gameplay", "freeze-damage", "Powder-snow freeze damage gamerule (freezedamage). Double-gated (this key AND the gamerule): false here always blocks, true can be vetoed by the persisted gamerule at startup on an existing world; /reload re-seeds from this file."),
    ("Gameplay", "natural-regeneration", "Health regen from a full hunger bar (gamerule naturalregeneration). Startup: on an existing world the persisted gamerule wins over this key; /reload re-seeds it from this file."),
    ("Gameplay", "keep-inventory", "Keep inventory on death (gamerule keepinventory). Startup: on an existing world the persisted gamerule wins over this key; /reload re-seeds it from this file."),
    ("Gameplay", "mob-griefing", "Mobs may modify blocks, e.g. creeper explosions (gamerule mobgriefing). Startup: on an existing world the persisted gamerule wins over this key; /reload re-seeds it from this file."),
    ("Gameplay", "do-mob-loot", "Mobs drop loot on death (gamerule domobloot). Startup: on an existing world the persisted gamerule wins over this key; /reload re-seeds it from this file."),
    ("Gameplay", "do-tile-drops", "Blocks drop items when broken (gamerule dotiledrops). Startup: on an existing world the persisted gamerule wins over this key; /reload re-seeds it from this file."),
    ("Gameplay", "do-entity-drops", "Non-mob entities drop items (gamerule doentitydrops, forwarded to clients). Server enforcement NOT wired yet: entity drops are not gated by it (warned by name when non-default). Startup: on an existing world the persisted gamerule wins over this key; /reload re-seeds it from this file."),
    ("Gameplay", "tnt-explodes", "TNT can explode (gamerule tntexplodes). Startup: on an existing world the persisted gamerule wins over this key; /reload re-seeds it from this file."),
    ("Gameplay", "respawn-blocks-explode", "Beds/anchors explode in wrong dimensions (gamerule respawnblocksexplode). Startup: on an existing world the persisted gamerule wins over this key; /reload re-seeds it from this file."),
    ("Gameplay", "show-coordinates", "Show coordinates to players (gamerule showcoordinates; Bedrock 1.21 default true — older rendered files may still pin false). Startup: on an existing world the persisted gamerule wins over this key; /reload re-seeds it from this file."),
    ("Gameplay", "show-death-messages", "Broadcast death messages (gamerule showdeathmessages). Double-gated (this key AND the gamerule): false here always blocks, true can be vetoed by the persisted gamerule at startup on an existing world; /reload re-seeds from this file."),
    ("Gameplay", "command-block-output", "Command blocks report output (gamerule commandblockoutput, forwarded to clients). NOT enforced yet: command-block output is not gated by it (warned by name when non-default). Startup: on an existing world the persisted gamerule wins over this key; /reload re-seeds it from this file."),
    ("Gameplay", "send-command-feedback", "Commands send feedback to the sender (gamerule sendcommandfeedback, forwarded to clients). NOT enforced yet: command feedback is not gated by it (warned by name when non-default). Startup: on an existing world the persisted gamerule wins over this key; /reload re-seeds it from this file."),
    ("Gameplay", "do-insomnia", "Phantoms spawn for sleepless players (gamerule doinsomnia). Startup: on an existing world the persisted gamerule wins over this key; /reload re-seeds it from this file."),
    ("Gameplay", "do-daylight-cycle", "Time of day advances (gamerule dodaylightcycle). Startup: on an existing world the persisted gamerule wins over this key; /reload re-seeds it from this file."),
    ("Gameplay", "do-weather-cycle", "Weather changes on its own (gamerule doweathercycle). Startup: on an existing world the persisted gamerule wins over this key; /reload re-seeds it from this file."),
    ("Gameplay", "do-fire-tick", "Fire spreads and burns out (gamerule dofiretick). Startup: on an existing world the persisted gamerule wins over this key; /reload re-seeds it from this file."),
    ("Gameplay", "immediate-respawn", "Skip the death screen (gamerule doimmediaterespawn). Startup: on an existing world the persisted gamerule wins over this key; /reload re-seeds it from this file."),
    ("Gameplay", "do-limited-crafting", "Only craft unlocked recipes (gamerule dolimitedcrafting; Bedrock default false). Startup: on an existing world the persisted gamerule wins over this key; /reload re-seeds it from this file."),
    ("Gameplay", "recipes-unlock", "Recipes unlock as items are collected (gamerule recipesunlock; Bedrock default true). Startup: on an existing world the persisted gamerule wins over this key; /reload re-seeds it from this file."),
    ("Gameplay", "show-border-effect", "Border blocks show red particles (gamerule showbordereffect; Bedrock default true). Startup: on an existing world the persisted gamerule wins over this key; /reload re-seeds it from this file."),
    ("Gameplay", "show-days-played", "Show days played on the HUD (gamerule showdaysplayed; Bedrock default false). Startup: on an existing world the persisted gamerule wins over this key; /reload re-seeds it from this file."),
    ("Gameplay", "show-recipe-messages", "Show recipe-unlock toasts (gamerule showrecipemessages; Bedrock default true). Startup: on an existing world the persisted gamerule wins over this key; /reload re-seeds it from this file."),
    ("Gameplay", "show-tags", "Show item can-place/can-destroy tags (gamerule showtags; Bedrock default true). Startup: on an existing world the persisted gamerule wins over this key; /reload re-seeds it from this file."),
    ("Gameplay", "function-command-limit", "Max commands one /function may run (gamerule functioncommandlimit, forwarded to clients; Bedrock default 10000; negative values clamp to 0). NOT enforced yet: no function-command cap reads it (warned by name when non-default). Startup: on an existing world the persisted gamerule wins over this key; /reload re-seeds it from this file."),
    ("Gameplay", "players-sleeping-percentage", "Percent of overworld players who must sleep to skip night (gamerule playerssleepingpercentage; Bedrock default 100, <=0 = one player, >100 = never, as vanilla; not clamped). Startup: on an existing world the persisted gamerule wins over this key; /reload re-seeds it from this file."),
    ("Gameplay", "spawn-animals", "Natural spawning includes passive animals."),
    ("Gameplay", "spawn-monsters", "Natural spawning includes hostile monsters."),
    ("Gameplay", "spawn-npcs", "Natural spawning includes villagers/NPCs."),
    ("Gameplay", "village-siege", "Zombie village siege at midnight (Java/Velors behaviour; Bedrock vanilla has none, and neither BDS nor Java server.properties has this key). Default false: off unless explicitly opted in with village-siege=true. Live on /reload; while off no siege roll is consumed and a running siege is cleared."),
    ("Gameplay", "natural-spawn-interval-ticks", "Ticks between natural-spawn attempts (20 = once per second; minimum 1)."),
    ("Gameplay", "mob-cap-multiplier", "Scales how many mobs natural spawning may add per attempt (0.1-10). Only values below 1 reduce spawning; above 1 does not increase it yet (2-10 spawn exactly like 1)."),
    ("Gameplay", "random-tick-speed", "Random block ticks per chunk section (gamerule randomtickspeed; clamped 0-4096). Startup: on an existing world the persisted gamerule wins over this key; /reload re-seeds it from this file. Effective cap is 1000 in the tick engine, so 1001-4096 run as 1000."),
    ("Gameplay", "spawn-radius", "Respawn scatter radius around world spawn (gamerule spawnradius, forwarded to clients; Bedrock default 5, not Java 10; clamped 0-128). NOT enforced yet: respawn lands on the exact spawn point, no scatter (warned by name when non-default). Startup: on an existing world the persisted gamerule wins over this key; /reload re-seeds it from this file."),
    ("Gameplay", "max-command-chain-length", "Max chained commands (gamerule maxcommandchainlength, forwarded to clients). NOT enforced yet: no command-chain cap reads it (warned by name when non-default). Startup: on an existing world the persisted gamerule wins over this key; /reload re-seeds it from this file."),
    ("Gameplay", "weather-cycle-interval-ticks", "Ticks between automatic weather changes (12000 = 10 minutes; minimum 20)."),
    ("Gameplay", "allow-flight", "Allow flight-like movement; false tightens movement correction for survival players."),
    ("Gameplay", "chat-enabled", "Player chat messages are broadcast (commands still work when off)."),
    ("Gameplay", "command-blocks-enabled", "Operator interaction with command blocks (gamerule commandblocksenabled, forwarded to clients; Bedrock default true). Interaction-gate only: false blocks operator interaction, but command-block execution is NOT wired yet (the redstone trigger has no server consumer), so true does not make command blocks run. Startup: the persisted gamerule is wire-only here, interaction reads this key; /reload re-seeds the gamerule from this file."),
    ("Gameplay", "entity-visibility-distance", "Distance in blocks at which mobs are shown to players, hidden beyond +16 (clamped 16-512)."),
    ("Gameplay", "item-despawn-seconds", "Seconds before dropped items despawn (vanilla 300; 0 = never; clamped to at most 86400)."),
    ("Storage & logging", "log-level", "Minimum log level: trace|debug|info|warn|error|off. VELORS_LOG/RUST_LOG env overrides."),
    ("Storage & logging", "log-color", "Coloured console output (auto-off when stdout is not a TTY or NO_COLOR is set)."),
    ("Storage & logging", "log-timestamp", "Timestamp in console log lines."),
    ("Storage & logging", "log-timestamp-format", "time (HH:MM:SS, Pumpkin) | datetime (YYYY-MM-DD HH:MM:SS) | none."),
    ("Storage & logging", "log-threads", "Show the calling thread name in log lines (Pumpkin default: off)."),
    ("Storage & logging", "log-thread-ids", "Show ThreadId(nn) in log lines (Pumpkin default: off)."),
    ("Storage & logging", "log-target", "Show the module/target in log lines, dim (Pumpkin default: off)."),
    ("Storage & logging", "packet-log", "Log every inbound game packet (address, packet id and length only, never payload) for debugging. Default false; leave off on a public server."),
    ("Storage & logging", "console-tty", "Interactive rustyline console ($ prompt, tab completion) when stdin is a TTY; false = plain stdin lines (panels). Built once at startup; changing it needs a restart."),
    ("Storage & logging", "console-enabled", "Accept console commands at all (false disables console input). Read once at startup; changing it needs a restart."),
    ("Storage & logging", "autosave-interval-seconds", "Seconds between autosave snapshots (when autosave-enabled; 0 = no periodic autosave; capped at 86400)."),
    ("Storage & logging", "log-to-file", "Also write logs/latest.log ([LEVEL] message, ANSI stripped, previous run gzipped to logs/YYYY-MM-DD-N.log.gz)."),
    ("Storage & logging", "player-data-saving", "Write players/<name>.txt when a player leaves."),
    ("Storage & logging", "crash-reports-enabled", "Write crash-reports/crash-<time>.txt on panic."),
    ("Storage & logging", "save-backups", "Keep the previous generation of every save file as <file>.bak; a torn/corrupt save is healed from it on load."),
    ("Storage & logging", "save-on-shutdown", "Write a world snapshot and save online players on clean shutdown (stop / Ctrl-C)."),
    ("Storage & logging", "entity-persistence", "Persist villagers, tamed/named/leashed/saddled and structure mobs in world snapshots (plain natural spawns still despawn)."),
    ("Storage & logging", "world-lock", "Refuse to start if another velors instance already holds this data directory (velors.lock); prevents two servers corrupting one world. The lock is taken once at startup; changing it needs a restart."),
    ("Storage & logging", "persistence-format", "both | nbt | kv. both (default) writes legacy KV text plus Velors-harmonized Bedrock NBT side by side (players/<name>-<uuid8>.txt + .nbt; worlds/<level>/level-state.nbt: time/weather/gamerules/spawn). Loads try NBT first, then KV, each only when the format allows it. NOTE: the KV snapshot set (containers/entities/block-edits) always writes even in nbt mode; it has no NBT form yet."),
    ("Network", "max-packet-size", "Largest accepted game packet in bytes; bigger packets are dropped (clamped 1024-67108864)."),
    ("Network", "server-port", "UDP port to listen on (BDS vanilla 19132; 0 falls back to 19132). Changing it needs a restart."),
    ("Network", "server-ip", "Bind address; empty = all interfaces (0.0.0.0). Needs a restart."),
    ("Network", "max-mtu", "RakNet MTU ceiling negotiated with clients (400-65535)."),
    ("Network", "network-compression-enabled", "Deflate game batches after NetworkSettings (Bedrock standard)."),
    ("Network", "network-compression-threshold", "Compression threshold advertised to clients (bytes; BDS vanilla 1, BDS name compression-threshold is accepted as an alias)."),
    ("Network", "session-timeout-seconds", "Drop sessions with no datagram for this many seconds (clamped 1-3600; 0 does not disable it)."),
    ("Network", "chunk-send-budget", "Chunks generated+sent per player per tick while streaming (clamped 12-64; the floor guards the black loading screen of the old 2/9 budgets)."),
    ("Network", "join-chunk-budget", "Chunks sent immediately during join before PLAYER_SPAWN (clamped 9-128)."),
    ("Network", "server-portv6", "BDS IPv6 UDP port (vanilla 19133; 0 falls back to 19133). Read via bds_settings().port_v6 for the IPv6 bind. Needs a restart."),
    ("Network", "texturepack-required", "Force clients to accept server resource packs (BDS default false; sent in StartGame via bds_settings().texturepack_required). NOT enforced yet. No resource packs are sent yet (the pack info/stack packets are empty), so true only advertises the requirement, it does not deliver a pack or reject anyone (warned by name when non-default)."),
    ("Network", "enable-lan-visibility", "Answer LAN discovery pings (BDS default true). Gate LAN pong replies on bds_settings().enable_lan_visibility."),
    ("Network", "server-authoritative-movement", "client-auth | server-auth | server-auth-with-rewind (BDS default server-auth; legacy true/false accepted). Typed as bds_settings().server_authoritative_movement. Wire value only; movement validation NOT enforced yet."),
    ("Network", "player-movement-score-threshold", "Movement anomaly score before correction (BDS default 20, clamped 0-1000000000000; bds_settings().player_movement_score_threshold). NOT enforced yet (warned by name when non-default)."),
    ("Network", "player-movement-action-direction-threshold", "Movement direction threshold (BDS default 0.85; bds_settings().player_movement_action_direction_threshold). NOT enforced yet (warned by name when non-default)."),
    ("Network", "player-movement-distance-threshold", "Movement distance threshold in blocks (BDS default 0.3, clamped 0-1000000000; bds_settings().player_movement_distance_threshold). NOT enforced yet (warned by name when non-default)."),
    ("Network", "player-movement-duration-threshold-in-ms", "Movement duration threshold in ms (BDS default 500, clamped 0-1000000000000; bds_settings().player_movement_duration_threshold_in_ms). NOT enforced yet (warned by name when non-default)."),
    ("Network", "correct-player-movement", "Snap corrected players back to the server position (BDS default false; bds_settings().movement_correction_enabled()). NOT enforced yet (warned by name when non-default)."),
    ("Network", "server-authoritative-block-breaking", "Server validates block breaking (BDS default false; bds_settings().server_authoritative_block_breaking). Wire value only; validation NOT enforced yet."),
    ("Network", "chat-restriction", "None | dropped | disabled (BDS default None; typed bds_settings().chat_restriction, combines with chat-enabled)."),
    ("Network", "disable-player-interaction", "Clients ignore other players when interacting (BDS default false; bds_settings().disable_player_interaction, sent in StartGame). Enforcement NOT wired yet (wire value only)."),
    ("Network", "client-side-chunk-generation-enabled", "Allow client-side chunk generation (BDS default true; bds_settings().client_side_chunk_generation_enabled, advertised to clients and gates server-build-radius-ratio narrowing). By itself it does not reduce server streaming: with the ratio Disabled the full radius streams, and false is honoured (byte off, no narrowing)."),
    ("Network", "block-network-ids-are-hashes", "Block runtime ids are hashes (BDS default true; bds_settings().block_network_ids_are_hashes, sent in StartGame). false is NOT honoured yet: the encoder always produces hash runtime ids, so false only changes the advertised byte (warned by name when non-default)."),
    ("Network", "compression-algorithm", "zlib | snappy | none (BDS default zlib; effective_compression_algorithm() also honours network-compression-enabled). snappy is NOT implemented yet: sessions fall back to zlib, logged at startup/reload."),
    ("Network", "emit-server-telemetry", "Send BDS telemetry (BDS default false; bds_settings().emit_server_telemetry). NOT sent yet (warned by name when non-default)."),
    ("Network", "allow-outbound-script-debugging", "Script debugger may connect out (BDS default false; bds_settings().allow_outbound_script_debugging). NOT wired yet: no script debugger attaches (warned by name when non-default)."),
    ("Network", "allow-inbound-script-debugging", "Script debugger may connect in (BDS default false; bds_settings().allow_inbound_script_debugging). NOT wired yet: no script debugger attaches (warned by name when non-default)."),
    ("Network", "content-log-file-enabled", "Log content (add-on/pack) errors to a file (BDS default false; bds_settings().content_log_file_enabled; stored/typed only, content logging not wired yet; warned by name when non-default)."),
    ("Network", "content-log-console-output-enabled", "Log content errors to stdout (BDS default false; bds_settings().content_log_console_output_enabled; stored/typed only; warned by name when non-default)."),
    ("Network", "content-log-level", "error | warning | info | verbose (BDS default info; typed bds_settings().content_log_level; stored/typed only; warned by name when non-default)."),
    ("Network", "disable-persona", "Disable persona skins (BDS default false, internal use; bds_settings().disable_persona; stored/typed only; warned by name when non-default)."),
    ("Network", "disable-custom-skins", "Disable custom skins made outside store/Character Creator assets (BDS default false; bds_settings().disable_custom_skins; stored/typed only; warned by name when non-default)."),
    ("Network", "server-build-radius-ratio", "Disabled | 0.0-1.0 share of the view the server builds vs client-side generation (BDS default Disabled; typed bds_settings().server_build_radius_ratio as Option; live: narrows the streamed chunk radius, floor 2, only when client-side-chunk-generation-enabled; Disabled streams the full radius)."),
    ("Network", "script-debugger-auto-attach", "disabled | connect | listen (BDS default disabled; typed bds_settings().script_debugger_auto_attach). Cross-validated against allow-*-script-debugging and warned by name, but NOT attached yet: no script engine/debugger, no socket opens."),
    ("Threads & performance", "worker-threads", "General worker pool size (0 = auto budget from perf::pool_plan, reserving tick/client cores; explicit value overrides, capped at 256). Needs a restart."),
    ("Threads & performance", "network-threads", "Tokio network runtime threads (0 = auto budget from perf::pool_plan; capped at 256). Needs a restart."),
    ("Threads & performance", "chunk-generation-threads", "Rayon pool for chunk generation/encoding (0 = auto budget from perf::pool_plan; capped at 256). Needs a restart."),
    ("Threads & performance", "entity-threads", "Rayon pool for per-dimension entity ticking (0 = auto budget; on small budgets entities tick on the tick thread with no pool; capped at 256). Needs a restart."),
    ("Threads & performance", "max-cached-chunks", "Generated-chunk cache size before it is flushed (clamped 16-65536)."),
];

/// Properties whose new value only fully applies after a restart.
pub const RESTART_PROPERTIES: &[&str] = &[
    // World-creation only: a live flip would desync the
    // LevelSettings bonus-chest bool from the created world.
    "bonus-chest",
    "chunk-generation-threads",
    // Startup-only consumers (re-grepped this lane): the
    // console loop is built once in main.rs, the plugin
    // manager once in Game::new, initial time is read
    // once for a fresh world, and the instance lock is
    // taken once in start_server. A /reload flip used to
    // swap the live config value while none of those
    // re-ran, so the running server silently disagreed
    // with its own config; pin + report instead.
    "console-enabled",
    "console-tty",
    "entity-threads",
    // Engine swap mid-world would mix two generators'
    // terrain in one world; pinned on /reload like the
    // other world-creation options.
    "worldgenerator",
    "mobai",
    // World-creation option like level-type: a live flip
    // would desync new flat chunks from the created world
    // server.rs routed this value into at startup.
    "flat-biome",
    // Same world-creation class as flat-biome above.
    "checkerboard-biomes",
    "flat-decoration",
    "flat-lakes",
    "initial-time-of-day",
    // Changing level-name live would split the loaded world from
    // the snapshot folder; it needs a restart like the seed.
    "level-name",
    "level-seed",
    "level-type",
    "max-mtu",
    "network-threads",
    "plugins-enabled",
    "server-ip",
    "server-port",
    "server-portv6",
    "worker-threads",
    "world-lock",
];

impl Config {
    /// Typed bonus-chest gate for server.rs: pass this as
    /// the `enabled` argument of
    /// `structures::place_bonus_chest_if_enabled`, with
    /// `fresh_world` decided by the server (no loaded world
    /// state) -- config alone can never prove freshness, so
    /// this getter deliberately does not fold that in:
    ///
    /// ```ignore
    /// let placed = structures::place_bonus_chest_if_enabled(
    ///     cfg.bonus_chest_enabled(), fresh_world,
    ///     spawn_origin, cfg.world_seed, &block, height)?;
    /// ```
    ///
    /// Default `false` ([`BONUS_CHEST_DEFAULT`], the
    /// vanilla world-creation default). Honest status:
    /// server.rs calls this for the fresh-world stamp and
    /// the total creation fact; packets.rs from_config
    /// seeds the LevelSettings bool from it, but
    /// send_pre_spawn overrides that with the persisted
    /// fact via [`Config::level_settings_bonus_chest_bool`],
    /// so the live key never advertises on its own.
    pub fn bonus_chest_enabled(&self) -> bool {
        self.bonus_chest
    }
    /// Typed village-siege opt-in for server.rs:
    /// `SiegeAdapter::siege_config` returns
    /// `VillageSiegeConfig::opt_in(cfg
    /// .village_siege_enabled())`, so the production
    /// gate is option A's off state at the default
    /// `false` ([`VILLAGE_SIEGE_DEFAULT`]) and only an
    /// explicit `village-siege=true` (file/env, live on
    /// /reload) lets the Java/Velors siege roll.
    /// Never vanilla; no gamerule shadows this key.
    pub fn village_siege_enabled(&self) -> bool {
        self.village_siege
    }

    /// Typed worldgenerator selection for server.rs
    /// (`resolve_worldgenerator` at startup, then the
    /// `World` chunk seam; see module docs): the
    /// running engine, pinned across /reload because
    /// the key is restart-only.
    pub fn worldgenerator(&self) -> GenerationEngine {
        self.generation_engine
    }

    /// Alias of [`Config::worldgenerator`] under the
    /// pre-rename name.
    pub fn generation_engine(&self) -> GenerationEngine {
        self.generation_engine
    }
    /// Typed mobai selection for server.rs: bedrock =
    /// Bedrock entity sidecar, java = Velors-copy mob AI.
    pub fn mobai(&self) -> GenerationEngine {
        self.mobai_engine
    }
    /// LevelSettings bonus-chest bool for packets.rs, from
    /// the persisted creation fact -- deliberately NOT
    /// from the live key, so flipping `bonus-chest` on an
    /// existing world can never advertise a chest that
    /// world never got. `Some(true)` only when server.rs
    /// stamped (and persisted) one at creation; `None`
    /// (no fact: pre-feature world, created off, or stamp
    /// failed) and `Some(false)` both advertise `false`.
    /// Start-with-map is a separate bool and stays `false`.
    pub fn level_settings_bonus_chest_bool(
        persisted_creation_value: Option<bool>,
    ) -> bool {
        persisted_creation_value.unwrap_or(false)
    }
    /// Typed flat-biome source for the server chunk
    /// seam: the validated fixed-biome source for
    /// `flat-biome`, built by
    /// `crate::live48::biome_source::BedrockBiomeSource::
    /// flat_from_config` -- the same validation `apply`
    /// ran at parse time, re-run here so an invalid direct
    /// field write errors (naming the value) instead of
    /// silently sampling plains. Default `plains` is the
    /// biome flat worlds have always used. Server-routed:
    /// server.rs installs [`Config::flat_biome_id`] at
    /// its production chunk seam, propagating the error
    /// fail-closed (module docs). Setting
    /// `flat-biome` does not change `level-type` semantics:
    /// this getter answers regardless of world type, and
    /// the caller decides when it applies.
    pub fn flat_biome_source(
        &self,
    ) -> Result<
        crate::live48::biome_source::BedrockBiomeSource,
        String,
    > {
        crate::live48::biome_source::BedrockBiomeSource::
            flat_from_config(&self.flat_biome)
            .map_err(|e| flat_biome_error(&self.flat_biome, &e))
    }
    /// Bedrock biome id twin of
    /// [`Config::flat_biome_source`] for a per-column id
    /// fill: same validation, same error, never a
    /// substituted plains id.
    pub fn flat_biome_id(&self) -> Result<i32, String> {
        // flat_from_config builds a fixed source, so
        // exactly one possible id; the ok_or keeps that
        // an error, not a plains fallback, if it ever
        // stops holding.
        self.flat_biome_source()?
            .possible_bedrock_ids()
            .into_iter()
            .next()
            .ok_or_else(|| flat_biome_error(
                &self.flat_biome,
                &"validated source reported no biome id"))
    }
    /// Typed checkerboard entry for the server chunk
    /// seam: `Ok(None)` when `checkerboard-biomes` is
    /// empty (no checkerboard selected, the default),
    /// else `Ok(Some((member Bedrock ids in board
    /// order, scale)))` after re-resolving every member
    /// name and re-running
    /// `crate::live48::biome_source::
    /// validate_checkerboard_config_entry` -- the same
    /// validation `apply` ran at parse/load time, re-run
    /// here so an invalid direct field write errors
    /// (naming the value) instead of silently sampling
    /// a default board. A Velors JSON definition of a
    /// non-checkerboard arm (fixed, multi-noise, ...)
    /// is a valid biome-source selection but has no
    /// checkerboard entry: it errors here, naming
    /// [`Config::checkerboard_source`] as the getter
    /// that can represent it, instead of reporting its
    /// possible ids at a fabricated scale 0 (a caller
    /// building a board from that tuple would sample a
    /// scale-0 checkerboard the operator never chose).
    /// Server-routed via
    /// [`Config::checkerboard_source`] at the server.rs
    /// chunk seam (module docs).
    pub fn checkerboard_entry(
        &self,
    ) -> Result<Option<(Vec<i32>, i32)>, String> {
        let value = self.checkerboard_biomes.trim();
        if value.is_empty() {
            return Ok(None);
        }
        if value.starts_with('{') {
            let (definition, _) =
                crate::live48::biome_source::
                    definition_from_config_json(value, 0)
                    .map_err(|e| {
                        checkerboard_biomes_error(value, &e)
                    })?;
            if !matches!(
                definition,
                velors_world::worldgen::biome_source::
                    BiomeSourceDefinition::Checkerboard {
                        ..
                    }
            ) {
                return Err(checkerboard_biomes_error(
                    value,
                    &"JSON definition is not a \
                      checkerboard, so it has no \
                      checkerboard entry; read it \
                      through checkerboard_source()"));
            }
        }
        let (_, ids, scale) = parse_checkerboard_biomes(
            &self.checkerboard_biomes)?;
        Ok(Some((ids, scale)))
    }
    /// Checkerboard source twin of
    /// [`Config::checkerboard_entry`]: the validated
    /// `BedrockBiomeSource::checkerboard` for the
    /// configured entry, `Ok(None)` when none is
    /// selected, same error otherwise. Server-routed:
    /// server.rs rebuilds this per chunk and routes it
    /// through the worldgen checkerboard seam,
    /// propagating the error fail-closed (module docs);
    /// setting
    /// `checkerboard-biomes` does not change
    /// `level-type` semantics.
    pub fn checkerboard_source(
        &self,
    ) -> Result<
        Option<
            crate::live48::biome_source::BedrockBiomeSource,
        >,
        String,
    > {
        // Velors JSON definition form: every arm
        // (checkerboard, multi-noise, preset,
        // registered, mapped) installs as the chunk
        // biome source through the definition path;
        // the properties grammar below stays
        // checkerboard-only.
        let value = self.checkerboard_biomes.trim();
        if value.starts_with('{') {
            let (_, source) = crate::live48::biome_source::
                definition_from_config_json(value, 0)
                .map_err(|e| {
                    checkerboard_biomes_error(value, &e)
                })?;
            return Ok(Some(source));
        }
        let Some((ids, scale)) =
            self.checkerboard_entry()?
        else {
            return Ok(None);
        };
        crate::live48::biome_source::BedrockBiomeSource::
            checkerboard(ids, scale)
            .map(Some)
            .map_err(|e| checkerboard_biomes_error(
                &self.checkerboard_biomes, &e))
    }
    /// Canonical encoded `flat-biome` value for the
    /// save/render path: the bare biome name
    /// `apply` stores (`minecraft:desert`/`2` ->
    /// `desert`, `hell` -> `nether_wastes`), produced
    /// only through the live48 validator
    /// (`BedrockBiomeSource::flat_from_config`, via
    /// [`canonical_flat_biome`]) -- no name table and
    /// no JSON codec is duplicated here.
    /// A Velors JSON definition document is also
    /// accepted as the value (routed through
    /// `live48::biome_source::definition_from_config_json`,
    /// which decodes/resolves/encodes it there); the
    /// stored/rendered form stays this properties
    /// grammar, never JSON, so the rendered file
    /// re-parses through `apply`.
    /// An invalid
    /// direct field write errors naming the key, the
    /// value and the validator's typed cause, never
    /// a substituted plains. [`Config::value_of`]
    /// (hence [`Config::render_properties`] and the
    /// `ensure_layout` save of server.properties) is
    /// the production caller; there an encode error
    /// falls back to preserving the invalid value
    /// verbatim, so the rendered file re-parses with
    /// the error named (module docs).
    pub fn encoded_flat_biome(
        &self,
    ) -> Result<String, String> {
        canonical_flat_biome(&self.flat_biome)
    }
    /// Canonical encoded `checkerboard-biomes` value
    /// for the save/render path: empty when no
    /// checkerboard is selected, else
    /// `scale=<scale>;<bare-name>[,<bare-name>...]`
    /// with board order and repeats preserved (the
    /// deduped `possible_*` reports must not be used
    /// to encode, or repeats weighting the board
    /// would be lost), produced only through the
    /// live48 validators (`flat_from_config` per
    /// member plus
    /// `validate_checkerboard_config_entry`, via
    /// [`parse_checkerboard_biomes`]). Same seam
    /// limit and error contract as
    /// [`Config::encoded_flat_biome`]: an invalid
    /// scale/member errors naming the key, the value
    /// and the typed cause, never clamped, defaulted
    /// or dropped; `value_of`/render preserve an
    /// invalid direct write verbatim instead.
    pub fn encoded_checkerboard_biomes(
        &self,
    ) -> Result<String, String> {
        canonical_checkerboard_biomes(
            &self.checkerboard_biomes)
    }
    pub fn gen_options(&self) -> GenOptions {
        // Same world_type normalisation as apply()/clamp()/
        // value_of("level-type"): a direct field write of
        // "FLAT"/"superflat"/" VOID " used to render as
        // flat/void in server.properties while generation
        // here silently stayed vanilla -- the one typed
        // getter that did not canonicalise its field.
        // Allocation-free form of the old
        // trim+to_ascii_lowercase match (eq_any_ascii_case
        // trims and folds ASCII case only, exactly the
        // spellings the lowercase form accepted).
        GenOptions {
            generation: self.generation_enabled,
            structures: self.structures_enabled,
            caves: self.caves_enabled,
            ores: self.ores_enabled,
            trees: self.trees_enabled,
            decoration: self.decoration_enabled,
            flat: eq_any_ascii_case(
                &self.world_type,
                &["flat", "superflat", "minecraft:flat"]),
            void: eq_any_ascii_case(
                &self.world_type, &["void", "empty"]),
            flat_decoration: self.flat_decoration,
            flat_lakes: self.flat_lakes,
        }
    }
    /// Typed snapshot of the 25 BDS keys ([`BDS_KEYS`]) for
    /// server.rs: enums instead of stored strings, thresholds
    /// clamped, `port_v6` never 0. Safe after direct field
    /// writes (garbage enum strings fall back to the BDS
    /// vanilla default, exactly as `clamp()` normalises).
    pub fn bds_settings(&self) -> BdsSettings {
        BdsSettings {
            port_v6: self.port_v6,
            texturepack_required: self.texturepack_required,
            enable_lan_visibility: self.enable_lan_visibility,
            server_authoritative_movement:
                ServerAuthoritativeMovement::parse(
                    &self.server_authoritative_movement)
                    .unwrap_or_default(),
            player_movement_score_threshold:
                self.player_movement_score_threshold,
            player_movement_action_direction_threshold:
                self.player_movement_action_direction_threshold,
            player_movement_distance_threshold:
                self.player_movement_distance_threshold,
            player_movement_duration_threshold_in_ms:
                self.player_movement_duration_threshold_in_ms,
            correct_player_movement: self.correct_player_movement,
            server_authoritative_block_breaking:
                self.server_authoritative_block_breaking,
            chat_restriction:
                ChatRestriction::parse(&self.chat_restriction)
                    .unwrap_or_default(),
            disable_player_interaction:
                self.disable_player_interaction,
            client_side_chunk_generation_enabled:
                self.client_side_chunk_generation_enabled,
            block_network_ids_are_hashes:
                self.block_network_ids_are_hashes,
            compression_algorithm:
                CompressionAlgorithm::parse(
                    &self.compression_algorithm)
                    .unwrap_or_default(),
            emit_server_telemetry: self.emit_server_telemetry,
            allow_outbound_script_debugging:
                self.allow_outbound_script_debugging,
            allow_inbound_script_debugging:
                self.allow_inbound_script_debugging,
            content_log_file_enabled:
                self.content_log_file_enabled,
            content_log_console_output_enabled:
                self.content_log_console_output_enabled,
            content_log_level:
                ContentLogLevel::parse(&self.content_log_level)
                    .unwrap_or_default(),
            disable_persona: self.disable_persona,
            disable_custom_skins: self.disable_custom_skins,
            server_build_radius_ratio:
                parse_build_radius_ratio(
                    &self.server_build_radius_ratio),
            script_debugger_auto_attach:
                ScriptDebuggerAutoAttach::parse(
                    &self.script_debugger_auto_attach)
                    .unwrap_or_default(),
        }
        .normalised()
    }
    /// Write a typed snapshot back into the stored fields
    /// (canonical spellings, clamped), so `value_of` /
    /// `render_properties` round-trip it exactly. Inverse of
    /// [`Config::bds_settings`].
    pub fn apply_bds_settings(&mut self, bds: BdsSettings) {
        let bds = bds.normalised();
        self.port_v6 = bds.port_v6;
        self.texturepack_required = bds.texturepack_required;
        self.enable_lan_visibility = bds.enable_lan_visibility;
        self.server_authoritative_movement =
            bds.server_authoritative_movement.as_str().into();
        self.player_movement_score_threshold =
            bds.player_movement_score_threshold;
        self.player_movement_action_direction_threshold =
            bds.player_movement_action_direction_threshold;
        self.player_movement_distance_threshold =
            bds.player_movement_distance_threshold;
        self.player_movement_duration_threshold_in_ms =
            bds.player_movement_duration_threshold_in_ms;
        self.correct_player_movement = bds.correct_player_movement;
        self.server_authoritative_block_breaking =
            bds.server_authoritative_block_breaking;
        self.chat_restriction = bds.chat_restriction.as_str().into();
        self.disable_player_interaction =
            bds.disable_player_interaction;
        self.client_side_chunk_generation_enabled =
            bds.client_side_chunk_generation_enabled;
        self.block_network_ids_are_hashes =
            bds.block_network_ids_are_hashes;
        self.compression_algorithm =
            bds.compression_algorithm.as_str().into();
        self.emit_server_telemetry = bds.emit_server_telemetry;
        self.allow_outbound_script_debugging =
            bds.allow_outbound_script_debugging;
        self.allow_inbound_script_debugging =
            bds.allow_inbound_script_debugging;
        self.content_log_file_enabled =
            bds.content_log_file_enabled;
        self.content_log_console_output_enabled =
            bds.content_log_console_output_enabled;
        self.content_log_level =
            bds.content_log_level.as_str().into();
        self.disable_persona = bds.disable_persona;
        self.disable_custom_skins = bds.disable_custom_skins;
        self.server_build_radius_ratio =
            match bds.server_build_radius_ratio {
                Some(r) => r.to_string(),
                None => "Disabled".into(),
            };
        self.script_debugger_auto_attach =
            bds.script_debugger_auto_attach.as_str().into();
        self.clamp();
    }
    /// Batch compression to actually use: the BDS
    /// `compression-algorithm`, forced to `none` when
    /// `network-compression-enabled=false` (the older velors
    /// master switch wins, so either key can turn it off).
    pub fn effective_compression_algorithm(
        &self,
    ) -> CompressionAlgorithm {
        if self.compression_enabled {
            self.bds_settings().compression_algorithm
        } else {
            CompressionAlgorithm::None
        }
    }
    /// Player chat may be broadcast: `chat-enabled` and the
    /// BDS `chat-restriction` must both allow it.
    pub fn chat_allowed(&self) -> bool {
        self.chat_enabled
            && self.bds_settings().chat_restriction.allows_chat()
    }
    /// Explicit insecure warning when `online_mode`
    /// is true: authentication is not
    /// implemented/unverified, so such a config must
    /// never be described as secure/authenticated.
    /// `None` for the offline default (false), which
    /// is honest explicit offline mode. True is
    /// unreachable through [`Config::apply`]
    /// (fail-closed refusal); this covers direct
    /// field writes and reload pins of a
    /// previously-true running value, whose login
    /// caller must fail closed on this warning
    /// instead of accepting an offline login.
    pub fn online_mode_insecure_warning(
        &self,
    ) -> Option<&'static str> {
        self.online_mode
            .then_some(ONLINE_MODE_INSECURE_WARNING)
    }
    /// Fail-closed validation of the online-mode
    /// request: `Err(`[`ONLINE_MODE_AUTH_UNVERIFIED_ERROR`]`)`
    /// while authentication is unverified and
    /// `online_mode` is true, `Ok(())` for explicit
    /// offline mode (false, the default). No
    /// production caller wires this yet (blocker:
    /// startup/reload must abort on `Err`, and on
    /// the same named error in the config-error
    /// list, instead of logging and continuing
    /// offline); until then this is a named guard,
    /// not end-to-end enforcement.
    pub fn validate_online_mode(
        &self,
    ) -> Result<(), &'static str> {
        if self.online_mode {
            Err(ONLINE_MODE_AUTH_UNVERIFIED_ERROR)
        } else {
            Ok(())
        }
    }
    /// [`BDS_KEYS`] whose current value differs from the BDS
    /// vanilla default, in key order (startup log: shows at
    /// a glance which BDS behaviours the operator changed).
    pub fn bds_non_default_keys(&self) -> Vec<&'static str> {
        self.non_default_keys(&BDS_KEYS)
    }
    /// [`BDS_UNCONSUMED_KEYS`] currently non-default: the
    /// values an operator changed that nothing consumes
    /// yet. server.rs log_bds_snapshot names these beside
    /// its parse-only warning (startup + /reload) so a
    /// changed value is never silently believed live.
    pub fn bds_unconsumed_non_default_keys(
        &self,
    ) -> Vec<&'static str> {
        self.non_default_keys(&BDS_UNCONSUMED_KEYS)
    }
    /// Every key whose non-default value is not fully
    /// live: [`ALL_PARSE_ONLY_KEYS`] ([`PARSE_ONLY_KEYS`]
    /// warn/wire-only, then [`BDS_UNCONSUMED_KEYS`] zero
    /// consumers), filtered to changed values. One call
    /// for a startup/reload warning so an
    /// operator-changed value is never silently believed
    /// enforced. server.rs log_bds_snapshot calls this
    /// at startup and on /reload.
    /// Comparison is semantic, not raw-string:
    /// `value_of` canonicalises the BDS keys through
    /// [`Config::bds_settings`], so a direct field write
    /// of `" TRUE "`, `"disabled"`, `"INFO"` or a NaN
    /// threshold (all effectively the vanilla default)
    /// is not falsely named, while `"0.50"` still is.
    pub fn parse_only_non_default_keys(
        &self,
    ) -> Vec<&'static str> {
        self.non_default_keys(&ALL_PARSE_ONLY_KEYS)
    }

    /// Shared bulk form of the `*_non_default_keys`
    /// helpers: snapshot self and the vanilla default
    /// ONCE each, then compare every key against those
    /// snapshots. The per-key `value_of` form cloned and
    /// re-clamped the whole Config (every String field,
    /// plus flat/checkerboard canonicalisation) twice
    /// per key -- 50 full clones for BDS_KEYS alone, on
    /// every startup and /reload log snapshot.
    fn non_default_keys(
        &self,
        keys: &[&'static str],
    ) -> Vec<&'static str> {
        let (effective, bds) = self.effective_snapshot();
        let (vanilla, vanilla_bds) =
            Config::default().effective_snapshot();
        keys.iter()
            .copied()
            .filter(|k| {
                Self::value_of_effective(&effective, &bds, k)
                    != Self::value_of_effective(
                        &vanilla, &vanilla_bds, k)
            })
            .collect()
    }
    pub fn properties_path(&self) -> PathBuf {
        self.data_dir.join("server.properties")
    }
    /// worlds/<level-name>/, always exactly one safe
    /// component under worlds/: sanitised here, not only
    /// in clamp(), so a direct field write
    /// (`config.level_name = "../../etc"`, bypassing
    /// apply()) cannot make ensure_layout /
    /// resolve_world_seed / snapshot paths escape
    /// data_dir. Same sanitisation clamp() and
    /// value_of("level-name") apply, so the folder on
    /// disk always matches the rendered property.
    /// (server.rs still has one direct
    /// `worlds.join(&config.level_name)` cleanup call;
    /// owed that lane -- every path through here is safe.)
    pub fn world_dir(&self) -> PathBuf {
        self.data_dir.join("worlds").join(
            persistence::safe_component(
                self.level_name.trim(), "world"))
    }
    pub fn players_dir(&self) -> PathBuf {
        self.data_dir.join("players")
    }
    /// Atomic-write options honouring save-backups.
    pub fn atomic_options(&self) -> persistence::AtomicOptions {
        persistence::AtomicOptions { backup: self.save_backups }
    }
    /// The configured format as the persistence-layer enum,
    /// for one-call persistence::save_player_format /
    /// load_player_format users. server.rs instead gates
    /// each representation on writes_kv_state() /
    /// writes_nbt_state() below, which delegate here.
    pub fn persistence_format_kind(
        &self,
    ) -> persistence::PersistenceFormat {
        persistence::PersistenceFormat::parse(
            &self.persistence_format)
            .unwrap_or_default()
    }
    /// Whether saves should write the Velors-harmonized NBT
    /// state (`level-state.nbt` / player `.nbt`).
    pub fn writes_nbt_state(&self) -> bool {
        self.persistence_format_kind().writes_nbt()
    }
    /// Whether saves should still write the legacy KV text.
    pub fn writes_kv_state(&self) -> bool {
        self.persistence_format_kind().writes_kv()
    }
    /// Whether loads may read the NBT state. Same gate as
    /// writes: `kv`-only must not resurrect a stale `.nbt`
    /// (and vice versa), so read/write allow-sets coincide.
    pub fn reads_nbt_state(&self) -> bool {
        self.writes_nbt_state()
    }
    /// Whether loads may read the legacy KV text.
    pub fn reads_kv_state(&self) -> bool {
        self.writes_kv_state()
    }
    /// Set the format from the persistence-layer enum (the
    /// stored string is always its canonical `as_str()`).
    pub fn set_persistence_format(
        &mut self,
        kind: persistence::PersistenceFormat,
    ) {
        self.persistence_format = kind.as_str().into();
    }
    /// worlds/<level-name>/level-state.nbt (time/weather/
    /// gamerules/spawn; see persistence::WorldStateRecord).
    pub fn level_state_path(&self) -> PathBuf {
        self.world_dir().join(persistence::LEVEL_STATE_NAME)
    }
    /// Current value of a property as written in
    /// server.properties: the *effective* canonical value,
    /// i.e. what apply() of the rendered text would store.
    pub fn value_of(&self, key: &str) -> Option<String> {
        // Same key spellings apply() accepts (aliases, case,
        // underscores), so a lookup can never disagree with
        // the parser about which property a name means.
        let canonical = canonical_key(key);
        // Canonicalise through clamp() on a clone, for
        // every key, not just the BDS/persistence ones:
        // a direct field write bypassing apply() used to
        // render verbatim here, so render_properties()
        // could emit a file that re-parsed with errors
        // (server-ip=localhost, log-level=banana,
        // level-type=banana) or to different values
        // (view-distance=999, tick-rate=NaN, port=0,
        // server-name with ';'/newlines, level-name=..).
        // BDS keys additionally render through the typed
        // snapshot (" TRUE " -> "server-auth", "disabled"
        // -> "Disabled", NaN threshold -> its default,
        // ratio "0.50" -> "0.5"); together this is what
        // makes the *_non_default_keys helpers semantic,
        // not textual. A single lookup pays one clone;
        // bulk callers (render_properties, the
        // *_non_default_keys helpers) snapshot once via
        // effective_snapshot and reuse it for every key
        // instead of re-cloning/re-clamping per key.
        let (effective, bds) = self.effective_snapshot();
        Self::value_of_effective(&effective, &bds, &canonical)
    }

    /// The clamped canonical view `value_of` renders
    /// from, plus its typed BDS snapshot. Built once
    /// and shared by bulk lookups; `self` is untouched.
    fn effective_snapshot(&self) -> (Config, BdsSettings) {
        let mut effective = self.clone();
        effective.clamp();
        let bds = effective.bds_settings();
        (effective, bds)
    }

    /// `value_of` against an already-built
    /// [`Config::effective_snapshot`]: `canonical` must
    /// already be a canonical key spelling (bulk
    /// callers iterate PROPERTIES / the *_KEYS tables,
    /// whose entries are canonical by construction).
    fn value_of_effective(
        effective: &Config,
        bds: &BdsSettings,
        canonical: &str,
    ) -> Option<String> {
        Some(match canonical {
            "default-player-permission-level" =>
                if effective.op_all_players { "operator" } else { "member" }
                    .to_string(),
            "server-name" => effective.server_name.clone(),
            "motd" => effective.motd.clone(),
            "max-players" => effective.max_players.to_string(),
            "online-mode" => effective.online_mode.to_string(),
            "white-list" => effective.white_list.to_string(),
            "op-all-players" => effective.op_all_players.to_string(),
            "allow-cheats" => effective.allow_cheats.to_string(),
            "level-name" => effective.level_name.clone(),
            "level-seed" => if effective.seed_specified {
                effective.world_seed.to_string()
            } else {
                String::new()
            },
            "level-type" => effective.world_type.clone(),
            // Biome-source values render through the
            // canonical encode (live48 validator only);
            // an invalid direct write is preserved
            // verbatim (trimmed by clamp) so the file
            // re-parses with the typed error named,
            // never silently substituted.
            "flat-biome" => effective.encoded_flat_biome()
                .unwrap_or_else(|_|
                    effective.flat_biome.clone()),
            "checkerboard-biomes" => effective
                .encoded_checkerboard_biomes()
                .unwrap_or_else(|_|
                    effective.checkerboard_biomes.clone()),
            "flat-decoration" => effective.flat_decoration.to_string(),
            "flat-lakes" => effective.flat_lakes.to_string(),
            "gamemode" => gamemode_name(effective.gamemode).to_string(),
            "force-gamemode" => effective.force_gamemode.to_string(),
            "difficulty" => difficulty_name(effective.difficulty).to_string(),
            "hardcore" => effective.hardcore.to_string(),
            "bonus-chest" => effective.bonus_chest.to_string(),
            "view-distance" => effective.view_distance.to_string(),
            "simulation-distance" => effective.simulation_distance.to_string(),
            "tick-rate" => effective.tick_rate.to_string(),
            "spawn-protection" => effective.spawn_protection.to_string(),
            "max-world-size" => effective.max_world_size.to_string(),
            "player-idle-timeout" => effective.player_idle_timeout.to_string(),
            "generation-enabled" => effective.generation_enabled.to_string(),
            "worldgenerator" => effective.generation_engine.as_str().to_string(),
            "structures-enabled" => effective.structures_enabled.to_string(),
            "caves-enabled" => effective.caves_enabled.to_string(),
            "ores-enabled" => effective.ores_enabled.to_string(),
            "trees-enabled" => effective.trees_enabled.to_string(),
            "decoration-enabled" => effective.decoration_enabled.to_string(),
            "mobai" => effective.mobai_engine.as_str().to_string(),
            "mob-ai-enabled" => effective.mob_ai_enabled.to_string(),
            "mob-spawning-enabled" => effective.mob_spawning_enabled.to_string(),
            "lighting-enabled" => effective.lighting_enabled.to_string(),
            "weather-enabled" => effective.weather_enabled.to_string(),
            "autosave-enabled" => effective.autosave_enabled.to_string(),
            "entities-enabled" => effective.entities_enabled.to_string(),
            "nether-enabled" => effective.nether_enabled.to_string(),
            "end-enabled" => effective.end_enabled.to_string(),
            "plugins-enabled" => effective.plugins_enabled.to_string(),
            "datapacks-enabled" => effective.datapacks_enabled.to_string(),
            "resource-packs-enabled" => effective.resource_packs_enabled.to_string(),
            "behavior-packs-enabled" => effective.behavior_packs_enabled.to_string(),
            "pvp" => effective.pvp.to_string(),
            "hunger-enabled" => effective.hunger_enabled.to_string(),
            "fall-damage" => effective.fall_damage.to_string(),
            "fire-damage" => effective.fire_damage.to_string(),
            "drowning-damage" => effective.drowning_damage.to_string(),
            "freeze-damage" => effective.freeze_damage.to_string(),
            "natural-regeneration" => effective.natural_regeneration.to_string(),
            "keep-inventory" => effective.keep_inventory.to_string(),
            "mob-griefing" => effective.mob_griefing.to_string(),
            "do-mob-loot" => effective.do_mob_loot.to_string(),
            "do-tile-drops" => effective.do_tile_drops.to_string(),
            "do-entity-drops" => effective.do_entity_drops.to_string(),
            "tnt-explodes" => effective.tnt_explodes.to_string(),
            "respawn-blocks-explode" => effective.respawn_blocks_explode.to_string(),
            "show-coordinates" => effective.show_coordinates.to_string(),
            "show-death-messages" => effective.show_death_messages.to_string(),
            "command-block-output" => effective.command_block_output.to_string(),
            "send-command-feedback" => effective.send_command_feedback.to_string(),
            "do-insomnia" => effective.do_insomnia.to_string(),
            "do-daylight-cycle" => effective.do_daylight_cycle.to_string(),
            "do-weather-cycle" => effective.do_weather_cycle.to_string(),
            "do-fire-tick" => effective.do_fire_tick.to_string(),
            "immediate-respawn" => effective.immediate_respawn.to_string(),
            "do-limited-crafting" => effective.do_limited_crafting.to_string(),
            "recipes-unlock" => effective.recipes_unlock.to_string(),
            "show-border-effect" => effective.show_border_effect.to_string(),
            "show-days-played" => effective.show_days_played.to_string(),
            "show-recipe-messages" => effective.show_recipe_messages.to_string(),
            "show-tags" => effective.show_tags.to_string(),
            "function-command-limit" => effective.function_command_limit.to_string(),
            "players-sleeping-percentage" => effective.players_sleeping_percentage.to_string(),
            "spawn-animals" => effective.spawn_animals.to_string(),
            "spawn-monsters" => effective.spawn_monsters.to_string(),
            "spawn-npcs" => effective.spawn_npcs.to_string(),
            "village-siege" => effective.village_siege.to_string(),
            "natural-spawn-interval-ticks" => effective.natural_spawn_interval_ticks.to_string(),
            "mob-cap-multiplier" => effective.mob_cap_multiplier.to_string(),
            "random-tick-speed" => effective.random_tick_speed.to_string(),
            "spawn-radius" => effective.spawn_radius.to_string(),
            "max-command-chain-length" => effective.max_command_chain_length.to_string(),
            "weather-cycle-interval-ticks" => effective.weather_cycle_interval_ticks.to_string(),
            "allow-flight" => effective.allow_flight.to_string(),
            "chat-enabled" => effective.chat_enabled.to_string(),
            "command-blocks-enabled" => effective.command_blocks_enabled.to_string(),
            "entity-visibility-distance" => effective.entity_visibility_distance.to_string(),
            "item-despawn-seconds" => effective.item_despawn_seconds.to_string(),
            "log-level" => effective.log_level.clone(),
            "log-color" => effective.log_color.to_string(),
            "log-timestamp" => effective.log_timestamp.to_string(),
            "log-timestamp-format" => effective.log_timestamp_format.clone(),
            "log-threads" => effective.log_threads.to_string(),
            "log-thread-ids" => effective.log_thread_ids.to_string(),
            "log-target" => effective.log_target.to_string(),
            "packet-log" => effective.packet_log.to_string(),
            "console-tty" => effective.console_tty.to_string(),
            "console-enabled" => effective.console_enabled.to_string(),
            "max-packet-size" => effective.max_packet_size.to_string(),
            "initial-time-of-day" => effective.initial_time_of_day.to_string(),
            "server-port" => effective.port.to_string(),
            "server-ip" => effective.server_ip.clone(),
            "max-mtu" => effective.max_mtu.to_string(),
            "network-compression-enabled" => effective.compression_enabled.to_string(),
            "network-compression-threshold" => effective.compression_threshold.to_string(),
            "session-timeout-seconds" => effective.session_timeout_seconds.to_string(),
            "chunk-send-budget" => effective.chunk_send_budget.to_string(),
            "join-chunk-budget" => effective.join_chunk_budget.to_string(),
            "server-portv6" => bds.port_v6.to_string(),
            "texturepack-required" => bds.texturepack_required.to_string(),
            "enable-lan-visibility" => bds.enable_lan_visibility.to_string(),
            "server-authoritative-movement" => bds.server_authoritative_movement.as_str().to_string(),
            "player-movement-score-threshold" => bds.player_movement_score_threshold.to_string(),
            "player-movement-action-direction-threshold" => bds.player_movement_action_direction_threshold.to_string(),
            "player-movement-distance-threshold" => bds.player_movement_distance_threshold.to_string(),
            "player-movement-duration-threshold-in-ms" => bds.player_movement_duration_threshold_in_ms.to_string(),
            "correct-player-movement" => bds.correct_player_movement.to_string(),
            "server-authoritative-block-breaking" => bds.server_authoritative_block_breaking.to_string(),
            "chat-restriction" => bds.chat_restriction.as_str().to_string(),
            "disable-player-interaction" => bds.disable_player_interaction.to_string(),
            "client-side-chunk-generation-enabled" => bds.client_side_chunk_generation_enabled.to_string(),
            "block-network-ids-are-hashes" => bds.block_network_ids_are_hashes.to_string(),
            "compression-algorithm" => bds.compression_algorithm.as_str().to_string(),
            "emit-server-telemetry" => bds.emit_server_telemetry.to_string(),
            "allow-outbound-script-debugging" => bds.allow_outbound_script_debugging.to_string(),
            "allow-inbound-script-debugging" => bds.allow_inbound_script_debugging.to_string(),
            "content-log-file-enabled" => bds.content_log_file_enabled.to_string(),
            "content-log-console-output-enabled" => bds.content_log_console_output_enabled.to_string(),
            "content-log-level" => bds.content_log_level.as_str().to_string(),
            "disable-persona" => bds.disable_persona.to_string(),
            "disable-custom-skins" => bds.disable_custom_skins.to_string(),
            "server-build-radius-ratio" => match bds.server_build_radius_ratio { Some(r) => r.to_string(), None => "Disabled".to_string() },
            "script-debugger-auto-attach" => bds.script_debugger_auto_attach.as_str().to_string(),
            "worker-threads" => effective.threads.to_string(),
            "network-threads" => effective.network_threads.to_string(),
            "chunk-generation-threads" => effective.chunk_generation_threads.to_string(),
            "entity-threads" => effective.entity_threads.to_string(),
            "max-cached-chunks" => effective.max_cached_chunks.to_string(),
            "autosave-interval-seconds" => effective.autosave_interval_seconds.to_string(),
            "log-to-file" => effective.log_to_file.to_string(),
            "player-data-saving" => effective.player_data_saving.to_string(),
            "crash-reports-enabled" => effective.crash_reports_enabled.to_string(),
            "save-backups" => effective.save_backups.to_string(),
            "save-on-shutdown" => effective.save_on_shutdown.to_string(),
            "entity-persistence" => effective.entity_persistence.to_string(),
            "world-lock" => effective.world_lock.to_string(),
            "persistence-format" =>
                effective.persistence_format_kind().as_str().to_string(),
            _ => return None,
        })
    }

    /// Apply one `key=value` pair. Unknown keys and bad values are
    /// errors (reported to the operator), never silently ignored.
    pub fn apply(&mut self, key: &str, value: &str) -> Result<(), String> {
        // Keys are case/whitespace-insensitive (`MOTD = x` used to
        // be an "unknown property" error and silently keep the
        // default); values keep their case.
        let key_owned = canonical_key(key);
        let key = key_owned.as_str();
        let v = value.trim();
        match key {
            "server-name" => { self.server_name = v.to_string(); }
            "motd" => { self.motd = v.to_string(); }
            "max-players" => { self.max_players = v.parse().map_err(|_| bad(key, v, "u32"))?; }
            "online-mode" => {
                let parsed = parse_bool(v)
                    .ok_or_else(|| bad(key, v, "true|false"))?;
                // Fail closed: authentication is not
                // implemented/unverified, so true must
                // not be accepted and then silently
                // served as offline logins under a
                // "secure" label. Keep the previous
                // value, like every other apply error;
                // false (the default) is explicit
                // offline mode and stays accepted.
                if parsed {
                    return Err(
                        ONLINE_MODE_AUTH_UNVERIFIED_ERROR
                            .to_string());
                }
                self.online_mode = false;
            }
            "white-list" => { self.white_list = parse_bool(v).ok_or_else(|| bad(key, v, "true|false"))?; }
            // BDS permission level: only operator grants op;
            // member/visitor both map to op_all_players=false
            // (the visitor/member distinction is not modeled).
            "default-player-permission-level" => {
                self.op_all_players = match v.to_ascii_lowercase().as_str() {
                    "operator" | "op" => true,
                    "member" | "visitor" => false,
                    _ => return Err(bad(key, v,
                        "visitor|member|operator")),
                };
            }
            "op-all-players" => { self.op_all_players = parse_bool(v).ok_or_else(|| bad(key, v, "true|false"))?; }
            "allow-cheats" => { self.allow_cheats = parse_bool(v).ok_or_else(|| bad(key, v, "true|false"))?; }
            "level-name" => { self.level_name = v.to_string(); }
            "level-seed" => {
                let v = v.trim();
                if v.is_empty() {
                    // Vanilla: empty level-seed = random seed.
                    // Roll the random i64 at parse time;
                    // resolve_world_seed() then either replaces
                    // it with the persisted seed of an existing
                    // world or persists this roll for a new one.
                    self.world_seed = Self::random_seed_i64();
                    self.seed_specified = false;
                    self.seed_source = "random".into();
                } else {
                    // Numeric seed as-is; text seed hashed with
                    // Java String.hashCode, like vanilla.
                    self.world_seed = v.parse::<i64>().unwrap_or_else(|_| {
                        let mut h: i32 = 0;
                        for u in v.encode_utf16() {
                            h = h.wrapping_mul(31).wrapping_add(u as i32);
                        }
                        h as i64
                    });
                    self.seed_specified = true;
                    self.seed_source = "manual".into();
                }
            }
            "level-type" => { self.world_type = match v.to_ascii_lowercase().as_str() {
                // BDS DEFAULT/FLAT and the Java namespaced
                // ids for the two types velors models;
                // minecraft:large_biomes/amplified/... have
                // no velors generation and stay errors.
                "vanilla" | "normal" | "default"
                | "minecraft:normal" => "vanilla".into(),
                "flat" | "superflat" | "minecraft:flat" =>
                    "flat".into(),
                "void" | "empty" => "void".into(),
                _ => return Err(bad(key, v, "vanilla|flat|void")),
            }; }
            // Validated via flat_from_config and stored
            // canonical (see canonical_flat_biome); an
            // invalid value errors here, at parse time,
            // and keeps the previous value -- never a
            // silent plains.
            "flat-biome" => {
                self.flat_biome = canonical_flat_biome(v)?;
            }
            // Members resolved to Bedrock ids and the
            // entry validated via
            // validate_checkerboard_config_entry here, at
            // parse/load time, stored canonical (see
            // parse_checkerboard_biomes); an invalid
            // value errors naming it and keeps the
            // previous value -- never a silent default
            // board. Empty explicitly selects none.
            "checkerboard-biomes" => {
                self.checkerboard_biomes =
                    canonical_checkerboard_biomes(v)?;
            }
            "flat-decoration" => { self.flat_decoration = parse_bool(v).ok_or_else(|| bad(key, v, "true|false"))?; }
            "flat-lakes" => { self.flat_lakes = parse_bool(v).ok_or_else(|| bad(key, v, "true|false"))?; }
            "gamemode" => { self.gamemode = parse_gamemode(v).ok_or_else(|| bad(key, v, "survival|creative|adventure|spectator"))?; }
            "force-gamemode" => { self.force_gamemode = parse_bool(v).ok_or_else(|| bad(key, v, "true|false"))?; }
            "difficulty" => { self.difficulty = parse_difficulty(v).ok_or_else(|| bad(key, v, "peaceful|easy|normal|hard"))?; }
            "hardcore" => { self.hardcore = parse_bool(v).ok_or_else(|| bad(key, v, "true|false"))?; }
            "bonus-chest" => { self.bonus_chest = parse_bool(v).ok_or_else(|| bad(key, v, "true|false"))?; }
            "view-distance" => { self.view_distance = v.parse().map_err(|_| bad(key, v, "i32"))?; }
            "simulation-distance" => { self.simulation_distance = v.parse().map_err(|_| bad(key, v, "i32"))?; }
            "tick-rate" => { self.tick_rate = v.parse().map_err(|_| bad(key, v, "f64"))?; }
            "spawn-protection" => { self.spawn_protection = v.parse().map_err(|_| bad(key, v, "i32"))?; }
            "max-world-size" => { self.max_world_size = v.parse().map_err(|_| bad(key, v, "i32"))?; }
            "player-idle-timeout" => { self.player_idle_timeout = v.parse().map_err(|_| bad(key, v, "i64"))?; }
            "generation-enabled" => { self.generation_enabled = parse_bool(v).ok_or_else(|| bad(key, v, "true|false"))?; }
            "worldgenerator" => { self.generation_engine = GenerationEngine::parse(v).ok_or_else(|| bad(key, v, "bedrock|java"))?; }
            "structures-enabled" => { self.structures_enabled = parse_bool(v).ok_or_else(|| bad(key, v, "true|false"))?; }
            "caves-enabled" => { self.caves_enabled = parse_bool(v).ok_or_else(|| bad(key, v, "true|false"))?; }
            "ores-enabled" => { self.ores_enabled = parse_bool(v).ok_or_else(|| bad(key, v, "true|false"))?; }
            "trees-enabled" => { self.trees_enabled = parse_bool(v).ok_or_else(|| bad(key, v, "true|false"))?; }
            "decoration-enabled" => { self.decoration_enabled = parse_bool(v).ok_or_else(|| bad(key, v, "true|false"))?; }
            "mobai" => { self.mobai_engine = GenerationEngine::parse(v).ok_or_else(|| bad(key, v, "bedrock|java"))?; }
            "mob-ai-enabled" => { self.mob_ai_enabled = parse_bool(v).ok_or_else(|| bad(key, v, "true|false"))?; }
            "mob-spawning-enabled" => { self.mob_spawning_enabled = parse_bool(v).ok_or_else(|| bad(key, v, "true|false"))?; }
            "lighting-enabled" => { self.lighting_enabled = parse_bool(v).ok_or_else(|| bad(key, v, "true|false"))?; }
            "weather-enabled" => { self.weather_enabled = parse_bool(v).ok_or_else(|| bad(key, v, "true|false"))?; }
            "autosave-enabled" => { self.autosave_enabled = parse_bool(v).ok_or_else(|| bad(key, v, "true|false"))?; }
            "entities-enabled" => { self.entities_enabled = parse_bool(v).ok_or_else(|| bad(key, v, "true|false"))?; }
            "nether-enabled" => { self.nether_enabled = parse_bool(v).ok_or_else(|| bad(key, v, "true|false"))?; }
            "end-enabled" => { self.end_enabled = parse_bool(v).ok_or_else(|| bad(key, v, "true|false"))?; }
            "plugins-enabled" => { self.plugins_enabled = parse_bool(v).ok_or_else(|| bad(key, v, "true|false"))?; }
            "datapacks-enabled" => { self.datapacks_enabled = parse_bool(v).ok_or_else(|| bad(key, v, "true|false"))?; }
            "resource-packs-enabled" => { self.resource_packs_enabled = parse_bool(v).ok_or_else(|| bad(key, v, "true|false"))?; }
            "behavior-packs-enabled" => { self.behavior_packs_enabled = parse_bool(v).ok_or_else(|| bad(key, v, "true|false"))?; }
            "pvp" => { self.pvp = parse_bool(v).ok_or_else(|| bad(key, v, "true|false"))?; }
            "hunger-enabled" => { self.hunger_enabled = parse_bool(v).ok_or_else(|| bad(key, v, "true|false"))?; }
            "fall-damage" => { self.fall_damage = parse_bool(v).ok_or_else(|| bad(key, v, "true|false"))?; }
            "fire-damage" => { self.fire_damage = parse_bool(v).ok_or_else(|| bad(key, v, "true|false"))?; }
            "drowning-damage" => { self.drowning_damage = parse_bool(v).ok_or_else(|| bad(key, v, "true|false"))?; }
            "freeze-damage" => { self.freeze_damage = parse_bool(v).ok_or_else(|| bad(key, v, "true|false"))?; }
            "natural-regeneration" => { self.natural_regeneration = parse_bool(v).ok_or_else(|| bad(key, v, "true|false"))?; }
            "keep-inventory" => { self.keep_inventory = parse_bool(v).ok_or_else(|| bad(key, v, "true|false"))?; }
            "mob-griefing" => { self.mob_griefing = parse_bool(v).ok_or_else(|| bad(key, v, "true|false"))?; }
            "do-mob-loot" => { self.do_mob_loot = parse_bool(v).ok_or_else(|| bad(key, v, "true|false"))?; }
            "do-tile-drops" => { self.do_tile_drops = parse_bool(v).ok_or_else(|| bad(key, v, "true|false"))?; }
            "do-entity-drops" => { self.do_entity_drops = parse_bool(v).ok_or_else(|| bad(key, v, "true|false"))?; }
            "tnt-explodes" => { self.tnt_explodes = parse_bool(v).ok_or_else(|| bad(key, v, "true|false"))?; }
            "respawn-blocks-explode" => { self.respawn_blocks_explode = parse_bool(v).ok_or_else(|| bad(key, v, "true|false"))?; }
            "show-coordinates" => { self.show_coordinates = parse_bool(v).ok_or_else(|| bad(key, v, "true|false"))?; }
            "show-death-messages" => { self.show_death_messages = parse_bool(v).ok_or_else(|| bad(key, v, "true|false"))?; }
            "command-block-output" => { self.command_block_output = parse_bool(v).ok_or_else(|| bad(key, v, "true|false"))?; }
            "send-command-feedback" => { self.send_command_feedback = parse_bool(v).ok_or_else(|| bad(key, v, "true|false"))?; }
            "do-insomnia" => { self.do_insomnia = parse_bool(v).ok_or_else(|| bad(key, v, "true|false"))?; }
            "do-daylight-cycle" => { self.do_daylight_cycle = parse_bool(v).ok_or_else(|| bad(key, v, "true|false"))?; }
            "do-weather-cycle" => { self.do_weather_cycle = parse_bool(v).ok_or_else(|| bad(key, v, "true|false"))?; }
            "do-fire-tick" => { self.do_fire_tick = parse_bool(v).ok_or_else(|| bad(key, v, "true|false"))?; }
            "immediate-respawn" => { self.immediate_respawn = parse_bool(v).ok_or_else(|| bad(key, v, "true|false"))?; }
            "do-limited-crafting" => { self.do_limited_crafting = parse_bool(v).ok_or_else(|| bad(key, v, "true|false"))?; }
            "recipes-unlock" => { self.recipes_unlock = parse_bool(v).ok_or_else(|| bad(key, v, "true|false"))?; }
            "show-border-effect" => { self.show_border_effect = parse_bool(v).ok_or_else(|| bad(key, v, "true|false"))?; }
            "show-days-played" => { self.show_days_played = parse_bool(v).ok_or_else(|| bad(key, v, "true|false"))?; }
            "show-recipe-messages" => { self.show_recipe_messages = parse_bool(v).ok_or_else(|| bad(key, v, "true|false"))?; }
            "show-tags" => { self.show_tags = parse_bool(v).ok_or_else(|| bad(key, v, "true|false"))?; }
            "function-command-limit" => { self.function_command_limit = v.parse().map_err(|_| bad(key, v, "i64"))?; }
            "players-sleeping-percentage" => { self.players_sleeping_percentage = v.parse().map_err(|_| bad(key, v, "i64"))?; }
            "spawn-animals" => { self.spawn_animals = parse_bool(v).ok_or_else(|| bad(key, v, "true|false"))?; }
            "spawn-monsters" => { self.spawn_monsters = parse_bool(v).ok_or_else(|| bad(key, v, "true|false"))?; }
            "spawn-npcs" => { self.spawn_npcs = parse_bool(v).ok_or_else(|| bad(key, v, "true|false"))?; }
            "village-siege" => { self.village_siege = parse_bool(v).ok_or_else(|| bad(key, v, "true|false"))?; }
            "natural-spawn-interval-ticks" => { self.natural_spawn_interval_ticks = v.parse().map_err(|_| bad(key, v, "u64"))?; }
            "mob-cap-multiplier" => { self.mob_cap_multiplier = v.parse().map_err(|_| bad(key, v, "f64"))?; }
            "random-tick-speed" => { self.random_tick_speed = v.parse().map_err(|_| bad(key, v, "i64"))?; }
            "spawn-radius" => { self.spawn_radius = v.parse().map_err(|_| bad(key, v, "i64"))?; }
            "max-command-chain-length" => { self.max_command_chain_length = v.parse().map_err(|_| bad(key, v, "i64"))?; }
            "weather-cycle-interval-ticks" => { self.weather_cycle_interval_ticks = v.parse().map_err(|_| bad(key, v, "u64"))?; }
            "allow-flight" => { self.allow_flight = parse_bool(v).ok_or_else(|| bad(key, v, "true|false"))?; }
            "chat-enabled" => { self.chat_enabled = parse_bool(v).ok_or_else(|| bad(key, v, "true|false"))?; }
            "command-blocks-enabled" => { self.command_blocks_enabled = parse_bool(v).ok_or_else(|| bad(key, v, "true|false"))?; }
            "entity-visibility-distance" => { self.entity_visibility_distance = v.parse().map_err(|_| bad(key, v, "f64"))?; }
            "item-despawn-seconds" => { self.item_despawn_seconds = v.parse().map_err(|_| bad(key, v, "u64"))?; }
            "log-level" => { self.log_level = match v.to_ascii_lowercase().as_str() {
                "trace" | "debug" | "info" | "error" | "off" =>
                    v.to_ascii_lowercase(),
                "warn" | "warning" => "warn".into(),
                _ => return Err(bad(key, v, "trace|debug|info|warn|error|off")),
            }; }
            "log-color" => { self.log_color = parse_bool(v).ok_or_else(|| bad(key, v, "true|false"))?; }
            "log-timestamp" => { self.log_timestamp = parse_bool(v).ok_or_else(|| bad(key, v, "true|false"))?; }
            "log-timestamp-format" => { self.log_timestamp_format = match v.to_ascii_lowercase().as_str() {
                "time" | "datetime" | "none" => v.to_ascii_lowercase(),
                _ => return Err(bad(key, v, "time|datetime|none")),
            }; }
            "log-threads" => { self.log_threads = parse_bool(v).ok_or_else(|| bad(key, v, "true|false"))?; }
            "log-thread-ids" => { self.log_thread_ids = parse_bool(v).ok_or_else(|| bad(key, v, "true|false"))?; }
            "log-target" => { self.log_target = parse_bool(v).ok_or_else(|| bad(key, v, "true|false"))?; }
            "packet-log" => { self.packet_log = parse_bool(v).ok_or_else(|| bad(key, v, "true|false"))?; }
            "console-tty" => { self.console_tty = parse_bool(v).ok_or_else(|| bad(key, v, "true|false"))?; }
            "console-enabled" => { self.console_enabled = parse_bool(v).ok_or_else(|| bad(key, v, "true|false"))?; }
            "max-packet-size" => { self.max_packet_size = v.parse().map_err(|_| bad(key, v, "usize"))?; }
            "initial-time-of-day" => { self.initial_time_of_day = v.parse().map_err(|_| bad(key, v, "i64"))?; }
            "server-port" => { self.port = v.parse().map_err(|_| bad(key, v, "u16"))?; }
            "server-ip" => {
                // Bind is IPv4-only (server.rs); a hostname/IPv6
                // value used to pass config and only fail at bind.
                if !v.is_empty()
                    && v.parse::<std::net::Ipv4Addr>().is_err()
                {
                    return Err(bad(key, v, "IPv4 address or empty"));
                }
                self.server_ip = v.to_string();
            }
            "max-mtu" => { self.max_mtu = v.parse().map_err(|_| bad(key, v, "u16"))?; }
            "network-compression-enabled" => { self.compression_enabled = parse_bool(v).ok_or_else(|| bad(key, v, "true|false"))?; }
            "network-compression-threshold" => { self.compression_threshold = v.parse().map_err(|_| bad(key, v, "u16"))?; }
            "session-timeout-seconds" => { self.session_timeout_seconds = v.parse().map_err(|_| bad(key, v, "u64"))?; }
            "chunk-send-budget" => { self.chunk_send_budget = v.parse().map_err(|_| bad(key, v, "usize"))?; }
            "join-chunk-budget" => { self.join_chunk_budget = v.parse().map_err(|_| bad(key, v, "usize"))?; }
            "server-portv6" => { self.port_v6 = v.parse().map_err(|_| bad(key, v, "u16"))?; }
            "texturepack-required" => { self.texturepack_required = parse_bool(v).ok_or_else(|| bad(key, v, "true|false"))?; }
            "enable-lan-visibility" => { self.enable_lan_visibility = parse_bool(v).ok_or_else(|| bad(key, v, "true|false"))?; }
            "server-authoritative-movement" => { self.server_authoritative_movement = match v.to_ascii_lowercase().as_str() {
                // Legacy BDS bool spelling: true=server-auth.
                "true" | "server-auth" => "server-auth".into(),
                "false" | "client-auth" => "client-auth".into(),
                "server-auth-with-rewind" => "server-auth-with-rewind".into(),
                _ => return Err(bad(key, v, "client-auth|server-auth|server-auth-with-rewind")),
            }; }
            "player-movement-score-threshold" => { self.player_movement_score_threshold = v.parse().map_err(|_| bad(key, v, "i64"))?; }
            "player-movement-action-direction-threshold" => { self.player_movement_action_direction_threshold = v.parse().map_err(|_| bad(key, v, "f64"))?; }
            "player-movement-distance-threshold" => { self.player_movement_distance_threshold = v.parse().map_err(|_| bad(key, v, "f64"))?; }
            "player-movement-duration-threshold-in-ms" => { self.player_movement_duration_threshold_in_ms = v.parse().map_err(|_| bad(key, v, "i64"))?; }
            "correct-player-movement" => { self.correct_player_movement = parse_bool(v).ok_or_else(|| bad(key, v, "true|false"))?; }
            "server-authoritative-block-breaking" => { self.server_authoritative_block_breaking = parse_bool(v).ok_or_else(|| bad(key, v, "true|false"))?; }
            "chat-restriction" => { self.chat_restriction = match v.to_ascii_lowercase().as_str() {
                "none" => "None".into(),
                "dropped" => "dropped".into(),
                "disabled" => "disabled".into(),
                _ => return Err(bad(key, v, "None|dropped|disabled")),
            }; }
            "disable-player-interaction" => { self.disable_player_interaction = parse_bool(v).ok_or_else(|| bad(key, v, "true|false"))?; }
            "client-side-chunk-generation-enabled" => { self.client_side_chunk_generation_enabled = parse_bool(v).ok_or_else(|| bad(key, v, "true|false"))?; }
            "block-network-ids-are-hashes" => { self.block_network_ids_are_hashes = parse_bool(v).ok_or_else(|| bad(key, v, "true|false"))?; }
            "compression-algorithm" => { self.compression_algorithm = match v.to_ascii_lowercase().as_str() {
                "zlib" | "snappy" | "none" => v.to_ascii_lowercase(),
                _ => return Err(bad(key, v, "zlib|snappy|none")),
            }; }
            "emit-server-telemetry" => { self.emit_server_telemetry = parse_bool(v).ok_or_else(|| bad(key, v, "true|false"))?; }
            "allow-outbound-script-debugging" => { self.allow_outbound_script_debugging = parse_bool(v).ok_or_else(|| bad(key, v, "true|false"))?; }
            "allow-inbound-script-debugging" => { self.allow_inbound_script_debugging = parse_bool(v).ok_or_else(|| bad(key, v, "true|false"))?; }
            "content-log-file-enabled" => { self.content_log_file_enabled = parse_bool(v).ok_or_else(|| bad(key, v, "true|false"))?; }
            "content-log-console-output-enabled" => { self.content_log_console_output_enabled = parse_bool(v).ok_or_else(|| bad(key, v, "true|false"))?; }
            "content-log-level" => { self.content_log_level = match v.to_ascii_lowercase().as_str() {
                "error" | "warning" | "info" | "verbose" => v.to_ascii_lowercase(),
                _ => return Err(bad(key, v, "error|warning|info|verbose")),
            }; }
            "disable-persona" => { self.disable_persona = parse_bool(v).ok_or_else(|| bad(key, v, "true|false"))?; }
            "disable-custom-skins" => { self.disable_custom_skins = parse_bool(v).ok_or_else(|| bad(key, v, "true|false"))?; }
            "server-build-radius-ratio" => {
                // BDS: "Disabled" or a finite ratio in
                // [0.0, 1.0]; anything else is an operator
                // error, not a silent clamp.
                if v.eq_ignore_ascii_case("disabled") {
                    self.server_build_radius_ratio = "Disabled".into();
                } else {
                    match v.parse::<f64>() {
                        Ok(r) if r.is_finite()
                            && (0.0..=1.0).contains(&r) => {
                            self.server_build_radius_ratio =
                                r.to_string();
                        }
                        _ => return Err(bad(key, v,
                            "Disabled|0.0-1.0")),
                    }
                }
            }
            "script-debugger-auto-attach" => { self.script_debugger_auto_attach = match v.to_ascii_lowercase().as_str() {
                "disabled" | "connect" | "listen" => v.to_ascii_lowercase(),
                _ => return Err(bad(key, v, "disabled|connect|listen")),
            }; }
            "worker-threads" => { self.threads = v.parse().map_err(|_| bad(key, v, "usize"))?; }
            "network-threads" => { self.network_threads = v.parse().map_err(|_| bad(key, v, "usize"))?; }
            "chunk-generation-threads" => { self.chunk_generation_threads = v.parse().map_err(|_| bad(key, v, "usize"))?; }
            "entity-threads" => { self.entity_threads = v.parse().map_err(|_| bad(key, v, "usize"))?; }
            "max-cached-chunks" => { self.max_cached_chunks = v.parse().map_err(|_| bad(key, v, "usize"))?; }
            "autosave-interval-seconds" => { self.autosave_interval_seconds = v.parse().map_err(|_| bad(key, v, "u64"))?; }
            "log-to-file" => { self.log_to_file = parse_bool(v).ok_or_else(|| bad(key, v, "true|false"))?; }
            "player-data-saving" => { self.player_data_saving = parse_bool(v).ok_or_else(|| bad(key, v, "true|false"))?; }
            "crash-reports-enabled" => { self.crash_reports_enabled = parse_bool(v).ok_or_else(|| bad(key, v, "true|false"))?; }
            "save-backups" => { self.save_backups = parse_bool(v).ok_or_else(|| bad(key, v, "true|false"))?; }
            "save-on-shutdown" => { self.save_on_shutdown = parse_bool(v).ok_or_else(|| bad(key, v, "true|false"))?; }
            "entity-persistence" => { self.entity_persistence = parse_bool(v).ok_or_else(|| bad(key, v, "true|false"))?; }
            "world-lock" => { self.world_lock = parse_bool(v).ok_or_else(|| bad(key, v, "true|false"))?; }
            "persistence-format" => {
                // Single source of truth: persistence.rs owns
                // the accepted spellings (parse/as_str).
                match persistence::PersistenceFormat::parse(v) {
                    Some(kind) => self.set_persistence_format(kind),
                    None => return Err(bad(key, v, "both|nbt|kv")),
                }
            }
            _ => return Err(format!("unknown property '{}'", key)),
        }
        self.clamp();
        Ok(())
    }

    fn clamp(&mut self) {
        self.max_players = self.max_players.clamp(1, 1000);
        // Port 0 binds an ephemeral UDP port no client can
        // find (stale generated files carry server-port=0);
        // fall back to the BDS vanilla port.
        if self.port == 0 {
            self.port = 19132;
        }
        if self.port_v6 == 0 {
            self.port_v6 = 19133;
        }
        // BDS movement thresholds: keep finite and inside
        // 0..=MOVEMENT_*_MAX so a future server.rs wiring
        // never sees NaN/negative, and its score/ms/
        // squared-distance arithmetic cannot overflow on
        // an i64::MAX / 1e308 operator value (same rules
        // as BdsSettings::normalised for direct writes).
        self.player_movement_score_threshold = self
            .player_movement_score_threshold
            .clamp(0, MOVEMENT_SCORE_THRESHOLD_MAX);
        self.player_movement_duration_threshold_in_ms = self
            .player_movement_duration_threshold_in_ms
            .clamp(0, MOVEMENT_DURATION_THRESHOLD_MS_MAX);
        if !self.player_movement_action_direction_threshold.is_finite() {
            self.player_movement_action_direction_threshold = 0.85;
        }
        self.player_movement_action_direction_threshold = self
            .player_movement_action_direction_threshold.clamp(0.0, 1.0);
        if !self.player_movement_distance_threshold.is_finite() {
            self.player_movement_distance_threshold = 0.3;
        }
        self.player_movement_distance_threshold = self
            .player_movement_distance_threshold
            .clamp(0.0, MOVEMENT_DISTANCE_THRESHOLD_MAX);
        // Canonicalise -0.0 in the stored fields too, not
        // only in the typed snapshot: clamp(-0.0, 0.0, ..)
        // keeps the sign, and the raw field is what a
        // future wiring lane would read first.
        if self.player_movement_action_direction_threshold == 0.0 {
            self.player_movement_action_direction_threshold = 0.0;
        }
        if self.player_movement_distance_threshold == 0.0 {
            self.player_movement_distance_threshold = 0.0;
        }
        // Enum-like BDS fields: direct writes normalise
        // too, through the same typed parsers
        // bds_settings() uses (their defaults are exactly
        // the old match fallbacks: garbage movement ->
        // server-auth, garbage chat -> None, garbage
        // compression -> zlib). set_canonical keeps the
        // already-canonical common case allocation-free:
        // clamp() runs per apply() line, so the old
        // trim+lowercase+into() per field per line was
        // pure re-allocation after the first pass.
        let canonical = ServerAuthoritativeMovement::parse(
            &self.server_authoritative_movement)
            .unwrap_or_default().as_str();
        set_canonical(
            &mut self.server_authoritative_movement,
            canonical);
        let canonical =
            ChatRestriction::parse(&self.chat_restriction)
                .unwrap_or_default().as_str();
        set_canonical(&mut self.chat_restriction, canonical);
        let canonical = CompressionAlgorithm::parse(
            &self.compression_algorithm)
            .unwrap_or_default().as_str();
        set_canonical(
            &mut self.compression_algorithm, canonical);
        let canonical =
            ContentLogLevel::parse(&self.content_log_level)
                .unwrap_or_default().as_str();
        set_canonical(&mut self.content_log_level, canonical);
        let canonical = ScriptDebuggerAutoAttach::parse(
            &self.script_debugger_auto_attach)
            .unwrap_or_default().as_str();
        set_canonical(
            &mut self.script_debugger_auto_attach,
            canonical);
        match parse_build_radius_ratio(
            &self.server_build_radius_ratio)
        {
            // "-0" parses and clamps to -0.0, which
            // rendered back as "-0"; canonicalise.
            Some(r) => {
                let r = r.clamp(0.0, 1.0);
                let canonical =
                    (if r == 0.0 { 0.0 } else { r }).to_string();
                set_canonical(
                    &mut self.server_build_radius_ratio,
                    &canonical);
            }
            None => set_canonical(
                &mut self.server_build_radius_ratio,
                "Disabled"),
        }
        self.view_distance = self.view_distance.clamp(2, 32);
        // BDS tick-distance range is 4-12; floor stays 2
        // for phone perf, ceiling is vanilla's 12 (a 32
        // simulation radius ticked far beyond view).
        self.simulation_distance = self.simulation_distance.clamp(2, 12);
        // "NaN"/"inf" parse as f64; a NaN tick-rate used to reach
        // Duration::from_secs_f64 in the tick loop and panic.
        if !self.tick_rate.is_finite() {
            self.tick_rate = 20.0;
        }
        self.tick_rate = self.tick_rate.clamp(1.0, 100.0);
        self.max_mtu = self.max_mtu.clamp(400, 65535);
        if !self.mob_cap_multiplier.is_finite() {
            self.mob_cap_multiplier = 1.0;
        }
        self.mob_cap_multiplier = self.mob_cap_multiplier.clamp(0.1, 10.0);
        if !self.entity_visibility_distance.is_finite() {
            self.entity_visibility_distance = 96.0;
        }
        self.entity_visibility_distance =
            self.entity_visibility_distance.clamp(16.0, 512.0);
        self.gamemode =
            velors_core::game_mode::GameMode::from_id_clamped(self.gamemode)
                .id();
        self.difficulty = self.difficulty.clamp(0, 3);
        // No upper clamp on spawn-protection /
        // max-world-size / function-command-limit /
        // max-command-chain-length / players-sleeping-
        // percentage / the spawn+weather intervals:
        // vanilla gamerule ranges run to i64::MAX (or
        // beyond 100% = never, <=0 = one player), the
        // consumers only compare/cast, and a huge value
        // is the operator's "effectively never/always".
        // Capping them would deviate, not protect.
        self.spawn_protection = self.spawn_protection.max(0);
        self.max_world_size = self.max_world_size.max(0);
        // Upper clamp is load-bearing here, unlike the
        // above: server.rs computes idle minutes * 60
        // in i64, so a huge value overflowed (panic in
        // debug, wrapped to a tiny/negative timeout in
        // release = instant idle kicks). 1_000_000
        // minutes (~1.9 years) is still "never" in
        // practice; 0 = never is preserved.
        self.player_idle_timeout =
            self.player_idle_timeout.clamp(0, 1_000_000);
        self.random_tick_speed = self.random_tick_speed.clamp(0, 4096);
        self.spawn_radius = self.spawn_radius.clamp(0, 128);
        self.function_command_limit =
            self.function_command_limit.max(0);
        self.max_command_chain_length =
            self.max_command_chain_length.max(0);
        self.initial_time_of_day =
            self.initial_time_of_day.rem_euclid(24000);
        self.max_packet_size =
            self.max_packet_size.clamp(1024, 64 * 1024 * 1024);
        self.session_timeout_seconds =
            self.session_timeout_seconds.clamp(1, 3600);
        // 0 = periodic autosave off (tick_autosave); cap the rest.
        self.autosave_interval_seconds =
            self.autosave_interval_seconds.min(86400);
        // Absurd thread counts fail pool creation / exhaust memory.
        self.threads = self.threads.min(256);
        self.network_threads = self.network_threads.min(256);
        self.chunk_generation_threads =
            self.chunk_generation_threads.min(256);
        self.entity_threads = self.entity_threads.min(256);
        self.natural_spawn_interval_ticks =
            self.natural_spawn_interval_ticks.max(1);
        self.weather_cycle_interval_ticks =
            self.weather_cycle_interval_ticks.max(20);
        // Minimums guard existing installs whose server.properties
        // still carries the old 2/9 budgets: at those rates the
        // client sat on a black loading screen with no movement
        // controls while chunks trickled in (0.6.2 regression).
        self.chunk_send_budget = self.chunk_send_budget.clamp(12, 64);
        self.join_chunk_budget = self.join_chunk_budget.clamp(9, 128);
        // Cap: an unbounded cache is an OOM knob, and
        // item-despawn-seconds is multiplied by 20 (ticks)
        // in server.rs, where a huge u64 would overflow.
        // 0 stays 0 = never despawn.
        self.max_cached_chunks =
            self.max_cached_chunks.clamp(16, 65536);
        self.item_despawn_seconds =
            self.item_despawn_seconds.min(86400);
        // level-name becomes a folder name: exactly one safe
        // component. ".." used to escape worlds/ into the data
        // directory itself; "CON"/trailing dots break on Windows.
        self.level_name =
            persistence::safe_component(self.level_name.trim(), "world");
        // Newlines in identity strings would corrupt the rendered
        // server.properties and the server-list ping.
        // ';' is the RakNet pong field separator and BDS
        // forbids it in server-name; raknet.rs escapes the
        // motd field but not the name (sub-motd) field, so
        // a ';' here shifted every later pong field.
        if self.server_name.contains(';') {
            self.server_name =
                self.server_name.replace(';', "");
        }
        for text in [&mut self.server_name, &mut self.motd] {
            // Already-clean fast path (the common case
            // after the first clamp, and clamp runs per
            // apply() line): no control chars, within
            // the 512-char cap and already trimmed is
            // exactly what the transform below returns,
            // so skip its three allocations. Anything
            // else takes the unchanged transform, in
            // the same filter -> take(512) -> trim order.
            let clean = text.trim() == text.as_str()
                && !text.chars().any(|c| c.is_control())
                && text.chars().take(513).count() <= 512;
            if !clean {
                *text = text
                    .chars()
                    .filter(|c| !c.is_control())
                    // Identity strings ride every RakNet
                    // pong and the rendered properties
                    // file; an unbounded value is a
                    // per-ping amplifier. 512 chars is
                    // far beyond any real name/MOTD.
                    .take(512)
                    .collect::<String>()
                    .trim()
                    .to_string();
            }
        }
        if self.server_name.is_empty() {
            self.server_name = "velors".into();
        }
        // Direct field writes bypass apply()'s validation.
        let canonical = persistence::PersistenceFormat::parse(
            &self.persistence_format)
            .unwrap_or_default()
            .as_str();
        set_canonical(&mut self.persistence_format, canonical);
        // Same for the other enum-like fields: a direct write
        // of "FLAT"/"superflat"/garbage must not reach gen
        // options or the log formatter un-normalised.
        // eq_any_ascii_case is the allocation-free form
        // of the old trim+to_ascii_lowercase match.
        let canonical = if eq_any_ascii_case(
            &self.world_type,
            &["flat", "superflat", "minecraft:flat"],
        ) {
            "flat"
        } else if eq_any_ascii_case(
            &self.world_type, &["void", "empty"])
        {
            "void"
        } else {
            "vanilla"
        };
        set_canonical(&mut self.world_type, canonical);
        // Flat biome: canonicalise valid direct writes
        // exactly as apply() stores them (minecraft:desert
        // / 2 -> desert, 1 -> plains, so value_of, reload
        // change detection and the server-routed value
        // all compare semantically; the key is out of the
        // parse-only census). An
        // INVALID direct write is the one deliberate
        // exception to clamp-to-default: it is preserved
        // (trimmed), not reset to plains, so the typed
        // getters error on it and the rendered file
        // re-parses with the error named instead of
        // silently becoming a plains world.
        let canonical = {
            let trimmed = self.flat_biome.trim();
            canonical_flat_biome(trimmed)
                .unwrap_or_else(|_| trimmed.to_string())
        };
        set_canonical(&mut self.flat_biome, &canonical);
        // Checkerboard: same canonicalise-or-preserve
        // rule as flat-biome above. An invalid direct
        // write is preserved (trimmed), not reset to
        // empty/none, so the typed getters error on it
        // and the rendered file re-parses with the error
        // named instead of silently dropping the board.
        let canonical = {
            let trimmed = self.checkerboard_biomes.trim();
            canonical_checkerboard_biomes(trimmed)
                .unwrap_or_else(|_| trimmed.to_string())
        };
        set_canonical(
            &mut self.checkerboard_biomes, &canonical);
        let canonical = if eq_any_ascii_case(
            &self.log_timestamp_format, &["datetime"])
        {
            "datetime"
        } else if eq_any_ascii_case(
            &self.log_timestamp_format, &["none"])
        {
            "none"
        } else {
            "time"
        };
        set_canonical(
            &mut self.log_timestamp_format, canonical);
        // Bind is IPv4-only; an invalid direct write would
        // only fail at bind time. Fall back to all interfaces.
        if !self.server_ip.trim().is_empty()
            && self.server_ip.trim()
                .parse::<std::net::Ipv4Addr>().is_err()
        {
            self.server_ip.clear();
        } else if self.server_ip.trim() != self.server_ip {
            self.server_ip = self.server_ip.trim().to_string();
        }
        // Same spellings/fallback as the old
        // trim+to_ascii_lowercase match, allocation-free:
        // the six levels keep their lowercase form,
        // "warning" folds to "warn", garbage to "info".
        let canonical = [
            "trace", "debug", "info", "warn", "error", "off",
        ]
        .into_iter()
        .find(|level| {
            eq_any_ascii_case(&self.log_level, &[level])
        })
        .unwrap_or_else(|| {
            if eq_any_ascii_case(&self.log_level, &["warning"])
            {
                "warn"
            } else {
                "info"
            }
        });
        set_canonical(&mut self.log_level, canonical);
    }

    /// Parse server.properties text; returns per-line errors.
    /// A repeated key (aliases included: `allow-list` after
    /// `white-list`, `default-player-permission-level`
    /// after `op-all-players`) still applies, last value
    /// wins as in
    /// vanilla, but is named in the returned errors: an
    /// appended override block silently shadowing the
    /// operator's earlier edit is exactly the kind of
    /// "I changed it and nothing happened" this file's
    /// other guards exist to prevent.
    pub fn apply_properties_text(&mut self, text: &str) -> Vec<String> {
        self.apply_properties_text_tracked(text).0
    }

    /// [`Config::apply_properties_text`] plus the two key
    /// sets the reload/load guards need: keys whose line
    /// errored and never applied successfully anywhere in
    /// the file (reload pins those to the running value
    /// instead of resetting them to the default -- the
    /// fresh config starts from defaults, so a typo'd
    /// `gamemode=creativ` used to silently swap a running
    /// creative server back to survival beside the error),
    /// and keys the file set successfully (a non-default
    /// file value later shadowed by an env/CLI override
    /// is named, never silently dropped). Keys are the
    /// canonical PROPERTIES spelling; the one apply-only
    /// alias (`default-player-permission-level`) folds to
    /// `op-all-players`, the property it writes.
    fn apply_properties_text_tracked(
        &mut self,
        text: &str,
    ) -> (Vec<String>, Vec<String>, Vec<String>) {
        let mut errors = Vec::new();
        let mut seen: std::collections::HashMap<String, usize> =
            std::collections::HashMap::new();
        let mut applied: Vec<String> = Vec::new();
        let mut errored: Vec<String> = Vec::new();
        // A UTF-8 BOM (Windows editors) must not poison the
        // first key into an "unknown property" error.
        let text = text.strip_prefix('\u{feff}').unwrap_or(text);
        for (i, raw) in text.lines().enumerate() {
            let line = raw.trim();
            if line.is_empty() || line.starts_with('#') || line.starts_with('!') {
                continue;
            }
            let Some((k, v)) = line.split_once('=') else {
                // A malformed line naming a real key
                // (`gamemode`, `gamemode: creative`,
                // `gamemode creative`, `motd;hello`)
                // errored without joining `errored`,
                // so /reload reset that key to the
                // built-in default beside the error --
                // the exact swap the bad-value pin
                // exists to prevent. Pin it like a bad
                // value; a malformed line naming no
                // real key pins nothing.
                let tracked =
                    malformed_line_tracked_key(line);
                if PROPERTIES.iter()
                    .any(|(_, key, _)| *key == tracked)
                    && !errored.contains(&tracked)
                {
                    errored.push(tracked);
                }
                errors.push(format!("line {}: expected key=value", i + 1));
                continue;
            };
            let canonical = canonical_key(k.trim());
            let tracked = tracked_property_key(&canonical);
            match self.apply(k.trim(), v) {
                Ok(()) => {
                    if !applied.contains(&tracked) {
                        applied.push(tracked.clone());
                    }
                    // Duplicate detection keys on the
                    // tracked property, not the spelling:
                    // `op-all-players` after
                    // `default-player-permission-level`
                    // (or vice versa) writes the same
                    // field and used to shadow silently,
                    // the one alias pair canonical_key
                    // does not fold together.
                    if let Some(first) = seen.get(&tracked) {
                        errors.push(format!(
                            "line {}: duplicate property '{}' \
                             (first set on line {}; this later \
                             value wins)",
                            i + 1, tracked, first));
                    } else {
                        seen.insert(tracked, i + 1);
                    }
                }
                Err(e) => {
                    // Only a real property can be pinned to
                    // its running value on reload; an
                    // unknown key names nothing to keep.
                    // Junk after a real key
                    // (`gamemode creative=survival`,
                    // `gamemode:=creative`,
                    // `gamemode?=survival`) still names
                    // that key, so pin it too instead of
                    // resetting it beside the error.
                    let pin = if PROPERTIES.iter()
                        .any(|(_, key, _)| *key == tracked)
                    {
                        Some(tracked)
                    } else {
                        let candidate =
                            malformed_line_tracked_key(k);
                        PROPERTIES.iter()
                            .any(|(_, key, _)| *key == candidate)
                            .then_some(candidate)
                    };
                    if let Some(pin) = pin {
                        if !errored.contains(&pin) {
                            errored.push(pin);
                        }
                    }
                    errors.push(format!("line {}: {}", i + 1, e));
                }
            }
        }
        // A key that applied successfully on any line
        // (before or after the bad one) holds a file
        // value, not a default: never pin over it.
        errored.retain(|key| !applied.contains(key));
        (errors, errored, applied)
    }

    /// Render the full commented default server.properties.
    pub fn render_properties(&self) -> String {
        let mut out = String::new();
        out.push_str("# velors server.properties\n");
        out.push_str(&format!(
            "# velors {} - Minecraft Bedrock {} (protocol {})\n",
            SOFTWARE_VERSION, MINECRAFT_VERSION, PROTOCOL_VERSION));
        out.push_str("# Edit a value, then run /reload in game or `reload` in the console.\n");
        out.push_str("# Properties marked (restart) only fully apply after a restart.\n");
        out.push_str("# VELORS_* env vars and --port override this file; a shadowed\n");
        out.push_str("# non-default value below is named on load/reload, not dropped.\n");
        // One clamped snapshot for the whole file:
        // value_of(key) here re-cloned and re-clamped
        // the entire Config for each of the 150 keys.
        let (effective, bds) = self.effective_snapshot();
        let mut section = "";
        for (sec, key, comment) in PROPERTIES {
            if *sec != section {
                section = sec;
                out.push_str(&format!("\n# ===== {} =====\n", sec));
            }
            // worldgenerator's comment is EXBY's exact
            // one-line text with nothing added, so the
            // usual restart suffix is suppressed for
            // that key only (it stays restart-only:
            // RESTART_PROPERTIES + the reload pin).
            let restart = if *key != WORLDGENERATOR_KEY
                && *key != MOBAI_KEY
                && RESTART_PROPERTIES.contains(key) {
                " (restart)"
            } else { "" };
            out.push_str(&format!("# {}{}\n", comment, restart));
            // Strip control chars: a direct field write with
            // a newline must not inject extra (partial) rows
            // into the rendered file.
            let value: String =
                Self::value_of_effective(&effective, &bds, key)
                .unwrap_or_default()
                .chars()
                .filter(|c| !c.is_control())
                .collect();
            out.push_str(&format!("{}={}\n", key, value));
        }
        out
    }
}


fn bad(key: &str, v: &str, want: &str) -> String {
    format!("{}: '{}' is not a valid {} value", key, v, want)
}

/// Clear config error for a refused `flat-biome` value:
/// names the key, the (trimmed) value, what was expected
/// and the underlying `flat_from_config` refusal, and
/// states the no-substitute rule so an operator never
/// reads the kept previous value as a silent plains.
fn flat_biome_error(
    value: &str,
    cause: &dyn std::fmt::Display,
) -> String {
    format!(
        "{}: '{}' is not a valid biome name or Bedrock \
         biome id value ({}); refusing it instead of \
         silently using {}",
        FLAT_BIOME_KEY, value.trim(), cause,
        FLAT_BIOME_DEFAULT)
}

/// Validate one `flat-biome` config value through
/// `crate::live48::biome_source::BedrockBiomeSource::
/// flat_from_config` (name spellings, aliases and decimal
/// ids exactly as that constructor accepts them; empty,
/// unknown, foreign-namespace, wrongly-cased and unknown
/// ids refused) and return the canonical bare biome name
/// to store (`minecraft:desert`/`2` -> `desert`,
/// `hell` -> `nether_wastes`, `1` -> `plains`), so
/// rendering, reload change detection and the
/// server-routed value all compare the effective
/// biome, not the spelling (the key is out of the
/// parse-only census). The name comes from the validated source
/// itself, never a second table here.
fn canonical_flat_biome(value: &str) -> Result<String, String> {
    let source = crate::live48::biome_source::
        BedrockBiomeSource::flat_from_config(value)
        .map_err(|e| flat_biome_error(value, &e))?;
    if let Some(name) = source.possible_java_names()
        .into_iter().next()
    {
        return Ok(name.strip_prefix("minecraft:")
            .unwrap_or(&name).to_string());
    }
    // Unreachable today (every id flat_from_config accepts
    // has a canonical name); keep the validated id rather
    // than inventing a name or falling back to plains.
    source.possible_bedrock_ids().into_iter().next()
        .map(|id| id.to_string())
        .ok_or_else(|| flat_biome_error(
            value, &"validated source reported no biome"))
}

/// Clear config error for a refused
/// `checkerboard-biomes` value: names the key, the
/// (trimmed) value, the expected grammar and the
/// underlying typed refusal, and states the
/// no-substitute rule so an operator never reads the
/// kept previous value as a silent default board.
fn checkerboard_biomes_error(
    value: &str,
    cause: &dyn std::fmt::Display,
) -> String {
    format!(
        "{}: '{}' is not a valid checkerboard entry \
         (expected scale=<0..=62>;<biome>[,<biome>...] \
         or empty for none; {}); refusing it instead of \
         silently using a default checkerboard",
        CHECKERBOARD_BIOMES_KEY, value.trim(), cause)
}

/// Parse + validate one `checkerboard-biomes` config
/// value, returning `(canonical stored form, member
/// Bedrock ids in board order, scale)`. Empty (after
/// trimming) is the explicit no-checkerboard selection
/// and returns the empty canonical form with no ids;
/// callers that must distinguish it check emptiness
/// first ([`Config::checkerboard_entry`]). A non-empty
/// value must carry an explicit `scale=<i32>;` prefix:
/// a bare member list is refused, never silently given
/// the vanilla codec's absent-field default `2`.
/// Members are resolved to Bedrock ids through
/// `flat_from_config` (name spellings, aliases and
/// decimal ids exactly as that constructor accepts
/// them; `#tag` members refused -- no tag registry is
/// bundled, list the biomes explicitly), then the
/// resolved entry is validated by
/// `crate::live48::biome_source::
/// validate_checkerboard_config_entry` before anything
/// is stored, so its typed refusal (scale outside
/// `0..=62`, empty member list, unknown member id)
/// propagates to the config author. Check order
/// matches that validator (scale, then emptiness, then
/// members): an out-of-range scale is reported even
/// beside an unknown member name. The canonical form
/// is `scale=<scale>;<bare-name>[,<bare-name>...]`,
/// names from the validated sources themselves (never
/// a second table here), board order and repeats
/// preserved.
fn parse_checkerboard_biomes(
    value: &str,
) -> Result<(String, Vec<i32>, i32), String> {
    let value = value.trim();
    if value.is_empty() {
        return Ok((String::new(), Vec::new(), 0));
    }
    // Velors JSON definition form:
    // checkerboard-biomes={"type":"minecraft:checkerboard",...}
    // routes through live48::biome_source definition path
    // (decode+resolve+encode+sampler cross-check); stored
    // canonical form stays scale=<scale>;<names>.
    if value.starts_with('{') {
        // Non-checkerboard definition arms are valid
        // biome-source selections; their stored form
        // stays the JSON document verbatim (no
        // properties grammar restates them), validated
        // through the definition path. Member ids
        // reported are the source's possible ids and
        // scale 0 is a placeholder only: the canonical
        // form (this tuple's first element) is the sole
        // consumer here, `checkerboard_source` routes
        // JSON through the definition path, and
        // `checkerboard_entry` refuses a non-checkerboard
        // arm instead of handing this tuple out.
        let (definition, source) = crate::live48::biome_source::
            definition_from_config_json(value, 0)
            .map_err(|e| checkerboard_biomes_error(value, &e))?;
        if !matches!(
            definition,
            velors_world::worldgen::biome_source::
                BiomeSourceDefinition::Checkerboard { .. }
        ) {
            return Ok((
                value.to_owned(),
                source.possible_bedrock_ids(),
                0,
            ));
        }
        let (ids, scale) = crate::live48::biome_source::
            definition_checkerboard_from_config_json(value)
            .map_err(|e| checkerboard_biomes_error(value, &e))?;
        let mut names = Vec::new();
        for id in &ids {
            let source = crate::live48::biome_source::
                BedrockBiomeSource::fixed(*id)
                .map_err(|e| checkerboard_biomes_error(value, &e))?;
            names.push(
                source.possible_java_names().into_iter().next()
                    .map(|n| n.strip_prefix("minecraft:")
                        .unwrap_or(&n).to_string())
                    .unwrap_or_else(|| id.to_string()));
        }
        return Ok((format!("scale={scale};{}", names.join(",")), ids, scale));
    }
    let Some((scale_part, members_part)) =
        value.split_once(';')
    else {
        return Err(checkerboard_biomes_error(
            value,
            &"missing explicit scale=<scale>; prefix \
              (a bare member list is not given the \
              codec default scale 2)"));
    };
    let Some(scale_text) = scale_part.trim()
        .strip_prefix("scale")
        .map(str::trim_start)
        .and_then(|rest| rest.strip_prefix('='))
    else {
        return Err(checkerboard_biomes_error(
            value,
            &"entry must start with scale=<scale>;"));
    };
    let scale_text = scale_text.trim();
    let scale: i32 = scale_text.parse().map_err(|_| {
        // A numeric scale too large for i32 is still
        // an integer -- and necessarily outside
        // 0..=62 -- so name the typed range refusal
        // (the validator's InvalidCheckerboardScale
        // wording, with the original text, since the
        // value cannot fit its i32 payload), never a
        // misleading "not an integer", a clamp to 62
        // or the codec default 2.
        let digits = scale_text.strip_prefix('+')
            .or_else(|| scale_text.strip_prefix('-'))
            .unwrap_or(scale_text);
        if !digits.is_empty()
            && digits.bytes()
                .all(|byte| byte.is_ascii_digit())
        {
            checkerboard_biomes_error(value, &format!(
                "InvalidCheckerboardScale: checkerboard \
                 scale {scale_text} is outside the vanilla \
                 codec range 0..=62; it is refused, not \
                 clamped to the range or defaulted to 2"))
        } else {
            checkerboard_biomes_error(value, &format!(
                "scale '{scale_text}' is not an integer"))
        }
    })?;
    // Scale first, matching the validator's order: an
    // out-of-range scale beside an unknown member name
    // reports the scale, not whichever member happened
    // to be resolved first. The full entry is still
    // validated below once members resolve.
    if let Err(e) = crate::live48::biome_source::
        validate_checkerboard_config_entry(&[], scale)
    {
        if matches!(
            e,
            crate::live48::biome_source::
                BiomeSourceLaneError::
                InvalidCheckerboardScale(_))
        {
            return Err(checkerboard_biomes_error(
                value, &e));
        }
    }
    let mut ids = Vec::new();
    let mut names = Vec::new();
    if !members_part.trim().is_empty() {
        for member in members_part.split(',') {
            let member = member.trim();
            if member.is_empty() {
                return Err(checkerboard_biomes_error(
                    value,
                    &"empty member in the member list \
                      (stray or trailing comma)"));
            }
            if member.starts_with('#') {
                return Err(checkerboard_biomes_error(
                    value,
                    &format!(
                        "biome tag {member} is not \
                         registered (no tag membership \
                         is bundled); list the \
                         checkerboard biomes explicitly \
                         instead")));
            }
            let source = crate::live48::biome_source::
                BedrockBiomeSource::flat_from_config(member)
                .map_err(|e| checkerboard_biomes_error(
                    value, &e))?;
            let id = source.possible_bedrock_ids()
                .into_iter().next()
                .ok_or_else(|| checkerboard_biomes_error(
                    value,
                    &"validated member reported no \
                      biome id"))?;
            let name = source.possible_java_names()
                .into_iter().next()
                .map(|n| n.strip_prefix("minecraft:")
                    .unwrap_or(&n).to_string())
                .unwrap_or_else(|| id.to_string());
            ids.push(id);
            names.push(name);
        }
    }
    // The config-entry gate: typed refusal (empty
    // member list here; scale/member ids already
    // checked above, re-checked so this surface can
    // never drift from the validator) propagates to
    // the author instead of a silent default board.
    crate::live48::biome_source::
        validate_checkerboard_config_entry(&ids, scale)
        .map_err(|e| checkerboard_biomes_error(
            value,
            &if ids.is_empty() {
                format!("empty member list ({e})")
            } else {
                e.to_string()
            }))?;
    Ok((
        format!("scale={scale};{}", names.join(",")),
        ids,
        scale,
    ))
}

/// Canonical stored form of one `checkerboard-biomes`
/// value (see [`parse_checkerboard_biomes`]); empty
/// stays empty (no checkerboard selected).
fn canonical_checkerboard_biomes(
    value: &str,
) -> Result<String, String> {
    Ok(parse_checkerboard_biomes(value)?.0)
}

/// The [`PROPERTIES`] key a canonical spelling writes:
/// every alias folds in [`canonical_key`] except
/// `default-player-permission-level`, which stays its
/// own apply/value_of arm but writes `op-all-players`.
/// Duplicate/errored/applied/shadow tracking and env
/// sources all key on this, so the alias can never
/// escape a guard its canonical spelling is under.
fn tracked_property_key(canonical: &str) -> String {
    if canonical == "default-player-permission-level" {
        "op-all-players".to_string()
    } else {
        canonical.to_string()
    }
}

/// Tracked key named by a malformed properties line:
/// the leading key-shaped token (letters/digits plus
/// `-`/`_`/`.` for aliases like `modules.caves`),
/// canonicalised and folded through
/// [`tracked_property_key`]. Junk after the key pins
/// it on /reload whether separated (`gamemode
/// creative`, `gamemode: creative`) or attached
/// (`gamemode?=survival`, `motd;hello`): the old
/// whitespace/colon-only split left punctuation-
/// attached junk naming no key, so /reload reset
/// that key to the built-in default beside the
/// error. An extended unknown key keeps its whole
/// token (`gamemode-extra`, `motd.extra`), matches
/// no property, and pins nothing.
fn malformed_line_tracked_key(raw: &str) -> String {
    let raw = raw.trim()
        .trim_start_matches('\u{feff}')
        .trim_start_matches(['"', '\'']);
    let end = raw.find(|c: char| {
        !(c.is_ascii_alphanumeric()
            || matches!(c, '-' | '_' | '.'))
    }).unwrap_or(raw.len());
    let candidate = raw[..end]
        .trim_end_matches(['-', '_', '.']);
    tracked_property_key(&canonical_key(candidate))
}

/// Name every non-default server.properties value that an
/// env var (or the CLI port) shadowed, so an operator
/// edit that cannot take effect -- on /reload *or* on
/// restart, while the override stands -- is never
/// silently dropped. A file value still at the built-in
/// default is not named: the generated file carries every
/// key, and warning on each env override of a generated
/// line would bury the real edits. Comparison is through
/// `value_of`, so spellings that mean the same effective
/// value (`0.50` vs `0.5`) do not false-positive.
fn shadowed_file_values(
    file_values: &[(String, Option<String>)],
    effective: &Config,
    env_sources: &[(String, String)],
    cli_port: Option<u16>,
) -> Vec<String> {
    // Snapshot both sides once: value_of(key) here
    // cloned and re-clamped the whole Config twice per
    // file key (up to every PROPERTIES key on each
    // load/reload). Keys are tracked canonical
    // spellings; canonical_key keeps that exact even
    // for a hypothetical alias caller.
    let (defaults, defaults_bds) =
        Config::default().effective_snapshot();
    let (effective, effective_bds) =
        effective.effective_snapshot();
    let mut warnings = Vec::new();
    for (key, file_value) in file_values {
        let canonical = canonical_key(key);
        if *file_value == Config::value_of_effective(
                &defaults, &defaults_bds, &canonical)
            || *file_value == Config::value_of_effective(
                &effective, &effective_bds, &canonical)
        {
            continue;
        }
        let source = if key == "server-port"
            && cli_port.is_some()
        {
            "the CLI port (--port)".to_string()
        } else if let Some((_, name)) = env_sources.iter()
            .find(|(k, _)| k == key)
        {
            format!("env {name}")
        } else {
            continue;
        };
        warnings.push(format!(
            "{key}={} in server.properties is shadowed by \
             {source}; the file value does not apply on \
             reload or restart while that override stands",
            file_value.as_deref().unwrap_or_default()));
    }
    warnings
}
/// `server-build-radius-ratio` stored form -> typed:
/// `Disabled`/garbage/non-finite = `None` (dynamic).
fn parse_build_radius_ratio(v: &str) -> Option<f64> {
    let v = v.trim();
    if v.eq_ignore_ascii_case("disabled") {
        return None;
    }
    v.parse::<f64>().ok().filter(|r| r.is_finite())
}
fn parse_bool(v: &str) -> Option<bool> {
    if eq_any_ascii_case(v, &["true", "yes", "on", "1"]) {
        Some(true)
    } else if eq_any_ascii_case(v, &["false", "no", "off", "0"]) {
        Some(false)
    } else {
        None
    }
}
pub fn parse_gamemode(v: &str) -> Option<i32> {
    velors_core::game_mode::GameMode::from_bedrock_command_name(v.trim())
        .map(|mode| mode.id())
}
pub fn gamemode_name(m: i32) -> &'static str {
    velors_core::game_mode::GameMode::by_id(m).name()
}
pub fn parse_difficulty(v: &str) -> Option<i32> {
    if eq_any_ascii_case(v, &["peaceful", "p", "0"]) {
        Some(0)
    } else if eq_any_ascii_case(v, &["easy", "e", "1"]) {
        Some(1)
    } else if eq_any_ascii_case(v, &["normal", "n", "2"]) {
        Some(2)
    } else if eq_any_ascii_case(v, &["hard", "h", "3"]) {
        Some(3)
    } else {
        None
    }
}
pub fn difficulty_name(d: i32) -> &'static str {
    match d { 0 => "peaceful", 2 => "normal", 3 => "hard", _ => "easy" }
}

fn canonical_key(key: &str) -> String {
    // BOM (Windows editors), case, surrounding space and
    // underscores (`persistence_format`, `view_distance`)
    // all name the same property as the hyphenated key.
    let normalized = key
        .trim()
        .trim_start_matches('\u{feff}')
        .trim()
        .to_ascii_lowercase()
        .replace('_', "-");
    match normalized.as_str() {
        "seed" => "level-seed".to_string(),
        "world-seed" => "level-seed".to_string(),
        "default-gamemode" => "gamemode".to_string(),
        "game-mode" => "gamemode".to_string(),
        "port" => "server-port".to_string(),
        "threads" => "worker-threads".to_string(),
        "whitelist" => "white-list".to_string(),
        // Canonical BDS (1.21.50) / Java spellings of keys
        // this file names differently; a pasted BDS
        // server.properties must not error on its own keys.
        "allow-list" => "white-list".to_string(),
        // PocketMine/Nukkit downstream spelling: behind
        // WaterdogPE the proxy authenticates and the
        // downstream runs xbox-auth=false, which is
        // exactly online-mode=false here. true maps to
        // online-mode=true and is refused fail-closed
        // like any other online-mode=true.
        "xbox-auth" => "online-mode".to_string(),
        "tick-distance" => "simulation-distance".to_string(),
        "compression-threshold" =>
            "network-compression-threshold".to_string(),
        "server-port-v6" => "server-portv6".to_string(),
        "require-resource-pack" =>
            "texturepack-required".to_string(),
        "max-threads" => "worker-threads".to_string(),
        "allow-nether" => "nether-enabled".to_string(),
        // Java/Velors server.properties spellings whose
        // semantics velors models exactly (a pasted Velors
        // file must not error on them); Java keys with no
        // velors consumer (rate-limit, max-tick-time, ...)
        // stay unknown errors, never silently swallowed.
        "allow-end" => "end-enabled".to_string(),
        "generate-structures" => "structures-enabled".to_string(),
        // Bonus-chest spellings (bonus_chest already folds
        // to bonus-chest via the underscore rule above).
        "bonus-chest-enabled" => "bonus-chest".to_string(),
        // Village-siege spelling (village_siege already
        // folds to village-siege via the underscore rule).
        "village-siege-enabled" => "village-siege".to_string(),
        "spawn-bonus-chest" => "bonus-chest".to_string(),
        "enable-command-block" =>
            "command-blocks-enabled".to_string(),
        "modules.generation" => "generation-enabled".to_string(),
        "generation-engine" | "generation.engine"
        | "world-generator" => "worldgenerator".to_string(),
        "enable-generation" => "generation-enabled".to_string(),
        "modules.structures" => "structures-enabled".to_string(),
        "modules.caves" => "caves-enabled".to_string(),
        "modules.ores" => "ores-enabled".to_string(),
        "modules.trees" => "trees-enabled".to_string(),
        "modules.mob-ai" => "mob-ai-enabled".to_string(),
        "mob-ai-engine" | "entityengine" | "entity-engine"
        => "mobai".to_string(),
        "mob-ai" => "mob-ai-enabled".to_string(),
        "modules.spawning" => "mob-spawning-enabled".to_string(),
        "spawning-enabled" => "mob-spawning-enabled".to_string(),
        "modules.lighting" => "lighting-enabled".to_string(),
        "modules.weather" => "weather-enabled".to_string(),
        "modules.autosave" => "autosave-enabled".to_string(),
        "mtu" => "max-mtu".to_string(),
        "max-view-distance" => "view-distance".to_string(),
        "world-type" => "level-type".to_string(),
        "generator" => "level-type".to_string(),
        "save-format" => "persistence-format".to_string(),
        "modules.decoration" => "decoration-enabled".to_string(),
        "modules.entities" => "entities-enabled".to_string(),
        "modules.nether" => "nether-enabled".to_string(),
        "modules.end" => "end-enabled".to_string(),
        "modules.plugins" => "plugins-enabled".to_string(),
        "modules.datapacks" => "datapacks-enabled".to_string(),
        "modules.resource-packs" =>
            "resource-packs-enabled".to_string(),
        "modules.behavior-packs" =>
            "behavior-packs-enabled".to_string(),
        other => {
            // modules.<name> / enable-<name> for every module
            // toggle (docs/CONFIGURATION.md promises both
            // forms; only enable-generation existed before).
            let base = other
                .strip_prefix("modules.")
                .or_else(|| other.strip_prefix("enable-"));
            match base {
                Some("spawning") =>
                    "mob-spawning-enabled".to_string(),
                Some(name @ ("generation" | "structures"
                    | "caves" | "ores" | "trees" | "decoration"
                    | "mob-ai" | "mob-spawning" | "lighting"
                    | "weather" | "autosave" | "entities"
                    | "nether" | "end" | "plugins" | "datapacks"
                    | "resource-packs" | "behavior-packs")) =>
                    format!("{name}-enabled"),
                _ => other.to_string(),
            }
        }
    }
}


// ---------------------------------------------------------------------------
// Data-directory layout
// ---------------------------------------------------------------------------

/// (folder, README text) created on every startup when missing.
pub const LAYOUT_FOLDERS: &[(&str, &str)] = &[
    ("plugins",
     "# plugins/\n\nDrop velors plugins here: one folder per plugin \
      with velors-plugin.toml (Rust native, or Python/Go/PHP \
      subprocess). Loaded at startup; manage in-game or from the \
      console with /plugins [list|info|enable|disable|reload]. \
      Examples: examples/plugins/ in the repo. Docs: docs/PLUGINS.md. \
      Disable with plugins-enabled=false.\n"),
    ("datapacks",
     "# datapacks/\n\nMinecraft data packs (functions, loot tables, \
      recipes). Scanned at startup and on /reload; loading lands in \
      a later phase. Disable scanning with datapacks-enabled=false.\n"),
    ("resource_packs",
     "# resource_packs/\n\nBedrock resource packs (.mcpack or unpacked \
      folders with manifest.json) to send to joining clients. \
      Scanned at startup and on /reload; sending lands in a later \
      phase. Disable with resource-packs-enabled=false.\n"),
    ("behavior_packs",
     "# behavior_packs/\n\nBedrock behavior packs (.mcpack or unpacked \
      folders with manifest.json): custom entities, items, blocks. \
      Scanned at startup and on /reload; loading lands in a later \
      phase. Disable with behavior-packs-enabled=false.\n"),
    ("worlds",
     "# worlds/\n\nOne folder per world (level-name in \
      server.properties). Autosave snapshots are written to \
      worlds/<level-name>/ (snapshot-manifest.txt is the commit \
      point; a .bak previous generation is kept only when \
      save-backups=true). \
      Generation is deterministic from level-seed, so terrain \
      itself needs no storage; block edits, containers, entities \
      and structure records are what snapshots persist. \
      level-state.nbt (time/weather/gamerules/spawn) is written \
      beside the KV snapshot when persistence-format allows NBT; \
      the KV snapshot set itself always writes.\n"),
    ("config",
     "# config/\n\nExtra configuration files. The main settings live \
      in ../server.properties; whitelist.txt, ops.txt and \
      banned-players.txt (one name per line) live in the data \
      directory root next to it.\n"),
    ("logs",
     "# logs/\n\nServer logs. logs/latest.log receives every log line \
      when log-to-file=true in server.properties.\n"),
    ("players",
     "# players/\n\nPer-player data files \
      (<name>-<uuid8>.txt KV text and/or <name>-<uuid8>.nbt, \
      per persistence-format: position, gamemode, vitals, XP, \
      inventory, spawnpoint) written atomically (a .bak \
      backup only when save-backups=true) when a player \
      leaves and on autosave/shutdown, loaded on join (NBT \
      first, KV fallback, each only when persistence-format \
      allows it), if player-data-saving=true. See \
      persistence-format in server.properties.\n"),
    ("crash-reports",
     "# crash-reports/\n\ncrash-<timestamp>.txt reports written when \
      the server panics, if crash-reports-enabled=true. Attach one \
      to a bug report.\n"),
    (".velors/java-bundle",
     "# internal java engine data, downloaded automatically \
      on first run when missing. Nothing here is redistributed \
      with velors.
"),
    (".velors/java-resources",
     "# internal java engine resource tables, produced by the \
      same automatic first-run install.
"),
];

/// (file, contents) created in the data-directory root on every
/// startup when missing. These are the name-list files the
/// server reads at boot and on /reload; creating them (with the
/// format explained in a comment the parser strips) means a
/// fresh folder shows the operator every file they are expected
/// to edit instead of the names living only in a README.
pub const LAYOUT_FILES: &[(&str, &str)] = &[
    ("whitelist.txt",
     "# whitelist.txt -- one player name per line.\n\
      # Only used when white-list=true in server.properties; \
      an empty list then lets nobody in.\n"),
    ("ops.txt",
     "# ops.txt -- one player name per line.\n\
      # Listed players are operators (full command permission) \
      when they join.\n"),
    ("banned-players.txt",
     "# banned-players.txt -- one player name per line.\n\
      # Listed players are refused at join.\n"),
    ("banned-ips.txt",
     "# banned-ips.txt -- one IP address per line.\n\
      # Listed addresses are refused at join.\n"),
];

#[derive(Clone, Debug, Default)]
pub struct LayoutReport {
    pub created_folders: Vec<String>,
    pub created_readmes: Vec<String>,
    /// Root name-list files (LAYOUT_FILES) written this run.
    pub created_files: Vec<String>,
    pub properties_created: bool,
    /// (folder, entry count) for the four pack/plugin folders.
    pub scanned: Vec<(String, usize)>,
    /// Content-mod namespaces declared by the marker in the
    /// `datapacks/` resource root (empty when absent/disabled),
    /// validated by `velors_items::content_namespaces`.
    pub datapack_namespaces: Vec<String>,
}

impl LayoutReport {
    /// The scan log lines, one owner for startup (`[layout]`) and
    /// `/reload` (`[reload]`): per-folder entry counts plus the
    /// datapack content namespaces when the root declares any.
    pub fn scan_log_lines(&self, prefix: &str) -> Vec<String> {
        let mut lines: Vec<String> = self.scanned.iter()
            .map(|(folder, count)| format!(
                "[{prefix}] {folder}/: {count} entr{}",
                if *count == 1 { "y" } else { "ies" }))
            .collect();
        if !self.datapack_namespaces.is_empty() {
            lines.push(format!(
                "[{prefix}] datapacks content namespaces: {}",
                self.datapack_namespaces.join(", ")));
        }
        lines
    }
}

/// Create the folder layout + default server.properties under
/// `config.data_dir`, then scan the pack/plugin folders (respecting
/// their toggles). Existing files are never overwritten.
pub fn ensure_layout(config: &Config) -> std::io::Result<LayoutReport> {
    let mut report = LayoutReport::default();
    std::fs::create_dir_all(&config.data_dir)?;
    // Leftover temp files from a crashed atomic write (>1h old so
    // a concurrently running instance is never disturbed).
    persistence::cleanup_stale_tmp(&config.data_dir, 3600);
    persistence::cleanup_stale_tmp(&config.world_dir(), 3600);
    // Player saves are atomic writes too; their temp litter was
    // never cleaned.
    persistence::cleanup_stale_tmp(&config.players_dir(), 3600);
    for (folder, readme) in LAYOUT_FOLDERS {
        let dir = config.data_dir.join(folder);
        let existed = dir.exists();
        std::fs::create_dir_all(&dir)?;
        // create_new: never overwrite, even if another instance
        // created the file between our check and write.
        let readme_created =
            write_if_missing(&dir.join("README.md"), readme)?;
        if readme_created {
            report.created_readmes.push(folder.to_string());
        }
        // worlds/ and logs/ are pre-created by the seed
        // resolver and the file-log opener before this runs,
        // so existence alone hid them from the first-boot
        // "created folders" line; a README written this run
        // means this is the folder's first layout pass.
        if !existed || readme_created {
            report.created_folders.push(folder.to_string());
        }
    }
    // worlds/<level-name>/ for the autosave snapshot.
    std::fs::create_dir_all(config.world_dir())?;
    // Save-failure honesty: a directory (or other
    // non-file) squatting on server.properties used to
    // count as "existing file, never overwrite", so
    // this returned success while the rendered
    // worldgenerator=<value> selection was never saved
    // and the next restart silently reverted it; a
    // bare write error likewise named neither the path
    // nor the unsaved selection. Both are errors here,
    // with the io kind preserved. A real existing
    // regular file is still never overwritten.
    let properties_path = config.properties_path();
    let not_saved = |e: std::io::Error| {
        std::io::Error::new(e.kind(), format!(
            "cannot save {} ({}={} not saved; restart \
             will not see this selection): {}",
            properties_path.display(),
            WORLDGENERATOR_KEY,
            config.worldgenerator().as_str(), e))
    };
    let not_a_file = || not_saved(std::io::Error::new(
        std::io::ErrorKind::InvalidInput,
        "path exists but is not a regular file"));
    if properties_path.exists()
        && !properties_path.is_file()
    {
        return Err(not_a_file());
    }
    match write_if_missing(
        &properties_path,
        &config.render_properties(),
    ) {
        Ok(true) => report.properties_created = true,
        // Lost a race to a non-file: same honesty rule.
        Ok(false) if !properties_path.is_file() => {
            return Err(not_a_file());
        }
        Ok(false) => {}
        Err(e) => return Err(not_saved(e)),
    }
    // Root name-list files, same never-overwrite rule as
    // server.properties. A non-file squatting on the path is an
    // error for the same reason: the operator's whitelist/ops
    // would silently never load.
    for (file, contents) in LAYOUT_FILES {
        let path = config.data_dir.join(file);
        if path.exists() && !path.is_file() {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                format!(
                    "cannot create {}: path exists but is not \
                     a regular file",
                    path.display()
                ),
            ));
        }
        if write_if_missing(&path, contents)? {
            report.created_files.push(file.to_string());
        }
    }
    for (folder, enabled) in [
        ("plugins", config.plugins_enabled),
        ("datapacks", config.datapacks_enabled),
        ("resource_packs", config.resource_packs_enabled),
        ("behavior_packs", config.behavior_packs_enabled),
    ] {
        if !enabled {
            continue;
        }
        let count = std::fs::read_dir(config.data_dir.join(folder))
            .map(|entries| {
                entries.flatten()
                    .filter(|e| e.file_name() != "README.md"
                        && e.file_name()
                            != velors_items::content_namespaces::MARKER)
                    .count()
            })
            .unwrap_or(0);
        report.scanned.push((folder.to_string(), count));
        if folder == "datapacks" {
            report.datapack_namespaces =
                velors_items::content_namespaces::namespaces(
                    &config.data_dir.join(folder));
        }
    }
    Ok(report)
}

/// Write `contents` only when `path` does not exist yet,
/// crash-safely (temp file + hard link into place; see
/// persistence::write_if_missing_atomic). Returns true when
/// written. Existing files are never overwritten.
fn write_if_missing(path: &Path, contents: &str) -> std::io::Result<bool> {
    persistence::write_if_missing_atomic(path, contents.as_bytes())
}

/// Read a one-name-per-line list file (whitelist.txt / ops.txt /
/// banned-players.txt), reporting read errors. `#` starts a
/// comment; names are lowercased and de-duplicated. A missing file
/// is an empty list; an unreadable/invalid-UTF-8 file is an error
/// (the old code silently returned empty, which for whitelist.txt
/// could lock everyone out — or, read the other way, hide that the
/// operator's list never loaded).
pub fn read_name_list_checked(
    path: &Path,
) -> std::io::Result<Vec<String>> {
    let text = match std::fs::read_to_string(path) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            return Ok(Vec::new())
        }
        Err(e) => return Err(e),
    };
    // A UTF-8 BOM (Windows editors) must not poison the
    // first name: trim() does not strip U+FEFF, so the
    // first whitelist/ops/ban entry silently never matched
    // any joining player (same guard as properties/seed).
    let text = text.strip_prefix('\u{feff}').unwrap_or(&text);
    // HashSet dedup, first occurrence keeps its position:
    // the old Vec::contains scan was O(n^2) on a large
    // whitelist/ban list at every startup and /reload.
    // Internal whitespace runs collapse to one space:
    // joining names are compared lowercased with single
    // spaces (server.rs), so a hand-edited "John  Doe"
    // entry used to never match the player it names.
    let mut seen: std::collections::HashSet<String> =
        std::collections::HashSet::new();
    let mut out: Vec<String> = Vec::new();
    for name in text.lines().filter_map(|l| {
        let name = l
            .split('#')
            .next()
            .unwrap_or("")
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
            .to_lowercase();
        (!name.is_empty()).then_some(name)
    }) {
        if seen.insert(name.clone()) {
            out.push(name);
        }
    }
    Ok(out)
}

/// Set one `key=value` line in a properties file in
/// place, preserving every other line/comment; appends
/// the key when absent. Used by /whitelist on|off (and
/// the console equivalent) so the toggle survives
/// /reload and restart instead of reverting to the file.
pub fn set_property_in_file(
    path: &Path,
    key: &str,
    value: &str,
) -> std::io::Result<()> {
    let text = match std::fs::read_to_string(path) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound =>
            String::new(),
        Err(e) => return Err(e),
    };
    let mut out: Vec<String> = Vec::new();
    let mut done = false;
    for line in text.lines() {
        let trimmed = line.trim();
        let is_key = !trimmed.starts_with('#')
            && trimmed.split_once('=')
                .map(|(k, _)| k.trim().eq_ignore_ascii_case(key))
                .unwrap_or(false);
        if is_key && !done {
            out.push(format!("{key}={value}"));
            done = true;
        } else if is_key {
            // Drop duplicate lines for the same key: the
            // parser is last-wins, a stale duplicate below
            // would silently undo this write.
            continue;
        } else {
            out.push(line.to_string());
        }
    }
    if !done {
        out.push(format!("{key}={value}"));
    }
    let mut text = out.join("\n");
    text.push('\n');
    persistence::atomic_write_str(
        path,
        &text,
        persistence::AtomicOptions::default(),
    )
}

/// Persist a one-entry-per-line list file (ops.txt /
/// whitelist.txt / banned-players.txt / banned-ips.txt)
/// atomically, sorted and de-duplicated, with the format
/// header. Command/console mutations (/op, /ban,
/// /whitelist add, ...) write through this so access
/// changes survive a restart instead of living only in
/// memory until the next boot silently un-bans/un-ops.
pub fn write_name_list(
    path: &Path,
    header: &str,
    entries: impl IntoIterator<Item = String>,
) -> std::io::Result<()> {
    let mut names: Vec<String> = entries
        .into_iter()
        .map(|n| n.trim().to_lowercase())
        .filter(|n| !n.is_empty())
        .collect();
    names.sort();
    names.dedup();
    let mut text = String::new();
    text.push_str(header);
    if !header.ends_with('\n') {
        text.push('\n');
    }
    for name in &names {
        text.push_str(name);
        text.push('\n');
    }
    persistence::atomic_write_str(
        path,
        &text,
        persistence::AtomicOptions::default(),
    )
}

/// Back-compat wrapper: empty list on any error. Prefer
/// [`read_name_list_checked`] and log the error.
pub fn read_name_list(path: &Path) -> Vec<String> {
    read_name_list_checked(path).unwrap_or_default()
}

impl Config {
    /// Defaults + server.properties (if present) + env + CLI.
    /// `data_dir_hint` is the Android app-storage path from JNI.
    pub fn load(data_dir_hint: Option<PathBuf>) -> (Self, Vec<String>) {
        let mut c = Self::default();
        let args: Vec<String> = std::env::args().skip(1).collect();
        let (cli_dir, cli_port, mut errors) = parse_cli(&args);
        let env_dir = env_any(&["VELORS_DATA_DIR", "POCKETRUST_DATA_DIR"])
            .filter(|d| !d.trim().is_empty())
            .map(PathBuf::from);
        // CLI > env > Android hint > existing cwd install >
        // beside the executable (existing zip install, or a
        // fresh portable folder) > per-OS default. (The old
        // order let VELORS_DATA_DIR silently override an
        // explicit --data-dir; the order after that sent every
        // fresh desktop run to a hidden per-OS directory, so
        // the folder the operator put the binary in stayed
        // empty and looked broken.)
        //
        // The executable-folder candidate is vetted here, the
        // one place that knows the real exe path: refused for
        // system locations (portable_executable_dir) and, for a
        // fresh folder, probed writable -- an existing install
        // beside the exe is used even if read-only, so the
        // layout error names the real folder instead of
        // silently splitting the world into app-data. Android/
        // iOS never claim it: current_exe there is the app
        // process, and the JNI hint owns the path.
        let executable_dir = if matches!(
            std::env::consts::OS,
            "android" | "ios"
        ) {
            None
        } else {
            std::env::current_exe()
                .ok()
                .and_then(|exe| {
                    exe.parent().map(|d| d.to_path_buf())
                })
                .and_then(|dir| {
                    persistence::portable_executable_dir(
                        std::env::consts::OS,
                        &dir,
                    )
                })
                .filter(|dir| {
                    persistence::looks_like_install(dir)
                        || persistence::dir_is_writable(dir)
                })
        };
        let executable_dir_has_install = executable_dir
            .as_deref()
            .is_some_and(persistence::looks_like_install);
        let (dir, source) = persistence::resolve_data_dir(
            cli_dir,
            env_dir,
            data_dir_hint,
            persistence::looks_like_install(Path::new(".")),
            executable_dir,
            executable_dir_has_install,
            persistence::platform_data_dir(std::env::consts::OS, |k| {
                std::env::var(k).ok()
            }),
        );
        c.data_dir = dir;
        c.data_dir_source = source.describe().to_string();
        c.cli_port = cli_port;
        let mut file_values: Vec<(String, Option<String>)> =
            Vec::new();
        match std::fs::read_to_string(c.properties_path()) {
            Ok(text) => {
                let (file_errors, _errored, applied) =
                    c.apply_properties_text_tracked(&text);
                errors.extend(file_errors);
                // One snapshot for every applied key;
                // value_of per key re-cloned/re-clamped
                // the whole Config each time.
                let (snapshot, snapshot_bds) =
                    c.effective_snapshot();
                file_values = applied.iter()
                    .map(|key| (key.clone(),
                        Self::value_of_effective(
                            &snapshot, &snapshot_bds, key)))
                    .collect();
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                // first run: ensure_layout creates it
            }
            Err(e) => errors.push(format!(
                "cannot read {}: {} (using defaults)",
                c.properties_path().display(),
                e
            )),
        }
        let (env_errors, env_sources) = c.apply_env_tracked();
        errors.extend(env_errors);
        if let Some(port) = cli_port {
            c.port = port;
        }
        c.clamp();
        errors.extend(shadowed_file_values(
            &file_values, &c, &env_sources, cli_port));
        (c, errors)
    }

    /// Back-compat entry point used by main.rs.
    pub fn from_env_args() -> Self {
        Self::load(None).0
    }

    fn apply_env_tracked(
        &mut self,
    ) -> (Vec<String>, Vec<(String, String)>) {
        self.apply_env_tracked_from(
            |name| std::env::var(name).ok())
    }

    /// Env overrides for *every* property: `VELORS_<KEY>` with
    /// `-` -> `_` (e.g. VELORS_VIEW_DISTANCE, VELORS_SAVE_BACKUPS),
    /// legacy `POCKETRUST_<KEY>` fallback, plus the short aliases
    /// (VELORS_PORT/SEED/THREADS/NAME) applied last so they win.
    /// The BDS alias `default-player-permission-level` also
    /// takes `VELORS_DEFAULT_PLAYER_PERMISSION_LEVEL`,
    /// applied before (so canonical `VELORS_OP_ALL_PLAYERS`
    /// wins when both are set).
    /// Previously only 7 keys had env forms; the other 100
    /// properties were file-only despite the documented
    /// defaults < file < env < CLI order. Factored over a lookup
    /// so it is unit-testable without mutating process env.
    #[cfg(all(test, feature = "core-tests"))]
    fn apply_env_from<F>(&mut self, lookup: F) -> Vec<String>
    where
        F: Fn(&str) -> Option<String>,
    {
        self.apply_env_tracked_from(lookup).0
    }

    /// Env overrides plus, per key, the env
    /// variable that actually supplied the winning value
    /// (short alias beats the long spelling, a failed
    /// value supplies nothing), so a file value shadowed
    /// by env can be named with its shadower.
    fn apply_env_tracked_from<F>(
        &mut self,
        lookup: F,
    ) -> (Vec<String>, Vec<(String, String)>)
    where
        F: Fn(&str) -> Option<String>,
    {
        let mut errors = Vec::new();
        let mut sources: Vec<(String, String)> = Vec::new();
        let apply_one = |this: &mut Self,
                             env: &str,
                             key: &str,
                             errors: &mut Vec<String>,
                             sources: &mut Vec<(String, String)>| {
            let names = [
                format!("VELORS_{}", env),
                format!("POCKETRUST_{}", env),
            ];
            // Empty means unset, except level-seed where empty
            // is the documented "random" value — but an env
            // var set empty is far more likely an unset
            // template variable, so it never overrides file.
            // An empty VELORS_* must not shadow a real legacy
            // POCKETRUST_* value either (the old find_map
            // returned the empty string and stopped), and an
            // error names the variable actually read, not
            // always the VELORS_ spelling.
            let found = names.iter().find_map(|n| {
                lookup(n)
                    .filter(|v| !v.trim().is_empty())
                    .map(|v| (n.clone(), v))
            });
            if let Some((name, v)) = found {
                match this.apply(key, &v) {
                    Ok(()) => {
                        // Source keyed by tracked property:
                        // the permission-level alias env
                        // shadows the `op-all-players`
                        // file line, and must be named
                        // as its shadower.
                        let tracked = tracked_property_key(key);
                        sources.retain(|(k, _)| k != &tracked);
                        sources.push((tracked, name));
                    }
                    Err(e) => {
                        errors.push(format!("env {}: {}", name, e));
                    }
                }
            }
        };
        // The one apply-only alias gets its env form too
        // (a pasted BDS file's key must not be the only
        // spelling with no env override); applied first
        // so canonical VELORS_OP_ALL_PLAYERS below wins
        // when both are set, and replaces the source.
        apply_one(
            self,
            "DEFAULT_PLAYER_PERMISSION_LEVEL",
            "default-player-permission-level",
            &mut errors,
            &mut sources,
        );
        // Legacy env spelling of worldgenerator, applied
        // before the PROPERTIES loop so canonical
        // VELORS_WORLDGENERATOR wins when both are set.
        apply_one(
            self,
            "GENERATION_ENGINE",
            WORLDGENERATOR_KEY,
            &mut errors,
            &mut sources,
        );
        for (_, key, _) in PROPERTIES {
            let env = key.to_ascii_uppercase().replace('-', "_");
            apply_one(self, &env, key, &mut errors, &mut sources);
        }
        for (env, key) in [
            ("PORT", "server-port"),
            ("SEED", "level-seed"),
            ("THREADS", "worker-threads"),
            ("NAME", "server-name"),
        ] {
            apply_one(self, env, key, &mut errors, &mut sources);
        }
        (errors, sources)
    }

    /// Re-read server.properties into a fresh config (for /reload).
    /// Returns (new config, errors, keys whose value changed).
    /// If the file cannot be read at all (deleted, unreadable,
    /// invalid UTF-8), the running config is returned with
    /// the error named and no changed keys (only the
    /// restart-only `flat_biome`/`checkerboard_biomes`
    /// fields are canonicalised, exactly as
    /// `reload_from_text` stores them, with an invalid
    /// direct write preserved trimmed): building the
    /// fresh config from defaults + env and swapping it in
    /// (the old behaviour) silently reset every live setting
    /// -- motd, gamemode, gamerules, whitelist gate, budgets
    /// -- because an operator moved the file or an editor
    /// saved it in a legacy encoding. Per-line parse errors in
    /// a readable file still apply the readable lines; a key
    /// whose only line(s) errored keeps its running value
    /// (named in the errors, not reported changed) instead
    /// of resetting to the built-in default, matching
    /// `apply`'s keep-previous-value rule. A non-default
    /// file value shadowed by an env var or the CLI port is
    /// likewise named: it applies neither on reload nor on
    /// restart while the override stands, and used to
    /// vanish from `changed` and the errors alike.
    pub fn reload(&self) -> (Self, Vec<String>, Vec<String>) {
        let text = match std::fs::read_to_string(
            self.properties_path())
        {
            Ok(text) => text,
            Err(e) => {
                // Canonicalise the two restart-only
                // biome fields exactly as
                // reload_from_text does, instead of
                // returning a direct field write of
                // mapped alias text verbatim just
                // because the file could not be read;
                // an invalid direct write is preserved
                // (trimmed), never reset to plains /
                // no checkerboard, so the typed
                // getters still surface the config
                // error naming it. Everything else in
                // the running config is unchanged.
                let mut running = self.clone();
                let flat_biome = self.flat_biome.trim();
                running.flat_biome =
                    canonical_flat_biome(flat_biome)
                        .unwrap_or_else(|_|
                            flat_biome.to_string());
                let checkerboard =
                    self.checkerboard_biomes.trim();
                running.checkerboard_biomes =
                    canonical_checkerboard_biomes(
                        checkerboard)
                        .unwrap_or_else(|_|
                            checkerboard.to_string());
                return (
                    running,
                    vec![format!(
                        "cannot read {}: {} (keeping the \
                         running configuration)",
                        self.properties_path().display(), e)],
                    Vec::new(),
                );
            }
        };
        self.reload_from_text(
            &text, |name| std::env::var(name).ok())
    }

    /// [`Config::reload`] over already-read text and an
    /// env lookup, so the guards are unit-testable without
    /// mutating process env (same pattern as
    /// `apply_env_from`).
    fn reload_from_text<F>(
        &self,
        text: &str,
        lookup: F,
    ) -> (Self, Vec<String>, Vec<String>)
    where
        F: Fn(&str) -> Option<String>,
    {
        let mut fresh = Self::default();
        fresh.data_dir = self.data_dir.clone();
        fresh.data_dir_source = self.data_dir_source.clone();
        fresh.cli_port = self.cli_port;
        let (mut errors, errored, applied) =
            fresh.apply_properties_text_tracked(text);
        // Pin errored keys to the running values before
        // env/CLI, so a valid override can still win over
        // the bad file line. value_of/apply round-trip
        // every PROPERTIES key (pinned by test), and an
        // errored key is always a real property. The one
        // apply that can still fail here is an invalid
        // direct write of flat-biome/checkerboard-biomes
        // (preserved verbatim by value_of, refused by
        // apply); the restart restore below puts the
        // running field back, and the changed filter
        // keeps that transient default from being
        // reported as a change beside the error.
        // One snapshot per side for the pin and the
        // file values below: value_of per key cloned
        // and re-clamped the whole Config (with
        // flat/checkerboard canonicalisation) for
        // every errored/applied key.
        let (running, running_bds) =
            self.effective_snapshot();
        for key in &errored {
            if let Some(running) =
                Self::value_of_effective(
                    &running, &running_bds, key)
            {
                let _ = fresh.apply(key, &running);
            }
        }
        let (file_snapshot, file_bds) =
            fresh.effective_snapshot();
        let file_values: Vec<(String, Option<String>)> =
            applied.iter()
                .map(|key| (key.clone(),
                    Self::value_of_effective(
                        &file_snapshot, &file_bds, key)))
                .collect();
        let (env_errors, env_sources) =
            fresh.apply_env_tracked_from(lookup);
        errors.extend(env_errors);
        if let Some(port) = self.cli_port {
            fresh.port = port;
        }
        fresh.clamp();
        errors.extend(shadowed_file_values(
            &file_values, &fresh, &env_sources, self.cli_port));
        // Changed is computed against the file's values first, so
        // restart-only edits are still reported by name below.
        // An errored key is never reported changed on the
        // bad file line alone: it kept its running value
        // (pin above; restart restore below for the
        // invalid-direct-write biome fields whose pin
        // apply refuses, leaving the fresh default in
        // place at this point). Only a valid env override
        // (named in env_sources) or the CLI port actually
        // supplying a new value over the bad line counts
        // as a change for an errored key.
        // Snapshot both configs once for the whole
        // comparison: value_of on each side per key
        // was 2 x PROPERTIES.len() full clones +
        // clamps (flat/checkerboard canonicalisation
        // included) on every /reload.
        let (running, running_bds) =
            self.effective_snapshot();
        let (pending, pending_bds) =
            fresh.effective_snapshot();
        let changed: Vec<String> = PROPERTIES.iter()
            .map(|(_, k, _)| *k)
            .filter(|k| {
                Self::value_of_effective(
                    &running, &running_bds, k)
                    != Self::value_of_effective(
                        &pending, &pending_bds, k)
            })
            .filter(|k| {
                !errored.iter().any(|e| e == k)
                    || env_sources.iter().any(|(e, _)| e == k)
                    || (*k == "server-port"
                        && self.cli_port.is_some())
            })
            .map(|k| k.to_string())
            .collect();
        // Restart-only properties (RESTART_PROPERTIES) keep their
        // *running* values in the live config. Previously only an
        // unspecified seed was preserved: a manual level-seed edit
        // swapped the snapshot/StartGame seed away from the
        // terrain, a level-name edit moved world_dir() so
        // autosave split into a new folder, level-type flipped
        // generation for new chunks, and port/server-ip/threads
        // in the live config no longer matched the bound socket /
        // built pools. The file values apply on next start; a
        // repeat /reload keeps reporting them as changed until
        // then, which is the honest pending-restart signal.
        fresh.world_seed = self.world_seed;
        fresh.seed_specified = self.seed_specified;
        fresh.seed_source = self.seed_source.clone();
        fresh.level_name = self.level_name.clone();
        fresh.world_type = self.world_type.clone();
        // World-creation option like level-type/bonus-chest:
        // keep the running value, report the flip changed.
        // Canonicalise on store, not verbatim: a direct
        // field write of mapped alias text (hell /
        // minecraft:hell / soulsand_valley / ids) must
        // land in the live config in canonical form
        // exactly as apply()/clamp() store it, or the
        // field disagrees with value_of/render. An
        // invalid direct write is preserved (trimmed),
        // never reset to plains, so the typed getters
        // still surface the config error naming it.
        let flat_biome = self.flat_biome.trim();
        fresh.flat_biome =
            canonical_flat_biome(flat_biome)
                .unwrap_or_else(|_|
                    flat_biome.to_string());
        // Canonicalise on store, not verbatim: a direct
        // field write of mapped alias text (hell /
        // soulsand_valley / minecraft:hell / ids) must
        // land in the live config in canonical form
        // exactly as apply()/clamp() store it, or the
        // field disagrees with value_of/render. An
        // invalid direct write is preserved (trimmed),
        // never reset to none, so the typed getters
        // still surface the config error naming it.
        let checkerboard =
            self.checkerboard_biomes.trim();
        fresh.checkerboard_biomes =
            canonical_checkerboard_biomes(checkerboard)
                .unwrap_or_else(|_|
                    checkerboard.to_string());
        // Creation-time option: keep the running value so a
        // /reload flip cannot desync LevelSettings from the
        // world that was actually created (reported changed
        // above, applies to the next fresh world/start).
        fresh.bonus_chest = self.bonus_chest;
        fresh.generation_engine = self.generation_engine;
        fresh.mobai_engine = self.mobai_engine;
        fresh.flat_decoration = self.flat_decoration;
        fresh.flat_lakes = self.flat_lakes;
        fresh.port = self.port;
        fresh.port_v6 = self.port_v6;
        fresh.server_ip = self.server_ip.clone();
        fresh.max_mtu = self.max_mtu;
        fresh.threads = self.threads;
        fresh.network_threads = self.network_threads;
        fresh.chunk_generation_threads = self.chunk_generation_threads;
        fresh.entity_threads = self.entity_threads;
        // Startup-only consumers (see RESTART_PROPERTIES):
        // keep the running values so the live config never
        // claims a console/plugin/time/lock state the
        // process did not actually start with.
        fresh.console_enabled = self.console_enabled;
        fresh.console_tty = self.console_tty;
        fresh.initial_time_of_day = self.initial_time_of_day;
        fresh.plugins_enabled = self.plugins_enabled;
        fresh.world_lock = self.world_lock;
        (fresh, errors, changed)
    }

    /// Resolve the effective world seed and persist it in the
    /// world folder. Manual level-seed wins and is written to
    /// worlds/<level-name>/seed.txt; empty level-seed (parsed as
    /// a random i64) reuses the persisted seed when the world
    /// already has one, otherwise that random roll is persisted
    /// for the new world. A missing level-seed line behaves like
    /// empty. Returns a human-readable source description.
    pub fn resolve_world_seed(&mut self) -> std::io::Result<String> {
        let dir = self.world_dir();
        std::fs::create_dir_all(&dir)?;
        let path = dir.join("seed.txt");
        let existing = match std::fs::read_to_string(&path) {
            Ok(text) => Some(text),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
            // Unreadable is not "absent": never overwrite a seed we
            // could not read (that would silently change the world).
            Err(e) => return Err(e),
        };
        let persisted = existing
            .as_deref()
            .and_then(|t| t.trim().trim_start_matches('\u{feff}')
                .trim().parse::<i64>().ok());
        if !self.seed_specified {
            if let Some(seed) = persisted {
                self.world_seed = seed;
                self.seed_source = "persisted".into();
                return Ok(format!("seed {} (persisted in {})",
                                  seed, path.display()));
            }
        }
        // Chosen seed: manual value, or the random roll from parse
        // time (fresh roll when level-seed was absent entirely).
        if !self.seed_specified && self.seed_source != "random" {
            self.world_seed = Self::random_seed_i64();
        }
        if !self.seed_specified {
            self.seed_source = "random".into();
        } else {
            self.seed_source = "manual".into();
        }
        let mut note = String::new();
        if existing.is_some() {
            if persisted.is_none() {
                // Corrupt seed.txt: quarantine, never silently
                // destroy the only record of the world's seed.
                let kept = persistence::quarantine(&path)?;
                note = format!(
                    "; corrupt seed.txt quarantined to {}",
                    kept.display()
                );
            }
        }
        // Atomic write, skipped when the file already says
        // this (manual seed used to be rewritten on every
        // start). Compare BOM/whitespace-normalised, like
        // the parse above: a valid BOM seed.txt for the
        // same manual seed was rewritten on every start,
        // so a read-only seed file failed startup despite
        // already holding the right seed.
        let already = existing.as_deref().map(|t| {
            t.trim().trim_start_matches('\u{feff}').trim()
        });
        if already != Some(self.world_seed.to_string().as_str()) {
            persistence::atomic_write_str(
                &path,
                &format!("{}\n", self.world_seed),
                self.atomic_options(),
            )?;
        }
        Ok(format!("seed {} ({}, persisted in {}){}",
                   self.world_seed, self.seed_source, path.display(),
                   note))
    }

    /// Random i64 world seed (empty level-seed, vanilla-style):
    /// wall-clock nanos + pid + a per-process counter through a
    /// splitmix64 finalizer, so back-to-back parses in one
    /// process still roll different seeds.
    fn random_seed_i64() -> i64 {
        use std::sync::atomic::{AtomicU64, Ordering};
        static COUNTER: AtomicU64 = AtomicU64::new(0);
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos() as u64)
            .unwrap_or(0);
        let n = COUNTER.fetch_add(1, Ordering::Relaxed);
        let mut x = nanos
            ^ ((std::process::id() as u64) << 32)
            ^ n.wrapping_mul(0x9E37_79B9_7F4A_7C15)
            ^ 0xD1B5_4A32_D192_ED03;
        // splitmix64 finalizer for a well-mixed i64 seed.
        x = (x ^ (x >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        x = (x ^ (x >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        x ^= x >> 31;
        x as i64
    }

    /// Legacy helper, NOT the startup sizing: server.rs
    /// sizes pools from perf::pool_plan (auto budget) and
    /// only reads the raw fields for explicit overrides.
    /// Kept for API compat; do not wire new code to these
    /// (entity auto = tick thread there, not worker count).
    pub fn worker_threads(&self) -> usize {
        // The documented 256 cap applies here too, not
        // only in clamp(): a direct field write (or a
        // >256-core auto budget) must not hand pool
        // creation an absurd count through this helper.
        if self.threads > 0 {
            self.threads.min(256)
        } else {
            auto_threads().min(256)
        }
    }
    pub fn network_thread_count(&self) -> usize {
        if self.network_threads > 0 {
            self.network_threads.min(256)
        } else {
            self.worker_threads().clamp(2, 8)
        }
    }
    pub fn chunk_thread_count(&self) -> usize {
        if self.chunk_generation_threads > 0 {
            self.chunk_generation_threads.min(256)
        } else {
            self.worker_threads()
        }
    }
    pub fn entity_thread_count(&self) -> usize {
        if self.entity_threads > 0 {
            self.entity_threads.min(256)
        } else {
            self.worker_threads()
        }
    }
}

/// Parse CLI args (without argv[0]): `--data-dir <path>` /
/// `--data-dir=<path>`, `--port <n>` / `--port=<n>`, the legacy
/// bare numeric port (`velors 19133`), and `--nogui` (accepted
/// for panel parity, no GUI to disable). A bare number that is
/// a flag's value is never mistaken for the port.
///
/// This mirrors main.rs `cli_action` validation as defence in
/// depth (main rejects bad argv before Config::load re-reads
/// it; the Android entry has no argv gate): unknown arguments,
/// a port/data-dir given twice, port 0, and an empty or
/// flag-like `--data-dir` value are errors, never silently
/// ignored -- a typo'd `--prot 19133` used to start on the
/// default port here, and a second bare port was dropped.
/// First value wins on a duplicate. `--help`/`--version` are
/// main.rs meta flags handled before load, so they error as
/// unknown here rather than starting a server. A data dir
/// literally starting with `-` stays available as
/// `--data-dir=-foo`.
pub fn parse_cli(
    args: &[String],
) -> (Option<PathBuf>, Option<u16>, Vec<String>) {
    let mut data_dir: Option<PathBuf> = None;
    let mut port: Option<u16> = None;
    let mut errors = Vec::new();
    let set_port = |p: u16,
                        port: &mut Option<u16>,
                        errors: &mut Vec<String>| {
        if p == 0 {
            errors.push(
                "'0' is not a valid port (1-65535)".to_string());
        } else if port.is_some() {
            errors.push("port given more than once".to_string());
        } else {
            *port = Some(p);
        }
    };
    let set_dir = |v: &str,
                       data_dir: &mut Option<PathBuf>,
                       errors: &mut Vec<String>| {
        if data_dir.is_some() {
            errors.push(
                "--data-dir given more than once".to_string());
        } else {
            *data_dir = Some(PathBuf::from(v));
        }
    };
    let mut i = 0;
    while i < args.len() {
        let arg = &args[i];
        if arg == "--nogui" {
            // Panel parity; nothing to disable.
        } else if arg == "--data-dir" {
            match args.get(i + 1) {
                // Missing, empty, or another flag: not a
                // directory named after a flag. The next
                // arg is not consumed, so a following real
                // flag still parses.
                Some(v) if !v.trim().is_empty()
                    && !v.starts_with('-')
                    && v.trim() == v.as_str() =>
                {
                    set_dir(v, &mut data_dir, &mut errors);
                    i += 1;
                }
                // Space-padded path (`--data-dir " /srv "`,
                // a template artifact): main.rs rejects it,
                // and parse_cli keeping it verbatim created
                // a space-padded data directory split from
                // the install the operator is looking at
                // (the env form is trimmed in env_any_from;
                // argv is exact, so reject like main.rs
                // instead of trimming). The value is still
                // consumed so it is not re-read as an
                // argument of its own. Interior spaces
                // (`/srv/my dir`) stay valid.
                Some(v) if !v.trim().is_empty()
                    && !v.starts_with('-') =>
                {
                    errors.push(
                        "--data-dir value has leading/trailing whitespace; remove it (it would create a space-padded directory)"
                            .to_string());
                    i += 1;
                }
                _ => errors.push(
                    "--data-dir needs a value".to_string()),
            }
        } else if arg == "--port" {
            match args.get(i + 1) {
                // A flag-like next arg is not this flag's
                // value (same rule as --data-dir above):
                // `--port --data-dir /x` used to eat the
                // --data-dir flag as a bad port and then
                // report /x as unknown, losing the dir.
                // Not consumed, so the real flag parses.
                Some(v) if !v.starts_with('-') => {
                    match v.parse::<u16>() {
                        Ok(p) => set_port(p, &mut port, &mut errors),
                        Err(_) => errors.push(format!(
                            "--port: '{}' is not a valid port \
                             (1-65535)", v)),
                    }
                    i += 1;
                }
                _ => errors.push(
                    "--port needs a value".to_string()),
            }
        } else if let Some(v) = arg.strip_prefix("--data-dir=") {
            if v.trim().is_empty() {
                errors.push("--data-dir= needs a value".to_string());
            } else if v.trim() != v {
                // Same space-padded-directory guard as
                // the spaced form above.
                errors.push(
                    "--data-dir value has leading/trailing whitespace; remove it (it would create a space-padded directory)"
                        .to_string());
            } else {
                set_dir(v, &mut data_dir, &mut errors);
            }
        } else if let Some(v) = arg.strip_prefix("--port=") {
            match v.parse::<u16>() {
                Ok(p) => set_port(p, &mut port, &mut errors),
                Err(_) => errors.push(format!(
                    "--port: '{}' is not a valid port (1-65535)",
                    v)),
            }
        } else if let Ok(p) = arg.parse::<u16>() {
            set_port(p, &mut port, &mut errors);
        } else {
            errors.push(format!("unknown argument '{}'", arg));
        }
        i += 1;
    }
    (data_dir, port, errors)
}

fn auto_threads() -> usize {
    std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4)
}
fn env_any(names: &[&str]) -> Option<String> {
    env_any_from(names, |name| std::env::var(name).ok())
}

/// Factored over a lookup so it is unit-testable without
/// mutating process env (same pattern as apply_env_from).
fn env_any_from<F>(names: &[&str], lookup: F) -> Option<String>
where
    F: Fn(&str) -> Option<String>,
{
    // Empty/whitespace means unset (an unset template
    // variable): it must not shadow the legacy spelling
    // behind it, same rule as apply_env_from. The value
    // is trimmed like every apply_env value: a template
    // `VELORS_DATA_DIR=" /srv/velors "` used to create a
    // data directory whose name literally starts and ends
    // with a space, splitting the world from the install
    // the operator was looking at.
    names.iter().find_map(|n| {
        lookup(n)
            .map(|v| v.trim().to_string())
            .filter(|v| !v.is_empty())
    })
}

#[cfg(all(test, feature = "core-tests"))]
mod tests {
    use super::*;

    #[test]
    fn properties_roundtrip() {
        let c = Config::default();
        let text = c.render_properties();
        let mut back = Config::default();
        // Perturb first so the roundtrip actually proves parsing.
        back.apply("motd", "changed").unwrap();
        back.apply("generation-enabled", "false").unwrap();
        let errors = back.apply_properties_text(&text);
        assert!(errors.is_empty(), "{:?}", errors);
        for (_, key, _) in PROPERTIES {
            assert_eq!(c.value_of(key), back.value_of(key), "{}", key);
        }
        assert!(PROPERTIES.len() >= 90, "only {} properties",
                PROPERTIES.len());
    }

    #[test]
    fn apply_aliases_and_errors() {
        let mut c = Config::default();
        c.apply("modules.caves", "off").unwrap();
        assert!(!c.caves_enabled);
        c.apply("gamemode", "creative").unwrap();
        assert_eq!(c.gamemode, 1);
        c.apply("level-type", "flat").unwrap();
        assert!(c.gen_options().is_flat_or_void());
        assert!(c.apply("no-such-key", "1").is_err());
        assert!(c.apply("view-distance", "banana").is_err());
        c.apply("view-distance", "999").unwrap();
        assert_eq!(c.view_distance, 32); // clamped
    }

    #[test]
    fn seed_empty_random_persisted_manual_pinned() {
        let dir = std::env::temp_dir()
            .join(format!("velors-seed-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        // Empty level-seed: random, persisted, reused next start.
        let mut c = Config::default();
        c.data_dir = dir.clone();
        c.apply("level-seed", "").unwrap();
        assert!(!c.seed_specified);
        assert_eq!(c.seed_source, "random");
        assert_eq!(c.value_of("level-seed").unwrap(), "");
        // Empty parses to a random i64 immediately; a second
        // empty parse rolls a different one.
        let provisional = c.world_seed;
        let mut c_roll = Config::default();
        c_roll.apply("level-seed", "").unwrap();
        assert_ne!(c_roll.world_seed, provisional);
        let msg = c.resolve_world_seed().unwrap();
        assert!(msg.contains("random"), "{msg}");
        // The parse-time roll is what gets persisted.
        let rolled = c.world_seed;
        assert_eq!(rolled, provisional);
        assert!(dir.join("worlds/world/seed.txt").exists());
        let mut c2 = Config::default();
        c2.data_dir = dir.clone();
        let msg2 = c2.resolve_world_seed().unwrap();
        assert!(msg2.contains("persisted"), "{msg2}");
        assert_eq!(c2.world_seed, rolled);
        // Manual numeric seed pins and overwrites the persisted one.
        let mut c3 = Config::default();
        c3.data_dir = dir.clone();
        c3.apply("level-seed", "20261214").unwrap();
        assert!(c3.seed_specified);
        c3.resolve_world_seed().unwrap();
        assert_eq!(c3.world_seed, 20261214);
        assert_eq!(std::fs::read_to_string(
            dir.join("worlds/world/seed.txt")).unwrap().trim(),
            "20261214");
        // Text seed: Java hashCode like vanilla ("abc" -> 96354).
        let mut c4 = Config::default();
        c4.apply("level-seed", "abc").unwrap();
        assert_eq!(c4.world_seed, 96354);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn layout_creates_folders_and_properties() {
        let dir = std::env::temp_dir()
            .join(format!("velors-layout-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let mut c = Config::default();
        c.data_dir = dir.clone();
        let report = ensure_layout(&c).unwrap();
        assert_eq!(report.created_folders.len(), LAYOUT_FOLDERS.len());
        assert!(report.properties_created);
        for (folder, _) in LAYOUT_FOLDERS {
            assert!(dir.join(folder).join("README.md").exists(),
                    "{}", folder);
        }
        assert!(dir.join("worlds/world").is_dir());
        // Root name-list files exist from the first run, so the
        // operator sees every file they may edit.
        assert_eq!(report.created_files.len(), LAYOUT_FILES.len());
        for (file, _) in LAYOUT_FILES {
            assert!(dir.join(file).is_file(), "{}", file);
            // The shipped contents parse as an empty list.
            assert!(read_name_list(&dir.join(file)).is_empty(),
                    "{}", file);
        }
        // Second run creates nothing and does not overwrite edits.
        std::fs::write(dir.join("server.properties"),
                       "motd=edited\n").unwrap();
        // A content marker in datapacks/ is read through
        // velors-items content_namespaces (invalid/vanilla entries
        // dropped), is not counted as a datapack entry, and shows
        // in the scan log lines both callers print.
        std::fs::write(
            dir.join("datapacks")
                .join(velors_items::content_namespaces::MARKER),
            br#"["salvage", "minecraft", "../evil", "salvage"]"#,
        ).unwrap();
        let report2 = ensure_layout(&c).unwrap();
        assert_eq!(report2.datapack_namespaces, ["salvage"]);
        assert!(report2.scanned.iter()
            .any(|(f, n)| f == "datapacks" && *n == 0));
        assert!(report2.scan_log_lines("layout").iter().any(|l|
            l == "[layout] datapacks content namespaces: salvage"));
        assert!(report2.created_folders.is_empty());
        assert!(report2.created_files.is_empty());
        assert!(!report2.properties_created);
        assert_eq!(std::fs::read_to_string(
            dir.join("server.properties")).unwrap(), "motd=edited\n");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn level_name_cannot_escape_worlds() {
        let mut c = Config::default();
        c.apply("level-name", "..").unwrap();
        assert_eq!(c.level_name, "world");
        c.apply("level-name", "../../etc").unwrap();
        assert!(!c.level_name.contains('/'));
        assert_ne!(c.level_name, "..");
        c.apply("level-name", "CON").unwrap();
        assert_eq!(c.level_name, "_CON");
        c.apply("level-name", "دنیای من").unwrap();
        assert_eq!(c.level_name, "دنیای من");
    }

    #[test]
    fn nan_and_absurd_values_clamped() {
        let mut c = Config::default();
        c.apply("tick-rate", "NaN").unwrap();
        assert_eq!(c.tick_rate, 20.0);
        c.apply("mob-cap-multiplier", "inf").unwrap();
        assert_eq!(c.mob_cap_multiplier, 1.0);
        c.apply("worker-threads", "99999").unwrap();
        assert_eq!(c.threads, 256);
        c.apply("initial-time-of-day", "-100").unwrap();
        assert_eq!(c.initial_time_of_day, 23900);
        c.apply("session-timeout-seconds", "0").unwrap();
        assert_eq!(c.session_timeout_seconds, 1);
    }

    #[test]
    fn parse_cli_forms() {
        let args: Vec<String> = ["--data-dir", "123", "19133"]
            .iter().map(|s| s.to_string()).collect();
        let (dir, port, errors) = parse_cli(&args);
        assert_eq!(dir, Some(PathBuf::from("123")));
        assert_eq!(port, Some(19133));
        assert!(errors.is_empty());
        let args: Vec<String> = ["--data-dir=/srv/velors", "--port=19134"]
            .iter().map(|s| s.to_string()).collect();
        let (dir, port, errors) = parse_cli(&args);
        assert_eq!(dir, Some(PathBuf::from("/srv/velors")));
        assert_eq!(port, Some(19134));
        assert!(errors.is_empty());
        let args: Vec<String> = ["--data-dir"]
            .iter().map(|s| s.to_string()).collect();
        assert_eq!(parse_cli(&args).2.len(), 1);
        let args: Vec<String> = ["--port", "banana"]
            .iter().map(|s| s.to_string()).collect();
        assert_eq!(parse_cli(&args).2.len(), 1);
        // Space-padded --data-dir (template artifact) is
        // rejected like main.rs, both spellings: keeping
        // it verbatim created a space-padded data
        // directory split from the real install. The
        // padded value is consumed, not re-read as an
        // argument; interior spaces stay valid.
        for padded in [
            vec!["--data-dir", " /srv/velors"],
            vec!["--data-dir", "/srv/velors "],
            vec!["--data-dir= /srv/velors"],
            vec!["--data-dir=/srv/velors "],
        ] {
            let args: Vec<String> = padded
                .iter().map(|s| s.to_string()).collect();
            let (dir, _port, errors) = parse_cli(&args);
            assert_eq!(dir, None, "{padded:?}");
            assert_eq!(errors.len(), 1, "{padded:?} {errors:?}");
            assert!(errors[0].contains(
                "leading/trailing whitespace"),
                "{errors:?}");
        }
        let args: Vec<String> =
            ["--data-dir", "/srv/my dir", "19135"]
                .iter().map(|s| s.to_string()).collect();
        let (dir, port, errors) = parse_cli(&args);
        assert_eq!(dir, Some(PathBuf::from("/srv/my dir")));
        assert_eq!(port, Some(19135));
        assert!(errors.is_empty(), "{errors:?}");
    }

    #[test]
    fn reload_preserves_seed_and_cli_port() {
        let dir = std::env::temp_dir()
            .join(format!("velors-reload-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("server.properties"),
                       "level-seed=\nserver-port=19132\nmotd=x\n")
            .unwrap();
        let mut c = Config::default();
        c.data_dir = dir.clone();
        c.world_seed = 424242;
        c.seed_source = "persisted".into();
        c.cli_port = Some(19199);
        c.port = 19199;
        let (fresh, errors, _changed) = c.reload();
        assert!(errors.is_empty(), "{:?}", errors);
        assert_eq!(fresh.world_seed, 424242);
        assert_eq!(fresh.port, 19199);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn corrupt_seed_quarantined_not_destroyed() {
        let dir = std::env::temp_dir()
            .join(format!("velors-seed-corrupt-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let world = dir.join("worlds").join("world");
        std::fs::create_dir_all(&world).unwrap();
        std::fs::write(world.join("seed.txt"), "not-a-seed\n").unwrap();
        let mut c = Config::default();
        c.data_dir = dir.clone();
        let msg = c.resolve_world_seed().unwrap();
        assert!(msg.contains("quarantined"), "{msg}");
        let kept: Vec<_> = std::fs::read_dir(&world).unwrap()
            .flatten()
            .filter(|e| e.file_name().to_string_lossy()
                .contains("corrupt"))
            .collect();
        assert_eq!(kept.len(), 1);
        assert_eq!(
            std::fs::read_to_string(kept[0].path()).unwrap(),
            "not-a-seed\n");
        // New seed.txt parses and is reused.
        let mut c2 = Config::default();
        c2.data_dir = dir.clone();
        c2.resolve_world_seed().unwrap();
        assert_eq!(c2.world_seed, c.world_seed);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn bh_o_every_property_has_value_and_apply() {
        // Table completeness: PROPERTIES, value_of and apply must
        // cover exactly the same keys, restart list included.
        let c = Config::default();
        let mut seen = std::collections::BTreeSet::new();
        for (_, key, _) in PROPERTIES {
            assert!(seen.insert(*key), "duplicate property {key}");
            let value = c
                .value_of(key)
                .unwrap_or_else(|| panic!("value_of missing {key}"));
            let mut back = Config::default();
            back.apply(key, &value)
                .unwrap_or_else(|e| panic!("apply {key}={value}: {e}"));
        }
        for key in RESTART_PROPERTIES {
            assert!(seen.contains(key), "restart key {key} not a property");
        }
        assert!(c.value_of("no-such-key").is_none());
    }

    #[test]
    fn bh_o_apply_key_case_and_validation() {
        let mut c = Config::default();
        c.apply(" MOTD ", "Hello").unwrap();
        assert_eq!(c.motd, "Hello");
        c.apply("View-Distance", "8").unwrap();
        assert_eq!(c.view_distance, 8);
        c.apply("log-level", "WARNING").unwrap();
        assert_eq!(c.log_level, "warn");
        assert!(c.apply("log-level", "banana").is_err());
        assert_eq!(c.log_level, "warn");
        c.apply("server-ip", "127.0.0.1").unwrap();
        assert!(c.apply("server-ip", "localhost").is_err());
        assert!(c.apply("server-ip", "::1").is_err());
        c.apply("server-ip", "").unwrap();
        assert_eq!(c.server_ip, "");
    }

    #[test]
    fn bh_o_env_covers_every_property() {
        let mut c = Config::default();
        let env: std::collections::HashMap<&str, &str> = [
            ("VELORS_SAVE_BACKUPS", "false"),
            ("VELORS_CHUNK_SEND_BUDGET", "20"),
            ("POCKETRUST_TNT_EXPLODES", "false"),
            ("VELORS_PORT", "19199"),
            ("VELORS_SERVER_PORT", "19133"),
            ("VELORS_MOTD", "from env"),
            ("VELORS_VIEW_DISTANCE", "banana"),
        ]
        .into_iter()
        .collect();
        let errors =
            c.apply_env_from(|name| env.get(name).map(|v| v.to_string()));
        assert!(!c.save_backups);
        assert_eq!(c.chunk_send_budget, 20);
        assert!(!c.tnt_explodes);
        // Short alias VELORS_PORT wins over VELORS_SERVER_PORT.
        assert_eq!(c.port, 19199);
        assert_eq!(c.motd, "from env");
        assert_eq!(errors.len(), 1, "{errors:?}");
        assert!(errors[0].contains("VELORS_VIEW_DISTANCE"));
    }

    #[test]
    fn bh_o_reload_preserves_restart_only_live_values() {
        let dir = std::env::temp_dir()
            .join(format!("velors-bh-o-reload-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("server.properties"),
            "level-seed=999\nlevel-name=other\nlevel-type=flat\n\
             server-port=19140\nserver-ip=127.0.0.1\nmax-mtu=800\n\
             worker-threads=3\nmotd=new motd\n",
        )
        .unwrap();
        let mut c = Config::default();
        c.data_dir = dir.clone();
        c.world_seed = 424242;
        c.seed_specified = true;
        c.seed_source = "manual".into();
        let (fresh, errors, changed) = c.reload();
        assert!(errors.is_empty(), "{errors:?}");
        // Live (non-restart) value applies...
        assert_eq!(fresh.motd, "new motd");
        // ...restart-only values stay at the running ones, so
        // world_dir()/seed/socket config cannot diverge...
        assert_eq!(fresh.world_seed, 424242);
        assert_eq!(fresh.level_name, "world");
        assert_eq!(fresh.world_type, "vanilla");
        assert_eq!(fresh.port, 19132);
        assert_eq!(fresh.server_ip, "");
        assert_eq!(fresh.max_mtu, 1492);
        assert_eq!(fresh.threads, 0);
        // ...and every one is still reported as changed.
        for key in [
            "level-seed",
            "level-name",
            "level-type",
            "server-port",
            "server-ip",
            "max-mtu",
            "worker-threads",
            "motd",
        ] {
            assert!(
                changed.iter().any(|k| k == key),
                "{key} missing from {changed:?}"
            );
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn persistence_format_wiring_parse_env_reload() {
        use persistence::PersistenceFormat;
        let mut c = Config::default();
        assert_eq!(c.persistence_format, "both");
        assert_eq!(c.persistence_format_kind(),
            PersistenceFormat::Both);
        assert!(c.writes_nbt_state() && c.writes_kv_state());
        // Property + alias + case, value_of round-trip.
        c.apply("persistence-format", "NBT").unwrap();
        assert_eq!(c.persistence_format_kind(),
            PersistenceFormat::Nbt);
        assert!(c.writes_nbt_state() && !c.writes_kv_state());
        assert_eq!(c.value_of("persistence-format").as_deref(),
            Some("nbt"));
        c.apply("save-format", "kv").unwrap();
        assert_eq!(c.persistence_format_kind(),
            PersistenceFormat::Kv);
        assert!(!c.writes_nbt_state() && c.writes_kv_state());
        // Bad value is an error, previous value kept.
        assert!(c.apply("persistence-format", "yaml").is_err());
        assert_eq!(c.persistence_format, "kv");
        // Direct field write of garbage clamps back to both.
        c.persistence_format = "banana".into();
        c.clamp();
        assert_eq!(c.persistence_format, "both");
        // Env form comes from the PROPERTIES table.
        let errors = c.apply_env_from(|name| {
            (name == "VELORS_PERSISTENCE_FORMAT")
                .then(|| "nbt".to_string())
        });
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(c.persistence_format, "nbt");
        // Rendered default file carries the key + honest note.
        let rendered = Config::default().render_properties();
        assert!(rendered.contains("persistence-format=both"));
        assert!(rendered.contains("level-state.nbt"));
        // Not restart-only: /reload applies it live and
        // reports it changed.
        assert!(!RESTART_PROPERTIES
            .contains(&"persistence-format"));
        let dir = std::env::temp_dir().join(format!(
            "velors-persist-fmt-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("server.properties"),
            "persistence-format=kv\n").unwrap();
        let mut live = Config::default();
        live.data_dir = dir.clone();
        let (fresh, errors, changed) = live.reload();
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(fresh.persistence_format, "kv");
        assert!(changed.iter()
            .any(|k| k == "persistence-format"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn bh_config_sections_contiguous_no_partial_rows() {
        // Each section is one contiguous block in PROPERTIES
        // (rendered file must not repeat section headers), and
        // every rendered row is a complete key=value line.
        let mut seen_sections = std::collections::BTreeSet::new();
        let mut current = "";
        for (sec, _, _) in PROPERTIES {
            if *sec != current {
                assert!(seen_sections.insert(*sec),
                    "section {sec} appears in two blocks");
                current = sec;
            }
        }
        let rendered = Config::default().render_properties();
        for sec in seen_sections {
            assert_eq!(rendered.matches(
                &format!("# ===== {sec} =====")).count(), 1, "{sec}");
        }
        let rows: Vec<&str> = rendered.lines()
            .filter(|l| !l.is_empty() && !l.starts_with('#'))
            .collect();
        assert_eq!(rows.len(), PROPERTIES.len());
        for row in rows {
            let (k, _) = row.split_once('=')
                .unwrap_or_else(|| panic!("partial row: {row}"));
            assert!(PROPERTIES.iter().any(|(_, key, _)| *key == k),
                "rendered unknown key {k}");
        }
    }

    #[test]
    fn bh_config_persistence_format_canonical_everywhere() {
        use persistence::PersistenceFormat;
        let mut c = Config::default();
        // Underscore/BOM/case spellings name the same property.
        c.apply("persistence_format", " Kv ").unwrap();
        assert_eq!(c.persistence_format, "kv");
        assert!(c.reads_kv_state() && !c.reads_nbt_state());
        c.apply("\u{feff}PERSISTENCE-FORMAT", "nbt").unwrap();
        assert!(c.reads_nbt_state() && !c.reads_kv_state());
        // Setter stores the canonical string; value_of is
        // canonical even after a non-canonical direct write.
        c.set_persistence_format(PersistenceFormat::Both);
        assert_eq!(c.persistence_format, "both");
        c.persistence_format = " NBT ".into();
        assert_eq!(c.value_of("persistence-format").as_deref(),
            Some("nbt"));
        assert_eq!(c.persistence_format_kind(),
            PersistenceFormat::Nbt);
        // modules.* alias table is complete for pack toggles.
        c.apply("modules.resource_packs", "false").unwrap();
        assert!(!c.resource_packs_enabled);
        c.apply("modules.end", "false").unwrap();
        assert!(!c.end_enabled);
    }

    #[test]
    fn bh_config_bom_text_and_render_injection() {
        let mut c = Config::default();
        let errors = c.apply_properties_text(
            "\u{feff}motd=hi\nview_distance=8\npartial-row\n");
        assert_eq!(c.motd, "hi");
        assert_eq!(c.view_distance, 8);
        // The partial row is reported, not silently dropped.
        assert_eq!(errors.len(), 1, "{errors:?}");
        assert!(errors[0].contains("line 3"), "{errors:?}");
        // A newline in a direct field write cannot inject
        // extra rows into the rendered file.
        c.motd = "x\nserver-port=1".into();
        let rendered = c.render_properties();
        assert!(!rendered.contains("\nserver-port=1\n"));
        let mut back = Config::default();
        assert!(back.apply_properties_text(&rendered).is_empty());
        assert_eq!(back.port, 19132);
    }

    #[test]
    fn bh_config_clamp_normalizes_direct_enum_writes() {
        let mut c = Config::default();
        c.world_type = "SUPERFLAT".into();
        c.log_timestamp_format = "banana".into();
        c.server_ip = " localhost ".into();
        c.clamp();
        assert_eq!(c.world_type, "flat");
        assert!(c.gen_options().flat);
        assert_eq!(c.log_timestamp_format, "time");
        assert_eq!(c.server_ip, "");
        c.server_ip = " 127.0.0.1 ".into();
        c.clamp();
        assert_eq!(c.server_ip, "127.0.0.1");
    }

    #[test]
    fn bh_config_vanilla_bds_defaults_and_aliases() {
        // BDS 1.21.50 vanilla defaults (not Java's).
        let c = Config::default();
        assert_eq!(c.max_players, 10);
        assert_eq!(c.player_idle_timeout, 30);
        assert_eq!(c.port, 19132);
        assert_eq!(c.gamemode, 0); // survival
        assert_eq!(c.difficulty, 1); // easy
        assert_eq!(c.simulation_distance, 4); // tick-distance
        assert_eq!(c.compression_threshold, 1);
        assert_eq!(c.random_tick_speed, 1); // Bedrock, not Java 3
        assert_eq!(c.spawn_radius, 5); // Bedrock, not Java 10
        assert_eq!(c.max_command_chain_length, 65536);
        assert!(!c.white_list && !c.hardcore && !c.keep_inventory);
        assert!(c.show_coordinates); // Bedrock 1.21 default
        // A pasted BDS server.properties parses via aliases.
        let mut b = Config::default();
        let errors = b.apply_properties_text(
            "allow-list=true\ntick-distance=6\n\
             compression-threshold=256\nmax-threads=8\n\
             default-player-permission-level=member\n");
        assert!(errors.is_empty(), "{errors:?}");
        assert!(b.white_list);
        assert_eq!(b.simulation_distance, 6);
        assert_eq!(b.compression_threshold, 256);
        assert_eq!(b.threads, 8);
        assert!(!b.op_all_players);
        b.apply("default-player-permission-level", "operator")
            .unwrap();
        assert!(b.op_all_players);
        assert!(b.apply("default-player-permission-level",
                        "admin").is_err());
        // Vanilla ranges / fallbacks.
        b.apply("simulation-distance", "32").unwrap();
        assert_eq!(b.simulation_distance, 12);
        b.apply("server-port", "0").unwrap();
        assert_eq!(b.port, 19132);
        b.apply("server-name", "a;b;c").unwrap();
        assert_eq!(b.server_name, "abc");
    }

    #[test]
    fn bh_config_bedrock_gamerule_defaults_complete() {
        // All 35 Bedrock 1.21.50 gamerules have a config
        // field/property at the vanilla default (26 core +
        // commandblocksenabled + dolimitedcrafting + the
        // commands.rs BEDROCK_EXTRA_GAMERULES set).
        let c = Config::default();
        for (key, want) in [
            ("pvp", "true"), ("fall-damage", "true"),
            ("fire-damage", "true"), ("drowning-damage", "true"),
            ("freeze-damage", "true"),
            ("natural-regeneration", "true"),
            ("keep-inventory", "false"), ("mob-griefing", "true"),
            ("do-mob-loot", "true"), ("do-tile-drops", "true"),
            ("do-entity-drops", "true"), ("tnt-explodes", "true"),
            ("respawn-blocks-explode", "true"),
            ("show-coordinates", "true"),
            ("show-death-messages", "true"),
            ("command-block-output", "true"),
            ("send-command-feedback", "true"),
            ("do-insomnia", "true"), ("do-daylight-cycle", "true"),
            ("do-weather-cycle", "true"), ("do-fire-tick", "true"),
            ("immediate-respawn", "false"),
            ("mob-spawning-enabled", "true"), // domobspawning
            ("command-blocks-enabled", "true"),
            ("do-limited-crafting", "false"),
            ("recipes-unlock", "true"),
            ("show-border-effect", "true"),
            ("show-days-played", "false"),
            ("show-recipe-messages", "true"),
            ("show-tags", "true"),
            ("random-tick-speed", "1"), ("spawn-radius", "5"),
            ("max-command-chain-length", "65536"),
            ("function-command-limit", "10000"),
            ("players-sleeping-percentage", "100"),
        ] {
            assert_eq!(c.value_of(key).as_deref(), Some(want), "{key}");
            assert!(PROPERTIES.iter().any(|(_, k, _)| *k == key),
                    "{key} missing from PROPERTIES");
        }
        // New keys parse, round-trip and clamp like vanilla.
        let mut b = Config::default();
        b.apply("do-limited-crafting", "true").unwrap();
        b.apply("show-days-played", "true").unwrap();
        b.apply("function-command-limit", "-5").unwrap();
        assert!(b.do_limited_crafting && b.show_days_played);
        assert_eq!(b.function_command_limit, 0);
        // <=0 / >100 are meaningful vanilla values: unclamped.
        b.apply("players-sleeping-percentage", "101").unwrap();
        assert_eq!(b.players_sleeping_percentage, 101);
        b.apply("random-tick-speed", "99999").unwrap();
        assert_eq!(b.random_tick_speed, 4096);
        b.apply("spawn-radius", "999").unwrap();
        assert_eq!(b.spawn_radius, 128);
        assert!(b.apply("show-tags", "banana").is_err());
    }

    #[test]
    fn bh_config_module_alias_forms_and_value_of_aliases() {
        // docs/CONFIGURATION.md: modules.<name> and
        // enable-<name> name every module toggle.
        let modules: Vec<&str> = PROPERTIES.iter()
            .filter(|(sec, _, _)| *sec == "Modules (modular toggles)")
            .map(|(_, k, _)| k.strip_suffix("-enabled").unwrap())
            .collect();
        assert_eq!(modules.len(), 18);
        for name in modules {
            for alias in [format!("modules.{name}"),
                          format!("enable-{name}")] {
                let mut c = Config::default();
                c.apply(&alias, "false")
                    .unwrap_or_else(|e| panic!("{alias}: {e}"));
                assert_eq!(c.value_of(&format!("{name}-enabled"))
                    .as_deref(), Some("false"), "{alias}");
            }
        }
        // value_of accepts the same spellings apply() does.
        let c = Config::default();
        assert_eq!(c.value_of("allow-list"), c.value_of("white-list"));
        assert_eq!(c.value_of("TICK_DISTANCE"),
                   c.value_of("simulation-distance"));
        assert_eq!(c.value_of("seed").as_deref(), Some(""));
        assert_eq!(c.value_of("default-player-permission-level")
            .as_deref(), Some("operator"));
        assert!(c.value_of("enable-no-such-module").is_none());
    }

    #[test]
    fn bh_config_seed_txt_bom_reused_not_quarantined() {
        let dir = std::env::temp_dir()
            .join(format!("velors-seed-bom-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let world = dir.join("worlds").join("world");
        std::fs::create_dir_all(&world).unwrap();
        std::fs::write(world.join("seed.txt"),
                       "\u{feff}-7179544617146600325\n").unwrap();
        let mut c = Config::default();
        c.data_dir = dir.clone();
        c.apply("level-seed", "").unwrap();
        let msg = c.resolve_world_seed().unwrap();
        assert!(msg.contains("persisted"), "{msg}");
        assert_eq!(c.world_seed, -7179544617146600325);
        assert_eq!(c.seed_source, "persisted");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn bh_wave2_bds_properties_alignment_prep() {
        // BDS 1.21.50 defaults for the wave2 prep keys.
        let c = Config::default();
        for (key, want) in [
            ("server-portv6", "19133"),
            ("texturepack-required", "false"),
            ("enable-lan-visibility", "true"),
            ("server-authoritative-movement", "server-auth"),
            ("player-movement-score-threshold", "20"),
            ("player-movement-action-direction-threshold", "0.85"),
            ("player-movement-distance-threshold", "0.3"),
            ("player-movement-duration-threshold-in-ms", "500"),
            ("correct-player-movement", "false"),
            ("server-authoritative-block-breaking", "false"),
            ("chat-restriction", "None"),
            ("disable-player-interaction", "false"),
            ("client-side-chunk-generation-enabled", "true"),
            ("block-network-ids-are-hashes", "true"),
            ("compression-algorithm", "zlib"),
            ("emit-server-telemetry", "false"),
            ("allow-outbound-script-debugging", "false"),
            ("allow-inbound-script-debugging", "false"),
        ] {
            assert_eq!(c.value_of(key).as_deref(), Some(want), "{key}");
            assert!(PROPERTIES.iter().any(|(_, k, _)| *k == key),
                    "{key} missing from PROPERTIES");
        }
        assert!(RESTART_PROPERTIES.contains(&"server-portv6"));
        // A pasted BDS file (incl. legacy bool movement and
        // newer aliases) parses with no unknown-key errors.
        let mut b = Config::default();
        let errors = b.apply_properties_text(
            "server-portv6=19140\ntexturepack-required=true\n\
             server-authoritative-movement=true\n\
             correct-player-movement=true\n\
             chat-restriction=dropped\n\
             compression-algorithm=snappy\n\
             require-resource-pack=false\nserver-port-v6=19141\n");
        // No unknown-key errors; the two alias repeats
        // are named duplicates, last value wins (same
        // rule bh_config_duplicate_keys_java_aliases_
        // lists_env pins for white-list/allow-list).
        assert_eq!(errors.len(), 2, "{errors:?}");
        assert!(errors[0].contains(
                    "duplicate property \
                     'texturepack-required'")
                && errors[0].contains("line 7")
                && errors[0].contains("line 2"),
                "{errors:?}");
        assert!(errors[1].contains(
                    "duplicate property 'server-portv6'")
                && errors[1].contains("line 8")
                && errors[1].contains("line 1"),
                "{errors:?}");
        assert_eq!(b.port_v6, 19141); // alias last wins
        assert!(!b.texturepack_required);
        assert_eq!(b.server_authoritative_movement, "server-auth");
        assert!(b.correct_player_movement);
        assert_eq!(b.chat_restriction, "dropped");
        assert_eq!(b.compression_algorithm, "snappy");
        // Bad enum / NaN thresholds are errors or clamped.
        assert!(b.apply("chat-restriction", "banana").is_err());
        assert!(b.apply("compression-algorithm", "lz4").is_err());
        b.apply("player-movement-distance-threshold", "NaN").unwrap();
        assert_eq!(b.player_movement_distance_threshold, 0.3);
        b.apply("server-portv6", "0").unwrap();
        assert_eq!(b.port_v6, 19133);
        // Env form comes free from the PROPERTIES table.
        let errors = b.apply_env_from(|name| {
            (name == "VELORS_SERVER_PORTV6")
                .then(|| "19150".to_string())
        });
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(b.port_v6, 19150);
    }

    #[test]
    fn bds_25_keys_server_ready_api_vanilla_defaults() {
        // Exactly 25 keys, all documented, restart set synced.
        assert_eq!(BDS_KEYS.len(), 25);
        for key in BDS_KEYS {
            assert!(PROPERTIES.iter().any(|(_, k, _)| *k == key),
                    "{key} missing from PROPERTIES");
            assert_eq!(RESTART_PROPERTIES.contains(&key),
                       BDS_RESTART_KEYS.contains(&key), "{key}");
        }
        // Default snapshot is BDS 1.21.50 vanilla, field by field.
        let c = Config::default();
        let bds = c.bds_settings();
        assert_eq!(bds, BdsSettings::default());
        assert!(bds.is_vanilla_default());
        assert_eq!(bds.port_v6, 19133);
        assert!(!bds.texturepack_required);
        assert!(bds.enable_lan_visibility);
        assert_eq!(bds.server_authoritative_movement,
                   ServerAuthoritativeMovement::ServerAuth);
        assert_eq!(bds.player_movement_score_threshold, 20);
        assert_eq!(bds.player_movement_action_direction_threshold,
                   0.85);
        assert_eq!(bds.player_movement_distance_threshold, 0.3);
        assert_eq!(bds.player_movement_duration_threshold_in_ms,
                   500);
        assert!(!bds.correct_player_movement);
        assert!(!bds.server_authoritative_block_breaking);
        assert_eq!(bds.chat_restriction, ChatRestriction::None);
        assert!(!bds.disable_player_interaction);
        assert!(bds.client_side_chunk_generation_enabled);
        assert!(bds.block_network_ids_are_hashes);
        assert_eq!(bds.compression_algorithm,
                   CompressionAlgorithm::Zlib);
        assert!(!bds.emit_server_telemetry);
        assert!(!bds.script_debugging_allowed());
        assert!(!bds.content_log_file_enabled);
        assert!(!bds.content_log_console_output_enabled);
        assert_eq!(bds.content_log_level, ContentLogLevel::Info);
        assert!(!bds.disable_persona);
        assert!(!bds.disable_custom_skins);
        assert_eq!(bds.server_build_radius_ratio, None);
        assert_eq!(bds.script_debugger_auto_attach,
                   ScriptDebuggerAutoAttach::Disabled);
        assert!(c.bds_non_default_keys().is_empty());
        assert!(c.chat_allowed());
        assert_eq!(c.effective_compression_algorithm(),
                   CompressionAlgorithm::Zlib);

        // Every key flipped off-default via properties text is
        // reflected typed, and named by bds_non_default_keys.
        let mut b = Config::default();
        let errors = b.apply_properties_text(
            "server-portv6=19140\ntexturepack-required=true\n\
             enable-lan-visibility=false\n\
             server-authoritative-movement=server-auth-with-rewind\n\
             player-movement-score-threshold=7\n\
             player-movement-action-direction-threshold=0.5\n\
             player-movement-distance-threshold=1.25\n\
             player-movement-duration-threshold-in-ms=250\n\
             correct-player-movement=true\n\
             server-authoritative-block-breaking=true\n\
             chat-restriction=disabled\n\
             disable-player-interaction=true\n\
             client-side-chunk-generation-enabled=false\n\
             block-network-ids-are-hashes=false\n\
             compression-algorithm=snappy\n\
             emit-server-telemetry=true\n\
             allow-outbound-script-debugging=true\n\
             allow-inbound-script-debugging=true\n\
             content-log-file-enabled=true\n\
             content-log-console-output-enabled=true\n\
             content-log-level=verbose\n\
             disable-persona=true\n\
             disable-custom-skins=true\n\
             server-build-radius-ratio=0.5\n\
             script-debugger-auto-attach=listen\n");
        assert!(errors.is_empty(), "{errors:?}");
        let bds = b.bds_settings();
        assert!(!bds.is_vanilla_default());
        assert!(bds.server_authoritative_movement.uses_rewind());
        assert!(bds.movement_correction_enabled());
        assert!(bds.script_debugging_allowed());
        assert!(bds.content_log_file_enabled);
        assert_eq!(bds.content_log_level,
                   ContentLogLevel::Verbose);
        assert!(bds.disable_custom_skins);
        assert_eq!(bds.server_build_radius_ratio, Some(0.5));
        assert_eq!(bds.script_debugger_auto_attach,
                   ScriptDebuggerAutoAttach::Listen);
        assert_eq!(b.bds_non_default_keys(), BDS_KEYS.to_vec());
        assert!(!b.chat_allowed()); // chat-restriction=disabled
        assert_eq!(b.effective_compression_algorithm(),
                   CompressionAlgorithm::Snappy);
        // Master switch still wins over the algorithm key.
        b.apply("network-compression-enabled", "false").unwrap();
        assert_eq!(b.effective_compression_algorithm(),
                   CompressionAlgorithm::None);

        // apply_bds_settings round-trips through value_of.
        let mut d = Config::default();
        d.apply_bds_settings(bds);
        assert_eq!(d.bds_settings(), bds);
        for key in BDS_KEYS {
            assert_eq!(d.value_of(key), b.value_of(key), "{key}");
        }
        // client-auth makes correct-player-movement a no-op.
        let mut e = Config::default();
        e.apply_bds_settings(BdsSettings {
            server_authoritative_movement:
                ServerAuthoritativeMovement::ClientAuth,
            correct_player_movement: true,
            ..BdsSettings::default()
        });
        assert!(!e.bds_settings().movement_correction_enabled());

        // Direct garbage field writes normalise in the snapshot
        // (no clamp() call needed by server.rs).
        let mut g = Config::default();
        g.port_v6 = 0;
        g.server_authoritative_movement = "banana".into();
        g.chat_restriction = "DROPPED".into();
        g.compression_algorithm = "LZ4".into();
        g.player_movement_score_threshold = -3;
        g.player_movement_action_direction_threshold = f64::NAN;
        g.player_movement_distance_threshold = -1.0;
        g.player_movement_duration_threshold_in_ms = -9;
        g.content_log_level = "banana".into();
        g.script_debugger_auto_attach = "banana".into();
        g.server_build_radius_ratio = "NaN".into();
        let bds = g.bds_settings();
        assert_eq!(bds.port_v6, 19133);
        assert_eq!(bds.server_authoritative_movement,
                   ServerAuthoritativeMovement::ServerAuth);
        assert_eq!(bds.chat_restriction, ChatRestriction::Dropped);
        assert_eq!(bds.compression_algorithm,
                   CompressionAlgorithm::Zlib);
        assert_eq!(bds.player_movement_score_threshold, 0);
        assert_eq!(bds.player_movement_action_direction_threshold,
                   0.85);
        assert_eq!(bds.player_movement_distance_threshold, 0.0);
        assert_eq!(bds.player_movement_duration_threshold_in_ms, 0);
        assert_eq!(bds.content_log_level, ContentLogLevel::Info);
        assert_eq!(bds.script_debugger_auto_attach,
                   ScriptDebuggerAutoAttach::Disabled);
        assert_eq!(bds.server_build_radius_ratio, None);
        // Ratio bounds are operator errors at parse time,
        // and commented-only BDS keys stay unknown (never
        // silently swallowed, never invented).
        assert!(b.apply("server-build-radius-ratio", "1.5")
            .is_err());
        assert!(b.apply("content-log-level", "banana").is_err());
        assert!(b.apply("script-debugger-auto-attach", "x")
            .is_err());
        assert!(b.apply("script-watchdog-enable", "true")
            .is_err());
        b.apply("server-build-radius-ratio", "disabled")
            .unwrap();
        assert_eq!(b.value_of("server-build-radius-ratio")
            .as_deref(), Some("Disabled"));
    }

    #[test]
    fn name_list_checked_dedupes_and_errors() {
        let dir = std::env::temp_dir()
            .join(format!("velors-names-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        assert!(read_name_list_checked(&dir.join("missing.txt"))
            .unwrap().is_empty());
        std::fs::write(dir.join("ops.txt"), "Zuri\n# comment\nzuri\nEXBY # x\n")
            .unwrap();
        assert_eq!(read_name_list_checked(&dir.join("ops.txt")).unwrap(),
                   vec!["zuri".to_string(), "exby".to_string()]);
        std::fs::write(dir.join("bad.txt"), [0xff, 0xfe]).unwrap();
        assert!(read_name_list_checked(&dir.join("bad.txt")).is_err());
        // write_name_list round-trips sorted/lowercased and
        // is what /op, /ban, /whitelist persist through.
        write_name_list(&dir.join("ops.txt"), "# ops.txt\n",
            ["Zuri".to_string(), "exby".to_string(),
             "zuri".to_string()]).unwrap();
        assert_eq!(read_name_list_checked(&dir.join("ops.txt")).unwrap(),
                   vec!["exby".to_string(), "zuri".to_string()]);
        // set_property_in_file: in-place, comments kept,
        // duplicate stale lines dropped (last-wins parser).
        let props = dir.join("server.properties");
        std::fs::write(&props,
            "# mine\nwhite-list=false\nmotd=hi\nwhite-list=false\n")
            .unwrap();
        set_property_in_file(&props, "white-list", "true").unwrap();
        let text = std::fs::read_to_string(&props).unwrap();
        assert!(text.contains("# mine"), "{text}");
        assert!(text.contains("motd=hi"), "{text}");
        assert_eq!(text.matches("white-list=").count(), 1, "{text}");
        assert!(text.contains("white-list=true"), "{text}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn secure_public_defaults_and_packet_log_off() {
        // Public-server defaults: member, no cheats for
        // non-ops, packet log off. Explicit opt-in parses.
        let c = Config::default();
        assert!(!c.op_all_players);
        assert!(!c.allow_cheats);
        assert!(!c.packet_log);
        let rendered = c.render_properties();
        assert!(rendered.contains("op-all-players=false"), "{rendered}");
        assert!(rendered.contains("allow-cheats=false"), "{rendered}");
        assert!(rendered.contains("packet-log=false"), "{rendered}");
        let mut c = Config::default();
        c.apply("packet-log", "true").unwrap();
        assert!(c.packet_log);
        assert_eq!(c.value_of("packet-log").as_deref(), Some("true"));
    }

    #[test]
    fn bonus_chest_key_default_off_parse_env_reload() {
        // Vanilla creation default, honest key identity:
        // BDS-style name, not one of the 25 real BDS keys.
        let c = Config::default();
        assert_eq!(BONUS_CHEST_KEY, "bonus-chest");
        assert!(!BONUS_CHEST_DEFAULT);
        assert!(!c.bonus_chest);
        assert!(!c.bonus_chest_enabled());
        assert!(!BDS_KEYS.contains(&BONUS_CHEST_KEY));
        assert_eq!(c.value_of("bonus-chest").as_deref(),
                   Some("false"));
        assert!(PROPERTIES.iter()
            .any(|(_, k, _)| *k == BONUS_CHEST_KEY));
        // Rendered file carries the key at its default with
        // the honesty note (stamp + fact-sourced bool wired)
        // + restart marker.
        let rendered = c.render_properties();
        assert!(rendered.contains("\nbonus-chest=false\n"),
                "{rendered}");
        assert!(rendered.contains(
            "LevelSettings bool is sourced from the persisted \
             bonus-chest.txt creation fact, not this live key"));
        assert!(rendered.contains(
            "neither places nor advertises a chest"));
        assert!(RESTART_PROPERTIES.contains(&BONUS_CHEST_KEY));

        // Parse: canonical, alias, underscore/case spellings;
        // bad value errors and keeps the previous value.
        let mut b = Config::default();
        b.apply("bonus-chest", "true").unwrap();
        assert!(b.bonus_chest_enabled());
        assert_eq!(b.value_of("bonus-chest").as_deref(),
                   Some("true"));
        b.apply("spawn-bonus-chest", "false").unwrap();
        assert!(!b.bonus_chest_enabled());
        b.apply("BONUS_CHEST_ENABLED", "on").unwrap();
        assert!(b.bonus_chest_enabled());
        assert!(b.apply("bonus-chest", "banana").is_err());
        assert!(b.bonus_chest_enabled());

        // Env form comes free from the PROPERTIES table.
        let mut e = Config::default();
        let errors = e.apply_env_from(|name| {
            (name == "VELORS_BONUS_CHEST")
                .then(|| "true".to_string())
        });
        assert!(errors.is_empty(), "{errors:?}");
        assert!(e.bonus_chest_enabled());

        // Restart-only: /reload reports the flip as changed
        // but keeps the running (creation-time) value live.
        let dir = std::env::temp_dir().join(format!(
            "velors-bonus-chest-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("server.properties"),
                       "bonus-chest=true\n").unwrap();
        let mut live = Config::default();
        live.data_dir = dir.clone();
        let (fresh, errors, changed) = live.reload();
        assert!(errors.is_empty(), "{errors:?}");
        assert!(!fresh.bonus_chest_enabled(),
                "reload flip must not go live");
        assert!(changed.iter().any(|k| k == BONUS_CHEST_KEY),
                "{changed:?}");
        let _ = std::fs::remove_dir_all(&dir);

        // LevelSettings bool comes from the persisted
        // creation fact only, never the live key.
        assert!(Config::level_settings_bonus_chest_bool(
            Some(true)));
        assert!(!Config::level_settings_bonus_chest_bool(
            Some(false)));
        assert!(!Config::level_settings_bonus_chest_bool(None));
        let mut live_on = Config::default();
        live_on.bonus_chest = true;
        assert!(live_on.bonus_chest_enabled());
        assert!(!Config::level_settings_bonus_chest_bool(None),
                "live key alone must not advertise a chest");
    }

    #[test]
    fn platform_profile_desktop_separate_from_android() {
        // Phone caps stay exactly as they were; desktop
        // gets its own view/chunk budgets, never the
        // phone's (EXBY 2026-12-23).
        let android = platform_profile(true);
        assert_eq!(android.name, "android");
        assert_eq!(android.view_distance, 3);
        assert_eq!(android.chunk_send_budget, 12);
        assert_eq!(android.join_chunk_budget, 9);
        assert_eq!(android.max_cached_chunks, 384);
        let desktop = platform_profile(false);
        assert_eq!(desktop.name, "desktop");
        assert!(desktop.view_distance > android.view_distance);
        assert!(desktop.chunk_send_budget > android.chunk_send_budget);
        assert!(desktop.join_chunk_budget > android.join_chunk_budget);
        assert!(desktop.max_cached_chunks > android.max_cached_chunks);
        assert_eq!(desktop.mob_cap_multiplier, 1.0);
        // Defaults come from this build's profile.
        let c = Config::default();
        let current = current_platform_profile();
        assert_eq!(c.view_distance, current.view_distance);
        assert_eq!(c.chunk_send_budget, current.chunk_send_budget);
        assert_eq!(c.max_cached_chunks, current.max_cached_chunks);
    }

    #[test]
    fn worldgenerator_key_default_parse_env_reload_pinned() {
        // Default is bedrock (Bedrock Go); java (Velors
        // Rust) is explicit opt-in only. The settings
        // comment is EXBY's exact one line, nothing added.
        let c = Config::default();
        assert_eq!(WORLDGENERATOR_KEY, "worldgenerator");
        assert_eq!(WORLDGENERATOR_DEFAULT, "bedrock");
        // Single source, pinned verbatim: the PROPERTIES
        // comment below must be this const, not a copy.
        assert_eq!(WORLDGENERATOR_PROMPT,
            "Select worldgenerator 'bedrock' or 'java'(faster): (default bedrock)");
        assert_eq!(GENERATION_ENGINE_KEY, WORLDGENERATOR_KEY);
        assert_eq!(GENERATION_ENGINE_DEFAULT,
                   WORLDGENERATOR_DEFAULT);
        assert_eq!(c.worldgenerator(),
                   GenerationEngine::Bedrock);
        assert_eq!(c.generation_engine(),
                   GenerationEngine::Bedrock);
        assert_eq!(GenerationEngine::Bedrock.as_str(),
                   "bedrock");
        assert_eq!(GenerationEngine::Java.as_str(), "java");
        assert_eq!(c.value_of("worldgenerator").as_deref(),
                   Some("bedrock"));
        assert_eq!(c.value_of("generation-engine").as_deref(),
                   Some("bedrock"));
        assert_eq!(c.value_of("generation.engine").as_deref(),
                   Some("bedrock"));
        assert!(PROPERTIES.iter()
            .any(|(_, k, _)| *k == WORLDGENERATOR_KEY));
        assert!(RESTART_PROPERTIES
            .contains(&WORLDGENERATOR_KEY));
        assert!(!BDS_KEYS.contains(&WORLDGENERATOR_KEY));
        assert!(!ALL_PARSE_ONLY_KEYS
            .contains(&WORLDGENERATOR_KEY));
        let comment = PROPERTIES.iter()
            .find(|(_, k, _)| *k == WORLDGENERATOR_KEY)
            .unwrap().2;
        assert_eq!(comment, WORLDGENERATOR_PROMPT);
        let rendered = c.render_properties();
        assert!(rendered.contains(
            "# Select worldgenerator 'bedrock' or 'java'(faster): (default bedrock)\nworldgenerator=bedrock\n"),
                "{rendered}");
        assert!(!rendered.contains("generation-engine="),
                "{rendered}");
        // Parse: canonical bedrock/java, old value
        // spellings bedrock-go/velors-rust, old key
        // spellings, case/underscore/space tolerance;
        // invalid is an error naming the value and keeps
        // the previous engine (no fallback).
        let mut b = Config::default();
        b.apply("worldgenerator", "java").unwrap();
        assert_eq!(b.worldgenerator(), GenerationEngine::Java);
        assert_eq!(b.value_of("worldgenerator").as_deref(),
                   Some("java"));
        assert_eq!(b.value_of("generation-engine").as_deref(),
                   Some("java"));
        b.apply("generation-engine", "bedrock-go").unwrap();
        assert_eq!(b.worldgenerator(),
                   GenerationEngine::Bedrock);
        assert_eq!(b.value_of("generation.engine").as_deref(),
                   Some("bedrock"));
        b.apply("generation.engine", "VELORS_RUST").unwrap();
        assert_eq!(b.worldgenerator(), GenerationEngine::Java);
        b.apply("worldgenerator", " JAVA ").unwrap();
        assert_eq!(b.worldgenerator(), GenerationEngine::Java);
        let err = b.apply("worldgenerator", "banana")
            .unwrap_err();
        assert!(err.contains("banana"), "{err}");
        assert!(err.contains("bedrock|java"), "{err}");
        assert_eq!(b.worldgenerator(), GenerationEngine::Java);
        // Duplicate across spellings is named, never a
        // silent shadow: canonical + alias in one file
        // reports duplicate 'worldgenerator', later wins.
        let errors = b.apply_properties_text(
            "worldgenerator=java\ngeneration-engine=bedrock\n");
        assert_eq!(errors.len(), 1, "{errors:?}");
        assert!(errors[0].contains(
            "duplicate property 'worldgenerator'"),
            "{errors:?}");
        assert_eq!(b.worldgenerator(),
                   GenerationEngine::Bedrock);
        // Env: canonical VELORS_WORLDGENERATOR (from the
        // PROPERTIES table) and legacy
        // VELORS_GENERATION_ENGINE both work; canonical
        // wins when both are set.
        let errors = b.apply_env_from(|name| {
            (name == "VELORS_WORLDGENERATOR")
                .then(|| "bedrock".to_string())
        });
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(b.worldgenerator(),
                   GenerationEngine::Bedrock);
        let errors = b.apply_env_from(|name| {
            (name == "VELORS_GENERATION_ENGINE")
                .then(|| "java".to_string())
        });
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(b.worldgenerator(), GenerationEngine::Java);
        let errors = b.apply_env_from(|name| match name {
            "VELORS_GENERATION_ENGINE" =>
                Some("java".to_string()),
            "VELORS_WORLDGENERATOR" =>
                Some("bedrock".to_string()),
            _ => None,
        });
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(b.worldgenerator(),
                   GenerationEngine::Bedrock);
        b.apply("worldgenerator", "java").unwrap();
        // Restart-only: /reload flip stays pinned to the
        // running engine and is reported changed under
        // the canonical key (also via the old key
        // spelling); a bad file value errors and also
        // stays pinned.
        let (fresh, errors, changed) = b.reload_from_text(
            "worldgenerator=bedrock\n", |_| None);
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(fresh.worldgenerator(),
                   GenerationEngine::Java);
        assert!(changed.iter()
            .any(|k| k == WORLDGENERATOR_KEY),
                "{changed:?}");
        let (fresh, errors, changed) = b.reload_from_text(
            "generation-engine=bedrock\n", |_| None);
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(fresh.worldgenerator(),
                   GenerationEngine::Java);
        assert!(changed.iter()
            .any(|k| k == WORLDGENERATOR_KEY),
                "{changed:?}");
        let (fresh, errors, _changed) = b.reload_from_text(
            "worldgenerator=banana\n", |_| None);
        assert!(!errors.is_empty(), "{errors:?}");
        assert_eq!(fresh.worldgenerator(),
                   GenerationEngine::Java);
    }

    #[test]
    fn worldgenerator_save_failure_is_named_not_silent() {
        // A directory squatting on server.properties is
        // not an existing operator file: ensure_layout
        // must fail naming the path and the unsaved
        // worldgenerator=java selection, not report a
        // layout success that reverts on restart. The
        // directory itself is never removed/overwritten.
        let dir = std::env::temp_dir().join(format!(
            "velors-worldgen-save-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(
            dir.join("server.properties")).unwrap();
        let mut c = Config::default();
        c.data_dir = dir.clone();
        c.apply("worldgenerator", "java").unwrap();
        let err = ensure_layout(&c).unwrap_err();
        let msg = err.to_string();
        assert!(msg.contains("server.properties"), "{msg}");
        assert!(msg.contains(
            "worldgenerator=java not saved"), "{msg}");
        assert!(msg.contains(
            "not a regular file"), "{msg}");
        assert!(dir.join("server.properties").is_dir());
        let _ = std::fs::remove_dir_all(&dir);
        // A plain write failure (properties symlink into
        // read-only /proc) is wrapped the same way, not
        // a bare io error with no path/selection named.
        #[cfg(unix)]
        {
            let dir = std::env::temp_dir().join(format!(
                "velors-worldgen-save-ro-{}",
                std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            std::os::unix::fs::symlink(
                "/proc/velors-worldgen-nope.properties",
                dir.join("server.properties")).unwrap();
            let mut c = Config::default();
            c.data_dir = dir.clone();
            c.apply("worldgenerator", "java").unwrap();
            let msg = ensure_layout(&c)
                .unwrap_err().to_string();
            assert!(msg.contains(
                "server.properties"), "{msg}");
            assert!(msg.contains(
                "worldgenerator=java not saved"), "{msg}");
            let _ = std::fs::remove_dir_all(&dir);
        }
    }

    #[test]
    fn village_siege_key_default_off_parse_env_reload_live() {
        // EXBY option A: velors' own opt-in, off by
        // default; not a BDS key, not a gamerule, not
        // parse-only census, not restart-only.
        let c = Config::default();
        assert_eq!(VILLAGE_SIEGE_KEY, "village-siege");
        assert!(!VILLAGE_SIEGE_DEFAULT);
        assert!(!c.village_siege);
        assert!(!c.village_siege_enabled());
        assert!(!BDS_KEYS.contains(&VILLAGE_SIEGE_KEY));
        assert!(!GAMERULE_PROPERTY_KEYS
            .contains(&VILLAGE_SIEGE_KEY));
        assert!(!ALL_PARSE_ONLY_KEYS.contains(&VILLAGE_SIEGE_KEY));
        assert!(!RESTART_PROPERTIES.contains(&VILLAGE_SIEGE_KEY));
        assert_eq!(c.value_of("village-siege").as_deref(),
                   Some("false"));
        assert!(PROPERTIES.iter()
            .any(|(_, k, _)| *k == VILLAGE_SIEGE_KEY));
        let rendered = c.render_properties();
        assert!(rendered.contains("\nvillage-siege=false\n"),
                "{rendered}");
        assert!(rendered.contains(
            "Default false: off unless explicitly opted in"));

        // Parse: canonical, underscore and -enabled
        // spellings; bad value errors, keeps previous.
        let mut b = Config::default();
        b.apply("village-siege", "true").unwrap();
        assert!(b.village_siege_enabled());
        assert_eq!(b.value_of("village-siege").as_deref(),
                   Some("true"));
        b.apply("village_siege", "false").unwrap();
        assert!(!b.village_siege_enabled());
        b.apply("VILLAGE_SIEGE_ENABLED", "on").unwrap();
        assert!(b.village_siege_enabled());
        assert!(b.apply("village-siege", "banana").is_err());
        assert!(b.village_siege_enabled());

        // Env form comes free from the PROPERTIES table.
        let mut e = Config::default();
        let errors = e.apply_env_from(|name| {
            (name == "VELORS_VILLAGE_SIEGE")
                .then(|| "true".to_string())
        });
        assert!(errors.is_empty(), "{errors:?}");
        assert!(e.village_siege_enabled());

        // Live on /reload (unlike bonus-chest): the flip
        // goes live both ways and is reported changed;
        // a bad line errors and pins the running value.
        let live = Config::default();
        let (fresh, errors, changed) = live.reload_from_text(
            "village-siege=true\n", |_| None);
        assert!(errors.is_empty(), "{errors:?}");
        assert!(fresh.village_siege_enabled(),
                "reload opt-in must go live");
        assert!(changed.iter().any(|k| k == VILLAGE_SIEGE_KEY),
                "{changed:?}");
        let (fresh, errors, changed) = fresh.reload_from_text(
            "village-siege=false\n", |_| None);
        assert!(errors.is_empty(), "{errors:?}");
        assert!(!fresh.village_siege_enabled());
        assert!(changed.iter().any(|k| k == VILLAGE_SIEGE_KEY),
                "{changed:?}");
        let (fresh, errors, changed) = fresh.reload_from_text(
            "village-siege=banana\n", |_| None);
        assert_eq!(errors.len(), 1, "{errors:?}");
        assert!(!fresh.village_siege_enabled());
        assert!(!changed.iter().any(|k| k == VILLAGE_SIEGE_KEY),
                "{changed:?}");
    }

    #[test]
    fn flat_biome_key_default_plains_validated_never_silent() {
        // Default plains, unchanged: value, rendered file,
        // typed source/id, no parse-only warning, and
        // level-type semantics untouched (not flat).
        let c = Config::default();
        assert_eq!(FLAT_BIOME_KEY, "flat-biome");
        assert_eq!(FLAT_BIOME_DEFAULT, "plains");
        assert_eq!(c.flat_biome, "plains");
        assert_eq!(c.value_of("flat-biome").as_deref(),
                   Some("plains"));
        assert_eq!(c.flat_biome_id().unwrap(), 1);
        assert_eq!(c.flat_biome_source().unwrap()
                       .possible_bedrock_ids(), vec![1]);
        assert!(c.parse_only_non_default_keys().is_empty());
        assert!(!c.gen_options().flat && !c.gen_options().void);
        let rendered = c.render_properties();
        assert!(rendered.contains("\nflat-biome=plains\n"),
                "{rendered}");
        assert!(rendered.contains(
            "Routed by server.rs into flat chunk \
             generation"));
        assert!(!rendered.contains(
            "NOT wired to world creation yet"));
        assert!(rendered.contains(
            "never silently plains"));
        assert!(RESTART_PROPERTIES.contains(&FLAT_BIOME_KEY));
        assert!(!PARSE_ONLY_KEYS.contains(&FLAT_BIOME_KEY));
        assert!(!ALL_PARSE_ONLY_KEYS
            .contains(&FLAT_BIOME_KEY));

        // Accepted forms (flat_from_config's, verbatim):
        // stored canonical, so spellings of one biome
        // compare/render identically and plains spellings
        // stay the semantic default (no census warning).
        let mut b = Config::default();
        for (value, canonical, id) in [
            ("desert", "desert", 2),
            ("minecraft:desert", "desert", 2),
            (":desert", "desert", 2),
            (" 2 ", "desert", 2),
            ("hell", "nether_wastes", 8),
            ("minecraft:soulsand_valley",
             "soul_sand_valley", 178),
            ("the_end", "the_end", 9),
        ] {
            b.apply("flat-biome", value).unwrap();
            assert_eq!(b.flat_biome, canonical, "{value}");
            assert_eq!(b.value_of("flat-biome").as_deref(),
                       Some(canonical), "{value}");
            assert_eq!(b.flat_biome_id().unwrap(), id,
                       "{value}");
            assert_eq!(b.flat_biome_source().unwrap()
                           .possible_bedrock_ids(),
                       vec![id], "{value}");
        }
        // Non-default is server-routed, so it is NOT
        // named parse-only any more.
        assert!(b.parse_only_non_default_keys().is_empty(),
                "{:?}", b.parse_only_non_default_keys());
        for value in ["plains", "minecraft:plains", "1"] {
            b.apply("flat-biome", value).unwrap();
            assert_eq!(b.flat_biome, "plains", "{value}");
            assert!(b.parse_only_non_default_keys().is_empty(),
                    "{value}");
        }
        // Underscore/case key spellings fold as usual;
        // setting flat-biome alone never makes a world
        // flat, and level-type keeps its exact semantics.
        b.apply("FLAT_BIOME", "desert").unwrap();
        assert_eq!(b.world_type, "vanilla");
        assert!(!b.gen_options().flat);
        b.apply("level-type", "flat").unwrap();
        assert!(b.gen_options().flat && !b.gen_options().void);
        b.apply("level-type", "void").unwrap();
        assert!(b.gen_options().void && !b.gen_options().flat);
        assert_eq!(b.flat_biome, "desert");

        // Invalid = clear config error naming key + value,
        // previous value kept (desert here, so a silent
        // plains substitution would be visible).
        for value in ["", "   ", "no_such_biome",
                      "velors:desert", "Desert", "2.0",
                      "9999", "-1", "end_highlands"] {
            let err = b.apply("flat-biome", value)
                .unwrap_err();
            assert!(err.contains("flat-biome")
                        && err.contains(value.trim())
                        && err.contains(
                            "instead of silently using plains"),
                    "{value:?}: {err}");
            assert_eq!(b.flat_biome, "desert", "{value:?}");
            assert_eq!(b.flat_biome_id().unwrap(), 2);
        }
        // Same through properties text and env: error
        // named, previous value kept.
        let errors = b.apply_properties_text(
            "flat-biome=banana\n");
        assert_eq!(errors.len(), 1, "{errors:?}");
        assert!(errors[0].contains("flat-biome")
                    && errors[0].contains("banana"),
                "{errors:?}");
        assert_eq!(b.flat_biome, "desert");
        let mut e = Config::default();
        let errors = e.apply_env_from(|name| {
            (name == "VELORS_FLAT_BIOME")
                .then(|| "desert".to_string())
        });
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(e.flat_biome, "desert");
        let errors = e.apply_env_from(|name| {
            (name == "VELORS_FLAT_BIOME")
                .then(|| "banana".to_string())
        });
        assert_eq!(errors.len(), 1, "{errors:?}");
        assert!(errors[0].contains("VELORS_FLAT_BIOME")
                    && errors[0].contains("flat-biome"),
                "{errors:?}");
        assert_eq!(e.flat_biome, "desert");

        // Invalid direct field write: getters error,
        // value_of/render preserve it (never plains), so
        // the rendered file re-parses with the error named.
        let mut d = Config::default();
        d.flat_biome = " banana ".into();
        assert!(d.flat_biome_source().is_err());
        assert!(d.flat_biome_id().is_err());
        assert_eq!(d.value_of("flat-biome").as_deref(),
                   Some("banana"));
        assert!(d.render_properties()
                    .contains("\nflat-biome=banana\n"));
        d.flat_biome = "minecraft:desert".into();
        assert_eq!(d.value_of("flat-biome").as_deref(),
                   Some("desert"));

        // Restart-only reload: a valid flip is reported
        // changed but the running value stays live; an
        // invalid line errors and pins the running value.
        let live = Config::default();
        let (fresh, errors, changed) = live.reload_from_text(
            "flat-biome=desert\n", |_| None);
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(fresh.flat_biome, "plains");
        assert!(changed.iter().any(|k| k == FLAT_BIOME_KEY),
                "{changed:?}");
        let mut live_desert = Config::default();
        live_desert.apply("flat-biome", "desert").unwrap();
        let (fresh, errors, changed) =
            live_desert.reload_from_text(
                "flat-biome=banana\n", |_| None);
        assert_eq!(errors.len(), 1, "{errors:?}");
        assert!(errors[0].contains("flat-biome")
                    && errors[0].contains("banana"),
                "{errors:?}");
        assert_eq!(fresh.flat_biome, "desert");
        assert!(!changed.iter().any(|k| k == FLAT_BIOME_KEY),
                "{changed:?}");
        // Reload store canonicalises mapped alias text
        // from a direct field write instead of copying
        // it verbatim into the live config; an invalid
        // direct write is preserved trimmed so the
        // typed getters still error naming key + value
        // (never silently reset to plains).
        for (value, canonical, id) in [
            (" minecraft:hell ", "nether_wastes", 8),
            (":soulsand_valley", "soul_sand_valley", 178),
            (" 2 ", "desert", 2),
        ] {
            let mut alias_live = Config::default();
            alias_live.flat_biome = value.into();
            let (fresh, errors, _) = alias_live
                .reload_from_text("", |_| None);
            assert!(errors.is_empty(),
                    "{value:?}: {errors:?}");
            assert_eq!(fresh.flat_biome, canonical,
                       "{value:?}");
            assert_eq!(fresh.flat_biome_id().unwrap(), id,
                       "{value:?}");
            assert_eq!(fresh.flat_biome_source().unwrap()
                           .possible_bedrock_ids(),
                       vec![id], "{value:?}");
        }
        let mut invalid_live = Config::default();
        invalid_live.flat_biome = " banana ".into();
        let (fresh, _, _) = invalid_live
            .reload_from_text("", |_| None);
        assert_eq!(fresh.flat_biome, "banana");
        let err = fresh.flat_biome_id().unwrap_err();
        assert!(err.contains("flat-biome")
                    && err.contains("banana")
                    && err.contains(
                        "instead of silently using plains"),
                "{err}");
        assert!(fresh.flat_biome_source().is_err());
    }

    #[test]
    fn flat_biome_server_routed_not_parse_only_pinned() {
        // Regression pin: server.rs now routes
        // Config::flat_biome_id into production chunk
        // generation (flat install at the chunk seam +
        // dimension fallback, error fail-closed), so
        // the key is OUT of both parse-only lists and a
        // non-default value is not named parse-only at
        // startup/reload. Restart-only is preserved:
        // /reload still pins the running value.
        assert_eq!(PARSE_ONLY_KEYS.iter()
            .filter(|k| **k == FLAT_BIOME_KEY)
            .count(), 0);
        assert_eq!(ALL_PARSE_ONLY_KEYS.iter()
            .filter(|k| **k == FLAT_BIOME_KEY)
            .count(), 0);
        assert!(RESTART_PROPERTIES.contains(&FLAT_BIOME_KEY));
        assert_eq!(PARSE_ONLY_KEYS.len(), 22);
        assert_eq!(ALL_PARSE_ONLY_KEYS.len(), 27);
        let mut c = Config::default();
        assert!(!c.parse_only_non_default_keys()
            .contains(&FLAT_BIOME_KEY));
        c.apply(FLAT_BIOME_KEY, "desert").unwrap();
        assert!(c.parse_only_non_default_keys().is_empty(),
                "{:?}", c.parse_only_non_default_keys());
        let (fresh, errors, changed) = c.reload_from_text(
            "flat-biome=plains\n", |_| None);
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(fresh.flat_biome, "desert");
        assert!(changed.iter().any(|k| k == FLAT_BIOME_KEY),
                "{changed:?}");
    }

    #[test]
    fn flat_biome_canonical_invalid_clear_error_restart_pinned() {
        // Canonical: the third Bedrock alias pair
        // (mushroom_island_shore -> mushroom_field_shore,
        // id 15) flushes through flat validation like
        // hell/soulsand_valley: every spelling and the
        // decimal id store/render/encode as the one
        // canonical bare name, never the alias.
        let mut c = Config::default();
        for value in [
            "mushroom_island_shore",
            ":mushroom_island_shore",
            "minecraft:mushroom_island_shore",
            "mushroom_field_shore",
            "minecraft:mushroom_field_shore",
            "15",
            " +15 ",
        ] {
            c.apply("flat-biome", value).unwrap();
            assert_eq!(c.flat_biome, "mushroom_field_shore",
                       "{value}");
            assert_eq!(c.encoded_flat_biome().unwrap(),
                       "mushroom_field_shore", "{value}");
            assert_eq!(c.value_of("flat-biome").as_deref(),
                       Some("mushroom_field_shore"),
                       "{value}");
            assert_eq!(c.flat_biome_id().unwrap(), 15,
                       "{value}");
            assert_eq!(c.flat_biome_source().unwrap()
                           .possible_bedrock_ids(),
                       vec![15], "{value}");
        }
        assert!(c.render_properties().contains(
            "\nflat-biome=mushroom_field_shore\n"));
        c.flat_biome = " minecraft:mushroom_island_shore "
            .into();
        assert_eq!(c.encoded_flat_biome().unwrap(),
                   "mushroom_field_shore");
        assert_eq!(c.value_of("flat-biome").as_deref(),
                   Some("mushroom_field_shore"));

        // Invalid = one clear error, identical on every
        // validation path (apply / encode / typed id,
        // source refusing too): key, trimmed value,
        // expected form, typed cause, no-substitute
        // rule. The previous value is kept, and
        // clearing the key (empty value) is invalid,
        // never a reset to plains.
        let mut b = Config::default();
        b.apply("flat-biome", "desert").unwrap();
        let err = b.apply("flat-biome", " banana ")
            .unwrap_err();
        assert!(err.starts_with(
            "flat-biome: 'banana' is not a valid biome \
             name or Bedrock biome id value ("),
                "{err}");
        assert!(err.ends_with(
            "); refusing it instead of silently using \
             plains"), "{err}");
        assert_eq!(b.flat_biome, "desert");
        let mut d = Config::default();
        d.flat_biome = " banana ".into();
        assert_eq!(d.encoded_flat_biome().unwrap_err(),
                   err);
        assert_eq!(d.flat_biome_id().unwrap_err(), err);
        assert!(d.flat_biome_source().is_err());
        for text in ["flat-biome=\n",
                     "flat-biome=   \n"] {
            let (fresh, errors, changed) = b
                .reload_from_text(text, |_| None);
            assert_eq!(errors.len(), 1,
                       "{text:?}: {errors:?}");
            assert!(errors[0].contains(
                "flat-biome: '' is not a valid"),
                    "{text:?}: {errors:?}");
            assert_eq!(fresh.flat_biome, "desert",
                       "{text:?}");
            assert!(!changed.iter()
                        .any(|k| k == FLAT_BIOME_KEY),
                    "{text:?}: {changed:?}");
        }

        // Restart-only, canonical comparison: the key
        // is listed exactly once, a reload spelling of
        // the running biome (id / namespaced / alias)
        // is not a pending-restart change, and a real
        // flip (file or env) is reported changed while
        // the running value stays live until restart.
        assert_eq!(RESTART_PROPERTIES.iter()
            .filter(|k| **k == FLAT_BIOME_KEY).count(), 1);
        for text in ["flat-biome=2\n",
                     "flat-biome=minecraft:desert\n",
                     "flat-biome=:desert\n"] {
            let (fresh, errors, changed) = b
                .reload_from_text(text, |_| None);
            assert!(errors.is_empty(),
                    "{text:?}: {errors:?}");
            assert_eq!(fresh.flat_biome, "desert",
                       "{text:?}");
            assert!(!changed.iter()
                        .any(|k| k == FLAT_BIOME_KEY),
                    "{text:?}: {changed:?}");
        }
        let live = Config::default();
        let (fresh, errors, changed) = live
            .reload_from_text("flat-biome=1\n",
                              |_| None);
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(fresh.flat_biome, "plains");
        assert!(!changed.iter()
                    .any(|k| k == FLAT_BIOME_KEY),
                "{changed:?}");
        let mut live_hell = Config::default();
        live_hell.apply("flat-biome", "hell").unwrap();
        for text in ["flat-biome=8\n",
                     "flat-biome=minecraft:hell\n"] {
            let (fresh, errors, changed) = live_hell
                .reload_from_text(text, |_| None);
            assert!(errors.is_empty(),
                    "{text:?}: {errors:?}");
            assert_eq!(fresh.flat_biome, "nether_wastes",
                       "{text:?}");
            assert!(!changed.iter()
                        .any(|k| k == FLAT_BIOME_KEY),
                    "{text:?}: {changed:?}");
        }
        let (fresh, errors, changed) = live_hell
            .reload_from_text("flat-biome=desert\n",
                              |_| None);
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(fresh.flat_biome, "nether_wastes");
        assert!(changed.iter()
                    .any(|k| k == FLAT_BIOME_KEY),
                "{changed:?}");
        let (fresh, errors, changed) = b
            .reload_from_text("", |name| match name {
                "VELORS_FLAT_BIOME" =>
                    Some("2".to_string()),
                _ => None,
            });
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(fresh.flat_biome, "desert");
        assert!(!changed.iter()
                    .any(|k| k == FLAT_BIOME_KEY),
                "{changed:?}");
        let (fresh, errors, changed) = b
            .reload_from_text("", |name| match name {
                "VELORS_FLAT_BIOME" =>
                    Some("hell".to_string()),
                _ => None,
            });
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(fresh.flat_biome, "desert");
        assert!(changed.iter()
                    .any(|k| k == FLAT_BIOME_KEY),
                "{changed:?}");

        // Canonical reload comparison, every alias
        // pair: a file or env spelling of the running
        // biome (bare alias, namespaced, colon-led,
        // decimal id, signed/zero-padded id) is not a
        // pending-restart change and the running
        // canonical value stays stored -- the reload
        // comparison is canonical, never string
        // equality, for hell/soulsand_valley and the
        // third pair mushroom_island_shore alike. A
        // real flip away from any of them is changed
        // with the running canonical value kept live.
        for (running, canonical, id, spellings) in [
            ("hell", "nether_wastes", 8,
             ["hell", "minecraft:hell", ":hell", "8",
              " +08 "]),
            ("soulsand_valley", "soul_sand_valley", 178,
             ["soulsand_valley",
              "minecraft:soulsand_valley",
              ":soulsand_valley", "178", " +178 "]),
            ("mushroom_island_shore",
             "mushroom_field_shore", 15,
             ["mushroom_island_shore",
              "minecraft:mushroom_island_shore",
              ":mushroom_island_shore", "15", " +15 "]),
        ] {
            let mut live = Config::default();
            live.apply("flat-biome", running).unwrap();
            assert_eq!(live.flat_biome, canonical);
            for spelling in spellings {
                let text =
                    format!("flat-biome={spelling}\n");
                let (fresh, errors, changed) = live
                    .reload_from_text(&text, |_| None);
                assert!(errors.is_empty(),
                        "{text:?}: {errors:?}");
                assert_eq!(fresh.flat_biome, canonical,
                           "{text:?}");
                assert_eq!(fresh.flat_biome_id().unwrap(),
                           id, "{text:?}");
                assert!(!changed.iter()
                            .any(|k| k == FLAT_BIOME_KEY),
                        "{text:?}: {changed:?}");
                let (fresh, errors, changed) = live
                    .reload_from_text("", |name| match name {
                        "VELORS_FLAT_BIOME" =>
                            Some(spelling.to_string()),
                        _ => None,
                    });
                assert!(errors.is_empty(),
                        "env {spelling:?}: {errors:?}");
                assert_eq!(fresh.flat_biome, canonical,
                           "env {spelling:?}");
                assert!(!changed.iter()
                            .any(|k| k == FLAT_BIOME_KEY),
                        "env {spelling:?}: {changed:?}");
            }
            let (fresh, errors, changed) = live
                .reload_from_text("flat-biome=desert\n",
                                  |_| None);
            assert!(errors.is_empty(), "{errors:?}");
            assert_eq!(fresh.flat_biome, canonical);
            assert!(changed.iter()
                        .any(|k| k == FLAT_BIOME_KEY),
                    "{changed:?}");
        }

        // Running direct-write alias: canonical on
        // BOTH sides of the reload comparison, so a
        // file/env spelling of the same biome is not
        // changed even though the stored running text
        // was never canonical, the stored live value
        // lands canonical, an invalid file line errors
        // without pinning the alias text back, and a
        // real flip is changed with the canonical
        // running value kept.
        let mut alias_running = Config::default();
        alias_running.flat_biome = " minecraft:hell ".into();
        for text in ["flat-biome=8\n",
                     "flat-biome=hell\n",
                     "FLAT_BIOME = nether_wastes \n"] {
            let (fresh, errors, changed) =
                alias_running.reload_from_text(text,
                                               |_| None);
            assert!(errors.is_empty(),
                    "{text:?}: {errors:?}");
            assert_eq!(fresh.flat_biome, "nether_wastes",
                       "{text:?}");
            assert!(!changed.iter()
                        .any(|k| k == FLAT_BIOME_KEY),
                    "{text:?}: {changed:?}");
        }
        let (fresh, errors, changed) = alias_running
            .reload_from_text("", |name| match name {
                "VELORS_FLAT_BIOME" =>
                    Some("8".to_string()),
                _ => None,
            });
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(fresh.flat_biome, "nether_wastes");
        assert!(!changed.iter()
                    .any(|k| k == FLAT_BIOME_KEY),
                "{changed:?}");
        let (fresh, errors, changed) = alias_running
            .reload_from_text("flat-biome=banana\n",
                              |_| None);
        assert_eq!(errors.len(), 1, "{errors:?}");
        assert!(errors[0].contains("banana"),
                "{errors:?}");
        assert_eq!(fresh.flat_biome, "nether_wastes");
        assert!(!changed.iter()
                    .any(|k| k == FLAT_BIOME_KEY),
                "{changed:?}");
        let (fresh, errors, changed) = alias_running
            .reload_from_text("flat-biome=desert\n",
                              |_| None);
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(fresh.flat_biome, "nether_wastes");
        assert!(changed.iter()
                    .any(|k| k == FLAT_BIOME_KEY),
                "{changed:?}");

        // Duplicate lines: the later line wins in
        // canonical form (named as a duplicate), a
        // bad line beside a valid spelling neither
        // pins nor resets the valid file value, and
        // changed follows the winning canonical
        // value against the running desert (b above).
        for (text, want_changed) in [
            ("flat-biome=hell\nflat-biome=8\n", true),
            ("flat-biome=hell\nflat-biome=2\n", false),
            ("flat-biome=banana\n\
              flat-biome=minecraft:desert\n", false),
            ("flat-biome=minecraft:hell\n\
              flat-biome=banana\n", true),
        ] {
            let (fresh, errors, changed) =
                b.reload_from_text(text, |_| None);
            assert_eq!(errors.len(), 1,
                       "{text:?}: {errors:?}");
            assert_eq!(fresh.flat_biome, "desert",
                       "{text:?}");
            assert_eq!(changed.iter()
                           .any(|k| k == FLAT_BIOME_KEY),
                       want_changed,
                       "{text:?}: {changed:?}");
        }
        let (_, errors, _) = b.reload_from_text(
            "flat-biome=hell\nflat-biome=8\n", |_| None);
        assert!(errors[0].contains(
            "duplicate property 'flat-biome'"),
                "{errors:?}");

        // Env shadow is canonical too: a file alias
        // shadowed by an env id of the SAME biome is
        // no shadow at all (the pending-restart flip
        // is still reported), while an env id of a
        // different biome names the canonical file
        // value it shadows and wins the comparison.
        let (fresh, errors, changed) = b.reload_from_text(
            "flat-biome=hell\n", |name| match name {
                "VELORS_FLAT_BIOME" =>
                    Some("8".to_string()),
                _ => None,
            });
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(fresh.flat_biome, "desert");
        assert!(changed.iter()
                    .any(|k| k == FLAT_BIOME_KEY),
                "{changed:?}");
        let (fresh, errors, changed) = b.reload_from_text(
            "flat-biome=hell\n", |name| match name {
                "VELORS_FLAT_BIOME" =>
                    Some("2".to_string()),
                _ => None,
            });
        assert_eq!(errors.len(), 1, "{errors:?}");
        assert!(errors[0].contains(
            "flat-biome=nether_wastes in \
             server.properties is shadowed by env \
             VELORS_FLAT_BIOME"), "{errors:?}");
        assert_eq!(fresh.flat_biome, "desert");
        assert!(!changed.iter()
                    .any(|k| k == FLAT_BIOME_KEY),
                "{changed:?}");
    }

    #[test]
    fn reload_snapshot_comparison_keeps_clamped_and_shadowed_semantics() {
        // Regression for the snapshot-once reload
        // comparison (changed / errored pin / shadowed
        // file values): it must stay semantic through
        // clamp, not raw-field equality. A running
        // view-distance written directly as 999 is
        // effectively 32, so a file value of 32 is not
        // a change; motd and the restart-only
        // worldgenerator flip are; an errored gamemode
        // line keeps the running creative value and is
        // not reported changed; a non-default file
        // max-players shadowed by env is named.
        let mut live = Config::default();
        live.view_distance = 999;
        live.apply("gamemode", "creative").unwrap();
        let (fresh, errors, changed) = live
            .reload_from_text(
                "view-distance=32\n\
                 motd=snapshot motd\n\
                 worldgenerator=java\n\
                 gamemode=creativ\n\
                 max-players=42\n",
                |name| match name {
                    "VELORS_MAX_PLAYERS" =>
                        Some("7".to_string()),
                    _ => None,
                });
        assert_eq!(fresh.view_distance, 32);
        assert_eq!(fresh.motd, "snapshot motd");
        assert_eq!(fresh.max_players, 7);
        assert_eq!(fresh.gamemode, live.gamemode);
        // Restart-only: running engine kept, flip named.
        assert_eq!(fresh.worldgenerator(),
                   GenerationEngine::Bedrock);
        assert!(changed.iter().any(|k| k == "motd"),
                "{changed:?}");
        assert!(changed.iter()
                    .any(|k| k == WORLDGENERATOR_KEY),
                "{changed:?}");
        assert!(!changed.iter()
                     .any(|k| k == "view-distance"),
                "{changed:?}");
        assert!(!changed.iter().any(|k| k == "gamemode"),
                "{changed:?}");
        assert!(errors.iter().any(|e| e.contains(
            "max-players=42 in server.properties is \
             shadowed by env VELORS_MAX_PLAYERS")),
                "{errors:?}");
        assert!(errors.iter()
                    .any(|e| e.contains("gamemode")),
                "{errors:?}");
    }

    #[test]
    fn checkerboard_biomes_canonical_invalid_clear_error_restart_pinned() {
        // Canonical, symmetric to the flat pin: the
        // third Bedrock alias pair
        // (mushroom_island_shore -> mushroom_field_shore,
        // id 15) flushes through checkerboard member
        // validation like hell/soulsand_valley: every
        // spelling and the decimal id store/render/
        // encode as the one canonical board, never the
        // alias, with order preserved.
        let mut c = Config::default();
        for member in [
            "mushroom_island_shore",
            ":mushroom_island_shore",
            "minecraft:mushroom_island_shore",
            "mushroom_field_shore",
            "minecraft:mushroom_field_shore",
            "15",
            " +15 ",
        ] {
            let value = format!("scale=2;{member},plains");
            c.apply("checkerboard-biomes", &value).unwrap();
            assert_eq!(c.checkerboard_biomes,
                       "scale=2;mushroom_field_shore,plains",
                       "{value}");
            assert_eq!(c.encoded_checkerboard_biomes()
                           .unwrap(),
                       "scale=2;mushroom_field_shore,plains",
                       "{value}");
            assert_eq!(c.value_of("checkerboard-biomes")
                           .as_deref(),
                       Some("scale=2;mushroom_field_shore,plains"),
                       "{value}");
            assert_eq!(c.checkerboard_entry().unwrap(),
                       Some((vec![15, 1], 2)), "{value}");
            assert_eq!(c.checkerboard_source().unwrap()
                           .unwrap().possible_bedrock_ids(),
                       vec![15, 1], "{value}");
        }
        assert!(c.render_properties().contains(
            "\ncheckerboard-biomes=scale=2;mushroom_field_shore,plains\n"));
        c.checkerboard_biomes =
            " scale=2;minecraft:mushroom_island_shore,1 "
                .into();
        assert_eq!(c.encoded_checkerboard_biomes().unwrap(),
                   "scale=2;mushroom_field_shore,plains");
        assert_eq!(c.value_of("checkerboard-biomes")
                       .as_deref(),
                   Some("scale=2;mushroom_field_shore,plains"));

        // Invalid = one clear error, identical on every
        // validation path (apply / encode / typed entry
        // / source): key, trimmed value, expected
        // grammar, typed cause, no-substitute rule. The
        // previous board is kept. Unlike flat-biome,
        // clearing the key (empty value) is the valid
        // no-checkerboard selection, never an error --
        // but on reload it is still restart-only (below).
        let mut b = Config::default();
        b.apply("checkerboard-biomes",
                "scale=2;desert,plains").unwrap();
        let err = b.apply("checkerboard-biomes",
                          " scale=2;banana ").unwrap_err();
        assert!(err.starts_with(
            "checkerboard-biomes: 'scale=2;banana' is not \
             a valid checkerboard entry (expected \
             scale=<0..=62>;<biome>[,<biome>...] or empty \
             for none; "), "{err}");
        assert!(err.ends_with(
            "); refusing it instead of silently using a \
             default checkerboard"), "{err}");
        assert_eq!(b.checkerboard_biomes,
                   "scale=2;desert,plains");
        assert_eq!(b.checkerboard_entry().unwrap(),
                   Some((vec![2, 1], 2)));
        let mut d = Config::default();
        d.checkerboard_biomes = " scale=2;banana ".into();
        assert_eq!(d.encoded_checkerboard_biomes()
                       .unwrap_err(), err);
        assert_eq!(d.checkerboard_entry().unwrap_err(),
                   err);
        assert_eq!(d.checkerboard_source().err().unwrap(),
                   err);
        assert_eq!(d.value_of("checkerboard-biomes")
                       .as_deref(),
                   Some("scale=2;banana"));
        assert!(d.render_properties().contains(
            "\ncheckerboard-biomes=scale=2;banana\n"));
        let (fresh, errors, changed) = b.reload_from_text(
            "checkerboard-biomes=scale=2;banana\n",
            |_| None);
        assert_eq!(errors, vec![format!("line 1: {err}")],
                   "{errors:?}");
        assert_eq!(fresh.checkerboard_biomes,
                   "scale=2;desert,plains");
        assert!(!changed.iter()
                    .any(|k| k == CHECKERBOARD_BIOMES_KEY),
                "{changed:?}");
        let mut cleared = b.clone();
        cleared.apply("checkerboard-biomes", "   ").unwrap();
        assert_eq!(cleared.checkerboard_biomes, "");
        assert_eq!(cleared.encoded_checkerboard_biomes()
                       .unwrap(), "");
        assert_eq!(cleared.checkerboard_entry().unwrap(),
                   None);
        assert!(cleared.checkerboard_source().unwrap()
                    .is_none());
        for text in ["checkerboard-biomes=\n",
                     "checkerboard-biomes=   \n"] {
            let (fresh, errors, changed) = b
                .reload_from_text(text, |_| None);
            assert!(errors.is_empty(),
                    "{text:?}: {errors:?}");
            assert_eq!(fresh.checkerboard_biomes,
                       "scale=2;desert,plains", "{text:?}");
            assert!(changed.iter()
                        .any(|k| k
                             == CHECKERBOARD_BIOMES_KEY),
                    "{text:?}: {changed:?}");
        }

        // Restart-only, canonical comparison: the key
        // is listed exactly once, a reload spelling of
        // the running board (alias / namespaced / id /
        // signed scale, file or env) is not a
        // pending-restart change, the empty default
        // against itself is not either, and a real
        // env flip is reported changed while the
        // running board stays live until restart.
        assert_eq!(RESTART_PROPERTIES.iter()
            .filter(|k| **k == CHECKERBOARD_BIOMES_KEY)
            .count(), 1);
        let mut live_mushroom = Config::default();
        live_mushroom.apply(
            "checkerboard-biomes",
            "scale=2;mushroom_field_shore,plains").unwrap();
        for text in [
            "checkerboard-biomes=scale=2;mushroom_island_shore,plains\n",
            "checkerboard-biomes=scale=2;minecraft:mushroom_island_shore,1\n",
            "checkerboard-biomes=scale = +02 ; 15 , 1\n",
        ] {
            let (fresh, errors, changed) = live_mushroom
                .reload_from_text(text, |_| None);
            assert!(errors.is_empty(),
                    "{text:?}: {errors:?}");
            assert_eq!(fresh.checkerboard_biomes,
                       "scale=2;mushroom_field_shore,plains",
                       "{text:?}");
            assert!(!changed.iter()
                        .any(|k| k
                             == CHECKERBOARD_BIOMES_KEY),
                    "{text:?}: {changed:?}");
        }
        let live = Config::default();
        for text in ["checkerboard-biomes=\n",
                     "checkerboard-biomes=   \n"] {
            let (fresh, errors, changed) = live
                .reload_from_text(text, |_| None);
            assert!(errors.is_empty(),
                    "{text:?}: {errors:?}");
            assert_eq!(fresh.checkerboard_biomes, "",
                       "{text:?}");
            assert!(!changed.iter()
                        .any(|k| k
                             == CHECKERBOARD_BIOMES_KEY),
                    "{text:?}: {changed:?}");
        }
        let (fresh, errors, changed) = live_mushroom
            .reload_from_text("", |name| match name {
                "VELORS_CHECKERBOARD_BIOMES" =>
                    Some("scale = +02 ; 15 , 1"
                        .to_string()),
                _ => None,
            });
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(fresh.checkerboard_biomes,
                   "scale=2;mushroom_field_shore,plains");
        assert!(!changed.iter()
                    .any(|k| k == CHECKERBOARD_BIOMES_KEY),
                "{changed:?}");
        // Repeat-weight flip: an added repeat slot
        // weights the board, so it is a pending-restart
        // change even though the deduped member set and
        // scale are unchanged; the running board stays
        // live. A canonical respelling of that same
        // repeated board (ids for names) against a
        // running repeated board is not a change.
        let (fresh, errors, changed) = b.reload_from_text(
            "checkerboard-biomes=scale=2;desert,desert,\
             plains\n", |_| None);
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(fresh.checkerboard_biomes,
                   "scale=2;desert,plains");
        assert_eq!(fresh.checkerboard_entry().unwrap(),
                   Some((vec![2, 1], 2)));
        assert!(changed.iter()
                    .any(|k| k == CHECKERBOARD_BIOMES_KEY),
                "{changed:?}");
        let mut live_repeat = Config::default();
        live_repeat.apply("checkerboard-biomes",
                          "scale=2;desert,desert,plains")
            .unwrap();
        let (fresh, errors, changed) = live_repeat
            .reload_from_text(
                "checkerboard-biomes=scale = +02 ; 2 , \
                 minecraft:desert , 1\n", |_| None);
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(fresh.checkerboard_biomes,
                   "scale=2;desert,desert,plains");
        assert_eq!(fresh.checkerboard_entry().unwrap(),
                   Some((vec![2, 2, 1], 2)));
        assert!(!changed.iter()
                     .any(|k| k == CHECKERBOARD_BIOMES_KEY),
                "{changed:?}");
        let (fresh, errors, changed) = live_mushroom
            .reload_from_text("", |name| match name {
                "VELORS_CHECKERBOARD_BIOMES" =>
                    Some("scale=2;hell,plains".to_string()),
                _ => None,
            });
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(fresh.checkerboard_biomes,
                   "scale=2;mushroom_field_shore,plains");
        assert_eq!(fresh.checkerboard_entry().unwrap(),
                   Some((vec![15, 1], 2)));
        assert!(changed.iter()
                    .any(|k| k == CHECKERBOARD_BIOMES_KEY),
                "{changed:?}");

        // Running direct-write alias board: canonical
        // on BOTH sides of the reload comparison, so a
        // file/env spelling of the same board is not
        // changed even though the stored running text
        // was never canonical, the stored live value
        // lands canonical, an invalid file line errors
        // without pinning the alias text back, and a
        // real flip is changed with the canonical
        // running board kept (flat-biome twin above).
        let mut alias_running_board = Config::default();
        alias_running_board.checkerboard_biomes =
            " scale=2;minecraft:hell,1 ".into();
        for text in [
            "checkerboard-biomes=scale=2;8,plains\n",
            "checkerboard-biomes=scale = +02 ; hell , \
             minecraft:plains\n",
            "CHECKERBOARD_BIOMES = \
             scale=2;nether_wastes,1 \n",
        ] {
            let (fresh, errors, changed) =
                alias_running_board
                    .reload_from_text(text, |_| None);
            assert!(errors.is_empty(),
                    "{text:?}: {errors:?}");
            assert_eq!(fresh.checkerboard_biomes,
                       "scale=2;nether_wastes,plains",
                       "{text:?}");
            assert_eq!(fresh.checkerboard_entry().unwrap(),
                       Some((vec![8, 1], 2)), "{text:?}");
            assert!(!changed.iter()
                        .any(|k| k
                             == CHECKERBOARD_BIOMES_KEY),
                    "{text:?}: {changed:?}");
        }
        let (fresh, errors, changed) = alias_running_board
            .reload_from_text("", |name| match name {
                "VELORS_CHECKERBOARD_BIOMES" =>
                    Some("scale=2;8,1".to_string()),
                _ => None,
            });
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(fresh.checkerboard_biomes,
                   "scale=2;nether_wastes,plains");
        assert!(!changed.iter()
                    .any(|k| k == CHECKERBOARD_BIOMES_KEY),
                "{changed:?}");
        let (fresh, errors, changed) = alias_running_board
            .reload_from_text(
                "checkerboard-biomes=scale=2;banana\n",
                |_| None);
        assert_eq!(errors.len(), 1, "{errors:?}");
        assert!(errors[0].contains("banana"),
                "{errors:?}");
        assert_eq!(fresh.checkerboard_biomes,
                   "scale=2;nether_wastes,plains");
        assert!(!changed.iter()
                    .any(|k| k == CHECKERBOARD_BIOMES_KEY),
                "{changed:?}");
        let (fresh, errors, changed) = alias_running_board
            .reload_from_text(
                "checkerboard-biomes=scale=2;desert,\
                 plains\n", |_| None);
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(fresh.checkerboard_biomes,
                   "scale=2;nether_wastes,plains");
        assert!(changed.iter()
                    .any(|k| k == CHECKERBOARD_BIOMES_KEY),
                "{changed:?}");

        // Duplicate lines: the later line wins in
        // canonical form (named as a duplicate), a
        // bad line beside a valid spelling neither
        // pins nor resets the valid file board, and
        // changed follows the winning canonical
        // board against the running desert board
        // (b above), which stays live either way.
        for (text, want_changed) in [
            ("checkerboard-biomes=scale=2;hell,plains\n\
              checkerboard-biomes=scale=2;8,1\n", true),
            ("checkerboard-biomes=scale=2;hell,plains\n\
              checkerboard-biomes=scale=2;2,1\n", false),
            ("checkerboard-biomes=scale=2;banana\n\
              checkerboard-biomes=scale=2;\
              minecraft:desert,plains\n", false),
            ("checkerboard-biomes=scale=2;hell,plains\n\
              checkerboard-biomes=scale=2;banana\n",
             true),
        ] {
            let (fresh, errors, changed) =
                b.reload_from_text(text, |_| None);
            assert_eq!(errors.len(), 1,
                       "{text:?}: {errors:?}");
            assert_eq!(fresh.checkerboard_biomes,
                       "scale=2;desert,plains",
                       "{text:?}");
            assert_eq!(changed.iter()
                           .any(|k| k
                                == CHECKERBOARD_BIOMES_KEY),
                       want_changed,
                       "{text:?}: {changed:?}");
        }
        let (_, errors, _) = b.reload_from_text(
            "checkerboard-biomes=scale=2;hell,plains\n\
             checkerboard-biomes=scale=2;8,1\n",
            |_| None);
        assert!(errors[0].contains(
            "duplicate property 'checkerboard-biomes'"),
                "{errors:?}");

        // Env shadow is canonical too: a file alias
        // board shadowed by an env id board of the
        // SAME board is no shadow at all (the
        // pending-restart flip is still reported),
        // while an env board equal to the running
        // board names the canonical file board it
        // shadows and wins the comparison.
        let (fresh, errors, changed) = b.reload_from_text(
            "checkerboard-biomes=scale=2;hell,plains\n",
            |name| match name {
                "VELORS_CHECKERBOARD_BIOMES" =>
                    Some("scale=2;8,1".to_string()),
                _ => None,
            });
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(fresh.checkerboard_biomes,
                   "scale=2;desert,plains");
        assert!(changed.iter()
                    .any(|k| k == CHECKERBOARD_BIOMES_KEY),
                "{changed:?}");
        let (fresh, errors, changed) = b.reload_from_text(
            "checkerboard-biomes=scale=2;hell,plains\n",
            |name| match name {
                "VELORS_CHECKERBOARD_BIOMES" =>
                    Some("scale=2;2,1".to_string()),
                _ => None,
            });
        assert_eq!(errors.len(), 1, "{errors:?}");
        assert!(errors[0].contains(
            "checkerboard-biomes=\
             scale=2;nether_wastes,plains in \
             server.properties is shadowed by env \
             VELORS_CHECKERBOARD_BIOMES"), "{errors:?}");
        assert_eq!(fresh.checkerboard_biomes,
                   "scale=2;desert,plains");
        assert!(!changed.iter()
                     .any(|k| k == CHECKERBOARD_BIOMES_KEY),
                "{changed:?}");
    }

    #[test]
    fn checkerboard_biomes_validated_never_silent() {
        // Default empty = no checkerboard selected:
        // value, rendered file, typed entry/source, no
        // parse-only warning, level-type untouched.
        let c = Config::default();
        assert_eq!(CHECKERBOARD_BIOMES_KEY,
                   "checkerboard-biomes");
        assert_eq!(CHECKERBOARD_BIOMES_DEFAULT, "");
        assert_eq!(c.checkerboard_biomes, "");
        assert_eq!(c.value_of("checkerboard-biomes")
                       .as_deref(), Some(""));
        assert_eq!(c.checkerboard_entry().unwrap(), None);
        assert!(c.checkerboard_source().unwrap().is_none());
        assert!(c.parse_only_non_default_keys().is_empty());
        assert!(!c.gen_options().flat && !c.gen_options().void);
        let rendered = c.render_properties();
        assert!(rendered.contains(
            "\ncheckerboard-biomes=\n"), "{rendered}");
        assert!(rendered.contains(
            "Routed by server.rs through the chunk seam"));
        assert!(!rendered.contains(
            "NOT wired to world creation yet"));
        assert!(rendered.contains(
            "never clamped/defaulted/dropped"));
        assert!(RESTART_PROPERTIES
            .contains(&CHECKERBOARD_BIOMES_KEY));
        assert!(!PARSE_ONLY_KEYS
            .contains(&CHECKERBOARD_BIOMES_KEY));
        assert!(!ALL_PARSE_ONLY_KEYS
            .contains(&CHECKERBOARD_BIOMES_KEY));

        // Accepted forms: names/aliases/ids resolved to
        // Bedrock ids, stored canonical bare-name form,
        // board order and repeats preserved; boundary
        // scales 0 and 62 pass.
        let mut b = Config::default();
        for (value, canonical, ids, scale) in [
            ("scale=2;desert,plains",
             "scale=2;desert,plains", vec![2, 1], 2),
            (" scale = 2 ; minecraft:desert , 1 ",
             "scale=2;desert,plains", vec![2, 1], 2),
            ("scale=0;hell,soulsand_valley,hell",
             "scale=0;nether_wastes,soul_sand_valley,\
              nether_wastes",
             vec![8, 178, 8], 0),
            ("scale=62;the_end",
             "scale=62;the_end", vec![9], 62),
            // Mapped alias text canonicalised on store,
            // never stored verbatim, in every spelling
            // flat_from_config accepts.
            ("scale=1;minecraft:hell,:soulsand_valley,8",
             "scale=1;nether_wastes,soul_sand_valley,\
              nether_wastes",
             vec![8, 178, 8], 1),
        ] {
            b.apply("checkerboard-biomes", value).unwrap();
            assert_eq!(b.checkerboard_biomes, canonical,
                       "{value}");
            assert_eq!(b.value_of("checkerboard-biomes")
                           .as_deref(), Some(canonical),
                       "{value}");
            assert_eq!(b.checkerboard_entry().unwrap(),
                       Some((ids.clone(), scale)), "{value}");
            // possible_bedrock_ids dedups in
            // first-occurrence (board) order.
            let mut want: Vec<i32> = Vec::new();
            for id in &ids {
                if !want.contains(id) {
                    want.push(*id);
                }
            }
            assert_eq!(b.checkerboard_source().unwrap()
                           .unwrap().possible_bedrock_ids(),
                       want, "{value}");
        }
        // Non-default is server-routed, so it is NOT
        // named parse-only any more; empty re-selects
        // none.
        assert!(b.parse_only_non_default_keys().is_empty(),
                "{:?}", b.parse_only_non_default_keys());
        b.apply("CHECKERBOARD_BIOMES", "").unwrap();
        assert_eq!(b.checkerboard_entry().unwrap(), None);
        assert!(b.parse_only_non_default_keys().is_empty());
        // Setting it alone never changes level-type.
        b.apply("checkerboard-biomes",
                "scale=2;desert,plains").unwrap();
        assert_eq!(b.world_type, "vanilla");
        assert!(!b.gen_options().flat);

        // Invalid = clear config error naming key +
        // value + typed cause, previous value kept (a
        // silent default board would be visible).
        for (value, cause) in [
            ("desert,plains", "missing explicit scale"),
            ("scale=63;desert",
             "outside the vanilla codec range 0..=62"),
            ("scale=-1;desert",
             "outside the vanilla codec range 0..=62"),
            // Scale reported before the unknown member.
            ("scale=63;banana",
             "outside the vanilla codec range 0..=62"),
            ("scale=two;desert", "is not an integer"),
            ("scale=2;", "empty"),
            ("scale=2;   ", "empty"),
            ("scale=2;banana", "banana"),
            ("scale=2;velors:desert", "velors:desert"),
            ("scale=2;Desert", "Desert"),
            ("scale=2;9999", "9999"),
            ("scale=2;desert,,plains", "empty"),
            ("scale=2;#minecraft:is_overworld",
             "list the checkerboard biomes explicitly"),
            ("2;desert", "must start with scale="),
        ] {
            let err = b.apply("checkerboard-biomes", value)
                .unwrap_err();
            assert!(err.contains("checkerboard-biomes")
                        && err.contains(value.trim())
                        && err.contains(cause)
                        && err.contains(
                            "instead of silently using a \
                             default checkerboard"),
                    "{value:?}: {err}");
            assert_eq!(b.checkerboard_biomes,
                       "scale=2;desert,plains", "{value:?}");
            assert_eq!(b.checkerboard_entry().unwrap(),
                       Some((vec![2, 1], 2)), "{value:?}");
        }
        // Same through properties text and env: error
        // named, previous value kept; valid env applies.
        let errors = b.apply_properties_text(
            "checkerboard-biomes=scale=63;desert\n");
        assert_eq!(errors.len(), 1, "{errors:?}");
        assert!(errors[0].contains("checkerboard-biomes")
                    && errors[0].contains("scale=63"),
                "{errors:?}");
        assert_eq!(b.checkerboard_biomes,
                   "scale=2;desert,plains");
        let mut e = Config::default();
        let errors = e.apply_env_from(|name| {
            (name == "VELORS_CHECKERBOARD_BIOMES")
                .then(|| "scale=3;minecraft:desert,2"
                    .to_string())
        });
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(e.checkerboard_biomes,
                   "scale=3;desert,desert");
        let errors = e.apply_env_from(|name| {
            (name == "VELORS_CHECKERBOARD_BIOMES")
                .then(|| "scale=2;banana".to_string())
        });
        assert_eq!(errors.len(), 1, "{errors:?}");
        assert!(errors[0]
                    .contains("VELORS_CHECKERBOARD_BIOMES")
                    && errors[0]
                        .contains("checkerboard-biomes"),
                "{errors:?}");
        assert_eq!(e.checkerboard_biomes,
                   "scale=3;desert,desert");

        // Invalid direct field write: getters error,
        // value_of/render preserve it (never empty), so
        // the rendered file re-parses with the error
        // named; a valid non-canonical write renders
        // canonical.
        let mut d = Config::default();
        d.checkerboard_biomes = " scale=99;desert ".into();
        assert!(d.checkerboard_entry().is_err());
        assert!(d.checkerboard_source().is_err());
        assert_eq!(d.value_of("checkerboard-biomes")
                       .as_deref(),
                   Some("scale=99;desert"));
        assert!(d.render_properties().contains(
            "\ncheckerboard-biomes=scale=99;desert\n"));
        d.checkerboard_biomes =
            "scale=2;minecraft:desert,1".into();
        assert_eq!(d.value_of("checkerboard-biomes")
                       .as_deref(),
                   Some("scale=2;desert,plains"));

        // Restart-only reload: a valid flip is reported
        // changed but the running value stays live; an
        // invalid line errors and pins the running
        // value.
        let live = Config::default();
        let (fresh, errors, changed) = live.reload_from_text(
            "checkerboard-biomes=scale=2;desert,plains\n",
            |_| None);
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(fresh.checkerboard_biomes, "");
        assert!(changed.iter()
                    .any(|k| k == CHECKERBOARD_BIOMES_KEY),
                "{changed:?}");
        let mut live_board = Config::default();
        live_board.apply("checkerboard-biomes",
                         "scale=2;desert,plains").unwrap();
        let (fresh, errors, changed) =
            live_board.reload_from_text(
                "checkerboard-biomes=scale=2;banana\n",
                |_| None);
        assert_eq!(errors.len(), 1, "{errors:?}");
        assert!(errors[0].contains("checkerboard-biomes")
                    && errors[0].contains("banana"),
                "{errors:?}");
        assert_eq!(fresh.checkerboard_biomes,
                   "scale=2;desert,plains");
        assert!(!changed.iter()
                     .any(|k| k == CHECKERBOARD_BIOMES_KEY),
                "{changed:?}");
        // Reload store canonicalises mapped alias text
        // from a direct field write instead of copying
        // it verbatim into the live config; an invalid
        // direct write is preserved trimmed so the
        // typed getters still error naming it (never
        // silently reset to no checkerboard).
        let mut alias_live = Config::default();
        alias_live.checkerboard_biomes =
            " scale=1;minecraft:hell,:soulsand_valley "
                .into();
        let (fresh, errors, _) = alias_live
            .reload_from_text("", |_| None);
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(fresh.checkerboard_biomes,
                   "scale=1;nether_wastes,\
                    soul_sand_valley");
        assert_eq!(fresh.checkerboard_entry().unwrap(),
                   Some((vec![8, 178], 1)));
        let mut invalid_live = Config::default();
        invalid_live.checkerboard_biomes =
            " scale=99;hell ".into();
        let (fresh, _, _) = invalid_live
            .reload_from_text("", |_| None);
        assert_eq!(fresh.checkerboard_biomes,
                   "scale=99;hell");
        let err = fresh.checkerboard_entry()
            .unwrap_err();
        assert!(err.contains("checkerboard-biomes")
                    && err.contains("scale=99;hell")
                    && err.contains(
                        "outside the vanilla codec \
                         range 0..=62"),
                "{err}");
        assert!(fresh.checkerboard_source().is_err());

        // Explicit-scale grammar edges: the scale
        // prefix is literal and required -- no bare
        // board, no missing/empty/float/doubled scale,
        // no capitalised keyword, no second ';'
        // smuggling a member, no negative id or
        // upper-case namespace. Every refusal names
        // key + value + cause, keeps the previous
        // board, and never substitutes a default.
        let mut pin = Config::default();
        pin.apply("checkerboard-biomes",
                  "scale=2;desert,plains").unwrap();
        for (value, cause) in [
            ("scale=2", "missing explicit scale"),
            (";desert", "must start with scale="),
            ("Scale=2;desert", "must start with scale="),
            ("scale=;desert", "is not an integer"),
            ("scale==2;desert", "is not an integer"),
            ("scale=2.0;desert", "is not an integer"),
            ("scale=2;desert;plains", "desert;plains"),
            ("scale=2;-1", "-1"),
            ("scale=2;MINECRAFT:desert",
             "MINECRAFT:desert"),
        ] {
            let err = pin.apply("checkerboard-biomes",
                                value).unwrap_err();
            assert!(err.contains("checkerboard-biomes")
                        && err.contains(value)
                        && err.contains(cause)
                        && err.contains(
                            "instead of silently using a \
                             default checkerboard"),
                    "{value:?}: {err}");
            assert_eq!(pin.checkerboard_biomes,
                       "scale=2;desert,plains", "{value:?}");
            assert_eq!(pin.checkerboard_entry().unwrap(),
                       Some((vec![2, 1], 2)), "{value:?}");
        }
        // Canonical restart equivalence: a file
        // spelling that canonicalises to the running
        // board (signed/leading-zero explicit scale,
        // namespaced name, decimal id) is not a
        // pending-restart change; a real scale-only,
        // member-id or board-order flip is reported
        // changed, but the running board stays live
        // until restart either way.
        let (fresh, errors, changed) =
            pin.reload_from_text(
                "checkerboard-biomes=scale = +02 ; \
                 minecraft:desert , 1\n", |_| None);
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(fresh.checkerboard_biomes,
                   "scale=2;desert,plains");
        assert!(!changed.iter()
                     .any(|k| k == CHECKERBOARD_BIOMES_KEY),
                "{changed:?}");
        for text in [
            "checkerboard-biomes=scale=3;desert,plains\n",
            "checkerboard-biomes=scale=2;desert,8\n",
            "checkerboard-biomes=scale=2;plains,desert\n",
        ] {
            let (fresh, errors, changed) =
                pin.reload_from_text(text, |_| None);
            assert!(errors.is_empty(), "{text}: {errors:?}");
            assert_eq!(fresh.checkerboard_biomes,
                       "scale=2;desert,plains", "{text}");
            assert_eq!(fresh.checkerboard_entry().unwrap(),
                       Some((vec![2, 1], 2)), "{text}");
            assert!(changed.iter()
                        .any(|k| k
                             == CHECKERBOARD_BIOMES_KEY),
                    "{text}: {changed:?}");
        }

        // Scale grammar edges, canonical form: signed
        // zero, signed/zero-padded boundary scales, tab
        // spacing and arbitrarily many leading zeros
        // (no overflow: the value still fits) all store
        // the one canonical scale; nothing is clamped
        // or defaulted to 2.
        for (value, canonical, scale) in [
            ("scale=-0;desert", "scale=0;desert", 0),
            ("scale=+00;desert", "scale=0;desert", 0),
            ("\tscale\t=\t+062\t;\tdesert\t",
             "scale=62;desert", 62),
            ("scale=00000000000000000000000000000062;desert",
             "scale=62;desert", 62),
        ] {
            let mut a = Config::default();
            a.apply("checkerboard-biomes", value).unwrap();
            assert_eq!(a.checkerboard_biomes, canonical,
                       "{value:?}");
            assert_eq!(a.checkerboard_entry().unwrap(),
                       Some((vec![2], scale)), "{value:?}");
        }

        // Scale grammar edges, refusals: the keyword is
        // glued/literal (no scale2/scales/scale<space>2/
        // scale:=), the integer is one optional sign
        // glued to ASCII digits (no split sign, doubled
        // sign, underscore/hex/exponent/non-ASCII
        // digit, blank), a doubled ';' is an unknown
        // member, and i32-boundary scales split by
        // cause: fitting values get the validator's
        // range refusal, overflowing digit strings the
        // typed InvalidCheckerboardScale wording (scale
        // still reported before an unknown member).
        // Every refusal keeps the previous board.
        for (value, cause) in [
            ("scale2=2;desert", "must start with scale="),
            ("scales=2;desert", "must start with scale="),
            ("scale 2;desert", "must start with scale="),
            ("scale:=2;desert", "must start with scale="),
            ("scale=+ 2;desert", "is not an integer"),
            ("scale=- 0;desert", "is not an integer"),
            ("scale=++2;desert", "is not an integer"),
            ("scale=+-2;desert", "is not an integer"),
            ("scale=2_0;desert", "is not an integer"),
            ("scale=0x2;desert", "is not an integer"),
            ("scale=2e0;desert", "is not an integer"),
            ("scale=\u{662};desert",
             "is not an integer"),
            ("scale=  ;desert", "is not an integer"),
            ("scale=2;;desert", ";;desert"),
            ("scale=2147483647;desert",
             "outside the vanilla codec range 0..=62"),
            ("scale=-2147483648;desert",
             "outside the vanilla codec range 0..=62"),
            ("scale=+2147483648;desert",
             "InvalidCheckerboardScale"),
            ("scale=99999999999999999999999999;desert",
             "InvalidCheckerboardScale"),
            ("scale=-99999999999999999999999999;banana",
             "InvalidCheckerboardScale"),
        ] {
            let err = pin.apply("checkerboard-biomes",
                                value).unwrap_err();
            assert!(err.contains("checkerboard-biomes")
                        && err.contains(value.trim())
                        && err.contains(cause)
                        && err.contains(
                            "instead of silently using a \
                             default checkerboard"),
                    "{value:?}: {err}");
            assert_eq!(pin.checkerboard_biomes,
                       "scale=2;desert,plains", "{value:?}");
            assert_eq!(pin.checkerboard_entry().unwrap(),
                       Some((vec![2, 1], 2)), "{value:?}");
        }

        // Canonical restart equivalence at the scale
        // boundaries: a file spelling canonicalising to
        // the running board (signed zero, tab spacing,
        // member id, signed/zero-padded 62) is not a
        // pending-restart change, and neither is the
        // canonical file line against a non-canonical
        // direct write of the running board.
        for (running, text) in [
            ("scale=0;desert",
             "checkerboard-biomes=scale=-0;desert\n"),
            ("scale=0;desert",
             "checkerboard-biomes=\tscale\t=\t+00\t;\
              \t2\n"),
            ("scale=62;desert",
             "checkerboard-biomes=scale=+062;minecraft:desert\n"),
            ("scale=62;desert",
             "checkerboard-biomes=scale=00000000000000000000000000000062;desert\n"),
        ] {
            let mut live = Config::default();
            live.apply("checkerboard-biomes", running)
                .unwrap();
            let (fresh, errors, changed) =
                live.reload_from_text(text, |_| None);
            assert!(errors.is_empty(), "{text:?}: {errors:?}");
            assert_eq!(fresh.checkerboard_biomes, running,
                       "{text:?}");
            assert!(!changed.iter()
                         .any(|k| k
                              == CHECKERBOARD_BIOMES_KEY),
                    "{text:?}: {changed:?}");
        }
        let mut direct = Config::default();
        direct.checkerboard_biomes =
            " scale = +02 ; minecraft:desert , 1 ".into();
        let (fresh, errors, changed) =
            direct.reload_from_text(
                "checkerboard-biomes=scale=2;desert,\
                 plains\n", |_| None);
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(fresh.checkerboard_biomes,
                   "scale=2;desert,plains");
        assert!(!changed.iter()
                     .any(|k| k == CHECKERBOARD_BIOMES_KEY),
                "{changed:?}");

        // A real boundary flip (62 -> 0) is reported
        // changed with the running board kept live; an
        // invalid scale line (just past the boundary,
        // overflowing, non-integer) errors, keeps the
        // running board and is not reported changed.
        let mut live62 = Config::default();
        live62.apply("checkerboard-biomes",
                     "scale=62;desert").unwrap();
        let (fresh, errors, changed) =
            live62.reload_from_text(
                "checkerboard-biomes=scale=-0;desert\n",
                |_| None);
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(fresh.checkerboard_biomes,
                   "scale=62;desert");
        assert_eq!(fresh.checkerboard_entry().unwrap(),
                   Some((vec![2], 62)));
        assert!(changed.iter()
                    .any(|k| k == CHECKERBOARD_BIOMES_KEY),
                "{changed:?}");
        for text in [
            "checkerboard-biomes=scale=63;desert\n",
            "checkerboard-biomes=scale=+2147483648;desert\n",
            "checkerboard-biomes=scale=two;desert\n",
        ] {
            let (fresh, errors, changed) =
                live62.reload_from_text(text, |_| None);
            assert_eq!(errors.len(), 1, "{text}: {errors:?}");
            assert!(errors[0].contains("checkerboard-biomes"),
                    "{text}: {errors:?}");
            assert_eq!(fresh.checkerboard_biomes,
                       "scale=62;desert", "{text}");
            assert_eq!(fresh.checkerboard_entry().unwrap(),
                       Some((vec![2], 62)), "{text}");
            assert!(!changed.iter()
                         .any(|k| k
                              == CHECKERBOARD_BIOMES_KEY),
                    "{text}: {changed:?}");
        }
    }

    #[test]
    fn checkerboard_server_routed_not_parse_only_pinned() {
        // Regression pin: server.rs now routes
        // Config::checkerboard_source through its
        // production chunk seam (per-chunk rebuild,
        // worldgen checkerboard seam, error
        // fail-closed), so the key is OUT of both
        // parse-only lists and a non-default value is
        // not named parse-only at startup/reload.
        // Restart-only is preserved: /reload still
        // pins the running value.
        assert_eq!(PARSE_ONLY_KEYS.iter()
            .filter(|k| **k == CHECKERBOARD_BIOMES_KEY)
            .count(), 0);
        assert_eq!(ALL_PARSE_ONLY_KEYS.iter()
            .filter(|k| **k == CHECKERBOARD_BIOMES_KEY)
            .count(), 0);
        assert!(RESTART_PROPERTIES
            .contains(&CHECKERBOARD_BIOMES_KEY));
        assert_eq!(PARSE_ONLY_KEYS.len(), 22);
        assert_eq!(ALL_PARSE_ONLY_KEYS.len(), 27);
        let mut c = Config::default();
        assert!(!c.parse_only_non_default_keys()
            .contains(&CHECKERBOARD_BIOMES_KEY));
        c.apply(CHECKERBOARD_BIOMES_KEY,
                "scale=2;desert,plains").unwrap();
        assert!(c.parse_only_non_default_keys().is_empty(),
                "{:?}", c.parse_only_non_default_keys());
        let (fresh, errors, changed) = c.reload_from_text(
            "checkerboard-biomes=\n", |_| None);
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(fresh.checkerboard_biomes,
                   "scale=2;desert,plains");
        assert!(changed.iter()
                    .any(|k| k == CHECKERBOARD_BIOMES_KEY),
                "{changed:?}");
    }

    #[test]
    fn biome_source_encode_canonical_render_save_path() {
        // Encode is the canonical config form, via the
        // live48 validator only (encode_definition is
        // pub(crate) production in live48 but has no
        // production caller -- only that file's tests
        // call it -- and its Velors JSON document is
        // not this config grammar, so it is not wired
        // into render; no JSON codec duplicated here):
        // alias/id spellings encode
        // to the bare name, and the rendered
        // server.properties line (the ensure_layout
        // save path) carries exactly the encoded value.
        let mut c = Config::default();
        assert_eq!(c.encoded_flat_biome().unwrap(),
                   "plains");
        assert_eq!(c.encoded_checkerboard_biomes()
                       .unwrap(), "");
        c.flat_biome = " minecraft:hell ".into();
        assert_eq!(c.encoded_flat_biome().unwrap(),
                   "nether_wastes");
        assert_eq!(c.value_of("flat-biome").as_deref(),
                   Some("nether_wastes"));
        assert!(c.render_properties().contains(
            "\nflat-biome=nether_wastes\n"));
        c.flat_biome = "2".into();
        assert_eq!(c.encoded_flat_biome().unwrap(),
                   "desert");

        // Checkerboard: order and repeats preserved
        // (not the deduped possible_* reports), aliases
        // and ids canonicalised, render == encode, and
        // encode is idempotent through apply.
        c.checkerboard_biomes =
            " scale=0;hell,1,hell ".into();
        let encoded =
            c.encoded_checkerboard_biomes().unwrap();
        assert_eq!(encoded,
                   "scale=0;nether_wastes,plains,\
                    nether_wastes");
        assert_eq!(c.value_of("checkerboard-biomes")
                       .as_deref(),
                   Some(encoded.as_str()));
        assert!(c.render_properties().contains(&format!(
            "\ncheckerboard-biomes={encoded}\n")));
        let mut fresh = Config::default();
        fresh.apply("checkerboard-biomes", &encoded)
            .unwrap();
        assert_eq!(fresh.encoded_checkerboard_biomes()
                       .unwrap(), encoded);
        fresh.apply("flat-biome",
                    &c.encoded_flat_biome().unwrap())
            .unwrap();
        assert_eq!(fresh.encoded_flat_biome().unwrap(),
                   "desert");

        // Invalid direct writes: encode errors naming
        // key + value + the validator's typed cause
        // (never a substitute), while render preserves
        // the value verbatim so re-parsing names it.
        let mut d = Config::default();
        d.flat_biome = " banana ".into();
        let err = d.encoded_flat_biome().unwrap_err();
        assert!(err.contains("flat-biome")
                    && err.contains("banana")
                    && err.contains(
                        "instead of silently using plains"),
                "{err}");
        assert!(d.render_properties()
                    .contains("\nflat-biome=banana\n"));
        d.checkerboard_biomes = "scale=63;desert".into();
        let err = d.encoded_checkerboard_biomes()
            .unwrap_err();
        assert!(err.contains("checkerboard-biomes")
                    && err.contains("scale=63;desert")
                    && err.contains(
                        "outside the vanilla codec \
                         range 0..=62"),
                "{err}");
        assert!(d.render_properties().contains(
            "\ncheckerboard-biomes=scale=63;desert\n"));
        let errors = d.apply_properties_text(
            "checkerboard-biomes=scale=63;desert\n");
        assert_eq!(errors.len(), 1, "{errors:?}");

        // Canonical render pins: every accepted direct-
        // write spelling renders the one canonical line
        // (value_of == encoded == rendered), plains
        // spellings render the semantic default, and
        // checkerboard spacing/aliases/ids/repeats
        // canonicalise without losing board order.
        for (value, canonical) in [
            ("minecraft:desert", "desert"),
            (":desert", "desert"),
            (" 2 ", "desert"),
            ("hell", "nether_wastes"),
            ("minecraft:soulsand_valley",
             "soul_sand_valley"),
            ("minecraft:plains", "plains"),
            ("1", "plains"),
        ] {
            let mut r = Config::default();
            r.flat_biome = value.into();
            assert_eq!(r.encoded_flat_biome().unwrap(),
                       canonical, "{value}");
            assert_eq!(r.value_of("flat-biome").as_deref(),
                       Some(canonical), "{value}");
            assert!(r.render_properties().contains(
                &format!("\nflat-biome={canonical}\n")),
                "{value}");
        }
        for (value, canonical) in [
            (" scale = 2 ; minecraft:desert , 1 ",
             "scale=2;desert,plains"),
            ("scale=0;hell,1,hell",
             "scale=0;nether_wastes,plains,nether_wastes"),
            ("scale=62;:soulsand_valley,178",
             "scale=62;soul_sand_valley,soul_sand_valley"),
            ("  ", ""),
        ] {
            let mut r = Config::default();
            r.checkerboard_biomes = value.into();
            assert_eq!(
                r.encoded_checkerboard_biomes().unwrap(),
                canonical, "{value}");
            assert_eq!(r.value_of("checkerboard-biomes")
                           .as_deref(),
                       Some(canonical), "{value}");
            assert!(r.render_properties().contains(
                &format!(
                    "\ncheckerboard-biomes={canonical}\n")),
                "{value}");
        }
        // Repeats through distinct spellings: signed /
        // leading-zero scale and member ids plus alias
        // and namespaced repeats canonicalise slot for
        // slot (never deduped), encode/render are
        // repeat-stable, each key renders exactly one
        // line, and re-applying the encoded form twice
        // keeps every weighted slot.
        let mut s = Config::default();
        s.flat_biome = " +02 ".into();
        s.checkerboard_biomes =
            " scale = +02 ; desert , 2 , \
             minecraft:desert , hell , 8 "
                .into();
        assert_eq!(s.encoded_flat_biome().unwrap(),
                   "desert");
        let board = s.encoded_checkerboard_biomes()
            .unwrap();
        assert_eq!(board,
                   "scale=2;desert,desert,desert,\
                    nether_wastes,nether_wastes");
        assert_eq!(s.encoded_checkerboard_biomes()
                       .unwrap(), board);
        assert_eq!(s.checkerboard_entry().unwrap(),
                   Some((vec![2, 2, 2, 8, 8], 2)));
        let rendered = s.render_properties();
        assert_eq!(s.render_properties(), rendered);
        for key in ["flat-biome", "checkerboard-biomes"] {
            assert_eq!(rendered.lines()
                           .filter(|line| line
                               .starts_with(&format!(
                                   "{key}=")))
                           .count(),
                       1, "{key} rendered once");
        }
        assert!(rendered.contains(&format!(
            "\ncheckerboard-biomes={board}\n")));
        let mut reapplied = Config::default();
        for _ in 0..2 {
            reapplied.apply(
                "checkerboard-biomes", &board).unwrap();
            assert_eq!(reapplied
                           .encoded_checkerboard_biomes()
                           .unwrap(), board);
            assert_eq!(reapplied.checkerboard_entry()
                           .unwrap(),
                       Some((vec![2, 2, 2, 8, 8], 2)));
        }

        // Actual save path: ensure_layout writes exactly
        // render_properties() (canonical lines, repeats
        // intact), the saved file re-parses clean into
        // the same encoded values, and a repeat save
        // never overwrites the existing file even after
        // the in-memory values change.
        let dir = std::env::temp_dir().join(format!(
            "velors-encoded-biome-save-{}",
            std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        s.data_dir = dir.clone();
        let report = ensure_layout(&s).unwrap();
        assert!(report.properties_created);
        let saved = std::fs::read_to_string(
            dir.join("server.properties")).unwrap();
        assert_eq!(saved, rendered);
        let mut loaded = Config::default();
        assert!(loaded.apply_properties_text(&saved)
                    .is_empty());
        assert_eq!(loaded.encoded_flat_biome().unwrap(),
                   "desert");
        assert_eq!(loaded.encoded_checkerboard_biomes()
                       .unwrap(), board);
        assert_eq!(loaded.checkerboard_entry().unwrap(),
                   Some((vec![2, 2, 2, 8, 8], 2)));
        s.flat_biome = "plains".into();
        s.checkerboard_biomes = String::new();
        let report = ensure_layout(&s).unwrap();
        assert!(!report.properties_created);
        assert_eq!(std::fs::read_to_string(
            dir.join("server.properties")).unwrap(),
                   saved);
        let _ = std::fs::remove_dir_all(&dir);
        // Second-generation canonical render repeats
        // byte-for-byte: re-rendering the re-parsed
        // saved file neither re-canonicalises a value
        // nor drops a weighted checkerboard repeat.
        assert_eq!(loaded.render_properties(), saved);
        assert_eq!(loaded.render_properties(),
                   loaded.render_properties());

        // Save/reload byte-exact: the saved bytes are
        // the rendered bytes (canonical flat line, one
        // checkerboard line carrying every repeat),
        // and reloading those exact bytes is a no-op
        // for both restart-only keys -- no errors, no
        // pending-restart change, repeats intact, and
        // the reloaded config re-renders the saved
        // bytes exactly.
        assert_eq!(saved.as_bytes(), rendered.as_bytes());
        assert!(saved.lines().any(|line|
            line == "flat-biome=desert"));
        assert!(saved.lines().any(|line| line ==
            "checkerboard-biomes=scale=2;desert,\
             desert,desert,nether_wastes,\
             nether_wastes"));
        let (reloaded, errors, changed) =
            loaded.reload_from_text(&saved, |_| None);
        assert!(errors.is_empty(), "{errors:?}");
        for key in ["flat-biome", "checkerboard-biomes"] {
            assert!(!changed.iter().any(|k| k == key),
                    "{key}: {changed:?}");
        }
        assert_eq!(reloaded.flat_biome, "desert");
        assert_eq!(reloaded.checkerboard_biomes, board);
        assert_eq!(reloaded.checkerboard_entry().unwrap(),
                   Some((vec![2, 2, 2, 8, 8], 2)));
        assert_eq!(reloaded.render_properties().as_bytes(),
                   saved.as_bytes());
        // Alias spellings on reload: a flat alias for
        // the running biome and alias/id repeats
        // canonicalising to the running board are not
        // pending-restart changes; a flat alias for a
        // different biome is reported changed while
        // the running flat value and every board
        // repeat stay live.
        let (fresh, errors, changed) =
            loaded.reload_from_text(
                "flat-biome=minecraft:desert\n\
                 checkerboard-biomes=scale=+02;desert,2,\
                 minecraft:desert,hell,8\n", |_| None);
        assert!(errors.is_empty(), "{errors:?}");
        for key in ["flat-biome", "checkerboard-biomes"] {
            assert!(!changed.iter().any(|k| k == key),
                    "{key}: {changed:?}");
        }
        assert_eq!(fresh.flat_biome, "desert");
        assert_eq!(fresh.checkerboard_biomes, board);
        let (fresh, errors, changed) =
            loaded.reload_from_text(
                "flat-biome=minecraft:hell\n\
                 checkerboard-biomes=scale=2;2,desert,\
                 :desert,8,hell\n", |_| None);
        assert!(errors.is_empty(), "{errors:?}");
        assert!(changed.iter().any(|k| k == "flat-biome"),
                "{changed:?}");
        assert!(!changed.iter()
                     .any(|k| k == "checkerboard-biomes"),
                "{changed:?}");
        assert_eq!(fresh.flat_biome, "desert");
        assert_eq!(fresh.checkerboard_biomes, board);
        assert_eq!(fresh.checkerboard_entry().unwrap(),
                   Some((vec![2, 2, 2, 8, 8], 2)));

        // Invalid save path: ensure_layout preserves
        // both invalid direct writes verbatim (never
        // plains / a clamped or default board), the
        // saved file re-parses with exactly the two
        // typed causes named, and a repeat save after
        // fixing the in-memory values never overwrites
        // the operator's file.
        let bad_dir = std::env::temp_dir().join(format!(
            "velors-encoded-biome-bad-save-{}",
            std::process::id()));
        let _ = std::fs::remove_dir_all(&bad_dir);
        let mut bad = Config::default();
        bad.data_dir = bad_dir.clone();
        bad.flat_biome = " banana ".into();
        bad.checkerboard_biomes =
            "scale=63;desert,desert".into();
        let bad_rendered = bad.render_properties();
        let report = ensure_layout(&bad).unwrap();
        assert!(report.properties_created);
        let bad_saved = std::fs::read_to_string(
            bad_dir.join("server.properties")).unwrap();
        assert_eq!(bad_saved, bad_rendered);
        assert!(bad_saved.contains(
            "\nflat-biome=banana\n"));
        assert!(bad_saved.contains(
            "\ncheckerboard-biomes=\
             scale=63;desert,desert\n"));
        let mut bad_loaded = Config::default();
        let errors =
            bad_loaded.apply_properties_text(&bad_saved);
        assert_eq!(errors.len(), 2, "{errors:?}");
        assert!(errors[0].contains("flat-biome")
                    && errors[0].contains("banana")
                    && errors[0].contains(
                        "UnknownJavaBiome"),
                "{errors:?}");
        assert!(errors[1].contains("checkerboard-biomes")
                    && errors[1].contains(
                        "scale=63;desert,desert")
                    && errors[1].contains(
                        "InvalidCheckerboardScale"),
                "{errors:?}");
        bad.flat_biome = "desert".into();
        bad.checkerboard_biomes = String::new();
        let report = ensure_layout(&bad).unwrap();
        assert!(!report.properties_created);
        assert_eq!(std::fs::read_to_string(
            bad_dir.join("server.properties")).unwrap(),
                   bad_saved);
        let _ = std::fs::remove_dir_all(&bad_dir);

        // Typed encode errors, repeat-stable: every
        // refusal names key + preserved value + the
        // validator's variant/cause and the
        // no-substitute rule; value_of/render preserve
        // the trimmed invalid value (never plains /
        // empty / a clamped board) so re-parsing the
        // rendered line names the same typed cause.
        // Scale outranks member defects, and a numeric
        // scale beyond i32 is the range refusal, not
        // "not an integer".
        for (value, cause) in [
            ("", "UnknownJavaBiome"),
            (" Plains ", "UnknownJavaBiome"),
            ("foo:desert", "UnknownJavaBiome"),
            ("9999", "UnknownBedrockBiomeId"),
            ("2147483648", "UnknownJavaBiome"),
        ] {
            let mut r = Config::default();
            r.flat_biome = value.into();
            let err = r.encoded_flat_biome().unwrap_err();
            assert_eq!(r.encoded_flat_biome().unwrap_err(),
                       err, "{value}");
            assert!(err.contains("flat-biome")
                        && err.contains(cause)
                        && err.contains(
                            "instead of silently using \
                             plains"),
                    "{value}: {err}");
            assert_eq!(r.value_of("flat-biome").as_deref(),
                       Some(value.trim()), "{value}");
            assert!(r.render_properties().contains(
                &format!("\nflat-biome={}\n",
                         value.trim())), "{value}");
            let mut fresh = Config::default();
            let errors = fresh.apply_properties_text(
                &format!("flat-biome={}\n", value.trim()));
            assert_eq!(errors.len(), 1,
                       "{value}: {errors:?}");
            assert!(errors[0].contains(cause),
                    "{value}: {errors:?}");
        }
        for (value, cause) in [
            ("desert,plains",
             "missing explicit scale"),
            ("scale=two;desert", "is not an integer"),
            ("scale=2147483648;desert",
             "InvalidCheckerboardScale"),
            ("scale=-2147483649;banana",
             "InvalidCheckerboardScale"),
            ("scale=-1;banana",
             "InvalidCheckerboardScale"),
            ("scale=63;",
             "InvalidCheckerboardScale"),
            ("scale=2;", "EmptyBiomes"),
            ("scale=2;desert,,plains",
             "empty member"),
            ("scale=2;desert,", "empty member"),
            ("scale=2;#minecraft:is_overworld",
             "is not registered"),
            ("scale=2;banana", "UnknownJavaBiome"),
            ("scale=2;9999",
             "UnknownBedrockBiomeId"),
            ("scale=2;2147483648",
             "UnknownJavaBiome"),
        ] {
            let mut r = Config::default();
            r.checkerboard_biomes = value.into();
            let err = r.encoded_checkerboard_biomes()
                .unwrap_err();
            assert_eq!(r.encoded_checkerboard_biomes()
                           .unwrap_err(),
                       err, "{value}");
            assert!(err.contains("checkerboard-biomes")
                        && err.contains(value)
                        && err.contains(cause)
                        && err.contains(
                            "instead of silently using a \
                             default checkerboard"),
                    "{value}: {err}");
            if value.starts_with("scale=2147483648")
                || value.starts_with("scale=-2147483649")
            {
                assert!(!err.contains("is not an integer"),
                        "{value}: {err}");
                assert!(err.contains(
                    "outside the vanilla codec range \
                     0..=62"), "{value}: {err}");
            }
            assert_eq!(r.value_of("checkerboard-biomes")
                           .as_deref(),
                       Some(value), "{value}");
            assert!(r.render_properties().contains(
                &format!("\ncheckerboard-biomes={value}\n")),
                    "{value}");
            let mut fresh = Config::default();
            let errors = fresh.apply_properties_text(
                &format!("checkerboard-biomes={value}\n"));
            assert_eq!(errors.len(), 1,
                       "{value}: {errors:?}");
            assert!(errors[0].contains(cause),
                    "{value}: {errors:?}");
        }

        // A control-bearing invalid direct write cannot
        // inject a second rendered/save line: render
        // strips controls, so each key still renders
        // exactly once and the injected key never
        // appears as its own line.
        let mut inj = Config::default();
        inj.flat_biome =
            "banana\ncheckerboard-biomes=scale=0;desert"
                .into();
        inj.checkerboard_biomes =
            "scale=99;desert\nflat-biome=desert".into();
        assert!(inj.encoded_flat_biome().is_err());
        assert!(inj.encoded_checkerboard_biomes()
                    .is_err());
        let rendered = inj.render_properties();
        for key in ["flat-biome", "checkerboard-biomes"] {
            assert_eq!(rendered.lines()
                           .filter(|line| line.starts_with(
                               &format!("{key}=")))
                           .count(),
                       1, "{key} injected a line");
        }
        assert!(!rendered.lines().any(|line|
            line == "checkerboard-biomes=scale=0;desert"
            || line == "flat-biome=desert"));

        // Rendered operator comments must claim the
        // server routing, never parse-only/not-wired.
        for key in [FLAT_BIOME_KEY, CHECKERBOARD_BIOMES_KEY] {
            let comment = PROPERTIES.iter()
                .find(|(_, k, _)| *k == key).unwrap().2;
            assert!(comment.contains("Routed by server.rs"),
                    "{key}: {comment}");
            let lower = comment.to_ascii_lowercase();
            for stale in ["parse-only", "not wired",
                          "not enforced", "stored/typed only"] {
                assert!(!lower.contains(stale),
                        "{key} stale claim {stale}: {comment}");
            }
        }

        // Encode-truth pin: the properties encode here
        // must never emit JSON. A Velors JSON definition
        // document IS accepted as a value (definition
        // path in live48::biome_source) and canonicalised
        // to the properties form on apply/render.
        let mut j = Config::default();
        j.flat_biome = "desert".into();
        j.checkerboard_biomes =
            "scale=2;desert,plains".into();
        for encoded in [
            j.encoded_flat_biome().unwrap(),
            j.encoded_checkerboard_biomes().unwrap(),
        ] {
            assert!(
                !encoded.contains(['{', '}', '"']),
                "properties encode emitted JSON: \
                 {encoded}");
        }
        let rendered = j.render_properties();
        assert!(rendered.contains(
            "\nflat-biome=desert\n"));
        assert!(rendered.contains(
            "\ncheckerboard-biomes=\
             scale=2;desert,plains\n"));
        for (key, json, canonical) in [
            ("flat-biome",
             "{\"type\":\"minecraft:fixed\",\
              \"biome\":\"minecraft:desert\"}",
             "desert"),
            ("checkerboard-biomes",
             "{\"type\":\"minecraft:checkerboard\",\
              \"scale\":2,\"biomes\":[\
              \"minecraft:desert\",\
              \"minecraft:plains\"]}",
             "scale=2;desert,plains"),
        ] {
            let mut fresh = Config::default();
            fresh.apply(key, json).unwrap();
            let errors = fresh.apply_properties_text(
                &format!("{key}={json}\n"));
            assert_eq!(errors.len(), 0,
                       "{key}: {errors:?}");
            assert!(fresh.render_properties().contains(
                &format!("\n{key}={canonical}\n")));
        }
        // Direct writes of an incomplete JSON form still
        // error on encode, never render as JSON.
        j.flat_biome =
            "{\"type\":\"minecraft:fixed\"}".into();
        assert!(j.encoded_flat_biome().is_err());
        j.checkerboard_biomes =
            "{\"type\":\"minecraft:checkerboard\"}"
                .into();
        assert!(j.encoded_checkerboard_biomes()
                    .is_err());

        // Typed round-trip pin: encoded -> rendered ->
        // saved (ensure_layout) -> re-parsed values
        // must feed the typed server getters exactly
        // (flat id/source; checkerboard entry with
        // order/repeats intact and source deduped in
        // board order), and an invalid pair preserved
        // verbatim by render must error from every
        // typed getter, never plains/a default board.
        let typed_dir = std::env::temp_dir().join(format!(
            "velors-encoded-biome-typed-save-{}",
            std::process::id()));
        let _ = std::fs::remove_dir_all(&typed_dir);
        let mut t = Config::default();
        t.data_dir = typed_dir.clone();
        t.flat_biome = " minecraft:hell ".into();
        t.checkerboard_biomes =
            " scale = +02 ; hell , 2 , minecraft:hell "
                .into();
        assert_eq!(t.encoded_flat_biome().unwrap(),
                   "nether_wastes");
        assert_eq!(t.encoded_checkerboard_biomes()
                       .unwrap(),
                   "scale=2;nether_wastes,desert,\
                    nether_wastes");
        let typed_rendered = t.render_properties();
        assert!(typed_rendered.contains(
            "\nflat-biome=nether_wastes\n"));
        assert!(typed_rendered.contains(
            "\ncheckerboard-biomes=scale=2;\
             nether_wastes,desert,nether_wastes\n"));
        assert!(ensure_layout(&t).unwrap()
                    .properties_created);
        let typed_saved = std::fs::read_to_string(
            typed_dir.join("server.properties")).unwrap();
        assert_eq!(typed_saved, typed_rendered);
        let mut typed_loaded = Config::default();
        assert!(typed_loaded
                    .apply_properties_text(&typed_saved)
                    .is_empty());
        assert_eq!(typed_loaded.encoded_flat_biome()
                       .unwrap(), "nether_wastes");
        assert_eq!(typed_loaded
                       .encoded_checkerboard_biomes()
                       .unwrap(),
                   "scale=2;nether_wastes,desert,\
                    nether_wastes");
        assert_eq!(typed_loaded.flat_biome_id().unwrap(),
                   8);
        assert_eq!(typed_loaded.flat_biome_source()
                       .unwrap().possible_bedrock_ids(),
                   vec![8]);
        assert_eq!(typed_loaded.checkerboard_entry()
                       .unwrap(),
                   Some((vec![8, 2, 8], 2)));
        assert_eq!(typed_loaded.checkerboard_source()
                       .unwrap().unwrap()
                       .possible_bedrock_ids(),
                   vec![8, 2]);
        assert_eq!(typed_loaded.render_properties(),
                   typed_saved);
        let _ = std::fs::remove_dir_all(&typed_dir);

        let mut bad_typed = Config::default();
        bad_typed.flat_biome = " banana ".into();
        bad_typed.checkerboard_biomes =
            "scale=63;desert".into();
        assert!(bad_typed.flat_biome_id().unwrap_err()
                    .contains("UnknownJavaBiome"));
        assert!(bad_typed.flat_biome_source().is_err());
        assert!(bad_typed.checkerboard_entry()
                    .unwrap_err()
                    .contains("InvalidCheckerboardScale"));
        assert!(bad_typed.checkerboard_source().is_err());
        let bad_typed_rendered =
            bad_typed.render_properties();
        assert!(bad_typed_rendered.contains(
            "\nflat-biome=banana\n"));
        assert!(bad_typed_rendered.contains(
            "\ncheckerboard-biomes=scale=63;desert\n"));
    }

    #[test]
    fn bh_config_startup_only_keys_restart_pinned() {
        // Consumers run once at startup (console loop in
        // main.rs, plugin manager in Game::new, initial
        // time, instance lock): /reload must report the
        // flip as changed but keep the running values.
        for key in [
            "console-enabled",
            "console-tty",
            "initial-time-of-day",
            "plugins-enabled",
            "world-lock",
        ] {
            assert!(RESTART_PROPERTIES.contains(&key), "{key}");
        }
        let dir = std::env::temp_dir().join(format!(
            "velors-startup-only-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("server.properties"),
            "console-enabled=false\nconsole-tty=false\n\
             initial-time-of-day=0\nplugins-enabled=false\n\
             world-lock=false\nmotd=live\n",
        )
        .unwrap();
        let mut live = Config::default();
        live.data_dir = dir.clone();
        let (fresh, errors, changed) = live.reload();
        assert!(errors.is_empty(), "{errors:?}");
        assert!(fresh.console_enabled && fresh.console_tty);
        assert_eq!(fresh.initial_time_of_day, 6000);
        assert!(fresh.plugins_enabled && fresh.world_lock);
        assert_eq!(fresh.motd, "live");
        for key in [
            "console-enabled",
            "console-tty",
            "initial-time-of-day",
            "plugins-enabled",
            "world-lock",
            "motd",
        ] {
            assert!(changed.iter().any(|k| k == key),
                    "{key} missing from {changed:?}");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn bh_config_reload_pins_every_restart_property() {
        // Exhaustive reload pin: every RESTART_PROPERTIES
        // key flipped in the file at once must stay at
        // its running value in the live config, still be
        // reported changed (the pending-restart signal),
        // and keep doing so on a repeat /reload -- while
        // a live key in the same file applies normally.
        // The table must cover RESTART_PROPERTIES
        // exactly, so adding a restart key without a
        // reload pin (or a row here) fails loudly.
        let rows: &[(&str, &str, &str)] = &[
            ("bonus-chest", "true", "false"),
            ("chunk-generation-threads", "3", "4"),
            ("console-enabled", "false", "true"),
            ("console-tty", "false", "true"),
            ("entity-threads", "3", "4"),
            ("flat-biome", "desert", "plains"),
            ("checkerboard-biomes",
             "scale=2;desert,plains",
             "scale=3;plains,desert"),
            ("flat-decoration", "true", "false"),
            ("flat-lakes", "true", "false"),
            ("initial-time-of-day", "1000", "2000"),
            ("level-name", "live-world", "other-world"),
            ("level-seed", "424242", "999"),
            ("level-type", "flat", "vanilla"),
            ("max-mtu", "1200", "800"),
            ("network-threads", "3", "4"),
            ("plugins-enabled", "false", "true"),
            ("server-ip", "127.0.0.1", "127.0.0.2"),
            ("server-port", "19140", "19141"),
            ("server-portv6", "19150", "19151"),
            ("worker-threads", "3", "4"),
            ("world-lock", "false", "true"),
            ("worldgenerator", "java", "bedrock"),
        ];
        let mut table_keys: Vec<&str> =
            rows.iter().map(|(k, _, _)| *k).collect();
        table_keys.sort_unstable();
        let mut restart_keys: Vec<&str> =
            RESTART_PROPERTIES.to_vec();
        restart_keys.sort_unstable();
        assert_eq!(table_keys, restart_keys);
        let mut live = Config::default();
        for (key, running, _) in rows {
            live.apply(key, running)
                .unwrap_or_else(|e| panic!("{key}: {e}"));
        }
        let mut text = String::new();
        for (key, _, file) in rows {
            text.push_str(&format!("{key}={file}\n"));
        }
        text.push_str("motd=live reload\n");
        let (fresh, errors, changed) =
            live.reload_from_text(&text, |_| None);
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(fresh.motd, "live reload");
        assert!(fresh.seed_specified);
        assert_eq!(fresh.seed_source, live.seed_source);
        for (key, _, _) in rows {
            assert_eq!(
                fresh.value_of(key),
                live.value_of(key),
                "{key} not pinned to the running value"
            );
            assert!(
                changed.iter().any(|k| k == key),
                "{key} missing from {changed:?}"
            );
        }
        // Repeat /reload: still pinned, still reported
        // changed until the restart actually happens.
        let (again, errors, changed) =
            fresh.reload_from_text(&text, |_| None);
        assert!(errors.is_empty(), "{errors:?}");
        for (key, _, _) in rows {
            assert_eq!(
                again.value_of(key),
                live.value_of(key),
                "{key} unpinned on repeat reload"
            );
            assert!(
                changed.iter().any(|k| k == key),
                "{key} missing from repeat {changed:?}"
            );
        }
    }

    #[test]
    fn bh_config_bds_unconsumed_keys_named() {
        // The five zero-consumer BDS keys stay inside
        // BDS_KEYS, and only non-default ones are named
        // for the server.rs log_bds_snapshot warning.
        for key in BDS_UNCONSUMED_KEYS {
            assert!(BDS_KEYS.contains(&key), "{key}");
        }
        let mut c = Config::default();
        assert!(c.bds_unconsumed_non_default_keys().is_empty());
        c.apply("disable-custom-skins", "true").unwrap();
        c.apply("content-log-level", "verbose").unwrap();
        assert_eq!(
            c.bds_unconsumed_non_default_keys(),
            vec!["content-log-level", "disable-custom-skins"]
        );
        // server-build-radius-ratio is live in send_chunks
        // and script-debugger-auto-attach is warn-only:
        // neither is unconsumed, but the latter is still
        // named by the parse-only union.
        c.apply("server-build-radius-ratio", "0.5").unwrap();
        c.apply("script-debugger-auto-attach", "listen")
            .unwrap();
        assert!(!BDS_UNCONSUMED_KEYS
            .contains(&"server-build-radius-ratio"));
        assert!(!c.bds_unconsumed_non_default_keys()
            .contains(&"server-build-radius-ratio"));
        assert!(!c.parse_only_non_default_keys()
            .contains(&"server-build-radius-ratio"));
        assert!(PARSE_ONLY_KEYS
            .contains(&"script-debugger-auto-attach"));
        assert!(c.parse_only_non_default_keys()
            .contains(&"script-debugger-auto-attach"));
        // A consumed key never appears, even non-default.
        c.apply("enable-lan-visibility", "false").unwrap();
        assert!(!c
            .bds_unconsumed_non_default_keys()
            .contains(&"enable-lan-visibility"));
    }

    #[test]
    fn bh_config_parse_only_census_and_clamps() {
        // Census lists are real PROPERTIES keys, disjoint,
        // and the union helper names only non-defaults.
        for key in PARSE_ONLY_KEYS.iter()
            .chain(BDS_UNCONSUMED_KEYS.iter())
        {
            assert!(PROPERTIES.iter().any(|(_, k, _)| k == key),
                    "{key} not a property");
        }
        for key in PARSE_ONLY_KEYS {
            assert!(!BDS_UNCONSUMED_KEYS.contains(&key), "{key}");
        }
        // Rendered server.properties must say so too: an
        // operator reading only the file must not believe
        // a parse-only value is enforced, nor an
        // unconsumed one consumed.
        for key in PARSE_ONLY_KEYS {
            let comment = PROPERTIES.iter()
                .find(|(_, k, _)| *k == key).unwrap().2;
            assert!(comment.to_ascii_lowercase()
                        .contains("not "),
                    "{key} comment hides parse-only: {comment}");
        }
        for key in BDS_UNCONSUMED_KEYS {
            let comment = PROPERTIES.iter()
                .find(|(_, k, _)| *k == key).unwrap().2;
            assert!(comment.contains("stored/typed only"),
                    "{key} comment hides unconsumed: {comment}");
        }
        let mut c = Config::default();
        assert!(c.parse_only_non_default_keys().is_empty());
        // online-mode=true is rejected by apply
        // (fail-closed, see the regression test
        // below); the census still names a direct
        // field write so it is never believed live.
        c.online_mode = true;
        c.apply("disable-persona", "true").unwrap();
        c.apply("chat-restriction", "dropped").unwrap();
        assert_eq!(c.parse_only_non_default_keys(),
                   vec!["online-mode", "disable-persona"]);
        // Gamerule-forwarded but server-unenforced six:
        // each non-default value is named, in census
        // order, so forwarding to clients is never read
        // as enforcement. Client-HUD gamerules are not
        // in the census (the wire value is their effect).
        let mut g = Config::default();
        g.apply("do-entity-drops", "false").unwrap();
        g.apply("command-block-output", "false").unwrap();
        g.apply("send-command-feedback", "false").unwrap();
        g.apply("spawn-radius", "0").unwrap();
        g.apply("max-command-chain-length", "10").unwrap();
        g.apply("function-command-limit", "10").unwrap();
        g.apply("show-coordinates", "false").unwrap();
        g.apply("immediate-respawn", "true").unwrap();
        assert_eq!(g.parse_only_non_default_keys(), vec![
            "do-entity-drops", "command-block-output",
            "send-command-feedback", "spawn-radius",
            "max-command-chain-length",
            "function-command-limit"]);
        // Overflow/OOM clamps: despawn ticks (*20 in
        // server.rs) and the chunk cache stay bounded,
        // 0 = never despawn is preserved.
        c.apply("item-despawn-seconds", "18446744073709551615")
            .unwrap();
        assert_eq!(c.item_despawn_seconds, 86400);
        c.apply("item-despawn-seconds", "0").unwrap();
        assert_eq!(c.item_despawn_seconds, 0);
        c.apply("max-cached-chunks", "999999999").unwrap();
        assert_eq!(c.max_cached_chunks, 65536);
    }

    #[test]
    fn bh_config_online_mode_true_rejected_fail_closed() {
        // Regression: online-mode=true used to parse
        // and only warn, while logins stayed offline
        // with unverified identity -- an operator
        // could believe the server was authenticated/
        // secure when it was not. It must now be a
        // named config error on every apply path,
        // without breaking the offline default.
        let mut c = Config::default();
        assert!(!c.online_mode);
        assert_eq!(c.online_mode_insecure_warning(), None);
        assert_eq!(c.validate_online_mode(), Ok(()));
        c.apply("online-mode", "false").unwrap();
        assert!(!c.online_mode);

        // Every true spelling is refused by name and
        // keeps the previous (offline) value.
        for spelling in ["true", "yes", "on", "1"] {
            let err = c.apply("online-mode", spelling)
                .unwrap_err();
            assert_eq!(err,
                       ONLINE_MODE_AUTH_UNVERIFIED_ERROR);
            assert!(err.contains("online-mode=true")
                    && err.contains("not implemented")
                    && err.contains("unverified")
                    && err.contains("insecure"),
                    "{err}");
            assert!(!c.online_mode,
                    "{spelling} enabled online-mode");
        }
        // Bad values still error as bad values.
        assert!(c.apply("online-mode", "banana").is_err());
        assert!(!c.online_mode);

        // File path: named line error, stays offline.
        let errors = c.apply_properties_text(
            "online-mode=true\n");
        assert_eq!(errors.len(), 1, "{errors:?}");
        assert!(errors[0].contains(
                    ONLINE_MODE_AUTH_UNVERIFIED_ERROR),
                "{errors:?}");
        assert!(!c.online_mode);

        // Env path: same named refusal, stays offline.
        let errors = c.apply_env_from(|name| {
            (name == "VELORS_ONLINE_MODE")
                .then(|| "true".to_string())
        });
        assert_eq!(errors.len(), 1, "{errors:?}");
        assert!(errors[0].contains(
                    ONLINE_MODE_AUTH_UNVERIFIED_ERROR),
                "{errors:?}");
        assert!(!c.online_mode);

        // Rendered documentation must not describe
        // either value as secure/authenticated.
        let comment = PROPERTIES.iter()
            .find(|(_, k, _)| *k == "online-mode")
            .unwrap().2;
        assert!(comment.contains("rejected fail-closed")
                && comment.contains(
                    "must not be described as secure"),
                "{comment}");
        assert!(c.render_properties()
                    .contains("online-mode=false"));

        // A direct field write bypassing apply is
        // still explicitly insecure: warning field,
        // validation error and census naming all
        // fire, and re-applying the rendered file
        // refuses it again instead of round-tripping
        // a dishonest true.
        c.online_mode = true;
        assert_eq!(c.online_mode_insecure_warning(),
                   Some(ONLINE_MODE_INSECURE_WARNING));
        assert_eq!(c.validate_online_mode(),
                   Err(ONLINE_MODE_AUTH_UNVERIFIED_ERROR));
        assert!(c.parse_only_non_default_keys()
                    .contains(&"online-mode"));
        let rendered = c.render_properties();
        let mut back = Config::default();
        let errors = back.apply_properties_text(&rendered);
        assert_eq!(errors.len(), 1, "{errors:?}");
        assert!(errors[0].contains(
                    ONLINE_MODE_AUTH_UNVERIFIED_ERROR),
                "{errors:?}");
        assert!(!back.online_mode);
        // Explicit false clears even a direct write.
        c.apply("online-mode", "false").unwrap();
        assert!(!c.online_mode);
        assert_eq!(c.online_mode_insecure_warning(), None);
        assert_eq!(c.validate_online_mode(), Ok(()));
    }

    #[test]
    fn bh_config_wire_only_warns_and_scan_gates_pinned() {
        // texturepack-required=true and
        // block-network-ids-are-hashes=false are the
        // dishonest directions (no packs sent; encoder
        // always hash ids), so both are named when set
        // and silent at the vanilla default.
        let mut c = Config::default();
        assert!(c.parse_only_non_default_keys().is_empty());
        c.apply("texturepack-required", "true").unwrap();
        c.apply("block-network-ids-are-hashes", "false")
            .unwrap();
        assert_eq!(c.parse_only_non_default_keys(), vec![
            "texturepack-required",
            "block-network-ids-are-hashes"]);
        // The reverse class stays OUT of the census:
        // client-gen, the three pack scan gates and
        // command-blocks-enabled default true and
        // false is honoured (byte / ratio gate off;
        // scan off; operator command-block interaction
        // off), so naming false would warn the working
        // value. Their default-true limit is labelled
        // in the rendered comment instead -- pin both
        // halves so neither drifts silently.
        // command-blocks-enabled in particular must
        // not claim execution: can_interact is its
        // only consumer and no server code executes
        // the redstone command-block trigger.
        let mut d = Config::default();
        for key in ["client-side-chunk-generation-enabled",
                    "datapacks-enabled",
                    "resource-packs-enabled",
                    "behavior-packs-enabled",
                    "command-blocks-enabled"] {
            assert!(!ALL_PARSE_ONLY_KEYS.contains(&key),
                    "{key} must stay out of the census");
            d.apply(key, "false").unwrap();
            let comment = PROPERTIES.iter()
                .find(|(_, k, _)| *k == key).unwrap().2;
            assert!(comment.contains("NOT")
                        || comment.contains("does not"),
                    "{key} comment hides its limit: {comment}");
        }
        assert!(d.parse_only_non_default_keys().is_empty(),
                "{:?}", d.parse_only_non_default_keys());
        for key in ["datapacks-enabled",
                    "resource-packs-enabled",
                    "behavior-packs-enabled"] {
            let comment = PROPERTIES.iter()
                .find(|(_, k, _)| *k == key).unwrap().2;
            assert!(comment.starts_with("Scan-only:"),
                    "{key} lost its scan-only label: {comment}");
        }
        let comment = PROPERTIES.iter()
            .find(|(_, k, _)| *k == "command-blocks-enabled")
            .unwrap().2;
        assert!(comment.contains("Interaction-gate only")
                    && comment.contains(
                        "execution is NOT wired yet"),
                "command-blocks-enabled overclaims: {comment}");
        // allow-cheats=false refuses non-ops only;
        // operators keep in-game commands and plugin
        // commands run before the gate. The old
        // "ops only via console/files" wording claimed
        // the opposite of the server.rs consumer.
        let comment = PROPERTIES.iter()
            .find(|(_, k, _)| *k == "allow-cheats")
            .unwrap().2;
        assert!(comment.contains("operators are NOT affected")
                    && !comment.contains(
                        "ops only via console"),
                "allow-cheats overclaims: {comment}");
        // Generated layout READMEs must not promise a
        // .bak (save-backups=false) or both player
        // formats (persistence-format=kv|nbt).
        for (folder, readme) in LAYOUT_FOLDERS {
            assert!(!readme.contains(
                        "every save keeps a .bak")
                    && !readme.contains(
                        "written atomically with a .bak"),
                    "{folder} README overclaims .bak");
            if *folder == "worlds" || *folder == "players" {
                assert!(readme.contains(
                            "save-backups=true"),
                        "{folder} README hides .bak gate");
            }
            if *folder == "players" {
                assert!(readme.contains("and/or")
                            && readme.contains(
                                "per persistence-format"),
                        "players README overclaims formats");
            }
        }
    }

    #[test]
    fn bh_config_persisted_world_state_shadow_pinned() {
        // difficulty + the 35 gamerule properties are
        // enforced, so they must NOT join the 27-key
        // parse-only census -- but at startup on an
        // existing world server.rs overwrites the
        // config seed with persisted level-state
        // (gamerules NBT-only, difficulty NBT or KV),
        // and only /reload re-seeds from the file.
        // Pin the list (PROPERTIES order), the
        // double-gated subset, and the rendered
        // comment on every shadowed key so the file
        // an operator edits cannot claim plain
        // restart-live again.
        assert_eq!(GAMERULE_PROPERTY_KEYS.len(), 35);
        assert_eq!(CONFIG_VETO_GAMERULE_KEYS.len(), 7);
        let in_properties_order: Vec<&str> = PROPERTIES
            .iter()
            .map(|(_, k, _)| *k)
            .filter(|k| GAMERULE_PROPERTY_KEYS.contains(k))
            .collect();
        assert_eq!(in_properties_order,
                   GAMERULE_PROPERTY_KEYS.to_vec());
        for key in CONFIG_VETO_GAMERULE_KEYS {
            assert!(GAMERULE_PROPERTY_KEYS.contains(&key),
                    "{key} veto key is not a gamerule key");
        }
        // Overlap with the parse-only census is
        // exactly the six forwarded-but-unenforced
        // gamerules; census stays 27/150. Order here
        // is GAMERULE_PROPERTY_KEYS/PROPERTIES order
        // (function-command-limit precedes
        // spawn-radius there), not census order.
        let overlap: Vec<&str> = GAMERULE_PROPERTY_KEYS
            .iter()
            .copied()
            .filter(|k| ALL_PARSE_ONLY_KEYS.contains(k))
            .collect();
        assert_eq!(overlap, vec![
            "do-entity-drops", "command-block-output",
            "send-command-feedback",
            "function-command-limit", "spawn-radius",
            "max-command-chain-length"]);
        assert_eq!(ALL_PARSE_ONLY_KEYS.len(), 27);
        assert!(!ALL_PARSE_ONLY_KEYS.contains(&"difficulty"));
        for key in GAMERULE_PROPERTY_KEYS
            .iter()
            .copied()
            .chain(["difficulty"])
        {
            let comment = PROPERTIES.iter()
                .find(|(_, k, _)| *k == key).unwrap().2;
            assert!(comment.contains("persisted")
                        && comment.contains("/reload re-seeds"),
                    "{key} comment hides startup shadow: \
                     {comment}");
            if CONFIG_VETO_GAMERULE_KEYS.contains(&key) {
                assert!(comment.contains(
                            "false here always blocks")
                            && comment.contains("vetoed"),
                        "{key} comment hides double gate: \
                         {comment}");
            }
        }
        // One-direction numerics from the same audit:
        // mob-cap >1 has no server branch (spawns like
        // 1), random-tick parses to 4096 but the tick
        // engine re-clamps to 1000.
        let comment = PROPERTIES.iter()
            .find(|(_, k, _)| *k == "mob-cap-multiplier")
            .unwrap().2;
        assert!(comment.contains(
                    "above 1 does not increase"),
                "mob-cap comment overclaims: {comment}");
        let comment = PROPERTIES.iter()
            .find(|(_, k, _)| *k == "random-tick-speed")
            .unwrap().2;
        assert!(comment.contains("Effective cap is 1000"),
                "random-tick comment overclaims: {comment}");
        // The keys themselves still parse to the
        // values /reload would seed.
        let mut c = Config::default();
        c.apply("difficulty", "hard").unwrap();
        c.apply("keep-inventory", "true").unwrap();
        c.apply("mob-cap-multiplier", "10").unwrap();
        c.apply("random-tick-speed", "4096").unwrap();
        assert_eq!(c.difficulty, 3);
        assert!(c.keep_inventory);
        assert_eq!(c.mob_cap_multiplier, 10.0);
        assert_eq!(c.random_tick_speed, 4096);
        assert!(c.parse_only_non_default_keys().is_empty());
    }

    #[test]
    fn bh_config_all_parse_only_union_semantic_and_clamp_gaps() {
        // The 27-key union is exactly the two census
        // lists concatenated, no dupes, no drift.
        assert_eq!(ALL_PARSE_ONLY_KEYS.len(), 27);
        assert_eq!(PARSE_ONLY_KEYS.len(), 22);
        assert_eq!(BDS_UNCONSUMED_KEYS.len(), 5);
        let chained: Vec<&str> = PARSE_ONLY_KEYS
            .iter()
            .chain(BDS_UNCONSUMED_KEYS.iter())
            .copied()
            .collect();
        assert_eq!(ALL_PARSE_ONLY_KEYS.to_vec(), chained);

        // Semantic, not textual, non-default detection:
        // direct field writes that are effectively the
        // vanilla default must not be named (they used
        // to false-positive on raw string comparison).
        let mut c = Config::default();
        c.server_authoritative_movement = " TRUE ".into();
        c.content_log_level = "INFO".into();
        c.server_build_radius_ratio = "disabled".into();
        c.script_debugger_auto_attach = "DISABLED".into();
        c.player_movement_action_direction_threshold = f64::NAN;
        assert_eq!(c.value_of("server-authoritative-movement")
            .as_deref(), Some("server-auth"));
        assert_eq!(c.value_of("server-build-radius-ratio")
            .as_deref(), Some("Disabled"));
        assert!(c.parse_only_non_default_keys().is_empty(),
                "{:?}", c.parse_only_non_default_keys());
        assert!(c.bds_unconsumed_non_default_keys().is_empty());
        // -0.0 distance is non-default (default 0.3) but
        // renders canonically as "0", never "-0".
        c.player_movement_distance_threshold = -0.0;
        assert_eq!(c.value_of(
            "player-movement-distance-threshold").as_deref(),
            Some("0"));
        assert_eq!(c.parse_only_non_default_keys(),
                   vec!["player-movement-distance-threshold"]);
        // A real change in non-canonical spelling still
        // renders canonically; the ratio is live now, so
        // neither census helper names it.
        c.server_build_radius_ratio = "0.50".into();
        assert_eq!(c.value_of("server-build-radius-ratio")
            .as_deref(), Some("0.5"));
        assert!(c.bds_unconsumed_non_default_keys().is_empty());
        assert!(!c.parse_only_non_default_keys()
            .contains(&"server-build-radius-ratio"));

        // Clamp gap: idle minutes are multiplied by 60
        // in i64 by server.rs, so the ceiling is
        // load-bearing; 0 = never survives.
        let mut d = Config::default();
        d.apply("player-idle-timeout", "9223372036854775807")
            .unwrap();
        assert_eq!(d.player_idle_timeout, 1_000_000);
        d.apply("player-idle-timeout", "-5").unwrap();
        assert_eq!(d.player_idle_timeout, 0);
        d.apply("player-idle-timeout", "30").unwrap();
        assert_eq!(d.player_idle_timeout, 30);
        // Identity strings: 512-char ceiling (pong
        // amplifier), ordinary values untouched.
        d.apply("server-name", &"n".repeat(600)).unwrap();
        assert_eq!(d.server_name.chars().count(), 512);
        d.apply("motd", &"m".repeat(600)).unwrap();
        assert_eq!(d.motd.chars().count(), 512);
        d.apply("motd", "hello").unwrap();
        assert_eq!(d.motd, "hello");

        // Intentionally vanilla-open keys stay open:
        // capping these would deviate, not protect.
        d.apply("players-sleeping-percentage", "200").unwrap();
        assert_eq!(d.players_sleeping_percentage, 200);
        d.apply("players-sleeping-percentage", "-5").unwrap();
        assert_eq!(d.players_sleeping_percentage, -5);
        d.apply("function-command-limit",
                "9223372036854775807").unwrap();
        assert_eq!(d.function_command_limit, i64::MAX);
        d.apply("natural-spawn-interval-ticks",
                "18446744073709551615").unwrap();
        assert_eq!(d.natural_spawn_interval_ticks, u64::MAX);

        // Movement thresholds: ceilings in clamp() and
        // in the typed snapshot (direct writes), so the
        // future wiring arithmetic cannot overflow;
        // ordinary/BDS-default values untouched.
        d.apply("player-movement-score-threshold",
                "9223372036854775807").unwrap();
        assert_eq!(d.player_movement_score_threshold,
                   MOVEMENT_SCORE_THRESHOLD_MAX);
        d.apply("player-movement-duration-threshold-in-ms",
                "9223372036854775807").unwrap();
        assert_eq!(d.player_movement_duration_threshold_in_ms,
                   MOVEMENT_DURATION_THRESHOLD_MS_MAX);
        d.apply("player-movement-distance-threshold", "1e308")
            .unwrap();
        assert_eq!(d.player_movement_distance_threshold,
                   MOVEMENT_DISTANCE_THRESHOLD_MAX);
        d.player_movement_score_threshold = i64::MAX;
        d.player_movement_distance_threshold = 1.0e308;
        let bds = d.bds_settings();
        assert_eq!(bds.player_movement_score_threshold,
                   MOVEMENT_SCORE_THRESHOLD_MAX);
        assert_eq!(bds.player_movement_distance_threshold,
                   MOVEMENT_DISTANCE_THRESHOLD_MAX);
        assert_eq!(Config::default().bds_settings(),
                   BdsSettings::default());
        // -0.0 canonicalised in stored fields + ratio.
        d.apply("player-movement-distance-threshold", "-0")
            .unwrap();
        assert_eq!(d.player_movement_distance_threshold
                       .to_string(), "0");
        d.apply("server-build-radius-ratio", "-0").unwrap();
        assert_eq!(d.server_build_radius_ratio, "0");
        assert_eq!(d.value_of("server-build-radius-ratio")
                       .as_deref(), Some("0"));
    }

    #[test]
    fn bh_config_value_of_canonical_all_keys_render_reparseable() {
        // Direct field writes bypassing apply()/clamp()
        // must still render as the effective canonical
        // value for every key, not just BDS/persistence:
        // the rendered file re-parses with no errors and
        // to exactly the same value_of for all 150 keys.
        let mut c = Config::default();
        c.server_ip = "localhost".into();
        c.log_level = "banana".into();
        c.log_timestamp_format = "banana".into();
        c.world_type = "banana".into();
        c.view_distance = 999;
        c.tick_rate = f64::NAN;
        c.port = 0;
        c.server_name = "a;b\nserver-port=1".into();
        c.motd = "  hi\nthere  ".into();
        c.level_name = "..".into();
        c.gamemode = 99;
        c.difficulty = -7;
        c.initial_time_of_day = -100;
        c.max_players = 0;
        c.persistence_format = "banana".into();
        assert_eq!(c.value_of("server-ip").as_deref(), Some(""));
        assert_eq!(c.value_of("log-level").as_deref(),
                   Some("info"));
        assert_eq!(c.value_of("level-type").as_deref(),
                   Some("vanilla"));
        assert_eq!(c.value_of("view-distance").as_deref(),
                   Some("32"));
        assert_eq!(c.value_of("tick-rate").as_deref(),
                   Some("20"));
        assert_eq!(c.value_of("server-port").as_deref(),
                   Some("19132"));
        assert_eq!(c.value_of("server-name").as_deref(),
                   Some("abserver-port=1"));
        assert_eq!(c.value_of("level-name").as_deref(),
                   Some("world"));
        // The raw fields are untouched: value_of is a
        // canonical view, not a hidden clamp() of self.
        assert_eq!(c.view_distance, 999);
        assert_eq!(c.server_ip, "localhost");
        let rendered = c.render_properties();
        let mut back = Config::default();
        let errors = back.apply_properties_text(&rendered);
        assert!(errors.is_empty(), "{errors:?}");
        for (_, key, _) in PROPERTIES {
            assert_eq!(c.value_of(key), back.value_of(key),
                       "{key}");
        }
        assert_eq!(back.port, 19132);
    }

    #[test]
    fn bh_config_bulk_snapshot_matches_per_key_value_of() {
        // Regression for the bulk-snapshot speed fix:
        // render_properties and the *_non_default_keys
        // helpers now share ONE clamped snapshot instead
        // of clone+clamp per key; every rendered line
        // and every non-default verdict must stay
        // identical to the per-key value_of form, even
        // for direct field writes bypassing apply().
        let mut c = Config::default();
        c.view_distance = 999;
        c.tick_rate = f64::NAN;
        c.port = 0;
        c.server_name = "a;b\nserver-port=1".into();
        c.chat_restriction = "disabled".into();
        c.server_build_radius_ratio = "0.50".into();
        c.compression_algorithm = " SNAPPY ".into();
        c.generation_engine = GenerationEngine::Java;
        let rendered = c.render_properties();
        for (_, key, _) in PROPERTIES {
            let want = format!(
                "{key}={}",
                c.value_of(key).unwrap_or_default());
            assert!(rendered.lines().any(|l| l == want),
                    "{key}: missing {want:?}");
        }
        // EXBY's exact worldgenerator prompt, unchanged.
        assert!(rendered.contains(
            "# Select worldgenerator 'bedrock' or \
'java'(faster): (default bedrock)\n\
worldgenerator=java\n"));
        let vanilla = Config::default();
        for (got, keys) in [
            (c.bds_non_default_keys(), &BDS_KEYS[..]),
            (c.bds_unconsumed_non_default_keys(),
             &BDS_UNCONSUMED_KEYS[..]),
            (c.parse_only_non_default_keys(),
             &ALL_PARSE_ONLY_KEYS[..]),
        ] {
            let want: Vec<&str> = keys.iter().copied()
                .filter(|k| c.value_of(k)
                    != vanilla.value_of(k))
                .collect();
            assert_eq!(got, want);
        }
        assert!(c.bds_non_default_keys()
            .contains(&"chat-restriction"));
        // Raw fields untouched by the snapshot view.
        assert_eq!(c.view_distance, 999);
        assert_eq!(c.port, 0);
    }

    #[test]
    fn bh_config_reload_unreadable_file_keeps_running() {
        // Missing/invalid-UTF-8 server.properties on
        // /reload must not reset the live config to
        // defaults + env; the running values survive,
        // the error is named, nothing reports changed.
        let dir = std::env::temp_dir().join(format!(
            "velors-reload-keep-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let mut c = Config::default();
        c.data_dir = dir.clone();
        c.apply("motd", "keep me").unwrap();
        c.apply("gamemode", "creative").unwrap();
        c.apply("white-list", "true").unwrap();
        // No file at all.
        let (fresh, errors, changed) = c.reload();
        assert_eq!(errors.len(), 1, "{errors:?}");
        assert!(changed.is_empty(), "{changed:?}");
        assert_eq!(fresh.motd, "keep me");
        assert_eq!(fresh.gamemode, 1);
        assert!(fresh.white_list);
        // Invalid UTF-8 (legacy-encoding editor save).
        std::fs::write(dir.join("server.properties"),
                       [0xff, 0xfe, b'm']).unwrap();
        let (fresh, errors, changed) = c.reload();
        assert_eq!(errors.len(), 1, "{errors:?}");
        assert!(changed.is_empty(), "{changed:?}");
        assert_eq!(fresh.motd, "keep me");
        assert_eq!(fresh.gamemode, 1);
        // A readable file still reloads normally.
        std::fs::write(dir.join("server.properties"),
                       "motd=new\n").unwrap();
        let (fresh, errors, changed) = c.reload();
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(fresh.motd, "new");
        assert!(changed.iter().any(|k| k == "motd"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn bh_config_reload_unreadable_canonicalises_biomes() {
        // The unreadable-file early return in reload()
        // canonicalises flat_biome/checkerboard_biomes
        // like reload_from_text: mapped alias text from
        // a direct field write must not survive
        // verbatim just because server.properties
        // could not be read, and an invalid direct
        // write is preserved trimmed (never plains /
        // no checkerboard) so the typed getters still
        // error naming it.
        let dir = std::env::temp_dir().join(format!(
            "velors-reload-keep-biomes-{}",
            std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let mut c = Config::default();
        c.data_dir = dir.clone();
        c.flat_biome = " minecraft:hell ".into();
        c.checkerboard_biomes =
            " scale=1;minecraft:hell,:soulsand_valley "
                .into();
        // No file at all.
        let (fresh, errors, changed) = c.reload();
        assert_eq!(errors.len(), 1, "{errors:?}");
        assert!(errors[0].contains("cannot read"),
                "{errors:?}");
        assert!(changed.is_empty(), "{changed:?}");
        assert_eq!(fresh.flat_biome, "nether_wastes");
        assert_eq!(fresh.flat_biome_id().unwrap(), 8);
        assert_eq!(fresh.checkerboard_biomes,
                   "scale=1;nether_wastes,\
                    soul_sand_valley");
        assert_eq!(fresh.checkerboard_entry().unwrap(),
                   Some((vec![8, 178], 1)));
        // Invalid direct writes: preserved trimmed on
        // the invalid-UTF-8 early return too, typed
        // getters error naming key + value.
        c.flat_biome = " banana ".into();
        c.checkerboard_biomes = " scale=99;hell ".into();
        std::fs::write(dir.join("server.properties"),
                       [0xff, 0xfe, b'm']).unwrap();
        let (fresh, errors, changed) = c.reload();
        assert_eq!(errors.len(), 1, "{errors:?}");
        assert!(changed.is_empty(), "{changed:?}");
        assert_eq!(fresh.flat_biome, "banana");
        let err = fresh.flat_biome_id().unwrap_err();
        assert!(err.contains("flat-biome")
                    && err.contains("banana")
                    && err.contains(
                        "instead of silently using plains"),
                "{err}");
        assert!(fresh.flat_biome_source().is_err());
        assert_eq!(fresh.checkerboard_biomes,
                   "scale=99;hell");
        let err = fresh.checkerboard_entry()
            .unwrap_err();
        assert!(err.contains("checkerboard-biomes")
                    && err.contains("scale=99;hell")
                    && err.contains(
                        "outside the vanilla codec \
                         range 0..=62"),
                "{err}");
        assert!(fresh.checkerboard_source().is_err());
        // Id spelling canonicalises; whitespace-only
        // checkerboard is the empty (none) selection.
        c.flat_biome = " 2 ".into();
        c.checkerboard_biomes = "   ".into();
        let (fresh, errors, changed) = c.reload();
        assert_eq!(errors.len(), 1, "{errors:?}");
        assert!(changed.is_empty(), "{changed:?}");
        assert_eq!(fresh.flat_biome, "desert");
        assert_eq!(fresh.checkerboard_biomes, "");
        assert_eq!(fresh.checkerboard_entry().unwrap(),
                   None);
        // Directory in place of the file is the same
        // unreadable early return: alias/id spellings
        // canonicalise (board order/repeats and the
        // scale=0 boundary preserved), value_of/render/
        // encode agree with the stored fields, changed
        // stays empty, and unrelated running values are
        // untouched.
        c.apply("motd", "keep me").unwrap();
        c.flat_biome = " :soulsand_valley ".into();
        c.checkerboard_biomes =
            " scale=0;hell,1,hell ".into();
        std::fs::remove_file(
            dir.join("server.properties")).unwrap();
        std::fs::create_dir(
            dir.join("server.properties")).unwrap();
        let (fresh, errors, changed) = c.reload();
        assert_eq!(errors.len(), 1, "{errors:?}");
        assert!(errors[0].contains("cannot read"),
                "{errors:?}");
        assert!(changed.is_empty(), "{changed:?}");
        assert_eq!(fresh.motd, "keep me");
        assert_eq!(fresh.flat_biome, "soul_sand_valley");
        assert_eq!(fresh.flat_biome_id().unwrap(), 178);
        assert_eq!(fresh.checkerboard_biomes,
                   "scale=0;nether_wastes,plains,\
                    nether_wastes");
        assert_eq!(fresh.checkerboard_entry().unwrap(),
                   Some((vec![8, 1, 8], 0)));
        assert_eq!(fresh.value_of("flat-biome").as_deref(),
                   Some("soul_sand_valley"));
        assert_eq!(fresh.value_of("checkerboard-biomes")
                       .as_deref(),
                   Some(fresh.checkerboard_biomes.as_str()));
        assert_eq!(fresh.encoded_flat_biome().unwrap(),
                   "soul_sand_valley");
        assert_eq!(fresh.encoded_checkerboard_biomes()
                       .unwrap(),
                   fresh.checkerboard_biomes);
        let rendered = fresh.render_properties();
        assert!(rendered.contains(
            "\nflat-biome=soul_sand_valley\n"),
                "{rendered}");
        assert!(rendered.contains(&format!(
            "\ncheckerboard-biomes={}\n",
            fresh.checkerboard_biomes)), "{rendered}");
        // Whitespace-only flat-biome is invalid (unlike
        // checkerboard, where empty means none): kept
        // trimmed-empty, never reset to plains, while a
        // scale=62 id member canonicalises at the other
        // boundary.
        c.flat_biome = "   ".into();
        c.checkerboard_biomes = " scale=62;8 ".into();
        let (fresh, errors, changed) = c.reload();
        assert_eq!(errors.len(), 1, "{errors:?}");
        assert!(changed.is_empty(), "{changed:?}");
        assert_eq!(fresh.flat_biome, "");
        let err = fresh.flat_biome_id().unwrap_err();
        assert!(err.contains("flat-biome")
                    && err.contains(
                        "instead of silently using plains"),
                "{err}");
        assert!(fresh.flat_biome_source().is_err());
        assert_eq!(fresh.checkerboard_biomes,
                   "scale=62;nether_wastes");
        assert_eq!(fresh.checkerboard_entry().unwrap(),
                   Some((vec![8], 62)));
        // Mixed validity: the two fields canonicalise
        // independently on the unreadable early return.
        // A valid signed/leading-zero flat id still
        // canonicalises beside an invalid #tag board
        // (preserved trimmed, typed getters error
        // naming it), and a wrongly-cased flat name is
        // preserved beside a board whose scale/member
        // spellings canonicalise -- neither field's
        // refusal blocks or resets the other, stored
        // fields agree with value_of/render, unrelated
        // running values survive, and the result is a
        // fixed point of a second unreadable reload.
        c.apply("gamemode", "creative").unwrap();
        c.flat_biome = " +01\t".into();
        c.checkerboard_biomes =
            " scale=1;#minecraft:is_overworld ".into();
        let (fresh, errors, changed) = c.reload();
        assert_eq!(errors.len(), 1, "{errors:?}");
        assert!(errors[0].contains("server.properties")
                    && errors[0].contains(
                        "keeping the running \
                         configuration"),
                "{errors:?}");
        assert!(changed.is_empty(), "{changed:?}");
        assert_eq!(fresh.motd, "keep me");
        assert_eq!(fresh.gamemode, 1);
        assert_eq!(fresh.flat_biome, "plains");
        assert_eq!(fresh.flat_biome_id().unwrap(), 1);
        assert_eq!(fresh.checkerboard_biomes,
                   "scale=1;#minecraft:is_overworld");
        let err = fresh.checkerboard_entry()
            .unwrap_err();
        assert!(err.contains("checkerboard-biomes")
                    && err.contains(
                        "#minecraft:is_overworld")
                    && err.contains("is not registered"),
                "{err}");
        assert!(fresh.checkerboard_source().is_err());
        assert_eq!(fresh.value_of("flat-biome").as_deref(),
                   Some("plains"));
        assert_eq!(fresh.value_of("checkerboard-biomes")
                       .as_deref(),
                   Some("scale=1;\
                         #minecraft:is_overworld"));
        let rendered = fresh.render_properties();
        assert!(rendered.contains(
            "\nflat-biome=plains\n"), "{rendered}");
        assert!(rendered.contains(
            "\ncheckerboard-biomes=scale=1;\
             #minecraft:is_overworld\n"), "{rendered}");
        let (again, errors, changed) = fresh.reload();
        assert_eq!(errors.len(), 1, "{errors:?}");
        assert!(changed.is_empty(), "{changed:?}");
        assert_eq!(again.flat_biome, fresh.flat_biome);
        assert_eq!(again.checkerboard_biomes,
                   fresh.checkerboard_biomes);
        c.flat_biome = " HELL ".into();
        c.checkerboard_biomes =
            " scale = +01 ; +08 , 01 ".into();
        let (fresh, errors, changed) = c.reload();
        assert_eq!(errors.len(), 1, "{errors:?}");
        assert!(changed.is_empty(), "{changed:?}");
        assert_eq!(fresh.gamemode, 1);
        assert_eq!(fresh.flat_biome, "HELL");
        let err = fresh.flat_biome_id().unwrap_err();
        assert!(err.contains("flat-biome")
                    && err.contains("HELL"), "{err}");
        assert!(fresh.flat_biome_source().is_err());
        assert_eq!(fresh.checkerboard_biomes,
                   "scale=1;nether_wastes,plains");
        assert_eq!(fresh.checkerboard_entry().unwrap(),
                   Some((vec![8, 1], 1)));
        assert_eq!(fresh.value_of("flat-biome").as_deref(),
                   Some("HELL"));
        assert_eq!(fresh.value_of("checkerboard-biomes")
                       .as_deref(),
                   Some(fresh.checkerboard_biomes.as_str()));
        let rendered = fresh.render_properties();
        assert!(rendered.contains(
            "\nflat-biome=HELL\n"), "{rendered}");
        assert!(rendered.contains(&format!(
            "\ncheckerboard-biomes={}\n",
            fresh.checkerboard_biomes)), "{rendered}");
        let (again, errors, changed) = fresh.reload();
        assert_eq!(errors.len(), 1, "{errors:?}");
        assert!(changed.is_empty(), "{changed:?}");
        assert_eq!(again.flat_biome, "HELL");
        assert_eq!(again.checkerboard_biomes,
                   fresh.checkerboard_biomes);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn bh_config_reload_errored_key_keeps_running_value() {
        // A typo'd value on /reload must not reset the
        // key to the built-in default the fresh config
        // starts from: the running value is kept, the
        // error is named, and the key is not reported
        // changed. Readable lines still apply.
        let mut live = Config::default();
        live.apply("gamemode", "creative").unwrap();
        live.apply("view-distance", "9").unwrap();
        let (fresh, errors, changed) = live.reload_from_text(
            "gamemode=creativ\nview-distance=banana\n\
             motd=new\n",
            |_| None,
        );
        assert_eq!(errors.len(), 2, "{errors:?}");
        assert_eq!(fresh.gamemode, 1);
        assert_eq!(fresh.view_distance, 9);
        assert_eq!(fresh.motd, "new");
        assert!(!changed.iter().any(|k| k == "gamemode"),
                "{changed:?}");
        assert!(!changed.iter()
                    .any(|k| k == "view-distance"),
                "{changed:?}");
        assert!(changed.iter().any(|k| k == "motd"));
        // A valid line for the same key anywhere in the
        // file wins over the pin, in either order.
        let (fresh, errors, _changed) = live
            .reload_from_text(
                "gamemode=banana\ngamemode=spectator\n",
                |_| None);
        assert_eq!(errors.len(), 1, "{errors:?}");
        assert_eq!(fresh.gamemode, 3);
        let (fresh, _errors, _changed) = live
            .reload_from_text(
                "gamemode=spectator\ngamemode=banana\n",
                |_| None);
        assert_eq!(fresh.gamemode, 3);
        // A valid env override still wins over the bad
        // file line (the pin runs before env) and counts
        // as changed; only the bad file line errors.
        let (fresh, errors, changed) = live
            .reload_from_text(
                "gamemode=banana\n",
                |name| (name == "VELORS_GAMEMODE")
                    .then(|| "adventure".to_string()));
        assert_eq!(errors.len(), 1, "{errors:?}");
        assert_eq!(fresh.gamemode, 2);
        assert!(changed.iter().any(|k| k == "gamemode"),
                "{changed:?}");
        // An invalid env override over the same bad file
        // line supplies nothing: the pin (running
        // creative, not the survival default) is kept,
        // both errors are named, and the key is not
        // reported changed.
        let (fresh, errors, changed) = live
            .reload_from_text(
                "gamemode=banana\n",
                |name| (name == "VELORS_GAMEMODE")
                    .then(|| "creativ".to_string()));
        assert_eq!(errors.len(), 2, "{errors:?}");
        assert!(errors.iter().any(|e|
            e.contains("VELORS_GAMEMODE")), "{errors:?}");
        assert_eq!(fresh.gamemode, 1);
        assert!(!changed.iter().any(|k| k == "gamemode"),
                "{changed:?}");
        // An unknown key pins nothing and resets nothing
        // it cannot name; absent keys still take the
        // file-as-source default.
        let (fresh, errors, _changed) = live
            .reload_from_text("gamemod=survival\n", |_| None);
        assert_eq!(errors.len(), 1, "{errors:?}");
        assert_eq!(fresh.gamemode, 0);
        // An invalid direct write of the restart-only
        // biome fields is preserved verbatim by
        // value_of and refused by the pin's apply, so
        // the fresh default sits in place until the
        // restart restore below it: the running value
        // must survive AND the errored key must not be
        // reported changed beside its error.
        let mut live = Config::default();
        live.flat_biome = "banana-biome".into();
        live.checkerboard_biomes = "scale=99;desert".into();
        let (fresh, errors, changed) = live.reload_from_text(
            "flat-biome=also-bad\n\
             checkerboard-biomes=scale=98;desert\n",
            |_| None,
        );
        assert_eq!(errors.len(), 2, "{errors:?}");
        assert_eq!(fresh.flat_biome, "banana-biome");
        assert_eq!(fresh.checkerboard_biomes,
                   "scale=99;desert");
        assert!(!changed.iter().any(|k| k == "flat-biome"),
                "{changed:?}");
        assert!(!changed.iter()
                    .any(|k| k == "checkerboard-biomes"),
                "{changed:?}");
        // Same errored restart-only biome keys, valid
        // running values: a valid env override over
        // each bad line is counted changed (pending
        // restart; the running values stay live). An
        // invalid env override supplies nothing, so
        // neither key is changed beside its errors.
        let mut live = Config::default();
        live.apply("flat-biome", "desert").unwrap();
        live.apply("checkerboard-biomes",
                   "scale=2;desert,plains").unwrap();
        let text = "flat-biome=also-bad\n\
                    checkerboard-biomes=scale=98;desert\n";
        let (fresh, errors, changed) = live
            .reload_from_text(text, |name| match name {
                "VELORS_FLAT_BIOME" =>
                    Some("savanna".to_string()),
                "VELORS_CHECKERBOARD_BIOMES" =>
                    Some("scale=3;plains,desert"
                        .to_string()),
                _ => None,
            });
        assert_eq!(errors.len(), 2, "{errors:?}");
        assert_eq!(fresh.flat_biome, "desert");
        assert_eq!(fresh.checkerboard_biomes,
                   "scale=2;desert,plains");
        assert!(changed.iter().any(|k| k == "flat-biome"),
                "{changed:?}");
        assert!(changed.iter()
                    .any(|k| k == "checkerboard-biomes"),
                "{changed:?}");
        let (fresh, errors, changed) = live
            .reload_from_text(text, |name| match name {
                "VELORS_FLAT_BIOME" =>
                    Some("also-bad".to_string()),
                "VELORS_CHECKERBOARD_BIOMES" =>
                    Some("scale=99;desert".to_string()),
                _ => None,
            });
        assert_eq!(errors.len(), 4, "{errors:?}");
        assert!(errors.iter().any(|e|
            e.contains("VELORS_FLAT_BIOME")), "{errors:?}");
        assert!(errors.iter().any(|e|
            e.contains("VELORS_CHECKERBOARD_BIOMES")),
            "{errors:?}");
        assert_eq!(fresh.flat_biome, "desert");
        assert_eq!(fresh.checkerboard_biomes,
                   "scale=2;desert,plains");
        assert!(!changed.iter().any(|k| k == "flat-biome"),
                "{changed:?}");
        assert!(!changed.iter()
                    .any(|k| k == "checkerboard-biomes"),
                "{changed:?}");
    }

    #[test]
    fn bh_config_reload_mixed_validity_idempotent() {
        // Mixed-validity /reload idempotence pin: one file
        // carrying valid edits, bad values, a malformed
        // line, an unknown key, and a bad-then-valid key
        // must land in exactly the same live config on
        // every repeat reload of the same text. Valid
        // lines apply once and stay applied; bad/malformed
        // lines keep the running value on the first reload
        // and must not reset it to the built-in default
        // (or drift) on the second/third, when the pinned
        // value is itself the running value; the unknown
        // key pins/resets nothing. Repeat reloads report
        // the identical errors and no changed keys (no
        // restart-only key is in the file, so no pending-
        // restart signal is expected either).
        let mut live = Config::default();
        live.apply("gamemode", "creative").unwrap();
        live.apply("difficulty", "hard").unwrap();
        live.apply("white-list", "true").unwrap();
        live.apply("simulation-distance", "6").unwrap();
        live.apply("view-distance", "9").unwrap();
        let text = "gamemode=creativ\n\
                    difficulty=banana\n\
                    white-list=maybe\n\
                    simulation-distance\n\
                    gamemod=survival\n\
                    max-players=banana\n\
                    max-players=25\n\
                    view-distance=12\n\
                    motd=mixed reload\n";
        let (fresh, errors, changed) =
            live.reload_from_text(text, |_| None);
        // Bad gamemode/difficulty/white-list, malformed
        // simulation-distance, unknown gamemod, and the
        // bad first max-players line: six named errors.
        assert_eq!(errors.len(), 6, "{errors:?}");
        // Invalid/malformed keys keep the running value,
        // never the built-in default.
        assert_eq!(fresh.gamemode, 1);
        assert_eq!(fresh.difficulty, 3);
        assert!(fresh.white_list);
        assert_eq!(fresh.simulation_distance, 6);
        // Valid lines in the same file still apply,
        // including the valid max-players after its bad
        // line.
        assert_eq!(fresh.max_players, 25);
        assert_eq!(fresh.view_distance, 12);
        assert_eq!(fresh.motd, "mixed reload");
        for key in ["max-players", "view-distance", "motd"] {
            assert!(changed.iter().any(|k| k == key),
                    "{key} missing from {changed:?}");
        }
        for key in ["gamemode", "difficulty", "white-list",
                    "simulation-distance"] {
            assert!(!changed.iter().any(|k| k == key),
                    "{key} wrongly changed in {changed:?}");
        }
        // Idempotence: reloading the identical mixed text
        // from the result (twice) changes nothing at all
        // -- every property renders the same value, the
        // same six errors are named, and no key is
        // reported changed. A pin that only worked once
        // (resetting a kept value to its default on the
        // repeat) fails here.
        let mut current = fresh;
        for round in 2..=3 {
            let (again, again_errors, again_changed) =
                current.reload_from_text(text, |_| None);
            assert_eq!(again_errors, errors,
                       "round {round} errors drifted");
            assert!(again_changed.is_empty(),
                    "round {round} changed {again_changed:?}");
            for (_, key, _) in PROPERTIES {
                assert_eq!(
                    again.value_of(key),
                    current.value_of(key),
                    "round {round}: {key} reset/drifted");
            }
            assert_eq!(again.gamemode, 1, "round {round}");
            assert_eq!(again.difficulty, 3, "round {round}");
            assert!(again.white_list, "round {round}");
            assert_eq!(again.simulation_distance, 6,
                       "round {round}");
            assert_eq!(again.max_players, 25,
                       "round {round}");
            assert_eq!(again.view_distance, 12,
                       "round {round}");
            assert_eq!(again.motd, "mixed reload",
                       "round {round}");
            current = again;
        }

        // Canonical-alias spellings in a mixed file pin
        // exactly like canonical spellings: an errored
        // alias line joins `errored` under its canonical
        // property, so the running value survives (never
        // the fresh built-in default) and is not reported
        // changed, while a valid alias line in the same
        // file still applies under its canonical key.
        // Repeat reload of the same alias text is
        // idempotent: identical errors, no changed keys,
        // no property reset or drift.
        let mut live = Config::default();
        live.apply("gamemode", "creative").unwrap();
        live.apply("white-list", "true").unwrap();
        live.apply("simulation-distance", "6").unwrap();
        live.apply("view-distance", "9").unwrap();
        let alias_text = "game-mode=creativ\n\
                          allow-list=maybe\n\
                          tick-distance\n\
                          max_view_distance=banana\n\
                          allow-end=false\n\
                          max-players=25\n";
        let (fresh, errors, changed) =
            live.reload_from_text(alias_text, |_| None);
        // Bad game-mode/allow-list/max_view_distance
        // values plus the malformed tick-distance line:
        // four named errors.
        assert_eq!(errors.len(), 4, "{errors:?}");
        // Errored canonical keys keep the running value.
        assert_eq!(fresh.gamemode, 1);
        assert!(fresh.white_list);
        assert_eq!(fresh.simulation_distance, 6);
        assert_eq!(fresh.view_distance, 9);
        assert_eq!(fresh.value_of("gamemode").as_deref(),
                   Some("creative"));
        assert_eq!(fresh.value_of("white-list").as_deref(),
                   Some("true"));
        assert_eq!(
            fresh.value_of("simulation-distance").as_deref(),
            Some("6"));
        assert_eq!(fresh.value_of("view-distance").as_deref(),
                   Some("9"));
        // Valid lines in the same file still apply, the
        // alias under its canonical key.
        assert!(!fresh.end_enabled);
        assert_eq!(fresh.max_players, 25);
        for key in ["end-enabled", "max-players"] {
            assert!(changed.iter().any(|k| k == key),
                    "{key} missing from {changed:?}");
        }
        for key in ["gamemode", "white-list",
                    "simulation-distance", "view-distance"] {
            assert!(!changed.iter().any(|k| k == key),
                    "{key} wrongly changed in {changed:?}");
        }
        let (again, again_errors, again_changed) =
            fresh.reload_from_text(alias_text, |_| None);
        assert_eq!(again_errors, errors);
        assert!(again_changed.is_empty(),
                "alias repeat changed {again_changed:?}");
        for (_, key, _) in PROPERTIES {
            assert_eq!(again.value_of(key),
                       fresh.value_of(key),
                       "{key} reset/drifted on alias repeat");
        }
    }

    #[test]
    fn bh_config_reload_idempotent_fixed_point() {
        // Whole-reload idempotence pin: the mixed-
        // validity test above repeats a file with no
        // restart-only key, no env/CLI override, and
        // no shadowing. Here all of those stand at
        // once, so the fixed point is the honest
        // semantics, not "changed empties": the live
        // config, its render, and the named errors
        // must be identical on every repeat of the
        // same text + env, live keys must drop out
        // of `changed` after the first reload, and
        // `changed` must then hold exactly the
        // pending-restart keys, stable round after
        // round (never growing, shrinking, or
        // re-reporting a live key that already
        // applied). A reload that re-applied the
        // shadowed file motd/port, unpinned the
        // errored gamemode to its default on the
        // repeat, or let a restart value slip live
        // on round two fails here.
        let mut live = Config::default();
        live.apply("level-seed", "424242").unwrap();
        live.apply("level-name", "live-world").unwrap();
        live.apply("gamemode", "creative").unwrap();
        live.apply("view-distance", "9").unwrap();
        live.apply("motd", "from env").unwrap();
        live.cli_port = Some(19199);
        live.port = 19199;
        let text = "level-seed=999\n\
                    level-name=other-world\n\
                    server-port=19140\n\
                    motd=file edit\n\
                    gamemode=creativ\n\
                    view-distance=12\n\
                    max-players=25\n";
        let env = |name: &str| {
            (name == "VELORS_MOTD")
                .then(|| "from env".to_string())
        };
        let (fresh, errors, changed) =
            live.reload_from_text(text, env);
        // Bad gamemode line plus the env-shadowed
        // motd and CLI-shadowed server-port edits.
        assert_eq!(errors.len(), 3, "{errors:?}");
        assert_eq!(fresh.world_seed, 424242);
        assert_eq!(fresh.level_name, "live-world");
        assert_eq!(fresh.port, 19199);
        assert_eq!(fresh.motd, "from env");
        assert_eq!(fresh.gamemode, 1);
        assert_eq!(fresh.view_distance, 12);
        assert_eq!(fresh.max_players, 25);
        let mut sorted = changed.clone();
        sorted.sort();
        assert_eq!(sorted, vec![
            "level-name".to_string(),
            "level-seed".to_string(),
            "max-players".to_string(),
            "view-distance".to_string(),
        ], "{changed:?}");
        // Repeats: config/render/errors are a fixed
        // point and `changed` stabilises on exactly
        // the pending-restart signal.
        let mut current = fresh;
        for round in 2..=3 {
            let (again, again_errors, again_changed) =
                current.reload_from_text(text, env);
            assert_eq!(again_errors, errors,
                       "round {round} errors drifted");
            let mut sorted = again_changed.clone();
            sorted.sort();
            assert_eq!(sorted, vec![
                "level-name".to_string(),
                "level-seed".to_string(),
            ], "round {round} changed {again_changed:?}");
            for (_, key, _) in PROPERTIES {
                assert_eq!(
                    again.value_of(key),
                    current.value_of(key),
                    "round {round}: {key} drifted");
            }
            assert_eq!(again.render_properties(),
                       current.render_properties(),
                       "round {round} render drifted");
            assert_eq!(again.world_seed,
                       current.world_seed);
            assert_eq!(again.seed_specified,
                       current.seed_specified);
            assert_eq!(again.seed_source,
                       current.seed_source);
            assert_eq!(again.cli_port, current.cli_port);
            assert_eq!(again.data_dir, current.data_dir);
            current = again;
        }
        // Rendered-file fixed point: reloading the
        // live config's own rendered properties (no
        // env; the CLI port still stands and the
        // rendered port already equals it) is a pure
        // no-op -- no errors, nothing changed, same
        // render -- and stays one on the repeat.
        let rendered = current.render_properties();
        let mut current = current;
        for round in 1..=2 {
            let (again, errors, changed) =
                current.reload_from_text(&rendered, |_| None);
            assert!(errors.is_empty(),
                    "render round {round}: {errors:?}");
            assert!(changed.is_empty(),
                    "render round {round}: {changed:?}");
            for (_, key, _) in PROPERTIES {
                assert_eq!(
                    again.value_of(key),
                    current.value_of(key),
                    "render round {round}: {key} drifted");
            }
            assert_eq!(again.render_properties(), rendered);
            current = again;
        }
        // Unreadable-file fixed point: the early
        // return canonicalises the biome fields
        // once; reloading its own result while the
        // file is still missing names the identical
        // error, changes nothing, and does not
        // re-canonicalise or reset anything.
        let dir = std::env::temp_dir().join(format!(
            "velors-reload-idempotent-{}",
            std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let mut c = Config::default();
        c.data_dir = dir.clone();
        c.apply("motd", "keep me").unwrap();
        c.flat_biome = " minecraft:hell ".into();
        let (one, errors_one, changed_one) = c.reload();
        let (two, errors_two, changed_two) = one.reload();
        assert_eq!(errors_one.len(), 1, "{errors_one:?}");
        assert_eq!(errors_two, errors_one);
        assert!(changed_one.is_empty(), "{changed_one:?}");
        assert!(changed_two.is_empty(), "{changed_two:?}");
        assert_eq!(one.flat_biome, "nether_wastes");
        assert_eq!(two.flat_biome, "nether_wastes");
        assert_eq!(two.motd, "keep me");
        for (_, key, _) in PROPERTIES {
            assert_eq!(two.value_of(key),
                       one.value_of(key),
                       "{key} drifted on unreadable repeat");
        }
        assert_eq!(two.render_properties(),
                   one.render_properties());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn bh_config_reload_shadowed_file_value_named() {
        // A non-default file edit shadowed by env/CLI
        // applies neither on reload nor on restart; it
        // must be named with its shadower instead of
        // vanishing from changed + errors.
        let mut live = Config::default();
        live.apply("motd", "from env").unwrap();
        live.cli_port = Some(19199);
        live.port = 19199;
        let (fresh, errors, changed) = live.reload_from_text(
            "motd=file edit\nserver-port=19140\n",
            |name| (name == "VELORS_MOTD")
                .then(|| "from env".to_string()),
        );
        assert_eq!(fresh.motd, "from env");
        assert_eq!(fresh.port, 19199);
        assert!(errors.iter().any(|e|
            e.contains("motd=file edit")
                && e.contains("VELORS_MOTD")), "{errors:?}");
        assert!(errors.iter().any(|e|
            e.contains("server-port=19140")
                && e.contains("CLI port")), "{errors:?}");
        assert!(!changed.iter().any(|k| k == "motd"),
                "{changed:?}");
        // A generated default line shadowed by env stays
        // silent, and a file value that agrees with the
        // override is not shadowed at all.
        let (fresh, errors, _changed) = live
            .reload_from_text(
                "motd=velors Server\nserver-port=19132\n",
                |name| (name == "VELORS_MOTD")
                    .then(|| "from env".to_string()));
        assert_eq!(fresh.motd, "from env");
        assert!(errors.is_empty(), "{errors:?}");
        let (_fresh, errors, _changed) = live
            .reload_from_text(
                "motd=from env\n",
                |name| (name == "VELORS_MOTD")
                    .then(|| "from env".to_string()));
        assert!(errors.is_empty(), "{errors:?}");
        // The short env alias is named as the shadower
        // when it is the winning spelling.
        let (_fresh, errors, _changed) =
            Config::default().reload_from_text(
                "server-name=file name\n",
                |name| (name == "VELORS_NAME")
                    .then(|| "env name".to_string()));
        assert!(errors.iter().any(|e|
            e.contains("server-name=file name")
                && e.contains("VELORS_NAME")), "{errors:?}");
        // Rendered file states the precedence, and the
        // two wire/fallback comments say what is not
        // wired instead of implying delivery/enforcement.
        let rendered = Config::default().render_properties();
        assert!(rendered.contains(
            "VELORS_* env vars and --port override"));
        for (key, needle) in [
            ("texturepack-required",
             "No resource packs are sent yet"),
            ("compression-algorithm",
             "snappy is NOT implemented yet"),
        ] {
            let comment = PROPERTIES.iter()
                .find(|(_, k, _)| *k == key).unwrap().2;
            assert!(comment.contains(needle),
                    "{key}: {comment}");
        }
    }

    #[test]
    fn bh_config_name_list_bom_first_name_matches() {
        let dir = std::env::temp_dir().join(format!(
            "velors-names-bom-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("whitelist.txt"),
                       "\u{feff}Zuri\nEXBY\n").unwrap();
        assert_eq!(
            read_name_list_checked(&dir.join("whitelist.txt"))
                .unwrap(),
            vec!["zuri".to_string(), "exby".to_string()]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn bh_config_direct_write_env_cli_seed_guards() {
        // Direct field write bypassing apply()/clamp()
        // must not let world_dir() escape worlds/.
        let mut c = Config::default();
        c.data_dir = PathBuf::from("/srv/velors");
        c.level_name = "../../etc".to_string();
        let wd = c.world_dir();
        assert_eq!(wd.parent().unwrap(),
                   Path::new("/srv/velors/worlds"));
        assert_ne!(wd.file_name().unwrap(), "..");
        assert_eq!(c.value_of("level-name").unwrap(),
                   wd.file_name().unwrap().to_string_lossy());
        c.level_name = "..".to_string();
        assert_eq!(c.world_dir(),
                   PathBuf::from("/srv/velors/worlds/world"));

        // Empty VELORS_* does not shadow legacy
        // POCKETRUST_*; errors name the variable read.
        let mut c = Config::default();
        let errors = c.apply_env_from(|name| match name {
            "VELORS_MOTD" => Some(String::new()),
            "POCKETRUST_MOTD" => Some("legacy".to_string()),
            "VELORS_VIEW_DISTANCE" => Some("  ".to_string()),
            "POCKETRUST_VIEW_DISTANCE" =>
                Some("banana".to_string()),
            _ => None,
        });
        assert_eq!(c.motd, "legacy");
        assert_eq!(errors.len(), 1, "{errors:?}");
        assert!(errors[0].contains("POCKETRUST_VIEW_DISTANCE"),
                "{errors:?}");

        // parse_cli mirrors main.rs validation.
        let v = |a: &[&str]| -> Vec<String> {
            a.iter().map(|s| s.to_string()).collect()
        };
        let (dir, port, errors) =
            parse_cli(&v(&["--nogui", "19133"]));
        assert!(dir.is_none() && port == Some(19133)
                && errors.is_empty(), "{errors:?}");
        for (args, want_port) in [
            // Unknown flag errors; the bare port after
            // it still recovers (error is logged, not silent).
            (vec!["--prot", "19133"], Some(19133)),
            (vec!["19132", "19133"], Some(19132)),
            (vec!["--port=0"], None),
            (vec!["0"], None),
            (vec!["banana"], None),
            (vec!["--data-dir", "--nogui"], None),
            (vec!["--data-dir", "  "], None),
            (vec!["--data-dir="], None),
        ] {
            let (_, port, errors) = parse_cli(&v(&args));
            assert_eq!(port, want_port, "{args:?}");
            assert!(!errors.is_empty(), "{args:?}");
        }
        let (dir, _, errors) = parse_cli(&v(&[
            "--data-dir=/srv/a", "--data-dir", "/srv/b"]));
        assert_eq!(dir, Some(PathBuf::from("/srv/a")));
        assert_eq!(errors.len(), 1, "{errors:?}");
        // Flag-like dir stays available via the = form.
        let (dir, _, errors) =
            parse_cli(&v(&["--data-dir=-foo"]));
        assert_eq!(dir, Some(PathBuf::from("-foo")));
        assert!(errors.is_empty(), "{errors:?}");
        // A following real flag still parses after a
        // value-less --data-dir.
        let (_, port, errors) =
            parse_cli(&v(&["--data-dir", "--port", "19133"]));
        assert_eq!(port, Some(19133));
        assert_eq!(errors.len(), 1, "{errors:?}");

        // Valid BOM seed.txt for the same manual seed is
        // not rewritten.
        let dir = std::env::temp_dir().join(format!(
            "velors-seed-bom-manual-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let world = dir.join("worlds").join("world");
        std::fs::create_dir_all(&world).unwrap();
        std::fs::write(world.join("seed.txt"),
                       "\u{feff}4242\n").unwrap();
        let mut c = Config::default();
        c.data_dir = dir.clone();
        c.apply("level-seed", "4242").unwrap();
        c.resolve_world_seed().unwrap();
        assert_eq!(
            std::fs::read_to_string(world.join("seed.txt"))
                .unwrap(),
            "\u{feff}4242\n");
        let _ = std::fs::remove_dir_all(&dir);

        // Rendered comments state the silent clamps an
        // operator would otherwise trip over.
        let text = Config::default().render_properties();
        assert!(text.contains("clamped 12-64"), "{text}");
        assert!(text.contains("clamped 9-128"), "{text}");
        assert!(text.contains("clamped 1-1000"), "{text}");
    }

    #[test]
    fn bh_config_gen_options_thread_caps_cli_port_flag() {
        // gen_options canonicalises a direct world_type
        // write exactly as value_of("level-type") renders
        // it; before, "FLAT" rendered flat but generated
        // vanilla.
        let mut c = Config::default();
        for (raw, flat, void, rendered) in [
            ("FLAT", true, false, "flat"),
            ("superflat", true, false, "flat"),
            (" VOID ", false, true, "void"),
            ("empty", false, true, "void"),
            ("banana", false, false, "vanilla"),
            ("vanilla", false, false, "vanilla"),
        ] {
            c.world_type = raw.to_string();
            let g = c.gen_options();
            assert_eq!((g.flat, g.void), (flat, void), "{raw}");
            assert_eq!(c.value_of("level-type").as_deref(),
                       Some(rendered), "{raw}");
        }
        // Raw field untouched: gen_options is a view.
        assert_eq!(c.world_type, "vanilla");

        // Thread-count helpers enforce the documented
        // 256 cap on direct writes, not only clamp().
        c.threads = 99999;
        c.network_threads = 99999;
        c.chunk_generation_threads = 99999;
        c.entity_threads = 99999;
        assert_eq!(c.worker_threads(), 256);
        assert_eq!(c.network_thread_count(), 256);
        assert_eq!(c.chunk_thread_count(), 256);
        assert_eq!(c.entity_thread_count(), 256);
        c.threads = 0;
        assert!(c.worker_threads() >= 1);
        assert!(c.worker_threads() <= 256);

        // A value-less --port does not eat the next
        // flag: the data dir still parses, one error.
        let v = |a: &[&str]| -> Vec<String> {
            a.iter().map(|s| s.to_string()).collect()
        };
        let (dir, port, errors) = parse_cli(&v(&[
            "--port", "--data-dir", "/srv/velors"]));
        assert_eq!(dir, Some(PathBuf::from("/srv/velors")));
        assert!(port.is_none());
        assert_eq!(errors.len(), 1, "{errors:?}");
        let (_, port, errors) =
            parse_cli(&v(&["--port", "--nogui", "19133"]));
        assert_eq!(port, Some(19133));
        assert_eq!(errors.len(), 1, "{errors:?}");
        // Ordinary --port value still parses, and a
        // negative value is still an error, never a port.
        let (_, port, errors) =
            parse_cli(&v(&["--port", "19134"]));
        assert_eq!(port, Some(19134));
        assert!(errors.is_empty(), "{errors:?}");
        let (_, port, errors) =
            parse_cli(&v(&["--port", "-1"]));
        assert!(port.is_none());
        assert!(!errors.is_empty(), "{errors:?}");

        // Public enum parsers trim like apply() does.
        assert_eq!(parse_gamemode(" Creative "), Some(1));
        assert_eq!(parse_difficulty(" HARD "), Some(3));
    }

    #[test]
    fn bh_config_ascii_case_parsers_keep_spellings() {
        // The allocation-free eq_any_ascii_case parsers
        // accept exactly the old trim+lowercase spellings:
        // every alias, any ASCII case, surrounding space.
        for v in ["true", " YES ", "On", "1"] {
            assert_eq!(parse_bool(v), Some(true), "{v:?}");
        }
        for v in ["false", " NO ", "Off", "0"] {
            assert_eq!(parse_bool(v), Some(false), "{v:?}");
        }
        assert_eq!(parse_bool("truthy"), None);
        assert_eq!(parse_bool(""), None);
        for (v, want) in [
            (" PEACEFUL ", 0), ("P", 0), ("0", 0),
            ("Easy", 1), (" e ", 1), ("1", 1),
            ("NORMAL", 2), ("N", 2), ("2", 2),
            ("Hard", 3), (" h ", 3), ("3", 3),
        ] {
            assert_eq!(parse_difficulty(v), Some(want), "{v:?}");
        }
        assert_eq!(parse_difficulty("nightmare"), None);
        // GenerationEngine keeps the underscore forms the
        // old replace('_', "-") accepted, and only those.
        for v in ["bedrock", " BEDROCK ", "bedrock-go",
                  "Bedrock_Go"] {
            assert_eq!(GenerationEngine::parse(v),
                       Some(GenerationEngine::Bedrock), "{v:?}");
        }
        for v in ["java", " JAVA ", "velors-rust",
                  "Velors_Rust"] {
            assert_eq!(GenerationEngine::parse(v),
                       Some(GenerationEngine::Java), "{v:?}");
        }
        for v in ["", "bed_rock", "bedrock--go", "velorsrust"] {
            assert_eq!(GenerationEngine::parse(v), None, "{v:?}");
        }
        // BDS enum parsers: same spellings/case/trim.
        assert_eq!(
            ServerAuthoritativeMovement::parse(" FALSE "),
            Some(ServerAuthoritativeMovement::ClientAuth));
        assert_eq!(
            ServerAuthoritativeMovement::parse("True"),
            Some(ServerAuthoritativeMovement::ServerAuth));
        assert_eq!(
            ServerAuthoritativeMovement::parse(
                "Server-Auth-With-Rewind"),
            Some(ServerAuthoritativeMovement::
                ServerAuthWithRewind));
        assert_eq!(
            ServerAuthoritativeMovement::parse("client_auth"),
            None);
        assert_eq!(ChatRestriction::parse(" NONE "),
                   Some(ChatRestriction::None));
        assert_eq!(ChatRestriction::parse("Dropped"),
                   Some(ChatRestriction::Dropped));
        assert_eq!(ChatRestriction::parse("DISABLED"),
                   Some(ChatRestriction::Disabled));
        assert_eq!(ChatRestriction::parse("muted"), None);
        assert_eq!(CompressionAlgorithm::parse(" ZLIB "),
                   Some(CompressionAlgorithm::Zlib));
        assert_eq!(CompressionAlgorithm::parse("Snappy"),
                   Some(CompressionAlgorithm::Snappy));
        assert_eq!(CompressionAlgorithm::parse("NONE"),
                   Some(CompressionAlgorithm::None));
        assert_eq!(CompressionAlgorithm::parse("gzip"), None);
        assert_eq!(ContentLogLevel::parse(" ERROR "),
                   Some(ContentLogLevel::Error));
        assert_eq!(ContentLogLevel::parse("Warning"),
                   Some(ContentLogLevel::Warning));
        assert_eq!(ContentLogLevel::parse("INFO"),
                   Some(ContentLogLevel::Info));
        assert_eq!(ContentLogLevel::parse("Verbose"),
                   Some(ContentLogLevel::Verbose));
        assert_eq!(ContentLogLevel::parse("debug"), None);
        assert_eq!(
            ScriptDebuggerAutoAttach::parse(" DISABLED "),
            Some(ScriptDebuggerAutoAttach::Disabled));
        assert_eq!(ScriptDebuggerAutoAttach::parse("Connect"),
                   Some(ScriptDebuggerAutoAttach::Connect));
        assert_eq!(ScriptDebuggerAutoAttach::parse("LISTEN"),
                   Some(ScriptDebuggerAutoAttach::Listen));
        assert_eq!(ScriptDebuggerAutoAttach::parse("attach"),
                   None);
        // Non-ASCII lookalikes never folded before either
        // (to_ascii_lowercase leaves them untouched).
        assert_eq!(parse_bool("tru\u{00e9}"), None);
        assert_eq!(parse_difficulty("h\u{00e4}rd"), None);
    }

    #[test]
    fn bh_config_clamp_canonical_fast_paths_keep_semantics() {
        // The allocation-free clamp()/gen_options()
        // canonicalisation (typed parsers +
        // eq_any_ascii_case + set_canonical + the
        // already-clean identity fast path) accepts
        // exactly the old trim+lowercase spellings and
        // keeps every fallback: direct writes first.
        let mut c = Config::default();
        c.server_authoritative_movement = " FALSE ".into();
        c.chat_restriction = "Dropped".into();
        c.compression_algorithm = " SNAPPY ".into();
        c.content_log_level = "Verbose".into();
        c.script_debugger_auto_attach = "LISTEN".into();
        c.server_build_radius_ratio = "0.50".into();
        c.world_type = " SuperFlat ".into();
        c.log_timestamp_format = "DateTime".into();
        c.log_level = "WARNING".into();
        c.persistence_format = " NBT ".into();
        c.server_ip = " 127.0.0.1 ".into();
        c.flat_biome = " minecraft:desert ".into();
        c.checkerboard_biomes =
            " scale = +02 ; desert , 1 ".into();
        c.server_name = "a;b\nc".into();
        c.motd = "  hi\tthere  ".into();
        c.clamp();
        assert_eq!(c.server_authoritative_movement,
                   "client-auth");
        assert_eq!(c.chat_restriction, "dropped");
        assert_eq!(c.compression_algorithm, "snappy");
        assert_eq!(c.content_log_level, "verbose");
        assert_eq!(c.script_debugger_auto_attach, "listen");
        assert_eq!(c.server_build_radius_ratio, "0.5");
        assert_eq!(c.world_type, "flat");
        assert_eq!(c.log_timestamp_format, "datetime");
        assert_eq!(c.log_level, "warn");
        assert_eq!(c.persistence_format, "nbt");
        assert_eq!(c.server_ip, "127.0.0.1");
        assert_eq!(c.flat_biome, "desert");
        assert_eq!(c.checkerboard_biomes,
                   "scale=2;desert,plains");
        assert_eq!(c.server_name, "abc");
        assert_eq!(c.motd, "hithere");
        // Idempotent: a second clamp (the per-apply()
        // common case the fast paths serve) changes
        // nothing.
        c.clamp();
        assert_eq!(c.server_authoritative_movement,
                   "client-auth");
        assert_eq!(c.flat_biome, "desert");
        assert_eq!(c.checkerboard_biomes,
                   "scale=2;desert,plains");
        assert_eq!(c.server_name, "abc");
        assert_eq!(c.motd, "hithere");
        // Garbage keeps the old fallbacks, and the
        // invalid biome writes stay preserved (trimmed),
        // never reset to plains / no checkerboard.
        c.server_authoritative_movement = "banana".into();
        c.chat_restriction = "muted".into();
        c.compression_algorithm = "gzip".into();
        c.content_log_level = "debug".into();
        c.script_debugger_auto_attach = "attach".into();
        c.server_build_radius_ratio = "banana".into();
        c.world_type = "banana".into();
        c.log_timestamp_format = "banana".into();
        c.log_level = "banana".into();
        c.persistence_format = "banana".into();
        c.server_ip = "localhost".into();
        c.flat_biome = " banana ".into();
        c.checkerboard_biomes = " scale=99;desert ".into();
        c.clamp();
        assert_eq!(c.server_authoritative_movement,
                   "server-auth");
        assert_eq!(c.chat_restriction, "None");
        assert_eq!(c.compression_algorithm, "zlib");
        assert_eq!(c.content_log_level, "info");
        assert_eq!(c.script_debugger_auto_attach,
                   "disabled");
        assert_eq!(c.server_build_radius_ratio, "Disabled");
        assert_eq!(c.world_type, "vanilla");
        assert_eq!(c.log_timestamp_format, "time");
        assert_eq!(c.log_level, "info");
        assert_eq!(c.persistence_format, "both");
        assert_eq!(c.server_ip, "");
        assert_eq!(c.flat_biome, "banana");
        assert_eq!(c.checkerboard_biomes,
                   "scale=99;desert");
        // Identity cap/order unchanged: ';' stripped
        // before the 512-char take, and take(512)
        // still runs before trim (600 leading spaces
        // leave an empty motd, not "x").
        c.server_name = format!("{};y", "a".repeat(512));
        c.motd = format!("{}x", " ".repeat(600));
        c.clamp();
        assert_eq!(c.server_name, "a".repeat(512));
        assert_eq!(c.motd, "");
        c.motd = "x".repeat(600);
        c.clamp();
        assert_eq!(c.motd, "x".repeat(512));
        // gen_options spellings, incl. the namespaced
        // flat form and a non-ASCII lookalike that
        // to_ascii_lowercase never folded either.
        for (raw, flat, void) in [
            ("minecraft:flat", true, false),
            (" MINECRAFT:FLAT ", true, false),
            ("EMPTY", false, true),
            ("fl\u{00e4}t", false, false),
        ] {
            c.world_type = raw.to_string();
            let g = c.gen_options();
            assert_eq!((g.flat, g.void), (flat, void),
                       "{raw}");
        }
    }

    #[test]
    fn bh_config_duplicate_keys_java_aliases_lists_env() {
        // Repeated key: last value wins (vanilla), but
        // the shadowed earlier line is named, aliases
        // included; a clean file stays error-free.
        let mut c = Config::default();
        let errors = c.apply_properties_text(
            "motd=first\nwhite-list=false\nmotd=second\n\
             allow-list=true\n");
        assert_eq!(c.motd, "second");
        assert!(c.white_list);
        assert_eq!(errors.len(), 2, "{errors:?}");
        assert!(errors[0].contains("duplicate property 'motd'")
            && errors[0].contains("line 3")
            && errors[0].contains("line 1"), "{errors:?}");
        assert!(errors[1]
            .contains("duplicate property 'white-list'"),
            "{errors:?}");
        let mut clean = Config::default();
        let rendered = clean.render_properties();
        assert!(clean.apply_properties_text(&rendered)
            .is_empty());

        // Exact-semantics Java/Velors spellings parse;
        // unmodelled Java keys/level types still error.
        let mut c = Config::default();
        c.apply("generate-structures", "false").unwrap();
        assert!(!c.structures_enabled);
        c.apply("allow-end", "false").unwrap();
        assert!(!c.end_enabled);
        c.apply("level-type", "minecraft:flat").unwrap();
        assert_eq!(c.world_type, "flat");
        assert!(c.gen_options().flat);
        c.apply("level-type", "MINECRAFT:NORMAL").unwrap();
        assert_eq!(c.world_type, "vanilla");
        assert!(c.apply("level-type", "minecraft:amplified")
            .is_err());
        assert!(c.apply("rate-limit", "0").is_err());
        assert!(c.apply("max-tick-time", "60000").is_err());
        // Direct-write canonicalisation agrees.
        c.world_type = " Minecraft:Flat ".into();
        assert!(c.gen_options().flat);
        assert_eq!(c.value_of("level-type").as_deref(),
                   Some("flat"));

        // Name lists: order-preserving dedup, internal
        // whitespace collapsed to the compared form.
        let dir = std::env::temp_dir().join(format!(
            "velors-names-dedup-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("whitelist.txt"),
            "John  Doe\nzuri\nJOHN DOE # dup\n\tZuri\t\n",
        )
        .unwrap();
        assert_eq!(
            read_name_list_checked(&dir.join("whitelist.txt"))
                .unwrap(),
            vec!["john doe".to_string(), "zuri".to_string()]);
        let _ = std::fs::remove_dir_all(&dir);

        // Env data dir: trimmed, empty does not shadow
        // the legacy spelling.
        assert_eq!(
            env_any_from(
                &["VELORS_DATA_DIR", "POCKETRUST_DATA_DIR"],
                |name| match name {
                    "VELORS_DATA_DIR" =>
                        Some("  /srv/velors  ".to_string()),
                    _ => None,
                }),
            Some("/srv/velors".to_string()));
        assert_eq!(
            env_any_from(
                &["VELORS_DATA_DIR", "POCKETRUST_DATA_DIR"],
                |name| match name {
                    "VELORS_DATA_DIR" => Some("  ".to_string()),
                    "POCKETRUST_DATA_DIR" =>
                        Some("/legacy".to_string()),
                    _ => None,
                }),
            Some("/legacy".to_string()));
    }

    #[test]
    fn bh_config_tracked_alias_malformed_reload_env() {
        // The apply-only alias writes op-all-players:
        // duplicate lines in either spelling are named
        // (last wins), not silently shadowing.
        let mut c = Config::default();
        let errors = c.apply_properties_text(
            "op-all-players=false\n\
             default-player-permission-level=operator\n");
        assert!(c.op_all_players);
        assert_eq!(errors.len(), 1, "{errors:?}");
        assert!(errors[0]
            .contains("duplicate property 'op-all-players'")
            && errors[0].contains("line 2")
            && errors[0].contains("line 1"), "{errors:?}");
        let mut c = Config::default();
        let errors = c.apply_properties_text(
            "default-player-permission-level=operator\n\
             op-all-players=false\n");
        assert!(!c.op_all_players);
        assert_eq!(errors.len(), 1, "{errors:?}");
        assert!(errors[0]
            .contains("duplicate property 'op-all-players'"),
            "{errors:?}");

        // Malformed lines naming a real key pin it on
        // /reload like a bad value: missing '=', the
        // colon/space forms, and junk after the key
        // used to reset the key to the default beside
        // the error.
        let mut live = Config::default();
        live.apply("gamemode", "creative").unwrap();
        live.apply("view-distance", "9").unwrap();
        live.apply("motd", "keep me").unwrap();
        let (fresh, errors, changed) = live
            .reload_from_text(
                "gamemode\nview-distance: 12\nmotd hello\n",
                |_| None);
        assert_eq!(errors.len(), 3, "{errors:?}");
        assert_eq!(fresh.gamemode, 1);
        assert_eq!(fresh.view_distance, 9);
        assert_eq!(fresh.motd, "keep me");
        assert!(changed.is_empty(), "{changed:?}");
        let (fresh, errors, _changed) = live
            .reload_from_text(
                "gamemode creative=survival\n", |_| None);
        assert_eq!(errors.len(), 1, "{errors:?}");
        assert_eq!(fresh.gamemode, 1);
        // A valid line anywhere wins over the pin, in
        // either order; a malformed unknown key pins
        // nothing (absent keys take the default).
        for text in [
            "gamemode\ngamemode=spectator\n",
            "gamemode=spectator\ngamemode\n",
        ] {
            let (fresh, errors, _changed) =
                live.reload_from_text(text, |_| None);
            assert_eq!(errors.len(), 1, "{text}: {errors:?}");
            assert_eq!(fresh.gamemode, 3, "{text}");
        }
        let (fresh, errors, _changed) = live
            .reload_from_text("gamemod\n", |_| None);
        assert_eq!(errors.len(), 1, "{errors:?}");
        assert_eq!(fresh.gamemode, 0);

        // Env form of the alias: honoured, legacy
        // fallback behind an empty primary, and the
        // canonical spelling wins when both are set.
        let mut c = Config::default();
        // Secure public default: member, not operator.
        assert!(!c.op_all_players);
        assert!(!c.allow_cheats);
        assert!(!c.packet_log);
        let errors = c.apply_env_from(|name| {
            (name == "VELORS_DEFAULT_PLAYER_PERMISSION_LEVEL")
                .then(|| "member".to_string())
        });
        assert!(errors.is_empty(), "{errors:?}");
        assert!(!c.op_all_players);
        let mut c = Config::default();
        let errors = c.apply_env_from(|name| match name {
            "VELORS_DEFAULT_PLAYER_PERMISSION_LEVEL" =>
                Some(String::new()),
            "POCKETRUST_DEFAULT_PLAYER_PERMISSION_LEVEL" =>
                Some("visitor".to_string()),
            _ => None,
        });
        assert!(errors.is_empty(), "{errors:?}");
        assert!(!c.op_all_players);
        let mut c = Config::default();
        c.op_all_players = false;
        let errors = c.apply_env_from(|name| match name {
            "VELORS_DEFAULT_PLAYER_PERMISSION_LEVEL" =>
                Some("operator".to_string()),
            "VELORS_OP_ALL_PLAYERS" =>
                Some("false".to_string()),
            _ => None,
        });
        assert!(errors.is_empty(), "{errors:?}");
        assert!(!c.op_all_players);

        // A file value shadowed by the alias env var
        // is named with that shadower, in either file
        // spelling.
        for text in [
            "default-player-permission-level=member\n",
            "op-all-players=false\n",
        ] {
            let (fresh, errors, _changed) =
                Config::default().reload_from_text(
                    text,
                    |name| (name
                        == "VELORS_DEFAULT_PLAYER_PERMISSION_LEVEL")
                        .then(|| "operator".to_string()));
            assert!(fresh.op_all_players, "{text}");
            assert!(errors.iter().any(|e|
                e.contains("op-all-players=false")
                    && e.contains(
                        "VELORS_DEFAULT_PLAYER_PERMISSION_LEVEL")),
                "{text}: {errors:?}");
        }
    }

    #[test]
    fn bh_config_checkerboard_entry_refuses_non_checkerboard_json() {
        // A non-checkerboard JSON definition is a valid
        // biome-source selection (apply + source accept
        // it), but it has no checkerboard entry: entry
        // used to report its possible ids at a fabricated
        // scale 0, so a caller building a board from the
        // tuple sampled a scale-0 checkerboard instead
        // of the fixed biome the operator chose.
        let fixed = "{\"type\":\"minecraft:fixed\",\
                     \"biome\":\"minecraft:desert\"}";
        let mut c = Config::default();
        c.apply("checkerboard-biomes", fixed).unwrap();
        assert_eq!(c.checkerboard_source().unwrap()
                       .unwrap().possible_bedrock_ids(),
                   vec![2]);
        let err = c.checkerboard_entry().unwrap_err();
        assert!(err.contains("not a checkerboard")
                    && err.contains("checkerboard_source()"),
                "{err}");
        // Same refusal for a direct field write.
        let mut direct = Config::default();
        direct.checkerboard_biomes = fixed.into();
        assert!(direct.checkerboard_entry().is_err());
        assert!(direct.checkerboard_source().unwrap()
                    .is_some());
        // A checkerboard JSON definition still reports
        // its real entry, as does the properties grammar.
        let mut board = Config::default();
        board.apply(
            "checkerboard-biomes",
            "{\"type\":\"minecraft:checkerboard\",\
             \"scale\":2,\"biomes\":[\
             \"minecraft:desert\",\"minecraft:plains\"]}")
            .unwrap();
        assert_eq!(board.checkerboard_entry().unwrap(),
                   Some((vec![2, 1], 2)));
        board.apply("checkerboard-biomes",
                    "scale=2;desert,plains").unwrap();
        assert_eq!(board.checkerboard_entry().unwrap(),
                   Some((vec![2, 1], 2)));
    }

    #[test]
    fn bh_config_reload_punctuation_junk_key_pins_running() {
        // Punctuation attached to a real key still
        // names it: these lines error, but /reload
        // must keep the running values instead of
        // resetting them to the defaults beside the
        // errors (the whitespace/colon-only candidate
        // split pinned none of them). The apply-only
        // alias folds to op-all-players here too.
        let mut live = Config::default();
        live.apply("gamemode", "creative").unwrap();
        live.apply("view-distance", "9").unwrap();
        live.apply("motd", "keep me").unwrap();
        live.apply("op-all-players", "false").unwrap();
        let (fresh, errors, changed) = live
            .reload_from_text(
                "gamemode?=survival\n\
                 view-distance,=12\n\
                 motd;hello\n\
                 default-player-permission-level?=operator\n",
                |_| None);
        assert_eq!(errors.len(), 4, "{errors:?}");
        assert_eq!(fresh.gamemode, 1);
        assert_eq!(fresh.view_distance, 9);
        assert_eq!(fresh.motd, "keep me");
        assert!(!fresh.op_all_players);
        assert!(changed.is_empty(), "{changed:?}");
        // A valid line anywhere still wins over the
        // pin, and an extended unknown key pins
        // nothing (absent keys take the default).
        let (fresh, errors, _changed) = live
            .reload_from_text(
                "gamemode?=survival\ngamemode=spectator\n",
                |_| None);
        assert_eq!(errors.len(), 1, "{errors:?}");
        assert_eq!(fresh.gamemode, 3);
        let (fresh, errors, _changed) = live
            .reload_from_text(
                "gamemode-extra=survival\n", |_| None);
        assert_eq!(errors.len(), 1, "{errors:?}");
        assert_eq!(fresh.gamemode, 0);
    }
}
