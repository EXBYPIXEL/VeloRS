# Notices

velors is licensed under LGPL-3.0-or-later (see LICENSE).

## Horizon

Parts of the world generation code in this project
(`src/vanilla_noise.rs`, `src/terrain_splines.rs`, and the
climate/terrain-height wiring in `src/worldgen.rs`, ported from the
velors-genlab tuning branch) are adapted from
[Horizon](https://github.com/horizon-rust/horizon), a Rust
reimplementation of Minecraft Java Edition, used under the GNU Lesser
General Public License v3 or later (LGPL-3.0-or-later). Adapted code
is marked in the relevant source files.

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

Minecraft is a trademark of Mojang/Microsoft; velors is not affiliated
with or endorsed by Mojang or Microsoft.
