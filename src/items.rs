//! Vanilla item/system tables + pure interaction logic (Bedrock
//! 1.21.50, protocol 766), audit 2026-12-14. See docs/VANILLA_GAPS.md
//! for what is wired in server.rs today vs. what only lives here as
//! integrator-ready logic (server/entities/packets were busy in
//! parallel, so nothing here touches the network or world state).
//!
//! Included from `inventory.rs` as `inventory::items`, same pattern as
//! `inventory::gameplay`, so lib.rs needs no edit.
//!
//! Attribution: table *shape* (food nutrition/saturation, potion
//! durations, tool tiers) follows the component model in Velors
//! (velors-rust/velors @ 9fdce81, crates/velors-items), used under
//! LGPL-3.0-or-later; values are the Bedrock 1.21.50 wiki values,
//! which differ from Java/Velors in places (noted inline).
//!
//! BH Velors wiring, honestly split (Supervisor C tautology audit):
//! DIRECT vendored calls where Velors owns the arithmetic -- mining
//! (`velors_items::mining::{destroy_speed,destroy_progress}` in
//! `dig_speed`/`break_time_seconds`/`break_ticks`), bundle
//! weight/room/shown/bar (`velors_items::bundle::
//! CustomBundleContents`), food (`velors_world::food::FoodData::
//! eat_properties`, `player_food::can_eat`) and shield blocking
//! (`velors_world::blocking_rules`, preset owned HERE as the pub
//! canonical `shield_rules`; `velors_adapter::shield_rules` must
//! delegate to it, not restate the preset; the same preset is
//! projected as the catalog shield's `minecraft:blocks_attacks`
//! via `shield_blocks_attacks`, so piglin admire-finish in the
//! entities shadow level keeps an off-hand shield).
//! Bedrock-boundary component values (no Velors `items.json`
//! catalog ships in this repo, so item *definitions* cannot be
//! read from the vendored crate; `velors_item_definition` projects
//! the Bedrock tables into Velors's `ItemInfo` shape) resolved by
//! Velors logic: `use_cooldown_ticks`/`use_cooldown_group`
//! (`velors_items::cooldowns::{component,group}`, Bedrock seconds
//! as the prototype component; cooldown *state* has one owner,
//! `player::Player::item_cooldowns` via
//! `velors_adapter::BedrockCooldowns`), mining/weapon wear
//! (`Items::{mining_damage,weapon_damage,weapon_disable_blocking}`
//! over Bedrock tool/weapon components), use animation
//! (`velors_items::use_animation::animation_name`), food
//! `eat_ticks`
//! (32 normal / 16 dried kelp) and bundle insert/remove (Velors
//! `try_insert_with_limit`/`remove_one` deciding the surgery,
//! identity mapped back to `packets::ItemStack`s so
//! meta/NBT/stack_id/nested bundle survive). Max stack has one source,
//! `registry::Registry::max_stack_size`, delegated to by
//! `vanilla_max_stack` and fed to Velors as the stack's
//! `minecraft:max_stack_size` component. Root Cargo.toml carries
//! the `velors-items` path dependency.
//!
//! Consumable/death-protection projection: definitions
//! (`velors_consumable[_meta]`, `velors_death_protection`)
//! decode local Bedrock seconds/effects through Velors
//! `items::parse_consumable` / `parse_death_effects`;
//! values still come from Bedrock tables, not a Velors
//! catalog -- candidate only, NOT phone-verified.
//! Adoption contract (wave 5, grep-verified in server.rs):
//! `consumable_plan` is the ONE production entry for
//! eat/drink -- 6 server call sites (food, potion and
//! ominous bottle, each at start for ticks and rebuilt at
//! completion for effects/remainder/cooldown;
//! `near_trial_spawner` is evaluated only at ominous
//! completion, and an unknown potion aux yields `None`
//! at start so the drink is refused, never water).
//! `velors_consumable[_meta|_for_use]` are the projection
//! layer under the plan, with zero callers outside this
//! file; do not call them "the live path".
//! `consumable_plan_with_flower` is called at eat
//! completion with the flower from the server's
//! `stew_flowers` side-map, and also reads the full stew
//! meta/aux range 0..=12 off the Bedrock aux carrier
//! (`flowers::STEW_AUX_FLOWERS`): crafting sets the aux
//! and the server passes the held stack's real meta, so
//! a carrier-less stew (loot/give) eats with its aux
//! effect, aux 0 = poppy included. Totem rescue calls
//! `velors_death_protection` directly (no plan: it is not
//! a held use).
//! Likewise the Route B item catalog (`item_catalog`) is
//! built from Bedrock tables in Velors's `ItemInfo` shape
//! -- it is not `Items::load`, no Velors `items.json`
//! ships. Route B consumers today, exhaustively (re-grep
//! `item_catalog`/`velors_item_catalog` outside this file):
//! (a) entities shadow level, via
//! `velors_adapter::velors_item_catalog()` in
//! `VelorsLevel::new` (entities.rs, stored
//! `&'static` read-only `items` table; the old per-pass
//! `build_items` synthesis is deleted); (b) startup warmup
//! only in lib.rs `warm_startup_catalogs` and main.rs
//! `warm_startup_catalogs` (build + audit count, no gameplay
//! read); (c) the adapter lend itself + its test; (d) IN-FILE
//! live readers (this lane): `shield_disable_ticks`,
//! `mining_tool_wear`, `weapon_hit_wear` and
//! `item_max_durability` read the catalog prototype through
//! Velors `Items::{weapon_disable_blocking,mining_damage,
//! weapon_damage}` / `durability::stack_max_damage` on a bare
//! stack, but only through the non-blocking
//! `item_catalog_if_built` (`OnceLock::get`): they never
//! trigger or queue behind the catalog build, and fall back
//! to the injected-component-over-empty read on a catalog
//! miss (renamed/unknown id) or while it is still unbuilt,
//! so no value changes either way (deadlock fix, see
//! `item_catalog_if_built`). `velors_item_definition` uses the
//! `*_catalog_free` forms (it runs inside the catalog OnceLock
//! build; the public forms would re-enter it). Remaining
//! `Items::empty()` sites, audited: bundle weight/room/contents
//! (clean_stack hazard, see `velors_bundle_stack` -- a loaded
//! catalog would strip prototype-equal max-stack overrides and
//! re-weigh Bedrock stacks), the catalog-free fallbacks above,
//! and the catalog builder's own empty seed. Eat/drink read
//! `consumable_plan`, totem reads `velors_death_protection`
//! -- none of them read catalog entries, whose potion/
//! ominous consumable is the meta-0 prototype only, never
//! a held stack's plan. Not phone-verified
//! (docs/SUPERVISOR_ENTITIES_CATALOG.md).
//!
//! Caller audit 2026-12-16 (grep, this lane): 221 pub items;
//! 81 referenced outside this file (incl. other files' tests),
//! most of the rest are types/tables consumed by live in-file
//! entry points. True orphans (no caller anywhere) after wiring
//! `till_result`/`path_result` into `item_on_block`:
//! OBSERVER_PULSE_TICKS, PRESSURE_PLATE_TICKS (redstone.rs owns
//! pulse/plate state), bone_meal_growth_jump,
//! bone_meal_sapling_chance (block_tick::bonemeal_use owns
//! validity/growth), wind_charge_push, wind_burst_velocity
//! (entities.rs owns wind burst). Deleting or
//! fake-wiring them here would not change production; their
//! owners must adopt or drop them.
//! Audit 2026-12-16 (cont.): crop drop maxima were one short
//! across wheat/carrot/potato/beetroot/nether-wart, mace
//! (breeze rod) and stone tools (cobbled deepslate) repair
//! materials were missing, the catalog piglin tags were
//! widened past vanilla, and coloured beds / bare shulker
//! box / bamboo raft / silk-only plants were misclassified;
//! all fixed in place with tests_bh_items_audit_20261216b.
//! Audit 2026-12-16 (cont. 2): dye_color_index missed the
//! lapis/cocoa dye items, and several tables keyed only the
//! Java/Velors spelling while the world/inventory send the
//! Bedrock id (melon_block, grass_path, quartz_ore,
//! waterlily, deadbush, web, dirt_with_roots, magma,
//! noteblock, trip_wire, portal, reeds, frog_spawn,
//! azalea_leaves_flowered), so those rows never matched in
//! production; both spellings now resolve (canonical_short
//! for classification, explicit arms where the returned
//! item id must stay Bedrock). Tests:
//! tests_bh_items_audit_20261216c.
//! Audit 2026-12-16 (cont. 3): bucket_fill scooped flowing
//! water/lava (server deleted the stream -- dupe), target
//! signal rounded grazes to 0 (vanilla ceil, min 1), silk
//! missed deepslate and invented chorus_plant, bone meal
//! missed nylium, lapis/cocoa could not dye signs, bare
//! Bedrock `carpet` could not dress a llama, and leaf
//! Fortune chances were linear instead of the vanilla
//! tables. Tests: tests_bh_items_audit_20261216d.
//! Audit 2026-12-16 (cont. 4): plain copper is the one
//! irregular Bedrock family (copper_block <-> waxed_copper,
//! exposed_copper scrapes to copper_block), so wax/scrape
//! invented waxed_copper_block / bare copper and the server
//! registry gate silently refused the scrape; snow block
//! fell back to a single snowball instead of 4; the Bedrock
//! beetroot crop block had no placement support / farmland
//! soil row (only Java beetroots did); bamboo could not be
//! planted on sand/gravel/itself and sugar cane not on
//! mycelium/moss. Tests: tests_bh_items_audit_20261216e.
//! Audit 2026-12-16 (cont. 5): registry state-variant blocks
//! were missed by the tables keyed on the base name --
//! lit_blast_furnace/lit_smoker were not containers,
//! lit_redstone_lamp was not redstone, the berry-bearing
//! cave-vine blocks (the only harvestable ones; plain
//! cave_vines has no berries) were not hand-use, lit
//! deepslate redstone ore had no enchanted drop/XP and silk
//! on a lit redstone ore invented a `lit_*_ore` item,
//! infested and live-coral blocks (empty normal drop in
//! data/block_registry.txt) had no silk drop while amethyst
//! buds (also empty) invented one, candle cakes were not
//! hand-use, and block_unbreakable missed the registry
//! hardness -1 names invisible_bedrock / light_block_*
//! while listing structure_void (registry hardness 0).
//! Tests: tests_bh_items_audit_20261216f.
//! Audit 2026-12-16 (cont. 6): drop table vs the registry
//! drop column -- soul campfire gave charcoal like a plain
//! campfire (registry drop is soul_soil), ender chest had
//! no silk drop and fell back to a single obsidian (silk:
//! itself, bare: 8 obsidian), nylium had no silk drop
//! (bare netherrack is correct), beehive fell back to the
//! registry's self drop bare-handed (silk-only like the
//! nest), double slabs fell back to one slab instead of
//! two, and dead coral / chiseled bookshelf / small
//! dripleaf have an empty registry drop yet drop
//! themselves in vanilla, so the fallback gave nothing.
//! Suspicious sand+gravel are the opposite: empty
//! registry drop and vanilla drops nothing when broken,
//! even with Silk Touch, so they deliberately have no
//! arm here (a self-drop arm was a P0 regression --
//! mine/carry/place/brush -- and is reverted).
//! Tests: tests_bh_items_audit_20261216g.
//! Audit 2026-12-16 (cont. 7): smithing had no identity-
//! preserving output in this file -- production
//! `server::smithing_output` builds a FRESH stack from the
//! recipe row name, eating the base's stack_id (enchants/
//! rename/damage side maps), meta and NBT (incl. an existing
//! trim) on netherite upgrade, and armor trim was a dead
//! path (`crafting::trim_plan` has no production caller, no
//! smithing recipe row matches a trim template).
//! `smithing_output_stack` below is the one entry covering
//! both: clone-of-base upgrade + Bedrock `Trim{Material,
//! Pattern}` NBT application. Adoption contract: server
//! lane switches `smithing_output` to it with the held base
//! stack; until then this is integrator-ready, NOT live,
//! and trim still does not work in game. Tests:
//! tests_bh_items_smithing_identity.
//! Audit 2026-12-16 (cont. 8): the last multi-entry rows of
//! the registry drop column had no arm here --
//! gilded_blackstone (registry: itself,gold_nugget) fell
//! back to plain blackstone 90% of the time and had no silk
//! drop, and pitcher_crop (registry:
//! pitcher_plant,pitcher_pod) fell back to drops[0], so a
//! just-planted pod broke into a mature pitcher plant.
//! Mushroom blocks likewise fell back to exactly one
//! mushroom instead of vanilla 0..=2 (stem: empty registry
//! drop, still nothing bare). No drop item is introduced
//! beyond the registry column. Tests:
//! tests_bh_items_audit_20261216h.
//! Audit 2026-12-16 (cont. 9): the remaining registry
//! silk/empty-drop rows -- a live coral wall fan never
//! matched the silk suffixes (`_coral_wall_fan` ends in
//! neither `_coral` nor `_coral_fan`), so its fan-item
//! strip was unreachable; pale hanging moss had no silk
//! row like the other hanging plants; creaking_heart fell
//! back to the registry's single resin_clump with no silk
//! row (vanilla: silk keeps the heart, bare 1..=3 resin
//! clumps, Fortune +1 to the maximum per level);
//! amethyst buds were listed as dropping nothing even
//! with silk (vanilla: silk keeps the bud stage, bare
//! nothing); Bedrock grass_path had no silk row (silk
//! keeps the path, bare dirt is the registry fallback);
//! and ore_xp paid only plain sculk, missing the 5 XP
//! every other sculk-family block except the vein drops
//! bare. No drop item is introduced beyond a registry
//! drop or the block's own item. Tests:
//! tests_bh_items_audit_20261216i.
//! Audit 2026-12-16 (cont. 10): placement support missed
//! whole registry families, so they read as support-free
//! (placeable in mid-air): coral plants/fans and the
//! aquatic seagrass/kelp (sturdy below, Velors
//! BaseCoralPlantType / Seagrass / GrowingPlant in
//! survive.rs), amethyst buds/cluster, cocoa, end rod,
//! lightning rod, pointed dripstone, resin clump and
//! heads/skulls (attached face; the multiface lichen /
//! vein / resin and the face-attached rods also mount on
//! floor/ceiling, which the side-only gate refused, and
//! dripstone mounts only top/bottom), bare Bedrock
//! `carpet`, and the soil plants big/small dripleaf,
//! nether sprouts and crimson/warped roots (sprouts on
//! soul soil, roots on their own nylium). Lily pad /
//! frogspawn stay support-free here: their support is a
//! water surface, which this enum cannot express.
//! Tests: tests_bh_items_audit_20261216j.
//! Audit 2026-12-16 (cont. 11): `bone_meal_works` missed
//! Velors bonemeal Kinds -- sea pickle, big/small dripleaf,
//! pale moss block/carpet/hanging moss (+ moss carpet),
//! rooted dirt, mangrove leaves, twisting/weeping vines --
//! plus torchflower; all in now under their Bedrock registry
//! spellings, with berry-carrying cave vines and non-mangrove
//! leaves kept out. The function still has no production
//! caller and `block_tick::bonemeal_use` still passes on
//! dripleaf / pale moss block+carpet / mangrove leaves, so
//! this is classification only, NOT live. Tests:
//! tests_bh_items_audit_20261216k.
//! Audit 2026-12-16 (cont. 12): placement support still
//! missed the bell (the enum comment said "bell on wall"
//! but no list held it, so it read support-free; Velors
//! Bell canSurvive needs a sturdy face for floor, ceiling
//! and wall attachments alike, so it is AttachedFace on
//! any face like lever/button) and twisting vines (the
//! upward GrowingPlant: sturdy below or itself, mirroring
//! weeping vines' SolidAbove). soil_supports also keyed
//! only `bamboo`, so the bamboo_sapling block fell to the
//! default dirt row and refused sand/gravel/bamboo while
//! accepting soul soil/nylium; Velors checks one
//! supports_bamboo tag for BambooSapling|BambooStalk, so
//! both names share the row now. Grindstone deliberately
//! stays support-free (Velors Class::Grindstone canSurvive
//! is unconditionally true). Still no production caller
//! for placement_support/placement_allowed/soil_supports
//! outside this file (grep: tests + internal use only),
//! so this is classification only, NOT live. Tests:
//! tests_bh_items_audit_20261216l.
//! Audit 2026-12-16 (cont. 13): dispenser rows -- a
//! dispensed fire charge launches a small fireball, it
//! does not ignite the front cell like flint and steel
//! (new ShootFireball; the old Ignite mapping set a fire
//! block in front), an armor stand is placed as an
//! entity (new PlaceArmorStand), and shield / llama
//! carpet (bare Bedrock `carpet` + coloured) / chest
//! (tamed llama/donkey/mule) are equip rows that read as
//! plain drops. block_interact HandUse missed the vault
//! (trial-key use), signs (hand-edited) and candles
//! (hand-extinguished). Honest caller status:
//! dispenser_action is live via containers::dispense_one
//! into server::dispense_from, but EquipArmor /
//! ShootFireball / PlaceArmorStand have no server arm
//! (wildcard drop; fire charge at least stops placing a
//! wrong fire block), and try_hand_use_block defaults
//! false for vault/sign/candle -- classification only,
//! NOT live output, until those server arms land.
//! Tests: tests_bh_items_audit_20261216m.
//! Audit 2026-12-16 (cont. 14): placement gate face/state
//! forms -- the Bedrock frame/glow_frame blocks (item
//! frames, facing state 0..=5 in the registry) read as
//! support-free and are AttachedFace on any face now;
//! the Bedrock torch family is one block whose
//! torch_facing_direction covers top+side (no wall_torch
//! block, no ceiling form), so a side click needs the
//! attached face, not a solid below, and a ceiling click
//! is refused; lantern/soul_lantern carry a hanging bit,
//! so a ceiling click needs a solid above, not below
//! (a side click's upper-half hanging form needs click
//! height, which PlacementFacts does not carry, and
//! stays standing/below); a side-clicked hanging sign
//! is the wall form and needs the attached face, not
//! above. Self-stacking the gate refused: twisting
//! vines and kelp on themselves (GrowingPlant; the
//! cont. 12 comment already promised "or itself" for
//! twisting), chorus plant/flower on chorus plant and
//! big dripleaf on itself (Velors survive.rs
//! ChorusPlant/ChorusFlower/BigDripleaf). Fence gates
//! were SolidBelow with no Velors canSurvive behind
//! it (Class::FenceGate has no survive arm) and are
//! support-free now, like the grindstone; leaf litter
//! (Java name only, no 1.21.50 registry row) is
//! Velors LeafLitter sturdy-below, not SoilBelow.
//! Weeping/cave vines on themselves stay unexpressible
//! (no above-block name in the gate signature). Still
//! no production caller for placement_support/
//! placement_allowed/soil_supports outside this file
//! (grep: tests + internal use only), so this is
//! classification only, NOT live. Tests:
//! tests_bh_items_audit_20261216n.
//! Audit 2026-12-16 (cont. 15): server adoption landed
//! since cont. 14 -- `server::placement_support_ok` is
//! the one production caller of `placement_allowed`
//! (from the place path, facts read around the target
//! cell), so the cont. 12/14 "no production caller"
//! lines are history, not current state; this table
//! is live output now, still NOT phone-verified.
//! Scaffolding read support-free, so it placed floating
//! in mid-air in production: Velors Scaffolding
//! canSurvive is distance < 7, i.e. a sturdy block
//! below (distance 0) or scaffolding below / beside
//! within reach. The gate sees only the below name,
//! so it is SolidBelow + self-stack here; the
//! velorstal bridge form (neighbour scaffolding,
//! air below) needs a neighbour fact the signature
//! does not carry and is refused until the server
//! supplies one (owed, not invented). A floor-clicked
//! hanging sign also fell through to SolidAbove here
//! while the server's face fold already required the
//! block below for that standing form; the gate now
//! matches. Server-side divergence left owed to that
//! lane: its fence-gate fold requires below/attached
//! where this table (no Velors canSurvive arm) is
//! support-free. Tests:
//! tests_bh_items_audit_20261216o.
//! Audit 2026-12-16 (cont. 16): dispenser table vs the
//! Bedrock 1.21.50 wiki rows + data/item_table.txt --
//! cont. 13's PlaceArmorStand was Java-only (a Bedrock
//! dispenser ejects an armor stand; variant deleted, zero
//! external refs), UseBucketOnMob was invented and never
//! produced (a dispensed bucket only scoops a fluid /
//! powder-snow source, it never milks; variant deleted),
//! moss_carpet / pale_moss_carpet matched the llama
//! `_carpet` equip suffix, and ice_bomb (BE projectile),
//! rapid_fertilizer (BE super fertilizer), underwater_tnt
//! and the generic spawn_egg / bare skull (aux carriers)
//! read as plain drops; spectral_arrow is not a Bedrock
//! item-table row. Bowl / milk_bucket stay DropItem (no
//! vanilla dispenser milking). Honest caller status:
//! dispenser_action is live via containers::dispense_one
//! into server::dispense_from, whose explicit arms cover
//! the six projectiles, Ignite, SpawnMob, PlaceFluid,
//! ThrowTrident, FillBottle, ChargeRespawnAnchor,
//! WaxCopper, MakeMud and PlaceShulkerBox. Server arms
//! still owed (wildcard drop today, classification only,
//! NOT live output): ScoopFluid, Bonemeal, Shear,
//! EquipArmor, PlaceBoatMinecart, BrushArmadillo,
//! ShootFireball. Worse, three owed fixes sit inside
//! existing arms: SpawnMob eats underwater_tnt and the
//! generic spawn_egg (arm matches only `tnt` /
//! `*_spawn_egg`, no eject on unknown), ThrowEggSnowball
//! shoots a snowball for ice_bomb, and MakeMud is
//! unreachable because dispense_one calls
//! dispenser_action, not dispenser_action_meta (water
//! bottle drops; containers lane). FillBottle also
//! ignores the beehive honey row dispenser_bottle_fill
//! already classifies. Tests:
//! tests_bh_items_audit_20261216p.
//! Audit 2026-12-16 (cont. 17): soil_supports rows had
//! drifted from the Velors may_place_on support tags
//! (level/survive.rs) in both directions, and this table
//! is live output via server::placement_support_ok ->
//! placement_allowed. Default vegetation admitted soul
//! soil and both nylium (supports_vegetation is
//! substrate_overworld + farmland) and missed muddy
//! mangrove roots; nether sprouts were soul-soil-only
//! and crimson/warped roots own-nylium-only
//! (supports_nether_sprouts / supports_warped_roots are
//! either nylium + vegetation + soul soil); each fungus
//! refused the other nylium; small dripleaf rooted dry
//! on any default soil (supports_small_dripleaf is clay
//! + moss block; its water-over-vegetation form needs a
//! fluid fact the gate does not carry, owed to server);
//! big dripleaf admitted pale moss/soul soil/nylium and
//! missed clay/muddy mangrove roots/stem; azalea and
//! mangrove propagule missed clay (azalea) and admitted
//! soul soil/nylium; wither rose missed netherrack/soul
//! sand and admitted nylium; dead bush admitted grass
//! block/podzol (not #dirt) and missed farmland; bamboo
//! admitted farmland (not in supports_bamboo) and missed
//! pale moss/suspicious gravel/sapling-below; sugar cane
//! missed muddy mangrove roots/pale moss. Rows now
//! spell the tags (substrate/vegetation/nylium helpers).
//! Still owed, not invented here: mushroom solid-render
//! ground + light, chorus-flower velorstal neighbour,
//! small-dripleaf water form -- none is expressible in
//! the (block, below) signature. NOT phone-verified.
//! Tests: tests_bh_items_audit_20261216q (cont. 10/12
//! assertions that encoded the old rows updated).
//! Audit 2026-12-16 (cont. 18): placement support, the
//! non-soil rows, vs Velors survive.rs + Bedrock wiki;
//! live via server::placement_support_ok. Carpets (wool,
//! moss, pale moss, bare Bedrock `carpet`) read
//! SolidBelow, so the gate refused carpet over water /
//! snow layer / another carpet: Velors Carpet is
//! !is_empty_block(below) and MossyCarpet bottom is
//! !is_air(below) -- any non-air below (wiki: any block
//! incl. non-solid except air and, Bedrock, item
//! frame), so placement_allowed keys the below name.
//! Snow layer admitted ice and farmland (both solid in
//! the registry): wiki snow sits only on a solid block
//! that is not ice and never on farmland (packed/blue
//! ice are Bedrock-legal), Velors cannot_support_
//! snow_layer. Kelp/seagrass admitted a magma block
//! below (Velors cannot_support_kelp/seagrass; wiki:
//! never on magma; Bedrock `magma` canonicalises).
//! Fire and soul fire read support-free, so a held
//! fire item placed floating: Velors Fire is sturdy
//! below or a flammable neighbour (gate facts only
//! carry below/attached solid, so that coarse pair is
//! the row), SoulFire is soul_fire_base_blocks below
//! (soul sand/soil, SoilBelow + soil arm). Daylight
//! detector, tripwire (`trip_wire`), decorated pot and
//! sniffer egg stay support-free (no Velors survive
//! arm; tripwire has an air form), flower pot keeps
//! Bedrock SolidBelow (Java floats). Still owed to
//! server, not expressible here: pale hanging moss on
//! itself (HangingMoss itself-above; gate has no above
//! name -- add it to placement_support_ok's above
//! self-stack fold beside weeping/cave vines), cocoa
//! on non-jungle-log sides (supports_cocoa; gate has
//! no attached name), flint ignition bypassing this
//! gate entirely (always `fire`, never soul fire on
//! soul sand/soil, no support check), spore-blossom
//! water, seagrass opaque-only, flower-pot slab/stair
//! state, snow full-face/override tags. NOT
//! phone-verified. Tests:
//! tests_bh_items_audit_20261216r.
//! Audit 2026-12-16 (cont. 19): tinted glass and the
//! Bedrock hard-glass family drop themselves bare (and
//! with silk); the bare arm grouped tinted_glass with
//! plain glass (empty) and the stained suffix swallowed
//! the hard_* variants. Tests:
//! tests_bh_items_audit_20261216s.
//! Audit 2026-12-16 (cont. 20): entity-equip suffix
//! traps the dispenser row already fixed --
//! entity_interact_extra still dressed a llama in
//! moss_carpet / pale_moss_carpet (wool carpets only),
//! and armor_stand_slot_for missed the bare Bedrock
//! `skull` aux carrier (helmet slot, like the named
//! heads; dispenser_action already keys it). Bedrock
//! skeleton horse deliberately stays out of the saddle
//! row (no inventory/saddle in Bedrock, unlike Java).
//! Neither function has a production caller outside
//! this file (grep: tests only), so this is
//! classification only, NOT live output, and NOT
//! phone-verified. Tests:
//! tests_bh_items_audit_20261216t.
//! Audit 2026-12-18 (wave 4): the foreign-namespace
//! hole `tool_def` closed for tools was still open on
//! the eat/drink/totem path -- `food_def`,
//! `velors_consumable_meta` (potion/ominous arms),
//! `velors_consumable_for_use`,
//! `consumable_plan_with_flower` (stew arms) and
//! `velors_death_protection` all keyed on
//! `short_name` alone, so `example:milk_bucket`
//! cleared effects, `example:potion` drank,
//! `example:suspicious_stew` ate with its flower
//! effect and `example:totem_of_undying` rescued.
//! One `foreign_namespace` gate now fronts them all
//! (tool_def reuses it); bare / `:path` /
//! `minecraft:path` unchanged. Live readers:
//! server `consumable_plan` sites, totem rescue,
//! entities fox-eaten container. NOT phone-verified.
//! Tests: tests_bh_items_audit_20261218a.
//! Audit 2026-12-18 (cont.): shield_disable_ticks and
//! weapon_hit_wear stripped the namespace BEFORE tool_def /
//! is_weapon_item, so example:iron_axe disabled shields for
//! 100t and example:iron_sword/trident/mace took weapon
//! wear -- the 20261217a assertions encoded the refusal but
//! the code never honoured it. Both (plus the catalog-free
//! form; internal bare-short callers unaffected) gate on
//! foreign_namespace(full name) first, like mining_tool_wear
//! already did via tool_def(held). Live: gameplay
//! shield_disable_ticks wrapper. NOT phone-verified.
//! Audit 2026-12-18 (cont. 2): the same hole on the other
//! live held-item entries -- item_on_block (example:iron_hoe
//! tilled, example:bone_meal fertilized via server
//! interact), dispenser_action[_meta] (example:bone_meal /
//! example:potion bonemealed / made mud via containers),
//! brew_modifier/brew_form_change (example:redstone /
//! example:gunpowder brewed), use_cooldown_component
//! (example:ender_pearl filed a vanilla cooldown),
//! compost_chance / dye_color_index, and
//! item_max_durability / repair_materials /
//! is_repair_material (example:diamond_pickaxe read 1561
//! and repaired with example:iron_ingot-shaped material).
//! All gate on foreign_namespace first; bare / `:path` /
//! `minecraft:path` unchanged. NOT phone-verified.
//! Tests: tests_bh_items_audit_20261218b.
//! Audit 2026-12-18 (cont. 3): the same hole on the
//! entity/bucket/ammo entries -- bucket_fill/bottle_fill
//! (example:cow milked, example:beehive bottled),
//! bucket_empty/is_bucket, item_on_entity /
//! entity_interact_extra (example:name_tag/lead/saddle/
//! bowl/red_carpet, and a vanilla bucket milking an
//! example:cow), can_glide_using (example:elytra) and
//! pick_arrow (example:arrow picked and consumed). All
//! gate on foreign_namespace first; bare / `:path` /
//! `minecraft:path` unchanged. NOT phone-verified.
//! Tests: tests_bh_items_audit_20261218c.
//! Audit 2026-12-18 (cont. 4): the same hole on the
//! smithing netherite upgrade -- template, base and
//! addition all keyed on `short_name` alone, so
//! `example:diamond_sword` / `example:netherite_ingot` /
//! a foreign template upgraded into a real
//! `minecraft:netherite_*` stack via the live
//! `smithing_output_stack` server caller (the trim arm
//! was already gated inside velors `bedrock_armor_trim`).
//! All three slots gate on foreign_namespace first; bare /
//! `:path` / `minecraft:path` unchanged. NOT
//! phone-verified. Tests:
//! tests_bh_items_smithing_identity::
//! netherite_upgrade_refuses_wrong_slots.
//! Structural-duplicate pass 2026-12-16 (this lane, grep of
//! src/+tests/+crates/+examples, no glob import of this
//! module): the zero-reference orphans OBSERVER_PULSE_TICKS,
//! PRESSURE_PLATE_TICKS, wind_charge_push,
//! wind_burst_velocity and build_bedrock_item_catalog are
//! deleted, as are this file's duplicate TNT_POWER
//! (velors_gameplay::tnt::PrimedTnt owns it) and goat_horn_sound
//! (animations.rs owns it) -- no caller, test or otherwise,
//! referenced any of them. bone_meal_growth_jump /
//! bone_meal_sapling_chance stay only as test-pinned
//! classification; block_tick::bonemeal_use remains the
//! live owner and they are NOT live output. Likewise the
//! velors-items-shaped surface retained here
//! (bundle/enchant-adjacent tables, equipment slot names,
//! item_data projections, the Route B catalog,
//! properties-backed durability/repair, recipe_sources
//! name qualification, use_animation decoding) remains
//! the live Bedrock-boundary owner in this file where a
//! velors-items replacement is unproven or unwired:
//! no Velors items.json catalog ships, packets::ItemStack
//! identity (meta/NBT/stack_id/nested bundle) cannot ride
//! Velors's stack type, and several wrappers
//! (craft_remainder, equipment_slot_*,
//! bundle_weight_per_piece/bundle_fits) are test-pinned
//! delegations with no production caller today -- do not
//! call them live. The dead `firework_dye_color` wrapper
//! is deleted (2026-12-18 integrator lane; zero external
//! callers, tests read `DYE_FIREWORK_COLORS` direct via
//! the live `dye_color_index`). Not phone-proven.
//! velors-items modules with
//! no src/ caller at all -- blocks,
//! content_namespaces, item_nbt,
//! native_enchantment_hooks, primary_items, random_sequences,
//! recipe_filters -- are client-render, Java-NBT or
//! mod/datapack shaped; no Bedrock catalog feeds them, so
//! they stay unwired rather than tautological. kinetic_weapon
//! is wired generically below (`kinetic_use_timing`): a
//! prototype/stack carrying the component gets the spear
//! held-use pose and 72000-tick hold, though no vanilla
//! Bedrock 766 item carries it (spear is post-1.21.50).

use crate::inventory::gameplay::short_name;

/// Bedrock id -> the Java/Velors spelling the tables below
/// are keyed by. The world and inventory carry Bedrock ids
/// (`melon_block`, `grass_path`, `quartz_ore`, `waterlily`,
/// ...; see registry BLOCK_RENAMES), so a table keyed only
/// by the Java spelling never matches in production.
/// Classification-only lookups route through this; where a
/// function *returns* an item id, the Bedrock arm is spelled
/// out so the drop keeps its Bedrock id. The rename values
/// themselves are Velors's, owned by
/// `velors_items::blocks::bedrock_java_name` (the local
/// value table is deleted); only the allowlist stays local,
/// because the Velors table also folds state variants
/// (`snow` -> `snow_block`, `lit_furnace` -> `furnace`, ...)
/// that tables below key by their Bedrock spelling.
fn canonical_short(short: &str) -> &str {
    match short {
        "waterlily" | "melon_block" | "quartz_ore" | "deadbush"
        | "web" | "dirt_with_roots" | "grass_path" | "magma"
        | "noteblock" | "trip_wire" | "portal" | "reeds"
        | "frog_spawn" | "azalea_leaves_flowered" | "tallgrass"
        | "small_dripleaf_block" | "brick_block"
        | "hardened_clay" => {
            velors_items::blocks::bedrock_java_name(short)
        }
        other => other,
    }
}

/// True iff `name` carries a non-vanilla namespace
/// (`example:apple`): a different item, never a vanilla
/// table row. Bare, `:path` and `minecraft:path` are the
/// canonical spellings internal callers pass (same
/// boundary as `item_can_perform`). Tables keyed on
/// `short_name` alone erase the namespace, so every
/// entry point that grants a vanilla effect from a
/// held-stack name gates on this first.
fn foreign_namespace(name: &str) -> bool {
    match name.split_once(':') {
        Some((ns, _)) => !ns.is_empty() && ns != "minecraft",
        None => false,
    }
}

// ---------------------------------------------------------------------------
// Food & drink
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FoodEffect {
    pub effect: &'static str,
    /// 0 = level I.
    pub amplifier: i32,
    pub duration_ticks: i64,
    /// 0.0..=1.0 probability on eat.
    pub chance: f64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FoodDef {
    pub hunger: f32,
    pub saturation: f32,
    /// 32 ticks (1.6s) normal, 16 for dried kelp.
    pub eat_ticks: i64,
    /// Golden apples / chorus fruit / honey / milk: edible at full hunger.
    pub always_edible: bool,
    /// Item left behind (bowl / glass bottle / bucket).
    pub returns: Option<&'static str>,
    pub effects: &'static [FoodEffect],
    /// Chorus fruit random teleport (<=8 blocks).
    pub teleports: bool,
    /// Honey bottle removes poison; milk bucket clears all effects.
    pub clears_poison: bool,
    pub clears_all_effects: bool,
}

const fn fe(effect: &'static str, amplifier: i32, secs: i64, chance: f64) -> FoodEffect {
    FoodEffect { effect, amplifier, duration_ticks: secs * 20, chance }
}
fn food(hunger: f32, saturation: f32) -> FoodDef {
    FoodDef {
        // Bedrock eat time: 1.6 s = 32 ticks (local table value;
        // routing it through a seconds->ticks helper would only
        // echo this literal back).
        hunger, saturation,
        eat_ticks: 32,
        always_edible: false,
        returns: None, effects: &[], teleports: false,
        clears_poison: false, clears_all_effects: false,
    }
}


const FX_HUNGER30: &[FoodEffect] = &[fe("hunger", 0, 30, 0.30)];
const FX_HUNGER30_80: &[FoodEffect] = &[fe("hunger", 0, 30, 0.80)];
const FX_POISON5_60: &[FoodEffect] = &[fe("poison", 0, 5, 0.60)];
const FX_POISON5: &[FoodEffect] = &[fe("poison", 0, 5, 1.0)];
const FX_PUFFER: &[FoodEffect] = &[fe("poison", 1, 60, 1.0),
    fe("hunger", 2, 15, 1.0), fe("nausea", 1, 15, 1.0)];
const FX_GOLDEN: &[FoodEffect] = &[fe("absorption", 0, 120, 1.0),
    fe("regeneration", 1, 5, 1.0)];
const FX_ENCHANTED: &[FoodEffect] = &[fe("absorption", 3, 120, 1.0),
    fe("regeneration", 4, 30, 1.0), fe("resistance", 0, 300, 1.0),
    fe("fire_resistance", 0, 300, 1.0)];
// Bedrock totem: Regen II 40 s (Java is 45 s — wiki W51).
const FX_TOTEM: &[FoodEffect] = &[fe("regeneration", 1, 40, 1.0),
    fe("absorption", 1, 5, 1.0), fe("fire_resistance", 0, 40, 1.0)];

/// Complete Bedrock food table. server.rs `food_value` duplicates the
/// (hunger, saturation) pairs; this is the canonical superset with
/// effects/containers/eat-time the server does not apply yet.
pub fn food_def(item_name: &str) -> Option<FoodDef> {
    // Namespace gate: `example:milk_bucket` is not milk --
    // it must not feed, clear effects or leave a bucket
    // (can_eat, the fox-eaten container and the
    // consumable projection all read this table).
    if foreign_namespace(item_name) {
        return None;
    }
    let mut d = match short_name(item_name) {
        "apple" => food(4.0, 2.4),
        "baked_potato" => food(5.0, 6.0),
        "beef" => food(3.0, 1.8),
        "beetroot" => food(1.0, 1.2),
        "beetroot_soup" => food(6.0, 7.2),
        "bread" => food(5.0, 6.0),
        "carrot" => food(3.0, 3.6),
        "chicken" => { let mut f = food(2.0, 1.2);
            f.effects = FX_HUNGER30; f }
        "chorus_fruit" => { let mut f = food(4.0, 2.4);
            f.always_edible = true; f.teleports = true; f }
        "cod" => food(2.0, 0.4),
        "cooked_beef" | "steak" => food(8.0, 12.8),
        "cooked_chicken" => food(6.0, 7.2),
        "cooked_cod" => food(5.0, 6.0),
        "cooked_mutton" => food(6.0, 9.6),
        "cooked_porkchop" => food(8.0, 12.8),
        "cooked_rabbit" => food(5.0, 6.0),
        "cooked_salmon" => food(6.0, 9.6),
        "cookie" => food(2.0, 0.4),
        "dried_kelp" => { let mut f = food(1.0, 0.6);
            f.eat_ticks = 16; f } // dried kelp: 0.8 s = 16 ticks
        "enchanted_golden_apple" => { let mut f = food(4.0, 9.6);
            f.always_edible = true;
            // Bedrock: Absorption IV 2:00, Regeneration V 0:30,
            // Resistance I 5:00, Fire Resistance 5:00 (Java differs).
            f.effects = FX_ENCHANTED; f }
        "glow_berries" => food(2.0, 0.4),
        "golden_apple" => { let mut f = food(4.0, 9.6);
            f.always_edible = true;
            f.effects = FX_GOLDEN; f }
        "golden_carrot" => food(6.0, 14.4),
        "honey_bottle" => { let mut f = food(6.0, 1.2);
            f.always_edible = true; f.clears_poison = true;
            f.eat_ticks = 40; f } // honey: 2.0 s drink, not 32t
        "melon_slice" => food(2.0, 1.2),
        "mushroom_stew" => food(6.0, 7.2),
        "mutton" => food(2.0, 1.2),
        "poisonous_potato" => { let mut f = food(2.0, 1.2);
            f.effects = FX_POISON5_60; f }
        "porkchop" => food(3.0, 1.8),
        "potato" => food(1.0, 0.6),
        "pufferfish" => { let mut f = food(1.0, 0.2);
            f.effects = FX_PUFFER; f }
        "pumpkin_pie" => food(8.0, 4.8),
        "rabbit" => food(3.0, 1.8),
        "rabbit_stew" => food(10.0, 12.0),
        "rotten_flesh" => { let mut f = food(4.0, 0.8);
            f.effects = FX_HUNGER30_80; f }
        "salmon" => food(2.0, 0.4),
        "spider_eye" => { let mut f = food(2.0, 3.2);
            f.effects = FX_POISON5; f }
        // Effect depends on the flower used (item NBT); base values here.
        "suspicious_stew" => { let mut f = food(6.0, 7.2);
            f.always_edible = true; f }
        // Bedrock saturation 1.2 (Java/Velors component: 0.4).
        "sweet_berries" => food(2.0, 1.2),
        "tropical_fish" => food(1.0, 0.2),
        // Not hunger food, but drunk the same way (32 ticks).
        "milk_bucket" => { let mut f = food(0.0, 0.0);
            f.always_edible = true; f.clears_all_effects = true; f }
        _ => return None,
    };
    d.returns = match short_name(item_name) {
        "beetroot_soup" | "mushroom_stew" | "rabbit_stew"
        | "suspicious_stew" => Some("minecraft:bowl"),
        "honey_bottle" => Some("minecraft:glass_bottle"),
        "milk_bucket" => Some("minecraft:bucket"),
        _ => None,
    };
    Some(d)
}

/// Can this be eaten now? (Survival, not full unless always-edible.)
/// Velors direct call (`player_food::can_eat` over stored state);
/// spectator gate and creative handling stay Bedrock-side exactly as
/// before (creative is not treated as invulnerable here, matching
/// the previous behaviour of this function).
pub fn can_eat(item_name: &str, hunger: f32, gamemode: i32) -> bool {
    match food_def(item_name) {
        Some(d) => {
            if gamemode == 3 {
                return false;
            }
            velors_world::player_food::bedrock_can_eat(
                hunger, d.always_edible, false)
        }
        None => false,
    }
}

/// Apply food to (hunger, saturation): vanilla caps saturation at the
/// new hunger level. Velors direct call
/// (`food::FoodData::eat_properties`); Bedrock hunger is integer
/// points, so the f32 hunger is truncated to points exactly as the
/// saturation cap already assumed.
pub fn apply_food(hunger: f32, saturation: f32, d: &FoodDef) -> (f32, f32) {
    let mut food = velors_world::food::FoodData {
        food: hunger as i32,
        saturation,
        ..Default::default()
    };
    food.eat_properties(d.hunger as i32, d.saturation);
    (food.food as f32, food.saturation)
}

// ---------------------------------------------------------------------------
// Potions (drink / splash / lingering / tipped arrow)
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PotionForm { Drink, Splash, Lingering, TippedArrow }

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PotionDef {
    /// Canonical kind key, e.g. "swiftness", "strong_swiftness",
    /// "long_swiftness". Bedrock wire form is potion/splash_potion/
    /// lingering_potion item + potion_type aux (meta); the aux
    /// table is `POTION_AUX` below and is what containers /
    /// potion drinking use.
    pub kind: &'static str,
    pub effect: Option<&'static str>,
    pub amplifier: i32,
    /// Drink duration; instant effects have 0.
    pub duration_ticks: i64,
}

const fn pot(kind: &'static str, effect: &'static str, amp: i32, secs: i64) -> PotionDef {
    PotionDef { kind, effect: Some(effect), amplifier: amp, duration_ticks: secs * 20 }
}

/// All vanilla potion kinds (base / long=redstone / strong=glowstone).
pub const POTIONS: &[PotionDef] = &[
    PotionDef { kind: "water", effect: None, amplifier: 0, duration_ticks: 0 },
    PotionDef { kind: "mundane", effect: None, amplifier: 0, duration_ticks: 0 },
    PotionDef { kind: "long_mundane", effect: None, amplifier: 0, duration_ticks: 0 },
    PotionDef { kind: "thick", effect: None, amplifier: 0, duration_ticks: 0 },
    PotionDef { kind: "awkward", effect: None, amplifier: 0, duration_ticks: 0 },
    pot("night_vision", "night_vision", 0, 180),
    pot("long_night_vision", "night_vision", 0, 480),
    pot("invisibility", "invisibility", 0, 180),
    pot("long_invisibility", "invisibility", 0, 480),
    pot("leaping", "jump_boost", 0, 180),
    pot("long_leaping", "jump_boost", 0, 480),
    pot("strong_leaping", "jump_boost", 1, 90),
    pot("fire_resistance", "fire_resistance", 0, 180),
    pot("long_fire_resistance", "fire_resistance", 0, 480),
    pot("swiftness", "speed", 0, 180),
    pot("long_swiftness", "speed", 0, 480),
    pot("strong_swiftness", "speed", 1, 90),
    pot("slowness", "slowness", 0, 90),
    pot("long_slowness", "slowness", 0, 240),
    pot("strong_slowness", "slowness", 3, 20),
    pot("water_breathing", "water_breathing", 0, 180),
    pot("long_water_breathing", "water_breathing", 0, 480),
    pot("healing", "instant_health", 0, 0),
    pot("strong_healing", "instant_health", 1, 0),
    pot("harming", "instant_damage", 0, 0),
    pot("strong_harming", "instant_damage", 1, 0),
    pot("poison", "poison", 0, 45),
    pot("long_poison", "poison", 0, 120),
    pot("strong_poison", "poison", 1, 22),
    pot("regeneration", "regeneration", 0, 45),
    pot("long_regeneration", "regeneration", 0, 120),
    pot("strong_regeneration", "regeneration", 1, 22),
    pot("strength", "strength", 0, 180),
    pot("long_strength", "strength", 0, 480),
    pot("strong_strength", "strength", 1, 90),
    pot("weakness", "weakness", 0, 90),
    pot("long_weakness", "weakness", 0, 240),
    pot("wither", "wither", 0, 40),
    // Turtle master: Resistance III + Slowness IV (second effect via
    // potion_secondary_effect).
    pot("turtle_master", "resistance", 2, 20),
    pot("long_turtle_master", "resistance", 2, 40),
    pot("strong_turtle_master", "resistance", 3, 20),
    pot("slow_falling", "slow_falling", 0, 90),
    pot("long_slow_falling", "slow_falling", 0, 240),
    pot("wind_charged", "wind_charged", 0, 180),
    pot("weaving", "weaving", 0, 180),
    pot("oozing", "oozing", 0, 180),
    pot("infested", "infested", 0, 180),
];

pub fn potion_def(kind: &str) -> Option<PotionDef> {
    POTIONS.iter().find(|p| p.kind == kind).copied()
}

/// Bedrock `potion_type` aux (item meta) <-> kind. Values are the
/// PocketMine BedrockData PotionTypeIds table (verified 2026-12-14
/// against pmmp apidoc): water 0 .. infested 46, with strong
/// slowness out of sequence at 42. This is the wire form the client
/// renders; containers::brew_transform and potion drinking use it.
pub const POTION_AUX: &[(u32, &str)] = &[
    (0, "water"), (1, "mundane"), (2, "long_mundane"), (3, "thick"),
    (4, "awkward"), (5, "night_vision"), (6, "long_night_vision"),
    (7, "invisibility"), (8, "long_invisibility"), (9, "leaping"),
    (10, "long_leaping"), (11, "strong_leaping"),
    (12, "fire_resistance"), (13, "long_fire_resistance"),
    (14, "swiftness"), (15, "long_swiftness"), (16, "strong_swiftness"),
    (17, "slowness"), (18, "long_slowness"), (19, "water_breathing"),
    (20, "long_water_breathing"), (21, "healing"),
    (22, "strong_healing"), (23, "harming"), (24, "strong_harming"),
    (25, "poison"), (26, "long_poison"), (27, "strong_poison"),
    (28, "regeneration"), (29, "long_regeneration"),
    (30, "strong_regeneration"), (31, "strength"),
    (32, "long_strength"), (33, "strong_strength"), (34, "weakness"),
    (35, "long_weakness"), (36, "wither"), (37, "turtle_master"),
    (38, "long_turtle_master"), (39, "strong_turtle_master"),
    (40, "slow_falling"), (41, "long_slow_falling"),
    (42, "strong_slowness"), (43, "wind_charged"), (44, "weaving"),
    (45, "oozing"), (46, "infested"),
];
pub fn potion_kind_from_aux(aux: u32) -> Option<&'static str> {
    POTION_AUX.iter().find(|(a, _)| *a == aux).map(|(_, k)| *k)
}

/// Canonical aux -> definition gate. `None` means the aux is
/// NOT a vanilla 1.21.50 `potion_type` (known range is the
/// `POTION_AUX` table, 0..=46 today): the caller must
/// refuse the use/throw/arrow outright -- never fall back
/// to water (aux 0 is a real, distinct water bottle), never
/// clamp, never apply nothing after a timed drink. Every
/// aux-taking API in this file (`velors_consumable_meta`,
/// `velors_consumable_for_use`, `consumable_plan[_with_
/// flower]`, `tipped_arrow_effect`, `creative_variant_
/// name`) routes through this table and inherits the
/// refusal; the exhaustive test
/// `unknown_potion_aux_refused_by_every_api` pins it.
pub fn potion_def_from_aux(aux: u32) -> Option<PotionDef> {
    potion_kind_from_aux(aux).and_then(potion_def)
}

/// True iff `aux` is a known vanilla `potion_type`.
pub fn is_known_potion_aux(aux: u32) -> bool {
    potion_kind_from_aux(aux).is_some()
}
pub fn potion_aux_from_kind(kind: &str) -> Option<u32> {
    POTION_AUX.iter().find(|(_, k)| *k == kind).map(|(a, _)| *a)
}

/// Second simultaneous effect (turtle master slowness), if any.
pub fn potion_secondary_effect(kind: &str) -> Option<(&'static str, i32, i64)> {
    match kind {
        "turtle_master" => Some(("slowness", 3, 20 * 20)),
        "long_turtle_master" => Some(("slowness", 3, 40 * 20)),
        "strong_turtle_master" => Some(("slowness", 5, 20 * 20)),
        _ => None,
    }
}

/// Effective duration by form: splash = drink, lingering = 1/4,
/// tipped arrow = 1/8 (vanilla).
pub fn potion_duration_ticks(def: &PotionDef, form: PotionForm) -> i64 {
    match form {
        PotionForm::Drink | PotionForm::Splash => def.duration_ticks,
        PotionForm::Lingering => def.duration_ticks / 4,
        PotionForm::TippedArrow => def.duration_ticks / 8,
    }
}

/// Splash falloff: full at centre, linear to 0 at 4 blocks; instant
/// effects scale the same way. Lingering cloud radius 3, 30s.
pub fn splash_factor(distance: f64) -> f64 {
    (1.0 - distance / 4.0).clamp(0.0, 1.0)
}
pub const LINGERING_RADIUS: f64 = 3.0;
pub const LINGERING_TICKS: i64 = 30 * 20;

/// Brewing modifier on a potion kind: redstone extends, glowstone
/// strengthens, fermented spider eye corrupts. (Base brewing from
/// awkward/water is in containers::brew_transform; this covers the
/// modifier step it lacks, at kind-name level. The two water
/// recipes below are the exception: containers intercepts
/// redstone/glowstone in its modifier branch before its base
/// table, so water+redstone/glowstone must resolve here or the
/// mundane/thick recipes can never brew in production.)
pub fn brew_modifier(kind: &str, ingredient: &str) -> Option<&'static str> {
    if foreign_namespace(ingredient) {
        return None;
    }
    let ing = short_name(ingredient);
    let base = kind.strip_prefix("long_").or(kind.strip_prefix("strong_"))
        .unwrap_or(kind);
    match ing {
        // Water + modifier ingredient = mundane / thick (see above).
        "redstone" if kind == "water" => Some("mundane"),
        "glowstone_dust" if kind == "water" => Some("thick"),
        // Redstone/glowstone are mutually exclusive (W100): a
        // strong potion cannot be extended, a long one cannot be
        // strengthened. Wave-2 fix: strong+redstone used to
        // silently convert to the long variant.
        "redstone" if kind.starts_with("strong_") => None,
        "glowstone_dust" if kind.starts_with("long_") => None,
        "redstone" if !kind.starts_with("long_") => {
            POTIONS.iter().map(|p| p.kind)
                .find(|k| k.strip_prefix("long_") == Some(base))
        }
        "glowstone_dust" if !kind.starts_with("strong_") => {
            POTIONS.iter().map(|p| p.kind)
                .find(|k| k.strip_prefix("strong_") == Some(base))
        }
        // Corruption is an exact recipe table, not a base-name
        // flip: the long form survives corrupting (long night
        // vision -> long invisibility, long swiftness/leaping ->
        // long slowness, long mundane -> long weakness), the
        // strong form survives only for healing/poison (-> strong
        // harming; long poison -> plain harming), enhanced
        // swiftness/leaping cannot be corrupted at all, and
        // Bedrock additionally corrupts strength (strong strength
        // -> plain weakness). The old base flip lost every long,
        // wrongly corrupted strong swiftness/leaping, and missed
        // strength entirely.
        "fermented_spider_eye" => Some(match kind {
            "night_vision" => "invisibility",
            "long_night_vision" => "long_invisibility",
            "swiftness" | "leaping" => "slowness",
            "long_swiftness" | "long_leaping" => "long_slowness",
            "healing" | "poison" | "long_poison" => "harming",
            "strong_healing" | "strong_poison" => "strong_harming",
            "water" | "awkward" | "mundane" | "thick"
            | "strength" | "strong_strength" => "weakness",
            "long_mundane" | "long_strength" => "long_weakness",
            _ => return None,
        }),
        "gunpowder" | "dragon_breath" => None, // form change, see below
        _ => None,
    }
}

/// Form change ingredient: gunpowder -> splash, dragon's breath ->
/// lingering (only from splash in vanilla).
pub fn brew_form_change(form: PotionForm, ingredient: &str) -> Option<PotionForm> {
    if foreign_namespace(ingredient) {
        return None;
    }
    match (form, short_name(ingredient)) {
        (PotionForm::Drink, "gunpowder") => Some(PotionForm::Splash),
        (PotionForm::Splash, "dragon_breath") => Some(PotionForm::Lingering),
        _ => None,
    }
}

// ---------------------------------------------------------------------------
// Buckets & bottles
// ---------------------------------------------------------------------------

/// Empty bucket used on a source block / mob -> filled bucket item.
/// Flowing water/lava is NOT scoopable (source only, as
/// `bucket_fill_source` gates by depth): the flowing arms here
/// let the server BucketFill arm fill from a stream and delete
/// it -- an infinite-water dupe the depth gate never saw,
/// because classification routed through this table.
pub fn bucket_fill(target_block_or_mob: &str) -> Option<&'static str> {
    // A foreign-namespace target (`example:cow`) is not
    // the vanilla mob/block: no milk, no bucket-catch,
    // no scooped source (the mob rows below keyed on
    // `short_name` alone).
    if foreign_namespace(target_block_or_mob) {
        return None;
    }
    // Block sources are Velors's `BucketPickup.pickupBlock`
    // decision (`level::bedrock_bucket_pickup`, buckets.rs);
    // only the mob rows (milk / bucket-catch) are local.
    if let Some(filled) =
        velors_world::level::bedrock_bucket_pickup(target_block_or_mob, 0)
    {
        return Some(filled);
    }
    Some(match short_name(target_block_or_mob) {
        "cow" | "mooshroom" | "goat" => "minecraft:milk_bucket",
        "cod" => "minecraft:cod_bucket",
        "salmon" => "minecraft:salmon_bucket",
        "tropical_fish" => "minecraft:tropical_fish_bucket",
        "pufferfish" => "minecraft:pufferfish_bucket",
        "axolotl" => "minecraft:axolotl_bucket",
        "tadpole" => "minecraft:tadpole_bucket",
        _ => return None,
    })
}

/// Filled bucket emptied: (block placed, mob spawned). Fish buckets
/// place water + the fish; milk bucket is drunk, not placed. The
/// contents table is Velors's (`level::bedrock_bucket_contents`,
/// buckets.rs); this only projects it to the Bedrock name pair.
pub fn bucket_empty(item_name: &str) -> Option<(Option<&'static str>, Option<&'static str>)> {
    if foreign_namespace(item_name) {
        return None;
    }
    let contents = velors_world::level::bedrock_bucket_contents(item_name)?;
    Some((contents.placed_block, contents.mob))
}

/// Glass bottle used on water / beehive / dragon breath.
pub fn bottle_fill(target: &str) -> Option<&'static str> {
    if foreign_namespace(target) {
        return None;
    }
    Some(match short_name(target) {
        "water" | "flowing_water" | "cauldron" => "minecraft:potion", // water bottle
        "beehive" | "bee_nest" => "minecraft:honey_bottle",
        "dragon_breath" | "area_effect_cloud" => "minecraft:dragon_breath",
        _ => return None,
    })
}

/// Furnace fuel burn ticks for bucket-class fuels (lava bucket 20000,
/// empty bucket returns). Full fuel table lives in crafting.rs.
pub fn is_bucket(item_name: &str) -> bool {
    !foreign_namespace(item_name)
        && (short_name(item_name) == "bucket"
            || short_name(item_name).ends_with("_bucket"))
}

// ---------------------------------------------------------------------------
// Tools & weapons
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ToolKind { Pickaxe, Axe, Shovel, Hoe, Sword, Shears, Other }

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ToolDef {
    pub kind: ToolKind,
    /// Vanilla harvest tier: wood/gold 0, stone 1, iron 2, diamond 3,
    /// netherite 4. (server.rs held_tool_info uses a shifted 1..6
    /// scale internally; do not mix the two.)
    pub harvest_level: i32,
    /// Mining speed multiplier on correct blocks (wood 2 .. gold 12).
    pub mining_speed: f64,
    pub melee_damage: f64,
}

pub fn tool_def(item_name: &str) -> Option<ToolDef> {
    // Namespace gate, same boundary as `item_can_perform`:
    // the shears arm below already refused a foreign
    // namespace through that table, but the trident/mace
    // and material arms keyed on `short_name` alone, so
    // `example:diamond_pickaxe` mined at diamond speed /
    // harvest level, `example:iron_axe` disabled shields
    // and `example:iron_sword` took weapon wear. Bare,
    // `:path` and `minecraft:path` are the canonical
    // spellings internal callers pass.
    if foreign_namespace(item_name) {
        return None;
    }
    let short = short_name(item_name);
    if item_can_perform(item_name, "shears_dig") {
        return Some(ToolDef { kind: ToolKind::Shears, harvest_level: 0,
            mining_speed: 15.0, melee_damage: 1.0 });
    }
    if short == "trident" {
        return Some(ToolDef { kind: ToolKind::Other, harvest_level: 0,
            mining_speed: 1.0, melee_damage: 9.0 });
    }
    if short == "mace" {
        // Base 6; +fall-distance bonus in mace_fall_bonus.
        return Some(ToolDef { kind: ToolKind::Other, harvest_level: 0,
            mining_speed: 1.0, melee_damage: 6.0 });
    }
    let (mat, kind) = short.split_once('_')?;
    let (harvest_level, mining_speed) = match mat {
        "wooden" => (0, 2.0),
        "golden" => (0, 12.0),
        "stone" => (1, 4.0),
        "iron" => (2, 6.0),
        "diamond" => (3, 8.0),
        "netherite" => (4, 9.0),
        _ => return None,
    };
    let kind = match kind {
        "pickaxe" => ToolKind::Pickaxe,
        "axe" => ToolKind::Axe,
        "shovel" => ToolKind::Shovel,
        "hoe" => ToolKind::Hoe,
        "sword" => ToolKind::Sword,
        _ => return None,
    };
    Some(ToolDef {
        kind, harvest_level, mining_speed,
        melee_damage: crate::inventory::gameplay::weapon_damage(item_name)
            .unwrap_or(1.0),
    })
}

/// Mace smash bonus: +4/block for first 3, +2/block next 5, +1 after;
/// only when falling >1.5 blocks (and negates fall damage on hit).
pub fn mace_fall_bonus(fall_distance: f64) -> f64 {
    if fall_distance <= 1.5 { return 0.0; }
    let d = fall_distance;
    let first = d.min(3.0) * 4.0;
    let second = (d - 3.0).clamp(0.0, 5.0) * 2.0;
    let rest = (d - 8.0).max(0.0);
    first + second + rest
}

/// Bow power from draw ticks (vanilla curve, full at 20 ticks).
pub fn bow_power(draw_ticks: i64) -> f64 {
    if draw_ticks < 3 { return 0.0; }
    let p = (draw_ticks as f64 / 20.0).min(1.0);
    (p * p + p * 2.0) / 3.0
}

/// Arrow damage at full draw is 9 (crit) / ~6 normal in Bedrock terms
/// of velocity*base; server currently uses 2+8*power. Kept explicit:
pub fn arrow_damage(power: f64, power_enchant: i32, critical: bool) -> f64 {
    let mut dmg = 2.0 + 8.0 * power.clamp(0.0, 1.0);
    if power_enchant > 0 {
        dmg *= 1.0 + 0.25 * (power_enchant as f64 + 1.0);
    }
    if critical { dmg *= 1.5; }
    dmg
}

/// Crossbow: 25-tick charge (Quick Charge -5/level, min 10 in
/// Bedrock terms of 1.25s base), arrow speed/damage above bow.
pub fn crossbow_charge_ticks(quick_charge: i32) -> i64 {
    (25 - 5 * quick_charge.max(0) as i64).max(10)
}

/// Riptide needs water/rain (throw damage: velors trident::BedrockTrident::THROW_DAMAGE).
pub fn riptide_allowed(riptide_level: i32, in_water_or_rain: bool) -> bool {
    riptide_level > 0 && in_water_or_rain
}

/// THE canonical vanilla shield preset (single owner):
/// Velors's `blocking_rules` arithmetic with 0.25 s raise delay,
/// 90-degree frontal reduction, item damage floor(1+blocked) from
/// 3 blocked damage, axe disable scaled 1:1. Shield blocks frontal
/// damage fully except axe disable (5 s) / piercing arrows; 336
/// durability (`inventory::max_durability`, Velors
/// `durability::stack_max_damage` over the Bedrock component).
/// `velors_adapter::shield_rules` delegates here -- do not
/// restate this preset anywhere else.
pub fn shield_rules() -> velors_world::blocking_rules::BlockingRules<()> {
    use velors_world::blocking_rules::{BlockingRules, DamageReduction, ItemDamageFunction};
    BlockingRules {
        delay_seconds: 0.25,
        disable_scale: 1.0,
        reductions: vec![DamageReduction {
            velorstal_angle: 90.0,
            types: None,
            base: 0.0,
            factor: 1.0,
        }],
        item_damage: ItemDamageFunction { threshold: 3.0, base: 1.0, factor: 1.0 },
    }
}

/// The shield's `minecraft:blocks_attacks` component in
/// Velors's shape (`velors_items::items::BlocksAttacks`),
/// derived field-for-field from the canonical `shield_rules`
/// preset above -- no value is restated here. This is what
/// `velors_item_definition` projects into the Route B
/// catalog, so catalog readers of the component
/// (`velors_gameplay::piglins::item_blocks_attacks`, reached
/// from entities' `VelorsLevel::item_blocks_attacks`
/// in `finish_admiring`: a piglin keeps an off-hand shield
/// instead of stashing/throwing it after admiring) see the
/// shield as blocking. Before this projection the catalog
/// shield carried no `blocks_attacks`, so that check always
/// read false. `bypassed_by`/sounds stay `None`: the Bedrock
/// preset owns neither (piercing is gated in `shield_blocks`,
/// block/disable sounds are server-side), and no Velors
/// `items.json` ships to read them from.
pub fn shield_blocks_attacks()
    -> velors_items::items::BlocksAttacks
{
    let rules = shield_rules();
    velors_items::items::BlocksAttacks {
        delay_seconds: rules.delay_seconds,
        disable_scale: rules.disable_scale,
        reductions: rules.reductions.iter().map(|r| {
            velors_items::items::BlockReduction {
                velorstal_angle: r.velorstal_angle,
                // Preset reductions carry no type set (all
                // frontal types); `()` has no ids to project.
                types: None,
                base: r.base,
                factor: r.factor,
            }
        }).collect(),
        item_damage: (rules.item_damage.threshold,
                      rules.item_damage.base,
                      rules.item_damage.factor),
        bypassed_by: None,
        block_sound: None,
        disabled_sound: None,
    }
}

pub const SHIELD_DISABLE_TICKS: i64 = 100;
pub fn shield_blocks(attacker_in_front: bool, piercing: bool) -> bool {
    if piercing {
        return false;
    }
    struct NoTypeMatch;
    impl velors_world::blocking_rules::TypeMatchWorld for NoTypeMatch {
        type Error = std::convert::Infallible;
        type Set = ();
        fn source_in_set(&mut self, _set: ()) -> Result<bool, Self::Error> {
            Ok(true)
        }
    }
    let angle = if attacker_in_front { 0.0 } else { std::f64::consts::PI };
    shield_rules()
        .resolve(&mut NoTypeMatch, 1.0, angle)
        .map(|blocked| blocked > 0.0)
        .unwrap_or(false)
}

// ---------------------------------------------------------------------------
// Block interaction classification (doors, beds, redstone basics, ...)
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BlockInteract {
    /// Door/trapdoor/fence gate: toggle open_bit (iron needs redstone).
    ToggleOpen,
    /// Lever/button/pressure plate/repeater/comparator/daylight
    /// detector/note block: redstone source or setting.
    Redstone,
    /// Bed: sleep + set respawn (explodes in Nether/End).
    Bed,
    /// Container/UI block (chest, furnace, crafting, ...).
    Container,
    /// Cake/composter/cauldron/beehive/jukebox/lectern/decorated pot/
    /// chiseled bookshelf/flower pot/campfire: hand interaction.
    HandUse,
    None,
}

pub fn block_interact(block_name: &str) -> BlockInteract {
    let s = canonical_short(short_name(block_name));
    // Bedrock block id is bare `bed` (colour is state); the
    // Velors/Java spelling is `<colour>_bed`. flower_bed is a
    // flower, not a bed (same suffix trap as placement).
    if s == "bed" || (s.ends_with("_bed") && s != "flower_bed") {
        return BlockInteract::Bed;
    }
    if s.ends_with("_door") || s.ends_with("_trapdoor")
        || s == "trapdoor" || s.ends_with("_fence_gate")
        || s == "fence_gate" {
        return BlockInteract::ToggleOpen;
    }
    if s == "lever" || s.ends_with("_button")
        || s.ends_with("_pressure_plate") || s == "stone_pressure_plate"
        || s.contains("repeater") || s.contains("comparator")
        || s == "daylight_detector" || s == "daylight_detector_inverted"
        || s == "note_block" || s == "tripwire_hook" || s == "target"
        || s == "lightning_rod" || s == "sculk_sensor"
        || s == "calibrated_sculk_sensor" || s == "redstone_lamp"
        || s == "lit_redstone_lamp"
        || s == "tnt" || s.ends_with("_rail") && s.contains("detector") {
        return BlockInteract::Redstone;
    }
    if matches!(s, "chest" | "trapped_chest" | "ender_chest" | "barrel"
        | "furnace" | "lit_furnace" | "blast_furnace" | "smoker"
        // Lit state variants are separate registry blocks; a
        // burning blast furnace/smoker is still its container
        // (lit_furnace was listed, these two were not).
        | "lit_blast_furnace" | "lit_smoker"
        | "crafting_table" | "anvil" | "chipped_anvil" | "damaged_anvil"
        | "enchanting_table" | "brewing_stand" | "grindstone"
        | "stonecutter" | "stonecutter_block" | "loom" | "cartography_table"
        | "smithing_table" | "fletching_table" | "crafter" | "hopper"
        | "dispenser" | "dropper") || s == "shulker_box"
        || s.ends_with("_shulker_box") {
        return BlockInteract::Container;
    }
    if matches!(s, "cake" | "composter" | "cauldron" | "beehive"
        | "bee_nest" | "jukebox" | "lectern" | "decorated_pot"
        | "chiseled_bookshelf" | "flower_pot" | "campfire"
        | "soul_campfire" | "respawn_anchor" | "bell" | "conduit"
        | "beacon" | "end_portal_frame" | "dragon_egg" | "sweet_berry_bush"
        // Only the berry-bearing cave-vine registry blocks are
        // harvestable; plain cave_vines carries no berries
        // (its registry drop is empty, theirs is glow_berries).
        | "cave_vines_body_with_berries"
        | "cave_vines_head_with_berries" | "cocoa"
        // Audit cont. 13: vault (trial-key use; the
        // ominous form is a vault state in Bedrock, the
        // registry keys only `vault`) read as None.
        | "vault")
        // Candle cakes: hand use removes the candle.
        || s == "candle_cake" || s.ends_with("_candle_cake")
        // Signs are hand-edited (standing/wall/hanging
        // registry spellings all end in `_sign`); candles
        // are hand-extinguished when lit (lighting stays
        // the firestarter item_on_block path). Candle
        // cakes do not end in `_candle`, so no overlap.
        // Server try_hand_use_block has no arm for these
        // yet (default false), so classification only.
        || s.ends_with("_sign")
        || s == "candle" || s.ends_with("_candle") {
        return BlockInteract::HandUse;
    }
    BlockInteract::None
}

/// Iron door/trapdoor cannot be hand-toggled; copper ones can
/// (vanilla: only iron needs redstone).
pub fn hand_toggleable(block_name: &str) -> bool {
    block_interact(block_name) == BlockInteract::ToggleOpen
        && !short_name(block_name).starts_with("iron_")
}

/// Bed use outcome by dimension/time (vanilla rules).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BedUse { Sleep, SetRespawnOnly, Explode, TooFar, Occupied, MonstersNearby }
pub fn bed_use(dimension: i32, is_night_or_thunder: bool, occupied: bool,
               monsters_nearby: bool) -> BedUse {
    if dimension != 0 { return BedUse::Explode; } // Nether/End
    if occupied { return BedUse::Occupied; }
    if !is_night_or_thunder { return BedUse::SetRespawnOnly; }
    if monsters_nearby { return BedUse::MonstersNearby; }
    BedUse::Sleep
}

/// Redstone basics: signal decays 1/block over wire (max 15),
/// repeater delay 1-4 ticks*2, comparator subtract/compare, button
/// pulse lengths (stone 20t, wood 30t), pressure plate 20t.
pub fn wire_signal(source: i32, distance: i32) -> i32 {
    (source - distance).clamp(0, 15)
}
pub fn repeater_delay_ticks(setting: i32) -> i64 {
    2 * setting.clamp(1, 4) as i64
}
pub fn comparator_output(main: i32, side: i32, subtract_mode: bool) -> i32 {
    if subtract_mode {
        (main - side).clamp(0, 15)
    } else if side > main { 0 } else { main.clamp(0, 15) }
}
pub fn button_pulse_ticks(block_name: &str) -> i64 {
    if short_name(block_name) == "stone_button"
        || short_name(block_name) == "polished_blackstone_button" { 20 } else { 30 }
}
/// Weighted pressure plate: signal = ceil(count / max) scaled to 15
/// (light: max 15 entities, heavy: max 150 in Java; Bedrock same).
pub fn weighted_plate_signal(block_name: &str, entities: i32) -> i32 {
    if entities <= 0 { return 0; }
    let max = if short_name(block_name).contains("light") { 15 } else { 150 };
    ((entities as f64 / max as f64) * 15.0).ceil().clamp(1.0, 15.0) as i32
}
/// Daylight detector signal from time of day (0..24000, noon=6000).
pub fn daylight_signal(time_of_day: i64, inverted: bool) -> i32 {
    let t = time_of_day.rem_euclid(24000) as f64;
    // Smooth triangle peaking at noon, 0 at night.
    let day = (1.0 - ((t - 6000.0).abs() / 6000.0)).clamp(0.0, 1.0);
    let s = (day * 15.0).round() as i32;
    if inverted { 15 - s } else { s }
}

// ---------------------------------------------------------------------------
// Item-on-block / item-on-entity use (hoe, shovel, axe, shears, ...)
// ---------------------------------------------------------------------------

/// Result of using a held item on a clicked block, pure decision for
/// server::interact_block to execute.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ItemOnBlock {
    Till,            // hoe: till_result (farmland, or dirt first)
    Path,            // shovel on grass/dirt -> dirt path
    StripLog,        // axe on log/wood -> stripped
    Scrape,          // axe on copper (wax/oxidation)
    ShearsUse,       // shears on leaves/vine/web/pumpkin...
    BoneMeal,        // fertilize crop/sapling/grass...
    FlintSteel,      // ignite (already wired in server)
    FireCharge,      // ignite like flint & steel, consumed
    BucketFill,
    BucketEmpty,
    BottleFill,
    DyeUse,          // dye on sheep/sign/banner/water cauldron...
    SignEdit,        // dye/glow ink sac on sign
    NameTag,         // entity only, not block
    LeadUse,         // entity / fence
    SaddleUse,       // entity only
    BrushUse,        // suspicious sand/gravel
    DouseCampfire,   // shovel_douse on lit campfire
    GoatHorn,        // air use, sound
    Spyglass,        // air use, zoom
    WindCharge,      // projectile knockback
    Firework,        // rocket: elytra boost / launch
    EnderEye,        // throw toward stronghold / fill portal frame
    TrialKey,        // vault unlock
    OminousBottle,   // drink -> bad omen
    BundleUse,
    MapUse,          // empty map -> filled map
    None,
}

pub fn item_on_block(item_name: &str, block_name: &str) -> ItemOnBlock {
    // Namespace gate: the suffix/match arms below key on
    // short_name alone (item_can_perform already gates the
    // shears/firestarter/brush arms), so example:iron_hoe
    // tilled and example:bone_meal fertilized live.
    if foreign_namespace(item_name) {
        return ItemOnBlock::None;
    }
    let i = short_name(item_name);
    let b = short_name(block_name);
    // Classification derives from the result tables below, so the
    // two can never drift. The server Till arm sets
    // `till_result(clicked)` (never hardcoded farmland), so every
    // tillable block classifies as Till: dirt/grass/dirt_path ->
    // farmland, coarse/rooted dirt -> plain dirt first (vanilla
    // two-step; a second till then makes farmland).
    if i.ends_with("_hoe") && till_result(block_name).is_some() {
        return ItemOnBlock::Till;
    }
    // Path widens safely: `path_result` adds coarse/rooted dirt,
    // and the server Path arm already sets dirt_path, which is
    // exactly `path_result` for every block it accepts.
    if i.ends_with("_shovel") && path_result(block_name).is_some() {
        return ItemOnBlock::Path;
    }
    if i.ends_with("_axe") {
        if stripped_variant(block_name).is_some() {
            return ItemOnBlock::StripLog;
        }
        if scraped_variant(block_name).is_some() {
            return ItemOnBlock::Scrape;
        }
    }
    // Velors item-abilities gate (adoption step 4): the
    // shears / firestarter / brush classification is Velors's
    // `item_abilities::vanilla_can_perform` table via
    // `item_can_perform`, not a second local item list. The
    // server arms consuming these variants are the output
    // effect (ShearsUse carves pumpkin + seeds, FireCharge
    // ignites + consumes, BrushUse excavates + loot,
    // DouseCampfire extinguishes a lit campfire; all
    // damage/consume the held stack). Bedrock parity: only
    // abilities Bedrock 1.21.50 has gate here -- `sword_sweep`
    // (Java-only) deliberately does not.
    // All `shears_*` abilities resolve to the same item in
    // Velors's table; `shears_carve` names the live arm.
    if item_can_perform(item_name, "shears_carve") {
        return ItemOnBlock::ShearsUse;
    }
    if item_can_perform(item_name, "firestarter_light") {
        // Velors groups both firestarters; the consumed-vs-
        // damaged split is the table's `firestarter_consumed`.
        return if velors_items::item_abilities::firestarter_consumed(item_name) {
            ItemOnBlock::FireCharge
        } else {
            ItemOnBlock::FlintSteel
        };
    }
    if item_can_perform(item_name, "brush_brush") {
        return ItemOnBlock::BrushUse;
    }
    if item_can_perform(item_name, "shovel_douse")
        && matches!(b, "campfire" | "soul_campfire") {
        return ItemOnBlock::DouseCampfire;
    }
    match i {
        "bone_meal" => return ItemOnBlock::BoneMeal,
        "bucket" if bucket_fill(block_name).is_some() => return ItemOnBlock::BucketFill,
        "glass_bottle" if bottle_fill(block_name).is_some() => return ItemOnBlock::BottleFill,
        "ender_eye" => return ItemOnBlock::EnderEye,
        "trial_key" | "ominous_trial_key" => return ItemOnBlock::TrialKey,
        "empty_map" => return ItemOnBlock::MapUse,
        "lead" => return ItemOnBlock::LeadUse,
        _ => {}
    }
    if is_bucket(item_name) && bucket_empty(item_name).is_some() {
        return ItemOnBlock::BucketEmpty;
    }
    // Lapis/cocoa are dye items too (dye_color_index, audit
    // cont. 2): they dye signs/banners like the *_dye items.
    // Bone meal is excluded -- it already returned BoneMeal
    // above and is not a sign dye.
    if i.ends_with("_dye")
        || matches!(i, "dye" | "ink_sac" | "glow_ink_sac"
                    | "lapis_lazuli" | "cocoa_beans") {
        if b.contains("sign") { return ItemOnBlock::SignEdit; }
        return ItemOnBlock::DyeUse;
    }
    ItemOnBlock::None
}

/// Air-use (right-click nothing) classification.
pub fn item_air_use(item_name: &str) -> ItemOnBlock {
    if foreign_namespace(item_name) {
        return ItemOnBlock::None;
    }
    // Velors item_abilities gate (spyglass_scope); the live
    // server air-use arm gates on the same table.
    if item_can_perform(item_name, "spyglass_scope") {
        return ItemOnBlock::Spyglass;
    }
    match short_name(item_name) {
        "goat_horn" => ItemOnBlock::GoatHorn,
        "wind_charge" => ItemOnBlock::WindCharge,
        "firework_rocket" => ItemOnBlock::Firework,
        "ender_eye" => ItemOnBlock::EnderEye,
        "ominous_bottle" => ItemOnBlock::OminousBottle,
        "empty_map" => ItemOnBlock::MapUse,
        s if s == "bundle" || s.ends_with("_bundle") => ItemOnBlock::BundleUse,
        _ => ItemOnBlock::None,
    }
}

/// Stripped variant name for a log/wood/stem block, if any.
/// Suffix trap: melon/pumpkin (attached) stems are crops, not
/// crimson/warped stems -- there is no stripped_melon_stem.
pub fn stripped_variant(block_name: &str) -> Option<String> {
    let b = short_name(block_name);
    if b.starts_with("stripped_") { return None; }
    if matches!(b, "melon_stem" | "pumpkin_stem"
        | "attached_melon_stem" | "attached_pumpkin_stem") {
        return None;
    }
    if b.ends_with("_log") || b.ends_with("_wood") || b.ends_with("_stem")
        || b.ends_with("_hyphae") || b == "bamboo_block" {
        Some(format!("minecraft:stripped_{}", b))
    } else { None }
}

/// Bone-meal targets that actually grow/fertilize in vanilla.
/// Sugar cane, cactus and nether wart are NOT bone-meal targets
/// (block_tick::bonemeal_use already passes on cane/cactus; this
/// table claiming them made the classifier disagree with the
/// executor). Suffix traps are exact-matched: chorus_flower is
/// not a fertilizable flower and mushroom *blocks* do not grow
/// huge mushrooms (only the small brown/red mushroom does).
///
/// Kind coverage audited 2026-12-16 (cont. 11) against Velors
/// `velors-world/src/level/bonemeal.rs` `Kind`/`kind_of` and
/// the Bedrock registry (`data/block_registry.txt`): sea pickle,
/// big/small dripleaf, pale moss block/carpet/hanging moss (and
/// plain moss carpet), rooted dirt, mangrove leaves and the
/// twisting/weeping growing plants were missing and are in now,
/// as is torchflower (executor spreads it; it does not end in
/// `_flower`). Bedrock spellings resolve via `canonical_short`
/// (`dirt_with_roots`, `small_dripleaf_block`). Exact-match traps
/// kept out: only mangrove leaves take meal (other `*_leaves`
/// do not), Bedrock's `cave_vines_*_with_berries` already carry
/// berries so Velors `CaveVines`/`CaveVinesPlant` validity
/// (`!berries`) and the executor both pass on them -- plain
/// `cave_vines` is the target -- and hanging roots / spore
/// blossom / netherrack (Velors's nylium-spread netherrack is
/// post-1.21.50 Java) are not 1.21.50 targets.
///
/// Name-only classifier: context gates (sea pickle waterlogged
/// on a coral block, air below rooted dirt / mangrove leaves,
/// grow space above dripleaf, air above moss, maturity) belong
/// to the executor. Honestly, `block_tick::bonemeal_use` does
/// not execute big/small dripleaf, pale moss block/carpet or
/// mangrove leaves yet (it passes on them; that lane owes those
/// arms). The classification table itself is owned by
/// `velors_world::level::bonemeal::bedrock_bone_meal_works`,
/// whose decision (`bedrock_bonemeal_use`) is live through
/// `block_tick::bonemeal_use`; this wrapper has no production
/// caller today (grep: only tests here).
pub fn bone_meal_works(block_name: &str) -> bool {
    velors_world::level::bedrock_bone_meal_works(
        canonical_short(short_name(block_name)))
}

/// Bedrock prototype `minecraft:use_cooldown` component (the
/// `ItemInfo::use_cooldown` a loaded Velors catalog would carry;
/// no `items.json` ships here, so the Bedrock seconds are the
/// boundary data and Velors owns resolution): ender pearl /
/// chorus fruit 1 s, wind charge 0.5 s (BH69); the goat horn's
/// seconds are its instrument `use_duration`, owned by Velors
/// `condition_files` (hand-listed 7 s deleted).
/// Shield is deliberately absent: its 0.25 s is a raise delay
/// (`shield_rules().delay_seconds`), not a use cooldown; only an
/// axe hit disables it (`shield_disable_ticks`, 5 s).
pub fn use_cooldown_component(item_name: &str)
    -> Option<velors_items::cooldowns::UseCooldown>
{
    if foreign_namespace(item_name) {
        return None;
    }
    let seconds = match short_name(item_name) {
        "ender_pearl" | "chorus_fruit" => 1.0,
        "goat_horn" => velors_items::items::goat_horn_use_duration_ticks(0)
            .expect("variant 0 has an instrument") as f32
            / 20.0,
        "wind_charge" => 0.5,
        _ => return None,
    };
    Some(velors_items::cooldowns::UseCooldown { seconds, group: None })
}

/// Cooldown group a use files under, resolved by Velors
/// `cooldowns::group` (component group, else the item id);
/// None when the item has no use cooldown. Cooldown *state* has
/// one owner, `player::Player::item_cooldowns`
/// (`velors_adapter::BedrockCooldowns`).
pub fn use_cooldown_group(item_name: &str) -> Option<String> {
    let default = use_cooldown_component(item_name)?;
    let stack = velors_items::items::ItemStack::new(
        &format!("minecraft:{}", short_name(item_name)), 1);
    Some(velors_items::cooldowns::group(&stack, Some(&default))
        .to_string())
}

/// Cooldown duration (ticks) for spammable use items: Velors
/// `cooldowns::component` resolution + `UseCooldown::ticks`
/// (seconds x 20, truncated) over the Bedrock prototype above.
pub fn use_cooldown_ticks(item_name: &str) -> i64 {
    let default = use_cooldown_component(item_name);
    let stack = velors_items::items::ItemStack::new(
        &format!("minecraft:{}", short_name(item_name)), 1);
    velors_items::cooldowns::component(&stack, default.as_ref())
        .map_or(0, |c| i64::from(c.ticks()))
}

/// Totem of undying rescue: health set to 1, Regen II 40s,
/// Absorption II 5s, Fire Resistance 40s (Bedrock).
pub fn totem_effects() -> &'static [FoodEffect] {
    FX_TOTEM
}

/// Axe-scrape result for copper: waxed -> unwaxed, else one
/// oxidation stage down (oxidized -> weathered -> exposed -> plain).
pub fn scraped_variant(block_name: &str) -> Option<String> {
    velors_world::level::BlockMaps::bedrock_scraped_variant(block_name)
}

/// Composter fill chance: delegated whole to Velors
/// `ingredient_components::bedrock_compost_chance`, the single
/// owner of the Bedrock 1.21.50 tiers (30/50/65/85/100%) and the
/// Bedrock-spelling aliases; the former local table here is
/// deleted. First item into an empty composter always fills
/// (caller-side rule).
pub fn compost_chance(item_name: &str) -> Option<f64> {
    if foreign_namespace(item_name) {
        return None;
    }
    velors_items::item_data::ingredient_components::bedrock_compost_chance(item_name)
}

/// Bedrock dye colour index (sheep/collar/shulker): white 0 .. black 15
/// in the wool order used by entities::SHEEP_COLORS. The colour
/// table itself is Velors's, owned by
/// `velors_items::firework::velors_dye_id_for_name_or_item`
/// (bare colour, `{colour}_dye`, and the bone-meal/lapis/cocoa/
/// ink-sac dye sources); the local 16-colour match is deleted.
pub fn dye_color_index(item_name: &str) -> Option<i32> {
    if foreign_namespace(item_name) {
        return None;
    }
    velors_items::firework::velors_dye_id_for_name_or_item(
        short_name(item_name),
    )
    .map(|id| id as i32)
}

/// Armor set summary for a full set check / HUD.
pub fn armor_set_points(pieces: &[&str]) -> (i32, f64) {
    let mut points = 0;
    let mut toughness = 0.0;
    for p in pieces {
        if let Some((_, pts)) = crate::inventory::armor_info(p) {
            points += pts;
            toughness += crate::inventory::gameplay::armor_toughness(p);
        }
    }
    (points, toughness)
}


// Hard vanilla item rules (Velors reference, Bedrock values).

/// The one `weapon`-component gate: sword/axe/trident/mace
/// with a real tool definition (bogus `*_axe` names excluded).
/// Shared by `weapon_hit_wear` and its catalog-free form so
/// the two can never drift.
fn is_weapon_item(short: &str) -> bool {
    tool_def(short).is_some_and(|def| {
        matches!(def.kind, ToolKind::Sword)
            || short.ends_with("_axe")
            || matches!(short, "trident" | "mace")
    })
}

/// The one Bedrock `minecraft:weapon` component projection
/// (1 damage per attack; axes disable blocking for 5 s),
/// injected where no catalog prototype carries it. The tag
/// shape is Velors `properties::Weapon::to_tag` (the single
/// owner); only the Bedrock values are local.
fn weapon_component(disable_blocking_seconds: f32)
    -> velors_core::nbt::Tag
{
    velors_items::properties::Weapon {
        item_damage_per_attack: 1,
        disable_blocking_for_seconds: disable_blocking_seconds,
    }
    .to_tag()
}

pub fn shield_disable_ticks(attacker_item: &str) -> i64 {
    // Axe `weapon.disable_blocking_for_seconds` (5 s Bedrock
    // boundary value) read through Velors
    // `Items::weapon_disable_blocking` over the already-built
    // Route B catalog prototype (bare stack, no injected
    // component), then scaled by `BlockingRules::disable_ticks`.
    // A catalog miss (renamed/unknown axe id) falls back to the
    // old injected-component-over-empty read, so behaviour for
    // ids the catalog does not key is unchanged, never 0-by-miss.
    // Gate on the FULL name: tool_def(short) after stripping
    // would let example:iron_axe disable shields (the foreign
    // gate in tool_def never saw the namespace).
    if foreign_namespace(attacker_item) {
        return 0;
    }
    let short = short_name(attacker_item);
    if !short.ends_with("_axe") || tool_def(short).is_none() {
        return 0;
    }
    let full = format!("minecraft:{short}");
    // Never `get_or_init` here (see `item_catalog_if_built`):
    // a hot-path axe hit must not trigger or queue behind the
    // catalog build, and a re-entrant call from inside that
    // build would deadlock. Unbuilt = the catalog-free
    // injected-component read below, same 5 s value.
    let seconds = if let Some(catalog) =
        item_catalog_if_built().filter(|c| c.get(&full).is_some())
    {
        let stack = velors_items::items::ItemStack::new(&full, 1);
        catalog.weapon_disable_blocking(&stack)
    } else {
        let mut stack = velors_items::items::ItemStack::new(&full, 1);
        stack.data_mut().set_other(
            "minecraft:weapon", Some(weapon_component(5.0)));
        velors_items::items::Items::empty()
            .weapon_disable_blocking(&stack)
    };
    i64::from(shield_rules().disable_ticks(seconds))
}
pub fn loyalty_return_ticks(level: i32, distance: f64) -> i64 {
    if level <= 0 { return -1; }
    ((distance / (0.05 * level as f64)).ceil() as i64).max(1)
}
pub fn sweeping_damage(main_damage: f64, level: i32) -> f64 {
    if level <= 0 { 1.0 } else { 1.0 + main_damage * level as f64 / (level as f64 + 1.0) }
}

// ---------------------------------------------------------------------------
// Worker-3 additions (2026-12-15): mechanics that were GAP in
// VANILLA_GAPS.md after 0.6.1 wiring. Pure logic, Bedrock 1.21.50
// values; server.rs hooks are listed in PARALLEL_NOTES.md. No Velors
// code copied in this pass (clone unavailable/blocked); table shape
// attribution in the file header still applies.
// ---------------------------------------------------------------------------

/// Absorption pool: 4 HP per level (I=4 .. IV=16). Granting does not
/// stack below the current pool (vanilla takes the max), damage eats
/// the pool before health. Returns (new_pool, damage_to_health).
pub fn absorption_pool(amplifier: i32) -> f64 { 4.0 * (amplifier.max(0) + 1) as f64 }
pub fn grant_absorption(current: f64, amplifier: i32) -> f64 {
    current.max(absorption_pool(amplifier))
}
/// Suspicious stew effect by flower used: direct
/// `velors_items::flowers::bedrock_stew_effect` values
/// (effect id and duration ticks, no local duplicate table
/// and no Bedrock-duration override -- saturation is
/// Velors's 7t, azure_bluet/open_eyeblossom blindness
/// 220t). The Bedrock-boundary mapping is owned by
/// `flowers` (bare or `minecraft:`-prefixed input, generic
/// `tulip` folds to red, post-1.21.50 `golden_dandelion`
/// and foreign namespaces refused -- the same boundary
/// crafting and mooshroom feeding apply; this path
/// previously stripped any namespace and resolved
/// `golden_dandelion`). Only the short effect id
/// `FoodEffect` callers expect is derived here.
pub fn suspicious_stew_effect(flower: &str) -> Option<FoodEffect> {
    let (effect, ticks) =
        velors_items::flowers::bedrock_stew_effect(flower)?;
    Some(FoodEffect {
        effect: short_name(effect),
        amplifier: 0,
        duration_ticks: i64::from(ticks),
        chance: 1.0,
    })
}

/// Bedrock suspicious-stew aux carrier (aux 0..=12 =
/// poppy/cornflower/tulip/azure_bluet/lily_of_the_valley/
/// dandelion/blue_orchid/allium/oxeye_daisy/wither_rose/
/// torchflower/open_eyeblossom/closed_eyeblossom):
/// single owner is `velors_items::flowers`
/// (`STEW_AUX_FLOWERS`, `stew_aux_flower`,
/// `stew_flower_aux`, `stew_aux_effect`). The hand-listed
/// local copy (`SUSPICIOUS_STEW_AUX_FLOWERS` + the three
/// `suspicious_stew_*_aux*` functions) is deleted; stew
/// eating and creative-variant naming below read the
/// Velors derivations directly.

/// Item used on a mob (right-click entity) classification.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ItemOnEntity {
    NameTag, Lead, Saddle, HorseArmor, WolfArmor, Dye, Shear,
    Milk, Feed, Breed, Tame, BucketCatch, CarrotStick, None,
}
pub fn item_on_entity(item_name: &str, mob_name: &str) -> ItemOnEntity {
    // Foreign item or mob (`example:name_tag`,
    // `example:cow` milked by a vanilla bucket) is not
    // the vanilla pair: no name/lead/saddle/milk/tame.
    if foreign_namespace(item_name)
        || foreign_namespace(mob_name)
    {
        return ItemOnEntity::None;
    }
    let i = short_name(item_name);
    let m = short_name(mob_name);
    match i {
        "name_tag" => return ItemOnEntity::NameTag,
        "lead" => return ItemOnEntity::Lead,
        "saddle" if matches!(m, "horse" | "donkey" | "mule" | "pig"
            | "strider" | "camel") => return ItemOnEntity::Saddle,
        "bucket" if matches!(m, "cow" | "mooshroom" | "goat") =>
            return ItemOnEntity::Milk,
        "bucket" if bucket_fill(mob_name).is_some() =>
            return ItemOnEntity::BucketCatch,
        _ if item_can_perform(item_name, "shears_harvest")
            && matches!(m, "sheep" | "mooshroom" | "snow_golem"
            | "bogged") => return ItemOnEntity::Shear,
        "carrot_on_a_stick" if m == "pig" => return ItemOnEntity::CarrotStick,
        "warped_fungus_on_a_stick" if m == "strider" =>
            return ItemOnEntity::CarrotStick,
        _ => {}
    }
    if i.ends_with("_horse_armor") && m == "horse" {
        return ItemOnEntity::HorseArmor;
    }
    if i == "wolf_armor" && m == "wolf" { return ItemOnEntity::WolfArmor; }
    if dye_color_index(item_name).is_some()
        && matches!(m, "sheep" | "wolf" | "cat") {
        return ItemOnEntity::Dye;
    }
    if (m == "wolf" && i == "bone") || (m == "cat" && matches!(i, "cod" | "salmon"))
        || (m == "parrot" && matches!(i, "wheat_seeds" | "melon_seeds"
            | "pumpkin_seeds" | "beetroot_seeds" | "torchflower_seeds"
            | "pitcher_pod")) {
        return ItemOnEntity::Tame;
    }
    ItemOnEntity::None
}

/// 072: item-on-entity actions that do not fit [`ItemOnEntity`]
/// without breaking server.rs's exhaustive match (adding a variant
/// is a server.rs edit). Returns a stable action name; the logic
/// lives in `entities::interact_mob`, server hook in
/// PARALLEL_NOTES 072-mob-items.
pub fn entity_interact_extra(item_name: &str, mob_name: &str)
    -> Option<&'static str>
{
    if foreign_namespace(item_name)
        || foreign_namespace(mob_name)
    {
        return None;
    }
    let i = short_name(item_name);
    let m = short_name(mob_name);
    match (i, m) {
        (_, "armadillo")
            if item_can_perform(item_name, "brush_brush") =>
            Some("brush_scute"),
        ("bowl", "mooshroom") => Some("mooshroom_stew"),
        // Bedrock carpet item is bare `carpet` (colour is
        // state); `_carpet` alone missed the held item.
        // Wool carpets only: moss/pale-moss carpet end in
        // `_carpet` but cannot dress a llama (same suffix
        // trap cont. 16 fixed in dispenser_action; this
        // hand-use row still admitted them).
        (_, "llama") | (_, "trader_llama")
            if i == "carpet"
                || (i.ends_with("_carpet")
                    && i != "moss_carpet"
                    && i != "pale_moss_carpet") =>
            Some("llama_carpet"),
        ("glass_bottle", "cow") => None, // no vanilla action
        _ => None,
    }
}

/// 072: environmental block damage for a mob standing in / on a
/// block (vanilla values; Pumpkin block-collision behaviour used
/// as reference only, GPL — no code copied). Returns
/// (damage, cause, interval_ticks). `moving` gates sweet berry
/// bush (only hurts while moving through it). Fire/lava are
/// handled by the fire-tick path, not here. Powder snow freezing
/// is a timer, not instant damage (see entities freeze_ticks).
pub fn block_contact_damage(block_name: &str, moving: bool)
    -> Option<(f64, &'static str, u64)>
{
    match canonical_short(short_name(block_name)) {
        // Cactus: 1 damage on contact (invuln frames throttle).
        "cactus" => Some((1.0, "cactus", 10)),
        "sweet_berry_bush" if moving => {
            Some((1.0, "sweet_berry_bush", 10))
        }
        // Magma block: 1 damage per second standing on it
        // (sneaking / Frost Walker exempt — mobs do neither;
        // fire-immune mobs exempt in entities).
        "magma_block" => Some((1.0, "magma", 20)),
        // Campfire 1, soul campfire 2, per second-ish contact.
        "campfire" => Some((1.0, "campfire", 20)),
        "soul_campfire" => Some((2.0, "campfire", 20)),
        // Wither rose: wither effect is applied by entities;
        // contact itself is the effect, no instant damage.
        _ => None,
    }
}

/// One Velors stack carrying its Bedrock max-stack as the
/// `minecraft:max_stack_size` component, so `velors_items::bundle`
/// weighs it by Velors's own `1/max_stack` rule without a loaded
/// Velors item catalog (`Items::empty()` + component override).
/// Verified against vendored `bundle.rs`/`item_data.rs`:
/// `CustomBundleContents::of` runs `clean_stacks` over the inside
/// stacks, but `clean_stack` only strips a component equal to the
/// item's prototype in `Items::component_defaults`, and
/// `Items::empty()` has no prototypes -- so the override survives
/// `of` untouched. Do not swap in a loaded catalog here without
/// re-checking: a prototype-equal max-stack would then be stripped
/// and `bundle::max_stack` would fall back to the Java
/// `ItemInfo::max_stack` (or 1 when the item is absent), silently
/// re-weighing Bedrock stacks.
pub(crate) fn velors_bundle_stack(name: &str, count: i32, max_stack: i32)
    -> velors_items::items::ItemStack
{
    let mut stack = velors_items::items::ItemStack::new(
        name, count.max(0) as u32);
    stack.data_mut().set_other(
        "minecraft:max_stack_size",
        Some(velors_core::nbt::Tag::Int(max_stack.max(1))));
    stack
}

/// Bundle weight in 64ths for one piece, from Velors's bundle
/// contents weight (`CustomBundleContents::weight`, exact
/// `Fraction`): one piece weighs 1/max_stack of a bundle; the
/// 64-unit integer view is test-pinned only today (no
/// production caller; `BundleContents` is the live owner).
/// Exact for vanilla max-stack
/// sizes (1/16/64); a shulker box (max_stack 1) weighs the whole
/// bundle.
pub fn bundle_weight_per_piece(max_stack: i32) -> i32 {
    use velors_items::bundle::{BundleSpec, CustomBundleContents};
    if max_stack <= 0 {
        return 64;
    }
    let catalog = velors_items::items::Items::empty();
    let contents = CustomBundleContents::from_items(
        &catalog,
        vec![velors_bundle_stack("minecraft:stone", 1, max_stack)],
        BundleSpec::VANILLA);
    match contents {
        Ok(c) => {
            let w = c.weight();
            ((64 * i64::from(w.numerator()))
                / i64::from(w.denominator().max(1))) as i32
        }
        Err(_) => 64,
    }
    .max(1)
}
/// Pieces of this item that still fit, by Velors's bundle room
/// (`CustomBundleContents::room_for`): current weight is modelled
/// as `current_weight` pieces at max-stack 64 (weight/64), the
/// offered item at its own max_stack. Exact for every max_stack,
/// including ones that do not divide 64.
pub fn bundle_fits(current_weight: i32, item_name: &str,
                   max_stack: i32, count: i32) -> i32 {
    use velors_items::bundle::{BundleSpec, CustomBundleContents};
    if count <= 0 {
        return 0;
    }
    // Shulker boxes cannot nest in a bundle beyond the single
    // full-weight piece their max_stack of 1 already implies; keep
    // the explicit Bedrock guard for callers passing a wrong
    // max_stack for a shulker box.
    let max_stack = if short_name(item_name).ends_with("shulker_box") {
        1
    } else {
        max_stack.max(1)
    };
    let catalog = velors_items::items::Items::empty();
    let inside = if current_weight > 0 {
        vec![velors_bundle_stack(
            "minecraft:stone", current_weight, 64)]
    } else {
        Vec::new()
    };
    let Ok(contents) = CustomBundleContents::from_items(
        &catalog, inside, BundleSpec::VANILLA) else {
        return 0;
    };
    let offered = velors_bundle_stack(
        &format!("minecraft:{}", short_name(item_name)), 1, max_stack);
    contents.room_for(&catalog, &offered)
        .map_or(0, |room| (room as i32).clamp(0, count))
}

/// Elytra glide step, vanilla formula: pitch-dependent
/// gravity (-0.08 + 0.06*cos^2 pitch), falling speed
/// converted to forward speed, looking up converts
/// forward speed to climb, horizontal velocity turns
/// 10% toward the look direction, drag 0.99 / 0.98.
/// Input/output velocity blocks/tick, look = unit vector.
pub fn elytra_glide_step(vel: (f64, f64, f64), look: (f64, f64, f64))
    -> (f64, f64, f64)
{
    let horiz = (look.0 * look.0 + look.2 * look.2).sqrt();
    let speed_h = (vel.0 * vel.0 + vel.2 * vel.2).sqrt();
    let cos2 = horiz * horiz;
    let mut vx = vel.0;
    let mut vz = vel.2;
    let mut vy = vel.1 + (-0.08 + 0.06 * cos2);
    if horiz > 1e-6 {
        let (lx, lz) = (look.0 / horiz, look.2 / horiz);
        if vy < 0.0 {
            let gain = -vy * 0.1 * cos2;
            vx += lx * gain;
            vz += lz * gain;
        }
        if look.1 > 0.0 && speed_h > 0.0 {
            // Climb: forward speed bleeds into height.
            let bleed = speed_h * look.1 * 0.04;
            vx -= lx * bleed;
            vz -= lz * bleed;
            vy += bleed * 3.5;
        }
        if speed_h > 0.0 {
            vx += (lx * speed_h - vx) * 0.1;
            vz += (lz * speed_h - vz) * 0.1;
        }
    }
    (vx * 0.99, vy * 0.98, vz * 0.99)
}
// The elytra firework boost is not local arithmetic: it is the
// attached rocket in `velors_gameplay::fireworks`
// (`BedrockRocket::launched_attached` / `tick_attached`), ticked
// by the server for the rocket's flight-derived lifetime.
pub const ELYTRA_DURABILITY: i64 = 432;

/// Lingering potion cloud: radius 3 shrinking to 0 over 30s, applies
/// every 5 ticks to entities inside, instant effects once on entry.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LingeringCloud {
    pub radius: f64,
    pub ticks_left: i64,
    pub age: i64,
}
impl LingeringCloud {
    pub fn new() -> Self {
        Self { radius: LINGERING_RADIUS, ticks_left: LINGERING_TICKS, age: 0 }
    }
    /// Advance one tick; true when effects should (re)apply now.
    pub fn tick(&mut self) -> bool {
        if self.ticks_left <= 0 { return false; }
        self.ticks_left -= 1;
        self.age += 1;
        self.radius = (LINGERING_RADIUS
            * self.ticks_left as f64 / LINGERING_TICKS as f64).max(0.0);
        self.age % 5 == 0
    }
    pub fn contains(&self, dist: f64) -> bool {
        self.ticks_left > 0 && dist <= self.radius
    }
}

/// Crossbow / arrow rules: multishot fires 3 (only centre pickup-able),
/// piercing passes through level+1 entities, tipped arrow carries the
/// potion at 1/8 duration, infinity arrows are not pickup-able.
pub fn crossbow_projectiles(multishot: bool) -> i32 {
    if multishot { 3 } else { 1 }
}
pub fn piercing_max_hits(piercing_level: i32) -> i32 {
    1 + piercing_level.max(0)
}
pub fn arrow_pickupable(infinity: bool, multishot_side: bool,
                        creative: bool) -> bool {
    !infinity && !multishot_side && !creative
}
pub fn tipped_arrow_effect(aux: u32) -> Option<(PotionDef, i64)> {
    // Unknown aux refuses (see `potion_def_from_aux`).
    let def = potion_def_from_aux(aux)?;
    Some((def, potion_duration_ticks(&def, PotionForm::TippedArrow)))
}

// --- Redstone basics: propagation, piston, dispenser ------------------

use velors_core::position::BlockPos;
const DIRS6: [BlockPos; 6] = [
    BlockPos::new(1, 0, 0), BlockPos::new(-1, 0, 0),
    BlockPos::new(0, 1, 0), BlockPos::new(0, -1, 0),
    BlockPos::new(0, 0, 1), BlockPos::new(0, 0, -1),
];

/// Wire power map: BFS from powered sources through wire cells,
/// decaying 1 per wire (vanilla). Sources not on wire still power
/// adjacent wire at full strength; result only contains wire cells
/// with power > 0.
pub fn propagate_wire(
    sources: &[(BlockPos, i32)],
    wires: &std::collections::HashSet<BlockPos>,
) -> std::collections::HashMap<BlockPos, i32> {
    use std::collections::{HashMap, VecDeque};
    let mut power: HashMap<BlockPos, i32> = HashMap::new();
    let mut queue: VecDeque<(BlockPos, i32)> = VecDeque::new();
    for (pos, strength) in sources {
        let s = (*strength).clamp(0, 15);
        if s == 0 { continue; }
        if wires.contains(pos) {
            queue.push_back((*pos, s));
        } else {
            for d in DIRS6 {
                let n = pos.offset(d.x, d.y, d.z);
                if wires.contains(&n) { queue.push_back((n, s)); }
            }
        }
    }
    while let Some((pos, s)) = queue.pop_front() {
        if power.get(&pos).copied().unwrap_or(0) >= s { continue; }
        power.insert(pos, s);
        if s <= 1 { continue; }
        for d in DIRS6 {
            let n = pos.offset(d.x, d.y, d.z);
            if wires.contains(&n)
                && power.get(&n).copied().unwrap_or(0) < s - 1 {
                queue.push_back((n, s - 1));
            }
        }
    }
    power
}

/// Blocks a piston cannot move. One owner: the live Bedrock
/// piston table in `redstone` (the engine that actually moves
/// blocks). The local copy here had drifted from it in both
/// directions -- it called crafter and shulker boxes immovable
/// (Bedrock pushes the crafter and *breaks* shulker boxes) and
/// missed beacon/grindstone/jukebox/sculk/trial-spawner/vault
/// and the rest of the Bedrock immovable set -- so this now
/// delegates instead of restating a second table.
pub fn piston_immovable(block_name: &str) -> bool {
    crate::redstone::piston_immovable(short_name(block_name))
}
/// Blocks destroyed (dropped) instead of pushed; same single
/// owner as `piston_immovable` (Bedrock breaks leaves, doors,
/// beds, crops, shulker boxes, melon/pumpkin, ...).
pub fn piston_breakable(block_name: &str) -> bool {
    crate::redstone::piston_breakable(short_name(block_name))
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PistonMove {
    /// Cells whose block moves one step in `dir`, front-to-back order
    /// is the caller's apply order (apply reversed to avoid overwrite).
    pub moved: Vec<BlockPos>,
    pub destroyed: Vec<BlockPos>,
}
/// Compute a piston push: up to 12 blocks, fails (None) on immovable
/// or >12. `block_at` returns None/"air" for empty. Glazed terracotta
/// is not pulled by sticky pistons (see piston_pullable).
pub fn piston_push(
    head: BlockPos, dir: BlockPos,
    block_at: &dyn Fn(BlockPos) -> Option<String>,
) -> Option<PistonMove> {
    let mut moved = Vec::new();
    let mut destroyed = Vec::new();
    let mut cur = head.offset(dir.x, dir.y, dir.z);
    loop {
        match block_at(cur) {
            None => break,
            Some(name) if short_name(&name) == "air" => break,
            Some(name) if piston_breakable(&name) => {
                destroyed.push(cur);
                break;
            }
            Some(name) if piston_immovable(&name) => return None,
            Some(_) => {
                moved.push(cur);
                if moved.len() > 12 { return None; }
                cur = cur.offset(dir.x, dir.y, dir.z);
            }
        }
    }
    Some(PistonMove { moved, destroyed })
}
pub fn piston_pullable(block_name: &str) -> bool {
    // One owner: the redstone engine's pullable check over
    // Velors's Bedrock reaction table (glazed = Push).
    crate::redstone::piston_pullable(short_name(block_name))
}

/// What a dispenser does with an item (dropper always just drops).
/// Wave-2 (wiki W86): Bedrock dispenser fires after a 4-tick delay
/// on a C-tick, inputs during the delay are ignored; trident is
/// thrown (Bedrock only), glass bottle fills, glowstone charges a
/// respawn anchor, honeycomb waxes copper, water bottle makes mud,
/// brush brushes an armadillo, shulker box is placed as a block.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DispenserAction {
    ShootArrow, ShootFirework, ThrowPotion, ThrowEggSnowball,
    ThrowXpBottle, ThrowWindCharge, Ignite, PlaceFluid, ScoopFluid,
    Bonemeal, Shear, EquipArmor, PlaceBoatMinecart, SpawnMob,
    DropItem,
    ThrowTrident, FillBottle, ChargeRespawnAnchor, WaxCopper,
    MakeMud, BrushArmadillo, PlaceShulkerBox,
    // Audit cont. 13/16: a dispensed fire charge launches
    // a small fireball (it does not ignite the front cell
    // like flint and steel). No server arm yet
    // (dispense_from wildcard-drops it), so this is the
    // integrator contract, not live output. An armor
    // stand is NOT placed by a Bedrock dispenser (Java
    // only) and a bucket never milks a mob, so there is
    // deliberately no PlaceArmorStand / UseBucketOnMob.
    ShootFireball,
}
pub const DISPENSER_DELAY_TICKS: u64 = 4;
pub fn dispenser_action(item_name: &str) -> DispenserAction {
    // Namespace gate: a foreign item is ejected as-is,
    // never bonemealed / shot / equipped as its vanilla
    // namesake (item_can_perform arms already gated).
    if foreign_namespace(item_name) {
        return DispenserAction::DropItem;
    }
    let s = short_name(item_name);
    // Velors item_abilities gates (local shears/trident/brush/
    // flint_and_steel/fire_charge arms deleted below): the
    // firestarter split is the table's `firestarter_consumed`
    // because a dispensed fire charge launches a small
    // fireball while flint and steel ignites the front cell.
    if item_can_perform(item_name, "firestarter_light") {
        return if velors_items::item_abilities::firestarter_consumed(item_name) {
            DispenserAction::ShootFireball
        } else {
            DispenserAction::Ignite
        };
    }
    if item_can_perform(item_name, "shears_harvest") {
        return DispenserAction::Shear;
    }
    if item_can_perform(item_name, "trident_throw") {
        return DispenserAction::ThrowTrident; // Bedrock only
    }
    if item_can_perform(item_name, "brush_brush") {
        return DispenserAction::BrushArmadillo;
    }
    match s {
        "arrow" | "tipped_arrow" =>
            DispenserAction::ShootArrow,
        "firework_rocket" => DispenserAction::ShootFirework,
        "splash_potion" | "lingering_potion" =>
            DispenserAction::ThrowPotion,
        // ice_bomb is the Bedrock/education projectile in
        // the same wiki row; the server arm still owes it
        // its own projectile kind (snowball today).
        "egg" | "snowball" | "ice_bomb" =>
            DispenserAction::ThrowEggSnowball,
        "experience_bottle" => DispenserAction::ThrowXpBottle,
        "wind_charge" => DispenserAction::ThrowWindCharge,
        // armor_stand deliberately absent: Bedrock
        // dispensers eject it (placement is Java only).
        "water_bucket" | "lava_bucket" | "powder_snow_bucket"
        | "cod_bucket" | "salmon_bucket" | "tropical_fish_bucket"
        | "pufferfish_bucket" | "axolotl_bucket" | "tadpole_bucket" =>
            DispenserAction::PlaceFluid,
        "bucket" => DispenserAction::ScoopFluid,
        // rapid_fertilizer is Bedrock's super fertilizer,
        // same wiki row as bone meal.
        "bone_meal" | "rapid_fertilizer" =>
            DispenserAction::Bonemeal,
        "glass_bottle" => DispenserAction::FillBottle,
        "glowstone" => DispenserAction::ChargeRespawnAnchor,
        "honeycomb" => DispenserAction::WaxCopper,
        // Primed TNT entity; underwater_tnt is the
        // Bedrock row in the same wiki entry. The server
        // SpawnMob arm still matches only `tnt` and eats
        // underwater_tnt until that lane adds it.
        "tnt" | "underwater_tnt" => DispenserAction::SpawnMob,
        _ if s.ends_with("shulker_box") =>
            DispenserAction::PlaceShulkerBox,
        // Generic spawn_egg carries the mob in aux/NBT;
        // the server arm owes that decode (or an eject),
        // spawn_egg_entity deliberately does not guess it.
        _ if s == "spawn_egg" || s.ends_with("_spawn_egg") =>
            DispenserAction::SpawnMob,
        // Boats, chest boats and bamboo rafts (plain + chest)
        // are all placed as entities; `_boat` alone missed the
        // raft spellings and the bare legacy `boat`.
        _ if s.ends_with("_boat") || s.ends_with("_raft")
            || s == "boat" || s.ends_with("_minecart")
            || s == "minecart" => DispenserAction::PlaceBoatMinecart,
        // Equip rows (audit cont. 13): shield (off-hand),
        // carpet on a tamed llama (bare Bedrock `carpet`
        // plus coloured spellings) and chest on a tamed
        // llama/donkey/mule were missing and read as plain
        // drops. The server EquipArmor arm is still owed
        // (wildcard drop today), so this is classification.
        _ if crate::inventory::armor_info(item_name).is_some()
            || s == "elytra" || s == "carved_pumpkin"
            || s == "saddle" || s == "wolf_armor" || s == "shield"
            || s == "carpet"
            || (s.ends_with("_carpet") && s != "moss_carpet"
                && s != "pale_moss_carpet")
            || s == "chest"
            || s.ends_with("_horse_armor")
            || s.ends_with("_head") || s.ends_with("_skull")
            || s == "skull" =>
            DispenserAction::EquipArmor,
        _ => DispenserAction::DropItem,
    }
}

/// Target block signal scales with hit accuracy 0..1
/// (centre = 15); observer/plate pulse state is redstone.rs's.
pub fn target_signal(accuracy: f64) -> i32 {
    // Vanilla/Velors ceil (redstone::target_signal, the live
    // owner, is ceil(15*(0.5-d)/0.5) min 1): any hit signals
    // at least 1. Round read a graze (accuracy < 1/30) as 0,
    // i.e. no signal at all. Accuracy 0 stays 0 (no hit).
    let a = accuracy.clamp(0.0, 1.0);
    if a <= 0.0 { 0 } else { ((a * 15.0).ceil() as i32).clamp(1, 15) }
}
/// Adapted from Velors (velors-rust/velors HEAD, LGPL-3.0-or-later)
/// `crates/velors-client/src/game/items/glide_wear.rs`
/// (`gliding_slots`/`canGlideUsing`): elytra glides from chest slot
/// (Bedrock also accepts it held only for equip, so hands return
/// false here; Velors's Java check includes both hands).
pub fn can_glide_using(item_name: &str, slot: &str) -> bool {
    !foreign_namespace(item_name)
        && short_name(item_name) == "elytra" && slot == "chest"
}
/// Adapted from Velors `.../game/items/bundles.rs`
/// (`ScrollWheelHandler::next_selection`, LGPL-3.0-or-later):
/// wheel over a bundle cycles the selected shown item, wrapping;
/// -1 = no selection when nothing is shown.
pub fn bundle_next_selection(selected: i32, shown: i32, wheel: f64) -> i32 {
    if shown <= 0 { return -1; }
    let step = if wheel > 0.0 { -1 } else if wheel < 0.0 { 1 } else { 0 };
    (selected + step).rem_euclid(shown)
}

// TNT fuse single owner: `velors_gameplay::tnt::PrimedTnt`
// (DEFAULT_FUSE / chain_fuse_from_roll / prime_velocity); the
// local TNT_FUSE_TICKS duplicate is deleted.


// ---------------------------------------------------------------------------
// 0.7.0 additions: mining enchants, weapon details, armor stand, rails
// (docs/gaps-070/items-redstone.md §1-§4). Pure logic for server.rs to
// wire; Velors (LGPL-3.0-or-later) table shape adapted from
// crates/velors-items/src/{mining,durability}.rs and
// crates/velors-world/src/level/rails.rs, Bedrock values throughout.
// Pumpkin (GPL-3.0) behaviour reference only, no code copied.
// ---------------------------------------------------------------------------

/// Everything that modifies break speed besides the tool itself.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct MiningContext {
    pub efficiency: i32,
    /// Haste amplifier+1 (0 = none).
    pub haste: i32,
    /// Mining Fatigue amplifier+1 (0 = none).
    pub mining_fatigue: i32,
    pub underwater: bool,
    pub aqua_affinity: bool,
    pub airborne: bool,
}

/// Vanilla dig-speed multiplier over the tool's base mining speed,
/// computed by Velors's `mining::destroy_speed` directly
/// (Efficiency bonus only with the correct tool, Haste +20%/level,
/// Mining Fatigue x0.3^level, underwater factor 0.2 unless Aqua
/// Affinity, airborne /5). `tool_speed` is the correct-tool speed
/// or 1.0 for hand/wrong tool. Velors works in f32, so results
/// carry f32 rounding (vanilla Java does the same).
pub fn dig_speed(tool_speed: f64, correct_tool: bool,
                 ctx: &MiningContext) -> f64 {
    let bonus = if correct_tool && ctx.efficiency > 0 {
        crate::inventory::gameplay::efficiency_bonus(ctx.efficiency)
    } else {
        0.0
    };
    // Velors adds mining_efficiency only above tool speed 1; a
    // correct tool at speed 1 still gains the bonus in Bedrock, so
    // fold it into the tool speed in that corner instead.
    let (tool, efficiency_level) = if tool_speed > 1.0 {
        (tool_speed as f32,
         if correct_tool { ctx.efficiency.max(0) as u32 } else { 0 })
    } else {
        ((tool_speed + bonus) as f32, 0)
    };
    // The one modifier builder (velors_adapter): MiningContext
    // stores haste/fatigue as amplifier+1 (0 = none), the builder
    // takes amplifiers. Underwater without Aqua Affinity is the
    // submerged factor; airborne is off-ground.
    let modifiers = crate::velors_adapter::destroy_speed_modifiers(
        efficiency_level,
        (ctx.haste > 0).then_some(ctx.haste - 1),
        (ctx.mining_fatigue > 0).then_some(ctx.mining_fatigue - 1),
        !ctx.airborne,
        ctx.underwater && !ctx.aqua_affinity,
    );
    f64::from(velors_items::mining::destroy_speed(tool, &modifiers))
}

/// Seconds to break, from Velors's `mining::destroy_progress`
/// (share removed per tick): seconds = 1 / (progress * 20), i.e.
/// hardness*1.5/speed harvestable, hardness*5/speed without.
/// 0 hardness = instant.
pub fn break_time_seconds(hardness: f64, speed: f64,
                          can_harvest: bool) -> f64 {
    if hardness <= 0.0 { return 0.0; }
    let progress = velors_items::mining::destroy_progress(
        hardness as f32, can_harvest, speed.max(0.01) as f32);
    if progress <= 0.0 { return f64::INFINITY; }
    1.0 / (f64::from(progress) * 20.0)
}

/// Silk Touch drop for blocks whose normal drop differs / is absent.
/// `None` = silk touch changes nothing (use normal drops).
#[cfg(test)]
pub fn silk_touch_drop(block_name: &str) -> Option<String> {
    let s = short_name(block_name);
    // Bedrock spellings return the Bedrock item id, not the
    // Java name canonical_short would give.
    match s {
        "melon_block" | "deadbush" | "web" | "dirt_with_roots"
        | "frog_spawn" | "azalea_leaves_flowered" => {
            return Some(format!("minecraft:{s}"));
        }
        // Lit redstone ore is a state variant, not an item:
        // silk returns the unlit ore block (the `_ore` suffix
        // arm below invented `lit_*_ore` items).
        "lit_redstone_ore" => {
            return Some("minecraft:redstone_ore".to_string());
        }
        "lit_deepslate_redstone_ore" => {
            return Some(
                "minecraft:deepslate_redstone_ore".to_string());
        }
        _ => {}
    }
    // Infested and live-coral blocks have an empty normal
    // drop in data/block_registry.txt: silk-only, like glass.
    // A live coral block's normal drop is its dead variant,
    // and a wall fan drops the fan item, never a wall item.
    if s.starts_with("infested_") {
        return Some(format!("minecraft:{s}"));
    }
    if !s.starts_with("dead_")
        && (s.ends_with("_coral") || s.ends_with("_coral_fan")
            || s.ends_with("_coral_wall_fan")
            || s.ends_with("_coral_block")) {
        let item = s.strip_suffix("_wall_fan")
            .map_or_else(|| s.to_string(),
                         |stem| format!("{stem}_fan"));
        return Some(format!("minecraft:{item}"));
    }
    let item = match s {
        // Bedrock grass_path is silk-obtainable (bare drop
        // is the registry's dirt); farmland is not.
        "grass_block" | "mycelium" | "podzol" | "grass_path" => s,
        "stone" => "stone", // normal drop is cobblestone
        // Deepslate likewise: bare drop is cobbled deepslate
        // (row below); silk was missing, so a silk pickaxe
        // fell back to the cobbled drop.
        "deepslate" => "deepslate",
        // Tinted/hard glass also drop themselves bare
        // (registry drop column); silk keeps the same
        // self-drop, plain/stained glass are silk-only.
        "glass" | "tinted_glass" | "glass_pane"
        | "hard_glass" | "hard_glass_pane" => s,
        s if s.ends_with("_stained_glass")
            || s.ends_with("_stained_glass_pane") => s,
        "ice" | "packed_ice" | "blue_ice" => s,
        "snow_layer" => "snow_layer",
        // Snow block (Bedrock `snow`): silk keeps the block,
        // otherwise it breaks into snowballs / nothing.
        "snow" => "snow",
        // Silk/shears-only plants: no drop at all without it.
        "sculk_vein" | "glow_lichen" | "vine" | "hanging_roots"
        | "pale_hanging_moss" | "tall_seagrass" => s,
        "glowstone" => "glowstone",
        "sea_lantern" => "sea_lantern",
        "melon" => "melon",
        "bookshelf" => "bookshelf",
        "campfire" | "soul_campfire" => s,
        "bee_nest" | "beehive" => s,
        // Silk keeps the ender chest itself (bare drop is
        // obsidian, row in block_drops_enchanted) and the
        // nylium block (bare drop is netherrack, the
        // registry fallback).
        "ender_chest" => s,
        // Silk keeps gilded blackstone itself; bare it is
        // the 90/10 itself-or-nuggets gamble below (registry
        // drop column: gilded_blackstone,gold_nugget).
        "gilded_blackstone" => s,
        // Silk keeps the creaking heart itself; bare it is
        // resin clumps (row in block_drops_enchanted, the
        // registry drop column's only entry).
        "creaking_heart" => s,
        "crimson_nylium" | "warped_nylium" => s,
        "sculk" | "sculk_catalyst" | "sculk_sensor"
        | "calibrated_sculk_sensor" | "sculk_shrieker" => s,
        // Silk keeps every amethyst growth stage, buds
        // included (empty registry drop, bare nothing);
        // only budding amethyst is unobtainable.
        "amethyst_cluster" | "small_amethyst_bud"
        | "medium_amethyst_bud" | "large_amethyst_bud" => s,
        "budding_amethyst" => return None, // unobtainable even silk
        "turtle_egg" | "sniffer_egg" | "frogspawn" => s,
        "cobweb" => "cobweb",
        "grass" | "short_grass" | "tall_grass" | "fern"
        | "large_fern" | "dead_bush" | "seagrass" => s,
        s if s.ends_with("_leaves") => s,
        s if s.ends_with("_ore") => s, // ore block instead of gems
        "ancient_debris" => s,
        "clay" => "clay",
        "gravel" => "gravel", // no flint gamble
        "mushroom_stem" | "brown_mushroom_block"
        | "red_mushroom_block" => s,
        // chorus_plant: silk does NOT drop the plant (bare
        // drop is chorus fruit, registry table); it was
        // listed here, inventing a silk-only plant item.
        "end_stone" => s,
        "rooted_dirt" => s,
        _ => return None,
    };
    Some(format!("minecraft:{}", item))
}

/// Fortune multiplier roll for ore-style drops (vanilla
/// `ore_drops`): bonus = uniform(0..=level+1) - 1, clamped at 0,
/// multiplier = bonus + 1 -- level 1: 33% ×2; level 2: 25% ×2,
/// 25% ×3; level 3: 20% each ×2/×3/×4. The closed form also
/// covers command-level Fortune > 3, which the old 1..=3 match
/// silently read as no Fortune at all. `roll` in 0..1.
#[cfg(test)]
pub fn fortune_multiplier(level: i32, roll: f64) -> i32 {
    if level <= 0 {
        return 1;
    }
    // Low roll = high multiplier, the orientation the existing
    // callers/tests already assume.
    let bonus = ((1.0 - roll.clamp(0.000_001, 0.999_999))
        * (level as f64 + 2.0)) as i32 - 1;
    bonus.max(0) + 1
}

/// Uniform-bonus drop count (vanilla `uniform_bonus_count` with
/// a `limit_count` cap): base uniform in `lo..=hi`, plus a
/// uniform 0..=fortune bonus, capped at `cap`. This API carries
/// a single `roll`, so base and bonus cannot be rolled
/// independently; the roll instead picks uniformly over the
/// reachable `lo..=min(cap, hi + fortune)` range, which keeps
/// the exact vanilla minimum, maximum and cap (the old code
/// multiplied these drops by the ore multiplier: glowstone up
/// to 8 dust, redstone ore up to 20, and melon/sea-lantern
/// ignored Fortune entirely).
#[cfg(test)]
fn uniform_bonus_count(roll: f64, lo: i32, hi: i32,
                       fortune: i32, cap: i32) -> i32 {
    let top = (hi + fortune.max(0)).min(cap).max(lo);
    lo + (roll.clamp(0.0, 0.999_999) * (top - lo + 1) as f64) as i32
}

/// Enchant-aware block drops for the blocks where Silk Touch /
/// Fortune / growth stage change the result. `None` = fall back to
/// the registry/normal drop table. `growth` = crop growth state,
/// `roll` = 0..1 random for fortune/chance drops.
/// Integrator state (2026-12-18, rechecked row by row
/// before deleting): velors-items' no-data fallback
/// (`bedrock_block_drops_fallback` + `fallback_silk_drop`)
/// now covers this duplicate's full selection -- every
/// silk row beyond glass/ice, ore/uniform-bonus fortune
/// with its caps, crop growth from the `growth`/`age`
/// state, and the plain rows (double slabs, dead coral,
/// campfires, ender chest, bee nest/hive, chiseled
/// bookshelf, small dripleaf, mushroom blocks, silk-only
/// plants, stems, exact leaf chances); its
/// `silk_fallback_covers_every_row_beyond_glass_and_ice`,
/// `fortune_fallback_ore_multiplier_and_uniform_bonus_caps`,
/// `crop_fallback_reads_growth_and_age_with_fortune`,
/// `plain_fallback_rows_the_duplicate_owned` and
/// `leaf_fallback_fortune_chances_are_the_loot_tables`
/// tests pin that parity. The only differences are the
/// documented vanilla-ward ones: silk rows respect the
/// harvest gate, leaves roll independent sapling/apple/
/// stick (1..=2) pools with no mangrove propagule and
/// shears take the leaf block, packed/blue ice drop
/// themselves under a pickaxe, a foreign namespace never
/// inherits a vanilla row, and counts draw independently
/// instead of reusing this body's single roll. So parity
/// no longer blocks deletion -- the live caller does:
/// `src/server.rs::block_drop_selection` still consults
/// this body first whenever `enchanted_allowed` (player
/// break and end-podium destroy loot), so deleting it
/// from this file alone would break that caller, and the
/// stale `velors_fallback_no_bundle_parity_gap` test
/// there pins the old gap. Deletion must land in the
/// same change as removing that server arm (and that
/// test); until then this body is live output, and the
/// in-file tests below still pin it.
#[cfg(test)]
pub fn block_drops_enchanted(block_name: &str, growth: i32,
                             silk_touch: bool, fortune: i32,
                             roll: f64) -> Option<Vec<(String, i32)>> {
    // World blocks carry Bedrock ids (melon_block,
    // quartz_ore, deadbush, web, frog_spawn,
    // azalea_leaves_flowered): canonicalise or those rows
    // never match and Fortune silently falls back.
    let s = canonical_short(short_name(block_name));
    // One roll drives every count below; clamp it so a roll of
    // exactly 1.0 (inclusive rng) cannot push a count past its
    // vanilla maximum (lapis 10, copper 6, crops +1).
    let roll = roll.clamp(0.0, 0.999_999);
    if silk_touch {
        if let Some(item) = silk_touch_drop(block_name) {
            return Some(vec![(item, 1)]);
        }
    }
    // Double slabs drop two single slabs, silk or not (no
    // double-slab item exists); the registry drop column
    // names the single slab, so the fallback gave one.
    // The transform is the registry's own for every double
    // slab except petrified oak, which drops oak slabs.
    if s.contains("double_") && s.ends_with("_slab") {
        let single = if s == "petrified_oak_double_slab" {
            "oak_slab".to_string()
        } else {
            s.replacen("double_", "", 1)
        };
        return Some(vec![(format!("minecraft:{single}"), 2)]);
    }
    // Dead coral drops itself bare-handed (a wall fan
    // drops the fan item); its registry drop is empty, so
    // the fallback gave nothing. Live coral stays
    // silk-only above / dead-variant fallback for blocks.
    if s.starts_with("dead_")
        && (s.ends_with("_coral") || s.ends_with("_coral_fan")
            || s.ends_with("_coral_block")
            || s.ends_with("_coral_wall_fan")) {
        let item = s.strip_suffix("_wall_fan")
            .map_or_else(|| s.to_string(),
                         |stem| format!("{stem}_fan"));
        return Some(vec![(format!("minecraft:{item}"), 1)]);
    }
    let mult = fortune_multiplier(fortune, roll);
    let drops: Vec<(&str, i32)> = match s {
        // Ores: fortune multiplies the gem/material.
        "coal_ore" | "deepslate_coal_ore" => vec![("coal", mult)],
        "diamond_ore" | "deepslate_diamond_ore" => {
            vec![("diamond", mult)]
        }
        "emerald_ore" | "deepslate_emerald_ore" => {
            vec![("emerald", mult)]
        }
        "lapis_ore" | "deepslate_lapis_ore" => {
            // Base 4..=9 (the old roll*5 capped it at 8).
            vec![("lapis_lazuli", (4 + (roll * 6.0) as i32) * mult)]
        }
        "redstone_ore" | "deepslate_redstone_ore"
        | "lit_redstone_ore" | "lit_deepslate_redstone_ore" => {
            // Uniform bonus, not the ore multiplier: 4..=5 base
            // + 0..=fortune (max 8 at Fortune III, never 20).
            vec![("redstone",
                  uniform_bonus_count(roll, 4, 5, fortune, i32::MAX))]
        }
        "amethyst_cluster" => vec![("amethyst_shard", 4 * mult)],
        "nether_quartz_ore" => vec![("quartz", mult)],
        "nether_gold_ore" => {
            vec![("gold_nugget", (2 + (roll * 5.0) as i32) * mult)]
        }
        "iron_ore" | "deepslate_iron_ore" => vec![("raw_iron", mult)],
        "gold_ore" | "deepslate_gold_ore" => vec![("raw_gold", mult)],
        "copper_ore" | "deepslate_copper_ore" => {
            vec![("raw_copper", (2 + (roll * 4.0) as i32) * mult)]
        }
        "ancient_debris" => vec![("ancient_debris", 1)],
        // Uniform-bonus family with hard caps: glowstone dust
        // 2..=4 (cap 4), prismarine crystals 2..=3 (cap 5),
        // melon slices 3..=7 (cap 9); Fortune adds 0..=level.
        "glowstone" => {
            vec![("glowstone_dust",
                  uniform_bonus_count(roll, 2, 4, fortune, 4))]
        }
        "sea_lantern" => {
            vec![("prismarine_crystals",
                  uniform_bonus_count(roll, 2, 3, fortune, 5))]
        }
        "melon" => vec![("melon_slice",
                         uniform_bonus_count(roll, 3, 7, fortune, 9))],
        "gravel" => {
            // Flint chance 10%, fortune raises it (14/25/100%);
            // command-level Fortune > III stays at 100%, it
            // does not fall back to the no-Fortune 10%.
            let chance = match fortune {
                1 => 0.14, 2 => 0.25,
                f if f >= 3 => 1.0, _ => 0.10,
            };
            if roll < chance { vec![("flint", 1)] }
            else { vec![("gravel", 1)] }
        }
        "clay" => vec![("clay_ball", 4)],
        "snow_layer" => vec![("snowball", 1)],
        // Snow block (Bedrock `snow`): 4 snowballs bare, the
        // block itself only with Silk Touch (above). Falling
        // back gave the registry's single snowball.
        "snow" => vec![("snowball", 4)],
        // Tinted glass drops itself bare-handed, unlike
        // plain glass (registry: tinted_glass -> itself,
        // glass/glass_pane -> empty); grouping it with
        // plain glass here overrode that with no drop.
        // Hard glass likewise self-drops (registry).
        "tinted_glass" | "hard_glass" | "hard_glass_pane" => {
            vec![(s, 1)]
        }
        s if s.starts_with("hard_")
            && (s.ends_with("_stained_glass")
                || s.ends_with("_stained_glass_pane")) => {
            vec![(s, 1)]
        }
        "ice" | "packed_ice" | "blue_ice" | "glass"
        | "glass_pane"
        // Silk/shears-only plants drop nothing bare-handed;
        // returning None here fell back to the registry drop
        // (the plant itself), which vanilla never gives.
        | "sculk_vein" | "glow_lichen" | "vine" | "hanging_roots"
        | "pale_hanging_moss"
        | "seagrass" | "tall_seagrass" => vec![],
        s if s.ends_with("_stained_glass")
            || s.ends_with("_stained_glass_pane") => vec![],
        "grass_block" | "mycelium" | "podzol" => vec![("dirt", 1)],
        "stone" => vec![("cobblestone", 1)],
        "deepslate" => vec![("cobbled_deepslate", 1)],
        "bookshelf" => vec![("book", 3)],
        // Soul campfire drops soul soil, not charcoal
        // (registry drop column); plain campfire 2 charcoal.
        "campfire" => vec![("charcoal", 2)],
        "soul_campfire" => vec![("soul_soil", 1)],
        // Ender chest: 8 obsidian bare (silk handled above);
        // the registry fallback gave a single obsidian.
        "ender_chest" => vec![("obsidian", 8)],
        // Beehive is silk-only like the bee nest; the
        // registry drop column lists beehive itself, so the
        // fallback handed it out bare-handed.
        "beehive" | "bee_nest" => vec![],
        // Empty registry drop, but vanilla drops the block
        // itself: chiseled bookshelf, small dripleaf
        // (Bedrock item id keeps the _block suffix
        // canonical_short strips). Suspicious sand/gravel
        // deliberately have NO arm: empty registry drop
        // and vanilla drops nothing when broken, even
        // with Silk Touch (silk_touch_drop has no arm
        // either), so None -> empty fallback -> no drop.
        // A self-drop arm here was a P0 regression.
        "chiseled_bookshelf" => vec![("chiseled_bookshelf", 1)],
        "small_dripleaf" => vec![("small_dripleaf_block", 1)],
        // The last multi-entry registry drop rows. Gilded
        // blackstone: itself, or 2..=5 gold nuggets on a
        // 10% roll (silk handled above); returning None
        // fell back to plain blackstone, which the registry
        // column never lists. The one roll is rescaled
        // inside the nugget band so the count stays uniform
        // 2..=5 conditional on the gamble hitting.
        "gilded_blackstone" => {
            if roll < 0.10 {
                vec![("gold_nugget",
                      2 + ((roll / 0.10) * 4.0) as i32)]
            } else {
                vec![("gilded_blackstone", 1)]
            }
        }
        // Pitcher crop by growth (max 4, block_tick
        // crop_max_growth): immature breaks back into the
        // pod that was planted, mature into the plant;
        // the registry fallback always gave drops[0], the
        // mature plant, even at growth 0.
        "pitcher_crop" => vec![(if growth >= 4 {
            "pitcher_plant"
        } else {
            "pitcher_pod"
        }, 1)],
        // Mushroom blocks drop 0..=2 mushrooms bare (silk
        // keeps the block, above); the registry fallback
        // gave exactly one every time. Stem is not here:
        // its registry drop is empty and bare it drops
        // nothing, so it keeps the fallback.
        "brown_mushroom_block" => {
            vec![("brown_mushroom", (roll * 3.0) as i32)]
        }
        "red_mushroom_block" => {
            vec![("red_mushroom", (roll * 3.0) as i32)]
        }
        // Creaking heart: 1..=3 resin clumps bare (the
        // registry column's only entry), Fortune raises
        // the maximum by 1 per level (6 at Fortune III);
        // silk keeps the heart itself (above). The
        // registry fallback gave exactly one clump.
        "creaking_heart" => {
            vec![("resin_clump",
                  uniform_bonus_count(roll, 1, 3, fortune,
                                      i32::MAX))]
        }
        // Crops by growth stage. Vanilla mature ranges:
        // wheat 1 + 0..=3 seeds, carrots/potatoes 1..=4,
        // beetroot 1 + 0..=3 seeds, nether wart 2..=4;
        // Fortune raises each maximum by its level. The old
        // formulas capped every one of these one short
        // (seeds 1..=2, carrots/potatoes 1..=3, wart 2..=3)
        // and never dropped 0 seeds.
        "wheat" => {
            if growth >= 7 {
                vec![("wheat", 1),
                     ("wheat_seeds",
                      (roll * (4.0 + fortune.max(0) as f64)) as i32)]
            } else {
                vec![("wheat_seeds", 1)]
            }
        }
        "carrots" => vec![("carrot",
            if growth >= 7 {
                1 + (roll * (4.0 + fortune.max(0) as f64)) as i32
            } else { 1 })],
        "potatoes" => {
            let mut v = vec![("potato",
                if growth >= 7 {
                    1 + (roll * (4.0 + fortune.max(0) as f64)) as i32
                } else { 1 })];
            if growth >= 7 && roll < 0.02 {
                v.push(("poisonous_potato", 1));
            }
            v
        }
        "beetroots" | "beetroot" => {
            if growth >= 3 {
                vec![("beetroot", 1),
                     ("beetroot_seeds",
                      (roll * (4.0 + fortune.max(0) as f64)) as i32)]
            } else {
                vec![("beetroot_seeds", 1)]
            }
        }
        "nether_wart" => vec![("nether_wart",
            if growth >= 3 {
                2 + (roll * (3.0 + fortune.max(0) as f64)) as i32
            } else { 1 })],
        // Fortune adds 0..=level beans/berries on top of the
        // mature base (uniform bonus, like the crops above).
        "cocoa" => vec![("cocoa_beans", if growth >= 2 {
            uniform_bonus_count(roll, 3, 3, fortune, i32::MAX)
        } else { 1 })],
        "sweet_berry_bush" => vec![("sweet_berries",
            match growth {
                3 => uniform_bonus_count(roll, 2, 3, fortune,
                                         i32::MAX),
                2 => uniform_bonus_count(roll, 1, 2, fortune,
                                         i32::MAX),
                _ => 0 })],
        // Dead bush: sticks 0..=2 (+0..=fortune), nothing
        // else; silk/shears take the bush itself (above).
        // Returning None fell back to a flat 1 stick.
        "dead_bush" => vec![("stick",
            uniform_bonus_count(roll, 0, 2, fortune, i32::MAX))],
        // Cobweb without silk/shears drops string; frogspawn
        // drops nothing without silk.
        "cobweb" => vec![("string", 1)],
        "frogspawn" => vec![],
        "melon_stem" => vec![("melon_seeds", 1)],
        "pumpkin_stem" => vec![("pumpkin_seeds", 1)],
        "tall_grass" | "large_fern" | "grass" | "short_grass"
        | "fern" => {
            let chance = 0.125 + 0.03 * fortune as f64;
            if roll < chance { vec![("wheat_seeds", 1)] } else { vec![] }
        }
        s if s.ends_with("_leaves") => {
            // Azalea/mangrove leaves drop their plant, not a
            // "*_sapling" item that does not exist.
            let sapling = match s {
                "azalea_leaves" => "azalea".to_string(),
                "flowering_azalea_leaves" => {
                    "flowering_azalea".to_string()
                }
                "mangrove_leaves" => "mangrove_propagule".to_string(),
                _ => format!("{}_sapling",
                             s.trim_end_matches("_leaves")),
            };
            // Vanilla loot-table Fortune bonus chances are
            // exact tables, not linear: sapling 5/6.25/8.33/
            // 10% (jungle 2.5/2.78/3.125/4.17%), apple 0.5/
            // 0.55/0.625/0.833%, stick 2/2.2/2.5/3.33% for
            // Fortune 0/I/II/III. The old +1%/level sapling
            // (8% at III, jungle 5.5%) and linear apple/stick
            // overshot every level past I. Command-level
            // Fortune > III keeps the III row.
            let f = fortune.clamp(0, 3) as usize;
            let sapling_chance = if s.starts_with("jungle") {
                [0.025, 0.0278, 0.03125, 0.0417][f]
            } else {
                [0.05, 0.0625, 0.0833, 0.10][f]
            };
            // Apple band is 0 on non-oak leaves, so it cannot
            // eat into their stick band below.
            let apple_chance = if s.starts_with("oak")
                || s.starts_with("dark_oak") {
                [0.005, 0.0055, 0.00625, 0.00833][f]
            } else { 0.0 };
            let stick_chance = [0.02, 0.022, 0.025, 0.0333][f];
            let mut v = Vec::new();
            if roll < sapling_chance {
                v.push((sapling, 1));
            } else if (s.starts_with("oak") || s.starts_with("dark_oak"))
                && roll < sapling_chance + apple_chance {
                v.push(("apple".to_string(), 1));
            } else if roll < sapling_chance + apple_chance
                + stick_chance {
                v.push(("stick".to_string(), 1));
            }
            return Some(v.into_iter()
                .map(|(n, c)| (format!("minecraft:{}", n), c)).collect());
        }
        _ => return None,
    };
    Some(drops.into_iter()
        .filter(|(_, c)| *c > 0)
        .map(|(n, c)| (format!("minecraft:{}", n), c)).collect())
}

/// XP orbs from mining (silk touch = none). `roll` picks in range.
/// Velors `spawnAfterBreak` ranges live in level::removal
/// (`bedrock_ore_xp`); this is only the Bedrock name boundary.
pub fn ore_xp(block_name: &str, silk_touch: bool, roll: f64) -> i32 {
    velors_world::level::removal::bedrock_ore_xp(
        block_name, silk_touch, roll)
}

/// Bucket fill only from source blocks (liquid_depth 0); flowing
/// water/lava cannot be scooped (infinite-water/dupe fix, §2).
pub fn bucket_fill_source(block_name: &str, liquid_depth: i64)
    -> Option<&'static str> {
    // Velors `BucketPickup.pickupBlock` at the Bedrock name
    // boundary (`level::bedrock_bucket_pickup`, buckets.rs).
    velors_world::level::bedrock_bucket_pickup(block_name, liquid_depth)
}

/// Bone-meal growth jump by crop (vanilla: wheat/carrot/potato
/// +2..5 stages, beetroot +1..2, others +1 stage/step).
pub fn bone_meal_growth_jump(block_name: &str, roll: f64) -> i32 {
    let roll = roll.clamp(0.0, 0.999_999);
    match canonical_short(short_name(block_name)) {
        "wheat" | "carrots" | "potatoes" => 2 + (roll * 4.0) as i32,
        "beetroots" | "beetroot" => 1 + (roll * 2.0) as i32,
        "melon_stem" | "pumpkin_stem" | "cocoa"
        | "sweet_berry_bush" => 1,
        _ => 0,
    }
}
/// Sapling bone-meal success chance (45% vanilla; azalea/mangrove
/// similar). Mushroom = huge-mushroom attempt.
pub fn bone_meal_sapling_chance(block_name: &str) -> f64 {
    let s = canonical_short(short_name(block_name));
    if s.ends_with("_sapling") || s == "mangrove_propagule"
        || s == "azalea" || s == "flowering_azalea" {
        0.45
    } else if matches!(s, "brown_mushroom" | "red_mushroom") {
        // Small mushrooms only: brown/red mushroom *blocks*
        // are not bone-meal targets.
        0.4
    } else {
        0.0
    }
}

/// Hoe till result: coarse/rooted dirt become dirt first.
pub fn till_result(block_name: &str) -> Option<&'static str> {
    Some(match canonical_short(short_name(block_name)) {
        "dirt" | "grass_block" | "dirt_path" => "minecraft:farmland",
        "coarse_dirt" | "rooted_dirt" => "minecraft:dirt",
        _ => return None,
    })
}
/// Shovel path result (+ campfire extinguish handled by caller).
pub fn path_result(block_name: &str) -> Option<&'static str> {
    match canonical_short(short_name(block_name)) {
        "grass_block" | "dirt" | "mycelium" | "podzol"
        | "coarse_dirt" | "rooted_dirt" => Some("minecraft:dirt_path"),
        _ => None,
    }
}
/// Honeycomb waxing result for copper.
pub fn waxed_variant(block_name: &str) -> Option<String> {
    velors_world::level::BlockMaps::bedrock_waxed_variant(block_name)
}

// --- Weapon details (§3) ---------------------------------------------------

/// Punch (bow) extra knockback per level.
pub fn punch_knockback(level: i32) -> f64 {
    0.6 * level.max(0) as f64
}
/// Flame arrow ignites target for 5s.
pub fn flame_fire_ticks(flame: bool) -> i64 {
    if flame { 100 } else { 0 }
}
/// Which arrow a bow/crossbow consumes: offhand first, then first
/// arrow stack in inventory order (tipped/spectral preserved).
pub fn pick_arrow<'a>(offhand: Option<&'a str>,
                      inventory: &[Option<&'a str>]) -> Option<&'a str> {
    // A foreign `example:arrow` is not ammunition: it
    // must neither be picked nor consumed by the shot.
    let is_arrow = |n: &str| !foreign_namespace(n)
        && matches!(short_name(n),
            "arrow" | "tipped_arrow" | "spectral_arrow");
    if let Some(o) = offhand {
        if is_arrow(o) { return Some(o); }
    }
    inventory.iter().flatten().find(|n| is_arrow(n)).copied()
}
/// Crossbow loaded state (vanilla keeps the loaded projectile).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CrossbowLoad {
    pub loaded_item: Option<String>,
    pub charge_ticks: i64,
}
impl CrossbowLoad {
    pub fn is_loaded(&self) -> bool { self.loaded_item.is_some() }
    /// Advance charging; returns true when fully charged & loaded.
    pub fn charge(&mut self, item: &str, quick_charge: i32,
                  ticks: i64) -> bool {
        self.charge_ticks += ticks;
        if self.charge_ticks >= crossbow_charge_ticks(quick_charge) {
            self.loaded_item = Some(item.to_string());
            self.charge_ticks = 0;
            true
        } else {
            false
        }
    }
    pub fn fire(&mut self) -> Option<String> {
        self.loaded_item.take()
    }
}
/// Multishot yaw offsets (degrees): centre + ±10°.
pub fn multishot_yaw_offsets(multishot: bool) -> &'static [f64] {
    if multishot { &[0.0, -10.0, 10.0] } else { &[0.0] }
}
/// Mace enchants: Density +0.5/level per fallen block, Breach
/// ignores 15% armor effectiveness/level, Wind Burst launches the
/// attacker up on smash (velocity by level).
pub fn mace_density_bonus(level: i32, fall_distance: f64) -> f64 {
    if fall_distance <= 1.5 { 0.0 }
    else { 0.5 * level.max(0) as f64 * fall_distance }
}
pub fn breach_armor_factor(level: i32) -> f64 {
    (1.0 - 0.15 * level.max(0) as f64).clamp(0.0, 1.0)
}
/// Shield durability loss for a blocked hit: floor(dmg)+1 if
/// dmg >= 3, else 0 (vanilla; wave-2 unified with
/// inventory::shield_durability_loss, which already had 0).
pub fn shield_durability_damage(blocked_damage: f64) -> i32 {
    // Velors ItemDamageFunction direct: floor(1 + blocked) at >= 3,
    // which is floor(blocked) + 1 for every blocked value.
    shield_rules().item_damage.apply(blocked_damage as f32)
}
/// Fishing loot: category weights fish 85 / treasure 5 / junk 10
/// with loot-table quality per Luck of the Sea level (fish -1,
/// treasure +2, junk -2; weights renormalise, so Luck III is
/// 82/11/4 of 97, not 85/11/4 of 100). Bedrock has no Java
/// open-water treasure gate, so `open_water` is accepted for
/// API compatibility and deliberately not consulted. Returns
/// (item, xp).
pub fn fishing_loot(roll: f64, item_roll: f64, luck_of_the_sea: i32,
                    open_water: bool) -> (&'static str, i32) {
    let _ = open_water; // Bedrock: treasure anywhere (see above)
    let luck = luck_of_the_sea.max(0) as f64;
    let treasure_w = 5.0 + 2.0 * luck;
    let junk_w = (10.0 - 2.0 * luck).max(0.0);
    let fish_w = (85.0 - luck).max(0.0);
    let r = roll.clamp(0.0, 0.999) * (fish_w + treasure_w + junk_w);
    // Item choice via live48::weighted (vendored Velors
    // WeightedList integer draw; tables are integral).
    // A non-finite item_roll fell through to the last
    // entry in the old fraction walk, preserved. One
    // exact-roll shift: junk item_roll 0.57 now draws
    // index 4 (integer draw 56) where summed f64
    // fractions landed at/below 0.57 and picked index 5.
    let pick = |table: &[(&'static str, f64)]| -> &'static str {
        if !item_roll.is_finite() {
            return table[table.len() - 1].0;
        }
        crate::live48::weighted::pick_index_roll_with(
            table.len(), |i| table[i].1 as i32, item_roll)
            .map(|at| table[at].0)
            .unwrap_or(table[table.len() - 1].0)
    };
    let xp = 1 + (item_roll * 6.0) as i32;
    if r < fish_w {
        (pick(&[("minecraft:cod", 60.0), ("minecraft:salmon", 25.0),
                ("minecraft:tropical_fish", 2.0),
                ("minecraft:pufferfish", 13.0)]), xp)
    } else if r < fish_w + treasure_w {
        // Six treasure entries; Bedrock weights the enchanted
        // book 6 against 5 for each other entry. Lily pad is
        // junk, not treasure (it was listed in both pools).
        (pick(&[("minecraft:bow", 5.0), ("minecraft:enchanted_book", 6.0),
                ("minecraft:fishing_rod", 5.0),
                ("minecraft:name_tag", 5.0),
                ("minecraft:nautilus_shell", 5.0),
                ("minecraft:saddle", 5.0)]), xp)
    } else {
        // Junk weights sum to 100 incl. the damaged fishing rod
        // (2), which the old table omitted (sum was 98).
        (pick(&[("minecraft:waterlily", 17.0), ("minecraft:bowl", 10.0),
                ("minecraft:leather", 10.0),
                ("minecraft:leather_boots", 10.0),
                ("minecraft:rotten_flesh", 10.0),
                ("minecraft:stick", 5.0), ("minecraft:string", 5.0),
                ("minecraft:potion", 10.0),
                ("minecraft:bone", 10.0), ("minecraft:ink_sac", 1.0),
                ("minecraft:tripwire_hook", 10.0),
                ("minecraft:fishing_rod", 2.0)]), xp)
    }
}
/// Lure reduces wait: base 5..30s, -5s/level (min ~1s).
pub fn fishing_wait_ticks(roll: f64, lure: i32) -> i64 {
    let base = 100.0 + roll.clamp(0.0, 1.0) * 500.0;
    (base - 100.0 * lure.max(0) as f64).max(20.0) as i64
}

// --- Armor stand (§4) ------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ArmorStandSlot { Helmet, Chestplate, Leggings, Boots,
                          MainHand, OffHand }
/// Bedrock armor-stand poses (sneak + interact cycles).
pub const ARMOR_STAND_POSES: &[&str] = &[
    "default", "no_pose", "solemn", "athena", "brandish", "honor",
    "entertain", "salute", "hero", "riposte", "zombie", "cancan_a",
    "cancan_b",
];
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ArmorStandState {
    pub helmet: Option<String>,
    pub chestplate: Option<String>,
    pub leggings: Option<String>,
    pub boots: Option<String>,
    pub main_hand: Option<String>,
    pub off_hand: Option<String>,
    pub pose: usize,
    pub arms: bool,
    pub baseplate: bool,
    pub small: bool,
    pub marker: bool,
}
#[derive(Clone, Debug, PartialEq)]
pub enum ArmorStandAction {
    /// Swap held item with this slot; returns the stand's old item.
    Swap(ArmorStandSlot, Option<String>),
    CyclePose(usize),
    None,
}
impl ArmorStandState {
    pub fn slot_mut(&mut self, slot: ArmorStandSlot)
        -> &mut Option<String> {
        match slot {
            ArmorStandSlot::Helmet => &mut self.helmet,
            ArmorStandSlot::Chestplate => &mut self.chestplate,
            ArmorStandSlot::Leggings => &mut self.leggings,
            ArmorStandSlot::Boots => &mut self.boots,
            ArmorStandSlot::MainHand => &mut self.main_hand,
            ArmorStandSlot::OffHand => &mut self.off_hand,
        }
    }
    /// Right-click logic: sneak = cycle pose; holding armor/held
    /// item = equip into its slot (swap); empty hand = take from
    /// the slot nearest the clicked height (0=feet .. 1=head).
    pub fn interact(&mut self, hand: Option<&str>, sneaking: bool,
                    click_height: f32) -> ArmorStandAction {
        if sneaking {
            self.pose = (self.pose + 1) % ARMOR_STAND_POSES.len();
            return ArmorStandAction::CyclePose(self.pose);
        }
        if let Some(item) = hand {
            let slot = armor_stand_slot_for(item);
            let old = self.slot_mut(slot).replace(item.to_string());
            return ArmorStandAction::Swap(slot, old);
        }
        let slot = if click_height > 1.6 {
            ArmorStandSlot::Helmet
        } else if click_height > 0.9 {
            ArmorStandSlot::Chestplate
        } else if click_height > 0.4 {
            ArmorStandSlot::Leggings
        } else {
            ArmorStandSlot::Boots
        };
        // Prefer a filled slot near the click, else main hand.
        let order = [slot, ArmorStandSlot::MainHand,
                     ArmorStandSlot::OffHand, ArmorStandSlot::Helmet,
                     ArmorStandSlot::Chestplate,
                     ArmorStandSlot::Leggings, ArmorStandSlot::Boots];
        for s in order {
            if self.slot_mut(s).is_some() {
                let old = self.slot_mut(s).take();
                return ArmorStandAction::Swap(s, old);
            }
        }
        ArmorStandAction::None
    }
    /// Breaking drops: the stand item + all equipment.
    pub fn break_drops(&self) -> Vec<String> {
        let mut out = vec!["minecraft:armor_stand".to_string()];
        for item in [&self.helmet, &self.chestplate, &self.leggings,
                     &self.boots, &self.main_hand, &self.off_hand] {
            if let Some(i) = item { out.push(i.clone()); }
        }
        out
    }
}
pub fn armor_stand_slot_for(item_name: &str) -> ArmorStandSlot {
    // Namespace gate: a foreign item sharing a vanilla
    // short name (`example:elytra`, `example:zombie_head`,
    // `example:diamond_helmet` via `armor_info`) is a plain
    // held item, not stand armour -- main hand, like stone.
    if foreign_namespace(item_name) {
        return ArmorStandSlot::MainHand;
    }
    let s = short_name(item_name);
    if let Some((slot, _)) = crate::inventory::armor_info(item_name) {
        return match slot {
            0 => ArmorStandSlot::Helmet,
            1 => ArmorStandSlot::Chestplate,
            2 => ArmorStandSlot::Leggings,
            _ => ArmorStandSlot::Boots,
        };
    }
    // Bare Bedrock `skull` is the aux carrier for the
    // skeleton/wither/zombie/creeper/dragon heads (item
    // table 738; dispenser_action already keys it), so
    // it is a helmet-slot item like the named heads.
    if s == "elytra" || s == "carved_pumpkin" || s == "skull"
        || s.ends_with("_head") || s.ends_with("_skull") {
        return if s == "elytra" { ArmorStandSlot::Chestplate }
            else { ArmorStandSlot::Helmet };
    }
    ArmorStandSlot::MainHand
}

// --- Rails (§4) ------------------------------------------------------------

/// Bedrock `rail_direction` from neighbour connections [N,S,W,E]
/// and raised flags. The decision is owned by
/// `velors_world::level::bedrock_rail_direction` (rails.rs); this
/// placement-time boundary name is retained for existing callers.
pub fn rail_direction_from_neighbors(block_name: &str,
                                     conn: [bool; 4],
                                     raised: [bool; 4],
                                     current: i32) -> i32 {
    velors_world::level::bedrock_rail_direction(
        block_name, conn, raised, current)
}
// Powered-rail / detector-rail / activator-rail pure decisions:
// velors_gameplay::minecarts single owner (rail core live via
// server tick_one_vehicle; activator/detector demoted there
// until a production path exists). Local duplicates deleted.



// ---------------------------------------------------------------------------
// BH lane3: Velors mining / bundle, DIRECT calls
// (LGPL-3.0-or-later) into the vendored crates/velors-items:
//   mining.rs    destroy_speed / destroy_progress
//   bundle.rs    CustomBundleContents weight/room/shown/bar and
//                try_insert_with_limit/remove_one/selected
//                (identity mapped back, see BundleContents)
// Item cooldowns live in velors_adapter::BedrockCooldowns, owned
// by player::Player::item_cooldowns (one owner, Velors group
// keys); the duplicate items::ItemCooldowns wrapper is deleted.
// The local rewrites are gone; Bedrock harmonisation is only the
// name/max-stack edges (see velors_bundle_stack) and submerged
// factor 0.2 without Aqua Affinity, airborne /5 (same as Java).
// ---------------------------------------------------------------------------

// No local `DestroySpeedModifiers`/`destroy_speed`/
// `destroy_progress` wrappers: they only restated Velors's type
// and forwarded to it (tautology audit). Callers use
// `velors_items::mining::{DestroySpeedModifiers,destroy_speed,
// destroy_progress}` directly, built by the one modifier builder
// `velors_adapter::destroy_speed_modifiers`; `dig_speed` above is
// the Bedrock-context entry point over the same direct calls.

/// Whole ticks to break (ceil of 1/progress); None = never.
/// Progress is Velors's `mining::destroy_progress` direct;
/// hardness 0 = instant (1 tick), guarded here because Velors's
/// raw formula divides by the hardness.
pub fn break_ticks(hardness: f32, harvest: bool, speed: f32)
    -> Option<i64>
{
    if hardness == 0.0 { return Some(1); }
    let p = velors_items::mining::destroy_progress(
        hardness, harvest, speed);
    if p <= 0.0 { None } else { Some((1.0 / p).ceil() as i64) }
}

// Item cooldowns: one owner only --
// `player::Player::item_cooldowns`
// (`velors_adapter::BedrockCooldowns`, keyed by Velors group
// id, ticked in `Player::tick_survival`). The former duplicate
// `ItemCooldowns` here (short-name groups, no callers) is deleted;
// `use_cooldown_ticks` above remains the vanilla duration table.

/// Vanilla max stack size by item (Bedrock 1.21.50): pure
/// delegation to the single source,
/// `registry::Registry::max_stack_size` (the `S|` table plus the
/// legacy sign/banner block-item forms it omits -- `standing_sign`
/// / `wall_banner` stack to 16, which a raw `item_stack_sizes`
/// lookup here once reported as 64). No rule is restated here;
/// `packets::max_stack_size` delegates to the same source.
pub fn vanilla_max_stack(item_name: &str) -> i32 {
    crate::registry::registry().max_stack_size(item_name)
}

/// Bundle contents over real Bedrock stacks
/// (`crate::packets::ItemStack`, the same stacks that ride in
/// `ItemStack::bundle: Option<Box<BundleData>>`): meta, NBT,
/// block_runtime_id, stack_id and nested bundle data survive
/// insert/remove untouched -- there is no name/count rebuild
/// (the old `sync_from` round-trip through Velors stacks, which
/// dropped all of that, is deleted).
///
/// Weight/room/shown/bar are Velors's exact fraction arithmetic
/// (`velors_items::bundle::CustomBundleContents`, vanilla spec):
/// every weight query rebuilds a throwaway Velors view from the
/// stacks -- each carrying its Bedrock max-stack component, a
/// nested bundle carrying its contents recursively, so a nested
/// bundle weighs contents + 1/16 and an empty one 1/16;
/// shulker box weighs the whole bundle (max-stack 1); an
/// empty beehive/bee nest weighs by its max stack (only a
/// non-empty `bees` component weighs whole, and no Bedrock
/// caller sets one). Insert/remove ARE Velors calls
/// (`try_insert_with_limit`/`remove_one`/`selected`/`items`):
/// Velors decides room, merge-to-front, split and
/// selected-else-first removal; this view only encodes Bedrock
/// identity into the throwaway Velors stacks (provenance
/// `stack_id` = index+1, a merge-class component grouping
/// same name+meta+NBT+block_runtime_id plain stacks, so
/// Velors's same-components merge matches Bedrock identity)
/// and maps the resulting Velors stacks back to the original
/// Bedrock stacks, so meta/NBT/stack_id/nested bundle survive.
/// A non-empty bundle offered for insert is rejected (0):
/// bundles only nest empty in Bedrock survival UI.
#[derive(Clone, Debug, PartialEq)]
pub struct BundleContents {
    pub items: Vec<crate::packets::ItemStack>, // front = next out
    pub selected: i32,                         // -1 = none
}
impl Default for BundleContents {
    fn default() -> Self { Self::new() }
}
impl BundleContents {
    pub fn new() -> Self { Self { items: Vec::new(), selected: -1 } }

    /// Contents carried by a bundle stack; a stack with no
    /// `bundle` data (plain item, or an empty bundle stored
    /// canonically as `None`) reads as empty, selected -1.
    pub fn take_from(stack: &crate::packets::ItemStack) -> Self {
        match &stack.bundle {
            Some(data) => Self {
                items: data.items.clone(),
                selected: data.selected,
            },
            None => Self::new(),
        }
    }
    /// Write these contents back onto a bundle stack. Empty
    /// contents store as `None` (the canonical empty bundle, no
    /// wire/NBT payload); the selection only rides along with
    /// actual contents. Caller passes a bundle stack
    /// (`crate::packets::is_bundle_name(&stack.name)`).
    pub fn store_into(&self, stack: &mut crate::packets::ItemStack) {
        stack.bundle = if self.items.is_empty() {
            None
        } else {
            Some(Box::new(crate::packets::BundleData {
                items: self.items.clone(),
                selected: self.selected,
            }))
        };
    }

    fn piece_max_stack(name: &str) -> i32 {
        // Velors owns the divisor classification (exact shulker
        // = whole bundle, bundle = 1/16, empty beehive/bee nest
        // and suffix lookalikes by vanilla max stack); the local
        // suffix/beehive duplicate is deleted.
        velors_items::bundle::bedrock_weight_divisor(
            name, vanilla_max_stack(name))
    }
    /// Throwaway Velors view of one stack, for weight only:
    /// identity fields (meta/NBT/stack_id) do not weigh anything
    /// and are not carried; nested bundle contents are, recursively
    /// (depth-capped: crafted data nesting past the cap weighs as
    /// a full bundle instead of recursing without bound).
    fn velors_stack(stack: &crate::packets::ItemStack)
        -> velors_items::items::ItemStack
    {
        Self::velors_stack_at(stack, 0)
    }
    fn velors_stack_at(stack: &crate::packets::ItemStack, depth: u32)
        -> velors_items::items::ItemStack
    {
        const MAX_NEST_DEPTH: u32 = 32;
        let full = velors_items::recipe_sources::qualified(&stack.name);
        let nested = stack.bundle.as_ref()
            .filter(|data| !data.items.is_empty());
        let max_stack = if nested.is_some() && depth >= MAX_NEST_DEPTH {
            1 // truncated nesting: full weight, never under-weigh
        } else {
            Self::piece_max_stack(&stack.name)
        };
        let mut velors = velors_bundle_stack(&full, stack.count, max_stack);
        if let Some(data) = nested.filter(|_| depth < MAX_NEST_DEPTH) {
            let inside: Vec<_> = data.items.iter()
                .filter(|s| s.count > 0)
                .map(|s| Self::velors_stack_at(s, depth + 1))
                .collect();
            if !inside.is_empty() {
                let velors_data = velors.data_mut();
                velors_data.bundle_contents = inside;
                velors_data.bundle_selected =
                    velors_items::item_data::BundleSelected(data.selected);
            }
        }
        velors
    }
    /// The Velors contents + the (empty) catalog they were built
    /// against; selected index rides in via a bundle stack's
    /// `bundle_selected`, exactly as Velors stores it.
    /// `CustomBundleContents::of` (not `from_items`, which resets
    /// selected to -1) preserves that index; its `clean_stacks`
    /// pass is a no-op against the empty catalog, so each inside
    /// stack keeps its `minecraft:max_stack_size` override (see
    /// `velors_bundle_stack`). Empty contents must go through
    /// `from_items`: `of` returns `Missing` when the bundle stack
    /// carries no `bundle_contents` component, and Velors's
    /// `sets_component` reads an empty list as not carrying it.
    fn velors_contents(&self) -> (
        velors_items::items::Items,
        velors_items::bundle::CustomBundleContents,
    ) {
        use velors_items::bundle::{BundleSpec, CustomBundleContents};
        let catalog = velors_items::items::Items::empty();
        let inside: Vec<_> = self.items.iter().enumerate()
            .filter(|(_, s)| s.count > 0)
            .map(|(i, s)| {
                let mut velors = Self::velors_stack(s);
                // Identity tags for insert/remove mapping (see
                // struct doc): provenance id carries the Bedrock
                // index, merge class makes Velors's
                // same-components merge respect meta/NBT/block
                // identity. Neither weighs anything.
                velors.stack_id =
                    velors_core::provenance::StackId::from_raw(
                        i as u64 + 1);
                let class = if s.bundle.is_some() {
                    i as i32
                } else {
                    self.merge_class(s)
                };
                velors.data_mut().set_other(
                    "velors:bundle_merge_class",
                    Some(velors_core::nbt::Tag::Int(class)));
                velors
            })
            .collect();
        let contents = if inside.is_empty() {
            CustomBundleContents::from_items(
                &catalog, inside, BundleSpec::VANILLA)
        } else {
            let mut bundle = velors_items::items::ItemStack::new(
                "minecraft:bundle", 1);
            {
                let data = bundle.data_mut();
                data.bundle_contents = inside;
                data.bundle_selected =
                    velors_items::item_data::BundleSelected(
                        self.selected);
            }
            CustomBundleContents::of(
                &catalog, &bundle, BundleSpec::VANILLA)
        };
        let contents = contents.unwrap_or_else(|_| {
            CustomBundleContents::from_items(
                &catalog, Vec::new(), BundleSpec::VANILLA)
                .expect("empty bundle contents always weigh 0")
        });
        (catalog, contents)
    }
    /// Total weight as Velors's exact (numerator, denominator).
    pub fn weight(&self) -> (i128, i128) {
        let w = self.velors_contents().1.weight();
        (i128::from(w.numerator()), i128::from(w.denominator()))
    }
    pub fn weight_fraction(&self) -> f64 {
        f64::from(self.velors_contents().1.weight_fraction())
    }
    pub fn is_full(&self) -> bool {
        self.velors_contents().1.is_full()
    }
    /// How many of `item_name` still fit (Velors `room_for`).
    /// Name-only: a bundle name reads as an empty bundle (1/16);
    /// `try_insert` is the gate that rejects a non-empty one.
    pub fn room_for(&self, item_name: &str) -> i32 {
        let (catalog, contents) = self.velors_contents();
        let probe = crate::packets::ItemStack::new(item_name, 1, 0);
        contents.room_for(&catalog, &Self::velors_stack(&probe))
            .map_or(0, |room| room as i32)
    }
    /// Merge class of a plain stack: index of the first plain
    /// stack of the same kind (name+meta+NBT+block_runtime_id),
    /// or `items.len()` (a fresh class) when none / offered is a
    /// bundle. Encoding only -- Velors decides the merge.
    fn merge_class(&self, stack: &crate::packets::ItemStack) -> i32 {
        if stack.bundle.is_some() {
            return self.items.len() as i32;
        }
        self.items.iter().position(|s| {
            s.bundle.is_none()
                && s.name == stack.name
                && s.meta == stack.meta
                && s.nbt == stack.nbt
                && s.block_runtime_id == stack.block_runtime_id
        }).map_or(self.items.len() as i32, |i| i as i32)
    }
    /// Adopt Velors's resulting stack list: each Velors stack
    /// maps back to its Bedrock original by provenance tag
    /// (`u64::MAX` = inserted chunks, taking `fresh` identity --
    /// the merged stack's, else the offered stack's), counts
    /// from Velors, selection from Velors `selected()`.
    fn adopt_velors(
        &mut self,
        contents: &velors_items::bundle::CustomBundleContents,
        old: &[crate::packets::ItemStack],
        fresh: Option<&crate::packets::ItemStack>,
    ) {
        self.items = contents.items().iter().map(|h| {
            let raw = h.stack_id.raw();
            let mut stack = if raw == u64::MAX {
                fresh.expect("inserted chunks carry fresh identity")
                    .clone()
            } else {
                old[(raw - 1) as usize].clone()
            };
            stack.count = h.count as i32;
            stack
        }).collect();
        self.selected = contents.selected();
    }
    /// Insert up to `offered.count` of the offered stack; returns
    /// how many went in. The offered stack itself is not mutated
    /// (caller subtracts the return from its slot). Velors
    /// `try_insert_with_limit` decides room/merge/split (chunk
    /// limit is the Bedrock vanilla max-stack, not the 1/16
    /// weight divisor of an empty nested bundle); merging keeps
    /// the *existing* stack's identity, a fresh kind the
    /// offered stack's. Non-empty bundles are rejected.
    pub fn try_insert(&mut self, offered: &crate::packets::ItemStack)
        -> i32
    {
        if offered.count <= 0 {
            return 0;
        }
        if crate::packets::is_bundle_name(&offered.name)
            && offered.bundle.as_ref()
                .is_some_and(|data| !data.items.is_empty())
        {
            return 0;
        }
        let (catalog, mut contents) = self.velors_contents();
        let pre_ids: Vec<u64> = contents.items().iter()
            .map(|h| h.stack_id.raw()).collect();
        let mut velors_offered = Self::velors_stack(offered);
        velors_offered.stack_id =
            velors_core::provenance::StackId::from_raw(u64::MAX);
        velors_offered.data_mut().set_other(
            "velors:bundle_merge_class",
            Some(velors_core::nbt::Tag::Int(
                self.merge_class(offered))));
        let limit = vanilla_max_stack(&offered.name).max(1) as u32;
        let Ok((amount, merged)) = contents.try_insert_with_limit(
            &catalog, &mut velors_offered, true, limit) else {
            return 0;
        };
        if amount == 0 {
            return 0;
        }
        let old = self.items.clone();
        let fresh = merged
            .map(|at| &old[(pre_ids[at] - 1) as usize])
            .unwrap_or(offered);
        let fresh = fresh.clone();
        self.adopt_velors(&contents, &old, Some(&fresh));
        amount as i32
    }
    /// Take the selected stack, else the first, exactly as stored
    /// (identity intact); selection clears either way. Velors
    /// `remove_one` decides which stack and clears `selected`.
    pub fn remove_one(&mut self)
        -> Option<crate::packets::ItemStack>
    {
        let (catalog, mut contents) = self.velors_contents();
        let removed = contents.remove_one(&catalog).ok().flatten()?;
        let old = self.items.clone();
        let mut taken = old[(removed.stack_id.raw() - 1) as usize]
            .clone();
        taken.count = removed.count as i32;
        self.adopt_velors(&contents, &old, None);
        Some(taken)
    }
    /// Velors `shown_count`: full grid shows 11 + "+N".
    pub fn shown_count(&self) -> usize {
        self.velors_contents().1.shown_count()
    }
    /// Fullness bar (width 1..=13, RGB), Velors `Contents::bar`.
    pub fn bar(&self) -> Option<(i32, u32)> {
        self.velors_contents().1.bar()
    }
}

/// Ominous bottle (1.21): drinking grants Bad Omen for 1h40m, or
/// Trial Omen near a trial spawner for 15 minutes per bottle
/// level (aux/meta 0..4 = levels I..V, so 15/30/45/60/75 min --
/// Bedrock durations server.rs uses, not 100 min for
/// both). Returns (effect, amplifier, duration_ticks).
pub fn ominous_bottle_effect(meta: u32, in_trial_chamber: bool)
    -> (&'static str, i32, i64)
{
    let level = meta.min(4);
    if in_trial_chamber {
        ("trial_omen", level as i32,
         15 * 60 * 20 * i64::from(level + 1))
    } else {
        ("bad_omen", level as i32, 100 * 60 * 20)
    }
}

// ---------------------------------------------------------------------------
// BH-lane10: block place / break / interact (door, trapdoor, lever, TNT)
// Adapted from Velors (velors-rust, LGPL-3.0-or-later), read as text:
//   crates/velors-world/src/level/interact.rs  (useWithoutItem results:
//     iron door/trapdoor Pass, button powered=Consume, repeater/comparator/
//     daylight/wire need mayBuild, fence-gate facing flip on open)
//   crates/velors-world/src/level/place.rs     (canBeReplaced slab/snow/
//     candle/pickle/egg/scaffolding/vine, DoorBlock.getHinge balance,
//     companion cells for door/bed/tall plant, half_from_click)
//   crates/velors-world/src/level/redstone.rs  (lever_pull pitch 0.6 on /
//     0.5 off, vol 0.3; button_press; door neighbour = power EDGE only)
//   crates/velors-client/src/game/entities/tnt.rs (fuse 80, chain fuse
//     10+rand(20), velocity (-sin*0.02, 0.2, -cos*0.02), power 4,
//     tnt_explodes rule, adventure can_break gate, flint/fire-charge only)
//   crates/velors-client/src/game/blocks/{block_breaking,player_destroy}.rs
//     (tool wear: shears wear except on fire, others hardness!=0; crack
//     event 2020 every 4th tick else 2019; playerWillDestroy side effects:
//     piglin anger on guarded gold, tripwire+shears disarm, pot crack,
//     creative shulker/beehive drop; harvest = correct tool for drops)
// Java-shaped state props harmonized to Bedrock names/faces (face ids
// 0=down 1=up 2=north 3=south 4=west 5=east, as server::FACE_OFFSETS).
// Pure logic only: server.rs wiring is the coordinator's (hooks listed in
// PARALLEL_NOTES BH-lane10). Existing block_interact() is left untouched
// because server::try_hand_block matches on it (incl. tnt=Redstone, which
// is how fire-charge priming reaches prime_tnt today).
// ---------------------------------------------------------------------------

/// Velors `InteractionResult`: Pass lets placement / item use proceed,
/// Consume eats the click without swinging, Success swings.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InteractionResult { Success, Consume, Pass }
impl InteractionResult {
    pub fn consumes_action(self) -> bool { self != Self::Pass }
    pub fn should_swing(self) -> bool { self == Self::Success }
}

/// State the clicked block carries that decides its use result.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct BlockUseContext {
    /// Abilities.mayBuild: false in adventure (repeater/comparator/
    /// daylight/wire refuse, Velors interact.rs).
    pub may_build: bool,
    /// Button already pressed / composter full is separate below.
    pub powered: bool,
    pub open: bool,
    /// Composter level (8 = ready to extract), berry age, etc.
    pub level: i32,
    pub can_eat: bool,
}

/// `useWithoutItem` result for the lane-10 blocks + neighbours that must
/// NOT eat a click (pressure plate, target, lamp, sculk sensor, detector
/// rail, TNT with empty/other hand: all Pass, so a block can be placed
/// against them; TNT only answers useItemOn with flint/fire charge).
pub fn block_use_without_item(block_name: &str, ctx: &BlockUseContext)
    -> InteractionResult
{
    use InteractionResult::*;
    let s = canonical_short(short_name(block_name));
    if s.ends_with("_door") || s.ends_with("_trapdoor") || s == "trapdoor" {
        // Iron set type can_open_by_hand=false -> Pass (placement proceeds).
        return if hand_toggleable(block_name) { Success } else { Pass };
    }
    if s.ends_with("_fence_gate") || s == "fence_gate" { return Success; }
    if s == "lever" { return Success; }
    if s.ends_with("_button") {
        return if ctx.powered { Consume } else { Success };
    }
    if s.contains("repeater") || s.contains("comparator")
        || s == "daylight_detector" || s == "daylight_detector_inverted"
        || s == "redstone_wire" {
        return if ctx.may_build { Success } else { Pass };
    }
    if s == "note_block" { return Success; }
    if s == "cake" { return if ctx.can_eat { Success } else { Pass }; }
    if s == "composter" {
        return if ctx.level == 8 { Success } else { Pass };
    }
    if s == "sweet_berry_bush" {
        return if ctx.level > 1 { Success } else { Pass };
    }
    // Glow-berry harvest: only the berry-bearing registry
    // blocks answer; plain cave_vines passes (place against
    // it instead of eating the click).
    if matches!(s, "cave_vines_body_with_berries"
                | "cave_vines_head_with_berries") {
        return Success;
    }
    // Candle cake: hand use removes the candle first; it is
    // not gated on hunger like the plain cake arm above.
    if s == "candle_cake" || s.ends_with("_candle_cake") {
        return Success;
    }
    if s == "jukebox" {
        return if ctx.powered { Success } else { Pass }; // has_record
    }
    if matches!(s, "bell" | "dragon_egg" | "decorated_pot") {
        return Success;
    }
    if block_interact(block_name) == BlockInteract::Container
        || block_interact(block_name) == BlockInteract::Bed {
        return Success;
    }
    Pass
}

/// Sneaking with an item in hand bypasses block use (place against the
/// chest/door instead of opening it); empty-hand sneak still uses it.
pub fn click_bypasses_block_use(sneaking: bool, holding_item: bool) -> bool {
    sneaking && holding_item
}

/// Redstone drives door/trapdoor/fence-gate on a power EDGE only
/// (Velors door_neighbor_changed): rising opens, falling closes, no
/// edge = None so a hand toggle persists. Level-driving every notify
/// was the 0.7.1 "trapdoor opens, won't close" bug; keep this shape.
pub fn powered_open_transition(was_powered: bool, is_powered: bool,
                               currently_open: bool) -> Option<bool> {
    match (was_powered, is_powered) {
        (false, true) if !currently_open => Some(true),
        (true, false) if currently_open => Some(false),
        _ => None,
    }
}

/// Fence gate opening toward the player: if the gate faces away from
/// the player's look direction it flips to face them (Velors
/// interact.rs FenceGate). Directions are Bedrock face ids 2..5.
/// Returns the gate's new facing; closing never flips.
pub fn fence_gate_facing_on_toggle(gate_facing: i32, player_facing: i32,
                                   currently_open: bool) -> i32 {
    let opposite = |f: i32| match f { 2 => 3, 3 => 2, 4 => 5, 5 => 4, f => f };
    if !currently_open && gate_facing == opposite(player_facing) {
        player_facing
    } else {
        gate_facing
    }
}

/// Lever toggle: (new open_bit, signal, sound pitch). Velors
/// lever_pull: vol 0.3, pitch 0.6 when it turns ON, 0.5 when OFF
/// (server.rs today plays 0.8/0.6 — coordinator hook).
pub fn lever_toggle(open_bit: i32) -> (i32, i32, f32) {
    let on = open_bit == 0;
    (if on { 1 } else { 0 }, if on { 15 } else { 0 },
     if on { 0.6 } else { 0.5 })
}

/// Comparator click pitch (Velors: subtract 0.55, compare 0.5, vol 0.3).
pub fn comparator_click_pitch(subtract_mode: bool) -> f32 {
    if subtract_mode { 0.55 } else { 0.5 }
}

/// Trapdoor placement half: Bedrock `upside_down_bit` (true = top half).
/// Clicking a top face puts it in the bottom half, clicking a ceiling
/// (down face) the top half; on a side face the click height decides
/// (Velors half_from_click, inverted for Bedrock's bit).
pub fn trapdoor_upside_down(face: i64, click_y: f64) -> bool {
    match face {
        1 => false,
        0 => true,
        _ => click_y > 0.5,
    }
}

/// Door hinge from Velors `DoorBlock.getHinge`: full-collision balance
/// of the two side columns, an existing lower door on one side forces
/// the hinge away from it (double door), else click position decides.
/// `place_step` = velorstal direction the door faces (dx,dz);
/// click fractions are within the placed cell. True = right hinge.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DoorHingeContext {
    pub left_full: bool, pub left_above_full: bool,
    pub right_full: bool, pub right_above_full: bool,
    pub left_lower_door: bool, pub right_lower_door: bool,
    pub place_step: (i32, i32),
    pub click_x_milli: i32, pub click_z_milli: i32, // 0..1000 in cell
}
pub fn door_hinge_is_right(ctx: &DoorHingeContext) -> bool {
    let balance = -(ctx.left_full as i32) - (ctx.left_above_full as i32)
        + (ctx.right_full as i32) + (ctx.right_above_full as i32);
    if (ctx.left_lower_door && !ctx.right_lower_door) || balance > 0 {
        return true;
    }
    if (ctx.right_lower_door && !ctx.left_lower_door) || balance < 0 {
        return false;
    }
    let (sx, sz) = ctx.place_step;
    let cx = ctx.click_x_milli >= 500;
    let cz = ctx.click_z_milli >= 500;
    // Velors: left iff (step_x>=0||click_z>=.5)&&(step_x<=0||click_z<=.5)
    //             && (step_z>=0||click_x<=.5)&&(step_z<=0||click_x>=.5)
    let left = (sx >= 0 || cz) && (sx <= 0 || !cz)
        && (sz >= 0 || !cx) && (sz <= 0 || cx);
    !left
}

/// Companion cell a placed block also fills (Velors placed_companion):
/// door/tall-plant upper half above, bed head toward facing (face id).
/// Offset from the placed cell; None = single cell.
pub fn placement_companion_offset(block_name: &str, facing: i32)
    -> Option<(i32, i32, i32)>
{
    let s = short_name(block_name);
    if s.ends_with("_door") && !s.ends_with("_trapdoor")
        // small_dripleaf is a single-cell plant (only the big
        // dripleaf has a stem); tall_seagrass is two cells.
        || matches!(s, "tall_grass" | "large_fern" | "sunflower" | "lilac"
                    | "rose_bush" | "peony" | "pitcher_plant"
                    | "tall_seagrass") {
        return Some((0, 1, 0));
    }
    // Suffix trap: flower_bed (pink petals) ends in _bed but
    // is a single-cell flower, not a two-cell bed.
    if s == "bed" || (s.ends_with("_bed")
        && !s.ends_with("_flower_bed") && s != "flower_bed") {
        return Some(match facing {
            2 => (0, 0, -1), 3 => (0, 0, 1),
            4 => (-1, 0, 0), 5 => (1, 0, 0),
            _ => (0, 0, 1),
        });
    }
    None
}

// --- TNT (Velors tnt.rs) ---------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TntPrimeSource {
    FlintAndSteel, FireCharge, RedstoneRising, FireArrow, Explosion,
    Dispenser, ActivatorRail,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TntPrimeResult {
    /// Prime it: fuse ticks (80, or 10..30 chain), play primed sound
    /// unless chain (explosion primes are silent in Velors).
    Prime { fuse_ticks: i64, play_sound: bool },
    /// tnt_explodes gamerule off: flint click passes through (fire can
    /// still be lit), other sources do nothing.
    Disabled,
    /// Adventure player whose stack cannot break TNT: click consumed,
    /// nothing changes (Velors ignite_tnt).
    RefusedAdventure,
}

/// Decide a TNT prime. `chain_roll` is rand(20) for explosion primes.
/// Redstone primes on the rising edge only — caller passes the edge.
pub fn tnt_prime(source: TntPrimeSource, tnt_explodes: bool,
                 may_build: bool, adventure_can_break: bool,
                 chain_roll: i64) -> TntPrimeResult {
    if !tnt_explodes { return TntPrimeResult::Disabled; }
    if matches!(source, TntPrimeSource::FlintAndSteel
                         | TntPrimeSource::FireCharge)
        && !may_build && !adventure_can_break {
        return TntPrimeResult::RefusedAdventure;
    }
    if source == TntPrimeSource::Explosion {
        TntPrimeResult::Prime {
            fuse_ticks: i64::from(velors_gameplay::tnt::PrimedTnt::chain_fuse_from_roll(
                chain_roll.rem_euclid(
                    i64::from(velors_gameplay::tnt::PrimedTnt::DEFAULT_FUSE / 4)) as u32)),
            play_sound: false,
        }
    } else {
        TntPrimeResult::Prime { fuse_ticks: i64::from(velors_gameplay::tnt::PrimedTnt::DEFAULT_FUSE), play_sound: true }
    }
}

// --- Placement: replaceable + support (Velors place.rs / survive.rs) ------

/// Default replaceable set (Velors is_replaceable + Bedrock fluids):
/// placing into one of these replaces it in its own cell instead of
/// offsetting by the clicked face. Same-item stacking exceptions are
/// in can_be_replaced_by below.
pub fn block_is_replaceable(block_name: &str) -> bool {
    let s = canonical_short(short_name(block_name));
    matches!(s, "air" | "cave_air" | "void_air" | "water" | "flowing_water"
        | "lava" | "flowing_lava" | "fire" | "soul_fire" | "snow_layer"
        | "short_grass" | "grass" | "tall_grass" | "fern" | "large_fern"
        | "dead_bush" | "seagrass" | "tall_seagrass" | "kelp" | "vine"
        | "glow_lichen" | "hanging_roots" | "nether_sprouts"
        | "crimson_roots" | "warped_roots" | "light_block"
        | "structure_void" | "sculk_vein" | "resin_clump")
}

/// Velors `canBeReplaced(context)`: the clicked cell itself can be
/// taken over by the held block. `count_state` = candles/pickles/eggs/
/// flower_amount/layers of the existing block; `slab_top` = existing
/// slab is top half (or double when count_state>=2); `replace_clicked`
/// = the placement cell IS the clicked cell (vs face-offset cell).
pub fn can_be_replaced_by(existing: &str, held_block: &str, sneaking: bool,
                          count_state: i32, slab_top: bool, face: i64,
                          click_y: f64, replace_clicked: bool) -> bool {
    let e = short_name(existing);
    let same = e == short_name(held_block);
    let default = block_is_replaceable(existing) && !same;
    // Stacking families: same item merges up to 4 (not while sneaking).
    if (e.ends_with("_candle") || e == "candle" || e == "sea_pickle"
        || e == "turtle_egg" || e.ends_with("_flower_bed")
        || e == "leaf_litter")
        && !e.contains("candle_cake") {
        return (!sneaking && same && count_state < 4) || default;
    }
    if e == "scaffolding" { return same; }
    if e.ends_with("_slab") {
        if count_state >= 2 || !same { return false; } // double slab
        if !replace_clicked { return true; }
        let above = click_y > 0.5;
        let horiz = (2..=5).contains(&face);
        return if slab_top {
            face == 0 || (!above && horiz)
        } else {
            face == 1 || (above && horiz)
        };
    }
    if e == "snow_layer" {
        if !same || count_state >= 8 { return count_state <= 1; }
        return if replace_clicked { face == 1 } else { true };
    }
    if e == "vine" {
        // Merging into a vine needs a free face (count_state = faces).
        return if same { count_state < 5 } else { default };
    }
    if e == "pitcher_plant" || e == "pitcher_crop" { return false; }
    default
}

/// What a block needs under/against it to be placed and survive.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlacementSupport {
    None,
    /// Sturdy top face below (door, bed, rail, plate, wire...;
    /// carpet/fire carry this coarse label, gate splits them).
    SolidBelow,
    /// Sturdy face it is attached to (lever, button, ladder, wall torch,
    /// tripwire hook, bell on wall...). Face must not be floor/ceiling
    /// for ladder/tripwire-hook; lever/button accept any face.
    AttachedFace,
    /// Soil below (plants/saplings/flowers on dirt-like, crops on
    /// farmland, nether wart on soul sand, chorus on end stone...).
    SoilBelow,
    /// Hanging: sturdy bottom face above (hanging sign, lantern chain).
    SolidAbove,
}

pub fn placement_support(block_name: &str) -> PlacementSupport {
    let s = canonical_short(short_name(block_name));
    if s.ends_with("_door") && !s.ends_with("_trapdoor")
        || s == "bed" || s == "flower_bed"
        || (s.ends_with("_bed") && !s.ends_with("_flower_bed"))
        || s.ends_with("_rail") || s == "rail"
        || s.ends_with("_pressure_plate")
        || s == "redstone_wire" || s.contains("repeater")
        || s.contains("comparator") || s.ends_with("_carpet")
        || s == "snow_layer" || s == "candle" || s.ends_with("_candle")
        || s == "sea_pickle" || s == "turtle_egg"
        || s == "cake" || s == "candle_cake"
        || s.ends_with("_candle_cake")
        || s == "flower_pot" || s == "torch" || s == "soul_torch"
        // Torch state/colour variants are separate registry
        // blocks and need the same support as the base torch.
        || s == "redstone_torch" || s == "unlit_redstone_torch"
        || s == "underwater_torch" || s.starts_with("colored_torch_")
        || s == "lantern" || s == "soul_lantern"
        || s.ends_with("_sign") && !s.contains("hanging")
            && !s.contains("wall")
        || s == "banner" || s.ends_with("_banner") && !s.contains("wall")
        // Fence gates are deliberately absent: Velors
        // Class::FenceGate has no canSurvive arm, so a
        // gate floats like a grindstone, not SolidBelow.
        // Leaf litter (Java name; no 1.21.50 registry
        // row) is Velors LeafLitter: sturdy below.
        || s == "leaf_litter"
        // Coral plants/fans (live and dead; wall fans are
        // AttachedFace below) and aquatic plants need a
        // sturdy block below (Velors survive.rs
        // BaseCoralPlantType / Seagrass / GrowingPlant).
        // Coral blocks are full blocks, support-free:
        // they end in `_coral_block`, not `_coral`.
        || s.ends_with("_coral")
        || (s.ends_with("_coral_fan")
            && !s.ends_with("_coral_wall_fan"))
        // Twisting vines are the upward GrowingPlant
        // (sturdy below or itself), mirroring weeping
        // vines' SolidAbove below.
        || matches!(s, "seagrass" | "tall_seagrass" | "kelp"
                    | "twisting_vines"
                    // Scaffolding: sturdy below (Velors
                    // distance 0) or itself below; the
                    // velorstal-neighbour form is not
                    // expressible in this gate (see
                    // placement_allowed).
                    | "scaffolding")
        // Bare Bedrock carpet item form (coloured blocks
        // already match `_carpet` above). Carpet's real
        // row is any non-air below (Velors Carpet /
        // MossyCarpet), keyed by below name in
        // placement_allowed; SolidBelow is the coarse
        // label here, like torch/lantern state forms.
        || s == "carpet"
        // Fire: sturdy below or a flammable neighbour
        // (Velors Fire); placement_allowed folds the
        // below/attached solid facts it carries.
        || s == "fire" {
        return PlacementSupport::SolidBelow;
    }
    if s == "lever" || s.ends_with("_button") || s == "ladder"
        || s == "tripwire_hook" || s.contains("wall_torch")
        || s.contains("wall_sign") || s.contains("wall_banner")
        || s.contains("wall_fan") || s == "vine" || s == "glow_lichen"
        || s == "sculk_vein"
        // Attached-face registry families that read as
        // support-free: amethyst growth stages (Velors
        // AmethystCluster), cocoa (side of a jungle log),
        // face-attached rods, pointed dripstone (floor or
        // ceiling), multiface resin clump, heads/skulls.
        || matches!(s, "small_amethyst_bud" | "medium_amethyst_bud"
                    | "large_amethyst_bud" | "amethyst_cluster"
                    | "cocoa" | "end_rod" | "lightning_rod"
                    | "pointed_dripstone" | "resin_clump"
                    // Bell: floor, ceiling and wall
                    // attachments all need the sturdy face
                    // they mount on (Velors Bell canSurvive).
                    | "bell"
                    // Bedrock item frames are blocks
                    // (frame/glow_frame, facing 0..=5):
                    // floor, ceiling and wall mounts.
                    | "frame" | "glow_frame")
        || s.ends_with("_head") || s.ends_with("_skull") {
        return PlacementSupport::AttachedFace;
    }
    if s.contains("hanging_sign") { return PlacementSupport::SolidAbove; }
    // Hanging plants hang from a sturdy face above; without
    // this they read as support-free (placeable in mid-air).
    if matches!(s, "spore_blossom" | "hanging_roots"
                | "cave_vines" | "cave_vines_body_with_berries"
                | "cave_vines_head_with_berries" | "weeping_vines"
                | "pale_hanging_moss") {
        return PlacementSupport::SolidAbove;
    }
    if s.ends_with("_sapling") || s.ends_with("_flower")
        || matches!(s, "short_grass" | "grass" | "tall_grass"
            | "fern" | "large_fern" | "dead_bush" | "wheat"
            // Bedrock crop block is `beetroot`, Java `beetroots`;
            // the item of the same name is the food, so this is
            // spelled out here instead of canonical_short (which
            // would break compost_chance's beetroot row).
            | "carrots" | "potatoes" | "beetroots" | "beetroot"
            | "melon_stem"
            | "pumpkin_stem" | "nether_wart" | "sugar_cane" | "cactus"
            | "bamboo" | "chorus_plant" | "chorus_flower"
            | "sweet_berry_bush" | "torchflower" | "pitcher_plant"
            | "mushroom" | "brown_mushroom" | "red_mushroom"
            | "crimson_fungus" | "warped_fungus" | "azalea"
            | "flowering_azalea" | "mangrove_propagule"
            | "pink_petals" | "wildflowers"
            // Small flowers have no _flower suffix; without
            // these they read as support-free (placeable on
            // stone). Crop forms of torchflower/pitcher too.
            | "dandelion" | "poppy" | "blue_orchid" | "allium"
            | "azure_bluet" | "red_tulip" | "orange_tulip"
            | "white_tulip" | "pink_tulip" | "tulip"
            | "oxeye_daisy" | "cornflower" | "lily_of_the_valley"
            | "wither_rose" | "sunflower" | "lilac" | "peony"
            | "rose_bush" | "open_eyeblossom" | "closed_eyeblossom"
            | "torchflower_crop" | "pitcher_crop"
            // Dripleafs (Bedrock small form is
            // small_dripleaf_block, canonicalised above)
            // and the nether soil plants.
            | "big_dripleaf" | "small_dripleaf"
            | "nether_sprouts" | "crimson_roots"
            | "warped_roots"
            // Soul fire sits only on its base blocks
            // (Velors soul_fire_base_blocks); the soil
            // arm below spells soul sand/soil.
            | "soul_fire") {
        return PlacementSupport::SoilBelow;
    }
    PlacementSupport::None
}

/// Soil check for SoilBelow blocks (vanilla mayPlaceOn, Bedrock names).
pub fn soil_supports(block_name: &str, below: &str) -> bool {
    let s = canonical_short(short_name(block_name));
    let b = canonical_short(short_name(below));
    // Velors may_place_on support tags (level/survive.rs),
    // Bedrock names: substrate_overworld is #dirt (coarse/
    // dirt/rooted) + #grass_blocks (grass/podzol/mycelium)
    // + #moss_blocks (moss/pale moss) + #mud (mud/muddy
    // mangrove roots); supports_vegetation adds farmland.
    // The old hand rows drifted from the tags both ways:
    // soul soil/nylium leaked into the default vegetation
    // row, muddy mangrove roots were missing from it, and
    // the nether plants were keyed far narrower than
    // their tags (see header cont. 17).
    let substrate = matches!(b, "dirt" | "coarse_dirt"
        | "rooted_dirt" | "grass_block" | "podzol" | "mycelium"
        | "moss_block" | "pale_moss_block" | "mud"
        | "muddy_mangrove_roots");
    let vegetation = substrate || b == "farmland";
    let nylium = matches!(b, "crimson_nylium" | "warped_nylium");
    match s {
        "wheat" | "carrots" | "potatoes" | "beetroots" | "beetroot"
        | "melon_stem" | "pumpkin_stem" | "torchflower_crop"
        | "pitcher_crop" => {
            b == "farmland"
        }
        "nether_wart" => b == "soul_sand",
        // soul_fire_base_blocks: soul sand or soul soil
        // only, never the default vegetation row.
        "soul_fire" => matches!(b, "soul_sand" | "soul_soil"),
        // supports_nether_sprouts / supports_warped_roots
        // (crimson roots alias the warped tag): either
        // nylium, any vegetation soil, or soul soil --
        // not soul-soil-only / own-nylium-only.
        "nether_sprouts" | "crimson_roots" | "warped_roots" => {
            nylium || vegetation || b == "soul_soil"
        }
        // Velors ChorusPlant/ChorusFlower: end stone
        // (supports_chorus_*) or a chorus plant below --
        // keying end_stone only refused stacking a
        // flower (or plant) on the plant itself. The
        // flower's velorstal-neighbour form needs a
        // neighbour fact this signature does not carry.
        "chorus_plant" | "chorus_flower" => {
            b == "end_stone" || b == "chorus_plant"
        }
        // supports_small_dripleaf is clay + moss block
        // only; the default row let it root dry on any
        // dirt/farmland/soul soil. Velors's second form
        // (water in the plant cell over vegetation soil)
        // needs a fluid fact the gate does not carry and
        // stays refused until the server supplies one.
        "small_dripleaf" => matches!(b, "clay" | "moss_block"),
        // Velors BigDripleaf: itself/stem below, or
        // supports_big_dripleaf (supports_small_dripleaf
        // plus the listed soils -- no pale moss, soul
        // soil or nylium, which the old row admitted;
        // clay and muddy mangrove roots were missing).
        "big_dripleaf" => matches!(b, "big_dripleaf"
            | "big_dripleaf_stem" | "clay" | "moss_block"
            | "coarse_dirt" | "dirt" | "farmland"
            | "grass_block" | "mud" | "muddy_mangrove_roots"
            | "mycelium" | "podzol" | "rooted_dirt"),
        "cactus" => b == "sand" || b == "red_sand" || b == "cactus",
        // supports_sugar_cane: #sand + substrate, plus
        // stacking on itself.
        "sugar_cane" => matches!(b, "sand" | "red_sand"
            | "sugar_cane") || substrate,
        // supports_bamboo, one tag for BambooSapling|
        // BambooStalk: #sand + substrate + gravel (incl.
        // suspicious) + bamboo/sapling below. Farmland
        // is not in the tag; the old row admitted it and
        // missed pale moss / suspicious gravel / sapling.
        "bamboo" | "bamboo_sapling" => matches!(b, "sand"
            | "red_sand" | "gravel" | "suspicious_gravel"
            | "bamboo" | "bamboo_sapling") || substrate,
        // supports_warped_fungus (crimson aliases it):
        // either nylium, vegetation soil, mycelium
        // (already substrate) or soul soil -- keying
        // each fungus to its own nylium refused the
        // other, and muddy/pale-moss soils were missing.
        "crimson_fungus" | "warped_fungus" => {
            nylium || vegetation || b == "soul_soil"
        }
        // Mushroom may_place_on is solid-render ground
        // (light-gated in can_survive); neither fact is
        // in this signature, so this row stays the
        // soil subset and stone placement stays owed.
        "brown_mushroom" | "red_mushroom" => matches!(b, "mycelium"
            | "podzol" | "crimson_nylium" | "warped_nylium" | "dirt"
            | "grass_block" | "coarse_dirt" | "rooted_dirt" | "moss_block"
            | "mud"),
        // supports_mangrove_propagule / supports_azalea:
        // vegetation soil plus clay (azalea on clay was
        // refused; both admitted soul soil/nylium via
        // the default row before).
        "mangrove_propagule" | "azalea" | "flowering_azalea" => {
            vegetation || b == "clay"
        }
        // supports_wither_rose: vegetation soil plus
        // netherrack / soul sand / soul soil (the
        // default row missed the first two and wrongly
        // admitted nylium).
        "wither_rose" => vegetation
            || matches!(b, "netherrack" | "soul_sand"
                            | "soul_soil"),
        // supports_dry_vegetation: #dirt + #sand +
        // #terracotta + farmland (grass block/podzol
        // are not #dirt; farmland was missing).
        "dead_bush" => matches!(b, "sand" | "red_sand"
            | "dirt" | "coarse_dirt" | "rooted_dirt"
            | "farmland" | "terracotta")
            || b.ends_with("_terracotta"),
        // Default VegetationBlock: supports_vegetation
        // only -- no soul soil, no nylium.
        _ => vegetation,
    }
}

/// Full placement gate for one cell (coordinator supplies world facts):
/// target replaceable, support present, companion cell replaceable,
/// no entity intersecting a solid placement, may_build/adventure list.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PlacementFacts {
    pub target_replaceable: bool,
    pub below_solid: bool,
    pub attached_face_solid: bool,
    pub above_solid: bool,
    pub companion_replaceable: bool,
    pub entity_intersects: bool,
    pub placed_is_solid: bool,
    pub may_build: bool,
    pub adventure_can_place_on: bool,
}
pub fn placement_allowed(block_name: &str, below: &str, face: i64,
                         f: &PlacementFacts) -> bool {
    if !f.target_replaceable { return false; }
    if !f.may_build && !f.adventure_can_place_on { return false; }
    // Vanilla: a solid block cannot be placed intersecting an entity
    // (scaffolding / non-solid shapes are exempt via placed_is_solid).
    if f.entity_intersects && f.placed_is_solid { return false; }
    if placement_companion_offset(block_name, 3).is_some()
        && !f.companion_replaceable {
        return false;
    }
    // Bedrock state forms the support enum cannot split:
    // the torch family is one block (torch_facing_
    // direction top+side, no wall_torch block and no
    // ceiling form), lanterns carry a hanging bit, and
    // a side-clicked hanging sign is its wall form.
    // Exact names only: Java wall_torch stays on the
    // AttachedFace side-only path below.
    let s = canonical_short(short_name(block_name));
    if matches!(s, "torch" | "soul_torch" | "redstone_torch"
                | "unlit_redstone_torch" | "underwater_torch")
        || s.starts_with("colored_torch_") {
        return match face {
            1 => f.below_solid,
            2..=5 => f.attached_face_solid,
            _ => false,
        };
    }
    if s == "lantern" || s == "soul_lantern" {
        // Ceiling click hangs it; other clicks stand it
        // (side upper-half hanging needs click height,
        // which PlacementFacts does not carry).
        return if face == 0 { f.above_solid }
               else { f.below_solid };
    }
    if s.contains("hanging_sign") && (2..=5).contains(&face) {
        return f.attached_face_solid;
    }
    if s.contains("hanging_sign") && face == 1 {
        // Floor click is the standing form: the block
        // below decides, not the SolidAbove ceiling
        // row (matches the server's face fold).
        return f.below_solid;
    }
    // Non-soil rows the enum cannot split, keyed on
    // the below name the gate already receives
    // (cont. 18; Velors survive.rs).
    let below_s = canonical_short(short_name(below));
    if s == "carpet" || s.ends_with("_carpet") {
        // Carpet / MossyCarpet: any non-air below,
        // solid or not (water, snow layer, carpet on
        // carpet); Bedrock item frames are the one
        // non-air exception (wiki).
        return !matches!(below_s, "air" | "cave_air"
                         | "void_air" | "frame"
                         | "glow_frame");
    }
    if s == "snow_layer" {
        // Solid below, but never ice or farmland
        // (packed/blue ice stay legal in Bedrock);
        // self-stacking arrives via the server's
        // below_solid fold, as before.
        return f.below_solid
            && !matches!(below_s, "ice" | "farmland");
    }
    if s == "fire" {
        // Sturdy below or a flammable neighbour; the
        // facts carry only below/attached solid, so a
        // solid attached cell is the coarse neighbour
        // form (flammable identity owed to server).
        return f.below_solid || f.attached_face_solid;
    }
    match placement_support(block_name) {
        PlacementSupport::None => true,
        // GrowingPlant self-stack: twisting vines and
        // kelp survive on themselves, not only on a
        // sturdy block below (the below name is the
        // one fact the gate already receives).
        // Scaffolding stacks on itself the same way
        // (Velors distance from the block below);
        // its velorstal bridge form needs a neighbour
        // fact this signature does not carry.
        // Kelp/seagrass never root on magma
        // (cannot_support_kelp/seagrass), however
        // solid the registry calls it; Bedrock
        // `magma` canonicalises to magma_block.
        PlacementSupport::SolidBelow => (f.below_solid
            || (matches!(s, "twisting_vines" | "kelp"
                            | "scaffolding")
                && below_s == s))
            && !(matches!(s, "kelp" | "seagrass"
                              | "tall_seagrass")
                 && below_s == "magma_block"),
        PlacementSupport::SolidAbove => f.above_solid,
        PlacementSupport::SoilBelow => soil_supports(block_name, below),
        PlacementSupport::AttachedFace => {
            let s = short_name(block_name);
            // Ladder / tripwire hook / wall items / cocoa
            // need a side face; lever and button also mount
            // on floor and ceiling, as do the multiface
            // blocks (glow lichen, sculk vein, resin clump),
            // amethyst stages, the face-attached rods and
            // the bell (floor/ceiling/wall attachments).
            // Pointed dripstone mounts only on a top or
            // bottom face, heads/skulls on top or a side
            // (never a ceiling).
            if s == "lever" || s.ends_with("_button")
                || matches!(s, "glow_lichen" | "sculk_vein"
                            | "resin_clump" | "amethyst_cluster"
                            | "small_amethyst_bud"
                            | "medium_amethyst_bud"
                            | "large_amethyst_bud" | "end_rod"
                            | "lightning_rod" | "bell"
                            | "frame" | "glow_frame") {
                f.attached_face_solid
            } else if s == "pointed_dripstone" {
                f.attached_face_solid && matches!(face, 0 | 1)
            } else if s.ends_with("_head")
                || s.ends_with("_skull") {
                f.attached_face_solid && (1..=5).contains(&face)
            } else {
                f.attached_face_solid && (2..=5).contains(&face)
            }
        }
    }
}

/// Sugar cane / cactus extra rules: cane needs water (or frosted ice)
/// beside the soil unless stacked on cane; cactus breaks with a solid
/// block (or lava) velorstally adjacent.
pub fn sugar_cane_survives(below: &str, water_adjacent_to_soil: bool) -> bool {
    canonical_short(short_name(below)) == "sugar_cane"
        || (soil_supports("sugar_cane", below) && water_adjacent_to_soil)
}
pub fn cactus_survives(below: &str, solid_adjacent: bool) -> bool {
    soil_supports("cactus", below) && !solid_adjacent
}


// --- Breaking (Velors block_breaking.rs / player_destroy.rs) --------------

/// Tool durability lost mining one block (Velors mine_block_with_held):
/// tool-component items wear damage_per_block (1, swords 2) on any
/// non-instant block; shears wear on everything except fire. Creative
/// and hand/wrong-item mining wear nothing. (server.rs today damages
/// the held item 1 for ANY held item in survival — hook note.)
pub fn mining_tool_wear(held: Option<&str>, block_name: &str,
                        hardness: f32, creative: bool) -> i32 {
    // Instant (hardness 0) and unbreakable (hardness < 0) blocks
    // wear nothing, shears included; only tool-component items
    // wear at all, so trident/mace (weapon component only, wear
    // on hit via `weapon_hit_wear`) and bogus `*_pickaxe` names
    // mine for free, as in vanilla. The wear amount itself is
    // Velors's `Items::mining_damage` over the Bedrock tool
    // component (`damage_per_block`: swords 2, other tools 1).
    if creative || hardness <= 0.0 { return 0; }
    let Some(held) = held else { return 0; };
    let Some(def) = tool_def(held) else { return 0; };
    match def.kind {
        ToolKind::Other => return 0,
        ToolKind::Shears => {
            let b = short_name(block_name);
            if b == "fire" || b == "soul_fire" { return 0; }
        }
        _ => {}
    }
    // Live catalog first: bare stack, Velors reads the
    // prototype `tool_damage_per_block` (sword 2, other tools
    // and shears 1, projected in `velors_item_definition`).
    // Catalog miss falls back to the injected Bedrock tool
    // component over an empty catalog (unchanged behaviour).
    let full = format!("minecraft:{}", short_name(held));
    // Non-blocking catalog read (see `item_catalog_if_built`);
    // unbuilt falls through to the injected-component read
    // below with the same damage_per_block.
    if let Some(catalog) =
        item_catalog_if_built().filter(|c| c.get(&full).is_some())
    {
        let stack = velors_items::items::ItemStack::new(&full, 1);
        return catalog.mining_damage(&stack)
            .map_or(0, |wear| wear as i32);
    }
    let damage_per_block = match def.kind {
        ToolKind::Sword => 2,
        _ => 1,
    };
    let mut stack = velors_items::items::ItemStack::new(&full, 1);
    stack.data_mut().set_other(
        "minecraft:tool",
        Some(velors_core::nbt::Tag::compound([
            ("damage_per_block",
             velors_core::nbt::Tag::Int(damage_per_block)),
            ("default_mining_speed",
             velors_core::nbt::Tag::Float(
                 (def.mining_speed as f32).to_bits())),
            ("rules", velors_core::nbt::Tag::List(Vec::new())),
        ])));
    velors_items::items::Items::empty()
        .mining_damage(&stack).map_or(0, |wear| wear as i32)
}

/// Outcome of a player break (Velors player_destroy_block_removal):
/// harvest (loot) only in survival with the correct tool when the
/// block requires one; creative breaks everything except unbreakable
/// in survival/adventure/spectator. Gamemodes: 0 survival, 1 creative,
/// 2 adventure, 3 spectator (Bedrock).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BreakOutcome {
    pub can_break: bool,
    pub instant: bool,
    pub harvest: bool,
    pub tool_wear: i32,
}
pub fn break_outcome(gamemode: i32, hardness: f32, requires_tool: bool,
                     correct_tool: bool, adventure_can_break: bool,
                     held: Option<&str>, block_name: &str)
    -> BreakOutcome
{
    let creative = gamemode == 1;
    let can_break = match gamemode {
        1 => true,
        0 => hardness >= 0.0,
        2 => hardness >= 0.0 && adventure_can_break,
        _ => false,
    };
    BreakOutcome {
        can_break,
        instant: creative || hardness == 0.0,
        harvest: can_break && !creative
            && (!requires_tool || correct_tool),
        tool_wear: if can_break {
            mining_tool_wear(held, block_name, hardness, creative)
        } else { 0 },
    }
}

/// Crack overlay stage 0..9 from destroy progress; None clears it
/// (Velors destroy_block_progress: outside 0..10 clears the breaker).
pub fn destroy_crack_stage(progress: f32) -> Option<i32> {
    if progress <= 0.0 { return None; }
    Some(((progress * 10.0).floor() as i32).clamp(0, 9))
}

/// Dig feedback level-event id (Velors destroy_progress_event):
/// 2020 (hit sound + crack) every 4th tick since dig start, else
/// 2019 (crack only).
pub fn destroy_progress_event_id(ticks_since_start: u32) -> i32 {
    if ticks_since_start % 4 == 0 { 2020 } else { 2019 }
}

/// playerWillDestroy side effects to run BEFORE removal (Velors
/// player_destroy.rs). Flags the coordinator executes in server.rs.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct WillDestroyEffects {
    /// Mining guarded gold angers nearby piglins.
    pub anger_piglins: bool,
    /// Tripwire broken with shears: disarm first, hook does not trip.
    pub disarm_tripwire: bool,
    /// Decorated pot: first break cracks it instead of removing.
    pub crack_pot: bool,
    /// Creative break still drops shulker box / filled beehive with
    /// contents (subject to doTileDrops).
    pub creative_content_drop: bool,
}
pub fn will_destroy_effects(block_name: &str, held: Option<&str>,
                            creative: bool, pot_already_cracked: bool,
                            hive_filled: bool) -> WillDestroyEffects {
    let s = canonical_short(short_name(block_name));
    WillDestroyEffects {
        anger_piglins: matches!(s, "gold_block" | "raw_gold_block"
            | "gilded_blackstone" | "gold_ore" | "deepslate_gold_ore"
            | "nether_gold_ore"),
        disarm_tripwire: s == "tripwire"
            && held.is_some_and(|h| item_can_perform(h, "shears_disarm")),
        crack_pot: s == "decorated_pot" && !pot_already_cracked,
        creative_content_drop: creative
            && (s.ends_with("_shulker_box") || s == "shulker_box"
                || ((s == "beehive" || s == "bee_nest") && hive_filled)),
    }
}

/// Blocks that never break in survival (hardness -1 family), for
/// callers without a hardness table at hand. Grounded in the
/// hardness column of data/block_registry.txt: every registry
/// block at hardness index 0 (-1.0) except air is listed,
/// including the Bedrock spellings invisible_bedrock and
/// light_block_0..15 (bare `light_block` is the Java name).
pub fn block_unbreakable(block_name: &str) -> bool {
    let s = canonical_short(short_name(block_name));
    matches!(s,
        "bedrock" | "invisible_bedrock" | "barrier" | "end_portal"
        | "end_portal_frame" | "end_gateway" | "command_block"
        | "chain_command_block" | "repeating_command_block"
        | "structure_block" | "jigsaw" | "light_block"
        | "moving_block" | "client_request_placeholder_block"
        | "nether_portal")
        || s.starts_with("light_block_")
    // reinforced_deepslate is NOT here: hardness 55, it mines
    // slowly and drops nothing, but it does break.
    // structure_void is NOT here either: Bedrock registry
    // hardness is 0.0 (instant-break), unlike Java's -1.
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_071_velors {
    use super::*;
    #[test]
    fn mining_matches_velors_vectors() {
        // Direct Velors mining calls (no local wrapper type):
        // stone 1.5, fist 150t, pickaxe tiers below.
        use velors_items::mining::{destroy_speed, DestroySpeedModifiers};
        let ground = DestroySpeedModifiers::default();
        assert_eq!(break_ticks(1.5, false, destroy_speed(1.0, &ground)),
                   Some(150));
        for (speed, expected) in [(2.0,23),(4.0,12),(6.0,8),(8.0,6),
                                  (9.0,5),(12.0,4)] {
            assert_eq!(break_ticks(1.5, true, destroy_speed(speed, &ground)),
                       Some(expected), "speed {speed}");
        }
        // Efficiency V on diamond pick: stone in 2 ticks; fist gains 0.
        let eff = DestroySpeedModifiers { mining_efficiency: 26.0,
                                          ..ground };
        assert_eq!(destroy_speed(1.0, &eff), 1.0);
        assert_eq!(break_ticks(1.5, true, destroy_speed(8.0, &eff)),
                   Some(2));
        // Underwater (0.2) + airborne (/5) = 25x slower; bedrock
        // never; hardness 0 instant.
        let swim = DestroySpeedModifiers {
            submerged_mining_speed: Some(0.2), on_ground: false,
            ..ground };
        assert_eq!(destroy_speed(8.0, &swim), 8.0 * 0.2 / 5.0);
        assert_eq!(break_ticks(-1.0, true, 100.0), None);
        assert_eq!(break_ticks(0.0, true, 0.2), Some(1));
        // dig_speed mining multiplier over the same direct call:
        // haste I x1.2, fatigue I x0.3, airborne /5, underwater
        // without Aqua Affinity x0.2 (with it, no penalty).
        let ctx = MiningContext { haste: 1, ..Default::default() };
        assert!((dig_speed(6.0, true, &ctx) - 7.2).abs() < 1e-5);
        let ctx = MiningContext { mining_fatigue: 1,
                                  ..Default::default() };
        assert!((dig_speed(6.0, true, &ctx) - 1.8).abs() < 1e-5);
        let ctx = MiningContext { airborne: true,
                                  ..Default::default() };
        assert!((dig_speed(6.0, true, &ctx) - 1.2).abs() < 1e-5);
        let ctx = MiningContext { underwater: true,
                                  ..Default::default() };
        assert!((dig_speed(6.0, true, &ctx) - 1.2).abs() < 1e-5);
        let ctx = MiningContext { underwater: true,
                                  aqua_affinity: true,
                                  ..Default::default() };
        assert!((dig_speed(6.0, true, &ctx) - 6.0).abs() < 1e-5);
    }
    #[test]
    fn bundle_and_registry_max_stack() {
        // Cooldown state is player-owned BedrockCooldowns now
        // (adapter tests cover it); only the duration table here.
        assert_eq!(use_cooldown_ticks("minecraft:ender_pearl"), 20);

        let st = |name: &str, count: i32| {
            crate::packets::ItemStack::new(name, count, 0)
        };
        let mut b = BundleContents::new();
        assert_eq!(b.try_insert(&st("minecraft:stone", 64)), 64);
        assert!(b.is_full());
        assert_eq!(b.try_insert(&st("minecraft:dirt", 1)), 0);
        let taken = b.remove_one().unwrap();
        assert_eq!((taken.name.as_str(), taken.count),
                   ("minecraft:stone", 64));
        // 16-stack items weigh 4x; merge moves to front.
        assert_eq!(b.try_insert(&st("minecraft:egg", 8)), 8); // half
        assert_eq!(b.try_insert(&st("minecraft:stone", 10)), 10);
        assert_eq!(b.items[0].name, "minecraft:stone");
        assert_eq!(b.try_insert(&st("minecraft:egg", 8)), 5); // 22/4
        assert_eq!(b.items[0].name, "minecraft:egg");
        assert_eq!(b.items[0].count, 13); // merged 8 + 5, front
        assert_eq!(b.try_insert(&st("minecraft:dirt", 1)), 1); // 62/64
        // Identity: merging keeps the existing stack's stack_id
        // and NBT, remove_one hands that exact stack back; a
        // different NBT does not merge.
        let mut named = st("minecraft:stone", 60);
        named.stack_id = 111;
        named.nbt = Some(vec![1, 2, 3]);
        let mut b = BundleContents::new();
        assert_eq!(b.try_insert(&named), 60);
        assert_eq!(b.try_insert(&st("minecraft:dirt", 1)), 1);
        let mut more = st("minecraft:stone", 10);
        more.stack_id = 222;
        more.nbt = Some(vec![1, 2, 3]);
        // Room is 3 (61/64 used): merged total 63, under the 64
        // limit, so one chunk of 63 lands at the front.
        assert_eq!(b.try_insert(&more), 3);
        assert_eq!(b.items[0].name, "minecraft:stone");
        assert_eq!(b.items[0].count, 63);
        assert_eq!(b.items[0].stack_id, 111);
        assert_eq!(b.items[0].nbt, Some(vec![1, 2, 3]));
        let taken = b.remove_one().unwrap();
        assert_eq!(taken.stack_id, 111);
        assert_eq!(taken.nbt, Some(vec![1, 2, 3]));
        let mut other = st("minecraft:dirt", 5);
        other.nbt = Some(vec![9]);
        assert_eq!(b.try_insert(&other), 5);
        assert_eq!(b.items.len(), 2); // dirt + dirt-with-NBT, unmerged
        // Bundles nest only empty: non-empty offered is rejected,
        // empty weighs 1/16 and lands as single stacks.
        let mut inner = BundleContents::new();
        assert_eq!(inner.try_insert(&st("minecraft:stone", 32)), 32);
        let mut filled = st("minecraft:bundle", 1);
        inner.store_into(&mut filled);
        let mut b = BundleContents::new();
        assert_eq!(b.try_insert(&filled), 0);
        assert!(b.items.is_empty());
        assert_eq!(b.try_insert(&st("minecraft:bundle", 3)), 3);
        assert_eq!(b.items.len(), 3);
        assert!(b.items.iter().all(|s| s.count == 1));
        assert_eq!(b.weight_fraction(), 3.0 / 16.0);
        // take_from/store_into round-trip, selection included;
        // empty stores back as canonical None.
        let mut host = st("minecraft:red_bundle", 1);
        let mut contents = BundleContents::take_from(&host);
        assert!(contents.items.is_empty());
        assert_eq!(contents.selected, -1);
        assert_eq!(contents.try_insert(&st("minecraft:egg", 8)), 8);
        assert_eq!(contents.try_insert(&st("minecraft:stone", 10)), 10);
        contents.selected = 1;
        contents.store_into(&mut host);
        let back = BundleContents::take_from(&host);
        assert_eq!(back, contents);
        assert_eq!(back.selected, 1);
        BundleContents::new().store_into(&mut host);
        assert!(host.bundle.is_none());
        // A nested non-empty bundle already inside (creative /
        // pre-existing data) weighs contents + 1/16: 32/64 + 1/16.
        let b = BundleContents { items: vec![filled], selected: -1 };
        assert_eq!(b.weight_fraction(), 0.5625);
        assert_eq!(b.room_for("minecraft:stone"), 28);
        assert_eq!(vanilla_max_stack("minecraft:ender_pearl"), 16);
        assert_eq!(vanilla_max_stack("minecraft:diamond_sword"), 1);
        assert_eq!(vanilla_max_stack("minecraft:stone"), 64);
        // Registry single source: soups/bundles/horn/spyglass = 1,
        // written_book = 16 (the old hand table had it at 1).
        for one in ["minecraft:beetroot_soup", "minecraft:mushroom_stew",
                    "minecraft:rabbit_stew", "minecraft:suspicious_stew",
                    "minecraft:bundle", "minecraft:red_bundle",
                    "minecraft:goat_horn", "minecraft:spyglass",
                    "minecraft:writable_book"] {
            assert_eq!(vanilla_max_stack(one), 1, "{one}");
        }
        assert_eq!(vanilla_max_stack("minecraft:written_book"), 16);
        assert_eq!(vanilla_max_stack("written_book"), 16);
        // Delegates to registry::max_stack_size: legacy sign/banner
        // block-item forms the S| table omits stack to 16, not 64
        // (the raw-table lookup here once disagreed).
        for sixteen in ["minecraft:standing_sign", "standing_sign",
                        "minecraft:wall_sign",
                        "minecraft:acacia_wall_sign",
                        "minecraft:standing_banner",
                        "minecraft:wall_banner", "wall_banner"] {
            assert_eq!(vanilla_max_stack(sixteen), 16, "{sixteen}");
        }
        assert_eq!(vanilla_max_stack("minecraft:does_not_exist"), 64);
        assert_eq!(ominous_bottle_effect(2, true).0, "trial_omen");
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests {
    use super::*;
    use crate::registry::registry;

    #[test]
    fn items_food_table_complete() {
        // Every gameplay-classified food has a def, and vice versa.
        for name in ["apple","baked_potato","beef","beetroot","beetroot_soup",
            "bread","carrot","chorus_fruit","cooked_beef","cooked_chicken",
            "cooked_cod","cooked_mutton","cooked_porkchop","cooked_rabbit",
            "cooked_salmon","cookie","dried_kelp","enchanted_golden_apple",
            "glow_berries","golden_apple","golden_carrot","honey_bottle",
            "melon_slice","mushroom_stew","mutton","poisonous_potato",
            "porkchop","potato","pufferfish","pumpkin_pie","rabbit",
            "rabbit_stew","rotten_flesh","salmon","spider_eye",
            "suspicious_stew","sweet_berries","tropical_fish","chicken",
            "cod","milk_bucket"] {
            let full = format!("minecraft:{}", name);
            assert!(food_def(&full).is_some(), "missing food {}", name);
            assert!(registry().item_by_name.contains_key(&full), "unregistered {}", name);
        }
        let kelp = food_def("minecraft:dried_kelp").unwrap();
        assert_eq!(kelp.eat_ticks, 16);
        let stew = food_def("minecraft:rabbit_stew").unwrap();
        assert_eq!(stew.returns, Some("minecraft:bowl"));
        assert_eq!(apply_food(18.0, 0.0, &stew), (20.0, 12.0));
        assert!(!can_eat("minecraft:bread", 20.0, 0));
        assert!(can_eat("minecraft:golden_apple", 20.0, 0));
        let milk = food_def("minecraft:milk_bucket").unwrap();
        assert!(milk.clears_all_effects);
        // BH food/compost audit fixes.
        assert_eq!(food_def("minecraft:honey_bottle").unwrap().eat_ticks, 40);
        assert!(can_eat("minecraft:suspicious_stew", 20.0, 0));
        assert_eq!(food_def("minecraft:sweet_berries").unwrap().saturation, 1.2);
        for (item, chance) in [
            ("mangrove_propagule", 0.30),
            ("pitcher_pod", 0.30), ("torchflower_seeds", 0.30),
            ("small_dripleaf_block", 0.30), ("oak_leaves", 0.30),
            ("oak_sapling", 0.30), ("glow_lichen", 0.50),
            // Vanilla 50%: grass_block and azalea_leaves (the
            // latter despite the generic 30% `_leaves` rule).
            ("grass_block", 0.50), ("azalea_leaves", 0.50),
            ("flowering_azalea_leaves", 0.50), ("brown_mushroom", 0.65),
            ("red_mushroom", 0.65), ("crimson_fungus", 0.65),
            ("warped_roots", 0.65), ("dandelion", 0.65),
            ("sunflower", 0.65), ("wither_rose", 0.65),
            ("torchflower", 0.85), ("pitcher_plant", 0.85),
            ("pumpkin_pie", 1.0),
        ] {
            assert_eq!(compost_chance(&format!("minecraft:{item}")),
                Some(chance), "{item}");
        }
        for item in ["mushroom_stew", "poisonous_potato", "bamboo",
            "dead_bush", "chorus_fruit", "golden_carrot", "beef"] {
            assert_eq!(compost_chance(&format!("minecraft:{item}")),
                None, "{item}");
        }
    }

    #[test]
    fn items_potion_table_and_brewing() {
        assert!(POTIONS.len() >= 44);
        let swift = potion_def("swiftness").unwrap();
        assert_eq!(swift.duration_ticks, 3600);
        assert_eq!(potion_duration_ticks(&swift, PotionForm::Lingering), 900);
        assert_eq!(potion_duration_ticks(&swift, PotionForm::TippedArrow), 450);
        assert_eq!(brew_modifier("swiftness", "minecraft:redstone"), Some("long_swiftness"));
        // Extended/enhanced are mutually exclusive (072-wave2-A):
        // glowstone on a long potion does nothing; strong comes
        // from the base potion.
        assert_eq!(brew_modifier("long_swiftness", "minecraft:glowstone_dust"), None);
        assert_eq!(brew_modifier("swiftness", "minecraft:glowstone_dust"), Some("strong_swiftness"));
        assert_eq!(brew_modifier("night_vision", "minecraft:fermented_spider_eye"), Some("invisibility"));
        assert_eq!(brew_form_change(PotionForm::Drink, "minecraft:gunpowder"), Some(PotionForm::Splash));
        assert_eq!(brew_form_change(PotionForm::Drink, "minecraft:dragon_breath"), None);
        assert!((splash_factor(0.0) - 1.0).abs() < 1e-9);
        assert_eq!(splash_factor(4.0), 0.0);
        assert!(potion_secondary_effect("turtle_master").is_some());
    }

    #[test]
    fn items_hard_vanilla_rules() {
        assert_eq!(shield_disable_ticks("minecraft:iron_axe"), 100);
        assert_eq!(shield_disable_ticks("minecraft:iron_sword"), 0);
        assert!(loyalty_return_ticks(3, 10.0) > 0);
        assert_eq!(loyalty_return_ticks(0, 10.0), -1);
        assert!((sweeping_damage(7.0, 3) - 6.25).abs() < 1e-9);
    }

    #[test]
    fn items_buckets_tools_weapons() {
        assert_eq!(bucket_fill("minecraft:water"), Some("minecraft:water_bucket"));
        assert_eq!(bucket_fill("minecraft:cow"), Some("minecraft:milk_bucket"));
        assert_eq!(bucket_empty("minecraft:cod_bucket"),
            Some((Some("minecraft:water"), Some("cod"))));
        assert_eq!(bucket_empty("minecraft:milk_bucket"), None);
        let pick = tool_def("minecraft:diamond_pickaxe").unwrap();
        assert_eq!((pick.harvest_level, pick.mining_speed), (3, 8.0));
        assert_eq!(tool_def("minecraft:golden_pickaxe").unwrap().harvest_level, 0);
        assert_eq!(tool_def("minecraft:trident").unwrap().melee_damage, 9.0);
        assert_eq!(mace_fall_bonus(1.0), 0.0);
        assert_eq!(mace_fall_bonus(3.0), 12.0);
        assert_eq!(mace_fall_bonus(10.0), 12.0 + 10.0 + 2.0);
        assert_eq!(bow_power(2), 0.0);
        assert!((bow_power(20) - 1.0).abs() < 1e-9);
        assert_eq!(crossbow_charge_ticks(0), 25);
        assert_eq!(crossbow_charge_ticks(3), 10);
    }

    #[test]
    fn items_block_interact_and_redstone() {
        assert_eq!(block_interact("minecraft:oak_door"), BlockInteract::ToggleOpen);
        assert!(hand_toggleable("minecraft:oak_door"));
        assert!(!hand_toggleable("minecraft:iron_door"));
        assert_eq!(block_interact("minecraft:bed"), BlockInteract::Bed);
        assert_eq!(block_interact("minecraft:lever"), BlockInteract::Redstone);
        assert_eq!(block_interact("minecraft:chest"), BlockInteract::Container);
        assert_eq!(bed_use(1, true, false, false), BedUse::Explode);
        assert_eq!(bed_use(0, false, false, false), BedUse::SetRespawnOnly);
        assert_eq!(bed_use(0, true, false, false), BedUse::Sleep);
        assert_eq!(wire_signal(15, 20), 0);
        assert_eq!(repeater_delay_ticks(4), 8);
        assert_eq!(comparator_output(10, 3, true), 7);
        assert_eq!(comparator_output(10, 12, false), 0);
        assert_eq!(daylight_signal(6000, false), 15);
        assert_eq!(daylight_signal(18000, false), 0);
        assert_eq!(weighted_plate_signal("minecraft:light_weighted_pressure_plate", 15), 15);
    }

    #[test]
    fn items_item_on_block() {
        assert_eq!(item_on_block("minecraft:iron_hoe", "minecraft:grass_block"), ItemOnBlock::Till);
        assert_eq!(item_on_block("minecraft:iron_shovel", "minecraft:grass_block"), ItemOnBlock::Path);
        assert_eq!(item_on_block("minecraft:iron_shovel", "minecraft:campfire"), ItemOnBlock::DouseCampfire);
        assert_eq!(item_on_block("minecraft:iron_shovel", "minecraft:soul_campfire"), ItemOnBlock::DouseCampfire);
        assert_eq!(item_on_block("minecraft:iron_pickaxe", "minecraft:campfire"), ItemOnBlock::None);
        // path_result is the Path gate: coarse/rooted dirt path too.
        assert_eq!(item_on_block("minecraft:iron_shovel", "minecraft:coarse_dirt"), ItemOnBlock::Path);
        assert_eq!(item_on_block("minecraft:iron_shovel", "minecraft:rooted_dirt"), ItemOnBlock::Path);
        assert_eq!(path_result("minecraft:coarse_dirt"), Some("minecraft:dirt_path"));
        // Till gate is `till_result(..).is_some()` (server arm sets
        // `till_result(clicked)`): coarse/rooted till to dirt first
        // (vanilla two-step), dirt/dirt_path straight to farmland,
        // and non-tillable blocks never classify as Till.
        assert_eq!(till_result("minecraft:coarse_dirt"), Some("minecraft:dirt"));
        assert_eq!(till_result("minecraft:rooted_dirt"), Some("minecraft:dirt"));
        assert_eq!(item_on_block("minecraft:iron_hoe", "minecraft:coarse_dirt"), ItemOnBlock::Till);
        assert_eq!(item_on_block("minecraft:iron_hoe", "minecraft:rooted_dirt"), ItemOnBlock::Till);
        assert_eq!(till_result("minecraft:dirt"), Some("minecraft:farmland"));
        assert_eq!(item_on_block("minecraft:iron_hoe", "minecraft:dirt"), ItemOnBlock::Till);
        assert_eq!(till_result("minecraft:dirt_path"), Some("minecraft:farmland"));
        assert_eq!(item_on_block("minecraft:iron_hoe", "minecraft:dirt_path"), ItemOnBlock::Till);
        assert_eq!(till_result("minecraft:stone"), None);
        assert_ne!(item_on_block("minecraft:iron_hoe", "minecraft:stone"), ItemOnBlock::Till);
        assert_eq!(item_on_block("minecraft:iron_axe", "minecraft:stripped_oak_log"), ItemOnBlock::None);
        assert_eq!(item_on_block("minecraft:iron_axe", "minecraft:oak_log"), ItemOnBlock::StripLog);
        assert_eq!(stripped_variant("minecraft:oak_log").as_deref(), Some("minecraft:stripped_oak_log"));
        assert_eq!(item_on_block("minecraft:bone_meal", "minecraft:wheat"), ItemOnBlock::BoneMeal);
        // Velors item-abilities gate in item_on_block: shears /
        // firestarter / brush classify via vanilla_can_perform,
        // and non-ability items never reach those variants.
        assert_eq!(item_on_block("minecraft:shears", "minecraft:pumpkin"), ItemOnBlock::ShearsUse);
        assert_eq!(item_on_block("minecraft:brush", "minecraft:suspicious_sand"), ItemOnBlock::BrushUse);
        assert_eq!(item_on_block("minecraft:fire_charge", "minecraft:stone"), ItemOnBlock::FireCharge);
        assert_eq!(item_on_block("minecraft:flint_and_steel", "minecraft:stone"), ItemOnBlock::FlintSteel);
        assert_eq!(item_on_block("minecraft:stick", "minecraft:pumpkin"), ItemOnBlock::None);
        assert_eq!(item_on_block("minecraft:iron_sword", "minecraft:stone"), ItemOnBlock::None);
        assert!(bone_meal_works("minecraft:oak_sapling"));
        assert_eq!(item_air_use("minecraft:goat_horn"), ItemOnBlock::GoatHorn);
        // 0.6.1: bare oak names + copper hand-toggle + aux map.
        assert_eq!(block_interact("minecraft:trapdoor"), BlockInteract::ToggleOpen);
        assert_eq!(block_interact("minecraft:fence_gate"), BlockInteract::ToggleOpen);
        assert!(hand_toggleable("minecraft:copper_door"));
        assert!(hand_toggleable("minecraft:exposed_copper_trapdoor"));
        assert!(!hand_toggleable("minecraft:iron_trapdoor"));
        assert_eq!(potion_kind_from_aux(14), Some("swiftness"));
        assert_eq!(potion_aux_from_kind("strong_slowness"), Some(42));
        assert_eq!(potion_aux_from_kind("awkward"), Some(4));
        for (aux, kind) in POTION_AUX {
            assert_eq!(potion_kind_from_aux(*aux), Some(*kind));
            assert!(potion_def(kind).is_some(), "no def {}", kind);
        }
        assert_eq!(scraped_variant("minecraft:waxed_oxidized_copper")
            .as_deref(), Some("minecraft:oxidized_copper"));
        assert_eq!(scraped_variant("minecraft:weathered_cut_copper")
            .as_deref(), Some("minecraft:exposed_cut_copper"));
        assert_eq!(scraped_variant("minecraft:copper_block"), None);
        assert_eq!(compost_chance("minecraft:cake"), Some(1.0));
        assert_eq!(compost_chance("minecraft:stone"), None);
        assert_eq!(dye_color_index("minecraft:red_dye"), Some(14));
        assert_eq!(item_air_use("minecraft:blue_bundle"), ItemOnBlock::BundleUse);
        let (pts, tough) = armor_set_points(&["minecraft:diamond_helmet",
            "minecraft:diamond_chestplate", "minecraft:diamond_leggings",
            "minecraft:diamond_boots"]);
        assert_eq!(pts, 20);
        assert_eq!(tough, 8.0);
    }

    #[test]
    fn items_worker3_mechanics() {
        // Absorption: golden apple I=4, enchanted IV=16, no down-stack.
        assert_eq!(grant_absorption(0.0, 0), 4.0);
        assert_eq!(grant_absorption(10.0, 0), 10.0);
        assert_eq!(grant_absorption(0.0, 3), 16.0);
        // Absorption eating is velors_world::living_damage
        // (bedrock_damage_through_absorption, tested there).
        // Suspicious stew + entity use + bundle.
        assert_eq!(suspicious_stew_effect("minecraft:oxeye_daisy")
            .unwrap().effect, "regeneration");
        assert_eq!(item_on_entity("minecraft:name_tag", "minecraft:zombie"),
            ItemOnEntity::NameTag);
        assert_eq!(item_on_entity("minecraft:saddle", "minecraft:horse"),
            ItemOnEntity::Saddle);
        assert_eq!(item_on_entity("minecraft:bucket", "minecraft:cod"),
            ItemOnEntity::BucketCatch);
        assert_eq!(item_on_entity("minecraft:red_dye", "minecraft:sheep"),
            ItemOnEntity::Dye);
        assert_eq!(bundle_fits(0, "minecraft:stone", 64, 100), 64);
        assert_eq!(bundle_fits(32, "minecraft:egg", 16, 100), 8);
        assert_eq!(bundle_fits(1, "minecraft:red_shulker_box", 1, 1), 0);
        assert_eq!(bundle_fits(0, "minecraft:red_shulker_box", 1, 1), 1);
        // Elytra/firework/lingering/crossbow.
        let v = elytra_glide_step((1.0, 0.0, 0.0), (1.0, 0.0, 0.0));
        assert!(v.0 > 0.9 && v.1 < 0.0 && v.1 > -0.1);
        // Dive falls faster than level; climb converts
        // forward speed into height (old abs() lift gave
        // dive and climb the same +0.04).
        let dive = elytra_glide_step(
            (0.5, -0.5, 0.0), (0.6, -0.8, 0.0));
        let climb = elytra_glide_step(
            (1.5, 0.0, 0.0), (0.6, 0.8, 0.0));
        assert!(dive.1 < -0.5, "dive vy {}", dive.1);
        assert!(climb.1 > 0.0, "climb vy {}", climb.1);
        assert!(climb.0 < 1.5, "climb bleeds speed");
        let mut cloud = LingeringCloud::new();
        assert!(cloud.contains(3.0));
        let mut applies = 0;
        for _ in 0..600 { if cloud.tick() { applies += 1; } }
        assert_eq!(applies, 120);
        assert!(!cloud.contains(0.0));
        assert_eq!(crossbow_projectiles(true), 3);
        assert_eq!(piercing_max_hits(4), 5);
        assert!(!arrow_pickupable(true, false, false));
        let (def, ticks) = tipped_arrow_effect(14).unwrap();
        assert_eq!((def.kind, ticks), ("swiftness", 450));
    }

    #[test]
    fn items_worker3_redstone_piston_dispenser() {
        use std::collections::{HashMap, HashSet};
        // Wire line x=0..20, source 15 at x=-1: decay 1/wire.
        let wires: HashSet<BlockPos> =
            (0..20).map(|x| BlockPos::new(x, 64, 0)).collect();
        let power = propagate_wire(&[(BlockPos::new(-1, 64, 0), 15)], &wires);
        assert_eq!(power[&BlockPos::new(0, 64, 0)], 15);
        assert_eq!(power[&BlockPos::new(14, 64, 0)], 1);
        assert!(!power.contains_key(&BlockPos::new(15, 64, 0)));
        // Second weaker source does not override stronger path.
        let power = propagate_wire(
            &[(BlockPos::new(-1, 64, 0), 15),
              (BlockPos::new(20, 64, 0), 15)], &wires);
        assert_eq!(power[&BlockPos::new(19, 64, 0)], 15);
        // Piston: 12 ok, 13 fails, obsidian fails, torch destroyed.
        let world = |n: i32, name: &'static str| {
            let map: HashMap<BlockPos, String> = (1..=n)
                .map(|x| (BlockPos::new(x, 64, 0), name.to_string()))
                .collect();
            move |p: BlockPos| map.get(&p).cloned()
        };
        let m = piston_push(BlockPos::new(0, 64, 0), BlockPos::new(1, 0, 0),
            &world(12, "minecraft:stone")).unwrap();
        assert_eq!(m.moved.len(), 12);
        assert!(piston_push(BlockPos::new(0, 64, 0), BlockPos::new(1, 0, 0),
            &world(13, "minecraft:stone")).is_none());
        assert!(piston_push(BlockPos::new(0, 64, 0), BlockPos::new(1, 0, 0),
            &world(1, "minecraft:obsidian")).is_none());
        let m = piston_push(BlockPos::new(0, 64, 0), BlockPos::new(1, 0, 0),
            &world(1, "minecraft:torch")).unwrap();
        assert_eq!(m.destroyed.len(), 1);
        assert!(!piston_pullable("minecraft:white_glazed_terracotta"));
        assert!(piston_pullable("minecraft:stone"));
        // Dispenser classification.
        assert_eq!(dispenser_action("minecraft:arrow"),
            DispenserAction::ShootArrow);
        assert_eq!(dispenser_action("minecraft:water_bucket"),
            DispenserAction::PlaceFluid);
        assert_eq!(dispenser_action("minecraft:bucket"),
            DispenserAction::ScoopFluid);
        assert_eq!(dispenser_action("minecraft:bone_meal"),
            DispenserAction::Bonemeal);
        assert_eq!(dispenser_action("minecraft:zombie_spawn_egg"),
            DispenserAction::SpawnMob);
        assert_eq!(dispenser_action("minecraft:diamond_chestplate"),
            DispenserAction::EquipArmor);
        assert_eq!(dispenser_action("minecraft:stone"),
            DispenserAction::DropItem);
        assert!(can_glide_using("minecraft:elytra", "chest"));
        assert!(!can_glide_using("minecraft:elytra", "mainhand"));
        assert_eq!(bundle_next_selection(0, 3, -1.0), 1);
        assert_eq!(bundle_next_selection(0, 3, 1.0), 2);
        assert_eq!(bundle_next_selection(0, 0, 1.0), -1);
        assert_eq!(target_signal(1.0), 15);
        assert_eq!(target_signal(0.0), 0);
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_070 {
    use super::*;

    #[test]
    fn mining_enchants_and_context() {
        let ctx = MiningContext { efficiency: 5, ..Default::default() };
        // Diamond pick 8 + efficiency V (26) = 34.
        assert_eq!(dig_speed(8.0, true, &ctx), 34.0);
        // Wrong tool: no efficiency bonus.
        assert_eq!(dig_speed(1.0, false, &ctx), 1.0);
        let ctx = MiningContext { haste: 2, underwater: true,
                                  ..Default::default() };
        // Velors mining is f32 (Java float), hence 1e-6 not 1e-9.
        assert!((dig_speed(8.0, true, &ctx) - 8.0 * 1.4 / 5.0).abs()
            < 1e-6);
        let ctx = MiningContext { underwater: true,
                                  aqua_affinity: true,
                                  airborne: true,
                                  ..Default::default() };
        assert_eq!(dig_speed(10.0, true, &ctx), 2.0);
        let ctx = MiningContext { mining_fatigue: 1,
                                  ..Default::default() };
        assert!((dig_speed(10.0, true, &ctx) - 3.0).abs() < 1e-6);
        // Obsidian (50) with diamond pick: 50*1.5/8 = 9.375s.
        assert!((break_time_seconds(50.0, 8.0, true) - 9.375).abs()
            < 1e-6);
        assert_eq!(break_time_seconds(0.0, 1.0, false), 0.0);
    }

    #[test]
    fn silk_fortune_and_ore_xp() {
        assert_eq!(silk_touch_drop("minecraft:glass").as_deref(),
                   Some("minecraft:glass"));
        assert_eq!(silk_touch_drop("minecraft:stone").as_deref(),
                   Some("minecraft:stone"));
        assert_eq!(silk_touch_drop("minecraft:dirt"), None);
        assert_eq!(fortune_multiplier(3, 0.1), 4);
        assert_eq!(fortune_multiplier(3, 0.9), 1);
        assert_eq!(fortune_multiplier(1, 0.2), 2);
        let d = block_drops_enchanted("minecraft:diamond_ore", 0,
                                      false, 3, 0.1).unwrap();
        assert_eq!(d, vec![("minecraft:diamond".to_string(), 4)]);
        let d = block_drops_enchanted("minecraft:diamond_ore", 0,
                                      true, 3, 0.1).unwrap();
        assert_eq!(d, vec![("minecraft:diamond_ore".to_string(), 1)]);
        let d = block_drops_enchanted("minecraft:glass", 0,
                                      false, 0, 0.5).unwrap();
        assert!(d.is_empty());
        let d = block_drops_enchanted("minecraft:wheat", 7,
                                      false, 0, 0.0).unwrap();
        assert_eq!(d[0], ("minecraft:wheat".to_string(), 1));
        let d = block_drops_enchanted("minecraft:wheat", 3,
                                      false, 0, 0.0).unwrap();
        assert_eq!(d, vec![("minecraft:wheat_seeds".to_string(), 1)]);
        let d = block_drops_enchanted("minecraft:gravel", 0,
                                      false, 3, 0.99).unwrap();
        assert_eq!(d, vec![("minecraft:flint".to_string(), 1)]);
        assert_eq!(ore_xp("minecraft:diamond_ore", true, 0.5), 0);
        assert!((3..=7).contains(
            &ore_xp("minecraft:diamond_ore", false, 0.5)));
        assert_eq!(bucket_fill_source("minecraft:flowing_water", 3),
                   None);
        assert_eq!(bucket_fill_source("minecraft:water", 0),
                   Some("minecraft:water_bucket"));
        assert_eq!(bucket_fill_source("minecraft:water", 8), None);
    }

    #[test]
    fn weapon_details() {
        assert_eq!(punch_knockback(2), 1.2);
        assert_eq!(flame_fire_ticks(true), 100);
        assert_eq!(pick_arrow(Some("minecraft:tipped_arrow"),
                              &[Some("minecraft:arrow")]),
                   Some("minecraft:tipped_arrow"));
        assert_eq!(pick_arrow(None,
                              &[None, Some("minecraft:spectral_arrow")]),
                   Some("minecraft:spectral_arrow"));
        let mut cb = CrossbowLoad::default();
        assert!(!cb.charge("minecraft:arrow", 0, 10));
        assert!(cb.charge("minecraft:arrow", 0, 15));
        assert!(cb.is_loaded());
        assert_eq!(cb.fire().as_deref(), Some("minecraft:arrow"));
        assert_eq!(multishot_yaw_offsets(true).len(), 3);
        assert_eq!(mace_density_bonus(5, 4.0), 10.0);
        assert_eq!(mace_density_bonus(5, 1.0), 0.0);
        assert!((breach_armor_factor(4) - 0.4).abs() < 1e-9);
        assert_eq!(shield_durability_damage(9.7), 10);
        let (item, xp) = fishing_loot(0.5, 0.1, 0, true);
        assert_eq!(item, "minecraft:cod");
        assert!((1..=6).contains(&xp));
        assert!(fishing_wait_ticks(1.0, 3)
            < fishing_wait_ticks(1.0, 0));
    }

    #[test]
    fn armor_stand_equip_pose_drops() {
        let mut stand = ArmorStandState::default();
        let act = stand.interact(Some("minecraft:diamond_helmet"),
                                 false, 1.7);
        assert_eq!(act, ArmorStandAction::Swap(
            ArmorStandSlot::Helmet, None));
        let act = stand.interact(Some("minecraft:iron_helmet"),
                                 false, 1.7);
        assert_eq!(act, ArmorStandAction::Swap(
            ArmorStandSlot::Helmet,
            Some("minecraft:diamond_helmet".to_string())));
        let act = stand.interact(Some("minecraft:diamond_sword"),
                                 false, 1.0);
        assert_eq!(act, ArmorStandAction::Swap(
            ArmorStandSlot::MainHand, None));
        // Empty hand at head height takes the helmet back.
        let act = stand.interact(None, false, 1.7);
        assert_eq!(act, ArmorStandAction::Swap(
            ArmorStandSlot::Helmet,
            Some("minecraft:iron_helmet".to_string())));
        // Sneak cycles pose.
        assert_eq!(stand.interact(None, true, 1.0),
                   ArmorStandAction::CyclePose(1));
        assert_eq!(stand.break_drops().len(), 2); // stand + sword
    }

    #[test]
    fn rails_connect_and_power() {
        assert_eq!(rail_direction_from_neighbors("minecraft:rail",
            [true, true, false, false], [false; 4], 1), 0);
        assert_eq!(rail_direction_from_neighbors("minecraft:rail",
            [false, true, true, false], [false; 4], 0), 7);
        assert_eq!(rail_direction_from_neighbors(
            "minecraft:golden_rail",
            [false, true, true, false], [false; 4], 0), 0);
        assert_eq!(rail_direction_from_neighbors("minecraft:rail",
            [true, false, false, true],
            [true, false, false, false], 0), 4);
    }
}

// ---------------------------------------------------------------------------
// Creative-menu item variants (072-creative)
//
// In Bedrock 1.21.50 several creative entries are ONE item id split by
// aux/meta (potions, tipped arrows, beds, banners, firework stars,
// goat horns, ominous bottles, locator maps, suspicious stew). Sending meta 0 for all
// of them — what the old registry-dump creative list did — renders
// every variant as the first one (water bottle / white bed / plain
// arrow) or with no texture at all. The catalog in inventory.rs
// carries the exact vanilla meta per entry; this table names and
// validates each variant so tests can prove every entry resolves to
// a real, texture-bearing form.
// ---------------------------------------------------------------------------

// Colour aux tables are single-owned by velors-items
// (`BEDROCK_COLOR_AUX_NAMES` white 0..black 15,
// `BEDROCK_BANNER_COLOR_AUX_NAMES` reversed); the local copies
// here and in `src/registry.rs` are deleted.

/// Name of the variant a creative entry's meta selects, or None when
/// the meta is not a real variant of that item (the entry would
/// render wrong / textureless). Items whose creative form is a plain
/// meta-0 stack return Some("plain") only for meta 0; NBT-carrying
/// families (enchanted books, banners, fireworks) are validated by
/// their NBT in inventory.rs, but their meta is still checked here.
/// Test-only: no production caller (only the variant/catalog tests
/// via `creative_meta_valid`), so it is gated out of production
/// instead of keeping a `pub` wrapper surface live.
#[cfg(all(test, feature = "core-tests"))]
fn creative_variant_name(item_name: &str, meta: u32) -> Option<&'static str> {
    match item_name {
        // Drink / splash / lingering share the potion_type aux table.
        "minecraft:potion" | "minecraft:splash_potion"
        | "minecraft:lingering_potion" => potion_kind_from_aux(meta),
        // Tipped arrows: meta 0 is the plain arrow; effect arrows are
        // potion aux + 1 (6 = night vision .. 47 = infested). Aux
        // 1..=5 are not real arrows and render textureless.
        "minecraft:arrow" => {
            if meta == 0 {
                Some("plain")
            } else {
                potion_kind_from_aux(meta - 1)
                    .filter(|k| !matches!(*k, "water" | "mundane"
                        | "long_mundane" | "thick" | "awkward"))
            }
        }
        // Banner meta is the reversed sourced order
        // (black 0 .. white 15); bed keeps velors_items::items::BEDROCK_COLOR_AUX_NAMES
        // unchanged (its order is unproven, see above).
        "minecraft:banner" => {
            velors_items::items::BEDROCK_BANNER_COLOR_AUX_NAMES.get(meta as usize).copied()
        }
        "minecraft:bed" => {
            velors_items::items::BEDROCK_COLOR_AUX_NAMES.get(meta as usize).copied()
        }
        // Firework-star meta is the Bedrock legacy dye id
        // (black 0 .. white 15, catalog `FireworkColor` /
        // `customColor`): the exact reverse of the white-first
        // `BEDROCK_COLOR_AUX_NAMES` table, so index it reversed
        // (naming it white-first swapped every colour). This
        // test-only naming deliberately does not call the
        // velors-items firework star-colour lookup (pinned
        // by that crate's own tests), so that surface is no
        // longer kept `pub` by this file in any cfg.
        "minecraft:firework_star" => match meta {
            0..=15 => Some(
                velors_items::items::BEDROCK_COLOR_AUX_NAMES
                    [15 - meta as usize],
            ),
            _ => None,
        },
        // Goat-horn variant by aux (0 = ponder .. 7 = dream), owned
        // by velors-items `condition_files`' vanilla `instrument`
        // definitions; the local table here is deleted.
        "minecraft:goat_horn" => {
            velors_items::items::goat_horn_variant_name(meta)
        }
        // Ominous bottle amplifier I..V is aux 0..=4.
        "minecraft:ominous_bottle" => match meta {
            0 => Some("ominous_i"), 1 => Some("ominous_ii"),
            2 => Some("ominous_iii"), 3 => Some("ominous_iv"),
            4 => Some("ominous_v"), _ => None,
        },
        // Suspicious stew: aux 0..=12 is the effect carrier
        // (`flowers::STEW_AUX_FLOWERS`), so every aux is
        // a real creative form named by its flower; past 12
        // is not a stew variant. The catalog rows
        // themselves live in inventory.rs (not this file);
        // this surface validates/names them.
        "minecraft:suspicious_stew" => {
            velors_items::flowers::stew_aux_flower(meta)
        }
        // Empty map aux 2 is the locator (player-tracking) map.
        "minecraft:empty_map" => match meta {
            0 => Some("empty_map"), 2 => Some("locator_map"),
            _ => None,
        },
        _ => {
            if meta == 0 { Some("plain") } else { None }
        }
    }
}

/// True when (item, meta) is a real creative-menu form. Spawn eggs
/// are separate item ids in 1.21.50 (meta 0, texture from the id);
/// the legacy `minecraft:spawn_egg` / `minecraft:skull` /
/// `minecraft:dye` / `minecraft:boat` style ids are NOT vanilla
/// creative entries and are rejected by the catalog test, not here.
/// Test-only like `creative_variant_name`: its only caller is
/// the inventory creative-catalog test, so `pub(crate)` under
/// the same cfg, not a production `pub` surface.
#[cfg(all(test, feature = "core-tests"))]
pub(crate) fn creative_meta_valid(item_name: &str, meta: u32) -> bool {
    creative_variant_name(item_name, meta).is_some()
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_072_creative_variants {
    use super::*;
    #[test]
    fn variant_tables() {
        assert_eq!(creative_variant_name("minecraft:potion", 0), Some("water"));
        assert_eq!(creative_variant_name("minecraft:potion", 46), Some("infested"));
        assert_eq!(creative_variant_name("minecraft:potion", 47), None);
        assert_eq!(creative_variant_name("minecraft:arrow", 0), Some("plain"));
        assert_eq!(creative_variant_name("minecraft:arrow", 6), Some("night_vision"));
        assert_eq!(creative_variant_name("minecraft:arrow", 47), Some("infested"));
        assert_eq!(creative_variant_name("minecraft:arrow", 1), None);
        // Bed unchanged: velors_items::items::BEDROCK_COLOR_AUX_NAMES order (white 0 ..
        // black 15). Unproven per docs/AUX_ORDER_EVIDENCE.md
        // (existence only), pinned here so it is not silently
        // flipped with banner.
        assert_eq!(creative_variant_name("minecraft:bed", 0), Some("white"));
        assert_eq!(creative_variant_name("minecraft:bed", 14), Some("red"));
        assert_eq!(creative_variant_name("minecraft:bed", 15), Some("black"));
        assert_eq!(creative_variant_name("minecraft:bed", 16), None);
        // Banner: reversed sourced order, black 0 .. white 15
        // (BDS *_banner.json recipe results).
        for (meta, name) in velors_items::items::BEDROCK_BANNER_COLOR_AUX_NAMES.iter().enumerate() {
            assert_eq!(
                creative_variant_name("minecraft:banner", meta as u32),
                Some(*name), "banner meta {meta}");
            // Exact reverse of the normal colour order.
            assert_eq!(*name, velors_items::items::BEDROCK_COLOR_AUX_NAMES[15 - meta]);
        }
        assert_eq!(creative_variant_name("minecraft:banner", 0), Some("black"));
        assert_eq!(creative_variant_name("minecraft:banner", 1), Some("red"));
        assert_eq!(creative_variant_name("minecraft:banner", 14), Some("orange"));
        assert_eq!(creative_variant_name("minecraft:banner", 15), Some("white"));
        assert_eq!(creative_variant_name("minecraft:banner", 16), None);
        // Firework star: Bedrock legacy dye order (black 0 ..
        // white 15), matching the catalog star NBT (meta 0 /
        // FireworkColor [0] / customColor 0xFF1D1D21 black;
        // meta 15 white). velors-items `firework` pins its
        // own star-colour lookup in-crate; this test pins
        // the same names here without calling it.
        for meta in 0..16u32 {
            assert_eq!(
                creative_variant_name("minecraft:firework_star", meta),
                Some(velors_items::items::BEDROCK_COLOR_AUX_NAMES[15 - meta as usize]));
        }
        assert_eq!(creative_variant_name("minecraft:firework_star", 0), Some("black"));
        assert_eq!(creative_variant_name("minecraft:firework_star", 1), Some("red"));
        assert_eq!(creative_variant_name("minecraft:firework_star", 4), Some("blue"));
        assert_eq!(creative_variant_name("minecraft:firework_star", 15), Some("white"));
        assert_eq!(creative_variant_name("minecraft:firework_star", 16), None);
        assert_eq!(creative_variant_name("minecraft:goat_horn", 7), Some("dream"));
        assert_eq!(creative_variant_name("minecraft:ominous_bottle", 4), Some("ominous_v"));
        assert_eq!(creative_variant_name("minecraft:empty_map", 2), Some("locator_map"));
        assert!(creative_meta_valid("minecraft:diamond", 0));
        assert!(!creative_meta_valid("minecraft:diamond", 1));
        // Suspicious stew aux 0..=12 = flower carrier forms.
        for meta in 0..=12u32 {
            let flower =
                velors_items::flowers::stew_aux_flower(meta);
            assert!(flower.is_some(), "stew aux {meta}");
            assert_eq!(creative_variant_name(
                "minecraft:suspicious_stew", meta),
                flower, "stew aux {meta}");
            assert!(creative_meta_valid(
                "minecraft:suspicious_stew", meta));
        }
        assert_eq!(creative_variant_name(
            "minecraft:suspicious_stew", 0), Some("poppy"));
        assert_eq!(creative_variant_name(
            "minecraft:suspicious_stew", 9),
            Some("wither_rose"));
        assert_eq!(creative_variant_name(
            "minecraft:suspicious_stew", 10),
            Some("torchflower"));
        assert_eq!(creative_variant_name(
            "minecraft:suspicious_stew", 12),
            Some("closed_eyeblossom"));
        assert_eq!(creative_variant_name(
            "minecraft:suspicious_stew", 13), None);
        assert!(!creative_meta_valid(
            "minecraft:suspicious_stew", 13));
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_072_entity_extra {
    use super::*;
    #[test]
    fn extra_actions_and_contact_damage() {
        assert_eq!(entity_interact_extra(
            "minecraft:brush", "minecraft:armadillo"),
            Some("brush_scute"));
        assert_eq!(entity_interact_extra(
            "minecraft:bowl", "minecraft:mooshroom"),
            Some("mooshroom_stew"));
        assert_eq!(entity_interact_extra(
            "minecraft:red_carpet", "minecraft:llama"),
            Some("llama_carpet"));
        assert_eq!(entity_interact_extra(
            "minecraft:brush", "minecraft:cow"), None);
        assert_eq!(block_contact_damage("minecraft:cactus", false)
            .map(|d| d.0), Some(1.0));
        assert_eq!(block_contact_damage(
            "minecraft:sweet_berry_bush", false), None);
        assert!(block_contact_damage(
            "minecraft:sweet_berry_bush", true).is_some());
        assert_eq!(block_contact_damage(
            "minecraft:soul_campfire", false).map(|d| d.0),
            Some(2.0));
        assert_eq!(block_contact_damage("minecraft:stone", true),
                   None);
    }
}

// ---------------------------------------------------------------------------
// 072-wave2-A: dispenser meta-aware actions (W86), ominous-bottle
// conversion (W41), shield+banner combine (W50/W93).
// ---------------------------------------------------------------------------

/// Meta-aware dispenser action: a plain water bottle (potion aux
/// 0) makes mud from dirt/coarse/rooted dirt; any other drinkable
/// potion is simply dropped. An unknown potion aux is refused
/// the same safe way -- dropped as an item, never mud, never an
/// applied effect (see `potion_def_from_aux`). Everything else
/// defers to `dispenser_action`.
pub fn dispenser_action_meta(item_name: &str, meta: u32) -> DispenserAction {
    if foreign_namespace(item_name) {
        return DispenserAction::DropItem;
    }
    if short_name(item_name) == "potion" {
        return if meta == 0 {
            DispenserAction::MakeMud
        } else {
            DispenserAction::DropItem
        };
    }
    dispenser_action(item_name)
}

/// Block a water bottle turns to mud, if it is one of the three.
pub fn mud_result(block_name: &str) -> Option<&'static str> {
    match canonical_short(short_name(block_name)) {
        "dirt" | "coarse_dirt" | "rooted_dirt" => {
            Some("minecraft:mud")
        }
        _ => None,
    }
}

/// What a dispensed glass bottle fills from the block in front:
/// water source -> water bottle, full beehive/bee nest -> honey
/// bottle, dragon-breath cloud is entity-side (server checks).
/// Returns the filled item; None = bottle is dropped instead.
pub fn dispenser_bottle_fill(
    front_block: &str,
    honey_level: i32,
) -> Option<&'static str> {
    match short_name(front_block) {
        "water" | "flowing_water" => Some("minecraft:potion"),
        "beehive" | "bee_nest" if honey_level >= 5 => {
            Some("minecraft:honey_bottle")
        }
        _ => None,
    }
}

/// Ominous bottle drinking, full Bedrock conversion (W41): the
/// bottle level (meta 0..4 = I..V) becomes Bad Omen for 100 min;
/// drinking inside a village converts it to Raid Omen 30 s, and
/// near a trial spawner to Trial Omen 15 min per level. Amplifier
/// is level-1. Returns (effect, amplifier, duration_ticks).
pub fn ominous_bottle_conversion(
    meta: u32,
    in_village: bool,
    near_trial_spawner: bool,
) -> (&'static str, i32, i64) {
    let amp = meta.min(4) as i32;
    if near_trial_spawner {
        ("trial_omen", amp, 15 * 60 * 20 * (amp as i64 + 1))
    } else if in_village {
        ("raid_omen", amp, 30 * 20)
    } else {
        ("bad_omen", amp, 100 * 60 * 20)
    }
}

/// Shield + banner grid combine (W50): a plain shield and any
/// banner produce a shield carrying the banner pattern (side-NBT);
/// a shield that already has a pattern cannot take another.
pub fn shield_banner_combine(
    shield_has_pattern: bool,
    other_item: &str,
) -> bool {
    !shield_has_pattern
        && (short_name(other_item) == "banner"
            || short_name(other_item).ends_with("_banner"))
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_072_wave2_items {
    use super::*;

    #[test]
    fn dispenser_bedrock_table() {
        assert_eq!(
            dispenser_action("minecraft:trident"),
            DispenserAction::ThrowTrident
        );
        assert_eq!(
            dispenser_action("minecraft:glass_bottle"),
            DispenserAction::FillBottle
        );
        assert_eq!(
            dispenser_action("minecraft:glowstone"),
            DispenserAction::ChargeRespawnAnchor
        );
        assert_eq!(
            dispenser_action("minecraft:honeycomb"),
            DispenserAction::WaxCopper
        );
        assert_eq!(
            dispenser_action("minecraft:brush"),
            DispenserAction::BrushArmadillo
        );
        assert_eq!(
            dispenser_action("minecraft:red_shulker_box"),
            DispenserAction::PlaceShulkerBox
        );
        assert_eq!(
            dispenser_action("minecraft:saddle"),
            DispenserAction::EquipArmor
        );
        assert_eq!(
            dispenser_action_meta("minecraft:potion", 0),
            DispenserAction::MakeMud
        );
        assert_eq!(
            dispenser_action_meta("minecraft:potion", 25),
            DispenserAction::DropItem
        );
        assert_eq!(mud_result("minecraft:coarse_dirt"), Some("minecraft:mud"));
        assert_eq!(mud_result("minecraft:grass_block"), None);
        assert_eq!(
            dispenser_bottle_fill("minecraft:water", 0),
            Some("minecraft:potion")
        );
        assert_eq!(
            dispenser_bottle_fill("minecraft:beehive", 5),
            Some("minecraft:honey_bottle")
        );
        assert_eq!(dispenser_bottle_fill("minecraft:beehive", 4), None);
        assert_eq!(DISPENSER_DELAY_TICKS, 4);
    }

    #[test]
    fn ominous_and_stew_and_totem() {
        assert_eq!(
            ominous_bottle_conversion(2, false, false),
            ("bad_omen", 2, 100 * 60 * 20)
        );
        assert_eq!(
            ominous_bottle_conversion(2, true, false),
            ("raid_omen", 2, 600)
        );
        assert_eq!(
            ominous_bottle_conversion(0, false, true),
            ("trial_omen", 0, 15 * 60 * 20)
        );
        assert_eq!(
            ominous_bottle_conversion(4, true, true).0,
            "trial_omen"
        );
        let open = suspicious_stew_effect("minecraft:open_eyeblossom")
            .unwrap();
        // Velors stew_effect value (220t), not the deleted
        // local Bedrock table's 140t.
        assert_eq!(
            (open.effect, open.duration_ticks),
            ("blindness", 220)
        );
        let closed =
            suspicious_stew_effect("minecraft:closed_eyeblossom")
                .unwrap();
        assert_eq!(
            (closed.effect, closed.duration_ticks),
            ("nausea", 140)
        );
        // Bedrock totem regen is 40 s, not Java's 45 s.
        assert_eq!(totem_effects()[0].duration_ticks, 40 * 20);
        assert_eq!(shield_durability_damage(2.9), 0);
        assert_eq!(shield_durability_damage(5.0), 6);
        assert!(shield_banner_combine(false, "minecraft:red_banner"));
        assert!(!shield_banner_combine(true, "minecraft:red_banner"));
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_lane10 {
    use super::*;
    fn ctx() -> BlockUseContext {
        BlockUseContext { may_build: true, ..Default::default() }
    }

    #[test]
    fn bh10_use_results_door_trapdoor_lever_button_tnt() {
        use InteractionResult::*;
        assert_eq!(block_use_without_item("minecraft:oak_door", &ctx()), Success);
        assert_eq!(block_use_without_item("minecraft:copper_trapdoor", &ctx()), Success);
        // Iron passes: a block can be placed against it.
        assert_eq!(block_use_without_item("minecraft:iron_door", &ctx()), Pass);
        assert_eq!(block_use_without_item("minecraft:iron_trapdoor", &ctx()), Pass);
        assert_eq!(block_use_without_item("minecraft:lever", &ctx()), Success);
        assert_eq!(block_use_without_item("minecraft:stone_button", &ctx()), Success);
        let pressed = BlockUseContext { powered: true, ..ctx() };
        assert_eq!(block_use_without_item("minecraft:stone_button", &pressed), Consume);
        assert!(!Consume.should_swing() && Consume.consumes_action());
        // Pass family: placement proceeds against these.
        for b in ["minecraft:tnt", "minecraft:oak_pressure_plate",
                  "minecraft:target", "minecraft:redstone_lamp",
                  "minecraft:sculk_sensor", "minecraft:detector_rail",
                  "minecraft:stone"] {
            assert_eq!(block_use_without_item(b, &ctx()), Pass, "{b}");
        }
        // Adventure: repeater/comparator/daylight refuse.
        let adv = BlockUseContext { may_build: false, ..ctx() };
        for b in ["minecraft:repeater", "minecraft:comparator",
                  "minecraft:daylight_detector", "minecraft:redstone_wire"] {
            assert_eq!(block_use_without_item(b, &adv), Pass, "{b}");
            assert_eq!(block_use_without_item(b, &ctx()), Success, "{b}");
        }
        assert!(click_bypasses_block_use(true, true));
        assert!(!click_bypasses_block_use(true, false));
        assert!(!click_bypasses_block_use(false, true));
    }

    #[test]
    fn bh10_power_edge_and_gate_and_lever() {
        // Hand toggle persists with no edge; edges drive open/close.
        assert_eq!(powered_open_transition(false, false, true), None);
        assert_eq!(powered_open_transition(true, true, false), None);
        assert_eq!(powered_open_transition(false, true, false), Some(true));
        assert_eq!(powered_open_transition(true, false, true), Some(false));
        assert_eq!(powered_open_transition(false, true, true), None);
        // Gate flips only when opening from the opposite side.
        assert_eq!(fence_gate_facing_on_toggle(2, 3, false), 3);
        assert_eq!(fence_gate_facing_on_toggle(3, 3, false), 3);
        assert_eq!(fence_gate_facing_on_toggle(2, 3, true), 2);
        assert_eq!(lever_toggle(0), (1, 15, 0.6));
        assert_eq!(lever_toggle(1), (0, 0, 0.5));
        assert_eq!(comparator_click_pitch(true), 0.55);
        assert_eq!(comparator_click_pitch(false), 0.5);
    }

    #[test]
    fn bh10_trapdoor_half_door_hinge_companion() {
        assert!(!trapdoor_upside_down(1, 0.9)); // on top face: bottom half
        assert!(trapdoor_upside_down(0, 0.1));  // ceiling: top half
        assert!(trapdoor_upside_down(3, 0.8));
        assert!(!trapdoor_upside_down(3, 0.2));
        // Existing lower door on left forces right hinge (double door).
        let c = DoorHingeContext { left_lower_door: true,
            place_step: (0, 1), click_x_milli: 100, ..Default::default() };
        assert!(door_hinge_is_right(&c));
        let c = DoorHingeContext { right_lower_door: true,
            place_step: (0, 1), click_x_milli: 900, ..Default::default() };
        assert!(!door_hinge_is_right(&c));
        // Wall balance: full column on right -> right hinge.
        let c = DoorHingeContext { right_full: true, right_above_full: true,
            place_step: (0, 1), ..Default::default() };
        assert!(door_hinge_is_right(&c));
        assert_eq!(placement_companion_offset("minecraft:oak_door", 3),
                   Some((0, 1, 0)));
        assert_eq!(placement_companion_offset("minecraft:oak_trapdoor", 3), None);
        assert_eq!(placement_companion_offset("minecraft:bed", 5),
                   Some((1, 0, 0)));
        assert_eq!(placement_companion_offset("minecraft:stone", 3), None);
    }

    #[test]
    fn bh10_tnt_prime_rules() {
        use TntPrimeResult::*;
        assert_eq!(tnt_prime(TntPrimeSource::FlintAndSteel, true, true, false, 0),
                   Prime { fuse_ticks: 80, play_sound: true });
        assert_eq!(tnt_prime(TntPrimeSource::Explosion, true, true, false, 7),
                   Prime { fuse_ticks: 17, play_sound: false });
        assert_eq!(tnt_prime(TntPrimeSource::Explosion, true, true, false, 25),
                   Prime { fuse_ticks: 15, play_sound: false });
        assert_eq!(tnt_prime(TntPrimeSource::RedstoneRising, false, true, false, 0),
                   Disabled);
        assert_eq!(tnt_prime(TntPrimeSource::FireCharge, true, false, false, 0),
                   RefusedAdventure);
        assert_eq!(tnt_prime(TntPrimeSource::FireCharge, true, false, true, 0),
                   Prime { fuse_ticks: 80, play_sound: true });
        let v = velors_gameplay::tnt::PrimedTnt::prime_velocity(0.0);
        assert!(v.x.abs() < 1e-9 && v.y == 0.2 && (v.z + 0.02).abs() < 1e-9);
    }

    #[test]
    fn bh10_replaceable_and_placement_gate() {
        // Slab merging: bottom slab + click top face merges, side low no.
        assert!(can_be_replaced_by("minecraft:oak_slab", "minecraft:oak_slab",
                                   false, 1, false, 1, 0.9, true));
        assert!(!can_be_replaced_by("minecraft:oak_slab", "minecraft:oak_slab",
                                    false, 1, false, 3, 0.2, true));
        assert!(!can_be_replaced_by("minecraft:oak_slab", "minecraft:oak_slab",
                                    false, 2, false, 1, 0.9, true)); // double
        // Snow: 1 layer replaceable by anything, stacking needs top face.
        assert!(can_be_replaced_by("minecraft:snow_layer", "minecraft:stone",
                                   false, 1, false, 3, 0.5, true));
        assert!(!can_be_replaced_by("minecraft:snow_layer", "minecraft:stone",
                                    false, 3, false, 3, 0.5, true));
        assert!(can_be_replaced_by("minecraft:snow_layer", "minecraft:snow_layer",
                                   false, 3, false, 1, 0.9, true));
        // Candles stack to 4, not while sneaking.
        assert!(can_be_replaced_by("minecraft:candle", "minecraft:candle",
                                   false, 3, false, 1, 0.9, true));
        assert!(!can_be_replaced_by("minecraft:candle", "minecraft:candle",
                                    false, 4, false, 1, 0.9, true));
        assert!(!can_be_replaced_by("minecraft:candle", "minecraft:candle",
                                    true, 1, false, 1, 0.9, true));
        assert!(block_is_replaceable("minecraft:water"));
        assert!(!block_is_replaceable("minecraft:stone"));

        let ok = PlacementFacts { target_replaceable: true, below_solid: true,
            attached_face_solid: true, companion_replaceable: true,
            placed_is_solid: true, may_build: true, ..Default::default() };
        assert!(placement_allowed("minecraft:oak_door", "minecraft:stone", 1, &ok));
        let no_companion = PlacementFacts { companion_replaceable: false, ..ok };
        assert!(!placement_allowed("minecraft:oak_door", "minecraft:stone", 1,
                                   &no_companion));
        let in_player = PlacementFacts { entity_intersects: true, ..ok };
        assert!(!placement_allowed("minecraft:stone", "minecraft:stone", 1,
                                   &in_player));
        // Ladder needs a side face, lever mounts on floor too.
        assert!(!placement_allowed("minecraft:ladder", "minecraft:stone", 1, &ok));
        assert!(placement_allowed("minecraft:ladder", "minecraft:stone", 3, &ok));
        assert!(placement_allowed("minecraft:lever", "minecraft:stone", 1, &ok));
        // Crops need farmland; wart soul sand; cane water beside soil.
        assert!(placement_allowed("minecraft:wheat", "minecraft:farmland", 1, &ok));
        assert!(!placement_allowed("minecraft:wheat", "minecraft:dirt", 1, &ok));
        assert!(soil_supports("minecraft:nether_wart", "minecraft:soul_sand"));
        assert!(sugar_cane_survives("minecraft:sand", true));
        assert!(!sugar_cane_survives("minecraft:sand", false));
        assert!(sugar_cane_survives("minecraft:sugar_cane", false));
        assert!(!cactus_survives("minecraft:sand", true));
    }

    #[test]
    fn bh10_break_outcome_and_wear() {
        // Survival, correct tool: harvest + 1 wear; wrong tool: no loot.
        let o = break_outcome(0, 1.5, true, true, false,
                              Some("minecraft:iron_pickaxe"), "minecraft:stone");
        assert!(o.can_break && o.harvest && o.tool_wear == 1 && !o.instant);
        let o = break_outcome(0, 1.5, true, false, false, None, "minecraft:stone");
        assert!(o.can_break && !o.harvest && o.tool_wear == 0);
        // Creative instant, no harvest/wear; spectator nothing.
        let o = break_outcome(1, -1.0, true, false, false,
                              Some("minecraft:iron_pickaxe"), "minecraft:bedrock");
        assert!(o.can_break && o.instant && !o.harvest && o.tool_wear == 0);
        assert!(!break_outcome(0, -1.0, false, false, false, None,
                               "minecraft:bedrock").can_break);
        assert!(!break_outcome(3, 1.5, false, false, false, None,
                               "minecraft:stone").can_break);
        assert!(!break_outcome(2, 1.5, false, false, false, None,
                               "minecraft:stone").can_break);
        // Wear table: sword 2, shears except fire, instant blocks free.
        assert_eq!(mining_tool_wear(Some("minecraft:diamond_sword"),
                                    "minecraft:stone", 1.5, false), 2);
        assert_eq!(mining_tool_wear(Some("minecraft:shears"),
                                    "minecraft:fire", 0.0, false), 0);
        assert_eq!(mining_tool_wear(Some("minecraft:shears"),
                                    "minecraft:oak_leaves", 0.2, false), 1);
        assert_eq!(mining_tool_wear(Some("minecraft:iron_pickaxe"),
                                    "minecraft:torch", 0.0, false), 0);
        assert_eq!(mining_tool_wear(Some("minecraft:stick"),
                                    "minecraft:stone", 1.5, false), 0);
        assert_eq!(destroy_crack_stage(0.0), None);
        assert_eq!(destroy_crack_stage(0.55), Some(5));
        assert_eq!(destroy_crack_stage(1.0), Some(9));
        assert_eq!(destroy_progress_event_id(0), 2020);
        assert_eq!(destroy_progress_event_id(4), 2020);
        assert_eq!(destroy_progress_event_id(5), 2019);
        let e = will_destroy_effects("minecraft:gold_ore", None, false, false, false);
        assert!(e.anger_piglins);
        let e = will_destroy_effects("minecraft:tripwire",
                                     Some("minecraft:shears"), false, false, false);
        assert!(e.disarm_tripwire);
        assert!(will_destroy_effects("minecraft:decorated_pot", None,
                                     false, false, false).crack_pot);
        assert!(!will_destroy_effects("minecraft:decorated_pot", None,
                                      false, true, false).crack_pot);
        assert!(will_destroy_effects("minecraft:shulker_box", None,
                                     true, false, false).creative_content_drop);
        assert!(block_unbreakable("minecraft:bedrock"));
        assert!(!block_unbreakable("minecraft:obsidian"));
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_lane_b {
    use super::*;
    #[test]
    fn velors_bundle_and_shield_and_food() {
        // Fraction-exact bundle fill, incl. non-divisor max stack.
        assert_eq!(bundle_fits(0, "minecraft:stone", 64, 100), 64);
        assert_eq!(bundle_fits(32, "minecraft:egg", 16, 100), 8);
        assert_eq!(bundle_fits(0, "minecraft:red_shulker_box", 1, 4), 1);
        assert_eq!(bundle_fits(1, "minecraft:red_shulker_box", 1, 1), 0);
        assert_eq!(bundle_weight_per_piece(64), 1);
        assert_eq!(bundle_weight_per_piece(16), 4);
        assert_eq!(bundle_weight_per_piece(1), 64);
        // Shield via Velors blocking_rules.
        assert!(shield_blocks(true, false));
        assert!(!shield_blocks(false, false));
        assert!(!shield_blocks(true, true));
        // Local Bedrock cooldown table (no Velors round-trip);
        // shield raise delay (0.25 s) is separate: no cooldown row.
        assert_eq!(use_cooldown_ticks("minecraft:ender_pearl"), 20);
        assert_eq!(use_cooldown_ticks("minecraft:chorus_fruit"), 20);
        assert_eq!(use_cooldown_ticks("minecraft:goat_horn"), 140);
        assert_eq!(use_cooldown_ticks("minecraft:wind_charge"), 10);
        assert_eq!(use_cooldown_ticks("minecraft:shield"), 0);
        assert_eq!(use_cooldown_ticks("minecraft:apple"), 0);
        // Canonical shield preset owned here (adapter delegates):
        // 0.25 s raise delay, 90-degree frontal, axe disable 100t,
        // durability floor(1+blocked) from 3 blocked damage.
        let rules = shield_rules();
        assert_eq!(rules.delay_seconds, 0.25);
        assert_eq!(rules.disable_scale, 1.0);
        assert_eq!(rules.reductions.len(), 1);
        assert_eq!(rules.reductions[0].velorstal_angle, 90.0);
        assert_eq!(rules.reductions[0].factor, 1.0);
        assert_eq!(i64::from(rules.disable_ticks(5.0)),
                   SHIELD_DISABLE_TICKS);
        assert_eq!(shield_disable_ticks("minecraft:iron_axe"), 100);
        assert_eq!(shield_disable_ticks("minecraft:iron_sword"), 0);
        assert_eq!(shield_durability_damage(9.7), 10);
        assert_eq!(shield_durability_damage(2.9), 0);
        // Food via Velors FoodData.
        let steak = food_def("minecraft:cooked_beef").unwrap();
        assert_eq!(steak.eat_ticks, 32);
        assert_eq!(apply_food(10.0, 0.0, &steak), (18.0, 12.8));
        let kelp = food_def("minecraft:dried_kelp").unwrap();
        assert_eq!(kelp.eat_ticks, 16);
    }
    #[test]
    fn bundle_of_clean_stacks_keeps_max_stack_and_selected() {
        // 32 stone (max 64) + 8 eggs (max 16) = exactly full.
        // This goes through CustomBundleContents::of, whose
        // clean_stacks pass must not strip the max_stack_size
        // overrides (empty catalog => no prototypes): if it did,
        // bundle::max_stack would fall back to 1 and the weight
        // would read 40/1 instead of 1/1.
        let st = |name: &str, count: i32| {
            crate::packets::ItemStack::new(name, count, 0)
        };
        let mut b = BundleContents {
            items: vec![st("minecraft:stone", 32), st("minecraft:egg", 8)],
            selected: 1,
        };
        assert!(b.is_full());
        assert_eq!(b.weight_fraction(), 1.0);
        assert_eq!(b.room_for("minecraft:stone"), 0);
        // Selected index is honoured: remove_one takes the eggs,
        // not the front stack, exactly as stored.
        let egg_id = b.items[1].stack_id;
        let taken = b.remove_one().unwrap();
        assert_eq!((taken.name.as_str(), taken.count), ("minecraft:egg", 8));
        assert_eq!(taken.stack_id, egg_id);
        assert_eq!(b.selected, -1);
        assert_eq!(b.weight_fraction(), 0.5);
        assert_eq!(b.room_for("minecraft:egg"), 8);
    }
}

// ---------------------------------------------------------------------------
// BH managed lane (items): velors-items DIRECT tables audit.
// Gaps found vs the vendored tables and closed here by delegation
// (no restated values): CRAFT_REMAINDERS, OMINOUS_LAYERS,
// equipment slot ordinals, and
// item_abilities::vanilla_can_perform. Already-agreeing tables are
// pinned by the tests below: velors_items::items::BEDROCK_COLOR_AUX_NAMES / dye_color_index
// order == DYE_FIREWORK_COLORS order, and every
// flowers::FLOWER_STEW_EFFECTS entry resolves in
// suspicious_stew_effect with the same effect and the exact
// Velors duration (saturation 7t, azure_bluet/
// open_eyeblossom blindness 220t -- the local duplicate
// table and its Bedrock overrides are deleted).
// ---------------------------------------------------------------------------

/// Crafting remainder left in the grid (water/lava/milk bucket ->
/// bucket, dragon breath/honey bottle -> glass bottle): direct
/// `velors_items::items::bedrock_craft_remainder`, the single
/// owner of the `CRAFT_REMAINDERS` lookup and its Bedrock name
/// gate (bare/`minecraft:` spellings and `[state]` suffixes
/// resolve, a foreign namespace leaves nothing -- the local
/// re-lookup here stripped any namespace, so `example:milk_bucket`
/// wrongly left a bucket). Distinct from `food_def().returns`
/// (eating) -- honey bottle is in both.
pub fn craft_remainder(item_name: &str) -> Option<&'static str> {
    velors_items::items::bedrock_craft_remainder(item_name)
}

// No `firework_dye_color` wrapper: it was a test-only
// delegation over `velors_items::firework::
// DYE_FIREWORK_COLORS` indexed by `dye_color_index`, with
// zero production/external callers; deleted 2026-12-18.
// The tests below read the Velors table direct.

/// Vanilla default item ability (`sword_sweep`, `shovel_douse`,
/// `shears_*`, `fishing_rod_cast`, `trident_throw`,
/// `brush_brush`, `firestarter_light`, `spyglass_scope`):
/// direct `velors_items::item_abilities::vanilla_can_perform`
/// over the Bedrock catalog's tags, read through
/// `velors_items`' `LootTags` impl for `Items`
/// (`crates/velors-items/src/loot_tags.rs`, which answers
/// the absent `swords`/`douses_campfires` tags with their
/// vanilla Bedrock members; the local `BedrockItemTags`
/// duplicate is deleted). Live production callers, all
/// gating on this table instead of a local item list:
/// `item_on_block` above (server `try_item_on_block` ->
/// ShearsUse/FireCharge/BrushUse arms), `dispenser_action`
/// (containers/server dispense -> Ignite/ShootFireball/Shear/
/// ThrowTrident/BrushArmadillo), and the server air-use match
/// (trident_throw throw/riptide, spyglass_scope/brush_brush
/// held-use pose, fishing_rod_cast cast/reel). Classifiers
/// `item_air_use`/`item_on_entity`/`entity_interact_extra`
/// gate spyglass/shears/brush the same way. `shovel_douse`
/// classifies lit campfires (`DouseCampfire` server arm)
/// and `shears_remove_armor` gates wolf-armor removal in
/// entities. Still no caller for `sword_sweep` (Java-only,
/// must not gate Bedrock): it stays unwired rather than
/// classified into a dead variant.
pub fn item_can_perform(item_name: &str, ability: &str) -> bool {
    // Pass the name through raw: the table already answers every
    // canonical Bedrock spelling (bare, `:path`, `minecraft:path`)
    // for both its literal and tag branches, and a foreign
    // namespace (`example:shears`) is a different item that must
    // stay false. Rebuilding `minecraft:{short_name(..)}` here
    // erased that namespace (any `*:shears` passed every shears
    // ability at every production site) and allocated per call on
    // the item-on-block / air-use / entity-interact hot path.
    //
    // Catalog laziness (full-test deadlock root): only the two
    // tag rows (`shovel_douse`, `sword_sweep`) consult tags in
    // Velors's table; every other row (`shears_*`,
    // `firestarter_light`, `brush_brush`, `trident_throw`,
    // `fishing_rod_cast`, `spyglass_scope`, and unknown names)
    // is name-only and never reads the tag source. Passing
    // `item_catalog()` eagerly triggered the `ITEM_CATALOG`
    // OnceLock build on every gate, and that build re-enters
    // here (`catalog_definition` -> `velors_item_definition`
    // -> `tool_def` -> `item_can_perform(.., "shears_dig")`),
    // deadlocking `get_or_init`. So the name-only rows get
    // an empty tag source the table never consults, and the
    // tag rows must never call `item_catalog()` either:
    // `get_or_init` there would (a) re-enter the lock if a
    // tag row is ever reached from inside the catalog build
    // (the build already reaches this fn via `tool_def`),
    // and (b) make every item-on-block fallthrough
    // (`shovel_douse`) trigger or queue behind the whole
    // catalog build -- the queue the 2026-12-17 full suite
    // hung in. Lock order: this gate never waits on
    // `ITEM_CATALOG`. It reads the catalog only if another
    // caller already built it (`OnceLock::get`, `None`
    // while unbuilt or building, never blocking); otherwise
    // an empty `Items` answers, whose `LootTags` impl gives
    // the same vanilla six-tier fallback for the two
    // ability tags the Bedrock catalog does not load
    // (`catalog_item_tags` ships neither `swords` nor
    // `douses_campfires`), so verdicts are unchanged either
    // way and a future loaded tag still wins once built.
    struct NoTags;
    impl velors_world::loot::LootTags for NoTags {
        fn members(
            &self, _registry: &str, _tag: &str,
        ) -> Vec<String> {
            Vec::new()
        }
    }
    match ability {
        "shovel_douse" | "sword_sweep" => {
            let empty = velors_items::items::Items::empty();
            let tags: &dyn velors_world::loot::LootTags =
                match item_catalog_if_built() {
                    Some(catalog) => catalog,
                    None => &empty,
                };
            velors_items::item_abilities::vanilla_can_perform(
                item_name,
                ability,
                tags,
            )
        }
        _ => velors_items::item_abilities::vanilla_can_perform(
            item_name,
            ability,
            &NoTags,
        ),
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_items_direct_tables {
    use super::*;

    #[test]
    fn craft_remainders_delegate_to_velors_table() {
        for (item, remainder) in velors_items::items::CRAFT_REMAINDERS {
            assert_eq!(craft_remainder(item), Some(remainder), "{item}");
        }
        assert_eq!(craft_remainder("minecraft:water_bucket"),
                   Some("minecraft:bucket"));
        assert_eq!(craft_remainder("honey_bottle"),
                   Some("minecraft:glass_bottle"));
        assert_eq!(craft_remainder("minecraft:bucket"), None);
        assert_eq!(craft_remainder("minecraft:powder_snow_bucket"), None);
        assert_eq!(craft_remainder("minecraft:stone"), None);
        // Velors name gate: foreign namespace leaves nothing,
        // a `[state]` suffix still resolves.
        assert_eq!(craft_remainder("example:milk_bucket"), None);
        assert_eq!(craft_remainder("minecraft:milk_bucket[foo=bar]"),
                   Some("minecraft:bucket"));
    }

    #[test]
    fn dye_order_and_firework_colors_match_velors() {
        // Direct Velors table read (the wrapper is deleted):
        // firework colour by Bedrock dye index.
        let firework_dye_color = |item: &str| {
            let idx = dye_color_index(item)? as usize;
            velors_items::firework::DYE_FIREWORK_COLORS
                .get(idx)
                .map(|(_, color)| *color)
        };
        // Bedrock colour aux order == Velors dye order, and the
        // local index agrees for every dye.
        for (i, (name, color)) in
            velors_items::firework::DYE_FIREWORK_COLORS.iter().enumerate()
        {
            assert_eq!(velors_items::items::BEDROCK_COLOR_AUX_NAMES[i], *name);
            let dye = format!("minecraft:{name}_dye");
            assert_eq!(dye_color_index(&dye), Some(i as i32), "{dye}");
            assert_eq!(firework_dye_color(&dye), Some(*color), "{dye}");
        }
        assert_eq!(firework_dye_color("minecraft:white_dye"),
                   Some(0xF0F0F0));
        assert_eq!(firework_dye_color("minecraft:black_dye"),
                   Some(0x1E1B1B));
        // Bedrock dye stand-ins resolve to white/black.
        assert_eq!(firework_dye_color("minecraft:bone_meal"),
                   firework_dye_color("minecraft:white_dye"));
        assert_eq!(firework_dye_color("minecraft:ink_sac"),
                   firework_dye_color("minecraft:black_dye"));
        assert_eq!(firework_dye_color("minecraft:stone"), None);
        // No firework-shape-from-aux wrapper here: it was
        // test-only and kept the velors-items shape
        // byte/name lookup `pub` cross-crate; shape byte
        // round-trip and refusal past burst are pinned by
        // velors-items' own tests.
    }

    #[test]
    fn every_velors_flower_resolves_in_bedrock_stew_table() {
        for (flower, effect, ticks) in
            velors_items::flowers::FLOWER_STEW_EFFECTS
        {
            // Post-1.21.50 golden_dandelion is a Velors
            // holder but no Bedrock 1.21.50 item: eating
            // refuses it exactly as crafting/feeding do.
            if flower
                == velors_items::flowers::STEW_POST_12150_FLOWER
            {
                assert_eq!(suspicious_stew_effect(flower), None);
                assert_eq!(
                    suspicious_stew_effect(short_name(flower)),
                    None);
                continue;
            }
            let local = suspicious_stew_effect(flower)
                .unwrap_or_else(|| panic!("missing flower {flower}"));
            assert_eq!(local.effect, short_name(effect), "{flower}");
            // Exact Velors stew_effect values, no local
            // override (saturation 7t, blindness 220t).
            assert_eq!(local.duration_ticks, i64::from(ticks),
                "{flower}");
            assert_eq!((local.amplifier, local.chance), (0, 1.0),
                "{flower}");
            // Bare (unprefixed) flower names resolve the same.
            assert_eq!(suspicious_stew_effect(short_name(flower)),
                Some(local), "{flower}");
        }
        // Generic Bedrock tulip keeps resolving (red-tulip
        // entry), exactly as the deleted local table did.
        assert_eq!(suspicious_stew_effect("minecraft:tulip"),
            suspicious_stew_effect("minecraft:red_tulip"));
        assert_eq!(suspicious_stew_effect("tulip").unwrap().effect,
            "weakness");
        assert_eq!(suspicious_stew_effect("minecraft:stone"), None);
        // Foreign namespaces never mint a vanilla effect.
        assert_eq!(suspicious_stew_effect("foo:poppy"), None);
        assert_eq!(
            suspicious_stew_effect("minecraft:minecraft:poppy"),
            None);
    }

    #[test]
    fn stew_aux_carrier_round_trips_bds_table() {
        // BDS 1.21.50 recipe-result data values, aux order.
        let expected = [
            ("poppy", "night_vision"), ("cornflower", "jump_boost"),
            ("tulip", "weakness"), ("azure_bluet", "blindness"),
            ("lily_of_the_valley", "poison"),
            ("dandelion", "saturation"),
            ("blue_orchid", "saturation"),
            ("allium", "fire_resistance"),
            ("oxeye_daisy", "regeneration"),
            ("wither_rose", "wither"),
            ("torchflower", "night_vision"),
            ("open_eyeblossom", "blindness"),
            ("closed_eyeblossom", "nausea"),
        ];
        for (aux, (flower, effect)) in
            expected.iter().enumerate() {
            let aux = aux as u32;
            assert_eq!(
                velors_items::flowers::stew_aux_flower(aux),
                Some(*flower), "aux {aux}");
            let (effect_id, ticks) =
                velors_items::flowers::stew_aux_effect(aux)
                    .unwrap();
            assert_eq!(short_name(effect_id), *effect,
                       "aux {aux}");
            assert_eq!(i64::from(ticks),
                suspicious_stew_effect(flower)
                    .unwrap().duration_ticks, "aux {aux}");
            assert_eq!(
                velors_items::flowers::stew_flower_aux(flower),
                Some(aux), "{flower}");
            assert_eq!(
                velors_items::flowers::stew_flower_aux(
                    &format!("minecraft:{flower}")),
                Some(aux));
        }
        // All four tulip colours share aux 2.
        for tulip in ["red_tulip", "orange_tulip",
                      "pink_tulip", "white_tulip"] {
            assert_eq!(
                velors_items::flowers::stew_flower_aux(tulip),
                Some(2), "{tulip}");
        }
        // Past aux 12: no form, no guessed effect.
        assert_eq!(
            velors_items::flowers::stew_aux_flower(13), None);
        assert_eq!(
            velors_items::flowers::stew_aux_effect(13), None);
        assert_eq!(
            velors_items::flowers::stew_aux_effect(u32::MAX),
            None);
        // Post-1.21.50 / non-flowers have no Bedrock aux.
        for flower in ["golden_dandelion", "stone"] {
            assert_eq!(
                velors_items::flowers::stew_flower_aux(flower),
                None, "{flower}");
        }
    }

    #[test]
    fn ominous_layers_and_equipment_slots_delegate() {
        let layers = &velors_items::item_data::OMINOUS_LAYERS;
        assert_eq!(layers.len(), 8);
        assert_eq!(layers[0], ("rhombus", "cyan"));
        assert_eq!(layers[7], ("border", "black"));
        // Slot names are the velors-core owner's table; the
        // equipment module's name projection is private to its
        // Bedrock-index path, so judge `slot_ordinal`/`ARMOR`
        // against the owner directly.
        let slot_names =
            velors_core::equipment_slot::EquipmentSlot::NAMES;
        for (ordinal, name) in slot_names.iter().enumerate() {
            assert_eq!(velors_items::equipment::slot_ordinal(name), Some(ordinal));
        }
        assert_eq!(velors_items::equipment::slot_ordinal("minecraft:saddle"), Some(7));
        assert_eq!(velors_items::equipment::slot_ordinal("minecraft:hotbar"), None);
        // Velors armour ordinals are head..feet in slot order.
        assert_eq!(
            velors_items::equipment::ARMOR.map(|o| slot_names[o]),
            ["head", "chest", "legs", "feet"]
        );
    }

    #[test]
    fn item_abilities_delegate_to_velors() {
        assert!(item_can_perform("minecraft:diamond_sword", "sword_sweep"));
        assert!(item_can_perform("minecraft:wooden_sword", "sword_sweep"));
        assert!(!item_can_perform("minecraft:diamond_axe", "sword_sweep"));
        assert!(item_can_perform("minecraft:iron_shovel", "shovel_douse"));
        assert!(!item_can_perform("minecraft:iron_pickaxe", "shovel_douse"));
        for ability in ["shears_dig", "shears_harvest",
                        "shears_remove_armor", "shears_carve",
                        "shears_disarm", "shears_trim"] {
            assert!(item_can_perform("minecraft:shears", ability),
                    "{ability}");
            assert!(!item_can_perform("minecraft:stick", ability),
                    "{ability}");
        }
        assert!(item_can_perform("minecraft:fishing_rod",
                                 "fishing_rod_cast"));
        assert!(item_can_perform("minecraft:trident", "trident_throw"));
        assert!(item_can_perform("minecraft:brush", "brush_brush"));
        assert!(item_can_perform("minecraft:flint_and_steel",
                                 "firestarter_light"));
        assert!(item_can_perform("minecraft:fire_charge",
                                 "firestarter_light"));
        assert!(item_can_perform("minecraft:spyglass", "spyglass_scope"));
        assert!(!item_can_perform("minecraft:spyglass", "sword_sweep"));
        // Bare Bedrock spellings still pass (literal + tag branch)...
        assert!(item_can_perform("shears", "shears_harvest"));
        assert!(item_can_perform(":brush", "brush_brush"));
        assert!(item_can_perform("diamond_sword", "sword_sweep"));
        assert!(item_can_perform("iron_shovel", "shovel_douse"));
        // ...but a foreign namespace is a different item: the
        // wrapper must not erase it via short_name (regression:
        // `example:shears` passed every shears ability live).
        assert!(!item_can_perform("example:shears", "shears_harvest"));
        assert!(!item_can_perform("example:brush", "brush_brush"));
        assert!(!item_can_perform("example:diamond_sword", "sword_sweep"));
        assert!(!item_can_perform("example:iron_shovel", "shovel_douse"));
        assert!(!item_can_perform("minecraft:diamond_sword", "bogus"));
    }
}

// ---------------------------------------------------------------------------
// BH managed lane (items): tool/armor durability + anvil repair audit.
// Owners kept, not duplicated: the Bedrock max-durability table is
// `inventory::max_durability`, armor wear per hit is
// `inventory::armor_durability_loss`, per-action costs / Unbreaking /
// Mending are `gameplay::{durability_cost,apply_durability_damage,
// mending_repair}`, grid+grindstone combine is
// `crafting::repair_combine_remaining` /
// `gameplay::grindstone_repaired_damage`, and the 25%-per-unit anvil
// arithmetic is `gameplay::anvil_material_repair`. Gaps closed here:
// items.rs had no damageable/max/bar view of its own and no repair-
// material table at all (server.rs `repair_material` is private and
// wrong in places: wooden gear accepted only oak planks, turtle
// helmet named the Java id `minecraft:scute` instead of Bedrock
// `minecraft:turtle_scute`, and elytra/wolf-armor/shield/stone-
// blackstone were missing -- integrator should delegate to
// `is_repair_material` below). Velors owns the component rules:
// `durability::stack_max_damage`, `properties::{damageable,
// damage_bar,repairable}` are called directly; the local part is
// only the Bedrock component values fed to them, as with bundles.
// ---------------------------------------------------------------------------

/// Damageable gear shapes. Gating on shape matters:
/// `inventory::max_durability` matches by material prefix alone, so
/// it reports e.g. iron_ingot = 250 and diamond_block = 1561;
/// those are not damageable items and must read 0 here.
fn is_damageable_shape(short: &str) -> bool {
    tool_def(short).is_some()
        // armor_info special-cases turtle_helmet by full id only
        // (`minecraft:turtle_helmet`, 275); the short name misses
        // it and the helmet read as undamageable (0).
        || crate::inventory::armor_info(
            &format!("minecraft:{short}")).is_some()
        || matches!(short,
            "bow" | "crossbow" | "shield" | "elytra" | "fishing_rod"
            | "flint_and_steel" | "brush" | "carrot_on_a_stick"
            | "warped_fungus_on_a_stick" | "wolf_armor"
            // Bedrock-only damageables (no Java/Velors item):
            | "sparkler" | "glow_stick")
}

/// Bedrock max-durability values that differ from the
/// Java/Velors-shaped `inventory::max_durability` table, so
/// harmonization overrides them here (the catalog prototype
/// built by `velors_item_definition` carries these, and
/// `item_max_durability` reads them back through Velors).
/// Fishing rod: 384 BE vs 64 JE (wiki Durability, BE-only
/// value). Sparkler/glow stick: Bedrock-only, 100 each, and
/// absent from the inventory table entirely (read 0 before).
/// Brush stays 64: sources split between a BE 65 max and
/// 64 + Bedrock's generic one-extra-use bug, so no override
/// until BDS/phone evidence settles which the engine models.
/// NOTE for the inventory lane: `inventory::max_durability`
/// still returns 64 for fishing_rod and 0 for
/// sparkler/glow_stick, so the break threshold in
/// inventory/server does not yet match this catalog value.
fn bedrock_max_durability_override(short: &str) -> Option<i64> {
    match short {
        "fishing_rod" => Some(384),
        "sparkler" | "glow_stick" => Some(100),
        _ => None,
    }
}

/// Max durability (0 = not damageable), read through Velors
/// `durability::stack_max_damage` over the already-built Route B
/// catalog prototype (bare stack, non-blocking read). Catalog
/// miss or unbuilt catalog falls
/// back to `item_max_durability_catalog_free`, so renamed or
/// unknown ids keep the exact old table value, never 0-by-miss.
pub fn item_max_durability(item_name: &str) -> i32 {
    if foreign_namespace(item_name) {
        return 0;
    }
    let full = format!("minecraft:{}", short_name(item_name));
    // Non-blocking catalog read (see `item_catalog_if_built`);
    // unbuilt = catalog-free table value, proven equal by
    // `live_catalog_readers_match_catalog_free_table`.
    if let Some(catalog) =
        item_catalog_if_built().filter(|c| c.get(&full).is_some())
    {
        let stack = velors_items::items::ItemStack::new(&full, 1);
        return velors_items::durability::stack_max_damage(
            catalog, &stack) as i32;
    }
    item_max_durability_catalog_free(item_name)
}

/// Catalog-free form: the Bedrock table value carried as the
/// stack's `minecraft:max_damage` + explicit-zero
/// `minecraft:damage` components, read back through Velors
/// `durability::stack_max_damage` over an empty catalog.
/// `velors_item_definition` MUST use this form: it runs inside
/// the `item_catalog` OnceLock build, so calling the public
/// catalog-reading form there would re-enter the lock.
fn item_max_durability_catalog_free(item_name: &str) -> i32 {
    if foreign_namespace(item_name) {
        return 0;
    }
    let short = short_name(item_name);
    let max = if is_damageable_shape(short) {
        bedrock_max_durability_override(short)
            .unwrap_or_else(|| crate::inventory::max_durability(short))
    } else {
        0
    };
    let full = format!("minecraft:{short}");
    let mut stack = velors_items::items::ItemStack::new(&full, 1);
    if max > 0 {
        stack.data_mut().explicit_zero_damage = true;
        stack.data_mut().set_other(
            "minecraft:max_damage",
            Some(velors_core::nbt::Tag::Int(max as i32)));
    }
    let catalog = velors_items::items::Items::empty();
    velors_items::durability::stack_max_damage(&catalog, &stack) as i32
}

/// Bedrock `#minecraft:planks` membership (1.21.50, incl. bamboo
/// and pale oak): the tag Velors's repairable check resolves
/// wooden gear and shields against.
pub const PLANKS_TAG_MEMBERS: &[&str] = &[
    "minecraft:oak_planks", "minecraft:spruce_planks",
    "minecraft:birch_planks", "minecraft:jungle_planks",
    "minecraft:acacia_planks", "minecraft:dark_oak_planks",
    "minecraft:mangrove_planks", "minecraft:cherry_planks",
    "minecraft:bamboo_planks", "minecraft:crimson_planks",
    "minecraft:warped_planks", "minecraft:pale_oak_planks",
];

/// Anvil unit-repair materials for a gear item (vanilla
/// `minecraft:repairable` component): item ids, or the single
/// `#minecraft:planks` tag spec. Empty = no material repair
/// (bow/crossbow/shears/trident/... repair only by combining
/// or Mending). Shape-gated like `item_max_durability`, so
/// iron_ingot itself has no repair material.
pub fn repair_materials(item_name: &str) -> &'static [&'static str] {
    if foreign_namespace(item_name) {
        return &[];
    }
    let short = short_name(item_name);
    match short {
        "shield" => return &["#minecraft:planks"],
        "elytra" => return &["minecraft:phantom_membrane"],
        "turtle_helmet" => return &["minecraft:turtle_scute"],
        "wolf_armor" => return &["minecraft:armadillo_scute"],
        // Mace unit-repairs with breeze rods (it was listed as
        // combine/Mending-only, which is wrong in vanilla).
        "mace" => return &["minecraft:breeze_rod"],
        _ => {}
    }
    if tool_def(short).is_none()
        // Full id, as in is_damageable_shape: armor_info matches
        // turtle_helmet only as `minecraft:turtle_helmet`.
        && crate::inventory::armor_info(
            &format!("minecraft:{short}")).is_none()
    {
        return &[];
    }
    match short.split('_').next().unwrap_or("") {
        "wooden" => &["#minecraft:planks"],
        // Stone tools take cobbled deepslate and blackstone
        // as well as cobblestone.
        "stone" => &["minecraft:cobblestone",
                     "minecraft:cobbled_deepslate",
                     "minecraft:blackstone"],
        "iron" | "chainmail" => &["minecraft:iron_ingot"],
        "golden" => &["minecraft:gold_ingot"],
        "diamond" => &["minecraft:diamond"],
        "netherite" => &["minecraft:netherite_ingot"],
        "leather" => &["minecraft:leather"],
        _ => &[],
    }
}

/// Is `material` a valid anvil repair unit for `item_name`?
/// Direct Velors `properties::repairable` over the Bedrock
/// repairable component above; the `#minecraft:planks` tag
/// resolves through `PLANKS_TAG_MEMBERS`. A lone spec is fed in
/// the component's string form (the only form Velors resolves
/// tags in); several specs use the list form.
pub fn is_repair_material(item_name: &str, material: &str) -> bool {
    use velors_core::nbt::Tag;
    if foreign_namespace(material) {
        return false;
    }
    let specs = repair_materials(item_name);
    if specs.is_empty() {
        return false;
    }
    let items = if specs.len() == 1 {
        Tag::String(specs[0].into())
    } else {
        Tag::List(specs.iter()
            .map(|spec| Tag::String((*spec).into())).collect())
    };
    let component = Tag::compound([("items", items)]);
    let material = format!("minecraft:{}", short_name(material));
    velors_items::properties::repairable(
        &component, &material, |tag| {
            tag == "minecraft:planks"
                && PLANKS_TAG_MEMBERS.contains(&material.as_str())
        })
}

/// Anvil material repair end to end: material gate above, then
/// `gameplay::anvil_material_repair` (25% of max per unit, ceil,
/// 1 level per unit). Returns (units_consumed, new_damage,
/// level_cost); None when the material does not repair this item,
/// it is undamaged/not damageable, or no units are available.
pub fn anvil_repair_with_material(item_name: &str, damage: i32,
                                  material: &str,
                                  units_available: i32)
    -> Option<(i32, i32, i32)>
{
    if !is_repair_material(item_name, material) {
        return None;
    }
    let max = item_max_durability(item_name);
    let remaining = max - damage.clamp(0, max);
    let (used, restored, cost) =
        crate::inventory::gameplay::anvil_material_repair(
            max, remaining, units_available)?;
    Some((used, max - restored, cost))
}


// ---------------------------------------------------------------------------
// Smithing: netherite upgrade + armor trim, identity-preserving.
// ---------------------------------------------------------------------------
//
// Vanilla smithing transforms the BASE stack: enchantments,
// custom name, damage, existing trim and every other tag
// survive; only the item id changes (upgrade) or the `Trim`
// compound is written (trim). Building the output fresh from
// the recipe row -- what production `server::smithing_output`
// does today via the name-only `crafting::smithing_result` --
// eats all of that: the fresh stack_id orphans the enchants/
// rename/damage side maps keyed by the base's id, and meta/
// NBT reset to plain. Trim was worse: no recipe row matches
// a trim template and `crafting::trim_plan` has no caller,
// so the trim path was dead outright.
//
// `smithing_output_stack` is the single entry for both. The
// output IS the base identity (same stack_id/meta/NBT/
// bundle/block form, count 1): the caller must consume the
// base slot when delivering it, never keep both stacks.
// Adoption contract (header cont. 7): server lane switches
// `smithing_output` to this with the held base stack; until
// then integrator-ready only, NOT live / phone-verified.

/// Diamond pieces the netherite upgrade template accepts.
const NETHERITE_UPGRADE_PIECES: &[&str] = &[
    "sword", "pickaxe", "axe", "shovel", "hoe",
    "helmet", "chestplate", "leggings", "boots",
];

/// Netherite upgrade: template + diamond gear + netherite
/// ingot -> the same stack renamed `netherite_<piece>`.
/// Every identity field rides along verbatim (stack_id, so
/// the side maps survive; meta/damage; NBT incl. enchants/
/// name/existing trim; bundle; block form). None for any
/// wrong slot item or an empty base.
pub fn smithing_netherite_upgrade(
    template: &str,
    base: &crate::packets::ItemStack,
    addition: &str,
) -> Option<crate::packets::ItemStack> {
    // Namespace gate on all three slots (the trim arm is
    // gated inside velors `bedrock_armor_trim`): keying on
    // `short_name` alone let `example:diamond_sword` /
    // `example:netherite_ingot` / a foreign template upgrade
    // into a real `minecraft:netherite_*` stack.
    if foreign_namespace(template)
        || foreign_namespace(addition)
        || foreign_namespace(&base.name)
        || short_name(template)
            != "netherite_upgrade_smithing_template"
        || short_name(addition) != "netherite_ingot"
        || base.count <= 0
    {
        return None;
    }
    let piece = short_name(&base.name)
        .strip_prefix("diamond_")?;
    if !NETHERITE_UPGRADE_PIECES.contains(&piece) {
        return None;
    }
    let mut out = base.clone();
    out.name = format!("minecraft:netherite_{piece}");
    out.count = 1;
    Some(out)
}

/// The trim already on a stack, as (pattern, material).
/// None = untrimmed (or NBT we cannot read -- callers that
/// must not flatten refuse on malformed NBT themselves,
/// as `smithing_armor_trim` does). The `Trim` component's
/// Bedrock read side is owned by velors_items::item_data;
/// this adapter only supplies the wire stack's NBT bytes.
pub fn armor_trim_of(stack: &crate::packets::ItemStack)
    -> Option<(String, String)>
{
    velors_items::item_data::bedrock_armor_trim_of(
        stack.nbt.as_deref())
}

/// Armor trim: trim template + trimmable armor + trim
/// material -> the same stack with its `Trim` compound
/// written (replacing any previous trim; every other tag
/// and identity field verbatim). Vanilla refuses re-applying
/// the identical pattern+material, and so does this.
/// Malformed base NBT refuses rather than flattening.
pub fn smithing_armor_trim(
    template: &str,
    base: &crate::packets::ItemStack,
    addition: &str,
) -> Option<crate::packets::ItemStack> {
    if base.count <= 0 {
        return None;
    }
    // Trim pattern/material/trimmable validation, the `Trim`
    // entry wire bytes, its read-back and its splice are owned
    // by velors_items::item_data (the `minecraft:trim`
    // component module); this adapter only supplies the held
    // base stack and keeps its identity.
    let (pattern, material) =
        velors_items::item_data::bedrock_armor_trim(
            template, &base.name, addition)?;
    if armor_trim_of(base)
        == Some((pattern.to_string(), material.to_string()))
    {
        return None;
    }
    // Wire shape and splice owned by item_data (malformed
    // base NBT refuses there, never flattens).
    let nbt = velors_items::item_data::bedrock_splice_armor_trim(
        base.nbt.as_deref(), pattern, material)?;
    let mut out = base.clone();
    out.count = 1;
    out.nbt = Some(nbt);
    Some(out)
}

/// The one smithing-table output entry: netherite upgrade
/// or armor trim, whichever the template names, always as
/// a clone of the held base stack (identity intact). None
/// = no smithing result for these three slots.
pub fn smithing_output_stack(
    template: &str,
    base: &crate::packets::ItemStack,
    addition: &str,
) -> Option<crate::packets::ItemStack> {
    smithing_netherite_upgrade(template, base, addition)
        .or_else(|| smithing_armor_trim(template, base, addition))
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_items_smithing_identity {
    use super::*;
    use crate::packets::ItemStack;

    fn flavoured(name: &str) -> ItemStack {
        // Root compound: Damage int + display{Name} -- the
        // shape server side-NBT writes -- plus stack fields.
        let mut nbt = vec![0x0A, 0x00, 0x00];
        nbt.push(0x03);
        nbt.extend_from_slice(&6u16.to_le_bytes());
        nbt.extend_from_slice(b"Damage");
        nbt.extend_from_slice(&37i32.to_le_bytes());
        nbt.push(0x0A);
        nbt.extend_from_slice(&7u16.to_le_bytes());
        nbt.extend_from_slice(b"display");
        nbt.push(0x08);
        nbt.extend_from_slice(&4u16.to_le_bytes());
        nbt.extend_from_slice(b"Name");
        nbt.extend_from_slice(&5u16.to_le_bytes());
        nbt.extend_from_slice(b"Excal");
        nbt.push(0x00);
        nbt.push(0x00);
        let mut stack = ItemStack::new(name, 1, 37);
        stack.nbt = Some(nbt);
        stack.block_runtime_id = 4242;
        stack
    }

    #[test]
    fn netherite_upgrade_keeps_base_identity() {
        for piece in NETHERITE_UPGRADE_PIECES {
            let base = flavoured(
                &format!("minecraft:diamond_{piece}"));
            let out = smithing_output_stack(
                "minecraft:netherite_upgrade_smithing_template",
                &base, "minecraft:netherite_ingot").unwrap();
            assert_eq!(out.name,
                format!("minecraft:netherite_{piece}"));
            assert_eq!(out.count, 1);
            // Identity: same stack_id (side maps), meta,
            // NBT bytes and block form -- not a fresh stack.
            assert_eq!(out.stack_id, base.stack_id);
            assert_eq!(out.meta, base.meta);
            assert_eq!(out.nbt, base.nbt);
            assert_eq!(out.block_runtime_id,
                       base.block_runtime_id);
        }
        // An existing trim survives the upgrade.
        let chest = flavoured("minecraft:diamond_chestplate");
        let trimmed = smithing_armor_trim(
            "minecraft:sentry_armor_trim_smithing_template",
            &chest, "minecraft:gold_ingot").unwrap();
        let upgraded = smithing_netherite_upgrade(
            "netherite_upgrade_smithing_template",
            &trimmed, "netherite_ingot").unwrap();
        assert_eq!(upgraded.name,
                   "minecraft:netherite_chestplate");
        assert_eq!(armor_trim_of(&upgraded),
                   Some(("sentry".into(), "gold".into())));
        assert_eq!(upgraded.stack_id, chest.stack_id);
    }

    #[test]
    fn netherite_upgrade_refuses_wrong_slots() {
        let sword = flavoured("minecraft:diamond_sword");
        for (template, addition) in [
            ("minecraft:sentry_armor_trim_smithing_template",
             "minecraft:netherite_ingot"),
            ("minecraft:netherite_upgrade_smithing_template",
             "minecraft:diamond"),
            ("minecraft:netherite_upgrade_smithing_template",
             "minecraft:netherite_scrap"),
        ] {
            assert!(smithing_netherite_upgrade(
                template, &sword, addition).is_none(),
                "{template} + {addition}");
        }
        for base_name in ["minecraft:iron_sword",
                          "minecraft:netherite_sword",
                          "minecraft:diamond",
                          "minecraft:diamond_horse_armor"] {
            assert!(smithing_netherite_upgrade(
                "netherite_upgrade_smithing_template",
                &flavoured(base_name),
                "netherite_ingot").is_none(), "{base_name}");
        }
        // Foreign namespace in any slot is a different item,
        // never a vanilla upgrade (bare / `:path` /
        // `minecraft:path` above still resolve).
        for (template, base_name, addition) in [
            ("example:netherite_upgrade_smithing_template",
             "minecraft:diamond_sword", "minecraft:netherite_ingot"),
            ("minecraft:netherite_upgrade_smithing_template",
             "example:diamond_sword", "minecraft:netherite_ingot"),
            ("minecraft:netherite_upgrade_smithing_template",
             "minecraft:diamond_sword", "example:netherite_ingot"),
        ] {
            assert!(smithing_output_stack(
                template, &flavoured(base_name), addition)
                .is_none(), "{template} + {base_name} + {addition}");
        }
    }

    #[test]
    fn armor_trim_writes_trim_and_keeps_identity() {
        let base = flavoured("minecraft:iron_helmet");
        let out = smithing_output_stack(
            "minecraft:ward_armor_trim_smithing_template",
            &base, "minecraft:amethyst_shard").unwrap();
        assert_eq!(out.name, base.name);
        assert_eq!(out.count, 1);
        assert_eq!(out.stack_id, base.stack_id);
        assert_eq!(out.meta, base.meta);
        assert_eq!(armor_trim_of(&out),
                   Some(("ward".into(), "amethyst".into())));
        // Pre-existing tags ride along byte-for-byte: the
        // output NBT is the base NBT with Trim inserted
        // before the root terminator, nothing rewritten.
        let base_nbt = base.nbt.as_ref().unwrap();
        let out_nbt = out.nbt.as_ref().unwrap();
        assert_eq!(&out_nbt[..base_nbt.len() - 1],
                   &base_nbt[..base_nbt.len() - 1]);
        assert_eq!(out_nbt.last(), Some(&0x00));
        // Plain armor (no NBT) trims too, incl. turtle.
        let plain = ItemStack::new(
            "minecraft:turtle_helmet", 1, 0);
        let out = smithing_armor_trim(
            "flow_armor_trim_smithing_template",
            &plain, "resin_brick").unwrap();
        assert_eq!(armor_trim_of(&out),
                   Some(("flow".into(), "resin".into())));
        assert_eq!(out.stack_id, plain.stack_id);
    }

    #[test]
    fn armor_trim_replaces_and_refuses_noops() {
        let base = flavoured("minecraft:diamond_boots");
        let once = smithing_armor_trim(
            "sentry_armor_trim_smithing_template",
            &base, "gold_ingot").unwrap();
        // Identical pattern+material: vanilla no-result.
        assert!(smithing_armor_trim(
            "sentry_armor_trim_smithing_template",
            &once, "gold_ingot").is_none());
        // A different trim replaces, keeping other tags.
        let twice = smithing_armor_trim(
            "bolt_armor_trim_smithing_template",
            &once, "copper_ingot").unwrap();
        assert_eq!(armor_trim_of(&twice),
                   Some(("bolt".into(), "copper".into())));
        assert_eq!(twice.stack_id, base.stack_id);
        let bytes = twice.nbt.as_ref().unwrap();
        assert!(bytes.windows(6).any(|w| w == &b"Damage"[..]));
        assert!(bytes.windows(5).any(|w| w == &b"Excal"[..]));
        assert!(!bytes.windows(6).any(|w| w == &b"sentry"[..]));
    }

    #[test]
    fn armor_trim_refuses_wrong_slots_and_bad_nbt() {
        let helmet = flavoured("minecraft:iron_helmet");
        for (template, addition) in [
            ("minecraft:unknown_armor_trim_smithing_template",
             "minecraft:gold_ingot"),
            ("minecraft:sentry_armor_trim_smithing_template",
             "minecraft:stick"),
            ("minecraft:netherite_upgrade_smithing_template",
             "minecraft:gold_ingot"),
        ] {
            assert!(smithing_armor_trim(
                template, &helmet, addition).is_none(),
                "{template} + {addition}");
        }
        for base_name in ["minecraft:iron_sword",
                          "minecraft:wolf_armor",
                          "minecraft:elytra"] {
            assert!(smithing_armor_trim(
                "sentry_armor_trim_smithing_template",
                &flavoured(base_name),
                "gold_ingot").is_none(), "{base_name}");
        }
        // Malformed NBT refuses instead of flattening.
        let mut broken = flavoured("minecraft:iron_helmet");
        broken.nbt = Some(vec![0x0A, 0x00, 0x00, 0x08, 0x05]);
        assert!(smithing_armor_trim(
            "sentry_armor_trim_smithing_template",
            &broken, "gold_ingot").is_none());
        // Every pattern x a material resolves.
        for pattern in velors_items::item_data::BEDROCK_ARMOR_TRIM_PATTERNS {
            assert!(smithing_armor_trim(
                &format!(
                    "minecraft:{pattern}_armor_trim_smithing_template"),
                &helmet, "minecraft:quartz").is_some(),
                "{pattern}");
        }
    }
}

// ---------------------------------------------------------------------------
// BH lane (items): unified item definition / use projection.
// Server eat/drink call `consumable_plan` (6 sites, see
// file header for the adoption contract), totem calls
// `velors_death_protection`, and the Route B catalog
// below is borrowed live by entities (see its header).
// Candidate only, not phone-verified.
// Honest boundary: the vendored crate carries no item *definitions*
// (those are the external `items.json` default-component report a
// loaded `Items` catalog reads; none ships in this repo and
// `Items::empty()` has no prototypes). So definitions stay
// Bedrock-boundary data in the tables above, projected here into
// Velors's own `ItemInfo` shape; every *rule* over them --
// cooldown component/group/ticks, mining/weapon wear, shield
// disable, durability capacity/bar/repair, bundle weight, mining
// speed/progress, use-animation decoding -- runs in
// velors-items/velors-world, not in a local restatement.
// Checklist: BH04 (velors-items called for use/durability),
// BH69 (cooldowns), BH71 (tools/shield), BH77 (bundle), BH82
// (food), BH79 (horn/spyglass/brush use). None phone-verified.
// ---------------------------------------------------------------------------

/// One `apply_effects` entry in Velors's consumable codec
/// shape, grouped by probability (Velors applies one roll per
/// entry, so effects sharing a chance must share an entry --
/// pufferfish's three effects are one 100% entry, rotten
/// flesh's hunger a single 80% entry).
fn consumable_effect_entries(effects: &[FoodEffect])
    -> Vec<serde_json::Value>
{
    let mut entries: Vec<serde_json::Value> = Vec::new();
    for fx in effects {
        let spec = serde_json::json!({
            "id": format!("minecraft:{}", fx.effect),
            "duration": fx.duration_ticks,
            "amplifier": fx.amplifier,
        });
        match entries.iter_mut().find(|e| {
            e["probability"].as_f64() == Some(fx.chance)
        }) {
            Some(entry) => entry["effects"].as_array_mut()
                .expect("effects array").push(spec),
            None => entries.push(serde_json::json!({
                "type": "minecraft:apply_effects",
                "probability": fx.chance,
                "effects": [spec],
            })),
        }
    }
    entries
}

/// Decode a Bedrock-boundary consumable through Velors
/// `items::parse_consumable` (the vendored `Consumable.CODEC`
/// boundary): Velors owns animation decoding, the eat-sound
/// default, particle flag and ordered `on_consume_effects`
/// decoding; only seconds/animation-name/sound/effects are
/// Bedrock values supplied here. A decode failure is a bug in
/// the tables above, never user input, so it panics loudly
/// instead of silently dropping the component.
fn decode_consumable(seconds: f64, animation: &str,
                     effects: Vec<serde_json::Value>)
    -> velors_items::items::ItemConsumable
{
    let drink = animation == "drink";
    let mut component = serde_json::json!({
        "consume_seconds": seconds,
        "animation": animation,
        // Drinking spawns no item particles in vanilla.
        "has_consume_particles": !drink,
        "on_consume_effects": effects,
    });
    if drink {
        component["sound"] =
            serde_json::json!("minecraft:entity.generic.drink");
    }
    velors_items::items::parse_consumable(&component)
        .expect("Bedrock consumable table decodes in Velors")
}

/// The item's `minecraft:consumable` definition, projected
/// through Velors `items::parse_consumable` from the local
/// Bedrock tables. This is the projection layer under
/// `consumable_plan` (the production entry, see file
/// header); zero callers outside this file. Nutrition/
/// gate/remainder ride in the plan, not here
/// (docs/CONSUMABLE_ADOPTION_SPEC.md).
/// Every food/drink in `food_def` (eat 32t, dried kelp 16t,
/// honey 40t drink, milk clear-all, honey remove-poison,
/// chorus teleport diameter 16 = +-8 blocks), drinkable
/// `potion` and `ominous_bottle` at their meta-0 prototype.
/// Splash/lingering potions are thrown, not consumed: None.
/// Meta-carrying variants: `velors_consumable_meta`;
/// suspicious stew's flower effect: `suspicious_stew_consumable`.
pub fn velors_consumable(item_name: &str)
    -> Option<velors_items::items::ItemConsumable>
{
    velors_consumable_meta(item_name, 0)
}

/// `velors_consumable` for the stack's meta/aux: potion aux
/// selects the kind (primary + turtle-master secondary effect,
/// drink duration), ominous-bottle meta 0..4 the Bad Omen
/// amplifier. Other items ignore meta (their consumable, if
/// any, is meta-independent).
pub fn velors_consumable_meta(item_name: &str, meta: u32)
    -> Option<velors_items::items::ItemConsumable>
{
    // Namespace gate before the short-keyed potion /
    // ominous arms below (the food arm is gated inside
    // food_def, but it is fed the stripped short here).
    if foreign_namespace(item_name) {
        return None;
    }
    let short = short_name(item_name);
    if let Some(def) = food_def(short) {
        let mut effects = Vec::new();
        if def.clears_all_effects {
            effects.push(serde_json::json!(
                {"type": "minecraft:clear_all_effects"}));
        }
        if def.clears_poison {
            effects.push(serde_json::json!({
                "type": "minecraft:remove_effects",
                "effects": ["minecraft:poison"],
            }));
        }
        effects.extend(consumable_effect_entries(def.effects));
        if def.teleports {
            effects.push(serde_json::json!({
                "type": "minecraft:teleport_randomly",
                "diameter": 16.0,
            }));
        }
        let drink = matches!(short, "milk_bucket" | "honey_bottle");
        return Some(decode_consumable(
            def.eat_ticks as f64 / 20.0,
            if drink { "drink" } else { "eat" }, effects));
    }
    match short {
        "potion" => {
            // Unknown aux refuses: None, never water.
            let def = potion_def_from_aux(meta)?;
            let mut specs = Vec::new();
            if let Some(effect) = def.effect {
                specs.push(FoodEffect {
                    effect, amplifier: def.amplifier,
                    duration_ticks: def.duration_ticks, chance: 1.0,
                });
            }
            if let Some((effect, amplifier, duration_ticks)) =
                potion_secondary_effect(def.kind)
            {
                specs.push(FoodEffect {
                    effect, amplifier, duration_ticks, chance: 1.0,
                });
            }
            Some(decode_consumable(1.6, "drink",
                consumable_effect_entries(&specs)))
        }
        // Meta-only form is the Bad Omen prototype; the Trial
        // Omen variant needs the near-trial-spawner fact, which
        // only the server knows at drink completion -- use
        // `velors_consumable_for_use` there, never guess it here.
        "ominous_bottle" => Some(
            velors_consumable_ominous_bottle(meta, false)),
        _ => None,
    }
}

/// Suspicious stew as actually eaten: the base stew consumable
/// plus the flower's effect (`suspicious_stew_effect`), decoded
/// through Velors like every other consumable. Unknown flower
/// still eats as plain stew (vanilla: no effect), so this
/// always returns the stew component.
pub fn suspicious_stew_consumable(flower: &str)
    -> velors_items::items::ItemConsumable
{
    suspicious_stew_consumable_effect(
        suspicious_stew_effect(flower))
}

/// Stew consumable from an already-resolved effect (the
/// aux-carrier path resolves through
/// `flowers::stew_aux_effect`, the flower path through
/// `suspicious_stew_effect`; both are the same Velors
/// `flowers::stew_effect` values).
fn suspicious_stew_consumable_effect(fx: Option<FoodEffect>)
    -> velors_items::items::ItemConsumable
{
    let def = food_def("suspicious_stew").expect("stew is food");
    let effects = fx.map_or_else(Vec::new, |fx| {
        consumable_effect_entries(&[fx])
    });
    decode_consumable(def.eat_ticks as f64 / 20.0, "eat", effects)
}

/// Totem `minecraft:death_protection` effects, projected
/// through Velors `items::parse_death_effects`. Server
/// totem rescue calls this projection (candidate, not
/// phone-verified); its clear-all-first order is a behaviour
/// change vs the old local `totem_effects()` rescue, which
/// cleared nothing -- surface it, do not hide it.
/// Clear-all first (Velors's totem order), then the Bedrock
/// totem effects (Regen II 40s; Java/Velors's 45s does not
/// apply here). None for non-totems.
pub fn velors_death_protection(item_name: &str)
    -> Option<Vec<velors_items::items::ConsumeEffect>>
{
    if foreign_namespace(item_name)
        || short_name(item_name) != "totem_of_undying" {
        return None;
    }
    let mut death_effects = vec![serde_json::json!(
        {"type": "minecraft:clear_all_effects"})];
    death_effects.extend(consumable_effect_entries(FX_TOTEM));
    Some(velors_items::items::parse_death_effects(
        &serde_json::json!({"death_effects": death_effects}))
        .expect("Bedrock totem table decodes in Velors"))
}


/// Ominous-bottle consumable with the trial-chamber fact the
/// meta-only prototype cannot know: Trial Omen
/// `15*60*20*(meta+1)` ticks near a trial spawner, else Bad
/// Omen 100 min (`ominous_bottle_effect`). The server must
/// evaluate `near_trial_spawner` at drink completion, as live
/// code does today; this projection only encodes the result.
pub fn velors_consumable_ominous_bottle(
    meta: u32, near_trial_spawner: bool,
) -> velors_items::items::ItemConsumable {
    let (effect, amplifier, duration_ticks) =
        ominous_bottle_effect(meta, near_trial_spawner);
    decode_consumable(1.6, "drink",
        consumable_effect_entries(&[FoodEffect {
            effect, amplifier, duration_ticks, chance: 1.0,
        }]))
}

/// Consumable for one held stack: like
/// `velors_consumable_meta`, plus the ominous bottle's Trial
/// Omen variant. Unknown potion aux is `None` -- the caller
/// must refuse to start drinking, not drink water
/// (`potion_def_from_aux`). Internal layer only:
/// production goes through `consumable_plan` below, which
/// is what server.rs calls (6 sites, see file header).
pub fn velors_consumable_for_use(
    item_name: &str, meta: u32, near_trial_spawner: bool,
) -> Option<velors_items::items::ItemConsumable> {
    if !foreign_namespace(item_name)
        && short_name(item_name) == "ominous_bottle" {
        return Some(velors_consumable_ominous_bottle(
            meta, near_trial_spawner));
    }
    velors_consumable_meta(item_name, meta)
}

/// Instant potion effect ids: projected as duration-0
/// `apply_effects` specs, but the server applier must route
/// them to its instant heal/harm logic, never to a timed
/// effect application with duration 0 (adoption option A,
/// docs/CONSUMABLE_ADOPTION_SPEC.md).
pub fn is_instant_consume_effect(effect_id: &str) -> bool {
    matches!(short_name(effect_id),
             "instant_health" | "instant_damage")
}

/// One-call consume bundle: the Velors-decoded consumable
/// plus everything the component does not carry --
/// nutrition/always-edible gate (`food`), use remainder
/// (bowl/bottle/bucket), use cooldown (chorus 20t, else 0
/// for consumables), and the instant-effect specs to route
/// separately (never a duration-0 timed application).
///
/// Adoption contract (wave 5; server.rs is the only
/// production caller, 6 sites, candidate not
/// phone-verified):
/// 1. Build at use start for `ticks`/`animation`; rebuild
///    at completion for effects/remainder/cooldown,
///    evaluating `near_trial_spawner` only at completion
///    (ominous Trial-vs-Bad Omen is decided there).
/// 2. `None` at potion-drink start = refuse the drink
///    (unknown aux, `potion_def_from_aux`); never fall
///    back to 32t water. Food start may fall back to the
///    local `eat_ticks` only when the item is a known
///    food with no consumable -- not for potions.
/// 3. Remainder + cooldown come from the plan; instant
///    specs route to instant heal/harm.
/// Still owed (server.rs lane, not this file):
/// 4. Snapshot meta in the eating state instead of
///    re-decoding `potion#<aux>` / `ominous#<meta>`
///    strings at completion (works today, fragile).
/// 5. Suspicious stew: the Bedrock carrier is the stack
///    aux (`flowers::STEW_AUX_FLOWERS`, read here for the
///    full meta 0..=12; crafting sets the output meta
///    from `flowers::stew_flower_aux`, and the server
///    passes the held stack's real meta at eat
///    completion). Aux 0 is poppy, a real vanilla form
///    (there is no plain suspicious stew), so it resolves
///    like every other aux; the side-map flower, when
///    present, still wins over the aux.
#[derive(Clone, Debug)]
pub struct ConsumablePlan {
    pub consumable: velors_items::items::ItemConsumable,
    /// Held-use duration from Velors `item_use_catalog`
    /// (`bedrock_use_duration` over the consumable seconds),
    /// widened for server tick arithmetic.
    pub ticks: i64,
    pub animation: velors_core::use_animation::UseAnimation,
    /// Local food row (nutrition, gate, returns); `None` for
    /// potion/ominous drinks, which feed nothing.
    pub food: Option<FoodDef>,
    pub use_remainder: Option<String>,
    /// (effect id, amplifier) instant specs inside
    /// `consumable.effects`, in order; empty for food.
    pub instant_effects: Vec<(String, i32)>,
    /// Cooldown to start on completion (`use_cooldown_ticks`
    /// for this item; chorus fruit 20, other consumables 0).
    pub use_cooldown_ticks: i64,
}

pub fn consumable_plan(
    item_name: &str, meta: u32, near_trial_spawner: bool,
) -> Option<ConsumablePlan> {
    consumable_plan_with_flower(
        item_name, meta, near_trial_spawner, None)
}

/// `consumable_plan` plus suspicious stew's flower effect:
/// `flower` is honoured only for `suspicious_stew` (unknown
/// flower = plain stew); ignored for every other item.
/// With no flower, a stew meta/aux of 0..=12 reads its
/// effect off the Bedrock aux carrier
/// (`flowers::stew_aux_effect`), so loot/give stew eats
/// with its effect: the server passes the held stack's
/// real meta at eat completion, and crafting/mooshroom
/// outputs carry the aux on the stack. Aux 0 is poppy
/// (night vision) exactly as in vanilla -- there is no
/// plain suspicious stew form for meta 0 to mean, and a
/// crafted poppy stew's side-map flower resolves to the
/// same effect. Past aux 12 there is no form and no
/// guessed effect. Not phone-verified. Unknown
/// potion aux still refuses here exactly as in
/// `consumable_plan`.
pub fn consumable_plan_with_flower(
    item_name: &str, meta: u32, near_trial_spawner: bool,
    flower: Option<&str>,
) -> Option<ConsumablePlan> {
    // Namespace gate: the stew arms below key on the
    // stripped short, so `example:suspicious_stew`
    // would eat (with a flower effect) without this.
    if foreign_namespace(item_name) {
        return None;
    }
    // Aux carrier resolves through Velors's
    // `flowers::stew_aux_effect` directly (effect id +
    // ticks), not via a local flower table.
    let aux_effect = if flower.is_none()
        && short_name(item_name) == "suspicious_stew" {
        velors_items::flowers::stew_aux_effect(meta)
            .map(|(effect, ticks)| FoodEffect {
                effect: short_name(effect),
                amplifier: 0,
                duration_ticks: i64::from(ticks),
                chance: 1.0,
            })
    } else {
        None
    };
    let consumable = match (short_name(item_name), flower,
                            aux_effect) {
        ("suspicious_stew", Some(flower), _) =>
            suspicious_stew_consumable(flower),
        ("suspicious_stew", None, Some(fx)) =>
            suspicious_stew_consumable_effect(Some(fx)),
        _ => velors_consumable_for_use(
            item_name, meta, near_trial_spawner)?,
    };
    let short = short_name(item_name);
    let food = food_def(short);
    let use_remainder = food
        .and_then(|d| d.returns)
        .map(str::to_string)
        .or_else(|| matches!(short, "potion" | "ominous_bottle")
            .then(|| "minecraft:glass_bottle".to_string()));
    let mut instant_effects = Vec::new();
    for effect in &consumable.effects {
        if let velors_items::items::ConsumeEffect::ApplyEffects {
            effects, ..
        } = effect {
            for spec in effects {
                if spec.duration == 0
                    && is_instant_consume_effect(&spec.id)
                {
                    instant_effects.push(
                        (spec.id.clone(), spec.amplifier));
                }
            }
        }
    }
    Some(ConsumablePlan {
        ticks: i64::from(
            velors_world::item_use_catalog::bedrock_use_duration(
                short,
                velors_world::item_use_catalog::UseComponents {
                    consume_seconds: Some(consumable.seconds),
                    ..Default::default()
                },
            ),
        ),
        animation: consumable.animation,
        consumable,
        food,
        use_remainder,
        instant_effects,
        use_cooldown_ticks: use_cooldown_ticks(short),
    })
}

/// Kinetic-weapon pose timing for an item, selected by Velors
/// `kinetic_weapon::UseTiming::of_stack` over the catalog
/// prototype timing (`ItemInfo::kinetic_timing`) and any stack
/// patch. None for every vanilla Bedrock 766 item (the spear
/// carrying `minecraft:kinetic_weapon` is post-1.21.50); live
/// for a spear-family prototype/stack carrying the component.
pub fn kinetic_use_timing(item_name: &str)
    -> Option<velors_items::kinetic_weapon::UseTiming>
{
    // Foreign namespace (`example:iron_spear`) is not the
    // vanilla spear: the catalog lookup below keys
    // `minecraft:{short}`, so without this gate a foreign
    // spear would borrow the vanilla prototype's timing
    // (live: the server held-use arm reads this).
    if foreign_namespace(item_name) {
        return None;
    }
    let short = short_name(item_name);
    // Same catalog laziness as `item_can_perform`: only the
    // spear family carries `minecraft:kinetic_weapon`
    // (post-1.21.50), and no catalog prototype projected here
    // sets `kinetic_timing` for any other item, so a
    // non-spear item's timing is None without touching the
    // `ITEM_CATALOG` OnceLock (whose build must never be
    // triggered, let alone re-entered, by a held-use check
    // for an item that cannot carry the component). Spear
    // names keep the exact catalog path below.
    if short != "spear" && !short.ends_with("_spear") {
        return None;
    }
    let full = format!("minecraft:{short}");
    let prototype =
        item_catalog_if_built()?.get(&full)?.kinetic_timing;
    let stack = velors_items::items::ItemStack::new(&full, 1);
    velors_items::kinetic_weapon::UseTiming::of_stack(
        &stack, prototype)
}

/// Kinetic-weapon component presence for an item, Velors's
/// `carries_component` read through
/// `kinetic_weapon::UseTiming::present_on_stack`: the catalog
/// prototype carries it when its component list names it (even
/// if the timing did not decode) or a timing was projected.
/// This presence, not a decodable timing, is what Velors's
/// `getUseDuration` gives the 72000 hold; the spear pose in
/// `item_use_animation` still needs the timing itself.
pub fn kinetic_present(item_name: &str) -> bool {
    // Same foreign-namespace gate as `kinetic_use_timing`:
    // presence must not be borrowed from the vanilla
    // `minecraft:{short}` prototype either.
    if foreign_namespace(item_name) {
        return false;
    }
    let short = short_name(item_name);
    // Same spear-family gate as `kinetic_use_timing`: no
    // non-spear prototype projected here carries the
    // component or a timing, so presence is false without
    // triggering the `ITEM_CATALOG` build.
    if short != "spear" && !short.ends_with("_spear") {
        return false;
    }
    let full = format!("minecraft:{short}");
    let Some(info) =
        item_catalog_if_built().and_then(|c| c.get(&full))
    else {
        return false;
    };
    let prototype_present = info.kinetic_timing.is_some()
        || info.components.iter()
            .any(|c| c == "minecraft:kinetic_weapon");
    let stack = velors_items::items::ItemStack::new(&full, 1);
    velors_items::kinetic_weapon::UseTiming::present_on_stack(
        &stack, prototype_present)
}

/// Held-use animation for an item. Consumables answer from
/// their Velors component (`velors_consumable.animation`,
/// itself decoded by Velors `use_animation`); the remaining
/// held uses (bow / crossbow / trident / shield-block /
/// spyglass / goat horn / brush / bundle) classify by vanilla
/// identity through Velors
/// `use_animation::bedrock_held_use_animation`.
/// `UseAnimation::None` for instant-use items.
pub fn item_use_animation(item_name: &str)
    -> velors_core::use_animation::UseAnimation
{
    if let Some(consumable) = velors_consumable(item_name) {
        return consumable.animation;
    }
    // A kinetic weapon holds its spear pose while used
    // (Velors `UseAnimation::Spear`); without this arm such
    // an item classified as no held use at all.
    if kinetic_use_timing(item_name).is_some() {
        return velors_core::use_animation::UseAnimation::Spear;
    }
    // Vanilla-identity slice owned by velors-items; only the
    // vanilla namespace classifies, so `custom:bow` and friends
    // do not acquire the vanilla pose by short name.
    velors_items::use_animation::bedrock_held_use_animation(item_name)
}

/// Full held-use duration in ticks (`ItemStack.getUseDuration`),
/// owned by Velors `item_use_catalog::bedrock_use_duration` over
/// the Bedrock component facts resolved here: consumable seconds,
/// the shield preset's `blocks_attacks` delay, kinetic-weapon
/// presence, and the goat horn's catalog instrument seconds.
/// Bow/crossbow/trident/shield/kinetic hold 72000, bundle/brush
/// 200, spyglass 1200, horn 140, consumables their seconds x 20,
/// everything else 0. No local duration table remains here.
pub fn item_use_duration(item_name: &str) -> i64 {
    // Foreign namespace (`example:bow`) is a plain item,
    // never the vanilla held use: Velors gates the
    // namespace itself, but only over the full name --
    // this wrapper resolved the shield/horn/kinetic
    // components by `short_name` and passed the short
    // name on, erasing the namespace, so `example:bow`
    // held 72000, `example:spyglass` 1200 and
    // `example:goat_horn` the vanilla instrument 140.
    if foreign_namespace(item_name) {
        return 0;
    }
    let short = short_name(item_name);
    let defaults = velors_world::item_use_catalog::UseComponents {
        consume_seconds: velors_consumable(item_name)
            .map(|c| c.seconds),
        block_delay_seconds: (short == "shield")
            .then(|| shield_rules().delay_seconds),
        kinetic_weapon: kinetic_present(item_name),
        instrument_seconds: (short == "goat_horn").then(|| {
            // Non-blocking (see `item_catalog_if_built`): a
            // held-use check must not trigger/queue behind the
            // catalog build. Unbuilt, Velors's own instrument
            // definition (variant 0, the bare-stack default)
            // gives the same seconds the catalog would.
            let stack = velors_items::items::ItemStack::new(
                "minecraft:goat_horn", 1);
            item_catalog_if_built()
                .and_then(|catalog| catalog.instrument(&stack))
                .map(|instrument| instrument.use_duration)
                .or_else(|| {
                    velors_items::items::goat_horn_use_duration_ticks(0)
                        .map(|ticks| ticks as f32 / 20.0)
                })
        }).flatten(),
        ..Default::default()
    };
    i64::from(velors_world::item_use_catalog::bedrock_use_duration(
        short, defaults))
}

/// `ItemStack.useOnRelease`: only the crossbow, owned by Velors
/// `item_use_catalog::bedrock_use_on_release`.
pub fn item_use_on_release(item_name: &str) -> bool {
    // Pass the name through raw (same boundary as
    // `item_can_perform`): Velors gates the namespace
    // itself, but rebuilding the short name here erased
    // it, so `example:crossbow` released like vanilla.
    velors_world::item_use_catalog::bedrock_use_on_release(
        item_name)
}

/// Fixed held-use duration in ticks where vanilla has one:
/// consumables (food 32, dried kelp 16, honey 40,
/// potion/ominous drink 32) and kinetic weapons (72000 hold),
/// read through `item_use_duration`. None for
/// indefinite/instant uses (bow, shield, spyglass,
/// splash/lingering throw, horn -- the horn's 140t is its
/// use *cooldown*, BH69).
pub fn item_use_ticks(item_name: &str) -> Option<i64> {
    let fixed = velors_consumable(item_name).is_some()
        || kinetic_present(item_name);
    fixed.then(|| item_use_duration(item_name))
}

/// Durability lost hitting an entity with a `weapon`-component
/// item (sword/axe/trident/mace: 1), read through Velors
/// `Items::weapon_damage` over the Bedrock weapon component.
/// None = no weapon component (digging tools still cost 2 on
/// hit -- that rule is `gameplay::durability_cost`'s, kept).
pub fn weapon_hit_wear(item_name: &str) -> Option<i32> {
    // Live catalog first (bare stack, prototype
    // `weapon_damage`); miss falls back to the catalog-free
    // injected-component read. `is_weapon_item` runs in both
    // forms, so a catalog entry alone never makes a digging
    // tool a weapon. Gate on the FULL name first:
    // is_weapon_item takes the stripped short, so
    // example:iron_sword wore like a vanilla sword.
    if foreign_namespace(item_name) {
        return None;
    }
    let short = short_name(item_name);
    if !is_weapon_item(short) {
        return None;
    }
    let full = format!("minecraft:{short}");
    // Non-blocking catalog read (see `item_catalog_if_built`);
    // unbuilt = catalog-free injected-component read below.
    if let Some(catalog) =
        item_catalog_if_built().filter(|c| c.get(&full).is_some())
    {
        let stack = velors_items::items::ItemStack::new(&full, 1);
        return catalog.weapon_damage(&stack)
            .map(|wear| wear as i32);
    }
    weapon_hit_wear_catalog_free(item_name)
}

/// Catalog-free form of `weapon_hit_wear` (injected Bedrock
/// weapon component over an empty catalog).
/// `velors_item_definition` MUST use this form: it runs inside
/// the `item_catalog` OnceLock build.
fn weapon_hit_wear_catalog_free(item_name: &str) -> Option<i32> {
    if foreign_namespace(item_name) {
        return None;
    }
    let short = short_name(item_name);
    if !is_weapon_item(short) {
        return None;
    }
    let mut stack = velors_items::items::ItemStack::new(
        &format!("minecraft:{short}"), 1);
    stack.data_mut().set_other(
        "minecraft:weapon",
        Some(weapon_component(
            if short.ends_with("_axe") { 5.0 } else { 0.0 })));
    let catalog = velors_items::items::Items::empty();
    catalog.weapon_damage(&stack).map(|wear| wear as i32)
}

/// Fire-starter use sound (`flint_and_steel` / `fire_charge`),
/// direct Velors `items::fire_starter_sound`; None otherwise.
pub fn fire_starter_use_sound(item_name: &str) -> Option<&'static str> {
    // Foreign namespace (`example:flint_and_steel`) is
    // not the vanilla fire starter and plays no vanilla
    // use sound (live: server `play_fire_starter_sound`).
    if foreign_namespace(item_name) {
        return None;
    }
    match short_name(item_name) {
        "fire_charge" => {
            Some(velors_items::items::fire_starter_sound(true))
        }
        "flint_and_steel" => {
            Some(velors_items::items::fire_starter_sound(false))
        }
        _ => None,
    }
}

/// The item's definition projected into Velors's `ItemInfo`
/// (the prototype a loaded catalog would hold): max stack
/// (registry), max damage (Bedrock durability table, shape-
/// gated), food + always-edible + use remainder, use cooldown,
/// crafting remainder (Velors table), tool default speed /
/// damage-per-block, weapon damage + axe shield-disable,
/// attack damage, equip slot, glider/bundle/dye, the
/// shield's `minecraft:blocks_attacks` (derived from the
/// canonical `shield_rules` preset; catalog readers such as
/// piglin admire-finish gate on its presence), the
/// projected `minecraft:consumable` component
/// (`velors_consumable`, meta-0 prototype for
/// potion/ominous bottle; stack meta resolves through
/// `velors_consumable_meta`) and the totem's projected
/// `death_protection` (`velors_death_protection`). No
/// Velors item catalog is loaded from `items.json`; the
/// Route B catalog below is built from this projection, so
/// these components reach the entities shadow level via
/// `velors_adapter::velors_item_catalog()`
/// (`VelorsLevel::new`) -- but server eat/drink
/// call `consumable_plan` and totem calls
/// `velors_death_protection`, never a catalog entry
/// (its potion/ominous consumable is meta-0 prototype
/// only), and nothing here is phone-verified.
/// Deliberately
/// NOT projected: harvest tier / correct-for-drops block rules
/// (no Velors block-tag catalog is loaded; `tool_def` keeps
/// the tier) and rarity/model (Bedrock wire has no
/// Java rarity; creative menu is registry-owned, BH70).
pub fn velors_item_definition(item_name: &str)
    -> velors_items::items::ItemInfo
{
    let short = short_name(item_name);
    let full = format!("minecraft:{short}");
    let food = food_def(short);
    let tool = tool_def(short);
    let max_damage = item_max_durability_catalog_free(short)
        .max(0) as u32;
    let is_axe = short.ends_with("_axe") && tool.is_some();
    let mut components: Vec<String> =
        vec!["minecraft:max_stack_size".to_string()];
    if max_damage > 0 {
        components.push("minecraft:max_damage".to_string());
        components.push("minecraft:damage".to_string());
    }
    if food.is_some() {
        components.push("minecraft:food".to_string());
    }
    let consumable = velors_consumable(short);
    if consumable.is_some() {
        components.push("minecraft:consumable".to_string());
    }
    let death_protection = velors_death_protection(short);
    if death_protection.is_some() {
        components.push("minecraft:death_protection".to_string());
    }
    if use_cooldown_component(short).is_some() {
        components.push("minecraft:use_cooldown".to_string());
    }
    if tool.is_some_and(|t| t.kind != ToolKind::Other) {
        components.push("minecraft:tool".to_string());
    }
    if weapon_hit_wear_catalog_free(short).is_some() {
        components.push("minecraft:weapon".to_string());
    }
    if short == "shield" {
        components.push("minecraft:blocks_attacks".to_string());
    }
    velors_items::items::ItemInfo {
        id: std::sync::Arc::from(full.as_str()),
        max_stack: vanilla_max_stack(short).max(1) as u32,
        max_damage,
        food: food.map(|d| (d.hunger.max(0.0) as u32, d.saturation)),
        can_always_eat: food.is_some_and(|d| d.always_edible),
        consumable,
        death_protection,
        // Finished use leaves the food's container, or the
        // glass bottle a drunk potion / ominous bottle returns.
        use_remainder: food
            .and_then(|d| d.returns)
            .map(str::to_string)
            .or_else(|| matches!(short, "potion" | "ominous_bottle")
                .then(|| "minecraft:glass_bottle".to_string())),
        use_cooldown: use_cooldown_component(short),
        attack_damage: tool.map_or(0.0, |t| t.melee_damage as f32),
        remainder: craft_remainder(short).map(str::to_string),
        // Bedrock equip index -> Velors slot name is owned by
        // velors_items::equipment (no local mapping table).
        equip_slot: crate::inventory::equip_slot(&full)
            .and_then(velors_items::equipment::bedrock_equip_slot_name)
            .map(str::to_string),
        tool_default_speed: tool
            .filter(|t| t.kind != ToolKind::Other)
            .map_or(1.0, |t| t.mining_speed as f32),
        tool_damage_per_block: tool
            .filter(|t| t.kind != ToolKind::Other)
            .map(|t| if t.kind == ToolKind::Sword { 2 } else { 1 }),
        // Vanilla sword tool component:
        // `can_destroy_blocks_in_creative: false` (every other
        // tool/item defaults true); read live by server
        // creative break via `Items::can_destroy_block`.
        can_destroy_blocks_in_creative:
            !tool.is_some_and(|t| t.kind == ToolKind::Sword),
        disable_blocking_seconds: if is_axe { 5.0 } else { 0.0 },
        // Shield only: the canonical preset in Velors shape
        // (see `shield_blocks_attacks`); every other item has
        // no blocks_attacks component in Bedrock 1.21.50.
        blocks_attacks: (short == "shield")
            .then(shield_blocks_attacks),
        weapon_damage: weapon_hit_wear_catalog_free(short)
            .map(|w| w as u32),
        use_speed: 0.2,
        glider: short == "elytra",
        bundle: short == "bundle" || short.ends_with("_bundle"),
        dye: dye_color_index(short).and_then(|idx| {
            velors_items::firework::DYE_FIREWORK_COLORS
                .get(idx as usize)
                .map(|(name, _)| (*name).to_string())
        }),
        crafting_remainder: craft_remainder(short)
            .map(str::to_string),
        components,
        ..Default::default()
    }
}

// ---------------------------------------------------------------------------
// Route B item catalog (docs/CATALOG_ROUTE_B_PLAN.md phase 1):
// one real, populated `velors_items::items::Items` built once
// from Bedrock 1.21.50 data already in this repo (item table +
// registry name/aux mapping + `velors_item_definition`), cached
// in a `OnceLock` for consumers to borrow. This is a loaded
// Bedrock catalog in Velors's `ItemInfo` shape -- NOT
// `Items::load`, NOT Velors `items.json` (none ships), NOT
// Java prototypes or vanilla Java order (`order` is Bedrock
// item-table order). Consumers (exhaustive; see file
// header): entities shadow level borrows it via
// `velors_adapter::velors_item_catalog()`
// (`VelorsLevel::new`, stored `&'static`,
// read-only), lib.rs/main.rs `warm_startup_catalogs` only
// warm + count it, and the adapter lend/test. No server
// eat/drink (`consumable_plan`), totem
// (`velors_death_protection`) or bundle consumer. The old per-pass
// `build_items`/`item_info_for` synthesis is deleted (phase 3
// done, docs/SUPERVISOR_ENTITIES_CATALOG.md). Bundle sites
// still keep `Items::empty()` (clean_stack hazard), and
// nothing here is phone-verified. Residual miss, honest:
// catalog keys are Velors-spelled, so a Bedrock stack name
// that renames/aux-expands (`tallgrass`, `item.frame`, bare
// `dye`/`bed`) or is unknown misses `get` where the deleted
// synthesis invented an entry; entities consumers then
// default max-stack 64 and their `attributes` armor/weapon
// fallback still applies. Stack names are not renamed, so
// sync-out writes them back as Bedrock ids -- defaulted
// metadata for those stacks, no inventory corruption.
// `component_defaults`/`component_registry` are bound below
// from the projected table itself (Velors
// `bind_catalog_component_defaults`/`bind_catalog_component_registry`
// in ingredient_defaults; projected components only, not full
// Java prototypes, and only the registries the table holds).
// Left empty/default, no vendored
// source: loot, predicates,
// enchantments, songs, block/fluid/biome/structure/entity
// tags. Instruments are seeded below from Velors's
// `insert_goat_horn_instruments`. `ItemInfo.block`
// stays `None` always (a Bedrock runtime hash in a Java
// state-id field would corrupt placement logic).
// ---------------------------------------------------------------------------

/// `minecraft:villager_picks_up` (moved verbatim from the
/// deleted entities::build_items; phase 3 done -- entities
/// now reads this tag from the live catalog lend).
pub const VILLAGER_PICKS_UP: &[&str] = &[
    "minecraft:bread", "minecraft:carrot", "minecraft:potato",
    "minecraft:wheat", "minecraft:wheat_seeds",
    "minecraft:beetroot", "minecraft:beetroot_seeds",
    "minecraft:bone_meal",
];

/// `minecraft:piglin_loved` (1.21.50 vanilla tag, moved
/// verbatim from entities::build_items).
pub const PIGLIN_LOVED: &[&str] = &[
    "minecraft:golden_sword", "minecraft:golden_apple",
    "minecraft:enchanted_golden_apple",
    "minecraft:glistering_melon_slice",
    "minecraft:golden_carrot", "minecraft:golden_horse_armor",
    "minecraft:light_weighted_pressure_plate",
    "minecraft:bell", "minecraft:clock",
    "minecraft:golden_helmet", "minecraft:golden_chestplate",
    "minecraft:golden_leggings", "minecraft:golden_boots",
    "minecraft:golden_axe", "minecraft:golden_pickaxe",
    "minecraft:golden_shovel", "minecraft:golden_hoe",
    "minecraft:raw_gold", "minecraft:gold_nugget",
    "minecraft:gold_ingot", "minecraft:gold_block",
    "minecraft:raw_gold_block", "minecraft:gilded_blackstone",
];

/// Provenance counts for the Route B catalog, derived from
/// `data/` + tables at build time, never hand-typed. Every
/// item-table row lands in exactly one row class:
/// `mapped_rows + aux_rows + bedrock_keyed_rows +
/// collision_rows == rows`. `collisions` also lists aux
/// variants that duplicated an existing entry (their row is
/// still counted once, as aux). `bedrock_keyed` is the
/// explicit list of rows with no Velors id (Bedrock-only
/// ids plus documented aux refusals such as legacy
/// `spawn_egg`), keyed by their Bedrock id so a Bedrock
/// server does not treat its own items as unknown; catalog
/// presence invents no Java meaning for them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ItemCatalogAudit {
    pub rows: usize,
    pub entries: usize,
    pub mapped_rows: usize,
    pub aux_rows: usize,
    pub bedrock_keyed_rows: usize,
    pub collision_rows: usize,
    pub bedrock_keyed: Vec<String>,
    pub collisions: Vec<String>,
    /// Aux variants with no Bedrock item row of their own,
    /// whose prototype is the family row's (e.g. `white_bed`).
    pub family_generic: Vec<String>,
    pub tags: usize,
    pub block_items: usize,
    pub component_defaults: usize,
    pub component_registry_items: usize,
}

impl ItemCatalogAudit {
    /// One startup log line (phase 2 integrator logs this).
    pub fn audit_line(&self) -> String {
        format!(
            "item catalog: {} entries from {} rows \
             ({} mapped, {} aux-expanded, {} bedrock-keyed, \
             {} collision rows, {} tags, {} block_items, \
             {} component_defaults, {} registry items; \
             Bedrock-table-derived, not items.json)",
            self.entries, self.rows, self.mapped_rows,
            self.aux_rows, self.bedrock_keyed_rows,
            self.collision_rows, self.tags, self.block_items,
            self.component_defaults,
            self.component_registry_items)
    }
}

/// Catalog prototype for `key`, projected from the Bedrock
/// row `source_short` (the variant's own row, or its aux
/// family row when the variant has none), with the two
/// entities::item_info_for extras merged in: armor/attack
/// `ModifierRow`s and `villager_food`. Attack amount is the
/// definition's own `attack_damage` (tool table), a superset
/// of the entities sword/axe/pickaxe/trident list.
fn catalog_definition(
    key: &str, source_short: &str,
) -> velors_items::items::ItemInfo {
    let mut def = velors_item_definition(source_short);
    def.id = std::sync::Arc::from(key);
    def.block = None;
    if let Some((_, points)) = crate::inventory::armor_info(key) {
        if points > 0 {
            def.modifiers.push(
                velors_items::item_data::ModifierRow {
                    attribute: "minecraft:armor".into(),
                    id: format!("bedrock:{key}"),
                    amount: f64::from(points),
                    operation: "add_value".into(),
                    slot: "armor".into(),
                });
        }
    }
    if def.attack_damage > 0.0 {
        def.modifiers.push(
            velors_items::item_data::ModifierRow {
                attribute: "minecraft:attack_damage".into(),
                id: format!("bedrock:{key}"),
                amount: f64::from(def.attack_damage),
                operation: "add_value".into(),
                slot: "mainhand".into(),
            });
    }
    // Vanilla villager_food values only: bread 4, carrot /
    // potato / beetroot 1. Cooked meats are not villager food
    // (the old synthesis credited them 4).
    def.villager_food = match key {
        "minecraft:bread" => Some(4),
        "minecraft:carrot" | "minecraft:potato"
        | "minecraft:beetroot" => Some(1),
        _ => None,
    };
    def
}

/// The 12 hand-written item tags from entities::build_items,
/// verbatim, plus `minecraft:planks`. No other tags exist in
/// this catalog; `item_in_tag` for any other tag is false
/// (correct-by-absence only for audited consumers).
fn catalog_item_tags(
) -> std::collections::HashMap<String, Vec<String>> {
    let owned = |members: &[&str]| -> Vec<String> {
        members.iter().map(|s| s.to_string()).collect()
    };
    std::collections::HashMap::from([
        ("minecraft:spears".into(),
         vec!["minecraft:trident".into()]),
        ("minecraft:eggs".into(), vec!["minecraft:egg".into()]),
        ("minecraft:wither_skeleton_disliked_weapons".into(),
         vec!["minecraft:stone_sword".into()]),
        ("minecraft:skeleton_preferred_weapons".into(),
         vec!["minecraft:bow".into(),
              "minecraft:crossbow".into()]),
        ("minecraft:drowned_preferred_weapons".into(),
         vec!["minecraft:trident".into()]),
        ("minecraft:villager_picks_up".into(),
         owned(VILLAGER_PICKS_UP)),
        ("minecraft:piglin_loved".into(), owned(PIGLIN_LOVED)),
        ("minecraft:piglin_currency".into(),
         vec!["minecraft:gold_ingot".into()]),
        // Vanilla piglin_repellents is the three soul-fire
        // blocks; warped fungus repels hoglins, not piglins.
        ("minecraft:piglin_repellents".into(), vec![
            "minecraft:soul_torch".into(),
            "minecraft:soul_lantern".into(),
            "minecraft:soul_campfire".into(),
        ]),
        ("minecraft:ignored_by_piglin_babies".into(), vec![
            "minecraft:golden_sword".into(),
            "minecraft:golden_axe".into(),
            "minecraft:golden_pickaxe".into(),
            "minecraft:golden_shovel".into(),
            "minecraft:golden_hoe".into(),
            "minecraft:golden_helmet".into(),
            "minecraft:golden_chestplate".into(),
            "minecraft:golden_leggings".into(),
            "minecraft:golden_boots".into(),
            "minecraft:crossbow".into(),
        ]),
        // Vanilla piglin_preferred_weapons (1.21.50) is only
        // the golden sword and the crossbow; the golden
        // tools/armor list is ignored_by_piglin_babies above.
        // Widening it made piglins treat golden tools/armor
        // as preferred weapons in can_replace.
        ("minecraft:piglin_preferred_weapons".into(), vec![
            "minecraft:golden_sword".into(),
            "minecraft:crossbow".into(),
        ]),
        // Piglin food: the edible subset entities carried.
        ("minecraft:piglin_food".into(), vec![
            "minecraft:porkchop".into(),
            "minecraft:cooked_porkchop".into(),
        ]),
        ("minecraft:planks".into(), owned(PLANKS_TAG_MEMBERS)),
    ])
}

/// Build the Route B catalog and its audit. Keys are Velors
/// (Java-spelled) ids, because vendored consumers query those
/// (`fox_food(catalog, "minecraft:sweet_berries")`);
/// aux-dependent legacy ids expand per variant and the bare
/// legacy id gets no entry; duplicates collapse, first in
/// item-table order wins, and are counted. Bedrock values
/// win wherever Java differs (totem 40s, eat ticks, registry
/// max stack) because every prototype is Bedrock-table data.
/// The one adapter pin needed here: item `beetroot` is the
/// food (`minecraft:beetroot`), not the crop block
/// (`beetroots` via the block-rename fallthrough); `snow`
/// needs no pin -- Bedrock `snow` maps to `snow_block` and
/// `snow_layer` to the layer entry `minecraft:snow`.
pub fn build_bedrock_item_catalog_with_audit(
) -> (velors_items::items::Items, ItemCatalogAudit) {
    let reg = crate::registry::registry();
    let mut audit = ItemCatalogAudit {
        rows: reg.items.len(),
        ..Default::default()
    };
    let mut map: std::collections::HashMap<
        std::sync::Arc<str>, velors_items::items::ItemInfo,
    > = std::collections::HashMap::new();
    let mut order: Vec<std::sync::Arc<str>> = Vec::new();
    fn insert(
        map: &mut std::collections::HashMap<
            std::sync::Arc<str>, velors_items::items::ItemInfo>,
        order: &mut Vec<std::sync::Arc<str>>,
        key: String,
        def: velors_items::items::ItemInfo,
    ) -> bool {
        if map.contains_key(key.as_str()) {
            return false;
        }
        let arc: std::sync::Arc<str> =
            std::sync::Arc::from(key.as_str());
        order.push(arc.clone());
        map.insert(arc, def);
        true
    }

    for (name, _network_id, _component_based) in &reg.items {
        let short = short_name(name);
        let mapped = if short == "beetroot" {
            Some("minecraft:beetroot".to_string())
        } else {
            reg.bedrock_item_to_velors(name)
        };
        if let Some(key) = mapped {
            let def = catalog_definition(&key, short);
            if insert(&mut map, &mut order, key.clone(), def) {
                audit.mapped_rows += 1;
            } else {
                audit.collision_rows += 1;
                audit.collisions.push(format!("{key} <- {name}"));
            }
            continue;
        }
        // Aux-dependent legacy id: one entry per variant the
        // registry resolves (colour families, AUX_FAMILIES).
        let mut variants: Vec<String> = Vec::new();
        for aux in 0..64 {
            if let Some(key) =
                reg.bedrock_item_aux_to_velors(name, aux)
            {
                if !variants.contains(&key) {
                    variants.push(key);
                }
            }
        }
        if !variants.is_empty() {
            audit.aux_rows += 1;
            for key in variants {
                let variant_short = short_name(&key);
                let own_row = reg.item_by_name
                    .contains_key(key.as_str());
                let source = if own_row {
                    variant_short
                } else {
                    audit.family_generic.push(key.clone());
                    short
                };
                let def = catalog_definition(&key, source);
                if !insert(&mut map, &mut order, key.clone(), def) {
                    audit.collisions.push(
                        format!("{key} <- {name} (aux variant)"));
                }
            }
            continue;
        }
        // No Velors id: Bedrock-keyed entry (see audit doc).
        let key = name.clone();
        let def = catalog_definition(&key, short);
        if insert(&mut map, &mut order, key.clone(), def) {
            audit.bedrock_keyed_rows += 1;
            audit.bedrock_keyed.push(key);
        } else {
            audit.collision_rows += 1;
            audit.collisions.push(format!("{key} <- {name}"));
        }
    }

    // Block -> item names only; never state ids
    // (`ItemInfo.block` is None). The known-item filter and
    // first-pair-wins map are Velors's
    // `Items::bind_block_items` (ingredient_defaults), not a
    // local duplicate.
    let block_item_pairs: Vec<(String, String)> = reg
        .block_order
        .iter()
        .filter_map(|block| {
            let velors_block =
                reg.bedrock_block_to_velors(block)?;
            let item_key = if short_name(block) == "beetroot" {
                Some("minecraft:beetroot".to_string())
            } else {
                reg.bedrock_item_to_velors(block)
            }?;
            Some((velors_block, item_key))
        })
        .collect();

    let tags = catalog_item_tags();
    audit.tags = tags.len();
    audit.entries = map.len();

    let mut items = velors_items::items::Items::empty();
    items.items = std::sync::Arc::new(map);
    items.bind_block_items(block_item_pairs);
    audit.block_items = items.block_items.len();
    items.registry_order = order.clone();
    items.order = order;
    items.set_tags(
        velors_items::items::TagRegistry::Item, tags);
    // Vanilla `#minecraft:enchantment_power_provider` block tag:
    // bookshelf only (chiseled bookshelf does not power a table).
    // Server `bookshelf_power` reads it through Velors's
    // `Items::default_enchant_power` (enchant.rs owner).
    items.set_tags(
        velors_items::items::TagRegistry::Block,
        std::collections::HashMap::from([(
            "minecraft:enchantment_power_provider".to_string(),
            vec!["minecraft:bookshelf".to_string()],
        )]),
    );
    // Built-in goat-horn instruments + regular/screaming tag
    // order (Velors registry slice); `Items::instrument`
    // resolves a horn stack against this catalog.
    items.insert_goat_horn_instruments();
    // Vanilla `minecraft:mob_visibility` prototypes (visibility
    // 0.5, head slot): wearing the matching mob head halves that
    // species' detection range. Recorded through Velors's own
    // component parser; `entities::nearest_player_beyond` reads
    // it via `Items::worn_visibility` (no local head table).
    for (head, species) in [
        ("minecraft:skeleton_skull", "minecraft:skeleton"),
        ("minecraft:wither_skeleton_skull",
         "minecraft:wither_skeleton"),
        ("minecraft:zombie_head", "minecraft:zombie"),
        ("minecraft:creeper_head", "minecraft:creeper"),
        ("minecraft:dragon_head", "minecraft:ender_dragon"),
        ("minecraft:piglin_head", "minecraft:piglin"),
    ] {
        items.insert_mob_visibility_component(head, &serde_json::json!({
            "minecraft:equippable": {"slot": "head"},
            "minecraft:mob_visibility": {
                "targeting_entity_types": species,
                "visibility": 0.5,
            },
        }));
    }
    // Ingredient default prototypes + registry, bound by Velors
    // (ingredient_defaults) from the projected table above: no
    // Velors export ships for the file loaders to read, and the
    // empty defaults/registry placeholder is deleted. Ingredient
    // component predicates / `clean_stack` read the prototypes;
    // the registry carries the item/component ids this table holds.
    items.bind_catalog_component_defaults()
        .expect("projected component prototypes are objects");
    items.bind_catalog_component_registry();
    audit.component_defaults = items.component_defaults.len();
    audit.component_registry_items =
        items.component_registry.items.len();
    (items, audit)
}

static ITEM_CATALOG: std::sync::OnceLock<(
    velors_items::items::Items, ItemCatalogAudit,
)> = std::sync::OnceLock::new();

/// The shared catalog ONLY if another caller already built
/// it (`OnceLock::get`): `None` while unbuilt or building,
/// never blocking, never triggering the build. Hot-path and
/// potentially re-entrant readers (`shield_disable_ticks`,
/// `mining_tool_wear`, `weapon_hit_wear`,
/// `item_max_durability`, `kinetic_*`, goat-horn
/// `item_use_duration`, `item_can_perform` tag rows) must use
/// this with their catalog-free fallback (same values, pinned
/// by `live_catalog_readers_match_catalog_free_table`):
/// `get_or_init` there would make a tick pay/queue behind the
/// whole build and deadlock outright if reached from inside
/// the build itself (the 2026-12-17 full-suite hang). The
/// blocking `item_catalog()` stays for startup warmup and
/// the entities shadow level, which want the built table.
fn item_catalog_if_built(
) -> Option<&'static velors_items::items::Items> {
    ITEM_CATALOG.get().map(|(catalog, _audit)| catalog)
}

/// Re-entry tripwire for the blocking accessors below.
/// std `OnceLock::get_or_init` re-entered on the building
/// thread blocks forever (the 2026-12-17 full-suite hang:
/// the first toucher deadlocked inside its own initializer
/// and every other toucher queued behind it). In-file
/// readers already avoid it (`item_catalog_if_built`); this
/// flag turns any future re-entry -- from this file or
/// another lane's init path (e.g. an enchant-registry
/// initializer reaching `item_catalog()`) -- into an
/// immediate panic naming the cycle instead of a silent
/// hang. The panic unwinds through the initializer, leaving
/// `ITEM_CATALOG` uninitialized, so a later caller can retry
/// once the cycle is removed. Only the two blocking
/// accessors pay the thread-local check; hot-path readers
/// never touch it.
thread_local! {
    static ITEM_CATALOG_BUILDING: std::cell::Cell<bool> =
        const { std::cell::Cell::new(false) };
}

fn assert_not_building_item_catalog(accessor: &str) {
    let building = ITEM_CATALOG_BUILDING
        .try_with(|flag| flag.get())
        .unwrap_or(false);
    assert!(
        !building,
        "{accessor} re-entered from inside the ITEM_CATALOG \
         build on the same thread: get_or_init would \
         deadlock; use item_catalog_if_built with a \
         catalog-free fallback on init/hot paths");
}

/// The `ITEM_CATALOG` initializer: marks this thread as
/// building for the tripwire above, cleared on drop even
/// if the build panics.
fn build_item_catalog_once(
) -> (velors_items::items::Items, ItemCatalogAudit) {
    struct BuildingGuard;
    impl Drop for BuildingGuard {
        fn drop(&mut self) {
            let _ = ITEM_CATALOG_BUILDING
                .try_with(|flag| flag.set(false));
        }
    }
    ITEM_CATALOG_BUILDING.with(|flag| flag.set(true));
    let _guard = BuildingGuard;
    build_bedrock_item_catalog_with_audit()
}

/// The shared Route B catalog, built once. Borrow it
/// read-only; a consumer needing extra tags clones and uses
/// `with_tags`/`set_tags` on the clone, never mutates this.
/// The integrator should warm it at server startup (phase 2)
/// so no tick pays the build. Blocking: never call this
/// from inside another `OnceLock` initializer or a hot path
/// (see `item_catalog_if_built`); re-entry from inside this
/// catalog's own build panics instead of deadlocking.
pub fn item_catalog() -> &'static velors_items::items::Items {
    assert_not_building_item_catalog("item_catalog()");
    &ITEM_CATALOG.get_or_init(build_item_catalog_once).0
}

/// Audit counts for the shared catalog (same build).
/// Same blocking/re-entry contract as `item_catalog`.
pub fn item_catalog_audit() -> &'static ItemCatalogAudit {
    assert_not_building_item_catalog("item_catalog_audit()");
    &ITEM_CATALOG.get_or_init(build_item_catalog_once).1
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_items_definition_use {
    use super::*;
    use velors_core::use_animation::UseAnimation;

    #[test]
    fn cooldowns_resolve_through_velors_component() {
        for (item, ticks) in [
            ("minecraft:ender_pearl", 20),
            ("chorus_fruit", 20),
            ("minecraft:goat_horn", 140),
            ("wind_charge", 10),
            ("minecraft:shield", 0),
            ("minecraft:stone", 0),
        ] {
            assert_eq!(use_cooldown_ticks(item), ticks, "{item}");
        }
        assert_eq!(use_cooldown_group("minecraft:ender_pearl")
                       .as_deref(),
                   Some("minecraft:ender_pearl"));
        assert_eq!(use_cooldown_group("minecraft:goat_horn")
                       .as_deref(),
                   Some("minecraft:goat_horn"));
        assert_eq!(use_cooldown_group("minecraft:shield"), None);
        let horn = use_cooldown_component("goat_horn").unwrap();
        assert_eq!(horn.seconds, 7.0);
        assert_eq!(horn.ticks(), 140);
        assert!(use_cooldown_component("stone").is_none());
    }

    #[test]
    fn use_animation_and_ticks_vanilla() {
        for (item, anim) in [
            ("minecraft:apple", UseAnimation::Eat),
            ("minecraft:milk_bucket", UseAnimation::Drink),
            ("minecraft:honey_bottle", UseAnimation::Drink),
            ("minecraft:potion", UseAnimation::Drink),
            ("minecraft:bow", UseAnimation::Bow),
            ("minecraft:crossbow", UseAnimation::Crossbow),
            ("minecraft:trident", UseAnimation::Trident),
            ("minecraft:shield", UseAnimation::Block),
            ("minecraft:spyglass", UseAnimation::Spyglass),
            ("minecraft:goat_horn", UseAnimation::TootHorn),
            ("minecraft:brush", UseAnimation::Brush),
            ("minecraft:bundle", UseAnimation::Bundle),
            ("minecraft:red_bundle", UseAnimation::Bundle),
            ("minecraft:stone", UseAnimation::None),
            ("minecraft:ender_pearl", UseAnimation::None),
        ] {
            assert_eq!(item_use_animation(item), anim, "{item}");
        }
        assert_eq!(item_use_ticks("minecraft:apple"), Some(32));
        assert_eq!(item_use_ticks("minecraft:dried_kelp"), Some(16));
        assert_eq!(item_use_ticks("minecraft:honey_bottle"), Some(40));
        assert_eq!(item_use_ticks("minecraft:potion"), Some(32));
        assert_eq!(item_use_ticks("minecraft:bow"), None);
        assert_eq!(item_use_ticks("minecraft:goat_horn"), None);
        // No vanilla Bedrock 766 item carries kinetic_weapon:
        // the spear path stays dormant, never mace/trident.
        for item in ["minecraft:mace", "minecraft:trident",
                     "minecraft:iron_sword", "minecraft:stone"] {
            assert_eq!(kinetic_use_timing(item), None, "{item}");
        }
    }

    #[test]
    fn weapon_wear_and_shield_disable_through_velors() {
        for item in ["minecraft:diamond_sword", "minecraft:iron_axe",
                     "minecraft:trident", "minecraft:mace"] {
            assert_eq!(weapon_hit_wear(item), Some(1), "{item}");
        }
        for item in ["minecraft:diamond_pickaxe",
                     "minecraft:diamond_shovel", "minecraft:shears",
                     "minecraft:fake_sword", "minecraft:stone"] {
            assert_eq!(weapon_hit_wear(item), None, "{item}");
        }
        assert_eq!(shield_disable_ticks("minecraft:diamond_axe"), 100);
        assert_eq!(shield_disable_ticks("minecraft:wooden_axe"), 100);
        assert_eq!(shield_disable_ticks("minecraft:diamond_sword"), 0);
        assert_eq!(shield_disable_ticks("minecraft:fake_axe"), 0);
        assert_eq!(fire_starter_use_sound("minecraft:fire_charge"),
                   Some("minecraft:item.firecharge.use"));
        assert_eq!(fire_starter_use_sound("flint_and_steel"),
                   Some("minecraft:item.flintandsteel.use"));
        assert_eq!(fire_starter_use_sound("minecraft:stone"), None);
    }


    #[test]
    fn consumable_definitions_projected() {
        use velors_items::items::ConsumeEffect;
        // Plain food: Velors defaults (eat sound, particles).
        let apple = velors_consumable("minecraft:apple").unwrap();
        assert_eq!(apple.ticks(), 32);
        assert_eq!(apple.animation, UseAnimation::Eat);
        assert_eq!(apple.sound, "minecraft:entity.generic.eat");
        assert!(apple.particles && apple.effects.is_empty());
        // Fast/slow foods keep Bedrock seconds through Velors.
        assert_eq!(velors_consumable("dried_kelp").unwrap()
                       .ticks(), 16);
        let honey = velors_consumable("honey_bottle").unwrap();
        assert_eq!(honey.ticks(), 40);
        assert_eq!(honey.animation, UseAnimation::Drink);
        assert!(!honey.particles);
        assert_eq!(honey.effects, [ConsumeEffect::RemoveEffects(
            vec!["minecraft:poison".to_string()])]);
        // Milk clears all; chorus teleports +-8 (diameter 16).
        assert_eq!(velors_consumable("milk_bucket").unwrap()
                       .effects,
                   [ConsumeEffect::ClearAllEffects]);
        let chorus = velors_consumable("chorus_fruit").unwrap();
        assert!(matches!(chorus.effects.as_slice(),
            [ConsumeEffect::TeleportRandomly(t)]
                if t.diameter == 16.0));
        // Chance grouping: one entry per probability, specs in
        // table order (pufferfish 3-in-1, rotten flesh 80%).
        let puffer = velors_consumable("pufferfish").unwrap();
        assert_eq!(puffer.effects.len(), 1);
        let ConsumeEffect::ApplyEffects { effects, probability } =
            &puffer.effects[0] else { panic!("apply_effects") };
        assert_eq!(*probability, 1.0);
        assert_eq!(effects.iter().map(|e| e.id.as_str())
                       .collect::<Vec<_>>(),
                   ["minecraft:poison", "minecraft:hunger",
                    "minecraft:nausea"]);
        assert_eq!(effects[0].duration, 60 * 20);
        assert_eq!(effects[0].amplifier, 1);
        let rotten = velors_consumable("rotten_flesh").unwrap();
        let ConsumeEffect::ApplyEffects { probability, .. } =
            &rotten.effects[0] else { panic!("apply_effects") };
        assert_eq!(*probability, 0.8);
        // Golden apple Bedrock durations survive Velors decode.
        let golden = velors_consumable("golden_apple").unwrap();
        let ConsumeEffect::ApplyEffects { effects, .. } =
            &golden.effects[0] else { panic!("apply_effects") };
        assert_eq!((effects[1].id.as_str(), effects[1].duration,
                    effects[1].amplifier),
                   ("minecraft:regeneration", 5 * 20, 1));
        // Drinkables by meta; thrown forms are not consumable.
        let water = velors_consumable("potion").unwrap();
        assert_eq!(water.animation, UseAnimation::Drink);
        assert!(water.effects.is_empty());
        let swift = velors_consumable_meta("potion",
            potion_aux_from_kind("strong_swiftness").unwrap())
            .unwrap();
        let ConsumeEffect::ApplyEffects { effects, .. } =
            &swift.effects[0] else { panic!("apply_effects") };
        assert_eq!((effects[0].id.as_str(), effects[0].duration,
                    effects[0].amplifier),
                   ("minecraft:speed", 90 * 20, 1));
        let turtle = velors_consumable_meta("potion",
            potion_aux_from_kind("turtle_master").unwrap())
            .unwrap();
        let ConsumeEffect::ApplyEffects { effects, .. } =
            &turtle.effects[0] else { panic!("apply_effects") };
        assert_eq!(effects.len(), 2);
        assert_eq!(effects[1].id, "minecraft:slowness");
        assert!(velors_consumable_meta("potion", 999).is_none());
        let ominous = velors_consumable_meta("ominous_bottle", 4)
            .unwrap();
        let ConsumeEffect::ApplyEffects { effects, .. } =
            &ominous.effects[0] else { panic!("apply_effects") };
        assert_eq!((effects[0].id.as_str(), effects[0].amplifier,
                    effects[0].duration),
                   ("minecraft:bad_omen", 4, 100 * 60 * 20));
        for thrown in ["splash_potion", "lingering_potion",
                       "stone", "bow", "totem_of_undying"] {
            assert!(velors_consumable(thrown).is_none(), "{thrown}");
        }
        // Suspicious stew flower effect rides the base stew.
        let stew = suspicious_stew_consumable("wither_rose");
        assert_eq!(stew.ticks(), 32);
        let ConsumeEffect::ApplyEffects { effects, .. } =
            &stew.effects[0] else { panic!("apply_effects") };
        assert_eq!(effects[0].id, "minecraft:wither");
        assert!(suspicious_stew_consumable("stone")
                    .effects.is_empty());
        // Totem death protection: clear, then Bedrock effects.
        let totem = velors_death_protection("totem_of_undying")
            .unwrap();
        assert_eq!(totem[0], ConsumeEffect::ClearAllEffects);
        let ConsumeEffect::ApplyEffects { effects, .. } =
            &totem[1] else { panic!("apply_effects") };
        assert_eq!((effects[0].id.as_str(), effects[0].duration),
                   ("minecraft:regeneration", 40 * 20));
        assert!(velors_death_protection("apple").is_none());
        // Definition projection carries the projected components.
        let def = velors_item_definition("minecraft:potion");
        assert!(def.consumable.is_some() && def.food.is_none());
        assert_eq!(def.use_remainder.as_deref(),
                   Some("minecraft:glass_bottle"));
        assert!(def.components.iter()
                    .any(|c| c == "minecraft:consumable"));
        let def = velors_item_definition("minecraft:apple");
        assert_eq!(def.consumable.as_ref().map(|c| c.ticks()),
                   Some(32));
        let def = velors_item_definition(
            "minecraft:totem_of_undying");
        assert!(def.consumable.is_none());
        assert!(def.death_protection.is_some());
        assert!(def.components.iter()
                    .any(|c| c == "minecraft:death_protection"));
        // Use animation/ticks agree with the component.
        assert_eq!(item_use_ticks("minecraft:ominous_bottle"),
                   Some(32));
        assert_eq!(item_use_animation("minecraft:ominous_bottle"),
                   UseAnimation::Drink);
        assert_eq!(item_use_ticks("minecraft:splash_potion"), None);
    }

    #[test]
    fn definition_projection_agrees_with_tables() {
        let pick = velors_item_definition("minecraft:diamond_pickaxe");
        assert_eq!(&*pick.id, "minecraft:diamond_pickaxe");
        assert_eq!(pick.max_stack, 1);
        assert_eq!(pick.max_damage, 1561);
        assert_eq!(pick.tool_damage_per_block, Some(1));
        assert_eq!(pick.tool_default_speed, 8.0);
        assert_eq!(pick.weapon_damage, None);
        assert!(pick.components.iter()
            .any(|c| c == "minecraft:tool"));

        let sword = velors_item_definition("minecraft:iron_sword");
        assert_eq!(sword.max_damage, 250);
        assert_eq!(sword.tool_damage_per_block, Some(2));
        assert_eq!(sword.weapon_damage, Some(1));
        assert_eq!(sword.disable_blocking_seconds, 0.0);
        assert!(!sword.can_destroy_blocks_in_creative);
        assert!(pick.can_destroy_blocks_in_creative);

        let axe = velors_item_definition("minecraft:iron_axe");
        assert_eq!(axe.disable_blocking_seconds, 5.0);
        assert_eq!(axe.weapon_damage, Some(1));

        let pearl = velors_item_definition("minecraft:ender_pearl");
        assert_eq!(pearl.max_stack, 16);
        assert_eq!(pearl.max_damage, 0);
        assert_eq!(pearl.use_cooldown.as_ref().map(|c| c.ticks()),
                   Some(20));

        let apple = velors_item_definition("minecraft:golden_apple");
        assert_eq!(apple.food, Some((4, 9.6)));
        assert!(apple.can_always_eat);

        let honey = velors_item_definition("minecraft:honey_bottle");
        assert_eq!(honey.use_remainder.as_deref(),
                   Some("minecraft:glass_bottle"));
        assert_eq!(honey.crafting_remainder.as_deref(),
                   Some("minecraft:glass_bottle"));

        let elytra = velors_item_definition("minecraft:elytra");
        assert!(elytra.glider);
        assert_eq!(elytra.max_damage, 432);
        assert_eq!(elytra.equip_slot.as_deref(), Some("chest"));

        let shield = velors_item_definition("minecraft:shield");
        assert_eq!(shield.max_damage, 336);
        assert_eq!(shield.equip_slot.as_deref(), Some("offhand"));
        assert!(shield.use_cooldown.is_none());
        // blocks_attacks projected from the canonical preset,
        // field-for-field (no restated values to drift).
        let rules = shield_rules();
        let blocks = shield.blocks_attacks.as_ref()
            .expect("shield blocks_attacks");
        assert_eq!(blocks.delay_seconds, rules.delay_seconds);
        assert_eq!(blocks.disable_scale, rules.disable_scale);
        assert_eq!(blocks.reductions.len(),
                   rules.reductions.len());
        assert_eq!(blocks.reductions[0].velorstal_angle,
                   rules.reductions[0].velorstal_angle);
        assert_eq!(blocks.reductions[0].types, None);
        assert_eq!((blocks.reductions[0].base,
                    blocks.reductions[0].factor),
                   (rules.reductions[0].base,
                    rules.reductions[0].factor));
        assert_eq!(blocks.item_damage,
                   (rules.item_damage.threshold,
                    rules.item_damage.base,
                    rules.item_damage.factor));
        assert!(shield.components.iter()
            .any(|c| c == "minecraft:blocks_attacks"));
        // No other Bedrock item carries the component.
        assert!(sword.blocks_attacks.is_none());
        assert!(!sword.components.iter()
            .any(|c| c == "minecraft:blocks_attacks"));

        let dye = velors_item_definition("minecraft:red_dye");
        assert_eq!(dye.dye.as_deref(), Some("red"));
        assert!(velors_item_definition("minecraft:bundle").bundle);
        // Material-prefix lookalikes stay undamageable.
        assert_eq!(velors_item_definition("minecraft:iron_ingot")
                       .max_damage, 0);
    }
    #[test]
    fn trial_omen_duration_and_consumable_plan() {
        use velors_items::items::ConsumeEffect;
        // Trial Omen: 15 min per level; Bad Omen: 100 min.
        for meta in 0..=4u32 {
            assert_eq!(ominous_bottle_effect(meta, true),
                ("trial_omen", meta as i32,
                 15 * 60 * 20 * i64::from(meta + 1)), "{meta}");
            assert_eq!(ominous_bottle_effect(meta, false),
                ("bad_omen", meta as i32, 100 * 60 * 20), "{meta}");
        }
        // Meta clamps to level V, never past it.
        assert_eq!(ominous_bottle_effect(99, true),
                   ominous_bottle_effect(4, true));
        let trial = velors_consumable_for_use(
            "ominous_bottle", 2, true).unwrap();
        let ConsumeEffect::ApplyEffects { effects, .. } =
            &trial.effects[0] else { panic!("apply_effects") };
        assert_eq!((effects[0].id.as_str(), effects[0].amplifier,
                    effects[0].duration),
                   ("minecraft:trial_omen", 2, 45 * 60 * 20));
        let bad = velors_consumable_for_use(
            "ominous_bottle", 2, false).unwrap();
        let ConsumeEffect::ApplyEffects { effects, .. } =
            &bad.effects[0] else { panic!("apply_effects") };
        assert_eq!((effects[0].id.as_str(), effects[0].duration),
                   ("minecraft:bad_omen", 100 * 60 * 20));
        // Plan: food locals ride along; instant potions are
        // flagged for the instant route; unknown aux refuses.
        let apple = consumable_plan("apple", 0, false).unwrap();
        assert_eq!(apple.ticks, 32);
        assert_eq!(apple.animation, UseAnimation::Eat);
        assert_eq!(apple.food.map(|f| f.hunger), Some(4.0));
        assert!(apple.use_remainder.is_none());
        assert!(apple.instant_effects.is_empty());
        let honey = consumable_plan("honey_bottle", 0, false)
            .unwrap();
        assert_eq!(honey.ticks, 40);
        assert_eq!(honey.use_remainder.as_deref(),
                   Some("minecraft:glass_bottle"));
        for (kind, id, amp) in [
            ("healing", "minecraft:instant_health", 0),
            ("strong_healing", "minecraft:instant_health", 1),
            ("harming", "minecraft:instant_damage", 0),
            ("strong_harming", "minecraft:instant_damage", 1),
        ] {
            let plan = consumable_plan("potion",
                potion_aux_from_kind(kind).unwrap(), false)
                .unwrap();
            assert_eq!(plan.ticks, 32, "{kind}");
            assert_eq!(plan.instant_effects,
                       [(id.to_string(), amp)], "{kind}");
            assert_eq!(plan.use_remainder.as_deref(),
                       Some("minecraft:glass_bottle"), "{kind}");
        }
        assert!(consumable_plan("potion", 999, false).is_none());
        assert!(consumable_plan("stone", 0, false).is_none());
        // Cooldown rides in the plan: chorus 20t, apple 0.
        assert_eq!(apple.use_cooldown_ticks, 0);
        assert_eq!(consumable_plan("chorus_fruit", 0, false)
                       .unwrap().use_cooldown_ticks, 20);
        // Ominous plan carries the Trial Omen duration.
        let ominous = consumable_plan("ominous_bottle", 4, true)
            .unwrap();
        let ConsumeEffect::ApplyEffects { effects, .. } =
            &ominous.consumable.effects[0]
            else { panic!("apply_effects") };
        assert_eq!((effects[0].id.as_str(), effects[0].duration),
                   ("minecraft:trial_omen", 75 * 60 * 20));
        // Stew flower via the flower-aware plan; an unknown
        // flower stays effect-free, and a flower passed for
        // non-stew is ignored. The plain plan at meta 0 is
        // the poppy aux form (below), not effect-free.
        let stew = consumable_plan_with_flower(
            "suspicious_stew", 0, false, Some("wither_rose"))
            .unwrap();
        assert_eq!(stew.use_remainder.as_deref(),
                   Some("minecraft:bowl"));
        assert!(!stew.consumable.effects.is_empty());
        assert!(consumable_plan_with_flower(
                    "suspicious_stew", 0, false, Some("stone"))
                    .unwrap().consumable.effects.is_empty());
        assert!(consumable_plan_with_flower(
                    "apple", 0, false, Some("wither_rose"))
                    .unwrap().consumable.effects.is_empty());
        // Aux carrier: meta 0..=12 with no flower reads the
        // effect off the stack aux (loot/give stew); aux 0
        // = poppy, aux 9 = wither, aux 4 = poison, aux
        // 10/11/12 = torchflower/open/closed eyeblossom.
        for (aux, effect) in [(0, "minecraft:night_vision"),
                              (9, "minecraft:wither"),
                              (4, "minecraft:poison"),
                              (7, "minecraft:fire_resistance"),
                              (10, "minecraft:night_vision"),
                              (11, "minecraft:blindness"),
                              (12, "minecraft:nausea")] {
            let plan = consumable_plan(
                "suspicious_stew", aux, false).unwrap();
            let ConsumeEffect::ApplyEffects { effects, .. } =
                &plan.consumable.effects[0]
                else { panic!("apply_effects") };
            assert_eq!(effects[0].id, effect, "aux {aux}");
            assert_eq!(plan.use_remainder.as_deref(),
                       Some("minecraft:bowl"));
        }
        // Aux past 12 stays plain (no such form, no guessed
        // effect), and an explicit flower still wins over
        // the aux.
        assert!(consumable_plan("suspicious_stew", 13, false)
                    .unwrap().consumable.effects.is_empty());
        let flower_wins = consumable_plan_with_flower(
            "suspicious_stew", 9, false, Some("poppy"))
            .unwrap();
        let ConsumeEffect::ApplyEffects { effects, .. } =
            &flower_wins.consumable.effects[0]
            else { panic!("apply_effects") };
        assert_eq!(effects[0].id, "minecraft:night_vision");
        assert!(is_instant_consume_effect(
            "minecraft:instant_health"));
        assert!(!is_instant_consume_effect("minecraft:speed"));
    }

    #[test]
    fn consumable_ticks_equal_food_table_all_foods() {
        // All 42 food names (41 match arms: cooked_beef|steak).
        for name in [
            "apple", "baked_potato", "beef", "beetroot",
            "beetroot_soup", "bread", "carrot", "chicken",
            "chorus_fruit", "cod", "cooked_beef", "steak",
            "cooked_chicken", "cooked_cod", "cooked_mutton",
            "cooked_porkchop", "cooked_rabbit", "cooked_salmon",
            "cookie", "dried_kelp", "enchanted_golden_apple",
            "glow_berries", "golden_apple", "golden_carrot",
            "honey_bottle", "melon_slice", "mushroom_stew",
            "mutton", "poisonous_potato", "porkchop", "potato",
            "pufferfish", "pumpkin_pie", "rabbit", "rabbit_stew",
            "rotten_flesh", "salmon", "spider_eye",
            "suspicious_stew", "sweet_berries", "tropical_fish",
            "milk_bucket",
        ] {
            let def = food_def(name).unwrap();
            let consumable = velors_consumable(name).unwrap();
            assert_eq!(i64::from(consumable.ticks()),
                       def.eat_ticks, "{name}");
        }
    }

    #[test]
    fn catalog_build_never_reenters_item_catalog_oncelock() {
        // Regression (2026-12-17 full-suite deadlock,
        // slot-test-full-1942: 485 ok / 22 FAILED of 5018,
        // then every test thread hung >60s): building the
        // catalog directly must complete without touching
        // the `ITEM_CATALOG` OnceLock. The build reaches
        // `item_can_perform(.., "shears_dig")` via
        // `catalog_definition` -> `velors_item_definition`
        // -> `tool_def`; when that gate eagerly passed
        // `item_catalog()`, the first catalog toucher
        // re-entered `get_or_init` from inside its own
        // initializer and deadlocked, queueing every other
        // toucher behind it. Name-only abilities must stay
        // catalog-free and the tag rows non-blocking
        // (`item_catalog_if_built`); no row may fetch the
        // catalog with `get_or_init`. (This direct-build
        // check alone is order-dependent -- if a parallel
        // test built the shared catalog first, a re-entrant
        // `get_or_init` would return instead of hanging --
        // so the tripwire test below pins the re-entry
        // behaviour deterministically.)
        let (catalog, audit) =
            build_bedrock_item_catalog_with_audit();
        assert_eq!(audit.entries, catalog.items.len());
        assert!(audit.entries > 1500, "{}", audit.audit_line());
        assert!(item_can_perform("minecraft:shears", "shears_dig"));
        assert!(!item_can_perform("minecraft:stone", "shears_dig"));
        // Every other catalog reader is non-blocking too
        // (`item_catalog_if_built` + catalog-free fallback):
        // same vanilla values whether or not the shared
        // catalog happens to be built yet, and none of them
        // can re-enter the OnceLock from inside its build.
        assert_eq!(shield_disable_ticks("minecraft:iron_axe"), 100);
        assert_eq!(mining_tool_wear(
            Some("minecraft:iron_pickaxe"),
            "minecraft:stone", 1.5, false), 1);
        assert_eq!(weapon_hit_wear("minecraft:iron_sword"), Some(1));
        assert_eq!(item_max_durability("minecraft:diamond_pickaxe"),
                   1561);
        assert!(kinetic_use_timing("minecraft:spear").is_none());
        assert!(!kinetic_present("minecraft:spear"));
        assert_eq!(item_use_duration("minecraft:goat_horn"), 140);
        // Tag rows still resolve through the live catalog.
        assert!(item_can_perform(
            "minecraft:iron_shovel", "shovel_douse"));
        assert!(item_can_perform(
            "minecraft:diamond_sword", "sword_sweep"));
    }

    #[test]
    fn item_catalog_accessor_panics_instead_of_deadlocking_on_reentry() {
        // Deterministic regardless of test order or whether a
        // parallel test already built the shared catalog: the
        // tripwire check runs before `get_or_init`, so
        // simulating "this thread is inside the build" must
        // panic at once. A re-entrant `get_or_init` would hang
        // this thread and queue every other toucher behind it
        // (the 2026-12-17 full-suite deadlock).
        ITEM_CATALOG_BUILDING.with(|flag| flag.set(true));
        let catalog_panic = std::panic::catch_unwind(
            std::panic::AssertUnwindSafe(item_catalog));
        let audit_panic = std::panic::catch_unwind(
            std::panic::AssertUnwindSafe(item_catalog_audit));
        ITEM_CATALOG_BUILDING.with(|flag| flag.set(false));
        assert!(catalog_panic.is_err());
        assert!(audit_panic.is_err());
        // Flag cleared: the accessors work again.
        assert!(std::ptr::eq(item_catalog(), item_catalog()));
    }

    #[test]
    fn route_b_catalog_covers_item_table() {
        let catalog = item_catalog();
        let audit = item_catalog_audit();
        assert_eq!(audit.rows,
                   crate::registry::registry().items.len());
        assert_eq!(audit.mapped_rows + audit.aux_rows
                   + audit.bedrock_keyed_rows
                   + audit.collision_rows, audit.rows);
        assert_eq!(audit.entries, catalog.items.len());
        assert!(audit.entries > 1500, "{}", audit.audit_line());
        assert_eq!(audit.bedrock_keyed.len(),
                   audit.bedrock_keyed_rows);
        // Singleton + deduped order == key set.
        assert!(std::ptr::eq(catalog, item_catalog()));
        let mut sorted_order: Vec<&str> = catalog.order
            .iter().map(|id| &**id).collect();
        sorted_order.sort_unstable();
        sorted_order.dedup();
        assert_eq!(sorted_order.len(), catalog.order.len());
        assert_eq!(catalog.order, catalog.registry_order);
        for id in &catalog.order {
            assert!(catalog.get(id).is_some(), "{id}");
            assert!(catalog.get(id).unwrap().block.is_none());
        }
    }

    #[test]
    fn route_b_catalog_bedrock_values_and_mapping() {
        let catalog = item_catalog();
        let apple = catalog.get("minecraft:apple").unwrap();
        assert_eq!(apple.food, Some((4, 2.4)));
        assert_eq!(apple.consumable.as_ref().map(|c| c.ticks()),
                   Some(32));
        let berries = catalog
            .get("minecraft:sweet_berries").unwrap();
        assert_eq!(berries.food, Some((2, 1.2)));
        // The exact call mob_passive says is blocked today.
        assert!(velors_gameplay::foxes::fox_food(
            catalog, "minecraft:sweet_berries"));
        assert!(!velors_gameplay::foxes::fox_food(
            catalog, "minecraft:stone"));
        assert!(!velors_gameplay::foxes::fox_food(
            catalog, "minecraft:does_not_exist"));
        let pearl = catalog.get("minecraft:ender_pearl").unwrap();
        assert_eq!(pearl.max_stack, 16);
        assert_eq!(pearl.use_cooldown.as_ref().map(|c| c.ticks()),
                   Some(20));
        let horn = catalog.get("minecraft:goat_horn").unwrap();
        assert_eq!(horn.use_cooldown.as_ref().map(|c| c.ticks()),
                   Some(140));
        assert_eq!(catalog.get("minecraft:diamond_pickaxe")
                       .unwrap().max_damage, 1561);
        assert_eq!(catalog.get("minecraft:iron_axe")
                       .unwrap().disable_blocking_seconds, 5.0);
        // Totem: Bedrock Regen II 40s, not Java 45s.
        let totem = catalog
            .get("minecraft:totem_of_undying").unwrap();
        let death = totem.death_protection.as_ref().unwrap();
        let velors_items::items::ConsumeEffect::ApplyEffects {
            effects, ..
        } = &death[1] else { panic!("apply_effects") };
        assert_eq!((effects[0].id.as_str(), effects[0].duration),
                   ("minecraft:regeneration", 40 * 20));
        let honey = catalog.get("minecraft:honey_bottle").unwrap();
        assert_eq!(honey.use_remainder.as_deref(),
                   Some("minecraft:glass_bottle"));
        assert_eq!(honey.consumable.as_ref().map(|c| c.ticks()),
                   Some(40));
        // Mapping: rename, aux variant, bare legacy absent,
        // beetroot food pin, snow layer, bedrock-keyed sample,
        // no post-1.21.50 spear family.
        assert!(catalog.get("minecraft:short_grass").is_some());
        assert!(catalog.get("minecraft:red_dye").is_some());
        assert!(catalog.get("minecraft:dye").is_none());
        assert_eq!(catalog.get("minecraft:beetroot")
                       .unwrap().food, Some((1, 1.2)));
        assert!(catalog.get("minecraft:snow").is_some());
        assert!(catalog.get("minecraft:snow_block").is_some());
        assert!(catalog.get("minecraft:allow").is_some());
        assert!(item_catalog_audit().bedrock_keyed
                    .iter().any(|id| id == "minecraft:allow"));
        assert!(catalog.get("minecraft:spear").is_none());
        // Shield blocks_attacks reaches catalog readers
        // (piglin admire-finish keeps an off-hand shield):
        // present on the entry and via Velors's own
        // `BlocksAttacks::of_stack` over a bare stack, absent
        // for a sword.
        let shield = catalog.get("minecraft:shield").unwrap();
        assert!(shield.blocks_attacks.is_some());
        let bare_shield = velors_items::items::ItemStack::new(
            "minecraft:shield", 1);
        assert!(velors_items::items::BlocksAttacks::of_stack(
            &bare_shield, Some(shield)).is_some());
        let sword = catalog.get("minecraft:iron_sword").unwrap();
        assert!(sword.blocks_attacks.is_none());
        let bare_sword = velors_items::items::ItemStack::new(
            "minecraft:iron_sword", 1);
        assert!(velors_items::items::BlocksAttacks::of_stack(
            &bare_sword, Some(sword)).is_none());
        // Merged extras: villager food + armor modifier.
        assert_eq!(catalog.villager_food("minecraft:bread"),
                   Some(4));
        let chest = catalog
            .get("minecraft:diamond_chestplate").unwrap();
        assert!(chest.modifiers.iter().any(|m| {
            m.attribute == "minecraft:armor" && m.amount == 8.0
        }));
        // Tags + block_items.
        assert!(catalog.item_in_tag(
            "minecraft:piglin_loved", "minecraft:gold_ingot"));
        assert!(catalog.item_in_tag(
            "minecraft:villager_picks_up", "minecraft:bread"));
        assert_eq!(catalog.tag_members(
                       velors_items::items::TagRegistry::Item,
                       "minecraft:planks")
                       .map(|m| m.len()),
                   Some(PLANKS_TAG_MEMBERS.len()));
        assert_eq!(catalog.block_items
                       .get("minecraft:stone").map(|s| s.as_str()),
                   Some("minecraft:stone"));
        for item in catalog.block_items.values() {
            assert!(catalog.get(item).is_some(), "{item}");
        }
    }

    #[test]
    fn unknown_potion_aux_refused_by_every_api() {
        // Known table is exhaustive and self-consistent:
        // every aux resolves kind <-> def <-> plan.
        assert_eq!(POTION_AUX.len(), POTIONS.len());
        for (aux, kind) in POTION_AUX {
            assert!(is_known_potion_aux(*aux), "{aux}");
            assert_eq!(potion_kind_from_aux(*aux), Some(*kind));
            assert_eq!(potion_def_from_aux(*aux).map(|d| d.kind),
                       Some(*kind));
            assert_eq!(potion_aux_from_kind(kind), Some(*aux));
            assert!(consumable_plan("minecraft:potion", *aux,
                                    false).is_some(), "{kind}");
            assert!(tipped_arrow_effect(*aux).is_some(), "{kind}");
        }
        // Aux 0 is real water (known, effect-free) -- the
        // refusal below must never be confused with it.
        let water = consumable_plan("minecraft:potion", 0, false)
            .unwrap();
        assert!(water.consumable.effects.is_empty());
        assert_eq!(water.ticks, 32);
        // Unknown aux: every aux-taking API refuses (None),
        // none falls back to water/clamps/applies nothing
        // after a timed drink.
        for aux in [47, 48, 63, 64, 999, u32::MAX] {
            assert!(!is_known_potion_aux(aux), "{aux}");
            assert_eq!(potion_kind_from_aux(aux), None, "{aux}");
            assert_eq!(potion_def_from_aux(aux), None, "{aux}");
            assert!(velors_consumable_meta("potion", aux)
                        .is_none(), "{aux}");
            assert!(velors_consumable_for_use("potion", aux,
                                               false).is_none(),
                    "{aux}");
            assert!(consumable_plan("minecraft:potion", aux,
                                    false).is_none(), "{aux}");
            assert!(consumable_plan_with_flower(
                        "minecraft:potion", aux, true,
                        Some("wither_rose")).is_none(), "{aux}");
            assert!(tipped_arrow_effect(aux).is_none(), "{aux}");
            for item in ["minecraft:potion",
                         "minecraft:splash_potion",
                         "minecraft:lingering_potion"] {
                assert_eq!(creative_variant_name(item, aux),
                           None, "{item} {aux}");
            }
            // Dispenser refusal is a plain drop: never mud
            // (water-only), never an applied effect.
            assert_eq!(dispenser_action_meta("minecraft:potion",
                                             aux),
                       DispenserAction::DropItem, "{aux}");
        }
        assert_eq!(dispenser_action_meta("minecraft:potion", 0),
                   DispenserAction::MakeMud);
        // Thrown forms are never a drink plan, known aux or
        // not -- the throw path validates aux separately.
        for item in ["splash_potion", "lingering_potion"] {
            assert!(consumable_plan(item, 14, false).is_none(),
                    "{item}");
            assert!(is_known_potion_aux(14));
        }
    }

    #[test]
    fn consumable_plan_adoption_contract() {
        // Start plan (ticks/animation) and completion plan
        // (effects/remainder/cooldown) agree on ticks for
        // every adopted path; near-trial changes only the
        // ominous effect, never ticks or remainder.
        for (item, meta, ticks) in [
            ("minecraft:apple", 0, 32),
            ("minecraft:dried_kelp", 0, 16),
            ("minecraft:honey_bottle", 0, 40),
            ("minecraft:potion", 14, 32),
            ("minecraft:ominous_bottle", 4, 32),
        ] {
            for near in [false, true] {
                let plan = consumable_plan(item, meta, near)
                    .unwrap();
                assert_eq!(plan.ticks, ticks, "{item} {near}");
                assert_eq!(i64::from(plan.consumable.ticks()),
                           ticks, "{item} {near}");
            }
        }
        let far = consumable_plan("ominous_bottle", 4, false)
            .unwrap();
        let near = consumable_plan("ominous_bottle", 4, true)
            .unwrap();
        assert_eq!(far.use_remainder, near.use_remainder);
        assert_eq!(far.use_remainder.as_deref(),
                   Some("minecraft:glass_bottle"));
        assert_ne!(far.consumable.effects,
                   near.consumable.effects);
        // Food row + remainder + cooldown ride in the plan;
        // drinks feed nothing.
        let stew = consumable_plan("mushroom_stew", 0, false)
            .unwrap();
        assert!(stew.food.is_some());
        assert_eq!(stew.use_remainder.as_deref(),
                   Some("minecraft:bowl"));
        assert_eq!(stew.use_cooldown_ticks, 0);
        let potion = consumable_plan("potion", 14, false)
            .unwrap();
        assert!(potion.food.is_none());
        assert!(potion.instant_effects.is_empty());
        // Instant specs are flagged for the instant route
        // and carry duration 0 in the component -- the
        // applier must never apply them as timed effects.
        let heal = consumable_plan("potion",
            potion_aux_from_kind("healing").unwrap(), false)
            .unwrap();
        assert_eq!(heal.instant_effects,
                   [("minecraft:instant_health".to_string(), 0)]);
    }

    #[test]
    fn route_b_catalog_prototype_not_stack_and_audit() {
        let catalog = item_catalog();
        let audit = item_catalog_audit();
        // Audit is derived, and says what it is not.
        assert_eq!(audit.tags, 13);
        assert!(audit.audit_line().contains(
            &format!("{} entries from {} rows",
                     audit.entries, audit.rows)),
                "{}", audit.audit_line());
        assert!(audit.audit_line().contains("not items.json"));
        assert_eq!(catalog.tag_members(
                       velors_items::items::TagRegistry::Item,
                       "minecraft:villager_picks_up")
                       .map(|m| m.len()),
                   Some(VILLAGER_PICKS_UP.len()));
        assert_eq!(catalog.tag_members(
                       velors_items::items::TagRegistry::Item,
                       "minecraft:piglin_loved")
                       .map(|m| m.len()),
                   Some(PIGLIN_LOVED.len()));
        // Unknown ids miss; the catalog invents nothing.
        assert!(catalog.get("minecraft:does_not_exist")
                    .is_none());
        // Catalog potion/ominous consumable is the meta-0
        // prototype (water / Bad Omen I) ONLY. A held
        // stack's effects come from consumable_plan by
        // aux/meta -- reading the catalog entry as the
        // stack would silently drink water.
        let proto = catalog.get("minecraft:potion").unwrap()
            .consumable.as_ref().unwrap();
        assert!(proto.effects.is_empty());
        let stack = consumable_plan("potion",
            potion_aux_from_kind("strong_swiftness").unwrap(),
            false).unwrap();
        assert!(!stack.consumable.effects.is_empty());
        assert_ne!(proto.effects, stack.consumable.effects);
        let ominous_proto = catalog
            .get("minecraft:ominous_bottle").unwrap()
            .consumable.as_ref().unwrap();
        let trial = consumable_plan("ominous_bottle", 4, true)
            .unwrap();
        assert_ne!(ominous_proto.effects,
                   trial.consumable.effects);
    }

}

#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_items_durability_repair {
    use super::*;

    #[test]
    fn tool_and_armor_max_durability_vanilla() {
        // Tool tiers, every kind.
        for (mat, max) in [("wooden", 59), ("stone", 131),
                           ("iron", 250), ("golden", 32),
                           ("diamond", 1561), ("netherite", 2031)] {
            for kind in ["pickaxe", "axe", "shovel", "hoe", "sword"] {
                assert_eq!(item_max_durability(
                    &format!("minecraft:{mat}_{kind}")), max,
                    "{mat}_{kind}");
            }
        }
        // Armor: base 11/16/15/13 x material multiplier.
        for (item, max) in [
            ("leather_helmet", 55), ("leather_chestplate", 80),
            ("leather_leggings", 75), ("leather_boots", 65),
            ("chainmail_helmet", 165), ("chainmail_chestplate", 240),
            ("iron_helmet", 165), ("iron_chestplate", 240),
            ("iron_leggings", 225), ("iron_boots", 195),
            ("golden_helmet", 77), ("golden_chestplate", 112),
            ("golden_leggings", 105), ("golden_boots", 91),
            ("diamond_helmet", 363), ("diamond_chestplate", 528),
            ("diamond_leggings", 495), ("diamond_boots", 429),
            ("netherite_helmet", 407), ("netherite_chestplate", 592),
            ("netherite_leggings", 555), ("netherite_boots", 481),
            ("turtle_helmet", 275), ("wolf_armor", 64),
        ] {
            assert_eq!(item_max_durability(item), max, "{item}");
        }
        // Specials; elytra agrees with the local constant.
        for (item, max) in [
            ("bow", 384), ("crossbow", 465), ("shield", 336),
            ("elytra", 432), ("shears", 238), ("trident", 250),
            // Fishing rod is 384 in Bedrock, not Java's 64;
            // sparkler/glow stick are Bedrock-only at 100.
            ("mace", 500), ("fishing_rod", 384),
            ("sparkler", 100), ("glow_stick", 100),
            ("flint_and_steel", 64), ("brush", 64),
            ("carrot_on_a_stick", 25),
            ("warped_fungus_on_a_stick", 100),
        ] {
            assert_eq!(item_max_durability(item), max, "{item}");
        }
        assert_eq!(i64::from(item_max_durability("minecraft:elytra")),
                   ELYTRA_DURABILITY);
        // Material-prefix lookalikes are not damageable, even
        // though inventory::max_durability alone reports a value.
        for item in ["minecraft:iron_ingot", "minecraft:diamond_block",
                     "minecraft:golden_carrot", "minecraft:stone_bricks",
                     "minecraft:leather", "minecraft:stick",
                     "minecraft:air"] {
            assert_eq!(item_max_durability(item), 0, "{item}");
        }
    }

    #[test]
    fn mining_wear_only_tool_component_items() {
        // Trident/mace have no tool component: mining wears 0
        // (hit wear is gameplay::durability_cost's).
        for held in ["minecraft:trident", "minecraft:mace",
                     "minecraft:bow", "minecraft:fake_pickaxe"] {
            assert_eq!(mining_tool_wear(Some(held), "minecraft:stone",
                                        1.5, false), 0, "{held}");
        }
        // Instant blocks wear nothing, shears included.
        assert_eq!(mining_tool_wear(Some("minecraft:shears"),
                                    "minecraft:tripwire", 0.0, false), 0);
        assert_eq!(mining_tool_wear(Some("minecraft:diamond_sword"),
                                    "minecraft:torch", 0.0, false), 0);
        // Unbreakable hardness wears nothing either.
        assert_eq!(mining_tool_wear(Some("minecraft:shears"),
                                    "minecraft:bedrock", -1.0, false), 0);
        // The vanilla table still holds.
        assert_eq!(mining_tool_wear(Some("minecraft:shears"),
                                    "minecraft:oak_leaves", 0.2, false), 1);
        assert_eq!(mining_tool_wear(Some("minecraft:iron_hoe"),
                                    "minecraft:stone", 1.5, false), 1);
        assert_eq!(mining_tool_wear(Some("minecraft:iron_sword"),
                                    "minecraft:stone", 1.5, false), 2);
    }

    #[test]
    fn live_catalog_readers_match_catalog_free_table() {
        // The four live-catalog readers must return exactly the
        // catalog-free Bedrock-table values, and the catalog
        // must actually key these ids (live path, not fallback).
        let catalog = item_catalog();
        for mat in ["wooden", "stone", "iron", "golden",
                    "diamond", "netherite"] {
            for kind in ["pickaxe", "axe", "shovel", "hoe",
                         "sword"] {
                let item = format!("minecraft:{mat}_{kind}");
                assert!(catalog.get(&item).is_some(), "{item}");
                assert_eq!(item_max_durability(&item),
                           item_max_durability_catalog_free(&item),
                           "{item}");
                assert_eq!(weapon_hit_wear(&item),
                           weapon_hit_wear_catalog_free(&item),
                           "{item}");
                assert_eq!(
                    mining_tool_wear(Some(&item),
                                     "minecraft:stone", 1.5, false),
                    if kind == "sword" { 2 } else { 1 }, "{item}");
            }
            let axe = format!("minecraft:{mat}_axe");
            assert_eq!(shield_disable_ticks(&axe), 100, "{axe}");
        }
        for item in ["minecraft:shears", "minecraft:trident",
                     "minecraft:mace", "minecraft:bow",
                     "minecraft:shield", "minecraft:elytra",
                     "minecraft:iron_helmet",
                     "minecraft:turtle_helmet",
                     "minecraft:wolf_armor"] {
            assert!(catalog.get(item).is_some(), "{item}");
            assert_eq!(item_max_durability(item),
                       item_max_durability_catalog_free(item),
                       "{item}");
            assert_eq!(weapon_hit_wear(item),
                       weapon_hit_wear_catalog_free(item), "{item}");
        }
        // Non-damageable and unknown ids: 0/None either way,
        // never a catalog-miss artefact.
        for item in ["minecraft:stick", "minecraft:iron_ingot",
                     "minecraft:fake_axe", "minecraft:air"] {
            assert_eq!(item_max_durability(item),
                       item_max_durability_catalog_free(item),
                       "{item}");
            assert_eq!(weapon_hit_wear(item),
                       weapon_hit_wear_catalog_free(item), "{item}");
        }
        assert_eq!(shield_disable_ticks("minecraft:fake_axe"), 0);
        assert_eq!(mining_tool_wear(Some("minecraft:shears"),
                                    "minecraft:oak_leaves",
                                    0.2, false), 1);
    }

    #[test]
    fn repair_materials_vanilla() {
        // Wooden gear + shield: any planks, not just oak.
        for plank in PLANKS_TAG_MEMBERS {
            assert!(is_repair_material("minecraft:wooden_pickaxe", plank),
                    "{plank}");
            assert!(is_repair_material("minecraft:shield", plank),
                    "{plank}");
        }
        assert!(!is_repair_material("minecraft:wooden_axe",
                                    "minecraft:oak_log"));
        // Stone tools: cobblestone, cobbled deepslate, blackstone.
        assert!(is_repair_material("minecraft:stone_sword",
                                   "minecraft:cobblestone"));
        assert!(is_repair_material("minecraft:stone_sword",
                                   "minecraft:cobbled_deepslate"));
        assert!(is_repair_material("minecraft:stone_sword",
                                   "blackstone"));
        // Mace: breeze rod.
        assert!(is_repair_material("minecraft:mace",
                                   "minecraft:breeze_rod"));
        assert!(!is_repair_material("minecraft:stone_sword",
                                    "minecraft:stone"));
        // Material gear, tools and armor alike.
        for (item, material) in [
            ("iron_pickaxe", "iron_ingot"),
            ("chainmail_chestplate", "iron_ingot"),
            ("golden_boots", "gold_ingot"),
            ("diamond_helmet", "diamond"),
            ("netherite_sword", "netherite_ingot"),
            ("leather_leggings", "leather"),
            // Bedrock ids (server.rs repair_material said scute).
            ("turtle_helmet", "turtle_scute"),
            ("elytra", "phantom_membrane"),
            ("wolf_armor", "armadillo_scute"),
        ] {
            assert!(is_repair_material(item, material), "{item}");
            assert!(!is_repair_material(item, "minecraft:stick"),
                    "{item}");
        }
        assert!(!is_repair_material("minecraft:turtle_helmet",
                                    "minecraft:scute"));
        // No material repair: combine/Mending only.
        for item in ["minecraft:bow", "minecraft:crossbow",
                     "minecraft:shears", "minecraft:trident",
                     "minecraft:fishing_rod",
                     "minecraft:flint_and_steel", "minecraft:brush",
                     "minecraft:iron_ingot", "minecraft:stick"] {
            assert!(repair_materials(item).is_empty(), "{item}");
            assert!(!is_repair_material(item, "minecraft:iron_ingot"),
                    "{item}");
        }
    }

    #[test]
    fn anvil_material_repair_end_to_end() {
        // Diamond pickaxe max 1561: ceil(1561/4) = 391 per diamond.
        assert_eq!(anvil_repair_with_material(
            "minecraft:diamond_pickaxe", 391, "minecraft:diamond", 64),
            Some((1, 0, 1)));
        assert_eq!(anvil_repair_with_material(
            "minecraft:diamond_pickaxe", 1561, "minecraft:diamond", 2),
            Some((2, 1561 - 782, 2)));
        // Undamaged, wrong material, no units: nothing happens.
        assert_eq!(anvil_repair_with_material(
            "minecraft:diamond_pickaxe", 0, "minecraft:diamond", 64),
            None);
        assert_eq!(anvil_repair_with_material(
            "minecraft:diamond_pickaxe", 100, "minecraft:iron_ingot", 64),
            None);
        assert_eq!(anvil_repair_with_material(
            "minecraft:diamond_pickaxe", 100, "minecraft:diamond", 0),
            None);
        // Armor + elytra through the same path (elytra max 432,
        // 108 per membrane; leather helmet 55, ceil(55/4) = 14).
        assert_eq!(anvil_repair_with_material(
            "minecraft:elytra", 431, "minecraft:phantom_membrane", 1),
            Some((1, 431 - 108, 1)));
        assert_eq!(anvil_repair_with_material(
            "minecraft:leather_helmet", 55, "minecraft:leather", 4),
            Some((4, 0, 4)));
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_items_audit_20261216 {
    use super::*;

    #[test]
    fn brew_corruption_exact_table() {
        let eye = "minecraft:fermented_spider_eye";
        // Long form survives corrupting.
        assert_eq!(brew_modifier("long_night_vision", eye),
                   Some("long_invisibility"));
        assert_eq!(brew_modifier("long_swiftness", eye),
                   Some("long_slowness"));
        assert_eq!(brew_modifier("long_leaping", eye),
                   Some("long_slowness"));
        assert_eq!(brew_modifier("long_mundane", eye),
                   Some("long_weakness"));
        // Enhanced swiftness/leaping cannot be corrupted.
        assert_eq!(brew_modifier("strong_swiftness", eye), None);
        assert_eq!(brew_modifier("strong_leaping", eye), None);
        // Strong healing/poison -> strong harming; long poison
        // -> plain harming.
        assert_eq!(brew_modifier("strong_healing", eye),
                   Some("strong_harming"));
        assert_eq!(brew_modifier("strong_poison", eye),
                   Some("strong_harming"));
        assert_eq!(brew_modifier("long_poison", eye), Some("harming"));
        // Bedrock-only strength corruption.
        assert_eq!(brew_modifier("strength", eye), Some("weakness"));
        assert_eq!(brew_modifier("strong_strength", eye),
                   Some("weakness"));
        assert_eq!(brew_modifier("long_strength", eye),
                   Some("long_weakness"));
        // Water + modifier ingredient (containers modifier branch
        // intercepts these before its base table).
        assert_eq!(brew_modifier("water", "minecraft:redstone"),
                   Some("mundane"));
        assert_eq!(brew_modifier("water", "minecraft:glowstone_dust"),
                   Some("thick"));
        // Already-corrupted / unrelated kinds refuse.
        assert_eq!(brew_modifier("invisibility", eye), None);
        assert_eq!(brew_modifier("fire_resistance", eye), None);
    }

    #[test]
    fn bone_meal_targets_exact() {
        for b in ["minecraft:wheat", "minecraft:oak_sapling",
                  "minecraft:brown_mushroom", "minecraft:poppy",
                  "minecraft:crimson_fungus", "minecraft:kelp"] {
            assert!(bone_meal_works(b), "{b}");
        }
        for b in ["minecraft:sugar_cane", "minecraft:cactus",
                  "minecraft:nether_wart", "minecraft:chorus_flower",
                  "minecraft:brown_mushroom_block",
                  "minecraft:stone"] {
            assert!(!bone_meal_works(b), "{b}");
        }
    }

    #[test]
    fn piston_tables_match_redstone_owner() {
        // Bedrock: crafter pushes, shulker box breaks, beacon /
        // sculk / vault are immovable, leaves and beds break.
        assert!(!piston_immovable("minecraft:crafter"));
        assert!(!piston_immovable("minecraft:red_shulker_box"));
        assert!(piston_breakable("minecraft:red_shulker_box"));
        for b in ["minecraft:beacon", "minecraft:sculk_sensor",
                  "minecraft:trial_spawner", "minecraft:vault",
                  "minecraft:obsidian", "minecraft:crying_obsidian"] {
            assert!(piston_immovable(b), "{b}");
        }
        for b in ["minecraft:oak_leaves", "minecraft:bed",
                  "minecraft:wheat", "minecraft:melon",
                  "minecraft:oak_door"] {
            assert!(piston_breakable(b), "{b}");
            assert!(!piston_immovable(b), "{b}");
        }
        assert!(!piston_breakable("minecraft:stone"));
        assert!(!piston_immovable("minecraft:stone"));
    }

    #[test]
    fn fortune_uniform_bonus_caps() {
        // Command-level Fortune still multiplies ores.
        assert!(fortune_multiplier(5, 0.01) >= 5);
        assert_eq!(fortune_multiplier(0, 0.01), 1);
        let count = |block: &str, fortune: i32, roll: f64| {
            block_drops_enchanted(block, 0, false, fortune, roll)
                .unwrap()[0].1
        };
        for roll in [0.0, 0.25, 0.5, 0.75, 0.999] {
            // Glowstone never exceeds 4 dust, even Fortune III.
            assert!((2..=4).contains(
                &count("minecraft:glowstone", 3, roll)), "{roll}");
            // Redstone ore: 4..=8 at Fortune III (never x4).
            assert!((4..=8).contains(
                &count("minecraft:redstone_ore", 3, roll)), "{roll}");
            assert!((4..=5).contains(
                &count("minecraft:redstone_ore", 0, roll)), "{roll}");
        }
        // Fortune raises the melon / sea-lantern maximum.
        assert_eq!(count("minecraft:melon", 0, 0.999), 7);
        assert_eq!(count("minecraft:melon", 3, 0.999), 9);
        assert_eq!(count("minecraft:sea_lantern", 0, 0.999), 3);
        assert_eq!(count("minecraft:sea_lantern", 3, 0.999), 5);
        // Lapis base reaches 9; amethyst cluster drops shards.
        assert_eq!(count("minecraft:lapis_ore", 0, 0.999), 9);
        assert_eq!(count("minecraft:amethyst_cluster", 0, 0.5), 4);
        // Leaves drop real plants.
        let d = block_drops_enchanted("minecraft:azalea_leaves", 0,
                                      false, 0, 0.01).unwrap();
        assert_eq!(d, vec![("minecraft:azalea".to_string(), 1)]);
        let d = block_drops_enchanted("minecraft:mangrove_leaves", 0,
                                      false, 0, 0.01).unwrap();
        assert_eq!(d,
                   vec![("minecraft:mangrove_propagule".to_string(), 1)]);
    }

    #[test]
    fn fishing_bedrock_pools() {
        // Treasure is reachable without open water in Bedrock:
        // roll into the treasure band (fish 85, treasure 5).
        let (item, _) = fishing_loot(0.87, 0.5, 0, false);
        assert_ne!(item, "minecraft:lily_pad");
        assert!(matches!(item, "minecraft:bow"
            | "minecraft:enchanted_book" | "minecraft:fishing_rod"
            | "minecraft:name_tag" | "minecraft:nautilus_shell"
            | "minecraft:saddle"), "{item}");
        // Junk band can yield the damaged rod (last junk entry).
        let (item, _) = fishing_loot(0.99, 0.999, 0, true);
        assert_eq!(item, "minecraft:fishing_rod");
        // Fish band unchanged.
        let (item, xp) = fishing_loot(0.5, 0.1, 0, true);
        assert_eq!(item, "minecraft:cod");
        assert!((1..=6).contains(&xp));
    }

    #[test]
    fn suffix_traps_and_classifier_drift() {
        // Crop stems are not strippable; nether stems are.
        for b in ["minecraft:melon_stem", "minecraft:pumpkin_stem",
                  "minecraft:attached_melon_stem",
                  "minecraft:attached_pumpkin_stem"] {
            assert_eq!(stripped_variant(b), None, "{b}");
            assert_eq!(item_on_block("minecraft:iron_axe", b),
                       ItemOnBlock::None, "{b}");
        }
        assert_eq!(stripped_variant("minecraft:crimson_stem")
            .as_deref(), Some("minecraft:stripped_crimson_stem"));
        assert_eq!(stripped_variant("minecraft:warped_hyphae")
            .as_deref(), Some("minecraft:stripped_warped_hyphae"));
        // Axe scrape only where a scrape result exists.
        for b in ["minecraft:copper_block", "minecraft:copper_ore",
                  "minecraft:deepslate_copper_ore",
                  "minecraft:raw_copper_block"] {
            assert_eq!(item_on_block("minecraft:iron_axe", b),
                       ItemOnBlock::None, "{b}");
        }
        assert_eq!(item_on_block("minecraft:iron_axe",
            "minecraft:oxidized_copper"), ItemOnBlock::Scrape);
        assert_eq!(item_on_block("minecraft:iron_axe",
            "minecraft:waxed_copper_block"), ItemOnBlock::Scrape);
        // flower_bed is a flower, not a two-cell bed.
        assert_eq!(placement_companion_offset(
            "minecraft:flower_bed", 5), None);
        assert_eq!(placement_companion_offset(
            "minecraft:red_bed", 5), Some((1, 0, 0)));
        assert_eq!(placement_support("minecraft:flower_bed"),
                   PlacementSupport::SolidBelow);
        // Small flowers / crop forms need soil, not stone.
        for b in ["minecraft:poppy", "minecraft:dandelion",
                  "minecraft:oxeye_daisy", "minecraft:sunflower",
                  "minecraft:torchflower_crop",
                  "minecraft:pitcher_crop"] {
            assert_eq!(placement_support(b),
                       PlacementSupport::SoilBelow, "{b}");
            if b.contains("crop") {
                assert!(soil_supports(b, "minecraft:farmland"),
                        "{b}");
                assert!(!soil_supports(b, "minecraft:grass_block"),
                        "{b}");
            } else {
                assert!(soil_supports(b, "minecraft:grass_block"),
                        "{b}");
            }
        }
        assert!(!soil_supports("minecraft:poppy",
                               "minecraft:stone"));
        // The flowers themselves are not farmland-only.
        assert!(soil_supports("minecraft:torchflower",
                              "minecraft:dirt"));
        assert!(soil_supports("minecraft:pitcher_plant",
                              "minecraft:grass_block"));
    }

    #[test]
    fn drop_and_bonemeal_edges() {
        // Plain glass pane silk-drops itself.
        assert_eq!(silk_touch_drop("minecraft:glass_pane")
            .as_deref(), Some("minecraft:glass_pane"));
        assert_eq!(block_drops_enchanted(
            "minecraft:glass_pane", 0, true, 0, 0.5).unwrap(),
            vec![("minecraft:glass_pane".to_string(), 1)]);
        // Command-level Fortune keeps gravel at 100% flint.
        for fortune in [3, 4, 10] {
            assert_eq!(block_drops_enchanted(
                "minecraft:gravel", 0, false, fortune, 0.999)
                .unwrap(),
                vec![("minecraft:flint".to_string(), 1)],
                "fortune {fortune}");
        }
        // Birch leaves: no apple band, stick band starts
        // right after the sapling band (0.05..0.07).
        assert_eq!(block_drops_enchanted(
            "minecraft:birch_leaves", 0, false, 0, 0.052).unwrap(),
            vec![("minecraft:stick".to_string(), 1)]);
        assert_eq!(block_drops_enchanted(
            "minecraft:birch_leaves", 0, false, 0, 0.075).unwrap(),
            Vec::<(String, i32)>::new());
        // Oak keeps its apple band (0.05..0.055), then sticks.
        assert_eq!(block_drops_enchanted(
            "minecraft:oak_leaves", 0, false, 0, 0.052).unwrap(),
            vec![("minecraft:apple".to_string(), 1)]);
        assert_eq!(block_drops_enchanted(
            "minecraft:oak_leaves", 0, false, 0, 0.06).unwrap(),
            vec![("minecraft:stick".to_string(), 1)]);
        // Nether wart / mushroom blocks: no bone-meal growth.
        assert_eq!(bone_meal_growth_jump("minecraft:nether_wart",
                                         0.5), 0);
        assert!(!bone_meal_works("minecraft:nether_wart"));
        assert_eq!(bone_meal_sapling_chance(
            "minecraft:brown_mushroom_block"), 0.0);
        assert_eq!(bone_meal_sapling_chance(
            "minecraft:brown_mushroom"), 0.4);
        // Negative levels / air never help.
        assert!(!piston_pullable("minecraft:air"));
        assert!(piston_pullable("minecraft:stone"));
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_items_audit_20261216b {
    use super::*;

    #[test]
    fn crop_drop_ranges_match_vanilla() {
        let count = |block: &str, growth: i32, fortune: i32,
                     roll: f64, item: &str| {
            block_drops_enchanted(block, growth, false, fortune, roll)
                .unwrap().into_iter()
                .find(|(n, _)| n == item).map_or(0, |(_, c)| c)
        };
        // Mature carrots/potatoes 1..=4 (was 1..=3), Fortune
        // raises the maximum by its level.
        assert_eq!(count("minecraft:carrots", 7, 0, 0.0,
                         "minecraft:carrot"), 1);
        assert_eq!(count("minecraft:carrots", 7, 0, 0.999,
                         "minecraft:carrot"), 4);
        assert_eq!(count("minecraft:carrots", 7, 3, 0.999,
                         "minecraft:carrot"), 7);
        assert_eq!(count("minecraft:potatoes", 7, 0, 0.999,
                         "minecraft:potato"), 4);
        // Wheat/beetroot seeds 0..=3 (was 1..=2, never 0).
        assert_eq!(count("minecraft:wheat", 7, 0, 0.0,
                         "minecraft:wheat_seeds"), 0);
        assert_eq!(count("minecraft:wheat", 7, 0, 0.999,
                         "minecraft:wheat_seeds"), 3);
        assert_eq!(count("minecraft:beetroots", 3, 0, 0.999,
                         "minecraft:beetroot_seeds"), 3);
        // Nether wart 2..=4 (was 2..=3).
        assert_eq!(count("minecraft:nether_wart", 3, 0, 0.0,
                         "minecraft:nether_wart"), 2);
        assert_eq!(count("minecraft:nether_wart", 3, 0, 0.999,
                         "minecraft:nether_wart"), 4);
        // Roll of exactly 1.0 cannot exceed the maximum.
        assert_eq!(count("minecraft:lapis_ore", 0, 0, 1.0,
                         "minecraft:lapis_lazuli"), 9);
        assert_eq!(count("minecraft:carrots", 7, 0, 1.0,
                         "minecraft:carrot"), 4);
        assert_eq!(bone_meal_growth_jump("minecraft:wheat", 1.0), 5);
    }

    #[test]
    fn classifier_suffix_traps_cont() {
        // Coloured beds are beds; flower_bed is not.
        assert_eq!(block_interact("minecraft:bed"),
                   BlockInteract::Bed);
        assert_eq!(block_interact("minecraft:red_bed"),
                   BlockInteract::Bed);
        assert_ne!(block_interact("minecraft:flower_bed"),
                   BlockInteract::Bed);
        // Bare shulker box is a container like the coloured ones.
        assert_eq!(block_interact("minecraft:shulker_box"),
                   BlockInteract::Container);
        // Dispenser places bamboo rafts, not just boats.
        for item in ["minecraft:bamboo_raft",
                     "minecraft:bamboo_chest_raft",
                     "minecraft:oak_boat", "minecraft:oak_chest_boat"] {
            assert_eq!(dispenser_action(item),
                       DispenserAction::PlaceBoatMinecart, "{item}");
        }
        // Copper ingot is not waxable/scrapable.
        assert_eq!(waxed_variant("minecraft:copper_ingot"), None);
        assert_eq!(scraped_variant("minecraft:waxed_copper_ingot"),
                   None);
        assert!(waxed_variant("minecraft:copper_block").is_some());
        // small_dripleaf single cell; tall_seagrass two cells.
        assert_eq!(placement_companion_offset(
            "minecraft:small_dripleaf", 3), None);
        assert_eq!(placement_companion_offset(
            "minecraft:tall_seagrass", 3), Some((0, 1, 0)));
        // Tall grass/fern need soil, not stone.
        for b in ["minecraft:tall_grass", "minecraft:large_fern"] {
            assert_eq!(placement_support(b),
                       PlacementSupport::SoilBelow, "{b}");
            assert!(!soil_supports(b, "minecraft:stone"), "{b}");
        }
        // Reinforced deepslate breaks (hardness 55); portal does not.
        assert!(!block_unbreakable("minecraft:reinforced_deepslate"));
        assert!(block_unbreakable("minecraft:nether_portal"));
        assert!(block_unbreakable("minecraft:bedrock"));
    }

    #[test]
    fn silk_only_plants_and_glass_drop_nothing_bare() {
        for b in ["minecraft:snow", "minecraft:sculk_vein",
                  "minecraft:glow_lichen", "minecraft:vine",
                  "minecraft:hanging_roots", "minecraft:tall_seagrass"] {
            assert_eq!(silk_touch_drop(b).as_deref(),
                       Some(b), "{b}");
        }
        for b in ["minecraft:glass_pane", "minecraft:red_stained_glass",
                  "minecraft:red_stained_glass_pane",
                  "minecraft:sculk_vein", "minecraft:glow_lichen",
                  "minecraft:vine", "minecraft:seagrass"] {
            assert_eq!(block_drops_enchanted(b, 0, false, 0, 0.5),
                       Some(Vec::new()), "{b}");
        }
    }

    #[test]
    fn catalog_piglin_tags_and_villager_food_vanilla() {
        let catalog = item_catalog();
        // Preferred weapons: golden sword + crossbow only.
        assert!(catalog.item_in_tag(
            "minecraft:piglin_preferred_weapons",
            "minecraft:golden_sword"));
        assert!(catalog.item_in_tag(
            "minecraft:piglin_preferred_weapons",
            "minecraft:crossbow"));
        for item in ["minecraft:golden_axe", "minecraft:golden_helmet",
                     "minecraft:golden_pickaxe"] {
            assert!(!catalog.item_in_tag(
                "minecraft:piglin_preferred_weapons", item), "{item}");
            // ...but babies still ignore them.
            assert!(catalog.item_in_tag(
                "minecraft:ignored_by_piglin_babies", item), "{item}");
        }
        // Repellents: soul-fire blocks, not warped fungus.
        assert!(catalog.item_in_tag(
            "minecraft:piglin_repellents", "minecraft:soul_torch"));
        assert!(!catalog.item_in_tag(
            "minecraft:piglin_repellents", "minecraft:warped_fungus"));
        // Villager food: bread/carrot/potato/beetroot only.
        assert_eq!(catalog.villager_food("minecraft:bread"), Some(4));
        assert_eq!(catalog.villager_food("minecraft:carrot"), Some(1));
        assert_eq!(catalog.villager_food("minecraft:cooked_beef"),
                   None);
        assert_eq!(catalog.villager_food("minecraft:cooked_porkchop"),
                   None);
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_items_audit_20261216c {
    use super::*;

    #[test]
    fn bedrock_spellings_match_java_keyed_tables() {
        // Dye items: lapis = blue, cocoa = brown (sheep dye,
        // catalog dye component, firework colour).
        assert_eq!(dye_color_index("minecraft:lapis_lazuli"), Some(11));
        assert_eq!(dye_color_index("minecraft:cocoa_beans"), Some(12));
        assert_eq!(item_on_entity("minecraft:lapis_lazuli",
                                  "minecraft:sheep"),
                   ItemOnEntity::Dye);
        assert!(velors_items::firework::DYE_FIREWORK_COLORS
            .get(dye_color_index("minecraft:cocoa_beans").unwrap()
                 as usize)
            .is_some());
        // Compost: held items carry Bedrock ids.
        assert_eq!(compost_chance("minecraft:waterlily"), Some(0.65));
        assert_eq!(compost_chance("minecraft:melon_block"), Some(0.65));
        assert_eq!(compost_chance("minecraft:azalea_leaves_flowered"),
                   Some(0.50));
        assert_eq!(compost_chance("minecraft:tallgrass"), Some(0.30));
        // Hoe/shovel/bottle on Bedrock block ids.
        assert_eq!(till_result("minecraft:grass_path"),
                   Some("minecraft:farmland"));
        assert_eq!(till_result("minecraft:dirt_with_roots"),
                   Some("minecraft:dirt"));
        assert!(path_result("minecraft:dirt_with_roots").is_some());
        assert_eq!(mud_result("minecraft:dirt_with_roots"),
                   Some("minecraft:mud"));
        assert_eq!(item_on_block("minecraft:iron_hoe",
                                 "minecraft:grass_path"),
                   ItemOnBlock::Till);
        // Drops/XP: melon Fortune, quartz, dead bush, web,
        // frogspawn, flowering azalea leaves.
        let count = |b: &str, fortune: i32, roll: f64| {
            block_drops_enchanted(b, 3, false, fortune, roll)
                .unwrap().iter().map(|(_, c)| *c).sum::<i32>()
        };
        assert_eq!(count("minecraft:melon_block", 0, 0.999), 7);
        assert_eq!(count("minecraft:melon_block", 3, 0.999), 9);
        assert_eq!(count("minecraft:quartz_ore", 0, 0.5), 1);
        assert!(ore_xp("minecraft:quartz_ore", false, 0.999) >= 2);
        assert_eq!(count("minecraft:deadbush", 0, 0.0), 0);
        assert_eq!(count("minecraft:deadbush", 0, 0.999), 2);
        assert_eq!(block_drops_enchanted("minecraft:web", 0,
                                         false, 0, 0.5),
                   Some(vec![("minecraft:string".to_string(), 1)]));
        assert_eq!(block_drops_enchanted("minecraft:frog_spawn", 0,
                                         false, 0, 0.5),
                   Some(Vec::new()));
        // Silk returns the Bedrock item id.
        for b in ["melon_block", "deadbush", "web",
                  "dirt_with_roots", "frog_spawn",
                  "azalea_leaves_flowered"] {
            assert_eq!(silk_touch_drop(&format!("minecraft:{b}")),
                       Some(format!("minecraft:{b}")), "{b}");
        }
        // Cocoa / sweet-berry Fortune maxima.
        assert_eq!(count("minecraft:cocoa", 0, 0.999), 3);
        // growth=3 here is past cocoa maturity (>= 2).
        assert_eq!(count("minecraft:cocoa", 3, 0.999), 6);
        assert_eq!(count("minecraft:sweet_berry_bush", 0, 0.999), 3);
        assert_eq!(count("minecraft:sweet_berry_bush", 3, 0.999), 6);
        // Classification tables.
        assert_eq!(block_contact_damage("minecraft:magma", false)
                       .map(|d| d.0), Some(1.0));
        assert_eq!(block_interact("minecraft:noteblock"),
                   BlockInteract::Redstone);
        assert!(will_destroy_effects("minecraft:trip_wire",
                                     Some("minecraft:shears"),
                                     false, false, false)
                    .disarm_tripwire);
        assert!(block_unbreakable("minecraft:portal"));
        assert!(soil_supports("minecraft:reeds", "minecraft:dirt"));
        assert!(sugar_cane_survives("minecraft:reeds", false));
        // Fishing junk is the Bedrock lily item id.
        let (item, _) = fishing_loot(0.999, 0.0, 0, true);
        assert_eq!(item, "minecraft:waterlily");
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_items_audit_20261216d {
    use super::*;

    #[test]
    fn bucket_target_and_classifier_edges() {
        // Flowing liquid is not scoopable; source still is.
        for b in ["minecraft:flowing_water",
                  "minecraft:flowing_lava"] {
            assert_eq!(bucket_fill(b), None, "{b}");
            assert_eq!(item_on_block("minecraft:bucket", b),
                       ItemOnBlock::None, "{b}");
        }
        assert_eq!(bucket_fill("minecraft:water"),
                   Some("minecraft:water_bucket"));
        assert_eq!(bucket_fill("minecraft:lava"),
                   Some("minecraft:lava_bucket"));
        // Target: ceil, any hit >= 1, no hit = 0, centre 15.
        assert_eq!(target_signal(0.0), 0);
        assert_eq!(target_signal(0.01), 1);
        assert_eq!(target_signal(0.5), 8);
        assert_eq!(target_signal(1.0), 15);
        // Lapis/cocoa dye signs like *_dye items.
        for dye in ["minecraft:lapis_lazuli",
                    "minecraft:cocoa_beans",
                    "minecraft:red_dye"] {
            assert_eq!(item_on_block(dye, "minecraft:oak_sign"),
                       ItemOnBlock::SignEdit, "{dye}");
        }
        // Bare Bedrock carpet dresses a llama.
        assert_eq!(entity_interact_extra(
            "minecraft:carpet", "minecraft:llama"),
            Some("llama_carpet"));
        assert_eq!(entity_interact_extra(
            "minecraft:red_carpet", "minecraft:trader_llama"),
            Some("llama_carpet"));
        // Bone meal works on nylium, still not on nether wart.
        for b in ["minecraft:crimson_nylium",
                  "minecraft:warped_nylium"] {
            assert!(bone_meal_works(b), "{b}");
        }
        assert!(!bone_meal_works("minecraft:nether_wart"));
    }

    #[test]
    fn silk_deepslate_chorus_and_leaf_fortune_tables() {
        assert_eq!(silk_touch_drop("minecraft:deepslate")
            .as_deref(), Some("minecraft:deepslate"));
        assert_eq!(block_drops_enchanted(
            "minecraft:deepslate", 0, false, 0, 0.5).unwrap(),
            vec![("minecraft:cobbled_deepslate".to_string(), 1)]);
        assert_eq!(block_drops_enchanted(
            "minecraft:deepslate", 0, true, 0, 0.5).unwrap(),
            vec![("minecraft:deepslate".to_string(), 1)]);
        // Chorus plant is not a silk drop.
        assert_eq!(silk_touch_drop("minecraft:chorus_plant"),
                   None);
        // Leaf Fortune III sapling band reaches 10% (oak) /
        // 4.17% (jungle); Fortune 0 bands unchanged.
        let drop = |b: &str, fortune: i32, roll: f64| {
            block_drops_enchanted(b, 0, false, fortune, roll)
                .unwrap()
        };
        assert_eq!(drop("minecraft:oak_leaves", 3, 0.099),
                   vec![("minecraft:oak_sapling".to_string(), 1)]);
        assert_eq!(drop("minecraft:jungle_leaves", 3, 0.04),
                   vec![("minecraft:jungle_sapling".to_string(), 1)]);
        // Past the III sapling+apple bands, stick band ends
        // at 0.10+0.00833+0.0333 = 0.1416.
        assert_eq!(drop("minecraft:oak_leaves", 3, 0.14),
                   vec![("minecraft:stick".to_string(), 1)]);
        assert!(drop("minecraft:oak_leaves", 3, 0.15).is_empty());
        assert_eq!(drop("minecraft:oak_leaves", 0, 0.052),
                   vec![("minecraft:apple".to_string(), 1)]);
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_items_audit_20261216e {
    use super::*;

    #[test]
    fn plain_copper_wax_scrape_bedrock_names() {
        // The one irregular family: copper_block <-> waxed_copper.
        assert_eq!(waxed_variant("minecraft:copper_block").as_deref(),
                   Some("minecraft:waxed_copper"));
        assert_eq!(scraped_variant("minecraft:waxed_copper").as_deref(),
                   Some("minecraft:copper_block"));
        assert_eq!(scraped_variant("minecraft:exposed_copper").as_deref(),
                   Some("minecraft:copper_block"));
        // Regular families keep prefix arithmetic.
        assert_eq!(waxed_variant("minecraft:exposed_copper").as_deref(),
                   Some("minecraft:waxed_exposed_copper"));
        assert_eq!(scraped_variant("minecraft:waxed_exposed_copper")
                       .as_deref(),
                   Some("minecraft:exposed_copper"));
        assert_eq!(scraped_variant("minecraft:weathered_copper")
                       .as_deref(),
                   Some("minecraft:exposed_copper"));
        assert_eq!(item_on_block("minecraft:iron_axe",
                                 "minecraft:waxed_copper"),
                   ItemOnBlock::Scrape);
        assert_eq!(item_on_block("minecraft:iron_axe",
                                 "minecraft:exposed_copper"),
                   ItemOnBlock::Scrape);
    }

    #[test]
    fn snow_block_and_beetroot_crop_and_bamboo_soil() {
        // Snow block: 4 snowballs bare, itself with silk.
        assert_eq!(block_drops_enchanted("minecraft:snow", 0, false,
                                         0, 0.5).unwrap(),
                   vec![("minecraft:snowball".to_string(), 4)]);
        assert_eq!(block_drops_enchanted("minecraft:snow", 0, true,
                                         0, 0.5).unwrap(),
                   vec![("minecraft:snow".to_string(), 1)]);
        // Bedrock beetroot crop: soil below, farmland only;
        // the beetroot food item still composts at 65%.
        assert_eq!(placement_support("minecraft:beetroot"),
                   PlacementSupport::SoilBelow);
        assert!(soil_supports("minecraft:beetroot",
                              "minecraft:farmland"));
        assert!(!soil_supports("minecraft:beetroot",
                               "minecraft:dirt"));
        assert_eq!(compost_chance("minecraft:beetroot"), Some(0.65));
        // Bamboo on sand/gravel/itself; cane on mycelium/moss.
        for below in ["minecraft:sand", "minecraft:red_sand",
                      "minecraft:gravel", "minecraft:bamboo",
                      "minecraft:grass_block"] {
            assert!(soil_supports("minecraft:bamboo", below),
                    "{below}");
        }
        assert!(!soil_supports("minecraft:bamboo",
                               "minecraft:stone"));
        for below in ["minecraft:mycelium", "minecraft:moss_block"] {
            assert!(soil_supports("minecraft:sugar_cane", below),
                    "{below}");
        }
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_items_audit_20261216f {
    use super::*;

    #[test]
    fn lit_state_variants_classify_like_base() {
        // Burning furnace variants are still containers.
        for b in ["minecraft:furnace", "minecraft:lit_furnace",
                  "minecraft:blast_furnace",
                  "minecraft:lit_blast_furnace",
                  "minecraft:smoker", "minecraft:lit_smoker",
                  "minecraft:stonecutter",
                  "minecraft:stonecutter_block"] {
            assert_eq!(block_interact(b), BlockInteract::Container,
                       "{b}");
        }
        for b in ["minecraft:redstone_lamp",
                  "minecraft:lit_redstone_lamp"] {
            assert_eq!(block_interact(b), BlockInteract::Redstone,
                       "{b}");
        }
    }

    #[test]
    fn berry_vines_and_candle_cake_hand_use() {
        let ctx = BlockUseContext::default();
        for b in ["minecraft:cave_vines_body_with_berries",
                  "minecraft:cave_vines_head_with_berries"] {
            assert_eq!(block_interact(b), BlockInteract::HandUse,
                       "{b}");
            assert_eq!(block_use_without_item(b, &ctx),
                       InteractionResult::Success, "{b}");
        }
        // Plain cave vines carry no berries to harvest.
        assert_eq!(block_interact("minecraft:cave_vines"),
                   BlockInteract::None);
        assert_eq!(block_use_without_item("minecraft:cave_vines",
                                          &ctx),
                   InteractionResult::Pass);
        for b in ["minecraft:candle_cake",
                  "minecraft:red_candle_cake",
                  "minecraft:white_candle_cake"] {
            assert_eq!(block_interact(b), BlockInteract::HandUse,
                       "{b}");
            // Removing the candle is not hunger-gated.
            assert_eq!(block_use_without_item(b, &ctx),
                       InteractionResult::Success, "{b}");
        }
    }

    #[test]
    fn lit_redstone_ore_drops_xp_and_silk() {
        let count = |b: &str, fortune: i32, roll: f64| {
            block_drops_enchanted(b, 0, false, fortune, roll)
                .unwrap()[0].1
        };
        for b in ["minecraft:lit_redstone_ore",
                  "minecraft:lit_deepslate_redstone_ore"] {
            assert_eq!(count(b, 0, 0.0), 4, "{b}");
            assert_eq!(count(b, 0, 0.999), 5, "{b}");
            assert_eq!(count(b, 3, 0.999), 8, "{b}");
            assert_eq!(ore_xp(b, false, 0.0), 1, "{b}");
            assert_eq!(ore_xp(b, false, 0.999), 5, "{b}");
            assert_eq!(ore_xp(b, true, 0.999), 0, "{b}");
        }
        // Silk returns the unlit ore item, never a lit item.
        assert_eq!(silk_touch_drop("minecraft:lit_redstone_ore")
                       .as_deref(),
                   Some("minecraft:redstone_ore"));
        assert_eq!(
            silk_touch_drop("minecraft:lit_deepslate_redstone_ore")
                .as_deref(),
            Some("minecraft:deepslate_redstone_ore"));
    }

    #[test]
    fn infested_and_live_coral_silk_only() {
        for b in ["infested_stone", "infested_cobblestone",
                  "infested_stone_bricks",
                  "infested_mossy_stone_bricks",
                  "infested_cracked_stone_bricks",
                  "infested_chiseled_stone_bricks",
                  "infested_deepslate"] {
            assert_eq!(silk_touch_drop(&format!("minecraft:{b}")),
                       Some(format!("minecraft:{b}")), "{b}");
        }
        for b in ["brain_coral", "brain_coral_fan",
                  "brain_coral_block", "tube_coral",
                  "fire_coral_fan", "horn_coral_block",
                  "bubble_coral"] {
            assert_eq!(silk_touch_drop(&format!("minecraft:{b}")),
                       Some(format!("minecraft:{b}")), "{b}");
        }
        // Wall fans drop the fan item.
        assert_eq!(silk_touch_drop("minecraft:brain_coral_wall_fan")
                       .as_deref(),
                   Some("minecraft:brain_coral_fan"));
        // Dead coral is not silk-only (normal drop is itself
        // for the block; silk changes nothing here).
        assert_eq!(silk_touch_drop("minecraft:dead_brain_coral"),
                   None);
        assert_eq!(
            silk_touch_drop("minecraft:dead_brain_coral_block"),
            None);
        // Amethyst buds keep their growth stage with silk
        // (bare they drop nothing; see audit cont. 9).
        for b in ["small_amethyst_bud", "medium_amethyst_bud",
                  "large_amethyst_bud"] {
            assert_eq!(silk_touch_drop(&format!("minecraft:{b}")),
                       Some(format!("minecraft:{b}")), "{b}");
            assert_eq!(block_drops_enchanted(
                &format!("minecraft:{b}"), 0, true, 0, 0.5),
                Some(vec![(format!("minecraft:{b}"), 1)]),
                "{b}");
        }
        assert_eq!(silk_touch_drop("minecraft:amethyst_cluster")
                       .as_deref(),
                   Some("minecraft:amethyst_cluster"));
    }

    #[test]
    fn torch_variants_and_hanging_plant_support() {
        for b in ["minecraft:torch", "minecraft:redstone_torch",
                  "minecraft:unlit_redstone_torch",
                  "minecraft:underwater_torch",
                  "minecraft:colored_torch_red",
                  "minecraft:soul_torch"] {
            assert_eq!(placement_support(b),
                       PlacementSupport::SolidBelow, "{b}");
        }
        for b in ["minecraft:cake", "minecraft:candle_cake",
                  "minecraft:red_candle_cake"] {
            assert_eq!(placement_support(b),
                       PlacementSupport::SolidBelow, "{b}");
        }
        for b in ["minecraft:spore_blossom",
                  "minecraft:hanging_roots",
                  "minecraft:cave_vines",
                  "minecraft:cave_vines_head_with_berries",
                  "minecraft:weeping_vines",
                  "minecraft:pale_hanging_moss"] {
            assert_eq!(placement_support(b),
                       PlacementSupport::SolidAbove, "{b}");
        }
    }

    #[test]
    fn unbreakable_matches_registry_hardness() {
        // Registry hardness -1 names, Bedrock spellings.
        for b in ["minecraft:bedrock", "minecraft:invisible_bedrock",
                  "minecraft:barrier", "minecraft:portal",
                  "minecraft:end_portal", "minecraft:end_gateway",
                  "minecraft:light_block_0",
                  "minecraft:light_block_15",
                  "minecraft:moving_block",
                  "minecraft:command_block",
                  "minecraft:structure_block"] {
            assert!(block_unbreakable(b), "{b}");
        }
        // Bedrock structure_void hardness is 0.0 in the
        // registry, and reinforced deepslate mines slowly.
        for b in ["minecraft:structure_void",
                  "minecraft:reinforced_deepslate",
                  "minecraft:obsidian", "minecraft:stone"] {
            assert!(!block_unbreakable(b), "{b}");
        }
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_items_audit_20261216g {
    use super::*;

    fn drop(block: &str, silk: bool) -> Option<Vec<(String, i32)>> {
        block_drops_enchanted(block, 0, silk, 0, 0.5)
    }

    #[test]
    fn registry_drop_column_counts_and_silk() {
        // Soul campfire: soul soil, never charcoal.
        assert_eq!(drop("minecraft:campfire", false),
                   Some(vec![("minecraft:charcoal".to_string(), 2)]));
        assert_eq!(drop("minecraft:soul_campfire", false),
                   Some(vec![("minecraft:soul_soil".to_string(), 1)]));
        // Ender chest: 8 obsidian bare, itself with silk.
        assert_eq!(drop("minecraft:ender_chest", false),
                   Some(vec![("minecraft:obsidian".to_string(), 8)]));
        assert_eq!(drop("minecraft:ender_chest", true),
                   Some(vec![("minecraft:ender_chest".to_string(), 1)]));
        // Nylium: silk keeps the block (bare fallback is
        // the registry's netherrack, so no bare arm here).
        for b in ["minecraft:crimson_nylium",
                  "minecraft:warped_nylium"] {
            assert_eq!(silk_touch_drop(b).as_deref(), Some(b), "{b}");
            assert_eq!(drop(b, false), None, "{b}");
        }
        // Beehive/bee nest: nothing bare, itself with silk.
        for b in ["minecraft:beehive", "minecraft:bee_nest"] {
            assert_eq!(drop(b, false), Some(Vec::new()), "{b}");
            assert_eq!(drop(b, true),
                       Some(vec![(b.to_string(), 1)]), "{b}");
        }
    }

    #[test]
    fn double_slabs_drop_two_singles() {
        for (block, item) in [
            ("minecraft:oak_double_slab", "minecraft:oak_slab"),
            ("minecraft:normal_stone_double_slab",
             "minecraft:normal_stone_slab"),
            ("minecraft:double_cut_copper_slab",
             "minecraft:cut_copper_slab"),
            ("minecraft:waxed_exposed_double_cut_copper_slab",
             "minecraft:waxed_exposed_cut_copper_slab"),
            // The one irregular family in the registry.
            ("minecraft:petrified_oak_double_slab",
             "minecraft:oak_slab"),
        ] {
            for silk in [false, true] {
                assert_eq!(drop(block, silk),
                           Some(vec![(item.to_string(), 2)]),
                           "{block} silk={silk}");
            }
        }
        // Single slabs keep the registry fallback.
        assert_eq!(drop("minecraft:oak_slab", false), None);
    }

    #[test]
    fn empty_registry_drop_but_vanilla_self_drop() {
        // Dead coral drops itself bare; wall fan -> fan.
        for (block, item) in [
            ("minecraft:dead_brain_coral",
             "minecraft:dead_brain_coral"),
            ("minecraft:dead_tube_coral_fan",
             "minecraft:dead_tube_coral_fan"),
            ("minecraft:dead_fire_coral_block",
             "minecraft:dead_fire_coral_block"),
            ("minecraft:dead_horn_coral_wall_fan",
             "minecraft:dead_horn_coral_fan"),
        ] {
            assert_eq!(drop(block, false),
                       Some(vec![(item.to_string(), 1)]), "{block}");
        }
        // Live coral is unchanged: silk-only plant/fan,
        // block falls back to its dead variant.
        assert_eq!(drop("minecraft:brain_coral", false), None);
        assert_eq!(drop("minecraft:brain_coral_block", false), None);
        assert_eq!(drop("minecraft:brain_coral", true),
                   Some(vec![("minecraft:brain_coral".to_string(), 1)]));
        assert_eq!(drop("minecraft:chiseled_bookshelf", false),
                   Some(vec![(
                       "minecraft:chiseled_bookshelf".to_string(),
                       1)]));
        // Suspicious sand/gravel are NOT self-drops:
        // vanilla drops nothing when broken, even with
        // Silk Touch, so no arm here and none in
        // silk_touch_drop -- None falls back to the empty
        // registry drop. (A self-drop arm was a P0
        // regression: mine, carry, place, brush.)
        for b in ["minecraft:suspicious_sand",
                  "minecraft:suspicious_gravel"] {
            for silk in [false, true] {
                assert_eq!(drop(b, silk), None,
                           "{b} silk={silk}");
            }
            assert_eq!(silk_touch_drop(b), None, "{b}");
            // Fortune cannot mint it either.
            assert_eq!(block_drops_enchanted(b, 0, false, 3, 0.0),
                       None, "{b} fortune");
        }
        // Bedrock small-dripleaf item keeps the _block id.
        assert_eq!(drop("minecraft:small_dripleaf_block", false),
                   Some(vec![(
                       "minecraft:small_dripleaf_block".to_string(),
                       1)]));
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_items_audit_20261216h {
    use super::*;

    fn drop(block: &str, growth: i32, silk: bool, roll: f64)
        -> Option<Vec<(String, i32)>> {
        block_drops_enchanted(block, growth, silk, 0, roll)
    }

    #[test]
    fn gilded_blackstone_registry_gamble_and_silk() {
        // Registry drop column: gilded_blackstone,gold_nugget
        // -- plain blackstone is never the drop.
        for roll in [0.10, 0.5, 0.999] {
            assert_eq!(
                drop("minecraft:gilded_blackstone", 0, false, roll),
                Some(vec![(
                    "minecraft:gilded_blackstone".to_string(), 1)]),
                "roll {roll}");
        }
        // Nugget band: 2..=5 across the 10% roll window.
        for (roll, count) in [(0.0, 2), (0.03, 3), (0.06, 4),
                              (0.099, 5)] {
            assert_eq!(
                drop("minecraft:gilded_blackstone", 0, false, roll),
                Some(vec![(
                    "minecraft:gold_nugget".to_string(), count)]),
                "roll {roll}");
        }
        // Silk always keeps the block itself, even on a
        // roll that would have paid nuggets bare.
        assert_eq!(silk_touch_drop("minecraft:gilded_blackstone")
                       .as_deref(),
                   Some("minecraft:gilded_blackstone"));
        assert_eq!(drop("minecraft:gilded_blackstone", 0, true, 0.0),
                   Some(vec![(
                       "minecraft:gilded_blackstone".to_string(),
                       1)]));
    }

    #[test]
    fn pitcher_crop_drop_follows_growth() {
        // Registry drop column: pitcher_plant,pitcher_pod;
        // growth 0..=3 is the pod, mature (4) the plant.
        for growth in [0, 1, 2, 3] {
            assert_eq!(
                drop("minecraft:pitcher_crop", growth, false, 0.5),
                Some(vec![(
                    "minecraft:pitcher_pod".to_string(), 1)]),
                "growth {growth}");
        }
        assert_eq!(drop("minecraft:pitcher_crop", 4, false, 0.5),
                   Some(vec![(
                       "minecraft:pitcher_plant".to_string(), 1)]));
        // Silk does not change a crop drop.
        assert_eq!(drop("minecraft:pitcher_crop", 0, true, 0.5),
                   Some(vec![(
                       "minecraft:pitcher_pod".to_string(), 1)]));
    }

    #[test]
    fn mushroom_block_count_is_zero_to_two() {
        for (block, item) in [
            ("minecraft:brown_mushroom_block",
             "minecraft:brown_mushroom"),
            ("minecraft:red_mushroom_block",
             "minecraft:red_mushroom"),
        ] {
            // 0 mushrooms is a real outcome, not the
            // registry fallback's guaranteed one.
            assert_eq!(drop(block, 0, false, 0.0),
                       Some(Vec::new()), "{block}");
            assert_eq!(drop(block, 0, false, 0.5),
                       Some(vec![(item.to_string(), 1)]),
                       "{block}");
            assert_eq!(drop(block, 0, false, 0.99),
                       Some(vec![(item.to_string(), 2)]),
                       "{block}");
            // Silk still keeps the block itself.
            assert_eq!(drop(block, 0, true, 0.0),
                       Some(vec![(block.to_string(), 1)]),
                       "{block}");
        }
        // Stem keeps the empty-registry-drop fallback bare,
        // itself only with silk.
        assert_eq!(drop("minecraft:mushroom_stem", 0, false, 0.5),
                   None);
        assert_eq!(drop("minecraft:mushroom_stem", 0, true, 0.5),
                   Some(vec![(
                       "minecraft:mushroom_stem".to_string(), 1)]));
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_items_audit_20261216i {
    use super::*;

    fn drop(block: &str, silk: bool, fortune: i32, roll: f64)
        -> Option<Vec<(String, i32)>> {
        block_drops_enchanted(block, 0, silk, fortune, roll)
    }

    #[test]
    fn live_coral_wall_fan_silk_drops_fan_item() {
        // `_coral_wall_fan` matches neither `_coral` nor
        // `_coral_fan`; every live wall fan silk-drops the
        // fan item, never a wall item, and nothing bare
        // (empty registry drop keeps the fallback).
        for colour in ["tube", "brain", "bubble", "fire",
                       "horn"] {
            let wall = format!("minecraft:{colour}_coral_wall_fan");
            let fan = format!("minecraft:{colour}_coral_fan");
            assert_eq!(silk_touch_drop(&wall).as_deref(),
                       Some(fan.as_str()), "{wall}");
            assert_eq!(drop(&wall, true, 0, 0.5),
                       Some(vec![(fan, 1)]), "{wall}");
            assert_eq!(drop(&wall, false, 0, 0.5), None,
                       "{wall}");
        }
    }

    #[test]
    fn pale_hanging_moss_and_grass_path_silk_rows() {
        // Pale hanging moss is silk/shears-only like the
        // other hanging plants: nothing bare, itself silk.
        assert_eq!(drop("minecraft:pale_hanging_moss",
                        false, 0, 0.5),
                   Some(Vec::new()));
        assert_eq!(drop("minecraft:pale_hanging_moss",
                        true, 0, 0.5),
                   Some(vec![(
                       "minecraft:pale_hanging_moss".to_string(),
                       1)]));
        // Bedrock grass_path silk-keeps the path; bare it
        // keeps the registry dirt fallback (no arm), and
        // farmland is not silk-obtainable at all.
        assert_eq!(silk_touch_drop("minecraft:grass_path")
                       .as_deref(),
                   Some("minecraft:grass_path"));
        assert_eq!(drop("minecraft:grass_path", false, 0, 0.5),
                   None);
        assert_eq!(silk_touch_drop("minecraft:farmland"), None);
        assert_eq!(drop("minecraft:farmland", true, 0, 0.5),
                   None);
    }

    #[test]
    fn creaking_heart_resin_range_and_silk() {
        // Registry drop column: resin_clump only. Bare
        // 1..=3, Fortune +1 maximum per level (6 at III),
        // never the fallback's guaranteed single clump.
        for (fortune, roll, count) in [
            (0, 0.0, 1), (0, 0.5, 2), (0, 0.99, 3),
            (1, 0.99, 4), (3, 0.0, 1), (3, 0.99, 6),
        ] {
            assert_eq!(
                drop("minecraft:creaking_heart", false,
                     fortune, roll),
                Some(vec![("minecraft:resin_clump".to_string(),
                           count)]),
                "fortune {fortune} roll {roll}");
        }
        // Silk keeps the heart itself, even on a roll
        // that would have paid maximum resin bare.
        assert_eq!(silk_touch_drop("minecraft:creaking_heart")
                       .as_deref(),
                   Some("minecraft:creaking_heart"));
        assert_eq!(drop("minecraft:creaking_heart",
                        true, 0, 0.99),
                   Some(vec![(
                       "minecraft:creaking_heart".to_string(),
                       1)]));
    }

    #[test]
    fn amethyst_buds_silk_keeps_stage_bare_nothing() {
        for b in ["minecraft:small_amethyst_bud",
                  "minecraft:medium_amethyst_bud",
                  "minecraft:large_amethyst_bud",
                  "minecraft:amethyst_cluster"] {
            assert_eq!(silk_touch_drop(b).as_deref(), Some(b),
                       "{b}");
            assert_eq!(drop(b, true, 0, 0.5),
                       Some(vec![(b.to_string(), 1)]), "{b}");
        }
        // Buds bare keep the empty-registry-drop fallback;
        // budding amethyst is unobtainable even with silk.
        for b in ["minecraft:small_amethyst_bud",
                  "minecraft:medium_amethyst_bud",
                  "minecraft:large_amethyst_bud",
                  "minecraft:budding_amethyst"] {
            assert_eq!(drop(b, false, 0, 0.5), None, "{b}");
        }
        assert_eq!(silk_touch_drop("minecraft:budding_amethyst"),
                   None);
        assert_eq!(drop("minecraft:budding_amethyst",
                        true, 0, 0.5),
                   None);
    }

    #[test]
    fn sculk_family_bare_xp() {
        // Empty registry drop, silk-only items: bare XP is
        // the whole payout except the vein, which pays 0.
        assert_eq!(ore_xp("minecraft:sculk", false, 0.5), 1);
        for b in ["minecraft:sculk_catalyst",
                  "minecraft:sculk_sensor",
                  "minecraft:calibrated_sculk_sensor",
                  "minecraft:sculk_shrieker"] {
            assert_eq!(ore_xp(b, false, 0.0), 5, "{b}");
            assert_eq!(ore_xp(b, false, 0.99), 5, "{b}");
            // Silk keeps the block and pays no XP.
            assert_eq!(ore_xp(b, true, 0.5), 0, "{b}");
            assert_eq!(silk_touch_drop(b).as_deref(), Some(b),
                       "{b}");
            assert_eq!(drop(b, false, 0, 0.5), None, "{b}");
        }
        assert_eq!(ore_xp("minecraft:sculk_vein", false, 0.5),
                   0);
        assert_eq!(ore_xp("minecraft:sculk", true, 0.5), 0);
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_items_audit_20261216j {
    use super::*;

    fn facts() -> PlacementFacts {
        PlacementFacts {
            target_replaceable: true,
            below_solid: true,
            attached_face_solid: true,
            above_solid: true,
            companion_replaceable: true,
            entity_intersects: false,
            placed_is_solid: false,
            may_build: true,
            adventure_can_place_on: false,
        }
    }

    #[test]
    fn coral_and_aquatic_need_solid_below() {
        for colour in ["tube", "brain", "bubble", "fire",
                       "horn"] {
            for form in ["", "dead_"] {
                for suffix in ["_coral", "_coral_fan"] {
                    let b = format!(
                        "minecraft:{form}{colour}{suffix}");
                    assert_eq!(placement_support(&b),
                               PlacementSupport::SolidBelow,
                               "{b}");
                }
                // Wall fans attach to a side, never below.
                let wall = format!(
                    "minecraft:{form}{colour}_coral_wall_fan");
                assert_eq!(placement_support(&wall),
                           PlacementSupport::AttachedFace,
                           "{wall}");
            }
            // Coral blocks are full blocks: support-free.
            let block = format!("minecraft:{colour}_coral_block");
            assert_eq!(placement_support(&block),
                       PlacementSupport::None, "{block}");
        }
        for b in ["minecraft:seagrass", "minecraft:tall_seagrass",
                  "minecraft:kelp", "minecraft:carpet",
                  "minecraft:white_carpet"] {
            assert_eq!(placement_support(b),
                       PlacementSupport::SolidBelow, "{b}");
        }
        // No floor, no coral fan, however replaceable.
        let mut f = facts();
        f.below_solid = false;
        assert!(!placement_allowed("minecraft:tube_coral_fan",
                                   "minecraft:air", 1, &f));
        assert!(placement_allowed("minecraft:tube_coral_fan",
                                  "minecraft:stone", 1, &facts()));
    }

    #[test]
    fn attached_face_families_and_face_rules() {
        for b in ["minecraft:small_amethyst_bud",
                  "minecraft:medium_amethyst_bud",
                  "minecraft:large_amethyst_bud",
                  "minecraft:amethyst_cluster",
                  "minecraft:cocoa", "minecraft:end_rod",
                  "minecraft:lightning_rod",
                  "minecraft:pointed_dripstone",
                  "minecraft:resin_clump",
                  "minecraft:creeper_head",
                  "minecraft:dragon_head",
                  "minecraft:skeleton_skull",
                  "minecraft:wither_skeleton_skull"] {
            assert_eq!(placement_support(b),
                       PlacementSupport::AttachedFace, "{b}");
        }
        let f = facts();
        // Any-face mounts: floor (1) and ceiling (0) clicks.
        for b in ["minecraft:amethyst_cluster",
                  "minecraft:glow_lichen",
                  "minecraft:sculk_vein",
                  "minecraft:resin_clump",
                  "minecraft:end_rod",
                  "minecraft:lightning_rod"] {
            for face in [0, 1, 2, 5] {
                assert!(placement_allowed(b, "minecraft:stone",
                                          face, &f),
                        "{b} face {face}");
            }
        }
        // Dripstone: top/bottom only, never a wall.
        for face in [0, 1] {
            assert!(placement_allowed(
                "minecraft:pointed_dripstone",
                "minecraft:stone", face, &f), "face {face}");
        }
        assert!(!placement_allowed("minecraft:pointed_dripstone",
                                   "minecraft:stone", 2, &f));
        // Heads: top or side, never a ceiling.
        assert!(placement_allowed("minecraft:creeper_head",
                                  "minecraft:stone", 1, &f));
        assert!(placement_allowed("minecraft:creeper_head",
                                  "minecraft:stone", 3, &f));
        assert!(!placement_allowed("minecraft:creeper_head",
                                   "minecraft:stone", 0, &f));
        // Cocoa and ladder stay side-only.
        for b in ["minecraft:cocoa", "minecraft:ladder"] {
            assert!(placement_allowed(b, "minecraft:stone",
                                      2, &f), "{b}");
            assert!(!placement_allowed(b, "minecraft:stone",
                                       1, &f), "{b}");
            assert!(!placement_allowed(b, "minecraft:stone",
                                       0, &f), "{b}");
        }
        // Attached face must actually be solid.
        let mut no_face = facts();
        no_face.attached_face_solid = false;
        assert!(!placement_allowed("minecraft:amethyst_cluster",
                                   "minecraft:air", 1, &no_face));
    }

    #[test]
    fn dripleaf_and_nether_soil_plants() {
        for b in ["minecraft:big_dripleaf",
                  "minecraft:small_dripleaf_block",
                  "minecraft:nether_sprouts",
                  "minecraft:crimson_roots",
                  "minecraft:warped_roots"] {
            assert_eq!(placement_support(b),
                       PlacementSupport::SoilBelow, "{b}");
            assert!(!soil_supports(b, "minecraft:stone"), "{b}");
        }
        assert!(soil_supports("minecraft:big_dripleaf",
                              "minecraft:dirt"));
        assert!(soil_supports("minecraft:small_dripleaf_block",
                              "minecraft:moss_block"));
        // Sprouts/roots follow their Velors support
        // tags (cont. 17): either nylium, vegetation
        // soil or soul soil -- not soul-soil-only /
        // own-nylium-only as asserted here before.
        assert!(soil_supports("minecraft:nether_sprouts",
                              "minecraft:soul_soil"));
        assert!(soil_supports("minecraft:nether_sprouts",
                              "minecraft:dirt"));
        assert!(soil_supports("minecraft:crimson_roots",
                              "minecraft:crimson_nylium"));
        assert!(soil_supports("minecraft:crimson_roots",
                              "minecraft:warped_nylium"));
        assert!(soil_supports("minecraft:warped_roots",
                              "minecraft:warped_nylium"));
        assert!(soil_supports("minecraft:warped_roots",
                              "minecraft:dirt"));
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_items_audit_20261216k {
    use super::*;

    #[test]
    fn bone_meal_velors_kinds() {
        // Velors bonemeal.rs Kinds that were missing, in their
        // Bedrock registry spellings (dirt_with_roots and
        // small_dripleaf_block resolve via canonical_short).
        for b in ["minecraft:sea_pickle", "minecraft:big_dripleaf",
                  "minecraft:small_dripleaf_block",
                  "minecraft:pale_moss_block",
                  "minecraft:pale_moss_carpet",
                  "minecraft:pale_hanging_moss",
                  "minecraft:moss_carpet",
                  "minecraft:dirt_with_roots",
                  "minecraft:mangrove_leaves",
                  "minecraft:cave_vines",
                  "minecraft:twisting_vines",
                  "minecraft:weeping_vines",
                  "minecraft:torchflower"] {
            assert!(bone_meal_works(b), "{b}");
        }
        // Java spellings of the renamed pair resolve too.
        for b in ["minecraft:rooted_dirt",
                  "minecraft:small_dripleaf"] {
            assert!(bone_meal_works(b), "{b}");
        }
        // Exact-match traps: other leaves, berry-carrying cave
        // vines, hanging roots, spore blossom and netherrack
        // are not 1.21.50 bone-meal targets.
        for b in ["minecraft:oak_leaves",
                  "minecraft:azalea_leaves",
                  "minecraft:azalea_leaves_flowered",
                  "minecraft:cave_vines_body_with_berries",
                  "minecraft:cave_vines_head_with_berries",
                  "minecraft:hanging_roots",
                  "minecraft:spore_blossom",
                  "minecraft:netherrack",
                  "minecraft:dirt", "minecraft:mossy_cobblestone"] {
            assert!(!bone_meal_works(b), "{b}");
        }
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_items_audit_20261216l {
    use super::*;

    fn facts() -> PlacementFacts {
        PlacementFacts {
            target_replaceable: true,
            below_solid: true,
            attached_face_solid: true,
            above_solid: true,
            companion_replaceable: true,
            entity_intersects: false,
            placed_is_solid: false,
            may_build: true,
            adventure_can_place_on: false,
        }
    }

    #[test]
    fn bell_needs_its_mounting_face() {
        // Velors Bell canSurvive: floor, ceiling and wall
        // attachments each need the sturdy face they mount
        // on, so the bell is AttachedFace on any face --
        // not support-free as it read before, and not
        // side-only like a ladder.
        assert_eq!(placement_support("minecraft:bell"),
                   PlacementSupport::AttachedFace);
        let f = facts();
        for face in [0, 1, 2, 5] {
            assert!(placement_allowed("minecraft:bell",
                                      "minecraft:stone",
                                      face, &f),
                    "bell face {face}");
        }
        // No mounting face, no bell, on any click face.
        let mut no_face = facts();
        no_face.attached_face_solid = false;
        for face in [0, 1, 2, 5] {
            assert!(!placement_allowed("minecraft:bell",
                                       "minecraft:air",
                                       face, &no_face),
                    "bell face {face}");
        }
        // Grindstone stays support-free: Velors
        // Class::Grindstone canSurvive is unconditionally
        // true, unlike the face-attached lever/button.
        assert_eq!(placement_support("minecraft:grindstone"),
                   PlacementSupport::None);
    }

    #[test]
    fn twisting_vines_need_solid_below() {
        // Upward GrowingPlant: sturdy below or itself,
        // mirroring weeping vines' SolidAbove.
        assert_eq!(placement_support("minecraft:twisting_vines"),
                   PlacementSupport::SolidBelow);
        assert_eq!(placement_support("minecraft:weeping_vines"),
                   PlacementSupport::SolidAbove);
        let mut f = facts();
        f.below_solid = false;
        assert!(!placement_allowed("minecraft:twisting_vines",
                                   "minecraft:air", 1, &f));
        assert!(placement_allowed("minecraft:twisting_vines",
                                  "minecraft:warped_nylium",
                                  1, &facts()));
    }

    #[test]
    fn bamboo_sapling_shares_bamboo_soil() {
        // One supports_bamboo tag for sapling and stalk:
        // sand/gravel/bamboo in, the default dirt row's
        // soul soil/nylium out.
        assert_eq!(placement_support("minecraft:bamboo_sapling"),
                   PlacementSupport::SoilBelow);
        for below in ["minecraft:sand", "minecraft:red_sand",
                      "minecraft:gravel", "minecraft:bamboo",
                      "minecraft:grass_block",
                      "minecraft:muddy_mangrove_roots"] {
            assert!(soil_supports("minecraft:bamboo_sapling",
                                  below),
                    "{below}");
            assert_eq!(soil_supports("minecraft:bamboo_sapling",
                                     below),
                       soil_supports("minecraft:bamboo", below),
                       "{below}");
        }
        // Pale moss is substrate (#moss_blocks), so it
        // supports bamboo like moss block (cont. 17;
        // asserted out here before).
        assert!(soil_supports("minecraft:bamboo_sapling",
                              "minecraft:pale_moss_block"));
        for below in ["minecraft:stone", "minecraft:soul_soil",
                      "minecraft:crimson_nylium",
                      "minecraft:farmland"] {
            assert!(!soil_supports("minecraft:bamboo_sapling",
                                   below),
                    "{below}");
        }
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_items_audit_20261216m {
    use super::*;

    #[test]
    fn dispenser_fire_charge_is_a_fireball_not_ignite() {
        // Vanilla dispenser: fire charge launches a small
        // fireball; only flint and steel ignites in place.
        // Hand use keeps the in-place FireCharge variant.
        assert_eq!(dispenser_action("minecraft:fire_charge"),
                   DispenserAction::ShootFireball);
        assert_eq!(dispenser_action("minecraft:flint_and_steel"),
                   DispenserAction::Ignite);
        assert_eq!(item_on_block("minecraft:fire_charge",
                                 "minecraft:stone"),
                   ItemOnBlock::FireCharge);
        // Armor stand placement is Java only; a Bedrock
        // dispenser ejects it (audit cont. 16).
        assert_eq!(dispenser_action("minecraft:armor_stand"),
                   DispenserAction::DropItem);
    }

    #[test]
    fn dispenser_equip_rows_shield_carpet_chest() {
        for item in ["minecraft:shield", "minecraft:carpet",
                     "minecraft:red_carpet", "minecraft:chest",
                     "minecraft:saddle", "minecraft:elytra"] {
            assert_eq!(dispenser_action(item),
                       DispenserAction::EquipArmor, "{item}");
        }
        // Neighbours that stay plain drops: trapped/ender
        // chest are not mob chest equip, banner/name tag
        // have no dispenser equip behaviour.
        for item in ["minecraft:trapped_chest",
                     "minecraft:ender_chest",
                     "minecraft:white_banner",
                     "minecraft:name_tag", "minecraft:stone"] {
            assert_eq!(dispenser_action(item),
                       DispenserAction::DropItem, "{item}");
        }
    }

    #[test]
    fn block_interact_vault_sign_candle_hand_use() {
        for b in ["minecraft:vault",
                  "minecraft:standing_sign",
                  "minecraft:wall_sign",
                  "minecraft:oak_standing_sign",
                  "minecraft:darkoak_wall_sign",
                  "minecraft:pale_oak_hanging_sign",
                  "minecraft:candle", "minecraft:black_candle",
                  "minecraft:candle_cake",
                  "minecraft:red_candle_cake"] {
            assert_eq!(block_interact(b), BlockInteract::HandUse,
                       "{b}");
        }
        // Trial spawner is not hand-used (ominous bottle
        // proximity only); plain blocks stay None.
        for b in ["minecraft:trial_spawner", "minecraft:stone",
                  "minecraft:dirt"] {
            assert_eq!(block_interact(b), BlockInteract::None,
                       "{b}");
        }
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_items_audit_20261216n {
    use super::*;

    fn facts() -> PlacementFacts {
        PlacementFacts {
            target_replaceable: true,
            below_solid: true,
            attached_face_solid: true,
            above_solid: true,
            companion_replaceable: true,
            entity_intersects: false,
            placed_is_solid: false,
            may_build: true,
            adventure_can_place_on: false,
        }
    }

    #[test]
    fn item_frames_need_their_mounting_face() {
        // Bedrock frame/glow_frame are blocks with a
        // 0..=5 facing state: floor, ceiling and wall
        // mounts, never support-free in mid-air.
        for b in ["minecraft:frame", "minecraft:glow_frame"] {
            assert_eq!(placement_support(b),
                       PlacementSupport::AttachedFace, "{b}");
            for face in [0, 1, 2, 5] {
                assert!(placement_allowed(b, "minecraft:stone",
                                          face, &facts()),
                        "{b} face {face}");
            }
            let mut no_face = facts();
            no_face.attached_face_solid = false;
            for face in [0, 1, 2, 5] {
                assert!(!placement_allowed(b, "minecraft:air",
                                           face, &no_face),
                        "{b} face {face}");
            }
        }
    }

    #[test]
    fn torch_wall_form_needs_attached_face_not_below() {
        // One Bedrock block, torch_facing_direction
        // top+side: a wall torch over air is legal, a
        // ceiling torch is not a form that exists.
        for b in ["minecraft:torch", "minecraft:soul_torch",
                  "minecraft:redstone_torch",
                  "minecraft:unlit_redstone_torch",
                  "minecraft:underwater_torch",
                  "minecraft:colored_torch_red"] {
            assert_eq!(placement_support(b),
                       PlacementSupport::SolidBelow, "{b}");
            let mut wall = facts();
            wall.below_solid = false;
            assert!(placement_allowed(b, "minecraft:air",
                                      3, &wall), "{b} wall");
            let mut no_wall = facts();
            no_wall.attached_face_solid = false;
            assert!(!placement_allowed(b, "minecraft:stone",
                                       3, &no_wall),
                    "{b} no wall");
            // Standing form still needs the block below,
            // and no click face mounts it on a ceiling.
            assert!(placement_allowed(b, "minecraft:stone",
                                      1, &facts()), "{b} top");
            assert!(!placement_allowed(b, "minecraft:air",
                                       1, &wall), "{b} floating");
            assert!(!placement_allowed(b, "minecraft:stone",
                                       0, &facts()),
                    "{b} ceiling");
        }
        // Java wall_torch keeps the side-only path.
        assert!(placement_allowed("minecraft:wall_torch",
                                  "minecraft:stone", 3,
                                  &facts()));
        assert!(!placement_allowed("minecraft:wall_torch",
                                   "minecraft:stone", 1,
                                   &facts()));
    }

    #[test]
    fn lantern_and_hanging_sign_state_forms() {
        for b in ["minecraft:lantern",
                  "minecraft:soul_lantern"] {
            // Ceiling click hangs: above decides, a
            // solid below does not save it.
            let mut hanging = facts();
            hanging.below_solid = false;
            assert!(placement_allowed(b, "minecraft:air",
                                      0, &hanging), "{b}");
            let mut no_above = facts();
            no_above.above_solid = false;
            assert!(!placement_allowed(b, "minecraft:stone",
                                       0, &no_above), "{b}");
            // Standing click: below decides.
            assert!(placement_allowed(b, "minecraft:stone",
                                      1, &no_above), "{b}");
            assert!(!placement_allowed(b, "minecraft:air",
                                       1, &hanging), "{b}");
        }
        // Hanging sign: side click is the wall form
        // (attached face), ceiling click hangs (above).
        let b = "minecraft:oak_hanging_sign";
        assert_eq!(placement_support(b),
                   PlacementSupport::SolidAbove);
        let mut wall = facts();
        wall.above_solid = false;
        assert!(placement_allowed(b, "minecraft:air", 3,
                                  &wall));
        let mut no_wall = facts();
        no_wall.attached_face_solid = false;
        assert!(!placement_allowed(b, "minecraft:stone", 3,
                                   &no_wall));
        assert!(placement_allowed(b, "minecraft:air", 0,
                                  &no_wall));
        assert!(!placement_allowed(b, "minecraft:air", 0,
                                   &wall));
    }

    #[test]
    fn self_stacking_growing_and_chorus_plants() {
        // Twisting vines / kelp on themselves: the
        // below block is not solid, the plant is.
        let mut f = facts();
        f.below_solid = false;
        for b in ["minecraft:twisting_vines",
                  "minecraft:kelp"] {
            assert!(placement_allowed(b, b, 1, &f), "{b}");
            assert!(!placement_allowed(b, "minecraft:air",
                                       1, &f), "{b}");
            assert!(!placement_allowed(b, "minecraft:stone",
                                       1, &f),
                    "{b} non-solid claim");
        }
        // Chorus flower/plant stack on chorus plant,
        // still end-stone rooted, never on dirt and
        // never flower-on-flower.
        for b in ["minecraft:chorus_plant",
                  "minecraft:chorus_flower"] {
            assert!(soil_supports(b, "minecraft:end_stone"),
                    "{b}");
            assert!(soil_supports(b, "minecraft:chorus_plant"),
                    "{b}");
            assert!(!soil_supports(b, "minecraft:dirt"),
                    "{b}");
            assert!(!soil_supports(b,
                                   "minecraft:chorus_flower"),
                    "{b}");
        }
        // Big dripleaf stacks on itself, soil row kept.
        assert!(soil_supports("minecraft:big_dripleaf",
                              "minecraft:big_dripleaf"));
        assert!(soil_supports("minecraft:big_dripleaf",
                              "minecraft:dirt"));
        assert!(!soil_supports("minecraft:big_dripleaf",
                               "minecraft:stone"));
    }

    #[test]
    fn fence_gate_support_free_leaf_litter_solid_below() {
        // No Velors canSurvive arm for fence gates:
        // they float, bare and wood forms alike.
        for b in ["minecraft:fence_gate",
                  "minecraft:oak_fence_gate",
                  "minecraft:pale_oak_fence_gate"] {
            assert_eq!(placement_support(b),
                       PlacementSupport::None, "{b}");
            let mut f = facts();
            f.below_solid = false;
            assert!(placement_allowed(b, "minecraft:air",
                                      1, &f), "{b}");
        }
        // Leaf litter is sturdy-below, not a soil plant.
        assert_eq!(placement_support("minecraft:leaf_litter"),
                   PlacementSupport::SolidBelow);
        let mut f = facts();
        f.below_solid = false;
        assert!(!placement_allowed("minecraft:leaf_litter",
                                   "minecraft:dirt", 1, &f));
        assert!(placement_allowed("minecraft:leaf_litter",
                                  "minecraft:stone", 1,
                                  &facts()));
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_items_audit_20261216o {
    use super::*;

    fn facts() -> PlacementFacts {
        PlacementFacts {
            target_replaceable: true,
            below_solid: true,
            attached_face_solid: true,
            above_solid: true,
            companion_replaceable: true,
            entity_intersects: false,
            placed_is_solid: false,
            may_build: true,
            adventure_can_place_on: false,
        }
    }

    #[test]
    fn scaffolding_needs_sturdy_below_or_itself() {
        // Velors Scaffolding canSurvive: distance < 7
        // (sturdy below = 0, scaffolding below/nearby
        // within reach). It read support-free, so the
        // live server gate placed it floating.
        let b = "minecraft:scaffolding";
        assert_eq!(placement_support(b),
                   PlacementSupport::SolidBelow);
        assert!(placement_allowed(b, "minecraft:stone",
                                  1, &facts()));
        let mut air = facts();
        air.below_solid = false;
        // Mid-air refused even with solid attached /
        // above facts: a side wall alone is not a
        // scaffolding support in Velors either.
        assert!(!placement_allowed(b, "minecraft:air",
                                   1, &air));
        assert!(!placement_allowed(b, "minecraft:air",
                                   3, &air));
        // Stacking on itself: below is not solid, the
        // scaffolding below is the support.
        assert!(placement_allowed(b, b, 1, &air));
        // A non-solid non-scaffolding below (dirt
        // claimed non-solid) does not save it.
        assert!(!placement_allowed(b, "minecraft:dirt",
                                   1, &air));
    }

    #[test]
    fn hanging_sign_floor_form_needs_below_not_above() {
        // Floor click = standing form (server face
        // fold already required below); the gate fell
        // through to SolidAbove, so a solid ceiling
        // saved a floor sign over air.
        for b in ["minecraft:oak_hanging_sign",
                  "minecraft:dark_oak_hanging_sign"] {
            assert_eq!(placement_support(b),
                       PlacementSupport::SolidAbove, "{b}");
            let mut no_above = facts();
            no_above.above_solid = false;
            assert!(placement_allowed(b, "minecraft:stone",
                                      1, &no_above), "{b}");
            let mut no_below = facts();
            no_below.below_solid = false;
            assert!(!placement_allowed(b, "minecraft:air",
                                       1, &no_below),
                    "{b} floating floor form");
            // Ceiling and wall forms unchanged.
            assert!(placement_allowed(b, "minecraft:air",
                                      0, &no_below), "{b}");
            assert!(!placement_allowed(b, "minecraft:air",
                                       0, &no_above), "{b}");
            assert!(placement_allowed(b, "minecraft:air",
                                      3, &no_above), "{b}");
        }
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_items_audit_20261216p {
    use super::*;

    #[test]
    fn dispenser_bedrock_only_rows_and_java_only_drops() {
        // Bedrock/education rows in data/item_table.txt
        // that read as plain drops: ice bomb projectile,
        // rapid (super) fertilizer, underwater TNT.
        assert_eq!(dispenser_action("minecraft:ice_bomb"),
                   DispenserAction::ThrowEggSnowball);
        assert_eq!(dispenser_action("minecraft:rapid_fertilizer"),
                   DispenserAction::Bonemeal);
        assert_eq!(dispenser_action("minecraft:underwater_tnt"),
                   DispenserAction::SpawnMob);
        assert_eq!(dispenser_action("minecraft:tnt"),
                   DispenserAction::SpawnMob);
        // Generic spawn egg / bare skull are aux carriers,
        // not plain drops.
        assert_eq!(dispenser_action("minecraft:spawn_egg"),
                   DispenserAction::SpawnMob);
        assert_eq!(dispenser_action("minecraft:skull"),
                   DispenserAction::EquipArmor);
        // Java-only dispenser rows eject in Bedrock:
        // armor stand placement, spectral arrow (also not
        // a Bedrock item-table row at all).
        assert_eq!(dispenser_action("minecraft:armor_stand"),
                   DispenserAction::DropItem);
        assert_eq!(dispenser_action("minecraft:spectral_arrow"),
                   DispenserAction::DropItem);
        // No vanilla dispenser milking: bowl and milk
        // bucket drop, empty bucket only scoops fluid.
        assert_eq!(dispenser_action("minecraft:bowl"),
                   DispenserAction::DropItem);
        assert_eq!(dispenser_action("minecraft:milk_bucket"),
                   DispenserAction::DropItem);
        assert_eq!(dispenser_action("minecraft:bucket"),
                   DispenserAction::ScoopFluid);
    }

    #[test]
    fn dispenser_carpet_equip_excludes_moss() {
        // Wool carpets dress a tamed llama; moss carpets
        // matched the `_carpet` suffix and read as equip.
        for item in ["minecraft:carpet", "minecraft:white_carpet",
                     "minecraft:red_carpet"] {
            assert_eq!(dispenser_action(item),
                       DispenserAction::EquipArmor, "{item}");
        }
        for item in ["minecraft:moss_carpet",
                     "minecraft:pale_moss_carpet"] {
            assert_eq!(dispenser_action(item),
                       DispenserAction::DropItem, "{item}");
        }
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_items_audit_20261216q {
    use super::*;

    #[test]
    fn soil_rows_match_velors_support_tags() {
        // Default vegetation: substrate + farmland only.
        for below in ["minecraft:dirt", "minecraft:grass_block",
                      "minecraft:podzol", "minecraft:mycelium",
                      "minecraft:moss_block",
                      "minecraft:pale_moss_block",
                      "minecraft:mud",
                      "minecraft:muddy_mangrove_roots",
                      "minecraft:farmland"] {
            assert!(soil_supports("minecraft:poppy", below),
                    "{below}");
            assert!(soil_supports("minecraft:oak_sapling",
                                  below), "{below}");
        }
        for below in ["minecraft:soul_soil",
                      "minecraft:crimson_nylium",
                      "minecraft:warped_nylium",
                      "minecraft:clay", "minecraft:sand",
                      "minecraft:stone"] {
            assert!(!soil_supports("minecraft:poppy", below),
                    "{below}");
        }
        // Nether sprouts/roots/fungi: either nylium,
        // vegetation soil or soul soil.
        for plant in ["minecraft:nether_sprouts",
                      "minecraft:crimson_roots",
                      "minecraft:warped_roots",
                      "minecraft:crimson_fungus",
                      "minecraft:warped_fungus"] {
            for below in ["minecraft:crimson_nylium",
                          "minecraft:warped_nylium",
                          "minecraft:dirt",
                          "minecraft:farmland",
                          "minecraft:soul_soil"] {
                assert!(soil_supports(plant, below),
                        "{plant} on {below}");
            }
            for below in ["minecraft:soul_sand",
                          "minecraft:netherrack",
                          "minecraft:stone"] {
                assert!(!soil_supports(plant, below),
                        "{plant} on {below}");
            }
        }
        // Small dripleaf: clay + moss only (dry form).
        for below in ["minecraft:clay", "minecraft:moss_block"] {
            assert!(soil_supports(
                "minecraft:small_dripleaf_block", below),
                "{below}");
        }
        for below in ["minecraft:dirt", "minecraft:grass_block",
                      "minecraft:farmland",
                      "minecraft:pale_moss_block",
                      "minecraft:soul_soil"] {
            assert!(!soil_supports(
                "minecraft:small_dripleaf_block", below),
                "{below}");
        }
        // Big dripleaf: tag soils + itself/stem, no
        // pale moss / soul soil / nylium.
        for below in ["minecraft:clay", "minecraft:dirt",
                      "minecraft:farmland",
                      "minecraft:muddy_mangrove_roots",
                      "minecraft:big_dripleaf",
                      "minecraft:big_dripleaf_stem"] {
            assert!(soil_supports("minecraft:big_dripleaf",
                                  below), "{below}");
        }
        for below in ["minecraft:pale_moss_block",
                      "minecraft:soul_soil",
                      "minecraft:crimson_nylium"] {
            assert!(!soil_supports("minecraft:big_dripleaf",
                                   below), "{below}");
        }
        // Azalea/propagule gain clay, lose soul/nylium.
        for plant in ["minecraft:azalea",
                      "minecraft:flowering_azalea",
                      "minecraft:mangrove_propagule"] {
            assert!(soil_supports(plant, "minecraft:clay"),
                    "{plant}");
            assert!(soil_supports(plant, "minecraft:dirt"),
                    "{plant}");
            assert!(!soil_supports(plant,
                                   "minecraft:soul_soil"),
                    "{plant}");
            assert!(!soil_supports(plant,
                                   "minecraft:warped_nylium"),
                    "{plant}");
        }
        // Wither rose: netherrack/soul sand/soul soil in,
        // nylium out.
        for below in ["minecraft:dirt", "minecraft:netherrack",
                      "minecraft:soul_sand",
                      "minecraft:soul_soil"] {
            assert!(soil_supports("minecraft:wither_rose",
                                  below), "{below}");
        }
        assert!(!soil_supports("minecraft:wither_rose",
                               "minecraft:crimson_nylium"));
        // Dead bush: #dirt/#sand/#terracotta/farmland.
        for below in ["minecraft:sand", "minecraft:dirt",
                      "minecraft:coarse_dirt",
                      "minecraft:rooted_dirt",
                      "minecraft:farmland",
                      "minecraft:red_terracotta"] {
            assert!(soil_supports("minecraft:dead_bush",
                                  below), "{below}");
        }
        for below in ["minecraft:grass_block",
                      "minecraft:podzol",
                      "minecraft:moss_block"] {
            assert!(!soil_supports("minecraft:dead_bush",
                                   below), "{below}");
        }
        // Bamboo: no farmland; pale moss, suspicious
        // gravel and sapling-below in.
        for below in ["minecraft:pale_moss_block",
                      "minecraft:suspicious_gravel",
                      "minecraft:bamboo_sapling",
                      "minecraft:muddy_mangrove_roots"] {
            assert!(soil_supports("minecraft:bamboo", below),
                    "{below}");
        }
        assert!(!soil_supports("minecraft:bamboo",
                               "minecraft:farmland"));
        // Sugar cane: substrate incl. muddy/pale moss.
        for below in ["minecraft:muddy_mangrove_roots",
                      "minecraft:pale_moss_block",
                      "minecraft:sand", "minecraft:sugar_cane"] {
            assert!(soil_supports("minecraft:sugar_cane",
                                  below), "{below}");
        }
        assert!(!soil_supports("minecraft:sugar_cane",
                               "minecraft:farmland"));
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_items_audit_20261216r {
    use super::*;

    fn facts() -> PlacementFacts {
        PlacementFacts {
            target_replaceable: true,
            below_solid: true,
            attached_face_solid: true,
            above_solid: true,
            companion_replaceable: true,
            entity_intersects: false,
            placed_is_solid: false,
            may_build: true,
            adventure_can_place_on: false,
        }
    }

    #[test]
    fn carpet_needs_non_air_below_not_solid() {
        // Velors Carpet !is_empty_block(below),
        // MossyCarpet bottom !is_air(below): carpet
        // over water / snow / carpet is legal, the
        // SolidBelow row refused it in production.
        let mut no_solid = facts();
        no_solid.below_solid = false;
        for b in ["minecraft:carpet", "minecraft:white_carpet",
                  "minecraft:moss_carpet",
                  "minecraft:pale_moss_carpet"] {
            assert_eq!(placement_support(b),
                       PlacementSupport::SolidBelow, "{b}");
            for below in ["minecraft:water",
                          "minecraft:snow_layer",
                          "minecraft:red_carpet",
                          "minecraft:stone"] {
                assert!(placement_allowed(b, below, 1,
                                          &no_solid),
                        "{b} on {below}");
            }
            for below in ["minecraft:air", "minecraft:cave_air",
                          "minecraft:void_air",
                          "minecraft:frame",
                          "minecraft:glow_frame"] {
                assert!(!placement_allowed(b, below, 1,
                                           &facts()),
                        "{b} on {below}");
            }
        }
    }

    #[test]
    fn snow_layer_refuses_ice_and_farmland() {
        let b = "minecraft:snow_layer";
        assert_eq!(placement_support(b),
                   PlacementSupport::SolidBelow);
        for below in ["minecraft:stone", "minecraft:dirt",
                      "minecraft:packed_ice",
                      "minecraft:blue_ice"] {
            assert!(placement_allowed(b, below, 1, &facts()),
                    "{below}");
        }
        // Both are solid in the registry, so the old
        // row admitted them; wiki/Velors refuse both.
        for below in ["minecraft:ice", "minecraft:farmland"] {
            assert!(!placement_allowed(b, below, 1, &facts()),
                    "{below}");
        }
        let mut no_solid = facts();
        no_solid.below_solid = false;
        assert!(!placement_allowed(b, "minecraft:stone", 1,
                                   &no_solid));
    }

    #[test]
    fn kelp_and_seagrass_refuse_magma_below() {
        for b in ["minecraft:kelp", "minecraft:seagrass",
                  "minecraft:tall_seagrass"] {
            // Bedrock spelling and Java spelling alike.
            for below in ["minecraft:magma",
                          "minecraft:magma_block"] {
                assert!(!placement_allowed(b, below, 1,
                                           &facts()),
                        "{b} on {below}");
            }
            assert!(placement_allowed(b, "minecraft:stone", 1,
                                      &facts()), "{b}");
        }
        // Kelp self-stack survives the magma row.
        let mut no_solid = facts();
        no_solid.below_solid = false;
        assert!(placement_allowed("minecraft:kelp",
                                  "minecraft:kelp", 1,
                                  &no_solid));
        // Coral keeps its sturdy-below row on magma.
        assert!(placement_allowed("minecraft:tube_coral_fan",
                                  "minecraft:magma", 1,
                                  &facts()));
    }

    #[test]
    fn fire_and_soul_fire_need_their_base() {
        // Soul fire: soul sand/soil only (SoilBelow).
        let b = "minecraft:soul_fire";
        assert_eq!(placement_support(b),
                   PlacementSupport::SoilBelow);
        for below in ["minecraft:soul_sand",
                      "minecraft:soul_soil"] {
            assert!(soil_supports(b, below), "{below}");
            assert!(placement_allowed(b, below, 1, &facts()),
                    "{below}");
        }
        for below in ["minecraft:dirt", "minecraft:stone",
                      "minecraft:netherrack",
                      "minecraft:air"] {
            assert!(!soil_supports(b, below), "{below}");
            assert!(!placement_allowed(b, below, 1, &facts()),
                    "{below}");
        }
        // Fire: below or attached solid, never floating.
        let b = "minecraft:fire";
        assert_eq!(placement_support(b),
                   PlacementSupport::SolidBelow);
        assert!(placement_allowed(b, "minecraft:stone", 1,
                                  &facts()));
        let mut side = facts();
        side.below_solid = false;
        assert!(placement_allowed(b, "minecraft:air", 3,
                                  &side));
        let mut floating = facts();
        floating.below_solid = false;
        floating.attached_face_solid = false;
        assert!(!placement_allowed(b, "minecraft:air", 3,
                                   &floating));
    }

    #[test]
    fn support_free_rows_stay_support_free() {
        // No Velors survive arm: daylight detector,
        // tripwire (air form), decorated pot, sniffer
        // egg float; flower pot keeps Bedrock below.
        let mut no_solid = facts();
        no_solid.below_solid = false;
        no_solid.attached_face_solid = false;
        no_solid.above_solid = false;
        for b in ["minecraft:daylight_detector",
                  "minecraft:daylight_detector_inverted",
                  "minecraft:trip_wire", "minecraft:tripwire",
                  "minecraft:decorated_pot",
                  "minecraft:sniffer_egg",
                  "minecraft:grindstone"] {
            assert_eq!(placement_support(b),
                       PlacementSupport::None, "{b}");
            assert!(placement_allowed(b, "minecraft:air", 1,
                                      &no_solid), "{b}");
        }
        assert_eq!(placement_support("minecraft:flower_pot"),
                   PlacementSupport::SolidBelow);
        assert!(!placement_allowed("minecraft:flower_pot",
                                   "minecraft:air", 1,
                                   &no_solid));
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_items_audit_20261216s {
    use super::*;

    #[test]
    fn tinted_and_hard_glass_self_drop_bare() {
        // Registry drop column: tinted_glass/hard_* glass
        // drop themselves; plain/stained glass drop
        // nothing bare (silk-only). The bare arm used to
        // group tinted_glass with plain glass (empty) and
        // the stained suffix swallowed hard_* variants.
        for b in ["minecraft:tinted_glass",
                  "minecraft:hard_glass",
                  "minecraft:hard_glass_pane",
                  "minecraft:hard_red_stained_glass",
                  "minecraft:hard_red_stained_glass_pane"] {
            for silk in [false, true] {
                assert_eq!(block_drops_enchanted(
                    b, 0, silk, 0, 0.5).unwrap(),
                    vec![(b.to_string(), 1)],
                    "{b} silk={silk}");
            }
            assert_eq!(silk_touch_drop(b).as_deref(),
                       Some(b), "{b}");
        }
        for b in ["minecraft:glass", "minecraft:glass_pane",
                  "minecraft:red_stained_glass",
                  "minecraft:red_stained_glass_pane"] {
            assert_eq!(block_drops_enchanted(
                b, 0, false, 0, 0.5),
                Some(Vec::new()), "{b} bare");
            assert_eq!(block_drops_enchanted(
                b, 0, true, 0, 0.5).unwrap(),
                vec![(b.to_string(), 1)], "{b} silk");
        }
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_items_audit_20261216t {
    use super::*;

    #[test]
    fn moss_carpets_do_not_dress_a_llama() {
        // Wool carpets only (bare Bedrock `carpet` + the
        // coloured spellings); moss/pale-moss carpet share
        // the `_carpet` suffix but are not llama dress.
        for mob in ["minecraft:llama",
                    "minecraft:trader_llama"] {
            for item in ["minecraft:carpet",
                         "minecraft:white_carpet",
                         "minecraft:red_carpet"] {
                assert_eq!(entity_interact_extra(item, mob),
                           Some("llama_carpet"),
                           "{item} on {mob}");
            }
            for item in ["minecraft:moss_carpet",
                         "minecraft:pale_moss_carpet"] {
                assert_eq!(entity_interact_extra(item, mob),
                           None, "{item} on {mob}");
            }
        }
        // The dispenser equip row agrees (cont. 16).
        for item in ["minecraft:moss_carpet",
                     "minecraft:pale_moss_carpet"] {
            assert_eq!(dispenser_action(item),
                       DispenserAction::DropItem, "{item}");
        }
        assert_eq!(dispenser_action("minecraft:red_carpet"),
                   DispenserAction::EquipArmor);
    }

    #[test]
    fn bare_skull_is_an_armor_stand_helmet() {
        // Bare Bedrock `skull` (aux carrier) joins the
        // named heads/skulls and carved pumpkin in the
        // helmet slot; elytra stays chestplate, plain
        // pumpkin and ordinary items stay main-hand.
        for item in ["minecraft:skull",
                     "minecraft:skeleton_skull",
                     "minecraft:wither_skeleton_skull",
                     "minecraft:zombie_head",
                     "minecraft:creeper_head",
                     "minecraft:dragon_head",
                     "minecraft:carved_pumpkin"] {
            assert_eq!(armor_stand_slot_for(item),
                       ArmorStandSlot::Helmet, "{item}");
        }
        assert_eq!(armor_stand_slot_for("minecraft:elytra"),
                   ArmorStandSlot::Chestplate);
        for item in ["minecraft:pumpkin",
                     "minecraft:moss_carpet",
                     "minecraft:stone"] {
            assert_eq!(armor_stand_slot_for(item),
                       ArmorStandSlot::MainHand, "{item}");
        }
    }

    #[test]
    fn bedrock_skeleton_horse_takes_no_saddle() {
        // Bedrock skeleton horses have no inventory and
        // cannot be saddled (Java only); the saddle row
        // must not grow it. Ordinary mounts still saddle.
        assert_eq!(item_on_entity("minecraft:saddle",
                                  "minecraft:skeleton_horse"),
                   ItemOnEntity::None);
        for mob in ["minecraft:horse", "minecraft:donkey",
                    "minecraft:mule", "minecraft:pig",
                    "minecraft:strider", "minecraft:camel"] {
            assert_eq!(item_on_entity("minecraft:saddle", mob),
                       ItemOnEntity::Saddle, "{mob}");
        }
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_items_audit_20261217a {
    use super::*;

    #[test]
    fn foreign_namespace_is_not_a_vanilla_tool() {
        // Every tool_def arm: material tools, trident,
        // mace and shears alike refuse a foreign namespace
        // (shears already did via item_can_perform; the
        // short_name arms did not).
        for item in ["example:diamond_pickaxe",
                     "example:iron_sword",
                     "example:iron_axe",
                     "example:wooden_hoe",
                     "example:trident",
                     "example:mace",
                     "example:shears"] {
            assert_eq!(tool_def(item), None, "{item}");
        }
        // Downstream live readers inherit the refusal:
        // no shield disable, no weapon wear.
        assert_eq!(shield_disable_ticks("example:iron_axe"), 0);
        assert_eq!(weapon_hit_wear("example:iron_sword"), None);
        assert_eq!(weapon_hit_wear("example:iron_axe"), None);
        assert_eq!(weapon_hit_wear("example:trident"), None);
        assert_eq!(weapon_hit_wear("example:mace"), None);
        // Canonical spellings still resolve, values intact.
        for item in ["diamond_pickaxe",
                     ":diamond_pickaxe",
                     "minecraft:diamond_pickaxe"] {
            let def = tool_def(item).unwrap();
            assert_eq!((def.kind, def.harvest_level,
                        def.mining_speed),
                       (ToolKind::Pickaxe, 3, 8.0), "{item}");
        }
        assert_eq!(tool_def("minecraft:trident")
                       .unwrap().melee_damage, 9.0);
        assert_eq!(shield_disable_ticks("minecraft:iron_axe"),
                   100);
        assert_eq!(weapon_hit_wear("minecraft:iron_sword"),
                   Some(1));
        assert_eq!(weapon_hit_wear("minecraft:trident"),
                   Some(1));
        assert_eq!(weapon_hit_wear(":iron_axe"), Some(1));
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_items_audit_20261218a {
    use super::*;

    #[test]
    fn foreign_namespace_is_not_food_drink_or_totem() {
        // Food table + its live readers.
        for item in ["example:apple",
                     "example:milk_bucket",
                     "example:golden_apple",
                     "example:suspicious_stew"] {
            assert_eq!(food_def(item), None, "{item}");
            assert!(!can_eat(item, 0.0, 0), "{item}");
            assert!(velors_consumable(item).is_none(),
                    "{item}");
            assert_eq!(consumable_plan(item, 0, false)
                           .map(|_| ()),
                       None, "{item}");
        }
        // Potion / ominous arms (aux 21 = healing).
        assert!(velors_consumable_meta(
                    "example:potion", 21).is_none());
        assert!(velors_consumable_for_use(
                    "example:ominous_bottle", 0, true)
                .is_none());
        assert_eq!(consumable_plan(
                       "example:potion", 21, false)
                       .map(|_| ()),
                   None);
        // Stew flower arm must not bypass the gate.
        assert_eq!(consumable_plan_with_flower(
                       "example:suspicious_stew", 0, false,
                       Some("poppy")).map(|_| ()),
                   None);
        // Totem rescue.
        assert!(velors_death_protection(
                    "example:totem_of_undying").is_none());
        // Canonical spellings still resolve.
        for item in ["apple", ":apple",
                     "minecraft:apple"] {
            assert_eq!(food_def(item).unwrap().hunger,
                       4.0, "{item}");
        }
        assert!(can_eat("minecraft:golden_apple",
                        20.0, 0));
        assert!(velors_consumable_meta(
                    "minecraft:potion", 21).is_some());
        assert!(consumable_plan_with_flower(
                    "minecraft:suspicious_stew", 0, false,
                    Some("poppy")).is_some());
        assert!(velors_death_protection(
                    "minecraft:totem_of_undying")
                    .is_some());
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_items_audit_20261218b {
    use super::*;

    #[test]
    fn foreign_namespace_grants_no_vanilla_item_effect() {
        // Held-item-on-block / air use (live: server
        // interact_block reads item_on_block).
        for item in ["example:iron_hoe",
                     "example:iron_shovel",
                     "example:iron_axe",
                     "example:bone_meal",
                     "example:bucket",
                     "example:red_dye",
                     "example:trial_key"] {
            assert_eq!(item_on_block(item, "minecraft:grass_block"),
                       ItemOnBlock::None, "{item}");
        }
        assert_eq!(item_air_use("example:goat_horn"),
                   ItemOnBlock::None);
        assert_eq!(item_air_use("example:ender_eye"),
                   ItemOnBlock::None);
        // Dispenser (live: containers::dispense_one).
        assert_eq!(dispenser_action("example:bone_meal"),
                   DispenserAction::DropItem);
        assert_eq!(dispenser_action("example:arrow"),
                   DispenserAction::DropItem);
        assert_eq!(dispenser_action_meta("example:potion", 0),
                   DispenserAction::DropItem);
        // Brewing ingredient (live: containers brew path).
        assert_eq!(brew_modifier("swiftness", "example:redstone"),
                   None);
        assert_eq!(brew_modifier("water", "example:glowstone_dust"),
                   None);
        assert_eq!(brew_form_change(PotionForm::Drink,
                                    "example:gunpowder"),
                   None);
        // Cooldown / compost / dye (live server readers).
        assert_eq!(use_cooldown_ticks("example:ender_pearl"), 0);
        assert!(use_cooldown_group("example:ender_pearl").is_none());
        assert_eq!(compost_chance("example:cake"), None);
        assert_eq!(dye_color_index("example:red_dye"), None);
        // Durability / anvil repair material.
        assert_eq!(item_max_durability("example:diamond_pickaxe"), 0);
        assert!(repair_materials("example:iron_pickaxe").is_empty());
        assert!(!is_repair_material("example:iron_pickaxe",
                                    "minecraft:iron_ingot"));
        assert!(!is_repair_material("minecraft:iron_pickaxe",
                                    "example:iron_ingot"));
        // Canonical spellings still resolve, values intact.
        assert_eq!(item_on_block("minecraft:iron_hoe",
                                 "minecraft:grass_block"),
                   ItemOnBlock::Till);
        assert_eq!(item_on_block(":bone_meal", "minecraft:wheat"),
                   ItemOnBlock::BoneMeal);
        assert_eq!(item_air_use("minecraft:goat_horn"),
                   ItemOnBlock::GoatHorn);
        assert_eq!(dispenser_action("minecraft:bone_meal"),
                   DispenserAction::Bonemeal);
        assert_eq!(dispenser_action_meta("minecraft:potion", 0),
                   DispenserAction::MakeMud);
        assert_eq!(brew_modifier("swiftness", "minecraft:redstone"),
                   Some("long_swiftness"));
        assert_eq!(brew_form_change(PotionForm::Drink,
                                    "minecraft:gunpowder"),
                   Some(PotionForm::Splash));
        assert_eq!(use_cooldown_ticks("minecraft:ender_pearl"), 20);
        assert_eq!(compost_chance("minecraft:cake"), Some(1.0));
        assert_eq!(dye_color_index("minecraft:red_dye"), Some(14));
        assert_eq!(item_max_durability("minecraft:diamond_pickaxe"),
                   1561);
        assert!(is_repair_material("minecraft:iron_pickaxe",
                                   "minecraft:iron_ingot"));
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_items_audit_20261218c {
    use super::*;

    #[test]
    fn foreign_namespace_grants_no_bucket_entity_or_ammo_effect() {
        // Bucket / bottle targets and held bucket forms.
        assert_eq!(bucket_fill("example:cow"), None);
        assert_eq!(bucket_fill("example:cod"), None);
        assert_eq!(bucket_empty("example:water_bucket"), None);
        assert_eq!(bottle_fill("example:beehive"), None);
        assert_eq!(bottle_fill("example:water"), None);
        assert!(!is_bucket("example:bucket"));
        assert!(!is_bucket("example:milk_bucket"));
        // Item-on-entity: foreign item, and foreign mob
        // with a vanilla item, both refuse.
        for (item, mob) in [
            ("example:name_tag", "minecraft:cow"),
            ("example:lead", "minecraft:cow"),
            ("example:saddle", "minecraft:horse"),
            ("example:bucket", "minecraft:cow"),
            ("example:bone", "minecraft:wolf"),
            ("example:red_carpet", "minecraft:llama"),
            ("minecraft:bucket", "example:cow"),
            ("minecraft:name_tag", "example:cow"),
        ] {
            assert_eq!(item_on_entity(item, mob),
                       ItemOnEntity::None, "{item} on {mob}");
        }
        assert_eq!(entity_interact_extra(
                       "example:bowl", "minecraft:mooshroom"),
                   None);
        assert_eq!(entity_interact_extra(
                       "example:red_carpet", "minecraft:llama"),
                   None);
        assert_eq!(entity_interact_extra(
                       "minecraft:bowl", "example:mooshroom"),
                   None);
        // Glide and ammunition.
        assert!(!can_glide_using("example:elytra", "chest"));
        assert_eq!(pick_arrow(Some("example:arrow"),
                              &[Some("example:tipped_arrow")]),
                   None);
        assert_eq!(pick_arrow(Some("example:arrow"),
                              &[Some("minecraft:arrow")]),
                   Some("minecraft:arrow"));
        // Canonical spellings still resolve, values intact.
        assert_eq!(bucket_fill("minecraft:cow"),
                   Some("minecraft:milk_bucket"));
        assert_eq!(bucket_fill(":cod"),
                   Some("minecraft:cod_bucket"));
        assert!(bucket_empty("minecraft:water_bucket").is_some());
        assert_eq!(bottle_fill("minecraft:beehive"),
                   Some("minecraft:honey_bottle"));
        assert!(is_bucket("minecraft:bucket"));
        assert!(is_bucket(":milk_bucket"));
        assert_eq!(item_on_entity("minecraft:bucket",
                                   "minecraft:cow"),
                   ItemOnEntity::Milk);
        assert_eq!(item_on_entity(":name_tag", "cow"),
                   ItemOnEntity::NameTag);
        assert_eq!(entity_interact_extra(
                       "minecraft:bowl", "minecraft:mooshroom"),
                   Some("mooshroom_stew"));
        assert!(can_glide_using("minecraft:elytra", "chest"));
        assert_eq!(pick_arrow(Some(":tipped_arrow"), &[]),
                   Some(":tipped_arrow"));
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_items_audit_20261218d {
    use super::*;
    use velors_core::use_animation::UseAnimation;

    #[test]
    fn foreign_namespace_grants_no_held_use_or_fire_starter_sound() {
        // Held-use duration / fixed ticks: a foreign item
        // sharing a vanilla short name is a plain item
        // (the short-name resolution read example:bow as
        // the 72000 hold, example:spyglass as 1200,
        // example:brush/bundle as 200 and
        // example:goat_horn as the instrument 140).
        for item in ["example:bow",
                     "example:crossbow",
                     "example:trident",
                     "example:shield",
                     "example:spyglass",
                     "example:brush",
                     "example:bundle",
                     "example:red_bundle",
                     "example:goat_horn",
                     "example:apple"] {
            assert_eq!(item_use_duration(item), 0, "{item}");
            assert_eq!(item_use_ticks(item), None, "{item}");
        }
        // Crossbow-only release and held-use pose.
        assert!(!item_use_on_release("example:crossbow"));
        assert_eq!(item_use_animation("example:bow"),
                   UseAnimation::None);
        assert_eq!(item_use_animation("example:shield"),
                   UseAnimation::None);
        // Kinetic spear family must not borrow the
        // vanilla `minecraft:{short}` prototype.
        assert_eq!(kinetic_use_timing("example:spear"), None);
        assert_eq!(kinetic_use_timing("example:iron_spear"),
                   None);
        assert!(!kinetic_present("example:spear"));
        assert!(!kinetic_present("example:iron_spear"));
        // Fire-starter use sound.
        assert_eq!(fire_starter_use_sound(
                       "example:flint_and_steel"), None);
        assert_eq!(fire_starter_use_sound(
                       "example:fire_charge"), None);
        // Canonical spellings still resolve, values intact.
        for (item, ticks) in [
            ("minecraft:bow", 72000),
            ("crossbow", 72000),
            (":trident", 72000),
            ("minecraft:shield", 72000),
            ("minecraft:spyglass", 1200),
            ("minecraft:brush", 200),
            ("minecraft:bundle", 200),
            ("minecraft:red_bundle", 200),
            ("minecraft:goat_horn", 140),
            ("minecraft:apple", 32),
            ("minecraft:stone", 0),
        ] {
            assert_eq!(item_use_duration(item), ticks, "{item}");
        }
        assert!(item_use_on_release("minecraft:crossbow"));
        assert!(item_use_on_release("crossbow"));
        assert!(item_use_on_release(":crossbow"));
        assert!(!item_use_on_release("minecraft:bow"));
        assert_eq!(item_use_animation("minecraft:bow"),
                   UseAnimation::Bow);
        assert_eq!(fire_starter_use_sound(
                       "minecraft:flint_and_steel"),
                   Some("minecraft:item.flintandsteel.use"));
        assert_eq!(fire_starter_use_sound(
                       ":fire_charge"),
                   Some("minecraft:item.firecharge.use"));
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_items_audit_20261218e {
    use super::*;

    #[test]
    fn foreign_namespace_does_not_dress_an_armor_stand() {
        // A foreign item sharing a vanilla short name is a
        // plain held item: elytra/heads/skull/carved pumpkin
        // via the suffix table and armour via `armor_info`
        // all read example:* as stand armour before the gate.
        for item in ["example:elytra",
                     "example:zombie_head",
                     "example:skeleton_skull",
                     "example:skull",
                     "example:carved_pumpkin",
                     "example:diamond_helmet",
                     "example:diamond_chestplate",
                     "example:turtle_helmet"] {
            assert_eq!(armor_stand_slot_for(item),
                       ArmorStandSlot::MainHand, "{item}");
        }
        // Canonical spellings still dress the stand.
        assert_eq!(armor_stand_slot_for("minecraft:elytra"),
                   ArmorStandSlot::Chestplate);
        assert_eq!(armor_stand_slot_for(":elytra"),
                   ArmorStandSlot::Chestplate);
        assert_eq!(armor_stand_slot_for("skull"),
                   ArmorStandSlot::Helmet);
        assert_eq!(armor_stand_slot_for("minecraft:zombie_head"),
                   ArmorStandSlot::Helmet);
        assert_eq!(armor_stand_slot_for(
                       "minecraft:diamond_helmet"),
                   ArmorStandSlot::Helmet);
        assert_eq!(armor_stand_slot_for("diamond_chestplate"),
                   ArmorStandSlot::Chestplate);
    }
}
