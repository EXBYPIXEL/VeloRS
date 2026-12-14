# Vanilla completeness audit — Bedrock 1.21.50 (protocol 766)

Audit date: 2026-12-14. Scope: all items/systems vs vanilla Bedrock.
Method: registry (`data/item_table.txt`, 1788 items, 84 spawn eggs),
`src/inventory.rs`, `src/gameplay.rs`, new `src/items.rs`, and read-only
inspection of `server.rs` / `entities.rs` / `containers.rs` / `crafting.rs`
/ `packets.rs` (busy in parallel — not edited by this audit).

**0.6.1 update:** interact/container paths below marked LOGIC are
now wired in server.rs (doors/beds/lever/button/repeater/comparator,
cake/composter/cauldron/beehive/jukebox/berries/cocoa/respawn
anchor/decorated pot/campfire, hoe/shovel/axe/shears/bone-meal/
bucket/bottle/brush/fire-charge, food effects+returns, potion
drink/splash/lingering with real Bedrock aux values + brewing
modifiers/form changes, crossbow, trident+riptide, wind charge,
shield+axe-disable, totem, mob melee enchants incl. fire aspect,
chest-boat variant, milking, sheep dye, preview-slot clearing +
2x2 preview, skin resend after PLAYER_SPAWN). Still GAP: redstone
signal propagation/pistons/dispenser firing, elytra, spyglass,
bundle contents, name-tag rename storage, absorption pool,
lingering cloud, CraftingData potion recipes. Candidate for
real-client test, not vanilla-complete.

**Honest headline (pre-0.6.1):** the item *registry, inventory transactions, creative
menu, crafting/stations, containers and combat math* are in good shape.
The big holes are **right-click behaviours**: most "use" actions that are
not placing a block / eating / shooting a bow simply do nothing in
`server::interact_block` / `use_item_air` today. This audit added the
pure-logic tables/decisions for them in `src/items.rs`
(`inventory::items`) so the integrator only has to wire execution;
until that wiring lands they are **not** playable. Nothing below is
claimed fixed in-game unless marked WIRED.

Attribution: table shape follows Horizon (horizon-rust/horizon
@ 9fdce81, `crates/horizon-items`), LGPL-3.0-or-later; values are
Bedrock 1.21.50 values (Java/Horizon differ in places, noted in code).

## Status legend

- **WIRED** — works through server.rs today (read-verified, not
  real-client retested in this audit).
- **LOGIC** — pure logic/table added in `items.rs`/`gameplay.rs`,
  needs server wiring.
- **GAP** — missing entirely or wrong; no logic yet / needs design.

## Hardest first (priority order for wiring)

1. **Redstone simulation — GAP (hardest).** No wire power propagation,
   no repeater/comparator ticking, no piston movement, no dispenser/
   dropper firing, no observer/daylight/target/sculk output, TNT not
   primed by redstone. Hopper transfer *is* wired (containers).
   `items.rs` has the arithmetic (wire decay, repeater delay,
   comparator compare/subtract, button/plate pulses, weighted plate,
   daylight curve) — the tick graph/scheduler is the hard part.
2. **Potions end-to-end — GAP/LOGIC.** Brewing stand ticks and a
   name-level transform exist (containers), but: drinking a potion,
   splash/lingering throw + area effect cloud, tipped arrows, and
   redstone/glowstone/gunpowder/dragon-breath modifiers are not wired;
   `packets.rs` sends **zero** potion recipes in CraftingData, and
   `containers::brew_transform` meta numbers are an internal
   convention that does **not** match Bedrock `potion_type` aux
   values. `items::POTIONS` (44 kinds, durations/amplifiers, splash
   falloff, lingering 1/4, tipped 1/8, modifier/corruption map) is
   ready; the aux-value mapping must be verified against a real
   client/gophertunnel before wiring.
3. **Doors/trapdoors/fence gates/lever/button — GAP/LOGIC.**
   Placement of both door halves works; **toggling does not**
   (no `open_bit` handling anywhere in server.rs). Iron/copper need
   redstone. `items::block_interact` + `hand_toggleable` classify.
4. **Beds — GAP/LOGIC.** Placement (head/foot) works; clicking a bed
   is in `INTERACTIVE_BLOCKS` and just resyncs: no sleep, no respawn
   point, no night skip, no Nether/End explosion, no occupied/
   monsters-nearby checks. `items::bed_use` encodes the rules.
5. **Bucket fill / bottle fill — GAP/LOGIC.** Emptying water/lava/
   powder-snow buckets works (returns empty bucket). Filling from a
   source, milking cows/goats, fish/axolotl/tadpole buckets, glass
   bottle on water/beehive/cauldron: not wired.
   `items::bucket_fill/bucket_empty/bottle_fill` cover all variants.
6. **Tool right-click actions — GAP/LOGIC.** Hoe tilling, shovel
   pathing, axe log-stripping/copper scraping, shears on
   pumpkin/leaves/web (sheep shearing exists in entities), bone meal
   growth, brush on suspicious sand/gravel, fire charge: not wired.
   `items::item_on_block`, `stripped_variant`, `bone_meal_works`.
7. **Crossbow / trident / shield / mace — GAP/LOGIC.** Bow is wired
   (draw curve, arrow consume). Crossbow charge/fire, trident throw/
   loyalty/riptide/channeling, shield blocking + axe disable, mace
   fall smash: not wired for players (mobs throw tridents/shoot
   crossbows). `items::crossbow_charge_ticks`, `mace_fall_bonus`,
   `shield_blocks`, trident constants; melee damage fixed
   (trident 9, mace 6) in `gameplay::weapon_damage`.
