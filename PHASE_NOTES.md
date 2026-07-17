# Phase Notes

Design decisions, guiding references, and self-review outcomes per development phase.

## Phase 0 — Skeleton (workspace, config system, CI, logging)

**Delivered:** Cargo workspace (`velors-config`, `velors-telemetry`, `velors-protocol`
seed, `velors` binary), CI (fmt, clippy `-D warnings`, test), GPL-3.0 license +
`CREDITS.md`, and the full layered configuration system.

**References followed:** Pumpkin's `pumpkin-config` for per-section typed structs with
`serde(default)` + validation; PocketMine-MP's `pocketmine.yml`/`server.properties`
and BDS `server.properties` for the knob surface (every meaningful knob has an
equivalent, plus Velors-specific layers). The layering/provenance/migration/preset
machinery has no direct equivalent in the references — designed here, tested heavily.

**Key design decisions:**

- **Schema as single source of truth.** `velors-config/src/schema.rs` holds one
  `KeyMeta` per leaf key (doc line + hot-reload class). The generated default file,
  `--print-config`, unknown-key detection with "did you mean" suggestions, and reload
  classification all derive from it. Tests enforce exact sync with the typed model in
  both directions, plus TOML-header contiguity, so drift fails CI.
- **Provenance-tracked merging.** Layers merge as TOML trees (defaults → preset →
  `velors.toml` → `conf.d/*.toml` → `VELORS__*` env → `--set`); each leaf records its
  last writer. Env vars and CLI sets are individual single-key layers so each keeps
  its own attribution.
- **Preset below user keys.** The effective `preset` is pre-scanned across user layers
  (highest precedence wins), then its overlay is merged *before* any user keys, so
  users can override any preset value and `--print-config` attributes preset-applied
  values to the preset.
- **Migration engine ships before the first migration.** `config-version = 1` is
  current; the chain/backup/rewrite machinery is exercised by tests with synthetic
  steps. Comment preservation on migrated files is deferred to `toml_edit` when the
  first real migration ships (noted in code).
- **Version constants centralized from day one.** `velors-protocol/src/version.rs`
  exists already; `velors-config`'s default `protocol.versions` reads it rather than
  hard-coding a string.
- **Size-based log rotation.** `tracing-appender` only rotates by time; operators
  configure `rotate-max-size-mb`/`rotate-keep`, so `velors-telemetry` implements a
  size-rotating writer behind tracing's non-blocking channel (log I/O never stalls
  the future tick loop).

**Forward-aware hooks for later phases:** `reload::diff` classification is ready for
`/velors reload` (Phase 9–10) and a file watcher; `world_overrides` is ready for
velors-world (Phase 4); `LoadedConfig.merged` + provenance feed the mdBook config
reference generator; `[network.proxy]` exists now so Phase 2's login layer designs
against it; the tokio runtime honors `[performance] async-io-threads` and is where the
Phase 1 listener attaches.

**Acceptance verified:** binary starts, generates the commented default file on first
run, loads layered config (file + drop-in + env + CLI demonstrated), prints banner and
version line; `--print-config` shows merged values each annotated with its source;
`--check-config` exits non-zero on range violations and unknown keys with helpful
messages.

**Self-review:** correctness — 36 tests cover precedence, provenance, presets,
unknown keys/suggestions, shape errors, collected validation, migration
backup/rewrite/future-version refusal, world overrides, reload classification,
generated-file round-trip, rotation; two real bugs found and fixed by tests before
first commit (TOML section re-opened by generator; rotation data-conservation
misassumption). Performance — config work is startup-only; log path is non-blocking;
no allocations in any per-tick path yet. Memory — plain-data config, cheap clones by
design. API consistency — one loader entry point, typed errors per failure mode.
Extensibility — new keys require touching model + schema and nothing else, enforced
by tests. Debt noted: migrated files lose comments until `toml_edit` lands.
