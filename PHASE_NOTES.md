# Phase Notes

Design decisions, guiding references, and self-review outcomes per development phase.

## Phase 1 — RakNet transport (`velors-raknet`)

**Delivered:** the full RakNet 11 transport — offline handshake (unconnected
ping/pong with MCPE MOTD, open connection 1/2 with MTU negotiation), frame sets,
ACK/NAK, all reliability/ordering/sequencing modes, split packets, congestion
control, keepalive, timeouts — plus tokio drivers (listener + per-connection
tasks) and MOTD wiring in the server binary.

**bedrock-rs usage protocol applied:** bedrock-rs delegates RakNet to its sibling
`raknet`/`raknet-tokio` crates (Apache-2.0). Per the "fix, don't abandon" rule the
crates were **vendored** into `velors-raknet` (commit `798654f`, license retained)
rather than depended on by git URL, because correctness fixes were needed *inside*
the state machines. RakLib and go-raknet were the behavioral authorities for every
fix; each is listed in the crate-root doc comment. The fixes found by review:

- ACK/NAK ranges decoded exclusively → last sequence of every range silently
  dropped (permanent retransmissions). Now inclusive + expansion cap.
- Keepalive `ConnectedPing` was serialized but never sent.
- Late datagrams rewound the receive window → spurious NAK storms. The window is
  now monotonic with a seen-set; duplicates are re-ACKed and dropped.
- No reliable-index dedup → reliable frames could deliver twice. Added the
  RakLib-style reliable window; stale sequenced frames are dropped instead of
  corrupting the sequence index.
- Split reassembly was unbounded (memory DoS) → part-count and concurrent-split
  caps, malformed split headers error out.
- Same-sequence retransmits double-counted congestion in-flight bytes, starving
  the send window over time → retransmits now repackage frames into new
  datagrams with truthful accounting (Karn's rule on RTT sampling).
- `max_connections` was stored but never enforced → NoFreeIncomingConnections;
  duplicate handshakes from connected peers → AlreadyConnected; half-open
  retries get reply2 idempotently; per-IP session caps; offline packet flood
  blocking; half-open handshake pruning.
- Closed sessions were never removed from the server's address map → the same
  address could never reconnect (fatal for WaterdogPE transfers). The io driver
  now feeds session-closed events back to the server state machine.

**Forward-aware:** `RakConnection` delivers opaque reliable byte buffers — exactly
what Phase 2's batch/compression/login layer consumes; the MOTD refresh loop reads
a shared online-player counter the session layer will own; `[network]` config
(mtu, timeout, per-IP caps) already drives the listener.

**Acceptance verified:** 59 tests green including a real-UDP full handshake +
reliable echo (with split reassembly both directions) and an unconnected
ping/pong; live check against the running binary returned
`MCPE;A Velors Server;766;1.21.50;0;100;<guid>;velors.dev;Survival;1;<port>;0;` —
the string a Bedrock client's server list renders.

**Self-review:** correctness — the deterministic loss/reorder simulation covers
ordered delivery under 33% datagram loss, duplicate suppression, the NAK-storm
regression, and hostile-input rejection; codecs have round-trip + malformed-input
tests. Performance — sans-I/O cores allocate per-datagram only (Box<[u8]> moves,
no copies through the channels); known debt: `socket.send_to().await` in the
listener loop serializes sends (fine at Phase 1 scale, revisit with a dedicated
send task + batching before load testing). Memory — every inbound queue is
bounded (recv window, ordered queue, splits, ACK expansion, outbound byte cap).
API — the io surface is 4 types; vendored interior docs are filled in as modules
get rewritten. Extensibility — cookie handling, IPv6 dual-stack, and per-session
config knobs already have hooks.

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
