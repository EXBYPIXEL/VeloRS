# bedrock-sidecar — Bedrock worldgen as a separate process

A small Go program that imports the [Bedrock](https://github.com/bedrock-bedrock/worldgen)
world-generation library and serves generated Bedrock chunks
(overworld, nether, end) to velors over stdin/stdout. The Rust
client is `src/bedrock_sidecar.rs` (std-only) and **is wired into
the server** (not dead code): `worldgenerator=bedrock` selects
it and is the resting default — a first interactive run asks
once (empty answer = `bedrock`, choice saved to
`server.properties`), non-interactive runs take `bedrock`
without asking — while `worldgenerator=java` selects the
in-process Velors-copy Rust generator instead. The key is
restart-only. Wiring alone does not ship Bedrock generation:
see the shipping blocker below.

## Shipping status

- **Shipping blocker: wired, but the Bedrock payload is not
  bundled.** Out of the box — desktop or APK — there is no
  sidecar binary and no Bedrock registry data in the shipped
  tree, and no automatic download/build on first start. So
  the default `bedrock` selection currently falls back to
  the `java` generator (loudly, see below) until an operator
  builds/installs the sidecar on desktop; on Android there
  is not even that path yet. Do not describe a stock build
  as generating with Bedrock until the payload actually ships
  (or is fetched) and a real run/phone test proves it.
- **Server wiring: present.** Under `worldgenerator=bedrock`, the
  server warms up the shared sidecar client at startup (spawn +
  hello off the startup path, bedrock only) and routes
  normal overworld, nether and end chunk generation through it.
  Generated chunks are downgraded from Bedrock's 1.26.70 registry to
  velors' 1.21.50 registry with the substitute tables below; those
  tables are embedded in the Rust binary. Flat, void and
  checkerboard worlds, disabled dimensions and generation toggles
  the sidecar cannot honour stay on, or fall back to, the `java`
  path. A missing, crashed or timed-out sidecar also falls back to
  `java`, with a loud log and a 60-second retry cooldown; it is not
  a silent substitution, but it does mean selecting `bedrock` alone
  does not prove Bedrock produced a given chunk.
- **Desktop payload: operator-built, not bundled.** This folder
  ships the Go wrapper source, `install.sh`, tests, substitute
  tables and Bedrock license files. It does **not** ship a prebuilt
  `bedrock-sidecar`, the Bedrock checkout or its registry data:
  `.bedrock/`, `bedrock-sidecar` and `gen-substitutes` are gitignored
  local build artifacts. There is currently no automatic
  download/build on first server start. An operator must run
  `install.sh` (requiring git, Go and network access) or provide an
  existing binary/data directory through `BEDROCK_SIDECAR_BIN` and
  `BEDROCK_DATA_DIR` / `BEDROCK_WORLDGEN_DIR`. Without that step, the
  default `bedrock` selection logs the missing sidecar and uses the
  `java` fallback described above.
- **Android/APK: not shipped yet.** The manifest already sets
  `android:extractNativeLibs="true"`, but the tree and the current
  `dist/velors.apk` contain no `libbedrock_sidecar.so`, no
  Bedrock registry-data assets/extraction step, no native-library-dir
  spawn wiring and no Bedrock license assets. The Android section
  below is therefore still a packaging plan, not a description of
  the current APK. No phone-tested Bedrock-in-APK claim is made here.

## Why a sidecar process

- **License separation.** Bedrock is PolyForm Noncommercial 1.0.0 with
  additional permissions (running a server, even a monetized one,
  is a permitted purpose; plugins that only call its public API may
  be licensed freely; the engine itself may never be sold). velors
  is LGPL-3.0-or-later. Bedrock code is therefore **never vendored
  into this repo**: `install.sh` clones the pinned Bedrock commit at
  install time and builds this wrapper against it as a library.
  The Bedrock terms travel with the binary: `LICENSE.bedrock`,
  `NOTICE.bedrock.md`, `ADDITIONAL-PERMISSIONS.bedrock.md` in this
  folder. Anyone redistributing a built sidecar must include them.
- **Crash isolation.** A worldgen panic or hang cannot take the
  server down; the Rust client reports it as a loud error with the
  sidecar's stderr tail, and can restart the process.
- **Version skew.** Bedrock tracks the newest Bedrock version
  (pinned commit: 1.26.70, 25047 block states / 1507 names / 90
  biomes); velors' registry is 1.21.50 (15162 states / 1253 names /
  87 biomes). The substitute tables below translate between them.