8. **Food side-effects — PARTIAL/LOGIC.** Eating, hunger/saturation,
   golden-apple heal, chorus teleport, milk (clears via eating path)
   wired. Missing: rotten-flesh/raw-chicken hunger, poisonous potato/
   spider-eye/pufferfish poison, golden/enchanted apple absorption+
   regen+resistance+fire-resistance (only +4 HP heal today), honey
   clearing poison, stew/bowl & honey/bottle container returns,
   dried-kelp 16-tick eat, suspicious-stew flower effect.
   `items::food_def` is the complete table (all 41 foods + milk).
   Note server `food_value` duplicates (hunger, saturation) — replace
   with `items::food_def` at integration to avoid drift.
9. **Entity interaction items — PARTIAL/GAP.** Spawn eggs (84),
   armor stand/boat/minecart/painting/item-frame/end-crystal
   placement wired. Name tag, lead (attach/fence), saddle + horse
   armor equipping, dye on sheep/collar, carrot/warped-fungus on a
   stick steering, wolf armor: mostly not wired.
10. **Air-use items — GAP/LOGIC.** Goat horn, spyglass, wind charge,
    firework rocket (elytra boost), ender eye throw/portal fill,
    ominous bottle, bundle, empty-map activation, totem of undying
    rescue (item exists, no death-save found), elytra flight:
    not wired. `items::item_air_use`, cooldowns, `totem_effects`.
11. **Hand-use blocks — GAP/LOGIC.** Cake eating, composter fill/
    harvest, cauldron fill/dye/leather washing, beehive harvest,
    jukebox disc insert/play, lectern book, decorated pot insert,
    chiseled bookshelf, flower pot, campfire cook-by-hand (campfire
    cooking tick exists), respawn anchor, bell, beacon UI/effects,
    note block pitch: containers exist for some, hand logic mostly
    resyncs. `items::block_interact` classifies all.
12. **Dye/sign/banner editing — PARTIAL.** Loom banner patterns and
    cartography wired via stations; dye/glow-ink on signs, dye on
    sheep/wolf collar/shulker, banner on shield: not verified wired.

## What is already good (WIRED, read-verified)

- Inventory: stack requests, legacy transactions, creative staging,
  slot mapping, pick-block, add/merge/split/swap/drop, armor slots,
  offhand, cursor rescue.
- Creative menu: full list, tab/family ordering (`creative_sort_key`),
  spawn eggs classified/placed, entity-place items.
- Crafting + stations: crafting table, furnace/blast/smoker smelting
  + fuel, brewing stand tick (base transforms), enchanting, anvil
  (combine/conflicts/cost), grindstone, loom, cartography, smithing,
  stonecutter, campfire cooking, hopper transfer, chest pairing,
  ender chest, shulker boxes.
- Combat math: vanilla armor+toughness+EPF+resistance
  (`damage_after_armor`), sharpness/smite/bane, knockback + sprint,
  crits, fire aspect, PvP reach/dimension/gamemode validation,
  enchant applicability/conflicts/max levels (42 enchants; density/
  breach/wind-burst Bedrock ids still unknown → `None`, honest).
- Vitals: hunger/saturation drain, starvation, fall/fire/drown/
  freeze damage gates, regeneration/poison/wither/hunger/saturation/
  levitation effect ticks, fishing (basic loot), ender pearl/
  snowball/egg/xp-bottle throws, flint & steel ignite + portal.
- Mining: hardness/tool/harvest from registry, break progress,
  airborne penalty. Note `server::held_tool_info` uses a shifted
  1..6 tier scale vs `items::ToolDef` vanilla 0..4 — do not mix.
- Durability: tools/armor/bow/rod/shears/trident/shield/elytra;
  this audit added crossbow 465, brush 64, mace 500,
  carrot-on-a-stick 25, warped-fungus-on-a-stick 100, wolf armor 64.
  Unbreaking probability wired in inventory damage path.
- Stack sizes come from registry data (`item_stack_sizes`).

## Known-wrong / verify list

- `containers::brew_transform`: invented meta ids; blaze powder fuel
  consumed 1/brew instead of 20 brews/powder.
- `packets.rs` CraftingData: potion + container-change recipe lists
  sent empty — client brewing UI/recipes may misbehave.
- Arrow damage `2 + 8*power` is an approximation; Power/Punch/Flame/
  Infinity enchant effects on arrows not applied (Infinity arrow
  saving not wired; bow always consumes).
- Enchant ids for density/breach/wind_burst/sweeping_edge unknown.
- Suspicious stew effect needs flower NBT (not modelled).
- Boat wood variant collapses to generic boat; painting motive
  selection exists but size-fit rules unverified.
- `gameplay::classify_item_use` audit: 0 Unknown over all registered
  items; Material is the honest remainder (ingredients). This audit
  reclassified arrow/tipped-arrow, goat horn, recovery compass,
  firework rocket, ominous bottle, trial keys, bundles, music discs
  out of Material.

## Integration order (suggested, server.rs owner)

1. `interact_block`: before placement, dispatch
   `items::block_interact(clicked)` (toggle/bed/redstone/hand-use)
   when not sneaking; then `items::item_on_block(held, clicked)`.
2. `use_item_air`: food via `items::food_def` (effects, returns,
   eat_ticks), potion drink, crossbow/trident/shield/mace,
   `items::item_air_use`.
3. Potion aux mapping verified vs real client, then brewing
   modifiers + CraftingData potion recipes.
4. Redstone tick graph (wire/repeater/comparator/piston/dispenser)
   using `items` arithmetic — biggest single system left.
5. Totem rescue in `damage_player`, name-tag/lead/saddle/dye in
   `interact_mob`.
