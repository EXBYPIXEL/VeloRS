# ITEM_CATALOG_LOAD_SPEC — load a real item catalog (step 1 for mob/item adoptions)

Snapshot: 2026-12-16 Asia/Tehran. Docs lane only: **no cargo run, no
`src/` edit, no phone test.** Input: `docs/HORIZON_GAMEPLAY_DEAD_TRIAGE.md`
§2/§6 (gameplay-dead triage, msg 1847): the † mob/item adoptions
(`allays`, `foxes`, `pandas`+`panda_level`, `item_nbt`, `banner_layer`,
`blocks`) are blocked on a real item catalog. This spec is that
prerequisite, step 1, and nothing else: it does not adopt any † module.

## 0. Verdict — two routes, only one is buildable today

**Route B (this spec, recommended): build one real, populated
`horizon_items::items::Items` catalog once, from data already vendored
in this repo** (Bedrock 1.21.50 `data/` tables + the `src/items.rs`
Bedrock tables + `src/registry.rs` name/aux mapping), cache it, and lend
`&Items` to entities/mob passes. Every prototype in it is a Bedrock
value in Horizon's `ItemInfo` shape. This is honest naming: it is a
*loaded Bedrock catalog*, **not** a call to Horizon's `Items::load`, and
must never be reported to EXBY as "Horizon items.json loaded".

**Route A (literal `Items::load`) is blocked, not merely unwired.**
`Items::load(root, registry, facts, overlay, defaults)`
(`crates/horizon-items/src/items.rs:1029`) reads a *prepared Horizon
resource root*: `items.json` (default-component report, via
`horizon_world::item_defaults::read`, `item_defaults.rs:260`),
`facts.json` + `block-behaviours.json` + `gameplay-facts.json` (via
`BlockRegistry`/`BlockFacts::load`, `crates/horizon-items/src/blocks.rs:304`),
plus `data/<ns>/tags/**`, loot tables, enchantment/instrument/song files
under that root (`load_with`, `items.rs:1130`). None of that is on disk:
no `.local/` in this repo, no `items.json` anywhere outside `target/`
(re-grepped this pass), and `docs/PREPARED_RESOURCES.md` already proved
the five prepared files are absent, cannot be faithfully synthesized
from vendored crates/`data/`, and require running `horizon-prepare`
over a Java Edition **26.3** install with JDK 25. Even if obtained,
Route A imports Java 26.3 prototypes into a Bedrock 1.21.50 server
(post-1.21.50 items, Java values where Bedrock differs — e.g. totem
Regeneration II 45 s Java vs 40 s Bedrock, `src/items.rs` FX_TOTEM) and
needs a bundling decision for the Android APK (prepared files are not
bundled today). Route A is a separate EXBY decision (§10); do not start
it inside step 1, and do not fake its inputs.

## 1. Evidence (re-grepped this pass)

- `grep -rn "Items::load" src/ tests/` → **0 callers**. The only
  `Items::load` call sites in the tree are inside the vendored crate's
  own tests (`crates/horizon-items/src/items.rs:3614` `prepared_items()`,
  which itself returns `None` unless `.local/horizon-client/26.3/items.json`
  exists; `loot_query_tests.rs:331`).
- `grep -rn "Items::empty" src/` → **15 hits: 12 production
  constructions + 3 explanatory comments**:
  `src/items.rs` ×7 (1015, 1210, 1245, 2386, 3070, 4622, 5005),
  `src/containers.rs` ×2 (4991, 5027), `src/crafting.rs` ×1 (149),
  `src/entities.rs` ×1 (15434, inside `build_items`), plus comments at
  `src/items.rs:1176,1181,4752` and `src/mob_passive.rs:65`.
  Line numbers are a dated snapshot — re-grep before quoting.
- `Items::empty()` (`crates/horizon-items/src/items.rs:1449`) is
  literally all-default: no items, no tags, no prototypes
  (`component_defaults`), no loot, no enchantments, no songs/instruments.
  `Items::get(id)` therefore returns `None` for every id.