Pinned Bedrock commit: `995e1f2cec685921d338e57bfd71684ae37ca4b1`
(`internal/bedrockreg.PinnedCommit`). Bump it deliberately: re-run
the generator, review the diff, re-run the IPC tests.

## Build (desktop)

```sh
cd tools/bedrock-sidecar
./install.sh          # clones pinned Bedrock into ./.bedrock/worldgen, builds ./bedrock-sidecar
python3 test_ipc.py ./bedrock-sidecar 12345
python3 scan_ipc.py ./bedrock-sidecar 12345   # proves loot BE / entity records
```

Requirements: git, Go ≥ 1.26 (or older Go with `GOTOOLCHAIN=auto`),
network for the clone and Bedrock's module dependencies
(`bedrock-data`, `world`). For local development `.bedrock/worldgen`
may be a symlink to an existing clone; `install.sh` leaves symlinks
alone. The registry data files the sidecar reads at runtime
(`block_palette.nbt`, `block_types.json`, `block_light.json`,
`block_translucency.json`, `biomes.json`) live in the Bedrock
checkout at `overworld/testdata/` — keep `.bedrock/` next to the
binary, or pass `--data-dir`, or set `BEDROCK_DATA_DIR` /
`BEDROCK_WORLDGEN_DIR`. Missing data is a startup error listing every
path tried, never a silent fallback.

## Android / jniLibs

The APK cannot spawn a loose executable from app storage the way
desktop can; the sidecar must ship as a native library:

1. Cross-compile per ABI with `CGO_ENABLED=0`:
   `GOOS=android GOARCH=arm64 go build -trimpath -ldflags="-s -w" -o libbedrock_sidecar.so .`
   (and `GOARCH=arm`/`amd64` if those ABIs ship). It is a PIE
   executable in `.so` clothing; Android only extracts files named
   `lib*.so` from `jniLibs/<abi>/`.
2. Place it in `jniLibs/arm64-v8a/libbedrock_sidecar.so` so it lands
   as a real executable file in `nativeLibraryDir`; the manifest
   already sets `android:extractNativeLibs="true"`. Spawn it from
   there via the Rust client (`SidecarConfig.program`). Note the
   current shared-client discovery (`discover_sidecar`) only
   looks for a `bedrock-sidecar` binary beside the velors
   executable / under `tools/bedrock-sidecar/` (or
   `BEDROCK_SIDECAR_BIN`); it does not yet know the
   `nativeLibraryDir` / `libbedrock_sidecar.so` name, so this
   spawn wiring still has to be written.
3. Registry data: the five `overworld/testdata` files must ship as
   APK assets and be extracted to app-private storage on first
   run, then passed via `--data-dir`. They are Mojang-derived BDS
   exports that come with the Bedrock checkout (see `NOTICE.bedrock.md`,
   "Mojang data" — not covered by the Bedrock license); shipping them
   inside the APK is a distribution decision for EXBY, same class
   as the vanilla bundle fetch. Alternative: download at first run
   like `bundle_fetch`.
4. Include `LICENSE.bedrock`, `NOTICE.bedrock.md` and
   `ADDITIONAL-PERMISSIONS.bedrock.md` in the APK assets / about
   screen. Required Notice lines must reach anyone who gets a copy.
5. Size: desktop binary ≈ 18.6 MB unstripped, less with `-s -w`;
   measure the arm64 build before committing to it in the APK.

Apart from the existing `extractNativeLibs` manifest flag, these
Android packaging steps are not done yet; this section is the plan,
not a claim about the current APK.

## IPC protocol

Length-prefixed binary frames over stdin/stdout (u32 LE length +
payload, payload[0] = type). Requests: hello, generate
(dimension, seed, chunk_x, chunk_z), registry dump, shutdown.
Chunk responses are palette-encoded per subchunk (block-state
runtime hashes — the same FNV-1a hashes velors `codec::block_hash`
computes — plus biome ids), with the waterlogged bitmap, block
entities (loot table + seed + full data JSON), entity spawn
records and pending block ticks. Full byte-level spec: top of
`main.go`. Requests may be answered out of order (request ids
correlate); generation is concurrent inside the sidecar.

