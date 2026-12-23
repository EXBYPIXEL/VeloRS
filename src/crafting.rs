//! Complete vanilla crafting: shaped/shapeless grid recipes, smelting
//! (furnace/blast/smoker/campfire), stonecutting and smithing.
//!
//! BH lane Horizon wiring (live paths, LGPL-3.0-or-later):
//! bundle weight is a DIRECT `horizon_items` call;
//! every Bedrock recipe also has a full Horizon
//! `mod_api::Recipe` record (`horizon_recipes`, parallel to
//! `recipes`): id/kind, tag-expanded `mod_api::Ingredient`
//! list (shaped pattern cells / shapeless units / cooking
//! input), `results`, cooking time/experience, and a typed
//! `mod_api::RecipeRule` for stonecutting/smithing. Inside
//! this file the grid matcher, station lookups (kind +
//! ingredient membership), recipe-book planner, grid output
//! stacks (`results[0]`), the unlock-toast output name and
//! the ingredient-unlock scan read those records live, not a
//! parallel private table. STATION OUTPUTS ARE NOT YET
//! RECORD-READ AT THEIR LIVE CALL SITES (audit 2026-12-16):
//! `cook_result` / `stonecut_results` / `smithing_result`
//! return the Bedrock row and server.rs (furnace closure,
//! `smithing_output`, `stonecut_output`), containers.rs
//! (`tick_campfire`) and packets.rs (CraftingData) still
//! read the local `r.output` / `r.cook_ticks` / `r.xp`
//! directly -- an earlier header claimed cooking
//! `results[0]` and stonecutting/smithing typed-rule
//! results were already read live there; that was an
//! overclaim. The public record accessor now exists for
//! that switch: `recipe_output` (grid/cooking `results[0]`,
//! stonecutting/smithing typed-rule result, Bedrock `meta`
//! carried from the row), `recipe_cook_params`
//! (record cooking_time/experience), and the station
//! wrappers `cook_result_output` / `cook_station_output`
//! (output + ticks + XP in one call, for the server
//! furnace closure) / `campfire_result_output` /
//! `stonecut_result_outputs` / `stonecut_recipe_output` /
//! `smithing_result_output`. Until those callers (other
//! lanes) switch, station output identity is the local row
//! -- equal to the record by construction (asserted in
//! tests), but not read from it. Tag expansion lists, shaped
//! pattern geometry (the record drops empty cells, so grid
//! dimensions stay here) and the
//! Bedrock recipe table itself are the Bedrock boundary
//! (see `ingredient_matches`).
//! suspicious-stew rows are generated from
//! `horizon_items::flowers::FLOWER_STEW_EFFECTS` (minus
//! post-1.21.50 `golden_dandelion`; poppy is the core
//! row, 16 rows total, including the effective-1.21.50
//! BDS version-overlay recipes torchflower data 10 and
//! open/closed eyeblossom data 11/12, carried by
//! `flowers::STEW_AUX_FLOWERS`)
//! and `match_grid`/`plan_recipe_book_craft` refuse a stew
//! whose grid flower resolves to no
//! `horizon_items::flowers::stew_effect`
//! (`suspicious_stew_effect` returns the Horizon effect and
//! duration verbatim, no Bedrock override); firework star /
//! fade / rocket-with-stars are special grid compositions
//! in `match_grid` (vanilla has no fixed table row for
//! them): dye colours and ids come from
//! `horizon_items::firework::DYE_FIREWORK_COLORS`, shape
//! from `FireworkShape`, and the composition is validated
//! as a Horizon `FireworkExplosion` before the output
//! stack (star meta = first dye's Bedrock colour aux) is
//! returned; `consume_grid` re-validates that exact
//! composition before consuming it.
//!
//! NBT CARRIER (2026-12-16, this lane): `Stack` now carries
//! `nbt: Option<Vec<u8>>`, byte-identical in shape to
//! `packets::ItemStack::nbt` and `containers::Stack::nbt`
//! (raw fixed-LE NBT root compound, `Some(empty)` normalised
//! to `None`, part of `same_item` identity so differently-
//! flavoured stars/stews never merge). `match_grid`,
//! `crafting_preview` (via `match_grid`) and
//! `plan_recipe_book_craft` populate it for every output
//! whose identity is not name/meta alone: firework star
//! (`FireworksItem` compound: colour/fade dye-id byte
//! arrays, flicker/trail/type bytes, `customColor` -- the
//! exact field shape of the creative-catalog star entries
//! in inventory.rs), fade (the input star's explosion is
//! parsed back and preserved, only fade is replaced; a
//! star whose `FireworksItem` fields are malformed is
//! refused, never silently flattened to a plain star),
//! rocket with stars and plain rocket (`Fireworks`
//! compound: explosion list + `Flight` = gunpowder count,
//! catalog rocket shape), and suspicious stew (`Effects`
//! list with `EffectId`/`EffectDuration` from the Horizon
//! flower table via `packets::effect_id`; that stew shape
//! has no in-repo capture, so it is labelled as the
//! Bedrock item-NBT convention, not a verified capture --
//! it is still one well-formed LE compound, and
//! packets.rs `write_stack_extra` re-validates every
//! stack's NBT and degrades malformed bytes to no-NBT
//! instead of emitting a broken packet, so the worst case
//! is a client-ignored entry, never a disconnect).
//! Decoders for the consuming owners live here too:
//! `stew_nbt_effect`, `star_nbt_explosion`,
//! `rocket_nbt_flight`, `rocket_nbt_explosions`.
//! INTEGRATOR HOOKS (other lanes, not done here -- this
//! lane owns only this file): containers.rs
//! `to_crafting_stack` is the one exhaustive
//! `crafting::Stack` literal outside this file and must
//! add `nbt: s.nbt.clone()` (compile break until then,
//! same pattern as the `bundle:` field before it), and
//! `from_crafting_stack` must carry `nbt: s.nbt` instead
//! of `None` or crafter output loses it; server.rs
//! `item_to_craft_stack` must chain
//! `.with_nbt(stack.nbt.clone())` and
//! `craft_stack_to_item` must set `item.nbt =
//! stack.nbt.clone()`, after which the `stew_flowers`
//! side-table can be replaced by `stew_nbt_effect` on the
//! held stack and firework launch/boost can read
//! `rocket_nbt_flight`/`rocket_nbt_explosions`. Until
//! those hooks land the carrier is produced live by the
//! crafting path but dropped at those two conversion
//! boundaries -- stated plainly, not claimed end-to-end.
//! CARRIER CONTINUATION (2026-12-16, same lane):
//! dyeing preserves the input carrier verbatim --
//! bundle contents + item NBT, and shulker-box contents
//! (which live only in the input stack's NBT, so the
//! plain dye row used to delete them); malformed dye-
//! source carrier refuses, never flattens. Unstackable
//! carrier outputs (stew, bundle, shulker) are capped
//! at one craft in `crafting_preview` and
//! `plan_recipe_book_craft`, so no count>1 stack ever
//! carries one carrier identity (stars/rockets stack
//! to 64, uncapped). `smithing_result_output_stack`
//! carries the base stack's meta (durability) + NBT
//! (enchantments/trim/name) through the netherite
//! upgrade; the name-only wrapper cannot. Recipe-book
//! dye plans still cannot preserve filled-bundle /
//! shulker contents (`available` is name counts only)
//! -- the grid path is the preserving one; integrator
//! must not auto-craft dye rows from a filled/named
//! source through the plan.
//! CARRIER CONSISTENCY (2026-12-16, same lane): stack
//! identity is carrier-normalised everywhere --
//! `PartialEq` and `same_item` both read `Some(empty)`
//! bundle/NBT as `None`, recursively in bundle
//! contents (the derived equality and the raw-`Option`
//! bundle compare disagreed with `bundle_contents` /
//! `nbt_bytes`). Every transform-copy path now
//! preserves the whole carrier exactly: dyeing and
//! smithing take the source/base bundle field + NBT
//! verbatim (a plain source yields a plain output, no
//! row carrier leaks in), and firework fade splices
//! the input star's non-firework root fields (name,
//! enchantments) around the new explosion instead of
//! rebuilding a bare star. `recipe_output` carries
//! the row's bundle/NBT alongside its meta, so the
//! record path and the synthetic-row fallback agree.
//! Fresh-output recipes (star/rocket/stew creation)
//! still mint a fresh carrier from the composition.
//! CraftingData outputs stay plain on purpose: packets.rs
//! `write_recipe_output` sends the table row (name/count/
//! meta, no NBT), which is the recipe-book preview form;
//! the real output stack a player takes is the
//! `match_grid` stack above.
//! RECIPE/NBT AUDIT (2026-12-16, same lane): copy paths
//! now normalise the raw carrier fields, not only
//! identity -- a source written as `Some(empty)` bundle
//! or NBT (direct pub-field write at a conversion site)
//! yields `None` on dye/fade/smithing/`recipe_output`
//! outputs instead of propagating the empty form the
//! constructors refuse to mint. The strict NBT reader
//! now also refuses duplicate field names in one
//! compound (first-wins silently picked one of two
//! `FireworkColor`s) and list element tags past 12,
//! including on empty lists. Coloured shulker-box
//! re-dyeing stays UNPROVEN and unimplemented: the dye
//! rows name only the plain `shulker_box`, no tag
//! expansion exists for it (unlike bundles, whose tag
//! is modelled in `horizon_ingredient`), and the dye-
//! source search no longer pretends a coloured box can
//! be the source; a test pins coloured box + dye as
//! no match rather than guessing vanilla behaviour.
//! The meta-only star colour order (crafted white-0
//! meta vs catalog legacy meta, see `bedrock_dye_id`)
//! is likewise left exactly as documented there --
//! provenance is ambiguous, so no flip is guessed.
//!
//! REGISTRY-NAME CONSISTENCY (2026-12-16, same lane):
//! the #logs tag expansion now names only forms that
//! exist in the Bedrock 1.21.50 registry
//! (`data/item_table.txt`): overworld log/wood, nether
//! stem/hyphae, bamboo none -- the old all-woods x
//! all-forms expansion minted 52 invented items
//! (`oak_stem`, `crimson_log`, `bamboo_log`, ...) into
//! the smoker/campfire Horizon records and the matcher
//! accepted them as logs (44 real forms, not 96).
//! `fuel_ticks` likewise accepts the bare Bedrock
//! registry names `fence_gate` / `trapdoor` /
//! `noteblock` (the `s()` aliases for the oak forms /
//! note block), which its suffix and Java-spelling
//! arms missed, so those three live items would not
//! burn. `template_duplication_base` likewise returns
//! the Bedrock registry name `hardened_clay` for the
//! wayfinder/shaper/raiser/host trims, not the Java
//! `terracotta` (no such registry item; `s()` already
//! aliases it in the duplication recipe rows, so the
//! helper disagreed with the live rows it describes).
//! No recipe was added or changed; coloured
//! shulker re-dyeing stays unproven above.
//!
//! FIREWORK NAMESPACE AUDIT (2026-12-16, same lane):
//! `firework_special` matched cells by short name only,
//! so a foreign-namespace stack (`other:paper`,
//! `other:gunpowder`, `other:red_dye`, `other:firework_star`)
//! crafted a vanilla star/fade/rocket although
//! `ingredient_matches` deliberately rejects foreign
//! namespaces -- the special composition was the one
//! matcher bypassing that boundary, and `consume_grid`
//! re-validates through it, so it would also have
//! consumed the foreign cells. Cells must now be bare
//! or exactly `minecraft:<name>` (the forms the plain
//! matcher canonicalises); anything else refuses the
//! whole composition and consumes nothing.
//!
//! STATION NAMESPACE AUDIT (2026-12-16, same lane):
//! the station matchers were the next bypass of that
//! boundary -- `cook_result` / `stonecut_results` /
//! `smithing_result` canonicalised every slot through
//! `s()`, which strips the namespace via `short_name`,
//! so `other:raw_iron` smelted, `other:stone` stonecut
//! and a foreign template/base/addition smithing-
//! upgraded (the stack variant then carried the foreign
//! base's meta/NBT onto the vanilla upgrade, although
//! its carrier handling is otherwise strict: verbatim,
//! malformed refuses -- the same strictness dyeing and
//! firework fade already had, and their grid names were
//! already namespace-guarded). Station slots now go
//! through `station_input`: bare and exactly
//! `minecraft:<name>` (aliases included, via `s()`)
//! resolve as before; any other namespace, or a second
//! colon, refuses. Every wrapper (`cook_result_output`,
//! `campfire_result_output`, `cook_station_output`,
//! `stonecut_result_outputs`, `stonecut_recipe(_output)`,
//! `smithing_result_output(_stack)`) delegates to those
//! three lookups, so the whole station cluster is
//! covered at the one boundary. Remaining name-only
//! planners (`dye_color_id`, map/book/leather/
//! waxed/fuel/`cook_xp`/`template_duplication_base`)
//! were audited but deliberately not folded into
//! that cluster (see the planner audit below).
//!
//! PLANNER NAMESPACE AUDIT (2026-12-16, same lane):
//! those planners plus `suspicious_stew_effect` all
//! matched by `short_name`, so a foreign namespace
//! resolved as vanilla. Caller audit: `fuel_ticks`
//! was the reachable bypass -- containers'
//! `slot_accepts` / hopper routing admitted
//! `other:coal` to the furnace fuel slot and the
//! server furnace tick (fuel lookup = `fuel_ticks`)
//! then consumed it; `dye_color_id` was pre-guarded
//! (firework cells) or constant-fed, and
//! `suspicious_stew_effect` only saw grid cells the
//! plain matcher had already namespace-checked or
//! canonical recipe inputs; map/book/leather/
//! waxed/`cook_xp`/`template_duplication_base` had
//! no production caller (tests/comments only), so
//! they were a latent `pub`-boundary bypass, not a
//! live one. All of them now read names through
//! `planner_short_name`: bare and exactly
//! `minecraft:<name>` resolve as before (aliases
//! included where they already were, e.g. `cook_xp`
//! via `s()`); any other namespace, or a second
//! colon, refuses (`None` / 0). Coloured shulker
//! re-dyeing stays unproven above; not guessed here.
//!
//! UNLOCK NAMESPACE AUDIT (2026-12-16, same lane):
//! `unlock_for_ingredient` was the one remaining
//! incomplete namespace guard -- it refused a foreign
//! prefix (`other:oak_planks`) but let a second colon
//! through (`minecraft:other:oak_planks` starts with
//! `minecraft:`, then `s()`/`short_name` took the last
//! segment and unlocked every oak-planks recipe),
//! although `canonical_recipe_key` (recipe ids),
//! `station_input`, `planner_short_name` and the
//! firework guard all refuse that form. Caller audit:
//! server.rs `unlock_recipes_for_item` feeds held
//! stack names (pickup / give / craft output /
//! container take), which are registry-canonical
//! today, so this was a latent `pub`-boundary bypass,
//! not a proven live one. The ingredient now goes
//! through `planner_short_name` (bare and exactly
//! `minecraft:<name>` resolve, aliases via `s()` as
//! before; any other namespace, a second colon, or
//! an empty name unlocks nothing), and the gated /
//! toast / sync wrappers all delegate to it, so the
//! whole acquisition cluster is covered at the one
//! boundary. Coloured shulker re-dyeing stays
//! unproven above; not guessed here.
//!
//! STATION-KIND AUDIT (2026-12-16, same lane):
//! `cook_station_output` refused a non-cooking kind,
//! but the lookup it wraps did not -- `cook_result`
//! matched any record kind by its first ingredient,
//! so `cook_result(Shaped, "oak_planks")` returned a
//! grid recipe (the oak-slab row) and
//! `cook_result(Shapeless, "oak_log")` the planks row
//! as if they were furnace results, and
//! `cook_result_output` handed the same rows out as
//! station outputs; stonecutting/smithing kinds were
//! None only by accident (their records keep
//! `ingredients` empty and carry the typed rule).
//! Caller audit: production kinds are pinned -- the
//! server furnace closure maps container kind to
//! smelting/blasting/smoking, campfire is pinned in
//! server.rs/containers.rs, and `cook_result_output`
//! has no production caller yet -- so this was a
//! latent `pub`-boundary bypass, not a proven live
//! one. The cooking-kind guard now sits in
//! `cook_result` itself, the one boundary every
//! wrapper (`cook_result_output`,
//! `campfire_result_output`, `cook_station_output`)
//! delegates to, and the station wrapper's duplicate
//! guard is deleted. Coloured shulker re-dyeing
//! stays unproven above; not guessed here.
//!
//! BUNDLE-CARRIER NORMALISATION AUDIT (2026-12-16,
//! same lane): this `Stack` was the one bundle carrier
//! that did not normalise empty inner stacks --
//! containers.rs `Stack::with_bundle` drops them
//! recursively (a nested bundle holding only empties
//! becomes a plain bundle) and packets.rs bundle
//! identity ignores `count <= 0` children, but here
//! `with_bundle` kept `[stone x0]` / `[air x1]`, so
//! `bundle_non_empty` called a phantom-filled bundle
//! filled, `same_item`/`PartialEq` split it from the
//! plain bundle it reads as at both other boundaries,
//! dyeing/smithing/`recipe_output` copied the phantom
//! children verbatim (`bundle_carrier` filtered only
//! the empty vec), and `stack_bundle_weight` weighed
//! them. Caller audit: server.rs
//! `item_to_craft_stack` maps `bundle_items()`
//! recursively with no empty filter, so a held bundle
//! carrying an empty child reached this carrier as-is;
//! containers.rs `to_crafting_stack` already filters,
//! so the crafter path was clean. Contents now
//! normalise recursively at construction and at every
//! carrier copy (empty children dropped, inner
//! `Some(empty)` bundle/NBT read as `None`, all-empty
//! contents are `None`), identity and
//! `bundle_is_empty` ignore empty children even on a
//! raw pub-field write, and the weight reads only
//! real children. `is_empty` also names the whole
//! air family (bare or `minecraft:` `air` /
//! `cave_air` / `void_air`, as containers.rs does; a
//! foreign `other:air` is not vanilla air and still
//! blocks a grid), so an air child is empty here too
//! instead of only `minecraft:air`. The weight entry
//! additionally refuses a second-colon bundle name
//! (`minecraft:other:red_bundle` passed the packets.rs
//! `is_bundle_name` suffix check). Coloured shulker
//! re-dyeing stays unproven above; not guessed here.
//!
//! PLANNER INVENTED-ITEM AUDIT (2026-12-16, same lane):
//! after the namespace guard, planners still matched by
//! affix and so resolved invented names as vanilla:
//! `waxed_copper_variant` took any name containing
//! `copper` and minted a non-registry `waxed_*` output
//! (`copper_sword` -> `waxed_copper_sword`);
//! `leather_dye_plan` took any `leather_*` prefix
//! (`leather_sword`). Caller audit: neither has a
//! production caller today (tests/comments only), so
//! this was a latent `pub`-boundary bypass, not a live
//! one. Both now match exact sets grounded in
//! `data/item_table.txt` / this file's own tables:
//! waxed = the 36 unwaxed forms the build() waxing
//! recipes model, leather = the five registry dyeable
//! items. The former `banner_pattern_plan` duplicate
//! is deleted outright (see the banner note at the
//! special-recipe planners): banner/dye/pattern-item/
//! loom-selection resolution is owned by
//! `horizon_items::banner_layer`, whose production
//! caller is the server loom, so no local exact-set
//! copy remains here to drift from it (the copy also
//! returned the item-name ids `field_masoned` /
//! `bordure_indented` where the owner canonicalises
//! to `bricks` / `curly_border`).
//! Coloured shulker re-dyeing stays unproven above.
//!
//! COUNT-OVERFLOW AUDIT (2026-12-17, same lane): the
//! count arithmetic behind the preview / recipe-book
//! packets used plain i32 ops on caller-held counts --
//! `crafting_preview` multiplied output count by the
//! scarcest grid cell (a corrupt i32::MAX cell wrapped
//! the total negative: a broken stack count on the
//! wire, or a debug panic), `available_counts` /
//! `max_crafts` summed held counts in i32, and
//! `plan_recipe_book_craft` multiplied need/output by
//! a client-requested craft count and allocated
//! `grid_size * grid_size` cells for any grid_size a
//! caller named. Counts now saturate/clamp at i32::MAX
//! (preview times is capped so the total fits, never
//! wraps), non-positive available entries are empty
//! stacks and count for nothing, grid_size is exactly
//! 2 or 3, and a malformed synthetic pattern / desired
//! cell outside the grid refuses instead of panicking.
//! Coloured shulker re-dyeing stays unproven above.
//!
//! DATAPACK FOREIGN-NAMESPACE AUDIT (2026-12-17, same
//! lane): the datapack merge above keeps foreign ids
//! and items verbatim (`gem:smelt_ruby` /
//! `gem:ruby_ore`, pinned in tests) and the grid
//! matcher accepts them, but the namespace guards
//! added by the audits above rejected EVERY foreign
//! namespace at the id/station/unlock/XP entry points
//! -- so a foreign datapack recipe could never be
//! looked up, unlocked (limited crafting blocked it
//! forever, `unlock_all` skipped it), toasted or
//! synced, its station form could never smelt /
//! stonecut / smith, ingredient pickup unlocked
//! nothing, and `cook_xp` read 0. The guards' real
//! invariant was never "foreign refuses": it was
//! "foreign never resolves AS vanilla" (`other:stick`
//! is not `minecraft:stick`, `other:raw_iron` does
//! not smelt, `other:bricks` takes no Bedrock alias).
//! Namespace is now preserved (`canonical_recipe_key`
//! / `canonical_item_name`) and table membership
//! decides: a foreign name resolves only to a foreign
//! table row / ingredient / output that actually
//! exists, exactly as `ingredient_matches` already
//! behaved in the grid. Malformed forms (empty
//! namespace/path, second colon) still refuse, and
//! every prior foreign-refusal test still passes
//! because no vanilla row carries those names.
//! Coloured shulker re-dyeing stays unproven above.
//!
//! DATAPACK NUMERIC-FIELD AUDIT (2026-12-18, same
//! lane): `datapack_recipe` silently defaulted every
//! malformed numeric field instead of refusing the
//! row like its other unrepresentable fields -- a
//! non-integer result `count` (`2.5`, `"8"`) loaded
//! as 1, a string/negative `experience` as 0, a
//! float/negative `cookingtime` as the station
//! default, and an overflowing experience (`1e999`,
//! or finite f64 past f32 range) minted an
//! infinite-XP furnace row; stonecutting also leaked
//! stray `experience`/`cookingtime` values onto its
//! row although its schema has neither field.
//! Present fields must now be well-formed (integer
//! count, finite non-negative f32 experience,
//! unsigned-integer cookingtime within u32 -- past
//! u32::MAX refuses instead of clamping to it) or
//! the recipe refuses and is logged/skipped at
//! merge; absent fields keep the vanilla defaults, and
//! stonecutting xp/ticks are always 0. Coloured
//! shulker re-dyeing stays unproven above.
//!
//! OVERLAPPING-TAG-POOL AUDIT (2026-12-18, same
//! lane): `max_crafts` counted each input's tag pool
//! independently and the recipe-book planner allocated
//! greedily input by input, so two inputs whose
//! candidate sets overlap (a datapack shapeless row
//! naming `oak_planks` -- the #planks tag -- beside
//! exact `spruce_planks`) double-counted one held
//! spruce plank as satisfying both, and a plan with
//! birch + spruce held refused or succeeded purely by
//! inventory order (the tag input stole the exact
//! input's only item). `max_crafts` now decides the
//! overlapping case by max-flow feasibility over the
//! shared pool (disjoint vanilla pools keep the exact
//! per-input formula, so the unlock scan stays
//! linear), auto plans allocate through the same
//! flow, and manual plans backtrack cell by cell
//! (one source stack per cell, as before) instead of
//! committing to the first greedy candidate.
//!
//! MANUAL-PLAN CELL-CAP AUDIT (2026-12-18, same
//! lane): a manual recipe-book plan put `crafts`
//! items in EVERY occupied grid cell (server.rs
//! fills each cell with `plan.crafts`), but manual
//! crafts were capped only by ingredient supply and
//! i32 fit -- a client requesting 255 crafts (the
//! wire field is u8) with enough ingredients planned
//! 255-count grid cells, an invalid over-stack the
//! container sync then carried. Manual crafts now
//! cap at 64, one full stack per cell (the universal
//! cell ceiling; per-item maxima below 64 are not
//! modelled in this file). Auto plans were already
//! capped by the 64 output stack. Coloured shulker
//! re-dyeing stays unproven above.
//!
//! PLAN-SHAPE AUDIT (2026-12-18, same lane): the
//! recipe-book planner charged manual crafts by the
//! shaped pattern's cells but capped them by the
//! `inputs` multiset, without checking the two agree
//! -- a shaped row whose pattern is empty/all-`None`
//! (or whose cells undercount `inputs`, as a datapack
//! filter rewriting one side only can mint) planned
//! a manual craft consuming nothing, and a pattern
//! overcounting `inputs` overcharged. Plans now
//! refuse unless every input count is positive, the
//! unit total fits a grid, and a shaped pattern is
//! non-empty, well-formed and holds exactly that
//! many occupied cells. Coloured shulker re-dyeing
//! stays unproven above.
//!
//! TAG-EXPANSION NAMESPACE AUDIT (2026-12-18, same
//! lane): `horizon_ingredient` read the representative
//! ingredient, the output and the recipe id through
//! `short_name`, so a foreign datapack ingredient
//! spelled like a vanilla tag representative
//! (`gem:oak_planks`, `gem:bundle`) expanded into the
//! vanilla candidate set -- vanilla planks crafted the
//! foreign row, the foreign item itself was not even a
//! candidate, and pickup-unlock keyed on the vanilla
//! members -- while a foreign output spelled like a
//! tag trigger (`gem:furnace` beside a cobblestone
//! ingredient) widened that ingredient to the furnace
//! stone set, and a foreign wood-named output/id
//! (`gem:oak_chair`) suppressed the planks tag a
//! non-wood foreign output kept. Tag expansion is a
//! vanilla-table notion: representative, output and id
//! now read through `planner_short_name`, so only bare
//! / `minecraft:` spellings can trigger or suppress a
//! tag and a foreign ingredient stays the one exact
//! item it names. Coloured shulker re-dyeing stays
//! unproven above.
//!
//! CONSUME-GEOMETRY AUDIT (2026-12-17, same lane):
//! `consume_grid` re-validated firework compositions
//! but consumed every other recipe by ingredient
//! multiset alone, so a shaped recipe consumed from a
//! rearranged grid `match_grid` refuses (stick planks
//! side by side) and a station row consumed from any
//! grid holding its input. Caller audit: both live
//! callers re-match first (server take path, crafter
//! block), so this was a latent stale-grid/`pub`-
//! boundary bypass, not a proven live one. Consume now
//! requires a shaped/shapeless row on a 2x2/3x3 grid
//! and, for shaped rows, a placement (mirror allowed,
//! nothing outside the pattern) the matcher accepts,
//! before the assignment scan runs. Coloured shulker
//! re-dyeing stays unproven above; not guessed here.
//!
//! UNIT-EXPANSION AUDIT (2026-12-18, same lane):
//! `consume_grid` and `shapeless_matches` expanded
//! `inputs` one want per unit BEFORE comparing the
//! total with the occupied-cell count, so a corrupt
//! huge count (a filter rewriting a shaped row's
//! `inputs` without its pattern, or a synthetic row
//! at the `pub` boundary) allocated billions of
//! wants before it could refuse; the shapeless
//! matcher also silently dropped a non-positive
//! count beside a real one. Both now judge the
//! total first (`expanded_input_units`, bounded by
//! the <= 9 occupied cells) and refuse
//! non-positive counts, as the planner already did.
//! Coloured shulker re-dyeing stays unproven above.
//!
//! EMPTY-CELL CARRIER AUDIT (2026-12-18, same lane):
//! `match_grid`'s carrier scans were the one grid
//! reader that did not skip empty cells -- the plain
//! matcher, firework compositions and stew flower
//! all read only non-empty stacks, but the filled-
//! bundle and dye-source finds took the first bundle /
//! plain shulker cell even at count <= 0, so a phantom
//! filled bundle in an otherwise empty cell donated
//! its contents/NBT to a fresh bundle craft (string +
//! leather) or hijacked a real dye source placed
//! after it, and a phantom shulker's contents rode
//! onto a dyed real box; a malformed phantom carrier
//! likewise refused a craft it was no part of. The
//! same empty-stack boundary now guards the two
//! stack-taking carrier entries beside it:
//! `smithing_result_output_stack` refuses an empty
//! base instead of upgrading its meta/NBT, and
//! `stack_bundle_weight` weighs no empty bundle.
//! Coloured shulker re-dyeing stays unproven above.
//!
//! PRODUCTION PATH / BROKEN-PACKET AUDIT (2026-12-16):
//! grid take = server.rs container-14 preview
//! (`craft_preview_gated` -> `match_grid_gated` ->
//! `match_grid`) + `take_result_output` re-match +
//! `consume_grid` (atomic, re-validates firework
//! compositions); recipe book = `plan_recipe_book_craft`
//! (manual places grid cells, auto consumes/delivers the
//! plan output); crafter block = containers.rs
//! `crafter_craft_full` (`match_grid` + `consume_grid`);
//! stations = `cook_result`/`stonecut_results`/
//! `smithing_result` rows (record-read wrappers above
//! still awaiting their call-site switch); CraftingData
//! = packets.rs encoding of `recipes()` (unresolvable
//! names / oversized patterns skipped there, duplicate
//! ids and identity recipes removed at table build here,
//! so no recipe can vanish or break the packet from this
//! side). The 0.7.1 crafting broken packet was NOT a
//! recipe-table defect: it was 46-bit container stack ids
//! overflowing the Varint32 stack-id field (plus
//! unconditional container lists in inline
//! ItemStackResponse builders) -- owned and guarded in
//! packets.rs (`wire_stack_id`, strict
//! `write_stack_extra`/`parse_stack_extra`); nothing in
//! this file mints stack ids or packet bytes, and the
//! NBT added here is fixed-shape LE compounds only, so
//! this lane cannot reintroduce that class of breakage.
//! No validation was weakened for the carrier: stew
//! still refuses effectless flowers, firework
//! compositions still validate dye/shape/modifier counts
//! before any output exists, and malformed input-star
//! NBT now refuses instead of being dropped.
//! Recipe
//! ids are qualified by
//! `horizon_items::recipe_sources::qualified`. Local
//! duplicates deleted: `short_name` is
//! `inventory::gameplay::short_name`, `is_bundle_name` is
//! re-exported from `packets` (single owner), id lookup
//! has one implementation (the Horizon-record index),
//! and the inline `rsplit(':')` copies are gone.
//!
//! STRUCTURAL-DUPLICATE AUDIT vs horizon-items
//! `recipe_sources` / `items` (2026-12-16, this lane):
//! `src/crafting.rs` remains the live owner of the
//! Bedrock recipe table, grid/station matching and the
//! `crafting::Stack` carrier; the horizon-items
//! equivalents are NOT yet wired as replacements and
//! nothing here claims otherwise. Wired slice:
//! `recipe_sources::qualified` is the single owner of
//! bare-id qualification -- `s()`, the tag-expansion
//! canon closure, `ingredient_matches`, and now also
//! the Builder cook/stonecut/smithing recipe ids,
//! `canonical_recipe_key`'s exact key, the stew-flower
//! canonical name and `waxed_copper_variant` (the last
//! six were manual `format!("minecraft:...")` copies;
//! each interpolated name is colon-free by construction
//! -- `short_name` output, a colon-checked path, or a
//! `planner_short_name` -- so `qualified` returns the
//! identical string). Also wired:
//! `horizon_items::recipe_filters` -- `build` loads the
//! operator's `datapacks/` recipe filters
//! (`RecipeFilters::load_bedrock`) and applies them to
//! every table row before dedup, so they remove/rewrite
//! served recipes; no local filter duplicate exists. Also
//! wired: `recipe_sources::load_bedrock` -- `build` merges the
//! operator's datapack recipes (same `datapacks/` folder and
//! switch as the filters) into this table, replacing same-id
//! vanilla rows, before the filter/dedup passes.
//! Not wired: `horizon_items::items::ItemStack` /
//! `Items` (the Java component model;
//! `packets::ItemStack` stays the wire model -- format,
//! field order and serialisation are untouched by this
//! lane -- and `crafting::Stack` stays its Bedrock
//! carrier; `Items::empty()` is read only as the empty
//! catalog argument of the bundle-weight call).
//! Container remainders are Horizon's exact
//! `items::CRAFT_REMAINDERS` table via
//! `items::bedrock_craft_remainder` (`container_remainder`
//! below): the local suffix matcher that accepted
//! invented/foreign `*_milk_bucket`-style names and missed
//! `dragon_breath` is deleted, so a synthetic recipe's
//! foreign ingredient now leaves no container and
//! `dragon_breath` leaves a glass bottle. Likewise the
//! test-only `pub` planners with
//! no production caller yet (map/book/leather/
//! waxed/fuel-xp/template helpers, station record-read
//! wrappers, NBT decoders) are retained integrator
//! hooks documented above, not deleted as dead surface.
//! NOT Horizon, honestly: recipe parsing/matching/grid
//! logic is not vendored at all, and the `mod_api::Recipe`
//! records are BUILT here from the Bedrock table (their
//! `json` is a synthesised descriptor, not a loaded datapack
//! file) -- the
//! `horizon-client-lib` crafting shim says so itself
//! ("Recipe parsing/matching itself is not vendored: the
//! Bedrock server owns crafting in `src/`"), and
//! `horizon-items`/`horizon-gameplay` carry only recipe
//! records, JSON sources and the `/recipe` command host
//! trait (commands lane); the JSON recipe *filters* are
//! wired above. So the recipe/fuel tables, tag expansions
//! and grid matcher below stay Bedrock boundary code.
//! Grid-repair durability is NOT Horizon either: no
//! genuine repair-combine exists in `horizon_items` (only
//! `repair_cost` / `repairable` component data), so
//! `repair_combine_remaining` is honest plain arithmetic for
//! the vanilla 5% rule -- an earlier version dressed that
//! arithmetic up as bundle weight of injected stones plus a
//! readback of an injected `max_damage`, a tautology, removed.
//! No mining, enchant or item-cooldown logic lives in this file
//! (those are wired in `items.rs`/`inventory.rs`). Root
//! Cargo.toml carries the `horizon-items` path dependency.
//! Item identity is the Bedrock namespaced name
//! (`minecraft:oak_planks`); `Stack` mirrors `packets::ItemStack`
//! (name/count/meta plus the planned `ItemStack.bundle` contents,
//! carried here as recursive `Stack`s like `containers::Stack`).
//! A filled bundle used as an ingredient (dyeing) keeps its
//! contents on the output; contents are identity, so filled
//! bundles never merge with empty/plain ones. Conversion sites
//! constructing `crafting::Stack` literally (server.rs grid /
//! recipe-book stacks, containers.rs crafter grid) must supply
//! `bundle:` — carrying the held stack's contents, not `None`,
//! or dyeing a filled bundle in a crafter/table loses them.
//! Bundle weight/capacity validation is a DIRECT
//! `horizon_items::bundle::CustomBundleContents` call
//! (`stack_bundle_weight`); that one is genuine Horizon logic
//! (contents weight/capacity), unlike the repair arithmetic.
//!
//! Recipes are generated from vanilla families (all wood types, tool and
//! armour materials, stone variants, dyes, ...) plus an explicit core
//! list, mirroring Java/Bedrock 1.21.50 vanilla data. Counts are
//! asserted in tests; every output/ingredient name is validated against
//! `data/item_table.txt` by the integrator test in PARALLEL_NOTES.md.

use std::collections::{HashMap, HashSet};
use std::sync::OnceLock;

use crate::inventory::gameplay::short_name;

/// Minimal item stack (name/count/meta/bundle/nbt),
/// convertible to packets::ItemStack. `bundle` mirrors
/// `ItemStack.bundle: Option<Box<BundleData>>`: recursive
/// contents, `None` for every non-bundle stack and for an
/// empty bundle (empty contents normalise to `None` in
/// `with_bundle`, so empty bundles compare/merge as plain
/// stacks). `nbt` mirrors `ItemStack.nbt` /
/// `containers::Stack::nbt` exactly: raw fixed-LE NBT root
/// compound bytes (firework star/rocket, suspicious stew;
/// see the file header), `None` for plain stacks and
/// `Some(empty)` normalised to `None` by `with_nbt`.
#[derive(Clone, Debug, Eq)]
pub struct Stack {
    pub name: String,
    pub count: i32,
    pub meta: u32,
    pub bundle: Option<Box<Vec<Stack>>>,
    pub nbt: Option<Vec<u8>>,
}
/// Equality is carrier-normalised, matching `same_item`
/// plus count: a direct field write of `Some(empty)`
/// bundle contents or `Some(empty)` NBT (conversion
/// sites write the pub fields) is the same stack as
/// `None`, recursively inside bundle contents. The
/// derived impl compared the raw `Option`s, so an
/// empty-carrier stack neither equalled nor merged
/// with the plain stack it reads as everywhere else
/// (`bundle_contents` / `nbt_bytes`).
impl PartialEq for Stack {
    fn eq(&self, other: &Self) -> bool {
        self.count == other.count && self.same_item(other)
    }
}
impl Stack {
    pub fn new(name: &str, count: i32) -> Self {
        Self {
            name: name.to_string(), count, meta: 0,
            bundle: None, nbt: None,
        }
    }
    /// Stack with bundle contents, normalised
    /// recursively (the containers.rs `Stack` rule):
    /// empty inner stacks are dropped, a nested bundle
    /// holding only empties becomes a plain bundle
    /// (still one item), inner `Some(empty)` bundle/NBT
    /// reads as `None`, and all-empty contents are
    /// `None` so an empty bundle is a plain stack.
    pub fn with_bundle(name: &str, count: i32, meta: u32,
                       contents: Vec<Stack>) -> Self {
        Self {
            name: name.to_string(), count, meta,
            bundle: normalized_bundle_contents(contents),
            nbt: None,
        }
    }
    /// This stack with its carrier normalised
    /// recursively (see `with_bundle`); name/count/meta
    /// are untouched, so a real child keeps its
    /// identity and only phantom empties disappear.
    fn normalized_carrier(mut self) -> Self {
        self.nbt = self.nbt.filter(|n| !n.is_empty());
        self.bundle = self.bundle.take()
            .and_then(|contents|
                normalized_bundle_contents(*contents));
        self
    }
    /// Attach the raw LE-NBT carrier (empty -> `None`).
    /// Conversion sites building a crafting stack from a
    /// held `ItemStack`/`containers::Stack` chain this
    /// with that stack's `nbt`, and the reverse conversion
    /// writes `stack.nbt` back -- dropping it at either
    /// boundary loses firework/stew identity (header).
    pub fn with_nbt(mut self, nbt: Option<Vec<u8>>) -> Self {
        self.nbt = nbt.filter(|n| !n.is_empty());
        self
    }
    /// Carrier bytes, `None` when absent/empty (a direct
    /// field write of `Some(empty)` reads as no carrier).
    pub fn nbt_bytes(&self) -> Option<&[u8]> {
        self.nbt.as_deref().filter(|n| !n.is_empty())
    }
    /// Held bundle contents as stored; empty slice for
    /// non-bundles. A raw pub-field write can still
    /// hold phantom empty children here --
    /// `bundle_is_empty` is the emptiness verdict and
    /// construction/carrier copies normalise them out.
    pub fn bundle_contents(&self) -> &[Stack] {
        self.bundle.as_deref().map_or(&[], Vec::as_slice)
    }
    /// True when no real child is held: `None`,
    /// `Some(empty)`, and contents of only empty
    /// stacks (a raw pub-field write the constructor
    /// would have dropped) are all an empty bundle,
    /// matching containers.rs `bundle_non_empty`.
    pub fn bundle_is_empty(&self) -> bool {
        !self.bundle_contents().iter()
            .any(|s| !s.is_empty())
    }
    pub fn bundle_non_empty(&self) -> bool {
        !self.bundle_is_empty()
    }
    /// Bundle carrier for copying onto a transform
    /// output, normalised recursively: `Some(empty)`
    /// and all-empty contents (direct field writes)
    /// copy as `None`, empty children are dropped and
    /// inner empty carriers read as `None` -- the form
    /// `with_bundle` mints, instead of propagating
    /// phantom children raw into the output stack.
    fn bundle_carrier(&self) -> Option<Box<Vec<Stack>>> {
        self.bundle.clone()
            .and_then(|contents|
                normalized_bundle_contents(*contents))
    }
    /// Identity for merging: name, meta, bundle contents
    /// AND NBT carrier (a red star and a blue star, or two
    /// stews with different effects, never merge; empty
    /// carrier reads as `None` on both sides, and empty
    /// inner stacks are ignored at every depth, as in
    /// packets.rs/containers.rs bundle identity -- a
    /// phantom child must not split a bundle from the
    /// plain stack it reads as there).
    pub fn same_item(&self, other: &Stack) -> bool {
        if self.name != other.name
            || self.meta != other.meta
            || self.nbt_bytes() != other.nbt_bytes()
        {
            return false;
        }
        let mut ai = self.bundle_contents().iter()
            .filter(|s| !s.is_empty());
        let mut bi = other.bundle_contents().iter()
            .filter(|s| !s.is_empty());
        loop {
            match (ai.next(), bi.next()) {
                (None, None) => return true,
                (Some(a), Some(b))
                    if a.count == b.count
                        && a.same_item(b) => {}
                _ => return false,
            }
        }
    }
    /// Empty slot / no item: non-positive count, no
    /// name, or the air family in its bare or
    /// `minecraft:` spelling (`air` / `cave_air` /
    /// `void_air`, the containers.rs rule -- legacy or
    /// corrupt data carries the bare id, and a
    /// count > 0 air stack is not a real item). A
    /// foreign namespace (`other:air`) is not vanilla
    /// air and stays a real, grid-blocking stack.
    pub fn is_empty(&self) -> bool {
        self.count <= 0 || self.name.is_empty()
            || matches!(planner_short_name(&self.name),
                Some("air" | "cave_air" | "void_air"))
    }
}

/// Bundle contents in normalised carrier form (see
/// `Stack::with_bundle`), or `None` when nothing real
/// is held. The one normalisation definition behind
/// construction and every carrier copy.
fn normalized_bundle_contents(
    contents: Vec<Stack>,
) -> Option<Box<Vec<Stack>>> {
    let contents: Vec<Stack> = contents.into_iter()
        .filter(|s| !s.is_empty())
        .map(Stack::normalized_carrier)
        .collect();
    (!contents.is_empty()).then(|| Box::new(contents))
}

/// True for the plain and dyed bundle items
/// (`minecraft:bundle`, `minecraft:red_bundle`, ...).
/// Single owner is `packets::is_bundle_name`; re-exported
/// here for existing `crafting::is_bundle_name` callers
/// (the local duplicate, which also accepted a bare
/// `_bundle`, is deleted).
pub use crate::packets::is_bundle_name;

/// Bundle contents weight as an exact fraction (numerator,
/// denominator) by DIRECT Horizon call
/// (`CustomBundleContents::weight` under the vanilla spec):
/// one piece weighs 1/max_stack of the bundle. `max_stack_of`
/// supplies each content item's Bedrock max stack (the empty
/// Horizon catalog has no Bedrock values). None = not a filled
/// bundle,
/// or contents over vanilla capacity (Horizon rejects them).
pub fn stack_bundle_weight(
    stack: &Stack,
    max_stack_of: &dyn Fn(&str) -> i32,
) -> Option<(i64, i64)> {
    // A second colon is a foreign namespace, not a
    // dyed bundle: `minecraft:other:red_bundle` passes
    // the packets.rs suffix check in `is_bundle_name`,
    // so the planner namespace boundary decides here.
    // Only real children weigh anything; a bundle of
    // phantom empties is an empty bundle (None).
    if stack.is_empty()
        || planner_short_name(&stack.name).is_none()
        || !is_bundle_name(&stack.name)
        || stack.bundle_is_empty()
    {
        return None;
    }
    let catalog = horizon_items::items::Items::empty();
    let inside: Vec<horizon_items::items::ItemStack> =
        stack.bundle_contents().iter()
            .filter(|c| !c.is_empty()).map(|c| {
                crate::inventory::items::horizon_bundle_stack(
                    &c.name, c.count, max_stack_of(&c.name))
            }).collect();
    let contents = horizon_items::bundle::CustomBundleContents::from_items(
        &catalog, inside,
        horizon_items::bundle::BundleSpec::VANILLA).ok()?;
    // Horizon weight may exceed capacity without erroring
    // (Java BundleContents.computeContentWeight); over-full
    // contents are not a valid vanilla bundle.
    let w = contents.weight();
    // Vanilla spec capacity is exactly 1/1 (BundleSpec::VANILLA);
    // over-full is weight > 1, no capacity getter needed.
    if i64::from(w.numerator()) > i64::from(w.denominator()) {
        return None;
    }
    Some((i64::from(w.numerator()), i64::from(w.denominator())))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RecipeKind {
    Shaped,
    Shapeless,
    Smelting,
    Blasting,
    Smoking,
    Campfire,
    Stonecutting,
    Smithing,
}

#[derive(Clone, Debug)]
pub struct Recipe {
    pub id: String,
    pub kind: RecipeKind,
    /// Ingredient multiset (name, count). For shaped recipes this is
    /// derived from the pattern.
    pub inputs: Vec<(String, i32)>,
    /// Shaped pattern, row-major, trimmed to its bounding box.
    pub pattern: Option<(usize, usize, Vec<Option<String>>)>,
    pub output: Stack,
    pub xp: f32,
    pub cook_ticks: u32,
}

/// Bedrock alias for a short item name (identity for
/// most names): the single table `s` and the
/// allocation-free canonical fast path
/// (`canonical_item_cow`) both read, so the fast path
/// can never drift from the aliasing it skips.
fn bedrock_alias(short: &str) -> &str {
    match short {
        "bricks" => "brick_block",
        "nether_bricks" => "nether_brick",
        "nether_brick_item" => "netherbrick",
        "red_nether_bricks" => "red_nether_brick",
        "end_stone_bricks" => "end_bricks",
        "end_stone_brick_stairs" => "end_brick_stairs",
        "stone_slab" => "normal_stone_slab",
        "stone_stairs" => "normal_stone_stairs",
        "cobblestone_stairs" => "stone_stairs",
        "item_frame" => "frame",
        "glow_item_frame" => "glow_frame",
        "jack_o_lantern" => "lit_pumpkin",
        "note_block" => "noteblock",
        "oak_button" => "wooden_button",
        "oak_door" => "wooden_door",
        "oak_fence_gate" => "fence_gate",
        "oak_pressure_plate" => "wooden_pressure_plate",
        "oak_trapdoor" => "trapdoor",
        "powered_rail" => "golden_rail",
        "prismarine_bricks_slab" => "prismarine_brick_slab",
        "prismarine_bricks_wall" => "prismarine_wall",
        "dark_prismarine_wall" => "prismarine_wall",
        "rooted_dirt" => "dirt_with_roots",
        "scute" => "turtle_scute",
        "slime_block" => "slime",
        "snow_block" => "snow",
        "terracotta" => "hardened_clay",
        "waxed_copper_block" => "waxed_copper",
        "bamboo_boat" => "bamboo_raft",
        "bamboo_chest_boat" => "bamboo_chest_raft",
        "light_gray_glazed_terracotta" => "silver_glazed_terracotta",
        "nether_quartz_ore" => "quartz_ore",
        "magma_block" => "magma",
        _ if short.ends_with("_bed") && short != "bed" => "bed",
        _ if short.ends_with("_banner") && short != "banner" => "banner",
        other => other,
    }
}

/// Normalise to the Bedrock item-table name. Several Java names differ
/// on Bedrock (bed/banner are single items coloured by meta, etc.).
fn s(name: &str) -> String {
    // Horizon recipe-id qualification (bare -> `minecraft:`);
    // the alias table above is the Bedrock boundary.
    horizon_items::recipe_sources::qualified(
        bedrock_alias(short_name(name)))
}

struct Builder {
    recipes: Vec<Recipe>,
}
impl Builder {
    fn shaped(&mut self, id: &str, rows: &[&str], key: &[(char, &str)], out: &str, count: i32) {
        let h = rows.len();
        let w = rows.iter().map(|r| r.chars().count()).max().unwrap_or(0);
        let mut cells: Vec<Option<String>> = Vec::with_capacity(w * h);
        let mut inputs: HashMap<String, i32> = HashMap::new();
        for row in rows {
            for i in 0..w {
                let c = row.chars().nth(i).unwrap_or(' ');
                if c == ' ' {
                    cells.push(None);
                } else {
                    let item = key.iter().find(|(k, _)| *k == c).map(|(_, v)| s(v))
                        .unwrap_or_else(|| panic!("recipe {id}: no key for {c}"));
                    *inputs.entry(item.clone()).or_insert(0) += 1;
                    cells.push(Some(item));
                }
            }
        }
        // Trim empty border rows/cols so placement anywhere in grid matches.
        let (mut x0, mut y0, mut x1, mut y1) = (w, h, 0usize, 0usize);
        for y in 0..h { for x in 0..w {
            if cells[y * w + x].is_some() {
                x0 = x0.min(x); y0 = y0.min(y); x1 = x1.max(x + 1); y1 = y1.max(y + 1);
            }
        }}
        let (tw, th) = (x1 - x0, y1 - y0);
        let mut trimmed = Vec::with_capacity(tw * th);
        for y in y0..y1 { for x in x0..x1 { trimmed.push(cells[y * w + x].clone()); } }
        let mut inputs: Vec<(String, i32)> = inputs.into_iter().collect();
        inputs.sort();
        self.recipes.push(Recipe {
            id: s(id), kind: RecipeKind::Shaped, inputs,
            pattern: Some((tw, th, trimmed)),
            output: Stack::new(&s(out), count), xp: 0.0, cook_ticks: 0,
        });
    }
    fn shapeless(&mut self, id: &str, inputs: &[(&str, i32)], out: &str, count: i32) {
        self.recipes.push(Recipe {
            id: s(id), kind: RecipeKind::Shapeless,
            inputs: inputs.iter().map(|(n, c)| (s(n), *c)).collect(),
            pattern: None, output: Stack::new(&s(out), count), xp: 0.0, cook_ticks: 0,
        });
    }
    fn cook(&mut self, kind: RecipeKind, input: &str, out: &str, xp: f32, ticks: u32) {
        let tag = match kind {
            RecipeKind::Smelting => "smelting", RecipeKind::Blasting => "blasting",
            RecipeKind::Smoking => "smoking", _ => "campfire",
        };
        self.recipes.push(Recipe {
            id: horizon_items::recipe_sources::qualified(
                &format!("{}_{}", short_name(out), tag)),
            kind, inputs: vec![(s(input), 1)], pattern: None,
            output: Stack::new(&s(out), 1), xp, cook_ticks: ticks,
        });
    }
    fn stonecut(&mut self, input: &str, out: &str, count: i32) {
        self.recipes.push(Recipe {
            id: horizon_items::recipe_sources::qualified(
                &format!("{}_stonecutting_from_{}",
                    short_name(out), short_name(input))),
            kind: RecipeKind::Stonecutting, inputs: vec![(s(input), 1)],
            pattern: None, output: Stack::new(&s(out), count), xp: 0.0, cook_ticks: 0,
        });
    }
    fn smithing(&mut self, template: &str, base: &str, addition: &str, out: &str) {
        self.recipes.push(Recipe {
            id: horizon_items::recipe_sources::qualified(
                &format!("{}_smithing", short_name(out))),
            kind: RecipeKind::Smithing,
            inputs: vec![(s(template), 1), (s(base), 1), (s(addition), 1)],
            pattern: None, output: Stack::new(&s(out), 1), xp: 0.0, cook_ticks: 0,
        });
    }
}

pub const WOODS: &[&str] = &[
    "oak", "spruce", "birch", "jungle", "acacia", "dark_oak", "mangrove",
    "cherry", "pale_oak", "bamboo", "crimson", "warped",
];
pub const COLORS: &[&str] = &[
    "white", "orange", "magenta", "light_blue", "yellow", "lime", "pink",
    "gray", "light_gray", "cyan", "purple", "blue", "brown", "green",
    "red", "black",
];

/// One datapack recipe (Horizon `recipe_sources::load_bedrock`
/// JSON) as a Bedrock table row, or `None` with a warning when
/// the row cannot represent it: a `#tag` or alternatives-array
/// ingredient (Bedrock rows hold one concrete item per slot --
/// picking a representative would silently narrow the recipe),
/// `smithing_trim` (no output item), a pattern over the 3x3 grid,
/// or a missing/invalid result. Vanilla item names pass through
/// `s` (the Java->Bedrock alias table); a foreign namespace keeps
/// its qualified id. A result count outside 1..=64 refuses; cooking
/// time defaults to the station's vanilla ticks.
fn datapack_recipe(id: &str, v: &serde_json::Value) -> Option<Recipe> {
    fn item(v: &serde_json::Value) -> Option<String> {
        let raw = match v {
            serde_json::Value::String(s) => s.as_str(),
            serde_json::Value::Object(o) => o.get("item").and_then(|i| i.as_str())?,
            _ => return None,
        };
        let full = horizon_items::recipe_sources::qualified(raw);
        if full.is_empty() {
            None
        } else if full.starts_with("minecraft:") {
            Some(s(&full))
        } else {
            Some(full)
        }
    }
    fn result(v: &serde_json::Value) -> Option<(String, i32)> {
        // A present count must be an integer: the old
        // `and_then(as_i64).unwrap_or(1)` silently loaded
        // a malformed count (`2.5`, `"8"`) as 1 instead
        // of refusing the row, unlike every other
        // unrepresentable field here.
        fn count(c: Option<&serde_json::Value>) -> Option<i64> {
            match c {
                None => Some(1),
                Some(c) => c.as_i64(),
            }
        }
        let (name, count) = match v.get("result")? {
            serde_json::Value::String(s) => (item(&serde_json::Value::String(s.clone()))?,
                count(v.get("count"))?),
            serde_json::Value::Object(o) => {
                let raw = o.get("id").or_else(|| o.get("item"))?;
                (item(raw)?, count(o.get("count"))?)
            }
            _ => return None,
        };
        (1..=64).contains(&count).then_some((name, count as i32))
    }
    let kind_name = v.get("type").and_then(|t| t.as_str()).unwrap_or_default();
    let (output_name, output_count) = result(v)?;
    let output = Stack::new(&output_name, output_count);
    let row = |kind, inputs, pattern, xp, cook_ticks| Recipe {
        id: horizon_items::recipe_sources::qualified(id),
        kind, inputs, pattern, output: output.clone(), xp, cook_ticks,
    };
    let aggregate = |items: Vec<String>| -> Vec<(String, i32)> {
        let mut inputs: Vec<(String, i32)> = Vec::new();
        for name in items {
            match inputs.iter_mut().find(|(n, _)| *n == name) {
                Some(slot) => slot.1 += 1,
                None => inputs.push((name, 1)),
            }
        }
        inputs.sort();
        inputs
    };
    let recipe = match kind_name {
        "minecraft:crafting_shaped" => {
            let pattern_rows: Vec<&str> = v.get("pattern")?.as_array()?
                .iter().map(|r| r.as_str()).collect::<Option<Vec<_>>>()?;
            let key = v.get("key")?.as_object()?;
            let h = pattern_rows.len();
            let w = pattern_rows.iter().map(|r| r.chars().count()).max().unwrap_or(0);
            if h == 0 || h > 3 || w == 0 || w > 3 {
                return None;
            }
            let mut cells: Vec<Option<String>> = Vec::with_capacity(w * h);
            for line in &pattern_rows {
                let mut chars = line.chars();
                for _ in 0..w {
                    match chars.next() {
                        None | Some(' ') => cells.push(None),
                        Some(c) => cells.push(Some(item(key.get(&c.to_string())?)?)),
                    }
                }
            }
            // Trim empty borders, as Builder::shaped does, so
            // placement anywhere in the grid matches.
            let (mut x0, mut y0, mut x1, mut y1) = (w, h, 0usize, 0usize);
            for y in 0..h { for x in 0..w {
                if cells[y * w + x].is_some() {
                    x0 = x0.min(x); y0 = y0.min(y);
                    x1 = x1.max(x + 1); y1 = y1.max(y + 1);
                }
            }}
            if x1 == 0 {
                return None;
            }
            let (tw, th) = (x1 - x0, y1 - y0);
            let mut trimmed = Vec::with_capacity(tw * th);
            for y in y0..y1 { for x in x0..x1 {
                trimmed.push(cells[y * w + x].clone());
            }}
            let inputs = aggregate(trimmed.iter().flatten().cloned().collect());
            row(RecipeKind::Shaped, inputs, Some((tw, th, trimmed)), 0.0, 0)
        }
        "minecraft:crafting_shapeless" => {
            let items: Vec<String> = v.get("ingredients")?.as_array()?
                .iter().map(item).collect::<Option<Vec<_>>>()?;
            if items.is_empty() || items.len() > 9 {
                return None;
            }
            row(RecipeKind::Shapeless, aggregate(items), None, 0.0, 0)
        }
        "minecraft:smelting" | "minecraft:blasting" | "minecraft:smoking"
        | "minecraft:campfire_cooking" | "minecraft:stonecutting" => {
            let (kind, default_ticks) = match kind_name {
                "minecraft:smelting" => (RecipeKind::Smelting, 200),
                "minecraft:blasting" => (RecipeKind::Blasting, 100),
                "minecraft:smoking" => (RecipeKind::Smoking, 100),
                "minecraft:campfire_cooking" => (RecipeKind::Campfire, 600),
                _ => (RecipeKind::Stonecutting, 0),
            };
            let input = item(v.get("ingredient")?)?;
            // Present numeric fields must be well-formed,
            // never silently defaulted/clamped: a string
            // or negative `experience` loaded as 0, a
            // float/negative `cookingtime` as the station
            // default, and an overflowing experience
            // (`1e999`, or finite f64 past f32 range)
            // minted an infinite-XP furnace row. Absent
            // fields keep the vanilla defaults.
            // Stonecutting has neither field in its
            // schema, so both stay 0 there instead of
            // leaking a stray value onto the row.
            let cooking = kind != RecipeKind::Stonecutting;
            let xp = match v.get("experience") {
                _ if !cooking => 0.0,
                None => 0.0,
                Some(x) => {
                    let xp = x.as_f64()?;
                    if !xp.is_finite() || xp < 0.0
                        || !(xp as f32).is_finite()
                    {
                        return None;
                    }
                    xp as f32
                }
            };
            let ticks = match v.get("cookingtime") {
                _ if !cooking => 0,
                None => default_ticks,
                // Past u32::MAX is unrepresentable in
                // the row: refuse, never clamp to a
                // different cooking time than declared
                // (same verdict as count/experience
                // overflow above).
                Some(t) => u32::try_from(t.as_u64()?).ok()?,
            };
            row(kind, vec![(input, 1)], None, xp, ticks)
        }
        "minecraft:smithing_transform" => {
            let inputs = vec![
                (item(v.get("template")?)?, 1),
                (item(v.get("base")?)?, 1),
                (item(v.get("addition")?)?, 1),
            ];
            row(RecipeKind::Smithing, inputs, None, 0.0, 0)
        }
        _ => return None,
    };
    Some(recipe)
}

fn build() -> Vec<Recipe> {
    let mut b = Builder { recipes: Vec::new() };

    // ---- wood families -------------------------------------------------
    for w in WOODS {
        let planks = format!("{w}_planks");
        // planks from log/wood/stem (bamboo: bamboo_block)
        let logs: Vec<String> = if *w == "bamboo" {
            vec!["bamboo_block".into(), "stripped_bamboo_block".into()]
        } else if *w == "crimson" || *w == "warped" {
            vec![format!("{w}_stem"), format!("stripped_{w}_stem"),
                 format!("{w}_hyphae"), format!("stripped_{w}_hyphae")]
        } else {
            vec![format!("{w}_log"), format!("stripped_{w}_log"),
                 format!("{w}_wood"), format!("stripped_{w}_wood")]
        };
        for log in &logs {
            b.shapeless(&format!("{planks}_from_{log}"), &[(log, 1)], &planks, 4);
        }
        if *w == "bamboo" {
            // 9 bamboo -> bamboo_block (below); planks come from the block.
            b.shaped("bamboo_mosaic", &["PP", "PP"], &[('P', "bamboo_slab")], "bamboo_mosaic", 1);
            b.shaped("bamboo_mosaic_slab", &["PPP"], &[('P', "bamboo_mosaic")], "bamboo_mosaic_slab", 6);
            b.shaped("bamboo_mosaic_stairs", &["P  ", "PP ", "PPP"],
                &[('P', "bamboo_mosaic")], "bamboo_mosaic_stairs", 4);
        }
        let p = planks.as_str();
        b.shaped(&format!("{w}_slab"), &["PPP"], &[('P', p)], &format!("{w}_slab"), 6);
        b.shaped(&format!("{w}_stairs"), &["P  ", "PP ", "PPP"], &[('P', p)], &format!("{w}_stairs"), 4);
        b.shaped(&format!("{w}_fence"), &["PSP", "PSP"],
            &[('P', p), ('S', "stick")], &format!("{w}_fence"), 3);
        b.shaped(&format!("{w}_fence_gate"), &["SPS", "SPS"],
            &[('P', p), ('S', "stick")], &format!("{w}_fence_gate"), 1);
        b.shaped(&format!("{w}_door"), &["PP", "PP", "PP"], &[('P', p)], &format!("{w}_door"), 3);
        b.shaped(&format!("{w}_trapdoor"), &["PPP", "PPP"], &[('P', p)], &format!("{w}_trapdoor"), 2);
        b.shapeless(&format!("{w}_button"), &[(p, 1)], &format!("{w}_button"), 1);
        b.shaped(&format!("{w}_pressure_plate"), &["PP"], &[('P', p)], &format!("{w}_pressure_plate"), 1);
        b.shaped(&format!("{w}_sign"), &["PPP", "PPP", " S "],
            &[('P', p), ('S', "stick")], &format!("{w}_sign"), 3);
        b.shaped(&format!("{w}_hanging_sign"), &["C C", "PPP", "PPP"],
            &[('P', &format!("stripped_{}", logs[0].trim_start_matches("stripped_"))),
              ('C', "chain")], &format!("{w}_hanging_sign"), 6);
        if *w != "crimson" && *w != "warped" {
            b.shaped(&format!("{w}_boat"), &["P P", "PPP"], &[('P', p)], &format!("{w}_boat"), 1);
            b.shapeless(&format!("{w}_chest_boat"),
                &[(&format!("{w}_boat"), 1), ("chest", 1)], &format!("{w}_chest_boat"), 1);
        }
    }

    // ---- core shaped ----------------------------------------------------
    b.shaped("stick", &["P", "P"], &[('P', "oak_planks")], "stick", 4);
    for w in WOODS.iter().skip(1) {
        b.shaped(&format!("stick_from_{w}"), &["P", "P"],
            &[('P', &format!("{w}_planks"))], "stick", 4);
    }
    b.shaped("crafting_table", &["PP", "PP"], &[('P', "oak_planks")], "crafting_table", 1);
    for w in WOODS.iter().skip(1) {
        b.shaped(&format!("crafting_table_from_{w}"), &["PP", "PP"],
            &[('P', &format!("{w}_planks"))], "crafting_table", 1);
    }
    b.shaped("chest", &["PPP", "P P", "PPP"], &[('P', "oak_planks")], "chest", 1);
    for w in WOODS.iter().skip(1) {
        b.shaped(&format!("chest_from_{w}"), &["PPP", "P P", "PPP"],
            &[('P', &format!("{w}_planks"))], "chest", 1);
    }
    b.shaped("barrel", &["PSP", "P P", "PSP"],
        &[('P', "oak_planks"), ('S', "oak_slab")], "barrel", 1);
    b.shaped("furnace", &["CCC", "C C", "CCC"], &[('C', "cobblestone")], "furnace", 1);
    b.shaped("blast_furnace", &["III", "IFI", "SSS"],
        &[('I', "iron_ingot"), ('F', "furnace"), ('S', "smooth_stone")], "blast_furnace", 1);
    b.shaped("smoker", &[" L ", "LFL", " L "],
        &[('L', "oak_log"), ('F', "furnace")], "smoker", 1);
    b.shaped("campfire", &[" S ", "SCS", "LLL"],
        &[('S', "stick"), ('C', "coal"), ('L', "oak_log")], "campfire", 1);
    b.shaped("soul_campfire", &[" S ", "SCS", "LLL"],
        &[('S', "stick"), ('C', "soul_soil"), ('L', "oak_log")], "soul_campfire", 1);
    b.shaped("torch", &["C", "S"], &[('C', "coal"), ('S', "stick")], "torch", 4);
    b.shaped("torch_from_charcoal", &["C", "S"], &[('C', "charcoal"), ('S', "stick")], "torch", 4);
    // Soul torch: coal OR charcoal over soul sand OR soul soil.
    for (id, fuel, soil) in [
        ("soul_torch", "coal", "soul_sand"),
        ("soul_torch_from_charcoal", "charcoal", "soul_sand"),
        ("soul_torch_from_soul_soil", "coal", "soul_soil"),
        ("soul_torch_from_charcoal_and_soul_soil",
            "charcoal", "soul_soil"),
    ] {
        b.shaped(id, &["C", "S", "O"],
            &[('C', fuel), ('S', "stick"), ('O', soil)],
            "soul_torch", 4);
    }
    b.shaped("ladder", &["S S", "SSS", "S S"], &[('S', "stick")], "ladder", 3);
    b.shaped("bed", &["WWW", "PPP"], &[('W', "white_wool"), ('P', "oak_planks")], "white_bed", 1);
    for (ci, c) in COLORS.iter().enumerate().skip(1) {
        // Bedrock bed/banner are single items coloured by
        // aux/meta; without the meta every colour crafted
        // white. COLORS is white 0..black 15 and bed keeps
        // that order, but banner aux is reversed (black 0
        // ..white 15) per docs/AUX_ORDER_EVIDENCE.md
        // (BDS *_banner.json results).
        b.shaped(&format!("{c}_bed"), &["WWW", "PPP"],
            &[('W', &format!("{c}_wool")), ('P', "oak_planks")], &format!("{c}_bed"), 1);
        b.recipes.last_mut().unwrap().output.meta = ci as u32;
        b.shapeless(&format!("{c}_wool_from_dye"),
            &[("white_wool", 1), (&format!("{c}_dye"), 1)], &format!("{c}_wool"), 1);
        b.shaped(&format!("{c}_carpet"), &["WW"], &[('W', &format!("{c}_wool"))],
            &format!("{c}_carpet"), 3);
        b.shaped(&format!("{c}_banner"), &["WWW", "WWW", " S "],
            &[('W', &format!("{c}_wool")), ('S', "stick")], &format!("{c}_banner"), 1);
        b.recipes.last_mut().unwrap().output.meta = 15 - ci as u32;
        b.shapeless(&format!("{c}_concrete_powder"),
            &[("sand", 4), ("gravel", 4), (&format!("{c}_dye"), 1)],
            &format!("{c}_concrete_powder"), 8);
        b.shapeless(&format!("{c}_stained_glass"),
            &[("glass", 8), (&format!("{c}_dye"), 1)], &format!("{c}_stained_glass"), 8);
        b.shaped(&format!("{c}_stained_glass_pane"), &["GGG", "GGG"],
            &[('G', &format!("{c}_stained_glass"))], &format!("{c}_stained_glass_pane"), 16);
        b.shapeless(&format!("{c}_terracotta_from_dye"),
            &[("terracotta", 8), (&format!("{c}_dye"), 1)], &format!("{c}_terracotta"), 8);
        b.shapeless(&format!("{c}_candle_from_dye"),
            &[("candle", 1), (&format!("{c}_dye"), 1)], &format!("{c}_candle"), 1);
        b.shapeless(&format!("{c}_shulker_box_from_dye"),
            &[("shulker_box", 1), (&format!("{c}_dye"), 1)], &format!("{c}_shulker_box"), 1);
    }
    b.shaped("white_carpet", &["WW"], &[('W', "white_wool")], "white_carpet", 3);
    b.shaped("white_banner", &["WWW", "WWW", " S "],
        &[('W', "white_wool"), ('S', "stick")], "white_banner", 1);
    // Reversed banner order: white is aux 15, not 0.
    b.recipes.last_mut().unwrap().output.meta = 15;
    b.shapeless("white_concrete_powder",
        &[("sand", 4), ("gravel", 4), ("white_dye", 1)], "white_concrete_powder", 8);
    b.shapeless("white_stained_glass",
        &[("glass", 8), ("white_dye", 1)], "white_stained_glass", 8);
    b.shaped("white_stained_glass_pane", &["GGG", "GGG"],
        &[('G', "white_stained_glass")], "white_stained_glass_pane", 16);
    b.shapeless("white_terracotta_from_dye",
        &[("terracotta", 8), ("white_dye", 1)], "white_terracotta", 8);
    b.shapeless("white_candle_from_dye",
        &[("candle", 1), ("white_dye", 1)], "white_candle", 1);
    b.shapeless("white_shulker_box_from_dye",
        &[("shulker_box", 1), ("white_dye", 1)], "white_shulker_box", 1);

    // ---- tools & armour -------------------------------------------------
    let materials: &[(&str, &str)] = &[
        ("wooden", "oak_planks"), ("stone", "cobblestone"), ("iron", "iron_ingot"),
        ("golden", "gold_ingot"), ("diamond", "diamond"),
    ];
    for (m, mat) in materials {
        b.shaped(&format!("{m}_pickaxe"), &["MMM", " S ", " S "],
            &[('M', mat), ('S', "stick")], &format!("{m}_pickaxe"), 1);
        b.shaped(&format!("{m}_axe"), &["MM", "MS", " S"],
            &[('M', mat), ('S', "stick")], &format!("{m}_axe"), 1);
        b.shaped(&format!("{m}_shovel"), &["M", "S", "S"],
            &[('M', mat), ('S', "stick")], &format!("{m}_shovel"), 1);
        b.shaped(&format!("{m}_hoe"), &["MM", " S", " S"],
            &[('M', mat), ('S', "stick")], &format!("{m}_hoe"), 1);
        b.shaped(&format!("{m}_sword"), &["M", "M", "S"],
            &[('M', mat), ('S', "stick")], &format!("{m}_sword"), 1);
    }
    let armour: &[(&str, &str)] = &[
        ("leather", "leather"), ("iron", "iron_ingot"), ("golden", "gold_ingot"),
        ("diamond", "diamond"),
    ];
    for (m, mat) in armour {
        b.shaped(&format!("{m}_helmet"), &["MMM", "M M"], &[('M', mat)], &format!("{m}_helmet"), 1);
        b.shaped(&format!("{m}_chestplate"), &["M M", "MMM", "MMM"],
            &[('M', mat)], &format!("{m}_chestplate"), 1);
        b.shaped(&format!("{m}_leggings"), &["MMM", "M M", "M M"],
            &[('M', mat)], &format!("{m}_leggings"), 1);
        b.shaped(&format!("{m}_boots"), &["M M", "M M"], &[('M', mat)], &format!("{m}_boots"), 1);
    }
    b.shaped("turtle_helmet", &["SSS", "S S"], &[('S', "scute")], "turtle_helmet", 1);
    b.shaped("shield", &["PIP", "PPP", " P "],
        &[('P', "oak_planks"), ('I', "iron_ingot")], "shield", 1);
    b.shaped("bow", &[" S", "S S", " S"], &[('S', "string")], "bow", 1);
    // vanilla bow also needs sticks; exact pattern:
    b.recipes.retain(|r| r.id != "minecraft:bow");
    b.shaped("bow", &[" /S", "/ S", " /S"], &[('/', "stick"), ('S', "string")], "bow", 1);
    b.shaped("crossbow", &["SIR", "PTP", " S "],
        &[('S', "stick"), ('I', "iron_ingot"), ('R', "string"),
          ('P', "oak_planks"), ('T', "tripwire_hook")], "crossbow", 1);
    b.shaped("arrow", &["F", "S", "T"],
        &[('F', "flint"), ('S', "stick"), ('T', "feather")], "arrow", 4);
    b.shaped("fishing_rod", &["  S", " SR", "S R"],
        &[('S', "stick"), ('R', "string")], "fishing_rod", 1);
    // Vanilla shapeless (was a shaped diagonal: partial row).
    b.shapeless("flint_and_steel",
        &[("iron_ingot", 1), ("flint", 1)], "flint_and_steel", 1);
    b.shaped("shears", &[" I", "I "], &[('I', "iron_ingot")], "shears", 1);
    b.shaped("bucket", &["I I", " I "], &[('I', "iron_ingot")], "bucket", 1);
    b.shaped("compass", &[" I ", "IRI", " I "],
        &[('I', "iron_ingot"), ('R', "redstone")], "compass", 1);
    b.shaped("clock", &[" G ", "GRG", " G "],
        &[('G', "gold_ingot"), ('R', "redstone")], "clock", 1);
    b.shaped("spyglass", &["A", "C", "C"],
        &[('A', "amethyst_shard"), ('C', "copper_ingot")], "spyglass", 1);
    b.shaped("brush", &["F", "C", "S"],
        &[('F', "feather"), ('C', "copper_ingot"), ('S', "stick")], "brush", 1);
    b.shaped("mace", &["H", "R"], &[('H', "heavy_core"), ('R', "breeze_rod")], "mace", 1);

    // ---- storage / utility blocks --------------------------------------
    let shaped_core: &[(&str, &[&str], &[(char, &str)], &str, i32)] = &[
        ("ender_chest", &["OOO", "OEO", "OOO"], &[('O', "obsidian"), ('E', "ender_eye")], "ender_chest", 1),
        ("shulker_box", &["S", "C", "S"], &[('S', "shulker_shell"), ('C', "chest")], "shulker_box", 1),
        ("hopper", &["I I", "ICI", " I "], &[('I', "iron_ingot"), ('C', "chest")], "hopper", 1),
        ("dispenser", &["CCC", "CBC", "CRC"], &[('C', "cobblestone"), ('B', "bow"), ('R', "redstone")], "dispenser", 1),
        ("dropper", &["CCC", "C C", "CRC"], &[('C', "cobblestone"), ('R', "redstone")], "dropper", 1),
        ("piston", &["PPP", "CIC", "CRC"], &[('P', "oak_planks"), ('C', "cobblestone"), ('I', "iron_ingot"), ('R', "redstone")], "piston", 1),
        ("observer", &["CCC", "RRQ", "CCC"], &[('C', "cobblestone"), ('R', "redstone"), ('Q', "quartz")], "observer", 1),
        ("note_block", &["PPP", "PRP", "PPP"], &[('P', "oak_planks"), ('R', "redstone")], "note_block", 1),
        ("jukebox", &["PPP", "PDP", "PPP"], &[('P', "oak_planks"), ('D', "diamond")], "jukebox", 1),
        ("tnt", &["GSG", "SGS", "GSG"], &[('G', "gunpowder"), ('S', "sand")], "tnt", 1),
        ("enchanting_table", &[" B ", "DOD", "OOO"], &[('B', "book"), ('D', "diamond"), ('O', "obsidian")], "enchanting_table", 1),
        ("anvil", &["III", " i ", "iii"], &[('I', "iron_block"), ('i', "iron_ingot")], "anvil", 1),
        ("grindstone", &["SBS", "P P"], &[('S', "stick"), ('B', "stone_slab"), ('P', "oak_planks")], "grindstone", 1),
        ("stonecutter", &[" I ", "SSS"], &[('I', "iron_ingot"), ('S', "stone")], "stonecutter", 1),
        ("smithing_table", &["II", "PP", "PP"], &[('I', "iron_ingot"), ('P', "oak_planks")], "smithing_table", 1),
        ("cartography_table", &["PP", "WW", "WW"], &[('P', "paper"), ('W', "oak_planks")], "cartography_table", 1),
        ("fletching_table", &["FF", "PP", "PP"], &[('F', "flint"), ('P', "oak_planks")], "fletching_table", 1),
        ("loom", &["SS", "PP"], &[('S', "string"), ('P', "oak_planks")], "loom", 1),
        ("brewing_stand", &[" B ", "CCC"], &[('B', "blaze_rod"), ('C', "cobblestone")], "brewing_stand", 1),
        ("cauldron", &["I I", "I I", "III"], &[('I', "iron_ingot")], "cauldron", 1),
        ("beacon", &["GGG", "GSG", "OOO"], &[('G', "glass"), ('S', "nether_star"), ('O', "obsidian")], "beacon", 1),
        ("conduit", &["SSS", "SHS", "SSS"], &[('S', "nautilus_shell"), ('H', "heart_of_the_sea")], "conduit", 1),
        ("respawn_anchor", &["GGG", "CCC", "GGG"], &[('G', "crying_obsidian"), ('C', "glowstone")], "respawn_anchor", 1),
        ("lodestone", &["SSS", "SIS", "SSS"], &[('S', "chiseled_stone_bricks"), ('I', "netherite_ingot")], "lodestone", 1),
        ("bookshelf", &["PPP", "BBB", "PPP"], &[('P', "oak_planks"), ('B', "book")], "bookshelf", 1),
        ("chiseled_bookshelf", &["PPP", "SSS", "PPP"], &[('P', "oak_planks"), ('S', "oak_slab")], "chiseled_bookshelf", 1),
        // Vanilla lectern: 4 slabs + bookshelf (not 6 slabs).
        ("lectern", &["SSS", " B ", " S "], &[('S', "oak_slab"), ('B', "bookshelf")], "lectern", 1),
        ("composter", &["S S", "S S", "SSS"], &[('S', "oak_slab")], "composter", 1),
        ("beehive", &["PPP", "HHH", "PPP"], &[('P', "oak_planks"), ('H', "honeycomb")], "beehive", 1),
        ("crafter", &["III", "ICI", "RDR"], &[('I', "iron_ingot"), ('C', "crafting_table"), ('R', "redstone"), ('D', "dropper")], "crafter", 1),
        ("decorated_pot", &[" B ", "B B", " B "], &[('B', "brick")], "decorated_pot", 1),
        ("flower_pot", &["B B", " B "], &[('B', "brick")], "flower_pot", 1),
        ("item_frame", &["SSS", "SLS", "SSS"], &[('S', "stick"), ('L', "leather")], "item_frame", 1),
        ("painting", &["SSS", "SWS", "SSS"], &[('S', "stick"), ('W', "white_wool")], "painting", 1),
        ("armor_stand", &["SSS", " S ", "SBS"], &[('S', "stick"), ('B', "smooth_stone_slab")], "armor_stand", 1),
        ("end_rod", &["P", "C"], &[('P', "popped_chorus_fruit"), ('C', "blaze_rod")], "end_rod", 4),
        ("lantern", &["III", "ITI", "III"], &[('I', "iron_nugget"), ('T', "torch")], "lantern", 1),
        ("soul_lantern", &["III", "ITI", "III"], &[('I', "iron_nugget"), ('T', "soul_torch")], "soul_lantern", 1),
        ("chain", &["N", "I", "N"], &[('N', "iron_nugget"), ('I', "iron_ingot")], "chain", 1),
        ("iron_bars", &["III", "III"], &[('I', "iron_ingot")], "iron_bars", 16),
        ("glass_pane", &["GGG", "GGG"], &[('G', "glass")], "glass_pane", 16),
        ("tinted_glass", &[" A ", "AGA", " A "], &[('A', "amethyst_shard"), ('G', "glass")], "tinted_glass", 2),
        ("scaffolding", &["BSB", "B B", "B B"], &[('B', "bamboo"), ('S', "string")], "scaffolding", 6),
        ("bowl", &["P P", " P "], &[('P', "oak_planks")], "bowl", 4),
        ("glass_bottle", &["G G", " G "], &[('G', "glass")], "glass_bottle", 3),
        ("candle", &["S", "H"], &[('S', "string"), ('H', "honeycomb")], "candle", 1),
        // 1.21.50 lead: 4 string + slimeball centre (the
        // 5-string form is 1.21.90+, not this protocol).
        ("lead", &["SS ", "SL ", "  S"],
            &[('S', "string"), ('L', "slime_ball")], "lead", 2),
        ("minecart", &["I I", "III"], &[('I', "iron_ingot")], "minecart", 1),
        ("rail", &["I I", "ISI", "I I"], &[('I', "iron_ingot"), ('S', "stick")], "rail", 16),
        ("powered_rail", &["G G", "GSG", "GRG"], &[('G', "gold_ingot"), ('S', "stick"), ('R', "redstone")], "powered_rail", 6),
        ("detector_rail", &["I I", "IPI", "IRI"], &[('I', "iron_ingot"), ('P', "stone_pressure_plate"), ('R', "redstone")], "detector_rail", 6),
        ("activator_rail", &["ISI", "IRI", "ISI"], &[('I', "iron_ingot"), ('S', "stick"), ('R', "redstone_torch")], "activator_rail", 6),
        ("redstone_torch", &["R", "S"], &[('R', "redstone"), ('S', "stick")], "redstone_torch", 1),
        ("repeater", &["TRT", "SSS"], &[('T', "redstone_torch"), ('R', "redstone"), ('S', "stone")], "repeater", 1),
        ("comparator", &[" T ", "TQT", "SSS"], &[('T', "redstone_torch"), ('Q', "quartz"), ('S', "stone")], "comparator", 1),
        ("lever", &["S", "C"], &[('S', "stick"), ('C', "cobblestone")], "lever", 1),
        ("stone_button", &["S"], &[('S', "stone")], "stone_button", 1),
        ("stone_pressure_plate", &["SS"], &[('S', "stone")], "stone_pressure_plate", 1),
        ("light_weighted_pressure_plate", &["GG"], &[('G', "gold_ingot")], "light_weighted_pressure_plate", 1),
        ("heavy_weighted_pressure_plate", &["II"], &[('I', "iron_ingot")], "heavy_weighted_pressure_plate", 1),
        ("tripwire_hook", &["I", "S", "P"], &[('I', "iron_ingot"), ('S', "stick"), ('P', "oak_planks")], "tripwire_hook", 2),
        ("daylight_detector", &["GGG", "QQQ", "SSS"], &[('G', "glass"), ('Q', "quartz"), ('S', "oak_slab")], "daylight_detector", 1),
        ("target", &[" R ", "RHR", " R "], &[('R', "redstone"), ('H', "hay_block")], "target", 1),
        ("lightning_rod", &["C", "C", "C"], &[('C', "copper_ingot")], "lightning_rod", 1),
        // Bulb: 3 copper blocks in a plus around the blaze
        // rod, redstone below it (not 8 blocks).
        ("copper_bulb", &[" C ", "CBC", " R "], &[('C', "copper_block"), ('B', "blaze_rod"), ('R', "redstone")], "copper_bulb", 4),
        ("iron_door", &["II", "II", "II"], &[('I', "iron_ingot")], "iron_door", 3),
        ("iron_trapdoor", &["II", "II"], &[('I', "iron_ingot")], "iron_trapdoor", 1),
        ("copper_door", &["CC", "CC", "CC"], &[('C', "copper_ingot")], "copper_door", 3),
        ("copper_trapdoor", &["CC", "CC"], &[('C', "copper_ingot")], "copper_trapdoor", 2),
        ("end_crystal", &["GGG", "GEG", "GTG"], &[('G', "glass"), ('E', "ender_eye"), ('T', "ghast_tear")], "end_crystal", 1),
        ("golden_carrot", &["NNN", "NCN", "NNN"], &[('N', "gold_nugget"), ('C', "carrot")], "golden_carrot", 1),
        ("golden_apple", &["GGG", "GAG", "GGG"], &[('G', "gold_ingot"), ('A', "apple")], "golden_apple", 1),
        ("glistering_melon_slice", &["NNN", "NMN", "NNN"], &[('N', "gold_nugget"), ('M', "melon_slice")], "glistering_melon_slice", 1),
    ];
    for (id, rows, key, out, count) in shaped_core {
        b.shaped(id, rows, key, out, *count);
    }

    // ---- shapeless core --------------------------------------------------
    let shapeless_core: &[(&str, &[(&str, i32)], &str, i32)] = &[
        ("firework_rocket", &[("paper", 1), ("gunpowder", 1)], "firework_rocket", 3),
        ("firework_rocket_2", &[("paper", 1), ("gunpowder", 2)], "firework_rocket", 3),
        ("firework_rocket_3", &[("paper", 1), ("gunpowder", 3)], "firework_rocket", 3),
        ("book", &[("paper", 3), ("leather", 1)], "book", 1),
        ("sugar", &[("sugar_cane", 1)], "sugar", 1),
        ("bone_meal", &[("bone", 1)], "bone_meal", 3),
        ("blaze_powder", &[("blaze_rod", 1)], "blaze_powder", 2),
        ("ender_pearl_from", &[("ender_pearl", 1)], "ender_pearl", 1),
        ("clay_ball_from_clay", &[("clay", 1)], "clay_ball", 4),
        ("snowball_from_snow_block", &[("snow_block", 1)], "snowball", 4),
        ("wheat_from_hay_block", &[("hay_block", 1)], "wheat", 9),
        ("pumpkin_pie", &[("pumpkin", 1), ("sugar", 1), ("egg", 1)], "pumpkin_pie", 1),
        ("mushroom_stew", &[("brown_mushroom", 1), ("red_mushroom", 1), ("bowl", 1)], "mushroom_stew", 1),
        ("rabbit_stew", &[("cooked_rabbit", 1), ("carrot", 1), ("baked_potato", 1), ("brown_mushroom", 1), ("bowl", 1)], "rabbit_stew", 1),
        // BDS second row (`rabbit_stew_from_red_mushroom`):
        // either mushroom crafts rabbit stew. The brown
        // row keeps its existing `rabbit_stew` id so
        // recipe unlocks already stored under it survive.
        ("rabbit_stew_from_red_mushroom", &[("cooked_rabbit", 1), ("carrot", 1), ("baked_potato", 1), ("red_mushroom", 1), ("bowl", 1)], "rabbit_stew", 1),
        ("beetroot_soup", &[("beetroot", 6), ("bowl", 1)], "beetroot_soup", 1),
        ("suspicious_stew", &[("brown_mushroom", 1), ("red_mushroom", 1), ("bowl", 1), ("poppy", 1)], "suspicious_stew", 1),
        ("melon_seeds", &[("melon_slice", 1)], "melon_seeds", 1),
        ("pumpkin_seeds", &[("pumpkin", 1)], "pumpkin_seeds", 4),
        ("jack_o_lantern", &[("carved_pumpkin", 1), ("torch", 1)], "jack_o_lantern", 1),
        ("glowstone", &[("glowstone_dust", 4)], "glowstone", 1),
        ("sea_lantern", &[("prismarine_shard", 4), ("prismarine_crystals", 5)], "sea_lantern", 1),
        ("prismarine", &[("prismarine_shard", 4)], "prismarine", 1),
        ("prismarine_bricks", &[("prismarine_shard", 9)], "prismarine_bricks", 1),
        ("dark_prismarine", &[("prismarine_shard", 8), ("black_dye", 1)], "dark_prismarine", 1),
        ("quartz_block", &[("quartz", 4)], "quartz_block", 1),
        ("amethyst_block", &[("amethyst_shard", 4)], "amethyst_block", 1),
        ("copper_block", &[("copper_ingot", 9)], "copper_block", 1),
        ("iron_block", &[("iron_ingot", 9)], "iron_block", 1),
        ("gold_block", &[("gold_ingot", 9)], "gold_block", 1),
        ("diamond_block", &[("diamond", 9)], "diamond_block", 1),
        ("emerald_block", &[("emerald", 9)], "emerald_block", 1),
        ("lapis_block", &[("lapis_lazuli", 9)], "lapis_block", 1),
        ("redstone_block", &[("redstone", 9)], "redstone_block", 1),
        ("coal_block", &[("coal", 9)], "coal_block", 1),
        ("netherite_block", &[("netherite_ingot", 9)], "netherite_block", 1),
        ("raw_iron_block", &[("raw_iron", 9)], "raw_iron_block", 1),
        ("raw_gold_block", &[("raw_gold", 9)], "raw_gold_block", 1),
        ("raw_copper_block", &[("raw_copper", 9)], "raw_copper_block", 1),
        ("bone_block", &[("bone_meal", 9)], "bone_block", 1),
        ("hay_block", &[("wheat", 9)], "hay_block", 1),
        ("dried_kelp_block", &[("dried_kelp", 9)], "dried_kelp_block", 1),
        ("slime_block", &[("slime_ball", 9)], "slime_block", 1),
        ("honey_block", &[("honey_bottle", 4)], "honey_block", 1),
        ("honeycomb_block", &[("honeycomb", 4)], "honeycomb_block", 1),
        ("nether_wart_block", &[("nether_wart", 9)], "nether_wart_block", 1),
        ("iron_ingot_from_block", &[("iron_block", 1)], "iron_ingot", 9),
        ("gold_ingot_from_block", &[("gold_block", 1)], "gold_ingot", 9),
        ("diamond_from_block", &[("diamond_block", 1)], "diamond", 9),
        ("emerald_from_block", &[("emerald_block", 1)], "emerald", 9),
        ("lapis_from_block", &[("lapis_block", 1)], "lapis_lazuli", 9),
        ("redstone_from_block", &[("redstone_block", 1)], "redstone", 9),
        ("coal_from_block", &[("coal_block", 1)], "coal", 9),
        ("copper_ingot_from_block", &[("copper_block", 1)], "copper_ingot", 9),
        ("netherite_ingot_from_block", &[("netherite_block", 1)], "netherite_ingot", 9),
        ("iron_nugget_from_ingot", &[("iron_ingot", 1)], "iron_nugget", 9),
        ("gold_nugget_from_ingot", &[("gold_ingot", 1)], "gold_nugget", 9),
        ("iron_ingot_from_nuggets", &[("iron_nugget", 9)], "iron_ingot", 1),
        ("gold_ingot_from_nuggets", &[("gold_nugget", 9)], "gold_ingot", 1),
        ("netherite_ingot", &[("netherite_scrap", 4), ("gold_ingot", 4)], "netherite_ingot", 1),
        ("lodestone_compass", &[("compass", 1)], "compass", 1),
        ("recovery_compass", &[("compass", 1), ("echo_shard", 8)], "recovery_compass", 1),
        ("mud", &[("dirt", 1), ("water_bucket", 1)], "mud", 1),
        ("packed_mud", &[("mud", 1), ("wheat", 1)], "packed_mud", 1),
        ("coarse_dirt", &[("dirt", 2), ("gravel", 2)], "coarse_dirt", 4),
        ("rooted_dirt", &[("dirt", 1), ("hanging_roots", 1)], "rooted_dirt", 1),
        ("mossy_cobblestone", &[("cobblestone", 1), ("moss_block", 1)], "mossy_cobblestone", 1),
        ("mossy_stone_bricks", &[("stone_bricks", 1), ("moss_block", 1)], "mossy_stone_bricks", 1),
        ("granite", &[("diorite", 1), ("quartz", 1)], "granite", 1),
        ("diorite", &[("cobblestone", 2), ("quartz", 2)], "diorite", 2),
        ("andesite", &[("diorite", 1), ("cobblestone", 1)], "andesite", 2),
        ("blackstone_from", &[("blackstone", 1)], "blackstone", 1),
        ("nether_bricks_from", &[("nether_brick_item", 4)], "nether_bricks", 1),
        ("red_nether_bricks", &[("nether_brick_item", 2), ("nether_wart", 2)], "red_nether_bricks", 1),
        ("end_stone_bricks", &[("end_stone", 4)], "end_stone_bricks", 4),
        ("purpur_block", &[("popped_chorus_fruit", 4)], "purpur_block", 4),
        ("sandstone", &[("sand", 4)], "sandstone", 1),
        ("red_sandstone", &[("red_sand", 4)], "red_sandstone", 1),
        ("bricks", &[("brick", 4)], "bricks", 1),
        ("mud_bricks", &[("packed_mud", 4)], "mud_bricks", 4),
        ("resin_bricks", &[("resin_brick", 4)], "resin_bricks", 1),
        ("stone_bricks", &[("stone", 4)], "stone_bricks", 4),
        ("deepslate_bricks", &[("cobbled_deepslate", 4)], "deepslate_bricks", 4),
        ("deepslate_tiles", &[("deepslate_bricks", 4)], "deepslate_tiles", 4),
        ("polished_deepslate", &[("cobbled_deepslate", 4)], "polished_deepslate", 4),
        ("polished_blackstone", &[("blackstone", 4)], "polished_blackstone", 4),
        ("polished_blackstone_bricks", &[("polished_blackstone", 4)], "polished_blackstone_bricks", 4),
        ("polished_granite", &[("granite", 4)], "polished_granite", 4),
        ("polished_diorite", &[("diorite", 4)], "polished_diorite", 4),
        ("polished_andesite", &[("andesite", 4)], "polished_andesite", 4),
        ("polished_tuff", &[("tuff", 4)], "polished_tuff", 4),
        ("tuff_bricks", &[("polished_tuff", 4)], "tuff_bricks", 4),
        ("chiseled_tuff_from", &[("tuff_slab", 2)], "chiseled_tuff", 1),
        ("cut_copper", &[("copper_block", 4)], "cut_copper", 4),
        ("waxed_copper_block", &[("copper_block", 1), ("honeycomb", 1)], "waxed_copper_block", 1),
        ("quartz_bricks", &[("quartz_block", 4)], "quartz_bricks", 4),
        ("chiseled_quartz_block", &[("quartz_slab", 2)], "chiseled_quartz_block", 1),
        ("chiseled_stone_bricks", &[("stone_brick_slab", 2)], "chiseled_stone_bricks", 1),
        ("chiseled_deepslate", &[("cobbled_deepslate_slab", 2)], "chiseled_deepslate", 1),
        ("chiseled_polished_blackstone", &[("polished_blackstone_slab", 2)], "chiseled_polished_blackstone", 1),
        ("chiseled_sandstone", &[("sandstone_slab", 2)], "chiseled_sandstone", 1),
        ("chiseled_red_sandstone", &[("red_sandstone_slab", 2)], "chiseled_red_sandstone", 1),
        ("cut_sandstone", &[("sandstone_slab", 2)], "cut_sandstone", 1),
        ("cut_red_sandstone", &[("red_sandstone_slab", 2)], "cut_red_sandstone", 1),
        ("chiseled_nether_bricks", &[("nether_brick_slab", 2)], "chiseled_nether_bricks", 1),
        ("chiseled_resin_bricks", &[("resin_brick_slab", 2)], "chiseled_resin_bricks", 1),
        ("chiseled_tuff_bricks", &[("tuff_brick_slab", 2)], "chiseled_tuff_bricks", 1),
        ("chiseled_copper", &[("cut_copper_slab", 2)], "chiseled_copper", 1),
    ];
    // Vanilla shaped rows that were shapeless partials, and
    // vanilla shapeless recipes that were shaped columns.
    b.shaped("paper", &["CCC"], &[('C', "sugar_cane")], "paper", 3);
    b.shaped("bread", &["WWW"], &[('W', "wheat")], "bread", 1);
    b.shaped("cookie", &["WKW"],
        &[('W', "wheat"), ('K', "cocoa_beans")], "cookie", 8);
    b.shaped("cake", &["MMM", "SES", "WWW"],
        &[('M', "milk_bucket"), ('S', "sugar"), ('E', "egg"),
          ('W', "wheat")], "cake", 1);
    b.shaped("calibrated_sculk_sensor", &[" A ", "ASA", " A "],
        &[('A', "amethyst_shard"), ('S', "sculk_sensor")],
        "calibrated_sculk_sensor", 1);
    b.shaped("music_disc_5", &["FFF", "FFF", "FFF"],
        &[('F', "disc_fragment_5")], "music_disc_5", 1);
    b.shaped("polished_basalt", &["BB", "BB"],
        &[('B', "basalt")], "polished_basalt", 4);
    b.shaped("quartz_pillar", &["Q", "Q"],
        &[('Q', "quartz_block")], "quartz_pillar", 2);
    b.shaped("purpur_pillar", &["S", "S"],
        &[('S', "purpur_slab")], "purpur_pillar", 1);
    b.shaped("snow_block", &["SS", "SS"],
        &[('S', "snowball")], "snow_block", 1);
    for (id, inputs, out, count) in [
        ("trapped_chest", &[("chest", 1), ("tripwire_hook", 1)][..],
            "trapped_chest", 1),
        ("sticky_piston", &[("slime_ball", 1), ("piston", 1)][..],
            "sticky_piston", 1),
        ("glow_item_frame",
            &[("glow_ink_sac", 1), ("item_frame", 1)][..],
            "glow_item_frame", 1),
        ("chest_minecart", &[("chest", 1), ("minecart", 1)][..],
            "chest_minecart", 1),
        ("hopper_minecart", &[("hopper", 1), ("minecart", 1)][..],
            "hopper_minecart", 1),
        ("tnt_minecart", &[("tnt", 1), ("minecart", 1)][..],
            "tnt_minecart", 1),
        ("fire_charge",
            &[("coal", 1), ("blaze_powder", 1), ("gunpowder", 1)][..],
            "fire_charge", 3),
        ("writable_book",
            &[("book", 1), ("ink_sac", 1), ("feather", 1)][..],
            "writable_book", 1),
        ("fermented_spider_eye",
            &[("brown_mushroom", 1), ("sugar", 1),
              ("spider_eye", 1)][..],
            "fermented_spider_eye", 1),
        ("magma_cream",
            &[("blaze_powder", 1), ("slime_ball", 1)][..],
            "magma_cream", 1),
        ("ender_eye",
            &[("ender_pearl", 1), ("blaze_powder", 1)][..],
            "ender_eye", 1),
    ] {
        b.shapeless(id, inputs, out, count);
    }
    // Suspicious stew: 16 rows (poppy row is in
    // shapeless_core). The flower set is Horizon's
    // `FLOWER_STEW_EFFECTS`, not a local list -- the
    // deleted local copy could drift from the effect
    // table `suspicious_stew_effect` reads. The only
    // Bedrock-boundary exclusion is post-1.21.50
    // `golden_dandelion`; torchflower and both
    // eyeblossoms craft with aux 10/11/12 from
    // `flowers::stew_flower_aux`.
    for flower in stew_craft_flowers() {
        if flower == "poppy" {
            continue; // core row in shapeless_core
        }
        b.shapeless(&format!("suspicious_stew_from_{flower}"),
            &[("brown_mushroom", 1), ("red_mushroom", 1),
              ("bowl", 1), (flower, 1)],
            "suspicious_stew", 1);
    }
    // Firework star representative row (gunpowder + red
    // dye): vanilla star/fade/rocket-with-stars are
    // special compositions with no fixed table row, so
    // `match_grid` validates the real grid composition
    // (`firework_special`) and returns this row as the
    // recipe identity (unlock gate / recipe book); the
    // output meta is the first dye's Bedrock star meta
    // (legacy dye id, `firework::bedrock_star_meta` of the
    // Horizon `dye_color_id`). `consume_grid` re-validates the
    // composition instead of consuming this row's inputs.
    b.shapeless("firework_star",
        &[("gunpowder", 1), ("red_dye", 1)],
        "firework_star", 1);
    b.recipes.last_mut().unwrap().output.meta =
        horizon_items::firework::bedrock_star_meta(
            dye_color_id("minecraft:red_dye")
                .expect("red is a Horizon dye colour"))
            .expect("red has a Bedrock star meta");
    // Dyed bundles: any bundle (tag, see ingredient_matches) +
    // dye; contents ride along on the output (match_grid).
    for c in COLORS {
        b.shapeless(&format!("{c}_bundle_from_dye"),
            &[("bundle", 1), (&format!("{c}_dye"), 1)],
            &format!("{c}_bundle"), 1);
    }
    for (id, inputs, out, count) in shapeless_core {
        // Skip identity placeholder recipes (kept above only as docs).
        if inputs.len() == 1 && s(inputs[0].0) == s(out) && inputs[0].1 == *count { continue; }
        // Vanilla SHAPED rows stored in the table above as
        // ingredient multisets: a line/L of 4 (or a horizontal
        // slab pair) must NOT match. 9-of-a-kind storage blocks
        // stay shapeless: 9 cells fill the whole 3x3 either way,
        // so matching is already identical.
        const TWO_BY_TWO: &[&str] = &[
            "glowstone", "prismarine", "quartz_block",
            "amethyst_block", "honey_block", "honeycomb_block",
            "nether_bricks_from", "end_stone_bricks",
            "purpur_block", "sandstone", "red_sandstone",
            "bricks", "mud_bricks", "resin_bricks",
            "stone_bricks", "deepslate_bricks", "deepslate_tiles",
            "polished_deepslate", "polished_blackstone",
            "polished_blackstone_bricks", "polished_granite",
            "polished_diorite", "polished_andesite",
            "polished_tuff", "tuff_bricks", "cut_copper",
            "quartz_bricks",
        ];
        const SLAB_COLUMN: &[&str] = &[
            "chiseled_tuff_from", "chiseled_quartz_block",
            "chiseled_stone_bricks", "chiseled_deepslate",
            "chiseled_polished_blackstone", "chiseled_sandstone",
            "chiseled_red_sandstone", "cut_sandstone",
            "cut_red_sandstone", "chiseled_nether_bricks",
            "chiseled_resin_bricks", "chiseled_tuff_bricks",
            "chiseled_copper",
        ];
        match *id {
            "sea_lantern" => b.shaped(id,
                &["SCS", "CCC", "SCS"],
                &[('S', "prismarine_shard"),
                  ('C', "prismarine_crystals")], out, *count),
            "dark_prismarine" => b.shaped(id,
                &["SSS", "SBS", "SSS"],
                &[('S', "prismarine_shard"), ('B', "black_dye")],
                out, *count),
            "red_nether_bricks" => b.shaped(id,
                &["WB", "BW"],
                &[('W', "nether_wart"),
                  ('B', "nether_brick_item")], out, *count),
            _ if TWO_BY_TWO.contains(id) => {
                debug_assert!(inputs.len() == 1 && inputs[0].1 == 4);
                b.shaped(id, &["XX", "XX"],
                    &[('X', inputs[0].0)], out, *count);
            }
            _ if SLAB_COLUMN.contains(id) => {
                debug_assert!(inputs.len() == 1 && inputs[0].1 == 2);
                b.shaped(id, &["X", "X"],
                    &[('X', inputs[0].0)], out, *count);
            }
            _ => b.shapeless(id, inputs, out, *count),
        }
    }

    // ---- stone variants: slab/stairs/wall families ----------------------
    let stone_bases: &[&str] = &[
        "stone", "smooth_stone", "cobblestone", "mossy_cobblestone",
        "stone_bricks",
        "mossy_stone_bricks", "granite", "polished_granite", "diorite",
        "polished_diorite", "andesite", "polished_andesite", "sandstone",
        "smooth_sandstone", "cut_sandstone", "red_sandstone",
        "smooth_red_sandstone", "cut_red_sandstone", "bricks", "mud_bricks",
        "resin_bricks", "nether_bricks", "red_nether_bricks", "blackstone",
        "polished_blackstone", "polished_blackstone_bricks", "end_stone_bricks",
        "prismarine", "prismarine_bricks", "dark_prismarine", "quartz_block",
        "smooth_quartz", "purpur_block", "deepslate_bricks", "deepslate_tiles",
        "cobbled_deepslate", "polished_deepslate", "tuff", "polished_tuff",
        "tuff_bricks", "cut_copper", "exposed_cut_copper",
        "weathered_cut_copper", "oxidized_cut_copper",
    ];
    for base in stone_bases {
        let slab = if *base == "quartz_block" { "quartz_slab".to_string() }
            else if *base == "bricks" { "brick_slab".to_string() }
            else if *base == "nether_bricks" { "nether_brick_slab".to_string() }
            else if *base == "red_nether_bricks" { "red_nether_brick_slab".to_string() }
            else if *base == "end_stone_bricks" { "end_stone_brick_slab".to_string() }
            else if *base == "stone_bricks" { "stone_brick_slab".to_string() }
            else if *base == "mossy_stone_bricks" { "mossy_stone_brick_slab".to_string() }
            else if *base == "deepslate_bricks" { "deepslate_brick_slab".to_string() }
            else if *base == "deepslate_tiles" { "deepslate_tile_slab".to_string() }
            else if *base == "tuff_bricks" { "tuff_brick_slab".to_string() }
            else if *base == "resin_bricks" { "resin_brick_slab".to_string() }
            else if *base == "mud_bricks" { "mud_brick_slab".to_string() }
            else if *base == "polished_blackstone_bricks" { "polished_blackstone_brick_slab".to_string() }
            else if *base == "purpur_block" { "purpur_slab".to_string() }
            else { format!("{base}_slab") };
        let stairs = if *base == "quartz_block" { "quartz_stairs".to_string() }
            else if *base == "bricks" { "brick_stairs".to_string() }
            else if *base == "nether_bricks" { "nether_brick_stairs".to_string() }
            else if *base == "red_nether_bricks" { "red_nether_brick_stairs".to_string() }
            else if *base == "end_stone_bricks" { "end_stone_brick_stairs".to_string() }
            else if *base == "stone_bricks" { "stone_brick_stairs".to_string() }
            else if *base == "mossy_stone_bricks" { "mossy_stone_brick_stairs".to_string() }
            else if *base == "deepslate_bricks" { "deepslate_brick_stairs".to_string() }
            else if *base == "deepslate_tiles" { "deepslate_tile_stairs".to_string() }
            else if *base == "tuff_bricks" { "tuff_brick_stairs".to_string() }
            else if *base == "resin_bricks" { "resin_brick_stairs".to_string() }
            else if *base == "mud_bricks" { "mud_brick_stairs".to_string() }
            else if *base == "polished_blackstone_bricks" { "polished_blackstone_brick_stairs".to_string() }
            else if *base == "purpur_block" { "purpur_stairs".to_string() }
            else { format!("{base}_stairs") };
        b.shaped(&slab, &["BBB"], &[('B', base)], &slab, 6);
        // Cut sandstone has a slab but no stairs in vanilla.
        // Smooth stone / cut sandstone: slab only, no stairs.
        let stairs_ok = !matches!(*base,
            "cut_sandstone" | "cut_red_sandstone" | "smooth_stone");
        if stairs_ok {
            b.shaped(&stairs, &["B  ", "BB ", "BBB"], &[('B', base)], &stairs, 4);
        }
        // walls (not for smooth/cut/quartz/purpur variants in vanilla)
        // No polished-granite/diorite/andesite, prismarine-brick or
        // dark-prismarine wall exists on Bedrock (only prismarine_wall,
        // from prismarine); do not alias them onto real items.
        let wall_ok = !base.starts_with("smooth") && !base.contains("cut")
            && !base.starts_with("polished_granite")
            && !base.starts_with("polished_diorite")
            && !base.starts_with("polished_andesite")
            && !matches!(*base, "quartz_block" | "purpur_block" | "stone"
                | "prismarine_bricks" | "dark_prismarine");
        if wall_ok {
            let wall = if *base == "bricks" { "brick_wall".to_string() }
                else if *base == "nether_bricks" { "nether_brick_wall".to_string() }
                else if *base == "red_nether_bricks" { "red_nether_brick_wall".to_string() }
                else if *base == "end_stone_bricks" { "end_stone_brick_wall".to_string() }
                else if *base == "stone_bricks" { "stone_brick_wall".to_string() }
                else if *base == "mossy_stone_bricks" { "mossy_stone_brick_wall".to_string() }
                else if *base == "deepslate_bricks" { "deepslate_brick_wall".to_string() }
                else if *base == "deepslate_tiles" { "deepslate_tile_wall".to_string() }
                else if *base == "tuff_bricks" { "tuff_brick_wall".to_string() }
                else if *base == "resin_bricks" { "resin_brick_wall".to_string() }
                else if *base == "mud_bricks" { "mud_brick_wall".to_string() }
                else if *base == "polished_blackstone_bricks" { "polished_blackstone_brick_wall".to_string() }
                else { format!("{base}_wall") };
            b.shaped(&wall, &["BBB", "BBB"], &[('B', base)], &wall, 6);
            b.stonecut(base, &wall, 1);
        }
        // stonecutting: slab x2, stairs, wall where applicable
        b.stonecut(base, &slab, 2);
        if stairs_ok {
            b.stonecut(base, &stairs, 1);
        }
    }
    // extra stonecutting chains
    let stonecut_extra: &[(&str, &str, i32)] = &[
        ("stone", "stone_bricks", 1), ("stone", "chiseled_stone_bricks", 1),
        ("cobblestone", "stone_bricks", 1),
        ("sandstone", "chiseled_sandstone", 1), ("sandstone", "cut_sandstone", 1),
        ("red_sandstone", "chiseled_red_sandstone", 1), ("red_sandstone", "cut_red_sandstone", 1),
        ("quartz_block", "chiseled_quartz_block", 1), ("quartz_block", "quartz_pillar", 1),
        ("quartz_block", "quartz_bricks", 1),
        ("cobbled_deepslate", "deepslate_bricks", 1), ("cobbled_deepslate", "deepslate_tiles", 1),
        ("cobbled_deepslate", "polished_deepslate", 1), ("cobbled_deepslate", "chiseled_deepslate", 1),
        ("deepslate_bricks", "deepslate_tiles", 1),
        ("blackstone", "polished_blackstone", 1), ("blackstone", "polished_blackstone_bricks", 1),
        ("polished_blackstone", "polished_blackstone_bricks", 1),
        ("polished_blackstone", "chiseled_polished_blackstone", 1),
        ("tuff", "polished_tuff", 1), ("tuff", "tuff_bricks", 1), ("tuff", "chiseled_tuff", 1),
        ("polished_tuff", "tuff_bricks", 1), ("tuff_bricks", "chiseled_tuff_bricks", 1),
        // Copper chiseled is owned by the copper family below
        // (1 block -> 4 chiseled, vanilla); a second row here
        // at count 1 survived exact-dedup (count differs) and
        // put two ambiguous chiseled_copper entries, sharing
        // one base id, into CraftingData.
        ("copper_block", "cut_copper", 4),
        ("exposed_copper", "exposed_cut_copper", 4), ("weathered_copper", "weathered_cut_copper", 4),
        ("oxidized_copper", "oxidized_cut_copper", 4),
        ("end_stone", "end_stone_bricks", 1),
        // Smooth stone/sandstone are furnace-only outputs;
        // the stonecutter must not shortcut the smelt.
        // (Cobblestone -> stone bricks above IS Bedrock.)
        ("mossy_cobblestone", "mossy_cobblestone_wall", 1),
        ("mossy_stone_bricks", "mossy_stone_brick_wall", 1),
        ("granite", "polished_granite", 1), ("diorite", "polished_diorite", 1),
        ("andesite", "polished_andesite", 1),
    ];
    for (i, o, c) in stonecut_extra { b.stonecut(i, o, *c); }

    // ---- smelting / blasting / smoking / campfire -----------------------
    let smelt: &[(&str, &str, f32)] = &[
        ("raw_iron", "iron_ingot", 0.7), ("iron_ore", "iron_ingot", 0.7),
        ("deepslate_iron_ore", "iron_ingot", 0.7),
        ("raw_gold", "gold_ingot", 1.0), ("gold_ore", "gold_ingot", 1.0),
        ("deepslate_gold_ore", "gold_ingot", 1.0), ("nether_gold_ore", "gold_ingot", 1.0),
        ("raw_copper", "copper_ingot", 0.7), ("copper_ore", "copper_ingot", 0.7),
        ("deepslate_copper_ore", "copper_ingot", 0.7),
        ("ancient_debris", "netherite_scrap", 2.0),
        ("diamond_ore", "diamond", 1.0),
        ("deepslate_diamond_ore", "diamond", 1.0),
        ("emerald_ore", "emerald", 1.0),
        ("deepslate_emerald_ore", "emerald", 1.0),
        ("redstone_ore", "redstone", 0.7),
        ("deepslate_redstone_ore", "redstone", 0.7),
        ("lapis_ore", "lapis_lazuli", 0.2),
        ("deepslate_lapis_ore", "lapis_lazuli", 0.2),
        ("coal_ore", "coal", 0.1),
        ("deepslate_coal_ore", "coal", 0.1),
        // Bedrock id is quartz_ore (s() aliases the Java name);
        // gilded blackstone is NOT smeltable in vanilla (not an
        // ore -- mining drops nuggets, furnace/blast reject it).
        ("nether_quartz_ore", "quartz", 0.2),
        ("stone_bricks", "cracked_stone_bricks", 0.1),
        ("deepslate_bricks", "cracked_deepslate_bricks", 0.1),
        ("deepslate_tiles", "cracked_deepslate_tiles", 0.1),
        ("nether_bricks", "cracked_nether_bricks", 0.1),
        ("polished_blackstone_bricks", "cracked_polished_blackstone_bricks", 0.1),
        ("sand", "glass", 0.1), ("red_sand", "glass", 0.1),
        ("cobblestone", "stone", 0.1), ("stone", "smooth_stone", 0.1),
        ("sandstone", "smooth_sandstone", 0.1), ("red_sandstone", "smooth_red_sandstone", 0.1),
        ("quartz_block", "smooth_quartz", 0.1),
        ("clay_ball", "brick", 0.3), ("clay", "terracotta", 0.35),
        ("netherrack", "nether_brick_item", 0.1),
        ("basalt", "smooth_basalt", 0.1),
        ("cobbled_deepslate", "deepslate", 0.1),
        ("wet_sponge", "sponge", 0.15),
        ("oak_log", "charcoal", 0.15), ("spruce_log", "charcoal", 0.15),
        ("birch_log", "charcoal", 0.15), ("jungle_log", "charcoal", 0.15),
        ("acacia_log", "charcoal", 0.15), ("dark_oak_log", "charcoal", 0.15),
        ("mangrove_log", "charcoal", 0.15), ("cherry_log", "charcoal", 0.15),
        ("pale_oak_log", "charcoal", 0.15),
        // Bedrock XP differs from Java here: cactus 0.2 (JE 1.0),
        // sea pickle 0.2 (JE 0.1).
        ("cactus", "green_dye", 0.2), ("sea_pickle", "lime_dye", 0.2),
        ("chorus_fruit", "popped_chorus_fruit", 0.1),
        ("resin_clump", "resin_brick", 0.1),
        ("iron_sword", "iron_nugget", 0.1), ("iron_pickaxe", "iron_nugget", 0.1),
        ("iron_axe", "iron_nugget", 0.1), ("iron_shovel", "iron_nugget", 0.1),
        ("iron_hoe", "iron_nugget", 0.1), ("iron_helmet", "iron_nugget", 0.1),
        ("iron_chestplate", "iron_nugget", 0.1), ("iron_leggings", "iron_nugget", 0.1),
        ("iron_boots", "iron_nugget", 0.1), ("chainmail_helmet", "iron_nugget", 0.1),
        ("chainmail_chestplate", "iron_nugget", 0.1),
        ("chainmail_leggings", "iron_nugget", 0.1), ("chainmail_boots", "iron_nugget", 0.1),
        ("golden_sword", "gold_nugget", 0.1), ("golden_pickaxe", "gold_nugget", 0.1),
        ("golden_axe", "gold_nugget", 0.1), ("golden_shovel", "gold_nugget", 0.1),
        ("golden_hoe", "gold_nugget", 0.1), ("golden_helmet", "gold_nugget", 0.1),
        ("golden_chestplate", "gold_nugget", 0.1), ("golden_leggings", "gold_nugget", 0.1),
        ("golden_boots", "gold_nugget", 0.1), ("golden_horse_armor", "gold_nugget", 0.1),
        ("iron_horse_armor", "iron_nugget", 0.1),
    ];
    for (i, o, xp) in smelt {
        b.cook(RecipeKind::Smelting, i, o, *xp, 200);
        // ores/raw metals also blast at half time
        if i.contains("ore") || i.starts_with("raw_")
            || *i == "ancient_debris" || o.ends_with("_nugget") {
            b.cook(RecipeKind::Blasting, i, o, *xp, 100);
        }
    }
    // Raw metal blocks smelt to the metal block (plan-2007
    // §2.2): furnace + blast, written out explicitly rather
    // than left to the `raw_` blast heuristic above. XP is
    // 9x the ingot row (6.3 / 9.0 / 6.3).
    for (i, o, xp) in [
        ("raw_iron_block", "iron_block", 6.3f32),
        ("raw_gold_block", "gold_block", 9.0),
        ("raw_copper_block", "copper_block", 6.3),
    ] {
        b.cook(RecipeKind::Smelting, i, o, xp, 200);
        b.cook(RecipeKind::Blasting, i, o, xp, 100);
    }
    for w in WOODS {
        let variants: Vec<String> = if *w == "bamboo" {
            vec!["bamboo_block".into(), "stripped_bamboo_block".into()]
        } else if *w == "crimson" || *w == "warped" {
            // Nether stems/hyphae are not flammable: no charcoal.
            Vec::new()
        } else {
            vec![format!("stripped_{w}_log"), format!("{w}_wood"),
                 format!("stripped_{w}_wood")]
        };
        for v in &variants {
            b.cook(RecipeKind::Smelting, v, "charcoal", 0.15, 200);
        }
    }
    let food: &[(&str, &str, f32)] = &[
        ("porkchop", "cooked_porkchop", 0.35), ("beef", "cooked_beef", 0.35),
        ("chicken", "cooked_chicken", 0.35), ("mutton", "cooked_mutton", 0.35),
        ("rabbit", "cooked_rabbit", 0.35), ("cod", "cooked_cod", 0.35),
        ("salmon", "cooked_salmon", 0.35), ("potato", "baked_potato", 0.35),
        ("kelp", "dried_kelp", 0.1),
    ];
    for (i, o, xp) in food {
        b.cook(RecipeKind::Smelting, i, o, *xp, 200);
        b.cook(RecipeKind::Smoking, i, o, *xp, 100);
        b.cook(RecipeKind::Campfire, i, o, *xp, 600);
    }
    for c in COLORS {
        b.cook(RecipeKind::Smelting, &format!("{c}_terracotta"),
            &format!("{c}_glazed_terracotta"), 0.1, 200);
    }

    // ---- smithing: netherite upgrade + trims ----------------------------
    for piece in ["sword", "pickaxe", "axe", "shovel", "hoe",
                  "helmet", "chestplate", "leggings", "boots"] {
        b.smithing("netherite_upgrade_smithing_template",
            &format!("diamond_{piece}"), "netherite_ingot", &format!("netherite_{piece}"));
    }
    // Pattern -> duplication base block is owned by
    // horizon_items::item_data (the trim component module);
    // these rows only register the recipes from that table.
    for &(t, base) in
        horizon_items::item_data::BEDROCK_TRIM_TEMPLATE_DUPLICATION_BASES
    {
        b.shaped(&format!("{t}_armor_trim_smithing_template_copy"),
            &["DTD", "DBD", "DDD"],
            &[('D', "diamond"), ('T', &format!("{t}_armor_trim_smithing_template")),
              ('B', base)],
            &format!("{t}_armor_trim_smithing_template"), 2);
    }
    b.shaped("netherite_upgrade_smithing_template_copy",
        &["DTD", "DBD", "DDD"],
        &[('D', "diamond"), ('T', "netherite_upgrade_smithing_template"),
          ('B', horizon_items::item_data::
              BEDROCK_NETHERITE_TEMPLATE_DUPLICATION_BASE)],
        "netherite_upgrade_smithing_template", 2);

    // ---- dyes ------------------------------------------------------------
    let dye_src: &[(&str, &str)] = &[
        ("poppy", "red_dye"), ("red_tulip", "red_dye"), ("rose_bush", "red_dye"),
        ("beetroot", "red_dye"), ("dandelion", "yellow_dye"), ("sunflower", "yellow_dye"),
        ("cornflower", "blue_dye"), ("lapis_lazuli", "blue_dye"),
        ("allium", "magenta_dye"), ("lilac", "magenta_dye"), ("pink_tulip", "pink_dye"),
        ("peony", "pink_dye"), ("oxeye_daisy", "light_gray_dye"),
        ("azure_bluet", "light_gray_dye"), ("white_tulip", "light_gray_dye"),
        ("orange_tulip", "orange_dye"), ("torchflower", "orange_dye"),
        ("lily_of_the_valley", "white_dye"), ("bone_meal", "white_dye"),
        ("ink_sac", "black_dye"), ("wither_rose", "black_dye"),
        ("cocoa_beans", "brown_dye"), ("pitcher_plant", "cyan_dye"),
        ("blue_orchid", "light_blue_dye"), ("closed_eyeblossom", "gray_dye"),
        ("open_eyeblossom", "orange_dye"),
    ];
    for (src, dye) in dye_src {
        let count = if *src == "rose_bush" || *src == "lilac" || *src == "peony"
            || *src == "sunflower" { 2 } else { 1 };
        b.shapeless(&format!("{dye}_from_{src}"), &[(src, 1)], dye, count);
    }
    let dye_mix: &[(&str, &str, &str)] = &[
        ("red_dye", "yellow_dye", "orange_dye"), ("red_dye", "blue_dye", "purple_dye"),
        ("blue_dye", "green_dye", "cyan_dye"), ("blue_dye", "white_dye", "light_blue_dye"),
        ("green_dye", "white_dye", "lime_dye"), ("red_dye", "white_dye", "pink_dye"),
        ("purple_dye", "pink_dye", "magenta_dye"), ("black_dye", "white_dye", "gray_dye"),
        ("gray_dye", "white_dye", "light_gray_dye"),
    ];
    for (a, c, out) in dye_mix {
        b.shapeless(&format!("{out}_mix"), &[(a, 1), (c, 1)], out, 2);
    }

    // ---- BH-lane15: missing vanilla recipes ---------------------------
    // Bundle (1.21.50: shapeless string + leather), wolf armour,
    // leather horse armour, maps, bamboo block, wind charges and the
    // compact-block family that was absent from the registry.
    b.shapeless("bundle", &[("string", 1), ("leather", 1)], "bundle", 1);
    b.shaped("wolf_armor", &["A  ", "AAA", "A A"],
        &[('A', "armadillo_scute")], "wolf_armor", 1);
    b.shaped("leather_horse_armor", &["L L", "LLL", "L L"],
        &[('L', "leather")], "leather_horse_armor", 1);
    b.shaped("empty_map", &["PPP", "PPP", "PPP"],
        &[('P', "paper")], "empty_map", 1);
    b.shaped("empty_locator_map", &["PPP", "PCP", "PPP"],
        &[('P', "paper"), ('C', "compass")], "empty_map", 1);
    // Bedrock locator map is empty_map aux/meta 2 (see items.rs).
    b.recipes.last_mut().unwrap().output.meta = 2;
    b.shaped("bamboo_block", &["BBB", "BBB", "BBB"],
        &[('B', "bamboo")], "bamboo_block", 1);
    b.shapeless("wind_charge", &[("breeze_rod", 1)], "wind_charge", 4);
    b.shapeless("packed_ice", &[("ice", 9)], "packed_ice", 1);
    b.shapeless("blue_ice", &[("packed_ice", 9)], "blue_ice", 1);
    // Vanilla 2x2 shaped compact blocks (not shapeless).
    b.shaped("clay", &["XX", "XX"], &[('X', "clay_ball")], "clay", 1);
    b.shaped("magma_block", &["XX", "XX"],
        &[('X', "magma_cream")], "magma_block", 1);
    b.shaped("dripstone_block", &["XX", "XX"],
        &[('X', "pointed_dripstone")], "dripstone_block", 1);
    b.shapeless("muddy_mangrove_roots",
        &[("mud", 1), ("mangrove_roots", 1)], "muddy_mangrove_roots", 1);
    b.shaped("moss_carpet", &["MM"], &[('M', "moss_block")],
        "moss_carpet", 3);
    b.shaped("pale_moss_carpet", &["MM"], &[('M', "pale_moss_block")],
        "pale_moss_carpet", 3);
    b.shaped("snow_layer", &["SSS"], &[('S', "snow_block")],
        "snow_layer", 6);
    b.shapeless("copper_ingot_from_waxed_copper",
        &[("waxed_copper", 1)], "copper_ingot", 9);

    // Copper family at every oxidation stage, waxed and unwaxed.
    // Crafting/stonecutting/waxing all stay within one stage+wax
    // state (vanilla); ageing itself is block-tick, not a recipe.
    // Name shapes differ per form, hence the explicit table:
    // (block, cut, slab, stairs, chiseled, grate, bulb, door, trapdoor)
    let copper_forms: &[(&str, [&str; 9])] = &[
        ("", ["copper_block", "cut_copper", "cut_copper_slab",
            "cut_copper_stairs", "chiseled_copper", "copper_grate",
            "copper_bulb", "copper_door", "copper_trapdoor"]),
        ("exposed", ["exposed_copper", "exposed_cut_copper",
            "exposed_cut_copper_slab", "exposed_cut_copper_stairs",
            "exposed_chiseled_copper", "exposed_copper_grate",
            "exposed_copper_bulb", "exposed_copper_door",
            "exposed_copper_trapdoor"]),
        ("weathered", ["weathered_copper", "weathered_cut_copper",
            "weathered_cut_copper_slab", "weathered_cut_copper_stairs",
            "weathered_chiseled_copper", "weathered_copper_grate",
            "weathered_copper_bulb", "weathered_copper_door",
            "weathered_copper_trapdoor"]),
        ("oxidized", ["oxidized_copper", "oxidized_cut_copper",
            "oxidized_cut_copper_slab", "oxidized_cut_copper_stairs",
            "oxidized_chiseled_copper", "oxidized_copper_grate",
            "oxidized_copper_bulb", "oxidized_copper_door",
            "oxidized_copper_trapdoor"]),
    ];
    let waxed_name = |name: &str| -> String {
        // waxed_copper (block) / waxed_cut_copper /
        // waxed_exposed_copper / waxed_exposed_cut_copper / ...
        format!("waxed_{}", name.strip_suffix("_block").unwrap_or(name))
    };
    for (_, forms) in copper_forms {
        for waxed in [false, true] {
            let f: Vec<String> = forms.iter().map(|n|
                if waxed { waxed_name(n) } else { n.to_string() }).collect();
            let (block, cut, slab, stairs, chiseled, grate, bulb) =
                (&f[0], &f[1], &f[2], &f[3], &f[4], &f[5], &f[6]);
            b.shaped(&format!("{cut}_from_block"), &["CC", "CC"],
                &[('C', block.as_str())], cut, 4);
            b.shaped(grate, &[" C ", "C C", " C "],
                &[('C', block.as_str())], grate, 4);
            b.shaped(bulb, &[" C ", "CBC", " R "],
                &[('C', block.as_str()), ('B', "blaze_rod"),
                  ('R', "redstone")], bulb, 4);
            b.shaped(chiseled, &["S", "S"],
                &[('S', slab.as_str())], chiseled, 1);
            // Doors/trapdoors at every stage+wax state (were
            // plain-copper only). Plain unwaxed rows already
            // exist in shaped_core (ingot ingredient); every
            // other state crafts from its copper block form.
            if waxed || block.as_str() != "copper_block" {
                let (door, trapdoor) = (&f[7], &f[8]);
                b.shaped(door, &["CC", "CC", "CC"],
                    &[('C', block.as_str())], door, 3);
                b.shaped(trapdoor, &["CC", "CC"],
                    &[('C', block.as_str())], trapdoor, 2);
            }
            // Stonecutter: 1 block -> 4 cut/grate/chiseled/stairs,
            // 8 slabs; 1 cut -> chiseled/slab x2/stairs.
            b.stonecut(block, cut, 4);
            b.stonecut(block, grate, 4);
            b.stonecut(block, chiseled, 4);
            b.stonecut(block, slab, 8);
            b.stonecut(block, stairs, 4);
            b.stonecut(cut, chiseled, 1);
            b.stonecut(cut, slab, 2);
            b.stonecut(cut, stairs, 1);
        }
        // Waxing: any unwaxed form + honeycomb -> waxed form.
        for name in forms {
            let waxed = waxed_name(name);
            b.shapeless(&waxed, &[(name, 1), ("honeycomb", 1)],
                &waxed, 1);
        }
    }

    // Horizon datapack recipes, live: the operator's datapacks/
    // `data/<ns>/recipe/*.json` merged by
    // `recipe_sources::load_bedrock` (single owner of the merge,
    // conditions and id qualification; no local duplicate) and
    // converted by `datapack_recipe` -- a datapack recipe
    // replaces the vanilla row of the same id, a new id is
    // appended, an unrepresentable one is logged and skipped
    // (the vanilla row, if any, stays). Empty with no datapack
    // recipe files, so the vanilla table is unchanged by
    // default. Merged before the filter pass below so filters
    // see datapack rows too, and before dedup so a datapack row
    // can never mint a duplicate id reaching CraftingData.
    for (id, json) in horizon_items::recipe_sources::load_bedrock() {
        match datapack_recipe(&id, &json) {
            Some(recipe) => match b.recipes.iter_mut().find(|r| r.id == recipe.id) {
                Some(slot) => *slot = recipe,
                None => b.recipes.push(recipe),
            },
            None => eprintln!(
                "Horizon: datapack recipe {id} not loaded: \
                 not representable as a Bedrock recipe row"),
        }
    }

    // Horizon recipe filters, live: the operator's datapacks/
    // `data/<ns>/recipe_filter/*.json` remove or rewrite rows of
    // this table (single owner: horizon_items::recipe_filters;
    // no local duplicate). Empty with no filter files, so the
    // vanilla table is unchanged by default. Applied before the
    // packet-safety dedup below so a swap can never mint a
    // duplicate id / identity row that reaches CraftingData.
    let filters = horizon_items::recipe_filters::RecipeFilters::load_bedrock();
    if !filters.is_empty() {
        b.recipes.retain_mut(|r| {
            let kind = match r.kind {
                RecipeKind::Shaped => "minecraft:crafting_shaped",
                RecipeKind::Shapeless => "minecraft:crafting_shapeless",
                RecipeKind::Smelting => "minecraft:smelting",
                RecipeKind::Blasting => "minecraft:blasting",
                RecipeKind::Smoking => "minecraft:smoking",
                RecipeKind::Campfire => "minecraft:campfire_cooking",
                RecipeKind::Stonecutting => "minecraft:stonecutting",
                RecipeKind::Smithing => "minecraft:smithing_transform",
            };
            let mut cells = r.pattern.as_ref().map(|(_, _, cells)| cells.clone());
            let keep = filters.apply_bedrock(
                &r.id, kind, &mut r.inputs, cells.as_mut(), &mut r.output.name);
            if let (Some((_, _, slot)), Some(cells)) = (&mut r.pattern, cells) {
                *slot = cells;
            }
            keep
        });
    }

    // ---- BH-lane15: packet-safety normalisation ----------------------
    // CraftingData must never carry a duplicate id, an exact duplicate
    // recipe, or an identity conversion (input == output): duplicate
    // ids make recipe-book/unlock lookup ambiguous and identity
    // recipes are alias-masking artefacts, not vanilla. Exact dupes
    // (e.g. quartz_ore via its Java name, mossy-wall stonecutting
    // listed twice) collapse to one; remaining id collisions get a
    // deterministic `_from_<inputs>` suffix.
    // Station rows (furnace family / stonecutting / smithing) are
    // keyed client-side by station + inputs + output, so two rows
    // differing only in output count/xp are still one ambiguous
    // CraftingData entry pair (copper_block -> chiseled_copper was
    // listed at both 1 and the vanilla 4): collapse those too,
    // first row wins, before the exact-dedup below.
    let mut seen_station: std::collections::HashSet<String> =
        std::collections::HashSet::new();
    b.recipes.retain(|r| {
        if matches!(r.kind, RecipeKind::Shaped | RecipeKind::Shapeless) {
            return true;
        }
        let key = format!("{:?}|{:?}|{}|{}",
            r.kind, r.inputs, r.output.name, r.output.meta);
        seen_station.insert(key)
    });
    let mut seen_exact: std::collections::HashSet<String> =
        std::collections::HashSet::new();
    b.recipes.retain(|r| {
        if r.inputs.len() == 1 && r.inputs[0].0 == r.output.name
            && r.inputs[0].1 == r.output.count {
            return false;
        }
        let key = format!("{:?}|{:?}|{:?}|{}|{}|{}",
            r.kind, r.inputs, r.pattern,
            r.output.name, r.output.count, r.output.meta);
        seen_exact.insert(key)
    });
    let mut seen_ids: std::collections::HashSet<String> =
        std::collections::HashSet::new();
    for r in &mut b.recipes {
        if seen_ids.insert(r.id.clone()) {
            continue;
        }
        let from: Vec<&str> = r.inputs.iter()
            .map(|(n, _)| short_name(n)).collect();
        let mut candidate = format!("{}_from_{}", r.id, from.join("_"));
        let mut n = 2;
        while !seen_ids.insert(candidate.clone()) {
            candidate = format!("{}_from_{}_{}", r.id, from.join("_"), n);
            n += 1;
        }
        r.id = candidate;
    }

    b.recipes
}

pub fn recipes() -> &'static [Recipe] {
    static R: OnceLock<Vec<Recipe>> = OnceLock::new();
    R.get_or_init(build)
}
/// Bedrock rows paired with their parallel Horizon
/// records (same index = same recipe): the single
/// pairing every record-read lookup iterates, instead
/// of re-zipping the two tables at each call site.
fn recipe_records()
    -> impl Iterator<Item = (&'static Recipe,
                             &'static mod_api::Recipe)>
{
    recipes().iter().zip(horizon_recipes())
}
/// Recipe paired with its record-read output stack
/// (`recipe_output`): the single pairing the grid and
/// station wrappers return.
fn with_output(recipe: &'static Recipe)
    -> (&'static Recipe, Stack)
{
    (recipe, recipe_output(recipe))
}
/// Horizon ingredient membership: the single
/// candidate-set test behind the grid matcher and the
/// station/unlock lookups.
fn ingredient_accepts(ingredient: &mod_api::Ingredient,
                      item: &str) -> bool
{
    ingredient.items.contains(item)
}
/// `ingredient_accepts` for an optional slot (cooking
/// first ingredient, smithing template/addition).
fn opt_ingredient_accepts(
    ingredient: Option<&mod_api::Ingredient>,
    item: &str,
) -> bool {
    ingredient.map_or(false,
        |ing| ingredient_accepts(ing, item))
}
/// Recipes of one kind, selected by the Horizon records'
/// `kind` string (live), returned as Bedrock rows.
pub fn recipes_of(kind: RecipeKind) -> Vec<&'static Recipe> {
    let want = horizon_kind(kind);
    recipe_records()
        .filter(|(_, record)| record.kind == want)
        .map(|(r, _)| r).collect()
}

// ---------------------------------------------------------------------------
// Horizon recipe records, live: one `mod_api::Recipe` per Bedrock
// recipe, same order as `recipes()`. Shape follows the vendored
// record's own contract (crates/horizon-mod-vocab/src/crafting.rs):
// shaped = pattern cells row by row (empty cells left out),
// shapeless = ingredient list (one entry per unit), cooking =
// single ingredient + cooking_time/experience + results[0];
// stonecutting/smithing keep ingredients/results empty and carry
// the typed `RecipeRule`. `json` is a synthesised descriptor of
// the Bedrock row -- no datapack is loaded, nothing is faked as
// one. Bedrock `meta` has no Horizon ItemStack field, so result
// meta stays on the Bedrock `Recipe.output` (see recipe_output).
// ---------------------------------------------------------------------------

fn horizon_kind(kind: RecipeKind) -> &'static str {
    match kind {
        RecipeKind::Shaped => "minecraft:crafting_shaped",
        RecipeKind::Shapeless => "minecraft:crafting_shapeless",
        RecipeKind::Smelting => "minecraft:smelting",
        RecipeKind::Blasting => "minecraft:blasting",
        RecipeKind::Smoking => "minecraft:smoking",
        RecipeKind::Campfire => "minecraft:campfire_cooking",
        RecipeKind::Stonecutting => "minecraft:stonecutting",
        RecipeKind::Smithing => "minecraft:smithing_transform",
    }
}

fn horizon_stack(stack: &Stack) -> mod_api::ItemStack {
    // Single owner: horizon_gameplay::api_values converts the engine
    // stack to the API record (item key interning + count admission);
    // the manual item_key/ItemStack::new duplicate that lived here is
    // deleted. Bedrock meta/bundle/NBT have no Horizon stack field and
    // stay on the Bedrock row (see recipe_output).
    use horizon_gameplay::api_values::TryIntoApi as _;
    horizon_items::items::ItemStack {
        item: stack.name.clone().into(),
        count: stack.count.max(1) as u32,
        damage: 0,
        extra: None,
        stack_id: horizon_core::provenance::StackId::NONE,
    }
    .try_into_api()
    .expect("item_key interns any id in the shim; count clamped nonzero")
}

fn build_horizon_recipe(recipe: &Recipe) -> mod_api::Recipe {
    let kind = horizon_kind(recipe.kind);
    let mut record = mod_api::Recipe::new(
        recipe.id.clone(), kind,
        std::sync::Arc::new(serde_json::json!({
            "type": kind,
            "bedrock_recipe_id": recipe.id,
        })));
    let cooking = matches!(recipe.kind,
        RecipeKind::Smelting | RecipeKind::Blasting
        | RecipeKind::Smoking | RecipeKind::Campfire);
    match recipe.kind {
        RecipeKind::Shaped => {
            if let Some((_, _, cells)) = &recipe.pattern {
                record.ingredients = cells.iter().flatten()
                    .map(|cell| horizon_ingredient(recipe, cell))
                    .collect();
            }
        }
        RecipeKind::Shapeless => {
            for (name, count) in &recipe.inputs {
                for _ in 0..(*count).max(0) {
                    record.ingredients
                        .push(horizon_ingredient(recipe, name));
                }
            }
        }
        RecipeKind::Smelting | RecipeKind::Blasting
        | RecipeKind::Smoking | RecipeKind::Campfire => {
            if let Some((name, _)) = recipe.inputs.first() {
                record.ingredients =
                    vec![horizon_ingredient(recipe, name)];
            }
            record.cooking_time = Some(recipe.cook_ticks);
            record.experience = Some(recipe.xp);
        }
        RecipeKind::Stonecutting => {
            if let Some((name, _)) = recipe.inputs.first() {
                record.rule = Some(
                    mod_api::RecipeRule::Stonecutting {
                        input: horizon_ingredient(recipe, name),
                        result: horizon_stack(&recipe.output),
                    });
            }
        }
        RecipeKind::Smithing => {
            if recipe.inputs.len() >= 3 {
                record.rule = Some(
                    mod_api::RecipeRule::SmithingTransform {
                        template: Some(horizon_ingredient(
                            recipe, &recipe.inputs[0].0)),
                        base: horizon_ingredient(
                            recipe, &recipe.inputs[1].0),
                        addition: Some(horizon_ingredient(
                            recipe, &recipe.inputs[2].0)),
                        result: mod_api::RecipeTemplate::new(
                            Some(recipe.output.name.clone()),
                            recipe.output.count.max(1) as u32,
                            None),
                    });
            }
        }
    }
    if cooking || matches!(recipe.kind,
            RecipeKind::Shaped | RecipeKind::Shapeless) {
        record.results = vec![horizon_stack(&recipe.output)];
    }
    record
}

/// All Horizon recipe records, parallel to `recipes()` (same
/// index = same recipe). Built once from the Bedrock table.
pub fn horizon_recipes() -> &'static [mod_api::Recipe] {
    static R: OnceLock<Vec<mod_api::Recipe>> = OnceLock::new();
    R.get_or_init(|| recipes().iter()
        .map(build_horizon_recipe).collect())
}

/// The Horizon record for a Bedrock recipe (by canonical id);
/// None only for a synthetic recipe outside the table.
pub fn horizon_recipe(recipe: &Recipe)
    -> Option<&'static mod_api::Recipe>
{
    horizon_recipe_by_id(&recipe.id)
}

/// The one id -> row index, keyed by the Horizon records'
/// ids. `horizon_recipe_by_id` and `recipe_by_id` both read
/// it (the old linear scan in `recipe_by_id` is deleted);
/// records and Bedrock rows are parallel, same index.
fn record_index() -> &'static HashMap<String, usize> {
    static INDEX: OnceLock<HashMap<String, usize>> =
        OnceLock::new();
    INDEX.get_or_init(|| horizon_recipes().iter()
        .enumerate()
        .map(|(i, r)| (r.id.clone(), i)).collect())
}

/// Canonical recipe-table key for a caller-supplied id, or
/// None for a malformed id (empty namespace/path, a
/// second `:` in the path). A foreign namespace is
/// PRESERVED, never aliased: `other:stick` must NOT
/// resolve to `minecraft:stick` (`s` strips the
/// namespace via `short_name`, so without this guard
/// it did), but a foreign datapack recipe actually in
/// the table (`gem:smelt_ruby`) must resolve to
/// itself -- existence is the index lookup's verdict,
/// not this key's, exactly as a well-formed unknown
/// `minecraft:` id keys fine and then misses. Bare and
/// `minecraft:` spellings, plus Bedrock aliases
/// (`oak_door`), canonicalise via `s` -- but an exact
/// table id wins over aliasing: `s` is item-name
/// aliasing and is not idempotent
/// (`cobblestone_stairs` -> `stone_stairs` ->
/// `normal_stone_stairs`), so the cobblestone-stairs
/// recipe, whose stored id IS `minecraft:stone_stairs`,
/// canonicalised onto the normal-stone-stairs recipe
/// and could never be unlocked by its own id
/// (`unlock_all` counted 1343 of 1344). Exact-first
/// keeps every stored id reachable by itself; alias
/// spellings that are not table ids (`oak_door`,
/// `cobblestone_stairs`) still resolve via `s`. Single
/// guard for every id entry point below
/// (`horizon_recipe_by_id`, `recipe_by_id`,
/// `RecipeUnlocks::is_unlocked`/`lock`, and through
/// them unlock/toast), so a malformed id can never
/// mint, match or toast a phantom canonical unlock,
/// and a foreign id can only ever name its own row.
fn canonical_recipe_key(id: &str) -> Option<String> {
    let id = id.trim();
    let (namespace, path) = match id.split_once(':') {
        Some((namespace, path)) => (Some(namespace), path),
        None => (None, id),
    };
    if path.is_empty() || path.contains(':')
        || namespace.map_or(false, str::is_empty)
    {
        return None;
    }
    if let Some(namespace) = namespace {
        if namespace != "minecraft" {
            // Foreign datapack id: qualified verbatim
            // (case/space canonicalisation only, no
            // Bedrock aliasing); the index decides
            // whether such a recipe exists.
            let exact =
                horizon_items::recipe_sources::qualified(id);
            return (!exact.is_empty()).then_some(exact);
        }
    }
    // `path` is colon-free here, so this is the Horizon
    // qualification of the bare id, string-identical to
    // the manual `minecraft:` prefix it replaces.
    let exact =
        horizon_items::recipe_sources::qualified(path);
    if record_index().contains_key(&exact) {
        return Some(exact);
    }
    Some(s(id))
}

/// The Horizon record for a recipe id (`stick` /
/// `minecraft:stick` / Bedrock-alias spellings all resolve;
/// a foreign id resolves only to its own datapack row,
/// never to the vanilla short name, see
/// `canonical_recipe_key`).
pub fn horizon_recipe_by_id(id: &str)
    -> Option<&'static mod_api::Recipe>
{
    record_index().get(&canonical_recipe_key(id)?)
        .map(|&i| &horizon_recipes()[i])
}

/// Every ingredient a Horizon record accepts through, including
/// the typed-rule slots (stonecutting input; smithing
/// template/base/addition). This is the set the matcher,
/// station lookups and unlock scan test membership against.
fn record_ingredients(record: &mod_api::Recipe)
    -> Vec<&mod_api::Ingredient>
{
    let mut out: Vec<&mod_api::Ingredient> =
        record.ingredients.iter().collect();
    match &record.rule {
        Some(mod_api::RecipeRule::Stonecutting { input, .. }) =>
            out.push(input),
        Some(mod_api::RecipeRule::SmithingTransform {
            template, base, addition, .. }) => {
            if let Some(template) = template {
                out.push(template);
            }
            out.push(base);
            if let Some(addition) = addition {
                out.push(addition);
            }
        }
        Some(mod_api::RecipeRule::SmithingTrim {
            template, base, addition, .. }) => {
            out.push(template);
            out.push(base);
            out.push(addition);
        }
        _ => {}
    }
    out
}

/// Output stack read back from a Horizon record: grid and
/// cooking recipes from `results[0]`, stonecutting from the
/// typed rule's result stack, smithing from the rule's
/// result template (item + count). None only for a record
/// with no fixed output (trim/banner/shield rules, which
/// this table does not build). Bedrock `meta` has no
/// Horizon field and is filled by the caller.
fn record_output(record: &mod_api::Recipe) -> Option<Stack> {
    // Single owner: horizon_gameplay::api_values::stack_value converts
    // the API record stack back to the engine stack (item id + count +
    // effect-payload validation); the manual item_key_id/count reads
    // that duplicated it here are deleted.
    fn engine_stack(
        engine: horizon_items::items::ItemStack,
    ) -> Stack {
        Stack {
            name: engine.item.to_string(),
            count: engine.count as i32,
            meta: 0,
            bundle: None,
            nbt: None,
        }
    }
    fn api_stack(result: &mod_api::ItemStack) -> Option<Stack> {
        horizon_gameplay::api_values::stack_value(result)
            .ok()
            .map(engine_stack)
    }
    if let Some(result) = record.results.first() {
        return api_stack(result);
    }
    match &record.rule {
        Some(mod_api::RecipeRule::Stonecutting { result, .. }) =>
            api_stack(result),
        // Single owner: api_values::template_stack converts the
        // smithing result template (item + count + component
        // patch); the manual item/count read that duplicated it
        // here is deleted.
        Some(mod_api::RecipeRule::SmithingTransform {
            result, .. }) =>
            horizon_gameplay::api_values::template_stack(result)
                .ok()
                .map(engine_stack),
        _ => None,
    }
}

/// Output for a Bedrock recipe, read live from its Horizon
/// record (see `record_output`: grid/cooking `results[0]`,
/// stonecutting typed-rule stack, smithing typed-rule
/// template); Bedrock `meta` and the bundle/NBT carrier
/// are carried from the Bedrock row (Horizon stacks
/// have no such fields). Falls back to
/// the row only for a synthetic recipe outside the table.
/// PUBLIC record accessor: this is the one station/grid
/// callers must use instead of reading `recipe.output`
/// directly (see the file header -- server/containers/
/// packets call sites still read the local row today).
pub fn recipe_output(recipe: &Recipe) -> Stack {
    match horizon_recipe(recipe).and_then(record_output) {
        Some(mut out) => {
            // Meta, bundle contents and NBT carrier have
            // no Horizon record field and ride from the
            // Bedrock row, exactly as the synthetic-row
            // fallback below clones them; dropping the
            // carrier here made the two paths disagree
            // for any row whose output is flavoured.
            // Table rows are plain today, so this only
            // stops a flavoured row losing its identity.
            out.meta = recipe.output.meta;
            out.bundle = recipe.output.bundle_carrier();
            out.nbt = recipe.output.nbt.clone()
                .filter(|nbt| !nbt.is_empty());
            out
        }
        None => {
            // Synthetic-row fallback: same carrier
            // normalisation as the record path above,
            // so the two never disagree on empty form.
            let mut out = recipe.output.clone();
            out.bundle = recipe.output.bundle_carrier();
            out.nbt = out.nbt.filter(|nbt| !nbt.is_empty());
            out
        }
    }
}

/// Cooking time (ticks) + experience read live from the
/// Horizon record (`cooking_time` / `experience`); None
/// for a non-cooking recipe. Synthetic recipe outside the
/// table: the row's own values. Station callers use this
/// instead of `recipe.cook_ticks` / `recipe.xp`.
pub fn recipe_cook_params(recipe: &Recipe) -> Option<(u32, f32)> {
    match horizon_recipe(recipe) {
        Some(record) => match (record.cooking_time,
                               record.experience) {
            (Some(ticks), Some(xp)) => Some((ticks, xp)),
            _ => None,
        },
        None => (recipe.cook_ticks > 0)
            .then_some((recipe.cook_ticks, recipe.xp)),
    }
}


/// Class-tag ingredient expansion, owned by
/// `horizon_gameplay::class_tags` (live): the wooden-slab, log
/// and sand families below are expressed as `horizon:class/...`
/// ingredient descriptors and expanded through a tag map built
/// once by `class_tags::add_memberships` from the Bedrock family
/// blocks with their Java class chains. The hand-written
/// expansion lists that duplicated that membership derivation
/// here are deleted. Harmonization limit: the full Java block
/// registry is not in this tree, so the registered states are
/// the family blocks this recipe table uses (wooden slabs only,
/// not every SlabBlock -- the vanilla ingredient is
/// `#wooden_slabs`; log/wood/stem/hyphae forms only, not every
/// RotatedPillarBlock -- bamboo block is not a log).
fn class_tag_members() -> &'static HashMap<String, HashSet<String>> {
    static TAGS: OnceLock<HashMap<String, HashSet<String>>> = OnceLock::new();
    TAGS.get_or_init(|| {
        let mut states: Vec<(String, Vec<&'static str>)> = Vec::new();
        // Wooden slabs (SlabBlock), bamboo mosaic included.
        states.push((
            "minecraft:bamboo_mosaic_slab".to_string(),
            vec!["SlabBlock", "Block"],
        ));
        for wood in WOODS {
            states.push((
                format!("minecraft:{wood}_slab"),
                vec!["SlabBlock", "Block"],
            ));
        }
        // Logs (RotatedPillarBlock): log/wood/stem/hyphae forms
        // only, in the forms the Bedrock 1.21.50 registry has
        // (overworld woods log/wood, crimson/warped stem/hyphae,
        // bamboo none), stripped forms included.
        for wood in WOODS {
            let forms: &[&str] = match *wood {
                "crimson" | "warped" => &["stem", "hyphae"],
                "bamboo" => &[],
                _ => &["log", "wood"],
            };
            for form in forms {
                for name in [
                    format!("minecraft:{wood}_{form}"),
                    format!("minecraft:stripped_{wood}_{form}"),
                ] {
                    states.push((name, vec!["RotatedPillarBlock", "Block"]));
                }
            }
        }
        // Sand (SandBlock): sand and red sand.
        for name in ["minecraft:sand", "minecraft:red_sand"] {
            states.push((
                name.to_string(),
                vec!["SandBlock", "ColoredFallingBlock", "FallingBlock", "Block"],
            ));
        }
        let mut tags = HashMap::new();
        horizon_gameplay::class_tags::add_memberships(
            &mut tags,
            states
                .iter()
                .map(|(name, chain)| (name.as_str(), chain.iter().copied())),
        );
        tags
    })
}

/// Expand one `horizon:class/...` ingredient descriptor through
/// [`class_tag_members`]; empty only if the descriptor names no
/// registered class, which the call sites below never do.
fn class_ingredient(tag: &str) -> Vec<String> {
    let descriptor = serde_json::json!({ "ingredient": { "tag": tag } });
    // `expand_class_ingredient` itself decides whether the
    // descriptor names a real class tag (`None` -> empty here);
    // no separate predicate check, debug-only or otherwise.
    horizon_gameplay::class_tags::expand_class_ingredient(
        &descriptor,
        class_tag_members(),
    )
    .unwrap_or_default()
}

/// Expand one representative ingredient into the vendored
/// Horizon ingredient record (`mod_api::Ingredient`, copied
/// from Horizon `horizon-mod-vocab` crafting records): the
/// full candidate item set, as Horizon itself holds a
/// tag-expanded ingredient. The expansion lists are the
/// Bedrock boundary (vanilla tags as this recipe table
/// models them); the record and its membership set are
/// Horizon's. Horizon's host-backed `Ingredient::test` was
/// dropped in the vocab shim, so membership is tested on
/// `items` directly -- stated plainly, not dressed up as a
/// matcher Horizon does not vendor.
fn horizon_ingredient(recipe: &Recipe, want: &str)
    -> mod_api::Ingredient
{
    // Tag expansion is a grid-crafting notion only.
    // Cooking, stonecutting and smithing rows name one
    // exact input item in vanilla (charcoal is a
    // separate row per log form, and nether stems have
    // no row at all); expanding the `oak_log` charcoal
    // row through the #logs tag made `crimson_stem`
    // smelt to charcoal. Station inputs stay exact.
    if !matches!(recipe.kind,
        RecipeKind::Shaped | RecipeKind::Shapeless)
    {
        return mod_api::Ingredient::of(vec![want.to_string()]);
    }
    // Tag representatives/triggers are vanilla-table
    // spellings only: read want/output/id through the
    // planner namespace boundary, never `short_name`.
    // A foreign ingredient (`gem:oak_planks`) is the one
    // exact item it names -- expanding it through the
    // #planks tag let vanilla planks craft the foreign
    // row while the foreign item itself was no
    // candidate -- and a foreign output/id
    // (`gem:furnace`, `gem:oak_chair`) must neither
    // trigger a tag widening nor suppress one. The
    // empty fallback matches no arm below, so foreign
    // rows fall through to the exact candidate.
    let w = planner_short_name(want).unwrap_or("");
    let out = planner_short_name(&recipe.output.name)
        .unwrap_or("");
    // Wood-specific by output OR recipe id. The oak variants
    // need naming explicitly: `s()` aliases oak_door/button/
    // pressure_plate/trapdoor/fence_gate to wooden_door/
    // wooden_button/wooden_pressure_plate/trapdoor/fence_gate
    // in BOTH the output and the recipe id, so neither carries
    // an `oak_` prefix for the WOODS check below to see, and
    // spruce planks matched the oak recipe first (any-planks
    // tag) and crafted the oak item instead of the spruce one.
    // Exact names only, not a `wooden_` prefix: wooden tools
    // genuinely accept any planks in vanilla.
    let rid = planner_short_name(&recipe.id).unwrap_or("");
    let wood_specific_output = matches!(out,
            "wooden_door" | "wooden_button"
            | "wooden_pressure_plate" | "trapdoor" | "fence_gate")
        || WOODS.iter().any(|wood| {
            out.starts_with(&format!("{wood}_"))
                || rid.starts_with(&format!("{wood}_"))
        });
    let canon = |names: Vec<String>| -> Vec<String> {
        names.into_iter()
            .map(|n| horizon_items::recipe_sources::qualified(&n)).collect()
    };
    let items: Vec<String> = match w {
        // Vanilla #planks (bamboo planks included).
        "oak_planks" if !wood_specific_output => canon(
            WOODS.iter().map(|wood| format!("{wood}_planks"))
                .collect()),
        // Vanilla #logs: log/wood/stem/hyphae forms only.
        // Bamboo blocks are #bamboo_blocks, not logs, so they
        // do not craft a smoker/campfire. Only the forms
        // that exist in the Bedrock 1.21.50 registry
        // (`data/item_table.txt`): overworld woods have
        // log/wood, crimson/warped have stem/hyphae, and
        // bamboo has none of the four. Expanding every
        // wood through all four forms minted 52 invented
        // items (`oak_stem`, `crimson_log`, `bamboo_log`,
        // ...) into the Horizon records, and the matcher
        // accepted them as logs.
        // Vanilla #logs via horizon:class/rotated_pillar
        // (class_tags expansion; see class_tag_members).
        "oak_log" if !wood_specific_output =>
            class_ingredient("horizon:class/rotated_pillar"),
        // Vanilla #wooden_slabs via horizon:class/slab
        // (class_tags expansion; see class_tag_members).
        "oak_slab" if !wood_specific_output =>
            class_ingredient("horizon:class/slab"),
        "cobblestone" if out == "furnace"
            || matches!(out, "stone_pickaxe" | "stone_axe"
                | "stone_shovel" | "stone_hoe" | "stone_sword") =>
            canon(vec!["cobblestone".into(),
                       "cobbled_deepslate".into(),
                       "blackstone".into()]),
        "white_wool" if out == "painting" => canon(
            COLORS.iter().map(|c| format!("{c}_wool"))
                .collect()),
        // Vanilla sand/red-sand via horizon:class/sand
        // (class_tags expansion; see class_tag_members).
        "sand" if out == "tnt" =>
            class_ingredient("horizon:class/sand"),
        "coal" if out == "campfire" =>
            canon(vec!["coal".into(), "charcoal".into()]),
        // Bundle dyeing accepts any bundle colour (vanilla tag).
        "bundle" if out.ends_with("_bundle") => canon(
            std::iter::once("bundle".to_string())
                .chain(COLORS.iter()
                    .map(|c| format!("{c}_bundle")))
                .collect()),
        _ => vec![want.to_string()],
    };
    mod_api::Ingredient::of(items)
}

/// Vanilla ingredient-tag matching for the recipe model, whose
/// patterns store one representative item (usually oak/cobblestone).
/// The representative is a tag only where vanilla uses a tag and the
/// output is not wood-specific: any planks/logs/wooden slabs may be
/// mixed cell-by-cell (barrel, shield, bookshelf, smoker, campfire,
/// lectern, composter, piston, stations, ...), stone tools/furnace
/// accept cobblestone/cobbled deepslate/blackstone, painting accepts
/// any wool, TNT any sand, campfire coal or charcoal. CraftingData
/// still sends the representative recipe; the server-side matcher
/// and recipe-book planner accept the full tag (integrator note:
/// client recipe-book highlighting for non-oak variants needs
/// generated variant recipes or descriptor tags in packets.rs).
/// Live Horizon path: membership in the recipe's Horizon
/// `mod_api::Recipe` record (`horizon_recipes`), whose
/// ingredients are the `mod_api::Ingredient` candidate sets
/// built by `horizon_ingredient`. Boundary note: a
/// non-`minecraft:`
/// namespace no longer matches by short name alone (the old
/// short-name compare accepted e.g. `other:spruce_planks`);
/// every live stack name is canonical `minecraft:` here.
pub fn ingredient_matches(recipe: &Recipe, want: &str, got: &str) -> bool {
    ingredient_matches_opt(recipe, horizon_recipe(recipe), want, got)
}

/// True when `id` is already a valid qualified
/// identifier, where Horizon qualification is the
/// identity (see `qualified_cow`).
fn is_valid_qualified(id: &str) -> bool {
    match id.split_once(':') {
        Some((namespace, path)) => {
            namespace != ".."
                && !namespace.is_empty() && !path.is_empty()
                && namespace.bytes().all(|b| matches!(b,
                    b'a'..=b'z' | b'0'..=b'9' | b'_' | b'.' | b'-'))
                && path.bytes().all(|b| matches!(b,
                    b'a'..=b'z' | b'0'..=b'9'
                    | b'/' | b'.' | b'_' | b'-'))
        }
        None => false,
    }
}

/// `qualified` without the allocation when `id` is already
/// a valid qualified identifier (the live-stack common
/// case: canonical `minecraft:...`), where qualification
/// is the identity. Anything else (bare, padded, upper
/// case, charset-invalid) takes the owner path verbatim,
/// so normalisation/refusal semantics are unchanged.
fn qualified_cow(id: &str) -> std::borrow::Cow<'_, str> {
    if is_valid_qualified(id) {
        std::borrow::Cow::Borrowed(id)
    } else {
        std::borrow::Cow::Owned(
            horizon_items::recipe_sources::qualified(id))
    }
}

/// `ingredient_matches` with the Horizon record already
/// in hand: the grid/station/planner loops iterate the
/// records (or look one up once), and re-resolving it by
/// id per cell -- canonical-key allocation, index hash,
/// ingredient-list allocation -- was the matcher's hot
/// cost. `None` is the synthetic-row fallback.
fn ingredient_matches_opt(
    recipe: &Recipe,
    record: Option<&mod_api::Recipe>,
    want: &str,
    got: &str,
) -> bool {
    let got_canon = qualified_cow(got);
    let want_canon = qualified_cow(want);
    // Live Horizon path: membership in the recipe's
    // `mod_api::Recipe` record. Among the record ingredients
    // naming `want` as a representative (its `order` list),
    // the narrowest candidate set decides, so an exact slot
    // never widens through a tag slot of the same recipe.
    // Rule slots are considered in place, no list built.
    if let Some(record) = record {
        fn consider<'a>(
            candidate: &mut Option<&'a mod_api::Ingredient>,
            want: &str,
            ing: &'a mod_api::Ingredient,
        ) {
            if ing.order.iter().any(|n| n.as_str() == want)
                && candidate.map_or(true,
                    |best| ing.items.len() <= best.items.len())
            {
                *candidate = Some(ing);
            }
        }
        let mut candidate: Option<&mod_api::Ingredient> = None;
        for ing in &record.ingredients {
            consider(&mut candidate, &want_canon, ing);
        }
        match &record.rule {
            Some(mod_api::RecipeRule::Stonecutting { input, .. }) =>
                consider(&mut candidate, &want_canon, input),
            Some(mod_api::RecipeRule::SmithingTransform {
                template, base, addition, .. }) => {
                if let Some(template) = template {
                    consider(&mut candidate, &want_canon, template);
                }
                consider(&mut candidate, &want_canon, base);
                if let Some(addition) = addition {
                    consider(&mut candidate, &want_canon, addition);
                }
            }
            Some(mod_api::RecipeRule::SmithingTrim {
                template, base, addition, .. }) => {
                consider(&mut candidate, &want_canon, template);
                consider(&mut candidate, &want_canon, base);
                consider(&mut candidate, &want_canon, addition);
            }
            _ => {}
        }
        if let Some(ingredient) = candidate {
            return ingredient_accepts(ingredient, &got_canon);
        }
        // `want` is not a slot of this record: exact name only.
        return want_canon == got_canon;
    }
    // Synthetic recipe outside the table: same expansion,
    // built on the spot (no record exists to read).
    ingredient_accepts(&horizon_ingredient(recipe, want),
        &got_canon)
}
/// Ingredient units expanded one per grid cell, or
/// None when the counts cannot name exactly
/// `expected` cells. The total is judged BEFORE any
/// expansion: expanding first let a corrupt/synthetic
/// count (`i32::MAX`, e.g. a filter rewriting a shaped
/// row's `inputs` without its pattern) allocate
/// billions of wants before the length check could
/// refuse it, and a non-positive count beside a real
/// one was silently dropped by the shapeless matcher
/// (the planner and `consume_grid` already refuse
/// it). Expansion is therefore bounded by `expected`
/// (<= 9 at both call sites).
fn expanded_input_units<'a>(
    inputs: &'a [(String, i32)],
    expected: usize,
) -> Option<Vec<&'a str>> {
    let mut units: i64 = 0;
    for (_, count) in inputs {
        if *count <= 0 {
            return None;
        }
        units += i64::from(*count);
        if units > expected as i64 {
            return None;
        }
    }
    if units != expected as i64 {
        return None;
    }
    let mut wants = Vec::with_capacity(expected);
    for (name, count) in inputs {
        for _ in 0..*count {
            wants.push(name.as_str());
        }
    }
    Some(wants)
}
fn shapeless_matches(recipe: &Recipe,
                     record: Option<&mod_api::Recipe>,
                     present: &[&Stack]) -> bool {
    let Some(wants) =
        expanded_input_units(&recipe.inputs, present.len())
    else {
        return false;
    };
    // Match matrix, computed once: the backtracking
    // below revisits the same (want, cell) pair on
    // many branches, and `ingredient_matches_opt`
    // re-scans the Horizon record's ingredient list
    // on every call. Search order (exact pass first,
    // then cell order) is unchanged, so the verdict
    // -- and which assignment is found first -- is
    // identical; only the repeated membership tests
    // are gone.
    let matches: Vec<Vec<bool>> = wants.iter().map(|want| {
        present.iter().map(|got| {
            ingredient_matches_opt(recipe, record, want, &got.name)
        }).collect()
    }).collect();
    fn assign(wants: &[&str], present: &[&Stack],
              matches: &[Vec<bool>],
              used: &mut [bool], idx: usize,
              failed: &mut HashSet<(usize, Vec<bool>)>) -> bool {
        if idx == wants.len() {
            return true;
        }
        // A failed (idx, used-set) state fully
        // determines the remaining subproblem
        // (`wants[idx..]` against the unused cells),
        // so reaching it again through a different
        // assignment order cannot succeed either.
        // Without this, interchangeable tag cells
        // (e.g. eight plank cells that cannot cover
        // a ninth, exact ingredient) re-explore every
        // permutation of the same dead end.
        let state = (idx, used.to_vec());
        if failed.contains(&state) {
            return false;
        }
        // Exact matches first so tag ingredients do not steal a cell
        // another exact ingredient needs.
        for exact_pass in [true, false] {
            for (i, got) in present.iter().enumerate() {
                if used[i] || (got.name == wants[idx]) != exact_pass {
                    continue;
                }
                if matches[idx][i] {
                    used[i] = true;
                    if assign(wants, present, matches, used,
                              idx + 1, failed) {
                        return true;
                    }
                    used[i] = false;
                }
            }
        }
        failed.insert(state);
        false
    }
    assign(&wants, present, &matches,
           &mut vec![false; present.len()], 0,
           &mut HashSet::new())
}

// ---------------------------------------------------------------------------
// NBT carrier (file header): raw fixed-LE NBT root compounds
// for the outputs whose identity is not name/meta alone.
// The writer only ever emits the fixed shapes below; the
// reader is strict (bounded depth/lengths, exact compound
// end, no trailing bytes) and refuses malformed input
// instead of guessing -- packets.rs re-validates again
// before the wire and degrades bad bytes to no-NBT, so
// nothing here can produce a broken packet.
// ---------------------------------------------------------------------------

/// One firework explosion as carried in item NBT: the single
/// owner is `horizon_items::firework::BedrockFireworkExplosion`
/// (legacy dye ids, shape enum, trail/twinkle); no local copy.
pub use horizon_items::firework::BedrockFireworkExplosion;

// Firework/stew carriers are Bedrock little-endian NBT: the single
// codec/model owner is `horizon_core::nbt` (no local Tag model or
// partial parser/writer here). Compound key order on the wire is the
// owner's BTreeMap order; the explosion/star/rocket shapes below were
// already written in that order, so their bytes are unchanged. The
// stew effect compound flips to `EffectDuration` before `EffectId`
// (same compound, read by name).
use horizon_core::nbt::{
    Limits as NbtLimits, NamedTag as NbtNamedTag, Tag as NbtTag,
};

/// Serialize a carrier root through the owner. Infallible for the
/// carriers built/parsed here: fixed short names, homogeneous lists,
/// no `End` values, and parsed strings already fit the LE u16 length.
fn bedrock_nbt_bytes(root: NbtNamedTag) -> Vec<u8> {
    horizon_core::nbt::write_bedrock_named(
        &root,
        NbtLimits {
            max_bytes: usize::MAX,
            max_nodes: usize::MAX,
            max_depth: 512,
        },
    )
    .expect("carrier NBT fits the Bedrock LE writer")
}

/// Explosion compound in creative-catalog shape (inventory.rs
/// star/rocket entries); `customColor` only on the star root
/// sibling, as `0xFF000000 | first colour's Bedrock dye RGB`
/// (byte-exact against the catalog stars).
fn nbt_explosion_tag(
    explosion: &BedrockFireworkExplosion,
) -> Option<NbtTag> {
    // Byte arrays come from the carrier owner, which
    // refuses an invalid carrier instead of truncating
    // ids with an `as u8` cast here.
    Some(NbtTag::compound([
        ("FireworkColor",
         NbtTag::ByteArray(explosion.color_bytes()?)),
        ("FireworkFade",
         NbtTag::ByteArray(explosion.fade_bytes()?)),
        ("FireworkFlicker",
         NbtTag::Byte(i8::from(explosion.twinkle))),
        ("FireworkTrail",
         NbtTag::Byte(i8::from(explosion.trail))),
        ("FireworkType", NbtTag::Byte(explosion.shape.bedrock_type() as i8)),
    ]))
}
/// Root compound for a firework star, catalog shape:
/// `FireworksItem` explosion compound plus a sibling
/// `customColor` int at the root (not inside
/// `FireworksItem` -- verified by parsing the catalog
/// entries, whose flicker/trail bytes are 0).
fn star_nbt(
    explosion: &BedrockFireworkExplosion,
) -> Option<Vec<u8>> {
    // Invalid carrier refuses the whole star NBT; no
    // silent black `customColor` fallback.
    Some(bedrock_nbt_bytes(NbtNamedTag {
        name: "".into(),
        tag: NbtTag::compound([
            ("FireworksItem", nbt_explosion_tag(explosion)?),
            ("customColor",
             NbtTag::Int(explosion.custom_color()? as i32)),
        ]),
    }))
}
/// Star carrier for the fade transform: the new
/// explosion replaces `FireworksItem`/`customColor`,
/// and every other root field of the input star
/// (display name, enchantments, ...) is kept -- fade
/// copies the input stack in vanilla, so rebuilding a
/// bare `star_nbt` silently deleted that identity, the
/// one transform-copy path that did not preserve its
/// carrier (dyeing and smithing already preserve
/// verbatim). Kept fields round-trip through the owner
/// tag tree (values exact; compound order is the
/// owner's key order and an empty list's element type
/// normalizes to End). None = malformed input carrier
/// (refuse, never flatten); no carrier = plain
/// `star_nbt`.
fn star_nbt_preserving(
    star: &Stack,
    explosion: &BedrockFireworkExplosion,
) -> Option<Vec<u8>> {
    let Some(bytes) = star.nbt_bytes() else {
        return star_nbt(explosion);
    };
    let mut root = nbt_carrier_root(bytes)?;
    let NbtTag::Compound(map) = &mut root.tag else {
        return None;
    };
    map.remove(
        &horizon_core::nbt::JavaString::from("FireworksItem"));
    map.remove(
        &horizon_core::nbt::JavaString::from("customColor"));
    map.insert(
        "FireworksItem".into(),
        nbt_explosion_tag(explosion)?,
    );
    map.insert(
        "customColor".into(),
        NbtTag::Int(explosion.custom_color()? as i32),
    );
    Some(bedrock_nbt_bytes(root))
}
/// `Fireworks` root compound for a rocket: explosion
/// list (empty list keeps the catalog's element type 0,
/// which the owner writer emits for an empty list)
/// plus `Flight` byte.
fn rocket_nbt(
    flight: u8,
    explosions: &[BedrockFireworkExplosion],
) -> Option<Vec<u8>> {
    Some(bedrock_nbt_bytes(NbtNamedTag {
        name: "".into(),
        tag: NbtTag::compound([(
            "Fireworks",
            NbtTag::compound([
                ("Explosions", NbtTag::List(
                    explosions.iter()
                        .map(nbt_explosion_tag)
                        .collect::<Option<Vec<_>>>()?)),
                ("Flight", NbtTag::Byte(flight as i8)),
            ]),
        )]),
    }))
}
/// Suspicious-stew carrier for one flower: `Effects`
/// list with the Horizon effect/duration (see header for
/// the shape's provenance). None = no stew effect, or an
/// effect with no Bedrock id -- the caller refuses the
/// craft rather than minting an effectless stew.
fn stew_nbt(flower: &str) -> Option<Vec<u8>> {
    let (effect, ticks) = suspicious_stew_effect(flower)?;
    let effect_id = crate::packets::effect_id(effect)?;
    Some(bedrock_nbt_bytes(NbtNamedTag {
        name: "".into(),
        tag: NbtTag::compound([(
            "Effects",
            NbtTag::List(vec![NbtTag::compound([
                ("EffectDuration", NbtTag::Int(ticks)),
                ("EffectId",
                 NbtTag::Byte(effect_id as u8 as i8)),
            ])]),
        )]),
    }))
}

/// Strict carrier parse through the owner codec: exactly
/// one root compound, no trailing bytes, duplicate keys
/// refused by the owner. The carrier caps the deleted
/// local parser enforced (depth 16, 256 compound entries,
/// 1024 list elements, 4096 array elements) are kept as a
/// validation walk, so accept/reject is unchanged; the
/// reader limits only bound allocation by the input size
/// (every tag consumes at least one input byte) and stop
/// container nesting one level past the cap.
fn nbt_carrier_root(bytes: &[u8]) -> Option<NbtNamedTag> {
    let limits = NbtLimits {
        max_bytes: bytes.len(),
        max_nodes: bytes.len() + 1,
        max_depth: 17,
    };
    let (root, used) =
        horizon_core::nbt::read_bedrock_named(bytes, limits)
            .ok()?;
    if used != bytes.len()
        || !matches!(root.tag, NbtTag::Compound(_))
        || !nbt_carrier_caps(&root.tag, 0)
    {
        return None;
    }
    Some(root)
}
fn nbt_carrier_caps(tag: &NbtTag, depth: u32) -> bool {
    if depth > 16 {
        return false;
    }
    match tag {
        NbtTag::ByteArray(v) => v.len() <= 4096,
        NbtTag::IntArray(v) => v.len() <= 4096,
        NbtTag::LongArray(v) => v.len() <= 4096,
        NbtTag::List(v) => {
            v.len() <= 1024
                && v.iter()
                    .all(|t| nbt_carrier_caps(t, depth + 1))
        }
        NbtTag::Compound(map) => {
            map.len() <= 256
                && map.values()
                    .all(|t| nbt_carrier_caps(t, depth + 1))
        }
        _ => true,
    }
}
fn nbt_dye_ids(value: &NbtTag) -> Option<Vec<u32>> {
    // Byte->dye-id validity is the carrier owner's
    // (`firework::carrier_dye_ids`); only the NBT type
    // check stays here.
    match value {
        NbtTag::ByteArray(ids) =>
            BedrockFireworkExplosion::carrier_dye_ids(ids),
        _ => None,
    }
}
fn nbt_flag(compound: &NbtTag, name: &str) -> Option<bool> {
    match compound.get(name) {
        None => Some(false),
        Some(NbtTag::Byte(v)) => Some(*v != 0),
        Some(_) => None,
    }
}
/// Explosion fields -> data. Colour array is required
/// and non-empty; every present field must have its
/// catalog type, or the whole carrier is refused.
fn explosion_from_fields(
    compound: &NbtTag,
) -> Option<BedrockFireworkExplosion> {
    let colors = nbt_dye_ids(
        compound.get("FireworkColor")?)?;
    let fade = match compound.get("FireworkFade") {
        None => None,
        Some(value) => Some(nbt_dye_ids(value)?),
    };
    let shape = match compound.get("FireworkType") {
        None => None,
        Some(NbtTag::Byte(v)) => Some(*v as u8),
        Some(_) => return None,
    };
    BedrockFireworkExplosion::from_carrier_fields_optional(
        colors,
        fade,
        shape,
        Some(nbt_flag(compound, "FireworkTrail")?),
        Some(nbt_flag(compound, "FireworkFlicker")?),
    )
}
/// Explosion carried by one input star stack: its parsed
/// `FireworksItem` when present (malformed fields refuse
/// the composition), else synthesised from the colour
/// meta (plain/creative-meta star; meta past 15 refuses).
/// Unparseable carrier bytes refuse -- never flatten a
/// flavoured star to plain and lose its identity.
fn explosion_from_star(
    stack: &Stack,
) -> Option<BedrockFireworkExplosion> {
    if let Some(bytes) = stack.nbt_bytes() {
        let root = nbt_carrier_root(bytes)?;
        if let Some(value) = root.tag.get("FireworksItem") {
            return match value {
                NbtTag::Compound(_) =>
                    explosion_from_fields(value),
                _ => None,
            };
        }
        // Carrier without a firework compound (e.g. a
        // display name): fall through to the meta form,
        // exactly what the pre-carrier path crafted.
    }
    BedrockFireworkExplosion::from_star_meta(stack.meta)
}
/// Stew effect carried by item NBT: (Bedrock effect id,
/// duration ticks) from the first `Effects` entry.
/// `EffectId` byte or int both read. None = no carrier
/// or malformed -- the eater treats that as plain stew,
/// never a guessed effect.
pub fn stew_nbt_effect(nbt: &[u8]) -> Option<(i64, i32)> {
    let root = nbt_carrier_root(nbt)?;
    let effects = match root.tag.get("Effects")? {
        NbtTag::List(items) => items,
        _ => return None,
    };
    let first = match effects.first()? {
        NbtTag::Compound(_) => effects.first()?,
        _ => return None,
    };
    let effect_id = match first.get("EffectId")? {
        NbtTag::Byte(v) => i64::from(*v),
        NbtTag::Int(v) => i64::from(*v),
        _ => return None,
    };
    let ticks = match first.get("EffectDuration")? {
        NbtTag::Int(v) => *v,
        NbtTag::Byte(v) => i32::from(*v),
        _ => return None,
    };
    (effect_id > 0 && ticks > 0).then_some((effect_id, ticks))
}
/// Explosion carried by a firework star's item NBT.
pub fn star_nbt_explosion(
    nbt: &[u8],
) -> Option<BedrockFireworkExplosion> {
    let root = nbt_carrier_root(nbt)?;
    match root.tag.get("FireworksItem")? {
        NbtTag::Compound(_) => explosion_from_fields(
            root.tag.get("FireworksItem")?),
        _ => None,
    }
}
fn rocket_fireworks(nbt: &[u8]) -> Option<NbtTag> {
    let root = nbt_carrier_root(nbt)?;
    match root.tag.get("Fireworks")? {
        NbtTag::Compound(_) =>
            root.tag.get("Fireworks").cloned(),
        _ => None,
    }
}
/// Flight duration (1..=3) carried by a rocket's NBT.
pub fn rocket_nbt_flight(nbt: &[u8]) -> Option<u8> {
    let fireworks = rocket_fireworks(nbt)?;
    match fireworks.get("Flight")? {
        NbtTag::Byte(v) => horizon_items::firework::
            valid_flight_duration(i32::from(*v)),
        _ => None,
    }
}
/// Explosions carried by a rocket's NBT (empty for a
/// plain rocket; None only when malformed/absent).
pub fn rocket_nbt_explosions(
    nbt: &[u8],
) -> Option<Vec<BedrockFireworkExplosion>> {
    let fireworks = rocket_fireworks(nbt)?;
    let list = match fireworks.get("Explosions")? {
        NbtTag::List(items) => items,
        _ => return None,
    };
    list.iter().map(|item| match item {
        NbtTag::Compound(_) => explosion_from_fields(item),
        _ => None,
    }).collect()
}
/// Carrier for a table-row output whose flavour the row
/// itself fixes: plain rocket flight from its gunpowder
/// input count, representative star from its colour
/// meta. Stew is not here -- its flower comes from the
/// grid/plan, not the row alone. None = plain output.
fn table_output_nbt(
    recipe: &Recipe,
    output: &Stack,
) -> Option<Vec<u8>> {
    match short_name(&output.name) {
        "firework_rocket" => {
            let gunpowder = recipe.inputs.iter()
                .filter(|(name, _)| {
                    short_name(name) == "gunpowder"
                })
                .map(|(_, count)| *count).sum::<i32>();
            let flight = horizon_items::firework::
                flight_duration(1, gunpowder)?;
            rocket_nbt(flight, &[])
        }
        "firework_star" => star_nbt(
            &BedrockFireworkExplosion::from_star_meta(
                output.meta)?),
        _ => None,
    }
}

/// Firework special compositions (vanilla
/// `FireworkStarRecipe` / `FireworkStarFadeRecipe` /
/// `FireworkRocketRecipe`): no fixed table row can name
/// them, so the grid composition itself is validated
/// here and the representative table row is returned as
/// the recipe identity. Live Horizon path: the grid's
/// short names (namespace-guarded below) go to the
/// composition owner in `horizon_items::firework`
/// (`star_composition` / `fade_composition` /
/// `rocket_composition`, Horizon's `matches`/`assemble`
/// classification over dye/shape/trail/twinkle/fuel/
/// shell/star cells) before any output exists; no cell
/// counting or classification is restated here.
/// Star output meta is the first dye's Bedrock star meta
/// (legacy dye id, catalog form); fade keeps
/// the input star's meta. Shape/trail/twinkle/fade
/// colours persist on the output stack's NBT carrier
/// (`star_nbt`/`rocket_nbt`, file header): fade parses
/// and preserves the input star's explosion, rocket
/// embeds every input star's explosion plus the flight
/// duration, and a star with malformed carrier fields
/// refuses the composition instead of flattening.
/// `consume_grid` re-runs this validation and consumes
/// the validated cells, never the representative row's
/// inputs, so a mismatched/stale grid consumes nothing.
fn firework_special(grid: &[Option<Stack>])
    -> Option<(&'static Recipe, Stack)>
{
    if !matches!(grid.len(), 4 | 9) {
        return None;
    }
    let present: Vec<&Stack> = grid.iter().flatten()
        .filter(|s| !s.is_empty()).collect();
    if present.is_empty() || present.len() > 9 {
        return None;
    }
    // Namespace boundary, same as `ingredient_matches`:
    // cells are matched by short name below, so a
    // foreign-namespace stack (`other:gunpowder`) must
    // refuse the composition instead of crafting a
    // vanilla star/rocket. Bare and exactly
    // `minecraft:<name>` are the forms the plain
    // matcher canonicalises; a second colon
    // (`minecraft:other:paper`) is foreign too.
    if present.iter().any(|s| {
        match s.name.strip_prefix("minecraft:") {
            Some(rest) => rest.contains(':'),
            None => s.name.contains(':'),
        }
    }) {
        return None;
    }
    // Grid-order (short name, meta) cells for the
    // composition owner: Horizon `matches`/`assemble`
    // classification for all three special recipes lives
    // in `horizon_items::firework`; the former local cell
    // counting / shape-trail-twinkle loop here is deleted.
    // Meta rides along only for dye cells: the legacy
    // generic `dye` aux carries its colour there (the
    // loom already colours banners from it), so it now
    // crafts a star/fade of that colour instead of
    // refusing at this boundary alone. The compositions
    // are disjoint (rocket: paper + fuel + stars; fade:
    // star + dyes; star: fuel + dyes + modifiers), so
    // trying each in turn refuses exactly the grids the
    // local classifier refused, foreign cells included.
    let items: Vec<(&str, u32)> = present.iter().copied()
        .map(|s| (short_name(&s.name), s.meta)).collect();
    let star_recipe = || recipe_by_id("minecraft:firework_star");
    // Rocket with stars: flight is the fuel count, and
    // the representative row follows it.
    if let Some((flight, stars)) =
        horizon_items::firework::rocket_composition(&items)
    {
        let recipe = recipe_by_id(match flight {
            1 => "minecraft:firework_rocket",
            2 => "minecraft:firework_rocket_2",
            _ => "minecraft:firework_rocket_3",
        })?;
        // Every star's explosion rides into the rocket,
        // in grid order; one malformed star refuses the
        // whole craft.
        let explosions: Vec<BedrockFireworkExplosion> =
            present.iter()
                .filter(|s| short_name(&s.name)
                    == "firework_star")
                .map(|s| explosion_from_star(s))
                .collect::<Option<Vec<_>>>()?;
        if explosions.len() != stars {
            return None;
        }
        let mut out = recipe_output(recipe);
        out.nbt = Some(rocket_nbt(flight, &explosions)?);
        return Some((recipe, out));
    }
    // Fade: one star + dye(s), nothing else; the fade
    // dye ids come back in grid order.
    if let Some(fade_ids) =
        horizon_items::firework::fade_composition(&items)
    {
        let star = present.iter()
            .find(|s| short_name(&s.name) == "firework_star")?;
        // Preserve the input explosion (colours, shape,
        // trail, twinkle); only the fade is replaced.
        let data = explosion_from_star(star)?
            .with_fade_horizon_dye_ids(&fade_ids)?;
        let mut out = Stack::new("minecraft:firework_star", 1);
        out.meta = star.meta;
        out.bundle = star.bundle_carrier();
        out.nbt = Some(star_nbt_preserving(star, &data)?);
        return Some((star_recipe()?, out));
    }
    // Star: the composition owner returns the Bedrock
    // carrier directly (legacy dye ids in grid order,
    // shape/trail/twinkle classified there).
    let carrier =
        horizon_items::firework::star_composition(&items)?;
    let mut out = Stack::new("minecraft:firework_star", 1);
    // Meta is the carrier's own first legacy colour
    // (`firework::star_meta`), so the stack meta can never
    // disagree with the `FireworkColor` byte in its NBT.
    out.meta = carrier.star_meta()?;
    out.nbt = Some(star_nbt(&carrier)?);
    Some((star_recipe()?, out))
}

/// Match a crafting grid (4 cells = 2x2 inventory, 9 = 3x3 table).
/// Returns the recipe and output. Shaped patterns may sit anywhere in
/// the grid and may be mirrored horizontally (vanilla behaviour).
/// Bundle-aware: dyeing a filled bundle preserves its contents
/// on the output stack (vanilla); no other recipe takes a
/// bundle ingredient, so contents are never silently dropped.
pub fn match_grid(grid: &[Option<Stack>]) -> Option<(&'static Recipe, Stack)> {
    let (recipe, mut output) = match_grid_plain(grid)
        .or_else(|| firework_special(grid))?;
    // Suspicious stew: the output is only a real stew if
    // the flower actually in the grid carries a Horizon
    // stew effect. A table row alone must not mint an
    // effectless stew; the effect rides the output
    // stack's NBT carrier (`stew_nbt`), not a side-table.
    if output.name == "minecraft:suspicious_stew" {
        let flower = stew_flower_in(grid.iter().flatten()
            .filter(|s| !s.is_empty())
            .map(|s| s.name.as_str()));
        match flower.and_then(stew_nbt) {
            Some(nbt) => output.nbt = Some(nbt),
            None => return None,
        }
        // Bedrock aux carrier on the output stack too
        // (BDS recipe-result data value), from Horizon's
        // `flowers::stew_flower_aux`; every craftable stew
        // flower has an aux, 0 only if that ever changes.
        output.meta = flower
            .and_then(horizon_items::flowers::stew_flower_aux)
            .unwrap_or(0);
    }
    // Plain table-row firework outputs (representative
    // star row, plain rocket rows) get their carrier
    // here; special compositions already set theirs in
    // `firework_special` and are never overwritten.
    if output.nbt_bytes().is_none() {
        output.nbt = table_output_nbt(recipe, &output);
    }
    if is_bundle_name(&output.name) {
        // Non-empty cells only, as every other grid
        // reader here: an empty (count <= 0 / air)
        // phantom bundle cell is no ingredient and
        // must not donate its contents to the output.
        if let Some(filled) = grid.iter().flatten()
            .find(|s| !s.is_empty()
                && is_bundle_name(&s.name) && s.bundle_non_empty())
        {
            output.bundle = filled.bundle_carrier();
        }
    }
    // Dyeing preserves the carrier verbatim (vanilla):
    // a dyed bundle keeps its contents (above) and any
    // item NBT (e.g. display name); a dyed shulker box
    // keeps its stored contents, which live only in the
    // input stack's NBT -- dropping it here deleted the
    // box's contents. Malformed carrier bytes refuse
    // the craft, same rule as a malformed star: never
    // flatten a flavoured input to a plain output.
    let dye_source = if is_bundle_name(&output.name) {
        grid.iter().flatten()
            .find(|s| !s.is_empty() && is_bundle_name(&s.name))
    } else if short_name(&output.name)
        .ends_with("_shulker_box")
    {
        // Plain box only: the dye rows name only
        // `shulker_box` and no tag expansion covers
        // coloured boxes, so coloured re-dyeing is
        // unproven and refuses (no match) rather
        // than being guessed here. Bundles differ:
        // their any-colour tag is modelled in
        // `horizon_ingredient`.
        grid.iter().flatten().find(|s| {
            !s.is_empty()
                && short_name(&s.name) == "shulker_box"
        })
    } else {
        None
    };
    if let Some(source) = dye_source {
        if output.bundle_is_empty() {
            output.bundle = source.bundle_carrier();
        }
        // The carrier is the source's exactly, as in
        // smithing: a plain source yields a plain
        // output, a flavoured source keeps its bytes.
        output.nbt = match source.nbt_bytes() {
            Some(bytes) => {
                if nbt_carrier_root(bytes).is_none() {
                    return None;
                }
                Some(bytes.to_vec())
            }
            None => None,
        };
    }
    Some((recipe, output))
}
/// Grid recipes bucketed by Horizon ingredient-unit
/// count (0..=9), table order preserved inside each
/// bucket: a grid holding N stacks can only match the
/// N bucket, so `match_grid_plain` no longer walks the
/// whole ~1.3k-row table (and every station row) on
/// each grid change. First-match order is unchanged --
/// buckets are built by one in-order pass and a match
/// was always required to have exactly `present.len()`
/// ingredient units. Rows over 9 units fit no grid and
/// are omitted, as the old length check refused them.
fn grid_recipes_by_count() -> &'static [Vec<usize>; 10] {
    static BUCKETS: OnceLock<[Vec<usize>; 10]> = OnceLock::new();
    BUCKETS.get_or_init(|| {
        let mut buckets: [Vec<usize>; 10] =
            std::array::from_fn(|_| Vec::new());
        for (i, (recipe, record)) in
            recipe_records().enumerate()
        {
            if matches!(recipe.kind,
                RecipeKind::Shaped | RecipeKind::Shapeless)
                && record.ingredients.len() < buckets.len()
            {
                buckets[record.ingredients.len()].push(i);
            }
        }
        buckets
    })
}

fn match_grid_plain(grid: &[Option<Stack>])
    -> Option<(&'static Recipe, Stack)> {
    let size = match grid.len() { 4 => 2, 9 => 3, _ => return None };
    let present: Vec<&Stack> = grid.iter().flatten().filter(|s| !s.is_empty()).collect();
    if present.is_empty() || present.len() > 9 { return None; }
    // Live Horizon path: kind and ingredient-unit count
    // come from the record; only shaped pattern geometry
    // (which the record does not carry) is read locally.
    // The count bucket (above) is the candidate set, in
    // table order; the record is handed to the matcher
    // directly instead of being re-resolved per cell.
    for &i in &grid_recipes_by_count()[present.len()] {
        let (r, record) = (&recipes()[i], &horizon_recipes()[i]);
        match r.kind {
            RecipeKind::Shaped => {
                let (pw, ph, cells) = r.pattern.as_ref().unwrap();
                if *pw > size || *ph > size { continue; }
                for mirror in [false, true] {
                    for oy in 0..=(size - ph) {
                        for ox in 0..=(size - pw) {
                            let ok = (0..*ph).all(|y| (0..*pw).all(|x| {
                                let px = if mirror { pw - 1 - x } else { x };
                                let want = &cells[y * pw + px];
                                let got = &grid[(oy + y) * size + (ox + x)];
                                match (want, got) {
                                    (None, None) => true,
                                    (None, Some(g)) => g.is_empty(),
                                    (Some(w), Some(g)) => ingredient_matches_opt(r, Some(record), w, &g.name) && g.count >= 1,
                                    (Some(_), None) => false,
                                }
                            }));
                            // cells outside pattern must be empty
                            let outside_empty = (0..size).all(|y| (0..size).all(|x| {
                                let inside = x >= ox && x < ox + pw && y >= oy && y < oy + ph;
                                inside || grid[y * size + x].as_ref().map_or(true, |g| g.is_empty())
                            }));
                            if ok && outside_empty {
                                return Some(with_output(r));
                            }
                        }
                    }
                }
            }
            RecipeKind::Shapeless => {
                if shapeless_matches(r, Some(record), &present) {
                    return Some(with_output(r));
                }
            }
            _ => {}
        }
    }
    None
}

/// Container item vanilla leaves behind for one consumed
/// ingredient (empty bucket/bottle), owned by Horizon
/// `horizon_items::items::bedrock_craft_remainder` (the exact
/// `CRAFT_REMAINDERS` table). Single caller-side name for
/// `consume_grid` and `plan_recipe_book_craft`; the local
/// suffix matcher that missed `dragon_breath` and accepted
/// invented suffix names is deleted.
fn container_remainder(name: &str) -> Option<&'static str> {
    horizon_items::items::bedrock_craft_remainder(name)
}

/// Consume one craft from the grid; returns container remainders
/// (empty bucket/bottle) that vanilla leaves behind. Atomic:
/// the recipe must be a grid recipe on a real 2x2/3x3 grid, a
/// shaped pattern must still sit in the grid (mirrored or not,
/// nothing outside it), every ingredient unit must assign to a
/// distinct non-empty cell (exact matches first, backtracking
/// over tag equivalents, as in `shapeless_matches`) and no extra
/// cell may be present; otherwise nothing is consumed. The old
/// greedy scan partially consumed a stale/mismatched grid and
/// could decrement a zero-count stack below zero; the assignment
/// scan that replaced it still consumed by ingredient multiset
/// alone, so a shaped recipe consumed from a rearranged grid
/// `match_grid` refuses (stick planks side by side) and a
/// station row consumed from any grid holding its input.
pub fn consume_grid(grid: &mut [Option<Stack>], recipe: &Recipe) -> Vec<Stack> {
    // Grid-recipe boundary, before the firework branch too:
    // the representative star/rocket rows are shapeless, so a
    // station-kind row naming a firework output is refused
    // here instead of consuming through the special path.
    let size = match grid.len() { 4 => 2, 9 => 3, _ => return Vec::new() };
    if !matches!(recipe.kind,
        RecipeKind::Shaped | RecipeKind::Shapeless)
    {
        return Vec::new();
    }
    // Resolved once for every cell check below, not
    // re-resolved by id per cell (`ingredient_matches_opt`).
    let record = horizon_recipe(recipe);
    if recipe.kind == RecipeKind::Shaped {
        // Re-validate the pattern geometry `match_grid_plain`
        // matched, not just the ingredient multiset below: a
        // stale caller (or a grid rearranged since the preview)
        // must not consume a craft the matcher would refuse.
        let Some((pw, ph, cells)) = &recipe.pattern else {
            return Vec::new();
        };
        if *pw == 0 || *ph == 0 || *pw > size || *ph > size
            || pw.checked_mul(*ph) != Some(cells.len())
        {
            return Vec::new();
        }
        let placed = [false, true].iter().any(|&mirror| {
            (0..=(size - ph)).any(|oy| {
                (0..=(size - pw)).any(|ox| {
                    let inside = (0..*ph).all(|y| {
                        (0..*pw).all(|x| {
                            let px = if mirror { pw - 1 - x } else { x };
                            let want = &cells[y * pw + px];
                            let got = &grid[(oy + y) * size + (ox + x)];
                            match (want, got) {
                                (None, None) => true,
                                (None, Some(g)) => g.is_empty(),
                                (Some(w), Some(g)) => {
                                    !g.is_empty()
                                        && ingredient_matches_opt(
                                            recipe, record, w, &g.name)
                                }
                                (Some(_), None) => false,
                            }
                        })
                    });
                    let outside_empty =
                        (0..size).all(|y| {
                            (0..size).all(|x| {
                                let in_pattern = x >= ox
                                    && x < ox + pw
                                    && y >= oy
                                    && y < oy + ph;
                                in_pattern
                                    || grid[y * size + x]
                                        .as_ref()
                                        .map_or(true, |g| g.is_empty())
                            })
                        });
                    inside && outside_empty
                })
            })
        });
        if !placed {
            return Vec::new();
        }
    }
    // Firework special compositions: the returned recipe
    // is the representative row, whose inputs are NOT
    // this grid's inputs. Re-validate the exact
    // composition (`firework_special`, Horizon dye/shape
    // data) and consume one unit from every validated
    // cell; a grid that no longer validates for this
    // recipe consumes nothing. Plain rocket rows (no
    // stars) do not validate as special and fall through
    // to the exact-input path below.
    if matches!(short_name(&recipe.output.name),
                "firework_star" | "firework_rocket")
    {
        if let Some((special, _)) = firework_special(grid) {
            if special.id != recipe.id {
                return Vec::new();
            }
            for cell in grid.iter_mut() {
                if let Some(g) = cell.as_mut() {
                    if !g.is_empty() {
                        g.count -= 1;
                        if g.count <= 0 {
                            *cell = None;
                        }
                    }
                }
            }
            return Vec::new();
        }
        if short_name(&recipe.output.name) == "firework_star" {
            return Vec::new();
        }
    }
    let present: Vec<usize> = grid.iter().enumerate()
        .filter(|(_, c)| c.as_ref().map_or(false, |g| !g.is_empty()))
        .map(|(i, _)| i).collect();
    // Judged before expansion (`expanded_input_units`):
    // a corrupt huge count refuses here instead of
    // allocating one want per unit first.
    let Some(wants) =
        expanded_input_units(&recipe.inputs, present.len())
    else {
        return Vec::new();
    };
    fn assign(recipe: &Recipe,
              record: Option<&mod_api::Recipe>,
              wants: &[&str], grid: &[Option<Stack>],
              present: &[usize], used: &mut [bool],
              chosen: &mut [usize], idx: usize) -> bool {
        if idx == wants.len() {
            return true;
        }
        for exact_pass in [true, false] {
            for (slot, &cell) in present.iter().enumerate() {
                if used[slot] {
                    continue;
                }
                let got = &grid[cell].as_ref().unwrap().name;
                if (got == wants[idx]) != exact_pass
                    || !ingredient_matches_opt(recipe, record, wants[idx], got) {
                    continue;
                }
                used[slot] = true;
                chosen[idx] = cell;
                if assign(recipe, record, wants, grid, present,
                          used, chosen, idx + 1) {
                    return true;
                }
                used[slot] = false;
            }
        }
        false
    }
    let mut chosen = vec![0usize; wants.len()];
    if !assign(recipe, record, &wants, grid, &present,
               &mut vec![false; present.len()], &mut chosen, 0) {
        return Vec::new();
    }
    chosen.sort_unstable();
    let mut remainders = Vec::new();
    for cell in chosen {
        let g = grid[cell].as_mut().unwrap();
        if let Some(remainder) = container_remainder(&g.name) {
            remainders.push(Stack::new(remainder, 1));
        }
        g.count -= 1;
        if g.count <= 0 {
            grid[cell] = None;
        }
    }
    remainders
}

/// Crafting preview for shift-click / recipe book: how many times
/// the current grid can craft, and the total output. Every
/// occupied cell supplies exactly one item per craft, shaped
/// AND shapeless (8 glass in 8 cells for stained glass: a
/// 64-stack in one cell does not cover the other seven), so
/// the scarcest occupied cell caps the repeat count.
pub fn crafting_preview(grid: &[Option<Stack>])
    -> Option<(&'static Recipe, Stack, i32)>
{
    let (recipe, output) = match_grid(grid)?;
    let mut times = grid.iter().flatten()
        .filter(|s| !s.is_empty()).map(|s| s.count)
        .min().unwrap_or(0);
    // A filled-bundle output (dyed bundle) is one physical
    // bundle: multiplying it would duplicate its contents.
    // Same for the other unstackable carrier outputs --
    // suspicious stew (max stack 1, effect in NBT), any
    // bundle, and a shulker box (contents in NBT): a
    // multiplied preview stack would be an invalid
    // count>1 stack carrying one identity. Firework
    // stars/rockets stack to 64 and are not capped.
    if output.bundle_non_empty()
        || output.name == "minecraft:suspicious_stew"
        || is_bundle_name(&output.name)
        || short_name(&output.name).ends_with("shulker_box")
    {
        times = times.min(1);
    }
    if times <= 0 || output.count <= 0 { return None; }
    // Cap repeats so the total count fits i32: a corrupt
    // huge grid cell must not wrap the preview stack
    // count negative (broken packet) or panic in debug.
    times = times.min(i32::MAX / output.count);
    let total = Stack {
        count: output.count.saturating_mul(times), ..output
    };
    Some((recipe, total, times))
}

/// Canonical station-slot name (`canonical_item_name`):
/// `s()` strips the namespace via `short_name`, so
/// feeding it a held stack's name directly let
/// `other:raw_iron` smelt (and likewise
/// stonecut/smithing) although `ingredient_matches`
/// never matches it against a vanilla ingredient.
/// The namespace is preserved instead, so a foreign
/// datapack station input (`gem:ruby_ore`) reaches
/// its own row and nothing else; bare/`minecraft:`
/// aliases (`minecraft:terracotta`) still resolve
/// through `s()`, and a second colon
/// (`minecraft:other:stone`) still refuses. Borrowed
/// when the held name is already canonical (the
/// furnace/stonecutter/smithing tick common case), so
/// the station-index lookup allocates nothing.
fn station_input(name: &str)
    -> Option<std::borrow::Cow<'_, str>>
{
    canonical_item_cow(name)
}

// Station lookups indexed once by accepted input item:
// the old `cook_result` / `stonecut_results` /
// `smithing_result` each walked the whole ~1.3k-row
// table (and every grid row) per call -- the furnace /
// campfire tick path pays that per station. Keys are
// the Horizon record ingredients' accepted items, so
// tag-expanded slots index under every member exactly
// as `ingredient_accepts` would match them; table
// order is preserved (first row wins for cooking,
// candidate lists stay in table order), so verdicts
// are identical to the scans they replace.
struct StationIndex {
    /// Smelting / blasting / smoking / campfire, by
    /// accepted cooking input -> first matching row.
    cook: [HashMap<String, usize>; 4],
    /// Accepted stonecutting input -> rows, table order.
    stonecut: HashMap<String, Vec<usize>>,
    /// Accepted smithing base -> candidate rows, table
    /// order; template/addition are re-checked with the
    /// original predicate on the (tiny) candidate list.
    smithing_by_base: HashMap<String, Vec<usize>>,
}

fn cook_slot(record_kind: &str) -> Option<usize> {
    match record_kind {
        "minecraft:smelting" => Some(0),
        "minecraft:blasting" => Some(1),
        "minecraft:smoking" => Some(2),
        "minecraft:campfire_cooking" => Some(3),
        _ => None,
    }
}

fn station_index() -> &'static StationIndex {
    static INDEX: OnceLock<StationIndex> = OnceLock::new();
    INDEX.get_or_init(|| {
        let mut index = StationIndex {
            cook: std::array::from_fn(|_| HashMap::new()),
            stonecut: HashMap::new(),
            smithing_by_base: HashMap::new(),
        };
        for (i, (_, record)) in recipe_records().enumerate() {
            if let Some(slot) = cook_slot(&record.kind) {
                if let Some(ing) = record.ingredients.first() {
                    for item in &ing.items {
                        index.cook[slot]
                            .entry(item.clone()).or_insert(i);
                    }
                }
            }
            match &record.rule {
                Some(mod_api::RecipeRule::Stonecutting {
                    input, ..
                }) if record.kind == "minecraft:stonecutting" => {
                    for item in &input.items {
                        index.stonecut.entry(item.clone())
                            .or_default().push(i);
                    }
                }
                // A missing template/addition slot never
                // accepts (`opt_ingredient_accepts`), so
                // such a row is not a candidate at all.
                Some(mod_api::RecipeRule::SmithingTransform {
                    template: Some(_), base,
                    addition: Some(_), ..
                }) if record.kind
                    == "minecraft:smithing_transform" => {
                    for item in &base.items {
                        index.smithing_by_base
                            .entry(item.clone())
                            .or_default().push(i);
                    }
                }
                _ => {}
            }
        }
        index
    })
}

/// Furnace-family lookup by station kind, via
/// `station_index` (record kind + accepted cooking
/// ingredient). A non-cooking kind is refused outright.
pub fn cook_result(kind: RecipeKind, input: &str) -> Option<&'static Recipe> {
    let slot = cook_slot(horizon_kind(kind))?;
    let input = station_input(input)?;
    station_index().cook[slot].get(input.as_ref())
        .map(|&i| &recipes()[i])
}
/// Stonecutter outputs for `input`, via each record's typed
/// `RecipeRule::Stonecutting` input ingredient.
pub fn stonecut_results(input: &str) -> Vec<&'static Recipe> {
    let Some(input) = station_input(input) else {
        return Vec::new();
    };
    station_index().stonecut.get(input.as_ref())
        .map(|rows| rows.iter()
            .map(|&i| &recipes()[i]).collect())
        .unwrap_or_default()
}
/// Smithing transform lookup via the record's typed rule
/// slots (template / base / addition ingredients).
pub fn smithing_result(template: &str, base: &str, addition: &str) -> Option<&'static Recipe> {
    let (t, ba, a) = (station_input(template)?,
                      station_input(base)?,
                      station_input(addition)?);
    // Candidates by accepted base (table order), then
    // the original full predicate decides.
    station_index().smithing_by_base.get(ba.as_ref())?
        .iter().find_map(|&i| {
            let record = &horizon_recipes()[i];
            (record.kind == "minecraft:smithing_transform"
                && matches!(&record.rule,
                Some(mod_api::RecipeRule::SmithingTransform {
                    template: tpl, base: bas,
                    addition: add, .. })
                if opt_ingredient_accepts(tpl.as_ref(), &t)
                    && ingredient_accepts(bas, &ba)
                    && opt_ingredient_accepts(add.as_ref(), &a)))
                .then_some(&recipes()[i])
        })
}
// Station outputs, record-read: each wrapper pairs the
// lookup above with `recipe_output`, so the returned stack
// comes from the Horizon record (cooking/campfire
// `results[0]`; stonecutting/smithing typed-rule result),
// never from the local `r.output`. These are the entry
// points the server/containers lanes switch to (header);
// the row-returning lookups stay for kind/id/ingredient
// questions and for `recipe_cook_params`.
/// Furnace-family (smelting/blasting/smoking/campfire)
/// recipe + record-read output stack for `input`.
pub fn cook_result_output(kind: RecipeKind, input: &str)
    -> Option<(&'static Recipe, Stack)>
{
    cook_result(kind, input)
        .map(with_output)
}
/// Campfire recipe + record-read output stack for `input`
/// (`cook_result_output` pinned to the campfire kind, for
/// containers.rs `tick_campfire`).
pub fn campfire_result_output(input: &str)
    -> Option<(&'static Recipe, Stack)>
{
    cook_result_output(RecipeKind::Campfire, input)
}
/// Every stonecutter recipe for `input` with its
/// record-read (typed-rule) output stack, table order.
pub fn stonecut_result_outputs(input: &str)
    -> Vec<(&'static Recipe, Stack)>
{
    stonecut_results(input).into_iter()
        .map(with_output).collect()
}
/// Smithing transform recipe + record-read (typed-rule
/// template) output stack.
pub fn smithing_result_output(
    template: &str, base: &str, addition: &str,
) -> Option<(&'static Recipe, Stack)> {
    smithing_result(template, base, addition)
        .map(with_output)
}
/// Smithing transform from the actual base stack: the
/// output keeps the base's meta (durability) and NBT
/// carrier verbatim (enchantments, trim, display name
/// -- vanilla netherite upgrade preserves all three),
/// which the name-only `smithing_result_output` cannot
/// carry. Malformed base carrier refuses instead of
/// flattening the item to a plain upgrade. Integrator
/// hook: server.rs smithing take path switches to this
/// variant with the held base stack.
pub fn smithing_result_output_stack(
    template: &str, base: &Stack, addition: &str,
) -> Option<(&'static Recipe, Stack)> {
    // An empty base stack is no item: its name alone
    // must not mint an upgrade carrying its meta/NBT.
    if base.is_empty() {
        return None;
    }
    let (recipe, mut output) =
        smithing_result_output(template, &base.name, addition)?;
    output.meta = base.meta;
    output.bundle = base.bundle_carrier();
    // The carrier is the base's exactly: an unflavoured
    // base must not inherit a row carrier, and a
    // flavoured base keeps its bytes verbatim.
    output.nbt = match base.nbt_bytes() {
        Some(bytes) => {
            if nbt_carrier_root(bytes).is_none() {
                return None;
            }
            Some(bytes.to_vec())
        }
        None => None,
    };
    Some((recipe, output))
}
/// One-call furnace-family station verdict: recipe,
/// record-read output stack, and record cooking time /
/// experience. This is the exact shape the server furnace
/// closure consumes today as
/// `(r.output.name.clone(), r.cook_ticks, r.xp)` off the
/// row-returning `cook_result`; switching that closure to
/// this wrapper is the whole integrator change there (the
/// output name/count/meta and both params then come from
/// the Horizon record, meta carried from the row). A
/// non-cooking `kind` is refused at the `cook_result`
/// boundary this delegates to (station-kind audit in the
/// file header), so no duplicate guard lives here.
pub fn cook_station_output(kind: RecipeKind, input: &str)
    -> Option<(&'static Recipe, Stack, u32, f32)>
{
    let (recipe, output) = cook_result_output(kind, input)?;
    let (ticks, xp) = recipe_cook_params(recipe)?;
    Some((recipe, output, ticks, xp))
}
// ---------------------------------------------------------------------------
// Recipe-book craft handling data (0.7.0): pure planning for the
// craft_recipe (12) / craft_recipe_auto (13) stack actions. The
// server resolves the recipe network id (packets::recipe_by_network_id),
// gathers the player's available counts, and applies the plan:
// manual click -> place `grid_cells` into the crafting grid;
// auto (shift-click) -> consume `consume`, deliver `output`.
// ---------------------------------------------------------------------------

/// Bedrock row for a recipe id, via the Horizon-record
/// index (`record_index`); bare/alias spellings resolve
/// exactly as in `horizon_recipe_by_id`.
pub fn recipe_by_id(id: &str) -> Option<&'static Recipe> {
    record_index().get(&canonical_recipe_key(id)?)
        .map(|&i| &recipes()[i])
}
/// Grid recipes are the shaped/shapeless ones the recipe book
/// crafts in the 2x2 / 3x3 grid (stonecutting/smithing have their
/// own stations and selection flow).
pub fn is_grid_recipe(recipe: &Recipe) -> bool {
    match horizon_recipe(recipe) {
        Some(record) => matches!(record.kind.as_str(),
            "minecraft:crafting_shaped"
            | "minecraft:crafting_shapeless"),
        None => matches!(recipe.kind,
            RecipeKind::Shaped | RecipeKind::Shapeless),
    }
}
/// Smallest grid (2 or 3) the recipe fits in; None if not a grid
/// recipe or larger than 3x3.
pub fn grid_size_needed(recipe: &Recipe) -> Option<usize> {
    match recipe.kind {
        RecipeKind::Shaped => {
            let (w, h, _) = recipe.pattern.as_ref()?;
            let need = (*w).max(*h);
            if need <= 2 { Some(2) } else if need <= 3 { Some(3) }
            else { None }
        }
        RecipeKind::Shapeless => {
            // Ingredient units from the Horizon record.
            let cells = horizon_recipe(recipe)
                .map(|record| record.ingredients.len())
                .unwrap_or_else(|| recipe.inputs.iter()
                    .map(|(_, c)| (*c).max(0) as usize).sum());
            if cells <= 4 { Some(2) }
            else if cells <= 9 { Some(3) }
            else { None }
        }
        _ => None,
    }
}
/// Total counts per item name from a stack slice (inventory+grid).
pub fn available_counts(stacks: &[Option<Stack>])
    -> Vec<(String, i32)>
{
    let mut out: Vec<(String, i32)> = Vec::new();
    for stack in stacks.iter().flatten().filter(|s| !s.is_empty()) {
        match out.iter_mut().find(|(n, _)| *n == stack.name) {
            Some(entry) => entry.1 =
                entry.1.saturating_add(stack.count),
            None => out.push((stack.name.clone(), stack.count)),
        }
    }
    out
}
/// Indices of the positive `available` entries:
/// non-positive entries are empty stacks and count
/// for nothing (a negative duplicate must not cancel
/// a real pool). Computed once by the caller so a
/// whole-table scan (`craftable_unlocked`) does not
/// rebuild the same index vector for every recipe.
fn positive_entries(available: &[(String, i32)])
    -> Vec<usize>
{
    available.iter().enumerate()
        .filter(|(_, (_, c))| *c > 0).map(|(i, _)| i)
        .collect()
}

/// Match matrix (want x positive available entry).
/// The Horizon record is handed in by the caller:
/// resolving it here re-canonicalised the recipe id
/// (allocation + index hash) on every call, which
/// the whole-table `craftable_unlocked` scan paid
/// once per row on top of its own id/kind lookups.
fn ingredient_match_matrix(
    recipe: &Recipe,
    record: Option<&mod_api::Recipe>,
    wants: &[&str],
    available: &[(String, i32)],
    positive: &[usize],
) -> Vec<Vec<bool>> {
    wants.iter().map(|want| {
        positive.iter().map(|&i| {
            ingredient_matches_opt(
                recipe, record, want, &available[i].0)
        }).collect()
    }).collect()
}

/// Allocate every demand from the shared available pool
/// (max flow: source -> want -> matching entry -> sink),
/// or None when the pool cannot cover all demands at
/// once. Returns the take per positive entry (parallel
/// to `positive`). Two wants whose candidate sets
/// overlap draw on ONE pool here; counting each want's
/// pool independently double-counted the overlap, and
/// allocating want by want let a tag want steal the
/// only item an exact want could use. Exact-name edges
/// are added first so flow prefers the representative
/// item, as the old exact-first scan did.
fn allocate_demands(
    wants: &[&str],
    demands: &[i64],
    available: &[(String, i32)],
    positive: &[usize],
    matches: &[Vec<bool>],
) -> Option<Vec<i64>> {
    #[derive(Clone)]
    struct Edge { to: usize, rev: usize, cap: i64 }
    fn add_edge(graph: &mut Vec<Vec<Edge>>,
                from: usize, to: usize, cap: i64) {
        let (fwd, rev) = (graph[to].len(), graph[from].len());
        graph[from].push(Edge { to, rev: fwd, cap });
        graph[to].push(Edge { to: from, rev, cap: 0 });
    }
    let (w, items) = (wants.len(), positive.len());
    let sink = 1 + w + items;
    let mut graph: Vec<Vec<Edge>> = vec![Vec::new(); sink + 1];
    for (i, &demand) in demands.iter().enumerate() {
        if demand > 0 {
            add_edge(&mut graph, 0, 1 + i, demand);
        }
    }
    for exact_pass in [true, false] {
        for i in 0..w {
            if demands[i] <= 0 { continue; }
            for j in 0..items {
                if matches[i][j]
                    && (available[positive[j]].0 == wants[i])
                        == exact_pass
                {
                    add_edge(&mut graph, 1 + i, 1 + w + j,
                             demands[i]);
                }
            }
        }
    }
    // (node, edge index, initial cap) of each entry's
    // sink edge, to read the take back off its residual.
    let mut sink_edges = Vec::with_capacity(items);
    for j in 0..items {
        let cap = i64::from(available[positive[j]].1);
        sink_edges.push((1 + w + j, graph[1 + w + j].len(), cap));
        add_edge(&mut graph, 1 + w + j, sink, cap);
    }
    let total: i64 = demands.iter().filter(|d| **d > 0).sum();
    let mut flow = 0i64;
    loop {
        // Dinic level graph (BFS) + blocking flow (DFS).
        let mut level = vec![usize::MAX; sink + 1];
        level[0] = 0;
        let mut queue = std::collections::VecDeque::from([0]);
        while let Some(node) = queue.pop_front() {
            for edge in &graph[node] {
                if edge.cap > 0 && level[edge.to] == usize::MAX {
                    level[edge.to] = level[node] + 1;
                    queue.push_back(edge.to);
                }
            }
        }
        if level[sink] == usize::MAX { break; }
        fn push(graph: &mut Vec<Vec<Edge>>, level: &[usize],
                node: usize, sink: usize, offer: i64) -> i64 {
            if node == sink { return offer; }
            for idx in 0..graph[node].len() {
                let (to, rev, cap) = {
                    let e = &graph[node][idx];
                    (e.to, e.rev, e.cap)
                };
                if cap <= 0 || level[to] != level[node] + 1 {
                    continue;
                }
                let sent = push(graph, level, to, sink,
                                offer.min(cap));
                if sent > 0 {
                    graph[node][idx].cap -= sent;
                    graph[to][rev].cap += sent;
                    return sent;
                }
            }
            0
        }
        loop {
            let sent = push(&mut graph, &level, 0, sink,
                            total - flow);
            if sent == 0 { break; }
            flow += sent;
            if flow >= total { break; }
        }
        if flow >= total { break; }
    }
    if flow < total {
        return None;
    }
    Some(sink_edges.iter().map(|&(node, idx, cap)| {
        cap - graph[node][idx].cap
    }).collect())
}

/// How many times the recipe can craft from `available` counts.
pub fn max_crafts(recipe: &Recipe, available: &[(String, i32)]) -> i32 {
    max_crafts_with_record(recipe, horizon_recipe(recipe),
        available, &positive_entries(available))
}

/// `max_crafts` with the Horizon record and the
/// positive-entry index already in hand (the
/// whole-table `craftable_unlocked` scan): neither
/// is re-resolved / rebuilt per recipe there.
fn max_crafts_with_record(
    recipe: &Recipe,
    record: Option<&mod_api::Recipe>,
    available: &[(String, i32)],
    positive: &[usize],
) -> i32 {
    let wants: Vec<(&str, i32)> = recipe.inputs.iter()
        .filter(|(_, need)| *need > 0)
        .map(|(name, need)| (name.as_str(), *need)).collect();
    if wants.is_empty() || positive.is_empty() {
        return 0;
    }
    let names: Vec<&str> = wants.iter().map(|(n, _)| *n).collect();
    let matches = ingredient_match_matrix(
        recipe, record, &names, available, positive);
    // i64 sums: two corrupt i32::MAX entries must not
    // wrap the pool this recipe can draw on.
    let mut upper = i64::from(i32::MAX);
    for (i, (_, need)) in wants.iter().enumerate() {
        let have: i64 = positive.iter().enumerate()
            .filter(|(j, _)| matches[i][*j])
            .map(|(_, &entry)| i64::from(available[entry].1))
            .sum();
        upper = upper.min(have / i64::from(*need));
    }
    // Disjoint pools (every vanilla row): the per-input
    // minimum is exact, no flow needed -- this is the
    // `craftable_unlocked` scan over the whole table.
    let overlaps = (0..positive.len()).any(|j| {
        matches.iter().filter(|row| row[j]).count() > 1
    });
    if !overlaps {
        return upper as i32;
    }
    // Overlapping pools: one held item must not satisfy
    // two inputs, so feasibility is a shared-pool
    // allocation, binary-searched under the per-input
    // upper bound.
    let (mut lo, mut hi) = (0i64, upper);
    while lo < hi {
        let mid = lo + (hi - lo + 1) / 2;
        let demands: Vec<i64> = wants.iter()
            .map(|(_, need)| i64::from(*need) * mid).collect();
        if allocate_demands(&names, &demands,
                            available, positive, &matches)
            .is_some()
        {
            lo = mid;
        } else {
            hi = mid - 1;
        }
    }
    lo as i32
}

#[derive(Clone, Debug, PartialEq)]
pub struct CraftPlan {
    pub crafts: i32,
    /// Total ingredients to consume (name, count).
    pub consume: Vec<(String, i32)>,
    /// Total output stack.
    pub output: Stack,
    /// Grid placement for a manual recipe-book click: row-major
    /// grid_size*grid_size cells, one ingredient per occupied cell
    /// (shaped pattern at top-left; shapeless expanded row-major).
    pub grid_cells: Vec<Option<String>>,
    /// Container remainders left per craft (bucket/bottle), total.
    pub remainders: Vec<Stack>,
}

/// True when a grid row's two ingredient views agree:
/// every `inputs` count is positive, the unit total
/// fits one grid, and a shaped pattern is non-empty,
/// well-formed and holds exactly that many occupied
/// cells. The planner caps crafts by `inputs` but
/// charges a manual plan by pattern cells, so a row
/// where they disagree (empty/all-`None` pattern, a
/// datapack filter rewriting one side only) planned
/// a craft consuming nothing, or overcharged.
fn plan_recipe_shape_is_consistent(recipe: &Recipe) -> bool {
    let mut units: i64 = 0;
    for (_, count) in &recipe.inputs {
        if *count <= 0 {
            return false;
        }
        units += i64::from(*count);
    }
    if units == 0 || units > 9 {
        return false;
    }
    match recipe.kind {
        RecipeKind::Shaped => match &recipe.pattern {
            Some((w, h, cells)) => {
                *w > 0 && *h > 0
                    && w.checked_mul(*h) == Some(cells.len())
                    && cells.iter().flatten().count() as i64
                        == units
            }
            None => false,
        },
        RecipeKind::Shapeless => true,
        _ => false,
    }
}

/// Plan a recipe-book craft. `grid_size` is 2 (inventory) or 3
/// (table/crafter); `requested` is the client's number-of-crafts
/// (0/1 for a plain click); `auto` is shift-click (craft as many
/// as possible, capped so the output fits one 64 stack).
/// None = recipe does not fit the grid / not enough ingredients.
pub fn plan_recipe_book_craft(recipe: &Recipe, grid_size: usize,
                              available: &[(String, i32)],
                              requested: i32, auto: bool)
    -> Option<CraftPlan>
{
    // Only the two real grids: any other size would
    // allocate grid_size^2 cells for a caller-named
    // number (and no client grid has that shape).
    if !matches!(grid_size, 2 | 3)
        || !is_grid_recipe(recipe)
        || !plan_recipe_shape_is_consistent(recipe)
        || grid_size_needed(recipe)? > grid_size {
        return None;
    }
    let possible = max_crafts(recipe, available);
    if possible <= 0 {
        return None;
    }
    // Suspicious stew via the recipe book: same Horizon
    // gate as `match_grid` -- the recipe's flower input
    // must carry a `flowers::stew_effect`, or no plan
    // (and no effectless stew) is produced.
    let stew_flower = if recipe.output.name
            == "minecraft:suspicious_stew"
    {
        match stew_flower_in(recipe.inputs.iter()
            .map(|(name, _)| name.as_str()))
        {
            Some(flower) => Some(flower),
            None => return None,
        }
    } else {
        None
    };
    // Output stack live from the Horizon record, with
    // its NBT carrier: stew effect from the row's flower
    // input, plain rocket flight / representative star
    // from the row (`table_output_nbt`). A stew whose
    // carrier cannot be built refuses the plan, same
    // gate as `match_grid`.
    let mut unit_output = recipe_output(recipe);
    if unit_output.name == "minecraft:suspicious_stew" {
        unit_output.nbt = stew_flower.and_then(stew_nbt);
        if unit_output.nbt_bytes().is_none() {
            return None;
        }
        unit_output.meta = stew_flower
            .and_then(horizon_items::flowers::stew_flower_aux)
            .unwrap_or(0);
    } else if unit_output.nbt_bytes().is_none() {
        unit_output.nbt =
            table_output_nbt(recipe, &unit_output);
    }
    let crafts = if auto {
        let by_output = (64 / unit_output.count.max(1)).max(1);
        possible.min(by_output)
    } else {
        // Manual fill puts `crafts` items in every
        // occupied grid cell (server.rs), so crafts
        // cap at one full stack per cell: the client
        // request (u8 on the wire, up to 255) must
        // not plan over-64 grid cells.
        requested.max(1).min(possible).min(64)
    };
    // Unstackable carrier outputs (stew effect NBT,
    // bundle, shulker contents NBT) plan as ONE craft:
    // the plan delivers a single output stack, and a
    // count>1 stew/bundle/shulker stack is invalid and
    // would merge distinct carrier identities. (The
    // plan still cannot preserve a filled bundle's or
    // shulker's contents -- `available` is name counts
    // only; the grid path above is the preserving one,
    // and the integrator must not auto-craft dye rows
    // from a filled/named source via this plan.)
    let crafts = if unit_output.name
            == "minecraft:suspicious_stew"
        || is_bundle_name(&unit_output.name)
        || short_name(&unit_output.name)
            .ends_with("shulker_box")
    {
        crafts.min(1)
    } else {
        crafts
    };
    if unit_output.count <= 0 {
        return None;
    }
    // Cap crafts so output and per-ingredient consume
    // totals fit i32 (requested/available are caller /
    // client counts; wrapping either mints a negative
    // stack or a consume total that under-charges).
    let max_need = recipe.inputs.iter()
        .map(|(_, c)| *c).max().unwrap_or(1).max(1);
    let crafts = crafts
        .min(i32::MAX / unit_output.count)
        .min(i32::MAX / max_need);
    if crafts <= 0 {
        return None;
    }
    let output = Stack {
        count: unit_output.count.saturating_mul(crafts),
        ..unit_output
    };
    // Desired grid cells (position, representative ingredient).
    let mut desired: Vec<(usize, String)> = Vec::new();
    match recipe.kind {
        RecipeKind::Shaped => {
            let (w, h, cells) = recipe.pattern.as_ref()?;
            if w.checked_mul(*h) != Some(cells.len()) {
                return None;
            }
            for y in 0..*h {
                for x in 0..*w {
                    if let Some(name) = &cells[y * w + x] {
                        desired.push((y * grid_size + x, name.clone()));
                    }
                }
            }
        }
        _ => {
            let mut idx = 0;
            for (name, count) in &recipe.inputs {
                for _ in 0..*count {
                    desired.push((idx, name.clone()));
                    idx += 1;
                }
            }
        }
    }
    // Duplicate entries pool together, as `max_crafts`
    // (and the auto flow below) already judge them:
    // aggregate same-name positive entries first-seen,
    // dropping non-positive ones (a negative duplicate
    // cancels nothing). Without this the manual path
    // required each grid cell's `crafts` from ONE
    // entry, so a split pool `[(oak, 1), (oak, 3)]`
    // refused a 2-craft stick plan `max_crafts`
    // counted as possible. Aggregated input (the
    // `available_counts` form) is unchanged.
    let mut remaining: Vec<(String, i32)> = Vec::new();
    for (name, count) in available {
        if *count <= 0 {
            continue;
        }
        match remaining.iter_mut().find(|(n, _)| n == name) {
            Some(entry) => entry.1 =
                entry.1.saturating_add(*count),
            None => remaining.push((name.clone(), *count)),
        }
    }
    let mut consume: Vec<(String, i32)> = Vec::new();
    let add_consume = |consume: &mut Vec<(String, i32)>,
                           name: &str, count: i32| {
        if let Some(e) = consume.iter_mut().find(|(n, _)| n == name) {
            e.1 = e.1.saturating_add(count);
        } else {
            consume.push((name.to_string(), count));
        }
    };
    let mut grid_cells: Vec<Option<String>> =
        vec![None; grid_size * grid_size];
    if auto {
        // Consume totals, allocating actual tag-equivalent
        // items from the shared pool (flow, exact edges
        // first): allocating input by input let a tag
        // input steal the only item a later exact input
        // could use, refusing a craft the pool covers.
        let wants: Vec<(&str, i32)> = recipe.inputs.iter()
            .filter(|(_, need)| *need > 0)
            .map(|(name, need)| (name.as_str(), *need))
            .collect();
        let names: Vec<&str> =
            wants.iter().map(|(n, _)| *n).collect();
        let demands: Vec<i64> = wants.iter()
            .map(|(_, need)| i64::from(*need) * i64::from(crafts))
            .collect();
        let positive = positive_entries(&remaining);
        let matches = ingredient_match_matrix(
            recipe, horizon_recipe(recipe), &names,
            &remaining, &positive);
        let takes = allocate_demands(
            &names, &demands,
            &remaining, &positive, &matches)?;
        for (j, &entry) in positive.iter().enumerate() {
            // A take never exceeds the entry's own i32
            // count, so the cast cannot wrap.
            let take = takes[j] as i32;
            if take > 0 {
                remaining[entry].1 -= take;
                let name = remaining[entry].0.clone();
                add_consume(&mut consume, &name, take);
            }
        }
        for (pos, want) in &desired {
            // Synthetic inputs can name more cells than
            // the grid holds; refuse, never index-panic.
            *grid_cells.get_mut(*pos)? = Some(want.clone());
        }
    } else {
        // Manual click: each grid cell gets `crafts` of one
        // actual ingredient (mixed woods stay mixed, cell
        // by cell). Backtracking, fewest-candidates cell
        // first: committing greedily cell by cell let a
        // tag cell take the only stack a later exact cell
        // could use, so the same inventory planned or
        // refused by entry order alone. Candidate order
        // keeps the old preference (exact name, then the
        // largest stack).
        fn assign_cells(
            recipe: &Recipe,
            record: Option<&mod_api::Recipe>,
            desired: &[(usize, String)],
            crafts: i32,
            remaining: &mut [(String, i32)],
            chosen: &mut [Option<usize>],
        ) -> bool {
            let mut pick: Option<(usize, Vec<usize>)> = None;
            for (cell, (_, want)) in desired.iter().enumerate() {
                if chosen[cell].is_some() { continue; }
                let mut candidates: Vec<usize> = remaining
                    .iter().enumerate()
                    .filter(|(_, (name, count))| {
                        *count >= crafts
                            && ingredient_matches_opt(
                                recipe, record, want, name)
                    })
                    .map(|(i, _)| i).collect();
                if candidates.is_empty() {
                    return false;
                }
                candidates.sort_by_key(|&i| {
                    (remaining[i].0 == *want,
                     remaining[i].1, i)
                });
                candidates.reverse();
                if pick.as_ref().map_or(true,
                    |(_, best)| candidates.len() < best.len())
                {
                    pick = Some((cell, candidates));
                }
            }
            let Some((cell, candidates)) = pick else {
                return true;
            };
            for candidate in candidates {
                remaining[candidate].1 -= crafts;
                chosen[cell] = Some(candidate);
                if assign_cells(recipe, record, desired,
                                crafts, remaining, chosen) {
                    return true;
                }
                chosen[cell] = None;
                remaining[candidate].1 += crafts;
            }
            false
        }
        let mut chosen = vec![None; desired.len()];
        if !assign_cells(recipe, horizon_recipe(recipe),
                         &desired, crafts,
                         &mut remaining, &mut chosen) {
            return None;
        }
        // `assign_cells` already charged `remaining`;
        // record the same takes as consume totals.
        for ((pos, _), candidate) in
            desired.iter().zip(&chosen)
        {
            let name = remaining[candidate.unwrap()].0.clone();
            add_consume(&mut consume, &name, crafts);
            *grid_cells.get_mut(*pos)? = Some(name);
        }
    }
    let mut remainders = Vec::new();
    for (name, count) in &consume {
        if let Some(r) = container_remainder(name) {
            remainders.push(Stack::new(r, *count));
        }
    }
    Some(CraftPlan { crafts, consume, output, grid_cells, remainders })
}

/// Stonecutter selection by index into `stonecut_results(input)`
/// (client recipe selection; index from the recipe network id
/// order — see packets::recipe_by_network_id).
pub fn stonecut_recipe(input: &str, index: usize)
    -> Option<&'static Recipe>
{
    // Index the station bucket directly: collecting
    // `stonecut_results` into a Vec just to take the
    // `index`-th row allocated on every client
    // selection. Same bucket, same table order, so
    // the selected row is identical.
    let input = station_input(input)?;
    station_index().stonecut.get(input.as_ref())
        .and_then(|rows| rows.get(index))
        .map(|&i| &recipes()[i])
}
/// Index-selected stonecutter recipe + record-read
/// (typed-rule) output stack: the `stonecut_output`
/// preview / take path in server.rs, which today reads
/// `stonecut_results(..).first().output` off the row.
pub fn stonecut_recipe_output(input: &str, index: usize)
    -> Option<(&'static Recipe, Stack)>
{
    stonecut_recipe(input, index)
        .map(with_output)
}

// Smithing armor trim has NO caller surface here: the
// former `trim_plan`/`TrimPlan`/`TRIM_MATERIALS` planner
// was a dead duplicate (no production caller; it also
// accepted any `*_armor_trim_*` pattern and any
// `*_helmet`-style base) of the single trim owner in
// items.rs (`smithing_armor_trim` /
// `smithing_output_stack`, pattern-whitelisted,
// identity-preserving). Callers use that entry; do not
// re-add a trim planner to this file.

// ---------------------------------------------------------------------------
// Special (non-grid-table) recipe data: map
// clone/zoom/lock, book copying, firework composition. Pure
// planners; the server applies side-NBT (patterns, map data).
// ---------------------------------------------------------------------------

/// Short name at the planner namespace boundary, or
/// None for a foreign namespace. The name-only
/// planners below matched by `short_name` alone, so
/// `other:coal` burned as fuel (reachable via the
/// furnace fuel slot / hopper routing / furnace
/// tick) and the rest resolved foreign names as
/// vanilla at their `pub` boundary, although
/// `ingredient_matches` rejects foreign namespaces.
/// Bare and exactly `minecraft:<name>` are the forms
/// the plain matcher canonicalises; a second colon
/// (`minecraft:other:coal`) is foreign too. The
/// vanilla-only planners keep this refusal;
/// table-membership lookups use
/// `canonical_item_name` instead, which preserves a
/// foreign namespace for datapack rows.
fn planner_short_name(name: &str) -> Option<&str> {
    match name.strip_prefix("minecraft:") {
        Some(rest) if !rest.is_empty()
            && !rest.contains(':') => Some(rest),
        Some(_) => None,
        None if name.contains(':') => None,
        None => Some(name),
    }
}
/// Canonical item name for table-membership lookups
/// (station slots, ingredient unlock, `cook_xp`):
/// bare and exactly `minecraft:<name>` canonicalise
/// through `s()` (Bedrock aliases included), a
/// foreign namespace is preserved verbatim via
/// Horizon qualification (no aliasing -- `other:bricks`
/// is not `brick_block`), and malformed forms (empty
/// name/namespace/path, second colon) refuse. The
/// caller scan then decides existence, so a foreign
/// name matches only a foreign datapack row /
/// ingredient / output that actually exists and can
/// never resolve as the vanilla short name -- the
/// same membership semantics `ingredient_matches`
/// already had in the grid. (The name-only planners
/// above keep `planner_short_name`: dye/fuel
/// and friends are vanilla-only concepts with no
/// foreign table row to reach.)
fn canonical_item_name(name: &str) -> Option<String> {
    canonical_item_cow(name).map(|name| name.into_owned())
}

/// `canonical_item_name` without the allocation when
/// `name` is already canonical: a valid qualified
/// foreign name (qualification is the identity, see
/// `is_valid_qualified`), or `minecraft:<short>` where
/// `<short>` is a plain `[a-z0-9_]` item name with no
/// Bedrock alias, so `s(short)` is exactly `name`.
/// Every other spelling (bare, alias, padded/upper
/// case, charset-invalid) takes the owner paths above
/// verbatim, so normalisation/refusal semantics are
/// unchanged; the station, `cook_xp` and unlock
/// lookups read the borrowed form directly instead of
/// allocating a `String` per tick/pickup to hash it.
fn canonical_item_cow(name: &str)
    -> Option<std::borrow::Cow<'_, str>>
{
    if let Some(short) = planner_short_name(name) {
        if short.is_empty() {
            return None;
        }
        let already_canonical = name.starts_with("minecraft:")
            && bedrock_alias(short) == short
            && short.bytes().all(|b| matches!(b,
                b'a'..=b'z' | b'0'..=b'9' | b'_'));
        return Some(if already_canonical {
            std::borrow::Cow::Borrowed(name)
        } else {
            std::borrow::Cow::Owned(s(short))
        });
    }
    let (namespace, path) = name.split_once(':')?;
    if namespace.is_empty() || path.is_empty()
        || path.contains(':')
    {
        return None;
    }
    if is_valid_qualified(name) {
        return Some(std::borrow::Cow::Borrowed(name));
    }
    let exact =
        horizon_items::recipe_sources::qualified(name);
    (!exact.is_empty())
        .then_some(std::borrow::Cow::Owned(exact))
}
/// Dye item -> Horizon dye id (white 0 .. black 15): the
/// namespace check is this file's planner boundary, the
/// dye-item resolution itself (`{colour}_dye` plus the
/// bone meal / lapis / cocoa / ink sac source items) is
/// owned by `horizon_items::firework::horizon_dye_id_for_item`
/// -- no local alias match beside it.
pub fn dye_color_id(item: &str) -> Option<u32> {
    horizon_items::firework::horizon_dye_id_for_item(
        planner_short_name(item)?)
}
// Banner patterning has NO caller surface here: the
// former `banner_pattern_plan`/`BannerPatternPlan`
// planner was a dead duplicate (only this file's tests
// called it) of the single banner owner in
// `horizon_items::banner_layer`, and it had already
// drifted -- it re-spelled the ten pattern items and
// returned the item-name ids `field_masoned` /
// `bordure_indented` instead of the canonical
// `bricks` / `curly_border`, accepted any well-formed
// shape id (the full loom list was unmodelled), and
// knew neither the generic `banner_pattern`/`dye`
// metas nor the `silver_*`/`ominous_banner` forms.
// Production delegates to that owner: server
// `loom_output` judges the banner form + 6-layer cap
// (`bedrock_is_banner_item` /
// `bedrock_held_banner_pattern_entries`), the dye
// (`bedrock_dye_item_color`), the pattern item
// (`bedrock_pattern_item_pattern_meta`) and the free
// loom selection (`bedrock_pattern_requires_item` /
// `bedrock_loom_selected_pattern`); containers loom
// slots delegate likewise. Callers use those entries;
// do not re-add a banner planner to this file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MapPlan {
    /// Filled map + empty map -> clone (same map id/scale).
    Clone,
    /// Filled map + paper (cartography) -> zoom out one level.
    Zoom { new_scale: u8 },
    /// Filled map + glass pane (cartography) -> lock.
    Lock,
}
pub fn map_plan(map: &str, addition: &str, scale: u8, locked: bool)
    -> Option<MapPlan>
{
    if !matches!(planner_short_name(map)?,
                  "map" | "filled_map") {
        return None;
    }
    match planner_short_name(addition)? {
        "empty_map" => Some(MapPlan::Clone),
        "paper" if !locked && scale < 4 =>
            Some(MapPlan::Zoom { new_scale: scale + 1 }),
        "glass_pane" if !locked => Some(MapPlan::Lock),
        _ => None,
    }
}
/// Written book + writable books -> copies (generation +1, max
/// generation 2 copyable in vanilla: original/copy copyable,
/// copy-of-copy not).
pub fn book_copy_plan(book: &str, writable_count: i32,
                      generation: u32) -> Option<i32> {
    let short = planner_short_name(book)?;
    if short != "written_book" || writable_count <= 0
        || generation >= 2 {
        return None;
    }
    // One writable book per remaining grid cell: at most 8.
    Some(writable_count.min(8))
}
/// Tool/armor repair by combining two damaged items of the same
/// type in the grid. Vanilla rule (Java `RepairItemRecipe` /
/// Bedrock grid repair): remaining durabilities add, plus a
/// bonus of 5% of max durability (integer-truncated:
/// `max_durability / 20`), capped at max; enchantments are lost
/// in the grid, unlike the anvil. Returns remaining durability,
/// or `None` when either input is undamaged/invalid (vanilla
/// only combines two damaged items).
///
/// Honest arithmetic, deliberately NOT a Horizon call: checked
/// `crates/horizon-items` -- it has no repair-combine logic to
/// call (only `repair_cost` prior-work data and the
/// `repairable` component check). A previous version computed
/// the bonus as the bundle weight of `max_durability` injected
/// stones at max-stack 20 and the cap by reading back an
/// injected `minecraft:max_damage`; both just returned the
/// inputs, so the "Horizon wiring" was a tautology. If Horizon
/// grows a real repair recipe, delegate to it then.
/// Currently no production caller (tests only); kept as the
/// documented rule for the grid-repair integrator.
pub fn repair_combine_remaining(max_durability: i32,
                                remaining_a: i32,
                                remaining_b: i32) -> Option<i32> {
    if max_durability <= 0
        || remaining_a < 0 || remaining_b < 0
        || remaining_a >= max_durability
        || remaining_b >= max_durability {
        return None;
    }
    let bonus = max_durability / 20; // vanilla 5%, truncated
    // Saturating: remaining_* may each approach a huge
    // max_durability, and the plain sum would overflow i32
    // before the cap could clamp it.
    Some(remaining_a.saturating_add(remaining_b)
        .saturating_add(bonus).min(max_durability))
}
/// Tipped arrows: 8 arrows around a lingering potion -> 8 tipped
/// arrows (potion effect/duration is side-NBT for the server).
pub fn tipped_arrow_plan(arrows: i32, lingering_potions: i32)
    -> Option<i32>
{
    if arrows >= 8 && lingering_potions >= 1 { Some(8) } else { None }
}
/// Craftable suspicious-stew flowers (short names):
/// Horizon's `FLOWER_STEW_EFFECTS` rows that survive the
/// Bedrock 1.21.50 boundary owned by
/// `horizon_items::flowers::bedrock_stew_flower` (16 rows,
/// poppy included; post-1.21.50 `golden_dandelion` is the
/// one exclusion, torchflower/eyeblossoms are
/// effective-1.21.50 BDS overlay recipes with aux
/// 10/11/12). No local copy of that exclusion here.
fn stew_craft_flowers() -> impl Iterator<Item = &'static str> {
    horizon_items::flowers::FLOWER_STEW_EFFECTS
        .into_iter()
        .map(|(flower, _, _)| flower)
        .filter(|flower| {
            horizon_items::flowers::bedrock_stew_flower(flower)
                .is_some()
        })
        .map(|flower| short_name(flower))
}
/// The stew flower among `names`: first name carrying a
/// Horizon stew effect. The only flower-extraction
/// definition; `match_grid` (grid stacks) and
/// `plan_recipe_book_craft` (recipe inputs) both read
/// the flower -- and refuse the craft when there is
/// none -- through this, instead of each scanning with
/// its own predicate.
fn stew_flower_in<'a>(
    mut names: impl Iterator<Item = &'a str>,
) -> Option<&'a str> {
    names.find(|name| suspicious_stew_effect(name).is_some())
}

/// Suspicious stew flower -> (effect, duration ticks).
/// Live Horizon path: `horizon_items::flowers::stew_effect`
/// (FlowerBlock suspiciousStewEffects) supplies the effect
/// and duration, returned verbatim -- no Bedrock duration
/// override (saturation 7t, blindness 220t, as in
/// `horizon_items::flowers::FLOWER_STEW_EFFECTS`).
/// `golden_dandelion` is in Horizon's table but is not a
/// Bedrock 1.21.50 item, so it stays None here; generic
/// Bedrock `tulip` maps to the red-tulip entry (name
/// canonicalisation only, values unchanged). Production
/// callers in this file:
/// `match_grid` and `plan_recipe_book_craft` refuse a
/// stew whose flower resolves to None here, and the stew
/// recipe rows are generated from the same Horizon
/// table; items.rs eating reads the same Horizon
/// `flowers::stew_effect` values (no local table).
pub fn suspicious_stew_effect(flower: &str)
    -> Option<(&'static str, i32)>
{
    // The Bedrock-boundary mapping (bare/prefixed forms,
    // generic `tulip` fold, post-1.21.50 exclusion,
    // foreign-namespace refusal) is owned by
    // `flowers::bedrock_stew_effect` -- the same definition
    // stew eating (`src/items.rs`) resolves, so crafting
    // can no longer drift from it. Only the short effect
    // id this file's callers expect is derived here.
    let (effect, ticks) =
        horizon_items::flowers::bedrock_stew_effect(flower)?;
    let effect = effect.strip_prefix("minecraft:")
        .unwrap_or(effect);
    Some((effect, ticks))
}
/// Empty map, Bedrock split (wiki W43; wave-2 fix — this was the
/// Java form): 9 paper = map without player marker (Some(false)),
/// 8 paper + compass = locator map (Some(true)).
pub fn empty_map_plan(paper: i32, compasses: i32) -> Option<bool> {
    if paper >= 8 && compasses >= 1 {
        Some(true) // locator map
    } else if paper >= 9 {
        Some(false) // plain map, no marker
    } else {
        None
    }
}
/// Waxing copper with honeycomb: exactly the 36 unwaxed
/// forms the waxing recipes in build() model (9 forms x
/// 4 oxidation stages: block/cut/slab/stairs/chiseled/
/// grate/bulb/door/trapdoor). The old `contains("copper")`
/// test minted a `waxed_*` output for any copper-named
/// string (`copper_sword` -> `waxed_copper_sword`,
/// `my_copper_thing`, `copper_`), none of which exist in
/// the registry; ingot/raw/ore were excluded by hand but
/// every other invented name passed.
pub fn waxed_copper_variant(item: &str) -> Option<String> {
    let n = planner_short_name(item)?;
    const UNWAXED: &[&str] = &[
        "copper_block", "cut_copper", "cut_copper_slab",
        "cut_copper_stairs", "chiseled_copper",
        "copper_grate", "copper_bulb", "copper_door",
        "copper_trapdoor",
        "exposed_copper", "exposed_cut_copper",
        "exposed_cut_copper_slab",
        "exposed_cut_copper_stairs",
        "exposed_chiseled_copper", "exposed_copper_grate",
        "exposed_copper_bulb", "exposed_copper_door",
        "exposed_copper_trapdoor",
        "weathered_copper", "weathered_cut_copper",
        "weathered_cut_copper_slab",
        "weathered_cut_copper_stairs",
        "weathered_chiseled_copper",
        "weathered_copper_grate", "weathered_copper_bulb",
        "weathered_copper_door", "weathered_copper_trapdoor",
        "oxidized_copper", "oxidized_cut_copper",
        "oxidized_cut_copper_slab",
        "oxidized_cut_copper_stairs",
        "oxidized_chiseled_copper", "oxidized_copper_grate",
        "oxidized_copper_bulb", "oxidized_copper_door",
        "oxidized_copper_trapdoor",
    ];
    if UNWAXED.contains(&n) {
        // The block form drops `_block`: copper_block ->
        // waxed_copper (not waxed_copper_block), matching
        // the waxing recipes in build().
        Some(horizon_items::recipe_sources::qualified(
            &format!("waxed_{}",
                n.strip_suffix("_block").unwrap_or(n))))
    } else {
        None
    }
}
/// Leather dyeing: the five dyeable leather items
/// (helmet/chestplate/leggings/boots/horse armor, the
/// registry `leather_*` set) + 1..8 dyes. The server
/// blends dye colours into the item colour side-NBT.
/// The old `leather_` prefix admitted invented items
/// (`leather_sword`, bare `leather_`).
pub fn leather_dye_plan(item: &str, dyes: i32) -> Option<i32> {
    let n = planner_short_name(item)?;
    if matches!(n, "leather_helmet" | "leather_chestplate"
        | "leather_leggings" | "leather_boots"
        | "leather_horse_armor")
        && (1..=8).contains(&dyes) {
        Some(dyes)
    } else {
        None
    }
}

/// Fuel burn time in ticks (vanilla). 0 = not fuel. Single owner:
/// `horizon_items::item_data::cooking_fuel::bedrock_fuel` (the
/// Horizon `CookingFuel` burn-time table harmonised to Bedrock
/// names); this delegate only adapts its `Resolved` to the tick
/// count the furnace tick / fuel-slot / hopper gates consume. The
/// former local table here is deleted.
pub fn fuel_ticks(item: &str) -> u32 {
    horizon_items::item_data::cooking_fuel::bedrock_fuel(item)
        .map_or(0, |fuel| fuel.burn_time.max(0) as u32)
}

/// XP per smelted item (vanilla; furnace/blast/smoker/campfire share
/// the recipe XP, campfire grants none in Bedrock survival UI terms
/// but the recipe value is kept for the integrator).
pub fn cook_xp(output: &str) -> f32 {
    // Derived from the cook recipe rows themselves (the old
    // hand table drifted: charcoal 0.1 vs row 0.15, dried kelp
    // 0.35 vs row 0.1, glazed/cracked/lime/popped/resin rows
    // missing). XP is per-recipe in vanilla; where one output
    // has several rows the minimum is the value existing
    // callers expect — per-input XP stays on Recipe.xp.
    // No cook row for the output -> 0. A foreign
    // output keeps its namespace (`canonical_item_name`),
    // so `other:iron_ingot` reads 0 instead of resolving
    // as vanilla through `s()`, while a foreign datapack
    // cook output reads its own row's experience.
    let Some(output) = canonical_item_cow(output) else {
        return 0.0;
    };
    cook_xp_index().get(output.as_ref())
        .copied().unwrap_or(0.0)
}

/// Minimum cooking `experience` per output item, built
/// once from the Horizon records (live path, same
/// `record_output` result-item match `cook_xp` scanned
/// for): the old body walked all ~1.3k records and
/// allocated a `Stack` per record on every call, on
/// the furnace-XP path. Table order is preserved in
/// the build, so the per-output minimum (including
/// `f32::min` NaN handling) is identical to the scan.
fn cook_xp_index() -> &'static HashMap<String, f32> {
    static INDEX: OnceLock<HashMap<String, f32>> =
        OnceLock::new();
    INDEX.get_or_init(|| {
        let mut index: HashMap<String, f32> = HashMap::new();
        for record in horizon_recipes() {
            if let (Some(xp), Some(out)) =
                (record.experience, record_output(record))
            {
                index.entry(out.name)
                    .and_modify(|cur| *cur = cur.min(xp))
                    .or_insert(xp);
            }
        }
        index
    })
}

/// Remaining fuel ticks -> items that can still smelt (200t each,
/// blast/smoker 100t): integrator helper for furnace UI math.
pub fn fuel_smelt_capacity(fuel_ticks_left: u32, cook_ticks: u32) -> u32 {
    if cook_ticks == 0 { 0 } else { fuel_ticks_left / cook_ticks }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_071_fuel {
    use super::*;
    #[test]
    fn fuel_table_vanilla() {
        assert_eq!(fuel_ticks("minecraft:oak_slab"), 150);
        assert_eq!(fuel_ticks("minecraft:oak_door"), 200);
        assert_eq!(fuel_ticks("minecraft:oak_sign"), 200);
        assert_eq!(fuel_ticks("minecraft:oak_hanging_sign"), 800);
        assert_eq!(fuel_ticks("minecraft:oak_boat"), 1_200);
        assert_eq!(fuel_ticks("minecraft:white_wool"), 0);
        assert_eq!(fuel_ticks("minecraft:white_banner"), 0);
        assert_eq!(fuel_ticks("minecraft:stone_slab"), 0);
        assert_eq!(fuel_ticks("minecraft:iron_door"), 0);
        assert_eq!(fuel_ticks("minecraft:composter"), 300);
        assert_eq!(fuel_ticks("minecraft:crossbow"), 300);
        assert_eq!(fuel_ticks("minecraft:red_carpet"), 67);
        // plan-2007 §2.5: leaves and the smithing table are
        // not fuel; neighbouring wooden rows still burn.
        assert_eq!(fuel_ticks("minecraft:oak_leaves"), 0);
        assert_eq!(fuel_ticks("minecraft:cherry_leaves"), 0);
        assert_eq!(fuel_ticks("minecraft:mangrove_leaves"), 0);
        assert_eq!(fuel_ticks("minecraft:smithing_table"), 0);
        assert_eq!(fuel_ticks("minecraft:fletching_table"), 300);
        assert_eq!(fuel_ticks("minecraft:oak_sapling"), 100);
        assert_eq!(fuel_ticks("minecraft:azalea"), 100);
        assert_eq!(cook_xp("minecraft:iron_ingot"), 0.7);
        assert_eq!(fuel_smelt_capacity(1600, 200), 8);
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests {
    use super::*;
    fn grid9(items: &[Option<&str>]) -> Vec<Option<Stack>> {
        items.iter().map(|i| i.map(|n| Stack::new(&s(n), 1))).collect()
    }
    #[test]
    fn registry_size_and_kinds() {
        let all = recipes();
        assert!(all.len() > 900, "only {} recipes", all.len());
        for k in [RecipeKind::Shaped, RecipeKind::Shapeless, RecipeKind::Smelting,
                  RecipeKind::Blasting, RecipeKind::Smoking, RecipeKind::Campfire,
                  RecipeKind::Stonecutting, RecipeKind::Smithing] {
            assert!(!recipes_of(k).is_empty(), "no {k:?}");
        }
        // unique ids per kind+output+inputs (ids may repeat across wood variants by design)
        let mut seen = std::collections::HashSet::new();
        for r in all {
            assert!(r.output.count > 0 && !r.inputs.is_empty(), "{}", r.id);
            seen.insert(format!("{:?}|{}|{:?}", r.kind, r.output.name, r.inputs));
        }
        assert!(seen.len() > 800);
    }
    #[test]
    fn planks_sticks_table_pickaxe() {
        let g = grid9(&[Some("oak_log"), None, None, None, None, None, None, None, None]);
        let (_, out) = match_grid(&g).unwrap();
        assert_eq!((out.name.as_str(), out.count), ("minecraft:oak_planks", 4));
        let g = vec![Some(Stack::new("minecraft:oak_planks", 1)), None,
                     Some(Stack::new("minecraft:oak_planks", 1)), None];
        let (_, out) = match_grid(&g).unwrap();
        assert_eq!((out.name.as_str(), out.count), ("minecraft:stick", 4));
        let g = grid9(&[Some("diamond"), Some("diamond"), Some("diamond"),
                        None, Some("stick"), None, None, Some("stick"), None]);
        let (_, out) = match_grid(&g).unwrap();
        assert_eq!(out.name, "minecraft:diamond_pickaxe");
    }
    #[test]
    fn shaped_offset_and_mirror() {
        // axe mirrored, offset to the right column pair
        let g = grid9(&[None, Some("iron_ingot"), Some("iron_ingot"),
                        None, Some("stick"), Some("iron_ingot"),
                        None, Some("stick"), None]);
        let (_, out) = match_grid(&g).unwrap();
        assert_eq!(out.name, "minecraft:iron_axe");
    }
    #[test]
    fn shapeless_and_consume_remainder() {
        let mut g: Vec<Option<Stack>> = (0..9).map(|i| match i {
            0 | 1 | 2 => Some(Stack::new("minecraft:milk_bucket", 1)),
            3 | 5 => Some(Stack::new("minecraft:sugar", 1)),
            4 => Some(Stack::new("minecraft:egg", 1)),
            _ => Some(Stack::new("minecraft:wheat", 1)),
        }).collect();
        let (r, out) = match_grid(&g).unwrap();
        assert_eq!(out.name, "minecraft:cake");
        let rem = consume_grid(&mut g, r);
        assert_eq!(rem.len(), 3);
        assert!(g.iter().all(|c| c.is_none()));
    }
    #[test]
    fn no_match_cases() {
        assert!(match_grid(&grid9(&[None; 9])).is_none());
        let g = grid9(&[Some("diamond"), Some("dirt"), None, None, None, None, None, None, None]);
        assert!(match_grid(&g).is_none());
    }
    #[test]
    fn cooking_stonecut_smithing_fuel() {
        let r = cook_result(RecipeKind::Smelting, "raw_iron").unwrap();
        assert_eq!(r.output.name, "minecraft:iron_ingot");
        assert_eq!(r.cook_ticks, 200);
        assert_eq!(cook_result(RecipeKind::Blasting, "raw_iron").unwrap().cook_ticks, 100);
        assert!(cook_result(RecipeKind::Smoking, "raw_iron").is_none());
        assert_eq!(cook_result(RecipeKind::Campfire, "beef").unwrap().output.name,
                   "minecraft:cooked_beef");
        assert!(!stonecut_results("stone").is_empty());
        let r = smithing_result("netherite_upgrade_smithing_template",
            "diamond_sword", "netherite_ingot").unwrap();
        assert_eq!(r.output.name, "minecraft:netherite_sword");
        assert_eq!(fuel_ticks("minecraft:coal"), 1600);
        assert_eq!(fuel_ticks("minecraft:lava_bucket"), 20_000);
        assert_eq!(fuel_ticks("minecraft:oak_planks"), 300);
        assert_eq!(fuel_ticks("minecraft:stone"), 0);
        // Worker-3 fuel additions.
        assert_eq!(fuel_ticks("minecraft:ladder"), 300);
        assert_eq!(fuel_ticks("minecraft:wooden_pickaxe"), 200);
        assert_eq!(fuel_ticks("minecraft:bowl"), 100);
        assert_eq!(fuel_ticks("minecraft:red_carpet"), 67);
    }
    #[test]
    fn crafting_preview_times() {
        // 3 logs in one cell -> 3 crafts -> 12 planks.
        let mut g = grid9(&[Some("oak_log"), None, None, None, None,
                            None, None, None, None]);
        g[0].as_mut().unwrap().count = 3;
        let (_, total, times) = crafting_preview(&g).unwrap();
        assert_eq!((total.name.as_str(), total.count, times),
                   ("minecraft:oak_planks", 12, 3));
        // Shaped pickaxe: scarcest cell (2 sticks in one cell,
        // diamonds x1 each) caps at 1.
        let mut g = grid9(&[Some("diamond"), Some("diamond"),
            Some("diamond"), None, Some("stick"), None,
            None, Some("stick"), None]);
        g[4].as_mut().unwrap().count = 5;
        let (_, _, times) = crafting_preview(&g).unwrap();
        assert_eq!(times, 1);
        assert!(crafting_preview(&grid9(&[None; 9])).is_none());
    }
    #[test]
    fn recipe_book_plan_manual_and_auto() {
        // Pickaxe needs the 3x3 grid; 2x2 refuses.
        let pick = recipes().iter().find(|r|
            r.output.name == "minecraft:diamond_pickaxe"
            && r.kind == RecipeKind::Shaped).unwrap();
        assert_eq!(grid_size_needed(pick), Some(3));
        let avail = vec![
            ("minecraft:diamond".to_string(), 7),
            ("minecraft:stick".to_string(), 5)];
        assert_eq!(max_crafts(pick, &avail), 2);
        assert!(plan_recipe_book_craft(pick, 2, &avail, 1, false)
            .is_none());
        let manual = plan_recipe_book_craft(pick, 3, &avail, 1, false)
            .unwrap();
        assert_eq!(manual.crafts, 1);
        assert_eq!(manual.output.count, 1);
        assert_eq!(manual.grid_cells.len(), 9);
        assert_eq!(manual.grid_cells[0].as_deref(),
            Some("minecraft:diamond"));
        assert_eq!(manual.grid_cells[4].as_deref(),
            Some("minecraft:stick"));
        // Auto crafts as many as ingredients allow (2), not 64.
        let auto = plan_recipe_book_craft(pick, 3, &avail, 1, true)
            .unwrap();
        assert_eq!(auto.crafts, 2);
        assert_eq!(auto.output.count, 2);
        assert!(auto.consume.contains(
            &("minecraft:diamond".to_string(), 6)));
        // Planks fit 2x2; auto capped by output stack (64).
        let planks = recipes().iter().find(|r|
            r.output.name == "minecraft:oak_planks"
            && r.inputs.len() == 1).unwrap();
        assert_eq!(grid_size_needed(planks), Some(2));
        let logs = vec![("minecraft:oak_log".to_string(), 64)];
        let auto = plan_recipe_book_craft(planks, 2, &logs, 1, true)
            .unwrap();
        assert_eq!(auto.output.count, 64);
        assert_eq!(auto.crafts, 16);
        // Not enough ingredients -> None.
        assert!(plan_recipe_book_craft(planks, 2, &[], 1, false)
            .is_none());
        // Cake remainders: 3 buckets back.
        let cake = recipes().iter().find(|r|
            r.output.name == "minecraft:cake").unwrap();
        let avail = available_counts(&[
            Some(Stack::new("minecraft:milk_bucket", 3)),
            Some(Stack::new("minecraft:sugar", 2)),
            Some(Stack::new("minecraft:egg", 1)),
            Some(Stack::new("minecraft:wheat", 3)),
        ]);
        let plan = plan_recipe_book_craft(cake, 3, &avail, 1, false)
            .unwrap();
        assert_eq!(plan.remainders,
            vec![Stack::new("minecraft:bucket", 3)]);
    }
    #[test]
    fn special_recipe_plans() {
        // Banner patterning delegates to the banner_layer
        // owner (no local planner): form, pattern item
        // and dye resolve there, and the 6-layer cap is
        // judged on its canonical held entries.
        use horizon_items::banner_layer as bl;
        assert!(bl::bedrock_is_banner_item("minecraft:banner"));
        assert_eq!(bl::bedrock_pattern_item_pattern_meta(
            "minecraft:creeper_banner_pattern", 0),
            Some("creeper"));
        assert_eq!(bl::bedrock_dye_item_color(
            "minecraft:red_dye", 0), Some(14));
        assert_eq!(bl::bedrock_held_banner_pattern_entries(
            "minecraft:banner",
            &vec![("border".to_string(), 14); 6], None)
            .len(), 6);
        assert_eq!(map_plan("minecraft:filled_map",
            "minecraft:paper", 2, false),
            Some(MapPlan::Zoom { new_scale: 3 }));
        assert_eq!(map_plan("minecraft:filled_map",
            "minecraft:paper", 4, false), None);
        assert_eq!(map_plan("minecraft:filled_map",
            "minecraft:glass_pane", 0, false), Some(MapPlan::Lock));
        assert_eq!(book_copy_plan("minecraft:written_book", 3, 0),
            Some(3));
        assert_eq!(book_copy_plan("minecraft:written_book", 3, 2),
            None);
        assert_eq!(horizon_items::firework::flight_duration(1, 3), Some(3));
        assert_eq!(horizon_items::firework::flight_duration(1, 4), None);
    }

    #[test]
    fn systems_072_crafting() {
        // Barrel: mixed planks/slabs (vanilla tags), correct shape.
        let g = grid9(&[
            Some("spruce_planks"), Some("birch_slab"),
            Some("jungle_planks"), Some("acacia_planks"), None,
            Some("dark_oak_planks"), Some("mangrove_planks"),
            Some("cherry_slab"), Some("bamboo_planks")]);
        assert_eq!(match_grid(&g).unwrap().1.name, "minecraft:barrel");
        // Shield with mixed planks; stone pickaxe with deepslate/
        // blackstone; furnace from blackstone.
        let g = grid9(&[
            Some("spruce_planks"), Some("iron_ingot"),
            Some("birch_planks"), Some("jungle_planks"),
            Some("acacia_planks"), Some("dark_oak_planks"), None,
            Some("mangrove_planks"), None]);
        assert_eq!(match_grid(&g).unwrap().1.name, "minecraft:shield");
        let g = grid9(&[
            Some("cobbled_deepslate"), Some("blackstone"),
            Some("cobblestone"), None, Some("stick"), None, None,
            Some("stick"), None]);
        assert_eq!(match_grid(&g).unwrap().1.name,
            "minecraft:stone_pickaxe");
        let g = grid9(&[
            Some("blackstone"), Some("blackstone"),
            Some("blackstone"), Some("blackstone"), None,
            Some("blackstone"), Some("blackstone"),
            Some("blackstone"), Some("blackstone")]);
        assert_eq!(match_grid(&g).unwrap().1.name, "minecraft:furnace");
        // Non-craftable vanilla items have no grid recipe.
        assert!(!recipes().iter().any(|r|
            matches!(r.kind, RecipeKind::Shaped | RecipeKind::Shapeless)
            && matches!(r.output.name.as_str(),
                "minecraft:name_tag" | "minecraft:saddle")));
        // Firework rocket: paper + 2 gunpowder, no stick.
        let g = grid9(&[Some("paper"), Some("gunpowder"),
            Some("gunpowder"), None, None, None, None, None, None]);
        let (_, out) = match_grid(&g).unwrap();
        assert_eq!((out.name.as_str(), out.count),
            ("minecraft:firework_rocket", 3));
        // Smelting/blasting additions + XP consistency.
        assert_eq!(cook_result(RecipeKind::Smelting, "diamond_ore")
            .unwrap().output.name, "minecraft:diamond");
        assert_eq!(cook_result(RecipeKind::Blasting, "iron_sword")
            .unwrap().output.name, "minecraft:iron_nugget");
        assert_eq!(cook_result(RecipeKind::Smelting, "stripped_oak_wood")
            .unwrap().output.name, "minecraft:charcoal");
        assert_eq!(cook_xp("minecraft:gold_ingot"), 1.0);
        // Stonecutting walls exist.
        assert!(stonecut_results("cobblestone").iter()
            .any(|r| r.output.name == "minecraft:cobblestone_wall"));
        // Trim duplication base varies (dune = sandstone).
        let dune = recipes().iter().find(|r|
            r.id == "minecraft:dune_armor_trim_smithing_template_copy")
            .unwrap();
        assert!(dune.inputs.iter()
            .any(|(n, _)| n == "minecraft:sandstone"));
        // Recipe-book plan allocates actual mixed-tag ingredients.
        let shield = recipes().iter().find(|r|
            r.output.name == "minecraft:shield").unwrap();
        let avail = vec![
            ("minecraft:spruce_planks".to_string(), 6),
            ("minecraft:iron_ingot".to_string(), 1)];
        let plan = plan_recipe_book_craft(shield, 3, &avail, 1, false)
            .unwrap();
        assert!(plan.consume.contains(
            &("minecraft:spruce_planks".to_string(), 6)));
        assert!(plan.grid_cells.iter().flatten()
            .any(|n| n == "minecraft:spruce_planks"));
        // Special planners.
        assert_eq!(repair_combine_remaining(100, 40, 40), Some(85));
        assert_eq!(tipped_arrow_plan(8, 1), Some(8));
        assert_eq!(suspicious_stew_effect("minecraft:poppy"),
            Some(("night_vision", 100)));
        assert_eq!(waxed_copper_variant("minecraft:copper_bulb")
            .as_deref(), Some("minecraft:waxed_copper_bulb"));
        assert_eq!(leather_dye_plan("minecraft:leather_helmet", 2),
            Some(2));
    }
    #[test]
    fn stonecut_selection() {
        let first = stonecut_recipe("stone", 0).unwrap();
        assert_eq!(first.kind, RecipeKind::Stonecutting);
        assert!(stonecut_recipe("stone", 999).is_none());
    }
}

// ---------------------------------------------------------------------------
// 072-wave2-A: recipe unlock tracking (wiki W92, checklist #195)
// and smithing-template duplication (W45). Pure logic; packet /
// gamerule wiring in PARALLEL_NOTES "072-wave2-A".
// BH managed lane (crafting.rs only): doLimitedCrafting gate.
// ---------------------------------------------------------------------------
// SERVER STATUS (re-audited 2026-12-16, other lanes):
//   Done there: player grid previews go through
//   `match_grid_gated` with a per-viewer `CraftGate`;
//   acquisition unlocks call `unlock_for_ingredient_toast`
//   with live gamerules, mirror newly ids into legacy
//   `player.recipes`, and SEND the generic ToastRequest
//   (0xBA) from `toast.packet_args()`; `/recipe give|take`
//   applies to `player.recipe_unlocks` too. Do NOT gate
//   the crafter block, stations, or grid repair-combine.
//   PK_UNLOCKED_RECIPES SEND GAP (the vanilla mechanism,
//   NOT live): nothing sends UnlockedRecipes yet
//   (INITIALLY_UNLOCKED join sync / NEWLY_UNLOCKED
//   acquisition + `/recipe give` / REMOVE(_ALL) on take),
//   and CraftingData still writes unlock context `1`
//   (always unlocked, no ingredient list), so the client
//   believes every recipe is already unlocked. The
//   generic ToastRequest above is therefore NOT the
//   vanilla recipe-unlock toast/book sync and must not be
//   claimed as it. Exact patch plan: docs/RECIPE_TOAST.md
//   (CraftingData unlock-requirement ingredients shipped
//   together with the join sync, then send sites).
//   BH wave5 + this lane (crafting.rs only) supply the
//   complete send-ready contract the integrator consumes,
//   so no lane has to re-derive it: `UnlockedRecipesSync`
//   (kind wire types 0..=4 + canonical id list),
//   `UnlockedRecipesSync::packet()` /
//   `unlocked_recipes_packet(kind, ids)` -- the actual
//   0xC7 builder, exact bytes pinned in tests, None =
//   send nothing -- the `RecipeUnlocks::*_sync` verdicts
//   (acquisition / grant / give-* / take / take-* / join
//   initial), and `unlock_requirement_ingredients` (the
//   CraftingData descriptor list, None where the wire
//   has no unlock field). Integrator work remaining:
//   server send sites (forward `sync.packet()` verbatim)
//   and the CraftingData unlock field, shipped together.
//   Builder-ready is NOT live and nothing here is
//   phone-proven.
//   Gamerule toggles need no state migration: the gate is
//   built per craft, and `recipesunlock=false` makes
//   every recipe accessible without mutating the stored
//   set, so re-enabling it restores prior unlocks.
/// The three Bedrock recipe gamerules as one pure gate.
/// Vanilla defaults: `recipesunlock=true`,
/// `dolimitedcrafting=false`, `showrecipemessages=true` (the
/// last only controls the toast, see
/// `RecipeUnlocks::unlock_for_ingredient_gated`).
///
/// Truth table for a GRID recipe (shaped/shapeless):
/// - `recipes_unlock=false`: the whole recipe book is open and
///   accessible; limited crafting is irrelevant. Always allowed.
/// - `recipes_unlock=true, do_limited_crafting=false` (default):
///   lock state drives book/toast only. Always allowed.
/// - both true: allowed iff the recipe is in the player's
///   unlocked set — manual grid placement is blocked too, not
///   just the recipe-book click.
/// - `bypass=true`: always allowed (caller policy, e.g.
///   creative; not a gamerule).
/// Non-grid recipes (smelting/blasting/smoking/campfire/
/// stonecutting/smithing) are never gated: they have no
/// recipe-book entry and limited crafting is a crafting-grid
/// rule. This is a stated assumption, phone/BDS-unverified.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CraftGate {
    pub recipes_unlock: bool,
    pub do_limited_crafting: bool,
    pub bypass: bool,
}

impl Default for CraftGate {
    fn default() -> Self {
        Self {
            recipes_unlock: true,
            do_limited_crafting: false,
            bypass: false,
        }
    }
}

impl CraftGate {
    pub const fn new(
        recipes_unlock: bool,
        do_limited_crafting: bool,
        bypass: bool,
    ) -> Self {
        Self { recipes_unlock, do_limited_crafting, bypass }
    }
    /// True only when lock state can actually block a craft.
    pub fn is_active(&self) -> bool {
        self.recipes_unlock && self.do_limited_crafting && !self.bypass
    }
    pub fn allows(
        &self,
        unlocks: &RecipeUnlocks,
        recipe: &Recipe,
    ) -> bool {
        !self.is_active()
            || !is_grid_recipe(recipe)
            || unlocks.is_unlocked(&recipe.id)
    }
    /// Id form for command/book call sites. An unknown id is
    /// denied only while the gate is active (it cannot be
    /// crafted either way; inactive gate = no opinion).
    pub fn allows_id(
        &self,
        unlocks: &RecipeUnlocks,
        recipe_id: &str,
    ) -> bool {
        match recipe_by_id(recipe_id) {
            Some(recipe) => self.allows(unlocks, recipe),
            None => !self.is_active(),
        }
    }
}

/// `match_grid` + limited-crafting gate: a locked grid recipe
/// previews as no recipe. Player craft sites only — never the
/// crafter block (see SERVER HOOK above).
pub fn match_grid_gated(
    grid: &[Option<Stack>],
    unlocks: &RecipeUnlocks,
    gate: CraftGate,
) -> Option<(&'static Recipe, Stack)> {
    let (recipe, output) = match_grid(grid)?;
    gate.allows(unlocks, recipe).then_some((recipe, output))
}

/// `crafting_preview` + gate (shift-click repeat count in
/// `take_result_output`).
pub fn crafting_preview_gated(
    grid: &[Option<Stack>],
    unlocks: &RecipeUnlocks,
    gate: CraftGate,
) -> Option<(&'static Recipe, Stack, i32)> {
    let (recipe, total, times) = crafting_preview(grid)?;
    gate.allows(unlocks, recipe).then_some((recipe, total, times))
}

/// `plan_recipe_book_craft` + gate (recipe-book click/auto).
/// None covers both "locked" and the planner's own failures;
/// the server answers both with its existing failure entry.
pub fn plan_recipe_book_craft_gated(
    recipe: &Recipe,
    grid_size: usize,
    available: &[(String, i32)],
    requested: i32,
    auto: bool,
    unlocks: &RecipeUnlocks,
    gate: CraftGate,
) -> Option<CraftPlan> {
    if !gate.allows(unlocks, recipe) {
        return None;
    }
    plan_recipe_book_craft(recipe, grid_size, available, requested, auto)
}

/// Recipe-unlock toast payload, server-ready: everything
/// the server lane needs for one unlock batch, no further
/// lookup or canonicalisation there --
/// `packets::toast_request_packet(toast.packet_args().0,
/// toast.packet_args().1)` for the ToastRequest packet,
/// and `toast.recipe_ids` as the exact legacy
/// `player.recipes` mirror set (the same ids the
/// UnlockedRecipes NEWLY_UNLOCKED sync names -- see the
/// PK_UNLOCKED_RECIPES send gap at the SERVER STATUS
/// block: today only the generic ToastRequest 0xBA is
/// sent, which is not the vanilla recipe toast/book
/// sync; the 0xC7 builder exists, its send site does
/// not). Ids are
/// canonical (`minecraft:<id>`, the record's own id),
/// de-duplicated in first-seen order; unknown AND
/// ids with no table row (`other:stick`) are dropped via
/// `canonical_recipe_key`, so the payload can never mint
/// or toast a phantom unlock. One toast per batch, naming
/// the first unlocked output -- read live from its Horizon
/// record (grid/cooking result or typed-rule result) --
/// and counting the rest. An empty payload (`is_empty`)
/// means send nothing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UnlockToast {
    pub title: String,
    pub message: String,
    pub recipe_ids: Vec<String>,
}

/// Canonical recipe ids for a caller-supplied list:
/// bare/alias spellings resolve to the Horizon record's
/// own id; ids with no table row are dropped
/// (via `canonical_recipe_key`), duplicates collapse in
/// first-seen order. Single implementation behind
/// `UnlockToast` and `UnlockedRecipesSync`, so the toast,
/// the legacy mirror and the 0xC7 id list can never
/// disagree about which recipes a batch names.
fn canonical_recipe_ids(recipe_ids: &[String]) -> Vec<String> {
    // Hash-set dedup, first-seen order kept: the old
    // `ids.contains` scan was O(n^2) string compares,
    // paid on every full-table join/give-* sync and
    // again by `wire_ids` re-validating the same list
    // before `packet()`. Capacity is capped at the
    // table size so a corrupt huge id list cannot
    // force a matching allocation.
    let capacity = recipe_ids.len().min(horizon_recipes().len());
    let mut ids: Vec<String> = Vec::with_capacity(capacity);
    let mut seen: HashSet<&str> = HashSet::with_capacity(capacity);
    for id in recipe_ids {
        if let Some(record) = horizon_recipe_by_id(id.trim()) {
            if seen.insert(record.id.as_str()) {
                ids.push(record.id.clone());
            }
        }
    }
    ids
}

impl UnlockToast {
    pub fn for_recipes(recipe_ids: &[String]) -> Self {
        let ids = canonical_recipe_ids(recipe_ids);
        let first = ids.first()
            .and_then(|id| horizon_recipe_by_id(id))
            .and_then(record_output)
            .map(|out| short_name(&out.name).replace('_', " "))
            .unwrap_or_else(|| "recipe".to_string());
        let message = if ids.len() > 1 {
            format!("{first} (+{} more)", ids.len() - 1)
        } else {
            first
        };
        Self {
            title: "New recipe unlocked!".to_string(),
            message,
            recipe_ids: ids,
        }
    }
    /// True when nothing was unlocked: send no packet and
    /// mirror nothing.
    pub fn is_empty(&self) -> bool {
        self.recipe_ids.is_empty()
    }
    /// Exact `(title, message)` arguments for
    /// `packets::toast_request_packet`; None when empty, so
    /// the server cannot send a contentless toast by
    /// forgetting the emptiness check.
    pub fn packet_args(&self) -> Option<(&str, &str)> {
        (!self.is_empty())
            .then_some((self.title.as_str(), self.message.as_str()))
    }
}

/// UnlockedRecipes (0xC7) sync kind. Wire type values
/// are the p766 layout cited in docs/RECIPE_TOAST.md §2
/// (PocketMine BedrockProtocol `UnlockedRecipesPacket`:
/// lei32 type, varuint count, string ids). The builder
/// is `UnlockedRecipesSync::packet()` /
/// `unlocked_recipes_packet` below (this file); the
/// server lane only forwards those bytes. Building a
/// packet sends nothing and proves nothing on a phone.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UnlockedRecipesSyncKind {
    /// 0: authoritative empty set.
    Empty,
    /// 1: silent sync (join restore, silent acquisition,
    /// `/recipe give *`): book state, no toast expected.
    InitiallyUnlocked,
    /// 2: acquisition grant; the client-side reaction is
    /// the vanilla recipe-unlock toast (phone-unverified).
    NewlyUnlocked,
    /// 3: `/recipe take <id>` re-lock.
    Remove,
    /// 4: `/recipe take *` re-lock everything.
    RemoveAll,
}

impl UnlockedRecipesSyncKind {
    /// The lei32 type the builder writes first.
    pub fn wire_type(&self) -> i32 {
        match self {
            Self::Empty => 0,
            Self::InitiallyUnlocked => 1,
            Self::NewlyUnlocked => 2,
            Self::Remove => 3,
            Self::RemoveAll => 4,
        }
    }
    /// Inverse of `wire_type`; None outside 0..=4, so an
    /// integrator logging/decoding a kind can never
    /// invent a sixth sync meaning.
    pub fn from_wire_type(wire_type: i32) -> Option<Self> {
        Some(match wire_type {
            0 => Self::Empty,
            1 => Self::InitiallyUnlocked,
            2 => Self::NewlyUnlocked,
            3 => Self::Remove,
            4 => Self::RemoveAll,
            _ => return None,
        })
    }
    /// Kinds that must be sent even with zero ids: they
    /// state the authoritative set (join sync of a fresh
    /// player, take-*), so an empty list is the payload,
    /// not a reason to skip. Newly/Remove with no ids
    /// name no change and must not be sent.
    pub fn sends_when_empty(&self) -> bool {
        matches!(self, Self::Empty
            | Self::InitiallyUnlocked | Self::RemoveAll)
    }
}

/// One UnlockedRecipes (0xC7) sync verdict, send-ready:
/// kind + canonical recipe ids, nothing left to look up
/// or canonicalise in server.rs. Construct through the
/// named constructors or the `RecipeUnlocks::*_sync`
/// verdicts; ids are then always canonical
/// (`canonical_recipe_ids`), so an unknown id
/// can never reach the wire. Server contract
/// (docs/RECIPE_TOAST.md §5): when `packet()` is
/// Some(bytes), send exactly those bytes to that player
/// and nothing else; None = send nothing (0xC7 is not a
/// heavy packet, no HeavyGate interaction of its own).
/// Join `InitiallyUnlocked` rides in the same gated
/// batch immediately after CraftingData so it cannot
/// overtake the recipe table it refers to. The fields
/// stay pub for read access, so `packet()` re-validates
/// instead of trusting them: a hand-built literal with
/// alias/duplicate/unknown ids, ids on an
/// Empty/RemoveAll, or no ids on a Newly/Remove is
/// refused (None), never silently repaired or partially
/// sent -- repair is the free builder's job, below.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UnlockedRecipesSync {
    pub kind: UnlockedRecipesSyncKind,
    pub recipe_ids: Vec<String>,
}

impl UnlockedRecipesSync {
    fn of(kind: UnlockedRecipesSyncKind,
          recipe_ids: &[String]) -> Self {
        Self { kind, recipe_ids: canonical_recipe_ids(recipe_ids) }
    }
    /// Authoritative empty set (wire type 0, no ids).
    pub fn empty() -> Self {
        Self { kind: UnlockedRecipesSyncKind::Empty,
               recipe_ids: Vec::new() }
    }
    /// Silent sync of `recipe_ids` (join / silent grant).
    pub fn initially(recipe_ids: &[String]) -> Self {
        Self::of(UnlockedRecipesSyncKind::InitiallyUnlocked,
                 recipe_ids)
    }
    /// Acquisition grant of `recipe_ids`. With
    /// `show_recipe_messages=false` the same ids ride as
    /// a silent `InitiallyUnlocked` sync instead: book
    /// state stays correct, no toast is requested. That
    /// flip is the one-line change docs/RECIPE_TOAST.md
    /// §5a reserves if phone QA shows the client does
    /// not suppress the toast itself.
    pub fn newly(recipe_ids: &[String],
                 show_recipe_messages: bool) -> Self {
        let kind = if show_recipe_messages {
            UnlockedRecipesSyncKind::NewlyUnlocked
        } else {
            UnlockedRecipesSyncKind::InitiallyUnlocked
        };
        Self::of(kind, recipe_ids)
    }
    /// Re-lock `recipe_ids` (`/recipe take`).
    pub fn remove(recipe_ids: &[String]) -> Self {
        Self::of(UnlockedRecipesSyncKind::Remove, recipe_ids)
    }
    /// Re-lock everything (`/recipe take *`); ids empty
    /// by definition, still sent (authoritative).
    pub fn remove_all() -> Self {
        Self { kind: UnlockedRecipesSyncKind::RemoveAll,
               recipe_ids: Vec::new() }
    }
    /// The ids exactly as they may ride the wire, or
    /// None when this value is not a well-formed sync:
    /// Empty/RemoveAll must carry no ids, Newly/Remove
    /// must carry at least one, and every id must
    /// already be canonical, known and de-duplicated
    /// (the constructors guarantee all of it; a direct
    /// struct literal does not, hence the re-check).
    fn wire_ids(&self) -> Option<&[String]> {
        let ids_ok = match self.kind {
            UnlockedRecipesSyncKind::Empty
            | UnlockedRecipesSyncKind::RemoveAll => {
                self.recipe_ids.is_empty()
            }
            UnlockedRecipesSyncKind::InitiallyUnlocked => true,
            UnlockedRecipesSyncKind::NewlyUnlocked
            | UnlockedRecipesSyncKind::Remove => {
                !self.recipe_ids.is_empty()
            }
        };
        (ids_ok
            && canonical_recipe_ids(&self.recipe_ids)
                == self.recipe_ids)
            .then_some(self.recipe_ids.as_slice())
    }
    /// True when this verdict must reach the client:
    /// well-formed (see `wire_ids`) and either naming a
    /// change or an authoritative empty set. A malformed
    /// literal is never sendable as-is.
    pub fn should_send(&self) -> bool {
        self.wire_ids().is_some()
    }
    /// Exact `(wire_type, recipe_ids)` this sync encodes;
    /// None when it must not be sent, so the server
    /// cannot send a contentless Newly/Remove (or a
    /// malformed literal) by forgetting the check (same
    /// guard shape as `UnlockToast::packet_args`).
    /// Prefer `packet()`: the bytes need no second
    /// builder in another lane.
    pub fn packet_args(&self) -> Option<(i32, &[String])> {
        self.wire_ids().map(|ids| {
            (self.kind.wire_type(), ids)
        })
    }
    /// The complete UnlockedRecipes (0xC7) packet,
    /// send-ready: varuint header
    /// (`packets::PK_UNLOCKED_RECIPES`), lei32 kind,
    /// varuint32 id count, one varuint32-len UTF-8
    /// string per canonical recipe id (p766 layout,
    /// docs/RECIPE_TOAST.md §2; exact bytes pinned in
    /// tests). None = send nothing. This is the whole
    /// integrator contract: forward Some(bytes) to that
    /// one player verbatim -- no re-encoding, no extra
    /// framing (batch framing is the transport's, as
    /// for every other `*_packet` builder).
    pub fn packet(&self) -> Option<Vec<u8>> {
        let ids = self.wire_ids()?;
        let mut w = crate::codec::Writer::new();
        w.packet(crate::packets::PK_UNLOCKED_RECIPES);
        w.lei32(self.kind.wire_type());
        w.count32(ids.len());
        for id in ids {
            w.string(id);
        }
        Some(w.finish())
    }
}

/// Free-form UnlockedRecipes (0xC7) builder for callers
/// holding a kind + raw id list instead of a verdict:
/// ids are canonicalised exactly as the constructors do
/// (bare/alias spellings resolve, unknown and
/// ids with no table row drop, duplicates collapse in
/// first-seen order), then encoded by
/// `UnlockedRecipesSync::packet`. None = send nothing:
/// a Newly/Remove whose ids all drop, or any ids at
/// all handed to Empty/RemoveAll (those kinds state an
/// authoritative empty set; silently dropping named ids
/// would hide a caller bug). InitiallyUnlocked with no
/// surviving ids still sends -- the empty set is the
/// payload (fresh-player join sync).
pub fn unlocked_recipes_packet(
    kind: UnlockedRecipesSyncKind,
    recipe_ids: &[String],
) -> Option<Vec<u8>> {
    let sync = match kind {
        UnlockedRecipesSyncKind::Empty
        | UnlockedRecipesSyncKind::RemoveAll => {
            if !recipe_ids.is_empty() {
                return None;
            }
            if kind == UnlockedRecipesSyncKind::Empty {
                UnlockedRecipesSync::empty()
            } else {
                UnlockedRecipesSync::remove_all()
            }
        }
        UnlockedRecipesSyncKind::InitiallyUnlocked => {
            UnlockedRecipesSync::initially(recipe_ids)
        }
        UnlockedRecipesSyncKind::NewlyUnlocked => {
            UnlockedRecipesSync::of(kind, recipe_ids)
        }
        UnlockedRecipesSyncKind::Remove => {
            UnlockedRecipesSync::remove(recipe_ids)
        }
    };
    sync.packet()
}

/// CraftingData unlock-requirement ingredient list for
/// one recipe, BH wave5 contract for the packets lane
/// (docs/RECIPE_TOAST.md §4): `Some(names)` = write
/// `bool(false)` + varuint count + one recipe descriptor
/// per name (count 1), replacing today's `w.u8(1)`
/// always-unlocked; `None` = the wire recipe type has
/// no unlock field at all (furnace-family type 2 and
/// smithing-transform type 8), write nothing. Names are
/// the distinct representative inputs in table order --
/// the same names CraftingData already sends as the
/// recipe's descriptors, each a member of its Horizon
/// record ingredient's candidate set (asserted in
/// tests). Tag variants therefore unlock client-side
/// only via the representative, the same stated limit
/// as the server verdict; descriptor tags in packets.rs
/// are the fix if phone QA demands it. Ship together
/// with the join `InitiallyUnlocked` sync, never alone:
/// locked book entries with no initial set would hide
/// saved unlocks until first pickup.
pub fn unlock_requirement_ingredients(recipe: &Recipe)
    -> Option<Vec<String>>
{
    match recipe.kind {
        RecipeKind::Shaped | RecipeKind::Shapeless
        | RecipeKind::Stonecutting => {
            let mut names: Vec<String> = Vec::new();
            for (name, _) in &recipe.inputs {
                if !names.contains(name) {
                    names.push(name.clone());
                }
            }
            Some(names)
        }
        RecipeKind::Smelting | RecipeKind::Blasting
        | RecipeKind::Smoking | RecipeKind::Campfire
        | RecipeKind::Smithing => None,
    }
}

/// Accepted ingredient item -> recipe rows using it,
/// table order, built once. The old
/// `unlock_for_ingredient` walked the whole ~1.3k-row
/// table on every item pickup and allocated a
/// `record_ingredients` Vec per row just to test
/// membership; the pickup path now reads only the
/// candidate rows for the picked-up item. Keys are
/// every Horizon record ingredient's accepted items
/// (grid/cooking list and typed-rule slots, tag
/// members included), deduplicated per row -- the old
/// `any()` unlocked a row once even when several of
/// its slots accepted the same item (four plank cells,
/// overlapping tags) -- so candidate order and the
/// newly-unlocked list are identical to the scan.
fn unlock_ingredient_index()
    -> &'static HashMap<String, Vec<usize>>
{
    static INDEX: OnceLock<HashMap<String, Vec<usize>>> =
        OnceLock::new();
    INDEX.get_or_init(|| {
        let mut index: HashMap<String, Vec<usize>> =
            HashMap::new();
        for (i, record) in horizon_recipes().iter().enumerate()
        {
            let mut accepted: Vec<&str> =
                record_ingredients(record).into_iter()
                    .flat_map(|ing| ing.items.iter()
                        .map(|item| item.as_str()))
                    .collect();
            accepted.sort_unstable();
            accepted.dedup();
            for item in accepted {
                index.entry(item.to_owned())
                    .or_default().push(i);
            }
        }
        index
    })
}

/// Per-player unlocked-recipe set. Vanilla Bedrock: obtaining an
/// ingredient unlocks recipes (toast + recipe-book entry) when
/// `recipesunlock` is on; `showrecipemessages` controls the
/// toast; `dolimitedcrafting` (see `CraftGate`) is what makes
/// lock state block crafting. Knowledge book / `/recipe give`
/// unlock an explicit set. Ids are stored canonical
/// (`minecraft:<id>`, the recipe table's own form); unknown ids
/// are never stored. Limit: `unlock_for_ingredient` unlocks
/// every recipe using the item as an ingredient — vanilla uses
/// per-recipe unlock criteria from the recipe JSON, which this
/// table does not carry, so the unlocked set is an
/// approximation (superset where criteria are narrower).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RecipeUnlocks {
    /// Horizon's fastutil `ObjectOpenHashSet` (sole owner of the
    /// unlocked-id storage; no local `HashSet` duplicate).
    unlocked: horizon_world::object_open_set::ObjectOpenSet<String>,
}

impl RecipeUnlocks {
    pub fn new() -> Self {
        Self::default()
    }
    /// Canonicalising lookup: `stick`, `minecraft:stick` and
    /// Bedrock-alias forms (`oak_door` / `wooden_door`) all hit
    /// the stored canonical id, matching `recipe_by_id`.
    pub fn is_unlocked(&self, recipe_id: &str) -> bool {
        canonical_recipe_key(recipe_id)
            .map_or(false, |key| self.unlocked.contains(Some(&key)))
    }
    /// Limited-crafting verdict for one recipe (see `CraftGate`).
    pub fn can_craft(&self, gate: CraftGate, recipe: &Recipe) -> bool {
        gate.allows(self, recipe)
    }
    pub fn len(&self) -> usize {
        self.unlocked.len() as usize
    }
    pub fn is_empty(&self) -> bool {
        self.unlocked.is_empty()
    }
    /// Unlock one recipe; true when newly unlocked (send toast +
    /// unlock packet then, if gamerules allow). Unknown ids are
    /// rejected (false, nothing stored) so a bogus `/recipe give`
    /// or stale save cannot mint a phantom unlock.
    pub fn unlock(&mut self, recipe_id: &str) -> bool {
        match recipe_by_id(recipe_id.trim()) {
            Some(recipe) => self.unlock_known(&recipe.id),
            None => false,
        }
    }
    /// Unlock a recipe the caller has already resolved
    /// to a table row / Horizon record (`record.id`
    /// is `recipe.id`, and a table id re-resolves to
    /// itself via `canonical_recipe_key`'s exact-first
    /// rule). The batch paths below used to call
    /// `unlock` per row, paying a canonical-key
    /// allocation plus a `record_index` hash for an id
    /// already known to be in the table -- on every
    /// ingredient pickup candidate, every explicit
    /// grant, and all ~1.3k rows of `unlock_all`.
    /// Stored form is exactly `id`, as `unlock` stored
    /// the resolved row's id.
    fn unlock_known(&mut self, id: &str) -> bool {
        self.unlocked.add(Some(id.to_owned()))
    }
    /// Re-lock one recipe (`/recipe take`); true when it was
    /// unlocked. Under limited crafting this immediately blocks
    /// the recipe again — the server must apply it to this set,
    /// not only to the legacy `player.recipes` mirror.
    pub fn lock(&mut self, recipe_id: &str) -> bool {
        canonical_recipe_key(recipe_id)
            .map_or(false, |key| self.unlocked.remove(Some(&key)))
    }
    /// Re-lock everything (`/recipe take *`); returns how many
    /// were unlocked.
    pub fn clear(&mut self) -> usize {
        let n = self.unlocked.len() as usize;
        self.unlocked.clear();
        n
    }
    /// Ingredient pickup: unlock every grid/station recipe using
    /// `item` as an ingredient. Returns newly unlocked ids in
    /// recipe-table order (toast order). Candidates come
    /// from `unlock_ingredient_index`, built from the
    /// Horizon records: a recipe unlocks when any of its
    /// record ingredients (grid/cooking list or typed-rule
    /// slots) accepts the item, tag members included.
    pub fn unlock_for_ingredient(&mut self, item: &str) -> Vec<String> {
        // A foreign namespace never unlocks by short
        // name (same boundary as `ingredient_matches`):
        // `canonical_item_name` preserves it, so
        // `other:oak_planks` matches no vanilla
        // ingredient and a second colon
        // (`minecraft:other:oak_planks`) refuses --
        // `s()` alone took the last segment and
        // unlocked as vanilla. A foreign datapack
        // ingredient (`gem:ruby_ore`) unlocks its own
        // row; bare/Bedrock-alias spellings
        // canonicalise via `s` as before.
        let Some(item) =
            canonical_item_cow(item.trim()) else {
            return Vec::new();
        };
        // Candidate rows only, via
        // `unlock_ingredient_index` (table order, one
        // entry per row); already-unlocked rows are
        // skipped exactly as the whole-table scan did.
        let Some(candidates) =
            unlock_ingredient_index().get(item.as_ref())
        else {
            return Vec::new();
        };
        let mut newly = Vec::new();
        for &i in candidates {
            let (recipe, record) =
                (&recipes()[i], &horizon_recipes()[i]);
            if self.unlocked.contains(Some(&recipe.id)) {
                continue;
            }
            if self.unlock_known(&record.id) {
                newly.push(record.id.clone());
            }
        }
        newly
    }
    /// Gamerule-aware ingredient pickup: returns (newly unlocked
    /// ids, send-toast). `recipesunlock=false` unlocks nothing
    /// and never toasts — the book is already fully open and the
    /// stored set must stay untouched so re-enabling the rule
    /// restores prior unlocks. `showrecipemessages=false` still
    /// unlocks, silently.
    pub fn unlock_for_ingredient_gated(
        &mut self,
        item: &str,
        recipes_unlock: bool,
        show_recipe_messages: bool,
    ) -> (Vec<String>, bool) {
        let (newly, toast) = self.unlock_for_ingredient_toast(
            item, recipes_unlock, show_recipe_messages);
        (newly, toast.is_some())
    }
    /// Same gated pickup, returning the server-ready toast
    /// payload itself (None = send nothing: rule off,
    /// messages off, or nothing newly unlocked). Server
    /// contract: mirror `newly` into `player.recipes`, and
    /// when `toast.packet_args()` is Some((title, message))
    /// send `packets::toast_request_packet(title, message)`
    /// to that player only (done server-side today). That
    /// generic toast is not vanilla's UnlockedRecipes
    /// (0xC7) sync -- the PK_UNLOCKED_RECIPES gap above.
    pub fn unlock_for_ingredient_toast(
        &mut self,
        item: &str,
        recipes_unlock: bool,
        show_recipe_messages: bool,
    ) -> (Vec<String>, Option<UnlockToast>) {
        if !recipes_unlock {
            return (Vec::new(), None);
        }
        let newly = self.unlock_for_ingredient(item);
        let toast = if show_recipe_messages && !newly.is_empty() {
            Some(UnlockToast::for_recipes(&newly))
        } else {
            None
        };
        (newly, toast)
    }
    /// Knowledge book / command grant of an explicit id list.
    pub fn unlock_many<'a>(
        &mut self,
        ids: impl Iterator<Item = &'a str>,
    ) -> Vec<String> {
        let mut newly = Vec::new();
        for id in ids {
            // Return the canonical id, not the caller's spelling,
            // so mirrors/toasts key on the stored form.
            if let Some(recipe) = recipe_by_id(id.trim()) {
                if self.unlock_known(&recipe.id) {
                    newly.push(recipe.id.clone());
                }
            }
        }
        newly
    }
    /// Explicit grant (knowledge book / `/recipe give`)
    /// returning the server-ready toast payload alongside
    /// the newly unlocked ids: None payload = send nothing
    /// (`show_recipe_messages` off, or nothing new). Same
    /// contract as `unlock_for_ingredient_toast`, so the
    /// server handles every acquisition path identically:
    /// mirror `newly` (== `toast.recipe_ids` when present),
    /// send `toast.packet_args()` if Some.
    pub fn unlock_many_toast<'a>(
        &mut self,
        ids: impl Iterator<Item = &'a str>,
        show_recipe_messages: bool,
    ) -> (Vec<String>, Option<UnlockToast>) {
        let newly = self.unlock_many(ids);
        let toast = if show_recipe_messages && !newly.is_empty() {
            Some(UnlockToast::for_recipes(&newly))
        } else {
            None
        };
        (newly, toast)
    }
    pub fn unlock_all(&mut self) -> usize {
        // Ids from the Horizon records (live), not the rows.
        let mut n = 0;
        for record in horizon_recipes() {
            if self.unlock_known(&record.id) {
                n += 1;
            }
        }
        n
    }
    // -- UnlockedRecipes (0xC7) sync verdicts, BH wave5 --
    // Each returns the exact `UnlockedRecipesSync` whose
    // `packet()` bytes the integrator forwards verbatim
    // (None sync / None packet = send nothing); the
    // builder is done, the server send site is not, so
    // none of this is live yet. The bool/toast verdicts
    // above stay for today's ToastRequest path.

    /// Join sync: the full stored set as a silent
    /// `InitiallyUnlocked`, sorted (`serialize` order).
    /// Send even when empty -- a fresh player's empty
    /// set is authoritative -- in the same HeavyGate
    /// batch immediately after CraftingData.
    pub fn initial_sync(&self) -> UnlockedRecipesSync {
        let ids: Vec<String> = self.serialize().lines()
            .map(str::to_string).collect();
        UnlockedRecipesSync::initially(&ids)
    }
    /// Acquisition verdict for the 0xC7 path:
    /// `recipesunlock=false` unlocks nothing, touches no
    /// state and yields no sync (the book is open by
    /// gamerule); otherwise newly ids plus a Newly sync,
    /// or a silent Initially sync of just those ids when
    /// `showrecipemessages=false`. None sync = nothing
    /// newly unlocked, send nothing.
    pub fn unlock_for_ingredient_sync(
        &mut self,
        item: &str,
        recipes_unlock: bool,
        show_recipe_messages: bool,
    ) -> (Vec<String>, Option<UnlockedRecipesSync>) {
        if !recipes_unlock {
            return (Vec::new(), None);
        }
        let newly = self.unlock_for_ingredient(item);
        let sync = (!newly.is_empty()).then(|| {
            UnlockedRecipesSync::newly(
                &newly, show_recipe_messages)
        });
        (newly, sync)
    }
    /// Explicit grant (`/recipe give <id>`, knowledge
    /// book) verdict for the 0xC7 path; same shape as
    /// `unlock_for_ingredient_sync`. Unknown ids
    /// grant and sync nothing.
    pub fn unlock_many_sync<'a>(
        &mut self,
        ids: impl Iterator<Item = &'a str>,
        show_recipe_messages: bool,
    ) -> (Vec<String>, Option<UnlockedRecipesSync>) {
        let newly = self.unlock_many(ids);
        let sync = (!newly.is_empty()).then(|| {
            UnlockedRecipesSync::newly(
                &newly, show_recipe_messages)
        });
        (newly, sync)
    }
    /// `/recipe give *`: unlock everything, then sync
    /// the FULL set silently (`InitiallyUnlocked`) --
    /// a Newly toast per recipe would flood, and the
    /// count-only `unlock_all` cannot name the batch.
    /// Returns (newly count, sync to send).
    pub fn unlock_all_sync(
        &mut self,
    ) -> (usize, UnlockedRecipesSync) {
        let newly = self.unlock_all();
        (newly, self.initial_sync())
    }
    /// `/recipe take <id>`: re-lock one recipe and yield
    /// its Remove sync (canonical id, alias spellings
    /// resolved); None when it was not unlocked or the
    /// id is unknown -- send nothing then, and
    /// the stored set is untouched either way it fails.
    pub fn lock_sync(
        &mut self,
        recipe_id: &str,
    ) -> Option<UnlockedRecipesSync> {
        let recipe = recipe_by_id(recipe_id.trim())?;
        if !self.lock(&recipe.id) {
            return None;
        }
        Some(UnlockedRecipesSync::remove(
            std::slice::from_ref(&recipe.id)))
    }
    /// `/recipe take *`: re-lock everything and yield
    /// the RemoveAll sync. Sent even when the set was
    /// already empty (authoritative), count says how
    /// many were actually unlocked.
    pub fn clear_sync(
        &mut self,
    ) -> (usize, UnlockedRecipesSync) {
        (self.clear(), UnlockedRecipesSync::remove_all())
    }
    /// Recipe-book filter: unlocked AND currently craftable from
    /// `available` counts (the book's craftable toggle). Book
    /// visibility only — craft permission is `CraftGate`; with
    /// `recipesunlock=false` the book shows every grid recipe,
    /// so the server must not use this filter then.
    pub fn craftable_unlocked(
        &self,
        available: &[(String, i32)],
    ) -> Vec<&'static Recipe> {
        // Whole-table scan on the recipe-book path:
        // read the parallel Horizon record directly
        // instead of re-resolving it per row. The old
        // body paid three canonical-id allocations +
        // index hashes per recipe (`is_unlocked`,
        // `is_grid_recipe`, and `max_crafts`' matrix
        // record lookup) plus a rebuilt positive-entry
        // index per row. Stored unlock ids are the
        // table ids verbatim (`unlock` stores
        // `recipe.id`), the record kind is the same
        // verdict `is_grid_recipe` reads for a table
        // row, and the positive index is built once,
        // so the verdict list is unchanged (pinned
        // against the old definition in tests).
        let positive = positive_entries(available);
        if positive.is_empty() || self.unlocked.is_empty() {
            return Vec::new();
        }
        recipe_records()
            .filter(|(recipe, record)| {
                matches!(record.kind.as_str(),
                    "minecraft:crafting_shaped"
                    | "minecraft:crafting_shapeless")
                    && self.unlocked
                        .contains(Some(&recipe.id))
                    && max_crafts_with_record(
                        recipe, Some(record),
                        available, &positive) > 0
            })
            .map(|(recipe, _)| recipe)
            .collect()
    }
    /// Persistence: sorted ids, one per line.
    pub fn serialize(&self) -> String {
        let mut ids: Vec<&String> = self.unlocked.values().flatten().collect();
        ids.sort();
        ids.into_iter()
            .map(|s| s.as_str())
            .collect::<Vec<_>>()
            .join("\n")
    }
    /// Inverse of `serialize`. Unknown/stale ids are dropped and
    /// un-namespaced/alias spellings canonicalised (via
    /// `unlock`), duplicates collapse — a save from another
    /// version can never resurrect a phantom unlock.
    pub fn deserialize(text: &str) -> Self {
        let mut out = Self::new();
        for line in text.lines() {
            let id = line.trim();
            if !id.is_empty() {
                let _ = out.unlock(id);
            }
        }
        out
    }
}

/// Smithing-template duplication (W45): template + 7 diamonds +
/// the template's base block -> 2 templates. Returns the required
/// base block for a template, if it is duplicable.
pub fn template_duplication_base(template: &str) -> Option<&'static str> {
    // Sole owner: horizon_items::item_data (trim patterns and
    // the netherite upgrade template alike).
    horizon_items::item_data::
        bedrock_smithing_template_duplication_base(template)
}

pub const TEMPLATE_DUPLICATION_DIAMONDS: i32 = 7;

#[cfg(all(test, feature = "core-tests"))]
mod tests_072_wave2_crafting {
    use super::*;

    #[test]
    fn recipe_unlock_flow() {
        let mut u = RecipeUnlocks::new();
        assert!(u.is_empty());
        // Picking up oak planks unlocks plank-using recipes once.
        let first = u.unlock_for_ingredient("minecraft:oak_planks");
        assert!(!first.is_empty());
        assert!(u.unlock_for_ingredient("minecraft:oak_planks")
            .is_empty());
        // Any-planks tag: spruce planks unlock the same family set
        // (already unlocked here, so nothing new for shared ids).
        let spruce = u.unlock_for_ingredient("minecraft:spruce_planks");
        assert!(spruce.iter().all(|id| u.is_unlocked(id)));
        // Knowledge-book grant ignores unknown ids.
        let some_id = recipes()[0].id.clone();
        let mut u2 = RecipeUnlocks::new();
        let granted = u2.unlock_many(
            [some_id.as_str(), "minecraft:no_such_recipe"].into_iter(),
        );
        assert_eq!(granted, vec![some_id]);
        // Serialize round-trip.
        let back = RecipeUnlocks::deserialize(&u.serialize());
        assert_eq!(back.len(), u.len());
        // Craftable filter needs both unlock and ingredients.
        let avail = vec![("minecraft:oak_planks".to_string(), 64)];
        let craftable = u.craftable_unlocked(&avail);
        assert!(!craftable.is_empty());
        assert!(craftable
            .iter()
            .all(|r| u.is_unlocked(&r.id) && is_grid_recipe(r)));
    }

    #[test]
    fn map_split_and_template_duplication() {
        assert_eq!(empty_map_plan(9, 0), Some(false));
        assert_eq!(empty_map_plan(8, 1), Some(true));
        assert_eq!(empty_map_plan(8, 0), None);
        assert_eq!(
            template_duplication_base(
                "minecraft:netherite_upgrade_smithing_template"
            ),
            Some("minecraft:netherrack")
        );
        assert_eq!(
            template_duplication_base(
                "minecraft:flow_armor_trim_smithing_template"
            ),
            Some("minecraft:breeze_rod")
        );
        assert_eq!(template_duplication_base("minecraft:stick"), None);
        assert_eq!(TEMPLATE_DUPLICATION_DIAMONDS, 7);
        assert_eq!(
            suspicious_stew_effect("minecraft:open_eyeblossom"),
            Some(("blindness", 220))
        );
        // Generic Bedrock tulip (drift vs items.rs, fixed).
        assert_eq!(
            suspicious_stew_effect("minecraft:tulip"),
            Some(("weakness", 140))
        );
        assert_eq!(suspicious_stew_effect("minecraft:rose"), None);
    }
}

// BH managed lane: doLimitedCrafting gate regression tests.
#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_crafting_limited_gate {
    use super::*;

    fn stick_grid() -> Vec<Option<Stack>> {
        vec![
            Some(Stack::new("minecraft:oak_planks", 3)),
            None,
            Some(Stack::new("minecraft:oak_planks", 3)),
            None,
        ]
    }

    #[test]
    fn gate_truth_table_grid_recipe() {
        let stick = recipe_by_id("minecraft:stick").unwrap();
        assert!(is_grid_recipe(stick));
        let locked = RecipeUnlocks::new();
        let mut unlocked = RecipeUnlocks::new();
        assert!(unlocked.unlock("minecraft:stick"));
        // (recipes_unlock, do_limited, bypass, locked allowed?)
        for (ru, dl, bypass, locked_ok) in [
            (true, false, false, true),  // vanilla default
            (true, true, false, false),  // limited crafting on
            (false, true, false, true),  // book fully open wins
            (false, false, false, true),
            (true, true, true, true),    // caller bypass (creative)
            (false, true, true, true),
        ] {
            let gate = CraftGate::new(ru, dl, bypass);
            assert_eq!(gate.is_active(), ru && dl && !bypass);
            assert_eq!(
                gate.allows(&locked, stick), locked_ok,
                "ru={ru} dl={dl} bypass={bypass} locked");
            assert!(gate.allows(&unlocked, stick),
                "unlocked always allowed ru={ru} dl={dl}");
            assert_eq!(locked.can_craft(gate, stick), locked_ok);
            assert_eq!(
                gate.allows_id(&locked, "stick"), locked_ok);
        }
        assert_eq!(CraftGate::default(),
            CraftGate::new(true, false, false));
        // Unknown id: denied only while the gate is active.
        let active = CraftGate::new(true, true, false);
        assert!(!active.allows_id(&locked, "minecraft:no_such"));
        assert!(CraftGate::default()
            .allows_id(&locked, "minecraft:no_such"));
    }

    #[test]
    fn gate_never_blocks_station_recipes() {
        let locked = RecipeUnlocks::new();
        let active = CraftGate::new(true, true, false);
        for kind in [
            RecipeKind::Smelting, RecipeKind::Blasting,
            RecipeKind::Smoking, RecipeKind::Campfire,
            RecipeKind::Stonecutting, RecipeKind::Smithing,
        ] {
            let recipe = recipes().iter()
                .find(|r| r.kind == kind)
                .unwrap_or_else(|| panic!("no {kind:?} recipe"));
            assert!(!is_grid_recipe(recipe));
            assert!(active.allows(&locked, recipe),
                "{kind:?} must not be limited-crafting gated");
        }
    }

    #[test]
    fn gated_grid_preview_and_recipe_book() {
        let grid = stick_grid();
        // Ungated sanity: the grid really matches stick x4.
        let (recipe, out) = match_grid(&grid).unwrap();
        assert_eq!(recipe.id, "minecraft:stick");
        assert_eq!(out.count, 4);
        let active = CraftGate::new(true, true, false);
        let mut unlocks = RecipeUnlocks::new();
        // Locked + limited: preview, repeat count and book plan
        // all read as "no recipe" (nothing to take/consume).
        assert!(match_grid_gated(&grid, &unlocks, active).is_none());
        assert!(crafting_preview_gated(&grid, &unlocks, active)
            .is_none());
        let avail = vec![("minecraft:oak_planks".to_string(), 4)];
        assert!(plan_recipe_book_craft_gated(
            recipe, 2, &avail, 1, false, &unlocks, active).is_none());
        assert!(plan_recipe_book_craft_gated(
            recipe, 2, &avail, 1, true, &unlocks, active).is_none());
        // Same lock, limited off / book open / bypass: allowed.
        for gate in [
            CraftGate::default(),
            CraftGate::new(false, true, false),
            CraftGate::new(true, true, true),
        ] {
            assert!(match_grid_gated(&grid, &unlocks, gate).is_some());
            assert!(plan_recipe_book_craft_gated(
                recipe, 2, &avail, 1, false, &unlocks, gate)
                .is_some());
        }
        // Unlocking (ingredient pickup path) opens the gate;
        // re-locking (/recipe take) closes it again.
        let (newly, toast) = unlocks.unlock_for_ingredient_gated(
            "minecraft:oak_planks", true, true);
        assert!(toast && newly.iter().any(|id| id == "minecraft:stick"));
        let (_, _, times) =
            crafting_preview_gated(&grid, &unlocks, active).unwrap();
        assert_eq!(times, 3);
        assert!(unlocks.lock("stick"));
        assert!(!unlocks.lock("stick"));
        assert!(match_grid_gated(&grid, &unlocks, active).is_none());
    }

    #[test]
    fn unlock_canonicalisation_and_unknown_ids() {
        let mut u = RecipeUnlocks::new();
        assert!(u.unlock("stick"));
        assert!(!u.unlock("minecraft:stick")); // already unlocked
        assert!(u.is_unlocked("stick"));
        assert!(u.is_unlocked(" minecraft:stick "));
        // Bedrock-alias recipe id: stored canonical, every
        // spelling hits it.
        assert!(u.unlock("oak_door"));
        assert!(u.is_unlocked("minecraft:wooden_door"));
        assert!(u.is_unlocked("wooden_door"));
        // Unknown ids never stored.
        assert!(!u.unlock("minecraft:no_such_recipe"));
        assert!(!u.is_unlocked("minecraft:no_such_recipe"));
        assert_eq!(u.len(), 2);
        // unlock_many returns canonical ids, skips unknown.
        let mut u2 = RecipeUnlocks::new();
        assert_eq!(
            u2.unlock_many(
                ["stick", "minecraft:no_such_recipe"].into_iter()),
            vec!["minecraft:stick".to_string()]);
        // Deserialize: canonicalises, dedups, drops stale ids.
        let back = RecipeUnlocks::deserialize(
            "stick\nminecraft:stick\nminecraft:gone_recipe\n\n");
        assert_eq!(back.len(), 1);
        assert!(back.is_unlocked("minecraft:stick"));
        // clear (/recipe take *) reports and empties.
        assert_eq!(u.clear(), 2);
        assert!(u.is_empty());
        assert_eq!(u.clear(), 0);
    }

    #[test]
    fn ingredient_unlock_gamerules() {
        // recipesunlock=false: nothing unlocks, no toast, and the
        // stored set is untouched for when the rule flips back.
        let mut u = RecipeUnlocks::new();
        let (newly, toast) = u.unlock_for_ingredient_gated(
            "minecraft:oak_planks", false, true);
        assert!(newly.is_empty() && !toast && u.is_empty());
        // showrecipemessages=false: unlocks silently.
        let (newly, toast) = u.unlock_for_ingredient_gated(
            "minecraft:oak_planks", true, false);
        assert!(!newly.is_empty() && !toast);
        // Repeat pickup: nothing new, no toast even if shown.
        let (newly, toast) = u.unlock_for_ingredient_gated(
            "minecraft:oak_planks", true, true);
        assert!(newly.is_empty() && !toast);
        // Toggling recipesunlock off/on around a limited gate:
        // set preserved, gate verdict follows the rule alone.
        let stick = recipe_by_id("minecraft:stick").unwrap();
        assert!(u.can_craft(CraftGate::new(true, true, false), stick));
        let mut fresh = RecipeUnlocks::new();
        fresh.unlock_for_ingredient_gated(
            "minecraft:oak_planks", false, true);
        assert!(!fresh.can_craft(
            CraftGate::new(true, true, false), stick));
        assert!(fresh.can_craft(
            CraftGate::new(false, true, false), stick));
    }
}

// ---------------------------------------------------------------------------
// BH-lane15: CraftingData packet-safety + missing-recipe regression tests.
// packets::recipe_encodable silently *skips* a recipe whose names do not
// resolve in the Bedrock item registry or whose shape does not fit the
// grid; these tests make that skip count provably zero from the
// crafting side, so no recipe can vanish or break the packet.
// ---------------------------------------------------------------------------
#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_lane15 {
    use super::*;

    #[test]
    fn every_recipe_is_packet_encodable() {
        let table = include_str!("../data/item_table.txt");
        let mut ids: HashMap<&str, i32> = HashMap::new();
        for line in table.lines() {
            let mut parts = line.split(',');
            if let (Some(name), Some(id)) = (parts.next(), parts.next()) {
                ids.insert(name, id.parse().unwrap_or(0));
            }
        }
        let mut seen_ids = std::collections::HashSet::new();
        let mut seen_exact = std::collections::HashSet::new();
        for r in recipes() {
            assert!(seen_ids.insert(&r.id), "duplicate recipe id {}", r.id);
            assert!((1..=64).contains(&r.output.count), "{}", r.id);
            assert!(!r.inputs.is_empty(), "{}", r.id);
            // No identity conversion (alias-masking artefact).
            assert!(
                !(r.inputs.len() == 1
                    && r.inputs[0].0 == r.output.name
                    && r.inputs[0].1 == r.output.count),
                "identity recipe {}", r.id
            );
            let key = format!("{:?}|{:?}|{:?}|{}|{}|{}",
                r.kind, r.inputs, r.pattern,
                r.output.name, r.output.count, r.output.meta);
            assert!(seen_exact.insert(key), "exact duplicate {}", r.id);
            let mut names = vec![r.output.name.as_str()];
            names.extend(r.inputs.iter().map(|(n, _)| n.as_str()));
            match r.kind {
                RecipeKind::Shaped => {
                    let (w, h, cells) = r.pattern.as_ref()
                        .unwrap_or_else(|| panic!("shaped without pattern {}", r.id));
                    assert!((1..=3).contains(w) && (1..=3).contains(h), "{}", r.id);
                    assert_eq!(cells.len(), w * h, "{}", r.id);
                    assert!(cells.iter().any(|c| c.is_some()), "{}", r.id);
                    names.extend(cells.iter().flatten().map(|n| n.as_str()));
                }
                RecipeKind::Shapeless => {
                    let cells: i32 = r.inputs.iter().map(|(_, c)| *c).sum();
                    assert!((1..=9).contains(&cells), "{} cells={cells}", r.id);
                    assert!(r.inputs.iter().all(|(_, c)| *c > 0), "{}", r.id);
                }
                RecipeKind::Smithing => assert_eq!(r.inputs.len(), 3, "{}", r.id),
                _ => assert_eq!(r.inputs.len(), 1, "{}", r.id),
            }
            for name in names {
                match ids.get(name) {
                    Some(id) if *id != 0 => {}
                    _ => panic!("recipe {} names unregistered item {name}", r.id),
                }
            }
        }
        assert!(recipes().len() > 1_250, "only {} recipes", recipes().len());
    }

    #[test]
    fn station_recipes_are_unambiguous_on_the_wire() {
        // CraftingData station entries are keyed by kind +
        // inputs + output; a pair differing only in count
        // (copper_block -> chiseled_copper at 1 and 4) is
        // two ambiguous entries sharing one base id.
        let mut seen = std::collections::HashSet::new();
        for r in recipes() {
            if matches!(r.kind,
                RecipeKind::Shaped | RecipeKind::Shapeless) {
                continue;
            }
            let key = format!("{:?}|{:?}|{}|{}",
                r.kind, r.inputs, r.output.name, r.output.meta);
            assert!(seen.insert(key),
                "ambiguous station recipe {}", r.id);
        }
        // Vanilla: 1 copper block -> 4 chiseled copper,
        // exactly one such stonecutting row.
        let chiseled: Vec<&Recipe> =
            stonecut_results("minecraft:copper_block").into_iter()
                .filter(|r|
                    r.output.name == "minecraft:chiseled_copper")
                .collect();
        assert_eq!(chiseled.len(), 1);
        assert_eq!(chiseled[0].output.count, 4);
    }

    #[test]
    fn lane15_missing_and_fake_recipes() {
        let grid = |items: &[Option<&str>]| -> Vec<Option<Stack>> {
            items.iter().map(|i| i.map(|n| Stack::new(&s(n), 1))).collect()
        };
        // Bundle: shapeless string + leather (2x2 inventory grid).
        let g = grid(&[Some("string"), Some("leather"), None, None]);
        assert_eq!(match_grid(&g).unwrap().1.name, "minecraft:bundle");
        // Wolf armour + leather horse armour shapes.
        let g = grid(&[Some("armadillo_scute"), None, None,
            Some("armadillo_scute"), Some("armadillo_scute"),
            Some("armadillo_scute"), Some("armadillo_scute"), None,
            Some("armadillo_scute")]);
        assert_eq!(match_grid(&g).unwrap().1.name, "minecraft:wolf_armor");
        // Empty map (meta 0) vs locator map (meta 2).
        let g = grid(&[Some("paper"); 9]);
        let (_, out) = match_grid(&g).unwrap();
        assert_eq!((out.name.as_str(), out.meta), ("minecraft:empty_map", 0));
        let mut cells = [Some("paper"); 9];
        cells[4] = Some("compass");
        let (_, out) = match_grid(&grid(&cells)).unwrap();
        assert_eq!((out.name.as_str(), out.meta), ("minecraft:empty_map", 2));
        // Wind charges from a breeze rod; bamboo block from 9 bamboo.
        let g = grid(&[Some("breeze_rod"), None, None, None]);
        let (_, out) = match_grid(&g).unwrap();
        assert_eq!((out.name.as_str(), out.count),
            ("minecraft:wind_charge", 4));
        let g = grid(&[Some("bamboo"); 9]);
        assert_eq!(match_grid(&g).unwrap().1.name, "minecraft:bamboo_block");
        // Copper: waxing + stonecutting at a non-zero oxidation stage.
        let g = grid(&[Some("exposed_copper_grate"), Some("honeycomb"),
            None, None]);
        assert_eq!(match_grid(&g).unwrap().1.name,
            "minecraft:waxed_exposed_copper_grate");
        assert!(stonecut_results("weathered_copper").iter().any(|r|
            r.output.name == "minecraft:weathered_copper_grate"
                && r.output.count == 4));
        assert!(stonecut_results("waxed_oxidized_cut_copper").iter().any(|r|
            r.output.name == "minecraft:waxed_oxidized_chiseled_copper"));
        // Non-craftable / Java-only / non-existent items stay uncraftable.
        for fake in ["minecraft:chainmail_helmet", "minecraft:saddle",
            "minecraft:name_tag", "minecraft:polished_granite_wall",
            "minecraft:exposed_cut_copper_wall"] {
            assert!(!recipes().iter().any(|r| r.output.name == fake),
                "{fake} must not be craftable");
        }
        // Quartz ore resolves under its Bedrock name, exactly once.
        assert_eq!(recipes().iter().filter(|r|
            r.kind == RecipeKind::Smelting
                && r.inputs[0].0 == "minecraft:quartz_ore").count(), 1);
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_lane_i_horizon {
    use super::*;
    #[test]
    fn repair_bonus_vanilla_five_percent() {
        // Diamond pickaxe: floor(1561/20) = 78 bonus.
        assert_eq!(repair_combine_remaining(1561, 100, 200), Some(378));
        assert_eq!(repair_combine_remaining(59, 10, 10), Some(22));
        assert_eq!(repair_combine_remaining(59, 59, 10), None);
        assert_eq!(repair_combine_remaining(59, 10, 59), None);
        assert_eq!(repair_combine_remaining(0, 0, 0), None);
        assert_eq!(repair_combine_remaining(100, -1, 10), None);
        // Cap: 90 + 90 + 5 bonus clamps to max 100.
        assert_eq!(repair_combine_remaining(100, 90, 90), Some(100));
        // Truncation: max 19 -> bonus 0.
        assert_eq!(repair_combine_remaining(19, 5, 5), Some(10));
        // Huge durability: sum saturates, cap still clamps.
        assert_eq!(
            repair_combine_remaining(i32::MAX, i32::MAX - 1, i32::MAX - 1),
            Some(i32::MAX));
        assert_eq!(fuel_ticks("minecraft:coal"), 1_600);
        assert_eq!(fuel_ticks("coal"), 1_600);
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_crafting_bundle_partial {
    use super::*;
    fn grid9(items: &[Option<&str>]) -> Vec<Option<Stack>> {
        items.iter().map(|i| i.map(|n| Stack::new(&s(n), 1))).collect()
    }

    #[test]
    fn filled_bundle_dye_preserves_contents() {
        let filled = Stack::with_bundle("minecraft:bundle", 1, 0,
            vec![Stack::new("minecraft:diamond", 3),
                 Stack::new("minecraft:stone", 32)]);
        assert!(filled.bundle_non_empty());
        assert!(!filled.same_item(&Stack::new("minecraft:bundle", 1)));
        // Empty contents normalise to a plain stack.
        assert_eq!(Stack::with_bundle("minecraft:bundle", 1, 0, vec![]),
                   Stack::new("minecraft:bundle", 1));
        let mut g: Vec<Option<Stack>> = vec![None; 4];
        g[0] = Some(filled);
        g[1] = Some(Stack::new("minecraft:red_dye", 1));
        let (recipe, out) = match_grid(&g).unwrap();
        assert_eq!(out.name, "minecraft:red_bundle");
        assert_eq!(out.bundle_contents().len(), 2);
        assert_eq!(out.bundle_contents()[0].name, "minecraft:diamond");
        // Preview never duplicates the filled bundle.
        let (_, total, times) = crafting_preview(&g).unwrap();
        assert_eq!((total.count, times), (1, 1));
        assert!(total.bundle_non_empty());
        // Consume removes bundle + dye, nothing left behind.
        let rem = consume_grid(&mut g, recipe);
        assert!(rem.is_empty() && g.iter().all(|c| c.is_none()));
        // Re-dyeing a coloured bundle works (vanilla tag).
        let g = grid9(&[Some("red_bundle"), Some("blue_dye"),
            None, None, None, None, None, None, None]);
        assert_eq!(match_grid(&g).unwrap().1.name,
                   "minecraft:blue_bundle");
        // Plain bundle recipe still string + leather.
        let g = grid9(&[Some("string"), Some("leather"),
            None, None, None, None, None, None, None]);
        let out = match_grid(&g).unwrap().1;
        assert_eq!(out.name, "minecraft:bundle");
        assert!(out.bundle_is_empty());
    }

    #[test]
    fn bundle_weight_via_horizon() {
        let max64 = |_: &str| 64;
        let half = Stack::with_bundle("minecraft:bundle", 1, 0,
            vec![Stack::new("minecraft:stone", 32)]);
        let (num, den) = stack_bundle_weight(&half, &max64).unwrap();
        assert_eq!(num * 2, den); // exactly 1/2
        let over = Stack::with_bundle("minecraft:bundle", 1, 0,
            vec![Stack::new("minecraft:stone", 65)]);
        assert_eq!(stack_bundle_weight(&over, &max64), None);
        assert_eq!(stack_bundle_weight(
            &Stack::new("minecraft:bundle", 1), &max64), None);
        assert_eq!(stack_bundle_weight(
            &Stack::new("minecraft:stone", 1), &max64), None);
        assert!(is_bundle_name("minecraft:cyan_bundle"));
        assert!(!is_bundle_name("minecraft:bundle_of_sticks"));
        assert!(!is_bundle_name("other:bundle"));
    }

    #[test]
    fn partial_rows_fixed() {
        // Oak-alias outputs are wood-specific: spruce planks
        // craft the spruce door, not the oak (wooden) door.
        let g = grid9(&[Some("spruce_planks"), Some("spruce_planks"),
            None, Some("spruce_planks"), Some("spruce_planks"), None,
            Some("spruce_planks"), Some("spruce_planks"), None]);
        assert_eq!(match_grid(&g).unwrap().1.name,
                   "minecraft:spruce_door");
        let g = grid9(&[Some("oak_planks"), Some("oak_planks"), None,
            Some("oak_planks"), Some("oak_planks"), None,
            Some("oak_planks"), Some("oak_planks"), None]);
        assert_eq!(match_grid(&g).unwrap().1.name,
                   "minecraft:wooden_door");
        // Vanilla shapeless: flint+steel any arrangement.
        let g = grid9(&[Some("flint"), None, None, None,
            Some("iron_ingot"), None, None, None, None]);
        assert_eq!(match_grid(&g).unwrap().1.name,
                   "minecraft:flint_and_steel");
        // Vanilla shaped: cake needs the milk row on top.
        let g = grid9(&[Some("milk_bucket"), Some("milk_bucket"),
            Some("milk_bucket"), Some("sugar"), Some("egg"),
            Some("sugar"), Some("wheat"), Some("wheat"),
            Some("wheat")]);
        assert_eq!(match_grid(&g).unwrap().1.name, "minecraft:cake");
        let g = grid9(&[Some("wheat"), Some("wheat"), Some("wheat"),
            Some("sugar"), Some("egg"), Some("sugar"),
            Some("milk_bucket"), Some("milk_bucket"),
            Some("milk_bucket")]);
        assert!(match_grid(&g).is_none());
        // Missing rows now present.
        let g = grid9(&[None, Some("amethyst_shard"), None,
            Some("amethyst_shard"), Some("sculk_sensor"),
            Some("amethyst_shard"), None, Some("amethyst_shard"),
            None]);
        assert_eq!(match_grid(&g).unwrap().1.name,
                   "minecraft:calibrated_sculk_sensor");
        let g = grid9(&[Some("disc_fragment_5"); 9]);
        assert_eq!(match_grid(&g).unwrap().1.name,
                   "minecraft:music_disc_5");
        let g = grid9(&[Some("snowball"), Some("snowball"), None,
            Some("snowball"), Some("snowball"), None, None, None,
            None]);
        assert_eq!(match_grid(&g).unwrap().1.name, "minecraft:snow");
        assert!(recipes().iter().any(|r|
            r.output.name == "minecraft:smooth_stone_slab"));
        assert!(!recipes().iter().any(|r|
            r.output.name == "minecraft:smooth_stone_stairs"));
        assert!(recipes().iter().any(|r|
            r.output.name == "minecraft:exposed_copper_door"));
        assert!(recipes().iter().any(|r|
            r.output.name == "minecraft:waxed_oxidized_copper_trapdoor"));
        assert!(recipes().iter().any(|r|
            r.output.name == "minecraft:polished_basalt"
            && r.output.count == 4));
        // Suspicious stew: all 16 effective-1.21.50 BDS
        // flowers craft, torchflower/eyeblossoms included.
        for flower in ["poppy", "allium", "wither_rose",
                       "torchflower", "open_eyeblossom",
                       "closed_eyeblossom"] {
            let g = grid9(&[Some("brown_mushroom"),
                Some("red_mushroom"), Some("bowl"), Some(flower),
                None, None, None, None, None]);
            assert_eq!(match_grid(&g).unwrap().1.name,
                       "minecraft:suspicious_stew", "{flower}");
        }
        for flower in [short_name(
            horizon_items::flowers::STEW_POST_12150_FLOWER)] {
            let g = grid9(&[Some("brown_mushroom"),
                Some("red_mushroom"), Some("bowl"), Some(flower),
                None, None, None, None, None]);
            assert_ne!(match_grid(&g).map(|(_, o)| o.name)
                .as_deref(),
                Some("minecraft:suspicious_stew"), "{flower}");
        }
        // Rabbit stew: either mushroom (BDS two rows).
        for mushroom in ["brown_mushroom", "red_mushroom"] {
            let g = grid9(&[Some("cooked_rabbit"),
                Some("carrot"), Some("baked_potato"),
                Some(mushroom), Some("bowl"),
                None, None, None, None]);
            assert_eq!(match_grid(&g).unwrap().1.name,
                       "minecraft:rabbit_stew", "{mushroom}");
        }
        // Netherrack smelts to the brick item, not the block;
        // nether stems do not smelt to charcoal / burn as fuel.
        assert_eq!(cook_result(RecipeKind::Smelting, "netherrack")
            .unwrap().output.name, "minecraft:netherbrick");
        assert!(cook_result(RecipeKind::Smelting, "crimson_stem")
            .is_none());
        assert_eq!(fuel_ticks("minecraft:crimson_stem"), 0);
        assert_eq!(fuel_ticks("minecraft:wooden_button"), 300);
        assert_eq!(fuel_ticks("minecraft:wooden_pressure_plate"), 300);
        assert_eq!(fuel_ticks("minecraft:mangrove_roots"), 300);
        // cook_xp follows the recipe rows.
        assert_eq!(cook_xp("minecraft:charcoal"), 0.15);
        assert_eq!(cook_xp("minecraft:dried_kelp"), 0.1);
        assert_eq!(cook_xp("minecraft:gold_nugget"), 0.1);
        assert_eq!(cook_xp("minecraft:lime_dye"), 0.2); // Bedrock, JE 0.1
        assert_eq!(cook_xp("minecraft:stone"), 0.1);
        assert_eq!(cook_xp("minecraft:dirt"), 0.0);
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_crafting_matching_counts {
    use super::*;
    fn grid9(items: &[Option<&str>]) -> Vec<Option<Stack>> {
        items.iter().map(|i| i.map(|n| Stack::new(&s(n), 1))).collect()
    }

    #[test]
    fn vanilla_shaped_counts_and_positions() {
        // Lectern is 4 slabs + bookshelf, not 6 slabs.
        let g = grid9(&[Some("oak_slab"), Some("oak_slab"),
            Some("oak_slab"), None, Some("bookshelf"), None,
            None, Some("oak_slab"), None]);
        let (_, out) = match_grid(&g).unwrap();
        assert_eq!((out.name.as_str(), out.count),
            ("minecraft:lectern", 1));
        let g = grid9(&[Some("oak_slab"), Some("oak_slab"),
            Some("oak_slab"), None, Some("bookshelf"), None,
            Some("oak_slab"), Some("oak_slab"), Some("oak_slab")]);
        assert!(match_grid(&g).is_none());
        // 2x2 shaped compact blocks: square matches (x4 out),
        // a line of 4 of the same ingredient does not.
        let g = grid9(&[Some("stone"), Some("stone"), None,
            Some("stone"), Some("stone"), None,
            None, None, None]);
        let (_, out) = match_grid(&g).unwrap();
        assert_eq!((out.name.as_str(), out.count),
            ("minecraft:stone_bricks", 4));
        let g = grid9(&[Some("stone"), Some("stone"),
            Some("stone"), Some("stone"), None, None,
            None, None, None]);
        assert!(match_grid(&g).is_none());
        let g = grid9(&[Some("clay_ball"), Some("clay_ball"), None,
            Some("clay_ball"), Some("clay_ball"), None,
            None, None, None]);
        assert_eq!(match_grid(&g).unwrap().1.name, "minecraft:clay");
        // Chiseled blocks: vertical slab pair only.
        let g = grid9(&[Some("stone_brick_slab"), None, None,
            Some("stone_brick_slab"), None, None,
            None, None, None]);
        assert_eq!(match_grid(&g).unwrap().1.name,
            "minecraft:chiseled_stone_bricks");
        let g = grid9(&[Some("stone_brick_slab"),
            Some("stone_brick_slab"), None,
            None, None, None, None, None, None]);
        assert!(match_grid(&g).is_none());
        // Sea lantern ring: 4 shards + 5 crystals in position;
        // the same multiset swapped does not match.
        let g = grid9(&[Some("prismarine_shard"),
            Some("prismarine_crystals"), Some("prismarine_shard"),
            Some("prismarine_crystals"),
            Some("prismarine_crystals"),
            Some("prismarine_crystals"), Some("prismarine_shard"),
            Some("prismarine_crystals"), Some("prismarine_shard")]);
        assert_eq!(match_grid(&g).unwrap().1.name,
            "minecraft:sea_lantern");
        let g = grid9(&[Some("prismarine_crystals"),
            Some("prismarine_shard"), Some("prismarine_crystals"),
            Some("prismarine_shard"), Some("prismarine_crystals"),
            Some("prismarine_shard"), Some("prismarine_crystals"),
            Some("prismarine_shard"), Some("prismarine_crystals")]);
        assert!(match_grid(&g).is_none());
        // Red nether bricks: checkerboard, not paired rows.
        let g = grid9(&[Some("nether_wart"),
            Some("nether_brick_item"), None,
            Some("nether_brick_item"), Some("nether_wart"), None,
            None, None, None]);
        let (_, out) = match_grid(&g).unwrap();
        assert_eq!((out.name.as_str(), out.count),
            ("minecraft:red_nether_brick", 1));
        let g = grid9(&[Some("nether_wart"), Some("nether_wart"),
            None, Some("nether_brick_item"),
            Some("nether_brick_item"), None, None, None, None]);
        assert!(match_grid(&g).is_none());
    }

    #[test]
    fn log_tag_and_soul_torch_variants() {
        // Bamboo block is not a vanilla log: no smoker.
        let g = grid9(&[None, Some("bamboo_block"), None,
            Some("bamboo_block"), Some("furnace"),
            Some("bamboo_block"), None, Some("bamboo_block"), None]);
        assert!(match_grid(&g).is_none());
        // Crimson stem is a log: smoker crafts.
        let g = grid9(&[None, Some("crimson_stem"), None,
            Some("crimson_stem"), Some("furnace"),
            Some("crimson_stem"), None, Some("crimson_stem"), None]);
        assert_eq!(match_grid(&g).unwrap().1.name,
            "minecraft:smoker");
        // Soul torch: charcoal + soul soil variant, x4.
        let g = grid9(&[Some("charcoal"), None, None,
            Some("stick"), None, None,
            Some("soul_soil"), None, None]);
        let (_, out) = match_grid(&g).unwrap();
        assert_eq!((out.name.as_str(), out.count),
            ("minecraft:soul_torch", 4));
    }

    #[test]
    fn shapeless_preview_per_cell_and_atomic_consume() {
        // Stained glass: 8 glass cells + dye. One 64-stack does
        // not cover the seven single cells: exactly 1 craft.
        let mut g: Vec<Option<Stack>> = (0..8)
            .map(|_| Some(Stack::new("minecraft:glass", 1))).collect();
        g[0].as_mut().unwrap().count = 64;
        g.push(Some(Stack::new("minecraft:red_dye", 64)));
        let (_, total, times) = crafting_preview(&g).unwrap();
        assert_eq!((total.name.as_str(), total.count, times),
            ("minecraft:red_stained_glass", 8, 1));
        // Every cell x2 (dye x3): 2 crafts, 16 out.
        for cell in g.iter_mut().take(8) {
            cell.as_mut().unwrap().count = 2;
        }
        g[8].as_mut().unwrap().count = 3;
        let (_, total, times) = crafting_preview(&g).unwrap();
        assert_eq!((total.count, times), (16, 2));
        // Atomic consume: cake recipe on a grid missing the egg
        // consumes nothing and leaves every stack untouched.
        let cake = recipes().iter()
            .find(|r| r.output.name == "minecraft:cake").unwrap();
        let mut g = grid9(&[Some("milk_bucket"),
            Some("milk_bucket"), Some("milk_bucket"),
            Some("sugar"), None, Some("sugar"),
            Some("wheat"), Some("wheat"), Some("wheat")]);
        let before = g.clone();
        assert!(consume_grid(&mut g, cake).is_empty());
        assert_eq!(g, before);
        // Zero-count stacks are empty: never decremented.
        let planks = recipes().iter().find(|r|
            r.output.name == "minecraft:oak_planks"
            && r.inputs.len() == 1).unwrap();
        let mut g = vec![Some(Stack::new("minecraft:oak_log", 0))];
        assert!(consume_grid(&mut g, planks).is_empty());
        assert_eq!(g[0].as_ref().unwrap().count, 0);
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_furnace_xp_times {
    use super::*;

    #[test]
    fn cook_ticks_uniform_per_station() {
        // Vanilla: furnace 200t, blast/smoker 100t, campfire 600t,
        // no per-recipe exceptions.
        for r in recipes() {
            let want = match r.kind {
                RecipeKind::Smelting => 200,
                RecipeKind::Blasting | RecipeKind::Smoking => 100,
                RecipeKind::Campfire => 600,
                _ => continue,
            };
            assert_eq!(r.cook_ticks, want, "{:?} {:?}", r.kind, r.inputs);
            assert!(r.xp > 0.0, "cook xp must be positive: {:?}", r.inputs);
        }
    }

    #[test]
    fn smelting_xp_vanilla_bedrock() {
        let xp = |i: &str| cook_result(RecipeKind::Smelting, i).unwrap().xp;
        // Ores / raw metals / debris.
        assert_eq!(xp("raw_iron"), 0.7);
        assert_eq!(xp("deepslate_iron_ore"), 0.7);
        assert_eq!(xp("raw_copper"), 0.7);
        assert_eq!(xp("raw_gold"), 1.0);
        assert_eq!(xp("nether_gold_ore"), 1.0);
        assert_eq!(xp("ancient_debris"), 2.0);
        assert_eq!(xp("diamond_ore"), 1.0);
        assert_eq!(xp("emerald_ore"), 1.0);
        assert_eq!(xp("redstone_ore"), 0.7);
        assert_eq!(xp("lapis_ore"), 0.2);
        assert_eq!(xp("coal_ore"), 0.1);
        assert_eq!(xp("nether_quartz_ore"), 0.2);
        // Furnace-only blocks/items.
        assert_eq!(xp("cobblestone"), 0.1);
        assert_eq!(xp("sand"), 0.1);
        assert_eq!(xp("clay_ball"), 0.3);
        assert_eq!(xp("clay"), 0.35);
        assert_eq!(xp("wet_sponge"), 0.15);
        assert_eq!(xp("oak_log"), 0.15);
        assert_eq!(xp("bamboo_block"), 0.15);
        assert_eq!(xp("chorus_fruit"), 0.1);
        assert_eq!(xp("resin_clump"), 0.1);
        assert_eq!(xp("white_terracotta"), 0.1);
        // Bedrock dye XP (Java differs: cactus 1.0, pickle 0.1).
        assert_eq!(xp("cactus"), 0.2);
        assert_eq!(xp("sea_pickle"), 0.2);
        assert_eq!(cook_xp("minecraft:green_dye"), 0.2);
        // Gear recycling + food.
        assert_eq!(xp("iron_sword"), 0.1);
        assert_eq!(xp("chainmail_boots"), 0.1);
        assert_eq!(xp("golden_horse_armor"), 0.1);
        assert_eq!(xp("beef"), 0.35);
        assert_eq!(xp("kelp"), 0.1);
    }

    #[test]
    fn cook_xp_index_matches_table_scan() {
        // Regression for the cached index: every distinct
        // cooking output, plus bare/foreign/unknown
        // spellings, must read exactly what the old
        // full-table scan (minimum experience per
        // record-output name) returned.
        let scan = |output: &str| -> f32 {
            let Some(output) = canonical_item_name(output)
            else { return 0.0 };
            horizon_recipes().iter()
                .filter(|record| record.experience.is_some()
                    && record_output(record)
                        .map_or(false, |out| out.name == output))
                .filter_map(|record| record.experience)
                .fold(None::<f32>, |acc, xp| {
                    Some(acc.map_or(xp, |a| a.min(xp)))
                })
                .unwrap_or(0.0)
        };
        let mut outputs: Vec<String> = horizon_recipes()
            .iter()
            .filter(|r| r.experience.is_some())
            .filter_map(|r| record_output(r).map(|o| o.name))
            .collect();
        outputs.sort_unstable();
        outputs.dedup();
        assert!(outputs.len() > 50, "{}", outputs.len());
        for output in &outputs {
            assert_eq!(cook_xp(output), scan(output),
                "{output}");
            assert!(cook_xp(output) > 0.0, "{output}");
        }
        for probe in ["iron_ingot", "minecraft:iron_ingot",
                      "other:iron_ingot", "gem:ruby",
                      "minecraft:no_such_item", ""] {
            assert_eq!(cook_xp(probe), scan(probe), "{probe}");
        }
    }

    #[test]
    fn station_eligibility_vanilla() {
        // Gilded blackstone is not smeltable anywhere.
        for k in [RecipeKind::Smelting, RecipeKind::Blasting] {
            assert!(cook_result(k, "gilded_blackstone").is_none());
        }
        // Blast: ores/raw/gear only -- no food, sand, logs, clay.
        for i in ["beef", "sand", "oak_log", "clay", "cactus",
                  "cobblestone", "kelp"] {
            assert!(cook_result(RecipeKind::Blasting, i).is_none(), "{i}");
        }
        for i in ["raw_iron", "diamond_ore", "ancient_debris",
                  "iron_helmet", "golden_axe"] {
            let r = cook_result(RecipeKind::Blasting, i).unwrap();
            assert_eq!(r.cook_ticks, 100, "{i}");
            // Blast XP equals furnace XP for the same input.
            assert_eq!(r.xp,
                cook_result(RecipeKind::Smelting, i).unwrap().xp, "{i}");
        }
        // Smoker/campfire: food only, same XP as furnace.
        for i in ["raw_iron", "sand", "oak_log"] {
            assert!(cook_result(RecipeKind::Smoking, i).is_none(), "{i}");
            assert!(cook_result(RecipeKind::Campfire, i).is_none(), "{i}");
        }
        for i in ["beef", "potato", "kelp", "cod"] {
            assert_eq!(cook_result(RecipeKind::Smoking, i).unwrap().xp,
                cook_result(RecipeKind::Smelting, i).unwrap().xp, "{i}");
            assert_eq!(cook_result(RecipeKind::Campfire, i).unwrap().xp,
                cook_result(RecipeKind::Smelting, i).unwrap().xp, "{i}");
        }
        // Quartz ore exactly once per station (Bedrock name).
        for k in [RecipeKind::Smelting, RecipeKind::Blasting] {
            assert_eq!(recipes().iter().filter(|r| r.kind == k
                && r.inputs[0].0 == "minecraft:quartz_ore").count(), 1);
        }
    }

    #[test]
    fn raw_metal_blocks_smelt_and_blast_to_metal_blocks() {
        // plan-2007 §2.2: raw block -> metal block in furnace
        // (200t) and blast furnace (100t), XP 9x the ingot
        // row; never smoker/campfire; exactly one row each.
        for (input, output, xp) in [
            ("raw_iron_block", "minecraft:iron_block", 6.3f32),
            ("raw_gold_block", "minecraft:gold_block", 9.0),
            ("raw_copper_block", "minecraft:copper_block", 6.3),
        ] {
            let smelt = cook_result(RecipeKind::Smelting, input).unwrap();
            assert_eq!(smelt.output.name, output, "{input}");
            assert_eq!(smelt.output.count, 1, "{input}");
            assert_eq!(smelt.xp, xp, "{input}");
            assert_eq!(smelt.cook_ticks, 200, "{input}");
            let blast = cook_result(RecipeKind::Blasting, input).unwrap();
            assert_eq!(blast.output.name, output, "{input}");
            assert_eq!(blast.xp, xp, "{input}");
            assert_eq!(blast.cook_ticks, 100, "{input}");
            assert!(cook_result(RecipeKind::Smoking, input).is_none());
            assert!(cook_result(RecipeKind::Campfire, input).is_none());
            for k in [RecipeKind::Smelting, RecipeKind::Blasting] {
                assert_eq!(recipes().iter().filter(|r| r.kind == k
                    && r.inputs[0].0 == format!("minecraft:{input}"))
                    .count(), 1, "{k:?} {input}");
            }
        }
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_crafting_horizon_live {
    use super::*;

    fn by_output(name: &str) -> &'static Recipe {
        recipes().iter()
            .find(|r| r.output.name == name)
            .unwrap_or_else(|| panic!("no recipe for {name}"))
    }

    #[test]
    fn datapack_recipe_converts_to_bedrock_row() {
        // Shaped override: bare id qualifies, Java names alias to
        // Bedrock (`bricks` -> `brick_block`), pattern trims.
        let shaped = datapack_recipe("stick", &serde_json::json!({
            "type": "minecraft:crafting_shaped",
            "pattern": ["#", "#"],
            "key": {"#": "minecraft:bricks"},
            "result": {"id": "minecraft:stick", "count": 8}
        })).unwrap();
        assert_eq!(shaped.id, "minecraft:stick");
        assert_eq!(shaped.kind, RecipeKind::Shaped);
        assert_eq!(shaped.inputs, [("minecraft:brick_block".to_owned(), 2)]);
        assert_eq!(shaped.pattern.as_ref().map(|(w, h, _)| (*w, *h)), Some((1, 2)));
        assert_eq!((shaped.output.name.as_str(), shaped.output.count),
            ("minecraft:stick", 8));
        // Station row keeps xp and cooking time; foreign ids stay.
        let smelt = datapack_recipe("gem:smelt_ruby", &serde_json::json!({
            "type": "minecraft:smelting",
            "ingredient": {"item": "gem:ruby_ore"},
            "result": {"id": "gem:ruby"},
            "experience": 0.7, "cookingtime": 100
        })).unwrap();
        assert_eq!(smelt.id, "gem:smelt_ruby");
        assert_eq!(smelt.inputs, [("gem:ruby_ore".to_owned(), 1)]);
        assert_eq!(smelt.cook_ticks, 100);
        // Unrepresentable rows refuse instead of narrowing: a
        // `#tag` ingredient and `smithing_trim`.
        assert!(datapack_recipe("x", &serde_json::json!({
            "type": "minecraft:crafting_shapeless",
            "ingredients": [{"tag": "minecraft:planks"}],
            "result": {"id": "minecraft:stick"}
        })).is_none());
        assert!(datapack_recipe("x", &serde_json::json!({
            "type": "minecraft:smithing_trim",
            "template": "minecraft:coast_armor_trim_smithing_template",
            "base": "minecraft:diamond_chestplate",
            "addition": "minecraft:iron_ingot",
            "result": {"id": "minecraft:diamond_chestplate"}
        })).is_none());
    }

    #[test]
    fn horizon_ingredient_tag_membership() {
        // Shield takes any planks (Horizon Ingredient set).
        let shield = by_output("minecraft:shield");
        assert!(ingredient_matches(shield,
            "minecraft:oak_planks", "minecraft:spruce_planks"));
        assert!(ingredient_matches(shield,
            "minecraft:oak_planks", "bamboo_planks"));
        assert!(!ingredient_matches(shield,
            "minecraft:oak_planks", "minecraft:stone"));
        // Non-minecraft namespace no longer matches by
        // short name (documented boundary tightening).
        assert!(!ingredient_matches(shield,
            "minecraft:oak_planks", "other:spruce_planks"));
        // Wood-specific outputs stay specific.
        let spruce_door = by_output("minecraft:spruce_door");
        assert!(!ingredient_matches(spruce_door,
            "minecraft:spruce_planks", "minecraft:oak_planks"));
        let oak_door = by_output("minecraft:wooden_door");
        assert!(!ingredient_matches(oak_door,
            "minecraft:oak_planks", "minecraft:spruce_planks"));
        // Campfire: any log form + charcoal; bamboo block
        // is not a log.
        let campfire = by_output("minecraft:campfire");
        assert!(ingredient_matches(campfire,
            "minecraft:oak_log", "minecraft:crimson_stem"));
        assert!(!ingredient_matches(campfire,
            "minecraft:oak_log", "minecraft:bamboo_block"));
        assert!(ingredient_matches(campfire,
            "minecraft:coal", "minecraft:charcoal"));
        // Painting any wool, TNT red sand, bundle dyeing
        // any bundle colour.
        let painting = by_output("minecraft:painting");
        assert!(ingredient_matches(painting,
            "minecraft:white_wool", "minecraft:red_wool"));
        let tnt = by_output("minecraft:tnt");
        assert!(ingredient_matches(tnt,
            "minecraft:sand", "minecraft:red_sand"));
        let red_bundle = by_output("minecraft:red_bundle");
        assert!(ingredient_matches(red_bundle,
            "minecraft:bundle", "minecraft:cyan_bundle"));
        // Wooden slabs via horizon:class/slab (class_tags):
        // any wooden slab, never a stone slab.
        let barrel = by_output("minecraft:barrel");
        assert!(ingredient_matches(barrel,
            "minecraft:oak_slab", "minecraft:spruce_slab"));
        assert!(ingredient_matches(barrel,
            "minecraft:oak_slab", "minecraft:bamboo_mosaic_slab"));
        assert!(!ingredient_matches(barrel,
            "minecraft:oak_slab", "minecraft:stone_slab"));
        // Exact ingredients do not widen.
        assert!(!ingredient_matches(shield,
            "minecraft:iron_ingot", "minecraft:gold_ingot"));
    }

    #[test]
    fn horizon_stew_and_dye_tables_bedrock_boundary() {
        // Horizon flower table verbatim: effect and duration
        // for every flower, no Bedrock duration override.
        for (flower, effect, ticks) in
            horizon_items::flowers::FLOWER_STEW_EFFECTS
        {
            let expected = if flower
                == "minecraft:golden_dandelion"
            {
                None // post-1.21.50 item, not a value override
            } else {
                Some((effect.strip_prefix("minecraft:")
                    .unwrap_or(effect), ticks))
            };
            assert_eq!(suspicious_stew_effect(flower),
                expected, "{flower}");
        }
        assert_eq!(suspicious_stew_effect("minecraft:poppy"),
            Some(("night_vision", 100)));
        // Former Bedrock overrides, now Horizon values.
        assert_eq!(suspicious_stew_effect("dandelion"),
            Some(("saturation", 7)));
        assert_eq!(suspicious_stew_effect(
            "minecraft:blue_orchid"),
            Some(("saturation", 7)));
        assert_eq!(suspicious_stew_effect(
            "minecraft:azure_bluet"),
            Some(("blindness", 220)));
        assert_eq!(suspicious_stew_effect(
            "minecraft:open_eyeblossom"),
            Some(("blindness", 220)));
        assert_eq!(suspicious_stew_effect("minecraft:tulip"),
            Some(("weakness", 140)));
        assert_eq!(suspicious_stew_effect(
            "minecraft:golden_dandelion"), None);
        assert_eq!(suspicious_stew_effect("minecraft:stone"),
            None);
        // Horizon dye order = Bedrock dye ids.
        assert_eq!(dye_color_id("minecraft:white_dye"), Some(0));
        assert_eq!(dye_color_id("minecraft:light_blue_dye"),
            Some(3));
        assert_eq!(dye_color_id("minecraft:black_dye"), Some(15));
        assert_eq!(dye_color_id("minecraft:bone_meal"), Some(0));
        assert_eq!(dye_color_id("minecraft:lapis_lazuli"),
            Some(11));
        assert_eq!(dye_color_id("minecraft:ink_sac"), Some(15));
        assert_eq!(dye_color_id("minecraft:stone"), None);
        // Horizon-qualified recipe ids still resolve.
        assert!(recipe_by_id("stick").is_some());
        assert!(recipe_by_id("minecraft:stick").is_some());
    }

    #[test]
    fn horizon_records_parallel_and_live() {
        // One full mod_api::Recipe per Bedrock recipe, same order.
        assert_eq!(horizon_recipes().len(), recipes().len());
        for (recipe, record) in
            recipes().iter().zip(horizon_recipes())
        {
            assert_eq!(record.id, recipe.id);
            assert_eq!(record.kind, horizon_kind(recipe.kind));
            match recipe.kind {
                RecipeKind::Shaped => {
                    let cells = recipe.pattern.as_ref().unwrap()
                        .2.iter().flatten().count();
                    assert_eq!(record.ingredients.len(), cells,
                        "{}", recipe.id);
                    assert_eq!(record.results.len(), 1);
                }
                RecipeKind::Shapeless => {
                    let units: i32 = recipe.inputs.iter()
                        .map(|(_, c)| *c).sum();
                    assert_eq!(record.ingredients.len(),
                        units as usize, "{}", recipe.id);
                    assert_eq!(record.results.len(), 1);
                }
                RecipeKind::Smelting | RecipeKind::Blasting
                | RecipeKind::Smoking | RecipeKind::Campfire => {
                    assert_eq!(record.ingredients.len(), 1);
                    assert_eq!(record.cooking_time,
                        Some(recipe.cook_ticks));
                    assert_eq!(record.experience, Some(recipe.xp));
                    assert_eq!(record.results.len(), 1);
                }
                RecipeKind::Stonecutting => {
                    assert!(record.ingredients.is_empty());
                    assert!(record.results.is_empty());
                    assert!(matches!(&record.rule,
                        Some(mod_api::RecipeRule::Stonecutting {
                            .. })));
                }
                RecipeKind::Smithing => {
                    assert!(record.ingredients.is_empty());
                    assert!(record.results.is_empty());
                    assert!(matches!(&record.rule,
                        Some(mod_api::RecipeRule::SmithingTransform {
                            .. })));
                }
            }
            if let Some(result) = record.results.first() {
                assert_eq!(
                    mod_api::__private::item_key_id(
                        result.item()),
                    Some(recipe.output.name.as_str()));
                assert_eq!(result.count(),
                    recipe.output.count.max(1) as u32);
            }
        }
        // Lookup by bare/alias id hits the same record.
        assert_eq!(horizon_recipe_by_id("stick").unwrap().id,
            "minecraft:stick");
        assert_eq!(horizon_recipe_by_id("oak_door").unwrap().id,
            "minecraft:wooden_door");
        // Station lookups read the records (rule slots incl.).
        assert!(cook_result(RecipeKind::Smelting, "raw_iron")
            .is_some());
        assert!(!stonecut_results("stone").is_empty());
        let smith = recipes().iter()
            .find(|r| r.kind == RecipeKind::Smithing).unwrap();
        assert_eq!(smithing_result(
            &smith.inputs[0].0, &smith.inputs[1].0,
            &smith.inputs[2].0).unwrap().id, smith.id);
        assert!(smithing_result(
            &smith.inputs[0].0, "minecraft:stone",
            &smith.inputs[2].0).is_none());
    }

    #[test]
    fn unlock_scan_and_toast_payload() {
        // Tag member (spruce planks) unlocks via the record's
        // planks ingredient, with a toast payload naming ids.
        let mut u = RecipeUnlocks::new();
        let (newly, toast) = u.unlock_for_ingredient_toast(
            "minecraft:spruce_planks", true, true);
        assert!(newly.iter().any(|id| id == "minecraft:stick"));
        let toast = toast.expect("toast payload");
        assert_eq!(toast.recipe_ids, newly);
        assert!(!toast.title.is_empty());
        assert!(!toast.message.is_empty());
        // Repeat pickup: nothing new, no toast.
        let (again, toast) = u.unlock_for_ingredient_toast(
            "minecraft:spruce_planks", true, true);
        assert!(again.is_empty() && toast.is_none());
        // Messages off: unlocks silently, no payload.
        let mut u2 = RecipeUnlocks::new();
        let (newly, toast) = u2.unlock_for_ingredient_toast(
            "minecraft:oak_planks", true, false);
        assert!(!newly.is_empty() && toast.is_none());
        // recipesunlock off: nothing unlocks, no payload, and
        // the gated bool wrapper agrees.
        let mut u3 = RecipeUnlocks::new();
        let (newly, toast) = u3.unlock_for_ingredient_toast(
            "minecraft:oak_planks", false, true);
        assert!(newly.is_empty() && toast.is_none() && u3.is_empty());
        let (newly, send) = u3.unlock_for_ingredient_gated(
            "minecraft:oak_planks", true, true);
        assert!(!newly.is_empty() && send);
        // Server-ready payload: canonical, de-duplicated,
        // unknown ids dropped; packet args only when
        // non-empty; message names the record output.
        let toast = UnlockToast::for_recipes(&[
            "stick".to_string(),
            "minecraft:stick".to_string(),
            "minecraft:no_such_recipe".to_string(),
            "oak_door".to_string(),
        ]);
        assert_eq!(toast.recipe_ids, vec![
            "minecraft:stick".to_string(),
            "minecraft:wooden_door".to_string()]);
        assert_eq!(toast.message, "stick (+1 more)");
        assert_eq!(toast.packet_args(),
            Some(("New recipe unlocked!", "stick (+1 more)")));
        let empty = UnlockToast::for_recipes(&[
            "minecraft:no_such_recipe".to_string()]);
        assert!(empty.is_empty() && empty.packet_args().is_none());
        // Explicit grant path returns the same payload shape.
        let mut u4 = RecipeUnlocks::new();
        let (newly, toast) = u4.unlock_many_toast(
            ["stick", "minecraft:no_such_recipe"].into_iter(),
            true);
        assert_eq!(newly, vec!["minecraft:stick".to_string()]);
        let toast = toast.expect("grant toast");
        assert_eq!(toast.recipe_ids, newly);
        assert_eq!(toast.message, "stick");
        // Rule-result outputs read from the Horizon record:
        // stonecutting and smithing have empty `results`.
        let stone = stonecut_results("stone").into_iter()
            .next().unwrap();
        assert_eq!(recipe_output(stone).name, stone.output.name);
        assert_eq!(recipe_output(stone).count, stone.output.count);
        let smith = recipes().iter()
            .find(|r| r.kind == RecipeKind::Smithing).unwrap();
        assert_eq!(recipe_output(smith).name, smith.output.name);
        // Station wrappers pair lookup + record-read output
        // (cook/campfire results[0], typed-rule results) and
        // cook params come from the record.
        let (cook, out) = cook_result_output(
            RecipeKind::Smelting, "raw_iron").unwrap();
        assert_eq!(out.name, "minecraft:iron_ingot");
        assert_eq!(recipe_cook_params(cook),
            Some((cook.cook_ticks, cook.xp)));
        let (_, out) =
            campfire_result_output("beef").unwrap();
        assert_eq!(out.name, "minecraft:cooked_beef");
        assert!(!stonecut_result_outputs("stone").is_empty());
        let (_, out) = smithing_result_output(
            &smith.inputs[0].0, &smith.inputs[1].0,
            &smith.inputs[2].0).unwrap();
        assert_eq!(out.name, smith.output.name);
        assert_eq!(recipe_cook_params(smith), None);
        // Canonical ids: a foreign namespace never resolves,
        // unlocks, locks or toasts as the minecraft recipe.
        assert!(recipe_by_id("other:stick").is_none());
        assert!(horizon_recipe_by_id("other:stick").is_none());
        assert!(recipe_by_id("minecraft:stick:extra").is_none());
        let mut u5 = RecipeUnlocks::new();
        assert!(!u5.unlock("other:stick"));
        assert!(u5.unlock("stick"));
        assert!(!u5.is_unlocked("other:stick"));
        assert!(!u5.lock("other:stick"));
        assert!(u5.is_unlocked("minecraft:stick"));
        let toast = UnlockToast::for_recipes(&[
            "other:stick".to_string()]);
        assert!(toast.is_empty()
            && toast.packet_args().is_none());
        // Single-owner bundle check (packets): a bare
        // `_bundle` suffix with no colour is not a bundle.
        assert!(!is_bundle_name("minecraft:_bundle"));
        assert!(is_bundle_name("minecraft:red_bundle"));
        // recipe_by_id and the record index agree.
        assert_eq!(recipe_by_id("oak_door").unwrap().id,
            horizon_recipe_by_id("oak_door").unwrap().id);
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_wave5_unlocked_recipes_contract {
    use super::*;

    fn ids(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn sync_kind_wire_types_and_send_guard() {
        // p766 type values (docs/RECIPE_TOAST.md §2).
        assert_eq!(UnlockedRecipesSyncKind::Empty
            .wire_type(), 0);
        assert_eq!(UnlockedRecipesSyncKind::InitiallyUnlocked
            .wire_type(), 1);
        assert_eq!(UnlockedRecipesSyncKind::NewlyUnlocked
            .wire_type(), 2);
        assert_eq!(UnlockedRecipesSyncKind::Remove
            .wire_type(), 3);
        assert_eq!(UnlockedRecipesSyncKind::RemoveAll
            .wire_type(), 4);
        // Authoritative kinds send even with zero ids;
        // change kinds with no ids send nothing.
        let empty = UnlockedRecipesSync::empty();
        assert_eq!(empty.packet_args(), Some((0, &[][..])));
        let initial = UnlockedRecipesSync::initially(&[]);
        assert!(initial.should_send());
        assert_eq!(initial.packet_args().unwrap().0, 1);
        let remove_all = UnlockedRecipesSync::remove_all();
        assert_eq!(remove_all.packet_args(),
            Some((4, &[][..])));
        assert!(UnlockedRecipesSync::newly(&[], true)
            .packet_args().is_none());
        assert!(UnlockedRecipesSync::remove(&[])
            .packet_args().is_none());
        // Canonicalisation: bare/alias resolve, unknown
        // and foreign ids never reach the wire, dupes
        // collapse in first-seen order.
        let sync = UnlockedRecipesSync::newly(&ids(&[
            "stick", "minecraft:stick", "oak_door",
            "other:stick", "minecraft:no_such_recipe",
        ]), true);
        assert_eq!(sync.recipe_ids, ids(&[
            "minecraft:stick", "minecraft:wooden_door"]));
        assert_eq!(sync.packet_args().unwrap().0, 2);
        // Messages off: same ids, silent Initially kind.
        let silent = UnlockedRecipesSync::newly(
            &sync.recipe_ids, false);
        assert_eq!(silent.kind,
            UnlockedRecipesSyncKind::InitiallyUnlocked);
        assert_eq!(silent.recipe_ids, sync.recipe_ids);
    }

    #[test]
    fn canonical_recipe_ids_full_table_first_seen_order() {
        // Regression for the hash-set dedup above: a
        // full-table list (the join/give-* sync shape),
        // reversed, every id duplicated, plus alias and
        // dropping ids after it, must come back exactly
        // first-seen order with duplicates collapsed --
        // the order the old linear `contains` scan gave.
        let mut input: Vec<String> = Vec::new();
        for record in horizon_recipes().iter().rev() {
            input.push(record.id.clone());
            input.push(record.id.clone());
        }
        input.extend(ids(&[
            "stick", "oak_door", "other:stick",
            "minecraft:no_such_recipe",
        ]));
        let expected: Vec<String> = horizon_recipes()
            .iter().rev().map(|r| r.id.clone()).collect();
        assert_eq!(canonical_recipe_ids(&input), expected);
        // Alias spelling first: its canonical id keeps
        // that first position, later spellings collapse.
        assert_eq!(
            canonical_recipe_ids(&ids(&[
                "oak_door", "minecraft:stick",
                "minecraft:wooden_door", "stick",
            ])),
            ids(&["minecraft:wooden_door",
                  "minecraft:stick"]));
    }

    #[test]
    fn unlocked_recipes_packet_builder() {
        use UnlockedRecipesSyncKind as Kind;
        // Exact p766 bytes (docs/RECIPE_TOAST.md §2/§3):
        // varuint header 0xC7, lei32 kind, varuint count,
        // varuint-len string ids.
        let newly = UnlockedRecipesSync::newly(
            &ids(&["minecraft:stick"]), true);
        let mut expect = vec![
            0xC7, 0x01, // header 199
            0x02, 0x00, 0x00, 0x00, // lei32 NEWLY
            0x01, // count
            0x0F, // len("minecraft:stick")
        ];
        expect.extend_from_slice(b"minecraft:stick");
        assert_eq!(newly.packet(), Some(expect.clone()));
        assert_eq!(unlocked_recipes_packet(
            Kind::NewlyUnlocked, &ids(&["stick"])),
            Some(expect));
        // Authoritative-empty kinds still encode (count 0);
        // change kinds with nothing to name do not.
        for (sync, kind) in [
            (UnlockedRecipesSync::empty(), 0u8),
            (UnlockedRecipesSync::initially(&[]), 1),
            (UnlockedRecipesSync::remove_all(), 4),
        ] {
            assert_eq!(sync.packet(), Some(vec![
                0xC7, 0x01, kind, 0, 0, 0, 0]));
        }
        assert_eq!(UnlockedRecipesSync::newly(&[], true)
            .packet(), None);
        assert_eq!(UnlockedRecipesSync::remove(&[])
            .packet(), None);
        // 0xC7 is not a heavy packet: no HeavyGate stagger
        // of its own (join order is the integrator's).
        assert!(!crate::packets::is_heavy_packet(
            &newly.packet().unwrap()));
        // Kind round-trip; no sixth meaning.
        for kind in [Kind::Empty, Kind::InitiallyUnlocked,
                     Kind::NewlyUnlocked, Kind::Remove,
                     Kind::RemoveAll] {
            assert_eq!(Kind::from_wire_type(
                kind.wire_type()), Some(kind));
        }
        assert_eq!(Kind::from_wire_type(-1), None);
        assert_eq!(Kind::from_wire_type(5), None);
        // Free builder canonicalises: alias resolves,
        // dupes collapse, foreign/unknown drop.
        let packet = unlocked_recipes_packet(
            Kind::Remove,
            &ids(&["oak_door", "minecraft:wooden_door",
                   "other:stick",
                   "minecraft:no_such_recipe"]))
            .expect("remove packet");
        assert_eq!(packet, UnlockedRecipesSync::remove(
            &ids(&["minecraft:wooden_door"]))
            .packet().unwrap());
        // Nothing surviving a change kind = send nothing;
        // ids handed to an authoritative-empty kind are a
        // caller bug, refused, never silently dropped.
        assert_eq!(unlocked_recipes_packet(
            Kind::NewlyUnlocked, &ids(&["other:stick"])),
            None);
        assert_eq!(unlocked_recipes_packet(
            Kind::Remove, &ids(&["minecraft:nope"])), None);
        assert_eq!(unlocked_recipes_packet(
            Kind::Empty, &ids(&["minecraft:stick"])), None);
        assert_eq!(unlocked_recipes_packet(
            Kind::RemoveAll, &ids(&["minecraft:stick"])),
            None);
        // Initially with only-dropping ids still sends the
        // authoritative empty set.
        assert_eq!(unlocked_recipes_packet(
            Kind::InitiallyUnlocked, &ids(&["other:stick"])),
            UnlockedRecipesSync::initially(&[]).packet());
        // A hand-built literal bypassing the constructors
        // is refused whole -- alias, duplicate, foreign,
        // ids-on-Empty/RemoveAll, empty Newly -- by
        // packet(), packet_args() and should_send() alike.
        for bad in [
            UnlockedRecipesSync { kind: Kind::NewlyUnlocked,
                recipe_ids: ids(&["stick"]) },
            UnlockedRecipesSync { kind: Kind::NewlyUnlocked,
                recipe_ids: ids(&["minecraft:stick",
                                  "minecraft:stick"]) },
            UnlockedRecipesSync { kind: Kind::Remove,
                recipe_ids: ids(&["other:stick"]) },
            UnlockedRecipesSync { kind: Kind::Empty,
                recipe_ids: ids(&["minecraft:stick"]) },
            UnlockedRecipesSync { kind: Kind::RemoveAll,
                recipe_ids: ids(&["minecraft:stick"]) },
            UnlockedRecipesSync { kind: Kind::NewlyUnlocked,
                recipe_ids: Vec::new() },
        ] {
            assert_eq!(bad.packet(), None, "{bad:?}");
            assert_eq!(bad.packet_args(), None, "{bad:?}");
            assert!(!bad.should_send(), "{bad:?}");
        }
        // Verdict -> bytes, decoded back with the codec
        // reader: header id, kind, count, ids, no trailing
        // bytes. Full-table give-* exercises the multi-byte
        // count and every canonical id on the wire.
        let mut u = RecipeUnlocks::new();
        let (count, sync) = u.unlock_all_sync();
        assert_eq!(count, recipes().len());
        let packet = sync.packet().expect("give-* packet");
        let mut r = crate::codec::Reader::new(&packet);
        assert_eq!(r.packet_header(),
            Some((crate::packets::PK_UNLOCKED_RECIPES
                as u32, 0, 0)));
        assert_eq!(r.lei32(), Some(1));
        assert_eq!(r.varuint32(),
            Some(recipes().len() as u32));
        let mut decoded = Vec::new();
        for _ in 0..recipes().len() {
            decoded.push(r.string().expect("recipe id"));
        }
        assert!(r.at_end());
        assert_eq!(decoded, sync.recipe_ids);
        // Join sync of a fresh player encodes, empty.
        assert_eq!(RecipeUnlocks::new().initial_sync()
            .packet(),
            Some(vec![0xC7, 0x01, 1, 0, 0, 0, 0]));
    }

    #[test]
    fn unlock_sync_verdicts() {
        // recipesunlock=false: no state, no sync.
        let mut u = RecipeUnlocks::new();
        let (newly, sync) = u.unlock_for_ingredient_sync(
            "minecraft:oak_planks", false, true);
        assert!(newly.is_empty() && sync.is_none()
            && u.is_empty());
        // Acquisition: Newly sync naming exactly the
        // newly ids; repeat pickup syncs nothing.
        let (newly, sync) = u.unlock_for_ingredient_sync(
            "minecraft:oak_planks", true, true);
        assert!(newly.iter().any(|id| id == "minecraft:stick"));
        let sync = sync.expect("newly sync");
        assert_eq!(sync.kind,
            UnlockedRecipesSyncKind::NewlyUnlocked);
        assert_eq!(sync.recipe_ids, newly);
        let (again, sync) = u.unlock_for_ingredient_sync(
            "minecraft:oak_planks", true, true);
        assert!(again.is_empty() && sync.is_none());
        // Messages off: unlocks land, sync is silent.
        let mut u2 = RecipeUnlocks::new();
        let (newly, sync) = u2.unlock_for_ingredient_sync(
            "minecraft:oak_planks", true, false);
        assert!(!newly.is_empty());
        assert_eq!(sync.expect("silent sync").kind,
            UnlockedRecipesSyncKind::InitiallyUnlocked);
        // Join sync is the full sorted set, sent even
        // when empty.
        let fresh = RecipeUnlocks::new();
        let join = fresh.initial_sync();
        assert!(join.recipe_ids.is_empty()
            && join.should_send());
        let join = u.initial_sync();
        let mut sorted = join.recipe_ids.clone();
        sorted.sort();
        assert_eq!(join.recipe_ids, sorted);
        assert_eq!(join.recipe_ids.len(), u.len());
        // Explicit grant / take / take-*.
        let mut u3 = RecipeUnlocks::new();
        let (newly, sync) = u3.unlock_many_sync(
            ["stick", "other:stick"].into_iter(), true);
        assert_eq!(newly, ids(&["minecraft:stick"]));
        assert_eq!(sync.expect("grant sync").recipe_ids,
            newly);
        let (newly, sync) = u3.unlock_many_sync(
            ["minecraft:stick"].into_iter(), true);
        assert!(newly.is_empty() && sync.is_none());
        // Take by alias spelling removes the canonical
        // id; taking again (or a foreign id) is no sync.
        assert!(u3.unlock("oak_door"));
        let sync = u3.lock_sync("wooden_door")
            .expect("remove sync");
        assert_eq!(sync.kind,
            UnlockedRecipesSyncKind::Remove);
        assert_eq!(sync.recipe_ids,
            ids(&["minecraft:wooden_door"]));
        assert!(u3.lock_sync("wooden_door").is_none());
        assert!(u3.lock_sync("other:stick").is_none());
        assert!(u3.is_unlocked("minecraft:stick"));
        let (cleared, sync) = u3.clear_sync();
        assert_eq!(cleared, 1);
        assert_eq!(sync.kind,
            UnlockedRecipesSyncKind::RemoveAll);
        assert!(sync.should_send() && u3.is_empty());
        let (cleared, sync) = u3.clear_sync();
        assert_eq!(cleared, 0);
        assert!(sync.should_send());
        // Give-*: full set, silent, count is the delta.
        let (newly, sync) = u3.unlock_all_sync();
        assert_eq!(newly, recipes().len());
        assert_eq!(sync.kind,
            UnlockedRecipesSyncKind::InitiallyUnlocked);
        assert_eq!(sync.recipe_ids.len(), recipes().len());
        let (newly, _) = u3.unlock_all_sync();
        assert_eq!(newly, 0);
    }

    #[test]
    fn unlock_requirement_contract() {
        // Grid/stonecutting carry the field; furnace
        // family and smithing have none on the wire.
        let stick = recipe_by_id("minecraft:stick").unwrap();
        assert_eq!(unlock_requirement_ingredients(stick),
            Some(ids(&["minecraft:oak_planks"])));
        let smelt = cook_result(
            RecipeKind::Smelting, "raw_iron").unwrap();
        assert_eq!(unlock_requirement_ingredients(smelt),
            None);
        let smith = recipes().iter()
            .find(|r| r.kind == RecipeKind::Smithing)
            .unwrap();
        assert_eq!(unlock_requirement_ingredients(smith),
            None);
        let stone = stonecut_results("stone")
            .into_iter().next().unwrap();
        assert_eq!(unlock_requirement_ingredients(stone),
            Some(ids(&["minecraft:stone"])));
        // Whole table: requirement exists exactly for
        // shaped/shapeless/stonecutting, is non-empty and
        // de-duplicated, and every representative name
        // is a member of its Horizon record ingredient.
        for (recipe, record) in
            recipes().iter().zip(horizon_recipes())
        {
            let requirement =
                unlock_requirement_ingredients(recipe);
            match recipe.kind {
                RecipeKind::Shaped | RecipeKind::Shapeless
                | RecipeKind::Stonecutting => {
                    let names = requirement
                        .unwrap_or_else(|| panic!(
                            "no requirement {}", recipe.id));
                    assert!(!names.is_empty(), "{}", recipe.id);
                    let mut dedup = names.clone();
                    dedup.sort();
                    dedup.dedup();
                    assert_eq!(dedup.len(), names.len(),
                        "{}", recipe.id);
                    for name in &names {
                        assert!(record_ingredients(record)
                            .into_iter()
                            .any(|ing| ing.items
                                .contains(name)),
                            "{}: {name} not in record",
                            recipe.id);
                    }
                }
                _ => assert!(requirement.is_none(),
                    "{}", recipe.id),
            }
        }
    }

    #[test]
    fn station_wrappers_wave5() {
        // One-call furnace verdict, record-read.
        let (recipe, out, ticks, xp) = cook_station_output(
            RecipeKind::Smelting, "raw_iron").unwrap();
        assert_eq!(out.name, "minecraft:iron_ingot");
        assert_eq!((ticks, xp), (200, 0.7));
        assert_eq!(recipe_cook_params(recipe),
            Some((ticks, xp)));
        let (_, out, ticks, _) = cook_station_output(
            RecipeKind::Campfire, "beef").unwrap();
        assert_eq!(out.name, "minecraft:cooked_beef");
        assert_eq!(ticks, 600);
        // Non-cooking kinds are not stations, even when
        // a grid record's first ingredient would match.
        for kind in [RecipeKind::Shaped,
                     RecipeKind::Shapeless,
                     RecipeKind::Stonecutting,
                     RecipeKind::Smithing] {
            assert!(cook_station_output(kind, "oak_planks")
                .is_none(), "{kind:?}");
        }
        assert!(cook_station_output(
            RecipeKind::Blasting, "beef").is_none());
        // Index-selected stonecutter output pairs the
        // same row stonecut_recipe picks.
        let (recipe, out) =
            stonecut_recipe_output("stone", 0).unwrap();
        assert_eq!(recipe.id,
            stonecut_recipe("stone", 0).unwrap().id);
        assert_eq!(out, recipe_output(recipe));
        assert!(stonecut_recipe_output("stone", 999)
            .is_none());
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_crafting_output_audit {
    use super::*;

    fn grid9(items: &[Option<&str>]) -> Vec<Option<Stack>> {
        items.iter().map(|i| i.map(|n| {
            Stack::new(&format!("minecraft:{n}"), 1)
        })).collect()
    }

    #[test]
    fn coloured_bed_and_banner_carry_meta() {
        // Red bed: meta 14 (dye order), not white meta 0.
        let g = grid9(&[
            Some("red_wool"), Some("red_wool"), Some("red_wool"),
            Some("spruce_planks"), Some("spruce_planks"),
            Some("spruce_planks"), None, None, None]);
        let out = match_grid(&g).unwrap().1;
        assert_eq!((out.name.as_str(), out.meta),
            ("minecraft:bed", 14));
        // Black banner: meta 0. Banner aux is reversed
        // vs COLORS (black 0..white 15, sourced in
        // docs/AUX_ORDER_EVIDENCE.md); bed above is not.
        let g = grid9(&[
            Some("black_wool"), Some("black_wool"),
            Some("black_wool"), Some("black_wool"),
            Some("black_wool"), Some("black_wool"),
            None, Some("stick"), None]);
        let out = match_grid(&g).unwrap().1;
        assert_eq!((out.name.as_str(), out.meta),
            ("minecraft:banner", 0));
        // White banner: meta 15 (separate recipe row).
        let g = grid9(&[
            Some("white_wool"), Some("white_wool"),
            Some("white_wool"), Some("white_wool"),
            Some("white_wool"), Some("white_wool"),
            None, Some("stick"), None]);
        let out = match_grid(&g).unwrap().1;
        assert_eq!((out.name.as_str(), out.meta),
            ("minecraft:banner", 15));
        // Every colour row exists: bed meta = COLORS
        // index, banner meta = 15 - index.
        for (ci, c) in COLORS.iter().enumerate() {
            for (name, meta) in [
                ("minecraft:bed", ci as u32),
                ("minecraft:banner", 15 - ci as u32),
            ] {
                assert!(recipes().iter().any(|r|
                    r.output.name == name
                    && r.output.meta == meta
                    && r.inputs.iter().any(|(n, _)| *n
                        == format!("minecraft:{c}_wool"))),
                    "{name} {c}");
            }
        }
    }

    #[test]
    fn lead_and_copper_bulb_patterns_12150() {
        // Lead: 4 string + slimeball centre -> 2.
        let g = grid9(&[
            Some("string"), Some("string"), None,
            Some("string"), Some("slime_ball"), None,
            None, None, Some("string")]);
        let out = match_grid(&g).unwrap().1;
        assert_eq!((out.name.as_str(), out.count),
            ("minecraft:lead", 2));
        // The 1.21.90+ 5-string form must not craft here.
        let g = grid9(&[
            Some("string"), Some("string"), None,
            Some("string"), Some("string"), None,
            None, None, Some("string")]);
        assert!(match_grid(&g).map_or(true,
            |(_, o)| o.name != "minecraft:lead"));
        // Copper bulb: 3 blocks plus-shape -> 4, every stage.
        let g = grid9(&[
            None, Some("copper_block"), None,
            Some("copper_block"), Some("blaze_rod"),
            Some("copper_block"),
            None, Some("redstone"), None]);
        let out = match_grid(&g).unwrap().1;
        assert_eq!((out.name.as_str(), out.count),
            ("minecraft:copper_bulb", 4));
        let g = grid9(&[
            None, Some("waxed_oxidized_copper"), None,
            Some("waxed_oxidized_copper"), Some("blaze_rod"),
            Some("waxed_oxidized_copper"),
            None, Some("redstone"), None]);
        let out = match_grid(&g).unwrap().1;
        assert_eq!((out.name.as_str(), out.count),
            ("minecraft:waxed_oxidized_copper_bulb", 4));
    }

    #[test]
    fn station_outputs_audit() {
        // Smooth variants are furnace-only, never stonecut.
        for (input, smooth) in [
            ("stone", "minecraft:smooth_stone"),
            ("sandstone", "minecraft:smooth_sandstone"),
            ("red_sandstone", "minecraft:smooth_red_sandstone"),
        ] {
            assert!(!stonecut_results(input).iter()
                .any(|r| r.output.name == smooth), "{input}");
            assert_eq!(cook_result(RecipeKind::Smelting, input)
                .unwrap().output.name, smooth);
        }
        // Bedrock stonecutter keeps cobblestone -> stone bricks.
        assert!(stonecut_results("cobblestone").iter()
            .any(|r| r.output.name == "minecraft:stone_bricks"));
        // Waxed block name drops `_block`.
        assert_eq!(waxed_copper_variant("minecraft:copper_block")
            .as_deref(), Some("minecraft:waxed_copper"));
        assert_eq!(waxed_copper_variant("minecraft:exposed_copper")
            .as_deref(), Some("minecraft:waxed_exposed_copper"));
        assert_eq!(waxed_copper_variant("minecraft:copper"), None);
        // Nether wood is not fuel; overworld wood still is.
        for item in ["crimson_planks", "warped_slab",
                     "crimson_door", "warped_sign",
                     "crimson_stairs", "warped_fence"] {
            assert_eq!(fuel_ticks(&format!("minecraft:{item}")), 0,
                "{item}");
        }
        assert_eq!(fuel_ticks("minecraft:oak_planks"), 300);
        // Planner grid caps.
        assert_eq!(book_copy_plan("minecraft:written_book", 64, 0),
            Some(8));
    }
}

// BH horizon-items wiring lane: flowers stew_effect +
// firework dye/shape consumed by the real crafting path
// (match_grid / consume_grid / plan_recipe_book_craft),
// not by dead wrappers. No cargo in this lane; these
// tests are for the integrator run.
#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_flowers_firework_wiring {
    use super::*;

    fn grid9(items: &[Option<&str>]) -> Vec<Option<Stack>> {
        let mut g: Vec<Option<Stack>> = items.iter()
            .map(|i| i.map(|n| Stack::new(&s(n), 1))).collect();
        g.resize(9, None);
        g
    }

    #[test]
    fn stew_rows_come_from_horizon_flower_table() {
        // 16 effective-1.21.50 BDS rows: every Horizon
        // flower except post-1.21.50 golden_dandelion
        // crafts a stew in the grid, torchflower and both
        // eyeblossoms included (aux 10/11/12).
        assert_eq!(stew_craft_flowers().count(), 16);
        assert_eq!(recipes().iter()
            .filter(|r| r.output.name
                == "minecraft:suspicious_stew")
            .count(), 16);
        for (flower, _, _) in
            horizon_items::flowers::FLOWER_STEW_EFFECTS
        {
            let g = grid9(&[Some("brown_mushroom"),
                Some("red_mushroom"), Some("bowl"),
                Some(short_name(flower))]);
            let out = match_grid(&g).map(|(_, o)| o.name);
            if flower == horizon_items::flowers::STEW_POST_12150_FLOWER {
                assert_ne!(out.as_deref(),
                    Some("minecraft:suspicious_stew"),
                    "{flower}");
            } else {
                assert_eq!(out.as_deref(),
                    Some("minecraft:suspicious_stew"),
                    "{flower}");
            }
        }
        // Rabbit stew has both BDS mushroom rows.
        assert_eq!(recipes().iter()
            .filter(|r| r.output.name
                == "minecraft:rabbit_stew")
            .count(), 2);
        assert!(recipe_by_id(
            "minecraft:rabbit_stew_from_red_mushroom")
            .is_some());
        // Recipe-book plan for a stew row passes the
        // Horizon flower gate.
        let recipe = recipe_by_id(
            "minecraft:suspicious_stew_from_wither_rose")
            .unwrap();
        let avail = vec![
            ("minecraft:brown_mushroom".to_string(), 1),
            ("minecraft:red_mushroom".to_string(), 1),
            ("minecraft:bowl".to_string(), 1),
            ("minecraft:wither_rose".to_string(), 1)];
        let plan = plan_recipe_book_craft(
            recipe, 3, &avail, 1, true).unwrap();
        assert_eq!(plan.output.name,
            "minecraft:suspicious_stew");
    }

    #[test]
    fn firework_star_special_composition() {
        // Single dye: star meta = Bedrock legacy dye id
        // (blue 4, catalog form), not the Horizon id 11.
        let g = grid9(&[Some("gunpowder"), Some("blue_dye")]);
        let (_, out) = match_grid(&g).unwrap();
        assert_eq!((out.name.as_str(), out.meta),
            ("minecraft:firework_star", 4));
        // Multi-dye + shape + trail + twinkle.
        let g = grid9(&[Some("gunpowder"), Some("red_dye"),
            Some("white_dye"), Some("gold_nugget"),
            Some("diamond"), Some("glowstone_dust")]);
        let (recipe, out) = match_grid(&g).unwrap();
        assert_eq!((out.name.as_str(), out.meta),
            ("minecraft:firework_star", 1));
        // Consume eats the validated composition, not
        // the representative row's red-dye input alone.
        let mut g = g;
        let recipe = recipe.clone();
        consume_grid(&mut g, &recipe);
        assert!(g.iter().all(|c| c.is_none()));
        // No dye, two gunpowder, two shapes: no star.
        for bad in [
            grid9(&[Some("gunpowder"), Some("diamond")]),
            grid9(&[Some("gunpowder"), Some("gunpowder"),
                Some("red_dye")]),
            grid9(&[Some("gunpowder"), Some("red_dye"),
                Some("feather"), Some("gold_nugget")]),
            grid9(&[Some("gunpowder"), Some("red_dye"),
                Some("diamond"), Some("diamond")]),
        ] {
            assert!(match_grid(&bad).map_or(true,
                |(_, o)| o.name != "minecraft:firework_star"));
        }
    }

    #[test]
    fn firework_fade_and_rocket_with_stars() {
        // Fade: star + dye keeps the star's colour meta.
        let mut star = Stack::new("minecraft:firework_star", 1);
        star.meta = 11;
        let g = vec![Some(star), Some(Stack::new(
            "minecraft:white_dye", 1)), None, None, None,
            None, None, None, None];
        let (_, out) = match_grid(&g).unwrap();
        assert_eq!((out.name.as_str(), out.meta),
            ("minecraft:firework_star", 11));
        // Rocket with stars: paper + 2 gunpowder + star.
        let g = grid9(&[Some("paper"), Some("gunpowder"),
            Some("gunpowder"), Some("firework_star")]);
        let (recipe, out) = match_grid(&g).unwrap();
        assert_eq!((out.name.as_str(), out.count),
            ("minecraft:firework_rocket", 3));
        let mut g = g;
        let recipe = recipe.clone();
        consume_grid(&mut g, &recipe);
        assert!(g.iter().all(|c| c.is_none()));
        // 4 gunpowder is not a flight duration.
        let g = grid9(&[Some("paper"), Some("gunpowder"),
            Some("gunpowder"), Some("gunpowder"),
            Some("gunpowder"), Some("firework_star")]);
        assert!(match_grid(&g).map_or(true,
            |(_, o)| o.name != "minecraft:firework_rocket"));
        // Plain rocket (no stars) still crafts + consumes
        // through the exact-input path.
        let g = grid9(&[Some("paper"), Some("gunpowder")]);
        let (recipe, out) = match_grid(&g).unwrap();
        assert_eq!(out.name, "minecraft:firework_rocket");
        let mut g = g;
        let recipe = recipe.clone();
        consume_grid(&mut g, &recipe);
        assert!(g.iter().all(|c| c.is_none()));
    }

    #[test]
    fn firework_generic_dye_meta_colours_star_and_fade() {
        // Legacy generic `dye` aux 1 = red (reversed
        // legacy order, as at the loom): gunpowder + dye
        // crafts a red star (meta 1, carrier colour [1])
        // instead of refusing at this boundary alone.
        let mut dye = Stack::new("minecraft:dye", 1);
        dye.meta = 1;
        let g = vec![Some(Stack::new(
            "minecraft:gunpowder", 1)), Some(dye),
            None, None, None, None, None, None, None];
        let (_, out) = match_grid(&g).unwrap();
        assert_eq!((out.name.as_str(), out.meta),
            ("minecraft:firework_star", 1));
        let data = star_nbt_explosion(
            out.nbt_bytes().unwrap()).unwrap();
        assert_eq!(data.color_bytes(), Some(vec![1]));
        // Fade with generic dye aux 19 (white): fade
        // byte 15, input star colour kept.
        let mut star = Stack::new("minecraft:firework_star", 1);
        star.meta = 1;
        let mut dye = Stack::new("minecraft:dye", 1);
        dye.meta = 19;
        let g = vec![Some(star), Some(dye),
            None, None, None, None, None, None, None];
        let (_, out) = match_grid(&g).unwrap();
        let data = star_nbt_explosion(
            out.nbt_bytes().unwrap()).unwrap();
        assert_eq!(data.fade_bytes(), Some(vec![15]));
        // Aux past 19 is no dye: no star minted.
        let mut dye = Stack::new("minecraft:dye", 1);
        dye.meta = 20;
        let g = vec![Some(Stack::new(
            "minecraft:gunpowder", 1)), Some(dye),
            None, None, None, None, None, None, None];
        assert!(match_grid(&g).map_or(true,
            |(_, o)| o.name != "minecraft:firework_star"));
    }
}

// BH crafting lane (2026-12-16): NBT carrier wiring.
// No cargo in this lane; tests are for the integrator run.
#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_crafting_nbt_carrier {
    use super::*;

    fn grid9(items: &[Option<&str>]) -> Vec<Option<Stack>> {
        let mut g: Vec<Option<Stack>> = items.iter()
            .map(|i| i.map(|n| Stack::new(&s(n), 1))).collect();
        g.resize(9, None);
        g
    }

    #[test]
    fn star_carrier_round_trips_shape_trail_twinkle() {
        // Multi-dye + star shape + trail + twinkle.
        let g = grid9(&[Some("gunpowder"), Some("red_dye"),
            Some("white_dye"), Some("gold_nugget"),
            Some("diamond"), Some("glowstone_dust")]);
        let (_, out) = match_grid(&g).unwrap();
        let data = star_nbt_explosion(
            out.nbt_bytes().expect("star carries NBT"))
            .expect("carrier parses");
        assert_eq!(data, BedrockFireworkExplosion::
            from_carrier_fields_optional(
                vec![1, 15], Some(Vec::new()), Some(2),
                Some(true), Some(true)).unwrap());
        // Representative row (gunpowder + red dye) matches
        // plain first and still carries its explosion.
        let g = grid9(&[Some("gunpowder"), Some("red_dye")]);
        let (_, out) = match_grid(&g).unwrap();
        assert_eq!(star_nbt_explosion(
            out.nbt_bytes().unwrap()).unwrap().color_bytes(),
            Some(vec![1]));
        // Differently flavoured stars never merge.
        let g = grid9(&[Some("gunpowder"), Some("blue_dye")]);
        let (_, blue) = match_grid(&g).unwrap();
        assert!(!out.same_item(&blue));
    }

    #[test]
    fn fade_preserves_and_rocket_embeds_explosions() {
        let g = grid9(&[Some("gunpowder"), Some("blue_dye"),
            Some("feather"), Some("diamond")]);
        let (_, star) = match_grid(&g).unwrap();
        // Fade with white dye keeps colour/shape/trail.
        let mut g = vec![Some(star), Some(Stack::new(
            "minecraft:white_dye", 1))];
        g.resize(9, None);
        let (_, faded) = match_grid(&g).unwrap();
        let data = star_nbt_explosion(
            faded.nbt_bytes().unwrap()).unwrap();
        assert_eq!(data.color_bytes(), Some(vec![4]));
        assert_eq!(data.fade_bytes(), Some(vec![15]));
        assert_eq!(data.shape.bedrock_type(), 4);
        assert!(data.trail);
        // Rocket with that star: flight 2, one explosion.
        let mut g = vec![
            Some(Stack::new("minecraft:paper", 1)),
            Some(Stack::new("minecraft:gunpowder", 1)),
            Some(Stack::new("minecraft:gunpowder", 1)),
            Some(faded)];
        g.resize(9, None);
        let (recipe, rocket) = match_grid(&g).unwrap();
        let nbt = rocket.nbt_bytes().expect("rocket NBT");
        assert_eq!(rocket_nbt_flight(nbt), Some(2));
        let explosions = rocket_nbt_explosions(nbt).unwrap();
        assert_eq!(explosions.len(), 1);
        assert_eq!(explosions[0].color_bytes(), Some(vec![4]));
        assert_eq!(explosions[0].fade_bytes(), Some(vec![15]));
        // Consume still eats the validated composition.
        let recipe = recipe.clone();
        consume_grid(&mut g, &recipe);
        assert!(g.iter().all(|c| c.is_none()));
        // Plain rocket carries flight, no explosions.
        let g = grid9(&[Some("paper"), Some("gunpowder"),
            Some("gunpowder"), Some("gunpowder")]);
        let (_, rocket) = match_grid(&g).unwrap();
        let nbt = rocket.nbt_bytes().unwrap();
        assert_eq!(rocket_nbt_flight(nbt), Some(3));
        assert_eq!(rocket_nbt_explosions(nbt),
                   Some(Vec::new()));
    }

    #[test]
    fn malformed_star_carrier_refuses_never_flattens() {
        let mut star = Stack::new("minecraft:firework_star", 1);
        star.meta = 11;
        star.nbt = Some(vec![10, 0, 0, 99]);
        let mut g = vec![Some(star.clone()),
            Some(Stack::new("minecraft:white_dye", 1))];
        g.resize(9, None);
        assert!(match_grid(&g).map_or(true,
            |(_, o)| o.name != "minecraft:firework_star"));
        // Rocket with a malformed star: no craft, and
        // consume of the representative row eats nothing.
        let mut g = vec![
            Some(Stack::new("minecraft:paper", 1)),
            Some(Stack::new("minecraft:gunpowder", 1)),
            Some(star)];
        g.resize(9, None);
        assert!(match_grid(&g).map_or(true,
            |(_, o)| o.name != "minecraft:firework_rocket"));
        let recipe = recipe_by_id(
            "minecraft:firework_rocket").unwrap().clone();
        consume_grid(&mut g, &recipe);
        assert_eq!(g.iter().flatten().count(), 3);
    }

    #[test]
    fn stew_carrier_holds_horizon_effect() {
        let g = grid9(&[Some("brown_mushroom"),
            Some("red_mushroom"), Some("bowl"),
            Some("poppy")]);
        let (_, out) = match_grid(&g).unwrap();
        let (effect, ticks) =
            suspicious_stew_effect("minecraft:poppy").unwrap();
        assert_eq!(
            stew_nbt_effect(out.nbt_bytes().unwrap()),
            Some((crate::packets::effect_id(effect).unwrap(),
                  ticks)));
        // Recipe-book plan carries the same effect.
        let recipe = recipe_by_id(
            "minecraft:suspicious_stew_from_wither_rose")
            .unwrap();
        let avail = vec![
            ("minecraft:brown_mushroom".to_string(), 1),
            ("minecraft:red_mushroom".to_string(), 1),
            ("minecraft:bowl".to_string(), 1),
            ("minecraft:wither_rose".to_string(), 1)];
        let plan = plan_recipe_book_craft(
            recipe, 3, &avail, 1, true).unwrap();
        let (effect, ticks) = suspicious_stew_effect(
            "minecraft:wither_rose").unwrap();
        assert_eq!(
            stew_nbt_effect(plan.output.nbt_bytes().unwrap()),
            Some((crate::packets::effect_id(effect).unwrap(),
                  ticks)));
        // Decoders refuse garbage instead of guessing.
        assert_eq!(stew_nbt_effect(&[10, 0, 0, 0]), None);
        assert_eq!(rocket_nbt_flight(&[]), None);
        assert_eq!(star_nbt_explosion(&[1, 2, 3]), None);
    }

    #[test]
    fn dyeing_preserves_carrier_and_refuses_malformed() {
        // Well-formed root compound {x: 5} standing in
        // for shulker contents / display-name NBT.
        let carrier = vec![10, 0, 0, 1, 0, 1, b'x', 5, 0];
        let mut shulker =
            Stack::new("minecraft:shulker_box", 1);
        shulker.nbt = Some(carrier.clone());
        let mut g = vec![Some(shulker),
            Some(Stack::new("minecraft:red_dye", 1))];
        g.resize(9, None);
        let (_, out) = match_grid(&g).unwrap();
        assert_eq!(out.name, "minecraft:red_shulker_box");
        assert_eq!(out.nbt_bytes(), Some(&carrier[..]));
        // Malformed contents carrier: no craft at all,
        // never a plain dyed box with contents deleted.
        let mut bad =
            Stack::new("minecraft:shulker_box", 1);
        bad.nbt = Some(vec![10, 0, 0, 99]);
        let mut g = vec![Some(bad),
            Some(Stack::new("minecraft:red_dye", 1))];
        g.resize(9, None);
        assert!(match_grid(&g).is_none());
        // Filled + named bundle: contents AND carrier.
        let mut bundle = Stack::with_bundle(
            "minecraft:bundle", 1, 0,
            vec![Stack::new("minecraft:diamond", 3)]);
        bundle.nbt = Some(carrier.clone());
        let mut g = vec![Some(bundle),
            Some(Stack::new("minecraft:blue_dye", 1))];
        g.resize(9, None);
        let (_, out) = match_grid(&g).unwrap();
        assert_eq!(out.name, "minecraft:blue_bundle");
        assert_eq!(out.bundle_contents().len(), 1);
        assert_eq!(out.nbt_bytes(), Some(&carrier[..]));
    }

    #[test]
    fn unstackable_carrier_outputs_cap_at_one() {
        // Stew preview: 4-deep cells still preview one
        // stew (max stack 1), never a count-4 carrier.
        let mut g: Vec<Option<Stack>> = [
            "minecraft:brown_mushroom",
            "minecraft:red_mushroom",
            "minecraft:bowl", "minecraft:poppy",
        ].iter().map(|n| Some(Stack::new(n, 4))).collect();
        g.resize(9, None);
        let (_, total, times) = crafting_preview(&g).unwrap();
        assert_eq!((total.count, times), (1, 1));
        assert!(total.nbt_bytes().is_some());
        // Recipe-book auto plan likewise: one craft,
        // one stew, single-unit consumption.
        let recipe = recipe_by_id(
            "minecraft:suspicious_stew").unwrap();
        let avail = vec![
            ("minecraft:brown_mushroom".to_string(), 4),
            ("minecraft:red_mushroom".to_string(), 4),
            ("minecraft:bowl".to_string(), 4),
            ("minecraft:poppy".to_string(), 4)];
        let plan = plan_recipe_book_craft(
            recipe, 3, &avail, 1, true).unwrap();
        assert_eq!(plan.crafts, 1);
        assert_eq!(plan.output.count, 1);
        assert!(plan.consume.iter()
            .all(|(_, count)| *count == 1));
    }

    #[test]
    fn smithing_stack_keeps_base_meta_and_carrier() {
        let carrier = vec![10, 0, 0, 1, 0, 1, b'x', 5, 0];
        let mut base =
            Stack::new("minecraft:diamond_sword", 1);
        base.meta = 37;
        base.nbt = Some(carrier.clone());
        let (_, out) = smithing_result_output_stack(
            "netherite_upgrade_smithing_template",
            &base, "netherite_ingot").unwrap();
        assert_eq!(out.name, "minecraft:netherite_sword");
        assert_eq!(out.meta, 37);
        assert_eq!(out.nbt_bytes(), Some(&carrier[..]));
        base.nbt = Some(vec![10, 0, 0, 99]);
        assert!(smithing_result_output_stack(
            "netherite_upgrade_smithing_template",
            &base, "netherite_ingot").is_none());
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_carrier_consistency {
    use super::*;

    fn grid9(items: &[Option<Stack>]) -> Vec<Option<Stack>> {
        let mut g: Vec<Option<Stack>> = items.to_vec();
        g.resize(9, None);
        g
    }

    #[test]
    fn empty_carrier_identity_is_normalised() {
        // Direct field writes of Some(empty), as a
        // conversion site can produce, read as no
        // carrier in equality AND merge identity.
        let mut empty = Stack::new("minecraft:bundle", 1);
        empty.bundle = Some(Box::new(Vec::new()));
        empty.nbt = Some(Vec::new());
        let plain = Stack::new("minecraft:bundle", 1);
        assert_eq!(empty, plain);
        assert!(empty.same_item(&plain));
        // Recursively inside bundle contents.
        let mut inner = Stack::new("minecraft:stone", 3);
        inner.nbt = Some(Vec::new());
        let a = Stack::with_bundle("minecraft:bundle", 1, 0,
            vec![inner]);
        let b = Stack::with_bundle("minecraft:bundle", 1, 0,
            vec![Stack::new("minecraft:stone", 3)]);
        assert_eq!(a, b);
        assert!(a.same_item(&b));
        // Real differences still differ: content count,
        // carrier bytes, stack count (equality only).
        let c = Stack::with_bundle("minecraft:bundle", 1, 0,
            vec![Stack::new("minecraft:stone", 4)]);
        assert!(!a.same_item(&c));
        let named = Stack::new("minecraft:bundle", 1)
            .with_nbt(Some(vec![10, 0, 0, 1, 0, 1, b'x', 5, 0]));
        assert!(!named.same_item(&plain));
        assert_ne!(named, plain);
        assert!(Stack::new("minecraft:stone", 2)
            .same_item(&Stack::new("minecraft:stone", 5)));
        assert_ne!(Stack::new("minecraft:stone", 2),
                   Stack::new("minecraft:stone", 5));
    }

    #[test]
    fn fade_preserves_non_firework_root_fields() {
        // Crafted blue star, then a display-name-like
        // root field spliced in before the root end.
        let g = grid9(&[
            Some(Stack::new("minecraft:gunpowder", 1)),
            Some(Stack::new("minecraft:blue_dye", 1))]);
        let (_, mut star) = match_grid(&g).unwrap();
        let mut carrier = star.nbt_bytes().unwrap().to_vec();
        carrier.pop();
        carrier.extend_from_slice(&[1, 0, 1, b'x', 5, 0]);
        star.nbt = Some(carrier);
        let g = grid9(&[Some(star),
            Some(Stack::new("minecraft:white_dye", 1))]);
        let (_, faded) = match_grid(&g).unwrap();
        let data = star_nbt_explosion(
            faded.nbt_bytes().unwrap()).unwrap();
        assert_eq!(data.color_bytes(), Some(vec![4]));
        assert_eq!(data.fade_bytes(), Some(vec![15]));
        let root = nbt_carrier_root(faded.nbt_bytes().unwrap())
            .unwrap();
        assert_eq!(root.tag.get("x"), Some(&NbtTag::Byte(5)));
        // Meta-only named star (no FireworksItem):
        // explosion from the colour meta, name field
        // still preserved through the fade.
        let mut star = Stack::new("minecraft:firework_star", 1);
        star.meta = 4;
        star.nbt = Some(vec![10, 0, 0, 1, 0, 1, b'x', 5, 0]);
        let g = grid9(&[Some(star),
            Some(Stack::new("minecraft:red_dye", 1))]);
        let (_, faded) = match_grid(&g).unwrap();
        let data = star_nbt_explosion(
            faded.nbt_bytes().unwrap()).unwrap();
        assert_eq!(data.color_bytes(), Some(vec![4]));
        assert_eq!(data.fade_bytes(), Some(vec![1]));
        let root = nbt_carrier_root(faded.nbt_bytes().unwrap())
            .unwrap();
        assert_eq!(root.tag.get("x"), Some(&NbtTag::Byte(5)));
    }

    #[test]
    fn recipe_output_and_transforms_carry_exactly() {
        // A flavoured row keeps meta + bundle + NBT
        // through the record path, as the synthetic
        // fallback clone would.
        let carrier = vec![10, 0, 0, 1, 0, 1, b'x', 5, 0];
        let mut recipe =
            recipe_by_id("minecraft:stick").unwrap().clone();
        recipe.output.meta = 7;
        recipe.output.bundle = Some(Box::new(
            vec![Stack::new("minecraft:diamond", 2)]));
        recipe.output.nbt = Some(carrier.clone());
        let out = recipe_output(&recipe);
        assert_eq!(out.meta, 7);
        assert_eq!(out.bundle_contents().len(), 1);
        assert_eq!(out.nbt_bytes(), Some(&carrier[..]));
        // Smithing takes the base carrier exactly,
        // bundle field included; a plain base yields a
        // plain upgrade.
        let mut base =
            Stack::new("minecraft:diamond_sword", 1);
        base.bundle = Some(Box::new(
            vec![Stack::new("minecraft:diamond", 1)]));
        base.nbt = Some(carrier.clone());
        let (_, out) = smithing_result_output_stack(
            "netherite_upgrade_smithing_template",
            &base, "netherite_ingot").unwrap();
        assert_eq!(out.bundle_contents().len(), 1);
        assert_eq!(out.nbt_bytes(), Some(&carrier[..]));
        let plain = Stack::new("minecraft:diamond_sword", 1);
        let (_, out) = smithing_result_output_stack(
            "netherite_upgrade_smithing_template",
            &plain, "netherite_ingot").unwrap();
        assert!(out.bundle_is_empty());
        assert!(out.nbt_bytes().is_none());
        // Dyeing a plain shulker yields a plain box.
        let g = grid9(&[
            Some(Stack::new("minecraft:shulker_box", 1)),
            Some(Stack::new("minecraft:red_dye", 1))]);
        let (_, out) = match_grid(&g).unwrap();
        assert_eq!(out.name, "minecraft:red_shulker_box");
        assert!(out.nbt_bytes().is_none());
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_recipe_nbt_audit {
    use super::*;

    fn grid9(items: &[Option<Stack>]) -> Vec<Option<Stack>> {
        let mut g: Vec<Option<Stack>> = items.to_vec();
        g.resize(9, None);
        g
    }

    #[test]
    fn empty_carrier_copies_normalise_raw_fields() {
        // Direct pub-field writes of Some(empty), as a
        // conversion site can produce: every transform
        // copy must emit None, not propagate the empty
        // form the constructors refuse to mint.
        let mut bundle = Stack::new("minecraft:bundle", 1);
        bundle.bundle = Some(Box::new(Vec::new()));
        bundle.nbt = Some(Vec::new());
        let g = grid9(&[Some(bundle),
            Some(Stack::new("minecraft:red_dye", 1))]);
        let (_, out) = match_grid(&g).unwrap();
        assert_eq!(out.name, "minecraft:red_bundle");
        assert!(out.bundle.is_none());
        assert!(out.nbt.is_none());
        // Smithing base with empty carrier form.
        let mut base =
            Stack::new("minecraft:diamond_sword", 1);
        base.bundle = Some(Box::new(Vec::new()));
        base.nbt = Some(Vec::new());
        let (_, out) = smithing_result_output_stack(
            "netherite_upgrade_smithing_template",
            &base, "netherite_ingot").unwrap();
        assert!(out.bundle.is_none());
        assert!(out.nbt.is_none());
        // recipe_output: record path and synthetic
        // fallback agree on the normalised form.
        let mut recipe =
            recipe_by_id("minecraft:stick").unwrap().clone();
        recipe.output.bundle =
            Some(Box::new(Vec::new()));
        recipe.output.nbt = Some(Vec::new());
        let out = recipe_output(&recipe);
        assert!(out.bundle.is_none());
        assert!(out.nbt.is_none());
        recipe.id =
            "minecraft:no_such_recipe_audit".to_string();
        let out = recipe_output(&recipe);
        assert!(out.bundle.is_none());
        assert!(out.nbt.is_none());
    }

    #[test]
    fn duplicate_or_invalid_nbt_refuses() {
        // Root compound {x: 5, x: 6}: duplicate field
        // names are malformed; no first-wins guessing.
        let dup = vec![
            10, 0, 0,
            1, 0, 1, b'x', 5,
            1, 0, 1, b'x', 6,
            0,
        ];
        assert!(nbt_carrier_root(&dup).is_none());
        assert_eq!(stew_nbt_effect(&dup), None);
        assert_eq!(star_nbt_explosion(&dup), None);
        // A dye source carrying it refuses the craft,
        // same as any malformed carrier.
        let mut shulker =
            Stack::new("minecraft:shulker_box", 1);
        shulker.nbt = Some(dup.clone());
        let g = grid9(&[Some(shulker),
            Some(Stack::new("minecraft:red_dye", 1))]);
        assert!(match_grid(&g).is_none());
        // Smithing base likewise.
        let mut base =
            Stack::new("minecraft:diamond_sword", 1);
        base.nbt = Some(dup);
        assert!(smithing_result_output_stack(
            "netherite_upgrade_smithing_template",
            &base, "netherite_ingot").is_none());
        // Empty list with an element tag past 12 is
        // malformed even though it holds no items:
        // Fireworks { Explosions: list<99> [], Flight: 1 }.
        let mut bad_list = vec![10, 0, 0];
        bad_list.extend_from_slice(&[10, 0, 9]);
        bad_list.extend_from_slice(b"Fireworks");
        bad_list.extend_from_slice(&[9, 0, 10]);
        bad_list.extend_from_slice(b"Explosions");
        bad_list.push(99);
        bad_list.extend_from_slice(&0i32.to_le_bytes());
        bad_list.extend_from_slice(&[1, 0, 6]);
        bad_list.extend_from_slice(b"Flight");
        bad_list.extend_from_slice(&[1, 0, 0]);
        assert_eq!(rocket_nbt_explosions(&bad_list), None);
        assert_eq!(rocket_nbt_flight(&bad_list), None);
    }

    #[test]
    fn coloured_shulker_redye_unproven_refuses() {
        // No dye row or tag expansion covers a coloured
        // shulker box, so re-dyeing is not guessed:
        // coloured box + dye matches nothing, carrier
        // or not.
        let g = grid9(&[
            Some(Stack::new(
                "minecraft:red_shulker_box", 1)),
            Some(Stack::new("minecraft:blue_dye", 1))]);
        assert!(match_grid(&g).is_none());
        // Bundles differ: the any-colour tag is
        // modelled, so a coloured bundle re-dyes and
        // keeps its contents.
        let filled = Stack::with_bundle(
            "minecraft:red_bundle", 1, 0,
            vec![Stack::new("minecraft:diamond", 2)]);
        let g = grid9(&[Some(filled),
            Some(Stack::new("minecraft:blue_dye", 1))]);
        let (_, out) = match_grid(&g).unwrap();
        assert_eq!(out.name, "minecraft:blue_bundle");
        assert_eq!(out.bundle_contents().len(), 1);
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_registry_name_consistency {
    use super::*;

    #[test]
    fn log_tag_names_only_registry_forms() {
        // Smoker log slots accept every real #logs form
        // (overworld log/wood, nether stem/hyphae,
        // stripped included) and no invented cross-form:
        // the old expansion generated all four forms for
        // all twelve woods, so `oak_stem`, `crimson_log`
        // and `bamboo_log` matched as logs although none
        // exists in the Bedrock 1.21.50 registry.
        let smoker = recipes().iter()
            .find(|r| r.output.name == "minecraft:smoker")
            .unwrap();
        for real in ["oak_log", "stripped_oak_wood",
                     "pale_oak_log", "mangrove_wood",
                     "crimson_stem", "stripped_warped_hyphae"] {
            assert!(ingredient_matches(
                smoker, "minecraft:oak_log",
                &format!("minecraft:{real}")), "{real}");
        }
        for invented in ["oak_stem", "stripped_oak_hyphae",
                         "crimson_log", "warped_wood",
                         "bamboo_log", "bamboo_stem",
                         "bamboo_block"] {
            assert!(!ingredient_matches(
                smoker, "minecraft:oak_log",
                &format!("minecraft:{invented}")),
                "{invented}");
        }
        // The Horizon record itself carries only the 44
        // real forms (9 overworld woods x log/wood x
        // stripped/plain + 2 nether woods x stem/hyphae
        // x stripped/plain), not the old 96.
        let record = horizon_recipe(smoker).unwrap();
        let log_slots: Vec<_> = record_ingredients(record)
            .into_iter()
            .filter(|ing| ing.order.iter()
                .any(|n| n == "minecraft:oak_log"))
            .collect();
        assert_eq!(log_slots.len(), 4);
        for slot in log_slots {
            assert_eq!(slot.items.len(), 44);
        }
    }

    #[test]
    fn fuel_accepts_bedrock_bare_names() {
        // Live Bedrock registry names for the oak forms
        // and the note block; the suffix/Java-spelling
        // arms missed all three, so they would not burn
        // in a furnace although every other wood's
        // fence gate/trapdoor does.
        assert_eq!(fuel_ticks("minecraft:fence_gate"), 300);
        assert_eq!(fuel_ticks("minecraft:trapdoor"), 300);
        assert_eq!(fuel_ticks("minecraft:noteblock"), 300);
        // Neighbours unchanged: other woods still burn,
        // nether wood and metal trapdoors still do not.
        assert_eq!(
            fuel_ticks("minecraft:spruce_fence_gate"), 300);
        assert_eq!(
            fuel_ticks("minecraft:spruce_trapdoor"), 300);
        assert_eq!(
            fuel_ticks("minecraft:crimson_trapdoor"), 0);
        assert_eq!(
            fuel_ticks("minecraft:warped_fence_gate"), 0);
        assert_eq!(fuel_ticks("minecraft:iron_trapdoor"), 0);
        assert_eq!(
            fuel_ticks("minecraft:copper_trapdoor"), 0);
    }

    #[test]
    fn template_duplication_bases_are_registry_names() {
        // Plain `terracotta` is the Java name; the
        // Bedrock 1.21.50 registry item is
        // `hardened_clay` (the `s()` alias the
        // duplication recipe rows already go through).
        // The helper returned the unregistered name for
        // four trims, so a caller matching a held stack
        // against it could never find the base block.
        for trim in ["wayfinder", "shaper", "raiser",
                     "host"] {
            assert_eq!(
                template_duplication_base(&format!(
                    "minecraft:{trim}_armor_trim_smithing_template")),
                Some("minecraft:hardened_clay"), "{trim}");
        }
        // Every duplicable template: the base is a
        // registered item and is exactly the base
        // input of its live duplication recipe row.
        let table = include_str!("../data/item_table.txt");
        let registered: std::collections::HashSet<&str> =
            table.lines()
                .filter_map(|l| l.split(',').next())
                .collect();
        let templates = [
            "netherite_upgrade_smithing_template",
            "sentry_armor_trim_smithing_template",
            "dune_armor_trim_smithing_template",
            "coast_armor_trim_smithing_template",
            "wild_armor_trim_smithing_template",
            "ward_armor_trim_smithing_template",
            "eye_armor_trim_smithing_template",
            "vex_armor_trim_smithing_template",
            "tide_armor_trim_smithing_template",
            "snout_armor_trim_smithing_template",
            "rib_armor_trim_smithing_template",
            "spire_armor_trim_smithing_template",
            "wayfinder_armor_trim_smithing_template",
            "shaper_armor_trim_smithing_template",
            "silence_armor_trim_smithing_template",
            "raiser_armor_trim_smithing_template",
            "host_armor_trim_smithing_template",
            "flow_armor_trim_smithing_template",
            "bolt_armor_trim_smithing_template",
        ];
        for template in templates {
            let base = template_duplication_base(
                &format!("minecraft:{template}"))
                .unwrap_or_else(|| panic!("{template}"));
            assert!(registered.contains(base),
                "{template}: unregistered base {base}");
            let row = recipes().iter()
                .find(|r| r.id == format!(
                    "minecraft:{template}_copy"))
                .unwrap_or_else(|| panic!("{template} row"));
            assert!(row.inputs.iter()
                .any(|(n, _)| n == base),
                "{template}: row inputs {:?} lack {base}",
                row.inputs);
        }
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_firework_namespace_audit {
    use super::*;

    fn grid9(items: &[&str]) -> Vec<Option<Stack>> {
        let mut g: Vec<Option<Stack>> = items.iter()
            .map(|n| Some(Stack::new(n, 1))).collect();
        g.resize(9, None);
        g
    }

    #[test]
    fn foreign_namespace_firework_cells_refuse() {
        // Star: foreign gunpowder or dye crafted a
        // vanilla star by short name, although
        // `ingredient_matches` rejects foreign
        // namespaces everywhere else.
        for items in [
            ["other:gunpowder", "minecraft:red_dye"],
            ["minecraft:gunpowder", "other:red_dye"],
            ["minecraft:other:gunpowder",
             "minecraft:red_dye"],
        ] {
            assert!(match_grid(&grid9(&items)).is_none(),
                "{items:?}");
        }
        // Fade: foreign star or fade dye.
        for items in [
            ["other:firework_star", "minecraft:blue_dye"],
            ["minecraft:firework_star", "other:blue_dye"],
        ] {
            assert!(match_grid(&grid9(&items)).is_none(),
                "{items:?}");
        }
        // Rocket with stars: foreign paper, gunpowder
        // or star.
        for items in [
            ["other:paper", "minecraft:gunpowder",
             "minecraft:firework_star"],
            ["minecraft:paper", "other:gunpowder",
             "minecraft:firework_star"],
            ["minecraft:paper", "minecraft:gunpowder",
             "other:firework_star"],
        ] {
            assert!(match_grid(&grid9(&items)).is_none(),
                "{items:?}");
        }
    }

    #[test]
    fn foreign_firework_grid_consumes_nothing() {
        // `consume_grid` re-validates through
        // `firework_special`: a foreign composition
        // must leave every cell untouched.
        let recipe =
            recipe_by_id("minecraft:firework_star").unwrap();
        let mut g = grid9(&["other:gunpowder",
                            "minecraft:red_dye"]);
        assert!(consume_grid(&mut g, recipe).is_empty());
        assert_eq!(g[0].as_ref().unwrap().count, 1);
        assert_eq!(g[1].as_ref().unwrap().count, 1);
    }

    #[test]
    fn canonical_and_bare_firework_cells_still_craft() {
        // The guard refuses only foreign namespaces:
        // canonical and bare spellings (the forms the
        // plain matcher canonicalises) still craft.
        let (_, out) = match_grid(&grid9(&[
            "minecraft:gunpowder",
            "minecraft:red_dye"])).unwrap();
        assert_eq!(out.name, "minecraft:firework_star");
        let (_, out) = match_grid(&grid9(&[
            "paper", "gunpowder", "firework_star"]))
            .unwrap();
        assert_eq!(out.name, "minecraft:firework_rocket");
        let (_, out) = match_grid(&grid9(&[
            "minecraft:firework_star",
            "minecraft:blue_dye"])).unwrap();
        assert_eq!(out.name, "minecraft:firework_star");
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_station_namespace_audit {
    use super::*;

    #[test]
    fn foreign_namespace_station_inputs_refuse() {
        // `s()` stripped the namespace, so every station
        // matched a foreign stack by short name although
        // `ingredient_matches` rejects it in the grid.
        for input in ["other:raw_iron",
                      "minecraft:other:raw_iron"] {
            assert!(cook_result(RecipeKind::Smelting, input)
                .is_none(), "{input}");
            assert!(cook_result_output(
                RecipeKind::Smelting, input).is_none(),
                "{input}");
            assert!(cook_station_output(
                RecipeKind::Smelting, input).is_none(),
                "{input}");
        }
        assert!(campfire_result_output("other:beef")
            .is_none());
        for input in ["other:stone",
                      "minecraft:other:stone"] {
            assert!(stonecut_results(input).is_empty(),
                "{input}");
            assert!(stonecut_result_outputs(input)
                .is_empty(), "{input}");
            assert!(stonecut_recipe(input, 0).is_none(),
                "{input}");
            assert!(stonecut_recipe_output(input, 0)
                .is_none(), "{input}");
        }
        // Smithing: each slot independently foreign.
        let tpl = "minecraft:netherite_upgrade_smithing_template";
        let base = "minecraft:diamond_sword";
        let add = "minecraft:netherite_ingot";
        for (t, b, a) in [
            ("other:netherite_upgrade_smithing_template",
             base, add),
            (tpl, "other:diamond_sword", add),
            (tpl, base, "other:netherite_ingot"),
            (tpl, "minecraft:other:diamond_sword", add),
        ] {
            assert!(smithing_result(t, b, a).is_none(),
                "{t} {b} {a}");
            assert!(smithing_result_output(t, b, a)
                .is_none(), "{t} {b} {a}");
        }
    }

    #[test]
    fn foreign_smithing_base_carrier_never_upgrades() {
        // Carrier consistency: the stack variant carries
        // meta/NBT verbatim onto the upgrade, so a
        // foreign base must refuse outright rather than
        // mint a vanilla netherite sword wearing the
        // foreign stack's carrier (dyeing/fade already
        // refuse foreign names and malformed carriers).
        let mut foreign =
            Stack::new("other:diamond_sword", 1);
        foreign.meta = 37;
        foreign.nbt =
            Some(vec![10, 0, 0, 1, 0, 1, b'x', 5, 0]);
        assert!(smithing_result_output_stack(
            "netherite_upgrade_smithing_template",
            &foreign, "netherite_ingot").is_none());
        // Foreign template/addition with a real base too.
        let real = Stack::new("minecraft:diamond_sword", 1);
        assert!(smithing_result_output_stack(
            "other:netherite_upgrade_smithing_template",
            &real, "netherite_ingot").is_none());
        assert!(smithing_result_output_stack(
            "netherite_upgrade_smithing_template",
            &real, "other:netherite_ingot").is_none());
    }

    #[test]
    fn canonical_bare_and_alias_station_inputs_still_match() {
        // The guard refuses only foreign namespaces:
        // bare, canonical and `s()` alias spellings
        // resolve exactly as before.
        for input in ["raw_iron", "minecraft:raw_iron"] {
            assert_eq!(cook_result(
                RecipeKind::Smelting, input)
                .unwrap().output.name,
                "minecraft:iron_ingot", "{input}");
        }
        assert!(campfire_result_output(
            "minecraft:beef").is_some());
        assert!(!stonecut_results("stone").is_empty());
        assert!(!stonecut_results("minecraft:stone")
            .is_empty());
        // Alias: Java `bricks` is Bedrock `brick_block`
        // in the stonecut rows (via `s()`).
        assert!(!stonecut_results("minecraft:bricks")
            .is_empty());
        assert!(stonecut_results("other:bricks")
            .is_empty());
        let r = smithing_result(
            "netherite_upgrade_smithing_template",
            "minecraft:diamond_sword",
            "netherite_ingot").unwrap();
        assert_eq!(r.output.name,
            "minecraft:netherite_sword");
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_planner_namespace_audit {
    use super::*;

    #[test]
    fn foreign_namespace_planners_refuse() {
        // Every name-only planner matched by short
        // name: a foreign namespace resolved as
        // vanilla. `fuel_ticks` was reachable live
        // (furnace fuel slot / hopper / furnace tick
        // consumed `other:coal`); the rest are the
        // same `pub` boundary, pre-guarded or
        // caller-less today.
        assert_eq!(dye_color_id("other:red_dye"), None);
        assert_eq!(dye_color_id("other:bone_meal"), None);
        assert_eq!(
            dye_color_id("minecraft:other:red_dye"), None);
        // Banner: banner, dye and pattern item slots
        // independently foreign (banner_layer owner;
        // the local planner duplicate is deleted).
        use horizon_items::banner_layer as bl;
        assert!(!bl::bedrock_is_banner_item("other:banner"));
        assert!(!bl::bedrock_is_banner_item(
            "minecraft:other:banner"));
        assert_eq!(bl::bedrock_dye_item_color(
            "other:red_dye", 0), None);
        assert_eq!(bl::bedrock_pattern_item_pattern_meta(
            "other:creeper_banner_pattern", 0), None);
        // Map: map and addition slots.
        assert_eq!(map_plan("other:filled_map",
            "minecraft:paper", 2, false), None);
        assert_eq!(map_plan("minecraft:filled_map",
            "other:paper", 2, false), None);
        assert_eq!(map_plan("minecraft:filled_map",
            "other:empty_map", 2, false), None);
        assert_eq!(map_plan("minecraft:filled_map",
            "other:glass_pane", 2, false), None);
        assert_eq!(book_copy_plan(
            "other:written_book", 3, 0), None);
        assert_eq!(leather_dye_plan(
            "other:leather_helmet", 2), None);
        assert_eq!(waxed_copper_variant(
            "other:copper_block"), None);
        assert_eq!(waxed_copper_variant(
            "minecraft:other:copper_bulb"), None);
        // Fuel / cook XP: 0, never vanilla values.
        for item in ["other:coal", "other:lava_bucket",
                     "other:oak_planks",
                     "minecraft:other:coal"] {
            assert_eq!(fuel_ticks(item), 0, "{item}");
        }
        assert_eq!(cook_xp("other:iron_ingot"), 0.0);
        assert_eq!(cook_xp("other:terracotta"), 0.0);
        assert_eq!(template_duplication_base(
            "other:netherite_upgrade_smithing_template"),
            None);
        assert_eq!(suspicious_stew_effect(
            "other:poppy"), None);
        assert_eq!(suspicious_stew_effect(
            "minecraft:other:poppy"), None);
        assert_eq!(suspicious_stew_effect(
            "other:tulip"), None);
    }

    #[test]
    fn canonical_and_bare_planners_still_resolve() {
        // The guard refuses only foreign namespaces:
        // bare and exactly `minecraft:<name>` (the
        // forms the plain matcher canonicalises)
        // resolve exactly as before.
        assert_eq!(dye_color_id("minecraft:white_dye"),
            Some(0));
        assert_eq!(dye_color_id("white_dye"), Some(0));
        assert_eq!(dye_color_id("bone_meal"), Some(0));
        use horizon_items::banner_layer as bl;
        assert!(bl::bedrock_is_banner_item("banner"));
        assert_eq!(bl::bedrock_pattern_item_pattern_meta(
            "creeper_banner_pattern", 0), Some("creeper"));
        assert_eq!(bl::bedrock_dye_item_color("red_dye", 0),
            Some(14));
        assert_eq!(map_plan("filled_map", "paper",
            2, false), Some(MapPlan::Zoom { new_scale: 3 }));
        assert_eq!(map_plan("minecraft:filled_map",
            "minecraft:empty_map", 2, false),
            Some(MapPlan::Clone));
        assert_eq!(book_copy_plan("written_book", 3, 0),
            Some(3));
        assert_eq!(leather_dye_plan(
            "minecraft:leather_helmet", 2), Some(2));
        assert_eq!(leather_dye_plan(
            "leather_horse_armor", 1), Some(1));
        assert_eq!(waxed_copper_variant("copper_block")
            .as_deref(), Some("minecraft:waxed_copper"));
        assert_eq!(waxed_copper_variant(
            "minecraft:copper_bulb").as_deref(),
            Some("minecraft:waxed_copper_bulb"));
        assert_eq!(fuel_ticks("coal"), 1_600);
        assert_eq!(fuel_ticks("minecraft:coal"), 1_600);
        assert_eq!(fuel_ticks("minecraft:fence_gate"),
            300);
        assert_eq!(cook_xp("iron_ingot"), 0.7);
        assert_eq!(cook_xp("minecraft:iron_ingot"), 0.7);
        assert_eq!(template_duplication_base(
            "netherite_upgrade_smithing_template"),
            Some("minecraft:netherrack"));
        assert!(suspicious_stew_effect("dandelion")
            .is_some());
        assert!(suspicious_stew_effect("minecraft:poppy")
            .is_some());
        assert!(suspicious_stew_effect("minecraft:tulip")
            .is_some());
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_unlock_namespace_audit {
    use super::*;

    #[test]
    fn foreign_namespace_ingredient_unlocks_nothing() {
        // The old prefix guard refused `other:` but let
        // a second colon through: `s()`/`short_name`
        // took the last segment, so
        // `minecraft:other:oak_planks` unlocked every
        // oak-planks recipe as vanilla.
        for item in ["other:oak_planks",
                     "minecraft:other:oak_planks",
                     "minecraft::oak_planks",
                     "minecraft:oak_planks:extra",
                     ":oak_planks", "minecraft:", "",
                     "  other:oak_planks  "] {
            let mut u = RecipeUnlocks::new();
            assert!(u.unlock_for_ingredient(item).is_empty(),
                    "{item}");
            assert!(u.is_empty(), "{item}");
        }
        // The gated / toast / sync wrappers delegate to
        // the same boundary: no unlock, no toast, no
        // sync for a second-colon ingredient.
        let mut u = RecipeUnlocks::new();
        let (newly, toast) = u.unlock_for_ingredient_gated(
            "minecraft:other:oak_planks", true, true);
        assert!(newly.is_empty() && !toast);
        let (newly, toast) = u.unlock_for_ingredient_toast(
            "other:oak_planks", true, true);
        assert!(newly.is_empty() && toast.is_none());
        let (newly, sync) = u.unlock_for_ingredient_sync(
            "minecraft:other:oak_planks", true, true);
        assert!(newly.is_empty() && sync.is_none());
        assert!(u.is_empty());
    }

    #[test]
    fn canonical_bare_and_alias_ingredients_still_unlock() {
        // The guard refuses only foreign namespaces:
        // bare and exactly `minecraft:<name>` unlock
        // the identical set, and Bedrock aliases still
        // canonicalise via `s()` (`terracotta` is the
        // dye-row spelling of `hardened_clay`).
        let mut bare = RecipeUnlocks::new();
        let bare_newly =
            bare.unlock_for_ingredient("oak_planks");
        assert!(!bare_newly.is_empty());
        let mut canon = RecipeUnlocks::new();
        assert_eq!(canon.unlock_for_ingredient(
            " minecraft:oak_planks "), bare_newly);
        let mut alias = RecipeUnlocks::new();
        let alias_newly =
            alias.unlock_for_ingredient("terracotta");
        assert!(!alias_newly.is_empty());
        let mut alias_canon = RecipeUnlocks::new();
        assert_eq!(alias_canon.unlock_for_ingredient(
            "minecraft:terracotta"), alias_newly);
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_station_kind_audit {
    use super::*;

    #[test]
    fn non_cooking_kinds_are_not_cook_stations() {
        // `cook_station_output` guarded its kind, but
        // `cook_result` matched any record kind by
        // first ingredient: a shaped row (oak slab,
        // first cell oak planks) and a shapeless row
        // (oak planks from oak log) came back as
        // furnace results, and `cook_result_output`
        // handed them out as station outputs.
        // Stonecutting/smithing were None only because
        // their records keep `ingredients` empty.
        for (kind, input) in [
            (RecipeKind::Shaped, "oak_planks"),
            (RecipeKind::Shapeless, "oak_log"),
            (RecipeKind::Stonecutting, "stone"),
            (RecipeKind::Smithing,
             "netherite_upgrade_smithing_template"),
        ] {
            assert!(cook_result(kind, input).is_none(),
                    "{kind:?} {input}");
            assert!(cook_result_output(kind, input)
                .is_none(), "{kind:?} {input}");
            assert!(cook_station_output(kind, input)
                .is_none(), "{kind:?} {input}");
        }
        // The refusal is the kind, not a missing
        // recipe: the grid/station rows themselves
        // still resolve through their own entries.
        assert_eq!(recipe_by_id("minecraft:oak_slab")
            .unwrap().kind, RecipeKind::Shaped);
        assert!(!stonecut_results("stone").is_empty());
        assert!(smithing_result(
            "netherite_upgrade_smithing_template",
            "diamond_sword", "netherite_ingot").is_some());
    }

    #[test]
    fn cooking_kinds_still_resolve() {
        // The guard refuses only non-cooking kinds:
        // every furnace-family kind resolves exactly
        // as before, through all three entries.
        for (kind, input, output) in [
            (RecipeKind::Smelting, "raw_iron",
             "minecraft:iron_ingot"),
            (RecipeKind::Blasting, "raw_iron",
             "minecraft:iron_ingot"),
            (RecipeKind::Smoking, "beef",
             "minecraft:cooked_beef"),
            (RecipeKind::Campfire, "beef",
             "minecraft:cooked_beef"),
        ] {
            assert_eq!(cook_result(kind, input)
                .unwrap().output.name, output,
                "{kind:?}");
            assert_eq!(cook_result_output(kind, input)
                .unwrap().1.name, output, "{kind:?}");
            assert_eq!(cook_station_output(kind, input)
                .unwrap().1.name, output, "{kind:?}");
        }
        // A cooking kind still refuses an input its
        // station does not cook.
        assert!(cook_result(RecipeKind::Smoking,
            "raw_iron").is_none());
        assert!(cook_result_output(RecipeKind::Blasting,
            "beef").is_none());
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_bundle_carrier_normalisation_audit {
    use super::*;

    fn grid4(items: [Option<Stack>; 4])
        -> Vec<Option<Stack>>
    {
        items.into_iter().collect()
    }

    #[test]
    fn with_bundle_drops_empty_children_recursively() {
        // containers.rs drops empty inner stacks
        // recursively and packets.rs identity ignores
        // them; this carrier kept them, so a bundle of
        // phantoms read as filled here alone.
        let mut diamond =
            Stack::new("minecraft:diamond", 2);
        diamond.bundle = Some(Box::new(Vec::new()));
        diamond.nbt = Some(Vec::new());
        let nested = Stack::with_bundle(
            "minecraft:red_bundle", 1, 0,
            vec![Stack::new("minecraft:stone", 0)]);
        let filled = Stack::with_bundle(
            "minecraft:bundle", 1, 0, vec![
                Stack::new("minecraft:stone", 0),
                Stack::new("minecraft:air", 1),
                Stack::new("cave_air", 1),
                diamond,
                nested,
            ]);
        assert!(filled.bundle_non_empty());
        let contents = filled.bundle_contents();
        assert_eq!(contents.len(), 2);
        // Real child kept, its empty carriers are None.
        assert_eq!(contents[0].name, "minecraft:diamond");
        assert_eq!(contents[0].count, 2);
        assert!(contents[0].bundle.is_none());
        assert!(contents[0].nbt.is_none());
        // Nested all-empty bundle is a plain bundle
        // item, not dropped and not phantom-filled.
        assert_eq!(contents[1].name,
            "minecraft:red_bundle");
        assert!(contents[1].bundle.is_none());
        assert!(contents[1].bundle_is_empty());
        // All-empty contents are a plain stack.
        let phantom = Stack::with_bundle(
            "minecraft:bundle", 1, 0, vec![
                Stack::new("minecraft:stone", 0),
                Stack::new("minecraft:void_air", 3),
            ]);
        assert!(phantom.bundle.is_none());
        assert!(phantom.bundle_is_empty());
        assert_eq!(phantom,
            Stack::new("minecraft:bundle", 1));
    }

    #[test]
    fn raw_phantom_children_are_not_identity() {
        // Direct pub-field writes bypass the
        // constructor (conversion sites write the
        // fields): identity and emptiness must still
        // ignore phantom children, and transform
        // copies must not propagate them.
        let mut phantom =
            Stack::new("minecraft:bundle", 1);
        phantom.bundle = Some(Box::new(vec![
            Stack::new("minecraft:stone", 0),
            Stack::new("minecraft:air", 1),
        ]));
        assert!(phantom.bundle_is_empty());
        assert!(!phantom.bundle_non_empty());
        assert!(phantom.same_item(
            &Stack::new("minecraft:bundle", 1)));
        assert_eq!(phantom,
            Stack::new("minecraft:bundle", 1));
        // Mixed raw contents equal the normalised
        // form, and only that form.
        let mut mixed =
            Stack::new("minecraft:bundle", 1);
        mixed.bundle = Some(Box::new(vec![
            Stack::new("minecraft:stone", 0),
            Stack::new("minecraft:diamond", 2),
        ]));
        let clean = Stack::with_bundle(
            "minecraft:bundle", 1, 0,
            vec![Stack::new("minecraft:diamond", 2)]);
        assert!(mixed.same_item(&clean));
        assert_eq!(mixed, clean);
        let other = Stack::with_bundle(
            "minecraft:bundle", 1, 0,
            vec![Stack::new("minecraft:diamond", 3)]);
        assert!(!mixed.same_item(&other));
        // Dyeing a phantom bundle yields a plain
        // dyed bundle, no phantom children ride along.
        let g = grid4([
            Some(phantom),
            Some(Stack::new("minecraft:red_dye", 1)),
            None, None,
        ]);
        let (_, out) = match_grid(&g).unwrap();
        assert_eq!(out.name, "minecraft:red_bundle");
        assert!(out.bundle.is_none());
        // Smithing copy likewise: a phantom carrier
        // on the base is no carrier on the upgrade.
        let mut base =
            Stack::new("minecraft:diamond_sword", 1);
        base.bundle = Some(Box::new(vec![
            Stack::new("minecraft:stone", 0),
        ]));
        let (_, out) = smithing_result_output_stack(
            "netherite_upgrade_smithing_template",
            &base, "netherite_ingot").unwrap();
        assert!(out.bundle.is_none());
    }

    #[test]
    fn bundle_weight_reads_only_real_children() {
        let max64 = |_: &str| 64;
        // Phantom-only contents: an empty bundle has
        // no weight verdict, never a zero-weight fill.
        let mut phantom =
            Stack::new("minecraft:bundle", 1);
        phantom.bundle = Some(Box::new(vec![
            Stack::new("minecraft:stone", 0),
            Stack::new("minecraft:air", 64),
        ]));
        assert_eq!(stack_bundle_weight(&phantom, &max64),
            None);
        // Mixed contents weigh the real children only.
        let mut mixed =
            Stack::new("minecraft:bundle", 1);
        mixed.bundle = Some(Box::new(vec![
            Stack::new("minecraft:stone", 32),
            Stack::new("minecraft:diamond", 0),
        ]));
        let (num, den) =
            stack_bundle_weight(&mixed, &max64).unwrap();
        assert_eq!(num * 2, den); // exactly 1/2
        // A second colon is a foreign namespace, not
        // a dyed bundle, although the packets.rs
        // suffix check alone accepted it.
        let foreign = Stack::with_bundle(
            "minecraft:other:red_bundle", 1, 0,
            vec![Stack::new("minecraft:stone", 32)]);
        assert_eq!(stack_bundle_weight(&foreign, &max64),
            None);
        // Canonical and bare dyed bundles still weigh.
        for name in ["minecraft:red_bundle", "red_bundle"] {
            let dyed = Stack::with_bundle(name, 1, 0,
                vec![Stack::new("minecraft:stone", 32)]);
            let (num, den) =
                stack_bundle_weight(&dyed, &max64)
                    .unwrap();
            assert_eq!(num * 2, den, "{name}");
        }
    }

    #[test]
    fn air_family_is_empty_foreign_air_is_not() {
        // The whole air family, bare or canonical, is
        // no item (containers.rs rule); a foreign
        // namespace is not vanilla air.
        for name in ["air", "minecraft:air", "cave_air",
                     "minecraft:cave_air", "void_air",
                     "minecraft:void_air"] {
            assert!(Stack::new(name, 1).is_empty(),
                "{name}");
        }
        for name in ["other:air", "minecraft:other:air",
                     "minecraft:stone"] {
            assert!(!Stack::new(name, 1).is_empty(),
                "{name}");
        }
        // An air cell is an empty grid slot; a foreign
        // air cell blocks the craft like any stack.
        let planks = || Stack::new("minecraft:oak_planks", 1);
        let g = grid4([
            Some(planks()),
            Some(Stack::new("cave_air", 1)),
            Some(planks()),
            None,
        ]);
        assert_eq!(match_grid(&g).unwrap().1.name,
            "minecraft:stick");
        let g = grid4([
            Some(planks()),
            Some(Stack::new("other:air", 1)),
            Some(planks()),
            None,
        ]);
        assert!(match_grid(&g).is_none());
    }
}

// Planner invented-item audit (see file header): the
// waxed/leather planners matched by affix, so invented
// names resolved as vanilla. Exact sets now; banner
// exactness is the banner_layer owner's, asserted here
// at the delegation boundary.
#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_planner_invented_item_audit {
    use super::*;

    #[test]
    fn banner_forms_and_pattern_items_are_exact() {
        use horizon_items::banner_layer as bl;
        // Canonical, bare, colour-row, legacy silver and
        // ominous spellings pass at the owner.
        for banner in ["minecraft:banner", "banner",
                       "minecraft:red_banner",
                       "light_blue_banner",
                       "minecraft:silver_banner",
                       "minecraft:ominous_banner"] {
            assert!(bl::bedrock_is_banner_item(banner),
                    "{banner}");
        }
        // Placed-block forms and invented banners refuse.
        for banner in ["minecraft:standing_banner",
                       "minecraft:wall_banner",
                       "minecraft:fake_banner",
                       "minecraft:banner_pattern",
                       "minecraft:_banner"] {
            assert!(!bl::bedrock_is_banner_item(banner),
                    "{banner}");
        }
        // All ten registry pattern items resolve to the
        // canonical pattern id (field-masoned/bordure
        // items apply bricks/curly_border, not their
        // item-name ids -- the deleted local planner
        // returned those verbatim).
        for (id, want) in [
            ("creeper", "creeper"), ("skull", "skull"),
            ("flower", "flower"), ("mojang", "mojang"),
            ("field_masoned", "bricks"),
            ("bordure_indented", "curly_border"),
            ("piglin", "piglin"), ("globe", "globe"),
            ("flow", "flow"), ("guster", "guster"),
        ] {
            let item = format!("minecraft:{id}_banner_pattern");
            assert_eq!(bl::bedrock_pattern_item_pattern_meta(
                &item, 0), Some(want), "{item}");
        }
        // Invented pattern items refuse; the generic
        // item's pattern rides in its meta (aux order),
        // which the name-only local planner could not
        // judge and refused outright.
        for item in ["minecraft:fake_banner_pattern",
                     "minecraft:evil_banner_pattern",
                     "minecraft:_banner_pattern"] {
            assert_eq!(bl::bedrock_pattern_item_pattern_meta(
                item, 0), None, "{item}");
        }
        assert_eq!(bl::bedrock_pattern_item_pattern_meta(
            "minecraft:banner_pattern", 0), Some("creeper"));
        assert_eq!(bl::bedrock_pattern_item_pattern_meta(
            "minecraft:banner_pattern", 10), None);
    }

    #[test]
    fn shape_pattern_id_form_is_checked() {
        use horizon_items::banner_layer as bl;
        // Bare and namespaced free loom ids pass at the
        // owner, id normalised.
        for (shape, want) in [("border", "border"),
                              ("stripe_top", "stripe_top"),
                              ("minecraft:stripe_top",
                               "stripe_top")] {
            assert_eq!(bl::bedrock_loom_selected_pattern(
                shape), Some(want), "{shape}");
        }
        // Empty/foreign/malformed ids refuse, and so
        // does a well-formed id naming no loom pattern
        // (the deleted local planner form-checked only
        // and let unknown ids ride into banner NBT).
        for shape in ["", "other:stripe_top",
                      "minecraft:other:stripe_top",
                      "Stripe_Top", "stripe top",
                      "stripe-top", "stripe_top:14",
                      "not_a_pattern"] {
            assert_eq!(bl::bedrock_loom_selected_pattern(
                shape), None, "{shape:?}");
        }
        // Item-required patterns are not free selections,
        // by canonical id or item-name alias alike.
        for shape in ["creeper", "bricks", "field_masoned",
                      "curly_border", "bordure_indented"] {
            assert!(bl::bedrock_pattern_requires_item(shape),
                    "{shape}");
            assert_eq!(bl::bedrock_loom_selected_pattern(
                shape), None, "{shape}");
        }
    }

    #[test]
    fn waxed_copper_forms_are_exact() {
        // Every modelled stage/form waxes to a real name.
        for (item, want) in [
            ("minecraft:copper_block",
             "minecraft:waxed_copper"),
            ("copper_bulb", "minecraft:waxed_copper_bulb"),
            ("minecraft:exposed_copper",
             "minecraft:waxed_exposed_copper"),
            ("minecraft:weathered_cut_copper_stairs",
             "minecraft:waxed_weathered_cut_copper_stairs"),
            ("minecraft:oxidized_chiseled_copper",
             "minecraft:waxed_oxidized_chiseled_copper"),
            ("minecraft:oxidized_copper_trapdoor",
             "minecraft:waxed_oxidized_copper_trapdoor"),
        ] {
            assert_eq!(waxed_copper_variant(item).as_deref(),
                Some(want), "{item}");
        }
        // Invented/non-waxable copper names refuse; no
        // non-registry `waxed_*` output is minted.
        for item in ["minecraft:copper_sword",
                     "minecraft:my_copper_thing",
                     "minecraft:copper_",
                     "minecraft:copper_ingot",
                     "minecraft:raw_copper",
                     "minecraft:raw_copper_block",
                     "minecraft:copper_ore",
                     "minecraft:deepslate_copper_ore",
                     "minecraft:copper",
                     "minecraft:waxed_copper_bulb",
                     "minecraft:double_cut_copper_slab"] {
            assert_eq!(waxed_copper_variant(item), None,
                "{item}");
        }
    }

    #[test]
    fn leather_dye_items_are_exact() {
        for item in ["minecraft:leather_helmet",
                     "leather_chestplate",
                     "minecraft:leather_leggings",
                     "minecraft:leather_boots",
                     "minecraft:leather_horse_armor"] {
            assert_eq!(leather_dye_plan(item, 2), Some(2),
                "{item}");
        }
        for item in ["minecraft:leather_sword",
                     "minecraft:leather_",
                     "minecraft:leather",
                     "minecraft:leather_cap"] {
            assert_eq!(leather_dye_plan(item, 2), None,
                "{item}");
        }
        // Dye-count bounds unchanged.
        assert_eq!(leather_dye_plan(
            "minecraft:leather_helmet", 0), None);
        assert_eq!(leather_dye_plan(
            "minecraft:leather_helmet", 9), None);
    }
}

// Count-overflow audit (see file header): corrupt /
// client-held counts must saturate or refuse, never
// wrap a stack count negative or panic.
#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_count_overflow_audit {
    use super::*;

    #[test]
    fn preview_total_never_wraps() {
        // 1 log -> 4 planks; an i32::MAX cell caps times
        // so the total fits i32 instead of wrapping.
        let mut g = vec![Some(Stack::new(
            "minecraft:oak_log", i32::MAX)), None, None, None];
        let (_, total, times) = crafting_preview(&g).unwrap();
        assert_eq!(times, i32::MAX / 4);
        assert_eq!(total.count, (i32::MAX / 4) * 4);
        assert!(total.count > 0);
        g[0].as_mut().unwrap().count = 3;
        let (_, total, times) = crafting_preview(&g).unwrap();
        assert_eq!((total.count, times), (12, 3));
    }

    #[test]
    fn available_and_max_crafts_saturate() {
        let stacks = vec![
            Some(Stack::new("minecraft:oak_planks", i32::MAX)),
            Some(Stack::new("minecraft:oak_planks", i32::MAX)),
            Some(Stack::new("minecraft:oak_planks", -5)),
        ];
        assert_eq!(available_counts(&stacks),
            vec![("minecraft:oak_planks".to_string(), i32::MAX)]);
        let stick = recipe_by_id("minecraft:stick").unwrap();
        // Tag pool: two huge entries sum in i64, capped.
        let avail = vec![
            ("minecraft:oak_planks".to_string(), i32::MAX),
            ("minecraft:spruce_planks".to_string(), i32::MAX),
            ("minecraft:birch_planks".to_string(), -i32::MAX),
        ];
        assert_eq!(max_crafts(stick, &avail), i32::MAX);
        // A negative duplicate does not cancel a real pool.
        let avail = vec![
            ("minecraft:oak_planks".to_string(), 4),
            ("minecraft:oak_planks".to_string(), -4),
        ];
        assert_eq!(max_crafts(stick, &avail), 2);
    }

    #[test]
    fn plan_caps_client_counts_and_grid_size() {
        let stick = recipe_by_id("minecraft:stick").unwrap();
        let avail = vec![
            ("minecraft:oak_planks".to_string(), i32::MAX)];
        let plan = plan_recipe_book_craft(
            stick, 2, &avail, i32::MAX, false).unwrap();
        // Manual fill: one full stack per grid cell
        // caps crafts at 64 however much the client
        // requests (u8 wire field, up to 255) or holds;
        // the old plan put i32::MAX/4 in every cell.
        assert_eq!(plan.crafts, 64);
        assert_eq!(plan.output.count, 64 * 4);
        assert_eq!(plan.consume,
            vec![("minecraft:oak_planks".to_string(), 128)]);
        assert!(plan.grid_cells.iter().flatten().count() == 2);
        // A realistic over-stack request caps the same.
        let plan = plan_recipe_book_craft(
            stick, 2, &avail, 255, false).unwrap();
        assert_eq!(plan.crafts, 64);
        // Auto is unchanged: capped by the 64 output
        // stack (4/craft -> 16 crafts).
        let plan = plan_recipe_book_craft(
            stick, 2, &avail, 1, true).unwrap();
        assert_eq!((plan.crafts, plan.output.count), (16, 64));
        // Only real grids plan; huge/zero sizes refuse
        // instead of allocating grid_size^2 cells.
        for size in [0usize, 1, 4, usize::MAX] {
            assert!(plan_recipe_book_craft(
                stick, size, &avail, 1, false).is_none(),
                "{size}");
        }
        // Normal plan unchanged.
        let avail = vec![
            ("minecraft:oak_planks".to_string(), 4)];
        let plan = plan_recipe_book_craft(
            stick, 2, &avail, 1, false).unwrap();
        assert_eq!((plan.crafts, plan.output.count), (1, 4));
    }
}

// Datapack foreign-namespace audit (see file header):
// foreign ids/items are preserved and table membership
// decides, so a foreign datapack row resolves to
// itself while a foreign spelling of a vanilla name
// still resolves to nothing.
#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_datapack_foreign_namespace_audit {
    use super::*;

    #[test]
    fn foreign_datapack_row_keys_align() {
        // The row the datapack merge builds for a
        // foreign recipe: its id, ingredient and output
        // must key identically at every entry point, or
        // the merged row is unreachable there.
        let smelt = datapack_recipe("gem:smelt_ruby",
            &serde_json::json!({
                "type": "minecraft:smelting",
                "ingredient": {"item": "gem:ruby_ore"},
                "result": {"id": "gem:ruby"},
                "experience": 0.7, "cookingtime": 100
            })).unwrap();
        assert_eq!(canonical_recipe_key(&smelt.id),
            Some(smelt.id.clone()));
        assert_eq!(station_input(&smelt.inputs[0].0).as_deref(),
            Some(smelt.inputs[0].0.as_str()));
        assert_eq!(canonical_item_name(&smelt.output.name),
            Some(smelt.output.name.clone()));
        // No Bedrock aliasing across the namespace:
        // `other:bricks` is not `brick_block`.
        assert_eq!(canonical_item_name("other:bricks"),
            Some("other:bricks".to_string()));
        assert_eq!(canonical_item_name("minecraft:bricks"),
            Some("minecraft:brick_block".to_string()));
    }

    #[test]
    fn foreign_vanilla_spelling_resolves_to_nothing() {
        // Preservation is not resolution: with no
        // foreign row in the vanilla table, every
        // foreign spelling of a vanilla name still
        // misses at lookup, station, unlock and XP.
        assert_eq!(canonical_recipe_key("other:stick"),
            Some("other:stick".to_string()));
        assert!(recipe_by_id("other:stick").is_none());
        assert!(horizon_recipe_by_id("other:stick").is_none());
        let mut u = RecipeUnlocks::new();
        assert!(!u.unlock("other:stick"));
        assert!(!u.is_unlocked("other:stick"));
        assert!(!u.lock("other:stick"));
        assert!(UnlockToast::for_recipes(
            &["other:stick".to_string()]).is_empty());
        assert!(cook_result(RecipeKind::Smelting,
            "other:raw_iron").is_none());
        assert!(stonecut_results("other:stone").is_empty());
        assert!(u.unlock_for_ingredient("other:oak_planks")
            .is_empty());
        assert!(u.unlock_for_ingredient("gem:ruby_ore")
            .is_empty());
        assert_eq!(cook_xp("other:iron_ingot"), 0.0);
        assert_eq!(cook_xp("gem:ruby"), 0.0);
        // Vanilla paths unchanged.
        assert_eq!(cook_xp("minecraft:iron_ingot"), 0.7);
        assert!(!u.unlock_for_ingredient("minecraft:oak_planks")
            .is_empty());
    }

    #[test]
    fn malformed_names_still_refuse() {
        for bad in ["", "minecraft:", "gem:", ":stick",
                    "minecraft:other:stick",
                    "gem:other:stick"] {
            assert!(canonical_recipe_key(bad).is_none(),
                "{bad}");
            assert!(canonical_item_name(bad).is_none(),
                "{bad}");
            assert!(station_input(bad).is_none(), "{bad}");
        }
    }
}

// Consume-geometry audit: `consume_grid` re-validates the
// shaped pattern (and the grid-recipe kind) instead of
// consuming by ingredient multiset alone, so a rearranged
// grid or a station row consumes nothing.
#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_consume_geometry_audit {
    use super::*;

    #[test]
    fn consume_refuses_rearranged_and_station_grids() {
        let stick = recipe_by_id("minecraft:stick").unwrap();
        // Stick pattern is a vertical 1x2: planks side by
        // side hold the same multiset but match no recipe,
        // so nothing is consumed and both cells stay whole.
        let mut g = vec![
            Some(Stack::new("minecraft:oak_planks", 2)),
            Some(Stack::new("minecraft:spruce_planks", 3)),
            None, None,
        ];
        assert!(match_grid(&g).is_none());
        assert!(consume_grid(&mut g, stick).is_empty());
        assert_eq!(g[0].as_ref().unwrap().count, 2);
        assert_eq!(g[1].as_ref().unwrap().count, 3);
        // A station row is not a grid recipe: its input in
        // a grid cell consumes nothing either.
        let smelt = cook_result(
            RecipeKind::Smelting, "raw_iron").unwrap();
        let mut g = vec![
            Some(Stack::new("minecraft:raw_iron", 1)),
            None, None, None,
        ];
        assert!(consume_grid(&mut g, smelt).is_empty());
        assert_eq!(g[0].as_ref().unwrap().count, 1);
        // The matched vertical placement still consumes
        // one unit per cell (tag equivalents included).
        let mut g = vec![
            Some(Stack::new("minecraft:oak_planks", 2)), None,
            Some(Stack::new("minecraft:spruce_planks", 3)), None,
        ];
        assert_eq!(match_grid(&g).unwrap().0.id, stick.id);
        assert!(consume_grid(&mut g, stick).is_empty());
        assert_eq!(g[0].as_ref().unwrap().count, 1);
        assert_eq!(g[2].as_ref().unwrap().count, 2);
    }
}

// Datapack numeric-field audit (see file header): a
// present-but-malformed count/experience/cookingtime
// refuses the row instead of silently defaulting, an
// overflowing experience mints no infinite-XP row,
// and stonecutting carries no xp/ticks.
#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_datapack_numeric_field_audit {
    use super::*;

    fn smelt(extra: serde_json::Value) -> Option<Recipe> {
        let mut v = serde_json::json!({
            "type": "minecraft:smelting",
            "ingredient": {"item": "gem:ruby_ore"},
            "result": {"id": "gem:ruby"}
        });
        v.as_object_mut().unwrap()
            .append(&mut extra.as_object().unwrap().clone());
        datapack_recipe("gem:smelt_ruby", &v)
    }

    #[test]
    fn malformed_numeric_fields_refuse() {
        // Well-formed and absent fields still load with
        // the vanilla defaults (200t smelting, 0 xp).
        let ok = smelt(serde_json::json!({})).unwrap();
        assert_eq!((ok.xp, ok.cook_ticks), (0.0, 200));
        let ok = smelt(serde_json::json!({
            "experience": 0.7, "cookingtime": 100
        })).unwrap();
        assert_eq!((ok.xp, ok.cook_ticks), (0.7, 100));
        for bad in [
            serde_json::json!({"experience": "0.7"}),
            serde_json::json!({"experience": -1.0}),
            // Finite f64, infinite f32: no infinite-XP row.
            serde_json::json!({"experience": 1e300}),
            serde_json::json!({"cookingtime": 100.5}),
            serde_json::json!({"cookingtime": -100}),
            serde_json::json!({"cookingtime": "100"}),
            // Past u32::MAX: unrepresentable in the
            // row, refused instead of clamped to
            // u32::MAX ticks.
            serde_json::json!({
                "cookingtime": (u64::from(u32::MAX) + 1)
            }),
        ] {
            assert!(smelt(bad.clone()).is_none(), "{bad}");
        }
        // The representable boundary itself still loads.
        let ok = smelt(serde_json::json!({
            "cookingtime": (u64::from(u32::MAX))
        })).unwrap();
        assert_eq!(ok.cook_ticks, u32::MAX);
        // Non-integer result counts refuse in both the
        // object and the string result forms.
        for bad in [
            serde_json::json!({
                "type": "minecraft:crafting_shapeless",
                "ingredients": ["minecraft:oak_planks"],
                "result": {"id": "minecraft:stick",
                           "count": 2.5}
            }),
            serde_json::json!({
                "type": "minecraft:crafting_shapeless",
                "ingredients": ["minecraft:oak_planks"],
                "result": "minecraft:stick", "count": "8"
            }),
        ] {
            assert!(datapack_recipe("x", &bad).is_none(),
                "{bad}");
        }
        // Stonecutting has no experience/cookingtime in
        // its schema: stray values never reach the row.
        let cut = datapack_recipe("gem:cut_ruby",
            &serde_json::json!({
                "type": "minecraft:stonecutting",
                "ingredient": {"item": "gem:ruby_block"},
                "result": {"id": "gem:ruby", "count": 4},
                "experience": 5.0, "cookingtime": 999
            })).unwrap();
        assert_eq!((cut.xp, cut.cook_ticks), (0.0, 0));
        assert_eq!(cut.output.count, 4);
    }
}

// Overlapping-tag-pool audit (see file header): two
// inputs whose candidate sets overlap share ONE held
// pool -- it is neither double-counted by max_crafts
// nor allocated greedily by inventory order.
#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_overlapping_tag_pool_audit {
    use super::*;

    fn plank_pair() -> Recipe {
        // Datapack shapeless row: oak_planks is the
        // #planks tag representative (any planks), beside
        // exact spruce_planks.
        datapack_recipe("gem:plank_pair",
            &serde_json::json!({
                "type": "minecraft:crafting_shapeless",
                "ingredients": ["minecraft:oak_planks",
                                "minecraft:spruce_planks"],
                "result": {"id": "minecraft:barrel"}
            })).unwrap()
    }

    #[test]
    fn shared_pool_is_not_double_counted() {
        let recipe = plank_pair();
        // One spruce plank cannot satisfy both inputs.
        let one = vec![
            ("minecraft:spruce_planks".to_string(), 1)];
        assert_eq!(max_crafts(&recipe, &one), 0);
        assert!(plan_recipe_book_craft(
            &recipe, 2, &one, 1, true).is_none());
        assert!(plan_recipe_book_craft(
            &recipe, 2, &one, 1, false).is_none());
        // Two spruce = one craft, not two.
        let two = vec![
            ("minecraft:spruce_planks".to_string(), 2)];
        assert_eq!(max_crafts(&recipe, &two), 1);
        let plan = plan_recipe_book_craft(
            &recipe, 2, &two, 1, true).unwrap();
        assert_eq!(plan.crafts, 1);
        assert_eq!(plan.consume,
            vec![("minecraft:spruce_planks".to_string(), 2)]);
        // Spruce x3 + birch: exact spruce x2 for two
        // crafts, tag side from birch + the third spruce.
        let plenty = vec![
            ("minecraft:spruce_planks".to_string(), 3),
            ("minecraft:birch_planks".to_string(), 1)];
        assert_eq!(max_crafts(&recipe, &plenty), 2);
    }

    #[test]
    fn plan_does_not_depend_on_inventory_order() {
        let recipe = plank_pair();
        // Birch fills the tag input, spruce the exact
        // one -- in either inventory order, auto and
        // manual (each order broke one of them before).
        for avail in [
            vec![("minecraft:spruce_planks".to_string(), 1),
                 ("minecraft:birch_planks".to_string(), 1)],
            vec![("minecraft:birch_planks".to_string(), 1),
                 ("minecraft:spruce_planks".to_string(), 1)],
        ] {
            assert_eq!(max_crafts(&recipe, &avail), 1);
            for auto in [true, false] {
                let plan = plan_recipe_book_craft(
                    &recipe, 2, &avail, 1, auto).unwrap();
                assert_eq!(plan.crafts, 1);
                assert!(plan.consume.contains(
                    &("minecraft:birch_planks".to_string(), 1)),
                    "auto={auto} {plan:?}");
                assert!(plan.consume.contains(
                    &("minecraft:spruce_planks".to_string(), 1)),
                    "auto={auto} {plan:?}");
                let mut cells: Vec<&str> = plan.grid_cells
                    .iter().flatten().map(String::as_str)
                    .collect();
                cells.sort_unstable();
                assert_eq!(cells, ["minecraft:birch_planks",
                                   "minecraft:spruce_planks"]);
            }
        }
        // Vanilla disjoint pools unchanged.
        let stick = recipe_by_id("minecraft:stick").unwrap();
        let avail = vec![
            ("minecraft:spruce_planks".to_string(), 5)];
        assert_eq!(max_crafts(stick, &avail), 2);
    }
}

#[cfg(test)]
mod tests_bh_crafting_match_index {
    use super::*;

    fn cell(name: &str) -> Option<Stack> {
        Some(Stack::new(name, 1))
    }

    #[test]
    fn count_buckets_partition_grid_recipes_in_table_order() {
        let buckets = grid_recipes_by_count();
        let mut seen = 0usize;
        for (count, bucket) in buckets.iter().enumerate() {
            // In-order construction: indices strictly
            // ascending, so first-match order inside a
            // bucket is the old whole-table order.
            assert!(bucket.windows(2).all(|w| w[0] < w[1]),
                "bucket {count} out of table order");
            for &i in bucket {
                assert!(matches!(recipes()[i].kind,
                    RecipeKind::Shaped | RecipeKind::Shapeless));
                assert_eq!(horizon_recipes()[i].ingredients.len(),
                    count);
                seen += 1;
            }
        }
        // Every grid recipe that fits a grid is bucketed
        // exactly once; none is dropped or duplicated.
        let expected = recipe_records()
            .filter(|(r, record)| matches!(r.kind,
                RecipeKind::Shaped | RecipeKind::Shapeless)
                && record.ingredients.len() <= 9)
            .count();
        assert_eq!(seen, expected);
        assert!(seen > 0);
    }

    #[test]
    fn bucketed_match_grid_keeps_shaped_and_shapeless_verdicts() {
        // Shaped, tag ingredient: spruce planks craft
        // sticks (2 units, vertical) and a table (4).
        let stick_grid = vec![
            cell("minecraft:spruce_planks"), None,
            cell("minecraft:spruce_planks"), None,
        ];
        let (recipe, output) = match_grid(&stick_grid).unwrap();
        assert_eq!(output.name, "minecraft:stick");
        assert_eq!(output.count, 4);
        // Consume through the record-once path.
        let mut grid = stick_grid.clone();
        assert!(consume_grid(&mut grid, recipe).is_empty());
        assert!(grid.iter().all(Option::is_none));

        let table_grid = vec![
            cell("minecraft:birch_planks"),
            cell("minecraft:birch_planks"),
            cell("minecraft:birch_planks"),
            cell("minecraft:birch_planks"),
        ];
        let (_, output) = match_grid(&table_grid).unwrap();
        assert_eq!(output.name, "minecraft:crafting_table");

        // Shapeless (2 units), either cell order.
        for grid in [
            vec![cell("minecraft:iron_ingot"),
                 cell("minecraft:flint"), None, None],
            vec![cell("minecraft:flint"), None,
                 None, cell("minecraft:iron_ingot")],
        ] {
            let (_, output) = match_grid(&grid).unwrap();
            assert_eq!(output.name, "minecraft:flint_and_steel");
        }

        // No match: one plank, and a foreign-namespace
        // plank pair (never aliased to vanilla).
        assert!(match_grid(&vec![
            cell("minecraft:spruce_planks"), None, None, None,
        ]).is_none());
        assert!(match_grid(&vec![
            cell("other:spruce_planks"), None,
            cell("other:spruce_planks"), None,
        ]).is_none());
    }

    #[test]
    fn qualified_fast_path_keeps_normalisation_and_refusal() {
        let stick = recipe_by_id("minecraft:stick").unwrap();
        // Already-qualified (borrowed) and padded/upper
        // (owner path) spellings agree.
        assert!(ingredient_matches(stick,
            "minecraft:oak_planks", "minecraft:spruce_planks"));
        assert!(ingredient_matches(stick,
            "minecraft:oak_planks", " Minecraft:Spruce_Planks "));
        assert!(ingredient_matches(stick,
            "oak_planks", "spruce_planks"));
        // Foreign namespace and charset-invalid ids refuse.
        assert!(!ingredient_matches(stick,
            "minecraft:oak_planks", "other:spruce_planks"));
        assert!(!ingredient_matches(stick,
            "minecraft:oak_planks", "minecraft:spruce_planks!"));
        assert!(!ingredient_matches(stick,
            "minecraft:oak_planks", "..:spruce_planks"));
        assert_eq!(&*qualified_cow("minecraft:stick"),
            "minecraft:stick");
        assert!(matches!(qualified_cow("minecraft:stick"),
            std::borrow::Cow::Borrowed(_)));
    }
}

// Station-index audit: indexed cook/stonecut/smithing
// lookups must return exactly what the old whole-table
// scans returned -- same row (first match), same
// stonecut list in table order, same refusals.
#[cfg(test)]
mod tests_bh_station_index {
    use super::*;

    #[test]
    fn station_index_matches_table_scan() {
        // Cooking: every table input x every cooking
        // kind, plus misses, vs the original scan.
        let mut inputs: Vec<&str> = recipe_records()
            .filter_map(|(r, _)| r.inputs.first()
                .map(|(n, _)| n.as_str()))
            .collect();
        inputs.sort_unstable();
        inputs.dedup();
        inputs.extend(["minecraft:no_such_item",
            "other:raw_iron", "raw_iron", ""]);
        for kind in [RecipeKind::Smelting,
            RecipeKind::Blasting, RecipeKind::Smoking,
            RecipeKind::Campfire, RecipeKind::Shaped,
            RecipeKind::Stonecutting, RecipeKind::Smithing]
        {
            for input in &inputs {
                let want = if matches!(kind,
                    RecipeKind::Smelting | RecipeKind::Blasting
                    | RecipeKind::Smoking | RecipeKind::Campfire)
                {
                    station_input(input).and_then(|canon| {
                        recipe_records().find(|(_, record)| {
                            record.kind == horizon_kind(kind)
                                && opt_ingredient_accepts(
                                    record.ingredients.first(),
                                    &canon)
                        }).map(|(r, _)| r.id.as_str())
                    })
                } else {
                    None
                };
                assert_eq!(
                    cook_result(kind, input).map(|r| r.id.as_str()),
                    want, "cook {kind:?} {input}");
            }
        }
        // Stonecutting: full ordered id list per input.
        for input in &inputs {
            let want: Vec<&str> = match station_input(input) {
                Some(canon) => recipe_records()
                    .filter(|(_, record)| {
                        record.kind == "minecraft:stonecutting"
                            && matches!(&record.rule,
                                Some(mod_api::RecipeRule::Stonecutting {
                                    input: ing, .. })
                                if ingredient_accepts(ing, &canon))
                    }).map(|(r, _)| r.id.as_str()).collect(),
                None => Vec::new(),
            };
            let got: Vec<&str> = stonecut_results(input)
                .iter().map(|r| r.id.as_str()).collect();
            assert_eq!(got, want, "stonecut {input}");
        }
        // Smithing: every table triple, plus a swapped
        // (template/addition) miss, vs the original scan.
        for (r, _) in recipe_records()
            .filter(|(r, _)| r.kind == RecipeKind::Smithing)
        {
            assert_eq!(r.inputs.len(), 3, "{}", r.id);
            let (t, ba, a) = (&r.inputs[0].0,
                &r.inputs[1].0, &r.inputs[2].0);
            for (t, ba, a) in [(t, ba, a), (a, ba, t)] {
                let (ct, cba, ca) = (station_input(t),
                    station_input(ba), station_input(a));
                let want = match (&ct, &cba, &ca) {
                    (Some(t), Some(ba), Some(a)) =>
                        recipe_records().find(|(_, record)| {
                    record.kind == "minecraft:smithing_transform"
                        && matches!(&record.rule,
                        Some(mod_api::RecipeRule::SmithingTransform {
                            template: tpl, base: bas,
                            addition: add, .. })
                        if opt_ingredient_accepts(tpl.as_ref(), t)
                            && ingredient_accepts(bas, ba)
                            && opt_ingredient_accepts(
                                add.as_ref(), a))
                        }).map(|(row, _)| row.id.as_str()),
                    _ => None,
                };
                assert_eq!(
                    smithing_result(t, ba, a)
                        .map(|row| row.id.as_str()),
                    want, "smithing {t} {ba} {a}");
            }
        }
        // Known verdicts stay put.
        assert_eq!(cook_result(RecipeKind::Smelting, "raw_iron")
            .map(|r| r.output.name.as_str()),
            Some("minecraft:iron_ingot"));
        assert!(cook_result(RecipeKind::Smelting,
            "other:raw_iron").is_none());
        assert!(!stonecut_results("minecraft:stone").is_empty());
        assert!(stonecut_results("other:stone").is_empty());
    }
}

// Unlock-index audit: indexed ingredient pickup must
// return exactly what the old whole-table scan
// returned -- same newly-unlocked ids, same table
// order, same already-unlocked skips and refusals.
#[cfg(test)]
mod tests_bh_unlock_ingredient_index {
    use super::*;

    /// The pre-index scan, verbatim in verdict: every
    /// row whose record ingredients accept the
    /// canonicalised item, skipping ids already held.
    fn scan_expected(item: &str, held: &[String])
        -> Vec<String>
    {
        let Some(item) = canonical_item_name(item.trim())
        else {
            return Vec::new();
        };
        let mut seen: std::collections::HashSet<String> =
            held.iter().cloned().collect();
        let mut newly = Vec::new();
        for (recipe, record) in recipe_records() {
            if seen.contains(&recipe.id) {
                continue;
            }
            let uses = record_ingredients(record)
                .into_iter()
                .any(|ing| ingredient_accepts(ing, &item));
            if uses && seen.insert(record.id.clone()) {
                newly.push(record.id.clone());
            }
        }
        newly
    }

    #[test]
    fn unlock_index_matches_table_scan() {
        // Index shape: buckets non-empty, strictly
        // ascending (table order, one entry per row
        // even when several slots accept the item),
        // and every candidate really accepts its key.
        let index = unlock_ingredient_index();
        assert!(!index.is_empty());
        for (item, rows) in index {
            assert!(!rows.is_empty(), "{item}");
            assert!(rows.windows(2).all(|w| w[0] < w[1]),
                "{item} bucket out of order/duplicated");
            for &i in rows {
                assert!(record_ingredients(
                    &horizon_recipes()[i]).into_iter()
                    .any(|ing| ingredient_accepts(ing, item)),
                    "{item} -> {} does not accept it",
                    horizon_recipes()[i].id);
            }
        }
        // Verdicts vs the scan: a deterministic sample
        // of every accepted item, plus spelling and
        // refusal cases the boundary guards.
        let mut items: Vec<&str> =
            index.keys().map(|k| k.as_str()).collect();
        items.sort_unstable();
        let mut probes: Vec<&str> =
            items.iter().step_by(37).copied().collect();
        probes.extend([
            "minecraft:oak_planks", "oak_planks",
            "minecraft:spruce_planks",
            "minecraft:iron_ingot", "terracotta",
            "other:oak_planks", "gem:ruby_ore",
            "minecraft:other:oak_planks",
            "minecraft:no_such_item", "",
        ]);
        for item in probes {
            let mut unlocks = RecipeUnlocks::new();
            assert_eq!(unlocks.unlock_for_ingredient(item),
                scan_expected(item, &[]), "{item}");
        }
        // Already-unlocked rows are skipped, the rest
        // keep table order; a repeat pickup is empty.
        let full = scan_expected("minecraft:oak_planks", &[]);
        assert!(full.len() > 3);
        assert!(full.iter()
            .any(|id| id == "minecraft:stick"));
        let mut unlocks = RecipeUnlocks::new();
        for id in &full[..3] {
            assert!(unlocks.unlock(id), "{id}");
        }
        assert_eq!(
            unlocks.unlock_for_ingredient(
                "minecraft:oak_planks"),
            scan_expected("minecraft:oak_planks",
                &full[..3]));
        assert!(unlocks
            .unlock_for_ingredient("minecraft:oak_planks")
            .is_empty());
        // Foreign namespace mints nothing.
        let mut foreign = RecipeUnlocks::new();
        assert!(foreign
            .unlock_for_ingredient("other:oak_planks")
            .is_empty());
        assert!(foreign.is_empty());
    }
}

// Regression: `craftable_unlocked` reads the parallel
// Horizon record, the stored table id and one shared
// positive-entry index instead of re-canonicalising
// the id / re-resolving the record / rebuilding the
// index per row. The verdict list must stay exactly
// the old definition (`is_unlocked` + `is_grid_recipe`
// + `max_crafts > 0` over `recipes()`, table order)
// for every unlock state and pool shape below,
// including the empty / non-positive pools the new
// early return shortcuts and station rows the grid
// kind check must keep out.
#[cfg(all(test, feature = "core-tests"))]
mod tests_crafting_craftable_scan {
    use super::*;

    #[test]
    fn craftable_unlocked_matches_old_definition() {
        let mut subset = RecipeUnlocks::new();
        subset.unlock_for_ingredient("minecraft:oak_planks");
        assert!(subset.unlock("oak_door")
            || subset.is_unlocked("minecraft:wooden_door"));
        let mut all = RecipeUnlocks::new();
        assert!(all.unlock_all() > 0);
        let states = [RecipeUnlocks::new(), subset, all];
        let pools: Vec<Vec<(String, i32)>> = vec![
            Vec::new(),
            vec![("minecraft:oak_planks".to_string(), 0),
                 ("minecraft:stick".to_string(), -3)],
            vec![("minecraft:oak_planks".to_string(), 64)],
            vec![("minecraft:spruce_planks".to_string(), 8),
                 ("minecraft:stick".to_string(), 4),
                 ("minecraft:iron_ingot".to_string(), 3),
                 ("minecraft:raw_iron".to_string(), 8)],
            // Duplicate entries pool together; the
            // negative duplicate cancels nothing.
            vec![("minecraft:oak_planks".to_string(), 1),
                 ("minecraft:oak_planks".to_string(), 1),
                 ("minecraft:oak_planks".to_string(), -64),
                 ("minecraft:diamond".to_string(), 3),
                 ("minecraft:stick".to_string(), 2)],
        ];
        for (state, unlocks) in states.iter().enumerate() {
            for (pool, available) in pools.iter().enumerate() {
                let got: Vec<&str> = unlocks
                    .craftable_unlocked(available)
                    .iter().map(|r| r.id.as_str()).collect();
                let want: Vec<&str> = recipes().iter()
                    .filter(|r| unlocks.is_unlocked(&r.id)
                        && is_grid_recipe(r)
                        && max_crafts(r, available) > 0)
                    .map(|r| r.id.as_str()).collect();
                assert_eq!(got, want,
                    "state {state} pool {pool}");
            }
        }
        // Explicit anchors: stick is craftable from
        // planks once unlocked; no station row ever
        // appears, even fully unlocked with its input.
        let planks = vec![
            ("minecraft:oak_planks".to_string(), 64)];
        assert!(states[2].craftable_unlocked(&planks)
            .iter().any(|r| r.id == "minecraft:stick"));
        assert!(states[2].craftable_unlocked(&pools[3])
            .iter().all(|r| is_grid_recipe(r)));
        assert!(states[2].craftable_unlocked(&[]).is_empty());
        assert!(states[0].craftable_unlocked(&planks)
            .is_empty());
    }
}

// Regression: batch unlock paths (`unlock_for_ingredient`,
// `unlock_many`, `unlock_all`) insert the already-resolved
// table/record id via `unlock_known` instead of re-running
// `unlock`'s canonical-key allocation + `record_index` hash
// per row, and `stonecut_recipe` indexes the station bucket
// instead of collecting `stonecut_results` into a Vec to
// take one row. Verdicts must stay exactly the old ones:
// stored ids are the canonical table ids, duplicates and
// unknown/foreign spellings mint nothing, counts and
// newly-unlocked order are unchanged, and the selected
// stonecutting row is the `stonecut_results` nth row.
#[cfg(all(test, feature = "core-tests"))]
mod tests_crafting_known_unlock_stonecut_index {
    use super::*;

    #[test]
    fn batch_unlock_stores_canonical_ids_once() {
        // unlock_all: every distinct record id, once;
        // a second call newly unlocks nothing.
        let mut all = RecipeUnlocks::new();
        let distinct: std::collections::HashSet<&str> =
            horizon_recipes().iter()
                .map(|r| r.id.as_str()).collect();
        assert_eq!(all.unlock_all(), distinct.len());
        assert_eq!(all.len(), distinct.len());
        assert_eq!(all.unlock_all(), 0);
        assert!(horizon_recipes().iter()
            .all(|r| all.is_unlocked(&r.id)));
        assert_eq!(all.serialize().lines().count(),
            distinct.len());

        // unlock_many: alias/bare/padded spellings store
        // the canonical id once; unknown and foreign ids
        // mint nothing.
        let door = recipe_by_id("oak_door").unwrap()
            .id.clone();
        let mut many = RecipeUnlocks::new();
        let newly = many.unlock_many([
            "oak_door", door.as_str(), " stick ",
            "minecraft:stick", "minecraft:no_such_recipe",
            "other:stick", "",
        ].into_iter());
        assert_eq!(newly,
            vec![door.clone(), "minecraft:stick".to_string()]);
        assert!(many.is_unlocked(&door));
        assert!(many.is_unlocked("stick"));
        assert_eq!(many.len(), 2);

        // unlock_for_ingredient: newly ids are stored,
        // table-ordered, and a repeat pickup is empty,
        // including from a partially pre-unlocked state.
        let mut pickup = RecipeUnlocks::new();
        assert!(pickup.unlock("minecraft:stick"));
        let newly = pickup
            .unlock_for_ingredient("minecraft:oak_planks");
        assert!(!newly.is_empty());
        assert!(!newly.iter()
            .any(|id| id == "minecraft:stick"));
        assert!(newly.iter()
            .all(|id| pickup.is_unlocked(id)));
        assert!(pickup
            .unlock_for_ingredient("minecraft:oak_planks")
            .is_empty());
    }

    #[test]
    fn stonecut_recipe_matches_results_nth() {
        for input in [
            "stone", "minecraft:stone", "cobblestone",
            "other:stone", "minecraft:other:stone",
            "minecraft:no_such_item", "",
        ] {
            let results = stonecut_results(input);
            for index in [0, 1, 2, results.len(),
                          results.len() + 1, 999] {
                assert_eq!(
                    stonecut_recipe(input, index)
                        .map(|r| r.id.as_str()),
                    results.get(index)
                        .map(|r| r.id.as_str()),
                    "{input} #{index}");
                assert_eq!(
                    stonecut_recipe_output(input, index)
                        .map(|(r, out)| (r.id.clone(), out)),
                    results.get(index)
                        .map(|r| (r.id.clone(),
                                  recipe_output(r))),
                    "{input} #{index} output");
            }
        }
        // Anchor: stone really has stonecutting rows.
        assert!(!stonecut_results("stone").is_empty());
        assert_eq!(
            stonecut_recipe("stone", 0).unwrap().kind,
            RecipeKind::Stonecutting);
    }
}

// Plan-shape audit (see file header): a shaped row
// whose pattern and `inputs` disagree must not plan
// a manual craft that consumes nothing (empty /
// all-`None` pattern) or overcharges (pattern cells
// overcounting `inputs`); non-positive input counts
// refuse too. Consistent rows plan as before.
#[cfg(test)]
mod tests_bh_plan_shape_audit {
    use super::*;

    fn shaped(
        inputs: Vec<(String, i32)>,
        pattern: Option<(usize, usize, Vec<Option<String>>)>,
    ) -> Recipe {
        Recipe {
            id: "gem:plan_shape".to_string(),
            kind: RecipeKind::Shaped,
            inputs,
            pattern,
            output: Stack::new("minecraft:diamond", 1),
            xp: 0.0,
            cook_ticks: 0,
        }
    }

    #[test]
    fn inconsistent_shaped_row_plans_nothing() {
        let avail = vec![
            ("minecraft:oak_planks".to_string(), 64)];
        let one = vec![
            ("minecraft:oak_planks".to_string(), 1)];
        let cell = Some("minecraft:oak_planks".to_string());
        // Empty and all-`None` patterns: the old manual
        // plan delivered the output consuming nothing.
        for pattern in [
            Some((0, 0, Vec::new())),
            Some((1, 1, vec![None])),
            None,
        ] {
            let recipe = shaped(one.clone(), pattern);
            for auto in [true, false] {
                assert!(plan_recipe_book_craft(
                    &recipe, 2, &avail, 1, auto).is_none(),
                    "auto={auto}");
            }
        }
        // Pattern overcounts `inputs` (2 cells, 1 unit):
        // the old manual plan charged both cells.
        let recipe = shaped(one.clone(),
            Some((1, 2, vec![cell.clone(), cell.clone()])));
        for auto in [true, false] {
            assert!(plan_recipe_book_craft(
                &recipe, 2, &avail, 1, auto).is_none(),
                "auto={auto}");
        }
        // Non-positive input count beside a real one.
        let recipe = shaped(
            vec![("minecraft:oak_planks".to_string(), 1),
                 ("minecraft:stone".to_string(), -1)],
            Some((1, 1, vec![cell])));
        assert!(plan_recipe_book_craft(
            &recipe, 2, &avail, 1, false).is_none());
        // Consistent synthetic row and a table row plan
        // exactly as before.
        let recipe = shaped(one,
            Some((1, 1,
                  vec![Some(
                      "minecraft:oak_planks".to_string())])));
        let plan = plan_recipe_book_craft(
            &recipe, 2, &avail, 1, false).unwrap();
        assert_eq!(plan.consume,
            vec![("minecraft:oak_planks".to_string(), 1)]);
        assert_eq!(plan.output.name, "minecraft:diamond");
        let stick = recipe_by_id("minecraft:stick").unwrap();
        let plan = plan_recipe_book_craft(
            stick, 2, &avail, 1, false).unwrap();
        assert_eq!((plan.crafts, plan.output.count), (1, 4));
    }
}

// Tag-expansion namespace audit (see file header): a
// foreign datapack ingredient spelled like a vanilla
// tag representative stays exact, and a foreign
// output/id neither triggers nor suppresses a tag.
#[cfg(test)]
mod tests_bh_tag_expansion_namespace_audit {
    use super::*;

    fn shapeless(id: &str, ingredient: &str,
                 result: &str) -> Recipe {
        datapack_recipe(id, &serde_json::json!({
            "type": "minecraft:crafting_shapeless",
            "ingredients": [ingredient],
            "result": { "id": result },
        })).unwrap()
    }

    #[test]
    fn foreign_tag_spellings_stay_exact() {
        // `gem:oak_planks` is one exact foreign item:
        // it matches itself, never the vanilla #planks
        // set the old `short_name` read expanded it to
        // (which also left the foreign item itself out
        // of its own candidate set).
        let recipe = shapeless("gem:plank_block",
            "gem:oak_planks", "gem:plank_block");
        assert!(ingredient_matches(&recipe,
            "gem:oak_planks", "gem:oak_planks"));
        assert!(!ingredient_matches(&recipe,
            "gem:oak_planks", "minecraft:oak_planks"));
        assert!(!ingredient_matches(&recipe,
            "gem:oak_planks", "minecraft:spruce_planks"));
        // A foreign output spelled like a tag trigger
        // does not widen a vanilla ingredient: the
        // furnace stone set belongs to the vanilla
        // furnace row, not to `gem:furnace`.
        let recipe = shapeless("gem:furnace_recipe",
            "minecraft:cobblestone", "gem:furnace");
        assert!(ingredient_matches(&recipe,
            "minecraft:cobblestone",
            "minecraft:cobblestone"));
        assert!(!ingredient_matches(&recipe,
            "minecraft:cobblestone",
            "minecraft:cobbled_deepslate"));
        assert!(!ingredient_matches(&recipe,
            "minecraft:cobblestone",
            "minecraft:blackstone"));
        // A foreign wood-named output/id does not
        // suppress the planks tag either: suppression
        // is the vanilla wood-specific-output rule, and
        // `gem:oak_chair` is not a vanilla oak item.
        let recipe = shapeless("gem:oak_chair",
            "minecraft:oak_planks", "gem:oak_chair");
        assert!(ingredient_matches(&recipe,
            "minecraft:oak_planks",
            "minecraft:spruce_planks"));
    }
}

// Canonical-name fast path: an already-canonical held
// name is borrowed (no per-tick allocation in the
// station / cook_xp / unlock lookups), while alias,
// bare and non-plain spellings still take the owner
// normalisation and land on exactly the string
// `canonical_item_name` always produced.
#[cfg(test)]
mod tests_crafting_canonical_cow {
    use super::*;
    use std::borrow::Cow;

    #[test]
    fn canonical_names_borrow_aliases_allocate() {
        for name in ["minecraft:raw_iron",
                     "minecraft:oak_planks",
                     "gem:ruby_ore", "other:bricks"] {
            assert!(matches!(canonical_item_cow(name),
                Some(Cow::Borrowed(_))), "{name}");
            assert_eq!(canonical_item_cow(name).as_deref(),
                Some(name), "{name}");
            assert!(matches!(station_input(name),
                Some(Cow::Borrowed(_))), "{name}");
        }
        for (name, want) in [
            ("minecraft:bricks", "minecraft:brick_block"),
            ("bricks", "minecraft:brick_block"),
            ("raw_iron", "minecraft:raw_iron"),
            ("minecraft:red_bed", "minecraft:bed"),
            ("minecraft:white_banner", "minecraft:banner"),
        ] {
            assert!(matches!(canonical_item_cow(name),
                Some(Cow::Owned(_))), "{name}");
            assert_eq!(canonical_item_cow(name).as_deref(),
                Some(want), "{name}");
        }
        // Non-plain spellings never take the fast path,
        // and still agree with the allocating owner.
        for name in ["minecraft:Stone", "minecraft:a/b",
                     "minecraft:.."] {
            assert!(matches!(canonical_item_cow(name),
                Some(Cow::Owned(_))), "{name}");
        }
        for name in ["minecraft:Stone", "minecraft:a/b",
                     "minecraft:..", "GEM:Ruby_Ore"] {
            assert_eq!(
                canonical_item_cow(name).map(Cow::into_owned),
                canonical_item_name(name), "{name}");
        }
        for bad in ["", "minecraft:", "gem:", ":stick",
                    "minecraft:other:stick"] {
            assert!(canonical_item_cow(bad).is_none(), "{bad}");
            assert!(station_input(bad).is_none(), "{bad}");
        }
        // Live lookups through the borrowed form.
        assert_eq!(cook_result(RecipeKind::Smelting,
            "minecraft:raw_iron")
            .map(|r| r.output.name.as_str()),
            Some("minecraft:iron_ingot"));
        assert!(cook_result(RecipeKind::Smelting,
            "other:raw_iron").is_none());
        assert_eq!(cook_xp("minecraft:iron_ingot"), 0.7);
        assert_eq!(cook_xp("other:iron_ingot"), 0.0);
    }
}

// Shapeless assignment: match matrix + failed-state
// memo must keep the exact verdicts of the plain
// backtracking search -- tag cells interchangeable,
// an exact ingredient never stolen by a tag cell,
// and a dead end reached through many permutations
// of the same used-set still refused.
#[cfg(test)]
mod tests_crafting_shapeless_memo {
    use super::*;

    fn synthetic(inputs: Vec<(&str, i32)>) -> Recipe {
        Recipe {
            id: "minecraft:test_shapeless_memo".to_string(),
            kind: RecipeKind::Shapeless,
            inputs: inputs.into_iter()
                .map(|(name, count)| (name.to_string(), count))
                .collect(),
            pattern: None,
            output: Stack::new("minecraft:barrel", 1),
            xp: 0.0,
            cook_ticks: 0,
        }
    }

    fn matches(recipe: &Recipe, cells: &[&str]) -> bool {
        let stacks: Vec<Stack> = cells.iter()
            .map(|name| Stack::new(name, 1)).collect();
        let present: Vec<&Stack> = stacks.iter().collect();
        shapeless_matches(recipe, None, &present)
    }

    #[test]
    fn shapeless_memo_keeps_verdicts() {
        // Eight tag (any-planks) cells + one exact
        // stone: covered only with the stone present.
        let recipe = synthetic(vec![
            ("minecraft:oak_planks", 8),
            ("minecraft:stone", 1),
        ]);
        let mut cells = vec!["minecraft:spruce_planks"; 8];
        cells.push("minecraft:stone");
        assert!(matches(&recipe, &cells));
        // Nine interchangeable plank cells cannot
        // cover the exact stone (the permutation
        // dead end the memo collapses).
        assert!(!matches(&recipe,
            &vec!["minecraft:spruce_planks"; 9]));
        // Count mismatch refuses before any search.
        assert!(!matches(&recipe,
            &vec!["minecraft:spruce_planks"; 8]));

        // Tag cell must not steal the only cell an
        // exact ingredient can use: oak-planks want
        // (any planks) + spruce-planks want (exact),
        // spruce offered first.
        let recipe = synthetic(vec![
            ("minecraft:oak_planks", 1),
            ("minecraft:spruce_planks", 1),
        ]);
        assert!(matches(&recipe, &[
            "minecraft:spruce_planks",
            "minecraft:birch_planks",
        ]));
        assert!(!matches(&recipe, &[
            "minecraft:birch_planks",
            "minecraft:birch_planks",
        ]));
    }
}

// Unit-expansion audit (see file header): the unit
// total is judged before expansion, so a corrupt
// huge count refuses instead of allocating one want
// per unit, and a non-positive count beside a real
// one is never silently dropped.
#[cfg(test)]
mod tests_bh_unit_expansion_audit {
    use super::*;

    fn synthetic(inputs: Vec<(&str, i32)>) -> Recipe {
        Recipe {
            id: "gem:unit_expansion".to_string(),
            kind: RecipeKind::Shapeless,
            inputs: inputs.into_iter()
                .map(|(name, count)| (name.to_string(), count))
                .collect(),
            pattern: None,
            output: Stack::new("minecraft:diamond", 1),
            xp: 0.0,
            cook_ticks: 0,
        }
    }

    #[test]
    fn huge_or_non_positive_counts_refuse_unexpanded() {
        // Huge count: both entry points refuse at
        // once and the grid cell stays whole (the old
        // expansion allocated i32::MAX wants first).
        let recipe = synthetic(vec![
            ("minecraft:oak_planks", i32::MAX)]);
        let cell = Stack::new("minecraft:oak_planks", 3);
        assert!(!shapeless_matches(
            &recipe, None, &[&cell]));
        let mut grid = vec![
            Some(cell), None, None, None];
        assert!(consume_grid(&mut grid, &recipe).is_empty());
        assert_eq!(grid[0].as_ref().unwrap().count, 3);
        // Non-positive beside a real input: the old
        // shapeless matcher dropped it and matched.
        for bad in [0, -1] {
            let recipe = synthetic(vec![
                ("minecraft:oak_planks", 1),
                ("minecraft:stone", bad),
            ]);
            let cell = Stack::new("minecraft:oak_planks", 1);
            assert!(!shapeless_matches(
                &recipe, None, &[&cell]), "count={bad}");
            let mut grid = vec![
                Some(cell), None, None, None];
            assert!(consume_grid(&mut grid, &recipe)
                .is_empty(), "count={bad}");
            assert_eq!(grid[0].as_ref().unwrap().count, 1);
        }
        // A well-formed synthetic row still matches
        // and consumes exactly one unit per cell.
        let recipe = synthetic(vec![
            ("minecraft:oak_planks", 2)]);
        let mut grid = vec![
            Some(Stack::new("minecraft:oak_planks", 2)),
            Some(Stack::new("minecraft:spruce_planks", 2)),
            None, None,
        ];
        assert!(consume_grid(&mut grid, &recipe).is_empty());
        assert_eq!(grid[0].as_ref().unwrap().count, 1);
        assert_eq!(grid[1].as_ref().unwrap().count, 1);
    }
}

// Duplicate-pool planner audit: duplicate `available`
// entries pool together in `max_crafts` and the auto
// flow, but the manual recipe-book path required each
// grid cell's `crafts` from a single entry, refusing a
// plan the pool covers. Same-name positive entries now
// aggregate before either path; a negative duplicate
// still cancels nothing.
#[cfg(test)]
mod tests_crafting_duplicate_pool_plan {
    use super::*;

    #[test]
    fn manual_plan_pools_duplicate_entries() {
        let stick = recipe_by_id("minecraft:stick").unwrap();
        // Split pool: 1 + 3 oak planks, 2 crafts need
        // 2 planks in each of the two grid cells.
        let split = vec![
            ("minecraft:oak_planks".to_string(), 1),
            ("minecraft:oak_planks".to_string(), 3),
            ("minecraft:oak_planks".to_string(), -64),
        ];
        assert_eq!(max_crafts(stick, &split), 2);
        let plan = plan_recipe_book_craft(
            stick, 2, &split, 2, false).unwrap();
        assert_eq!((plan.crafts, plan.output.count), (2, 8));
        assert_eq!(plan.consume,
            vec![("minecraft:oak_planks".to_string(), 4)]);
        assert_eq!(plan.grid_cells.iter().flatten().count(), 2);
        // Identical to the aggregated pool, manual and
        // auto alike; the negative entry changed nothing.
        let whole = vec![
            ("minecraft:oak_planks".to_string(), 4)];
        assert_eq!(plan, plan_recipe_book_craft(
            stick, 2, &whole, 2, false).unwrap());
        assert_eq!(
            plan_recipe_book_craft(stick, 2, &split, 1, true),
            plan_recipe_book_craft(stick, 2, &whole, 1, true));
        // A short split pool caps at what it covers
        // (1 craft), and an empty pool still refuses.
        let short = vec![
            ("minecraft:oak_planks".to_string(), 1),
            ("minecraft:oak_planks".to_string(), 2),
        ];
        let plan = plan_recipe_book_craft(
            stick, 2, &short, 2, false).unwrap();
        assert_eq!((plan.crafts, plan.output.count), (1, 4));
        let empty = vec![
            ("minecraft:oak_planks".to_string(), 1),
            ("minecraft:oak_planks".to_string(), -1),
        ];
        assert!(plan_recipe_book_craft(
            stick, 2, &empty, 1, false).is_none());
    }
}

// Empty-cell carrier audit (see file header): the
// carrier scans in `match_grid` took the first
// bundle/shulker cell even when it was empty
// (count <= 0), so a phantom cell donated or
// hijacked contents/NBT; the stack-taking smithing
// and bundle-weight entries likewise read an empty
// stack as a real item.
#[cfg(test)]
mod tests_crafting_empty_carrier_audit {
    use super::*;

    // Well-formed root compound {x: 5}, as in the
    // carrier tests above.
    fn carrier() -> Vec<u8> {
        vec![10, 0, 0, 1, 0, 1, b'x', 5, 0]
    }
    fn phantom_bundle() -> Stack {
        let mut phantom = Stack::with_bundle(
            "minecraft:bundle", 0, 0,
            vec![Stack::new("minecraft:stone", 32)]);
        phantom.nbt = Some(carrier());
        phantom
    }

    #[test]
    fn empty_cells_donate_no_carrier() {
        // Fresh bundle (string + leather) beside a
        // phantom filled bundle: plain output, no
        // contents/NBT copied from the empty cell.
        let g = vec![
            Some(phantom_bundle()),
            Some(Stack::new("minecraft:string", 1)),
            Some(Stack::new("minecraft:leather", 1)),
            None,
        ];
        let (_, out) = match_grid(&g).unwrap();
        assert_eq!(out.name, "minecraft:bundle");
        assert!(out.bundle.is_none());
        assert!(out.nbt_bytes().is_none());

        // Dyeing the real filled bundle, phantom
        // first in grid order: the real contents and
        // carrier win, not the phantom's.
        let mut real = Stack::with_bundle(
            "minecraft:bundle", 1, 0,
            vec![Stack::new("minecraft:diamond", 2)]);
        real.nbt = Some(carrier());
        let g = vec![
            Some(phantom_bundle()),
            Some(real),
            Some(Stack::new("minecraft:red_dye", 1)),
            None,
        ];
        let (_, out) = match_grid(&g).unwrap();
        assert_eq!(out.name, "minecraft:red_bundle");
        assert_eq!(out.bundle_contents().len(), 1);
        assert_eq!(out.bundle_contents()[0].name,
            "minecraft:diamond");
        assert_eq!(out.bundle_contents()[0].count, 2);
        assert_eq!(out.nbt_bytes(),
            Some(&carrier()[..]));

        // A malformed phantom carrier refuses
        // nothing: it is no part of the craft.
        let mut bad = phantom_bundle();
        bad.nbt = Some(vec![10, 0, 0, 99]);
        let g = vec![
            Some(bad),
            Some(Stack::with_bundle(
                "minecraft:bundle", 1, 0,
                vec![Stack::new("minecraft:diamond", 1)])),
            Some(Stack::new("minecraft:red_dye", 1)),
            None,
        ];
        assert!(match_grid(&g).is_some());

        // Dyeing a plain shulker beside a phantom
        // filled one: no contents ride across.
        let mut phantom_box =
            Stack::new("minecraft:shulker_box", 0);
        phantom_box.nbt = Some(carrier());
        let g = vec![
            Some(phantom_box),
            Some(Stack::new("minecraft:shulker_box", 1)),
            Some(Stack::new("minecraft:red_dye", 1)),
            None,
        ];
        let (_, out) = match_grid(&g).unwrap();
        assert_eq!(out.name, "minecraft:red_shulker_box");
        assert!(out.nbt_bytes().is_none());
    }

    #[test]
    fn empty_stack_entries_refuse() {
        // Smithing: an empty base mints no upgrade,
        // however flavoured; the real base still does.
        for count in [0, -1] {
            let mut base = Stack::new(
                "minecraft:diamond_sword", count);
            base.nbt = Some(carrier());
            assert!(smithing_result_output_stack(
                "netherite_upgrade_smithing_template",
                &base, "netherite_ingot").is_none(),
                "count={count}");
        }
        let base =
            Stack::new("minecraft:diamond_sword", 1);
        assert!(smithing_result_output_stack(
            "netherite_upgrade_smithing_template",
            &base, "netherite_ingot").is_some());

        // Bundle weight: an empty filled bundle
        // weighs nothing (None), the real one weighs.
        let max64 = |_: &str| 64;
        assert_eq!(stack_bundle_weight(
            &phantom_bundle(), &max64), None);
        let real = Stack::with_bundle(
            "minecraft:bundle", 1, 0,
            vec![Stack::new("minecraft:stone", 32)]);
        let (num, den) =
            stack_bundle_weight(&real, &max64).unwrap();
        assert_eq!(num * 2, den);
    }
}
