# velors 0.7.0 — Gap list: containers, devices, crafting, survival playability

Audit only (no code changed). Scope: `src/containers.rs`, `src/crafting.rs`,
`src/inventory.rs`, `src/server.rs` interact/container-open paths,
`src/packets.rs` wire formats, `src/worldgen.rs` chunk payload.
Reference: gophertunnel v1.43.0 (protocol 766) in `tools/gopath`.

Severity: **P0** = feature dead on real client / data loss,
**P1** = works wrong or partially, **P2** = vanilla-fidelity gap.

---

## 0. Why chests don't open on the real client (root cause)

The server-side logic is mostly present: `interact_block`
(server.rs:8808) → `open_container` (3523) → `do_open_container` (3551)
sends `ContainerOpen` with the real block position
(`container_open_at_packet`, 3334), correct window type (chest = 0,
verified against gophertunnel `ContainerType*`), then
`sync_inventory` + `sync_container` (3458) with `InventoryContent`
(dynamic container id 63 + position-hash dynamic id). Window-id
allocation and the close-ack handshake (`handle_container_close`,
4430) look sane.

**P0 — No block-entity data ever reaches the client.**
gophertunnel `packet/container_open.go` documents the Bedrock rule:
*"The position must point to a block entity that actually has a
container. If that is not the case, the window will not be opened and
the packet will be ignored."* velors never creates a client-side
block entity:

- `worldgen::build_chunk_payload` (worldgen.rs:4107) ends with
  `payload.push(0x00)` (border blocks) and **no block-entity NBT
  section at all** — village/structure chests, furnaces, etc. arrive
  with no block actor.
- Placing a chest only creates the server-side entity
  (server.rs:9159) and broadcasts `UpdateBlock`; **no
  `BlockActorData` packet (0x38) is defined or sent anywhere**
  (grep: zero hits in packets.rs/server.rs).
- Opening a container also sends no `BlockActorData` before
  `ContainerOpen`.

So for every block-entity container — chest, double chest, trapped
chest, barrel, ender chest, shulker box, furnace/blast/smoker,
brewing stand, hopper, dispenser, dropper, enchanting table,
beacon, lectern, crafter, jukebox, campfire — the client silently
ignores `ContainerOpen`. This matches EXBY's report exactly
("chests don't open, probably other devices too"). Non-block-entity
stations (crafting table, anvil, grindstone, smithing, stonecutter,
loom, cartography) are the only ones that can open today.

Fix location: new `block_actor_data_packet` in packets.rs +
NBT builder per kind (id string e.g. `Chest`, x/y/z, Items,
pairx/pairz for double chest, CustomName, furnace BurnTime/CookTime,
brewing FuelAmount, beacon primary/secondary/levels, lectern
book/page, shulker facing/color, sign text, bed color…); call it
(a) in chunk payload tail in worldgen.rs `build_chunk_payload`
(needs container store access — chunk packets are built in
worldgen without it, so plumbing required), (b) on placement
(server.rs:9159), (c) defensively right before `ContainerOpen` in
`do_open_container` (3551) and on content change for viewers/lid
animation. Also send chest lid open/close via BlockActorData /
level event + sound (currently none).

**P0 — PlayerAuthInput tail parse can drop the whole interaction.**
`parse_auth_tail` (packets.rs:4183) rejects any block action other
than break actions: `ACTION_INTERACT_BLOCK` (25) and
`ACTION_START_ITEM_USE_ON` (28) hit
`Err("unexpected block action {}")` (4218), which discards the
*entire* tail including the item interaction parsed before it.
`handle_block_action` (server.rs:7315) also ignores action 25.
If the phone client packs an interact block-action with the tap,
`interact_block` is never called at all. Fix: packets.rs
`parse_auth_tail` — accept/skip 25/28/29 (pos+face), keep item
interaction; server.rs `handle_block_action` — route 25 to
`interact_block` as a fallback. Add a log line distinguishing
"interact received / open sent" so the next phone test is
diagnosable (today there is no log on container open).