## Substitute tables (multi-version)

`substitutes/blocks-1.26.70-to-1.21.50.tsv` and
`substitutes/biomes-1.26.70-to-1.21.50.tsv` are **generated from
the two real registries** by `cmd/gen-substitutes`, never
hand-written:

```sh
go build -o gen-substitutes ./cmd/gen-substitutes
./gen-substitutes -velors-biomes substitutes/velors-biomes-1.21.50.tsv
# -velors-registry defaults to ../../data/block_registry.txt
# exits non-zero if any block needs the placeholder fallback,
# unless -allow-placeholder is passed explicitly
```

`substitutes/velors-biomes-1.21.50.tsv` is a snapshot of
`src/biome_params.rs` `BEDROCK_DEFINITION_BIOMES` (87 rows;
cave biomes 187/188/190 from `live48::biome::CAVE_BIOMES`,
`BIOME_BADLANDS_PLATEAU`=39). Regenerate it when that table changes.

Current diff (1.26.70 → 1.21.50), every row provenance-tagged:

| direction | exact (implicit) | same-name | family | curated | placeholder |
|---|---|---|---|---|---|
| downgrade (new→old client) | 13668 | 6206 | 3070 | 2103 | **0** |
| upgrade (old client→new) | 13668 | 1491 | 0 | 3 | 0 uncovered |

- 255 block names / 5173 states are new in 1.26.70; 1 name
  (`minecraft:chain`, renamed `iron_chain`) was removed.
- *same-name*: state doesn't exist on the other side; target is
  the same block's state with the most matching properties,
  including renamed-key equivalences (`minecraft:cardinal_direction`
  ↔ `direction`, `minecraft:facing_direction`/`block_face` ↔
  `facing_direction`, `minecraft:vertical_half` ↔ `upside_down_bit`,
  `creaking_heart_state` ↔ `active`). Connection props
  (`minecraft:connection_*`, `minecraft:corner`, `redstone_*`) are
  dropped — old clients compute connections themselves.
- *family*: longest old block name that is a `_`-boundary
  suffix/prefix of the new name (`copper_chest`→`chest`,
  `black_concrete_slab`→`black_concrete`), then same-name state
  matching inside it.
- *curated*: explicit name→name decisions in
  `cmd/gen-substitutes/main.go` for new families (poplar→oak wood
  set, sulfur/cinnabar stone sets, shelves→slabs, …). Targets are
  validated against the destination registry at generation time.
- *placeholder*: `minecraft:stone` fallback so an old client gets
  a known solid block instead of a protocol error. Currently zero;
  the generator fails loudly when a future Bedrock bump introduces
  uncovered blocks.
- Upgrade has no placeholder: an old block with no new counterpart
  gets no row and the Rust strict lookup errors (fail-closed).
- Biomes: 87 exact, 3 curated downgrades (`sulfur_caves` and
  `ice_caves` → `dripstone_caves`, `dappled_forest` → `forest`).
- Headers carry both registry fingerprints (FNV-1a-64 over sorted
  state hashes); `SubstituteTable::validate` in Rust refuses a
  table whose fingerprints don't match the live registries, and
  checks full coverage both ways.
- Version chaining: `SubstituteChain` applies one table per
  version step (ViaVersion-style). Adding a version = generating
  one more table file; a missing link is an error, not a skip.

## Files

- `main.go` — sidecar process + IPC protocol spec
- `internal/bedrockreg/` — Bedrock registry loading, pinned commit
- `internal/velorsreg/` — velors `block_registry.txt` parser
  (mirrors `src/registry.rs`) + Bedrock block hash
- `cmd/gen-substitutes/` — table generator (diff + rules above)
- `substitutes/` — generated tables + velors biome snapshot
- `install.sh` — desktop clone+build at install time
- `test_ipc.py` / `scan_ipc.py` — real IPC tests with numbers
- `LICENSE.bedrock`, `NOTICE.bedrock.md`, `ADDITIONAL-PERMISSIONS.bedrock.md`
- Rust client: `../../src/bedrock_sidecar.rs`
