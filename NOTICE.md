# Notices

Bedrock Horizon (this tree, version 0.0.0-beta) is built on the
velors Bedrock core and is licensed under LGPL-3.0-or-later (see
LICENSE). Per-file provenance — what is vendored, what is a shim,
what is adapted/rewritten, and what is actually wired into the
server — is audited in [PROVENANCE.md](PROVENANCE.md). This file is
the licence/attribution record; PROVENANCE.md is the wiring record.
If they ever disagree, both are wrong until reconciled.

## Horizon — vendored crates (`crates/`)

The following crates under `crates/` are vendored copies of code
from [Horizon](https://github.com/horizon-rust/horizon), a Rust
reimplementation of Minecraft Java Edition, licensed under the GNU
Lesser General Public License v3 or later (LGPL-3.0-or-later),
brought in with only `Cargo.toml` workspace references adjusted
(verbatim status as recorded at import; not re-diffed file-by-file
against upstream in the 2026-12-15 audits — see PROVENANCE.md):

`horizon-core`, `horizon-world`, `horizon-simd`, `horizon-assets`,
`horizon-threads`, `horizon-guest-stack`, `horizon-mod-api-macros`,
`horizon-gameplay`, `horizon-items`, `horizon-command`,
`horizon-client-core`, `horizon-mod-runtime`, `horizon-engine-slots`.

Of these, `horizon-core`, `horizon-world`, `horizon-gameplay`,
`horizon-items` and `horizon-command` are direct dependencies of
the Bedrock server package; the rest reach the server dependency
graph transitively through them and the shims below (wiring tiers
in PROVENANCE.md; crate list re-verified against disk
2026-12-15, all 17 code crates in the server dependency graph).
Being in the dependency graph is not the same as being called on a
live path — most direct gameplay calls in `src/entities.rs` /
`src/villager.rs` sit behind `#[cfg(bedrock_horizon_gameplay)]`,
which the root `build.rs` now turns ON by default for every build
of the server package (opt-out for bisect/fallback comparison
only: `BH_NO_HORIZON_GAMEPLAY=1`), but compiled-in is not live:
the gated systems with a real caller remain narrow (see
PROVENANCE.md) — and attribution here applies regardless of
whether the server calls a crate yet.

Each crate under `crates/` (vendored and shim alike, including the
language-assets-only `horizon-client`) now carries its own
`LICENSE` file: the LGPL-3.0-or-later text copied verbatim from
the repo-root LICENSE (2026-12-15, DOCS-LICENSE lane), so the
licence travels with the code. This NOTICE.md remains the
attribution record for what came from where.

## Horizon — adaptation shims (`crates/`, not upstream copies)

`horizon-client-lib`, `horizon-mod-vocab` (depended on as
`mod_api`), `horizon-mod-package`, and `horizon-protocol` are
hand-written/mixed adaptation shims that keep upstream crate names
so vendored Horizon crates compile in a Bedrock server tree. They
contain some copied/adapted Horizon records (LGPL-3.0-or-later,
attributed in their file headers) alongside original stub code, and
they are **not** copies of the upstream crates of the same name.
Their stub limits are documented in each crate's `src/lib.rs` and
summarised in PROVENANCE.md. `crates/horizon-client/` is not a
crate and contains no code: only the 87 Horizon language JSON
files copied verbatim from upstream
`crates/horizon-client/assets/horizon/lang/` (plus its README and
LICENSE), excluded from the workspace in the root `Cargo.toml`
and included by `horizon-client-core` via relative path; no
Horizon renderer/client code is vendored.

`horizon-client-lib` and `horizon-mod-vocab` are direct root
dependencies of the server package; `horizon-mod-package` and
`horizon-protocol` reach it transitively. That does not make them
upstream copies — the stub limits above still apply.

`src/horizon_adapter.rs` is original glue code in this tree that
calls the vendored `horizon-core`/`horizon-world`/`horizon-items`
crates and the `mod_api` shim, and maps Bedrock 1.21.50 ids to the
Java ids those crates use.

## Horizon — adapted logic in `src/`

No `src/*.rs` gameplay file is a verbatim Horizon copy. The
following adapted/rewritten systems derive from Horizon code/tables
(LGPL-3.0-or-later) harmonised to Bedrock 1.21.50 values and state
names, with attribution also in the source file headers:

- World generation (`src/vanilla_noise.rs`, `src/terrain_splines.rs`,
  `src/density.rs`, `src/biome_params.rs`, generation wiring in
  `src/worldgen.rs`): independent implementation of the published
  vanilla algorithm and datapack values, written after studying
  Horizon's architecture. No Horizon code is copied in those
  modules (see their headers and `docs/GENERATION.md`).
- Tree generation in `src/worldgen.rs` (trunk/foliage placers,
  decorators, mangrove root placer, minimum-size clipping): adapted
  directly from Horizon's
  `crates/horizon-world/src/worldgen/tree.rs`, `tree/trunk.rs`,
  `tree/foliage.rs`, `tree/decorator.rs`
  (horizon-rust/horizon @ 350c892).
- Jigsaw structure assembly in `src/jigsaw.rs` and terrain-matching
  placement in `src/structures.rs` (junction-height projection,
  per-column gravity, name-checked attachment, target-then-fallback
  candidate order): adapted from Horizon's
  `crates/horizon-world/src/worldgen/structure/jigsaw.rs`, rewritten
  for Bedrock templates; no code copied verbatim.
- Entity AI in `src/entities.rs` (villager professions/trading/
  gossip, raid waves, goal priorities, spawn-cap scaling): adapts
  code and tables from Horizon (horizon-rust/horizon, HEAD 9fdce81).
- Item/system tables in `src/items.rs` (food, potions, buckets,
  tools, redstone arithmetic, door/bed interaction rules; audit in
  `docs/VANILLA_GAPS.md`): follow the component-table model of
  Horizon (HEAD 9fdce81, `crates/horizon-items`) with Bedrock
  1.21.50 values.
- Item/block systems in `src/items.rs`, `src/gameplay.rs`,
  `src/block_tick.rs`, `src/crafting.rs`, `src/inventory.rs`
  (0.7.1 pass): adapt code and tables from Horizon (@ 350c892,
  `crates/horizon-items/src/{mining,cooldowns,bundle,enchant}.rs`
  and `crates/horizon-world/src/level/{interact,bonemeal,buckets}.rs`).

Where `src/` files call vendored crates directly
(`horizon_core::` / `horizon_world::` / `horizon_gameplay::` /
`horizon_items::` / `horizon_command::` / `horizon_client_lib::` /
`mod_api::` / `crate::horizon_adapter::`), PROVENANCE.md lists the
call-site counts per file; those calls use the vendored/shim code
attributed above, they do not make the calling file Horizon code.

## Other third-party code

- `third_party/libmimalloc-sys`: copied patch crate (MIT,
  Copyright 2019 Octavian Oncescu), wired via
  `[patch.crates-io]`; its own `LICENSE.txt` is in place in that
  directory and governs that code. The mimalloc C source bundled
  under `third_party/libmimalloc-sys/c_src/mimalloc/v3/` is
  separately MIT-licensed (Copyright (c) 2018-2025 Microsoft
  Corporation, Daan Leijen); its `LICENSE` file is in place in
  that directory and governs the C code.
- `sdk/rust` (`velors-plugin-sdk`): declares `license = "MIT"` in
  its own `Cargo.toml`, distinct from this tree's
  LGPL-3.0-or-later; no separate LICENSE file ships in `sdk/` yet.
- Console/logging shape in `src/lib.rs` replicates
  [Pumpkin](https://github.com/Pumpkin-MC/Pumpkin)'s console
  presentation (see `docs/CONSOLE_SPEC.md` and the in-source
  attribution comments); PaperMC/PocketMine-MP behaviour and the
  Minecraft Wiki are used as references for Bedrock semantics.

Minecraft is a trademark of Mojang/Microsoft; velors and Bedrock
Horizon are not affiliated with or endorsed by Mojang or Microsoft.

Java-to-Bedrock mapping data: GeyserMC/mappings, MIT License,
Copyright GeyserMC contributors, pinned revision
03224e6f18805cfccff3bea37770320cb62193d2, fetched at install
time and kept locally.