**P1 — InventoryContent model wrong for multi-part stations.**
`container_content_packet` (server.rs:3350) sends one packet with
all slots under a single FullContainerName (e.g. furnace: 3 items
named `furnace_ingredient` 25; brewing: 5 items named
`brewing_result` 10; anvil 3×`anvil_input` 0; smithing 3×3;
grindstone 3×50; stonecutter 2×53; cartography 3×55; loom 4×41;
enchanting 2×22). Bedrock expects one content/slot update per
named sub-container (ingredient 25 / fuel 24 / result 26, etc. —
the mapping table already exists in `container_slot_index`,
server.rs:3843). Even after the block-entity fix, furnace/brewing/
station slots will render wrong/empty on the client. Fix:
`sync_container` (3458) emit per-sub-container InventorySlot/
Content packets. Same class of bug in player sync:
`inventory::sync_packets` (inventory.rs:956) sends window 0/120/119
and UI cursor/crafting slots all with container_id 0
(`anvil_input`) instead of combined 12 / armor 6 / offhand 34 /
cursor 59 / crafting_input 13; and `send_pre_spawn`
(server.rs:2236) does the same. Main inventory apparently tolerates
it; fix anyway while touching this.

**P1 — Dynamic-container InventoryContent has empty StorageItem.**
`container_content_packet` always sends empty storage item;
gophertunnel notes StorageItem identifies the dynamic container
item type (chest vs double chest size). Send the chest/barrel item
stack for dynamic containers. Fix: server.rs:3350.

**P1 — No slot validation on container writes.**
`unified_set`/`container_set` (server.rs:3405, 4007) accept any
item into any slot: furnace result slot, brewing fuel, enchanting
material (non-lapis), beacon payment, shulker-in-shulker, etc.
Legacy transaction path only checks count ≤ max stack (3118).
Fix: validation table in `container_set`/`unified_set` keyed by
kind+slot (output_slot() exists in containers.rs:154 but unused
for writes).

**P1 — Open window never auto-closes** on walk-away, dimension
change, or death (only block break/explosion, server.rs:7596,
6320). Client keeps a ghost UI; server keeps applying transactions
from any distance. Fix: per-tick distance check in
`tick_containers` (3599) → `close_current_window`.

---

## 1. Storage containers

