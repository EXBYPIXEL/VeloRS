# Multi-version matrix (lane copy, not a release)

Native protocol 766 (1.21.50) is the internal representation.
Every other supported protocol runs the same server flow with
per-session translation at the packet boundary
(`src/multiprotocol_gameplay.rs`, included by
`src/multiprotocol.rs`): outbound native packets are rewritten
into the client's family shape or dropped when that shape is
unverified; inbound client packets are normalised to native
shape before native handlers see them.

Substitute identity: a block/item the client does not know is
shown as its substitute, but the stack display name is the
original's real name and an NBT marker (`velors_original`)
carries the original id — creative menu, mining drop, drop
entity, pickup/inventory, placement and re-mining all keep the
original identity (example: leaf litter shows as brown carpet
named "Leaf Litter" and places/mines as leaf litter). A client
that knows the original receives it as itself (assigned item
ids 1000+ in the >=776 item registry). Genuine substitute
items have no marker and stay themselves.

"Wired" below means packets are translated/passed in the shape
verified against the pinned bedrock-rs checkout. It is NOT a
phone proof: no real client of each version was available in
this environment, so every non-native row still needs EXBY's
real-client test before it is called playable.

| Protocol | Version | Join/chunks/move/inventory/creative | Known limits |
|---:|---|---|---|
| 685 | 1.21.0 | wired | no crafting data, no title/sound, no mob effects, dynamic-container size unverified |
| 686 | 1.21.2 | wired | same as 685 |
| 712 | 1.21.20 | wired | no crafting data, pale/bundle substituted |
| 729 | 1.21.30 | wired | no crafting data, pale/bundle substituted |
| 748 | 1.21.40 | wired | no crafting data, pale content substituted (bundle known) |
| 766 | 1.21.50 | native full gameplay | newer-than-766 blocks are real-named substitutes; phone test is ground truth |
| 776 | 1.21.60 | wired + crafting | grouped creative group names/icons unverified, sound events dropped |
| 786 | 1.21.70 | wired + crafting | Spring-to-Life originals (leaf litter etc.) sent as themselves; group names/icons unverified |
| 800 | 1.21.80 | wired + crafting | no biome definition list, sound dropped |
| 818 | 1.21.90 | wired + crafting | dried ghast as itself; no biome list |
| 819 | 1.21.93 | wired + crafting | same as 818 |
| 827 | 1.21.100 | wired + crafting | same as 818 |
| 844 | 1.21.111 | wired + crafting | copper/shelf originals as themselves |
| 859 | 1.21.120 | wired + crafting | same as 844 |
| 898 | 1.21.130 | wired + crafting | no command list/output, boss bar/sound dropped |
| 924 | 1.26.0 | wired + crafting | same as 898 |
| 944 | 1.26.10 | wired + crafting | same as 898 |
| 975 | 1.26.20 | wired + crafting | same as 898 |
| 1001 | 1.26.30 | wired + crafting | same as 898 |
| 2168 | 1.26.40 | wired | no crafting data, no player list/skin, no command list/output, scoreboard dropped |
| 2169 | 1.26.45 | wired | same as 2168 |
| 2193 | 1.26.50 | wired | same as 2168 |
| 2225 | 1.26.60 | wired | same as 2168 + other players may be invisible (AddPlayer dropped) |

Honest bounds:

- No per-version registry dump ships in-tree. Introduction
  versions for pale/bundle and known post-native sets
  (786 Spring to Life, 818 dried ghast, 844 copper/shelves)
  are curated; remaining TSV originals are substituted on
  every supported client (safe against unknown hashes, even
  if a newer client might know the block). Native names
  outside the curated set are assumed known to all supported
  clients — unproven.
- Grouped creative (>=776) group names/icons are plain
  category labels; no native group table ships in-tree.
- Placement of a marked original uses a representative
  original state; orientation/state-specific placement is
  not modelled.
- Generated newer blocks keep identity via the state table
  (`World::block` original-name lookup); blocks already
  downgraded to substitute hashes before world storage by
  other paths have lost identity upstream and mine as the
  substitute.
- Dropped rather than guessed: unverified changed packets
  per version (see `translate_outbound`/`translate_inbound`).

## Synthetic client test (2026-12-24, attempt 2)

`tests/multiversion_client.rs`: one raw RakNet client per
protocol, all 23 joining one server in parallel (flat world,
in-process mob engine; bundle/resource env pointed at the
main tree). Every protocol passed: login, StartGame,
InventoryContent, 21 LevelChunks, PLAYER_SPAWN,
CreativeContent (with "Leaf Litter" real name asserted for
<786), family-shaped PlayerAuthInput, and chat echo in the
family Text shape; no Disconnect. ItemRegistry asserted
for >=776. This is a synthetic client built from the same
family deltas, NOT a real Minecraft client: it proves
server flow and substitute identity, not phone
playability. Each non-native version still needs EXBY's
real-client test.

Attempt-2 fixes over the interrupted attempt-1 tree:
send_pre_spawn brace/order (ItemRegistry after StartGame),
duplicate import, chunk palette-length zigzag (chunks were
dropped for every translated client), AuthInput block
action count zigzag + vehicle field order, inventory
transaction type numbering (2/3/4), Respawn/Animate/
MapInfoRequest inbound (death screen wedge), curated
legacy substitute names (fence_gate/wooden_door/trapdoor/
wooden_button/wooden_pressure_plate/brick_block), three
originals without state rows get a synthesised bare-name
hash (copper_wall_torch, poplar_sign,
poplar_wall_hanging_sign; a client that knows
copper_wall_torch may see a non-canonical state hash),
and zero-copy outbound pass-through for unchanged packets
(native chunk/update/event included) so the lag fix's
shared-packet path is not copied per player.

Unit tests: `cargo test --lib multiprotocol` 19/19.
Full `--lib`: 90 passed, 5 failed in untouched files
(bedrock_entity, bedrock_sidecar x2, crafting x2) —
pre-existing in this snapshot/environment, not this lane.
