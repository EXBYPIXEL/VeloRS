//! Item stack components beyond count and damage: enchantments, stored
//! (book) enchantments, `repair_cost`, `custom_name`, `potion_contents` and
//! `trim`, with their NBT form in vanilla's `components` compound.
//!
//! Bedrock status (honest demotion, not a live claim): the only slices
//! with a real production caller and output effect are
//! `bedrock_stack_nbt_merged` (via `src/server.rs::stamp_inventory_nbt`
//! and `item_wrapper_nbt_bytes`; decides the LE-NBT `ench`/`display`/
//! `Patterns`/`Damage` entries stamped on inventory stacks and sent
//! in item wrappers, merged over the stack's existing compound so
//! `Trim`/catalog/`Lore` entries survive — the former local
//! `stack_nbt_bytes` body and the stamp's overwrite-or-keep branch
//! in `src/server.rs` are deleted, its callers now delegating whole
//! here with only the enchant-name -> Bedrock-id resolver supplied;
//! `bedrock_stack_nbt_bytes` is the no-existing-compound form;
//! `bedrock_stack_nbt_without_side_entries` is its inverse, via
//! `src/inventory.rs::reconcile_stamped_nbt`/`apply_nbt_stamp`,
//! which provably-stamped stale bytes now unstamp through —
//! side entries removed, merged-over `Trim`/catalog/`Lore`
//! kept — instead of the former whole-`stack.nbt = None`
//! clear there),
//! `bedrock_armor_trim` + `bedrock_trim_nbt_entry` +
//! `bedrock_armor_trim_of` + `bedrock_splice_armor_trim` (via
//! `src/items.rs::smithing_armor_trim` <- `smithing_output_stack`
//! <- `src/server.rs::smithing_output`; decide, serialize, read
//! back and splice the `Trim{Material, Pattern}` LE-NBT entry in
//! the held base stack — the former local `nbt_trim_entry`
//! builder and the hand-rolled LE-NBT compound scanner
//! (`NbtEntry`/`nbt_read_name`/`nbt_skip_payload`/
//! `nbt_compound_entries`/`nbt_root_entries`) in `src/items.rs`
//! are deleted, `armor_trim_of` there now delegating whole),
//! `BEDROCK_TRIM_TEMPLATE_DUPLICATION_BASES` and
//! `BEDROCK_NETHERITE_TEMPLATE_DUPLICATION_BASE` (via the
//! `src/crafting.rs` recipe builder's template-duplication rows,
//! which register into the live recipe set; the former local
//! copies — the builder's pattern/base match and hardcoded
//! netherrack row, and `template_duplication_base`'s 18-arm match
//! plus netherite arm — are deleted, that lookup now delegating
//! whole to `bedrock_smithing_template_duplication_base`, whose
//! callers are tests today), `BundleSelected` (via `src/items.rs`
//! bundle contents <- `src/inventory.rs` bundle insert/weight), and
//! `ModifierRow` (via `src/items.rs::catalog_definition` <-
//! `item_catalog`, warmed at startup and lent to entities), and
//! the adapter surface `src/items.rs`/`src/gameplay.rs` drive
//! directly (`ItemStack::{new,data_mut,enchant}`,
//! `StackData::{set_other,explicit_zero_damage,bundle_contents,
//! bundle_selected}`: bundle insert/weight, durability and
//! enchant-attribute carriers). `set_other` applies Horizon's
//! one-patch-entry-per-type rule to every modelled component
//! (a `!id` removal clears the modelled field and any raw
//! marker, a value supersedes an earlier removal, `None`
//! clears the field), not only the consumable/custom-name/
//! kinetic/death-protection caches, and a modelled value
//! lands in its modelled field (one-component decode,
//! transplanted field-by-field so sibling components, the
//! transient `map_post_processing`, bundle selection and
//! nested stack ids are untouched; an unrepresentable
//! payload keeps decode's raw marker instead of the stale
//! field encoding over it). The direct modelled-field
//! writers in this file (`enchant`,
//! `set_crafting_enchantments`, `with_potion`) supersede
//! both patch entries for their component the same way, so
//! a stale `!id` removal or raw empty marker never encodes
//! beside the field they just landed (clearing crafting
//! enchantments drops the marker, keeping any removal).
//! `with_potion` and the `potion_contents` decode store
//! the holder id canonicalised (`canonical_holder_id`,
//! bare `water` is `minecraft:water`, as `enchant` stores
//! its id); an invalid potion id writes nothing there
//! and models no potion on decode (the raw marker keeps
//! an otherwise-unmodelled component present).
//! `set_loot_component` delegates
//! to the same setter — its former whole-patch
//! encode/decode round trip (which dropped exactly those
//! siblings) is deleted. Production callers pass
//! unmodelled ids (`weapon`/`tool`/`max_stack_size`/
//! `max_damage`/`velors:bundle_merge_class`), so this claims
//! no new live Bedrock effect for the modelled ids.
//! `OMINOUS_LAYERS` is live via `bedrock_ominous_banner_nbt`
//! (below): `src/entities.rs::Mob::equipment_packets` stamps its
//! `Patterns` LE-NBT onto the white banner helmet of every
//! `velors:raid_leader` mob (patrol/structure/raid-wave captains)
//! in the MobArmourEquipment packet, so the captain renders the
//! ominous banner instead of a plain white one; the former
//! test-only `src/items.rs::ominous_banner_layers` wrapper is
//! deleted.
//! `decode_components`/`encode_extra_components` are reached via
//! horizon-gameplay `api_values` (`src/crafting.rs` recipe records),
//! but only on component-less stacks there (patch `None`, `extra`
//! `None`), so the codec body has no production output effect yet.
//! `component_bool`/`food_properties` plus the submodule validators
//! are reached only from horizon-command's Java item parser, which no
//! Bedrock dispatcher drives (`bedrock_item_components_nbt`, the live
//! `/give` + `/replaceitem` path, calls none of them). The
//! rest of this Java component body is vendored/internal (consumed by
//! `item_nbt`/`enchant`/`bundle`/tests) and must not be counted live-src:
//! internal-only surface is `pub(crate)`, test-only surface `#[cfg(test)]`,
//! and zero-caller copied surface
//! (`ingredient_components::{visit_components,removed}`) is retained
//! for parity, not wired (the submodule pair is audited in
//! that file). `set_level` left that list 2026-12-18: it is the
//! `Mutable.set` write `set_crafting_enchantments` lands a
//! caller's levels through (see its doc), so a loot hook's
//! duplicate/bare/>255 entries normalise at write time instead
//! of reaching encode/gameplay raw. Internal-only
//! `pub(crate)` items with no caller anywhere else in this crate
//! (grep `crates/horizon-items/src` outside this file,
//! 2026-12-17: `Wire::new`, `StackData::{writable_filtered,
//! set_writable_pages,debug_stick_property,set_debug_stick_property}`,
//! `ItemStack::{wire_patch,tag_enchantment_level,has_any_enchantments,
//! has_foil,has_provenance,profile_name,item_name_text,transmute,
//! from_nbt,repair_cost}` (`from_nbt` has no caller at all,
//! `repair_cost` only this file's tests),
//! `destroyed_container`, `all_bricks`, `template_from`,
//! `canon_stack`, `parse_stack_in`, `decode_components_for_item`,
//! `effective_components`, `elide_prototype_fireworks`) are demoted
//! to private, so re-widening one is a deliberate, greppable change.
//! Compile-enforced demotion 2026-12-18: every remaining Java body
//! in this file whose only callers are this crate's tests (or none)
//! is now `#[cfg(test)]`, so it is excluded from the production
//! build entirely — not merely `#[allow(dead_code)]`-silenced —
//! while still type-checking under the crate's tests; wiring one
//! live means removing the gate in the same change as its real
//! production caller. Gated: `Wire::new`,
//! `StackData::{writable_filtered,set_writable_pages,
//! debug_stick_property,set_debug_stick_property}`,
//! `ItemStack::{from_nbt,tooltip_style,wire_patch,
//! tag_enchantment_level,has_any_enchantments,has_foil,
//! repair_cost,has_provenance,container,profile_name,
//! item_name,item_name_text,custom_potion_effects,
//! potion_duration_scale,matches_ignoring_damage,matches_saved,
//! transmute}` and `WrittenBook::resolve`
//! (zero-caller among them: `Wire::new`,
//! `tag_enchantment_level`, `has_any_enchantments`, `has_foil`,
//! `profile_name`; the rest test-only, incl.
//! `from_nbt`, correcting the "no caller at all" note above).
//! The two stale `#[allow(dead_code)]`s that hid real production
//! callers are removed instead: `ItemStack::stored_enchantments`
//! (via `crafting_enchantments` <- `items.rs`) and
//! `ItemStack::matches` (via `ingredient_components`). Gating
//! `item_name_text` leaves `default_names::of` (that submodule's
//! lane, not edited here) with no production caller, so it will
//! draw a `dead_code` warning until that file demotes it too.
//! Grep of `src/` + `crates/` (outside horizon-items) found no caller
//! at all for `StackData::{custom_name,potion,container,charged,
//! map_id,written,other,wire}`, the `Wire`/`WrittenBook` types, or
//! `items::ItemStack::is_empty`, so those are `pub(crate)` too
//! (compile-enforced demotion). Every
//! remaining `pub` item here still has a caller outside this crate
//! (production `src/`, horizon-gameplay/client-lib/command, or a
//! `src/` test), so it cannot be demoted from this file alone
//! without breaking that caller; a caller in a vendored crate or a
//! test is not by itself a live Bedrock production effect (see
//! above). Test-only `pub` surface (grep `src/` + `crates/`
//! 2026-12-17, no production caller): `OMINOUS_LAYERS` (only
//! `src/items.rs` test `ominous_layers_and_equipment_slots_delegate`
//! names the const; production reaches the layers through
//! `bedrock_ominous_banner_nbt`), `BEDROCK_ARMOR_TRIM_PATTERNS`
//! (only a `src/items.rs` smithing test iterates it), and
//! `bedrock_stack_nbt_bytes` (only `src/server.rs` tests; the
//! production stamp goes through `bedrock_stack_nbt_merged`).
//! Integrator slice 2026-12-18: root `[dev-dependencies]` now
//! enables `horizon-items/test-support` and all three are
//! gated `#[cfg(any(test, feature = "test-support"))]` (the
//! two consts via crate-internal `*_TABLE` owners plus gated
//! public aliases, so production paths keep the tables). Likewise
//! `bedrock_smithing_template_duplication_base`'s only `src/`
//! caller is `src/crafting.rs::template_duplication_base`, which
//! itself is called only from `src/crafting.rs` tests today — the
//! live template-duplication recipes use the `BEDROCK_*_BASE(S)`
//! tables above, not that lookup. Vendored-only `pub` surface kept solely for those
//! cross-crate callers (grep `src/` + `crates/`, no production
//! `src/` caller): `component_values`/`custom_model_data`/
//! `component_bool`/`food_properties` (horizon-command's Java item
//! parser), `Levels`/`trim` (horizon-client-lib), the
//! `StackData::{stored_enchantments,trim,fireworks}` fields,
//! `StackData::other()`, and `ItemStack::{carries_component,
//! death_protection,consumable,effective_damage,own_max_stack_size,
//! enchantments,enchantment_level,custom_name,visit_provenance,
//! edit_provenance,potion,same_item_same_components,
//! default_attribute_modifiers,default_attribute_modifiers_or}`
//! (horizon-gameplay/client-lib/world). `StackData`'s name itself
//! has no external caller, but the type is reachable through the
//! `pub` `data`/`data_mut`/`decode_components` signatures, so it
//! stays `pub`; the `item_data::Trim` re-export had no external
//! caller at all (client-lib names `item_data::trim::Trim`) and is
//! demoted to `pub(crate)`. The `brewing_fuel`/`cooking_fuel`/
//! `ingredient_components` submodule declarations stay `pub` for
//! real production callers (`src/containers.rs` brewing fuel,
//! `src/crafting.rs` cooking fuel, `src/items.rs` compost chance);
//! their own contents are audited in those files, not here.
//! Duplicate note: `src/packets.rs::ItemStack` is a *different* model —
//! the Bedrock wire stack (name/count/meta/stack_id/block_runtime_id/
//! LE-NBT/bundle) — not this module's Java component stack
//! (`items::ItemStack`). They are not interchangeable and neither can
//! simply replace the other; conversion stays in the `src/items.rs`
//! adapters. Wiring the wire type onto the component model (or deleting
//! it) is integrator work with wire-format proof, not done here.
//! Wave-2 demotion 2026-12-18: `modifier_rows`, `upgrade` and
//! `same_component_value` are private — grep of `src/` + `crates/`
//! (outside this file) found no caller for any of them (the
//! `modifier_rows` hits in `enchant.rs` are its own method; the
//! `same_component_value` hits are comments), only this file's
//! production/test callers, so `pub(crate)` overstated their
//! surface. Re-widening one is a deliberate, greppable change.
//! Wave-3 (2026-12-18): `modifier_rows` validates what the
//! `ItemAttributeModifiers` codec validates — `operation` is one
//! of the three `AttributeModifier.Operation` names, a present
//! `slot` is an `EquipmentSlotGroup` name (the horizon-core
//! `GROUP_NAMES` owner; absent still defaults to `any`, a
//! present non-string no longer does), and `type`/`id` are
//! `Identifier`s with a non-empty path, canonicalised through
//! that owner (bare and `:path` spellings read as
//! `minecraft:path`, as the codec's parse has it) instead of a
//! blind `minecraft:` prefix. An entry failing any of these is
//! skipped like a missing-field one, so an unknown operation
//! can no longer reach `attribute_with` and apply as
//! `add_value`, nor a malformed id sit in a row no attribute
//! lookup can ever match. This is the stack's-own-component
//! reader behind `default_attribute_modifiers_or`
//! (horizon-client-lib surface); no new live Bedrock effect is
//! claimed for it.
//! Wave-3 demotion 2026-12-18: `StackData::{potion_extra,
//! writable_pages,base_color,dyed_color,firework_explosion,
//! map_post_processing}` are private fields — grep of `src/` +
//! `crates/` for `.field` access found only this file and its
//! child `ingredient_components` (a descendant module, which
//! private fields still reach), and no `StackData {` literal
//! anywhere outside this file, so `pub(crate)` overstated
//! their surface. Re-widening one is a deliberate change.
//! Wave-5 (2026-12-18): `decode_template` reads a present
//! `count` as the codec does — any numeric tag through
//! `Number.intValue` (a float `2.9` is 2, `0.5` truncates
//! out of `intRange(1, 99)` and refuses), and a present
//! non-numeric `count` refuses the template instead of
//! silently defaulting to 1; only an absent `count` is 1.
//! Templates nest in container/bundle/charged/pot
//! components, so a malformed nested count no longer
//! materialises a one-count stack the codec never made.
//! Wave-6 (2026-12-18): `flight_duration` decodes as the
//! unsigned byte it saves as (`flight_duration` helper,
//! shared with the test baseline): a saved byte of -56 is
//! duration 200. Reading it signed clamped every duration
//! past 127 to 0 on the save round trip, so a
//! command/NBT-given long-flight rocket silently became
//! flight 0 after one save/load. Wider numeric tags keep
//! the 0..=255 clamp. No new live Bedrock effect is
//! claimed: the Bedrock `Flight` carrier still refuses
//! past 127 (`firework::valid_flight_duration`).
//! Wave-6 stew slice (2026-12-18): `suspicious_stew_effects`
//! entries decode as `SuspiciousStewEffects.CODEC` reads
//! them (`stew_effects_from_tag`, shared with the test
//! baseline): the effect holder id canonicalises (bare
//! `poison` is `minecraft:poison`, as the potion holder
//! already did; an id that is no `Identifier` drops the
//! entry), and a present `duration` is `Codec.INT` over
//! any numeric tag (`Number.intValue`, floats truncate)
//! while a non-numeric one drops the entry instead of
//! silently defaulting to 160 — only an absent `duration`
//! is the codec default. A patch whose entries all drop
//! keeps decode's raw marker, so the component stays
//! present. No new live Bedrock effect is claimed.
//! Wave-7 (2026-12-18): the remaining modelled `Codec.INT`
//! fields decode over any numeric tag (`codec_int`, the
//! `properties::component_int` owner `map_id` and the
//! amplifier already read through): `repair_cost`, a
//! container entry's `slot`, a written book's
//! `generation`, a firework's wider-than-byte
//! `flight_duration` and `map_post_processing`'s ordinal
//! form. The old integer-tags-only reader turned a float
//! `repair_cost` into 0 beside its raw marker (the anvil
//! read no prior-work penalty), dropped a container
//! entry whose `slot` was a float whole (the contained
//! stack with it), and silently zeroed a float
//! `generation`/`flight_duration` on the save round
//! trip; `Number.intValue` truncates all of them, and a
//! long wraps as it does. A non-numeric value still
//! models nothing (decode's raw marker keeps the
//! component present). The potion icon default likewise
//! reads `show_particles` as the boolean it is
//! (`component_bool`): a float `0.0` is false, not the
//! absent default true, and a fraction stays true. No
//! new live Bedrock effect is claimed beyond the
//! modelled fields landing what the codec read.
//! Wave-8 (2026-12-18): `read_levels` canonicalises each
//! enchantment key through `canonical_holder_id` (the
//! potion/stew holder owner) instead of a blind textual
//! `minecraft:` prefix, so a key that is no `Identifier`
//! (`Sharpness`, `minecraft:`, `a:b:c`) drops its entry
//! like an out-of-range level instead of landing as
//! `minecraft:Sharpness` — a row no valid lookup matches,
//! which encode wrote back and which made every gameplay
//! read pay the dirty-list normalisation. A patch whose
//! entries all drop keeps decode's raw marker, so the
//! component stays present. No new live Bedrock effect
//! is claimed.
//! Wave-9 (2026-12-18): the compound-shaped modelled
//! components (`written_book_content`, `fireworks`,
//! `firework_explosion`, `pot_decorations`) model only a
//! compound payload. A non-compound one previously landed
//! a fabricated default (empty book, flight-0 rocket,
//! small-ball star, bare pot) that encode wrote over the
//! dropped payload; now it keeps decode's raw marker, as
//! the list/scalar modelled components already did, on
//! both the stored-patch decode and `set_other`. No new
//! live Bedrock effect is claimed.
//! Wave-10 (2026-12-18, speed, semantics-preserving):
//! `decode_component_patch` now reads every modelled/cache
//! component from the one-pass `Seen` table. It previously
//! re-looked-up eleven IDs with `c.get` after that pass
//! (banner patterns, damage twice, both enchantment lists,
//! repair cost, custom name, the death-protection/
//! consumable/kinetic caches, base colour, and the ominous
//! implied name/rarity/tooltip beside a removal) — each a
//! UTF-16 key encode plus a `BTreeMap` walk for a value
//! the pass had already walked past. `Seen` gains the
//! three caches plus rarity/tooltip; the values are the
//! same map entries `c.get` returned, so decode output is
//! unchanged (the one-pass-vs-per-ID test case now carries
//! the three caches too). No new live Bedrock effect is
//! claimed.
//! Wave-11 (2026-12-18): `map_post_processing` decodes as
//! the two-value enum it is (`lock`/`scale`, ordinal 0/1 —
//! `map_post_processing_from_tag`, shared with the test
//! baseline). Any other string previously read as `scale`
//! and any out-of-range ordinal clamped to lock/scale, so
//! a bogus patch fabricated a map action vanilla's codec
//! refuses; now it models nothing and, the component being
//! transient (never saved), keeps no raw marker either, so
//! the invalid value cannot ride into a saved patch the
//! persistent codec refuses whole. No new live Bedrock
//! effect is claimed.
//! Wave-12 (2026-12-18): `read_levels` collapses two
//! spellings of one enchantment (`sharpness` beside
//! `minecraft:sharpness`, both canonicalised by wave-8)
//! to one row, keeping the last level in compound
//! iteration order — the level the saved compound
//! already kept. Two rows left the lookup reading the
//! first level while encode saved the last, so gameplay
//! and the save disagreed until a write collapsed them;
//! now decode lands the map `ItemEnchantments` is, with
//! encode output unchanged. A list whose keys are all
//! already canonical cannot repeat an id and takes the
//! old collect path untouched. No new live Bedrock
//! effect is claimed.
//! Wave-13 (2026-12-18): `container` entries decode as
//! the 256-slot array `ItemContainerContents` is
//! (`container_slots_from_tag`, shared with the test
//! baseline): a `slot` outside the codec's
//! `intRange(0, 255)` drops its entry instead of
//! clamping onto slot 0/255 (a contained stack
//! materialising in a slot nobody wrote, colliding
//! with that slot's own stack), and two entries for
//! one slot collapse to one row keeping the last
//! stack, as the array write does — two rows left
//! encode saving both and a destroyed container
//! dropping both. A float slot still truncates
//! (wave-7), and a list whose entries all drop keeps
//! decode's raw marker, so the component stays
//! present. No new live Bedrock effect is claimed.
//! Wave-14 (2026-12-18): a written book's `generation` is
//! the codec's `intRange(0, 3)` (0 original, 1 copy of
//! original, 2 copy of copy, 3 tattered; absent is 0).
//! It previously clamped, so `generation: 9` landed as a
//! tattered, uncopyable book and `generation: -5` (or a
//! non-numeric `"2"`) as a copyable original — tiers
//! nobody wrote, which encode then saved over the
//! payload. A present generation outside 0..=3, or a
//! non-numeric one, now models no book at all and keeps
//! decode's raw marker, as wave-9's non-compound payload
//! does; a float still truncates first (wave-7), so
//! `2.9f` is generation 2. No new live Bedrock effect
//! is claimed.
//! Geyser item slice (2026-12-18, EXBY decision): [`GeyserItemTable`]
//! strictly parses the fetched GeyserMC `items.json`
//! (GeyserMC/mappings, MIT; pinned upstream generated for Java
//! 26.3 / Bedrock 1.26.70, commit
//! `03224e6f18805cfccff3bea37770320cb62193d2`) that the bundle
//! fetch already drops beside the vanilla bundle as
//! `geyser_items.json` — fetch-at-install data, never vendored
//! here, and Mojang's own data is not redistributed by it
//! (GeyserMC does not relicense Mojang material). It is the item
//! twin of horizon-core `block_mapping`'s
//! `build_from_geyser_json`: Java item -> Bedrock identifier +
//! `bedrock_data` aux (+ block runtime-id range / entity-placer
//! flag), with a reverse lookup that refuses the lossy merges
//! (several Java items onto one Bedrock id+data) instead of
//! guessing. Duplicate JSON keys (a repeated Java id or a
//! repeated key inside one entry, which `serde_json::Map`
//! would silently last-wins, dropping a row nobody audited)
//! and overlapping block runtime-id ranges (one runtime id
//! claimed by two Java block items) are refused by name, as
//! is a range claiming runtime id 0 (the Java air block
//! state; the pinned `minecraft:air` entry carries no
//! `is_block`/range at all) and the empty-namespace `:path`
//! spelling (the documented shape is a bare or `minecraft:`
//! name). The ranges are **Java** block-state runtime ids,
//! not Bedrock palette ids: the pinned file's ranges run
//! 1..=35722 in Java registry order (`minecraft:stone` = 1,
//! `minecraft:andesite` = 6, the newest block last), far
//! past any Bedrock palette. They back
//! `java_item_for_java_block_runtime_id`, which names the
//! Java block item a Java block state belongs to; feeding
//! it a received Bedrock stack's wire `block_runtime_id`
//! would name the wrong item, so that id must never reach
//! it. That refusal is now in the type, not only in this
//! note: the lookup and the entry range carry
//! [`JavaBlockRuntimeId`], so a Bedrock wire
//! `block_runtime_id` (a bare `i32` on the wire stack)
//! cannot be passed by accident — wrapping one is a
//! deliberate, greppable construction. The id lookups
//! borrow an already-canonical
//! `minecraft:` key instead of allocating one per stack.
//! Honest status: live through `src/server.rs`'s
//! `install_geyser_item_table`, which parses the fetched
//! file at startup, routes every pair through
//! `src/horizon_adapter.rs`'s `geyser_item_crosswalk`, and
//! wires only the crosswalk-agreed pairs as an item-send
//! fallback; the reverse id lookups and the Java runtime-id
//! lookup have no production caller (grep `src/` + `crates/`
//! outside this file, 2026-12-18: no caller at all), so they
//! are compile-enforced demoted `#[cfg(test)]` below —
//! excluded from the production build, their reverse/runtime
//! indexes not retained there either (the parser still builds
//! them transiently to validate overlaps and count lossy
//! slots for the stats the server logs). Wiring one live
//! means removing its gate in the same change as its real
//! production caller; the Java runtime-id one must still
//! never be fed a Bedrock wire `block_runtime_id`. A Geyser pair is
//! a second opinion against the 1.21.50 registry, never
//! ground truth (see that crosswalk's S3 note).
//! Default-component data (2026-12-19): the Geyser slice
//! above is the id mapping only; the component defaults
//! this codec decodes against (`items.json`) were assembled
//! locally from the pinned official jar's data-generator
//! component reports (1,658 items, the exact
//! `horizon-prepare` `install_datagen_reports` transform)
//! under the gitignored `.local-bundle/horizon-resources/`
//! -- local only, never vendored. Still blocking PASS:
//! fetch-at-install's data-generator leg writes only
//! `facts.json`/`block_flags.json`/biome parameters and
//! discards the component reports, and no production caller
//! loads `items.json` into `Items::load`/`catalog` or feeds
//! real default components through `decode_components` /
//! `encode_extra_components` (the crafting caller still
//! passes component-less stacks), so the Java component
//! body remains vendored/test-only beyond the live slices
//! named at the top. Integrator owns the bundle leg + the
//! catalog caller + deleting the Route B local projection
//! it replaces.
#[path = "item_data/brewing_fuel.rs"]
pub mod brewing_fuel;
#[path = "item_data/component_values.rs"]
pub mod component_values;
#[path = "item_data/cooking_fuel.rs"]
pub mod cooking_fuel;
#[path = "item_data/custom_model_data.rs"]
pub mod custom_model_data;
#[path = "item_data/default_names.rs"]
pub(crate) mod default_names;
#[path = "item_data/ingredient_components.rs"]
pub mod ingredient_components;
use crate::items::{ItemInfo, ItemStack};
use horizon_core::nbt::{JavaString, Tag};

/// One item attribute modifier, as `ItemAttributeModifiers.Entry` holds it.
#[derive(Clone, Debug, PartialEq)]
pub struct ModifierRow {
    /// The attribute's id (`type` in the component): `minecraft:armor`.
    pub attribute: String,
    /// The modifier's id.
    pub id: String,
    pub amount: f64,
    /// `add_value`, `add_multiplied_base` or `add_multiplied_total`.
    pub operation: String,
    /// The `EquipmentSlotGroup` it applies in: `mainhand`, `armor`, `any`...
    pub slot: String,
}
impl ModifierRow {
    pub(crate) fn new(attribute: &str, id: &str, amount: f64, operation: &str, slot: &str) -> Self {
        Self {
            attribute: attribute.to_owned(),
            id: id.to_owned(),
            amount,
            operation: operation.to_owned(),
            slot: slot.to_owned(),
        }
    }
}

/// `ItemAttributeModifiers.CODEC`: the entries of an `attribute_modifiers`
/// list (`type`, `id`, `amount`, `operation`, `slot` defaulting to `any`).
/// An entry missing a field is skipped, and so is one the codec
/// would refuse whole: a `type`/`id` that is no `Identifier`
/// (or has an empty path), an `operation` outside
/// `AttributeModifier.Operation`'s three names, or a present
/// `slot` that is no `EquipmentSlotGroup` name (a non-string
/// included — only an absent `slot` defaults to `any`).
/// `type`/`id` canonicalise through `Identifier::parse`, so a
/// bare or `:path` spelling is the `minecraft:path` row an
/// attribute lookup matches, not a prefixed string it cannot.
fn modifier_rows(tag: &Tag) -> Vec<ModifierRow> {
    use horizon_client_core::nbt_value::{float, text};
    let Tag::List(entries) = tag else {
        return Vec::new();
    };
    let identifier = |e: &Tag, key: &str| {
        let parsed =
            horizon_core::identifier::Identifier::try_parse(&text(e.get(key))?)?;
        (!parsed.path().is_empty()).then(|| parsed.to_string())
    };
    entries
        .iter()
        .filter_map(|e| {
            let operation = text(e.get("operation"))?;
            if !matches!(
                operation.as_str(),
                "add_value" | "add_multiplied_base" | "add_multiplied_total"
            ) {
                return None;
            }
            let slot = match e.get("slot") {
                None => "any".to_owned(),
                Some(_) => {
                    let slot = text(e.get("slot"))?;
                    horizon_core::equipment_slot::EquipmentSlot::GROUP_NAMES
                        .contains(&slot.as_str())
                        .then_some(slot)?
                }
            };
            Some(ModifierRow {
                attribute: identifier(e, "type")?,
                id: identifier(e, "id")?,
                amount: float(e.get("amount"))?,
                operation,
                slot,
            })
        })
        .collect()
}
use std::{
    hash::{Hash, Hasher},
    sync::Arc,
};

/// Enchantment id and level, in insertion order (kept for saving and sending; stacks compare
/// them as a map, see [`same_levels`]).
pub type Levels = Vec<(Arc<str>, u32)>;

/// Whether `levels` names an id twice (say, saved as both `minecraft:sharpness` and
/// `sharpness`): the lookup reads the first entry, saving keeps the last.
fn repeats_an_id(levels: &Levels) -> bool {
    levels
        .iter()
        .enumerate()
        .any(|(i, (id, _))| levels[..i].iter().any(|(seen, _)| seen == id))
}

/// `ItemEnchantments.equals`: vanilla keeps the levels in a map, so two lists with the same
/// enchantments at the same levels are equal in any order. A list repeating an id has no single
/// map (the lookup and the saved form disagree), so it only equals the very same list.
fn same_levels(a: &Levels, b: &Levels) -> bool {
    // Length first: a repeated-id list only equals the very same
    // list, which has the same length, so a mismatch is unequal
    // either way — without the quadratic repeat scan. That scan
    // ran even against the empty default list (`StackData::is_empty`
    // via `tidy`), so every enchanted stack paid O(n^2) to learn
    // it was not empty. The identical list is likewise equal
    // (repeated ids included) in one linear pass.
    if a.len() != b.len() {
        return false;
    }
    if a == b {
        return true;
    }
    // Small lists (the vanilla shape) compare allocation-free;
    // a long crafted list sorts copies instead of paying the
    // quadratic repeat-plus-contains scans. In sorted order a
    // repeated id is adjacent, and a list repeating one is
    // unequal here because the identical-list case returned
    // above.
    if a.len() <= 32 {
        return !repeats_an_id(a)
            && !repeats_an_id(b)
            && a.iter().all(|entry| b.contains(entry));
    }
    let mut sorted_a: Vec<_> = a.iter().collect();
    let mut sorted_b: Vec<_> = b.iter().collect();
    sorted_a.sort_unstable();
    sorted_b.sort_unstable();
    let repeats = |sorted: &[&(Arc<str>, u32)]| {
        sorted.windows(2).any(|pair| pair[0].0 == pair[1].0)
    };
    !repeats(&sorted_a) && !repeats(&sorted_b) && sorted_a == sorted_b
}

/// A writable page's filtered text in a filtered list: an empty or short
/// list (or a `None` entry) has none for that page.
fn writable_filtered_at(filtered: &[Option<String>], i: usize) -> Option<&str> {
    filtered.get(i).and_then(Option::as_deref)
}
/// `Filterable` equality for writable pages: the raw pages are compared by
/// the caller, and their filtered halves page by page, so two books whose
/// pages differ only in filtered text are not equal (vanilla's record
/// `Filterable` equality), while an empty filtered list equals an all-`None`
/// one of the same length.
fn same_writable_filtered(a: &[Option<String>], b: &[Option<String>], pages: usize) -> bool {
    (0..pages).all(|i| writable_filtered_at(a, i) == writable_filtered_at(b, i))
}
/// The stored form of a decoded filtered list: empty when no page has
/// filtered text, otherwise one entry per page.
fn normalized_writable_filtered(
    mut filtered: Vec<Option<String>>,
    pages: usize,
) -> Vec<Option<String>> {
    filtered.truncate(pages);
    if filtered.iter().all(Option::is_none) {
        return Vec::new();
    }
    filtered.resize_with(pages, || None);
    filtered
}
/// A hash agreeing with [`same_levels`]: in no particular order for a list of distinct ids,
/// as the list is for one repeating an id.
fn hash_levels<H: Hasher>(levels: &Levels, state: &mut H) {
    // The sorted copy decides both halves: a repeated id is
    // adjacent in it, so the quadratic repeat scan is gone,
    // and a short list sorts in a stack buffer instead of
    // allocating a `Vec` on every hash. The bytes fed to the
    // hasher are unchanged either way: the list itself for a
    // repeated id, the sorted entries otherwise.
    if levels.len() <= 16 {
        if levels.is_empty() {
            levels.hash(state);
            return;
        }
        let mut sorted: [&(Arc<str>, u32); 16] =
            std::array::from_fn(|i| &levels[i.min(levels.len() - 1)]);
        let sorted = &mut sorted[..levels.len()];
        sorted.sort_unstable();
        if sorted.windows(2).any(|pair| pair[0].0 == pair[1].0) {
            levels.hash(state);
        } else {
            sorted.hash(state);
        }
        return;
    }
    let mut sorted: Vec<_> = levels.iter().collect();
    sorted.sort_unstable();
    if sorted.windows(2).any(|pair| pair[0].0 == pair[1].0) {
        levels.hash(state);
    } else {
        sorted.hash(state);
    }
}
pub mod trim;
pub(crate) use trim::Trim;

/// A stack's modelled and preserved components. Start with `Default` (or
/// `ItemStack::data_mut`) and use the fields and setters; component storage may
/// gain private decoded data alongside its saved form.
#[derive(Clone, Debug, Default)]
#[non_exhaustive]
pub struct StackData {
    /// An explicit zero damage component overriding a damaged prototype.
    damage_set: bool,
    /// `minecraft:enchantments`.
    pub enchantments: Levels,
    /// `minecraft:stored_enchantments` (enchanted books).
    pub stored_enchantments: Levels,
    /// `minecraft:repair_cost` (anvil prior-work penalty).
    pub(crate) repair_cost: u32,
    /// An explicit `minecraft:damage` of zero. The damage is outside
    /// `StackData`, and a non-damageable item's prototype has no such
    /// component, so its presence is part of the stack's components.
    pub explicit_zero_damage: bool,
    /// The original `minecraft:custom_name` component; plain text is derived
    /// when gameplay needs it, so styled names have one source of truth.
    pub(crate) custom_name: Option<Tag>,
    /// Full kinetic component with its typed rendering timing, decoded together.
    kinetic_weapon: Option<crate::kinetic_weapon::KineticComponent>,
    /// Saved consumable and its typed runtime value, replaced together.
    consumable: Option<Arc<ConsumableComponent>>,
    death_protection: Option<Arc<Vec<crate::items::ConsumeEffect>>>,
    /// `minecraft:potion_contents.potion`.
    pub(crate) potion: Option<Arc<str>>,
    /// The rest of `minecraft:potion_contents` (`custom_color`, `custom_effects`,
    /// `custom_name`), kept as saved.
    potion_extra: Vec<(String, Tag)>,
    /// `minecraft:trim`: (material, pattern).
    pub trim: Option<Trim>,
    /// `minecraft:container` (shulker boxes): the non-empty slots.
    pub(crate) container: Vec<(u8, ItemStack)>,
    /// `minecraft:charged_projectiles` (a loaded crossbow).
    pub(crate) charged: Vec<ItemStack>,
    /// `minecraft:fireworks`: flight duration and explosions (None: the
    /// item's default).
    pub fireworks: Option<(u8, Vec<crate::firework::FireworkExplosion>)>,
    /// `minecraft:map_id` (filled maps).
    pub(crate) map_id: Option<i32>,
    /// `minecraft:writable_book_content` pages: each page's raw text (the
    /// `Filterable<String>` half a writable book shows when editing).
    writable_pages: Vec<String>,
    /// Each writable page's filtered text (`Filterable::filtered`), one per
    /// page, or empty when no page has one. Kept apart from the raw pages so
    /// a server's filtered wording survives a round trip, as in vanilla's
    /// `WritableBookContent(List<Filterable<String>>)`.
    writable_filtered: Vec<Option<String>>,
    /// `minecraft:written_book_content`.
    pub(crate) written: Option<WrittenBook>,
    /// `minecraft:banner_patterns` (banners and shields).
    pub(crate) banner_patterns: Vec<crate::banner_layer::BannerLayer>,
    /// `minecraft:base_color` (a shield's dye).
    base_color: Option<Arc<str>>,
    /// The raid captain's banner: `minecraft:banner_patterns` with the
    /// ominous layers, its item name, rarity and hidden tooltip.
    pub(crate) ominous_banner: bool,
    /// `minecraft:ominous_bottle_amplifier` (None: the item's default, 0).
    pub(crate) ominous_amplifier: Option<u8>,
    /// `minecraft:dyed_color` (leather armour, wolf armour, ... as RGB).
    dyed_color: Option<i32>,
    /// `minecraft:firework_explosion` (a firework star).
    firework_explosion: Option<crate::firework::FireworkExplosion>,
    /// `minecraft:pot_decorations`: back, left, right, front sherds.
    pub(crate) pot_decorations: Option<Box<[Option<ItemStack>; 4]>>,
    /// `minecraft:bundle_contents`.
    pub bundle_contents: Vec<ItemStack>,
    /// `BundleContents.selectedItem`: runtime only, never saved or sent.
    pub bundle_selected: BundleSelected,
    /// `minecraft:suspicious_stew_effects`: (effect id, duration).
    pub(crate) stew_effects: Vec<(Arc<str>, i32)>,
    /// `minecraft:map_post_processing`: 0 lock, 1 scale.
    map_post_processing: Option<u8>,
    /// Components Horizon does not model (lore, custom data, item name,
    /// max stack size...), kept as their saved values in key order.
    pub(crate) other: Vec<(String, Tag)>,
    /// What the server sent for this stack, for sending it back unchanged.
    pub(crate) wire: Wire,
}
/// Field by field, except that the enchantment lists compare as maps ([`same_levels`]).
impl PartialEq for StackData {
    fn eq(&self, rhs: &Self) -> bool {
        let Self {
            damage_set,
            enchantments,
            stored_enchantments,
            repair_cost,
            explicit_zero_damage,
            custom_name,
            kinetic_weapon,
            consumable,
            death_protection,
            potion,
            potion_extra,
            trim,
            container,
            charged,
            fireworks,
            map_id,
            writable_pages,
            writable_filtered,
            written,
            banner_patterns,
            base_color,
            ominous_banner,
            ominous_amplifier,
            dyed_color,
            firework_explosion,
            pot_decorations,
            bundle_contents,
            bundle_selected,
            stew_effects,
            map_post_processing,
            other,
            wire,
        } = self;
        same_levels(enchantments, &rhs.enchantments)
            && same_levels(stored_enchantments, &rhs.stored_enchantments)
            && *damage_set == rhs.damage_set
            && *repair_cost == rhs.repair_cost
            && *explicit_zero_damage == rhs.explicit_zero_damage
            && *custom_name == rhs.custom_name
            && *kinetic_weapon == rhs.kinetic_weapon
            && *consumable == rhs.consumable
            && *death_protection == rhs.death_protection
            && *potion == rhs.potion
            && *potion_extra == rhs.potion_extra
            && *trim == rhs.trim
            && *container == rhs.container
            && *charged == rhs.charged
            && *fireworks == rhs.fireworks
            && *map_id == rhs.map_id
            && *writable_pages == rhs.writable_pages
            && same_writable_filtered(
                writable_filtered,
                &rhs.writable_filtered,
                writable_pages.len(),
            )
            && *written == rhs.written
            && *banner_patterns == rhs.banner_patterns
            && *base_color == rhs.base_color
            && *ominous_banner == rhs.ominous_banner
            && *ominous_amplifier == rhs.ominous_amplifier
            && *dyed_color == rhs.dyed_color
            && *firework_explosion == rhs.firework_explosion
            && *pot_decorations == rhs.pot_decorations
            && *bundle_contents == rhs.bundle_contents
            && *bundle_selected == rhs.bundle_selected
            && *stew_effects == rhs.stew_effects
            && *map_post_processing == rhs.map_post_processing
            && *other == rhs.other
            && *wire == rhs.wire
    }
}
impl Hash for StackData {
    fn hash<H: Hasher>(&self, state: &mut H) {
        let Self {
            damage_set,
            enchantments,
            stored_enchantments,
            repair_cost,
            explicit_zero_damage,
            custom_name,
            kinetic_weapon,
            consumable,
            death_protection: _,
            potion,
            potion_extra,
            trim,
            container,
            charged,
            fireworks,
            map_id,
            writable_pages,
            writable_filtered,
            written,
            banner_patterns,
            base_color,
            ominous_banner,
            ominous_amplifier,
            dyed_color,
            firework_explosion,
            pot_decorations,
            bundle_contents,
            bundle_selected: _,
            stew_effects,
            map_post_processing,
            other,
            wire: _,
        } = self;
        damage_set.hash(state);
        hash_levels(enchantments, state);
        hash_levels(stored_enchantments, state);
        repair_cost.hash(state);
        explicit_zero_damage.hash(state);
        custom_name.hash(state);
        kinetic_weapon
            .as_ref()
            .map(|component| component.raw())
            .hash(state);
        consumable
            .as_ref()
            .map(|component| &component.raw)
            .hash(state);
        potion.hash(state);
        potion_extra.hash(state);
        trim.hash(state);
        container.hash(state);
        charged.hash(state);
        fireworks.hash(state);
        map_id.hash(state);
        writable_pages.hash(state);
        // The filtered half, per page, so the hash agrees with the equality
        // above whatever form (empty, short, padded) the list is in.
        for i in 0..writable_pages.len() {
            writable_filtered
                .get(i)
                .and_then(Option::as_deref)
                .hash(state);
        }
        written.hash(state);
        banner_patterns.hash(state);
        base_color.hash(state);
        ominous_banner.hash(state);
        ominous_amplifier.hash(state);
        dyed_color.hash(state);
        firework_explosion.hash(state);
        pot_decorations.hash(state);
        bundle_contents.hash(state);
        stew_effects.hash(state);
        map_post_processing.hash(state);
        // Includes the saved death_protection component. The decoded cache
        // may contain floats and is only used by exact equality.
        other.hash(state);
    }
}

/// A saved consumable decoded once for use animation, countdown and completion.
#[derive(Clone, Debug, PartialEq)]
struct ConsumableComponent {
    raw: Tag,
    value: crate::items::ItemConsumable,
}
impl ConsumableComponent {
    fn new(raw: Tag) -> Option<Arc<Self>> {
        let mut value =
            crate::items::parse_consumable(&horizon_client_core::scoreboard::tag_to_json(&raw))
                .ok()?;
        value.seconds = raw
            .get("consume_seconds")
            .and_then(crate::properties::component_float)
            .unwrap_or(1.6);
        value.particles = raw
            .get("has_consume_particles")
            .and_then(component_bool)
            .unwrap_or(true);
        Some(Arc::new(Self { raw, value }))
    }
}
/// The component patch a server sent for a stack, as the creative slot packet
/// writes it, and the stack Horizon decoded from it, to tell whether anything
/// changed since. Like vanilla's `BundleContents.selectedItem` it is left out
/// when stacks are compared.
#[derive(Clone, Debug, Default)]
pub(crate) struct Wire(Option<Arc<(ItemStack, Arc<[u8]>)>>);
impl Wire {
    #[cfg(test)]
    #[allow(dead_code)]
    fn new(decoded: ItemStack, patch: Arc<[u8]>) -> Self {
        Self(Some(Arc::new((decoded, patch))))
    }
    /// The server's patch, whether or not the stack changed since.
    pub(crate) fn patch(&self) -> Option<&[u8]> {
        self.0.as_deref().map(|(_, patch)| &**patch)
    }
}
impl PartialEq for Wire {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}
/// A bundle's selected item index (-1: none). Like vanilla's
/// `BundleContents.equals` it is left out when stacks are compared.
#[derive(Clone, Copy, Debug)]
pub struct BundleSelected(pub i32);
impl Default for BundleSelected {
    fn default() -> Self {
        Self(-1)
    }
}
impl PartialEq for BundleSelected {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}
/// The components `components_tag` writes from modelled fields.
/// Kept sorted (a test pins it) so [`is_modelled`] can binary
/// search instead of scanning all 24 ids for every component
/// key a patch carries.
const MODELLED: &[&str] = &[
    "minecraft:banner_patterns",
    "minecraft:base_color",
    "minecraft:bundle_contents",
    "minecraft:charged_projectiles",
    "minecraft:consumable",
    "minecraft:container",
    "minecraft:custom_name",
    "minecraft:damage",
    "minecraft:dyed_color",
    "minecraft:enchantments",
    "minecraft:firework_explosion",
    "minecraft:fireworks",
    "minecraft:kinetic_weapon",
    "minecraft:map_id",
    "minecraft:map_post_processing",
    "minecraft:ominous_bottle_amplifier",
    "minecraft:pot_decorations",
    "minecraft:potion_contents",
    "minecraft:repair_cost",
    "minecraft:stored_enchantments",
    "minecraft:suspicious_stew_effects",
    "minecraft:trim",
    "minecraft:writable_book_content",
    "minecraft:written_book_content",
];

/// Whether `id` is one of the [`MODELLED`] components.
fn is_modelled(id: &str) -> bool {
    MODELLED.binary_search(&id).is_ok()
}
impl StackData {
    pub(crate) fn custom_name_plain(&self) -> Option<String> {
        self.custom_name.as_ref().and_then(read_text)
    }

    /// The saved kinetic component and its decoded rendering timing.
    pub(crate) fn kinetic_weapon(&self) -> Option<&crate::kinetic_weapon::KineticComponent> {
        self.kinetic_weapon.as_ref()
    }
    /// Each writable page's filtered text, one per page of
    /// [`Self::writable_pages`], or empty when no page has one.
    #[cfg(test)]
    #[allow(dead_code)]
    fn writable_filtered(&self) -> &[Option<String>] {
        &self.writable_filtered
    }
    /// Replace the writable pages with fresh, unfiltered ones: editing a
    /// book (or signing it away) sets new pages, so no filtered wording from
    /// the pages they replace survives (`ServerGamePacketListenerImpl`'s
    /// `updateBookContents`/`signBook` build new `Filterable` values).
    #[cfg(test)]
    #[allow(dead_code)]
    fn set_writable_pages(&mut self, pages: Vec<String>) {
        self.writable_pages = pages;
        self.writable_filtered = Vec::new();
    }
    /// Whether two stacks' writable pages carry the same filtered text.
    pub(crate) fn writable_filtered_matches(&self, other: &Self) -> bool {
        same_writable_filtered(
            &self.writable_filtered,
            &other.writable_filtered,
            self.writable_pages.len(),
        )
    }
    /// A preserved component's saved value. The modelled fields
    /// (`custom_name`/`kinetic_weapon`/`consumable`) answer first;
    /// a patch whose payload refused modelling is preserved raw in
    /// `other` by `decode_components` (and re-encoded from there),
    /// so the lookup falls back to that raw value instead of
    /// reading as absent — otherwise callers resolving an effective
    /// component (bundle custom-component weight, `consumable`)
    /// would inherit the item prototype over an explicit patch.
    pub fn other(&self, id: &str) -> Option<&Tag> {
        let modelled = match id {
            "minecraft:custom_name" => self.custom_name.as_ref(),
            "minecraft:kinetic_weapon" => {
                self.kinetic_weapon.as_ref().map(|k| k.raw())
            }
            "minecraft:consumable" => {
                self.consumable.as_ref().map(|c| &c.raw)
            }
            _ => None,
        };
        modelled.or_else(|| {
            self.other.iter().find(|(k, _)| k == id).map(|(_, v)| v)
        })
    }
    /// Drop both patch entries for `id` — the raw value marker
    /// decode kept for an unrepresentable payload and any
    /// `!id` removal — as a modelled field landing the
    /// component supersedes them (one patch entry per type,
    /// the rule `set_other` applies). Direct field writers
    /// call this so encode never emits the field's value
    /// beside its own removal or stale marker.
    fn supersede_component_patch(&mut self, id: &str) {
        self.other
            .retain(|(k, _)| k != id && k.strip_prefix('!') != Some(id));
    }
    /// Whether the stack's own data sets component `id`, read from the live fields: the same
    /// components `components_tag` saves, plus the transient ones it leaves out
    /// (`map_post_processing`), without encoding anything.
    pub(crate) fn sets_component(&self, id: &str) -> bool {
        if self.other.iter().any(|(key, _)| key == id) {
            return true;
        }
        match id {
            // An explicit zero is DAMAGE presence too: the Bedrock adapter
            // sets only `explicit_zero_damage` (with a `max_damage` patch)
            // on a fresh stack, and `components_tag` already saves it as
            // such, so presence checks must not read it as absent.
            "minecraft:damage" => self.damage_set || self.explicit_zero_damage,
            "minecraft:enchantments" => !self.enchantments.is_empty(),
            "minecraft:stored_enchantments" => !self.stored_enchantments.is_empty(),
            "minecraft:repair_cost" => self.repair_cost > 0,
            "minecraft:custom_name" => self.custom_name.is_some(),
            "minecraft:potion_contents" => self.potion.is_some() || !self.potion_extra.is_empty(),
            "minecraft:trim" => self.trim.is_some(),
            "minecraft:map_id" => self.map_id.is_some(),
            "minecraft:banner_patterns" => self.ominous_banner || !self.banner_patterns.is_empty(),
            "minecraft:base_color" => self.base_color.is_some(),
            "minecraft:writable_book_content" => !self.writable_pages.is_empty(),
            "minecraft:written_book_content" => self.written.is_some(),
            "minecraft:fireworks" => self.fireworks.is_some(),
            "minecraft:firework_explosion" => self.firework_explosion.is_some(),
            "minecraft:dyed_color" => self.dyed_color.is_some(),
            "minecraft:pot_decorations" => self.pot_decorations.is_some(),
            "minecraft:bundle_contents" => !self.bundle_contents.is_empty(),
            "minecraft:suspicious_stew_effects" => !self.stew_effects.is_empty(),
            "minecraft:charged_projectiles" => !self.charged.is_empty(),
            "minecraft:ominous_bottle_amplifier" => self.ominous_amplifier.is_some(),
            "minecraft:container" => !self.container.is_empty(),
            "minecraft:map_post_processing" => self.map_post_processing.is_some(),
            // An ominous banner's implied components (`components_tag`),
            // unless the patch removes one: the flag is shorthand for
            // the implied entries, so a `!id` removal is the later
            // patch entry and the component is not carried.
            "minecraft:item_name" | "minecraft:rarity" | "minecraft:tooltip_display"
                if self.ominous_banner
                    && !self
                        .other
                        .iter()
                        .any(|(key, _)| key.strip_prefix('!') == Some(id)) =>
            {
                true
            }
            _ => self.other(id).is_some(),
        }
    }
    /// `SetNameFunction.run`: retain a loot name as its original component.
    pub(crate) fn set_loot_name(&mut self, id: &str, text: &serde_json::Value) {
        let tag = horizon_client_core::scoreboard::json_to_tag(text);
        self.set_other(id, Some(tag));
    }
    /// Apply an ordered loot component patch without changing its NBT type.
    /// None removes the component. One setter for every id:
    /// `set_other` lands modelled values in their fields
    /// (banner layers the renderer reads, the written book's
    /// title/author/pages, a potion's contents, trim) and
    /// preserves unmodelled ones raw, so loot needs no
    /// second, whole-patch round-trip path beside it.
    pub(crate) fn set_loot_component(&mut self, id: &str, value: &Option<Tag>) {
        self.set_other(id, value.clone());
    }
    /// Reset the modelled field(s) carrying component `id` to
    /// absent, as a `!id` removal patch (or a `None` set) lands
    /// on them. Unmodelled ids have no field and are a no-op;
    /// their entry lives only in `other`. `damage`'s scalar
    /// sits on `ItemStack`, out of reach here, so only its
    /// presence flags clear. An ominous banner's implied
    /// name/rarity/tooltip ride the same flag as its layers,
    /// so removing `banner_patterns` clears the flag whole
    /// instead of leaving the implied entries encoding beside
    /// the removal.
    fn clear_modelled_component(&mut self, id: &str) {
        match id {
            "minecraft:banner_patterns" => {
                self.banner_patterns.clear();
                self.ominous_banner = false;
            }
            "minecraft:base_color" => self.base_color = None,
            "minecraft:bundle_contents" => {
                self.bundle_contents.clear();
                self.bundle_selected = BundleSelected::default();
            }
            "minecraft:charged_projectiles" => self.charged.clear(),
            "minecraft:consumable" => self.consumable = None,
            "minecraft:container" => self.container.clear(),
            "minecraft:custom_name" => self.custom_name = None,
            "minecraft:damage" => {
                self.damage_set = false;
                self.explicit_zero_damage = false;
            }
            "minecraft:death_protection" => self.death_protection = None,
            "minecraft:dyed_color" => self.dyed_color = None,
            "minecraft:enchantments" => self.enchantments.clear(),
            "minecraft:firework_explosion" => self.firework_explosion = None,
            "minecraft:fireworks" => self.fireworks = None,
            "minecraft:kinetic_weapon" => self.kinetic_weapon = None,
            "minecraft:map_id" => self.map_id = None,
            "minecraft:map_post_processing" => self.map_post_processing = None,
            "minecraft:ominous_bottle_amplifier" => self.ominous_amplifier = None,
            "minecraft:pot_decorations" => self.pot_decorations = None,
            "minecraft:potion_contents" => {
                self.potion = None;
                self.potion_extra.clear();
            }
            "minecraft:repair_cost" => self.repair_cost = 0,
            "minecraft:stored_enchantments" => self.stored_enchantments.clear(),
            "minecraft:suspicious_stew_effects" => self.stew_effects.clear(),
            "minecraft:trim" => self.trim = None,
            "minecraft:writable_book_content" => {
                self.writable_pages.clear();
                self.writable_filtered.clear();
            }
            "minecraft:written_book_content" => self.written = None,
            _ => {}
        }
    }
    /// Land a modelled component value in its field(s): decode
    /// the one-component patch exactly as `decode_components`
    /// reads a stored patch, then transplant only that
    /// component's field(s). Sibling components, the transient
    /// `map_post_processing`, bundle selection and nested
    /// stacks' provenance are not re-encoded or reset. A
    /// payload the fields cannot represent (explicit empty
    /// list, invalid trim) keeps decode's raw marker in
    /// `other`, with the stale field cleared, so getters,
    /// `carries_component` and encode agree on the new value
    /// instead of the old field encoding over the marker.
    /// `damage`'s scalar lives on `ItemStack`, so its raw
    /// value stays in `other` beside the presence flags, as
    /// `effective_damage` reads it there. Replacing an ominous
    /// banner's layers materialises its implied
    /// name/rarity/tooltip into `other` first (they are
    /// separate components in the patch; only the layers
    /// were replaced), unless the new layers are the ominous
    /// ones, which keep the shorthand flag.
    fn set_modelled_component(&mut self, id: &str, value: Tag) {
        let patch = Tag::compound([(id, value.clone())]);
        let (_, decoded) = decode_components(Some(&patch));
        let mut decoded =
            decoded.map_or_else(StackData::default, Arc::unwrap_or_clone);
        let marker = decoded
            .other
            .iter()
            .find(|(key, _)| key == id)
            .map(|(_, tag)| tag.clone());
        match id {
            "minecraft:banner_patterns" => {
                let layers = std::mem::take(&mut decoded.banner_patterns);
                if marker.is_none() && is_ominous_banner_layers(&layers) {
                    self.banner_patterns.clear();
                    self.ominous_banner = true;
                } else {
                    if self.ominous_banner {
                        for (key, implied) in ominous_implied_components() {
                            if self.other(key).is_none()
                                && self.other(&format!("!{key}")).is_none()
                            {
                                self.other.push((key.to_owned(), implied));
                            }
                        }
                    }
                    self.ominous_banner = false;
                    self.banner_patterns = layers;
                }
            }
            "minecraft:base_color" => self.base_color = decoded.base_color,
            "minecraft:bundle_contents" => {
                self.bundle_contents = decoded.bundle_contents;
                self.bundle_selected = BundleSelected::default();
            }
            "minecraft:charged_projectiles" => self.charged = decoded.charged,
            "minecraft:consumable" => self.consumable = decoded.consumable,
            "minecraft:container" => self.container = decoded.container,
            "minecraft:custom_name" => self.custom_name = decoded.custom_name,
            "minecraft:damage" => {
                self.damage_set = decoded.damage_set;
                self.explicit_zero_damage = decoded.explicit_zero_damage;
            }
            "minecraft:dyed_color" => self.dyed_color = decoded.dyed_color,
            "minecraft:enchantments" => {
                self.enchantments = decoded.enchantments;
            }
            "minecraft:firework_explosion" => {
                self.firework_explosion = decoded.firework_explosion;
            }
            "minecraft:fireworks" => self.fireworks = decoded.fireworks,
            "minecraft:kinetic_weapon" => {
                self.kinetic_weapon = decoded.kinetic_weapon;
            }
            "minecraft:map_id" => self.map_id = decoded.map_id,
            "minecraft:map_post_processing" => {
                self.map_post_processing = decoded.map_post_processing;
            }
            "minecraft:ominous_bottle_amplifier" => {
                self.ominous_amplifier = decoded.ominous_amplifier;
            }
            "minecraft:pot_decorations" => {
                self.pot_decorations = decoded.pot_decorations;
            }
            "minecraft:potion_contents" => {
                self.potion = decoded.potion;
                self.potion_extra = decoded.potion_extra;
            }
            "minecraft:repair_cost" => self.repair_cost = decoded.repair_cost,
            "minecraft:stored_enchantments" => {
                self.stored_enchantments = decoded.stored_enchantments;
            }
            "minecraft:suspicious_stew_effects" => {
                self.stew_effects = decoded.stew_effects;
            }
            "minecraft:trim" => self.trim = decoded.trim,
            "minecraft:writable_book_content" => {
                self.writable_pages = decoded.writable_pages;
                self.writable_filtered = decoded.writable_filtered;
            }
            "minecraft:written_book_content" => {
                self.written = decoded.written;
            }
            _ => {}
        }
        if id == "minecraft:damage" {
            self.other.push((id.to_owned(), value));
        } else if let Some(marker) = marker {
            self.other.push((id.to_owned(), marker));
        }
        self.other.sort_by(|a, b| a.0.cmp(&b.0));
    }
    /// Set (or with None remove) a preserved component.
    /// This setter deliberately remains infallible. Invalid opaque effect payloads
    /// refuse replacement without changing either the previous raw value or cache.
    /// Horizon's `PatchedDataComponentMap` holds one entry per
    /// type, latest wins: a value supersedes an earlier `!id`
    /// removal, a `!id` removal supersedes the value (modelled
    /// field and raw marker alike, so encode never emits `id`
    /// beside `!id` and `carries_component` agrees), and `None`
    /// clears the modelled field as the consumable/custom-name/
    /// kinetic setters already did. A value for a modelled id
    /// lands in its modelled field (`set_modelled_component`),
    /// superseding `!id`; only an unrepresentable payload is
    /// preserved raw, as decode preserves it.
    pub fn set_other(&mut self, id: &str, value: Option<Tag>) {
        if id == "minecraft:death_protection" {
            let replacement = match value.as_ref() {
                Some(raw) => match crate::items::parse_death_effects(
                    &horizon_client_core::scoreboard::tag_to_json(raw),
                ) {
                    Ok(effects) => Some(Arc::new(effects)),
                    Err(_) => return,
                },
                None => None,
            };
            // One patch entry per type (see kinetic_weapon below):
            // a replacement supersedes an earlier removal patch.
            if replacement.is_some() {
                self.other
                    .retain(|(k, _)| k != "!minecraft:death_protection");
            }
            self.death_protection = replacement;
        }
        if id == "minecraft:consumable" {
            let replacement = match value {
                Some(raw) => match ConsumableComponent::new(raw) {
                    Some(component) => Some(component),
                    None => return,
                },
                None => None,
            };
            self.other.retain(|(k, _)| k != id);
            if replacement.is_some() {
                self.other
                    .retain(|(k, _)| k != "!minecraft:consumable");
            }
            self.consumable = replacement;
            return;
        }
        self.other.retain(|(k, _)| k != id);
        if id == "minecraft:kinetic_weapon" {
            // Horizon's `PatchedDataComponentMap` holds one entry per
            // type: a replacement supersedes an earlier removal patch,
            // so the stale `!minecraft:kinetic_weapon` must not survive
            // beside the modelled component (latest patch wins).
            if value.is_some() {
                self.other
                    .retain(|(k, _)| k != "!minecraft:kinetic_weapon");
            }
            self.kinetic_weapon = value.map(crate::kinetic_weapon::KineticComponent::new);
            return;
        }
        // The one-entry rule for every component, modelled or
        // not (the consumable/custom-name/kinetic/death caches
        // above keep their payload validation; their removals
        // land here too): a removal patch clears the modelled
        // field and any raw marker decode kept for an
        // unrepresentable payload, instead of the encode
        // emitting both `id` and `!id` while the getters
        // disagree about which one won; a value likewise
        // supersedes an earlier removal instead of staying
        // hidden behind it (`own_max_stack_size` read the
        // stale `!minecraft:max_stack_size` first). The
        // custom-name value branch below keeps its own
        // supersede, gated on the entry actually landing
        // (modelled, or preserved raw when it is not text).
        if value.is_some() {
            if let Some(base) = id.strip_prefix('!') {
                self.clear_modelled_component(base);
                self.other.retain(|(k, _)| k != base);
            } else if id != "minecraft:custom_name" {
                self.other
                    .retain(|(k, _)| k.strip_prefix('!') != Some(id));
            }
        } else if !id.starts_with('!') {
            // `None` removes the component, modelled field
            // included; removing a removal (`!id`, None) only
            // drops that entry and keeps the value.
            self.clear_modelled_component(id);
        }
        if id == "minecraft:custom_name" {
            // A name that is not text refuses modelling but is
            // still the patch entry that landed: preserve it
            // raw (as decode does) instead of dropping it and
            // leaving any removal standing over it.
            match value {
                Some(tag) if read_text(&tag).is_some() => {
                    self.custom_name = Some(collapsed_text(tag));
                }
                Some(tag) => {
                    self.custom_name = None;
                    self.other.push((id.to_owned(), tag));
                    self.other.sort_by(|a, b| a.0.cmp(&b.0));
                }
                None => self.custom_name = None,
            }
            if self.sets_component(id) {
                self.other
                    .retain(|(k, _)| k != "!minecraft:custom_name");
            }
            return;
        }
        if is_modelled(id)
            && let Some(v) = value
        {
            self.set_modelled_component(id, v);
            return;
        }
        if let Some(v) = value {
            self.other.push((id.to_owned(), v));
            self.other.sort_by(|a, b| a.0.cmp(&b.0));
        }
    }
    /// `DebugStickState.properties().get(block)`: the property selected for
    /// `block` in `minecraft:debug_stick_state`.
    #[cfg(test)]
    #[allow(dead_code)]
    fn debug_stick_property(&self, block: &str) -> Option<String> {
        let Tag::Compound(map) = self.other("minecraft:debug_stick_state")? else {
            return None;
        };
        match map.get(&JavaString::from(block))? {
            Tag::String(property) => Some(property.to_string_lossy()),
            _ => None,
        }
    }
    /// `DebugStickState.withProperty(block, property)`.
    #[cfg(test)]
    #[allow(dead_code)]
    fn set_debug_stick_property(&mut self, block: &str, property: &str) {
        let mut map = match self.other("minecraft:debug_stick_state") {
            Some(Tag::Compound(map)) => map.clone(),
            _ => Default::default(),
        };
        map.insert(
            JavaString::from(block),
            Tag::String(JavaString::from(property)),
        );
        self.set_other("minecraft:debug_stick_state", Some(Tag::Compound(map)));
    }
}
/// `Raid.getBannerComponentPatch`: the ominous banner's pattern layers.
/// Crate-internal table; the public name below is test-support
/// only (production reaches the layers through
/// `bedrock_ominous_banner_nbt`).
pub(crate) const OMINOUS_LAYERS_TABLE: [(&str, &str); 8] = [
    ("rhombus", "cyan"),
    ("stripe_bottom", "light_gray"),
    ("stripe_center", "gray"),
    ("border", "light_gray"),
    ("stripe_middle", "black"),
    ("half_horizontal", "light_gray"),
    ("circle", "light_gray"),
    ("border", "black"),
];

/// Test-support public name for [`OMINOUS_LAYERS_TABLE`]
/// (only `src/items.rs` tests name the const directly).
#[cfg(any(test, feature = "test-support"))]
pub const OMINOUS_LAYERS: [(&str, &str); 8] = OMINOUS_LAYERS_TABLE;

/// [`OMINOUS_LAYERS_TABLE`] as Bedrock `Patterns` rows: bare pattern id +
/// Bedrock dye id (white 0 .. black 15, the `DYE_FIREWORK_COLORS`
/// order `banner_layer` owns), in application order. This module
/// owns the layer table and the dye-name conversion; callers only
/// stamp the result onto the captain's banner stack. Also the
/// held-banner fallback in `banner_layer` (ominous name / `{Type: 1}`).
pub(crate) fn bedrock_ominous_banner_patterns() -> Vec<(String, u32)> {
    OMINOUS_LAYERS_TABLE
        .iter()
        .filter_map(|(pattern, color)| {
            crate::firework::horizon_dye_id(color)
                .map(|dye| (pattern.to_string(), dye))
        })
        .collect()
}

/// The Bedrock item-NBT compound for a raid captain's ominous
/// banner: `{Patterns: [{Color, Pattern}, ...]}` over
/// `bedrock_ominous_banner_patterns`, canonicalised by the
/// `banner_layer` owner like every other Bedrock `Patterns`
/// writer. The caller serialises it as LE-NBT onto the white
/// banner stack's `nbt`.
pub fn bedrock_ominous_banner_nbt() -> Tag {
    Tag::compound([(
        "Patterns",
        crate::banner_layer::bedrock_patterns_nbt(
            &bedrock_ominous_banner_patterns(),
        ),
    )])
}

/// Bedrock LE-NBT compound for a stack's side components
/// (`minecraft:enchantments`, `minecraft:custom_name`,
/// `minecraft:banner_patterns`, `minecraft:damage`), or `None`
/// when the stack is plain. This module owns the wire shape:
/// `ench` rows are `{id: short, lvl: short}`, the name is
/// `display{Name}`, patterns are the `banner_layer` owner's
/// `Patterns` list, and damage is the `Damage` int. The caller
/// supplies only the enchant-name -> Bedrock-id resolver (the
/// registry table lives with gameplay); unresolvable enchants
/// (Java-only `sweeping_edge`, plugin-invented names) and
/// unrepresentable patterns are dropped *before* the plain-stack
/// decision, so list counts always match the rows written and an
/// all-dropped stack stays plain instead of carrying empty tags.
/// Horizon's `ItemEnchantments` is a map, so duplicate resolved ids
/// collapse to one row at the highest level, non-positive levels
/// (no vanilla enchantment) and ids outside the wire `short` range
/// (a negative resolver sentinel included: Bedrock enchant ids are
/// non-negative, protection is 0) drop instead of wrapping, and an
/// empty custom name is no name
/// (anvil rename-clear), not a blank `display{Name}`.
fn bedrock_stack_nbt_entries(
    enchants: &[(String, i32)],
    custom_name: Option<&str>,
    patterns: &[(String, u32)],
    damage: i64,
    enchant_id: impl Fn(&str) -> Option<i32>,
) -> Vec<(&'static str, Tag)> {
    let mut known: Vec<(i32, i32)> = Vec::new();
    for (name, level) in enchants {
        if *level <= 0 {
            continue;
        }
        let Some(id) = enchant_id(name)
            .filter(|id| (0..=i32::from(i16::MAX)).contains(id))
        else {
            continue;
        };
        match known.iter_mut().find(|(seen, _)| *seen == id) {
            Some((_, kept)) => *kept = (*kept).max(*level),
            None => known.push((id, *level)),
        }
    }
    let custom_name = custom_name.filter(|name| !name.is_empty());
    let patterns_nbt = crate::banner_layer::bedrock_patterns_nbt(patterns);
    let has_patterns = patterns_nbt
        .as_list()
        .map_or(false, |rows| !rows.is_empty());
    if known.is_empty() && custom_name.is_none() && !has_patterns && damage <= 0 {
        return Vec::new();
    }
    // LE NBT string length is u16: cap a longer name at the
    // count's range, on a char boundary, instead of truncating
    // the count while every byte is still written (desync).
    fn cap_u16(name: &str) -> &str {
        let mut end = name.len().min(u16::MAX as usize);
        while end > 0 && !name.is_char_boundary(end) {
            end -= 1;
        }
        &name[..end]
    }
    let mut entries: Vec<(&'static str, Tag)> = Vec::new();
    if !known.is_empty() {
        entries.push((
            "ench",
            Tag::List(
                known
                    .into_iter()
                    .map(|(id, level)| {
                        Tag::compound([
                            ("id", Tag::Short(id as i16)),
                            (
                                "lvl",
                                Tag::Short(level.clamp(0, i16::MAX as i32) as i16),
                            ),
                        ])
                    })
                    .collect(),
            ),
        ));
    }
    if let Some(name) = custom_name {
        entries.push((
            "display",
            Tag::compound([("Name", Tag::String(cap_u16(name).into()))]),
        ));
    }
    if has_patterns {
        entries.push(("Patterns", patterns_nbt));
    }
    if damage > 0 {
        entries.push((
            "Damage",
            Tag::Int(damage.min(i32::MAX as i64) as i32),
        ));
    }
    entries
}

fn bedrock_nbt_root_bytes(entries: &[(&str, Tag)]) -> Option<Vec<u8>> {
    use horizon_core::nbt::{Compound, Limits, NamedTag};
    let map: Compound = entries
        .iter()
        .map(|(key, tag)| ((*key).into(), tag.clone()))
        .collect();
    horizon_core::nbt::write_bedrock_named(
        &NamedTag {
            name: "".into(),
            tag: Tag::Compound(map),
        },
        Limits {
            max_bytes: usize::MAX,
            max_nodes: usize::MAX,
            max_depth: 512,
        },
    )
    .ok()
}

/// Test-support only: production stamps through
/// `bedrock_stack_nbt_merged`; only `src/server.rs` tests
/// name this no-existing-compound form.
#[cfg(any(test, feature = "test-support"))]
pub fn bedrock_stack_nbt_bytes(
    enchants: &[(String, i32)],
    custom_name: Option<&str>,
    patterns: &[(String, u32)],
    damage: i64,
    enchant_id: impl Fn(&str) -> Option<i32>,
) -> Option<Vec<u8>> {
    let entries =
        bedrock_stack_nbt_entries(enchants, custom_name, patterns, damage, enchant_id);
    if entries.is_empty() {
        return None;
    }
    bedrock_nbt_root_bytes(&entries)
}

/// Span of one LE-NBT entry: `(tag, name_start, name_end,
/// entry_start, entry_end)`. Names are raw bytes, never
/// decoded: unknown/non-UTF-8 entries must survive.
type LeEntrySpan = (u8, usize, usize, usize, usize);

fn le_name_end(bytes: &[u8], pos: usize) -> Option<(usize, usize)> {
    let len = u16::from_le_bytes(bytes.get(pos..pos + 2)?.try_into().ok()?) as usize;
    let start = pos + 2;
    let end = start.checked_add(len)?;
    bytes.get(start..end)?;
    Some((start, end))
}

fn le_payload_end(bytes: &[u8], mut pos: usize, tag: u8, depth: u32) -> Option<usize> {
    if depth > horizon_core::nbt::BEDROCK_LE_MAX_DEPTH {
        return None;
    }
    let take = |pos: &mut usize, len: usize| -> Option<()> {
        *pos = pos.checked_add(len)?;
        bytes.get(..*pos)?;
        Some(())
    };
    match tag {
        1 => take(&mut pos, 1)?,
        2 => take(&mut pos, 2)?,
        3 | 5 => take(&mut pos, 4)?,
        4 | 6 => take(&mut pos, 8)?,
        7 | 11 | 12 => {
            let len = i32::from_le_bytes(bytes.get(pos..pos + 4)?.try_into().ok()?);
            let each = match tag { 7 => 1usize, 11 => 4, _ => 8 };
            take(&mut pos, 4)?;
            take(&mut pos, usize::try_from(len).ok()?.checked_mul(each)?)?;
        }
        8 => pos = le_name_end(bytes, pos)?.1,
        9 => {
            let element = *bytes.get(pos)?;
            let len = i32::from_le_bytes(bytes.get(pos + 1..pos + 5)?.try_into().ok()?);
            if len < 0 || element > 12 || (len > 0 && element == 0) {
                return None;
            }
            pos += 5;
            for _ in 0..len {
                pos = le_payload_end(bytes, pos, element, depth + 1)?;
            }
        }
        10 => {
            for (_, _, _, _, end) in le_entries(bytes, pos, depth + 1)? {
                pos = end;
            }
            take(&mut pos, 1)?; // End tag
        }
        _ => return None,
    }
    Some(pos)
}

/// Entries of the compound whose payload starts at `pos`
/// (just past its tag+name), in stored order.
fn le_entries(bytes: &[u8], mut pos: usize, depth: u32) -> Option<Vec<LeEntrySpan>> {
    let mut entries = Vec::new();
    loop {
        let tag = *bytes.get(pos)?;
        if tag == 0 {
            return Some(entries);
        }
        if tag > 12 {
            return None;
        }
        let (name_start, name_end) = le_name_end(bytes, pos + 1)?;
        let end = le_payload_end(bytes, name_end, tag, depth)?;
        entries.push((tag, name_start, name_end, pos, end));
        pos = end;
    }
}

/// The stack's `display` entry with `Name` set to the named
/// entry `name` (`Some`, the stamp) or removed (`None`, the
/// unstamp), spliced span-wise so `Lore` and every other
/// display entry ride along byte-for-byte and in order —
/// including when another entry in the root (or in
/// `display` itself) is non-UTF-8, which the tree reader
/// refuses and which therefore used to drop `Lore` on a
/// rename stamp and flatten the whole compound to `None`
/// on unstamp. Duplicate `display`/`Name` entries read as
/// Horizon's compound map keeps them (last `display` wins,
/// its first `Name` position is kept, later duplicates
/// drop). Outer `None` = no compound `display` to splice
/// (absent, non-compound, or — for removal — no `Name`:
/// leave the root untouched); inner `None` = removal
/// emptied `display`, drop it whole. Removal still
/// splices when an earlier duplicate `display` hides
/// behind a last one with no `Name` (or a non-compound
/// last one): returning the last entry for the merge to
/// place drops the duplicates, so a stale `Name` in an
/// earlier `display` cannot survive the unstamp /
/// rename-clear and render again.
fn bedrock_display_with_name(
    root: &[u8],
    name: Option<&[u8]>,
) -> Option<Option<Vec<u8>>> {
    if root.first() != Some(&10) {
        return None;
    }
    let (_, payload) = le_name_end(root, 1)?;
    let entries = le_entries(root, payload, 1)?;
    let displays = entries
        .iter()
        .filter(|(_, start, end, _, _)| &root[*start..*end] == b"display")
        .count();
    let display = entries
        .into_iter()
        .rev()
        .find(|(_, start, end, _, _)| &root[*start..*end] == b"display")?;
    if display.0 != 10 {
        // A non-compound last `display` is not the stamp's
        // shape: leave a lone one untouched, but on removal
        // hand it back when duplicates precede it so the
        // merge drops an earlier compound's stale `Name`.
        return (name.is_none() && displays > 1)
            .then(|| Some(root[display.3..display.4].to_vec()));
    }
    let (_, inner) = le_name_end(root, display.3 + 1)?;
    let mut out = root[display.3..inner].to_vec();
    let mut kept = 0usize;
    let mut placed = false;
    for (_, start, end, entry_start, entry_end) in le_entries(root, inner, 2)? {
        if &root[start..end] == b"Name" {
            if !placed {
                if let Some(name) = name {
                    out.extend_from_slice(name);
                    kept += 1;
                }
                placed = true;
            }
        } else {
            out.extend_from_slice(&root[entry_start..entry_end]);
            kept += 1;
        }
    }
    if name.is_none() && !placed && displays <= 1 {
        return None;
    }
    if let Some(name) = name.filter(|_| !placed) {
        out.extend_from_slice(name);
        kept += 1;
    }
    if kept == 0 {
        return Some(None);
    }
    out.push(0);
    Some(Some(out))
}

/// A valid root compound with `display.Name` removed (the
/// `display` compound itself only when that empties it, so
/// `Lore` survives), or the compound verbatim when it has no
/// compound `display` carrying a `Name`. `None` when removal
/// empties the root. Shared by the explicit rename-clear
/// stamp and the side-entry unstamp, which both own exactly
/// this one display key.
fn bedrock_nbt_without_display_name(root: &[u8]) -> Option<Vec<u8>> {
    let Some(entry) = bedrock_display_with_name(root, None) else {
        return Some(root.to_vec());
    };
    horizon_core::nbt::bedrock_le_compound_merge_entry(
        Some(root),
        "display",
        entry.as_deref(),
    )
    .ok()?
}

/// `bedrock_stack_nbt_bytes` merged over a stack's existing
/// Bedrock LE-NBT instead of replacing it: each side entry
/// (`ench`/`display`/`Patterns`/`Damage`) present in the side
/// data replaces its namesake, a `display` merge keeps the
/// existing compound's other keys (`Lore`), and every other
/// existing entry (`Trim`, catalog compounds, unknown or
/// non-UTF-8 entries) rides along byte-for-byte and in order
/// via the horizon-core span owner. A side entry absent from
/// the side data leaves its namesake untouched, so catalog
/// NBT (an enchanted book's `ench`) survives a rename stamp
/// and a plain side-data stamp returns the existing compound
/// verbatim. Two explicit clears are not absence: an empty
/// custom name (`Some("")`, the anvil rename-clear) removes
/// the existing `display.Name` (keeping `Lore`), even when
/// it is the only side data, instead of leaving the cleared
/// name rendering from the merged-over compound; and
/// `Damage` is gameplay state the caller's side table
/// always owns (no catalog form carries it independently),
/// so an active stamp (any side entry present) with damage
/// at or below zero removes a stale `Damage` instead of
/// leaving the client showing a durability bar on a stack
/// mending/repair returned to full — the inventory unstamp
/// only fires when enchants are gone too, so an enchanted
/// stack never lost it.
/// Malformed existing NBT is never emitted: the
/// side entries alone are written (or `None` when there are
/// none), so a stamp/wrapper packet stays readable while the
/// stack itself is not flattened. This is the whole stamp
/// shape; callers supply only the held stack's bytes, its
/// side data and the enchant-id resolver.
pub fn bedrock_stack_nbt_merged(
    existing: Option<&[u8]>,
    enchants: &[(String, i32)],
    custom_name: Option<&str>,
    patterns: &[(String, u32)],
    damage: i64,
    enchant_id: impl Fn(&str) -> Option<i32>,
) -> Option<Vec<u8>> {
    let entries =
        bedrock_stack_nbt_entries(enchants, custom_name, patterns, damage, enchant_id);
    let existing = existing.filter(|bytes| !bytes.is_empty());
    let valid = existing.filter(|bytes| {
        horizon_core::nbt::bedrock_le_compound_end(bytes, 0)
            .is_ok_and(|end| end == bytes.len())
    });
    let Some(existing) = valid else {
        // No (or malformed) existing compound: side entries only.
        if entries.is_empty() {
            return None;
        }
        return bedrock_nbt_root_bytes(&entries);
    };
    if entries.is_empty() {
        if custom_name == Some("") {
            // Explicit rename-clear with no other side data:
            // drop `display.Name`, keep everything else.
            return bedrock_nbt_without_display_name(existing).filter(|bytes| {
                horizon_core::nbt::bedrock_le_compound_has_entries(bytes)
            });
        }
        return horizon_core::nbt::bedrock_le_compound_has_entries(existing)
            .then(|| existing.to_vec());
    }
    // A display merge replaces only `Name`, keeping `Lore`
    // and any other display keys the stack already carries,
    // spliced span-wise (`bedrock_display_with_name`) so a
    // non-UTF-8 entry elsewhere cannot drop them.
    let display_override = entries
        .iter()
        .find(|(key, _)| *key == "display")
        .and_then(|(_, display)| display.get("Name"))
        .and_then(|name| {
            let root = bedrock_nbt_root_bytes(&[("Name", name.clone())])?;
            bedrock_display_with_name(existing, Some(&root[3..root.len() - 1]))
        })
        .flatten();
    let mut current = Some(existing.to_vec());
    for (key, tag) in &entries {
        // The named entry is the sole-entry root minus its
        // 3-byte header and End byte.
        let root = bedrock_nbt_root_bytes(&[(key, tag.clone())])?;
        let entry = match display_override.as_deref() {
            Some(entry) if *key == "display" => entry,
            _ => &root[3..root.len() - 1],
        };
        current = horizon_core::nbt::bedrock_le_compound_merge_entry(
            current.as_deref(),
            key,
            Some(entry),
        )
        .ok()?;
    }
    if damage <= 0 {
        // Active stamp, no damage: drop the stale `Damage`
        // the previous stamp wrote (see the doc above).
        // Entries are non-empty here, so the compound keeps
        // at least the just-stamped entry.
        current = horizon_core::nbt::bedrock_le_compound_merge_entry(
            current.as_deref(),
            "Damage",
            None,
        )
        .ok()?;
    }
    if custom_name == Some("") {
        // Explicit rename-clear beside other side data: the
        // absent `display` entry above must not leave the
        // cleared `Name` merged over (keeping `Lore`).
        current = bedrock_nbt_without_display_name(current.as_deref()?);
    }
    current
}

/// Inverse of the [`bedrock_stack_nbt_merged`] stamp: the
/// existing Bedrock LE-NBT with exactly the side entries the
/// stamp owns removed — `ench`, `Patterns`, `Damage`, and
/// `display.Name` (the `display` compound itself only when
/// removing `Name` empties it, so `Lore` survives) — while
/// every other entry (`Trim`, catalog compounds, unknown or
/// non-UTF-8 entries) rides along byte-for-byte and in
/// order via the horizon-core span owner. `None` when
/// nothing but side entries (or nothing well-formed) was
/// there: the caller clears the stack's NBT outright.
/// Callers must only unstamp bytes they provably stamped
/// (provenance is theirs); this module owns which keys the
/// stamp wrote, so clearing a stale stamp can never take
/// a merged-over `Trim`/catalog entry with it.
pub fn bedrock_stack_nbt_without_side_entries(
    existing: Option<&[u8]>,
) -> Option<Vec<u8>> {
    let existing = existing.filter(|bytes| !bytes.is_empty())?;
    if !horizon_core::nbt::bedrock_le_compound_end(existing, 0)
        .is_ok_and(|end| end == existing.len())
    {
        return None;
    }
    let mut current = Some(existing.to_vec());
    for key in ["ench", "Patterns", "Damage"] {
        current = horizon_core::nbt::bedrock_le_compound_merge_entry(
            current.as_deref(),
            key,
            None,
        )
        .ok()?;
        current.as_ref()?;
    }
    // `display` is shared with `Lore`: remove only `Name`
    // (the shared helper; a non-compound `display` is not
    // the stamp's shape and is untouched).
    current = bedrock_nbt_without_display_name(current.as_deref()?);
    current.filter(|bytes| {
        horizon_core::nbt::bedrock_le_compound_has_entries(bytes)
    })
}


/// A **Java** block-state runtime id in the pinned Geyser
/// table's numbering (Java registry order; `minecraft:stone`
/// = 1, the air state = 0). This is a different id space
/// from a Bedrock wire/palette `block_runtime_id`, which is
/// also a bare `i32` on the wire stack: the newtype is what
/// stops a received stack's Bedrock id reaching
/// `GeyserItemTable::java_item_for_java_block_runtime_id`
/// (test-only today; see the module docs)
/// by accident and naming the wrong Java item. Construct
/// one only from an id already known to be in this Java
/// numbering; wrapping a Bedrock id is a deliberate,
/// greppable act, never an implicit conversion (there is
/// deliberately no `From<i32>`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct JavaBlockRuntimeId(i32);

impl JavaBlockRuntimeId {
    /// Wrap an id from the Java block-state registry
    /// numbering the pinned Geyser table uses. Never wrap a
    /// Bedrock wire/palette `block_runtime_id`.
    pub const fn from_java_block_state_registry(id: i32) -> Self {
        Self(id)
    }

    /// The raw Java runtime id, for logging/comparison
    /// against other Java-numbered data.
    pub const fn get(self) -> i32 {
        self.0
    }
}

/// One fetched GeyserMC `items.json` entry: the Bedrock item a
/// Java item maps to, in Geyser's own shape. `bedrock_data` is
/// the legacy aux/data value (absent in the file means 0);
/// `java_block_runtime_ids` is the inclusive
/// `firstBlockRuntimeId..=lastBlockRuntimeId` range Geyser ships
/// for block items (`is_block`), `None` for plain items. Those
/// ids are Java block-state runtime ids (see the module docs),
/// never Bedrock wire/palette runtime ids.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GeyserItemEntry {
    pub bedrock_identifier: Box<str>,
    pub bedrock_data: i32,
    pub java_block_runtime_ids:
        Option<(JavaBlockRuntimeId, JavaBlockRuntimeId)>,
    pub is_entity_placer: bool,
}

/// Census of a parsed Geyser item table, so the caller can
/// log/audit the fetched file instead of trusting it: how many
/// entries map onto themselves, how many rename, how many carry
/// a non-zero `bedrock_data`, and how many Bedrock id+data slots
/// several Java items merge onto (the test-only reverse
/// lookup refuses those rather than picking one).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct GeyserItemStats {
    pub entries: usize,
    pub identity: usize,
    pub renamed: usize,
    pub with_data: usize,
    pub blocks: usize,
    pub entity_placers: usize,
    pub lossy_reverse_slots: usize,
}

/// Why a fetched Geyser item table was refused. Every variant
/// names the entry instead of silently dropping a row: a dropped
/// item would send through a table nobody audited.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GeyserItemError {
    /// Not the pinned JSON shape (object of entry objects), or
    /// an empty table (a truncated fetch, not a real mapping).
    Json(Box<str>),
    /// One entry is malformed (unknown key, foreign-namespace
    /// or invalid identifier, bad `bedrock_data`, or a block
    /// runtime-id range that does not match `is_block`).
    Entry { java: Box<str>, reason: Box<str> },
}

impl std::fmt::Display for GeyserItemError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Json(e) => write!(f, "geyser items mapping: {e}"),
            Self::Entry { java, reason } => {
                write!(f, "geyser items mapping entry {java}: {reason}")
            }
        }
    }
}

impl std::error::Error for GeyserItemError {}

/// The fetched GeyserMC Java -> Bedrock item table
/// (`items.json`, MIT, fetch-at-install; see the module docs).
/// Keys and identifiers are canonical `minecraft:` ids. This
/// type owns no shipped rows: it exists only over data the
/// caller fetched, so nothing Mojang-owned is vendored here.
/// The reverse lookups (`java_for_bedrock`,
/// `java_candidates_for_bedrock`,
/// `java_item_for_java_block_runtime_id`) have no production
/// caller and are `#[cfg(test)]`-demoted, so production code
/// cannot call one by accident — in particular it cannot feed
/// a Bedrock wire `block_runtime_id` to the Java runtime-id
/// lookup, whose ranges are Java block-state ids:
///
/// ```compile_fail
/// use horizon_items::item_data::GeyserItemTable;
/// let table = GeyserItemTable::default();
/// table.java_for_bedrock("minecraft:stone", 0);
/// ```
#[derive(Clone, Debug, Default)]
pub struct GeyserItemTable {
    by_java: std::collections::BTreeMap<Box<str>, GeyserItemEntry>,
    /// Bedrock identifier -> `bedrock_data` -> Java ids, nested
    /// so a lookup borrows both keys instead of allocating a
    /// tuple key per stack. Test-only with the demoted reverse
    /// lookups it backs: production builds it transiently for
    /// the lossy-slot stat and drops it instead of retaining a
    /// second copy of every id for a lookup nobody calls.
    #[cfg(test)]
    by_bedrock: std::collections::BTreeMap<
        Box<str>,
        std::collections::BTreeMap<i32, Vec<Box<str>>>,
    >,
    /// `(first, last, java)` Java block-state runtime-id
    /// ranges, sorted by `first` and non-overlapping (the
    /// parser refuses both), for the demoted test-only
    /// `java_item_for_java_block_runtime_id`'s binary search.
    /// Production validates the ranges and drops the index.
    #[cfg(test)]
    by_java_block_runtime:
        Vec<(JavaBlockRuntimeId, JavaBlockRuntimeId, Box<str>)>,
}

/// Canonical `minecraft:` form of a bare or `minecraft:` id;
/// `None` for a foreign namespace, the empty-namespace
/// `:path` spelling (neither bare nor `minecraft:`), or a
/// non-`Identifier` spelling (a foreign id is not a vanilla
/// pair member, as in the horizon_adapter crosswalk's
/// `vanilla_short`).
fn geyser_vanilla_id(id: &str) -> Option<Box<str>> {
    if id.starts_with(':') {
        return None;
    }
    let parsed = horizon_core::identifier::Identifier::try_parse(id)?;
    (parsed.namespace() == "minecraft" && !parsed.path().is_empty())
        .then(|| parsed.to_string().into_boxed_str())
}

/// A lookup key in canonical form: borrowed when the caller
/// already holds the canonical `minecraft:` spelling (the
/// production registry's form, so the per-stack lookup
/// allocates nothing), owned only for a bare id that needs
/// the prefix. `None` exactly where `geyser_vanilla_id`
/// refuses.
enum GeyserLookupKey<'a> {
    Borrowed(&'a str),
    Owned(Box<str>),
}

impl std::ops::Deref for GeyserLookupKey<'_> {
    type Target = str;

    fn deref(&self) -> &str {
        match self {
            Self::Borrowed(id) => id,
            Self::Owned(id) => id,
        }
    }
}

fn geyser_lookup_key(id: &str) -> Option<GeyserLookupKey<'_>> {
    if let Some(path) = id.strip_prefix("minecraft:") {
        // `minecraft:` plus an empty/invalid path is refused
        // by `geyser_vanilla_id` too, so refuse it here
        // instead of falling through to the allocating parse.
        return (!path.is_empty()
            && horizon_core::identifier::Identifier::is_valid_path(path))
        .then_some(GeyserLookupKey::Borrowed(id));
    }
    geyser_vanilla_id(id).map(GeyserLookupKey::Owned)
}

/// One JSON object as its raw key/value pairs, in file order.
/// `serde_json::Map` collapses a repeated key last-wins, which
/// would silently drop a fetched row; collecting pairs keeps
/// duplicates visible for the parser to refuse by name. The
/// outer table collects `RawValue`s so a non-object entry can
/// still be refused naming its Java id, and each entry then
/// collects `Value`s the same way.
struct GeyserJsonObject<T>(Vec<(String, T)>);

impl<'de, T> serde::Deserialize<'de> for GeyserJsonObject<T>
where
    T: serde::Deserialize<'de>,
{
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        struct PairsVisitor<T>(std::marker::PhantomData<T>);

        impl<'de, T> serde::de::Visitor<'de> for PairsVisitor<T>
        where
            T: serde::Deserialize<'de>,
        {
            type Value = GeyserJsonObject<T>;

            fn expecting(
                &self,
                f: &mut std::fmt::Formatter<'_>,
            ) -> std::fmt::Result {
                f.write_str("a JSON object")
            }

            fn visit_map<A>(
                self,
                mut map: A,
            ) -> Result<Self::Value, A::Error>
            where
                A: serde::de::MapAccess<'de>,
            {
                let mut pairs =
                    Vec::with_capacity(map.size_hint().unwrap_or(0));
                while let Some(pair) = map.next_entry()? {
                    pairs.push(pair);
                }
                Ok(GeyserJsonObject(pairs))
            }
        }

        deserializer
            .deserialize_map(PairsVisitor(std::marker::PhantomData))
    }
}

impl GeyserItemTable {
    /// Parse a fetched GeyserMC `items.json`: an object keyed by
    /// Java item id, each entry `{bedrock_identifier,
    /// bedrock_data?, is_block?, firstBlockRuntimeId?,
    /// lastBlockRuntimeId?, is_entity_placer?}` (Geyser's own
    /// shape, as the bundle fetch drops it). Strict like the
    /// block-mapping parser: duplicate JSON keys (outer or
    /// per-entry, including a bare id repeated in its
    /// `minecraft:` form), unknown keys, foreign-namespace or
    /// empty-namespace (`:path`) ids, a negative/non-integer
    /// `bedrock_data`, and a Java block-state runtime range
    /// that is missing for a block, present for a non-block,
    /// negative, inverted, claiming runtime id 0 (the Java
    /// air state, which the pinned table gives no range) or
    /// overlapping another block item's range all name their
    /// entry.
    pub fn from_geyser_items_json(
        json: &str,
    ) -> Result<(Self, GeyserItemStats), GeyserItemError> {
        let GeyserJsonObject(entries) = serde_json::from_str::<
            GeyserJsonObject<Box<serde_json::value::RawValue>>,
        >(json)
        .map_err(|e| {
            GeyserItemError::Json(e.to_string().into_boxed_str())
        })?;
        if entries.is_empty() {
            return Err(GeyserItemError::Json(
                "empty table (truncated fetch?)".into(),
            ));
        }
        let mut table = Self::default();
        let mut stats = GeyserItemStats {
            entries: entries.len(),
            ..GeyserItemStats::default()
        };
        let mut seen_java_raw = std::collections::BTreeSet::new();
        let mut runtime_ranges: Vec<(
            JavaBlockRuntimeId,
            JavaBlockRuntimeId,
            Box<str>,
        )> = Vec::new();
        // Reverse index, built for the lossy-slot stat (and,
        // under test, retained for the demoted reverse
        // lookups); production drops it with this scope.
        let mut by_bedrock: std::collections::BTreeMap<
            Box<str>,
            std::collections::BTreeMap<i32, Vec<Box<str>>>,
        > = std::collections::BTreeMap::new();
        for (java_raw, entry) in entries {
            let refuse = |reason: String| GeyserItemError::Entry {
                java: java_raw.as_str().into(),
                reason: reason.into_boxed_str(),
            };
            if !seen_java_raw.insert(java_raw.clone()) {
                return Err(refuse(
                    "duplicate java id in fetched table".into(),
                ));
            }
            let java = geyser_vanilla_id(&java_raw).ok_or_else(|| {
                refuse(format!(
                    "java id {java_raw} is not a bare or minecraft: name"
                ))
            })?;
            let GeyserJsonObject(entry) = serde_json::from_str::<
                GeyserJsonObject<serde_json::Value>,
            >(entry.get())
            .map_err(|_| refuse("entry is not an object".into()))?;
            let mut bedrock_identifier = None;
            let mut bedrock_data = 0i32;
            let mut is_block = false;
            let mut first_runtime = None;
            let mut last_runtime = None;
            let mut is_entity_placer = false;
            let mut seen_keys = std::collections::BTreeSet::new();
            for (key, value) in entry {
                if !seen_keys.insert(key.clone()) {
                    return Err(refuse(format!(
                        "duplicate key {key} in entry"
                    )));
                }
                match key.as_str() {
                    "bedrock_identifier" => {
                        let id = value.as_str().ok_or_else(|| {
                            refuse(format!(
                                "bedrock_identifier {value} is not a string"
                            ))
                        })?;
                        bedrock_identifier =
                            Some(geyser_vanilla_id(id).ok_or_else(
                                || {
                                    refuse(format!(
                                        "bedrock_identifier {id} is not a bare or minecraft: name"
                                    ))
                                },
                            )?);
                    }
                    "bedrock_data" => {
                        let data = value
                            .as_i64()
                            .and_then(|n| i32::try_from(n).ok())
                            .filter(|n| *n >= 0)
                            .ok_or_else(|| {
                                refuse(format!(
                                    "bedrock_data {value} is not a non-negative integer"
                                ))
                            })?;
                        bedrock_data = data;
                    }
                    "is_block" | "is_entity_placer" => {
                        let flag = value.as_bool().ok_or_else(|| {
                            refuse(format!("{key} {value} is not a bool"))
                        })?;
                        if key == "is_block" {
                            is_block = flag;
                        } else {
                            is_entity_placer = flag;
                        }
                    }
                    "firstBlockRuntimeId" | "lastBlockRuntimeId" => {
                        let runtime = value
                            .as_i64()
                            .and_then(|n| i32::try_from(n).ok())
                            .filter(|n| *n >= 0)
                            .ok_or_else(|| {
                                refuse(format!(
                                    "{key} {value} is not a non-negative integer"
                                ))
                            })?;
                        if key == "firstBlockRuntimeId" {
                            first_runtime = Some(runtime);
                        } else {
                            last_runtime = Some(runtime);
                        }
                    }
                    other => {
                        return Err(refuse(format!("unknown key {other}")));
                    }
                }
            }
            let bedrock_identifier = bedrock_identifier.ok_or_else(|| {
                refuse("missing bedrock_identifier".into())
            })?;
            let java_block_runtime_ids = match (is_block, first_runtime, last_runtime)
            {
                // Java runtime id 0 is the air block state;
                // the pinned table gives `minecraft:air` no
                // `is_block`/range, so a range claiming 0 is
                // not the pinned shape and would make the
                // Java runtime reverse lookup name a block
                // item for air.
                (true, Some(0), Some(_)) => {
                    return Err(refuse(
                        "block runtime range claims runtime id 0 (Java air state; pinned air entry has no range)"
                            .into(),
                    ));
                }
                (true, Some(first), Some(last)) if first <= last => {
                    Some((
                        JavaBlockRuntimeId(first),
                        JavaBlockRuntimeId(last),
                    ))
                }
                (true, Some(first), Some(last)) => {
                    return Err(refuse(format!(
                        "block runtime range {first}..={last} is inverted"
                    )));
                }
                (true, _, _) => {
                    return Err(refuse(
                        "is_block without both block runtime ids".into(),
                    ));
                }
                (false, None, None) => None,
                (false, _, _) => {
                    return Err(refuse(
                        "block runtime ids without is_block".into(),
                    ));
                }
            };
            if bedrock_identifier == java {
                stats.identity += 1;
            } else {
                stats.renamed += 1;
            }
            if bedrock_data != 0 {
                stats.with_data += 1;
            }
            if let Some((first, last)) = java_block_runtime_ids {
                stats.blocks += 1;
                runtime_ranges.push((first, last, java.clone()));
            }
            if is_entity_placer {
                stats.entity_placers += 1;
            }
            by_bedrock
                .entry(bedrock_identifier.clone())
                .or_default()
                .entry(bedrock_data)
                .or_default()
                .push(java.clone());
            if table
                .by_java
                .insert(
                    java,
                    GeyserItemEntry {
                        bedrock_identifier,
                        bedrock_data,
                        java_block_runtime_ids,
                        is_entity_placer,
                    },
                )
                .is_some()
            {
                return Err(refuse(
                    "duplicate java id after canonicalisation".into(),
                ));
            }
        }
        // One Java block-state runtime id belongs to exactly
        // one Java block item in Geyser's table (the pinned file's
        // ranges partition a subset of the runtime space);
        // overlapping ranges would make any runtime-id reverse
        // lookup ambiguous, so name the second claimant.
        runtime_ranges.sort_unstable();
        for pair in runtime_ranges.windows(2) {
            if pair[1].0 <= pair[0].1 {
                return Err(GeyserItemError::Entry {
                    java: pair[1].2.clone(),
                    reason: format!(
                        "block runtime range overlaps {}",
                        pair[0].2
                    )
                    .into_boxed_str(),
                });
            }
        }
        // The validated ranges are the demoted runtime reverse
        // lookup's index under test; production keeps only the
        // validation above and drops both indexes (below).
        // `java_candidates_for_bedrock` promises id order;
        // guarantee it here instead of depending on the JSON
        // map's iteration order or on bare-vs-prefixed spelling.
        // Test-only like the lookup: the production lossy-slot
        // count below does not care about candidate order.
        #[cfg(test)]
        for by_data in by_bedrock.values_mut() {
            for java_ids in by_data.values_mut() {
                java_ids.sort_unstable();
            }
        }
        stats.lossy_reverse_slots = by_bedrock
            .values()
            .flat_map(|by_data| by_data.values())
            .filter(|java_ids| java_ids.len() > 1)
            .count();
        #[cfg(test)]
        {
            table.by_bedrock = by_bedrock;
            table.by_java_block_runtime = runtime_ranges;
        }
        Ok((table, stats))
    }

    /// How many Java items the fetched table maps.
    pub fn len(&self) -> usize {
        self.by_java.len()
    }

    pub fn is_empty(&self) -> bool {
        self.by_java.is_empty()
    }

    /// The Bedrock entry for a Java item id (bare or
    /// `minecraft:`); `None` when the fetched table does not map
    /// it — never a passthrough guess.
    pub fn bedrock_for_java(&self, java: &str) -> Option<&GeyserItemEntry> {
        self.by_java.get(&*geyser_lookup_key(java)?)
    }

    /// Every Java item the table maps onto one Bedrock
    /// identifier + data value, in id order; empty when the slot
    /// is unmapped. More than one is a lossy merge (e.g. the
    /// filled-map family), which callers must not collapse.
    /// Test-only demotion (no production caller; see the
    /// struct docs): re-widening is a deliberate change made
    /// with its first real caller.
    #[cfg(test)]
    pub fn java_candidates_for_bedrock(
        &self,
        bedrock: &str,
        bedrock_data: i32,
    ) -> &[Box<str>] {
        let Some(bedrock) = geyser_lookup_key(bedrock) else {
            return &[];
        };
        self.by_bedrock
            .get(&*bedrock)
            .and_then(|by_data| by_data.get(&bedrock_data))
            .map(Vec::as_slice)
            .unwrap_or(&[])
    }

    /// The single Java item for a Bedrock identifier + data
    /// value; `None` when unmapped **or** when several Java
    /// items merge onto the slot (use
    /// [`Self::java_candidates_for_bedrock`] to see them).
    /// Test-only demotion, as above.
    #[cfg(test)]
    pub fn java_for_bedrock(
        &self,
        bedrock: &str,
        bedrock_data: i32,
    ) -> Option<&str> {
        match self.java_candidates_for_bedrock(bedrock, bedrock_data) {
            [only] => Some(only),
            _ => None,
        }
    }

    /// The Java block item whose Geyser range contains the
    /// **Java** block-state runtime id `runtime_id`, with its
    /// entry; `None` for runtime id 0 (the Java air state), a
    /// negative id, or an id no block item claims (states of
    /// blocks with no item, e.g. water). This names the item
    /// a Java-shaped block state belongs to; it must never be
    /// fed a Bedrock wire/palette `block_runtime_id`, which
    /// lives in a different id space and would name the wrong
    /// item (see the module docs). The parser refuses
    /// overlapping ranges and any range claiming 0, so the
    /// answer is never a guess. Test-only demotion (no
    /// production caller; see the struct docs), and even
    /// under test a bare `i32` — the shape of a Bedrock wire
    /// `block_runtime_id` — does not compile here: the
    /// [`JavaBlockRuntimeId`] newtype has no `From<i32>`, so
    /// wrapping a Bedrock id stays a deliberate, greppable
    /// `from_java_block_state_registry` construction.
    #[cfg(test)]
    pub fn java_item_for_java_block_runtime_id(
        &self,
        runtime_id: JavaBlockRuntimeId,
    ) -> Option<(&str, &GeyserItemEntry)> {
        let idx = self
            .by_java_block_runtime
            .partition_point(|(first, _, _)| *first <= runtime_id);
        let (_, last, java) =
            self.by_java_block_runtime.get(idx.checked_sub(1)?)?;
        if runtime_id > *last {
            return None;
        }
        let entry = self.by_java.get(java.as_ref())?;
        Some((java, entry))
    }

    /// Every `(java id, entry)` pair in id order — the feed for
    /// the horizon_adapter crosswalk, which classifies each pair
    /// against the 1.21.50 registry.
    pub fn pairs(
        &self,
    ) -> impl Iterator<Item = (&str, &GeyserItemEntry)> {
        self.by_java
            .iter()
            .map(|(java, entry)| (java.as_ref(), entry))
    }
}

#[cfg(test)]
mod geyser_item_table_tests {
    use super::*;

    /// Fixture in the pinned Geyser shape (not shipped data):
    /// identity, renamed+data block, entity placer, and a lossy
    /// filled-map merge. The runtime ranges are Java
    /// block-state ids, as in the pinned file (stone = 1,
    /// andesite = 6).
    const FIXTURE: &str = r#"{
        "minecraft:stone": {"bedrock_identifier": "minecraft:stone",
            "is_block": true, "firstBlockRuntimeId": 1, "lastBlockRuntimeId": 1},
        "minecraft:andesite": {"bedrock_identifier": "minecraft:stone",
            "bedrock_data": 5, "is_block": true,
            "firstBlockRuntimeId": 6, "lastBlockRuntimeId": 6},
        "minecraft:acacia_boat": {"bedrock_identifier": "minecraft:acacia_boat",
            "is_entity_placer": true},
        "minecraft:filled_map": {"bedrock_identifier": "minecraft:filled_map"},
        "minecraft:buried_treasure_map": {"bedrock_identifier": "minecraft:filled_map"}
    }"#;

    #[test]
    fn geyser_items_parse_lookup_and_lossy_reverse() {
        let (table, stats) =
            GeyserItemTable::from_geyser_items_json(FIXTURE).unwrap();
        assert_eq!(
            stats,
            GeyserItemStats {
                entries: 5,
                identity: 3,
                renamed: 2,
                with_data: 1,
                blocks: 2,
                entity_placers: 1,
                lossy_reverse_slots: 1,
            }
        );
        assert_eq!(table.len(), 5);
        let andesite = table.bedrock_for_java("andesite").unwrap();
        assert_eq!(&*andesite.bedrock_identifier, "minecraft:stone");
        assert_eq!(andesite.bedrock_data, 5);
        assert_eq!(
            andesite.java_block_runtime_ids,
            Some((JavaBlockRuntimeId(6), JavaBlockRuntimeId(6)))
        );
        assert!(table
            .bedrock_for_java("minecraft:acacia_boat")
            .unwrap()
            .is_entity_placer);
        assert!(table.bedrock_for_java("minecraft:nope").is_none());
        assert!(table.bedrock_for_java("custom:stone").is_none());
        assert_eq!(
            table.java_for_bedrock("stone", 5),
            Some("minecraft:andesite")
        );
        // The filled-map merge is lossy: no single answer.
        assert_eq!(table.java_for_bedrock("minecraft:filled_map", 0), None);
        assert_eq!(
            table.java_candidates_for_bedrock("filled_map", 0).len(),
            2
        );
        assert_eq!(table.pairs().count(), 5);
        // The empty-namespace spelling is neither bare nor
        // `minecraft:` and must not resolve.
        assert!(table.bedrock_for_java(":stone").is_none());
        assert_eq!(table.java_for_bedrock(":stone", 5), None);
        // Java runtime-id reverse lookup: exact range members
        // resolve, the gap between ranges, the 0 air state
        // and ids past the last range do not.
        let java_runtime =
            JavaBlockRuntimeId::from_java_block_state_registry;
        let (java, entry) = table
            .java_item_for_java_block_runtime_id(java_runtime(1))
            .unwrap();
        assert_eq!(java, "minecraft:stone");
        assert_eq!(&*entry.bedrock_identifier, "minecraft:stone");
        let (java, entry) = table
            .java_item_for_java_block_runtime_id(java_runtime(6))
            .unwrap();
        assert_eq!(java, "minecraft:andesite");
        assert_eq!(entry.bedrock_data, 5);
        for runtime_id in [0, -1, 2, 5, 7, i32::MAX] {
            assert!(
                table
                    .java_item_for_java_block_runtime_id(
                        java_runtime(runtime_id)
                    )
                    .is_none(),
                "runtime id {runtime_id} must not resolve"
            );
        }
    }

    #[test]
    fn geyser_items_refuse_malformed_tables() {
        for (json, needle) in [
            ("{}", "empty"),
            ("[]", "geyser items mapping"),
            (
                r#"{"minecraft:stone": {"bedrock_identifier": "other:stone"}}"#,
                "bedrock_identifier",
            ),
            (
                r#"{"custom:stone": {"bedrock_identifier": "minecraft:stone"}}"#,
                "java id",
            ),
            (
                r#"{"minecraft:stone": {"bedrock_identifier": "minecraft:stone", "bedrock_data": -1}}"#,
                "bedrock_data",
            ),
            (
                r#"{"minecraft:stone": {"bedrock_identifier": "minecraft:stone", "surprise": 1}}"#,
                "unknown key",
            ),
            (
                r#"{"minecraft:stone": {"bedrock_identifier": "minecraft:stone", "is_block": true}}"#,
                "runtime",
            ),
            (
                r#"{"minecraft:stone": {"bedrock_identifier": "minecraft:stone", "firstBlockRuntimeId": 1, "lastBlockRuntimeId": 1}}"#,
                "without is_block",
            ),
            (
                r#"{"minecraft:stone": {"bedrock_identifier": "minecraft:stone", "is_block": true, "firstBlockRuntimeId": 9, "lastBlockRuntimeId": 1}}"#,
                "inverted",
            ),
            (r#"{"minecraft:stone": {}}"#, "missing bedrock_identifier"),
            (r#"{"minecraft:stone": 3}"#, "not an object"),
            // A repeated Java id must not silently last-wins
            // (serde_json::Map would drop the first row).
            (
                r#"{"minecraft:stone": {"bedrock_identifier": "minecraft:stone"}, "minecraft:stone": {"bedrock_identifier": "minecraft:dirt"}}"#,
                "duplicate java id",
            ),
            // Nor a repeated key inside one entry.
            (
                r#"{"minecraft:stone": {"bedrock_identifier": "minecraft:stone", "bedrock_identifier": "minecraft:dirt"}}"#,
                "duplicate key bedrock_identifier",
            ),
            // One runtime id, two Java block items: ambiguous.
            (
                r#"{"minecraft:stone": {"bedrock_identifier": "minecraft:stone", "is_block": true, "firstBlockRuntimeId": 1, "lastBlockRuntimeId": 4}, "minecraft:dirt": {"bedrock_identifier": "minecraft:dirt", "is_block": true, "firstBlockRuntimeId": 4, "lastBlockRuntimeId": 6}}"#,
                "overlaps minecraft:stone",
            ),
            // A bare id repeated in its `minecraft:` form is
            // the same row twice, not two items.
            (
                r#"{"stone": {"bedrock_identifier": "minecraft:stone"}, "minecraft:stone": {"bedrock_identifier": "minecraft:dirt"}}"#,
                "duplicate java id after canonicalisation",
            ),
            // The empty-namespace spelling is outside the
            // documented bare-or-`minecraft:` shape, on
            // either side of the pair.
            (
                r#"{":stone": {"bedrock_identifier": "minecraft:stone"}}"#,
                "java id",
            ),
            (
                r#"{"minecraft:stone": {"bedrock_identifier": ":stone"}}"#,
                "bedrock_identifier",
            ),
            // Java runtime id 0 is the air state and the
            // pinned air entry carries no range; a block item
            // claiming it would name air in the Java runtime
            // reverse lookup.
            (
                r#"{"minecraft:stone": {"bedrock_identifier": "minecraft:stone", "is_block": true, "firstBlockRuntimeId": 0, "lastBlockRuntimeId": 0}}"#,
                "runtime id 0",
            ),
        ] {
            let err = GeyserItemTable::from_geyser_items_json(json)
                .unwrap_err();
            assert!(
                err.to_string().contains(needle),
                "{json}: {err} lacks {needle}"
            );
        }
    }
}

#[cfg(test)]
mod bedrock_stack_nbt_tests {
    use super::*;

    fn ids(name: &str) -> Option<i32> {
        match name {
            "sharpness" => Some(9),
            _ => None,
        }
    }

    /// A stack NBT carrying only the sentry/gold `Trim`.
    fn sentry_trimmed() -> Vec<u8> {
        bedrock_splice_armor_trim(None, "sentry", "gold").expect("trim splice")
    }

    /// A root compound carrying only `display.Lore = ["kept"]`.
    fn lore_root_bytes() -> Vec<u8> {
        bedrock_nbt_root_bytes(&[(
            "display",
            Tag::compound([(
                "Lore",
                Tag::List(vec![Tag::String("kept".into())]),
            )]),
        )])
        .expect("lore root")
    }

    /// `trimmed` with the lore `display` merged in.
    fn trimmed_with_lore(trimmed: &[u8]) -> Vec<u8> {
        let lore_root = lore_root_bytes();
        horizon_core::nbt::bedrock_le_compound_merge_entry(
            Some(trimmed),
            "display",
            Some(&lore_root[3..lore_root.len() - 1]),
        )
        .expect("merge display")
        .expect("non-empty")
    }

    #[test]
    fn plain_and_all_dropped_stacks_write_nothing() {
        assert_eq!(bedrock_stack_nbt_bytes(&[], None, &[], 0, ids), None);
        assert_eq!(
            bedrock_stack_nbt_bytes(
                &[("sweeping_edge".to_string(), 3)],
                None,
                &[("bogus".to_string(), 99)],
                0,
                ids,
            ),
            None
        );
    }

    #[test]
    fn ench_count_matches_written_rows_and_damage_clamps() {
        let nbt = bedrock_stack_nbt_bytes(
            &[
                ("sharpness".to_string(), 5),
                ("sweeping_edge".to_string(), 3),
            ],
            Some("Excal"),
            &[("stripe_top".to_string(), 1)],
            i64::MAX,
            ids,
        )
        .expect("side data writes NBT");
        let at = nbt
            .windows(4)
            .position(|w| w == b"ench")
            .expect("ench list");
        assert_eq!(nbt[at + 4], 0x0A);
        assert_eq!(
            i32::from_le_bytes(nbt[at + 5..at + 9].try_into().unwrap()),
            1
        );
        for key in [&b"display"[..], b"Patterns", b"Damage"] {
            assert!(
                nbt.windows(key.len()).any(|w| w == key),
                "{}",
                String::from_utf8_lossy(key)
            );
        }
        assert_eq!(&nbt[nbt.len() - 1..], &[0x00]);
    }

    #[test]
    fn duplicate_ids_collapse_and_phantom_rows_drop() {
        // Map semantics: one sharpness row at the highest level;
        // level 0 and an empty name write nothing at all.
        assert_eq!(
            bedrock_stack_nbt_bytes(
                &[("sharpness".to_string(), 0)],
                Some(""),
                &[],
                0,
                ids,
            ),
            None
        );
        let nbt = bedrock_stack_nbt_bytes(
            &[
                ("sharpness".to_string(), 2),
                ("minecraft:sharpness".to_string(), 5),
                ("sharpness".to_string(), 3),
            ],
            None,
            &[],
            0,
            |name| ids(name.strip_prefix("minecraft:").unwrap_or(name)),
        )
        .expect("collapsed row writes NBT");
        let at = nbt
            .windows(4)
            .position(|w| w == b"ench")
            .expect("ench list");
        assert_eq!(
            i32::from_le_bytes(nbt[at + 5..at + 9].try_into().unwrap()),
            1
        );
        let lvl = nbt
            .windows(3)
            .position(|w| w == b"lvl")
            .expect("lvl entry");
        assert_eq!(
            i16::from_le_bytes(nbt[lvl + 3..lvl + 5].try_into().unwrap()),
            5
        );
        // An id outside the wire short range drops, never wraps;
        // a negative sentinel id is no Bedrock enchant either.
        for bad_id in [i32::from(i16::MAX) + 1, -1] {
            assert_eq!(
                bedrock_stack_nbt_bytes(
                    &[("sharpness".to_string(), 5)],
                    None,
                    &[],
                    0,
                    |_| Some(bad_id),
                ),
                None,
                "id {bad_id}"
            );
        }
    }

    #[test]
    fn custom_name_caps_at_u16_on_char_boundary() {
        let mut name = "a".repeat(u16::MAX as usize - 1);
        name.push('\u{00e9}');
        let nbt = bedrock_stack_nbt_bytes(&[], Some(&name), &[], 0, ids)
            .expect("name writes NBT");
        let at = nbt
            .windows(4)
            .position(|w| w == b"Name")
            .expect("Name tag");
        let declared =
            u16::from_le_bytes(nbt[at + 4..at + 6].try_into().unwrap()) as usize;
        assert_eq!(declared, u16::MAX as usize - 1);
        assert_eq!(nbt.len(), at + 6 + declared + 2);
    }

    #[test]
    fn merged_stamp_preserves_trim_catalog_and_lore() {
        // Trimmed, lore-carrying stack: a damage + rename stamp
        // replaces Damage/display.Name but keeps Trim and Lore.
        let trimmed = sentry_trimmed();
        let with_lore = trimmed_with_lore(&trimmed);
        let stamped = bedrock_stack_nbt_merged(
            Some(&with_lore),
            &[("sharpness".to_string(), 5)],
            Some("Excal"),
            &[],
            37,
            ids,
        )
        .expect("merged stamp");
        assert_eq!(
            bedrock_armor_trim_of(Some(&stamped)),
            Some(("sentry".to_string(), "gold".to_string()))
        );
        for key in [&b"ench"[..], b"Name", b"Lore", b"Damage", b"Trim"] {
            assert!(
                stamped.windows(key.len()).any(|w| w == key),
                "{}",
                String::from_utf8_lossy(key)
            );
        }
        // Re-stamp with new damage replaces, never duplicates.
        let restamped = bedrock_stack_nbt_merged(
            Some(&stamped),
            &[],
            None,
            &[],
            3,
            ids,
        )
        .expect("re-stamp");
        assert_eq!(
            restamped
                .windows(6)
                .filter(|w| *w == b"Damage")
                .count(),
            1
        );
        assert_eq!(
            bedrock_armor_trim_of(Some(&restamped)),
            Some(("sentry".to_string(), "gold".to_string()))
        );
        // Plain side data returns the existing compound
        // verbatim (catalog NBT survives); no existing and
        // malformed existing write side entries only / None.
        assert_eq!(
            bedrock_stack_nbt_merged(Some(&trimmed), &[], None, &[], 0, ids),
            Some(trimmed.clone())
        );
        assert_eq!(
            bedrock_stack_nbt_merged(None, &[], None, &[], 0, ids),
            None
        );
        assert_eq!(
            bedrock_stack_nbt_merged(
                Some(&[0x0A, 0x00, 0x00, 0x08, 0x05]),
                &[],
                None,
                &[],
                0,
                ids,
            ),
            None
        );
        let side_only = bedrock_stack_nbt_merged(
            Some(&[0x0A, 0x00, 0x00, 0x08, 0x05]),
            &[],
            Some("Excal"),
            &[],
            0,
            ids,
        )
        .expect("side entries over malformed existing");
        assert_eq!(
            side_only,
            bedrock_stack_nbt_bytes(&[], Some("Excal"), &[], 0, ids)
                .expect("plain side bytes")
        );
    }

    #[test]
    fn active_stamp_at_zero_damage_drops_stale_damage() {
        // Enchanted, trimmed stack stamped while damaged, then
        // mending returns it to full: the re-stamp still carries
        // enchants, so the inventory unstamp (enchants gone)
        // never fires — the stamp itself must drop `Damage`,
        // keeping `ench`/`Trim`. A plain stamp stays verbatim.
        let trimmed = sentry_trimmed();
        let stamped = bedrock_stack_nbt_merged(
            Some(&trimmed),
            &[("sharpness".to_string(), 5)],
            None,
            &[],
            37,
            ids,
        )
        .expect("damaged stamp");
        assert!(stamped.windows(6).any(|w| w == b"Damage"));
        let mended = bedrock_stack_nbt_merged(
            Some(&stamped),
            &[("sharpness".to_string(), 5)],
            None,
            &[],
            0,
            ids,
        )
        .expect("mended re-stamp");
        assert!(!mended.windows(6).any(|w| w == b"Damage"));
        assert!(mended.windows(4).any(|w| w == b"ench"));
        assert_eq!(
            bedrock_armor_trim_of(Some(&mended)),
            Some(("sentry".to_string(), "gold".to_string()))
        );
        // Rename-only stamp at zero damage drops it too, and
        // catalog `ench` still survives that rename.
        let renamed = bedrock_stack_nbt_merged(
            Some(&stamped),
            &[],
            Some("Excal"),
            &[],
            0,
            ids,
        )
        .expect("rename stamp");
        assert!(!renamed.windows(6).any(|w| w == b"Damage"));
        assert!(renamed.windows(4).any(|w| w == b"ench"));
        assert!(renamed.windows(4).any(|w| w == b"Name"));
        // Plain side data: existing compound verbatim, stale
        // `Damage` included (provenance unstamp owns that).
        assert_eq!(
            bedrock_stack_nbt_merged(Some(&stamped), &[], None, &[], 0, ids),
            Some(stamped)
        );
    }

    #[test]
    fn explicit_empty_name_clears_stamped_name_keeping_lore_and_trim() {
        // Rename-clear is `Some("")`, not absence: merged over
        // a named, lore-carrying, trimmed stack it must drop
        // `display.Name` (alone or beside other side data)
        // instead of leaving the cleared name rendering,
        // while `None` (absent) keeps it verbatim.
        let trimmed = sentry_trimmed();
        let with_lore = trimmed_with_lore(&trimmed);
        let named = bedrock_stack_nbt_merged(
            Some(&with_lore),
            &[("sharpness".to_string(), 5)],
            Some("Excal"),
            &[],
            37,
            ids,
        )
        .expect("named stamp");
        assert!(named.windows(4).any(|w| w == b"Name"));
        for (enchants, damage) in [
            (Vec::new(), 0),
            (vec![("sharpness".to_string(), 5)], 37),
        ] {
            let cleared = bedrock_stack_nbt_merged(
                Some(&named),
                &enchants,
                Some(""),
                &[],
                damage,
                ids,
            )
            .expect("rename-clear stamp");
            assert!(!cleared.windows(4).any(|w| w == b"Name"));
            assert!(!cleared.windows(5).any(|w| w == b"Excal"));
            assert!(cleared.windows(4).any(|w| w == b"Lore"));
            assert_eq!(
                bedrock_armor_trim_of(Some(&cleared)),
                Some(("sentry".to_string(), "gold".to_string()))
            );
        }
        // Absent name is not a clear: plain stamp verbatim.
        assert_eq!(
            bedrock_stack_nbt_merged(Some(&named), &[], None, &[], 0, ids),
            Some(named.clone())
        );
        // Clearing where no `Name` exists keeps the rest
        // (Trim) instead of emptying the compound.
        assert_eq!(
            bedrock_stack_nbt_merged(
                Some(&trimmed),
                &[],
                Some(""),
                &[],
                0,
                ids
            ),
            Some(trimmed.clone())
        );
        // Clearing a name-only compound leaves no NBT.
        let name_only =
            bedrock_stack_nbt_bytes(&[], Some("Excal"), &[], 0, ids)
                .expect("name-only bytes");
        assert_eq!(
            bedrock_stack_nbt_merged(
                Some(&name_only),
                &[],
                Some(""),
                &[],
                0,
                ids
            ),
            None
        );
    }

    #[test]
    fn unstamping_keeps_trim_and_lore_drops_side_entries() {
        // Trimmed, lore-carrying stack stamped with every
        // side entry: unstamping returns exactly the
        // pre-stamp compound, never a flattened None.
        let trimmed = sentry_trimmed();
        let with_lore = trimmed_with_lore(&trimmed);
        let stamped = bedrock_stack_nbt_merged(
            Some(&with_lore),
            &[("sharpness".to_string(), 5)],
            Some("Excal"),
            &[("stripe_top".to_string(), 1)],
            37,
            ids,
        )
        .expect("merged stamp");
        assert_eq!(
            bedrock_stack_nbt_without_side_entries(Some(&stamped)),
            Some(with_lore)
        );
        // Side entries alone unstamp to no NBT; a name-only
        // display drops whole; malformed/empty/absent too.
        let side_only = bedrock_stack_nbt_bytes(
            &[("sharpness".to_string(), 5)],
            Some("Excal"),
            &[("stripe_top".to_string(), 1)],
            37,
            ids,
        )
        .expect("side bytes");
        assert_eq!(
            bedrock_stack_nbt_without_side_entries(Some(&side_only)),
            None
        );
        assert_eq!(bedrock_stack_nbt_without_side_entries(None), None);
        assert_eq!(
            bedrock_stack_nbt_without_side_entries(Some(&[])),
            None
        );
        assert_eq!(
            bedrock_stack_nbt_without_side_entries(
                Some(&[0x0A, 0x00, 0x00, 0x08, 0x05])
            ),
            None
        );
        // No side entries: the compound rides back verbatim.
        assert_eq!(
            bedrock_stack_nbt_without_side_entries(Some(&trimmed)),
            Some(trimmed)
        );
    }

    #[test]
    fn stamp_and_unstamp_keep_lore_beside_non_utf8_entries() {
        // A non-UTF-8 entry name validates span-wise but the
        // tree reader refuses it: the rename stamp must still
        // keep `Lore`, and unstamping must return the exact
        // pre-stamp compound instead of flattening to `None`.
        let lore_root = lore_root_bytes();
        let mut existing = lore_root[..lore_root.len() - 1].to_vec();
        // String entry keyed by the single byte 0xFF.
        existing.extend_from_slice(&[0x08, 1, 0, 0xFF, 1, 0, b'x', 0x00]);
        let stamped = bedrock_stack_nbt_merged(
            Some(&existing),
            &[("sharpness".to_string(), 5)],
            Some("Excal"),
            &[],
            37,
            ids,
        )
        .expect("merged stamp over non-UTF-8 entry");
        for key in [&b"ench"[..], b"Name", b"Lore", b"Damage"] {
            assert!(
                stamped.windows(key.len()).any(|w| w == key),
                "{}",
                String::from_utf8_lossy(key)
            );
        }
        assert!(stamped.contains(&0xFF));
        assert_eq!(
            bedrock_stack_nbt_without_side_entries(Some(&stamped)),
            Some(existing)
        );
    }
}

#[cfg(test)]
mod duplicate_display_tests {
    use super::*;

    fn entry(key: &str, tag: Tag) -> Vec<u8> {
        let root = bedrock_nbt_root_bytes(&[(key, tag)]).expect("entry root");
        root[3..root.len() - 1].to_vec()
    }

    fn root_with(entries: &[Vec<u8>]) -> Vec<u8> {
        let mut root = vec![0x0A, 0x00, 0x00];
        for entry in entries {
            root.extend_from_slice(entry);
        }
        root.push(0x00);
        root
    }

    #[test]
    fn unstamp_and_rename_clear_drop_stale_name_in_earlier_duplicate_display() {
        // Duplicate `display`: the last (map winner) carries
        // only `Lore`, the first a stale stamped `Name`. The
        // unstamp / rename-clear must not leave the first
        // `display` behind for the client to render.
        let named = entry(
            "display",
            Tag::compound([
                ("Name", Tag::String("Stale".into())),
                ("Lore", Tag::List(vec![Tag::String("old".into())])),
            ]),
        );
        let lore_only = entry(
            "display",
            Tag::compound([(
                "Lore",
                Tag::List(vec![Tag::String("kept".into())]),
            )]),
        );
        let doubled = root_with(&[named.clone(), lore_only]);
        for cleared in [
            bedrock_stack_nbt_without_side_entries(Some(&doubled)),
            bedrock_stack_nbt_merged(
                Some(&doubled),
                &[],
                Some(""),
                &[],
                0,
                |_| None,
            ),
        ] {
            let cleared = cleared.expect("lore display survives");
            assert!(!cleared.windows(4).any(|w| w == b"Name"));
            assert!(!cleared.windows(5).any(|w| w == b"Stale"));
            assert!(!cleared.windows(3).any(|w| w == b"old"));
            assert!(cleared.windows(4).any(|w| w == b"kept"));
            assert_eq!(
                cleared.windows(7).filter(|w| *w == b"display").count(),
                1
            );
        }
        // A non-compound last `display` likewise shadows the
        // named first one on removal, and is itself kept.
        let shadowed = root_with(&[
            named,
            entry("display", Tag::String("plain".into())),
        ]);
        let cleared = bedrock_stack_nbt_without_side_entries(Some(&shadowed))
            .expect("non-compound display survives");
        assert!(!cleared.windows(5).any(|w| w == b"Stale"));
        assert!(cleared.windows(5).any(|w| w == b"plain"));
        assert_eq!(
            cleared.windows(7).filter(|w| *w == b"display").count(),
            1
        );
        // A lone display with no `Name` still rides verbatim.
        let single = root_with(&[entry(
            "display",
            Tag::compound([(
                "Lore",
                Tag::List(vec![Tag::String("kept".into())]),
            )]),
        )]);
        assert_eq!(
            bedrock_stack_nbt_without_side_entries(Some(&single)),
            Some(single)
        );
    }

    #[test]
    fn enchanting_at_level_zero_materialises_no_components() {
        let mut stack = ItemStack::new("minecraft:diamond_sword", 1);
        stack.enchant("minecraft:sharpness", 0);
        assert!(stack.data().is_none());
        assert!(stack.same_item_same_components(&ItemStack::new(
            "minecraft:diamond_sword",
            1
        )));
        // A real level still lands, and a later zero is a no-op.
        stack.enchant("minecraft:sharpness", 5);
        stack.enchant("minecraft:sharpness", 0);
        assert_eq!(stack.enchantment_level("minecraft:sharpness"), 5);
    }

    #[test]
    fn enchanting_with_a_bare_id_stores_the_canonical_id() {
        // Write/read/codec agree: a bare id is stored namespaced,
        // so it neither misses the canonicalised read nor encodes
        // a second bare row beside the namespaced one.
        let mut stack = ItemStack::new("minecraft:diamond_sword", 1);
        stack.enchant("sharpness", 3);
        stack.enchant("minecraft:sharpness", 5);
        assert_eq!(stack.enchantments().len(), 1);
        assert_eq!(stack.enchantment_level("sharpness"), 5);
        assert_eq!(stack.enchantment_level("minecraft:sharpness"), 5);
        // An id that is no Identifier writes nothing at all.
        let mut plain = ItemStack::new("minecraft:diamond_sword", 1);
        plain.enchant("Sharpness", 5);
        plain.enchant("", 5);
        assert!(plain.data().is_none());
    }

    #[test]
    fn enchanting_a_list_repeating_an_id_collapses_it_to_one_row() {
        // A caller can land two rows for one id (the vectors
        // are public; decode collapses its own, below). The
        // lookup reads the first row and the saved compound
        // keeps the last, so a write that updated only the
        // first row saved the stale level.
        let row = |id: &str, level: u32| (std::sync::Arc::from(id), level);
        let mut stack = ItemStack::new("minecraft:diamond_sword", 1);
        stack.data_mut().enchantments = vec![
            row("minecraft:sharpness", 3),
            row("minecraft:sharpness", 7),
            row("minecraft:unbreaking", 2),
        ];
        // Upgrade keeps the highest level any row held and
        // leaves one row, in first-row position.
        stack.enchant("sharpness", 5);
        assert_eq!(
            stack.enchantments(),
            &[
                row("minecraft:sharpness", 7),
                row("minecraft:unbreaking", 2)
            ]
        );
        // `set` replaces every row for the id the same way.
        let mut list: Levels = vec![
            row("minecraft:sharpness", 3),
            row("minecraft:sharpness", 7),
        ];
        set_level(&mut list, "minecraft:sharpness", 4);
        assert_eq!(list, vec![row("minecraft:sharpness", 4)]);
    }

    #[test]
    fn decoding_two_spellings_of_one_enchantment_lands_one_row() {
        // `sharpness` beside `minecraft:sharpness` is one
        // `ItemEnchantments` map entry. Two decoded rows left
        // the lookup reading the first level (3) while the
        // saved compound kept the last (7); decode now lands
        // one row at the saved winner, in first-row position,
        // for both enchantment components. Compound iteration
        // is sorted, so the bare `sharpness` is last here and
        // the canonical `minecraft:knockback` is last there —
        // the winner is iteration order, not the spelling.
        let patch = Tag::compound([
            (
                "minecraft:enchantments",
                Tag::compound([
                    ("minecraft:sharpness", Tag::Int(3)),
                    ("minecraft:unbreaking", Tag::Int(2)),
                    ("sharpness", Tag::Int(7)),
                ]),
            ),
            (
                "minecraft:stored_enchantments",
                Tag::compound([
                    ("knockback", Tag::Int(1)),
                    ("minecraft:knockback", Tag::Int(2)),
                ]),
            ),
        ]);
        let (_, data) = decode_components(Some(&patch));
        let data = data.expect("modelled enchantments");
        let row = |id: &str, level: u32| (std::sync::Arc::from(id), level);
        assert_eq!(
            data.enchantments,
            vec![
                row("minecraft:sharpness", 7),
                row("minecraft:unbreaking", 2)
            ]
        );
        assert_eq!(
            data.stored_enchantments,
            vec![row("minecraft:knockback", 2)]
        );
        // Lookup and saved form agree, and the saved form is
        // the one the two-row list already encoded.
        assert_eq!(level_in(&data.enchantments, "minecraft:sharpness"), 7);
        assert_eq!(
            levels_tag(&data.enchantments),
            Tag::compound([
                ("minecraft:sharpness", Tag::Int(7)),
                ("minecraft:unbreaking", Tag::Int(2)),
            ])
        );
    }
}

#[cfg(test)]
mod ominous_banner_tests {
    use super::*;

    #[test]
    fn tidy_keeps_a_selection_only_component_box() {
        // `BundleSelected` is left out of stack equality, so a
        // selection-only box compared equal to the default and
        // `tidy` dropped it, losing the selection.
        let mut stack = ItemStack::new("minecraft:bundle", 1);
        stack.data_mut().bundle_selected = BundleSelected(2);
        stack.tidy();
        assert_eq!(
            stack.data().map(|data| data.bundle_selected.0),
            Some(2)
        );
        // Clearing the selection makes the box empty again.
        stack.data_mut().bundle_selected = BundleSelected::default();
        stack.tidy();
        assert!(stack.data().is_none());
    }

    #[test]
    fn bedrock_rows_keep_layers_and_dye_ids() {
        // Every layer survives with its Bedrock dye id
        // (cyan 9, light_gray 8, gray 7, black 15).
        assert_eq!(
            bedrock_ominous_banner_patterns(),
            vec![
                ("rhombus".to_string(), 9),
                ("stripe_bottom".to_string(), 8),
                ("stripe_center".to_string(), 7),
                ("border".to_string(), 8),
                ("stripe_middle".to_string(), 15),
                ("half_horizontal".to_string(), 8),
                ("circle".to_string(), 8),
                ("border".to_string(), 15),
            ]
        );
        let nbt = bedrock_ominous_banner_nbt();
        let rows = nbt
            .get("Patterns")
            .and_then(Tag::as_list)
            .expect("Patterns list");
        assert_eq!(rows.len(), OMINOUS_LAYERS.len());
        // Wire rows: short code + inverted colour (rhombus/cyan
        // -> "mr"/6, border/black -> "bo"/0), converted by the
        // banner_layer owner.
        assert_eq!(
            rows[0].get("Pattern"),
            Some(&Tag::String("mr".into()))
        );
        assert_eq!(rows[0].get("Color"), Some(&Tag::Int(6)));
        assert_eq!(
            rows[7].get("Pattern"),
            Some(&Tag::String("bo".into()))
        );
        assert_eq!(rows[7].get("Color"), Some(&Tag::Int(0)));
    }
}

/// Bedrock armor-trim harmonization lives in [`trim`] (the copied
/// `ArmorTrim` module owns its Bedrock form); re-exported here so the
/// existing `item_data::` callers (`src/items.rs::smithing_armor_trim`,
/// `src/crafting.rs` template-duplication rows) keep one path.
pub use trim::{
    bedrock_armor_trim, bedrock_smithing_template_duplication_base,
    BEDROCK_NETHERITE_TEMPLATE_DUPLICATION_BASE,
    BEDROCK_TRIM_TEMPLATE_DUPLICATION_BASES,
};
#[cfg(any(test, feature = "test-support"))]
pub use trim::BEDROCK_ARMOR_TRIM_PATTERNS;
use trim::bedrock_trim_nbt_entry;
#[cfg(test)]
use trim::bedrock_trim_template_duplication_base;

/// The trim already on a Bedrock stack's LE-NBT, as
/// `(pattern, material)` — the read side of the `minecraft:trim`
/// component's Bedrock form, inverse of `bedrock_trim_nbt_entry`.
/// `None` = no NBT, untrimmed, or NBT that is not exactly one
/// well-formed root compound (trailing bytes refuse, as the old
/// local scanner in `src/items.rs` had it); callers that must not
/// flatten refuse on malformed NBT themselves, as
/// [`bedrock_splice_armor_trim`] does. Horizon's `ArmorTrim` is a
/// single component value, so duplicate `Trim` entries read as the
/// codec's compound map keeps them (last), not the first. The read
/// is span-wise, like the splice: an unknown or non-UTF-8 entry
/// elsewhere in the compound (which the splice preserves) must not
/// hide the trim, or the identical-trim refusal in the smithing
/// caller is bypassed and the template/material are consumed for
/// a no-op re-trim. Stored ids canonicalise like every other
/// Bedrock trim lookup: bare or exactly `minecraft:`-namespaced
/// reads as the bare id the smithing decision returns (a
/// namespaced stored trim is the same trim, not a re-trim
/// opportunity); empty, foreign-namespaced or unknown ids
/// (a pattern/material no Bedrock client knows) are no trim.
/// Canonicalisation and the known-id tables are the `trim`
/// module's (`bedrock_ids`, the same validation the smithing
/// decision runs), not a second short-id copy here: this
/// helper only adapts the stored pair to that owner, so the
/// read/write sides can never accept a trim the decision
/// would refuse.
fn bedrock_trim_pair(pattern: &str, material: &str) -> Option<(String, String)> {
    let trim: Trim = (
        trim::Holder::Named(material.into()),
        trim::Holder::Named(pattern.into()),
    );
    let (pattern, material) = trim::bedrock_ids(&trim)?;
    Some((pattern.to_owned(), material.to_owned()))
}

pub fn bedrock_armor_trim_of(nbt: Option<&[u8]>) -> Option<(String, String)> {
    let bytes = nbt.filter(|n| !n.is_empty())?;
    if bytes.first() != Some(&10) {
        return None;
    }
    let (_, payload) = le_name_end(bytes, 1)?;
    let entries = le_entries(bytes, payload, 1)?;
    // Exactly one root compound: its End byte is the last byte.
    let end = entries.last().map_or(payload, |entry| entry.4);
    if end + 1 != bytes.len() {
        return None;
    }
    let trim = entries
        .into_iter()
        .rev()
        .find(|(_, start, end, _, _)| &bytes[*start..*end] == b"Trim")?;
    if trim.0 != 10 {
        return None;
    }
    let (_, inner) = le_name_end(bytes, trim.3 + 1)?;
    let fields = le_entries(bytes, inner, 2)?;
    // Last field of each name wins, as in the compound map; a
    // non-string last field is no trim, not the earlier value.
    let field = |key: &[u8]| -> Option<String> {
        let entry = fields
            .iter()
            .rev()
            .find(|(_, start, end, _, _)| &bytes[*start..*end] == key)?;
        if entry.0 != 8 {
            return None;
        }
        let (start, end) = le_name_end(bytes, entry.2)?;
        String::from_utf8(bytes[start..end].to_vec()).ok()
    };
    let pattern = field(b"Pattern")?;
    let material = field(b"Material")?;
    bedrock_trim_pair(&pattern, &material)
}

/// Splice a `Trim{Material, Pattern}` entry into a Bedrock stack's
/// LE-NBT, replacing any previous trim in place and preserving
/// every other entry byte-for-byte and in order (unknown and
/// non-UTF-8 entries included, via the horizon-core span owner).
/// `None` NBT (or empty) starts a fresh root compound; malformed
/// existing NBT refuses (`None`) rather than flattening the stack
/// to a plain trimmed one. This is the whole write side the
/// smithing adapter used to hand-roll with a local LE-NBT scanner;
/// that scanner is deleted, the adapter only supplies the held
/// base stack's bytes and identity. Ids are written in the
/// canonical bare form [`bedrock_armor_trim_of`] reads back:
/// a `minecraft:`-namespaced input splices bare, and an empty,
/// foreign-namespaced or unknown pattern/material id refuses
/// instead of writing a `Trim` no Bedrock client (or the
/// read side) recognises.
pub fn bedrock_splice_armor_trim(
    nbt: Option<&[u8]>,
    pattern: &str,
    material: &str,
) -> Option<Vec<u8>> {
    let (pattern, material) = bedrock_trim_pair(pattern, material)?;
    horizon_core::nbt::bedrock_le_compound_merge_entry(
        nbt.filter(|n| !n.is_empty()),
        "Trim",
        Some(&bedrock_trim_nbt_entry(&pattern, &material)),
    )
    .ok()?
}

#[cfg(test)]
mod trim_duplication_tests {
    use super::*;

    #[test]
    fn bedrock_trim_entry_is_material_then_pattern_le_nbt() {
        let entry = bedrock_trim_nbt_entry("sentry", "gold");
        let mut expected = vec![0x0A, 4, 0];
        expected.extend_from_slice(b"Trim");
        for (name, value) in [("Material", "gold"), ("Pattern", "sentry")] {
            expected.push(0x08);
            expected.extend_from_slice(&(name.len() as u16).to_le_bytes());
            expected.extend_from_slice(name.as_bytes());
            expected.extend_from_slice(&(value.len() as u16).to_le_bytes());
            expected.extend_from_slice(value.as_bytes());
        }
        expected.push(0x00);
        assert_eq!(entry, expected);
        // Over-long values cap at u16 on a char boundary.
        let long = "a".repeat(u16::MAX as usize + 10);
        let entry = bedrock_trim_nbt_entry(&long, "gold");
        let at = entry.windows(7).position(|w| w == b"Pattern").unwrap();
        let declared =
            u16::from_le_bytes(entry[at + 7..at + 9].try_into().unwrap());
        assert_eq!(declared, u16::MAX);
        assert_eq!(entry.len(), at + 9 + u16::MAX as usize + 1);
    }

    #[test]
    fn splice_and_read_back_trim_preserving_other_tags() {
        // Plain stack: fresh root holding only the Trim entry.
        let nbt = bedrock_splice_armor_trim(None, "sentry", "gold")
            .expect("plain stack trims");
        assert_eq!(
            bedrock_armor_trim_of(Some(&nbt)),
            Some(("sentry".to_string(), "gold".to_string()))
        );
        assert_eq!(bedrock_armor_trim_of(None), None);
        assert_eq!(bedrock_armor_trim_of(Some(&[])), None);
        // Existing tags ride along byte-for-byte, in order, and a
        // second trim replaces the first instead of stacking.
        let mut flavoured = vec![0x0A, 0x00, 0x00, 0x03];
        flavoured.extend_from_slice(&6u16.to_le_bytes());
        flavoured.extend_from_slice(b"Damage");
        flavoured.extend_from_slice(&37i32.to_le_bytes());
        flavoured.push(0x00);
        let once = bedrock_splice_armor_trim(Some(&flavoured), "ward", "amethyst")
            .expect("flavoured stack trims");
        assert_eq!(&once[..flavoured.len() - 1], &flavoured[..flavoured.len() - 1]);
        let twice = bedrock_splice_armor_trim(Some(&once), "bolt", "copper")
            .expect("re-trim replaces");
        assert_eq!(
            bedrock_armor_trim_of(Some(&twice)),
            Some(("bolt".to_string(), "copper".to_string()))
        );
        assert!(twice.windows(6).any(|w| w == b"Damage"));
        assert!(!twice.windows(4).any(|w| w == b"ward"));
        // Malformed or trailing-byte NBT refuses, never flattens.
        assert_eq!(
            bedrock_splice_armor_trim(Some(&[0x0A, 0x00, 0x00, 0x08, 0x05]), "sentry", "gold"),
            None
        );
        let mut trailing = once.clone();
        trailing.push(0x00);
        assert_eq!(
            bedrock_splice_armor_trim(Some(&trailing), "sentry", "gold"),
            None
        );
        assert_eq!(bedrock_armor_trim_of(Some(&trailing)), None);
    }

    #[test]
    fn trim_reads_back_beside_non_utf8_entries_last_wins() {
        // The splice preserves a non-UTF-8 entry, so the read
        // side must see the trim beside one too; otherwise the
        // identical-trim refusal is bypassed.
        let trimmed = bedrock_splice_armor_trim(None, "sentry", "gold")
            .expect("plain stack trims");
        let mut flavoured = trimmed[..trimmed.len() - 1].to_vec();
        // String entry keyed by the single byte 0xFF.
        flavoured.extend_from_slice(&[0x08, 1, 0, 0xFF, 1, 0, b'x', 0x00]);
        assert_eq!(
            bedrock_armor_trim_of(Some(&flavoured)),
            Some(("sentry".to_string(), "gold".to_string()))
        );
        // Duplicate Trim entries: the last one is the component.
        let mut doubled = trimmed[..trimmed.len() - 1].to_vec();
        doubled.extend_from_slice(&bedrock_trim_nbt_entry("bolt", "copper"));
        doubled.push(0x00);
        assert_eq!(
            bedrock_armor_trim_of(Some(&doubled)),
            Some(("bolt".to_string(), "copper".to_string()))
        );
        // A non-compound last Trim is no trim, not the earlier one.
        let mut shadowed = trimmed[..trimmed.len() - 1].to_vec();
        shadowed.extend_from_slice(&[0x08, 4, 0]);
        shadowed.extend_from_slice(b"Trim");
        shadowed.extend_from_slice(&[1, 0, b'x', 0x00]);
        assert_eq!(bedrock_armor_trim_of(Some(&shadowed)), None);
        // Namespaced stored ids are the same trim the smithing
        // decision names bare: read back canonical, splice
        // canonical, so the identical-trim refusal cannot be
        // bypassed by spelling. Empty/foreign ids refuse.
        let mut namespaced = vec![0x0A, 0x00, 0x00];
        namespaced.extend_from_slice(&bedrock_trim_nbt_entry(
            "minecraft:sentry",
            "minecraft:gold",
        ));
        namespaced.push(0x00);
        assert_eq!(
            bedrock_armor_trim_of(Some(&namespaced)),
            Some(("sentry".to_string(), "gold".to_string()))
        );
        let spliced = bedrock_splice_armor_trim(
            None,
            "minecraft:sentry",
            "minecraft:gold",
        )
        .expect("namespaced splice canonicalises");
        assert_eq!(spliced, trimmed);
        // A stored unknown-id Trim reads as no trim, so it
        // cannot masquerade as the identical-trim refusal
        // (or block a real re-trim) in the smithing caller.
        let mut unknown = vec![0x0A, 0x00, 0x00];
        unknown.extend_from_slice(&bedrock_trim_nbt_entry("bogus", "gold"));
        unknown.push(0x00);
        assert_eq!(bedrock_armor_trim_of(Some(&unknown)), None);
        for (pattern, material) in [
            ("", "gold"),
            ("sentry", ""),
            ("other:sentry", "gold"),
            // Unknown ids are no Bedrock trim either: the
            // splice must not write (nor the read side
            // report) a pattern/material the smithing
            // decision's `bedrock_ids` validation refuses,
            // including the material *item* id in place of
            // the `Trim.Material` id.
            ("bogus", "gold"),
            ("sentry", "bogus"),
            ("sentry", "gold_ingot"),
        ] {
            assert_eq!(
                bedrock_splice_armor_trim(None, pattern, material),
                None,
                "{pattern} {material}"
            );
        }
    }

    #[test]
    fn bases_cover_every_trim_pattern_in_order() {
        let patterns: Vec<&str> = BEDROCK_TRIM_TEMPLATE_DUPLICATION_BASES
            .iter()
            .map(|(pattern, _)| *pattern)
            .collect();
        assert_eq!(patterns, BEDROCK_ARMOR_TRIM_PATTERNS);
        for (pattern, base) in BEDROCK_TRIM_TEMPLATE_DUPLICATION_BASES {
            assert_eq!(
                bedrock_trim_template_duplication_base(&format!(
                    "minecraft:{pattern}_armor_trim_smithing_template"
                )),
                Some(*base),
                "{pattern}"
            );
            assert_eq!(
                bedrock_trim_template_duplication_base(&format!(
                    "{pattern}_armor_trim_smithing_template"
                )),
                Some(*base),
                "bare {pattern}"
            );
        }
        assert_eq!(
            bedrock_trim_template_duplication_base(
                "minecraft:wayfinder_armor_trim_smithing_template"
            ),
            Some("minecraft:hardened_clay")
        );
        // Armor trim resolves bare/minecraft ids and refuses a
        // foreign namespace on any of template, base or addition.
        assert_eq!(
            bedrock_armor_trim(
                "minecraft:sentry_armor_trim_smithing_template",
                "minecraft:diamond_chestplate",
                "minecraft:gold_ingot"
            ),
            Some(("sentry", "gold"))
        );
        assert_eq!(
            bedrock_armor_trim(
                "sentry_armor_trim_smithing_template",
                "turtle_helmet",
                "resin_brick"
            ),
            Some(("sentry", "resin"))
        );
        for (template, base, addition) in [
            (
                "other:sentry_armor_trim_smithing_template",
                "minecraft:diamond_chestplate",
                "minecraft:gold_ingot",
            ),
            (
                "minecraft:sentry_armor_trim_smithing_template",
                "other:diamond_chestplate",
                "minecraft:gold_ingot",
            ),
            (
                "minecraft:sentry_armor_trim_smithing_template",
                "minecraft:diamond_chestplate",
                "other:gold_ingot",
            ),
            (
                "minecraft:other:sentry_armor_trim_smithing_template",
                "minecraft:diamond_chestplate",
                "minecraft:gold_ingot",
            ),
        ] {
            assert_eq!(
                bedrock_armor_trim(template, base, addition),
                None,
                "{template} {base} {addition}"
            );
        }
        // Foreign namespace, second colon, unknown pattern and
        // non-template items all refuse.
        for bad in [
            "other:sentry_armor_trim_smithing_template",
            "minecraft:other:sentry_armor_trim_smithing_template",
            "minecraft:unknown_armor_trim_smithing_template",
            "minecraft:netherite_upgrade_smithing_template",
            "minecraft:stick",
        ] {
            assert_eq!(
                bedrock_trim_template_duplication_base(bad),
                None,
                "{bad}"
            );
        }
        // The unified lookup also covers the netherite upgrade
        // template (bare and namespaced), still refuses a foreign
        // namespace, and agrees with the trim lookup on trims.
        for template in [
            "netherite_upgrade_smithing_template",
            "minecraft:netherite_upgrade_smithing_template",
        ] {
            assert_eq!(
                bedrock_smithing_template_duplication_base(template),
                Some(BEDROCK_NETHERITE_TEMPLATE_DUPLICATION_BASE),
                "{template}"
            );
        }
        assert_eq!(
            BEDROCK_NETHERITE_TEMPLATE_DUPLICATION_BASE,
            "minecraft:netherrack"
        );
        for bad in [
            "other:netherite_upgrade_smithing_template",
            "minecraft:other:netherite_upgrade_smithing_template",
            "minecraft:unknown_armor_trim_smithing_template",
            "minecraft:stick",
        ] {
            assert_eq!(
                bedrock_smithing_template_duplication_base(bad),
                None,
                "{bad}"
            );
        }
        for (pattern, base) in BEDROCK_TRIM_TEMPLATE_DUPLICATION_BASES {
            assert_eq!(
                bedrock_smithing_template_duplication_base(&format!(
                    "minecraft:{pattern}_armor_trim_smithing_template"
                )),
                Some(*base),
                "{pattern}"
            );
        }
    }
}

/// The raid captain banner's default tooltip setting, stored by vanilla as a
/// component but represented by `StackData::ominous_banner` in Horizon.
fn ominous_tooltip_display() -> Tag {
    Tag::compound([(
        "hidden_components",
        Tag::List(vec![Tag::String("minecraft:banner_patterns".into())]),
    )])
}

/// The components the ominous flag implies beside its layers, in
/// encode order: the one table materialising
/// (`set_modelled_component`), encoding (`components_tag_inner`)
/// and implied-value recognition (`is_ominous_implied`) all read,
/// so the three can never drift apart.
fn ominous_implied_components() -> [(&'static str, Tag); 3] {
    [
        ("minecraft:tooltip_display", ominous_tooltip_display()),
        (
            "minecraft:item_name",
            Tag::compound([(
                "translate",
                Tag::String("block.minecraft.ominous_banner".into()),
            )]),
        ),
        ("minecraft:rarity", Tag::String("uncommon".into())),
    ]
}

/// Whether decoded layers are exactly the ominous banner's. A banner
/// that merely has eight custom layers (and the ominous name) is not
/// the raid banner: collapsing it to the flag would replace its
/// layers with `OMINOUS_LAYERS_TABLE` on the next encode.
fn is_ominous_banner_layers(layers: &[crate::banner_layer::BannerLayer]) -> bool {
    layers.len() == OMINOUS_LAYERS_TABLE.len()
        && layers.iter().zip(OMINOUS_LAYERS_TABLE).all(|(layer, (pattern, color))| {
            *layer == crate::banner_layer::BannerLayer::new(pattern, color)
        })
}

/// Whether `key`/`value` is one of the components the ominous flag
/// implies, in its implied form. A customised rarity or tooltip on an
/// ominous banner is the stack's own component and must be kept.
fn is_ominous_implied(key: &str, value: &Tag) -> bool {
    if key == "minecraft:item_name" {
        // Lenient where the table is exact: any name component
        // translating the ominous key is the implied one, even
        // beside extra fields the encode never writes.
        return value.get("translate").and_then(string).as_deref()
            == Some("block.minecraft.ominous_banner");
    }
    // Only the table's other two ids can match; building the
    // table (three `Tag`s) for every other component key of
    // an ominous stack's patch is pure allocation.
    if !matches!(key, "minecraft:rarity" | "minecraft:tooltip_display") {
        return false;
    }
    ominous_implied_components()
        .into_iter()
        .any(|(id, implied)| id == key && *value == implied)
}

/// `WrittenBookContent` with the pages as plain text.
#[derive(Clone, Debug, Default, PartialEq, Hash)]
pub(crate) struct WrittenBook {
    pub(crate) title: String,
    /// The title `Filterable`'s filtered half, when it has one.
    pub(crate) title_filtered: Option<String>,
    pub(crate) author: String,
    pub(crate) generation: u8,
    pub(crate) pages: Vec<String>,
    /// Each page's component when it is not a plain string, so that its
    /// click events survive; empty or one per page.
    pub(crate) page_tags: Vec<Tag>,
    /// Each page `Filterable`'s filtered component, one per page, or
    /// empty when no page has one (the writable-book convention).
    pub(crate) page_filtered: Vec<Option<Tag>>,
    /// `WrittenBookContent.resolved`: a book whose selectors and scores have
    /// been resolved is never resolved again.
    pub(crate) resolved: bool,
}
impl StackData {
    pub(crate) fn is_empty(&self) -> bool {
        // `wire` and `bundle_selected` compare equal to anything
        // (vanilla leaves both out of stack equality), so the
        // field-by-field check below cannot see them: a box
        // holding only a bundle selection is not empty, or
        // `tidy` would drop the selection the bundle view
        // reads back.
        self.wire.0.is_none()
            && self.bundle_selected.0 == BundleSelected::default().0
            && *self == Self::default()
    }
}

/// `BlockItem.onDestroyed` (`ItemStack.onDestroyed` for a container item): the
/// stack's `container` is emptied and the stacks it held come back in slot
/// order — `ItemUtils.onContainerDestroyed` drops each where the entity lay.
#[cfg(test)]
#[allow(dead_code)]
fn destroyed_container(stack: &mut ItemStack) -> Vec<ItemStack> {
    // Read first: a write copies the components a clone still shares.
    if stack
        .extra
        .as_deref()
        .is_none_or(|data| data.container.is_empty())
    {
        return Vec::new();
    }
    let Some(data) = stack.extra.as_mut().map(Arc::make_mut) else {
        return Vec::new();
    };
    // `set(CONTAINER, ItemContainerContents.EMPTY)`: no slot left filled.
    let mut held = std::mem::take(&mut data.container);
    stack.tidy();
    // `nonEmptyItemCopyStream` walks the 256 slots in order.
    held.sort_by_key(|(slot, _)| *slot);
    held.into_iter().map(|(_, stack)| stack).collect()
}

/// `NbtOps.getBooleanValue`, used by boolean component codecs: every numeric tag
/// is true unless its double value is zero. In particular, fractions stay true.
pub fn component_bool(value: &Tag) -> Option<bool> {
    horizon_client_core::component_codec::nbt_bool(value)
}

/// `FoodProperties.DIRECT_CODEC`: required numeric nutrition/saturation and an
/// optional NbtOps boolean. Unknown fields are ignored; floats are unrestricted.
/// Reads borrowed NBT into the existing copyable value without allocating.
pub fn food_properties(
    value: &Tag,
) -> Result<horizon_world::food_properties::FoodProperties, &'static str> {
    if !matches!(value, Tag::Compound(_)) {
        return Err("food must be a map");
    }
    let nutrition = value
        .get("nutrition")
        .and_then(crate::properties::component_int)
        .ok_or("nutrition must be a number")?;
    if nutrition < 0 {
        return Err("nutrition must be non-negative");
    }
    let saturation = value
        .get("saturation")
        .and_then(crate::properties::component_float)
        .ok_or("saturation must be a number")?;
    let can_always_eat = value
        .get("can_always_eat")
        .map(component_bool)
        .unwrap_or(Some(false))
        .ok_or("can_always_eat must be a number")?;
    Ok(horizon_world::food_properties::FoodProperties {
        nutrition,
        saturation,
        can_always_eat,
    })
}

impl ItemStack {
    pub fn new(item: &str, count: u32) -> Self {
        Self {
            item: Arc::from(item),
            count,
            damage: 0,
            extra: None,
            stack_id: horizon_core::provenance::StackId::NONE,
        }
    }
    /// `ItemStack.isEmpty`: the air stack, or a stack whose count has reached
    /// zero (a save or a mod can leave one).
    pub(crate) fn is_empty(&self) -> bool {
        self.count == 0 || &*self.item == "minecraft:air"
    }
    /// The stack `ItemStack.CODEC` reads from `tag` (`id`, `count`,
    /// `components`), as `item_nbt::item_from_nbt` does; None for air or an
    /// id that is no valid identifier. The id is not looked up in a registry.
    #[cfg(test)]
    #[allow(dead_code)]
    fn from_nbt(tag: &horizon_core::nbt::Compound) -> Option<Self> {
        crate::item_nbt::item_from_nbt(&Tag::Compound(tag.clone()))
    }
    pub fn data(&self) -> Option<&StackData> {
        self.extra.as_deref()
    }
    /// `ItemStack.get(DataComponents.TOOLTIP_STYLE)`: the `Identifier` naming
    /// the tooltip background and frame sprites (`tooltip/<path>_background`
    /// and `_frame`), from the stack's own patch first and then its item
    /// definition's default; None when absent or removed (`!minecraft:tooltip_style`).
    #[cfg(test)]
    #[allow(dead_code)]
    pub(crate) fn tooltip_style(&self, info: Option<&ItemInfo>) -> Option<String> {
        if let Some(data) = self.data() {
            if data.other("!minecraft:tooltip_style").is_some() {
                return None;
            }
            if let Some(value) = data.other("minecraft:tooltip_style") {
                return match value {
                    Tag::String(s) => Some(s.to_string_lossy()),
                    _ => None,
                };
            }
        }
        info.and_then(|info| info.tooltip_style.clone())
    }
    /// Whether the stack carries component `id`: its own data sets it, or its item has it by
    /// default and the stack's changes don't remove it (a `!id` entry). Reads the live
    /// components, so nothing is encoded.
    pub fn carries_component(&self, info: Option<&ItemInfo>, id: &str) -> bool {
        let data = self.data();
        let own = if id == "minecraft:damage" {
            self.damage > 0 || data.is_some_and(|d| d.sets_component(id))
        } else {
            data.is_some_and(|d| d.sets_component(id))
        };
        if own {
            return true;
        }
        if data.is_some_and(|d| d.other.iter().any(|(k, _)| k.strip_prefix('!') == Some(id))) {
            return false;
        }
        info.is_some_and(|info| info.components.iter().any(|c| c == id))
    }
    /// Death protection effects retained at patch or prototype load.
    pub fn death_protection<'a>(
        &'a self,
        info: Option<&'a ItemInfo>,
    ) -> Option<&'a [crate::items::ConsumeEffect]> {
        if let Some(data) = self.data() {
            if let Some(value) = &data.death_protection {
                return Some(value);
            }
            if data.other("!minecraft:death_protection").is_some()
                || data.other("minecraft:death_protection").is_some()
            {
                return None;
            }
        }
        info.and_then(|i| i.death_protection.as_deref())
    }
    /// Effective consumable, decoded when the patch/prototype is loaded, with no tick allocation.
    /// An explicit patch that failed to decode is preserved raw in
    /// `other`, where `other("minecraft:consumable")` now sees it:
    /// like `death_protection`, it blocks the prototype instead of
    /// inheriting it.
    pub fn consumable<'a>(
        &'a self,
        info: Option<&'a ItemInfo>,
    ) -> Option<&'a crate::items::ItemConsumable> {
        if let Some(data) = self.data() {
            if data.other("!minecraft:consumable").is_some() {
                return None;
            }
            if let Some(consumable) = &data.consumable {
                return Some(&consumable.value);
            }
            if data.other("minecraft:consumable").is_some() {
                return None;
            }
        }
        info.and_then(|item| item.consumable.as_ref())
    }
    /// `ItemStack.getDamageValue`: a live patch, removal, or cached prototype damage.
    /// Preserve an explicit zero patch when the prototype starts damaged.
    pub fn effective_damage(&self, info: Option<&ItemInfo>) -> i32 {
        if self.damage > 0
            || self
                .data()
                .is_some_and(|data| data.damage_set || data.explicit_zero_damage)
        {
            return self.damage as i32;
        }
        if let Some(data) = self.data() {
            if let Some(value) = data.other("minecraft:damage") {
                return crate::properties::component_int(value).unwrap_or(0).max(0);
            }
            if data.other("!minecraft:damage").is_some() {
                return 0;
            }
        }
        info.map_or(0, |item| item.damage)
    }
    /// The stack's own `max_stack_size` component: `Some(1)` when the stack
    /// removes it (`!minecraft:max_stack_size`, vanilla's `getOrDefault`
    /// default of 1), `None` when it leaves the item's.
    pub fn own_max_stack_size(&self) -> Option<u32> {
        let data = self.data();
        if data.is_some_and(|d| d.other("!minecraft:max_stack_size").is_some()) {
            return Some(1);
        }
        data.and_then(|d| d.other("minecraft:max_stack_size"))
            .and_then(crate::properties::component_int)
            .map(|size| size.clamp(1, 99) as u32)
    }
    /// `ItemInstance.getMaxStackSize`: the stack's own `max_stack_size`, else
    /// the item's. A removed component is vanilla's `getOrDefault` default of
    /// 1, not the item's size.
    pub(crate) fn max_stack_size(&self, items: &crate::items::Items) -> u32 {
        self.own_max_stack_size()
            .unwrap_or_else(|| items.get(&self.item).map_or(64, |i| i.max_stack))
    }
    /// The patch the server sent for this stack, while the stack is still what
    /// it decoded to (its count aside); None once anything else changed.
    #[cfg(test)]
    #[allow(dead_code)]
    fn wire_patch(&self) -> Option<Arc<[u8]>> {
        let (decoded, patch) = &**self.data()?.wire.0.as_ref()?;
        let none = StackData::default();
        (decoded.item == self.item
            && decoded.damage == self.damage
            && decoded.data().unwrap_or(&none) == self.data().unwrap_or(&none))
        .then(|| patch.clone())
    }
    pub fn data_mut(&mut self) -> &mut StackData {
        Arc::make_mut(self.extra.get_or_insert_with(Arc::default))
    }
    /// Drops an all-default component box so equal stacks compare equal.
    pub(crate) fn tidy(&mut self) {
        if self.extra.as_ref().is_some_and(|d| d.is_empty()) {
            self.extra = None;
        }
    }
    pub fn enchantments(&self) -> &[(Arc<str>, u32)] {
        self.data().map_or(&[], |d| &d.enchantments)
    }
    pub(crate) fn stored_enchantments(&self) -> &[(Arc<str>, u32)] {
        self.data().map_or(&[], |d| &d.stored_enchantments)
    }
    /// `IItemStackExtension.getAllEnchantments`: the enchantments gameplay
    /// sees on the stack, its `minecraft:enchantments` as the mods'
    /// `get_enchantment_level` leaves them. Borrowed when no mod changes
    /// them. Tooltips, the anvil, the grindstone, saves and the network read
    /// the component itself ([`Self::enchantments`]).
    pub(crate) fn all_enchantments(&self) -> std::borrow::Cow<'_, [(Arc<str>, u32)]> {
        let own = self.enchantments();
        match crate::native_enchantment_hooks::get_enchantment_level(self, None, own) {
            Some(levels) => std::borrow::Cow::Owned(levels),
            None => std::borrow::Cow::Borrowed(own),
        }
    }
    /// `EnchantmentHelper.getItemEnchantmentLevel` as NeoForge has it
    /// (`IItemStackExtension.getEnchantmentLevel`): the level gameplay sees,
    /// after the mods' `get_enchantment_level` (0 when absent).
    pub fn enchantment_level(&self, id: &str) -> u32 {
        // Canonicalise once, through the hook module's owner, so the
        // hook target and the fallback component lookup agree: a bare
        // `sharpness` read is `minecraft:sharpness` on both paths,
        // and an id that is no valid `Identifier` names no
        // enchantment (0, hook not consulted).
        let Some(id) = crate::native_enchantment_hooks::canonical_enchantment_id(id) else {
            return 0;
        };
        let own = self.enchantments();
        match crate::native_enchantment_hooks::get_enchantment_level(self, Some(&id), own) {
            Some(levels) => level_in(&levels, &id),
            None => level_in(own, &id),
        }
    }
    /// `EnchantmentHelper.getTagEnchantmentLevel`: the level in the stack's
    /// own `minecraft:enchantments`, without the mods (0 when absent).
    #[cfg(test)]
    #[allow(dead_code)]
    fn tag_enchantment_level(&self, id: &str) -> u32 {
        level_in(self.enchantments(), id)
    }
    /// The component an anvil/grindstone works on: stored for books.
    pub(crate) fn crafting_enchantments(&self) -> &[(Arc<str>, u32)] {
        if &*self.item == "minecraft:enchanted_book" {
            self.stored_enchantments()
        } else {
            self.enchantments()
        }
    }
    pub(crate) fn set_crafting_enchantments(&mut self, levels: Levels) {
        // Writing levels lands the component, superseding an
        // earlier removal patch and any raw empty marker
        // (one entry per type, as in `set_other`); writing
        // none drops the marker — the component is absent,
        // not explicitly empty — but leaves a removal
        // standing. The caller's list is an `ItemEnchantments`
        // map in list form, so it lands through
        // `Mutable.set` (`set_level`) entry by entry, with ids
        // canonicalised exactly as `enchant` canonicalises
        // them: a bare/curse-alias spelling is the registry
        // id, a repeated id keeps its last level (never two
        // rows the lookup and the saved map would read
        // differently), level 0 removes, levels cap at 255,
        // and an id that is no valid `Identifier` names no
        // enchantment and is dropped. Storing the list raw
        // let a loot hook's duplicate/>255/bare entries reach
        // encode and gameplay reads unnormalised.
        let mut normalized = Levels::new();
        for (id, level) in &levels {
            if let Some(id) =
                crate::native_enchantment_hooks::canonical_enchantment_id(id)
            {
                set_level(&mut normalized, &id, *level);
            }
        }
        let levels = normalized;
        let id = if &*self.item == "minecraft:enchanted_book" {
            "minecraft:stored_enchantments"
        } else {
            "minecraft:enchantments"
        };
        let landed = !levels.is_empty();
        if &*self.item == "minecraft:enchanted_book" {
            self.data_mut().stored_enchantments = levels;
        } else {
            self.data_mut().enchantments = levels;
        }
        if landed {
            self.data_mut().supersede_component_patch(id);
        } else {
            self.data_mut().other.retain(|(k, _)| k != id);
        }
        self.tidy();
    }
    /// `ItemStack.enchant`: upgrade to the higher level. Vanilla's
    /// `EnchantmentHelper.updateEnchantments` returns EMPTY when the component
    /// is absent, so a removal patch makes this a no-op. The id
    /// canonicalises exactly as the read side
    /// ([`Self::enchantment_level`]) and the codec (`read_levels`)
    /// do — a bare `sharpness` is stored `minecraft:sharpness`, so
    /// the level just written is the level read back and encoded;
    /// an id that is no valid `Identifier` names no enchantment
    /// and writes nothing (no component box materialised either).
    pub fn enchant(&mut self, id: &str, level: u32) {
        let Some(id) =
            crate::native_enchantment_hooks::canonical_enchantment_id(id)
        else {
            return;
        };
        if level == 0 {
            // `Mutable.upgrade` at level 0 changes nothing;
            // do not materialise an empty component box for
            // it, or the stack stops comparing equal to a
            // fresh one (`extra: None` vs `Some(default)`).
            return;
        }
        let book = &*self.item == "minecraft:enchanted_book";
        let removal = if book {
            "!minecraft:stored_enchantments"
        } else {
            "!minecraft:enchantments"
        };
        if self
            .data()
            .is_some_and(|data| data.other(removal).is_some())
        {
            return;
        }
        let data = self.data_mut();
        let list = if book {
            &mut data.stored_enchantments
        } else {
            &mut data.enchantments
        };
        upgrade(list, &id, level);
        // The landed levels supersede decode's raw marker
        // for an explicit empty component, as in `set_other`.
        data.supersede_component_patch(if book {
            "minecraft:stored_enchantments"
        } else {
            "minecraft:enchantments"
        });
    }
    #[cfg(test)]
    #[allow(dead_code)]
    fn has_any_enchantments(&self) -> bool {
        !self.enchantments().is_empty() || !self.stored_enchantments().is_empty()
    }
    /// `ItemStack.hasFoil`: an explicit `minecraft:enchantment_glint_override`
    /// component wins, then the item's default override (`item_glint`), then a
    /// `Item.isFoil` (enchantments, or a compass carrying a lodestone tracker).
    /// Stored book enchantments do not count.
    #[cfg(test)]
    #[allow(dead_code)]
    fn has_foil(&self, item_glint: Option<bool>) -> bool {
        let own = self
            .data()
            .and_then(|data| data.other("minecraft:enchantment_glint_override"))
            .and_then(component_bool);
        let removed = self.data().is_some_and(|data| {
            data.other("!minecraft:enchantment_glint_override")
                .is_some()
        });
        let override_glint = own.or(if removed { None } else { item_glint });
        let item_foil = crate::properties::item_foil(
            &self.item,
            self.data()
                .is_some_and(|data| data.other("minecraft:lodestone_tracker").is_some()),
            !self.enchantments().is_empty(),
        );
        crate::properties::foil(override_glint, item_foil)
    }
    #[cfg(test)]
    #[allow(dead_code)]
    fn repair_cost(&self) -> u32 {
        self.data().map_or(0, |d| d.repair_cost)
    }
    pub fn custom_name(&self) -> Option<String> {
        self.data()?.custom_name_plain()
    }
    /// Whether this stack or one of its contents has an identity.
    #[cfg(test)]
    #[allow(dead_code)]
    fn has_provenance(&self) -> bool {
        let mut tracked = false;
        self.visit_provenance(&mut |id| tracked |= id.is_tracked());
        tracked
    }

    /// Visit this item and every stack nested in its components, in
    /// provenance order: container slots, bundle contents, charged
    /// projectiles, then pot decorations (back, left, right, front).
    /// All four nestings carry stack ids through the saved codec's
    /// template recursion, so stopping at container/bundle would
    /// drop a charged arrow's or a sherd's identity (and
    /// `has_provenance` would miss it) while the disk form kept it.
    /// The container/bundle positions come first, unchanged, so
    /// positional ids recorded for those nestings stay put.
    pub fn visit_provenance(&self, visit: &mut impl FnMut(horizon_core::provenance::StackId)) {
        if self.count == 0 {
            return;
        }
        visit(self.stack_id);
        if let Some(data) = self.data() {
            for (_, child) in &data.container {
                child.visit_provenance(visit);
            }
            for child in &data.bundle_contents {
                child.visit_provenance(visit);
            }
            for child in &data.charged {
                child.visit_provenance(visit);
            }
            if let Some(sides) = &data.pot_decorations {
                for child in sides.iter().flatten() {
                    child.visit_provenance(visit);
                }
            }
        }
    }

    /// Edit the identity of each nonempty stack in the same order.
    pub fn edit_provenance(
        &mut self,
        edit: &mut impl FnMut(&mut horizon_core::provenance::StackId),
    ) {
        if self.count == 0 {
            return;
        }
        edit(&mut self.stack_id);
        // Only a stack that holds stacks has ids inside its components: no copy of shared
        // components for the rest. The nestings and their order are
        // `visit_provenance`'s, charged projectiles and pot
        // decorations included, so ids read positionally there land
        // back on the same stacks here.
        let nested = self.extra.as_deref().is_some_and(|d| {
            !d.container.is_empty()
                || !d.bundle_contents.is_empty()
                || !d.charged.is_empty()
                || d.pot_decorations
                    .as_deref()
                    .is_some_and(|sides| sides.iter().any(Option::is_some))
        });
        if nested && let Some(data) = self.extra.as_mut().map(Arc::make_mut) {
            for (_, child) in &mut data.container {
                child.edit_provenance(edit);
            }
            for child in &mut data.bundle_contents {
                child.edit_provenance(edit);
            }
            for child in &mut data.charged {
                child.edit_provenance(edit);
            }
            if let Some(sides) = &mut data.pot_decorations {
                for child in sides.iter_mut().flatten() {
                    child.edit_provenance(edit);
                }
            }
        }
    }

    /// Non-empty slots of a `minecraft:container` component.
    #[cfg(test)]
    #[allow(dead_code)]
    pub(crate) fn container(&self) -> &[(u8, ItemStack)] {
        self.data().map_or(&[], |d| &d.container)
    }
    /// The `minecraft:custom_data` compound if present.
    /// Production caller: `items.rs` loot `match_tool`
    /// custom_data predicate (integrator un-gate 2026-12-18;
    /// the cfg(test) demotion broke that caller).
    pub(crate) fn custom_data(&self) -> Option<&horizon_core::nbt::Compound> {
        match self.data()?.other("minecraft:custom_data")? {
            Tag::Compound(map) => Some(map),
            _ => None,
        }
    }
    /// `ResolvableProfile.name`: a bare profile string or its `name` field.
    #[cfg(test)]
    #[allow(dead_code)]
    fn profile_name(&self) -> Option<String> {
        let profile = self.data()?.other("minecraft:profile")?;
        string(profile).or_else(|| profile.get("name").and_then(string))
    }
    /// `minecraft:item_name` in the current language (`getItemName`'s
    /// component). It stays in the patch as loaded, so a translatable name
    /// saves and reaches clients unchanged; the ominous banner's is modelled
    /// by `ominous_banner` instead.
    #[cfg(test)]
    #[allow(dead_code)]
    pub(crate) fn item_name(&self) -> Option<String> {
        self.item_name_text().map(|name| name.plain())
    }
    /// `getItemName`'s component as text: the stack's own `minecraft:item_name`, else the
    /// item's default where it is not its description id's ([`default_names`]).
    #[cfg(test)]
    #[allow(dead_code)]
    fn item_name_text(&self) -> Option<horizon_client_core::text::Text> {
        match self.data().and_then(|d| d.other("minecraft:item_name")) {
            Some(name) => Some(horizon_client_core::component::name_text(name)),
            None => default_names::of(&self.item),
        }
    }
    pub fn potion(&self) -> Option<&str> {
        self.data().and_then(|d| d.potion.as_deref())
    }
    /// `PotionContents.customEffects` as saved: (id, duration, amplifier). Both
    /// default to 0 like `MobEffectInstance.CODEC`. The amplifier is the
    /// codec's unsigned byte: a saved byte of -1 reads as 255, not 0.
    #[cfg(test)]
    #[allow(dead_code)]
    pub(crate) fn custom_potion_effects(&self) -> Vec<(String, i32, i32)> {
        let Some((_, Tag::List(list))) = self
            .data()
            .and_then(|d| d.potion_extra.iter().find(|(k, _)| k == "custom_effects"))
        else {
            return Vec::new();
        };
        list.iter()
            .filter_map(|e| {
                Some((
                    string(e.get("id")?)?,
                    e.get("duration").and_then(codec_int).unwrap_or(0),
                    e.get("amplifier")
                        .and_then(horizon_world::datafix::dynamic::as_number)
                        .map_or(0, |n| i32::from(n.byte_value() as u8)),
                ))
            })
            .collect()
    }
    /// `getOrDefault(DataComponents.POTION_DURATION_SCALE, 1.0F)` with the
    /// item's prototype default: 0.125 for a tipped arrow, 0.25 for a
    /// lingering potion, else 1. A removal patch leaves the lookup empty and
    /// the call's own 1.0 default applies.
    #[cfg(test)]
    #[allow(dead_code)]
    pub(crate) fn potion_duration_scale(&self) -> f32 {
        if self
            .data()
            .is_some_and(|d| d.other("!minecraft:potion_duration_scale").is_some())
        {
            return 1.0;
        }
        match self
            .data()
            .and_then(|d| d.other("minecraft:potion_duration_scale"))
        {
            Some(Tag::Float(bits)) => f32::from_bits(*bits),
            Some(Tag::Double(bits)) => f64::from_bits(*bits) as f32,
            Some(t) if codec_int(t).is_some() => codec_int(t).unwrap_or(1) as f32,
            _ => match &*self.item {
                "minecraft:tipped_arrow" => 0.125,
                "minecraft:lingering_potion" => 0.25,
                _ => 1.0,
            },
        }
    }
    pub(crate) fn with_potion(mut self, potion: &str) -> Self {
        // `SetPotionFunction`'s id is a `Holder<Potion>`
        // `Identifier`, canonicalised exactly as `enchant`
        // canonicalises its id: a bare `water` is stored
        // `minecraft:water`, so the potion just written is
        // the one `potion()` and encode read back; an id
        // that is no valid `Identifier` names no potion and
        // writes nothing (no component box materialised).
        let Some(potion) = canonical_holder_id(potion) else {
            return self;
        };
        let data = self.data_mut();
        data.potion = Some(potion);
        // Landing the component supersedes an earlier
        // removal patch and decode's raw marker for an
        // explicit empty `potion_contents` (one entry per
        // type, as in `set_other`), so encode never emits
        // the potion beside `!minecraft:potion_contents`.
        data.supersede_component_patch("minecraft:potion_contents");
        self
    }
    /// `ItemStack.isSameItemSameComponents`.
    pub fn same_item_same_components(&self, other: &Self) -> bool {
        self.item == other.item && self.damage == other.damage && self.data() == other.data()
    }
    /// Hash candidates for `same_item_same_components`. Confirm a match with
    /// that comparison, since fingerprints can collide.
    pub(crate) fn hash_item_and_components(&self, state: &mut impl Hasher) {
        self.item.hash(state);
        self.damage.hash(state);
        self.extra.hash(state);
    }

    /// `ItemStack.matches`: the same item, count and components.
    pub(crate) fn matches(&self, other: &Self) -> bool {
        self.count == other.count && self.same_item_same_components(other)
    }
    /// `matches` apart from the wear: the same item, count and components but for the damage.
    /// What a worn stack's attribute modifiers read (the item, its `attribute_modifiers`, its
    /// enchantments) never depends on the durability, so equipment whose stacks match this
    /// way needs no new modifiers.
    #[cfg(test)]
    #[allow(dead_code)]
    pub(crate) fn matches_ignoring_damage(&self, other: &Self) -> bool {
        self.count == other.count && self.item == other.item && self.same_extra(other)
    }
    /// Check that a reloaded stack retains this stack's persistent data.
    #[cfg(test)]
    #[allow(dead_code)]
    pub(crate) fn matches_saved(&self, saved: &Self) -> bool {
        if self.count != saved.count || self.damage != saved.damage {
            return false;
        }
        if self.same_item_same_components(saved) {
            return true;
        }
        let mut planned = self.clone();
        let mut saved = saved.clone();
        normalize_saved_stack(&mut planned);
        normalize_saved_stack(&mut saved);
        planned.same_item_same_components(&saved)
    }

    /// `getOrDefault(DataComponents.ATTRIBUTE_MODIFIERS)`: the stack's own
    /// `attribute_modifiers` component when it has one (none at all when it
    /// removed the component), else its item type's. Borrowed unless the stack
    /// has its own list.
    pub fn default_attribute_modifiers<'a>(
        &self,
        items: &'a crate::items::Items,
    ) -> std::borrow::Cow<'a, [ModifierRow]> {
        self.default_attribute_modifiers_or(items.get(&self.item).map_or(&[], |i| &i.modifiers))
    }
    /// `default_attribute_modifiers` with the item type's list given: `default`.
    pub fn default_attribute_modifiers_or<'a>(
        &self,
        default: &'a [ModifierRow],
    ) -> std::borrow::Cow<'a, [ModifierRow]> {
        use std::borrow::Cow;
        if let Some(data) = self.data() {
            if data.other("!minecraft:attribute_modifiers").is_some() {
                return Cow::Borrowed(&[]);
            }
            if let Some(tag) = data.other("minecraft:attribute_modifiers") {
                return Cow::Owned(modifier_rows(tag));
            }
        }
        Cow::Borrowed(default)
    }
    /// `ItemStack.transmuteCopy`: another item keeping every component.
    #[cfg(test)]
    #[allow(dead_code)]
    fn transmute(&self, item: &str, count: u32) -> Self {
        let mut stack = Self {
            item: Arc::from(item),
            count,
            ..self.clone()
        };
        stack.tidy();
        stack
    }
}
/// A registry holder id (`minecraft:potion_contents.potion`,
/// a `suspicious_stew_effects` entry's effect) in its
/// canonical `Identifier` form (bare defaults to the
/// `minecraft` namespace, as the codec's holder lookup
/// reads it), or `None` when it is no valid `Identifier`
/// and names no holder. The one spelling every writer and
/// the decode store, so a bare `water` from a loot
/// `set_potion` or a stored patch is the same potion
/// `potion()` reports and encode writes as the namespaced
/// form beside it.
fn canonical_holder_id(id: &str) -> Option<Arc<str>> {
    horizon_client_core::identifier::normalize_id(id).map(Arc::from)
}

/// `ItemEnchantments.getLevel`: `id`'s level in `list` (0 when absent).
fn level_in(list: &[(Arc<str>, u32)], id: &str) -> u32 {
    list.iter().find(|(e, _)| &**e == id).map_or(0, |(_, l)| *l)
}
/// `ItemEnchantments.Mutable.upgrade`.
fn upgrade(list: &mut Levels, id: &str, level: u32) {
    // ItemEnchantments.Mutable.upgrade: Math.min(level, 255).
    put_level(list, id, level.min(255), true);
}

/// The one `ItemEnchantments.Mutable` write both `upgrade` (keep
/// the higher level) and `set` (replace; level 0 removes) share:
/// find-or-push by exact id, never a second row for one id. A
/// list already repeating the id (the vectors are public, so a
/// caller can land two rows for one id; decode collapses its
/// own, see `read_levels`) collapses to the first row on
/// write: updating only
/// that row left the stale duplicate behind it, and the saved
/// compound — a map, last row wins — then kept the stale level
/// the lookup no longer reported. `upgrade` keeps the highest
/// level any row held, as the map it models would.
fn put_level(list: &mut Levels, id: &str, level: u32, keep_higher: bool) {
    if level == 0 {
        if !keep_higher {
            list.retain(|(e, _)| &**e != id);
        }
        return;
    }
    let Some(first) = list.iter().position(|(e, _)| &**e == id) else {
        list.push((Arc::from(id), level));
        return;
    };
    if !list[first + 1..].iter().any(|(e, _)| &**e == id) {
        let kept = &mut list[first].1;
        *kept = if keep_higher { (*kept).max(level) } else { level };
        return;
    }
    let kept = if keep_higher {
        list.iter()
            .filter(|(e, _)| &**e == id)
            .map(|(_, l)| *l)
            .max()
            .unwrap_or(level)
            .max(level)
    } else {
        level
    };
    let mut seen = false;
    list.retain_mut(|(e, l)| {
        if &**e != id {
            return true;
        }
        if seen {
            return false;
        }
        seen = true;
        *l = kept;
        true
    });
}
/// `ItemEnchantments.Mutable.set` (level 0 removes). Production
/// caller: `ItemStack::set_crafting_enchantments` above, reached
/// from `items.rs::apply_loot` when a loot hook rewrites a stack's
/// enchantments; it decides the stored component (one row per id,
/// last level wins, 255 cap) that encode and gameplay reads see.
fn set_level(list: &mut Levels, id: &str, level: u32) {
    // ItemEnchantments.Mutable.set: Math.min(level, 255).
    put_level(list, id, level.min(255), false);
}

fn levels_tag(levels: &Levels) -> Tag {
    Tag::compound(levels.iter().map(|(id, l)| (&**id, Tag::Int(*l as i32))))
}
/// A `Codec.INT` field over `NbtOps`: any numeric tag reads
/// through `Number.intValue` (floats truncate, a long
/// wraps), a non-numeric tag is no value. The one reader
/// every modelled int field decodes through
/// (`repair_cost`, container `slot`, book `generation`,
/// wider `flight_duration`, `map_post_processing`), as
/// `map_id` and the ominous amplifier already did; the
/// integer-tags-only reader it replaces zeroed or
/// dropped those fields when a command, loot table or
/// datafix wrote them as floats.
fn codec_int(t: &Tag) -> Option<i32> {
    crate::properties::component_int(t)
}
fn string(t: &Tag) -> Option<String> {
    match t {
        Tag::String(s) => Some(s.to_string_lossy()),
        _ => None,
    }
}
/// `Fireworks.flightDuration` as saved: an unsigned byte
/// (`components_tag_inner` writes `Tag::Byte(flight as i8)`,
/// the datafix writes the same form), so a saved byte of
/// -56 is duration 200, not a negative the clamp turns
/// into 0 — reading it signed made every duration past
/// 127 vanish on the encode/decode round trip the save
/// itself performs. Wider numeric tags keep the clamp.
fn flight_duration(t: Option<&Tag>) -> u8 {
    match t {
        Some(Tag::Byte(v)) => *v as u8,
        _ => t.and_then(codec_int).unwrap_or(0).clamp(0, 255) as u8,
    }
}
/// `MapPostProcessing` from its component: the enum has
/// exactly two values, `lock` (0) and `scale` (1), in the
/// string form the codec writes and the ordinal form a
/// live patch may carry (`Codec.INT` truncation, as
/// wave-7 pinned: `0.9f` is lock). Anything else — a
/// bogus/case-mismatched string, an ordinal outside
/// 0..=1, a non-numeric tag — is a value the codec
/// refuses, so it models nothing instead of fabricating
/// `scale` (every non-`lock` string) or clamping an
/// out-of-range ordinal onto lock/scale.
fn map_post_processing_from_tag(t: Option<&Tag>) -> Option<u8> {
    match t {
        Some(Tag::String(s)) => match s.to_string_lossy().as_str() {
            "lock" => Some(0),
            "scale" => Some(1),
            _ => None,
        },
        Some(t) => codec_int(t)
            .filter(|v| (0..=1).contains(v))
            .map(|v| v as u8),
        None => None,
    }
}
/// The persistent `ItemEnchantments` codec uses integer levels in 1..=255.
/// `TagValueInput.read` keeps the partial map when an entry fails decoding:
/// an out-of-range level and a key that is no `Identifier` alike drop
/// only their entry. Keys canonicalise through `canonical_holder_id`
/// (bare `knockback` is `minecraft:knockback`, as the potion/stew
/// holders do), never a blind prefix that would land `Sharpness` as
/// the unmatchable `minecraft:Sharpness`. Two spellings of one id
/// (`sharpness` beside `minecraft:sharpness`) are one map entry:
/// they collapse to one row keeping the last level in compound
/// iteration order, the level the saved compound already kept —
/// two rows left the lookup reading the first level while encode
/// saved the last.
fn read_levels(t: Option<&Tag>) -> Levels {
    let Some(Tag::Compound(map)) = t else {
        return Vec::new();
    };
    // Pre-1.21.5 worlds wrap the map in {levels: {...}}.
    let map = match map.get(&JavaString::from("levels")) {
        Some(Tag::Compound(inner)) => inner,
        _ => map,
    };
    // The keys are enchantment Identifiers: `knockback` is `minecraft:knockback`.
    // A repeat is only possible when some key canonicalised:
    // all-canonical keys are distinct map keys already, so the
    // common list pays no collapse scan or index.
    let mut canonicalised = false;
    let levels: Levels = map
        .iter()
        .filter_map(|(k, v)| {
            let level = horizon_world::datafix::dynamic::as_number(v)?.int_value();
            if !(1..=255).contains(&level) {
                return None;
            }
            let key = k.to_string_lossy();
            let id = canonical_holder_id(&key)?;
            canonicalised |= &*id != &*key;
            Some((id, level as u32))
        })
        .collect();
    if !canonicalised {
        return levels;
    }
    // First-row position, last level wins (the saved map's
    // winner), indexed so a crafted long list stays linear.
    let mut first_at: std::collections::HashMap<Arc<str>, usize> =
        std::collections::HashMap::new();
    let mut collapsed: Levels = Vec::with_capacity(levels.len());
    for (id, level) in levels {
        match first_at.get(&*id) {
            Some(&at) => collapsed[at].1 = level,
            None => {
                first_at.insert(id.clone(), collapsed.len());
                collapsed.push((id, level));
            }
        }
    }
    collapsed
}
/// `SuspiciousStewEffects.CODEC` entries: each entry's effect
/// holder id canonicalised (`canonical_holder_id`, as the
/// potion holder is; an id that is no `Identifier` drops the
/// entry) and its `duration` — absent is the codec default
/// 160, present is `Codec.INT` over any numeric tag
/// (`Number.intValue`, so a float truncates) and a
/// non-numeric duration drops the entry instead of
/// defaulting. Entries with no id drop too.
fn stew_effects_from_tag(t: Option<&Tag>) -> Vec<(Arc<str>, i32)> {
    let Some(Tag::List(list)) = t else {
        return Vec::new();
    };
    list.iter()
        .filter_map(|e| {
            let id = canonical_holder_id(&e.get("id").and_then(string)?)?;
            let duration = match e.get("duration") {
                None => 160,
                Some(value) => {
                    horizon_world::datafix::dynamic::as_number(value)?.int_value()
                }
            };
            Some((id, duration))
        })
        .collect()
}
/// `ItemContainerContents` entries: the non-empty slots of
/// its 256-slot array. A `slot` is the codec's
/// `intRange(0, 255)` over `Codec.INT` (a float truncates,
/// wave-7): outside that range the entry drops instead of
/// clamping onto slot 0/255, where it would collide with
/// that slot's own stack. Two entries for one slot are one
/// array cell: they collapse to one row at the first
/// entry's position keeping the last stack, as the array
/// write leaves it — two rows saved both and a destroyed
/// container dropped both. An entry whose item does not
/// decode drops alone, leaving an earlier entry for its
/// slot standing.
fn container_slots_from_tag(
    t: Option<&Tag>,
    template: impl Fn(&Tag) -> Option<ItemStack>,
) -> Vec<(u8, ItemStack)> {
    let Some(Tag::List(list)) = t else {
        return Vec::new();
    };
    let mut slots: Vec<(u8, ItemStack)> = Vec::new();
    // First row per slot, indexed by the slot itself: a
    // crafted long list stays linear without a hash map.
    let mut row_at = [usize::MAX; 256];
    for entry in list {
        let Some(slot) = entry
            .get("slot")
            .and_then(codec_int)
            .filter(|slot| (0..=255).contains(slot))
        else {
            continue;
        };
        let Some(stack) = entry.get("item").and_then(&template) else {
            continue;
        };
        match row_at[slot as usize] {
            usize::MAX => {
                row_at[slot as usize] = slots.len();
                slots.push((slot as u8, stack));
            }
            row => slots[row].1 = stack,
        }
    }
    slots
}
/// A text component as stored by vanilla: a plain string or `{"text": ...}`.
/// A `Filterable<String/Component>`: the value itself or `{raw: value}`.
/// `ComponentSerialization.CODEC`'s short form: a plain text component with
/// no style and no siblings is written as its string.
fn plain_component(t: &Tag) -> Tag {
    if let Tag::Compound(c) = t
        && let Some(text @ Tag::String(_)) = c.get(&"text".into())
        && c.iter().all(|(k, v)| {
            k.to_string_lossy() == "text"
                || (k.to_string_lossy() == "type"
                    && matches!(v, Tag::String(s) if s.to_string_lossy() == "text"))
        })
    {
        return text.clone();
    }
    t.clone()
}
/// `WrittenBookContent.CODEC`: the title and author as `Filterable` values,
/// the pages (each `{raw: component}`), the generation when it is not 0 and
/// the resolved flag when it is set.
fn written_book_tag(w: &WrittenBook) -> Tag {
    // Filterable values are saved as {raw: ..}, with the filtered
    // half alongside when there is one (`Filterable.codec`'s record
    // form, as the writable book already writes it).
    let filterable = |t: Tag, filtered: Option<Tag>| match filtered {
        Some(filtered) => Tag::compound([("raw", t), ("filtered", filtered)]),
        None => Tag::compound([("raw", t)]),
    };
    let filtered_at = |i: usize| {
        w.page_filtered.get(i).and_then(Clone::clone)
    };
    let pages = if w.page_tags.len() == w.pages.len() {
        w.page_tags
            .iter()
            .cloned()
            .enumerate()
            .map(|(i, t)| filterable(t, filtered_at(i)))
            .collect()
    } else {
        w.pages
            .iter()
            .enumerate()
            .map(|(i, p)| {
                filterable(Tag::String(p.as_str().into()), filtered_at(i))
            })
            .collect()
    };
    let mut fields = vec![
        (
            "title",
            filterable(
                Tag::String(w.title.as_str().into()),
                w.title_filtered
                    .as_ref()
                    .map(|f| Tag::String(f.as_str().into())),
            ),
        ),
        ("author", Tag::String(w.author.as_str().into())),
    ];
    // `optionalFieldOf("pages", List.of())`: no pages, no field.
    if !w.pages.is_empty() {
        fields.push(("pages", Tag::List(pages)));
    }
    if w.generation != 0 {
        fields.push(("generation", Tag::Int(i32::from(w.generation))));
    }
    if w.resolved {
        fields.push(("resolved", Tag::Byte(1)));
    }
    Tag::compound(fields)
}

/// `WrittenBookContent` from its component: the title and author (a
/// `Filterable`'s raw text), the generation and the pages, whose component
/// tags are kept apart from their plain text for click events.
/// `None` when a present `generation` is no `intRange(0, 3)`
/// value (non-numeric, or outside the four copy tiers after
/// `Codec.INT` truncation): the codec refuses that book
/// whole, so the caller models nothing and decode's raw
/// marker keeps the component present verbatim, instead of
/// clamping it onto a tier nobody wrote.
fn written_book_from_tag(b: &Tag) -> Option<WrittenBook> {
    let generation = match b.get("generation") {
        None => 0,
        Some(value) => codec_int(value).filter(|v| (0..=3).contains(v))? as u8,
    };
    // One pass, so the three page lists stay aligned: a page with
    // no raw text is dropped whole. Reading `pages` with
    // `filter_map` and `page_tags` with `map` left the tags one
    // longer than the pages, which made `written_book_tag` fall
    // back to plain strings (click events lost) and `resolve`
    // refuse the book outright.
    let mut pages = Vec::new();
    let mut page_tags = Vec::new();
    let mut page_filtered = Vec::new();
    if let Some(Tag::List(list)) = b.get("pages") {
        for p in list {
            let Some(text) = filterable_text(p) else {
                continue;
            };
            pages.push(text);
            page_tags.push(plain_component(p.get("raw").unwrap_or(p)));
            // The filtered half is a component too; one that is
            // not text is no filtered page, not a kept payload.
            page_filtered.push(
                p.get("raw")
                    .and_then(|_| p.get("filtered"))
                    .filter(|f| read_text(f).is_some())
                    .map(plain_component),
            );
        }
    }
    if page_filtered.iter().all(Option::is_none) {
        page_filtered.clear();
    }
    Some(WrittenBook {
        title: b.get("title").and_then(filterable_text).unwrap_or_default(),
        title_filtered: b
            .get("title")
            .and_then(|t| t.get("filtered"))
            .and_then(read_text),
        author: b.get("author").and_then(string).unwrap_or_default(),
        generation,
        pages,
        page_tags,
        page_filtered,
        resolved: b.get("resolved").and_then(component_bool).unwrap_or(false),
    })
}

/// `WrittenBookContent.resolvePage`: the page's component with its selectors
/// and scores replaced by the text they name, recursing into `extra` and
/// `with`, and into a `show_text` hover's contents
/// (`ComponentUtils.resolveStyle` resolves the hover's text too).
fn resolve_page_tag(tag: &Tag, text: &mut impl FnMut(&Tag) -> Option<String>) -> Tag {
    // A component list resolves element by element (also inside a hover).
    if let Tag::List(list) = tag {
        return Tag::List(list.iter().map(|t| resolve_page_tag(t, text)).collect());
    }
    let Tag::Compound(c) = tag else {
        return tag.clone();
    };
    // A selector/score this node resolves to its text in place: its other
    // fields (style, siblings) stay and resolve below, as
    // `ComponentUtils.resolve` keeps the resolved component's style and
    // children.
    let mut out = c.clone();
    if let Some(resolved) = text(tag) {
        for key in ["selector", "score", "nbt"] {
            out.remove(&key.into());
        }
        out.insert("text".into(), Tag::String(resolved.as_str().into()));
    }
    for key in ["extra", "with"] {
        if let Some(Tag::List(list)) = out.get(&key.into()) {
            let list = list.iter().map(|t| resolve_page_tag(t, text)).collect();
            out.insert(key.into(), Tag::List(list));
        }
    }
    if let Some(hover) = out.get(&"hover_event".into()).cloned()
        && let Tag::Compound(mut hover) = hover
        && hover
            .get(&"action".into())
            .is_some_and(|a| a == &Tag::String("show_text".into()))
    {
        for key in ["value", "contents"] {
            if let Some(value) = hover.get(&key.into()).cloned() {
                hover.insert(key.into(), resolve_page_tag(&value, text));
            }
        }
        out.insert("hover_event".into(), Tag::Compound(hover));
    }
    Tag::Compound(out)
}

impl WrittenBook {
    /// `WrittenBookContent.resolve` and `markResolved`: every page's
    /// selectors and scores become their text, and the book is marked
    /// resolved. A page whose resolved text passes `WrittenBookContent`'s
    /// 32767-character limit (`resolvePage`) cancels the resolution, and the
    /// book is only marked resolved. True when the pages were rewritten.
    #[cfg(test)]
    #[allow(dead_code)]
    pub(crate) fn resolve(&mut self, mut text: impl FnMut(&Tag) -> Option<String>) -> bool {
        if self.resolved {
            return false;
        }
        self.resolved = true;
        if self.page_tags.len() != self.pages.len() {
            return false;
        }
        let mut pages = Vec::with_capacity(self.pages.len());
        let mut tags = Vec::with_capacity(self.page_tags.len());
        // `Filterable.map` resolves the filtered half with the raw
        // one; leaving it raw would keep a live selector in the
        // filtered page of a book now marked resolved.
        let mut filtered = Vec::with_capacity(self.page_filtered.len());
        for (i, tag) in self.page_tags.iter().enumerate() {
            let resolved = resolve_page_tag(tag, &mut text);
            let plain = horizon_client_core::component::name_text(&resolved).plain();
            if plain.chars().count() > 32767 {
                return false;
            }
            pages.push(plain);
            tags.push(resolved);
            if !self.page_filtered.is_empty() {
                let resolved_filtered = match self.page_filtered.get(i) {
                    Some(Some(f)) => {
                        let resolved = resolve_page_tag(f, &mut text);
                        let plain =
                            horizon_client_core::component::name_text(&resolved).plain();
                        if plain.chars().count() > 32767 {
                            return false;
                        }
                        Some(resolved)
                    }
                    _ => None,
                };
                filtered.push(resolved_filtered);
            }
        }
        self.pages = pages;
        self.page_tags = tags;
        self.page_filtered = filtered;
        true
    }
}

fn filterable_text(t: &Tag) -> Option<String> {
    match t.get("raw") {
        Some(raw) => read_text(raw),
        None => read_text(t),
    }
}
/// `WritableBookContent`'s pages from its component: every `Filterable`
/// page's raw text and its filtered variant when it has one (a plain string
/// page, or `{raw: ..}` with no `filtered`, has none). Pages with no raw
/// text are dropped, with their filtered half.
fn writable_pages_from_tag(b: &Tag) -> (Vec<String>, Vec<Option<String>>) {
    let Some(Tag::List(pages)) = b.get("pages") else {
        return (Vec::new(), Vec::new());
    };
    let pairs: Vec<(String, Option<String>)> = pages
        .iter()
        .filter_map(|p| {
            let raw = filterable_text(p)?;
            let filtered = p.get("filtered").and_then(read_text);
            Some((raw, filtered))
        })
        .collect();
    let filtered = normalized_writable_filtered(
        pairs.iter().map(|(_, filtered)| filtered.clone()).collect(),
        pairs.len(),
    );
    (pairs.into_iter().map(|(raw, _)| raw).collect(), filtered)
}
fn read_text(t: &Tag) -> Option<String> {
    match t {
        Tag::String(s) => Some(s.to_string_lossy()),
        // A component's root `text` may be empty with the visible words in
        // `extra` (every legacy display name ViaVersion produces looks like
        // this), so flatten the whole component instead of reading one key.
        // ComponentSerialization.CODEC also takes a list (its first element
        // styling the rest), as servers behind ViaVersion send book pages.
        Tag::Compound(_) | Tag::List(_) => {
            Some(horizon_client_core::component::name_text(t).plain())
        }
        _ => None,
    }
}

/// `Component.tryCollapseToString`: `ComponentSerialization.CODEC` writes
/// plain text with no style and no siblings as a bare string.
fn collapsed_text(tag: Tag) -> Tag {
    if let Tag::Compound(map) = &tag
        && let Some(Tag::String(text)) = tag.get("text")
        && map
            .iter()
            .all(|(key, value)| match key.to_string_lossy().as_str() {
                "text" => true,
                "type" => matches!(value, Tag::String(s) if s.to_string_lossy() == "text"),
                "extra" => matches!(value, Tag::List(l) if l.is_empty()),
                _ => false,
            })
    {
        return Tag::String(text.clone());
    }
    tag
}

/// A `FireworkExplosion` as vanilla's codec writes it (defaults omitted).
fn explosion_tag(e: &crate::firework::FireworkExplosion) -> Tag {
    let colors = |c: &[u32]| Tag::List(c.iter().map(|c| Tag::Int(*c as i32)).collect());
    let mut fields = vec![("shape", Tag::String(e.shape.name().into()))];
    if !e.colors.is_empty() {
        fields.push(("colors", colors(&e.colors)));
    }
    if !e.fade.is_empty() {
        fields.push(("fade_colors", colors(&e.fade)));
    }
    if e.trail {
        fields.push(("has_trail", Tag::Byte(1)));
    }
    if e.twinkle {
        fields.push(("has_twinkle", Tag::Byte(1)));
    }
    Tag::compound(fields)
}
fn explosion_from(e: &Tag) -> crate::firework::FireworkExplosion {
    let ints = |t: Option<&Tag>| match t {
        Some(Tag::IntArray(v)) => v.iter().map(|c| *c as u32).collect(),
        Some(Tag::ByteArray(v)) => v.iter().map(|&c| i32::from(c as i8) as u32).collect(),
        Some(Tag::LongArray(v)) => v.iter().map(|&c| c as i32 as u32).collect(),
        Some(Tag::List(v)) => v
            .iter()
            .filter_map(crate::properties::component_int)
            .map(|c| c as u32)
            .collect(),
        _ => Vec::new(),
    };
    crate::firework::FireworkExplosion {
        shape: crate::firework::FireworkShape::from_name(
            e.get("shape")
                .and_then(string)
                .as_deref()
                .map_or("small_ball", |s| s.strip_prefix("minecraft:").unwrap_or(s)),
        ),
        colors: ints(e.get("colors")),
        fade: ints(e.get("fade_colors")),
        trail: e.get("has_trail").and_then(component_bool).unwrap_or(false),
        twinkle: e
            .get("has_twinkle")
            .and_then(component_bool)
            .unwrap_or(false),
    }
}
/// An `ItemStackTemplate`: `{id, count?, components?}`.
fn template_tag(stack: &ItemStack, disk: bool) -> Tag {
    let mut entries = vec![("id", Tag::String((&*stack.item).into()))];
    if stack.count != 1 {
        entries.push(("count", Tag::Int(stack.count as i32)));
    }
    if let Some(components) = encode_saved_components(stack, disk) {
        entries.push(("components", components));
    }
    crate::item_nbt::encode_stack_id(&mut entries, stack.stack_id, disk);
    Tag::compound(entries)
}
/// The pot prototype's decorations: a brick on every side.
fn all_bricks(sides: &[Option<ItemStack>; 4]) -> bool {
    sides.iter().all(|s| {
        s.as_ref()
            .is_some_and(|s| &*s.item == "minecraft:brick" && s.count == 1 && s.extra.is_none())
    })
}
/// Decodes an `ItemStackTemplate` (an id string, or `{id, count, components}`), as
/// brewing outputs and `show_item` hover events carry it; `None` when it doesn't decode.
fn template_from(tag: &Tag) -> Option<ItemStack> {
    decode_template(tag, false)
}

fn decode_template(tag: &Tag, disk: bool) -> Option<ItemStack> {
    use horizon_world::datafix::dynamic::namespaced;

    match tag {
        Tag::String(id) => Some(ItemStack::new(&namespaced(&id.to_string_lossy()), 1)),
        _ => {
            let id = namespaced(&tag.get("id").and_then(string)?);
            // `ItemStackTemplate.CODEC`: `count` is `ExtraCodecs.intRange(1, 99)`, so a
            // template outside it does not decode. Absent is the
            // field's default of 1; present, it is `Codec.INT`
            // over `NbtOps`, which reads any numeric tag through
            // `Number.intValue` (floats truncate) and refuses a
            // non-numeric one whole — neither defaults to 1.
            let count = match tag.get("count") {
                None => 1,
                Some(value) => horizon_world::datafix::dynamic::as_number(value)?.int_value(),
            };
            if !(1..=99).contains(&count) {
                return None;
            }
            let (damage, extra) = decode_stack_components(&id, tag.get("components"), disk);
            Some(ItemStack {
                item: Arc::from(id.as_str()),
                count: count as u32,
                damage,
                extra,
                stack_id: crate::item_nbt::decode_stack_id(tag, disk),
            })
        }
    }
}
/// The stack a `show_item` hover event holds (`HoverEvent.ShowItem`): its
/// `{id, count?, components?}` object.
#[cfg(test)]
pub(crate) fn stack_from_hover(event: &serde_json::Value) -> Option<ItemStack> {
    template_from(&horizon_client_core::scoreboard::json_to_tag(event))
}
/// Sorted-key, type-annotated text of a tag (the differential harnesses
/// print the same form from the vanilla side).
#[cfg(test)]
pub(crate) fn canon_tag(tag: &Tag) -> String {
    fn list(out: &mut String, prefix: &str, items: impl Iterator<Item = String>) {
        out.push_str(prefix);
        out.push_str(&items.collect::<Vec<_>>().join(","));
        out.push(']');
    }
    fn go(tag: &Tag, out: &mut String) {
        use std::fmt::Write as _;
        match tag {
            Tag::End => {}
            Tag::Byte(v) => write!(out, "{v}b").unwrap(),
            Tag::Short(v) => write!(out, "{v}s").unwrap(),
            Tag::Int(v) => write!(out, "{v}").unwrap(),
            Tag::Long(v) => write!(out, "{v}L").unwrap(),
            Tag::Float(v) => write!(out, "{}f", f32::from_bits(*v)).unwrap(),
            Tag::Double(v) => write!(out, "{}d", f64::from_bits(*v)).unwrap(),
            Tag::String(s) => write!(
                out,
                "\"{}\"",
                s.to_string_lossy()
                    .replace('\\', "\\\\")
                    .replace('"', "\\\"")
            )
            .unwrap(),
            Tag::ByteArray(v) => list(out, "[B;", v.iter().map(|b| (*b as i8).to_string())),
            Tag::IntArray(v) => list(out, "[I;", v.iter().map(i32::to_string)),
            Tag::LongArray(v) => list(out, "[L;", v.iter().map(i64::to_string)),
            Tag::List(items) => {
                out.push('[');
                for (i, t) in items.iter().enumerate() {
                    if i > 0 {
                        out.push(',');
                    }
                    go(t, out);
                }
                out.push(']');
            }
            Tag::Compound(map) => {
                let mut keys: Vec<(String, &Tag)> =
                    map.iter().map(|(k, v)| (k.to_string_lossy(), v)).collect();
                keys.sort_by(|a, b| a.0.cmp(&b.0));
                out.push('{');
                for (i, (k, v)) in keys.into_iter().enumerate() {
                    if i > 0 {
                        out.push(',');
                    }
                    out.push_str(&k);
                    out.push(':');
                    go(v, out);
                }
                out.push('}');
            }
        }
    }
    let mut out = String::new();
    go(tag, &mut out);
    out
}
/// `canon_tag` of a stack as `ItemStack.CODEC` writes it; "-" for none.
#[cfg(test)]
#[allow(dead_code)]
fn canon_stack(stack: Option<&ItemStack>) -> String {
    stack.map_or_else(
        || "-".to_owned(),
        |s| canon_tag(&crate::item_nbt::item_to_nbt(s)),
    )
}
/// The stack of an SNBT `ItemStack.CODEC` compound; None for "-".
#[cfg(test)]
pub(crate) fn parse_stack(snbt: &str) -> Result<Option<ItemStack>, String> {
    if snbt == "-" {
        return Ok(None);
    }
    let (tag, _) = horizon_core::nbt::parse_snbt(snbt)?;
    Ok(crate::item_nbt::item_from_nbt(&tag))
}
/// `parse_stack` against the owning game's item prototypes (`item_from_nbt_in`).
#[cfg(test)]
#[allow(dead_code)]
fn parse_stack_in(
    snbt: &str,
    prototypes: &std::collections::HashMap<String, horizon_core::nbt::Compound>,
) -> Result<Option<ItemStack>, String> {
    if snbt == "-" {
        return Ok(None);
    }
    let (tag, _) = horizon_core::nbt::parse_snbt(snbt)?;
    Ok(crate::item_nbt::item_from_nbt_in(&tag, prototypes))
}
/// `MapDecorations.Entry.CODEC`: a bare type ID uses the default resource namespace.
/// Keep preserved entry keys and numeric tags intact; this is not registry validation.
fn canonical_other_component(id: &str, tag: &Tag) -> Tag {
    let mut value = tag.clone();
    if id == "minecraft:map_decorations"
        && let Tag::Compound(entries) = &mut value
    {
        for entry in entries.values_mut() {
            if let Some(Tag::String(kind)) = entry.get_mut("type") {
                let text = kind.to_string_lossy();
                if !text.is_empty()
                    && !text.contains(':')
                    && let Ok(id) = horizon_core::identifier::Identifier::parse(&text)
                {
                    *kind = id.to_string().as_str().into();
                }
            }
        }
    }
    // Codec defaults are elided on encode: an empty `death_effects` list
    // and an attribute modifier's default `slot:"any"`.
    match id {
        "minecraft:death_protection" => {
            if let Tag::Compound(fields) = &mut value
                && matches!(fields.get(&JavaString::from("death_effects")), Some(Tag::List(effects)) if effects.is_empty())
            {
                fields.remove(&JavaString::from("death_effects"));
            }
        }
        "minecraft:attribute_modifiers" => {
            // Both the compound form and the retained bare-list form elide it.
            let modifiers = match &mut value {
                Tag::Compound(fields) => fields.get_mut(&JavaString::from("modifiers")),
                list @ Tag::List(_) => Some(list),
                _ => None,
            };
            if let Some(Tag::List(modifiers)) = modifiers {
                for modifier in modifiers.iter_mut() {
                    if let Some(Tag::String(slot)) = modifier.get("slot")
                        && slot.to_string_lossy() == "any"
                        && let Tag::Compound(entry) = modifier
                    {
                        entry.remove(&JavaString::from("slot"));
                    }
                }
            }
        }
        _ => {}
    }
    value
}
/// The saved `DataComponentPatch.CODEC` compound, or None when default.
/// A filled map's empty decorations equal its prototype (`Items.mapProperties`).
#[cfg(test)]
pub(crate) fn encode_components(stack: &ItemStack) -> Option<Tag> {
    encode_saved_components(stack, false)
}

/// Only a saved item record propagates its disk scope to nested item records.
pub(crate) fn encode_saved_components(stack: &ItemStack, disk: bool) -> Option<Tag> {
    encode_stack_components(stack, true, disk)
}

/// Encode the extra patch for a snapshot whose typed scalar already carries damage.
/// This uses the same component codec and canonicalization as persistent stacks.
pub fn encode_extra_components(stack: &ItemStack) -> Option<Tag> {
    encode_stack_components(stack, false, false)
}

fn encode_stack_components(stack: &ItemStack, include_damage: bool, disk: bool) -> Option<Tag> {
    let mut components = components_tag_inner(stack.damage, stack.data(), include_damage, disk)?;
    if let Some(Tag::List(effects)) = components
        .get_mut("minecraft:potion_contents")
        .and_then(|potion| potion.get_mut("custom_effects"))
    {
        canonical_effect_icons(effects);
    }
    if let Some(tracker) = components.get_mut("minecraft:lodestone_tracker") {
        canonical_lodestone_tracker(tracker);
    }
    if let Some(key) = elided_prototype_key(&stack.item)
        && components
            .get(key)
            .is_some_and(|value| is_prototype_patch(key, value))
        && let Tag::Compound(entries) = &mut components
    {
        entries.remove(&JavaString::from(key));
        if entries.is_empty() {
            return None;
        }
    }
    Some(components)
}

/// The icon follows show_particles when omitted. Its default is true.
/// `show_particles` is a boolean codec field, so it reads as one
/// (`component_bool`): a float `0.0` is false, not the absent
/// default, and a fraction is true, not the `0` an int read
/// truncates it to.
fn canonical_effect_icons(effects: &mut [Tag]) {
    for effect in effects {
        let shown = effect
            .get("show_particles")
            .and_then(component_bool)
            .unwrap_or(true);
        if let Tag::Compound(fields) = effect {
            fields
                .entry(JavaString::from("show_icon"))
                .or_insert(Tag::Byte(i8::from(shown)));
        }
    }
}

/// LodestoneTracker.CODEC uses true when tracked is omitted.
fn canonical_lodestone_tracker(tracker: &mut Tag) {
    if let Tag::Compound(fields) = tracker {
        let tracked = JavaString::from("tracked");
        if fields.get(&tracked) == Some(&Tag::Byte(1)) {
            fields.remove(&tracked);
        }
    }
}

// These saved patches are redundant for their vanilla item prototypes.
fn elided_prototype_key(item: &str) -> Option<&'static str> {
    match item {
        "minecraft:filled_map" => Some("minecraft:map_decorations"),
        "minecraft:enchanted_book" => Some("minecraft:stored_enchantments"),
        "minecraft:writable_book" => Some("minecraft:writable_book_content"),
        "minecraft:beehive" | "minecraft:bee_nest" => Some("minecraft:block_state"),
        _ if has_empty_banner_patterns_prototype(item) => Some("minecraft:banner_patterns"),
        _ => None,
    }
}

/// `Items.BANNER` and `Items.SHIELD` both have `BannerPatternLayers.EMPTY`.
fn has_empty_banner_patterns_prototype(item: &str) -> bool {
    item == "minecraft:shield"
        || item
            .strip_prefix("minecraft:")
            .and_then(|id| id.strip_suffix("_banner"))
            .is_some_and(|color| horizon_mod_package::content::DYE_COLORS.contains(&color))
}

fn is_prototype_patch(key: &str, value: &Tag) -> bool {
    if key == "minecraft:banner_patterns" {
        return matches!(value, Tag::List(layers) if layers.is_empty());
    }
    let Tag::Compound(entries) = value else {
        return false;
    };
    // Items.WRITABLE_BOOK starts with WritableBookContent.EMPTY. Its codec
    // defaults omitted pages to an empty list.
    if key == "minecraft:writable_book_content" {
        return entries.is_empty()
            || (entries.len() == 1
                && matches!(value.get("pages"), Some(Tag::List(pages)) if pages.is_empty()));
    }
    if key == "minecraft:block_state" {
        entries.len() == 1
            && matches!(value.get("honey_level"), Some(Tag::String(level)) if level.to_string_lossy() == "0")
    } else {
        entries.is_empty()
    }
}

/// Normalize equivalent representations directly so a lossy codec cannot hide a change.
fn normalize_saved_stack(stack: &mut ItemStack) {
    let canonical_id = |id: &mut Arc<str>| {
        if let Ok(parsed) = horizon_core::identifier::Identifier::parse(id) {
            *id = parsed.to_string().into();
        }
    };
    canonical_id(&mut stack.item);
    let Some(data) = stack.extra.as_mut().map(Arc::make_mut) else {
        return;
    };
    data.wire = Wire::default();
    data.map_post_processing = None;
    data.custom_name = data.custom_name.take().map(collapsed_text);
    for (id, _) in data
        .enchantments
        .iter_mut()
        .chain(&mut data.stored_enchantments)
    {
        canonical_id(id);
    }
    for (key, value) in &mut data.potion_extra {
        if key == "custom_effects"
            && let Tag::List(effects) = value
        {
            canonical_effect_icons(effects);
        }
    }
    data.potion_extra.sort_by(|a, b| a.0.cmp(&b.0));
    // A caller that set the raw pages directly may have left a filtered list
    // for other pages: keep one entry per page, none when all are unfiltered.
    let writable_pages = data.writable_pages.len();
    data.writable_filtered =
        normalized_writable_filtered(std::mem::take(&mut data.writable_filtered), writable_pages);
    if let Some(book) = &mut data.written {
        if book.page_tags.is_empty() {
            book.page_tags = book
                .pages
                .iter()
                .map(|page| Tag::String(page.as_str().into()))
                .collect();
        } else {
            book.page_tags = book.page_tags.iter().map(plain_component).collect();
        }
        // The filtered halves in the same stored form decode
        // produces: plain components, one per page, empty when
        // no page has one.
        book.page_filtered.truncate(book.pages.len());
        for filtered in book.page_filtered.iter_mut().flatten() {
            *filtered = plain_component(filtered);
        }
        if book.page_filtered.iter().all(Option::is_none) {
            book.page_filtered.clear();
        } else {
            book.page_filtered.resize_with(book.pages.len(), || None);
        }
    }
    elide_prototype_fireworks(&stack.item, data);
    if data.pot_decorations.as_deref().is_some_and(all_bricks) {
        data.pot_decorations = None;
    }
    for nested in data
        .container
        .iter_mut()
        .map(|(_, stack)| stack)
        .chain(&mut data.charged)
        .chain(&mut data.bundle_contents)
        .chain(
            data.pot_decorations
                .iter_mut()
                .flat_map(|sides| sides.iter_mut().flatten()),
        )
    {
        normalize_saved_stack(nested);
    }
    if let Some(key) = elided_prototype_key(&stack.item) {
        data.other
            .retain(|(id, value)| id != key || !is_prototype_patch(key, value));
    }
    for (key, value) in &mut data.other {
        match key.as_str() {
            "minecraft:map_decorations" => *value = canonical_other_component(key, value),
            // The save elides these codec defaults; comparison must see the
            // same forms or a reloaded stack would not match the saved one.
            "minecraft:death_protection" | "minecraft:attribute_modifiers" => {
                *value = canonical_other_component(key, value);
                crate::item_nbt::canonicalize_component_for_comparison(key, value);
            }
            "minecraft:lodestone_tracker" => canonical_lodestone_tracker(value),
            _ => crate::item_nbt::canonicalize_component_for_comparison(key, value),
        }
    }
    data.other.sort_by(|a, b| a.0.cmp(&b.0));
    stack.tidy();
}

/// Saved patch with the loaded item's prototype available.
/// Context-free callers and the live `components_tag` view stay unchanged.
pub(crate) fn encode_components_with_items(stack: &ItemStack, items: &crate::items::Items) -> Option<Tag> {
    let mut components = encode_saved_components(stack, horizon_core::provenance::in_disk_codec())?;
    let Some(prototype) = items.get(&stack.item) else {
        return Some(components);
    };
    // PatchedDataComponentMap.set removes values equal to the prototype.
    let same_stack_size = prototype
        .components
        .iter()
        .any(|id| id == "minecraft:max_stack_size")
        && matches!(components.get("minecraft:max_stack_size"), Some(Tag::Int(size))
            if *size > 0 && *size as u32 == prototype.max_stack);
    // A durable prototype carries DAMAGE 0 (`Item.Properties.durability`), so the
    // explicit zero `components_tag` keeps for a stack-declared MAX_DAMAGE equals it.
    // A pack's MAX_DAMAGE-only or pre-damaged prototype has no such value.
    let same_damage = prototype.damage == 0
        && prototype
            .components
            .iter()
            .any(|id| id == "minecraft:damage")
        && matches!(components.get("minecraft:damage"), Some(Tag::Int(0)));
    if let Tag::Compound(entries) = &mut components {
        if same_stack_size {
            entries.remove(&JavaString::from("minecraft:max_stack_size"));
        }
        if same_damage {
            entries.remove(&JavaString::from("minecraft:damage"));
        }
        if entries.is_empty() {
            return None;
        }
    }
    Some(components)
}
/// `encode_components` from the damage value and extra components.
pub(crate) fn components_tag(damage: u32, data: Option<&StackData>) -> Option<Tag> {
    components_tag_inner(damage, data, true, false)
}

fn components_tag_inner(
    damage: u32,
    data: Option<&StackData>,
    include_damage: bool,
    disk: bool,
) -> Option<Tag> {
    let template = |stack: &ItemStack| template_tag(stack, disk);
    let mut entries: Vec<(&str, Tag)> = Vec::new();
    // Explicit damage patches survive even at zero; a custom max damage can
    // also make its saved zero meaningful.
    if include_damage
        && (damage > 0
            || data.is_some_and(|data| {
                data.damage_set
                    || (data.explicit_zero_damage && data.other("minecraft:max_damage").is_some())
            }))
    {
        entries.push(("minecraft:damage", Tag::Int(damage as i32)));
    }
    if let Some(d) = data {
        if !d.enchantments.is_empty() {
            entries.push(("minecraft:enchantments", levels_tag(&d.enchantments)));
        }
        if !d.stored_enchantments.is_empty() {
            entries.push((
                "minecraft:stored_enchantments",
                levels_tag(&d.stored_enchantments),
            ));
        }
        if d.repair_cost > 0 {
            entries.push(("minecraft:repair_cost", Tag::Int(d.repair_cost as i32)));
        }
        if let Some(name) = &d.custom_name {
            entries.push(("minecraft:custom_name", name.clone()));
        }
        if let Some(consumable) = &d.consumable {
            entries.push(("minecraft:consumable", consumable.raw.clone()));
        }
        if let Some(kinetic) = &d.kinetic_weapon {
            entries.push(("minecraft:kinetic_weapon", kinetic.raw().clone()));
        }
        if d.potion.is_some() || !d.potion_extra.is_empty() {
            let potion = d
                .potion
                .as_ref()
                .map(|p| ("potion", Tag::String((&**p).into())));
            let extra = d.potion_extra.iter().map(|(k, v)| (k.as_str(), v.clone()));
            entries.push((
                "minecraft:potion_contents",
                Tag::compound(potion.into_iter().chain(extra)),
            ));
        }
        if let Some(trim) = &d.trim {
            entries.push(("minecraft:trim", trim::to_nbt(trim)));
        }
        if let Some(id) = d.map_id {
            entries.push(("minecraft:map_id", Tag::Int(id)));
        }
        if !d.banner_patterns.is_empty() {
            entries.push((
                "minecraft:banner_patterns",
                crate::banner_layer::layers_to_nbt(&d.banner_patterns),
            ));
        }
        if let Some(color) = &d.base_color {
            entries.push(("minecraft:base_color", Tag::String((&**color).into())));
        }
        // Filterable values are saved as {raw: ..}, with the filtered half
        // alongside when a page has one (`Filterable.codec`'s record form).
        let raw = |t: Tag| Tag::compound([("raw", t)]);
        if !d.writable_pages.is_empty() {
            let pages = d
                .writable_pages
                .iter()
                .enumerate()
                .map(|(i, p)| {
                    let raw = raw(Tag::String(p.as_str().into()));
                    match writable_filtered_at(&d.writable_filtered, i) {
                        Some(filtered) => Tag::compound([
                            ("raw", Tag::String(p.as_str().into())),
                            ("filtered", Tag::String(filtered.into())),
                        ]),
                        None => raw,
                    }
                })
                .collect();
            entries.push((
                "minecraft:writable_book_content",
                Tag::compound([("pages", Tag::List(pages))]),
            ));
        }
        if let Some(w) = &d.written {
            entries.push(("minecraft:written_book_content", written_book_tag(w)));
        }
        if let Some((flight, explosions)) = &d.fireworks {
            let mut fields = Vec::new();
            if *flight != 0 {
                fields.push(("flight_duration", Tag::Byte(*flight as i8)));
            }
            if !explosions.is_empty() {
                fields.push((
                    "explosions",
                    Tag::List(explosions.iter().map(explosion_tag).collect()),
                ));
            }
            entries.push(("minecraft:fireworks", Tag::compound(fields)));
        }
        if let Some(e) = &d.firework_explosion {
            entries.push(("minecraft:firework_explosion", explosion_tag(e)));
        }
        if let Some(color) = d.dyed_color {
            entries.push(("minecraft:dyed_color", Tag::Int(color)));
        }
        if let Some(sides) = &d.pot_decorations {
            let mut sherds = Vec::new();
            for (name, side) in ["back", "left", "right", "front"].iter().zip(sides.iter()) {
                if let Some(stack) = side {
                    sherds.push((*name, template(stack)));
                }
            }
            entries.push(("minecraft:pot_decorations", Tag::compound(sherds)));
        }
        if !d.bundle_contents.is_empty() {
            entries.push((
                "minecraft:bundle_contents",
                Tag::List(d.bundle_contents.iter().map(template).collect()),
            ));
        }
        if !d.stew_effects.is_empty() {
            entries.push((
                "minecraft:suspicious_stew_effects",
                Tag::List(
                    d.stew_effects
                        .iter()
                        .map(|(id, duration)| {
                            // The codec leaves out the default duration (160).
                            let mut e = vec![("id", Tag::String((&**id).into()))];
                            if *duration != 160 {
                                e.push(("duration", Tag::Int(*duration)));
                            }
                            Tag::compound(e)
                        })
                        .collect(),
                ),
            ));
        }
        // minecraft:map_post_processing is transient: ItemStack.CODEC never
        // saves it (only the network carries it).
        if !d.charged.is_empty() {
            entries.push((
                "minecraft:charged_projectiles",
                Tag::List(d.charged.iter().map(template).collect()),
            ));
        }
        if d.ominous_banner {
            // The flag implies these only where the stack does not
            // carry its own: custom layers/name/rarity/tooltip win
            // instead of being overwritten by the implied values,
            // and a `!id` removal wins over the implication instead
            // of encoding beside it (one patch entry per type).
            let implied_absent = |id: &str| {
                d.other(id).is_none()
                    && d.other(&format!("!{id}")).is_none()
            };
            if d.banner_patterns.is_empty() {
                entries.push((
                    "minecraft:banner_patterns",
                    crate::banner_layer::layers_to_nbt(
                        &OMINOUS_LAYERS_TABLE
                            .iter()
                            .map(|(pattern, color)| {
                                crate::banner_layer::BannerLayer::new(pattern, color)
                            })
                            .collect::<Vec<_>>(),
                    ),
                ));
            }
            for (id, implied) in ominous_implied_components() {
                if implied_absent(id) {
                    entries.push((id, implied));
                }
            }
        }
        if let Some(a) = d.ominous_amplifier {
            entries.push(("minecraft:ominous_bottle_amplifier", Tag::Int(i32::from(a))));
        }
        if !d.container.is_empty() {
            let slots = d
                .container
                .iter()
                .map(|(slot, stack)| {
                    Tag::compound([
                        ("slot", Tag::Int(i32::from(*slot))),
                        ("item", template(stack)),
                    ])
                })
                .collect();
            entries.push(("minecraft:container", Tag::List(slots)));
        }
    }
    let mut out: horizon_core::nbt::Compound = entries
        .into_iter()
        .map(|(k, v)| (JavaString::from(k), v))
        .collect();
    if let Some(d) = data {
        for (k, v) in &d.other {
            out.entry(JavaString::from(k.as_str()))
                .or_insert_with(|| canonical_other_component(k, v));
        }
    }
    (!out.is_empty()).then_some(Tag::Compound(out))
}
/// The ASCII bytes of an NBT key, in `buf`. Every component ID is ASCII; a key
/// with any other unit cannot be one of them and needs no comparison.
fn ascii_key<'a>(key: &JavaString, buf: &'a mut [u8; 64]) -> Option<&'a str> {
    let units = &key.0;
    if units.len() > buf.len() {
        return None;
    }
    for (slot, &unit) in buf.iter_mut().zip(units) {
        if unit > 0x7f {
            return None;
        }
        *slot = unit as u8;
    }
    std::str::from_utf8(&buf[..units.len()]).ok()
}
/// The saved tags of the component IDs `decode_components` models, found in one
/// pass over the compound. Reading them one at a time built a key and walked the
/// tree for every ID, present or not, and most items carry one or two. Every
/// modelled/cache ID decode reads is here — including the
/// death-protection/consumable/kinetic caches and the ominous banner's
/// implied rarity/tooltip, which decode used to re-look-up with `c.get`
/// (a UTF-16 key encode plus a `BTreeMap` walk each) after this pass had
/// already walked past them.
#[derive(Default)]
struct Seen<'a> {
    damage: Option<&'a Tag>,
    potion_contents: Option<&'a Tag>,
    enchantments: Option<&'a Tag>,
    stored_enchantments: Option<&'a Tag>,
    repair_cost: Option<&'a Tag>,
    custom_name: Option<&'a Tag>,
    death_protection: Option<&'a Tag>,
    consumable: Option<&'a Tag>,
    kinetic_weapon: Option<&'a Tag>,
    map_id: Option<&'a Tag>,
    banner_patterns: Option<&'a Tag>,
    base_color: Option<&'a Tag>,
    writable_book_content: Option<&'a Tag>,
    written_book_content: Option<&'a Tag>,
    fireworks: Option<&'a Tag>,
    firework_explosion: Option<&'a Tag>,
    dyed_color: Option<&'a Tag>,
    pot_decorations: Option<&'a Tag>,
    bundle_contents: Option<&'a Tag>,
    suspicious_stew: Option<&'a Tag>,
    map_post_processing: Option<&'a Tag>,
    charged_projectiles: Option<&'a Tag>,
    container: Option<&'a Tag>,
    item_name: Option<&'a Tag>,
    rarity: Option<&'a Tag>,
    tooltip_display: Option<&'a Tag>,
    amplifier: Option<&'a Tag>,
    trim: Option<&'a Tag>,
}
impl<'a> Seen<'a> {
    fn read(c: &'a Tag) -> Self {
        let Tag::Compound(map) = c else {
            return Self::default();
        };
        let mut seen = Self::default();
        let mut buf = [0u8; 64];
        for (key, value) in map {
            match ascii_key(key, &mut buf) {
                Some("minecraft:damage") => seen.damage = Some(value),
                Some("minecraft:potion_contents") => seen.potion_contents = Some(value),
                Some("minecraft:enchantments") => seen.enchantments = Some(value),
                Some("minecraft:stored_enchantments") => seen.stored_enchantments = Some(value),
                Some("minecraft:repair_cost") => seen.repair_cost = Some(value),
                Some("minecraft:custom_name") => seen.custom_name = Some(value),
                Some("minecraft:death_protection") => seen.death_protection = Some(value),
                Some("minecraft:consumable") => seen.consumable = Some(value),
                Some("minecraft:kinetic_weapon") => seen.kinetic_weapon = Some(value),
                Some("minecraft:map_id") => seen.map_id = Some(value),
                Some("minecraft:banner_patterns") => seen.banner_patterns = Some(value),
                Some("minecraft:base_color") => seen.base_color = Some(value),
                Some("minecraft:writable_book_content") => seen.writable_book_content = Some(value),
                Some("minecraft:written_book_content") => seen.written_book_content = Some(value),
                Some("minecraft:fireworks") => seen.fireworks = Some(value),
                Some("minecraft:firework_explosion") => seen.firework_explosion = Some(value),
                Some("minecraft:dyed_color") => seen.dyed_color = Some(value),
                Some("minecraft:pot_decorations") => seen.pot_decorations = Some(value),
                Some("minecraft:bundle_contents") => seen.bundle_contents = Some(value),
                Some("minecraft:suspicious_stew_effects") => seen.suspicious_stew = Some(value),
                Some("minecraft:map_post_processing") => seen.map_post_processing = Some(value),
                Some("minecraft:charged_projectiles") => seen.charged_projectiles = Some(value),
                Some("minecraft:container") => seen.container = Some(value),
                Some("minecraft:item_name") => seen.item_name = Some(value),
                Some("minecraft:rarity") => seen.rarity = Some(value),
                Some("minecraft:tooltip_display") => seen.tooltip_display = Some(value),
                Some("minecraft:ominous_bottle_amplifier") => seen.amplifier = Some(value),
                Some("minecraft:trim") => seen.trim = Some(value),
                _ => {}
            }
        }
        seen
    }
}
/// Damage and extra components from a stack's `components` compound.
pub fn decode_components(components: Option<&Tag>) -> (u32, Option<Arc<StackData>>) {
    decode_component_patch(components, None, false)
}

fn decode_component_patch(
    components: Option<&Tag>,
    item: Option<&str>,
    disk: bool,
) -> (u32, Option<Arc<StackData>>) {
    let Some(c) = components else {
        return (0, None);
    };
    let seen = Seen::read(c);
    let template = |tag: &Tag| decode_template(tag, disk);
    // NbtOps.getNumberValue supplies a boxed number; Codec.INT truncates its value.
    let damage = horizon_world::datafix::dynamic::as_int(seen.damage, 0).max(0) as u32;
    // The holder id canonicalises on decode as on write
    // (`canonical_holder_id`): a stored bare `water` is
    // `minecraft:water`. An invalid id models no potion;
    // with no modelled contents either, decode's raw
    // marker below keeps the component present instead.
    let potion = match seen.potion_contents {
        Some(Tag::String(s)) => canonical_holder_id(&s.to_string_lossy()),
        Some(t) => t
            .get("potion")
            .and_then(string)
            .and_then(|s| canonical_holder_id(&s)),
        None => None,
    };
    let potion_extra = match seen.potion_contents {
        Some(Tag::Compound(map)) => map
            .iter()
            .filter(|(k, _)| k.to_string_lossy() != "potion")
            .map(|(k, v)| (k.to_string_lossy(), v.clone()))
            .collect(),
        _ => Vec::new(),
    };
    let (writable_pages, writable_filtered) = seen
        .writable_book_content
        .map_or_else(|| (Vec::new(), Vec::new()), writable_pages_from_tag);
    let banner_patterns =
        crate::banner_layer::layers_from_nbt(seen.banner_patterns);
    // The flag stands for the exact ominous layers; when it is set the
    // layers themselves are not also stored, so a decoded raid banner
    // equals (and hashes like) one built by setting the flag.
    let ominous_banner = seen
        .item_name
        .and_then(|n| n.get("translate"))
        .and_then(string)
        .as_deref()
        == Some("block.minecraft.ominous_banner")
        && is_ominous_banner_layers(&banner_patterns);
    let mut data = StackData {
        damage_set: damage == 0 && seen.damage.is_some(),
        enchantments: read_levels(seen.enchantments),
        stored_enchantments: read_levels(seen.stored_enchantments),
        repair_cost: seen
            .repair_cost
            .and_then(codec_int)
            .unwrap_or(0)
            .max(0) as u32,
        explicit_zero_damage: damage == 0 && seen.damage.is_some(),
        custom_name: seen
            .custom_name
            .filter(|tag| read_text(tag).is_some())
            .cloned()
            .map(collapsed_text),
        potion,
        potion_extra,
        death_protection: seen
            .death_protection
            .and_then(|raw| {
                crate::items::parse_death_effects(&horizon_client_core::scoreboard::tag_to_json(
                    raw,
                ))
                .ok()
            })
            .map(Arc::new),
        consumable: seen
            .consumable
            .cloned()
            .and_then(ConsumableComponent::new),
        kinetic_weapon: seen
            .kinetic_weapon
            .cloned()
            .map(crate::kinetic_weapon::KineticComponent::new),
        map_id: seen.map_id.and_then(crate::properties::component_int),
        banner_patterns: if ominous_banner {
            Vec::new()
        } else {
            banner_patterns
        },
        base_color: seen
            .base_color
            .and_then(string)
            .map(|s| Arc::from(s.as_str())),
        writable_pages,
        writable_filtered,
        // The compound-shaped modelled components model only a
        // compound payload: a non-compound one (a command/loot
        // `minecraft:fireworks: 3`) is unrepresentable, so it
        // keeps decode's raw marker below instead of landing a
        // fabricated default (empty book, flight-0 rocket,
        // small-ball star, bare pot) that encode then wrote
        // over the payload it had dropped — as the list/scalar
        // modelled components already did.
        written: seen
            .written_book_content
            .filter(|t| matches!(t, Tag::Compound(_)))
            .and_then(written_book_from_tag),
        fireworks: seen
            .fireworks
            .filter(|t| matches!(t, Tag::Compound(_)))
            .map(|f| {
                let flight = flight_duration(f.get("flight_duration"));
                let explosions = match f.get("explosions") {
                    Some(Tag::List(list)) => {
                        list.iter().map(explosion_from).collect()
                    }
                    _ => Vec::new(),
                };
                (flight, explosions)
            }),
        firework_explosion: seen
            .firework_explosion
            .filter(|t| matches!(t, Tag::Compound(_)))
            .map(explosion_from),
        // Vendored-only Java dyed-colour decode (test-support-
        // gated in horizon-core); production drops it.
        dyed_color: {
            #[cfg(test)]
            {
                seen.dyed_color
                    .and_then(horizon_core::color::rgb_color_from_tag)
            }
            #[cfg(not(test))]
            {
                None
            }
        },
        pot_decorations: seen
            .pot_decorations
            .filter(|t| matches!(t, Tag::Compound(_)))
            .map(|p| {
                let side = |name: &str| p.get(name).and_then(template);
                Box::new([side("back"), side("left"), side("right"), side("front")])
            })
            .filter(|sides| !all_bricks(sides)),
        bundle_contents: match seen.bundle_contents {
            Some(Tag::List(list)) => list.iter().filter_map(template).collect(),
            _ => Vec::new(),
        },
        stew_effects: stew_effects_from_tag(seen.suspicious_stew),
        map_post_processing: map_post_processing_from_tag(
            seen.map_post_processing,
        ),
        charged: match seen.charged_projectiles {
            Some(Tag::List(list)) => list
                .iter()
                .filter_map(|tag| crate::item_nbt::decode_item(tag, |_| None, disk))
                .collect(),
            _ => Vec::new(),
        },
        container: container_slots_from_tag(seen.container, template),
        ominous_banner,
        ominous_amplifier: seen
            .amplifier
            .and_then(crate::properties::component_int)
            .filter(|v| (0..=4).contains(v))
            .map(|v| v as u8),
        trim: seen.trim.and_then(trim::from_nbt),
        bundle_selected: BundleSelected::default(),
        other: Vec::new(),
        wire: Wire::default(),
    };
    if let Tag::Compound(map) = c {
        for (k, v) in map {
            let key = k.to_string_lossy();
            // These modelled components can use a raw marker for an explicit
            // empty value. Do not keep one for the item's own prototype (or
            // confuse it with a `!` removal).
            if matches!(
                key.as_str(),
                "minecraft:banner_patterns" | "minecraft:writable_book_content"
            ) && item.and_then(elided_prototype_key) == Some(key.as_str())
                && is_prototype_patch(&key, v)
            {
                continue;
            }
            // A modelled component the fields do not represent (an
            // explicitly empty stored_enchantments, say) still counts
            // as present (`ItemStack.has`), so keep exactly one raw
            // marker for it in `other`. The two branches are
            // exclusive, so one lookup decides both and the key
            // moves instead of cloning for the marker.
            if is_modelled(&key) {
                // `map_post_processing` is transient (never
                // saved): an invalid value models nothing
                // and keeps no marker, or the marker would
                // ride into the saved patch the persistent
                // codec refuses whole.
                if key != "minecraft:damage"
                    && key != "minecraft:map_post_processing"
                    && !data.sets_component(&key)
                {
                    let value = canonical_other_component(&key, v);
                    data.other.push((key, value));
                }
            } else if !(data.ominous_banner && is_ominous_implied(&key, v)) {
                let value = canonical_other_component(&key, v);
                data.other.push((key, value));
            }
        }
        data.other.sort_by(|a, b| a.0.cmp(&b.0));
    }
    // A patch compound carrying both `id` and `!id` is one
    // `PatchedDataComponentMap` entry, not two: the value
    // entry sorts after the removal, so it is the one that
    // landed (as in `apply_components_and_validate`'s
    // merge). Keeping the removal beside the value would
    // re-encode both keys and leave the getters
    // disagreeing (a trimmed/enchanted stack whose patch
    // also says `!minecraft:trim`/`!minecraft:enchantments`,
    // a `max_stack_size` shadowed by its own removal in
    // `own_max_stack_size`). This holds for every modelled
    // component, not only the four with a decoded cache:
    // the value landed when its field (or the raw marker
    // an unrepresentable payload keeps in `other`) sets
    // the component, and for an unmodelled component when
    // its value sits in `other` beside the removal.
    // `death_protection` is modelled by its cache but is
    // not in `MODELLED`; `damage`'s value is the scalar
    // beside the patch, so a positive damage landed too.
    // `other` was just sorted above (or is empty), and the
    // superseded keys collect in that same order, so both
    // membership checks binary search instead of rescanning
    // the whole list per removal — a crafted patch with many
    // `!id` entries paid that quadratically.
    let superseded: Vec<String> = data
        .other
        .iter()
        .filter_map(|(key, _)| {
            let id = key.strip_prefix('!')?;
            let landed = data
                .other
                .binary_search_by(|(k, _)| k.as_str().cmp(id))
                .is_ok()
                || (is_modelled(id) && data.sets_component(id))
                || (id == "minecraft:death_protection"
                    && data.death_protection.is_some())
                || (id == "minecraft:damage" && damage > 0)
                // An ominous banner's implied name/rarity/tooltip
                // are folded into the flag, not kept in `other`:
                // an explicit implied value beside its removal is
                // still the value entry that landed. A removal
                // with no explicit value stands (the encode then
                // suppresses the implication).
                || (data.ominous_banner
                    && match id {
                        "minecraft:item_name" => seen.item_name,
                        "minecraft:rarity" => seen.rarity,
                        "minecraft:tooltip_display" => seen.tooltip_display,
                        _ => None,
                    }
                    .is_some());
            landed.then(|| key.clone())
        })
        .collect();
    data.other
        .retain(|(key, _)| superseded.binary_search(key).is_err());
    (damage, (!data.is_empty()).then(|| Arc::new(data)))
}

/// `decode_components` with the item id known, so a component value equal to
/// the item's prototype is left out the way `PatchedDataComponentMap.applyPatch`
/// leaves it out of the patch.
fn decode_components_for_item(
    item: &str,
    components: Option<&Tag>,
) -> (u32, Option<Arc<StackData>>) {
    decode_stack_components(item, components, false)
}

pub(crate) fn decode_stack_components(
    item: &str,
    components: Option<&Tag>,
    disk: bool,
) -> (u32, Option<Arc<StackData>>) {
    let (damage, mut extra) = decode_component_patch(components, Some(item), disk);
    if let Some(data) = extra.as_mut().map(Arc::make_mut) {
        elide_prototype_fireworks(item, data);
        if data.is_empty() {
            extra = None;
        }
    }
    (damage, extra)
}

/// The item prototypes of one game, by item id (`Items::component_defaults`).
pub(crate) type ItemPrototypes = std::collections::HashMap<String, horizon_core::nbt::Compound>;

/// A saved stack as the game that owns `prototypes` takes it in (`ItemStack.CODEC`
/// decodes through `applyPatch`): [`drop_prototype_values`] against its item's prototype.
/// True when something left the patch.
pub(crate) fn clean_stack(stack: &mut ItemStack, prototypes: &ItemPrototypes) -> bool {
    prototypes
        .get(&*stack.item)
        .is_some_and(|prototype| drop_prototype_values(stack, prototype))
}

/// [`clean_stack`] on each of `stacks`; true when one changed.
pub(crate) fn clean_stacks<'a>(
    stacks: impl IntoIterator<Item = &'a mut ItemStack>,
    prototypes: &ItemPrototypes,
) -> bool {
    stacks.into_iter().fold(false, |changed, stack| {
        clean_stack(stack, prototypes) | changed
    })
}

/// `PatchedDataComponentMap.applyPatch` and `set`: a component whose value
/// equals the item's `prototype` (`Items::component_defaults`) is no part of
/// the stack's patch, nor is the removal of a component it lacks. Differing
/// values and removals of its own components stay. Call this where a
/// stack is built with the item registry at hand. The context-free codecs
/// have no prototype to compare against. True when something left the patch.
pub(crate) fn drop_prototype_values(
    stack: &mut ItemStack,
    prototype: &horizon_core::nbt::Compound,
) -> bool {
    let Some(Tag::Compound(mut patch)) = components_tag(stack.damage, stack.data()) else {
        return false;
    };
    if !prototype_patch(&mut patch, prototype) {
        return false;
    }
    let old = stack.extra.take();
    let patch = (!patch.is_empty()).then_some(Tag::Compound(patch));
    (stack.damage, stack.extra) = decode_components_for_item(&stack.item, patch.as_ref());
    // Runtime-only state is not part of the saved patch.
    if let Some(old) = old
        && (old.map_post_processing.is_some()
            || old.bundle_selected.0 != BundleSelected::default().0)
    {
        let data = stack.data_mut();
        data.map_post_processing = old.map_post_processing;
        data.bundle_selected = old.bundle_selected;
    }
    true
}

/// The `applyPatch` rule on a saved patch: drop each value equal to the
/// prototype's, and each removal of a component the prototype lacks. True
/// when something was dropped.
pub(crate) fn prototype_patch(
    patch: &mut horizon_core::nbt::Compound,
    prototype: &horizon_core::nbt::Compound,
) -> bool {
    let before = patch.len();
    patch.retain(|key, value| keep_patch_entry(key, value, Some(prototype)));
    patch.len() != before
}

fn keep_patch_entry(
    key: &JavaString,
    value: &Tag,
    prototype: Option<&horizon_core::nbt::Compound>,
) -> bool {
    let id = key.to_string_lossy();
    if let Some(removed) = id.strip_prefix('!') {
        return prototype.is_some_and(|p| p.contains_key(&JavaString::from(removed)));
    }
    prototype
        .and_then(|p| p.get(key))
        .is_none_or(|default| !same_component_value(&id, value, default))
}

/// `ItemStack.applyComponentsAndValidate`: commit a patch only when the
/// resulting components and the original count pass `validateStrict`.
pub(crate) fn apply_components_and_validate(
    stack: &mut ItemStack,
    patch: &horizon_core::nbt::Compound,
    items: &crate::items::Items,
) {
    let Ok(patch) = component_values::decode_live_patch(patch) else {
        return;
    };
    let prototype = items.component_defaults.get(&*stack.item);
    let mut merged = match components_tag(stack.damage, stack.data()) {
        Some(Tag::Compound(components)) => components,
        _ => Default::default(),
    };
    let replaces_bundle = patch.contains_key(&JavaString::from("minecraft:bundle_contents"))
        || patch.contains_key(&JavaString::from("!minecraft:bundle_contents"));
    let replaces_post_processing = patch
        .contains_key(&JavaString::from("minecraft:map_post_processing"))
        || patch.contains_key(&JavaString::from("!minecraft:map_post_processing"));
    for (key, value) in patch {
        let id = key.to_string_lossy();
        let opposite = match id.strip_prefix('!') {
            Some(id) => JavaString::from(id),
            None => JavaString::from(format!("!{id}").as_str()),
        };
        merged.remove(&opposite);
        if keep_patch_entry(&key, &value, prototype) {
            merged.insert(key, value);
        } else {
            merged.remove(&key);
        }
    }
    let tag = Tag::Compound(merged);
    let (damage, extra) = decode_components_for_item(&stack.item, Some(&tag));
    let mut candidate = ItemStack {
        item: stack.item.clone(),
        count: stack.count,
        damage,
        extra,
        stack_id: stack.stack_id,
    };
    if let Some(old) = stack.data() {
        if let Some(post_processing) = old.map_post_processing
            && !replaces_post_processing
        {
            candidate.data_mut().map_post_processing = Some(post_processing);
        }
        if old.bundle_selected.0 != BundleSelected::default().0 && !replaces_bundle {
            candidate.data_mut().bundle_selected = old.bundle_selected;
        }
    }
    // Horizon `ItemStack.validateStrict` order (stackable-damageable,
    // contained stacks, then count) lives in horizon-world's
    // item_template; this adapter only supplies the Bedrock fields and
    // the immediate contained-size/weight check.
    let maximum = candidate.max_stack_size(items);
    let valid = horizon_world::item_template::validate_bedrock_strict(
        i64::from(candidate.count),
        i64::from(maximum),
        candidate.carries_component(items.get(&candidate.item), "minecraft:max_damage"),
        || {
            let contents_valid = candidate.data().is_none_or(|data| {
                // Vanilla checks the counts of the immediate templates here.
                // ItemStackTemplate.create validates children when the template becomes a stack.
                data.container
                    .iter()
                    .map(|(_, stack)| stack)
                    .chain(&data.bundle_contents)
                    .chain(&data.charged)
                    .all(|stack| stack.count <= stack.max_stack_size(items))
                    && crate::bundle::valid_contents_weight(items, &data.bundle_contents)
            });
            if contents_valid {
                Ok(())
            } else {
                Err(())
            }
        },
    )
    .is_ok();
    if valid {
        *stack = candidate;
    }
}

/// Whether two values of component `key` are equal as its codec reads them.
/// The scalar number components decode with `Codec.INT` / `Codec.FLOAT`
/// (`Number.intValue`, `floatValue`): a loaded prototype keeps JSON's
/// narrowest tag (`250` is a short) and `250.5f` decodes to 250. The break
/// sound's registry reference accepts the default namespace and `use_effects`
/// compares decoded fields. Other components compare NBT exactly.
fn same_component_value(key: &str, a: &Tag, b: &Tag) -> bool {
    let int = |tag: &Tag| match tag {
        Tag::Byte(v) => Some(i32::from(*v)),
        Tag::Short(v) => Some(i32::from(*v)),
        Tag::Int(v) => Some(*v),
        // Java's `long.intValue` wraps; `(int)` of a float or double saturates.
        Tag::Long(v) => Some(*v as i32),
        Tag::Float(bits) => Some(f32::from_bits(*bits) as i32),
        Tag::Double(bits) => Some(f64::from_bits(*bits) as i32),
        _ => None,
    };
    let float = |tag: &Tag| match tag {
        Tag::Float(bits) => Some(f32::from_bits(*bits)),
        Tag::Double(bits) => Some(f64::from_bits(*bits) as f32),
        Tag::Long(v) => Some(*v as f32),
        _ => int(tag).map(|v| v as f32),
    };
    match key {
        "minecraft:damage"
        | "minecraft:max_damage"
        | "minecraft:max_stack_size"
        | "minecraft:repair_cost"
        | "minecraft:map_id"
        | "minecraft:ominous_bottle_amplifier" => {
            matches!((int(a), int(b)), (Some(a), Some(b)) if a == b)
        }
        "minecraft:minimum_attack_charge" => {
            matches!((float(a), float(b)), (Some(a), Some(b)) if a == b)
        }
        "minecraft:break_sound" => a == b || component_values::identifier_equal(Some(a), Some(b)),
        "minecraft:use_effects" => matches!(
            (ingredient_components::use_effects(a), ingredient_components::use_effects(b)),
            (Ok(a), Ok(b)) if a == b
        ),
        _ => a == b,
    }
}

/// The stack's effective components (`ItemStack.getComponents`): the
/// prototype with the stack's patch over it, its removals taken out.
#[cfg(test)]
fn effective_components(
    stack: &ItemStack,
    prototype: Option<&horizon_core::nbt::Compound>,
) -> horizon_core::nbt::Compound {
    let mut components = prototype.cloned().unwrap_or_default();
    if let Some(Tag::Compound(patch)) = encode_components(stack) {
        for (key, value) in patch {
            match key.to_string_lossy().strip_prefix('!') {
                Some(removed) => {
                    components.remove(&JavaString::from(removed));
                }
                None => {
                    components.insert(key, value);
                }
            }
        }
    }
    components
}

/// `PatchedDataComponentMap.applyPatch` leaves a component out of the patch
/// when it equals the item prototype. `Items.FIREWORK_ROCKET` carries
/// `Fireworks(1, [])`, so that exact value is the prototype's, not the
/// stack's; the same value on any other item is the stack's own component.
fn elide_prototype_fireworks(item: &str, data: &mut StackData) {
    if item == "minecraft:firework_rocket" && data.fireworks == Some((1, Vec::new())) {
        data.fireworks = None;
    }
}

/// The `[id=value,...]` component list of an item argument (`ItemParser`)
/// as a `components` compound, retaining `!id` removal patches.
#[cfg(test)]
pub(crate) fn command_components(text: &str) -> Result<Tag, String> {
    let inner = text
        .strip_prefix('[')
        .and_then(|t| t.strip_suffix(']'))
        .ok_or("expected '['")?;
    let mut entries = horizon_core::nbt::Compound::new();
    let mut rest = inner.trim_start();
    while !rest.is_empty() {
        let end = rest.find(['=', ',']).unwrap_or(rest.len());
        let key = rest[..end].trim();
        rest = &rest[end..];
        if let Some(value) = rest.strip_prefix('=') {
            let (tag, used) = horizon_core::nbt::parse_snbt(value)?;
            let id = if key.contains(':') {
                key.to_owned()
            } else {
                format!("minecraft:{key}")
            };
            entries.insert(JavaString::from(id.as_str()), tag);
            rest = &value[used..];
        } else if let Some(key) = key.strip_prefix('!') {
            let id = if key.contains(':') {
                format!("!{key}")
            } else {
                format!("!minecraft:{key}")
            };
            entries.insert(
                JavaString::from(id.as_str()),
                Tag::compound([] as [(&str, Tag); 0]),
            );
        } else {
            return Err("expected '='".to_string());
        }
        rest = rest.trim_start();
        rest = rest.strip_prefix(',').unwrap_or(rest).trim_start();
    }
    Ok(Tag::Compound(entries))
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::banner_layer::BannerLayer;

    #[test]
    fn modelled_lookup_matches_the_table() {
        // `is_modelled` binary searches, so the table must
        // stay strictly sorted; every entry is found and
        // near-miss ids (removals, unmodelled components,
        // trailing space) are not.
        assert!(
            MODELLED.windows(2).all(|pair| pair[0] < pair[1]),
            "MODELLED must stay sorted for is_modelled"
        );
        for id in MODELLED {
            assert!(is_modelled(id), "{id}");
        }
        for id in [
            "",
            "trim",
            "!minecraft:trim",
            "minecraft:trim ",
            "minecraft:custom_data",
            "minecraft:death_protection",
        ] {
            assert!(!is_modelled(id), "{id:?}");
        }
    }

    #[test]
    fn set_components_applies_prototype_rules_before_accepting_the_patch() {
        let stairs = "minecraft:mud_brick_stairs";
        let bush = "minecraft:bush";
        let compass = "minecraft:compass";
        let mut items = crate::items::Items::empty();
        items.component_defaults = Arc::new(std::collections::HashMap::from([
            (
                stairs.to_owned(),
                patch(r#"{"minecraft:break_sound":"minecraft:entity.item.break"}"#),
            ),
            (bush.to_owned(), patch(r#"{"minecraft:use_effects":{}}"#)),
        ]));
        for (item, count, before, change, after) in [
            (
                stairs,
                1,
                r#"{"minecraft:break_sound":"minecraft:block.stone.break","minecraft:custom_data":{kept:1}}"#,
                r#"{"minecraft:break_sound":"entity.item.break"}"#,
                r#"{"minecraft:custom_data":{kept:1}}"#,
            ),
            (
                bush,
                1,
                r#"{"minecraft:custom_data":{temporary:1}}"#,
                r#"{"!minecraft:use_effects":{},"!minecraft:custom_data":{}}"#,
                r#"{"!minecraft:use_effects":{}}"#,
            ),
            (
                bush,
                1,
                r#"{"minecraft:custom_data":{kept:1},"minecraft:use_effects":{can_sprint:true}}"#,
                r#"{"minecraft:use_effects":{can_sprint:false}}"#,
                r#"{"minecraft:custom_data":{kept:1}}"#,
            ),
            (
                compass,
                8,
                "{}",
                r#"{"minecraft:max_stack_size":16b}"#,
                r#"{"minecraft:max_stack_size":16}"#,
            ),
            (
                compass,
                8,
                r#"{"minecraft:max_stack_size":16}"#,
                r#"{"minecraft:max_stack_size":100}"#,
                r#"{"minecraft:max_stack_size":16}"#,
            ),
            (
                compass,
                64,
                r#"{"minecraft:custom_data":{kept:1}}"#,
                r#"{"minecraft:max_stack_size":16,"minecraft:rarity":"rare"}"#,
                r#"{"minecraft:custom_data":{kept:1}}"#,
            ),
        ] {
            let mut stack = ItemStack::new(item, count);
            (stack.damage, stack.extra) = decode_components(Some(&Tag::Compound(patch(before))));
            apply_components_and_validate(&mut stack, &patch(change), &items);
            assert_eq!(stack.count, count, "{item}");
            assert_eq!(
                encode_components(&stack),
                Some(Tag::Compound(patch(after))),
                "{item}"
            );
        }
    }

    fn patch(snbt: &str) -> horizon_core::nbt::Compound {
        let (Tag::Compound(patch), _) = horizon_core::nbt::parse_snbt(snbt).unwrap() else {
            panic!("expected a component patch");
        };
        patch
    }

    #[test]
    fn set_components_keeps_or_replaces_live_map_post_processing() {
        let items = crate::items::Items::empty();
        let mut map = ItemStack::new("minecraft:filled_map", 1);
        map.data_mut().map_post_processing = Some(1);
        for (change, expected) in [
            (r#"{custom_data:{kept:1}}"#, Some(1)),
            (r#"{map_post_processing:"lock"}"#, Some(0)),
            (r#"{"!map_post_processing":{}}"#, None),
        ] {
            apply_components_and_validate(&mut map, &patch(change), &items);
            assert_eq!(map.data().and_then(|d| d.map_post_processing), expected);
        }
    }

    #[test]
    fn invalid_map_post_processing_models_nothing() {
        // The enum is exactly `lock`/`scale` (ordinal 0/1):
        // a bogus string used to fabricate `scale` and an
        // out-of-range ordinal clamped onto lock/scale.
        // The component is transient, so an invalid value
        // also keeps no raw marker a saved patch would
        // carry into the persistent codec's refusal.
        let parse = |text: &str| horizon_core::nbt::parse_snbt(text).unwrap().0;
        for (input, expected) in [
            (r#"{"minecraft:map_post_processing":"lock"}"#, Some(0)),
            (r#"{"minecraft:map_post_processing":"scale"}"#, Some(1)),
            (r#"{"minecraft:map_post_processing":0}"#, Some(0)),
            (r#"{"minecraft:map_post_processing":1}"#, Some(1)),
            (r#"{"minecraft:map_post_processing":"bogus"}"#, None),
            (r#"{"minecraft:map_post_processing":"Lock"}"#, None),
            (r#"{"minecraft:map_post_processing":""}"#, None),
            (r#"{"minecraft:map_post_processing":2}"#, None),
            (r#"{"minecraft:map_post_processing":-1}"#, None),
            (r#"{"minecraft:map_post_processing":{}}"#, None),
        ] {
            let (_, extra) = decode_components(Some(&parse(input)));
            assert_eq!(
                extra.as_deref().and_then(|d| d.map_post_processing),
                expected,
                "{input}"
            );
            if expected.is_none() {
                assert!(extra.is_none(), "{input}: no marker kept");
            }
        }
        // Beside a sibling component the invalid value
        // drops alone: no field, no marker, no saved entry.
        let input = parse(
            r#"{"minecraft:map_post_processing":"bogus","minecraft:map_id":7}"#,
        );
        let (_, extra) = decode_components(Some(&input));
        let data = extra.expect("map id modelled");
        assert_eq!(data.map_post_processing, None);
        assert_eq!(data.map_id, Some(7));
        assert!(data.other.is_empty());
        // The setter path agrees: a bogus value replaces a
        // live `scale` with nothing, not with `scale` again.
        let mut map = ItemStack::new("minecraft:filled_map", 1);
        map.data_mut().map_post_processing = Some(1);
        map.data_mut().set_other(
            "minecraft:map_post_processing",
            Some(Tag::String("bogus".into())),
        );
        assert_eq!(
            map.data().and_then(|d| d.map_post_processing),
            None
        );
        assert!(!map.carries_component(
            None,
            "minecraft:map_post_processing"
        ));
    }

    #[test]
    fn set_components_rejects_invalid_durability_or_contained_counts() {
        let items = crate::items::Items::empty();
        let mut stack = ItemStack::new("minecraft:compass", 1);
        let nested =
            r#"{id:"minecraft:compass",count:2,components:{"minecraft:max_stack_size":1}}"#;
        for invalid in [
            r#""minecraft:max_damage":1"#.to_owned(),
            format!(r#""minecraft:container":[{{slot:0,item:{nested}}}]"#),
            format!(r#""minecraft:charged_projectiles":[{nested}]"#),
            format!(r#""minecraft:bundle_contents":[{nested}]"#),
        ] {
            let snbt = format!(r#"{{"minecraft:rarity":"rare",{invalid}}}"#);
            apply_components_and_validate(&mut stack, &patch(&snbt), &items);
            assert_eq!(encode_components(&stack), None, "{invalid}");
        }
    }

    #[test]
    fn set_components_keeps_overstacked_grandchild_templates() {
        let items = crate::items::Items::empty();
        let mut bundle = ItemStack::new("minecraft:bundle", 1);
        let change = patch(
            r#"{bundle_contents:[{id:"chest",components:{container:[{slot:0,item:{
            id:"compass",count:2,components:{max_stack_size:1}
        }}]}}]}"#,
        );
        apply_components_and_validate(&mut bundle, &change, &items);
        let chest = &bundle.data().unwrap().bundle_contents[0];
        let compass = &chest.data().unwrap().container[0].1;
        assert_eq!(&*compass.item, "minecraft:compass");
        assert_eq!(compass.count, 2);
        assert_eq!(compass.own_max_stack_size(), Some(1));
    }

    #[test]
    fn set_components_validates_unqualified_item_templates() {
        let root =
            std::env::temp_dir().join(format!("h20490-item-templates-{}", std::process::id()));
        std::fs::create_dir_all(root.join("data/minecraft/loot_table")).unwrap();
        std::fs::write(
            root.join("items.json"),
            r#"{"minecraft:ender_pearl":{"minecraft:max_stack_size":16}}"#,
        )
        .unwrap();
        let items = crate::items::Items::catalog(
            &root,
            &horizon_world::loot::PackOverlay::NONE,
            &horizon_world::item_defaults::read(&root).unwrap(),
        )
        .unwrap();
        std::fs::remove_dir_all(root).unwrap();
        for (item, invalid) in [
            (
                "minecraft:chest",
                r#"{"minecraft:container":[{slot:0,item:{id:"ender_pearl",count:17}}]}"#,
            ),
            (
                "minecraft:bundle",
                r#"{"minecraft:bundle_contents":[{id:"ender_pearl",count:17}]}"#,
            ),
            (
                "minecraft:bundle",
                r#"{bundle_contents:[{id:"compass",count:2,components:{max_stack_size:1}}]}"#,
            ),
            (
                "minecraft:bundle",
                r#"{bundle_contents:[{id:"compass",components:{max_stack_size:100}}]}"#,
            ),
            (
                "minecraft:chest",
                r#"{container:[{slot:0,item:{id:"compass",count:2,components:{max_stack_size:1}}}]}"#,
            ),
            (
                "minecraft:crossbow",
                r#"{charged_projectiles:[{id:"arrow",count:2,components:{max_stack_size:1}}]}"#,
            ),
        ] {
            let mut stack = ItemStack::new(item, 1);
            apply_components_and_validate(&mut stack, &patch(invalid), &items);
            assert_eq!(encode_components(&stack), None, "{invalid}");
        }
        let mut bundle = ItemStack::new("minecraft:bundle", 1);
        apply_components_and_validate(
            &mut bundle,
            &patch(r#"{"minecraft:bundle_contents":[{id:"ender_pearl",count:3},"ender_pearl"]}"#),
            &items,
        );
        let pearls = &bundle.data().unwrap().bundle_contents;
        assert_eq!(pearls.len(), 2);
        assert!(
            pearls
                .iter()
                .all(|pearl| &*pearl.item == "minecraft:ender_pearl")
        );
        let contents = crate::bundle::Contents::from_items(&items, pearls.clone()).unwrap();
        assert_eq!(contents.weight_fraction(), 0.25);

        apply_components_and_validate(
            &mut bundle,
            &patch(
                r#"{bundle_contents:[{id:"chest",components:{container:[{slot:0,item:{
                id:"compass",components:{max_stack_size:1b,custom_data:{max_stack_size:100}}
            }}]}}]}"#,
            ),
            &items,
        );
        let chest = &bundle.data().unwrap().bundle_contents[0];
        let compass = &chest.data().unwrap().container[0].1;
        assert_eq!(compass.own_max_stack_size(), Some(1));
        assert_eq!(
            encode_components(compass).unwrap(),
            Tag::Compound(patch(
                r#"{"minecraft:max_stack_size":1,"minecraft:custom_data":{max_stack_size:100}}"#
            )),
        );
    }

    /// `PatchedDataComponentMap.applyPatch`: values equal to the loaded prototype (whose
    /// JSON numbers load as their narrowest tag) leave the patch; differing values,
    /// removals of its components and components it lacks stay; a removal of one it lacks goes.
    #[test]
    fn values_equal_to_the_prototype_leave_the_patch() {
        let prototype = |json: serde_json::Value| {
            horizon_core::json_nbt::json_to_compound(json.as_object().unwrap()).unwrap()
        };
        let pickaxe = prototype(serde_json::json!({
            "minecraft:damage": 0, "minecraft:max_damage": 250,
            "minecraft:max_stack_size": 1, "minecraft:repair_cost": 0,
            "minecraft:enchantments": {}
        }));
        let built = |item: &str, snbt: &str, prototype: &horizon_core::nbt::Compound| {
            let patch = horizon_core::nbt::parse_snbt(snbt).unwrap().0;
            let (damage, extra) = decode_components_for_item(item, Some(&patch));
            let mut stack = ItemStack {
                stack_id: horizon_core::provenance::StackId::NONE,
                item: item.into(),
                count: 1,
                damage,
                extra,
            };
            drop_prototype_values(&mut stack, prototype);
            encode_components(&stack)
        };
        let snbt = |text: &str| Some(horizon_core::nbt::parse_snbt(text).unwrap().0);
        let iron = "minecraft:iron_pickaxe";
        for equal in [
            r#"{"minecraft:damage":0}"#,
            r#"{"minecraft:damage":0,"minecraft:max_damage":250}"#,
            r#"{"minecraft:repair_cost":0,"minecraft:max_stack_size":1}"#,
            r#"{"minecraft:enchantments":{}}"#,
        ] {
            assert_eq!(built(iron, equal, &pickaxe), None, "{equal}");
        }
        for kept in [
            r#"{"minecraft:damage":32}"#,
            r#"{"minecraft:max_damage":100}"#,
            r#"{"!minecraft:damage":{}}"#,
            r#"{"minecraft:custom_data":{keep:87}}"#,
        ] {
            assert_eq!(built(iron, kept, &pickaxe), snbt(kept), "{kept}");
        }
        assert_eq!(
            built(
                iron,
                r#"{"!minecraft:custom_name":{},"minecraft:custom_data":{keep:87}}"#,
                &pickaxe,
            ),
            snbt(r#"{"minecraft:custom_data":{keep:87}}"#)
        );
        assert_eq!(
            built(
                iron,
                r#"{"minecraft:damage":32,"minecraft:max_damage":250,"minecraft:custom_data":{keep:87}}"#,
                &pickaxe,
            ),
            snbt(r#"{"minecraft:damage":32,"minecraft:custom_data":{keep:87}}"#)
        );
        // Raw NBT keeps its tag types, also inside lists and compounds; a typed
        // float default that loads from JSON as an integer still equals the float.
        let raw = prototype(serde_json::json!({
            "minecraft:custom_data": {"k": 1, "l": [1]},
            "minecraft:minimum_attack_charge": 1
        }));
        let stick = "minecraft:stick";
        for kept in [
            r#"{"minecraft:custom_data":{k:1,l:[1b]}}"#,
            r#"{"minecraft:custom_data":{k:1s,l:[1b]}}"#,
            r#"{"minecraft:minimum_attack_charge":0.5f}"#,
        ] {
            assert_eq!(built(stick, kept, &raw), snbt(kept), "{kept}");
        }
        for equal in [
            r#"{"minecraft:custom_data":{k:1b,l:[1b]}}"#,
            r#"{"minecraft:minimum_attack_charge":1.0f}"#,
        ] {
            assert_eq!(built(stick, equal, &raw), None, "{equal}");
        }
        assert!(same_component_value(
            "minecraft:max_damage",
            &Tag::Int(250),
            &Tag::Short(250)
        ));
        assert!(!same_component_value(
            "minecraft:custom_data",
            &Tag::compound([("k", Tag::Int(1))]),
            &Tag::compound([("k", Tag::Byte(1))])
        ));
        // A nested stack's raw NBT stays exact inside an item-carrying component.
        let bundle = |k: Tag| {
            Tag::List(vec![Tag::compound([
                ("id", Tag::String("minecraft:stone".into())),
                ("count", Tag::Int(1)),
                (
                    "components",
                    Tag::compound([("minecraft:custom_data", Tag::compound([("k", k)]))]),
                ),
            ])])
        };
        assert!(!same_component_value(
            "minecraft:bundle_contents",
            &bundle(Tag::Byte(1)),
            &bundle(Tag::Int(1))
        ));
        // `Codec.INT` reads 250.5f as 250: the prototype's value, so it leaves the patch.
        assert!(same_component_value(
            "minecraft:max_damage",
            &Tag::Float(250.5f32.to_bits()),
            &Tag::Short(250)
        ));
        assert_eq!(
            built(iron, r#"{"minecraft:max_damage":250.5f}"#, &pickaxe),
            None
        );
        assert_eq!(
            built(iron, r#"{"minecraft:max_damage":251.5f}"#, &pickaxe),
            snbt(r#"{"minecraft:max_damage":251.5f}"#)
        );

        // The effective components: the prototype under the patch, removals out.
        let mut removed = ItemStack::new(iron, 1);
        removed
            .data_mut()
            .set_other("!minecraft:damage", Some(Tag::Compound(Default::default())));
        removed
            .data_mut()
            .set_other("minecraft:max_damage", Some(Tag::Int(100)));
        let effective = Tag::Compound(effective_components(&removed, Some(&pickaxe)));
        assert_eq!(effective.get("minecraft:damage"), None);
        assert_eq!(effective.get("minecraft:max_damage"), Some(&Tag::Int(100)));
        assert_eq!(
            effective.get("minecraft:max_stack_size"),
            Some(&Tag::Byte(1))
        );

        // A stick has no durability of its own: its patch's zero and maximum both stay.
        let stick = prototype(serde_json::json!({"minecraft:max_stack_size": 64}));
        let durable = r#"{"minecraft:damage":0,"minecraft:max_damage":20}"#;
        assert_eq!(built("minecraft:stick", durable, &stick), snbt(durable));

        // Runtime-only state survives the rebuild of the patch.
        let mut map = ItemStack::new("minecraft:filled_map", 1);
        map.data_mut()
            .set_other("minecraft:max_stack_size", Some(Tag::Int(64)));
        map.data_mut().map_post_processing = Some(1);
        let filled = prototype(serde_json::json!({"minecraft:max_stack_size": 64}));
        drop_prototype_values(&mut map, &filled);
        assert_eq!(encode_components(&map), None);
        assert_eq!(map.data().and_then(|d| d.map_post_processing), Some(1));
    }

    /// `ItemEnchantments.equals` compares a level map: the same enchantments in
    /// another order are the same component, so the stacks stack, merge and match
    /// (and hash alike); another level is still a different component.
    #[test]
    fn enchantments_compare_as_a_map_whatever_their_order() {
        let hash = |stack: &ItemStack| {
            let mut state = std::collections::hash_map::DefaultHasher::new();
            stack.hash_item_and_components(&mut state);
            state.finish()
        };
        for item in ["minecraft:diamond_sword", "minecraft:enchanted_book"] {
            let enchanted = |levels: &[(&str, u32)]| {
                let mut stack = ItemStack::new(item, 1);
                for (id, level) in levels {
                    stack.enchant(id, *level);
                }
                stack
            };
            let a = enchanted(&[("minecraft:sharpness", 5), ("minecraft:unbreaking", 3)]);
            let b = enchanted(&[("minecraft:unbreaking", 3), ("minecraft:sharpness", 5)]);
            // Each keeps the order it was given in, for saving and sending.
            assert_ne!(
                a.crafting_enchantments(),
                b.crafting_enchantments(),
                "{item}"
            );
            assert!(a.same_item_same_components(&b), "{item}");
            assert!(a.matches(&b), "{item}");
            assert_eq!(hash(&a), hash(&b), "{item}");
            let c = enchanted(&[("minecraft:unbreaking", 2), ("minecraft:sharpness", 5)]);
            assert!(!a.same_item_same_components(&c), "{item}");
            let d = enchanted(&[("minecraft:sharpness", 5)]);
            assert!(!a.same_item_same_components(&d), "{item}");
        }
    }

    /// A list may repeat an id (the vectors are public; two spellings of one id
    /// decode to one key). The lookup reads the first entry but the saved map
    /// keeps the last, so such a list only equals the very same list, in order.
    #[test]
    fn a_list_repeating_an_id_only_equals_the_same_list() {
        let hash = |stack: &ItemStack| {
            let mut state = std::collections::hash_map::DefaultHasher::new();
            stack.hash_item_and_components(&mut state);
            state.finish()
        };
        let sword = |levels: &[(&str, u32)]| {
            let mut stack = ItemStack::new("minecraft:diamond_sword", 1);
            stack.data_mut().enchantments =
                levels.iter().map(|(id, l)| (Arc::from(*id), *l)).collect();
            stack
        };
        let one_five = sword(&[("minecraft:sharpness", 1), ("minecraft:sharpness", 5)]);
        let five_one = sword(&[("minecraft:sharpness", 5), ("minecraft:sharpness", 1)]);
        let one = sword(&[("minecraft:sharpness", 1)]);
        assert!(!one_five.same_item_same_components(&five_one));
        assert!(!one_five.same_item_same_components(&one));
        assert!(!one.same_item_same_components(&one_five));
        let again = sword(&[("minecraft:sharpness", 1), ("minecraft:sharpness", 5)]);
        assert!(one_five.same_item_same_components(&again));
        assert_eq!(hash(&one_five), hash(&again));
        // Distinct ids in another order are still equal, and hash alike.
        let a = sword(&[("minecraft:sharpness", 1), ("minecraft:unbreaking", 3)]);
        let b = sword(&[("minecraft:unbreaking", 3), ("minecraft:sharpness", 1)]);
        assert!(a.same_item_same_components(&b));
        assert_eq!(hash(&a), hash(&b));
    }

    /// The long-list path of the map comparison (past the
    /// allocation-free small-list scan): a long distinct-id
    /// list still equals and hashes like its reverse, one
    /// changed level breaks it, and a long list repeating an
    /// id still only equals the identical list. A length
    /// mismatch against a repeated-id list is unequal without
    /// the repeat scan deciding it.
    #[test]
    fn long_enchantment_lists_compare_and_hash_as_a_map() {
        let hash = |stack: &ItemStack| {
            let mut state = std::collections::hash_map::DefaultHasher::new();
            stack.hash_item_and_components(&mut state);
            state.finish()
        };
        let sword = |levels: Levels| {
            let mut stack = ItemStack::new("minecraft:diamond_sword", 1);
            stack.data_mut().enchantments = levels;
            stack
        };
        let levels: Levels = (0..64)
            .map(|i| (Arc::from(format!("minecraft:e{i}").as_str()), i % 5 + 1))
            .collect();
        let reversed: Levels = levels.iter().rev().cloned().collect();
        let a = sword(levels.clone());
        let b = sword(reversed);
        assert!(a.same_item_same_components(&b));
        assert_eq!(hash(&a), hash(&b));
        let mut changed = levels.clone();
        changed[63].1 += 1;
        assert!(!a.same_item_same_components(&sword(changed)));
        // Same entries, one id repeated and another dropped:
        // the permuted duplicate list is not the same map.
        let mut duplicated = levels;
        duplicated[63] = duplicated[0].clone();
        let permuted: Levels = duplicated.iter().rev().cloned().collect();
        let dup = sword(duplicated.clone());
        assert!(!dup.same_item_same_components(&sword(permuted)));
        assert!(dup.same_item_same_components(&sword(duplicated.clone())));
        assert_eq!(hash(&dup), hash(&sword(duplicated.clone())));
        duplicated.pop();
        assert!(!dup.same_item_same_components(&sword(duplicated)));
    }

    /// `set_banner_pattern` (and `set_components`) hand a banner's layers over
    /// as a component; the renderer and the tooltip read `banner_patterns`, so
    /// they have to come out of it.
    #[test]
    fn a_loot_banner_patterns_component_dresses_the_banner() {
        let mut stack = ItemStack::new("minecraft:white_banner", 1);
        stack.data_mut().set_loot_component(
            "minecraft:banner_patterns",
            &Some(
                horizon_core::json_nbt::json_to_tag(&serde_json::json!([
                    {"pattern": "minecraft:stripe_bottom", "color": "red"},
                    {"pattern": "minecraft:border", "color": "blue"},
                ]))
                .unwrap(),
            ),
        );
        let layers = &stack.data().expect("a component box").banner_patterns;
        assert_eq!(
            layers,
            &[
                BannerLayer::new("minecraft:stripe_bottom", "red"),
                BannerLayer::new("minecraft:border", "blue"),
            ]
        );
        // A null component takes them off again.
        stack
            .data_mut()
            .set_loot_component("minecraft:banner_patterns", &None);
        assert!(stack.data().is_none_or(|d| d.banner_patterns.is_empty()));
    }

    /// `set_book_cover` (and `set_components`) hand a written book's content
    /// over as a component; the fields the tooltip and the reading screen read
    /// have to come out of it, not just sit in `other` unread.
    #[test]
    fn a_loot_written_book_component_fills_the_book() {
        let mut stack = ItemStack::new("minecraft:written_book", 1);
        stack.data_mut().set_loot_component(
            "minecraft:written_book_content",
            &Some(
                horizon_core::json_nbt::json_to_tag(&serde_json::json!({
                    "title": {"raw": "A Guide"},
                    "author": "Cartographer",
                    "generation": 2,
                    "pages": [{"raw": "page one"}, {"raw": "page two"}],
                }))
                .unwrap(),
            ),
        );
        let book = stack
            .data()
            .and_then(|d| d.written.as_ref())
            .expect("content");
        assert_eq!(book.title, "A Guide");
        assert_eq!(book.author, "Cartographer");
        assert_eq!(book.generation, 2);
        assert_eq!(book.pages, ["page one", "page two"]);
        // A null component is no component.
        stack
            .data_mut()
            .set_loot_component("minecraft:written_book_content", &None);
        assert!(stack.data().is_none_or(|d| d.written.is_none()));
    }

    /// A stack's own `attribute_modifiers` replace its type's whole; a removed
    /// component leaves none (`getOrDefault`).
    #[test]
    fn a_stacks_own_attribute_modifiers_replace_the_types() {
        let entry = |attribute: &str, id: &str, amount: f64, slot: Option<&str>| {
            let mut e = vec![
                ("type", Tag::String(attribute.into())),
                ("id", Tag::String(id.into())),
                ("amount", Tag::Double(amount.to_bits())),
                ("operation", Tag::String("add_value".into())),
            ];
            if let Some(slot) = slot {
                e.push(("slot", Tag::String(slot.into())));
            }
            Tag::compound(e)
        };
        let types = vec![ModifierRow::new(
            "minecraft:attack_damage",
            "minecraft:base_attack_damage",
            6.0,
            "add_value",
            "mainhand",
        )];
        let mut stack = ItemStack::new("minecraft:diamond_sword", 1);
        assert_eq!(&*stack.default_attribute_modifiers_or(&types), &types[..]);
        stack.data_mut().set_other(
            "minecraft:attribute_modifiers",
            Some(Tag::List(vec![
                entry("minecraft:armor", "test:plate", 2.0, Some("chest")),
                entry("minecraft:luck", "test:charm", 1.0, None),
                // No amount: not an entry.
                Tag::compound([("type", Tag::String("minecraft:luck".into()))]),
                // An operation the codec does not name is not an
                // entry either: it must not apply as `add_value`.
                Tag::compound([
                    ("type", Tag::String("minecraft:armor".into())),
                    ("id", Tag::String("test:bogus_op".into())),
                    ("amount", Tag::Double(9.0f64.to_bits())),
                    ("operation", Tag::String("multiply".into())),
                ]),
                // Nor is a slot no `EquipmentSlotGroup` names,
                // nor a present non-string slot (only an absent
                // one defaults to `any`).
                entry("minecraft:armor", "test:bogus_slot", 9.0, Some("pocket")),
                Tag::compound([
                    ("type", Tag::String("minecraft:armor".into())),
                    ("id", Tag::String("test:typed_slot".into())),
                    ("amount", Tag::Double(9.0f64.to_bits())),
                    ("operation", Tag::String("add_value".into())),
                    ("slot", Tag::Int(0)),
                ]),
                // Nor a `type`/`id` that is no `Identifier`, or
                // has an empty path.
                entry("", "test:no_type", 9.0, None),
                entry("minecraft:armor", "Bad Id!", 9.0, None),
                // Bare and `:path` spellings canonicalise to the
                // `minecraft:` row a lookup matches.
                entry("luck", ":bare_charm", 3.0, Some("hand")),
            ])),
        );
        let own = stack.default_attribute_modifiers_or(&types);
        assert_eq!(
            &*own,
            &[
                ModifierRow::new("minecraft:armor", "test:plate", 2.0, "add_value", "chest"),
                ModifierRow::new("minecraft:luck", "test:charm", 1.0, "add_value", "any"),
                ModifierRow::new(
                    "minecraft:luck",
                    "minecraft:bare_charm",
                    3.0,
                    "add_value",
                    "hand",
                ),
            ][..]
        );
        let mut removed = ItemStack::new("minecraft:diamond_sword", 1);
        removed.data_mut().set_other(
            "!minecraft:attribute_modifiers",
            Some(Tag::compound(Vec::<(&str, Tag)>::new())),
        );
        assert!(removed.default_attribute_modifiers_or(&types).is_empty());
        // `matches` also compares the count.
        let one = ItemStack::new("minecraft:diamond_sword", 1);
        assert!(one.matches(&ItemStack::new("minecraft:diamond_sword", 1)));
        assert!(!one.matches(&ItemStack::new("minecraft:diamond_sword", 2)));
        assert!(!one.matches(&stack));
    }

    #[test]
    fn an_empty_enchanted_book_patch_is_elided_only_when_saved() {
        let stack = parse_stack(r#"{id:"minecraft:enchanted_book",count:1,components:{"minecraft:stored_enchantments":{}}}"#)
            .unwrap().unwrap();
        let live = components_tag(stack.damage, stack.data());
        assert!(
            live.as_ref()
                .unwrap()
                .get("minecraft:stored_enchantments")
                .is_some()
        );
        // Presence is one raw marker, not a duplicate pair: a second
        // entry would make this stack unequal to (and hash unlike)
        // the same stack built with a single marker.
        assert_eq!(
            stack
                .data()
                .unwrap()
                .other
                .iter()
                .filter(|(key, _)| key == "minecraft:stored_enchantments")
                .count(),
            1
        );
        assert_eq!(
            crate::item_nbt::item_to_nbt(&stack),
            horizon_core::nbt::parse_snbt(r#"{id:"minecraft:enchanted_book",count:1}"#)
                .unwrap()
                .0,
        );
        assert_eq!(
            components_tag(stack.damage, stack.data()),
            live,
            "saving must not remove live presence"
        );
    }

    #[test]
    fn nondefault_stored_enchantment_patches_are_preserved() {
        for (item, patch) in [
            ("minecraft:book", r#"{"minecraft:stored_enchantments":{}}"#),
            ("minecraft:stone", r#"{"minecraft:stored_enchantments":{}}"#),
            (
                "minecraft:enchanted_book",
                r#"{"minecraft:stored_enchantments":{"minecraft:sharpness":1}}"#,
            ),
            (
                "minecraft:enchanted_book",
                r#"{"!minecraft:stored_enchantments":{}}"#,
            ),
        ] {
            let expected = horizon_core::nbt::parse_snbt(patch).unwrap().0;
            let stack = parse_stack(&format!("{{id:'{item}',count:1,components:{patch}}}"))
                .unwrap()
                .unwrap();
            assert_eq!(encode_components(&stack), Some(expected), "{item}: {patch}");
        }
    }

    #[test]
    fn an_empty_book_patch_keeps_unrelated_components() {
        let stack = parse_stack(r#"{id:"minecraft:enchanted_book",count:1,components:{"minecraft:stored_enchantments":{},"minecraft:custom_data":{keep:7}}}"#).unwrap().unwrap();
        let expected = horizon_core::nbt::parse_snbt(r#"{"minecraft:custom_data":{keep:7}}"#)
            .unwrap()
            .0;
        assert_eq!(encode_components(&stack), Some(expected));
    }

    #[test]
    fn inline_trim_is_modeled_and_saved_without_raw_fallback() {
        let source = horizon_core::nbt::parse_snbt(r#"{id:"minecraft:diamond_chestplate",count:1,components:{"minecraft:custom_data":{keep:284},"minecraft:trim":{material:{palette_id:"minecraft:gold",description:"Inline material"},pattern:{asset_id:"minecraft:coast",description:"Inline pattern",decal:0b}}}}"#).unwrap().0;
        let decoded = crate::item_nbt::item_from_nbt(&source).unwrap();
        let data = decoded.data().unwrap();
        assert!(
            data.trim.is_some(),
            "inline trim must be adopted into the actual model"
        );
        assert!(data.other("minecraft:trim").is_none(), "not a raw fallback");
        let mut fresh = ItemStack::new("minecraft:diamond_chestplate", 1);
        fresh.data_mut().trim = data.trim.clone();
        fresh.data_mut().set_other(
            "minecraft:custom_data",
            Some(Tag::compound([("keep", Tag::Int(284))])),
        );
        for stack in [&decoded, &fresh] {
            assert_eq!(
                components_tag(0, stack.data()),
                source.get("components").cloned()
            );
            assert_eq!(crate::item_nbt::item_to_nbt(stack), source);
        }
    }

    fn check_lodestone_saved_default(decoded: bool) {
        const TRACKER: &str = "minecraft:lodestone_tracker";
        const CUSTOM: &str = "minecraft:custom_data";
        let target = Tag::compound([
            ("dimension", Tag::String("minecraft:overworld".into())),
            ("pos", Tag::IntArray(vec![12, 200, 12])),
        ]);
        let custom = Tag::compound([("keep", Tag::Int(17))]);
        assert_eq!(
            encode_components(&ItemStack::new("minecraft:compass", 1)),
            None
        );
        let mut only_custom = ItemStack::new("minecraft:compass", 1);
        only_custom
            .data_mut()
            .set_other(CUSTOM, Some(custom.clone()));
        assert_eq!(
            encode_components(&only_custom),
            Some(Tag::compound([(CUSTOM, custom.clone())]))
        );
        // The valid false and absent controls precede the old true-default failure.
        for (tracked, has_target) in [
            (Some(false), true),
            (None, true),
            (Some(true), true),
            (Some(true), false),
        ] {
            let mut fields = Vec::new();
            let mut expected_fields = Vec::new();
            if has_target {
                fields.push(("target", target.clone()));
                expected_fields.push(("target", target.clone()));
            }
            if let Some(value) = tracked {
                fields.push(("tracked", Tag::Byte(i8::from(value))));
                if !value {
                    expected_fields.push(("tracked", Tag::Byte(0)));
                }
            }
            let source = Tag::compound(fields);
            let input = Tag::compound([(TRACKER, source.clone()), (CUSTOM, custom.clone())]);
            let expected = Tag::compound([
                (TRACKER, Tag::compound(expected_fields)),
                (CUSTOM, custom.clone()),
            ]);
            let stack = if decoded {
                let (damage, extra) = decode_components(Some(&input));
                ItemStack {
                    damage,
                    extra,
                    ..ItemStack::new("minecraft:compass", 1)
                }
            } else {
                let mut fresh = ItemStack::new("minecraft:compass", 1);
                assert!(fresh.extra.is_none());
                fresh.data_mut().set_other(TRACKER, Some(source.clone()));
                fresh.data_mut().set_other(CUSTOM, Some(custom.clone()));
                fresh
            };
            {
                assert_eq!(stack.data().unwrap().other(TRACKER), Some(&source));
                assert_eq!(encode_components(&stack), Some(expected.clone()));
                assert_eq!(components_tag(0, stack.data()), Some(input.clone()));
                let saved = crate::item_nbt::item_to_nbt(&stack);
                assert_eq!(saved.get("components"), Some(&expected));
                assert_eq!(
                    saved.get("id"),
                    Some(&Tag::String("minecraft:compass".into()))
                );
                assert_eq!(saved.get("count"), Some(&Tag::Int(1)));
                assert_eq!(stack.data().unwrap().other(TRACKER), Some(&source));
            }
        }
        let mut targetless = ItemStack::new("minecraft:compass", 1);
        targetless
            .data_mut()
            .set_other(TRACKER, Some(Tag::compound([("tracked", Tag::Byte(1))])));
        assert_eq!(
            encode_components(&targetless),
            Some(Tag::compound([(
                TRACKER,
                Tag::Compound(Default::default())
            )]))
        );
    }

    #[test]
    fn lodestone_tracker_saved_default_decoded() {
        check_lodestone_saved_default(true);
    }

    #[test]
    fn lodestone_tracker_saved_default_fresh_model() {
        check_lodestone_saved_default(false);
    }

    #[test]
    fn numeric_damage_decodes_and_saves_as_a_modelled_int() {
        let keep = Tag::compound([("keep", Tag::Int(87))]);
        for (raw, expected) in [
            (None, 0),
            (Some(Tag::Byte(1)), 1),
            (Some(Tag::Short(1)), 1),
            (Some(Tag::Int(1)), 1),
            (Some(Tag::Long(4_294_967_297)), 1),
            (Some(Tag::Float(1.5_f32.to_bits())), 1),
            (Some(Tag::Double(2.75_f64.to_bits())), 2),
            (Some(Tag::Float((-0.5_f32).to_bits())), 0),
            (
                Some(Tag::Float(2_147_483_648_f32.to_bits())),
                i32::MAX as u32,
            ),
            (Some(Tag::Double(1.0e20_f64.to_bits())), i32::MAX as u32),
        ] {
            let mut entries = vec![("minecraft:custom_data", keep.clone())];
            if let Some(raw) = &raw {
                entries.push(("minecraft:damage", raw.clone()));
            }
            let (damage, extra) = decode_components(Some(&Tag::compound(entries)));
            let loaded = ItemStack {
                damage,
                extra,
                ..ItemStack::new("minecraft:diamond_pickaxe", 1)
            };
            assert_eq!(loaded.damage, expected, "{raw:?}");
            assert!(loaded.wire_patch().is_none());
            assert!(loaded.data().unwrap().other("minecraft:damage").is_none());
            let saved = crate::item_nbt::item_to_nbt(&loaded);
            assert_eq!(
                saved
                    .get("components")
                    .and_then(|c| c.get("minecraft:damage")),
                raw.is_some().then_some(&Tag::Int(expected as i32)),
                "{raw:?}"
            );
            assert_eq!(
                saved
                    .get("components")
                    .unwrap()
                    .get("minecraft:custom_data"),
                Some(&keep)
            );
            // No retained source or wire patch: only modelled damage is saved.
            let mut fresh = ItemStack::new("minecraft:diamond_pickaxe", 1);
            fresh.damage = expected;
            fresh
                .data_mut()
                .set_other("minecraft:custom_data", Some(keep.clone()));
            fresh.data_mut().damage_set = expected == 0 && raw.is_some();
            assert_eq!(crate::item_nbt::item_to_nbt(&fresh), saved);
        }
    }

    #[test]
    fn potion_custom_effect_icons_save_the_codec_default() {
        let parse = |text: &str| horizon_core::nbt::parse_snbt(text).unwrap().0;
        for (flags, icon) in [
            ("", 1),
            (",show_icon:0b", 0),
            (",show_icon:1b", 1),
            (",show_particles:0b", 0),
            (",show_particles:0b,show_icon:0b", 0),
            (",show_particles:0b,show_icon:1b,ambient:1b", 1),
        ] {
            let contents = |suffix: &str| {
                format!(
                    r#"{{potion:"minecraft:water",custom_color:123456,custom_effects:[{{id:"minecraft:speed",duration:100,amplifier:2{suffix}}}]}}"#
                )
            };
            let input = parse(&format!(
                r#"{{"minecraft:potion_contents":{},"minecraft:custom_data":{{keep:7}}}}"#,
                contents(flags)
            ));
            let expected = parse(&format!(
                r#"{{"minecraft:potion_contents":{},"minecraft:custom_data":{{keep:7}}}}"#,
                contents(&format!("{flags},show_icon:{icon}b"))
            ));
            let (damage, extra) = decode_components(Some(&input));
            let decoded = ItemStack {
                damage,
                extra,
                ..ItemStack::new("minecraft:potion", 1)
            };
            assert_eq!(
                encode_components(&decoded),
                Some(expected.clone()),
                "decoded {flags}"
            );
            // Build a model directly, without decoded input or a retained raw patch.
            let mut fresh = ItemStack::new("minecraft:potion", 1);
            fresh.data_mut().potion = Some(Arc::from("minecraft:water"));
            let potion = input.get("minecraft:potion_contents").unwrap();
            for name in ["custom_color", "custom_effects"] {
                fresh
                    .data_mut()
                    .potion_extra
                    .push((name.into(), potion.get(name).unwrap().clone()));
            }
            fresh.data_mut().set_other(
                "minecraft:custom_data",
                input.get("minecraft:custom_data").cloned(),
            );
            assert_eq!(encode_components(&fresh), Some(expected), "modeled {flags}");
        }
        assert!(encode_components(&ItemStack::new("minecraft:potion", 1)).is_none());
        let mut base = ItemStack::new("minecraft:potion", 1);
        base.data_mut().potion = Some(Arc::from("minecraft:water"));
        assert_eq!(
            encode_components(&base),
            Some(parse(
                r#"{"minecraft:potion_contents":{potion:"minecraft:water"}}"#
            ))
        );
    }

    #[test]
    fn codec_int_fields_decode_any_numeric_tag() {
        let parse = |text: &str| horizon_core::nbt::parse_snbt(text).unwrap().0;
        // `Codec.INT` over `NbtOps` is `Number.intValue`: a float
        // truncates instead of modelling nothing. The integer-only
        // reader zeroed `repair_cost` beside its raw marker, dropped
        // the container entry (contained stack and all) for its
        // float `slot`, and lost `generation`/`flight_duration`.
        let input = parse(
            r#"{"minecraft:repair_cost":4.9f,"minecraft:container":[{slot:3.9f,item:{id:"minecraft:stone",count:2}}],"minecraft:written_book_content":{title:{raw:"T"},author:"A",generation:2.9f,pages:[{raw:"p"}]},"minecraft:fireworks":{flight_duration:2.9f},"minecraft:map_post_processing":0.9f}"#,
        );
        let (_, extra) = decode_components(Some(&input));
        let data = extra.expect("modelled components");
        assert_eq!(data.repair_cost, 4);
        assert_eq!(data.container.len(), 1);
        assert_eq!(data.container[0].0, 3);
        assert_eq!(&*data.container[0].1.item, "minecraft:stone");
        assert_eq!(
            data.written.as_ref().expect("written book").generation,
            2
        );
        assert_eq!(data.fireworks, Some((2, Vec::new())));
        assert_eq!(data.map_post_processing, Some(0));
        // Encode writes the ints the codec read, not zeroes.
        let stack = ItemStack {
            extra: Some(data),
            ..ItemStack::new("minecraft:shulker_box", 1)
        };
        let encoded = encode_components(&stack).expect("components");
        assert_eq!(
            encoded.get("minecraft:repair_cost"),
            Some(&Tag::Int(4))
        );
        let Some(Tag::List(slots)) = encoded.get("minecraft:container") else {
            panic!("container slots");
        };
        assert_eq!(slots[0].get("slot"), Some(&Tag::Int(3)));
        // A long wraps as `intValue` wraps it.
        let long = Tag::compound([(
            "minecraft:repair_cost",
            Tag::Long(4_294_967_301),
        )]);
        let (_, extra) = decode_components(Some(&long));
        assert_eq!(extra.expect("repair cost").repair_cost, 5);
        // A non-numeric value models nothing; decode's raw marker
        // keeps the component present instead.
        let (_, extra) =
            decode_components(Some(&parse(r#"{"minecraft:repair_cost":"4"}"#)));
        let data = extra.expect("raw marker");
        assert_eq!(data.repair_cost, 0);
        assert_eq!(
            data.other("minecraft:repair_cost"),
            Some(&Tag::String("4".into()))
        );
        // `show_particles` reads as the boolean it is: a float
        // `0.0` is false (not the absent default the icon then
        // follows), and a fraction is true (not truncated to 0).
        for (flags, icon) in [("show_particles:0.0f", 0), ("show_particles:0.5f", 1)] {
            let input = parse(&format!(
                r#"{{"minecraft:potion_contents":{{potion:"minecraft:water",custom_effects:[{{id:"minecraft:speed",duration:100,{flags}}}]}}}}"#
            ));
            let (damage, extra) = decode_components(Some(&input));
            let stack = ItemStack {
                damage,
                extra,
                ..ItemStack::new("minecraft:potion", 1)
            };
            let encoded = encode_components(&stack).expect("components");
            let Some(Tag::List(effects)) = encoded
                .get("minecraft:potion_contents")
                .and_then(|potion| potion.get("custom_effects"))
            else {
                panic!("custom effects");
            };
            assert_eq!(
                effects[0].get("show_icon"),
                Some(&Tag::Byte(icon)),
                "{flags}"
            );
        }
    }

    #[test]
    fn container_slots_are_one_stack_per_slot_in_range() {
        let parse = |text: &str| horizon_core::nbt::parse_snbt(text).unwrap().0;
        // `ItemContainerContents` is a 256-slot array and its
        // `slot` codec is `intRange(0, 255)`: an out-of-range
        // entry drops instead of clamping onto slot 0/255,
        // and two entries for one slot keep the last stack
        // in one row. A float slot still truncates (wave-7).
        let input = parse(
            r#"{"minecraft:container":[{slot:3,item:{id:"minecraft:stone"}},{slot:-1,item:{id:"minecraft:dirt"}},{slot:256,item:{id:"minecraft:dirt"}},{slot:3,item:{id:"minecraft:gold_ingot",count:2}},{slot:255.9f,item:{id:"minecraft:diamond"}}]}"#,
        );
        let (_, extra) = decode_components(Some(&input));
        let data = extra.expect("modelled container");
        let slots: Vec<(u8, &str, u32)> = data
            .container
            .iter()
            .map(|(slot, stack)| (*slot, &*stack.item, stack.count))
            .collect();
        assert_eq!(
            slots,
            [(3, "minecraft:gold_ingot", 2), (255, "minecraft:diamond", 1)]
        );
        // Encode saves exactly those rows: no fabricated
        // slot 0, no second slot-3 row to drop twice.
        let stack = ItemStack {
            extra: Some(data),
            ..ItemStack::new("minecraft:shulker_box", 1)
        };
        let encoded = encode_components(&stack).expect("components");
        let Some(Tag::List(rows)) = encoded.get("minecraft:container") else {
            panic!("container slots");
        };
        let saved: Vec<Option<&Tag>> =
            rows.iter().map(|row| row.get("slot")).collect();
        assert_eq!(saved, [Some(&Tag::Int(3)), Some(&Tag::Int(255))]);
        // The setter lands the same one-row-per-slot form.
        let mut fresh = ItemStack::new("minecraft:shulker_box", 1);
        fresh.data_mut().set_other(
            "minecraft:container",
            input.get("minecraft:container").cloned(),
        );
        assert_eq!(fresh.data().expect("container data").container.len(), 2);
        // Entries that all drop keep decode's raw marker:
        // the component stays present and encodes as
        // written, not as clamped slots 0 and 255.
        let input = parse(
            r#"{"minecraft:container":[{slot:-1,item:{id:"minecraft:dirt"}},{slot:300,item:{id:"minecraft:dirt"}}]}"#,
        );
        let (_, extra) = decode_components(Some(&input));
        let data = extra.expect("raw marker");
        assert!(data.container.is_empty());
        assert!(data.sets_component("minecraft:container"));
        assert_eq!(
            data.other("minecraft:container"),
            input.get("minecraft:container")
        );
        let stack = ItemStack {
            extra: Some(data),
            ..ItemStack::new("minecraft:shulker_box", 1)
        };
        assert_eq!(encode_components(&stack), Some(input));
    }

    #[test]
    fn map_decoration_types_round_trip_with_default_namespaces() {
        let parse = |text| horizon_core::nbt::parse_snbt(text).unwrap().0;
        let source = parse(
            r#"{"minecraft:map_decorations":{a:{type:"minecraft:mansion",x:10.5d,z:-20.0d,rotation:90.0f},"a+b":{type:"red_x",x:-1.25d,z:2.75d,rotation:-45.5f}},"minecraft:custom_data":{keep:7}}"#,
        );
        let expected = parse(
            r#"{"minecraft:map_decorations":{a:{type:"minecraft:mansion",x:10.5d,z:-20.0d,rotation:90.0f},"a+b":{type:"minecraft:red_x",x:-1.25d,z:2.75d,rotation:-45.5f}},"minecraft:custom_data":{keep:7}}"#,
        );
        assert!(decode_components(None).1.is_none());
        for input in [&source, &expected] {
            let (damage, extra) = decode_components(Some(input));
            assert_eq!(
                extra.as_ref().unwrap().other("minecraft:map_decorations"),
                expected.get("minecraft:map_decorations")
            );
            let loaded = ItemStack {
                damage,
                extra,
                ..ItemStack::new("minecraft:filled_map", 1)
            };
            assert_eq!(encode_components(&loaded), Some(expected.clone()));
            // A fresh model has no original NBT or retained component source.
            let mut fresh = ItemStack::new("minecraft:filled_map", 1);
            assert!(fresh.extra.is_none());
            for id in ["minecraft:map_decorations", "minecraft:custom_data"] {
                fresh.data_mut().set_other(id, input.get(id).cloned());
            }
            assert_eq!(encode_components(&fresh), Some(expected.clone()));
            assert!(fresh.data().unwrap().map_id.is_none());
        }
    }

    #[test]
    fn empty_map_decoration_patch_uses_filled_map_prototype() {
        let parse = |text| horizon_core::nbt::parse_snbt(text).unwrap().0;
        let empty = parse(r#"{"minecraft:map_decorations":{}}"#);
        assert!(decode_components(None).1.is_none());
        assert!(encode_components(&ItemStack::new("minecraft:filled_map", 1)).is_none());
        let mut fresh = ItemStack::new("minecraft:filled_map", 1);
        fresh
            .data_mut()
            .other
            .push(("minecraft:map_decorations".into(), parse("{}")));
        // The value codec has no item prototype; only the saved patch elides it.
        assert_eq!(components_tag(0, fresh.data()), Some(empty.clone()));
        assert!(encode_components(&fresh).is_none());
        let (damage, extra) = decode_components(Some(&empty));
        let loaded = ItemStack {
            damage,
            extra,
            ..ItemStack::new("minecraft:filled_map", 1)
        };
        let saved = crate::item_nbt::item_to_nbt(&loaded);
        assert_eq!(saved, parse(r#"{id:"minecraft:filled_map",count:1}"#));
        let back = crate::item_nbt::item_from_nbt(&saved).unwrap();
        assert!(encode_components(&back).is_none());
        let keep = parse(r#"{"minecraft:map_decorations":{},"minecraft:custom_data":{keep:7}}"#);
        let (damage, extra) = decode_components(Some(&keep));
        let stack = ItemStack {
            damage,
            extra,
            ..ItemStack::new("minecraft:filled_map", 1)
        };
        assert_eq!(
            encode_components(&stack),
            Some(parse(r#"{"minecraft:custom_data":{keep:7}}"#))
        );
    }

    #[test]
    fn nondefault_map_decoration_patches_round_trip() {
        let parse = |text| horizon_core::nbt::parse_snbt(text).unwrap().0;
        let nonempty = parse(
            r#"{"minecraft:map_decorations":{"a+b":{type:"minecraft:red_x",x:-1.25d,z:2.75d,rotation:-45.5f}},"minecraft:custom_data":{keep:7}}"#,
        );
        let removed =
            parse(r#"{"!minecraft:map_decorations":{},"minecraft:custom_data":{keep:7}}"#);
        let empty = parse(r#"{"minecraft:map_decorations":{}}"#);
        for (item, components) in [
            ("minecraft:filled_map", &nonempty),
            ("minecraft:stone", &nonempty),
            ("minecraft:filled_map", &removed),
            ("minecraft:stone", &empty),
            ("minecraft:map", &empty),
        ] {
            let (damage, extra) = decode_components(Some(components));
            let stack = ItemStack {
                damage,
                extra,
                ..ItemStack::new(item, 1)
            };
            assert_eq!(
                encode_components(&stack),
                Some(components.clone()),
                "{item}"
            );
            let back =
                crate::item_nbt::item_from_nbt(&crate::item_nbt::item_to_nbt(&stack)).unwrap();
            assert_eq!(encode_components(&back), Some(components.clone()), "{item}");
        }
    }

    fn check_hive_saved_patch(decoded: bool) {
        let parse = |text| horizon_core::nbt::parse_snbt(text).unwrap().0;
        let zero = parse(r#"{"minecraft:block_state":{honey_level:"0"}}"#);
        let keep = parse(
            r#"{"minecraft:block_state":{honey_level:"0"},"minecraft:custom_data":{keep:34}}"#,
        );
        let custom = parse(r#"{"minecraft:custom_data":{keep:34}}"#);
        let one = parse(r#"{"minecraft:block_state":{honey_level:"1"}}"#);
        let empty = parse(r#"{"minecraft:block_state":{}}"#);
        let extra = parse(r#"{"minecraft:block_state":{honey_level:"0",facing:"south"}}"#);
        let removed = parse(r#"{"!minecraft:block_state":{},"minecraft:custom_data":{keep:34}}"#);
        for item in ["minecraft:beehive", "minecraft:bee_nest", "minecraft:stone"] {
            assert!(encode_components(&ItemStack::new(item, 1)).is_none());
            for source in [&zero, &keep, &one, &empty, &extra, &removed] {
                let mut stack = ItemStack::new(item, 1);
                if decoded {
                    (stack.damage, stack.extra) = decode_components(Some(source));
                } else {
                    // A fresh model, without retained source NBT.
                    assert!(stack.extra.is_none());
                    let Tag::Compound(entries) = source else {
                        unreachable!()
                    };
                    for (id, value) in entries {
                        stack
                            .data_mut()
                            .set_other(&id.to_string_lossy(), Some(value.clone()));
                    }
                }
                let before = stack.data().cloned();
                assert_eq!(
                    components_tag(stack.damage, stack.data()),
                    Some(source.clone())
                );
                let saved = encode_components(&stack);
                // Saved patch canonicalization must not change live/unsaved values.
                assert_eq!(stack.data(), before.as_ref());
                assert_eq!(
                    components_tag(stack.damage, stack.data()),
                    Some(source.clone())
                );
                let expected = if item != "minecraft:stone" && source == &zero {
                    None
                } else if item != "minecraft:stone" && source == &keep {
                    Some(custom.clone())
                } else {
                    Some(source.clone())
                };
                assert_eq!(saved, expected, "{item}, decoded={decoded}, {source:?}");
                let tag = crate::item_nbt::item_to_nbt(&stack);
                assert_eq!(tag.get("components"), expected.as_ref());
                let back = crate::item_nbt::item_from_nbt(&tag).unwrap();
                assert_eq!(encode_components(&back), expected);
            }
        }
    }

    fn check_max_stack_saved_prototype(decoded: bool) {
        use crate::items::Items;
        use horizon_world::loot::PackOverlay;
        let root =
            std::env::temp_dir().join(format!("h088-prototypes-{}-{decoded}", std::process::id()));
        std::fs::create_dir_all(root.join("data/minecraft/loot_table")).unwrap();
        std::fs::write(root.join("items.json"), r#"{"minecraft:iron_helmet":{"minecraft:max_stack_size":1},"minecraft:stone":{"minecraft:max_stack_size":64},"minecraft:ender_pearl":{"minecraft:max_stack_size":16},"audit:changed":{"minecraft:max_stack_size":7},"audit:missing":{}}"#).unwrap();
        let items = Items::catalog(
            &root,
            &PackOverlay::NONE,
            &horizon_world::item_defaults::read(&root).unwrap(),
        )
        .unwrap();
        let parse = |text| horizon_core::nbt::parse_snbt(text).unwrap().0;
        for (id, prototype, has_default) in [
            ("minecraft:iron_helmet", 1, true),
            ("minecraft:stone", 64, true),
            ("minecraft:ender_pearl", 16, true),
            ("audit:changed", 7, true),
            ("audit:missing", 64, false),
            ("audit:unknown", 7, false),
        ] {
            assert!(encode_components_with_items(&ItemStack::new(id, 1), &items).is_none());
            for (key, value) in [
                ("minecraft:max_stack_size", Tag::Int(prototype)),
                ("minecraft:max_stack_size", Tag::Int(3)),
                ("!minecraft:max_stack_size", parse("{}")),
            ] {
                let input = Tag::compound([
                    (key, value.clone()),
                    ("minecraft:custom_data", parse("{keep:88}")),
                ]);
                let mut stack = ItemStack::new(id, 1);
                if decoded {
                    (stack.damage, stack.extra) = decode_components(Some(&input));
                } else {
                    assert!(stack.extra.is_none());
                    stack.data_mut().set_other(key, Some(value.clone()));
                    stack
                        .data_mut()
                        .set_other("minecraft:custom_data", Some(parse("{keep:88}")));
                }
                let before = stack.clone();
                assert_eq!(
                    components_tag(stack.damage, stack.data()),
                    Some(input.clone())
                );
                assert_eq!(
                    encode_components(&stack),
                    Some(input.clone()),
                    "context-free API stays unchanged"
                );
                let default = key == "minecraft:max_stack_size"
                    && value == Tag::Int(prototype)
                    && has_default;
                let expected = if default {
                    Some(parse(r#"{"minecraft:custom_data":{keep:88}}"#))
                } else {
                    Some(input.clone())
                };
                assert_eq!(
                    encode_components_with_items(&stack, &items),
                    expected,
                    "{id}, decoded={decoded}"
                );
                assert_eq!(
                    crate::item_nbt::item_to_nbt_with_items(&stack, &items).get("components"),
                    expected.as_ref()
                );
                assert_eq!(stack, before, "no live stack mutation");
                assert_eq!(components_tag(stack.damage, stack.data()), Some(input));
            }
            // Removing a sole default must also omit the empty components compound.
            let mut only = ItemStack::new(id, 1);
            only.data_mut()
                .set_other("minecraft:max_stack_size", Some(Tag::Int(prototype)));
            assert_eq!(
                encode_components_with_items(&only, &items).is_none(),
                has_default
            );
        }
        // Reload the same known item's prototype through the real catalog loader.
        std::fs::write(
            root.join("items.json"),
            r#"{"minecraft:stone":{"minecraft:max_stack_size":7}}"#,
        )
        .unwrap();
        let changed = Items::catalog(
            &root,
            &PackOverlay::NONE,
            &horizon_world::item_defaults::read(&root).unwrap(),
        )
        .unwrap();
        assert_eq!(items.get("minecraft:stone").unwrap().max_stack, 64);
        assert_eq!(changed.get("minecraft:stone").unwrap().max_stack, 7);
        for size in [7, 64] {
            let mut stack = ItemStack::new("minecraft:stone", 1);
            stack
                .data_mut()
                .set_other("minecraft:max_stack_size", Some(Tag::Int(size)));
            assert_eq!(
                encode_components_with_items(&stack, &items).is_none(),
                size == 64
            );
            assert_eq!(
                encode_components_with_items(&stack, &changed).is_none(),
                size == 7
            );
        }
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn decoded_max_stack_saved_patch_uses_loaded_prototype() {
        check_max_stack_saved_prototype(true);
    }
    #[test]
    fn modeled_max_stack_saved_patch_uses_loaded_prototype() {
        check_max_stack_saved_prototype(false);
    }
    #[test]
    fn decoded_hive_saved_patch_uses_whole_prototype() {
        check_hive_saved_patch(true);
    }

    #[test]
    fn fresh_hive_saved_patch_uses_whole_prototype() {
        check_hive_saved_patch(false);
    }

    #[test]
    fn an_absent_enchantments_component_is_not_enchantable() {
        let mut stack = ItemStack::new("minecraft:diamond_sword", 1);
        stack.data_mut().set_other(
            "!minecraft:enchantments",
            Some(horizon_core::nbt::Tag::compound(Vec::<(
                &str,
                horizon_core::nbt::Tag,
            )>::new())),
        );
        stack.enchant("minecraft:sharpness", 1);
        assert!(stack.enchantments().is_empty());
        let mut book = ItemStack::new("minecraft:enchanted_book", 1);
        book.data_mut().set_other(
            "!minecraft:stored_enchantments",
            Some(horizon_core::nbt::Tag::compound(Vec::<(
                &str,
                horizon_core::nbt::Tag,
            )>::new())),
        );
        book.enchant("minecraft:sharpness", 1);
        assert!(book.stored_enchantments().is_empty());
    }

    #[test]
    fn components_round_trip() {
        let mut stack = ItemStack::new("minecraft:diamond_sword", 1);
        stack.damage = 12;
        stack.enchant("minecraft:sharpness", 3);
        stack.enchant("minecraft:unbreaking", 2);
        stack.data_mut().repair_cost = 3;
        stack.data_mut().custom_name = Some(Tag::String("Blade".into()));
        let tag = encode_components(&stack).expect("components");
        let (damage, extra) = decode_components(Some(&tag));
        assert_eq!(damage, 12);
        let back = ItemStack {
            damage,
            extra,
            ..ItemStack::new("minecraft:diamond_sword", 1)
        };
        assert_eq!(back.enchantment_level("minecraft:sharpness"), 3);
        assert_eq!(back.enchantment_level("minecraft:unbreaking"), 2);
        assert_eq!(back.repair_cost(), 3);
        assert_eq!(back.custom_name().as_deref(), Some("Blade"));
    }

    #[test]
    fn from_nbt_reads_a_saved_stack_and_refuses_air_and_bad_ids() {
        let saved = patch(
            r#"{id:"minecraft:diamond_sword",count:2,components:{"minecraft:repair_cost":3}}"#,
        );
        let stack = ItemStack::from_nbt(&saved).expect("saved stack");
        assert_eq!(&*stack.item, "minecraft:diamond_sword");
        assert_eq!(stack.count, 2);
        assert_eq!(stack.repair_cost(), 3);
        // Air and an id with no path are no stack, not an empty one.
        assert!(ItemStack::from_nbt(&patch(r#"{id:"minecraft:air",count:1}"#)).is_none());
        assert!(ItemStack::from_nbt(&patch(r#"{id:"minecraft:",count:1}"#)).is_none());
    }

    #[test]
    fn enchantment_ids_without_a_namespace_are_minecraft_ones() {
        let levels = Tag::compound([
            ("knockback", Tag::Int(2)),
            ("minecraft:sharpness", Tag::Int(1)),
        ]);
        let components = Tag::compound([("minecraft:enchantments", levels)]);
        let (_, extra) = decode_components(Some(&components));
        let stack = ItemStack {
            extra,
            ..ItemStack::new("minecraft:wooden_sword", 1)
        };
        assert_eq!(stack.enchantment_level("minecraft:knockback"), 2);
        assert_eq!(stack.enchantment_level("minecraft:sharpness"), 1);
    }

    #[test]
    fn invalid_enchantment_levels_leave_the_other_entries_intact() {
        for component in ["minecraft:enchantments", "minecraft:stored_enchantments"] {
            for level in [-1, 0, 256, i32::MAX] {
                let components = Tag::compound([
                    ("minecraft:damage", Tag::Int(12)),
                    (
                        component,
                        Tag::compound([("looting", Tag::Int(level)), ("sharpness", Tag::Int(3))]),
                    ),
                ]);
                let (damage, extra) = decode_components(Some(&components));
                let data = extra.unwrap();
                let levels = if component == "minecraft:enchantments" {
                    data.enchantments.clone()
                } else {
                    data.stored_enchantments.clone()
                };
                assert_eq!(damage, 12);
                assert_eq!(levels, vec![(Arc::from("minecraft:sharpness"), 3)]);
            }
        }
    }

    #[test]
    fn invalid_enchantment_ids_leave_the_other_entries_intact() {
        // A key that is no `Identifier` drops only its entry,
        // like an out-of-range level: the blind prefix used to
        // land `Sharpness` as `minecraft:Sharpness`, a row no
        // valid lookup matches that encode wrote back.
        for component in ["minecraft:enchantments", "minecraft:stored_enchantments"] {
            let components = Tag::compound([(
                component,
                Tag::compound([
                    ("Sharpness", Tag::Int(5)),
                    ("minecraft:", Tag::Int(5)),
                    ("", Tag::Int(5)),
                    ("a:b:c", Tag::Int(5)),
                    ("sharpness", Tag::Int(3)),
                ]),
            )]);
            let (_, extra) = decode_components(Some(&components));
            let data = extra.unwrap();
            let levels = if component == "minecraft:enchantments" {
                &data.enchantments
            } else {
                &data.stored_enchantments
            };
            assert_eq!(levels, &vec![(Arc::from("minecraft:sharpness"), 3)]);
            // No raw marker beside the landed entry.
            assert!(data.other(component).is_none());
        }
        // Every entry invalid: no modelled levels, but decode's
        // raw marker keeps the component present.
        let components = Tag::compound([(
            "minecraft:enchantments",
            Tag::compound([("Sharpness", Tag::Int(5))]),
        )]);
        let (_, extra) = decode_components(Some(&components));
        let data = extra.expect("raw marker");
        assert!(data.enchantments.is_empty());
        assert!(data.sets_component("minecraft:enchantments"));
        assert!(data.other("minecraft:enchantments").is_some());
    }

    #[test]
    fn custom_name_reads_the_extra_spans() {
        let name = Tag::compound([
            (
                "extra",
                Tag::List(vec![
                    Tag::compound([("text", Tag::String("Games ".into()))]),
                    Tag::compound([("text", Tag::String("Right click".into()))]),
                ]),
            ),
            ("text", Tag::String("".into())),
        ]);
        let components = Tag::compound([("minecraft:custom_name", name)]);
        let (_, extra) = decode_components(Some(&components));
        assert_eq!(
            extra.and_then(|d| d.custom_name_plain()).as_deref(),
            Some("Games Right click")
        );
    }

    #[test]
    fn plain_custom_name_is_saved_as_a_string() {
        // Component.tryCollapseToString: `{text:"Cool"}` is written "Cool";
        // a style or a sibling keeps the compound.
        let decode = |name: Tag| {
            let components = Tag::compound([("minecraft:custom_name", name)]);
            decode_components(Some(&components))
                .1
                .unwrap()
                .custom_name
                .clone()
        };
        let plain = Tag::compound([("text", Tag::String("Cool".into()))]);
        assert_eq!(decode(plain), Some(Tag::String("Cool".into())));
        let styled = Tag::compound([
            ("text", Tag::String("Cool".into())),
            ("color", Tag::String("red".into())),
        ]);
        assert_eq!(decode(styled.clone()), Some(styled));
        let mut data = StackData::default();
        data.set_other(
            "minecraft:custom_name",
            Some(Tag::compound([("text", Tag::String("Loot".into()))])),
        );
        assert_eq!(data.custom_name, Some(Tag::String("Loot".into())));
    }

    #[test]
    fn rich_custom_name_is_the_single_saved_value_after_rename() {
        let name = Tag::compound([
            ("text", Tag::String("".into())),
            (
                "extra",
                Tag::List(vec![
                    Tag::compound([
                        ("text", Tag::String("A".into())),
                        ("color", Tag::String("#ff0000".into())),
                    ]),
                    Tag::compound([
                        ("text", Tag::String("B".into())),
                        ("color", Tag::String("#0000ff".into())),
                    ]),
                ]),
            ),
        ]);
        let components = Tag::compound([("minecraft:custom_name", name.clone())]);
        let (_, extra) = decode_components(Some(&components));
        let mut stack = ItemStack {
            extra,
            ..ItemStack::new("minecraft:stick", 1)
        };
        assert_eq!(stack.custom_name().as_deref(), Some("AB"));
        assert_eq!(encode_components(&stack), Some(components));
        stack
            .data_mut()
            .set_other("minecraft:custom_name", Some(Tag::String("Changed".into())));
        assert_eq!(stack.custom_name().as_deref(), Some("Changed"));
        assert_eq!(
            encode_components(&stack)
                .unwrap()
                .get("minecraft:custom_name"),
            Some(&Tag::String("Changed".into()))
        );
    }

    #[test]
    fn loot_name_preserves_plain_and_styled_components() {
        let mut stack = ItemStack::new("minecraft:stone", 1);
        stack
            .data_mut()
            .set_loot_name("minecraft:custom_name", &serde_json::json!("Rock"));
        assert_eq!(
            encode_components(&stack)
                .unwrap()
                .get("minecraft:custom_name"),
            Some(&Tag::String("Rock".into()))
        );
        let styled = serde_json::json!({"text": "Rock", "color": "red"});
        stack
            .data_mut()
            .set_loot_name("minecraft:custom_name", &styled);
        assert_eq!(
            encode_components(&stack)
                .unwrap()
                .get("minecraft:custom_name"),
            Some(&horizon_client_core::scoreboard::json_to_tag(&styled))
        );
    }

    #[test]
    fn loot_component_keeps_a_styled_custom_name() {
        let name = serde_json::json!({"text":"Prize","color":"#ff8800"});
        let mut stack = ItemStack::new("minecraft:stick", 1);
        stack.data_mut().set_loot_component(
            "minecraft:custom_name",
            &Some(horizon_core::json_nbt::json_to_tag(&name).unwrap()),
        );
        assert_eq!(stack.custom_name().as_deref(), Some("Prize"));
        let expected = horizon_client_core::scoreboard::json_to_tag(&name);
        assert_eq!(
            encode_components(&stack)
                .unwrap()
                .get("minecraft:custom_name"),
            Some(&expected)
        );
        stack
            .data_mut()
            .set_loot_component("minecraft:custom_name", &None);
        assert!(stack.custom_name().is_none());
    }

    /// A chest's `set_components` patch: a potion's contents land where
    /// drinking and splashing read them, not only in its saved form, and the
    /// components Horizon keeps as saved stay so.
    #[test]
    fn a_loot_component_horizon_models_lands_in_its_field() {
        use serde_json::json;
        let mut swift = ItemStack::new("minecraft:splash_potion", 1);
        swift.data_mut().set_loot_component(
            "minecraft:potion_contents",
            &Some(
                horizon_core::json_nbt::json_to_tag(&json!({"potion": "minecraft:swiftness"}))
                    .unwrap(),
            ),
        );
        assert_eq!(swift.potion(), Some("minecraft:swiftness"));
        let mut custom = ItemStack::new("minecraft:potion", 1);
        let data = custom.data_mut();
        data.set_loot_component(
            "minecraft:custom_data",
            &Some(horizon_core::json_nbt::json_to_tag(&json!({"page": 3})).unwrap()),
        );
        data.set_loot_component(
            "minecraft:damage",
            &Some(horizon_core::json_nbt::json_to_tag(&json!(5)).unwrap()),
        );
        let effects = json!({"custom_effects": [{"id": "minecraft:resistance", "amplifier": 1, "duration": 1800}]});
        data.set_loot_component(
            "minecraft:potion_contents",
            &Some(horizon_core::json_nbt::json_to_tag(&effects).unwrap()),
        );
        assert_eq!(
            custom.custom_potion_effects(),
            [("minecraft:resistance".to_owned(), 1800, 1)]
        );
        let data = custom.data().unwrap();
        assert!(data.other("minecraft:custom_data").is_some());
        assert!(
            data.other("minecraft:damage").is_some(),
            "a damage set before stays"
        );
        // Saved as before: the patch's contents, with the codec's icon flag.
        let saved = encode_components(&custom).unwrap();
        assert_eq!(
            saved.get("minecraft:potion_contents").unwrap(),
            &horizon_core::json_nbt::json_to_tag(&json!({"custom_effects": [{"id": "minecraft:resistance", "amplifier": 1, "duration": 1800, "show_icon": true}]})).unwrap()
        );
        // A null value takes the potion away again.
        swift
            .data_mut()
            .set_loot_component("minecraft:potion_contents", &None);
        assert_eq!(swift.potion(), None);
    }

    /// `MobEffectInstance.Details` stores `amplifier` as an unsigned byte:
    /// a saved byte of -1 (255) or -56 (200) must not clamp to 0, matching
    /// active-effect loading. Other numeric tags go through
    /// `Number.byteValue` first, as the codec does.
    #[test]
    fn saved_custom_potion_amplifier_decodes_as_an_unsigned_byte() {
        let cases = [
            (None, 0),
            (Some(Tag::Byte(0)), 0),
            (Some(Tag::Byte(3)), 3),
            (Some(Tag::Byte(127)), 127),
            (Some(Tag::Byte(-128)), 128),
            (Some(Tag::Byte(-56)), 200),
            (Some(Tag::Byte(-1)), 255),
            (Some(Tag::Int(256)), 0),
            (Some(Tag::Int(-1)), 255),
            (Some(Tag::Long(9007199254740993)), 1),
            (Some(Tag::Float(1.75f32.to_bits())), 1),
            (Some(Tag::Double((-1.75f64).to_bits())), 255),
        ];
        for (value, expected) in cases {
            let mut effect = vec![
                ("id", Tag::String("minecraft:resistance".into())),
                ("duration", Tag::Int(1800)),
            ];
            if let Some(value) = value.clone() {
                effect.push(("amplifier", value));
            }
            let mut stack = ItemStack::new("minecraft:potion", 1);
            stack.data_mut().potion_extra.push((
                "custom_effects".into(),
                Tag::List(vec![Tag::compound(effect)]),
            ));
            assert_eq!(
                stack.custom_potion_effects(),
                [("minecraft:resistance".to_owned(), 1800, expected)],
                "{value:?}"
            );
        }
    }

    #[test]
    fn written_book_pages_may_be_component_lists() {
        // A page as Hypixel sends it through ViaVersion: a list, not a compound.
        let page = Tag::List(vec![
            Tag::compound([("text", Tag::String("".into()))]),
            Tag::compound([("text", Tag::String("Please read ".into()))]),
            Tag::compound([("text", Tag::String("the rules".into()))]),
        ]);
        let book = Tag::compound([
            (
                "title",
                Tag::compound([("raw", Tag::String("Rules".into()))]),
            ),
            ("author", Tag::String("Server".into())),
            (
                "pages",
                Tag::List(vec![
                    page,
                    Tag::compound([("raw", Tag::String("Two".into()))]),
                ]),
            ),
        ]);
        let components = Tag::compound([("minecraft:written_book_content", book)]);
        let (_, extra) = decode_components(Some(&components));
        let pages = extra.and_then(|d| d.written.clone()).map(|w| w.pages);
        assert_eq!(
            pages,
            Some(vec!["Please read the rules".to_owned(), "Two".to_owned()])
        );
    }

    #[test]
    fn banner_layers_and_shield_base_round_trip() {
        let mut stack = ItemStack::new("minecraft:shield", 1);
        stack.data_mut().base_color = Some(Arc::from("red"));
        stack.data_mut().banner_patterns = vec![
            crate::banner_layer::BannerLayer::new("minecraft:flower", "black"),
            crate::banner_layer::BannerLayer::new("minecraft:border", "white"),
        ];
        let tag = encode_components(&stack).expect("components");
        let (_, extra) = decode_components(Some(&tag));
        let extra = extra.expect("data");
        assert_eq!(extra.base_color.as_deref(), Some("red"));
        assert_eq!(extra.banner_patterns, stack.data().unwrap().banner_patterns);
    }

    #[test]
    fn banner_pattern_patch_elides_only_the_prototype_value() {
        let key = "minecraft:banner_patterns";
        let empty = Tag::List(Vec::new());
        let patch = Tag::compound([(key, empty.clone())]);
        let (_, shield) = decode_components_for_item("minecraft:shield", Some(&patch));
        assert!(shield.is_none());
        for id in ["minecraft:stone", "example:white_banner"] {
            let mut stack = ItemStack::new(id, 1);
            (stack.damage, stack.extra) = decode_components_for_item(id, Some(&patch));
            assert_eq!(stack.data().unwrap().other(key), Some(&empty));
            assert_eq!(encode_components(&stack), Some(patch.clone()));
        }

        let mut banner = ItemStack::new("minecraft:white_banner", 1);
        banner.data_mut().set_other(key, Some(empty));
        assert!(encode_components(&banner).is_none());

        let removed = "!minecraft:banner_patterns";
        let patch = Tag::compound([(removed, Tag::Compound(Default::default()))]);
        (banner.damage, banner.extra) = decode_components_for_item(&banner.item, Some(&patch));
        assert_eq!(banner.data().unwrap().other(removed), patch.get(removed));
        assert_eq!(encode_components(&banner), Some(patch));
    }

    #[test]
    fn ominous_items_round_trip() {
        let mut banner = ItemStack::new("minecraft:white_banner", 1);
        banner.data_mut().ominous_banner = true;
        let tag = encode_components(&banner).unwrap();
        assert!(tag.get("minecraft:banner_patterns").is_some());
        let (_, back) = decode_components(Some(&tag));
        let back = back.unwrap();
        assert!(back.ominous_banner);
        assert!(back.other("minecraft:tooltip_display").is_none());

        banner.data_mut().set_other(
            "minecraft:tooltip_display",
            Some(Tag::Compound(Default::default())),
        );
        let (_, custom_display) = decode_components(encode_components(&banner).as_ref());
        assert_eq!(
            custom_display.unwrap().other("minecraft:tooltip_display"),
            Some(&Tag::Compound(Default::default()))
        );
        // Layers are represented by the flag alone, not stored twice.
        assert!(back.banner_patterns.is_empty());

        // Eight custom layers under the ominous name are not the raid
        // banner: layers and a custom rarity survive the round trip.
        let custom = horizon_core::nbt::parse_snbt(
            r#"{"minecraft:banner_patterns":[{pattern:"minecraft:stripe_top",color:"red"},{pattern:"minecraft:stripe_top",color:"red"},{pattern:"minecraft:stripe_top",color:"red"},{pattern:"minecraft:stripe_top",color:"red"},{pattern:"minecraft:stripe_top",color:"red"},{pattern:"minecraft:stripe_top",color:"red"},{pattern:"minecraft:stripe_top",color:"red"},{pattern:"minecraft:stripe_top",color:"red"}],"minecraft:item_name":{translate:"block.minecraft.ominous_banner"},"minecraft:rarity":"epic"}"#,
        )
        .unwrap()
        .0;
        let (_, decoded) = decode_components(Some(&custom));
        let decoded = decoded.unwrap();
        assert!(!decoded.ominous_banner);
        assert_eq!(decoded.banner_patterns.len(), 8);
        assert_eq!(
            decoded.other("minecraft:rarity"),
            Some(&Tag::String("epic".into()))
        );
        let mut stack = ItemStack::new("minecraft:white_banner", 1);
        stack.extra = Some(decoded);
        let reencoded = encode_components(&stack).unwrap();
        assert_eq!(
            reencoded.get("minecraft:banner_patterns"),
            custom.get("minecraft:banner_patterns")
        );
        assert_eq!(
            reencoded.get("minecraft:rarity"),
            Some(&Tag::String("epic".into()))
        );

        // A custom rarity on a true raid banner is kept, not reset
        // to the implied uncommon.
        let mut rare = ItemStack::new("minecraft:white_banner", 1);
        rare.data_mut().ominous_banner = true;
        rare.data_mut().set_other(
            "minecraft:rarity",
            Some(Tag::String("epic".into())),
        );
        let (_, back) = decode_components(encode_components(&rare).as_ref());
        let back = back.unwrap();
        assert!(back.ominous_banner);
        assert_eq!(
            back.other("minecraft:rarity"),
            Some(&Tag::String("epic".into()))
        );

        let mut bottle = ItemStack::new("minecraft:ominous_bottle", 1);
        bottle.data_mut().ominous_amplifier = Some(3);
        let (_, back) = decode_components(encode_components(&bottle).as_ref());
        assert_eq!(back.unwrap().ominous_amplifier, Some(3));
    }
    #[test]
    fn plain_stacks_have_no_components() {
        let stack = ItemStack::new("minecraft:stone", 64);
        assert!(encode_components(&stack).is_none());
        let mut named = stack.clone();
        named.data_mut();
        named.tidy();
        assert_eq!(named, stack);
    }

    #[test]
    fn crafting_enchantments_land_through_mutable_set() {
        // A loot hook's raw list is an ItemEnchantments map in
        // list form: bare/curse spellings canonicalise, a
        // repeated id keeps its last level in first-seen
        // position, level 0 removes, >255 caps, and an invalid
        // id is dropped -- never two rows for one enchantment.
        let mut sword = ItemStack::new("minecraft:diamond_sword", 1);
        sword.set_crafting_enchantments(vec![
            ("sharpness".into(), 3),
            ("minecraft:sharpness".into(), 5),
            ("minecraft:unbreaking".into(), 0),
            ("minecraft:fortune".into(), 300),
            ("binding".into(), 1),
            ("minecraft:curse_of_binding".into(), 2),
            ("sharp ness".into(), 4),
            ("minecraft:looting".into(), 2),
            ("minecraft:looting".into(), 0),
        ]);
        assert_eq!(
            sword.crafting_enchantments(),
            [
                (Arc::from("minecraft:sharpness"), 5),
                (Arc::from("minecraft:fortune"), 255),
                (Arc::from("minecraft:curse_of_binding"), 2),
            ]
        );
        assert_eq!(sword.enchantment_level("minecraft:sharpness"), 5);
        let encoded = encode_components(&sword).expect("patch");
        let levels = encoded.get("minecraft:enchantments").expect("levels");
        assert_eq!(levels.get("minecraft:sharpness"), Some(&Tag::Int(5)));
        assert_eq!(levels.get("minecraft:fortune"), Some(&Tag::Int(255)));
        assert!(levels.get("minecraft:looting").is_none());
        assert!(levels.get("minecraft:unbreaking").is_none());
        // Books land the same normalised map in stored form.
        let mut book = ItemStack::new("minecraft:enchanted_book", 1);
        book.set_crafting_enchantments(vec![
            ("mending".into(), 1),
            ("minecraft:mending".into(), 1),
        ]);
        assert!(book.enchantments().is_empty());
        assert_eq!(
            book.crafting_enchantments(),
            [(Arc::from("minecraft:mending"), 1)]
        );
        // Writing only dropped entries is writing none: no
        // component box materialises on a fresh stack.
        let mut plain = ItemStack::new("minecraft:diamond_sword", 1);
        plain.set_crafting_enchantments(vec![
            ("minecraft:sharpness".into(), 0),
            ("sharp ness".into(), 4),
        ]);
        assert!(plain.data().is_none());
        assert!(encode_components(&plain).is_none());
    }

    #[test]
    fn books_store_enchantments() {
        let mut book = ItemStack::new("minecraft:enchanted_book", 1);
        book.enchant("minecraft:mending", 1);
        assert!(book.enchantments().is_empty());
        assert_eq!(book.stored_enchantments().len(), 1);
        upgrade(
            &mut book.data_mut().stored_enchantments,
            "minecraft:mending",
            1,
        );
        assert_eq!(book.crafting_enchantments()[0].1, 1);
        let book = ItemStack::new("minecraft:book", 1).transmute("minecraft:enchanted_book", 1);
        assert!(book.extra.is_none());
    }
    #[test]
    fn command_components_decode_fireworks() {
        let tag = command_components(
            "[fireworks={flight_duration:2,explosions:[{shape:large_ball,colors:[I;16711680],has_twinkle:true}]},damage=3]",
        )
        .unwrap();
        let (damage, data) = decode_components(Some(&tag));
        assert_eq!(damage, 3);
        let (flight, explosions) = data.unwrap().fireworks.clone().unwrap();
        assert_eq!(flight, 2);
        assert_eq!(
            explosions[0].shape,
            crate::firework::FireworkShape::LargeBall
        );
        assert_eq!(explosions[0].colors, vec![0xFF0000]);
        assert!(explosions[0].twinkle && !explosions[0].trail);
    }

    /// `flight_duration` saves as an unsigned byte, so a
    /// duration past 127 (a command/NBT-given rocket) must
    /// survive the encode/decode round trip instead of
    /// reading back signed and clamping to 0.
    #[test]
    fn fireworks_flight_duration_round_trips_as_unsigned_byte() {
        for (saved, expected) in [
            (Tag::Byte(2), 2),
            (Tag::Byte(127), 127),
            (Tag::Byte(-128), 128),
            (Tag::Byte(-56), 200),
            (Tag::Byte(-1), 255),
            (Tag::Int(200), 200),
            (Tag::Int(300), 255),
            (Tag::Int(-1), 0),
        ] {
            let patch = Tag::compound([(
                "minecraft:fireworks",
                Tag::compound([("flight_duration", saved.clone())]),
            )]);
            let (_, data) = decode_components(Some(&patch));
            let data = data.expect("fireworks data");
            assert_eq!(
                data.fireworks.as_ref().map(|(flight, _)| *flight),
                Some(expected),
                "{saved:?}"
            );
            // The saved form is the unsigned byte again, and
            // it decodes to the same duration.
            let encoded = components_tag(0, Some(&data)).expect("encoded");
            assert_eq!(
                encoded
                    .get("minecraft:fireworks")
                    .and_then(|f| f.get("flight_duration")),
                Some(&Tag::Byte(expected as i8)),
                "{saved:?}"
            );
            let (_, again) = decode_components(Some(&encoded));
            assert_eq!(
                again
                    .expect("re-decoded")
                    .fireworks
                    .as_ref()
                    .map(|(flight, _)| *flight),
                Some(expected),
                "{saved:?}"
            );
        }
    }

    /// `SuspiciousStewEffects.CODEC`: the effect holder id
    /// canonicalises (bare `poison` is `minecraft:poison`),
    /// a present duration is `Codec.INT` over any numeric
    /// tag (a float truncates), only an absent duration is
    /// the 160 default, and an entry with a non-numeric
    /// duration or a non-`Identifier` id drops instead of
    /// defaulting. A patch whose entries all drop keeps
    /// decode's raw marker, so the component stays present
    /// and re-encodes as given.
    #[test]
    fn stew_effects_decode_as_the_codec_reads_them() {
        let patch = Tag::compound([(
            "minecraft:suspicious_stew_effects",
            Tag::List(vec![
                Tag::compound([
                    ("id", Tag::String("poison".into())),
                    ("duration", Tag::Float(100.9f32.to_bits())),
                ]),
                Tag::compound([("id", Tag::String("minecraft:speed".into()))]),
                Tag::compound([
                    ("id", Tag::String("minecraft:haste".into())),
                    ("duration", Tag::String("100".into())),
                ]),
                Tag::compound([
                    ("id", Tag::String("Not Valid!".into())),
                    ("duration", Tag::Int(5)),
                ]),
                Tag::compound([("duration", Tag::Int(5))]),
            ]),
        )]);
        let (_, data) = decode_components(Some(&patch));
        let data = data.expect("stew data");
        assert_eq!(
            data.stew_effects,
            vec![
                (Arc::from("minecraft:poison"), 100),
                (Arc::from("minecraft:speed"), 160),
            ]
        );
        // Encode writes the canonical ids; the default
        // duration is omitted as the codec omits it.
        let encoded = components_tag(0, Some(&data)).expect("encoded");
        assert_eq!(
            encoded.get("minecraft:suspicious_stew_effects"),
            Some(&Tag::List(vec![
                Tag::compound([
                    ("id", Tag::String("minecraft:poison".into())),
                    ("duration", Tag::Int(100)),
                ]),
                Tag::compound([("id", Tag::String("minecraft:speed".into()))]),
            ]))
        );
        // Every entry refused: no modelled effects, but the
        // raw marker keeps the component present verbatim.
        let refused = Tag::compound([(
            "minecraft:suspicious_stew_effects",
            Tag::List(vec![Tag::compound([
                ("id", Tag::String("minecraft:haste".into())),
                ("duration", Tag::String("100".into())),
            ])]),
        )]);
        let (_, data) = decode_components(Some(&refused));
        let data = data.expect("marker keeps the component");
        assert!(data.stew_effects.is_empty());
        assert!(data.sets_component("minecraft:suspicious_stew_effects"));
        assert_eq!(components_tag(0, Some(&data)), Some(refused));
    }

    #[test]
    fn command_components_rejects_bare_component_without_equals() {
        assert_eq!(
            command_components("[custom_data]"),
            Err("expected '='".to_string())
        );
        assert_eq!(
            command_components("[!tool,custom_data]"),
            Err("expected '='".to_string())
        );
    }

    #[test]
    fn debug_stick_state_round_trips() {
        let mut stack = ItemStack::new("minecraft:debug_stick", 1);
        stack
            .data_mut()
            .set_debug_stick_property("minecraft:oak_stairs", "facing");
        stack
            .data_mut()
            .set_debug_stick_property("minecraft:oak_stairs", "half");
        stack
            .data_mut()
            .set_debug_stick_property("minecraft:stone", "axis");

        let tag = encode_components(&stack).expect("debug stick components");
        let (_, extra) = decode_components(Some(&tag));
        let data = extra.expect("debug stick state");
        assert_eq!(
            data.debug_stick_property("minecraft:oak_stairs").as_deref(),
            Some("half")
        );
        assert_eq!(
            data.debug_stick_property("minecraft:stone").as_deref(),
            Some("axis")
        );
        assert_eq!(data.debug_stick_property("minecraft:dirt"), None);
    }

    /// The modelled component IDs, as `decode_components` read them before the
    /// single pass: one `BTreeMap` lookup per ID, whether or not the item
    /// carries it.
    fn baseline_decode_components(components: Option<&Tag>) -> (u32, Option<Arc<StackData>>) {
        let Some(c) = components else {
            return (0, None);
        };
        let damage =
            horizon_world::datafix::dynamic::as_int(c.get("minecraft:damage"), 0).max(0) as u32;
        let potion = match c.get("minecraft:potion_contents") {
            Some(Tag::String(s)) => canonical_holder_id(&s.to_string_lossy()),
            Some(t) => t
                .get("potion")
                .and_then(string)
                .and_then(|s| canonical_holder_id(&s)),
            None => None,
        };
        let potion_extra = match c.get("minecraft:potion_contents") {
            Some(Tag::Compound(map)) => map
                .iter()
                .filter(|(k, _)| k.to_string_lossy() != "potion")
                .map(|(k, v)| (k.to_string_lossy(), v.clone()))
                .collect(),
            _ => Vec::new(),
        };
        let (writable_pages, writable_filtered) = c
            .get("minecraft:writable_book_content")
            .map_or_else(|| (Vec::new(), Vec::new()), writable_pages_from_tag);
        let mut data = StackData {
            damage_set: damage == 0 && c.get("minecraft:damage").is_some(),
            death_protection: c
                .get("minecraft:death_protection")
                .and_then(|raw| {
                    crate::items::parse_death_effects(
                        &horizon_client_core::scoreboard::tag_to_json(raw),
                    )
                    .ok()
                })
                .map(Arc::new),
            consumable: c
                .get("minecraft:consumable")
                .cloned()
                .and_then(ConsumableComponent::new),
            kinetic_weapon: c
                .get("minecraft:kinetic_weapon")
                .cloned()
                .map(crate::kinetic_weapon::KineticComponent::new),

            enchantments: read_levels(c.get("minecraft:enchantments")),
            stored_enchantments: read_levels(c.get("minecraft:stored_enchantments")),
            repair_cost: c
                .get("minecraft:repair_cost")
                .and_then(codec_int)
                .unwrap_or(0)
                .max(0) as u32,
            explicit_zero_damage: damage == 0 && c.get("minecraft:damage").is_some(),
            custom_name: c
                .get("minecraft:custom_name")
                .filter(|tag| read_text(tag).is_some())
                .cloned()
                .map(collapsed_text),
            potion,
            potion_extra,
            map_id: c.get("minecraft:map_id").and_then(codec_int),
            banner_patterns: {
                let layers = crate::banner_layer::layers_from_nbt(
                    c.get("minecraft:banner_patterns"),
                );
                let ominous = c
                    .get("minecraft:item_name")
                    .and_then(|n| n.get("translate"))
                    .and_then(string)
                    .as_deref()
                    == Some("block.minecraft.ominous_banner")
                    && is_ominous_banner_layers(&layers);
                if ominous { Vec::new() } else { layers }
            },
            base_color: c
                .get("minecraft:base_color")
                .and_then(string)
                .map(|s| Arc::from(s.as_str())),
            writable_pages,
            writable_filtered,
            written: c
                .get("minecraft:written_book_content")
                .filter(|t| matches!(t, Tag::Compound(_)))
                .and_then(written_book_from_tag),
            fireworks: c
                .get("minecraft:fireworks")
                .filter(|t| matches!(t, Tag::Compound(_)))
                .map(|f| {
                    let flight = flight_duration(f.get("flight_duration"));
                    let explosions = match f.get("explosions") {
                        Some(Tag::List(list)) => {
                            list.iter().map(explosion_from).collect()
                        }
                        _ => Vec::new(),
                    };
                    (flight, explosions)
                }),
            firework_explosion: c
                .get("minecraft:firework_explosion")
                .filter(|t| matches!(t, Tag::Compound(_)))
                .map(explosion_from),
            dyed_color: {
                #[cfg(test)]
                {
                    c.get("minecraft:dyed_color")
                        .and_then(horizon_core::color::rgb_color_from_tag)
                }
                #[cfg(not(test))]
                {
                    None
                }
            },
            pot_decorations: c
                .get("minecraft:pot_decorations")
                .filter(|t| matches!(t, Tag::Compound(_)))
                .map(|p| {
                    let side = |name: &str| p.get(name).and_then(template_from);
                    Box::new([side("back"), side("left"), side("right"), side("front")])
                })
                .filter(|sides| !all_bricks(sides)),
            bundle_contents: match c.get("minecraft:bundle_contents") {
                Some(Tag::List(list)) => list.iter().filter_map(template_from).collect(),
                _ => Vec::new(),
            },
            stew_effects: stew_effects_from_tag(
                c.get("minecraft:suspicious_stew_effects"),
            ),
            map_post_processing: map_post_processing_from_tag(
                c.get("minecraft:map_post_processing"),
            ),
            charged: match c.get("minecraft:charged_projectiles") {
                Some(Tag::List(list)) => list
                    .iter()
                    .filter_map(crate::item_nbt::item_from_nbt)
                    .collect(),
                _ => Vec::new(),
            },
            container: container_slots_from_tag(
                c.get("minecraft:container"),
                template_from,
            ),
            ominous_banner: c
                .get("minecraft:item_name")
                .and_then(|n| n.get("translate"))
                .and_then(string)
                .as_deref()
                == Some("block.minecraft.ominous_banner")
                && is_ominous_banner_layers(&crate::banner_layer::layers_from_nbt(
                    c.get("minecraft:banner_patterns"),
                )),
            ominous_amplifier: c
                .get("minecraft:ominous_bottle_amplifier")
                .and_then(codec_int)
                .map(|v| v.clamp(0, 4) as u8),
            trim: c.get("minecraft:trim").and_then(trim::from_nbt),
            bundle_selected: BundleSelected::default(),
            other: Vec::new(),
            wire: Wire::default(),
        };
        if let Tag::Compound(map) = c {
            for (k, v) in map {
                let key = k.to_string_lossy();
                let ominous_part = data.ominous_banner && is_ominous_implied(&key, v);
                if key == "minecraft:stored_enchantments"
                    && data.stored_enchantments.is_empty()
                    && matches!(v, Tag::Compound(_))
                {
                    data.other
                        .push((key, Tag::compound(Vec::<(&str, Tag)>::new())));
                } else if !is_modelled(&key) && !ominous_part {
                    let value = canonical_other_component(&key, v);
                    data.other.push((key, value));
                }
            }
            data.other.sort_by(|a, b| a.0.cmp(&b.0));
        }
        (damage, (!data.is_empty()).then(|| Arc::new(data)))
    }
    /// Components as saved: none, one kept ID, every modelled ID, and IDs the
    /// model keeps in `other`, one of them with a non-ASCII unit.
    fn component_cases() -> Vec<(&'static str, Tag)> {
        let parse = |text: &str| horizon_core::nbt::parse_snbt(text).unwrap().0;
        vec![
            ("not a compound", Tag::String("minecraft:damage".into())),
            ("empty", Tag::compound(Vec::<(&str, Tag)>::new())),
            (
                "one kept id",
                parse(r#"{"minecraft:custom_data":{fixture:"save batch"}}"#),
            ),
            (
                "every modelled id",
                parse(
                    r#"{"minecraft:damage": 7,
                        "minecraft:potion_contents": {potion:"minecraft:water",custom_color:255,custom_effects:[{id:"minecraft:speed",duration:100,amplifier:1}]},
                        "minecraft:enchantments": {levels:{"minecraft:sharpness":3}},
                        "minecraft:stored_enchantments": {levels:{"minecraft:mending":1}},
                        "minecraft:repair_cost": 4,
                        "minecraft:custom_name": {text:"Blade",color:"red"},
                        "minecraft:consumable": {consume_seconds:0.5f},
                        "minecraft:death_protection": {death_effects:[{type:"minecraft:apply_effects",effects:[{id:"minecraft:regeneration",duration:100}]}]},
                        "minecraft:kinetic_weapon": {},
                        "minecraft:map_id": 12,
                        "minecraft:banner_patterns": [{pattern:"minecraft:border",color:"blue"}],
                        "minecraft:base_color": "red",
                        "minecraft:writable_book_content": {pages:[{raw:"one"},{raw:"two",filtered:"2"}]},
                        "minecraft:written_book_content": {title:{raw:"T"},author:"A",generation:1,pages:[{raw:"p"}]},
                        "minecraft:fireworks": {flight_duration:2,explosions:[{shape:"large_ball",colors:[I;16711680],has_twinkle:true}]},
                        "minecraft:firework_explosion": {shape:"star",colors:[I;255]},
                        "minecraft:dyed_color": 16711680,
                        "minecraft:pot_decorations": {back:{id:"minecraft:brick"},front:{id:"minecraft:brick"}},
                        "minecraft:bundle_contents": [{id:"minecraft:stone",count:2}],
                        "minecraft:suspicious_stew_effects": [{id:"minecraft:poison",duration:100}],
                        "minecraft:map_post_processing": "lock",
                        "minecraft:charged_projectiles": [{id:"minecraft:arrow",count:1}],
                        "minecraft:container": [{slot:0,item:{id:"minecraft:stone",count:3}}],
                        "minecraft:ominous_bottle_amplifier": 2,
                        "minecraft:trim": {material:"minecraft:gold",pattern:"minecraft:coast"},
                        "minecraft:item_name": {translate:"block.minecraft.ominous_banner"},
                        "minecraft:rarity": "uncommon",
                        "minecraft:tooltip_display": {hide_tooltip:true}
                    }"#,
                ),
            ),
            (
                "unknown and non-ASCII ids",
                parse(
                    r#"{"minecraft:custom_data":{keep:1},"minecraft:future_component":"x","minecraft:damage\u00e9":3}"#,
                ),
            ),
            (
                "invalid transient enum",
                parse(
                    r#"{"minecraft:map_post_processing":"bogus","minecraft:map_id":7}"#,
                ),
            ),
            (
                "container duplicate and out-of-range slots",
                parse(
                    r#"{"minecraft:container":[{slot:3,item:{id:"minecraft:stone"}},{slot:-1,item:{id:"minecraft:dirt"}},{slot:256,item:{id:"minecraft:dirt"}},{slot:3,item:{id:"minecraft:gold_ingot",count:2}}]}"#,
                ),
            ),
        ]
    }
    /// One pass over the compound decodes every shape the per-ID lookups did,
    /// including IDs kept in `other` and keys that are not ASCII.
    #[test]
    fn one_pass_decode_matches_the_per_id_lookups() {
        for (name, tag) in component_cases() {
            assert_eq!(
                decode_components(Some(&tag)),
                baseline_decode_components(Some(&tag)),
                "{name}"
            );
        }
        assert_eq!(decode_components(None), baseline_decode_components(None));
    }
    /// `decode_components` against the per-ID lookups, over the cases above. 25
    /// measured rounds alternate order and report the median microseconds per
    /// call.
    #[test]
    #[ignore = "microbenchmark; run with --ignored --nocapture"]
    fn benchmark_decode_components() {
        use std::{hint::black_box, time::Instant};
        for (name, tag) in component_cases() {
            let reps = 10_000;
            let mut times = [Vec::new(), Vec::new()];
            for round in 0..25 {
                for optimized in [round % 2 == 0, round % 2 != 0] {
                    let started = Instant::now();
                    for _ in 0..reps {
                        if optimized {
                            black_box(decode_components(black_box(Some(&tag))));
                        } else {
                            black_box(baseline_decode_components(black_box(Some(&tag))));
                        }
                    }
                    if round > 0 {
                        times[usize::from(optimized)]
                            .push(started.elapsed().as_secs_f64() * 1e6 / f64::from(reps));
                    }
                }
            }
            for t in &mut times {
                t.sort_by(f64::total_cmp);
            }
            let (base, new) = (times[0][times[0].len() / 2], times[1][times[1].len() / 2]);
            println!(
                "decode {name}: baseline {base:.3} us, new {new:.3} us, {:.2}x",
                base / new
            );
        }
    }
}

#[cfg(test)]
mod carried_component_tests {
    use super::*;

    /// The ominous layers as a `minecraft:banner_patterns` value.
    fn ominous_layers_tag() -> Tag {
        Tag::List(
            OMINOUS_LAYERS
                .iter()
                .map(|(pattern, color)| {
                    Tag::compound([
                        (
                            "pattern",
                            Tag::String(format!("minecraft:{pattern}").into()),
                        ),
                        ("color", Tag::String((*color).into())),
                    ])
                })
                .collect(),
        )
    }

    #[test]
    fn invalid_payload_replacements_leave_existing_component_unchanged() {
        for (id, field) in [
            ("minecraft:consumable", "on_consume_effects"),
            ("minecraft:death_protection", "death_effects"),
        ] {
            let good = Tag::compound([(
                field,
                Tag::List(vec![Tag::compound([
                    ("type", Tag::String("example:charge".into())),
                    ("amount", Tag::Int(42)),
                ])]),
            )]);
            let bad = Tag::compound([(
                field,
                Tag::List(vec![Tag::compound([
                    ("type", Tag::String("example:charge".into())),
                    ("amount", Tag::End),
                ])]),
            )]);
            let mut data = StackData::default();
            data.set_other(id, Some(good.clone()));
            let consumable = data.consumable.clone();
            let death = data.death_protection.clone();
            data.set_other(id, Some(bad));
            assert_eq!(data.other(id), Some(&good));
            if let Some(before) = consumable {
                assert!(Arc::ptr_eq(&before, data.consumable.as_ref().unwrap()));
            }
            if let Some(before) = death {
                assert!(Arc::ptr_eq(
                    &before,
                    data.death_protection.as_ref().unwrap()
                ));
            }
            data.set_other(id, None);
            assert!(data.other(id).is_none());
        }
    }

    #[test]
    fn explicit_invalid_consumable_patch_does_not_inherit_prototype() {
        let info = ItemInfo {
            consumable: crate::items::parse_consumable(&serde_json::json!({})).ok(),
            ..Default::default()
        };
        assert!(info.consumable.is_some());
        // No patch: the prototype applies.
        let stack = ItemStack::new("minecraft:apple", 1);
        assert!(stack.consumable(Some(&info)).is_some());
        // An explicit patch whose payload refuses decoding is preserved in
        // `other`; it must not fall through to the prototype.
        let bad = Tag::compound([(
            "minecraft:consumable",
            Tag::compound([(
                "on_consume_effects",
                Tag::List(vec![Tag::compound([
                    ("type", Tag::String("example:charge".into())),
                    ("amount", Tag::End),
                ])]),
            )]),
        )]);
        let (_, extra) = decode_components(Some(&bad));
        let mut stack = ItemStack::new("minecraft:apple", 1);
        stack.extra = extra;
        assert!(stack.data().is_some_and(|data| data
            .other
            .iter()
            .any(|(key, _)| key == "minecraft:consumable")));
        // The preserved raw patch is visible through `other`, so
        // effective-component callers do not inherit a prototype.
        assert_eq!(
            stack.data().and_then(|data| data.other("minecraft:consumable")),
            bad.get("minecraft:consumable")
        );
        assert!(stack.consumable(Some(&info)).is_none());
        assert!(stack.consumable(None).is_none());
        // A valid explicit patch still wins over the prototype.
        let good = Tag::compound([(
            "minecraft:consumable",
            Tag::compound([("consume_seconds", Tag::Float(0.5f32.to_bits()))]),
        )]);
        let (_, extra) = decode_components(Some(&good));
        stack.extra = extra;
        assert_eq!(stack.consumable(Some(&info)).map(|c| c.seconds), Some(0.5));
    }

    #[test]
    fn invalid_custom_name_patch_is_preserved_and_visible() {
        // A `custom_name` payload that is not text refuses modelling;
        // decode preserves it raw and encode writes it back, so
        // `other`/`sets_component` must agree it is present instead
        // of the lookup reading absent over an explicit patch.
        let patch = Tag::compound([("minecraft:custom_name", Tag::Int(3))]);
        let (_, extra) = decode_components(Some(&patch));
        let data = extra.expect("explicit patch is kept");
        assert!(data.custom_name.is_none());
        assert_eq!(data.other("minecraft:custom_name"), Some(&Tag::Int(3)));
        assert!(data.sets_component("minecraft:custom_name"));
        assert_eq!(components_tag(0, Some(&data)), Some(patch));
    }

    #[test]
    fn modelled_patch_and_removal_never_coexist() {
        // One patch entry per type: setting a modelled
        // component supersedes its removal patch and vice
        // versa (the kinetic_weapon rule), so encode never
        // emits both `id` and `!id` and the getters agree.
        let removed = Tag::Compound(Default::default());
        let mut stack = ItemStack::new("minecraft:apple", 1);
        stack
            .data_mut()
            .set_other("!minecraft:consumable", Some(removed.clone()));
        stack.data_mut().set_other(
            "minecraft:consumable",
            Some(Tag::compound([(
                "consume_seconds",
                Tag::Float(0.5f32.to_bits()),
            )])),
        );
        assert!(stack.consumable(None).is_some());
        stack
            .data_mut()
            .set_other("!minecraft:custom_name", Some(removed.clone()));
        stack.data_mut().set_other(
            "minecraft:custom_name",
            Some(Tag::String("Excal".into())),
        );
        assert_eq!(stack.custom_name().as_deref(), Some("Excal"));
        let encoded = encode_components(&stack).expect("patch");
        for removal in ["!minecraft:consumable", "!minecraft:custom_name"] {
            assert!(encoded.get(removal).is_none(), "{removal}");
        }
        // The removal direction clears the modelled fields.
        stack
            .data_mut()
            .set_other("!minecraft:consumable", Some(removed.clone()));
        stack
            .data_mut()
            .set_other("!minecraft:custom_name", Some(removed.clone()));
        assert!(stack.consumable(None).is_none());
        assert!(stack.custom_name().is_none());
        let encoded = encode_components(&stack).expect("removals");
        assert!(encoded.get("minecraft:consumable").is_none());
        assert!(encoded.get("minecraft:custom_name").is_none());
        assert!(encoded.get("!minecraft:consumable").is_some());
        assert!(encoded.get("!minecraft:custom_name").is_some());
        // A stored patch carrying both keys decodes to the
        // value entry alone, and re-encodes without `!id`.
        let both = Tag::compound([
            ("!minecraft:custom_name", removed),
            (
                "minecraft:custom_name",
                Tag::String(JavaString::from("Kept")),
            ),
        ]);
        let (_, extra) = decode_components(Some(&both));
        let mut stack = ItemStack::new("minecraft:stick", 1);
        stack.extra = extra;
        assert_eq!(stack.custom_name().as_deref(), Some("Kept"));
        let encoded = encode_components(&stack).expect("patch");
        assert!(encoded.get("!minecraft:custom_name").is_none());
        assert!(encoded.get("minecraft:custom_name").is_some());
        // The same one-entry rule for the other modelled
        // components and for an unmodelled value in `other`:
        // a stored patch carrying both keys decodes to the
        // value alone (trim/enchantments/max_stack_size),
        // never re-encoding `id` beside `!id`.
        let removed = Tag::Compound(Default::default());
        let both = Tag::compound([
            ("!minecraft:trim", removed.clone()),
            (
                "minecraft:trim",
                Tag::compound([
                    ("material", Tag::String("minecraft:gold".into())),
                    ("pattern", Tag::String("minecraft:sentry".into())),
                ]),
            ),
            ("!minecraft:enchantments", removed.clone()),
            (
                "minecraft:enchantments",
                Tag::compound([("minecraft:sharpness", Tag::Int(5))]),
            ),
            ("!minecraft:max_stack_size", removed),
            ("minecraft:max_stack_size", Tag::Int(16)),
        ]);
        let (_, extra) = decode_components(Some(&both));
        let mut stack = ItemStack::new("minecraft:diamond_chestplate", 1);
        stack.extra = extra;
        assert!(stack.data().is_some_and(|d| d.trim.is_some()));
        assert_eq!(stack.enchantment_level("minecraft:sharpness"), 5);
        assert_eq!(stack.own_max_stack_size(), Some(16));
        let encoded = encode_components(&stack).expect("patch");
        for removal in [
            "!minecraft:trim",
            "!minecraft:enchantments",
            "!minecraft:max_stack_size",
        ] {
            assert!(encoded.get(removal).is_none(), "{removal}");
        }
        for value in [
            "minecraft:trim",
            "minecraft:enchantments",
            "minecraft:max_stack_size",
        ] {
            assert!(encoded.get(value).is_some(), "{value}");
        }
    }

    #[test]
    fn set_other_removal_clears_every_modelled_component() {
        // The one-entry rule beyond the decoded caches: a
        // removal patch lands on the modelled field itself,
        // so encode/carries/getters agree it is gone, while
        // sibling components stay.
        let removed = Tag::Compound(Default::default());
        let patch = Tag::compound([
            (
                "minecraft:trim",
                Tag::compound([
                    ("material", Tag::String("minecraft:gold".into())),
                    ("pattern", Tag::String("minecraft:sentry".into())),
                ]),
            ),
            (
                "minecraft:enchantments",
                Tag::compound([("minecraft:sharpness", Tag::Int(5))]),
            ),
            ("minecraft:repair_cost", Tag::Int(3)),
            ("minecraft:map_id", Tag::Int(7)),
        ]);
        let (_, extra) = decode_components(Some(&patch));
        let mut stack = ItemStack::new("minecraft:diamond_chestplate", 1);
        stack.extra = extra;
        assert!(stack.data().is_some_and(|d| d.trim.is_some()));
        assert_eq!(stack.enchantment_level("minecraft:sharpness"), 5);
        for id in ["minecraft:trim", "minecraft:enchantments"] {
            stack
                .data_mut()
                .set_other(&format!("!{id}"), Some(removed.clone()));
            assert!(!stack.carries_component(None, id), "{id}");
        }
        assert!(stack.data().is_some_and(|d| d.trim.is_none()));
        assert_eq!(stack.enchantment_level("minecraft:sharpness"), 0);
        let encoded = encode_components(&stack).expect("patch");
        for id in ["minecraft:trim", "minecraft:enchantments"] {
            assert!(encoded.get(id).is_none(), "{id}");
            assert!(encoded.get(&format!("!{id}")).is_some(), "!{id}");
        }
        assert_eq!(encoded.get("minecraft:repair_cost"), Some(&Tag::Int(3)));
        assert_eq!(encoded.get("minecraft:map_id"), Some(&Tag::Int(7)));
        // A value set after a removal supersedes it, modelled
        // raw marker and unmodelled alike; a removal after a
        // value supersedes the value.
        stack
            .data_mut()
            .set_other("!minecraft:max_stack_size", Some(removed.clone()));
        assert_eq!(stack.own_max_stack_size(), Some(1));
        stack
            .data_mut()
            .set_other("minecraft:max_stack_size", Some(Tag::Int(16)));
        assert_eq!(stack.own_max_stack_size(), Some(16));
        stack
            .data_mut()
            .set_other("minecraft:lore", Some(Tag::String("kept".into())));
        stack
            .data_mut()
            .set_other("!minecraft:lore", Some(removed.clone()));
        assert!(!stack.carries_component(None, "minecraft:lore"));
        let encoded = encode_components(&stack).expect("patch");
        assert!(encoded.get("!minecraft:max_stack_size").is_none());
        assert!(encoded.get("minecraft:lore").is_none());
        assert!(encoded.get("!minecraft:lore").is_some());
        // `None` removes the modelled field without leaving a
        // removal patch behind; removing a removal keeps it.
        stack.data_mut().set_other("minecraft:repair_cost", None);
        assert!(!stack.carries_component(None, "minecraft:repair_cost"));
        stack.data_mut().set_other("!minecraft:trim", None);
        let encoded = encode_components(&stack).expect("patch");
        assert!(encoded.get("minecraft:repair_cost").is_none());
        assert!(encoded.get("!minecraft:repair_cost").is_none());
        assert!(encoded.get("!minecraft:trim").is_none());
        // An ominous banner's implied entries ride its flag:
        // removing the layers takes the whole shorthand, so
        // no implied name/rarity/tooltip encodes beside the
        // removal.
        let mut banner = ItemStack::new("minecraft:white_banner", 1);
        banner.data_mut().ominous_banner = true;
        banner
            .data_mut()
            .set_other("!minecraft:banner_patterns", Some(removed));
        assert!(!banner.carries_component(None, "minecraft:banner_patterns"));
        let encoded = encode_components(&banner).expect("removal");
        for id in [
            "minecraft:banner_patterns",
            "minecraft:item_name",
            "minecraft:rarity",
            "minecraft:tooltip_display",
        ] {
            assert!(encoded.get(id).is_none(), "{id}");
        }
        assert!(encoded.get("!minecraft:banner_patterns").is_some());
        // Loot/crafting writers that assign modelled fields
        // directly supersede an earlier removal the same way.
        let mut stack = ItemStack::new("minecraft:diamond_sword", 1);
        stack
            .data_mut()
            .set_other("!minecraft:enchantments", Some(Tag::Compound(Default::default())));
        stack.set_crafting_enchantments(vec![("minecraft:sharpness".into(), 2)]);
        assert_eq!(stack.enchantment_level("minecraft:sharpness"), 2);
        let encoded = encode_components(&stack).expect("patch");
        assert!(encoded.get("!minecraft:enchantments").is_none());
        assert!(encoded.get("minecraft:enchantments").is_some());
    }

    #[test]
    fn set_other_modelled_value_lands_in_its_field_and_replaces() {
        // A modelled value is not a raw marker beside a stale
        // field: the getters and the encode read the new
        // value, and a second set replaces the first whole.
        let mut stack = ItemStack::new("minecraft:diamond_chestplate", 1);
        stack
            .data_mut()
            .set_other("minecraft:repair_cost", Some(Tag::Int(5)));
        assert_eq!(stack.repair_cost(), 5);
        stack.data_mut().set_other(
            "minecraft:trim",
            Some(Tag::compound([
                ("material", Tag::String("minecraft:gold".into())),
                ("pattern", Tag::String("minecraft:sentry".into())),
            ])),
        );
        assert!(stack.data().is_some_and(|d| d.trim.is_some()));
        stack.data_mut().set_other(
            "minecraft:enchantments",
            Some(Tag::compound([("minecraft:sharpness", Tag::Int(5))])),
        );
        assert_eq!(stack.enchantment_level("minecraft:sharpness"), 5);
        stack.data_mut().set_other(
            "minecraft:enchantments",
            Some(Tag::compound([("minecraft:unbreaking", Tag::Int(3))])),
        );
        assert_eq!(stack.enchantment_level("minecraft:sharpness"), 0);
        assert_eq!(stack.enchantment_level("minecraft:unbreaking"), 3);
        // An explicit empty value clears the field and keeps
        // only decode's raw marker: present, encoding empty,
        // never the stale levels.
        stack.data_mut().set_other(
            "minecraft:enchantments",
            Some(Tag::Compound(Default::default())),
        );
        assert_eq!(stack.enchantment_level("minecraft:unbreaking"), 0);
        assert!(stack.carries_component(None, "minecraft:enchantments"));
        let encoded = encode_components(&stack).expect("patch");
        assert_eq!(
            encoded.get("minecraft:enchantments"),
            Some(&Tag::Compound(Default::default()))
        );
        assert_eq!(encoded.get("minecraft:repair_cost"), Some(&Tag::Int(5)));
        assert!(encoded.get("minecraft:trim").is_some());
        // An unrepresentable payload likewise replaces the
        // field with its raw marker instead of encoding the
        // stale trim over it.
        stack
            .data_mut()
            .set_other("minecraft:trim", Some(Tag::Int(3)));
        assert!(stack.data().is_some_and(|d| d.trim.is_none()));
        assert!(stack.carries_component(None, "minecraft:trim"));
        assert_eq!(
            encode_components(&stack)
                .expect("patch")
                .get("minecraft:trim"),
            Some(&Tag::Int(3))
        );
        // A non-text custom name is preserved the same way,
        // superseding an earlier removal.
        stack.data_mut().set_other(
            "!minecraft:custom_name",
            Some(Tag::Compound(Default::default())),
        );
        stack
            .data_mut()
            .set_other("minecraft:custom_name", Some(Tag::Int(3)));
        assert!(stack.custom_name().is_none());
        assert!(stack.carries_component(None, "minecraft:custom_name"));
        let encoded = encode_components(&stack).expect("patch");
        assert_eq!(encoded.get("minecraft:custom_name"), Some(&Tag::Int(3)));
        assert!(encoded.get("!minecraft:custom_name").is_none());
    }

    /// The compound-shaped modelled components model only a
    /// compound payload: a non-compound one is unrepresentable
    /// and keeps decode's raw marker (present, encoding
    /// verbatim) instead of landing a fabricated default —
    /// empty book, flight-0 rocket, small-ball star, bare
    /// pot — over the payload it dropped, on both the
    /// `set_other` path and a stored patch's decode.
    #[test]
    fn non_compound_modelled_payloads_keep_their_raw_marker() {
        let cases: [(&str, Tag); 4] = [
            (
                "minecraft:written_book_content",
                Tag::compound([
                    (
                        "title",
                        Tag::compound([(
                            "raw",
                            Tag::String("T".into()),
                        )]),
                    ),
                    ("author", Tag::String("A".into())),
                ]),
            ),
            (
                "minecraft:fireworks",
                Tag::compound([("flight_duration", Tag::Byte(2))]),
            ),
            (
                "minecraft:firework_explosion",
                Tag::compound([(
                    "shape",
                    Tag::String("star".into()),
                )]),
            ),
            (
                "minecraft:pot_decorations",
                Tag::compound([(
                    "back",
                    Tag::compound([(
                        "id",
                        Tag::String("minecraft:brick".into()),
                    )]),
                )]),
            ),
        ];
        let modelled = |data: &StackData, id: &str| match id {
            "minecraft:written_book_content" => data.written.is_some(),
            "minecraft:fireworks" => data.fireworks.is_some(),
            "minecraft:firework_explosion" => {
                data.firework_explosion.is_some()
            }
            _ => data.pot_decorations.is_some(),
        };
        for (id, valid) in &cases {
            let mut stack = ItemStack::new("minecraft:stone", 1);
            stack.data_mut().set_other(id, Some(valid.clone()));
            assert!(
                stack.data().is_some_and(|d| modelled(d, id)),
                "{id} compound models"
            );
            stack.data_mut().set_other(id, Some(Tag::Int(3)));
            assert!(
                stack.data().is_some_and(|d| !modelled(d, id)),
                "{id} non-compound models nothing"
            );
            assert!(stack.carries_component(None, id), "{id} present");
            let encoded = encode_components(&stack).expect("patch");
            assert_eq!(encoded.get(id), Some(&Tag::Int(3)), "{id}");
            assert!(
                encoded.get(&format!("!{id}")).is_none(),
                "{id} no removal beside the marker"
            );
        }
        // A stored patch carrying all four at once decodes the
        // same way and re-encodes verbatim.
        let patch = Tag::compound(
            cases
                .iter()
                .enumerate()
                .map(|(i, (id, _))| (*id, Tag::Int(i as i32))),
        );
        let (_, extra) = decode_components(Some(&patch));
        let data = extra.expect("raw markers");
        for (id, _) in &cases {
            assert!(!modelled(&data, id), "{id} decode models nothing");
            assert!(data.sets_component(id), "{id} decode present");
        }
        let mut stack = ItemStack::new("minecraft:stone", 1);
        stack.extra = Some(data);
        assert_eq!(encode_components(&stack), Some(patch));
    }

    /// `generation` is `intRange(0, 3)`: the four copy tiers
    /// (absent is the original, a float truncates first)
    /// model, and a present value outside them — or a
    /// non-numeric one — models no book and keeps the raw
    /// marker verbatim instead of clamping onto tattered
    /// (9) or a copyable original (-5, `"2"`), on both the
    /// `set_other` path and a stored patch's decode.
    #[test]
    fn an_out_of_range_book_generation_keeps_its_raw_marker() {
        let book = |generation: Option<Tag>| {
            let mut fields = vec![
                (
                    "title",
                    Tag::compound([("raw", Tag::String("T".into()))]),
                ),
                ("author", Tag::String("A".into())),
            ];
            if let Some(generation) = generation {
                fields.push(("generation", generation));
            }
            Tag::compound(fields)
        };
        for (generation, tier) in [
            (None, 0),
            (Some(Tag::Int(3)), 3),
            (Some(Tag::Float(2.9f32.to_bits())), 2),
        ] {
            let mut stack = ItemStack::new("minecraft:written_book", 1);
            stack.data_mut().set_other(
                "minecraft:written_book_content",
                Some(book(generation)),
            );
            assert_eq!(
                stack
                    .data()
                    .and_then(|d| d.written.as_ref())
                    .map(|w| w.generation),
                Some(tier),
                "generation {tier} models"
            );
        }
        for generation in [
            Tag::Int(4),
            Tag::Int(-1),
            Tag::String("2".into()),
        ] {
            let payload = book(Some(generation));
            // Replacing a modelled book clears it whole.
            let mut stack = ItemStack::new("minecraft:written_book", 1);
            stack.data_mut().set_other(
                "minecraft:written_book_content",
                Some(book(Some(Tag::Int(1)))),
            );
            stack.data_mut().set_other(
                "minecraft:written_book_content",
                Some(payload.clone()),
            );
            assert!(
                stack.data().is_some_and(|d| d.written.is_none()),
                "{payload:?} models nothing"
            );
            assert!(stack.carries_component(
                None,
                "minecraft:written_book_content"
            ));
            let encoded = encode_components(&stack).expect("patch");
            assert_eq!(
                encoded.get("minecraft:written_book_content"),
                Some(&payload),
                "raw marker verbatim"
            );
            // A stored patch decodes and re-encodes the same.
            let patch = Tag::compound([(
                "minecraft:written_book_content",
                payload,
            )]);
            let (_, extra) = decode_components(Some(&patch));
            let data = extra.expect("raw marker");
            assert!(data.written.is_none());
            assert!(data.sets_component("minecraft:written_book_content"));
            let mut stack = ItemStack::new("minecraft:written_book", 1);
            stack.extra = Some(data);
            assert_eq!(encode_components(&stack), Some(patch));
        }
    }

    #[test]
    fn modelled_set_preserves_siblings_selection_and_nested_ids() {
        // Landing one modelled component must not round-trip
        // the whole patch: sibling raw components, the
        // transient map flag, bundle selection and a nested
        // stack's provenance all survive a loot/set_other set.
        let mut child = ItemStack::new("minecraft:stone", 1);
        child.stack_id = horizon_core::provenance::StackId::new(1, 42);
        let mut stack = ItemStack::new("minecraft:bundle", 1);
        {
            let data = stack.data_mut();
            data.bundle_contents.push(child);
            data.bundle_selected = BundleSelected(0);
            data.map_post_processing = Some(1);
            data.set_other(
                "minecraft:lore",
                Some(Tag::String("kept".into())),
            );
        }
        stack
            .data_mut()
            .set_loot_component("minecraft:repair_cost", &Some(Tag::Int(7)));
        let data = stack.data().expect("data");
        assert_eq!(data.repair_cost, 7);
        assert_eq!(data.bundle_selected.0, 0);
        assert_eq!(data.map_post_processing, Some(1));
        assert_eq!(
            data.other("minecraft:lore"),
            Some(&Tag::String("kept".into()))
        );
        assert_eq!(data.bundle_contents[0].stack_id.raw(), {
            horizon_core::provenance::StackId::new(1, 42).raw()
        });
        // Replacing the bundle contents themselves is the one
        // set that resets the selection (a fresh
        // `BundleContents` selects nothing).
        stack.data_mut().set_other(
            "minecraft:bundle_contents",
            Some(Tag::List(Vec::new())),
        );
        let data = stack.data().expect("data");
        assert!(data.bundle_contents.is_empty());
        assert_eq!(data.bundle_selected.0, -1);
        assert!(stack.carries_component(None, "minecraft:bundle_contents"));
    }

    #[test]
    fn replacing_ominous_layers_keeps_its_implied_components() {
        // The flag is shorthand for four patch entries;
        // replacing only the layers materialises the implied
        // name/rarity/tooltip instead of dropping them, and
        // setting the ominous layers back restores the flag.
        let mut banner = ItemStack::new("minecraft:white_banner", 1);
        banner.data_mut().ominous_banner = true;
        banner.data_mut().set_other(
            "minecraft:banner_patterns",
            Some(Tag::List(vec![Tag::compound([
                ("pattern", Tag::String("minecraft:stripe_bottom".into())),
                ("color", Tag::String("red".into())),
            ])])),
        );
        let data = banner.data().expect("data");
        assert!(!data.ominous_banner);
        assert_eq!(data.banner_patterns.len(), 1);
        let encoded = encode_components(&banner).expect("patch");
        for id in [
            "minecraft:banner_patterns",
            "minecraft:item_name",
            "minecraft:rarity",
            "minecraft:tooltip_display",
        ] {
            assert!(encoded.get(id).is_some(), "{id}");
            assert!(banner.carries_component(None, id), "{id}");
        }
        let layers = ominous_layers_tag();
        banner
            .data_mut()
            .set_other("minecraft:banner_patterns", Some(layers));
        assert!(banner.data().is_some_and(|d| d.ominous_banner));
        assert!(banner
            .data()
            .is_some_and(|d| d.banner_patterns.is_empty()));
    }

    #[test]
    fn ominous_implied_components_yield_to_removals() {
        // The flag is shorthand for implied name/rarity/tooltip
        // entries: removing one is the later patch entry, so it
        // must not encode (or read as carried) beside its `!id`.
        let removed = Tag::Compound(Default::default());
        let mut banner = ItemStack::new("minecraft:white_banner", 1);
        banner.data_mut().ominous_banner = true;
        banner
            .data_mut()
            .set_other("!minecraft:rarity", Some(removed.clone()));
        banner
            .data_mut()
            .set_other("!minecraft:tooltip_display", Some(removed.clone()));
        assert!(!banner.carries_component(None, "minecraft:rarity"));
        assert!(!banner.carries_component(None, "minecraft:tooltip_display"));
        assert!(banner.carries_component(None, "minecraft:item_name"));
        let encoded = encode_components(&banner).expect("patch");
        assert!(encoded.get("minecraft:rarity").is_none());
        assert!(encoded.get("minecraft:tooltip_display").is_none());
        assert!(encoded.get("!minecraft:rarity").is_some());
        assert!(encoded.get("!minecraft:tooltip_display").is_some());
        assert!(encoded.get("minecraft:item_name").is_some());
        // Decoded the same way: a removal with no explicit value
        // stands over the flag's implication.
        let layers = ominous_layers_tag();
        let name = Tag::compound([(
            "translate",
            Tag::String("block.minecraft.ominous_banner".into()),
        )]);
        let patch = Tag::compound([
            ("minecraft:banner_patterns", layers.clone()),
            ("minecraft:item_name", name.clone()),
            ("!minecraft:tooltip_display", removed.clone()),
        ]);
        let (_, extra) = decode_components(Some(&patch));
        let mut decoded = ItemStack::new("minecraft:white_banner", 1);
        decoded.extra = extra;
        assert!(decoded.data().is_some_and(|d| d.ominous_banner));
        assert!(!decoded.carries_component(None, "minecraft:tooltip_display"));
        let encoded = encode_components(&decoded).expect("patch");
        assert!(encoded.get("minecraft:tooltip_display").is_none());
        assert!(encoded.get("!minecraft:tooltip_display").is_some());
        assert!(encoded.get("minecraft:rarity").is_some());
        // An explicit implied value beside its removal is the
        // entry that landed: the removal drops, not the value.
        let patch = Tag::compound([
            ("minecraft:banner_patterns", layers),
            ("minecraft:item_name", name),
            ("!minecraft:item_name", removed.clone()),
            ("minecraft:rarity", Tag::String("uncommon".into())),
            ("!minecraft:rarity", removed),
        ]);
        let (_, extra) = decode_components(Some(&patch));
        let mut decoded = ItemStack::new("minecraft:white_banner", 1);
        decoded.extra = extra;
        assert!(decoded.carries_component(None, "minecraft:item_name"));
        assert!(decoded.carries_component(None, "minecraft:rarity"));
        let encoded = encode_components(&decoded).expect("patch");
        assert!(encoded.get("minecraft:item_name").is_some());
        assert!(encoded.get("!minecraft:item_name").is_none());
        assert!(encoded.get("minecraft:rarity").is_some());
        assert!(encoded.get("!minecraft:rarity").is_none());
    }

    #[test]
    fn potion_holder_id_canonicalises_on_write_and_decode() {
        // The holder id is an `Identifier`: a bare spelling
        // from a loot `set_potion` (`with_potion`) or a
        // stored patch (both `potion_contents` forms) is
        // the namespaced potion `potion()` and encode
        // report, not a second spelling of it.
        let stack = ItemStack::new("minecraft:potion", 1).with_potion("water");
        assert_eq!(stack.potion(), Some("minecraft:water"));
        let encoded = encode_components(&stack).expect("patch");
        assert_eq!(
            encoded
                .get("minecraft:potion_contents")
                .and_then(|contents| contents.get("potion")),
            Some(&Tag::String("minecraft:water".into()))
        );
        for contents in [
            Tag::String("water".into()),
            Tag::compound([("potion", Tag::String("water".into()))]),
        ] {
            let patch = Tag::compound([("minecraft:potion_contents", contents)]);
            let (_, extra) = decode_components(Some(&patch));
            let mut decoded = ItemStack::new("minecraft:potion", 1);
            decoded.extra = extra;
            assert_eq!(decoded.potion(), Some("minecraft:water"));
        }
        // `set_other` lands through the same decode.
        let mut stack = ItemStack::new("minecraft:potion", 1);
        stack.data_mut().set_other(
            "minecraft:potion_contents",
            Some(Tag::compound([(
                "potion",
                Tag::String("swiftness".into()),
            )])),
        );
        assert_eq!(stack.potion(), Some("minecraft:swiftness"));
        // An id that is no valid `Identifier` names no
        // potion: `with_potion` writes nothing and
        // materialises no component box, and decode models
        // no potion while its raw marker keeps the
        // component present and re-encodable.
        let plain = ItemStack::new("minecraft:potion", 1).with_potion("Bad Id");
        assert_eq!(plain.potion(), None);
        assert!(plain.data().is_none());
        let patch = Tag::compound([(
            "minecraft:potion_contents",
            Tag::compound([("potion", Tag::String("Bad Id".into()))]),
        )]);
        let (_, extra) = decode_components(Some(&patch));
        let mut decoded = ItemStack::new("minecraft:potion", 1);
        decoded.extra = extra;
        assert_eq!(decoded.potion(), None);
        assert!(decoded.carries_component(None, "minecraft:potion_contents"));
        let encoded = encode_components(&decoded).expect("patch");
        assert!(encoded.get("minecraft:potion_contents").is_some());
    }

    #[test]
    fn direct_modelled_writers_supersede_stale_patch_entries() {
        // The field writers in this file land a component
        // exactly as `set_other` does: a stale `!id` removal
        // or decode's raw marker for an explicit empty value
        // must not survive beside the landed field, or
        // encode emits both entries and `other` reads the
        // marker instead of the value.
        let removed = Tag::Compound(Default::default());
        // `with_potion` over a removal patch.
        let mut stack = ItemStack::new("minecraft:potion", 1);
        stack
            .data_mut()
            .set_other("!minecraft:potion_contents", Some(removed.clone()));
        let stack = stack.with_potion("minecraft:water");
        assert_eq!(stack.potion(), Some("minecraft:water"));
        assert!(stack.carries_component(None, "minecraft:potion_contents"));
        let encoded = encode_components(&stack).expect("patch");
        assert!(encoded.get("minecraft:potion_contents").is_some());
        assert!(encoded.get("!minecraft:potion_contents").is_none());
        // `with_potion` over an explicit empty marker.
        let empty = Tag::compound([(
            "minecraft:potion_contents",
            Tag::Compound(Default::default()),
        )]);
        let (_, extra) = decode_components(Some(&empty));
        let mut stack = ItemStack::new("minecraft:potion", 1);
        stack.extra = extra;
        assert!(stack.data().is_some_and(|d| d
            .other
            .iter()
            .any(|(k, _)| k == "minecraft:potion_contents")));
        let stack = stack.with_potion("minecraft:water");
        assert!(stack.data().is_some_and(|d| d.other.is_empty()));
        // `enchant` over an explicit empty marker.
        let empty = Tag::compound([(
            "minecraft:enchantments",
            Tag::Compound(Default::default()),
        )]);
        let (_, extra) = decode_components(Some(&empty));
        let mut stack = ItemStack::new("minecraft:diamond_sword", 1);
        stack.extra = extra;
        stack.enchant("minecraft:sharpness", 2);
        assert_eq!(stack.enchantment_level("minecraft:sharpness"), 2);
        assert!(stack.data().is_some_and(|d| d.other.is_empty()));
        let encoded = encode_components(&stack).expect("patch");
        assert_eq!(
            encoded
                .get("minecraft:enchantments")
                .and_then(|v| v.get("minecraft:sharpness")),
            Some(&Tag::Int(2))
        );
        // Clearing crafting enchantments drops the marker
        // (absent, not explicitly empty) but keeps a removal.
        let (_, extra) = decode_components(Some(&empty));
        let mut stack = ItemStack::new("minecraft:diamond_sword", 1);
        stack.extra = extra;
        stack.set_crafting_enchantments(Vec::new());
        assert!(!stack.carries_component(None, "minecraft:enchantments"));
        assert!(encode_components(&stack).is_none());
        stack
            .data_mut()
            .set_other("!minecraft:enchantments", Some(removed));
        stack.set_crafting_enchantments(Vec::new());
        let encoded = encode_components(&stack).expect("removal");
        assert!(encoded.get("minecraft:enchantments").is_none());
        assert!(encoded.get("!minecraft:enchantments").is_some());
    }

    #[test]
    fn death_payload_is_decoded_once_and_replaced_with_component() {
        use crate::items::ConsumeEffect;
        let component = Tag::compound([(
            "death_effects",
            Tag::List(vec![Tag::compound([
                ("type", Tag::String("example:charge".into())),
                ("amount", Tag::Int(42)),
            ])]),
        )]);
        let patch = Tag::compound([("minecraft:death_protection", component.clone())]);
        let (_, extra) = decode_components(Some(&patch));
        let mut stack = ItemStack::new("minecraft:stick", 1);
        stack.extra = extra;
        let copied = stack.clone();
        let (ConsumeEffect::Native { data: a, .. }, ConsumeEffect::Native { data: b, .. }) = (
            &stack.death_protection(None).unwrap()[0],
            &copied.death_protection(None).unwrap()[0],
        ) else {
            panic!("native effect")
        };
        assert!(Arc::ptr_eq(a, b));
        assert_eq!(a.get("amount"), Some(&Tag::Byte(42)));
        assert_eq!(components_tag(0, stack.data()), Some(patch));
        stack
            .data_mut()
            .set_other("minecraft:death_protection", Some(component));
        assert!(matches!(
            &stack.death_protection(None).unwrap()[0],
            ConsumeEffect::Native { .. }
        ));
        stack
            .data_mut()
            .set_other("minecraft:death_protection", None);
        assert!(stack.death_protection(None).is_none());
    }

    #[test]
    fn damage_keeps_a_canonical_int_including_explicit_zero() {
        for damage in [0, 5] {
            let original = Tag::compound([("minecraft:damage", Tag::Int(damage))]);
            let (decoded, extra) = decode_components(Some(&original));
            assert_eq!(decoded, damage as u32);
            let encoded = components_tag(decoded, extra.as_deref());
            assert_eq!(encoded, Some(original));
        }
        let removed = Tag::compound([("!minecraft:damage", Tag::Compound(Default::default()))]);
        let (damage, extra) = decode_components(Some(&removed));
        assert_eq!(components_tag(damage, extra.as_deref()), Some(removed));
    }

    #[test]
    fn extra_snapshot_codec_omits_typed_damage_but_preserves_the_patch() {
        for damage in [0, 5] {
            let original = Tag::compound([("minecraft:damage", Tag::Int(damage))]);
            let (damage, extra) = decode_components(Some(&original));
            let stack = ItemStack {
                damage,
                extra,
                ..ItemStack::new("minecraft:iron_sword", 1)
            };
            assert_eq!(encode_extra_components(&stack), None);
            assert_eq!(encode_components(&stack), Some(original));
        }
        let patch = Tag::compound([
            ("minecraft:damage", Tag::Int(5)),
            (
                "minecraft:custom_name",
                Tag::String(JavaString::from("Snapshot")),
            ),
            ("!minecraft:consumable", Tag::Compound(Default::default())),
        ]);
        let (damage, extra) = decode_components(Some(&patch));
        let stack = ItemStack {
            damage,
            extra,
            ..ItemStack::new("minecraft:iron_sword", 1)
        };
        let mut expected = patch;
        if let Tag::Compound(entries) = &mut expected {
            entries.remove(&JavaString::from("minecraft:damage"));
        }
        assert_eq!(encode_extra_components(&stack), Some(expected));
    }

    #[test]
    fn explicit_empty_and_preserved_values_are_carried() {
        let original = Tag::compound([(
            "minecraft:potion_contents",
            Tag::Compound(Default::default()),
        )]);
        let (_, extra) = decode_components(Some(&original));
        let mut stack = ItemStack::new("minecraft:stick", 1);
        stack.extra = extra;
        assert!(stack.carries_component(None, "minecraft:potion_contents"));
        assert_eq!(components_tag(0, stack.data()), Some(original));
        stack
            .data_mut()
            .set_other("minecraft:potion_contents", None);
        assert!(!stack.carries_component(None, "minecraft:potion_contents"));
        stack
            .data_mut()
            .set_other("minecraft:repair_cost", Some(Tag::Int(5)));
        assert!(stack.carries_component(None, "minecraft:repair_cost"));
        assert_eq!(
            components_tag(0, stack.data())
                .unwrap()
                .get("minecraft:repair_cost"),
            Some(&Tag::Int(5))
        );
        stack
            .data_mut()
            .set_loot_component("minecraft:repair_cost", &Some(Tag::Int(5)));
        assert!(stack.carries_component(None, "minecraft:repair_cost"));
    }

    #[test]
    #[ignore = "daily"]
    fn default_component_presence_and_removal() {
        let items = crate::items::prepared_items().expect("prepared item resources");
        let info = items.get("minecraft:stick").expect("stick");
        let component = info.components.first().expect("default component");
        let mut stack = ItemStack::new("minecraft:stick", 1);
        assert!(stack.carries_component(Some(info), component));
        stack.data_mut().set_other(
            &format!("!{component}"),
            Some(Tag::Compound(Default::default())),
        );
        assert!(!stack.carries_component(Some(info), component));
    }

    /// `map_post_processing` is transient: a stack carries it while `components_tag` saves
    /// nothing for it, so a presence check reads the live field.
    #[test]
    fn a_transient_component_is_carried_but_not_saved() {
        let mut map = ItemStack::new("minecraft:filled_map", 1);
        map.data_mut().map_post_processing = Some(1);
        assert!(map.carries_component(None, "minecraft:map_post_processing"));
        assert!(!map.carries_component(None, "minecraft:enchantments"));
        assert!(components_tag(map.damage, map.data()).is_none());
    }

    /// A removed default is not carried; a stack's own value is.
    #[test]
    fn a_removed_component_is_not_carried() {
        let mut stack = ItemStack::new("minecraft:stick", 1);
        stack
            .data_mut()
            .set_other("!minecraft:lore", Some(Tag::String("removed".into())));
        assert!(!stack.carries_component(None, "minecraft:lore"));
        stack
            .data_mut()
            .set_other("minecraft:custom_data", Some(Tag::String("kept".into())));
        assert!(stack.carries_component(None, "minecraft:custom_data"));
    }

    /// An explicit zero DAMAGE set without `damage_set` (the Bedrock
    /// adapter's fresh-stack form) is carried, and wins over a damaged
    /// prototype instead of inheriting its damage.
    #[test]
    fn explicit_zero_damage_is_carried_and_wins_over_prototype() {
        let info = ItemInfo {
            damage: 7,
            ..Default::default()
        };
        let mut stack = ItemStack::new("minecraft:stick", 1);
        assert!(!stack.carries_component(None, "minecraft:damage"));
        assert_eq!(stack.effective_damage(Some(&info)), 7);
        stack.data_mut().explicit_zero_damage = true;
        assert!(stack.carries_component(None, "minecraft:damage"));
        assert_eq!(stack.effective_damage(Some(&info)), 0);
    }
}

#[cfg(test)]
mod charged_projectile_template_tests {
    use super::*;

    #[test]
    fn charged_templates_omit_default_count_and_keep_components() {
        for count in [1, 2] {
            let mut projectile = ItemStack::new("minecraft:arrow", count);
            let marker = Tag::compound([("audit", Tag::Int(7))]);
            projectile
                .data_mut()
                .other
                .push(("minecraft:custom_data".into(), marker.clone()));
            let mut outer = ItemStack::new("minecraft:crossbow", 1);
            outer.data_mut().charged.push(projectile.clone());
            outer.data_mut().other.push((
                "minecraft:custom_data".into(),
                Tag::compound([("audit", Tag::Int(9))]),
            ));
            let encoded = encode_components(&outer).unwrap();
            let Tag::List(list) = encoded.get("minecraft:charged_projectiles").unwrap() else {
                panic!("projectile list")
            };
            assert_eq!(list.len(), 1);
            assert_eq!(
                list[0].get("count"),
                (count != 1).then_some(Tag::Int(count as i32)).as_ref()
            );
            assert_eq!(
                list[0]
                    .get("components")
                    .unwrap()
                    .get("minecraft:custom_data"),
                Some(&marker)
            );
            assert_eq!(
                encoded.get("minecraft:custom_data"),
                Some(&Tag::compound([("audit", Tag::Int(9))]))
            );
            // Generic ItemStack/inventory encoding retains its required count.
            assert_eq!(
                crate::item_nbt::item_to_nbt(&projectile).get("count"),
                Some(&Tag::Int(count as i32))
            );
            let (_, decoded) = decode_components(Some(&encoded));
            let restored = decoded.unwrap();
            assert_eq!(restored.charged[0].count, count);
            assert_eq!(
                restored.charged[0]
                    .data()
                    .unwrap()
                    .other("minecraft:custom_data"),
                Some(&marker)
            );
        }
    }
}

#[cfg(test)]
mod written_book_tests {
    use super::*;

    /// `WrittenBookContent.resolve`/`markResolved`: each page's selectors and
    /// scores become their text, the book is marked resolved, and a resolved
    /// book is left alone.
    #[test]
    fn a_written_books_pages_resolve_selectors_and_scores() {
        let selector = Tag::compound([("selector", Tag::String("@p".into()))]);
        let score = Tag::compound([(
            "score",
            Tag::compound([
                ("name", Tag::String("*".into())),
                ("objective", Tag::String("kills".into())),
            ]),
        )]);
        let mut book = WrittenBook {
            title: "t".into(),
            author: "a".into(),
            pages: vec!["@p".into(), "score".into(), "plain".into()],
            page_tags: vec![selector, score, Tag::String("plain".into())],
            resolved: false,
            ..Default::default()
        };
        let mut asked = 0;
        let changed = book.resolve(|tag| {
            asked += 1;
            if tag.get("selector").is_some() {
                return Some("Steve".into());
            }
            tag.get("score").map(|_| "7".into())
        });
        assert!(changed, "the pages were rewritten");
        assert!(book.resolved, "the book is marked resolved");
        assert_eq!(asked, 2, "a plain page is not asked");
        assert_eq!(book.pages, ["Steve", "7", "plain"]);
        assert_eq!(
            book.page_tags[0],
            Tag::compound([("text", Tag::String("Steve".into()))])
        );
        // A resolved book is never resolved again.
        assert!(!book.resolve(|_| Some("other".into())));
        assert_eq!(book.pages, ["Steve", "7", "plain"]);
    }

    /// `ComponentUtils.resolveStyle`: a selector inside a page's `show_text`
    /// hover resolves to its text, like one in the page itself, keeping the
    /// node's other fields and resolving its siblings.
    #[test]
    fn a_written_books_hover_selector_resolves() {
        let page = Tag::compound([
            ("text", Tag::String("Hi".into())),
            (
                "hover_event",
                Tag::compound([
                    ("action", Tag::String("show_text".into())),
                    (
                        "value",
                        Tag::compound([
                            ("selector", Tag::String("@p".into())),
                            ("color", Tag::String("gold".into())),
                            (
                                "extra",
                                Tag::List(vec![Tag::compound([(
                                    "selector",
                                    Tag::String("@a".into()),
                                )])]),
                            ),
                        ]),
                    ),
                ]),
            ),
        ]);
        let mut book = WrittenBook {
            title: "t".into(),
            author: "a".into(),
            pages: vec!["Hi".into()],
            page_tags: vec![page],
            resolved: false,
            ..Default::default()
        };
        assert!(book.resolve(|tag| { tag.get("selector").is_some().then(|| "Steve".to_owned()) }));
        let hover = book.page_tags[0].get("hover_event").unwrap();
        assert_eq!(
            hover.get("value"),
            Some(&Tag::compound([
                ("text", Tag::String("Steve".into())),
                ("color", Tag::String("gold".into())),
                (
                    "extra",
                    Tag::List(vec![Tag::compound([("text", Tag::String("Steve".into()))])]),
                ),
            ]))
        );
    }

    /// `WrittenBookContent.resolvePage`: a page whose resolved text passes
    /// 32767 characters cancels the resolution, and the raw pages stay.
    #[test]
    fn an_over_long_resolved_page_leaves_the_pages_raw() {
        let mut book = WrittenBook {
            pages: vec!["x".into()],
            page_tags: vec![Tag::compound([("selector", Tag::String("@p".into()))])],
            ..Default::default()
        };
        let changed = book.resolve(|_| Some("y".repeat(32768)));
        assert!(!changed);
        assert!(book.resolved, "the book is still marked resolved");
        assert_eq!(book.pages, ["x"], "the raw pages stay");
    }

    /// `WrittenBookContent.CODEC` keeps the resolved flag through a save and a
    /// load.
    #[test]
    fn a_resolved_book_round_trips_its_flag() {
        let book = WrittenBook {
            title: "T".into(),
            author: "A".into(),
            pages: vec!["hi".into()],
            page_tags: vec![Tag::String("hi".into())],
            resolved: true,
            ..Default::default()
        };
        let tag = written_book_tag(&book);
        assert_eq!(tag.get("resolved"), Some(&Tag::Byte(1)));
        assert_eq!(written_book_from_tag(&tag), Some(book));
        let unresolved = WrittenBook {
            resolved: false,
            ..book
        };
        assert_eq!(written_book_tag(&unresolved).get("resolved"), None);
    }

    /// A page with no raw text drops whole: the surviving pages'
    /// components stay aligned with their text (click events kept,
    /// `resolve` not refused), and the `Filterable` filtered halves
    /// of the title and pages round-trip instead of being lost.
    #[test]
    fn a_written_book_drops_a_textless_page_whole_and_keeps_filtered_halves() {
        let click = Tag::compound([
            ("text", Tag::String("Two".into())),
            (
                "click_event",
                Tag::compound([
                    ("action", Tag::String("run_command".into())),
                    ("command", Tag::String("/say hi".into())),
                ]),
            ),
        ]);
        let book = Tag::compound([
            (
                "title",
                Tag::compound([
                    ("raw", Tag::String("Secrets".into())),
                    ("filtered", Tag::String("*******".into())),
                ]),
            ),
            ("author", Tag::String("Server".into())),
            (
                "pages",
                Tag::List(vec![
                    Tag::compound([("raw", Tag::Int(3))]),
                    Tag::compound([
                        ("raw", click.clone()),
                        ("filtered", Tag::String("***".into())),
                    ]),
                    Tag::compound([("raw", Tag::String("Three".into()))]),
                ]),
            ),
        ]);
        let decoded = written_book_from_tag(&book).expect("valid book");
        assert_eq!(decoded.title, "Secrets");
        assert_eq!(decoded.title_filtered.as_deref(), Some("*******"));
        assert_eq!(decoded.pages, ["Two", "Three"]);
        assert_eq!(decoded.page_tags.len(), decoded.pages.len());
        assert_eq!(decoded.page_tags[0], click);
        assert_eq!(
            decoded.page_filtered,
            [Some(Tag::String("***".into())), None]
        );
        // The saved form is the same book again, filtered halves
        // and click event included; a book without them differs.
        let saved = written_book_tag(&decoded);
        assert_eq!(written_book_from_tag(&saved), Some(decoded.clone()));
        let mut unfiltered = decoded.clone();
        unfiltered.title_filtered = None;
        unfiltered.page_filtered.clear();
        assert_ne!(unfiltered, decoded);
        // Resolution rewrites the filtered selector with the raw
        // one, not only the raw page.
        let mut resolving = WrittenBook {
            pages: vec!["@p".into()],
            page_tags: vec![Tag::compound([(
                "selector",
                Tag::String("@p".into()),
            )])],
            page_filtered: vec![Some(Tag::compound([(
                "selector",
                Tag::String("@p".into()),
            )]))],
            ..Default::default()
        };
        assert!(resolving.resolve(|tag| {
            tag.get("selector").map(|_| "Steve".to_owned())
        }));
        assert_eq!(
            resolving.page_filtered[0],
            Some(Tag::compound([("text", Tag::String("Steve".into()))]))
        );
    }

    /// `ItemStackTemplate.CODEC` reads `count` with `intRange(1, 99)`: outside it
    /// the template is rejected, absent it is 1. Present, the
    /// count is `Codec.INT` over `NbtOps`: any numeric tag
    /// reads through `Number.intValue` (floats truncate, so
    /// `0.5` truncates out of range), and a non-numeric count
    /// rejects the template instead of defaulting to 1.
    #[test]
    fn a_template_count_outside_one_to_ninety_nine_is_rejected() {
        let template = |count: Option<Tag>| {
            let mut fields = vec![("id", Tag::String("minecraft:stone".into()))];
            if let Some(count) = count {
                fields.push(("count", count));
            }
            template_from(&Tag::compound(fields)).map(|s| s.count)
        };
        assert_eq!(template(None), Some(1));
        assert_eq!(template(Some(Tag::Int(1))), Some(1));
        assert_eq!(template(Some(Tag::Int(99))), Some(99));
        assert_eq!(template(Some(Tag::Int(0))), None);
        assert_eq!(template(Some(Tag::Int(100))), None);
        assert_eq!(template(Some(Tag::Int(-1))), None);
        // Numeric tags truncate through `Number.intValue`.
        assert_eq!(template(Some(Tag::Float(2.9f32.to_bits()))), Some(2));
        assert_eq!(template(Some(Tag::Double(99.9f64.to_bits()))), Some(99));
        assert_eq!(template(Some(Tag::Byte(3))), Some(3));
        assert_eq!(template(Some(Tag::Float(0.5f32.to_bits()))), None);
        assert_eq!(template(Some(Tag::Double(100.0f64.to_bits()))), None);
        // A present non-numeric count is no template, not one stone.
        assert_eq!(template(Some(Tag::String("2".into()))), None);
        assert_eq!(template(Some(Tag::List(vec![Tag::Int(2)]))), None);
    }

    /// Provenance walks every nesting the saved codec templates
    /// recurse into — container, bundle, charged projectiles and
    /// pot decorations — in that order, and `edit_provenance`
    /// writes positional ids back onto the same stacks. A charged
    /// arrow or a pot sherd alone makes the stack tracked.
    #[test]
    fn provenance_walks_charged_and_pot_nestings_too() {
        use horizon_core::provenance::StackId;
        let tracked = |item: &str, seq: u64| {
            let mut stack = ItemStack::new(item, 1);
            stack.stack_id = StackId::new(1, seq);
            stack
        };
        // A grandchild inside the charged stack proves the walk
        // recurses past the first level of the new nestings.
        let mut charged = tracked("minecraft:arrow", 4);
        charged
            .data_mut()
            .bundle_contents
            .push(tracked("minecraft:stone", 5));
        let mut stack = tracked("minecraft:crossbow", 1);
        {
            let data = stack.data_mut();
            data.container.push((0, tracked("minecraft:stone", 2)));
            data.bundle_contents.push(tracked("minecraft:stone", 3));
            data.charged.push(charged);
            data.pot_decorations = Some(Box::new([
                Some(tracked("minecraft:brick", 6)),
                None,
                Some(tracked("minecraft:brick", 7)),
                None,
            ]));
        }
        let mut seen = Vec::new();
        stack.visit_provenance(&mut |id| seen.push(id.raw()));
        let expected: Vec<u64> = (1..=7).map(|seq| StackId::new(1, seq).raw()).collect();
        assert_eq!(seen, expected);
        assert!(stack.has_provenance());
        // Only a charged (or only a pot) child tracked: still seen.
        let mut crossbow = ItemStack::new("minecraft:crossbow", 1);
        crossbow.data_mut().charged.push(tracked("minecraft:arrow", 8));
        assert!(crossbow.has_provenance());
        let mut pot = ItemStack::new("minecraft:decorated_pot", 1);
        pot.data_mut().pot_decorations = Some(Box::new([
            None,
            None,
            None,
            Some(tracked("minecraft:brick", 9)),
        ]));
        assert!(pot.has_provenance());
        // Editing lands each positional id back on its own stack.
        let mut next = (11..=17).map(|seq| StackId::new(1, seq));
        stack.edit_provenance(&mut |id| *id = next.next().expect("an id per stack"));
        let data = stack.data().expect("data");
        assert_eq!(stack.stack_id.raw(), StackId::new(1, 11).raw());
        assert_eq!(data.container[0].1.stack_id.raw(), StackId::new(1, 12).raw());
        assert_eq!(data.bundle_contents[0].stack_id.raw(), StackId::new(1, 13).raw());
        assert_eq!(data.charged[0].stack_id.raw(), StackId::new(1, 14).raw());
        assert_eq!(
            data.charged[0]
                .data()
                .expect("charged data")
                .bundle_contents[0]
                .stack_id
                .raw(),
            StackId::new(1, 15).raw()
        );
        let sides = data.pot_decorations.as_deref().expect("sides");
        assert_eq!(
            sides[0].as_ref().expect("back sherd").stack_id.raw(),
            StackId::new(1, 16).raw()
        );
        assert!(sides[1].is_none() && sides[3].is_none());
        assert_eq!(
            sides[2].as_ref().expect("right sherd").stack_id.raw(),
            StackId::new(1, 17).raw()
        );
    }

    /// `ItemStack.isEmpty`: the air stack or a count of zero.
    #[test]
    fn an_item_stack_is_empty_after_air_or_a_zero_count() {
        assert!(ItemStack::new("minecraft:air", 1).is_empty());
        assert!(ItemStack::new("minecraft:stone", 0).is_empty());
        assert!(!ItemStack::new("minecraft:stone", 1).is_empty());
    }
}

#[cfg(test)]
mod writable_book_tests {
    use super::*;

    fn data_with_pages(pages: &str) -> Arc<StackData> {
        let patch = Tag::compound([(
            "minecraft:writable_book_content",
            horizon_core::nbt::parse_snbt(&format!("{{pages:[{pages}]}}"))
                .unwrap()
                .0,
        )]);
        decode_components(Some(&patch)).1.expect("a writable book")
    }

    /// `Filterable.codec` reads a plain string, `{raw: ..}` and
    /// `{raw: .., filtered: ..}` as the same page shape, and encodes always
    /// in the record form, `filtered` added only when a page has one.
    #[test]
    fn writable_pages_round_trip_their_filtered_text() {
        let data = data_with_pages(r#""plain",{raw:"raw"},{raw:"hi",filtered:"**"}"#);
        assert_eq!(data.writable_pages, ["plain", "raw", "hi"]);
        assert_eq!(
            data.writable_filtered(),
            [None, None, Some("**".to_string())].as_slice()
        );
        let saved = components_tag(0, Some(&data)).expect("saved components");
        let pages = saved
            .get("minecraft:writable_book_content")
            .and_then(|b| b.get("pages"))
            .cloned();
        assert_eq!(
            pages,
            Some(Tag::List(vec![
                Tag::compound([("raw", Tag::String("plain".into()))]),
                Tag::compound([("raw", Tag::String("raw".into()))]),
                Tag::compound([
                    ("raw", Tag::String("hi".into())),
                    ("filtered", Tag::String("**".into())),
                ]),
            ]))
        );
        // And the saved form loads back to the same data.
        assert_eq!(decode_components(Some(&saved)).1, Some(data));
    }

    /// `Filterable` is a record: pages differing only in filtered text are
    /// different books, so they do not compare (or stack) equal.
    #[test]
    fn writable_books_differing_only_in_filtered_text_are_not_equal() {
        let filtered = data_with_pages(r#"{raw:"hi",filtered:"**"}"#);
        let plain = data_with_pages(r#""hi""#);
        assert_eq!(plain.writable_pages, filtered.writable_pages);
        assert_ne!(plain, filtered);
        // The same book in the other two page shapes still compares equal.
        assert_eq!(plain, data_with_pages(r#"{raw:"hi"}"#));
        assert_eq!(filtered, data_with_pages(r#"{raw:"hi",filtered:"**"}"#));
    }

    /// Editing a writable book sets fresh pages: the filtered wording of the
    /// pages they replace does not survive.
    #[test]
    fn setting_new_writable_pages_clears_the_filtered_text() {
        let mut data = Arc::unwrap_or_clone(data_with_pages(r#"{raw:"hi",filtered:"**"}"#));
        data.set_writable_pages(vec!["hi".into(), "again".into()]);
        assert_eq!(data.writable_pages, ["hi", "again"]);
        assert!(data.writable_filtered().is_empty(), "no filtered text");
        assert_eq!(
            data,
            Arc::unwrap_or_clone(data_with_pages(r#""hi","again""#))
        );
    }
}

#[cfg(test)]
#[path = "item_data/tooltip_style_tests.rs"]
mod tooltip_style_tests;