| Device | State | Gaps (severity, fix) |
|---|---|---|
| Chest | Logic ok, UI dead (P0 above) | No lid animation/sound/custom name (anvil-renamed chest loses name on place — placement doesn't read item side data, server.rs:9159). No blocked-chest rule (solid block above / cat on top still opens). Structure chests always empty: no loot tables anywhere (structures.rs places bare `minecraft:chest`, containers.rs loot_table/loot_seed fields unused) — P1, structures.rs + containers.rs. |
| Double chest | Pairing logic exists (containers.rs:516) | Pairs with *any* adjacent same-kind chest regardless of facing; 3-in-a-row can mispair; 54-slot order depends on which half was clicked (top/bottom swap vs vanilla); no pairx/pairz in (missing) BE data; breaking one half while partner open not handled for the 54 view. P1, containers.rs:516, server.rs:3385. |
| Trapped chest | Opens as chest | No redstone output while open (viewers counted but never signalled). P2, server.rs do_open/forget. |
| Barrel | 27 slots, name id 58 | No open/close block state or sound. P2. |
| Ender chest | Per-player store works server-side | Keyed by player *name*, not UUID (containers.rs:482) — rename/offline name clash shares contents. No particles/sound. Break always drops ender chest item (no silk-touch → 8 obsidian rule). P1/P2. |
| Shulker box | 27 slots | **P0 data loss:** break drops nothing and generic block drop is a plain empty shulker — contents vanish (containers.rs:501 + server.rs:7603). Contents also not preserved when picked up in creative. No facing/animation; can nest shulkers via no validation (above). Fix: item NBT side-data for shulker contents (needs stack NBT plumbing). |
| Chest/hopper minecart, chest boat | Entities exist | No container UI at all: interact = ride only; ContainerKind variants + window types 10/11/34 defined but never opened. Contents not stored. P1, server.rs interact_mob / vehicle code. |
| Decorated pot | Hand insert 1 stack (server.rs:8500) | No window (correct), but no wobble/sound, break drops contents? (break_block drops slot — ok), sherd pattern lost. P2. |
| Chiseled bookshelf | Slots exist, excluded from open | No hand insert/remove interaction at all (falls through to placement). P1, try_hand_use_block. |

## 2. Processing devices

- **Furnace / blast furnace / smoker** — smelting tick real
  (containers.rs:303), lit block swap, ContainerSetData progress
  every tick (server.rs:5274: props 0–4). Gaps: UI dead (P0 BE);
  content packet model (P1 above); XP stored but only paid on
  break, not when taking result (vanilla pays on take) P1;
  fuel slot accepts anything (validation); hopper can pull fuel /
  push into output (see hopper); cook progress resets wrongly when
  input swapped mid-cook (keeps progress for new recipe) P2;
  blast/smoker recipe coverage from crafting.rs cook tables —
  verify ore/food lists vs vanilla (generated, unvalidated).
- **Brewing stand** — transform table + 400 ticks + 20-brews-per-
  powder counter (server.rs:3735). Gaps: UI dead (P0); content
  model P1; brew progress ContainerSetData sent; no bubble
  particles/sound; powder counter not persisted (brew_fuel map,
  lost on restart → free brews) P2; ingredient slot validation.
- **Enchanting table** — options generated (server.rs:5092),
  bookshelf power ring (5474), PlayerEnchantOptions packet,
  lapis+level cost, seed reroll. Gaps: UI dead (P0 BE — enchanting
  table is a block entity); content model P1; no floating book /
  glyph particles (BE data); enchant seed per-player not per-table
  (vanilla: per player, actually ok); treasure enchants excluded
  (correct); option cost formula simplified vs vanilla.
- **Anvil** — rename/repair/combine, XP cost, 12% degrade
  (server.rs:4813, 5602). Gaps: no prior-work penalty (admitted in
  code), rename via auth-input embedded request loses recipe id
  (station actions collapsed to Noop, server.rs:2882) — anvil/
  grindstone/loom/enchant only reliable via standalone
  ItemStackRequest packet; content model P1. P1.
- **Grindstone** — disenchant XP + merge durability (4891). Same
  auth-input Noop caveat; content model P1.
- **Smithing table** — netherite upgrade works; **armor trims not
  implemented** (crafting.rs:762 only template-copy recipes; no
  trim application/material colours) P1. Content model P1
  (template slot 61 never synced).
- **Stonecutter** — output = *first* recipe only
  (`stonecut_output`, server.rs:3830): client recipe selection
  (craft_recipe with recipe network id) is Noop-parsed, so player
  cannot choose which cut. P1. Content model P1.
- **Loom** — banner+dye+pattern, max 6 (4945). Pattern selection
  via auth-input lost (Noop); default "border" fallback. Content
  model P1.
- **Cartography** — zoom/lock/clone transforms (4994) but maps
  have no data/scale/lock NBT (admitted) — cloned/zoomed maps are
  cosmetic. P1.
- **Beacon** — window type 13 + payment slot only. **No pyramid
  check, no effects, no ContainerSetData levels, beacon_payment
  stack action (10) parsed as Noop** (packets.rs:4018). Device is
  a shell. P1, server.rs (new beacon tick + handle action 10).
- **Lectern** — opens as dynamic container; no book insert/page
  turn/redstone pulse/comparator. P1.
- **Jukebox** — disc insert/eject by hand (server.rs:8407) but
  **no music playback packet/sound**, no comparator, disc not in
  BE data. P1.
- **Campfire / soul campfire** — 4 slots, 600-tick shared timer,
  food pops off (server.rs:3664). No item rendering on campfire
  (BE data), no smoke/signal-fire distinction, extinguishing with
  shovel/water not handled, soul campfire same cook table. P2.
- **Composter** — fill levels + bone meal (8349). Ready state
  gives bone meal instantly on click (vanilla: short delay);
  hopper interaction none; level-7→8 timing. P2.
- **Cauldron** — water/lava/powder-snow fill, bottle in/out
  (8555). Missing: dye washing (leather armor/banner/shulker),
  potion dyeing, dripstone filling, rain filling, extinguishing
  burning player, powder-snow bucket *from* cauldron level math
  (bottle decrements 1 of 6; vanilla bottle = 1/3). P2.
- **Crafter** — treated as manual crafting table (grid + preview).
  **No redstone-triggered auto-craft, no slot disable/enable
  toggle, no comparator output, no craft sound/particles.** P1.
- **Fletching table** — correctly no UI (vanilla), but also no
  function (vanilla has none) — fine.

## 3. Redstone-adjacent devices

- **Hopper** — transfer tick exists (containers.rs:553) but:
  only pulls/pushes if neighbour entity already materialised in
  store (worldgen containers never are until opened — and opening
  is broken, so hoppers under structure chests do nothing) P1;
  doesn't pick up item entities above; no redstone lock; pulls
  from any slot (furnace fuel/output, brewing bottles) and pushes
  into any slot (furnace output) — no sidedness P1; double-chest
  only one half; cooldown 8 ticks applied only when moved
  (vanilla also delays after failed attempts in some cases) P2;
  facing not persisted (serialize drops it → all hoppers point
  down after restart) P1.
- **Dispenser / dropper** — fire via lever/button wire only
  (server.rs:8025). **Facing hardcoded +Z** (`dispense_from`,
  8080: front = z+1.5, admitted "block facing state not decoded")
  P1; no trigger from pressure plate/tripwire/daylight/comparator/
  observer (none exist); redstone wire itself never updates
  `redstone_signal` block state visually; repeater/comparator/
  piston execution absent (admitted 8025) P1 for survival builds;
  dispenser actions partial (armor equip, shears, bonemeal,
  bucket fill from fluid, TNT minecart…) — classify table in
  items.rs, execution subset in server.rs:8116.
- **Door / trapdoor / fence gate** — hand toggle both door halves,
  iron excluded (server.rs:8198, items.rs:569). No open/close
  sound; double-door pairing not synced; redstone opening of iron
  door/trapdoor not wired (redstone_trigger only dispenser/
  dropper/TNT). P2/P1.
- **Button / lever** — toggle + pulse reset + wire trigger
  (8274). Lever off-transition doesn't depower anything (no
  powered-state model); button on floor/ceiling facing; no sound.
  P2.
