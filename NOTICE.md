# Notices

velors is licensed under LGPL-3.0-or-later (see LICENSE).

## Horizon

World generation (`src/vanilla_noise.rs`, `src/terrain_splines.rs`,
`src/density.rs`, `src/biome_params.rs`, and the generation wiring
in `src/worldgen.rs`) is an independent implementation of the
published vanilla algorithm and datapack values, written after
studying the architecture of
[Horizon](https://github.com/horizon-rust/horizon), a Rust
reimplementation of Minecraft Java Edition, licensed under the GNU
Lesser General Public License v3 or later (LGPL-3.0-or-later).
No Horizon code is copied in those modules (see their headers and
`docs/GENERATION.md`); velors' LGPL-3.0-or-later licence keeps
future Horizon adaptation with attribution possible.

Entity AI work in `src/entities.rs` (villager professions/trading/
gossip, raid waves, goal priorities, spawn-cap scaling) adapts
code and tables from Horizon (horizon-rust/horizon, HEAD 9fdce81),
licensed LGPL-3.0-or-later, with attribution in the source file.

Item/system tables in `src/items.rs` (food, potions, buckets, tools,
redstone arithmetic, door/bed interaction rules; audit in
`docs/VANILLA_GAPS.md`) follow the component-table model of Horizon
(horizon-rust/horizon, HEAD 9fdce81, `crates/horizon-items`),
LGPL-3.0-or-later, with Bedrock 1.21.50 values; attribution is also
in the source file header.

Jigsaw structure assembly semantics in `src/jigsaw.rs` and the
terrain-matching placement in `src/structures.rs` (junction-height
projection, per-column gravity, name-checked attachment,
target-then-fallback candidate order) are adapted from Horizon's
`crates/horizon-world/src/worldgen/structure/jigsaw.rs`
(horizon-rust/horizon), LGPL-3.0-or-later, rewritten for Bedrock
templates; no code copied verbatim. Attribution is also in the
source file headers.

Tree generation in `src/worldgen.rs` (trunk placers, foliage
placers, tree decorators, mangrove root placer and minimum-size
clipping) is adapted directly from Horizon's
`crates/horizon-world/src/worldgen/tree.rs`,
`tree/trunk.rs`, `tree/foliage.rs` and `tree/decorator.rs`
(horizon-rust/horizon @ 350c892), licensed LGPL-3.0-or-later,
harmonized to Bedrock block names/states and velors' overlay
generation. Attribution is also in the source file.

Minecraft is a trademark of Mojang/Microsoft; velors is not affiliated
with or endorsed by Mojang or Microsoft.

Item/block systems in `src/items.rs`, `src/gameplay.rs`,
`src/block_tick.rs`, `src/crafting.rs` and `src/inventory.rs`
(0.7.1 pass) adapt code and tables from Horizon
(horizon-rust/horizon @ 350c892, `crates/horizon-items/src/{mining,
cooldowns,bundle,enchant}.rs` and
`crates/horizon-world/src/level/{interact,bonemeal,buckets}.rs`),
licensed LGPL-3.0-or-later, harmonised to Bedrock 1.21.50 values
and state names; attribution is also in the source section headers.