- The consequence is already documented in-tree:
  `src/mob_passive.rs` header — delegating `fox_food` to an empty
  catalog "would return false for every item", because
  `horizon_gameplay::foxes::fox_food(items, item)`
  (`crates/horizon-gameplay/src/foxes.rs:147`) is
  `items.get(item).is_some_and(|i| i.food.is_some() && i.consumable.is_some())`.
  Same shape for every catalog-reading Horizon rule: tag membership,
  villager food, equip rules, tool rules, bundle prototypes.
- What exists instead today is per-call synthesis, not a catalog:
  - `src/items.rs:5038` `horizon_item_definition(name) -> ItemInfo`
    projects the Bedrock tables into one Horizon prototype at a time
    (header at `src/items.rs:26-28` and `:4750-4752` states plainly:
    "no Horizon `items.json` catalog ships in this repo, so item
    *definitions* cannot be read from the vendored crate").
  - `src/entities.rs:15421` `build_items(names)` hand-builds a partial
    `Items` per mob pass: `Items::empty()` + a name map of synthesised
    `item_info_for` rows (max stack, attack damage, equip slot,
    armor/attack modifiers, villager food) + 12 hand-written item tags
    (spears, eggs, villager_picks_up, piglin_* …) via `set_tags`.
    Anything not named in that pass is absent; food/consumable/tool/
    cooldown prototypes are absent for everything.
- `src/horizon_adapter.rs` header: the adapter owns **no live state**
  (no statics, no caches, no registries); name/aux translation is
  delegated to `crate::registry`. The catalog design in §4 respects
  that: the adapter does not become a second registry.

## 2. Data source — what is vendored, what is not

### 2.1 Vendored and usable (Route B inputs, all already in the APK)

| Source | Contents used | Already loaded via |
|---|---|---|
| `data/item_table.txt` (~1,788 lines: `name,network_id,component_based`) | The Bedrock 1.21.50 item universe + wire ids | `include_str!` in `src/registry.rs:126`, parsed into `Registry.items/item_by_name/item_by_id` |
| `data/block_registry.txt` `S\|` table (221 non-64 stacks) | Max stack sizes — the single source, `Registry::max_stack_size` (`src/registry.rs:471`) | `include_str!` `src/registry.rs:125`; `registry()` is a `OnceLock` (`:246`) |
| `src/items.rs` Bedrock tables | Food/saturation/always-edible/remainder, consumable (via Horizon `parse_consumable`), death protection, use cooldown, tool tier/speed/damage-per-block, weapon wear + axe shield-disable, durability, equip slot, glider/bundle/dye, crafting remainder — already projected by `horizon_item_definition` (`:5038`) | compiled in; tests at `:5299` ff. |
| `src/entities.rs` `item_info_for` extras | Armor/attack `ModifierRow`s, `villager_food` — the two fields the items.rs projection does not carry | compiled in (to be merged, §5.3) |
| `src/registry.rs` mapping tables | `ITEM_RENAMES` (`:639`), `AUX_DEPENDENT` (`:680`), Bedrock-only ids, `bedrock_item_to_horizon` (`:834`), `bedrock_item_aux_to_horizon` (`:2544`), `horizon_item_to_bedrock[_aux]` (`:846/:2592`), pinned `beetroot`/`snow` in `src/horizon_adapter.rs:129` | compiled in, test-pinned |
| Hand-written tag sets | The 12 tags in `entities::build_items` + `PLANKS_TAG_MEMBERS` (`src/items.rs:4653`) | compiled in (to be moved, §5.5) |

No new files, no new APK payload, no network, no prepared root. The
catalog is derived at startup from data the server already parses.

### 2.2 Not vendored — stays empty/default in step 1, named honestly

These `Items` fields (`crates/horizon-items/src/items.rs:555`) have no
vendored Bedrock source and must **not** be invented:

- `loot` / `predicates` — no Java datapack loot tables ship here
  (adapter header says the same); Bedrock drop tables stay the live path.
- `enchantments` — no enchantment definition files vendored; the
  caller-owned `Enchantments` table (adapter re-export) is a separate
  load and out of scope.
- `songs` / `instruments` / `instrument_tag_order` — goat-horn/disc
  registries are prepared-root data; horn cooldown already works via
  the Bedrock table.
- `mob_visibility` (private field) — cannot even be set from `src/`
  without a crate change; worn-visibility stays unmodelled.
- Full Java item/block/fluid/biome/structure tag universes — only the
  tags in §5.5 exist; `item_in_tag` for any other tag returns false,
  which is *correct-by-absence* only if consumers are audited (§7).
- `component_defaults` (prototypes as NBT compounds) — deliberately
  left empty in step 1; see the bundle hazard in §6.1. Ingredient
  component predicates that read prototypes stay limited until a
  phase-1b decision.
- `ItemInfo.block: Option<BlockStateId>` — **must stay `None`.**
  `BlockStateId` is a Java registry state index; putting a Bedrock
  runtime hash in it would corrupt placement logic (the `blocks`
  module is conditional for exactly this reason, triage §2). Block
  identity crosses via `block_items` names (§5.4), never via state ids.

## 3. Bedrock mapping rules (catalog keys)

Consumers query the catalog with Horizon (Java-spelled) ids — that is
what `fox_food(&items, "minecraft:sweet_berries")`, tag members, and
`ItemStack.item` in the vendored crates assume. Therefore:

1. **Key = Horizon id.** Each Bedrock item maps through
   `registry().bedrock_item_to_horizon(name)` (item table first, then
   block fallback; adapter pins `beetroot`→food and `snow`→layer).
   Identity for most ids; renames per `ITEM_RENAMES`
   (`tallgrass`→`short_grass`, `grass_path`→`dirt_path`,
   `item.reeds`→`sugar_cane`, `zombie_pigman_spawn_egg`→
   `zombified_piglin_spawn_egg`, `*_double_slab`→slab, …).
2. **Aux-dependent legacy ids expand to variants.** `dye`, `bed`,
   `skull`, `banner`, `spawn_egg`, `wool`, `planks`, … (`AUX_DEPENDENT`)
   have no single Horizon id; each aux variant becomes its own catalog
   entry via `bedrock_item_aux_to_horizon(name, aux)`
   (`dye` aux 14 → `minecraft:red_dye`, `bed` aux 0 → `minecraft:white_bed`,
   …). The implementer must expose the aux-family enumeration from
   `registry.rs` (the `AUX_FAMILIES` table behind `:2544`) rather than
   duplicating variant lists in the builder. The bare legacy id itself
   gets **no** entry — a lookup for `minecraft:dye` returning a guessed
   prototype is exactly the passthrough the adapter forbids.
3. **Bedrock-only ids** (education/chemistry/internal: `allow`,
   `agent_spawn_egg`, …) have no Horizon counterpart. Include them
   keyed by their Bedrock id so `get()` succeeds with correct Bedrock
   max-stack/prototype (a Bedrock server must not treat its own items
   as unknown), and record them in the audit count (§8) so the set is
   explicit. Mapping-layer translation still returns `None` for them;
   catalog presence does not invent a Java meaning.
4. **Post-1.21.50 Java items are not added** (spear/`kinetic_weapon`,
   sulfur cube, copper golem items, …). If it is not in
   `data/item_table.txt`, it is not in the catalog. This is the BH07
   Java-leakage guard applied to data.
5. **Bedrock values win** wherever Java differs, because every
   prototype comes from the Bedrock tables: totem 40 s, food
   nutrition/saturation, eat ticks (32 / dried kelp 16 / honey 40),
   cooldowns (ender pearl 20 t, goat horn 140 t), max stack (registry
   `S|` table), durability (diamond pickaxe 1561), axe shield-disable
   5 s. A test pins each (§8) so a future Route-A merge cannot silently
   overwrite them.
6. **Duplicates collapse, first wins, and are counted.** Several
   Bedrock ids map to one Horizon id (`wooden_door` + `item.wooden_door`
   → `oak_door`). The builder keeps the first in item-table order,
   counts collisions, and the count/list is pinned by test (§8) — a
   new collision is a mapping change someone must look at, not a
   silent overwrite.

## 4. API and ownership

```rust
// src/items.rs (inventory::items) — builder + cache owner,
// same pattern as registry::registry() / REGISTRY OnceLock.
pub fn build_bedrock_item_catalog() -> horizon_items::items::Items;
pub fn item_catalog() -> &'static horizon_items::items::Items; // OnceLock

// src/horizon_adapter.rs — no state, thin lend + type re-export,
// consistent with its "owns no live state" header.
pub use horizon_items::items::Items as HorizonItems;
pub fn horizon_item_catalog() -> &'static HorizonItems {
    crate::inventory::items::item_catalog()
}
```

- **One owner, built once.** `item_catalog()` is the single source;
  `entities`, `mob_passive`, `containers`, `crafting`, `server` borrow
  `&'static Items` (or clone the cheap `Arc`-backed struct where a
  trait demands ownership, e.g. the shadow level's `items` field in
  `entities.rs`). No per-pass rebuild: `build_items` is deleted (§6.2).
- **Warm it at startup.** The integrator calls `item_catalog()` once
  during server start (before first join) and logs the audit line
  (§5.6), so first-join/tick never pays the build. Lazy `OnceLock`
  alone would put the cost on whichever tick touches it first.
- **Threading:** `Items` is `Clone` with `Arc` maps; `&'static` lending
  is read-only. No locks on the read path — this must not become a TPS
  cost (EXBY's standing complaint); it replaces a per-pass rebuild, so
  it should be a small win, measured in §8.
- **No behavior change by itself.** Landing the catalog + lending it
  changes nothing until a consumer swaps (§6). Each swap is its own
  reviewable step with its own equivalence test. Nothing here is
  phone-proven until EXBY's phone test; say so in every report.

## 5. Construction algorithm (implementer checklist)

### 5.1 Universe walk
Iterate `registry().items` in item-table order. For each
`(bedrock_name, network_id, component_based)`:
map per §3 (identity/rename → one entry; aux-dependent → one entry per
variant; Bedrock-only → Bedrock-keyed entry). Skip nothing silently:
every row lands in exactly one of {entry, aux-expanded, bedrock-only,
collision} and the four counts sum to the row count (test, §8).

### 5.2 Prototype per entry
Start from `horizon_item_definition(bedrock_name)` — do not write a
second projection. Then set `id` to the catalog key (Horizon id), and
merge the two `entities::item_info_for` extras (§5.3). For aux
variants, the definition is taken from the variant's Bedrock form
where the tables key on it (e.g. dye colours), else from the family
row with max-stack from the registry; the implementer lists any
variant whose prototype is family-generic in the audit (§5.6) rather
than letting it pass unnoticed.

### 5.3 Merge, then delete the duplicate
Move armor/attack `ModifierRow` construction and `villager_food`
lookup out of `entities::item_info_for` into the single definition
path (extend `horizon_item_definition` or a `catalog_definition`
wrapper in `items.rs`). After the swap, `item_info_for` and
`build_items` are deleted from `entities.rs` in the same change —
leaving them would recreate the duplication the triage complains about.

### 5.4 Order and block_items
- `order`: catalog keys in item-table order, deduped (§3.6).
- `registry_order`: same as `order`. Java network-id order is
  prepared-root data and does not exist here; document the field as
  Bedrock item-table order, do not claim vanilla Java order.
- `block_items`: for each registry block, Horizon block id →
  Horizon item id, only when that item exists in the catalog
  (block name via `bedrock_block_to_horizon`, item form via the
  item mapping; `stone`→`stone`, crop `beetroots`→`beetroot`).
  Name-to-name only; no state ids (§2.2).

### 5.5 Tags (move, don't invent)
Move the 12 hand-written tags from `entities::build_items` verbatim
(spears, eggs, wither_skeleton_disliked_weapons,
skeleton/drowned_preferred_weapons, villager_picks_up, piglin_loved/
currency/repellents/ignored_by_piglin_babies/preferred_weapons/food)
plus `minecraft:planks` from `PLANKS_TAG_MEMBERS`, applied via
`set_tags(TagRegistry::Item, …)` so both set and order views fill.
Before landing, grep the vendored consumers
(`item_in_tag|block_in_tag|entity_type_in_tag|tag_members` in
`crates/horizon-gameplay`, `crates/horizon-items`) and list every tag
a to-be-adopted module reads that this catalog does **not** provide —
that list goes in the PR/report, not silently to false at runtime.
Block/entity/fluid tags stay empty in step 1 unless that grep shows a
step-1 consumer needs one, in which case it is added from a named
Bedrock source, not from memory of Java tag contents.

### 5.6 Audit line
Builder returns/logs: total entries, aux-expanded count, bedrock-only
count + list, collision count + list, tag count, family-generic
variant list (§5.2). Startup log one line, e.g.
`item catalog: N entries (A aux, B bedrock-only, C collisions, T tags)`.
These numbers are the provenance EXBY will ask about; they must be
reproducible from `data/` + tables, never hand-typed.

### 5.7 Fields left default
`component_defaults`, `component_registry`, `loot`, `predicates`,
`songs`, `instruments`, `enchantments`, block/fluid/biome/structure/
entity tags: default/empty per §2.2, each with a code comment naming
the missing source. `ItemInfo.block = None` always (§2.2).

## 6. Migrating the 12 `Items::empty()` sites — classify, don't blanket-swap

### 6.1 Keep empty (swapping would change behavior)
Bundle-weight sites — `src/items.rs:1210,1245,2386`,
`src/crafting.rs:149`, `src/containers.rs:4991,5027` — deliberately
use `Items::empty()` + a `minecraft:max_stack_size` component override
so Horizon's `clean_stack` cannot strip the Bedrock max-stack against
a prototype (`src/items.rs:1176-1181` warning). With
`component_defaults` empty (§5.7) a swap is *probably* a no-op, but
"probably" is not acceptable here: these sites keep the empty catalog
in step 1, with the existing comment extended to point at this spec.
They may swap only in phase 1b, after a test proves bundle weight/room/
fullness identical for max-stack 1/16/64 and shulker contents with the
real catalog — and if phase 1b ever populates `component_defaults`,
that test must be re-run before the swap, per the in-tree warning.

### 6.2 Replace (the actual step-1 win)
- `src/entities.rs:15434` `build_items` → deleted; mob passes borrow
  `item_catalog()`. If a pass genuinely needs extra tags, it clones
  and uses `with_tags`/`set_tags` on the clone — never mutates the
  shared catalog.
- `src/mob_passive.rs` fox/allay/panda cores: once entities lends the
  catalog, `fox_food(catalog, …)` becomes truthful (food +
  consumable prototypes exist). Adopting `tick_foxes`/`tick_allays`/
  `tick_pandas` themselves is the *next* lane (triage §6 step 3),
  not this spec; step 1 only removes their stated blocker.

### 6.3 Swap only with equivalence proof (not broken today)
`src/items.rs:1015` (weapon_disable_blocking), `:3070`
(mining_damage), `:4622` (stack_max_damage), `:5005` (weapon_damage):
the stack component carries the Bedrock value and the empty catalog
is just the rule engine's handle. Swapping in the real catalog adds a
prototype fallback path; do it one site at a time, each with a test
asserting identical results for component-present, component-absent,
and unknown-item stacks — or leave them and say why. Either is fine;
an unexamined blanket swap is not.

## 7. What this unblocks / what it does not

Unblocks (catalog was the named prerequisite): `foxes` (`fox_food`
truthful), `allays`/`pandas` item reads, villager-food and piglin tag
reads without per-pass synthesis, any `Items::get`-based rule
(equip, cooldown prototype, tool rules) for Bedrock items.

Does **not** unblock, and must not be claimed to:
- `blocks` (`BlockFacts`) — still needs the Java-state-ID →
  Bedrock mapping; catalog deliberately carries no state ids.
- `item_nbt` / `banner_layer` — still need Bedrock NBT encoding work;
  a catalog does not make Java component NBT shippable to a Bedrock
  client (triage §2).
- Loot/enchantment/song/instrument consumers — fields empty (§2.2).
- Any checklist row — grep liveness and unit tests close nothing;
  EXBY's phone test is ground truth (0/158 phone-proven at triage).

## 8. Tests (implementer runs; none run in this docs lane)

Unit tests beside the builder in `src/items.rs` (names indicative):

1. `catalog_covers_item_table` — entry/aux/bedrock-only/collision
   counts sum to `registry().items.len()`; entries > 1,500 (derive
   the floor from the table, don't hardcode a magic total that rots).
2. `catalog_prototypes_bedrock_values` — apple food+consumable,
   sweet_berries food (2, 1.2), ender_pearl max_stack 16 + cooldown
   20 t, goat_horn cooldown 140 t, diamond_pickaxe max_damage 1561,
   iron_axe disable_blocking 5 s, totem death-protection Regeneration
   II 40 s (Bedrock, not Java 45 s), honey_bottle use remainder +
   40 t drink.
3. `fox_food_truthful` — direct vendored call:
   `horizon_gameplay::foxes::fox_food(catalog, "minecraft:sweet_berries")`
   is true; `"minecraft:stone"` false; unknown id false. (This is the
   exact call `mob_passive.rs` says is blocked today.)
4. `catalog_mapping` — `short_grass` present (from `tallgrass`),
   `red_dye` present (dye aux 14), bare `minecraft:dye` absent,
   `beetroot` is the food entry, `snow` is the layer entry,
   bedrock-only sample present and counted, no post-1.21.50 sample
   (e.g. `minecraft:spear`-family) present.
5. `catalog_tags` — piglin_loved contains `gold_ingot`,
   villager_picks_up non-empty, planks tag equals
   `PLANKS_TAG_MEMBERS`, order view matches set view.
6. `catalog_block_items` — `stone`→`stone`; every value is an
   existing catalog key; no entry has `block: Some(_)` (§2.2).
7. `catalog_singleton_and_order` — two `item_catalog()` calls return
   the same allocation (`ptr::eq`); `order` has no duplicates and
   equals `items` key set.
8. `bundle_sites_unchanged` — bundle weight/room/fullness results
   identical before/after step 1 for max-stack 1/16/64 + shulker
   (guards §6.1 even though those sites don't swap).
9. Equivalence tests per §6.3 site swapped, if any.
10. Startup/perf sanity: build time and entry count logged once;
    implementer reports both numbers (Android-relevant) instead of
    asserting "fast". No per-tick allocation added on the read path.

Acceptance for step 1: tests green, `build_items`/`item_info_for`
deleted, audit line in startup log, empty-site grep shows only the
§6.1 keepers (+ any §6.3 sites explicitly left, with reason), and the
report to EXBY states plainly: catalog is Bedrock-table-derived, not
Horizon `items.json`; loot/enchantments/tags beyond §5.5 still empty;
nothing phone-proven yet.

## 9. Order of work

1. Builder + cache + audit + tests 1–7 (no consumer changes).
2. Adapter lend (`horizon_item_catalog`) + startup warm + log line.
3. Entities swap: delete `build_items`/`item_info_for`, borrow catalog;
   mob-passive catalog parameter plumbed (adoption of † ticks is the
   following lane).
4. §6.3 sites one by one with equivalence tests, or documented leave.
5. Report with audit numbers; phone-test candidate only after the
   † adoption lane that consumes it — the catalog alone is invisible
   in game and must not be sold as a gameplay fix.

## 10. Route A, if EXBY ever orders literal `Items::load`

Prerequisites, all currently absent: prepared root from
`horizon-prepare` (Java 26.3 install + server jar + JDK 25,
`docs/PREPARED_RESOURCES.md` §2/§4), a decision on bundling that root
into the APK vs loading from device storage, filtering Java 26.3
prototypes to Bedrock 1.21.50 (drop post-1.21.50 items, override
divergent values with the Bedrock tables — at which point Route B's
builder becomes the override layer anyway), and `BlockFacts` state-id
mapping before `ItemInfo.block` may be populated. Until EXBY decides
that explicitly, Route B is the catalog.

## 11. Honest one-liner for EXBY

کاتالوگ آیتم Horizon هنوز لود نمی‌شه: `Items::load` هیچ صدا‌زننده‌ای
نداره و همه‌جا `Items::empty()` خالیه، برای همین مثلاً `fox_food`
همیشه false می‌ده و ماب‌های † (روباه/آلای/پاندا) گیر کردن. فایل‌های
prepared جاوا (items.json و…) هم روی دیسک نیستن و توی APK هم نیستن،
پس لود literal الان ممکن نیست. قدم ۱ این spec: یه کاتالوگ واقعی و
پر، یک‌بار موقع استارت، از داده‌ی Bedrock موجود توی خود ریپو
(item_table + جدول‌های items.rs + نگاشت اسم/aux رجیستری) ساخته و به
entities/mob قرض داده بشه؛ لوت و انچنتمنت و تگ‌های کامل جاوا هنوز
خالی می‌مونن و صادقانه گفته می‌شه. هیچی روی گوشی تست نشده.