- **Pressure plate** — **not implemented**: block_interact
  classifies it Redstone (items.rs:538) but try_hand_block has no
  plate branch and no tick checks entities standing on plates.
  Same for tripwire hook, daylight detector, note block, target,
  sculk sensor — classified, never executed. P1.
- **Bed / sleep** — respawn set + instant night skip for the
  single clicker (8218): no sleep animation/lying pose, no
  all-players-must-sleep or sleep-percentage gamerule, no phantom
  insomnia reset, no occupied check (hardcoded false), bed
  obstruction/respawn validity not checked, time set to 0 not
  dawn, weather not cleared. Explodes in Nether/End (correct).
  P1 for multiplayer survival feel, P2 single-player.

## 4. Crafting

- **3×3 table + 2×2 inventory grid**: match/consume/preview real
  (crafting.rs:829, 890, 918), result preview slot 14 synced,
  shift-click repeat capped by crafting_preview. Table UI can open
  (not a block entity) — but grid content packet uses name 13 with
  9 slots (correct model here).
- **CraftingData / recipe book**: full packet built
  (packets.rs:973) but sent only as join step 3, ~12 s after spawn
  (server.rs:10965, 3 s/step) — recipe book empty and client-side
  preview absent until then; if player opens crafting immediately
  it looks broken. P1: send earlier / on first inventory open.
  Ingredient metadata sent exact 0, not 32767 wildcard — meta-
  variant ingredients (dyed bed/banner, potion) won't match
  client-side (admitted packets.rs:898). Potion/material-reducer
  recipe lists empty + clear-recipes=true → client brewing recipe
  book empty. No UnlockedRecipes packet / unlock progression
  (all always-unlocked; doLimitedCrafting ignored). P2.
