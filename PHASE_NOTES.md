# Phase Notes

Design decisions, guiding references, and self-review outcomes per development phase.

## Phase 2 — Login & session (`velors-protocol` codecs, `velors-player`)

**Delivered:** the full pre-game pipeline — batch framing, compression
negotiation, certificate-chain login verification, the ECDH→AES encryption
handshake, the resource-pack sequence, and PlayStatus — wired into the server
binary so a connection now runs a real login instead of being held open. The
WaterdogPE proxy path is designed in (not bolted on): `Session::new_proxied`
trusts upstream Xbox auth and drops downstream encryption, matching WaterdogPE's
default transport, gated by the `[network.proxy]` trusted-IP allowlist.

**References followed:** pmmp/BedrockProtocol + minecraft-data's 1.21.50 dump for
every packet layout (protocol 766); gophertunnel for the encryption scheme
(AES-256-CTR + SHA-256 trailer, key = `SHA256(salt‖ECDH)`) and login parse;
pmmp `ProcessLegacyLoginTask`/`AuthJwtHelper` for chain verification (Mojang root
anchor, ES384, chain-key continuity, 60s clock drift); pmmp `NetworkSession` for
the login→handshake→pack→success ordering; bedrock-rs `bedrock_network` for the
compression method-id framing.

**bedrock-rs usage protocol:** bedrock-rs provides these primitives, but its
protocol crate targets other versions and its codecs are macro-generated against
its own type system. Per the protocol, the *behavior* was reused (compression
framing, encryption math, batch layout — each credited in module docs) while the
1.21.50 packet definitions and the login state machine were written against the
authoritative pmmp/minecraft-data references, since that is the feature surface
Velors must match.

**Key design decisions:**

- **Sans-I/O login state machine.** `LoginSequence` consumes decoded packets and
  emits an ordered `LoginAction` list (`Send`, `EnableCompression`,
  `EnableEncryption`, `Complete`, `Disconnect`); the `Session` driver applies
  them, flushing queued sends *before* each codec transition so a packet is never
  retroactively re-encoded. This is what makes the tricky ordering correct: the
  last uncompressed packet is NetworkSettings, and ServerToClientHandshake goes
  out unencrypted immediately before encryption turns on.
- **Malformed input never panics.** Every decode failure or out-of-sequence
  packet becomes a `Disconnect` action with a logged reason; length prefixes are
  capped, VarInts are width-bounded, and decompression is size-capped — the
  packet-robustness rule holds from the first byte.
- **Pluggable trust anchor.** `verify_login_chain` takes a `TrustAnchor`
  (Mojang for production, a custom key for the proxy path or tests), so the same
  verified path serves direct and proxied clients and stays unit-testable without
  Mojang's live keys.
- **Version constants stay centralized.** NetworkSettings/Login/PlayStatus all
  read `velors_protocol::version`; a protocol bump still touches one file.

**Forward-aware:** the `GamePacket` trait + header codec are the extension point
for every world/gameplay packet in later phases; `SessionOutcome::Complete`
hands Phase 3 the `VerifiedLogin` to build the player from; the codec's
compression/encryption state is exactly what StartGame and chunk packets will
flow through unchanged.

**Acceptance verified:** the login flow is driven end-to-end by a scripted client
in tests — a full unencrypted login, a full **encrypted** login (real P-384 ECDH
on both sides, AES round-tripping every post-handshake packet), Mojang-anchor
rejection of a self-rooted chain, and the outdated-client PlayStatus path — plus
codec round-trips (raw/compressed/encrypted), tampering rejection, and the crypto
unit tests (chain forgery/expiry/substitution, trailer tampering, handshake
interop). 96 workspace tests green; the live binary still serves its MOTD and now
logs real login completions. *(Reaching the client's "Building terrain" screen
also needs StartGame, which is Phase 3; Phase 2 delivers everything up to that
handoff.)*

**Self-review:** correctness — the encrypted end-to-end test is the strongest
signal: independent client/server crypto that must agree bit-for-bit or every
packet fails. Performance — login is a once-per-session cost; the hot per-packet
path is buffer moves (no clones of packet bodies through the codec). Memory —
all inbound lengths capped (string, batch count, packet size, decompressed size,
chain length). API — `Session` is a 4-method surface; the login internals are
private. Extensibility — new packets implement one trait; the proxy path and
custom anchors already have seams. Debt noted: skin/client-data claims are
verified but not yet parsed into a player profile (Phase 3/6); pack *chunk*
serving is deferred to Phase 12 (we serve zero packs, so clients reach
"have all" directly).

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