- **Recipe-book click actions dead**: craft_recipe (12) and
  craft_recipe_auto (13) parsed as Noop (packets.rs:4022) —
  clicking a recipe in the book does not fill the grid unless the
  client also sends plain moves. This is the "crafting doesn't
  work" feel on mobile even though manual grid placement works.
  P1. Fix: handle 12/13 in server.rs handle_station_request path
  using recipe network id → crafting::recipes index.
- **Recipe coverage**: ~900+ generated recipes (crafting.rs build)
  — generated families, not validated against vanilla 1.21.50
  data; known alias hacks (walls→base block, furnace_minecart→
  minecart, bed/banner meta) produce wrong outputs for some
  recipes; no smithing trims (above); no firework/star, banner
  pattern, map cloning/zooming, book copying, tipped arrow,
  shield decoration special recipes. P1/P2.
- **Crafter** see §2. **Stonecutter selection** see §2.

## 5. Inventory transactions

- ItemStackRequest move/swap/drop/destroy + legacy
  InventoryTransaction both handled (server.rs:2961, 3092;
  inventory.rs:1044, 1409); container-side unified path with
  dynamic-id echo in responses (4176). Side data (enchants/name/
  damage/patterns) preserved via container_side map keyed by
  (player_name, pos, slot) — **not persisted**, and keyed by name
  not UUID; another player opening same chest sees plain items.
  P1.
- Stack-id validation: server ignores client stack_id mismatches
  (accepts moves from slots regardless) — duplication/desync
  risk, and response always result OK even when action skipped.
  P2 (single-player) / P1 (multiplayer).
- Creative-create honoured even when gamemode ≠ creative
  (inventory.rs:1163, deliberate tolerance) — survival player with
  a modified client gets free items. P2.
- Cursor/crafting returned on close (inventory.rs:655); table grid
  evacuated as drops instead of returning to inventory
  (server.rs:4363 — vanilla returns to inventory, drops overflow).
  P2.
- Armor/offhand slot validation exists (inventory.rs:520);
  container slot validation missing (P1 above).

## 6. Persistence

`containers.txt` serialize (containers.rs:630): slots+name+burn+
cook+xp+sign lines+color only. Lost on restart: double-chest
pairing, hopper facing, brew fuel counter, beacon levels/effects,
enchant seed, sign back text, lectern page, container side data
(enchants/damage/custom names of stored items), shulker contents
(already lost on break). Custom name containing tab/newline
corrupts the line format. Ender chests keyed by name. P1.
Fix: containers.rs serialize/deserialize v2 (or NBT), include
paired_with/facing/side data.

## 7. Survival playability summary

Playable loop today (assuming non-BE stations open): punch wood →
2×2 planks/sticks/table → tools → mine → furnace *logic* runs but
furnace UI is BE-blocked, so smelting is unreachable through the
client; chest storage unreachable; bed respawn works; hunger/
eating/regen/starve tick exists (server.rs:11234); death/respawn
exists. **The survival loop breaks at first storage + first
smelt** — both are the same P0 block-entity gap. After that fix,
next blockers in order: station content-packet model (P1),
recipe-book actions (P1), auth-input interact drop (P0/P1),
hopper sidedness/materialisation (P1), beacon/lectern/jukebox/
crafter shells (P1), pressure plates + redstone execution (P1).

## 8. Suggested 0.7.0 fix order

1. BlockActorData + chunk BE section + placement/open sends (P0).
2. Auth-input tail: accept interact actions, log open path (P0).
3. Per-sub-container InventoryContent/Slot sync for stations;
   fix player sync container ids; StorageItem for dynamic (P1).
4. Slot validation table; auto-close on distance (P1).
5. Recipe-book craft_recipe/auto handling; CraftingData earlier
   in join sequence (P1).
6. Shulker contents preservation; ender UUID key; persistence v2
   (pairing/facing/side data) (P0/P1).
7. Hopper materialisation + sidedness + item-entity pickup;
   dispenser facing decode (P1).
8. Beacon/lectern/jukebox/crafter/pressure-plate execution (P1).
9. Sounds/animations (lid, door, button), loot tables, trims,
   map data (P2).
