//! Ingredient default-component and registry binding for the item table.
//!
//! Visibility audit (grep over `src/` + `crates/`, excluding this file,
//! 2026-12-17): the three `pub` binders (`bind_block_items`,
//! `bind_catalog_component_defaults`, `bind_catalog_component_registry`)
//! each have a production caller outside this crate in the root
//! crate's Bedrock catalog builder (`src/items.rs`
//! `build_bedrock_item_catalog_with_audit`, reached through the
//! production `item_catalog()` OnceLock), so `pub` is compile-enforced
//! and cannot be demoted from this file. Everything else is already
//! at the narrowest visibility its sole caller allows, but that is
//! not the same as live: `damage_type_in_tag` is `pub(crate)` only
//! because its sole in-crate caller is the `LootTags for Items` impl
//! in `loot_tags.rs`, whose `damage_type_in_tag` method has no direct
//! production caller (trait-contract reachability only; see that
//! file's header) — `pub(crate)` is the minimum that reaches a
//! sibling module, so narrowing further needs the integrator to
//! change that caller, not this file. Likewise the five free loaders
//! (`load_component_damage_registry`, `component_defaults`,
//! `block_items_from_facts`, `block_items`, `component_registry`) are
//! `pub(super)` with sole caller parent `items.rs` (which declares
//! this module privately), but they are reached only through
//! `Items::load`/`Items::catalog`/`load_with`, which have no
//! production caller in that grep (tests and test helpers only), so
//! they are not claimed production-live. They cannot be `cfg(test)`-
//! gated from this file alone: the parent's production-compiled
//! `load`/`catalog` bodies call them, so gating needs the integrator
//! to gate or delete those parent entry points in the same change.
//! The remaining helpers are private. Do not widen or narrow these
//! without re-checking those callers.
//!
//! Known harmonization limits (not invented here): `kinetic_weapon`
//! is not bound into catalog prototypes (the projection keeps only
//! pose timing), Route B `attribute_modifiers` binds only the rows
//! the projection actually carries (the armor/attack-damage rows
//! `src/items.rs` `catalog_definition` synthesizes, or a declared
//! empty component) — other Java modifier rows such as
//! `attack_speed` are not projected into `ItemInfo::modifiers` on
//! that path, so they stay absent rather than invented — and
//! `persistent_components` cannot be derived from the projection
//! (persistent vs transient is not projected), so it is only pruned,
//! never populated here.
use super::*;

/// The one sort+dedup for registry id/tag lists in this file.
/// Preserved registries are re-bound through here on every catalog
/// rebind already sorted, so skip the sort for them; `sort_unstable`
/// suffices for the rest (equal ids are identical strings, so
/// stability is unobservable) and avoids the stable sort's scratch
/// allocation.
fn sorted_unique(mut ids: Vec<String>) -> Vec<String> {
    if !ids.is_sorted() {
        ids.sort_unstable();
    }
    ids.dedup();
    ids
}

impl Items {
    /// Bind ingredient codecs to the world's frozen damage registry and reloaded tags.
    /// Do this before preparing recipes, alongside binding item damage predicates.
    fn bind_component_damage_catalog(
        &mut self,
        catalog: &horizon_world::damage_source::Catalog,
    ) {
        let ids = sorted_unique(
            catalog
                .entries()
                .map(|(_, entry)| entry.name.clone())
                .collect(),
        );
        let tags = sorted_unique(catalog.tags().map(str::to_owned).collect());
        let registry = Arc::make_mut(&mut self.component_registry);
        // Keep the flat `damage_types` view in step with `by_registry`:
        // command argument completion reads the flat list, and
        // `sync_damage_type_ids` would otherwise overwrite the bound ids
        // with the stale (or cleared) flat list.
        registry.damage_types = ids.clone();
        registry.by_registry.insert(
            "minecraft:damage_type".into(),
            horizon_client_core::registries::RegistryIds { ids, tags },
        );
        // `damage_type_in_tag` (loot predicates) and enchantment damage-tag
        // checks read membership from `enchantments.damage_tags`, not from the
        // registry above; binding only ids/tag names would leave that
        // membership stale when the frozen/reloaded catalog differs from the
        // one the enchantments were loaded with.
        Arc::make_mut(&mut self.enchantments).bind_damage_catalog(catalog);
    }

    /// Whether `damage_type` is in the damage type tag `tag` (`DamageSource.is(TagKey)`).
    /// `None` if no damage type registry is bound or `damage_type` is not in it; `Some(false)`
    /// for a tag no data defines.
    pub(crate) fn damage_type_in_tag(&self, damage_type: &str, tag: &str) -> Option<bool> {
        let registry = self
            .component_registry
            .by_registry
            .get("minecraft:damage_type")?;
        if !registry.ids.iter().any(|id| id == damage_type) {
            return None;
        }
        Some(
            self.enchantments
                .damage_tags
                .get(tag)
                .is_some_and(|members| members.contains(damage_type)),
        )
    }

    /// Bind the Block.getItem map from harmonized `(block, item)` pairs
    /// (the Bedrock catalog builder's registry mapping, where no Horizon
    /// block export ships for `block_items` to read). Only pairs whose
    /// item exists in this table are kept, and the first pair for a block
    /// wins, matching the file-loaded map's one-item-per-block shape.
    pub fn bind_block_items(&mut self, pairs: impl IntoIterator<Item = (String, String)>) {
        let mut map = HashMap::new();
        for (block, item) in pairs {
            if self.items.contains_key(item.as_str()) {
                map.entry(block).or_insert(item);
            }
        }
        self.block_items = Arc::new(map);
    }

    /// Bind `component_defaults` from this table's own projected
    /// `ItemInfo`s, for a catalog built without a Horizon
    /// default-component export (the Bedrock Route B catalog, where
    /// no `items.json` ships for [`component_defaults`] to read).
    /// Every component the projection actually carries is bound, in
    /// the shapes `load_with` reads them back (see
    /// `catalog_prototype`); this is not a full Java prototype, and
    /// a component the projection does not carry stays absent
    /// rather than invented. Ingredient component predicates and
    /// `clean_stack` read these prototypes, so a projected field
    /// left out here would make a concrete predicate against that
    /// component miss every stack of the item.
    pub fn bind_catalog_component_defaults(&mut self) -> Result<()> {
        let prototypes = self.items.values().map(|info| {
            (
                info.id.to_string(),
                Value::Object(catalog_prototype(
                    info,
                    self.mob_visibility
                        .get(&*info.id)
                        .map(|(slot, v)| (slot.as_str(), v)),
                )),
            )
        });
        // The projected prototypes publish through Horizon's
        // item-defaults snapshot owner, exactly as an `items.json`
        // export does; this binder only converts that snapshot to
        // compounds and must not maintain a parallel defaults path.
        let snapshot = ItemDefaults::from_prototypes(prototypes);
        let mut defaults = component_defaults(&snapshot)?;
        // Opaque native defaults ride as the exact tags they were
        // loaded as, not through a JSON round trip.
        for info in self.items.values() {
            if info.custom_components.is_empty() {
                continue;
            }
            if let Some(prototype) = Arc::make_mut(&mut defaults).get_mut(&*info.id) {
                for (name, tag) in &info.custom_components {
                    prototype.insert(name.clone().into(), tag.clone());
                }
            }
        }
        // `ItemInfo.components` is defined as the prototype's keys,
        // and `carries_component` reads presence from it alone: a
        // projected component bound above but missing from that list
        // (a bundle's `bundle_contents`, armor's `equippable`, a
        // horn's `instrument`) would be in the defaults and the
        // registry yet invisible to presence checks. Union the bound
        // keys in; declared-but-unbound components (a kinetic
        // weapon's, whose partial projection is not bound) stay.
        for info in Arc::make_mut(&mut self.items).values_mut() {
            if let Some(prototype) = defaults.get(&*info.id) {
                for name in prototype.keys() {
                    if let Ok(name) = name.to_string()
                        && !info.components.contains(&name)
                    {
                        info.components.push(name);
                    }
                }
            }
        }
        self.component_defaults = defaults;
        Ok(())
    }

    /// Bind `component_registry` from this table's own contents, for
    /// a catalog built without a Horizon registry export (the
    /// Bedrock Route B catalog, where no `command-registries.json`/
    /// `registries.json` ships for [`component_registry`] to read).
    /// Only registries this table actually holds are (re)bound:
    /// item ids and item tag names, the union of the projected
    /// default component ids (the same prototypes
    /// [`Self::bind_catalog_component_defaults`] binds, so the two
    /// can never disagree), block ids from the bound
    /// `Block.getItem` map with the block tag names and
    /// membership (`block_tag_members`, what `#tag` block
    /// arguments resolve through), the
    /// instrument and jukebox-song registries this table seeded,
    /// and the enchantment ids/tags (the same bind
    /// [`component_registry`] applies over a loaded export).
    /// Registries bound earlier from a real source (a damage
    /// catalog, an entity-type table) are preserved, not wiped:
    /// rebinding the catalog must not unbind them. Registries the
    /// table does not hold stay absent, not authoritative-empty,
    /// and `persistent_components` stays as bound: the projection
    /// does not say which components are persistent rather than
    /// transient. Call after items, tags and block items are bound.
    pub fn bind_catalog_component_registry(&mut self) {
        let mut registry = (*self.component_registry).clone();
        let sorted = sorted_unique;
        let item_ids = sorted(self.items.keys().map(|id| id.to_string()).collect());
        let item_tags = sorted(
            self.item_tag_order
                .keys()
                .chain(self.item_tags.keys())
                .cloned()
                .collect(),
        );
        registry.items = item_ids.clone();
        registry.item_tags = item_tags.clone();
        registry.by_registry.insert(
            "minecraft:item".into(),
            horizon_client_core::registries::RegistryIds {
                ids: item_ids,
                tags: item_tags,
            },
        );
        let component_ids = sorted(
            self.items
                .values()
                .flat_map(|info| {
                    info.components
                        .iter()
                        .cloned()
                        .chain(
                            catalog_prototype(
                                info,
                                self.mob_visibility
                                    .get(&*info.id)
                                    .map(|(slot, v)| (slot.as_str(), v)),
                            )
                            .into_iter()
                            .map(|(name, _)| name),
                        )
                        .chain(info.custom_components.keys().cloned())
                })
                .collect(),
        );
        registry
            .persistent_components
            .retain(|id| component_ids.binary_search(id).is_ok());
        registry.by_registry.insert(
            "minecraft:data_component_type".into(),
            horizon_client_core::registries::RegistryIds {
                ids: component_ids,
                tags: Vec::new(),
            },
        );
        if !self.block_items.is_empty()
            || !self.block_tags.is_empty()
            || !self.block_tag_order.is_empty()
        {
            let block_tags = sorted(
                self.block_tag_order
                    .keys()
                    .chain(self.block_tags.keys())
                    .cloned()
                    .collect(),
            );
            registry.block_tags = block_tags.clone();
            // Block.getItem keys plus every block a held tag
            // names: still not blocks with neither an item nor
            // a tag (water), which stay unbound rather than
            // invented.
            let block_ids = sorted(
                self.block_items
                    .keys()
                    .cloned()
                    .chain(self.block_tags.values().flatten().cloned())
                    .chain(self.block_tag_order.values().flatten().cloned())
                    .collect(),
            );
            // The flat block-property view is pruned to the
            // bound ids: a property map bound by an earlier
            // catalog/export must not keep offering blocks
            // this table no longer holds.
            registry
                .blocks
                .retain(|id, _| block_ids.binary_search(id).is_ok());
            // `#tag` block arguments resolve through
            // `block_tag_members`, not the tag names above:
            // bind the membership this table actually holds
            // (the Route B catalog's
            // `enchantment_power_provider` included), in
            // TagLoader order where the table carries it and
            // sorted where only the member set is held, so a
            // rebind replaces stale membership instead of
            // leaving the export's behind.
            let mut members: std::collections::BTreeMap<String, Vec<String>> =
                std::collections::BTreeMap::new();
            for (tag, ordered) in &self.block_tag_order {
                // Borrowed dedup keys: cloning each id into `seen`
                // allocated once for the set and again for the kept
                // member (and once for every duplicate dropped).
                let mut seen = HashSet::new();
                members.insert(
                    tag.clone(),
                    ordered
                        .iter()
                        .filter(|id| seen.insert(id.as_str()))
                        .cloned()
                        .collect(),
                );
            }
            for (tag, set) in &self.block_tags {
                members
                    .entry(tag.clone())
                    .or_insert_with(|| sorted(set.iter().cloned().collect()));
            }
            registry.block_tag_members = members;
            // The block-entity set (command block predicates) is
            // pruned to the bound ids like the flat property
            // view above: a stale entry would keep claiming a
            // block this table no longer holds has a block
            // entity.
            registry
                .block_entities
                .retain(|id| block_ids.binary_search(id).is_ok());
            registry.by_registry.insert(
                "minecraft:block".into(),
                horizon_client_core::registries::RegistryIds {
                    ids: block_ids,
                    tags: block_tags,
                },
            );
        } else {
            // This table no longer holds blocks: a block registry
            // bound by an earlier catalog bind is stale, not a
            // real-source registry like damage/entity types. The
            // flat `blocks` property view (command completion)
            // goes with it, as `block_tags` does: leaving it
            // would keep offering blocks this table unbound.
            registry.block_tags.clear();
            registry.blocks.clear();
            registry.block_tag_members.clear();
            registry.block_entities.clear();
            registry.by_registry.remove("minecraft:block");
        }
        if !self.instruments.is_empty() || !self.instrument_tag_order.is_empty() {
            registry.by_registry.insert(
                "minecraft:instrument".into(),
                horizon_client_core::registries::RegistryIds {
                    ids: sorted(
                        self.instruments
                            .keys()
                            .cloned()
                            .chain(self.instrument_tag_order.values().flatten().cloned())
                            .collect(),
                    ),
                    tags: sorted(self.instrument_tag_order.keys().cloned().collect()),
                },
            );
        } else {
            registry.by_registry.remove("minecraft:instrument");
        }
        if !self.songs.is_empty() {
            registry.by_registry.insert(
                "minecraft:jukebox_song".into(),
                horizon_client_core::registries::RegistryIds {
                    ids: sorted(self.songs.keys().cloned().collect()),
                    tags: Vec::new(),
                },
            );
        } else {
            registry.by_registry.remove("minecraft:jukebox_song");
        }
        // Entity-type ids are not derivable from tag membership (the
        // union of members is not the registry), but when ids were
        // bound from a real table their tag names are this table's.
        if !self.entity_type_tags.is_empty()
            && let Some(entities) = registry.by_registry.get_mut("minecraft:entity_type")
            && !entities.ids.is_empty()
        {
            entities.tags = sorted(self.entity_type_tags.keys().cloned().collect());
        }
        // Keep the flat `entity_types` view (selector `type=`
        // completion) in step with the preserved `by_registry`
        // ids, as `component_registry` does over a loaded export:
        // a stale flat list from a vanilla-only command export
        // must not hide the bound (content-mod) types, and
        // `summonable` stays the export's subset pruned to them.
        if let Some(entities) = registry.by_registry.get_mut("minecraft:entity_type") {
            entities.ids = sorted(std::mem::take(&mut entities.ids));
            registry.entity_types = entities.ids.clone();
            registry
                .summonable
                .retain(|id| registry.entity_types.binary_search(id).is_ok());
        }
        // The preserved damage registry gets the same flat-view
        // sync as entity types above: command argument
        // completion reads `damage_types`, and
        // `sync_damage_type_ids` would otherwise overwrite the
        // bound ids with a stale flat list (the hazard
        // `bind_component_damage_catalog` already guards).
        if let Some(damage) = registry.by_registry.get_mut("minecraft:damage_type") {
            damage.ids = sorted(std::mem::take(&mut damage.ids));
            registry.damage_types = damage.ids.clone();
        }
        // Enchantments follow the instrument/song rule above, not
        // an unconditional bind: a table holding none (the Route B
        // catalog, whose enchantments have no vendored source) must
        // not publish an authoritative-empty registry -- an empty
        // `by_registry` entry also blocks a later export fill
        // (`fill_from_exported` skips registries already present) --
        // and must not wipe one bound earlier from a real source.
        // A preserved registry gets the flat-view sync damage and
        // entity types get above.
        if !self.enchantments.list.is_empty() || !self.enchantments.tags.is_empty() {
            bind_enchantment_registry(&mut registry, &self.enchantments);
        } else {
            sync_preserved_enchantment_registry(&mut registry);
        }
        self.component_registry = Arc::new(registry);
    }
}

/// One projected item's default components as prototype JSON, in
/// the shapes `load_with` decodes them from: the inverse of its
/// `ItemInfo` projection, for every field that carries a component
/// unambiguously. A field whose value is also the absent-component
/// default (`use_effects` at its defaults, `item_model`) is bound
/// only when the item declares the component; `kinetic_weapon` is not bound at
/// all, because the projection keeps only its pose timing and
/// emitting that alone would invent a partial component.
fn catalog_prototype(
    info: &ItemInfo,
    mob_visibility: Option<(&str, &MobVisibility)>,
) -> serde_json::Map<String, Value> {
    let mut prototype = serde_json::Map::new();
    let mut put = |name: &str, value: Value| {
        prototype.insert(name.into(), value);
    };
    let declares = |name: &str| info.components.iter().any(|c| c == name);
    put("minecraft:max_stack_size", Value::from(info.max_stack));
    // `damage` is its own component: a prototype declaring it
    // without `max_damage` (or carrying nonzero damage) must not
    // lose it just because the item is not durable, and a
    // declared `max_damage` binds even at the loader's 0 default.
    if info.max_damage > 0 || declares("minecraft:max_damage") {
        put("minecraft:max_damage", Value::from(info.max_damage));
    }
    if info.max_damage > 0 || info.damage != 0 || declares("minecraft:damage") {
        put("minecraft:damage", Value::from(info.damage));
    }
    // `can_always_eat` is read from inside `food` at load, so it
    // alone proves the component existed (nutrition/saturation
    // at their loader defaults). A declared `food` whose value
    // the projection does not carry binds those same defaults
    // (`parse_food_component` reads `{}` as `(0, 0.0)`, not
    // absent), as declared `consumable` below does — otherwise
    // the registry lists it while the defaults miss every stack.
    if info.food.is_some() || info.can_always_eat || declares("minecraft:food") {
        let (nutrition, saturation) = info.food.unwrap_or((0, 0.0));
        put(
            "minecraft:food",
            serde_json::json!({
                "nutrition": nutrition,
                "saturation": saturation,
                "can_always_eat": info.can_always_eat,
            }),
        );
    }
    // The goat horn's Horizon prototype carries the ponder
    // instrument (`Items::instrument` defaults to it); bind it so
    // an ingredient predicate on `minecraft:instrument` matches
    // a plain horn instead of missing every stack.
    if &*info.id == "minecraft:goat_horn" {
        put(
            "minecraft:instrument",
            Value::from("minecraft:ponder_goat_horn"),
        );
    }
    // `Consumable.CODEC`/`DeathProtection.CODEC` fields are all
    // optional (the loader's defaults in `parse_consumable`:
    // 1.6s, eat, generic eat sound, particles, no effects), so a
    // declared component whose value the projection does not
    // carry binds those defaults, as declared
    // `attribute_modifiers`/`glider` below do — otherwise the
    // registry lists it while the defaults miss every stack.
    if let Some(consumable) = &info.consumable {
        put(
            "minecraft:consumable",
            serde_json::json!({
                "consume_seconds": consumable.seconds,
                "animation": consumable.animation.name(),
                "sound": consumable.sound,
                "has_consume_particles": consumable.particles,
                "on_consume_effects": consumable
                    .effects
                    .iter()
                    .filter_map(consume_effect_json)
                    .collect::<Vec<_>>(),
            }),
        );
    } else if declares("minecraft:consumable") {
        put(
            "minecraft:consumable",
            serde_json::json!({
                "consume_seconds": 1.6,
                "animation": "eat",
                "sound": "minecraft:entity.generic.eat",
                "has_consume_particles": true,
                "on_consume_effects": [],
            }),
        );
    }
    if let Some(effects) = &info.death_protection {
        put(
            "minecraft:death_protection",
            serde_json::json!({
                "death_effects": effects.iter().filter_map(consume_effect_json).collect::<Vec<_>>(),
            }),
        );
    } else if declares("minecraft:death_protection") {
        put(
            "minecraft:death_protection",
            serde_json::json!({ "death_effects": [] }),
        );
    }
    if let Some(remainder) = &info.use_remainder {
        put(
            "minecraft:use_remainder",
            serde_json::json!({ "id": remainder }),
        );
    }
    if let Some(cooldown) = &info.use_cooldown {
        let mut component = serde_json::json!({ "seconds": cooldown.seconds });
        if let Some(group) = &cooldown.group {
            component["cooldown_group"] = Value::from(&**group);
        }
        put("minecraft:use_cooldown", component);
    }
    if let Some(remainder) = &info.crafting_remainder {
        put(
            "minecraft:crafting_remainder",
            serde_json::json!({ "id": remainder }),
        );
    }
    if let Some(nutrition) = info.villager_food {
        put(
            "minecraft:villager_food",
            serde_json::json!({ "nutrition": nutrition }),
        );
    }
    // `can_destroy_blocks_in_creative: false` and a non-default
    // mining speed are likewise read from inside `tool` at load.
    if info.tool_damage_per_block.is_some()
        || !info.tool.is_empty()
        || !info.can_destroy_blocks_in_creative
        || info.tool_default_speed != 1.0
        || declares("minecraft:tool")
    {
        put(
            "minecraft:tool",
            serde_json::json!({
                "rules": info.tool.iter().map(|rule| {
                    let mut row = serde_json::json!({ "blocks": rule.blocks });
                    if let Some(speed) = rule.speed {
                        row["speed"] = Value::from(speed);
                    }
                    if let Some(correct) = rule.correct {
                        row["correct_for_drops"] = Value::from(correct);
                    }
                    row
                }).collect::<Vec<_>>(),
                "default_mining_speed": info.tool_default_speed,
                "damage_per_block": info.tool_damage_per_block.unwrap_or(1),
                "can_destroy_blocks_in_creative": info.can_destroy_blocks_in_creative,
            }),
        );
    }
    // A nonzero `disable_blocking_for_seconds` (axes) is read
    // from inside `weapon` at load; bind it with the loader's
    // `item_damage_per_attack` default when no wear is projected.
    if info.weapon_damage.is_some()
        || info.disable_blocking_seconds != 0.0
        || declares("minecraft:weapon")
    {
        put(
            "minecraft:weapon",
            serde_json::json!({
                "item_damage_per_attack": info.weapon_damage.unwrap_or(1),
                "disable_blocking_for_seconds": info.disable_blocking_seconds,
            }),
        );
    }
    if let Some(blocks) = &info.blocks_attacks {
        // `bypassed_by`/`block_sound`/`disabled_sound` are the
        // codec's optional fields: absent when unset, never
        // explicit null. A null here is a nested null the
        // prototype-to-compound conversion refuses, so binding
        // the catalog failed outright on the shield (whose
        // preset leaves all three unset) instead of binding
        // its prototype.
        let mut component = serde_json::json!({
            "block_delay_seconds": blocks.delay_seconds,
            "disable_cooldown_scale": blocks.disable_scale,
            "damage_reductions": blocks.reductions.iter().map(|reduction| {
                let mut row = serde_json::json!({
                    "horizontal_blocking_angle": reduction.horizontal_angle,
                    "base": reduction.base,
                    "factor": reduction.factor,
                });
                if let Some(types) = &reduction.types {
                    row["type"] = Value::from(types.clone());
                }
                row
            }).collect::<Vec<_>>(),
            "item_damage": {
                "threshold": blocks.item_damage.0,
                "base": blocks.item_damage.1,
                "factor": blocks.item_damage.2,
            },
        });
        if let Some(bypassed_by) = &blocks.bypassed_by {
            component["bypassed_by"] = Value::from(bypassed_by.clone());
        }
        if let Some(sound) = &blocks.block_sound {
            component["block_sound"] = Value::from(sound.as_str());
        }
        if let Some(sound) = &blocks.disabled_sound {
            component["disabled_sound"] = Value::from(sound.as_str());
        }
        put("minecraft:blocks_attacks", component);
    } else if declares("minecraft:blocks_attacks") {
        // `BlocksAttacks.CODEC` fields are all optional too: a
        // declared component with no projected value binds the
        // codec defaults `BlocksAttacks::parse` reads from `{}`
        // (no delay, full disable scale, block everything within
        // 90 degrees, item damage 1/0/1), not absence.
        put(
            "minecraft:blocks_attacks",
            serde_json::json!({
                "block_delay_seconds": 0.0,
                "disable_cooldown_scale": 1.0,
                "damage_reductions": [{
                    "horizontal_blocking_angle": 90.0,
                    "base": 0.0,
                    "factor": 1.0,
                }],
                "item_damage": {
                    "threshold": 1.0,
                    "base": 0.0,
                    "factor": 1.0,
                },
            }),
        );
    }
    // An empty modifier list is still the component (a prototype
    // declaring it with no rows): bind it when declared, as
    // `tool`/`weapon`/`equippable` above, or a presence/concrete
    // predicate against it misses every stack while the registry
    // (which unions declared components) still lists it.
    if !info.modifiers.is_empty() || declares("minecraft:attribute_modifiers") {
        put(
            "minecraft:attribute_modifiers",
            Value::Array(
                info.modifiers
                    .iter()
                    .map(|row| {
                        serde_json::json!({
                            "type": row.attribute,
                            "id": row.id,
                            "amount": row.amount,
                            "operation": row.operation,
                            "slot": row.slot,
                        })
                    })
                    .collect(),
            ),
        );
    }
    // The equippable fields are read from inside `equippable`
    // at load, so any of them (or the mob-visibility prototype's
    // slot, e.g. a mob head's `head`) proves the component even
    // when the projection carries no `equip_slot` of its own.
    let equip_slot = info
        .equip_slot
        .as_deref()
        .or_else(|| mob_visibility.map(|(slot, _)| slot));
    if equip_slot.is_some()
        || !info.swappable
        || !info.equip_dispensable
        || !info.equip_damage_on_hurt
        || info.equip_asset.is_some()
        || info.equip_camera_overlay.is_some()
        || info.equip_sound.is_some()
        || info.equip_allowed.is_some()
        || declares("minecraft:equippable")
    {
        let mut equippable = serde_json::json!({
            "swappable": info.swappable,
            "dispensable": info.equip_dispensable,
            "damage_on_hurt": info.equip_damage_on_hurt,
        });
        if let Some(slot) = equip_slot {
            equippable["slot"] = Value::from(slot);
        }
        if let Some(asset) = &info.equip_asset {
            equippable["asset_id"] = Value::from(asset.as_str());
        }
        if let Some(overlay) = &info.equip_camera_overlay {
            equippable["camera_overlay"] = Value::from(overlay.as_str());
        }
        if let Some(sound) = &info.equip_sound {
            equippable["equip_sound"] = Value::from(sound.as_str());
        }
        if let Some(allowed) = &info.equip_allowed {
            let mut allowed: Vec<_> = allowed.iter().cloned().collect();
            allowed.sort();
            equippable["allowed_entities"] = Value::from(allowed);
        }
        put("minecraft:equippable", equippable);
    }
    if let Some((_, visibility)) = mob_visibility {
        let mut targeting: Vec<_> = visibility.targeting.iter().cloned().collect();
        targeting.sort();
        put(
            "minecraft:mob_visibility",
            serde_json::json!({
                "targeting_entity_types": targeting,
                "visibility": visibility.visibility,
            }),
        );
    }
    // Same declared-but-unprojected rule for the unit/empty
    // components: presence is the whole value, so a declared
    // component binds even when its bool projection is unset.
    // `unbreakable`/`waxed`/`intangible_projectile` have no bool
    // projection at all, so declaration alone must bind them or
    // the registry lists them while a concrete `{}` predicate
    // misses every stack.
    if info.glider || declares("minecraft:glider") {
        put("minecraft:glider", serde_json::json!({}));
    }
    for unit in [
        "minecraft:unbreakable",
        "minecraft:waxed",
        "minecraft:intangible_projectile",
    ] {
        if declares(unit) {
            put(unit, serde_json::json!({}));
        }
    }
    if info.bundle || declares("minecraft:bundle_contents") {
        put(
            "minecraft:bundle_contents",
            serde_json::json!({ "items": [] }),
        );
    }
    if let Some(dye) = &info.dye {
        put("minecraft:dye", Value::from(dye.as_str()));
    }
    if let Some(color) = &info.cushion_color {
        put("minecraft:cushion/color", Value::from(color.as_str()));
    }
    if let Some(transformer) = &info.block_transformer {
        put(
            "minecraft:block_transformer",
            Value::from(transformer.as_str()),
        );
    }
    if let Some(song) = &info.jukebox_song {
        // `jukebox_playable` is the `{song: <id>}` record in the
        // component report/codec, not a bare song id (the loader
        // in `items.rs` accepts both only because this projection
        // used to emit the string): a bare string here makes the
        // bound prototype fail the component codec and miss every
        // concrete `{song: ...}` ingredient predicate.
        put(
            "minecraft:jukebox_playable",
            serde_json::json!({ "song": song }),
        );
    }
    if let Some(style) = &info.tooltip_style {
        put("minecraft:tooltip_style", Value::from(style.as_str()));
    }
    if let Some((burn_time, speed)) = &info.fuel {
        put(
            "minecraft:cooking_fuel",
            serde_json::json!({
                "burn_time": burn_time,
                "speed_multiplier": speed,
            }),
        );
    }
    if let Some((uses, speed)) = &info.brewing_fuel {
        put(
            "minecraft:brewing_fuel",
            serde_json::json!({
                "uses": uses,
                "speed_multiplier": speed,
            }),
        );
    }
    if let Some(layers) = &info.compostable {
        put(
            "minecraft:compostable",
            serde_json::json!({ "layers": layers }),
        );
    }
    // The `use_effects` fields are read from inside the component
    // at load, so a non-default one proves it existed even when
    // the projection does not declare it, as `can_always_eat` and
    // `can_destroy_blocks_in_creative` do above; at the defaults
    // only a declaration distinguishes it from absent.
    if declares("minecraft:use_effects")
        || info.use_speed != 0.2
        || info.can_sprint
        || !info.interact_vibrations
    {
        put(
            "minecraft:use_effects",
            serde_json::json!({
                "speed_multiplier": info.use_speed,
                "can_sprint": info.can_sprint,
                "interact_vibrations": info.interact_vibrations,
            }),
        );
    }
    // The loader defaults `model` to the item id when the
    // component is absent, so a model differing from the id
    // proves `item_model` existed even undeclared (the orphan
    // rule `use_effects`/`food` follow above), and a declared
    // component with the empty `Default` model binds that same
    // id default instead of dropping out of the defaults while
    // the registry (which unions declared components) lists it.
    if declares("minecraft:item_model")
        || (!info.model.is_empty() && info.model.as_str() != &*info.id)
    {
        let model = if info.model.is_empty() {
            &*info.id
        } else {
            info.model.as_str()
        };
        put("minecraft:item_model", Value::from(model));
    }
    prototype
}

/// A consume/death effect in the JSON shape `parse_consume_effect`
/// decodes: the inverse of that projection, so a bound prototype
/// re-decodes to the effect the table holds. `None` for a native
/// effect whose tag has no JSON form: it stays out of the
/// prototype rather than riding as a nested null, which the
/// prototype-to-compound conversion refuses and would fail the
/// whole catalog bind.
fn consume_effect_json(effect: &ConsumeEffect) -> Option<Value> {
    Some(match effect {
        ConsumeEffect::ApplyEffects {
            effects,
            probability,
        } => serde_json::json!({
            "type": "minecraft:apply_effects",
            "effects": effects.iter().map(|spec| serde_json::json!({
                "id": spec.id,
                "duration": spec.duration,
                "amplifier": spec.amplifier,
                "ambient": spec.ambient,
                "show_particles": spec.show_particles,
                "show_icon": spec.show_icon,
            })).collect::<Vec<_>>(),
            "probability": probability,
        }),
        ConsumeEffect::ClearAllEffects => {
            serde_json::json!({ "type": "minecraft:clear_all_effects" })
        }
        ConsumeEffect::RemoveEffects(targets) => serde_json::json!({
            "type": "minecraft:remove_effects",
            "effects": targets,
        }),
        ConsumeEffect::TeleportRandomly(teleport) => serde_json::json!({
            "type": "minecraft:teleport_randomly",
            "diameter": teleport.diameter,
            "directional_particles": teleport.directional_particles,
        }),
        ConsumeEffect::PlaySound(sound) => serde_json::json!({
            "type": "minecraft:play_sound",
            "sound": sound,
        }),
        ConsumeEffect::Native { data, .. } => {
            return horizon_core::json_nbt::tag_to_json(data).ok();
        }
    })
}

/// Bind the enchantment ids and this load's merged tag names into
/// `registry` (shared by the export-loaded and catalog-bound paths):
/// `set_enchantment_ids` keeps any export tag names, so the loaded
/// enchantments' tags replace them — otherwise a holder-set `#tag`
/// check accepts vanilla tags this load does not define and refuses
/// the pack/mod tags it does.
fn bind_enchantment_registry(
    registry: &mut horizon_client_core::registries::Registries,
    enchantments: &crate::enchant::Enchantments,
) {
    registry.set_enchantment_ids(
        enchantments
            .list
            .iter()
            .map(|entry| entry.id.to_string())
            .collect(),
    );
    let tags = registry
        .by_registry
        .entry("minecraft:enchantment".into())
        .or_default();
    tags.tags = sorted_unique(enchantments.tags.keys().cloned().collect());
}

/// Flat-view sync for an enchantment registry preserved from an
/// earlier real source (the one copy both the catalog-bound and
/// export-loaded paths use when this load holds no enchantments of
/// its own to bind): sort/dedup the preserved ids and tags and keep
/// the flat `enchantments` view command completion reads in step.
fn sync_preserved_enchantment_registry(
    registry: &mut horizon_client_core::registries::Registries,
) {
    if let Some(bound) = registry.by_registry.get_mut("minecraft:enchantment") {
        bound.ids = sorted_unique(std::mem::take(&mut bound.ids));
        bound.tags = sorted_unique(std::mem::take(&mut bound.tags));
        registry.enchantments = bound.ids.clone();
    }
}

/// Standalone catalogs have no world-owned snapshot; load their complete pack registry.
pub(super) fn load_component_damage_registry(
    root: &Path,
    overlay: &PackOverlay,
    items: &mut Items,
) -> Result<()> {
    if root.join("damage-catalog.json").exists() {
        let catalog = horizon_world::damage_source::Catalog::load(root, overlay)?;
        items.bind_component_damage_catalog(&catalog);
    }
    Ok(())
}

/// Preserve the exact loaded prototype, including native default-component changes.
pub(super) fn component_defaults(
    defaults: &ItemDefaults,
) -> Result<Arc<HashMap<String, horizon_core::nbt::Compound>>> {
    // Borrow the snapshot entries: the conversion only reads each
    // prototype, so cloning every `Value` first deep-copied the
    // whole catalog on the production bind path for nothing.
    prototypes_to_compounds(defaults.entries().iter())
}

/// The one prototype-JSON -> compound conversion, shared by the
/// export-loaded defaults and the catalog-bound projection.
fn prototypes_to_compounds<'a>(
    prototypes: impl IntoIterator<Item = (&'a String, &'a Value)>,
) -> Result<Arc<HashMap<String, horizon_core::nbt::Compound>>> {
    prototypes
        .into_iter()
        .map(|(id, value)| {
            let object = value
                .as_object()
                .ok_or_else(|| format!("{id}: component prototype is not an object"))?;
            Ok((id.clone(), horizon_core::json_nbt::json_to_compound(object)?))
        })
        .collect::<Result<_>>()
        .map(Arc::new)
}

/// Block.getItem from loaded block facts: the default state's item wins
/// for each block (a plain collect over every state would let whichever
/// state happens to be last decide); a block the registry has no default
/// for keeps its first state's item, so coverage matches the facts.
pub(super) fn block_items_from_facts(
    facts: &BlockFacts,
    registry: &BlockRegistry,
) -> HashMap<String, String> {
    let mut map: HashMap<String, String> = HashMap::new();
    for (i, state) in facts.states.iter().enumerate() {
        if registry.default_state(&state.name) == Some(BlockStateId(i as u32)) {
            map.insert(state.name.to_string(), state.item.to_string());
        } else {
            map.entry(state.name.to_string())
                .or_insert_with(|| state.item.to_string());
        }
    }
    map
}

/// Catalogs also need Block.getItem for block-tag ingredients, without full block facts.
pub(super) fn block_items(root: &Path) -> Result<HashMap<String, String>> {
    #[derive(serde::Deserialize)]
    struct Registry {
        defaults: HashMap<String, usize>,
    }
    #[derive(serde::Deserialize)]
    struct Gameplay {
        states: Vec<State>,
    }
    #[derive(serde::Deserialize)]
    struct State {
        item: Option<String>,
    }
    let open = |name: &str| match fs::File::open(root.join(name)) {
        Ok(file) => Ok(Some(file)),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    };
    // Both absent is a root with no block export; exactly one present is a
    // partial export, and silently returning an empty Block.getItem map
    // would make every block-tag ingredient resolve to nothing.
    let (registry, gameplay) = match (open("facts.json")?, open("gameplay-facts.json")?) {
        (None, None) => return Ok(HashMap::new()),
        (Some(registry), Some(gameplay)) => (registry, gameplay),
        (Some(_), None) => {
            return Err("facts.json present but gameplay-facts.json is missing".into())
        }
        (None, Some(_)) => {
            return Err("gameplay-facts.json present but facts.json is missing".into())
        }
    };
    let registry: Registry = serde_json::from_reader(std::io::BufReader::new(registry))?;
    let gameplay: Gameplay = serde_json::from_reader(std::io::BufReader::new(gameplay))?;
    registry
        .defaults
        .into_iter()
        .map(|(block, state)| {
            let item = gameplay
                .states
                .get(state)
                .ok_or("block default state is missing gameplay facts")?
                .item
                .as_deref()
                .unwrap_or("minecraft:air");
            Ok((block, item.to_owned()))
        })
        .collect()
}

/// Registry metadata used by ingredient component codecs at the load boundary.
pub(super) fn component_registry(
    root: &Path,
    enchantments: &crate::enchant::Enchantments,
    entity_tags: &HashMap<String, HashSet<String>>,
) -> Result<Arc<horizon_client_core::registries::Registries>> {
    let mut registry = horizon_client_core::registries::Registries::default();
    let path = root.join("command-registries.json");
    if path.exists() {
        registry.fill_from_export(&serde_json::from_slice(&fs::read(path)?)?);
    }
    let path = root.join("registries.json");
    if path.exists() {
        let json: Value = serde_json::from_slice(&fs::read(path)?)?;
        if let Some(entries) = json["minecraft:data_component_type"]["entries"].as_object() {
            let ids = sorted_unique(entries.keys().cloned().collect());
            let components = registry
                .by_registry
                .entry("minecraft:data_component_type".into())
                .or_default();
            // `persistent_components` is the export's flat subset view of
            // this same registry: a component the prepared registry does
            // not define must not stay accepted through it. (Mod
            // components are not added: the prepared entries do not say
            // which of them are persistent rather than transient.)
            registry
                .persistent_components
                .retain(|id| ids.binary_search(id).is_ok());
            components.ids = ids;
            // The prepared registry is authoritative for this registry, as
            // with entity types and damage types below: the command
            // export's tag names are vanilla-only and may name tags the
            // prepared (pack/mod) registry does not define, so they must
            // not survive alongside the bound ids.
            components.tags.clear();
        }
    }
    // The loaded enchantments carry this load's merged pack/mod tags;
    // bind those instead of the export's, as with entity tags below.
    // A load holding none has no merged view to bind: wiping the
    // export's ids/tags to authoritative-empty would refuse every
    // enchantment holder set and block a later export fill, the
    // same hazard `bind_catalog_component_registry` guards. Keep
    // the export's, flat view synced, as entity ids fall back below.
    if !enchantments.list.is_empty() || !enchantments.tags.is_empty() {
        bind_enchantment_registry(&mut registry, enchantments);
    } else {
        sync_preserved_enchantment_registry(&mut registry);
    }
    // The prepared entity table includes content-mod types, unlike a vanilla-only
    // command export. Re-read it for each catalog/load, including pack reload.
    let path = root.join("entity-types.json");
    let entity_ids = match fs::read(&path) {
        Ok(bytes) => {
            let rows: serde_json::Map<String, Value> = serde_json::from_slice(&bytes)?;
            Some(
                rows.keys()
                    .map(|name| {
                        horizon_core::identifier::Identifier::parse(name).map(|id| id.to_string())
                    })
                    .collect::<std::result::Result<Vec<_>, _>>()?,
            )
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
        Err(error) => return Err(error.into()),
    };
    let entity_ids = entity_ids.unwrap_or_else(|| registry.ids("minecraft:entity_type").to_vec());
    // No ids from either source and no merged tags: leave the
    // registry absent, not authoritative-empty (an empty entry
    // blocks a later export fill and refuses every holder set).
    if !entity_ids.is_empty() || !entity_tags.is_empty() {
        let entities = registry
            .by_registry
            .entry("minecraft:entity_type".into())
            .or_default();
        entities.ids = sorted_unique(entity_ids);
        // These are the current merged pack tags, not the export's stale tag names.
        entities.tags = sorted_unique(entity_tags.keys().cloned().collect());
    } else {
        registry.by_registry.remove("minecraft:entity_type");
    }
    // Keep the flat `entity_types` view (selector `type=` completion) in
    // step with `by_registry`, as `bind_component_damage_catalog` does for
    // `damage_types`: the command export is vanilla-only, so leaving the
    // flat list stale would hide the content-mod types the prepared table
    // just bound above. (`summonable` stays the export's subset — not
    // every entity type can be summoned — but pruned to the bound ids,
    // so a type this load does not define is not offered for `/summon`.)
    registry.entity_types = registry
        .by_registry
        .get("minecraft:entity_type")
        .map(|entities| entities.ids.clone())
        .unwrap_or_default();
    registry
        .summonable
        .retain(|id| registry.entity_types.binary_search(id).is_ok());
    // The command export is vanilla-only. World recipe loads bind their active
    // frozen catalog; standalone catalogs load the full pack/mod catalog above.
    registry.damage_types.clear();
    // Absent, not authoritative-empty: `damage_type_in_tag` reads
    // either as unavailable, but an empty entry would block a
    // later export fill / catalog bind from populating it.
    registry.by_registry.remove("minecraft:damage_type");
    Ok(Arc::new(registry))
}

#[cfg(test)]
mod tests {
    use super::block_items;
    use std::collections::{HashMap, HashSet};
    use std::sync::Arc;

    #[test]
    fn sorted_unique_sorts_and_dedups_every_input_shape() {
        let ids = |rows: &[&str]| {
            super::sorted_unique(rows.iter().map(|id| id.to_string()).collect())
        };
        // Unsorted with duplicates, already sorted with duplicates
        // (the preserved-registry rebind shape), reverse-sorted,
        // and the degenerate shapes all land on the same
        // sorted, duplicate-free list.
        assert_eq!(
            ids(&["minecraft:pig", "example:mod_mob", "minecraft:pig"]),
            ["example:mod_mob", "minecraft:pig"]
        );
        assert_eq!(
            ids(&["example:mod_mob", "minecraft:pig", "minecraft:pig"]),
            ["example:mod_mob", "minecraft:pig"]
        );
        assert_eq!(
            ids(&["minecraft:pig", "minecraft:cow", "example:mod_mob"]),
            ["example:mod_mob", "minecraft:cow", "minecraft:pig"]
        );
        assert_eq!(ids(&[]), Vec::<String>::new());
        assert_eq!(ids(&["minecraft:pig"]), ["minecraft:pig"]);
        assert_eq!(
            ids(&["minecraft:pig", "minecraft:pig", "minecraft:pig"]),
            ["minecraft:pig"]
        );
    }

    #[test]
    fn bind_block_items_keeps_first_known_item_per_block() {
        let mut items = super::Items::empty();
        items.items = Arc::new(HashMap::from([
            (Arc::from("minecraft:stone"), Default::default()),
            (Arc::from("minecraft:dirt"), Default::default()),
        ]));
        items.bind_block_items([
            ("minecraft:stone".into(), "minecraft:stone".into()),
            // First pair for a block wins; unknown items are dropped.
            ("minecraft:stone".into(), "minecraft:dirt".into()),
            ("minecraft:grass_block".into(), "minecraft:dirt".into()),
            ("minecraft:water".into(), "minecraft:air".into()),
        ]);
        assert_eq!(items.block_items.len(), 2);
        assert_eq!(items.block_items["minecraft:stone"], "minecraft:stone");
        assert_eq!(items.block_items["minecraft:grass_block"], "minecraft:dirt");
        assert!(!items.block_items.contains_key("minecraft:water"));
    }

    #[test]
    fn catalog_bind_populates_defaults_and_registry_from_table() {
        let mut items = super::Items::empty();
        let mut bread = super::ItemInfo::default();
        bread.id = Arc::from("minecraft:bread");
        bread.max_stack = 64;
        bread.food = Some((5, 6.0));
        bread.villager_food = Some(4);
        bread.components = vec![
            "minecraft:max_stack_size".into(),
            "minecraft:food".into(),
            "minecraft:villager_food".into(),
        ];
        let mut sword = super::ItemInfo::default();
        sword.id = Arc::from("minecraft:iron_sword");
        sword.max_stack = 1;
        sword.max_damage = 250;
        sword.components = vec![
            "minecraft:max_stack_size".into(),
            "minecraft:max_damage".into(),
        ];
        items.items = Arc::new(HashMap::from([
            (Arc::from("minecraft:bread"), bread),
            (Arc::from("minecraft:iron_sword"), sword),
        ]));
        items.item_tag_order = HashMap::from([(
            "minecraft:villager_picks_up".into(),
            vec!["minecraft:bread".into()],
        )]);
        items.bind_catalog_component_defaults().unwrap();
        items.bind_catalog_component_registry();

        // Prototypes carry only the projected components, in the
        // shapes `load_with` reads back.
        let bread = horizon_core::json_nbt::tag_to_json(&horizon_core::nbt::Tag::Compound(
            items.component_defaults["minecraft:bread"].clone(),
        ))
        .unwrap();
        assert_eq!(bread["minecraft:max_stack_size"], 64);
        assert_eq!(bread["minecraft:food"]["nutrition"], 5);
        assert_eq!(bread["minecraft:villager_food"]["nutrition"], 4);
        assert!(bread.get("minecraft:max_damage").is_none());
        let sword = horizon_core::json_nbt::tag_to_json(&horizon_core::nbt::Tag::Compound(
            items.component_defaults["minecraft:iron_sword"].clone(),
        ))
        .unwrap();
        assert_eq!(sword["minecraft:max_stack_size"], 1);
        assert_eq!(sword["minecraft:max_damage"], 250);
        assert_eq!(sword["minecraft:damage"], 0);

        // Registry: sorted item ids/tags and the component union;
        // registries the table does not hold stay absent.
        let registry = &items.component_registry;
        assert_eq!(
            registry.items,
            ["minecraft:bread", "minecraft:iron_sword"]
        );
        assert_eq!(registry.item_tags, ["minecraft:villager_picks_up"]);
        assert_eq!(
            registry.by_registry["minecraft:item"].tags,
            registry.item_tags
        );
        assert_eq!(
            registry.by_registry["minecraft:data_component_type"].ids,
            [
                "minecraft:damage",
                "minecraft:food",
                "minecraft:max_damage",
                "minecraft:max_stack_size",
                "minecraft:villager_food",
            ]
        );
        assert!(registry.persistent_components.is_empty());
        assert!(!registry.by_registry.contains_key("minecraft:entity_type"));
        assert!(!registry.by_registry.contains_key("minecraft:damage_type"));
        // No enchantments held: absent, not authoritative-empty.
        assert!(!registry.by_registry.contains_key("minecraft:enchantment"));
    }

    #[test]
    fn catalog_bind_carries_every_projected_component_and_preserves_registries() {
        let mut items = super::Items::empty();
        let mut info = super::ItemInfo::default();
        info.id = Arc::from("minecraft:apple");
        info.consumable = Some(horizon_world::consumable::Consumable {
            seconds: 1.6,
            animation: horizon_core::use_animation::UseAnimation::Eat,
            sound: "minecraft:entity.generic.eat".into(),
            particles: true,
            effects: vec![super::ConsumeEffect::ClearAllEffects],
        });
        info.tool_damage_per_block = Some(1);
        info.weapon_damage = Some(1);
        info.equip_slot = Some("head".into());
        info.glider = true;
        info.bundle = true;
        info.custom_components = std::collections::BTreeMap::from([(
            "example:glow".into(),
            horizon_core::nbt::Tag::Int(3),
        )]);
        // Declared but not bound (partial projection): presence
        // must survive the defaults bind below.
        info.components = vec!["minecraft:kinetic_weapon".into()];
        items.items = Arc::new(HashMap::from([(Arc::from("minecraft:apple"), info)]));
        items.bind_block_items([("minecraft:apple_block".into(), "minecraft:apple".into())]);
        items.insert_goat_horn_instruments();
        // A registry bound from a real source before the catalog
        // rebind must survive it.
        Arc::make_mut(&mut items.component_registry)
            .by_registry
            .insert(
                "minecraft:damage_type".into(),
                horizon_client_core::registries::RegistryIds {
                    ids: vec!["minecraft:lava".into()],
                    tags: vec!["minecraft:is_fire".into()],
                },
            );
        items.bind_catalog_component_defaults().unwrap();
        items.bind_catalog_component_registry();

        let prototype = &items.component_defaults["minecraft:apple"];
        for component in [
            "minecraft:consumable",
            "minecraft:tool",
            "minecraft:weapon",
            "minecraft:equippable",
            "minecraft:glider",
            "minecraft:bundle_contents",
            "example:glow",
        ] {
            assert!(
                prototype.contains_key(&horizon_core::nbt::JavaString::from(component)),
                "{component} missing from bound prototype"
            );
        }
        // Presence (`carries_component`) reads `ItemInfo.components`,
        // so every bound prototype key is unioned into it, while the
        // declared-but-unbound kinetic weapon stays declared.
        let declared = &items.items["minecraft:apple"].components;
        for component in [
            "minecraft:bundle_contents",
            "minecraft:equippable",
            "example:glow",
            "minecraft:kinetic_weapon",
        ] {
            assert!(
                declared.iter().any(|c| c == component),
                "{component} missing from declared components {declared:?}"
            );
        }
        let registry = &items.component_registry;
        assert_eq!(
            registry.by_registry["minecraft:damage_type"].ids,
            ["minecraft:lava"]
        );
        assert_eq!(
            registry.by_registry["minecraft:block"].ids,
            ["minecraft:apple_block"]
        );
        assert_eq!(registry.by_registry["minecraft:instrument"].ids.len(), 8);
        let components = &registry.by_registry["minecraft:data_component_type"].ids;
        for component in ["minecraft:consumable", "minecraft:tool", "example:glow"] {
            assert!(
                components.binary_search(&component.to_owned()).is_ok(),
                "{component} missing from bound component registry"
            );
        }
    }

    #[test]
    fn damage_type_in_tag_reads_bound_registry_and_membership() {
        // The shape `bind_component_damage_catalog` leaves behind: sorted
        // registry ids/tag names plus membership in `enchantments`.
        let mut items = super::Items::empty();
        Arc::make_mut(&mut items.component_registry).by_registry.insert(
            "minecraft:damage_type".into(),
            horizon_client_core::registries::RegistryIds {
                ids: vec!["minecraft:in_fire".into(), "minecraft:lava".into()],
                tags: vec!["minecraft:bypasses_armor".into(), "minecraft:is_fire".into()],
            },
        );
        Arc::make_mut(&mut items.enchantments).damage_tags = HashMap::from([
            ("minecraft:is_fire".into(), HashSet::from(["minecraft:in_fire".into()])),
            ("minecraft:bypasses_armor".into(), HashSet::new()),
        ]);
        assert_eq!(items.damage_type_in_tag("minecraft:in_fire", "minecraft:is_fire"), Some(true));
        assert_eq!(items.damage_type_in_tag("minecraft:lava", "minecraft:is_fire"), Some(false));
        assert_eq!(items.damage_type_in_tag("minecraft:fall", "minecraft:is_fire"), None);
        // No registry bound at all: unavailable, not `Some(false)`.
        assert_eq!(
            super::Items::empty().damage_type_in_tag("minecraft:in_fire", "minecraft:is_fire"),
            None
        );
    }

    #[test]
    fn bind_component_damage_catalog_syncs_flat_damage_types() {
        let catalog = horizon_world::damage_source::Catalog::from_json(
            &serde_json::json!({
                "data_version": horizon_world::DATA_VERSION,
                "types": [{
                    "id": "minecraft:lava",
                    "exhaustion": "00000000",
                    "scaling": "always",
                    "effects": "burning",
                    "death_message_type": "default",
                    "message_id": "lava"
                }]
            }),
            &serde_json::json!({}),
        )
        .unwrap();
        let mut items = super::Items::empty();
        // A stale flat list from a command export must not survive the bind:
        // argument completion reads it and `sync_damage_type_ids` would
        // overwrite the bound registry ids with it.
        Arc::make_mut(&mut items.component_registry).damage_types =
            vec!["minecraft:stale".into()];
        items.bind_component_damage_catalog(&catalog);
        assert_eq!(items.component_registry.damage_types, ["minecraft:lava"]);
        assert_eq!(
            items.component_registry.by_registry["minecraft:damage_type"].ids,
            ["minecraft:lava"]
        );
        assert_eq!(items.damage_type_in_tag("minecraft:lava", "minecraft:is_fire"), Some(false));
    }

    #[test]
    fn block_items_rejects_partial_block_export() {
        let root = std::env::temp_dir().join(format!(
            "velors-ingredient-defaults-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        // Neither file: a root with no block export stays empty, not an error.
        assert!(block_items(&root).unwrap().is_empty());
        std::fs::write(root.join("facts.json"), "{}").unwrap();
        let err = block_items(&root).unwrap_err().to_string();
        assert!(err.contains("gameplay-facts.json is missing"), "{err}");
        std::fs::remove_file(root.join("facts.json")).unwrap();
        std::fs::write(root.join("gameplay-facts.json"), "{}").unwrap();
        let err = block_items(&root).unwrap_err().to_string();
        assert!(err.contains("facts.json is missing"), "{err}");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn component_registry_syncs_flat_entity_types() {
        let root = std::env::temp_dir().join(format!(
            "velors-ingredient-defaults-entities-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        // Vanilla-only command export: its flat list must not survive the
        // prepared table (which includes content-mod types) being bound.
        std::fs::write(
            root.join("command-registries.json"),
            r#"{"entity_types":["minecraft:pig"],"summonable":["minecraft:pig","minecraft:stale"]}"#,
        )
        .unwrap();
        std::fs::write(
            root.join("entity-types.json"),
            r#"{"minecraft:pig":{},"example:mod_mob":{}}"#,
        )
        .unwrap();
        let registry = super::component_registry(
            &root,
            &crate::enchant::Enchantments::default(),
            &HashMap::new(),
        )
        .unwrap();
        assert_eq!(
            registry.entity_types,
            ["example:mod_mob", "minecraft:pig"]
        );
        assert_eq!(
            registry.by_registry["minecraft:entity_type"].ids,
            registry.entity_types
        );
        // The export's summonable subset is pruned to the bound ids.
        assert_eq!(registry.summonable, ["minecraft:pig"]);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn component_registry_clears_stale_data_component_tags() {
        let root = std::env::temp_dir().join(format!(
            "velors-ingredient-defaults-components-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        // Vanilla-only command export tags must not survive the prepared
        // registry's authoritative component ids being bound.
        std::fs::write(
            root.join("command-registries.json"),
            r#"{"persistent_components":["minecraft:damage","minecraft:stale"],"by_registry":{"minecraft:data_component_type":{"ids":["minecraft:stale"],"tags":["minecraft:stale_tag"]},"minecraft:enchantment":{"ids":[],"tags":["minecraft:stale_tag"]}}}"#,
        )
        .unwrap();
        std::fs::write(
            root.join("registries.json"),
            r#"{"minecraft:data_component_type":{"entries":{"minecraft:damage":{},"example:mod_component":{}}}}"#,
        )
        .unwrap();
        // This load's merged enchantment tags replace the export's stale
        // tag names, as the prepared component ids replace its ids.
        let mut enchantments = crate::enchant::Enchantments::default();
        enchantments.tags = HashMap::from([("example:mod_tag".into(), Vec::new())]);
        let registry = super::component_registry(&root, &enchantments, &HashMap::new()).unwrap();
        let components = &registry.by_registry["minecraft:data_component_type"];
        assert_eq!(components.ids, ["example:mod_component", "minecraft:damage"]);
        assert!(components.tags.is_empty(), "{:?}", components.tags);
        assert_eq!(registry.persistent_components, ["minecraft:damage"]);
        assert_eq!(
            registry.by_registry["minecraft:enchantment"].tags,
            ["example:mod_tag"]
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn component_registry_empty_load_keeps_export_and_leaves_damage_absent() {
        let root = std::env::temp_dir().join(format!(
            "velors-ingredient-defaults-empty-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(
            root.join("command-registries.json"),
            r#"{"enchantments":["minecraft:sharpness"],"damage_types":["minecraft:lava"],"by_registry":{"minecraft:enchantment":{"ids":["minecraft:sharpness"],"tags":["minecraft:exclusive_set/damage"]},"minecraft:damage_type":{"ids":["minecraft:lava"],"tags":["minecraft:is_fire"]}}}"#,
        )
        .unwrap();
        // No enchantment/entity source in this load: the export's
        // enchantments survive (not wiped to authoritative-empty),
        // the vanilla-only damage export is unbound (absent, so a
        // later catalog bind can populate it), and no empty entity
        // registry is invented.
        let registry = super::component_registry(
            &root,
            &crate::enchant::Enchantments::default(),
            &HashMap::new(),
        )
        .unwrap();
        assert_eq!(registry.enchantments, ["minecraft:sharpness"]);
        assert_eq!(
            registry.by_registry["minecraft:enchantment"].tags,
            ["minecraft:exclusive_set/damage"]
        );
        assert!(registry.damage_types.is_empty());
        assert!(!registry.by_registry.contains_key("minecraft:damage_type"));
        assert!(!registry.by_registry.contains_key("minecraft:entity_type"));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn catalog_rebind_clears_stale_table_registries_but_keeps_damage() {
        let mut items = super::Items::empty();
        {
            let registry = Arc::make_mut(&mut items.component_registry);
            for name in [
                "minecraft:block",
                "minecraft:instrument",
                "minecraft:jukebox_song",
                "minecraft:damage_type",
                "minecraft:enchantment",
            ] {
                registry.by_registry.insert(
                    name.into(),
                    horizon_client_core::registries::RegistryIds {
                        ids: vec!["minecraft:stale".into()],
                        tags: vec!["minecraft:stale_tag".into()],
                    },
                );
            }
            registry.block_tags = vec!["minecraft:stale_tag".into()];
            registry.blocks = std::collections::BTreeMap::from([
                (
                    "minecraft:oak_log".into(),
                    vec![("axis".into(), vec!["y".into()])],
                ),
                (
                    "minecraft:stale".into(),
                    vec![("facing".into(), vec!["north".into()])],
                ),
            ]);
            registry.block_tag_members = std::collections::BTreeMap::from([(
                "minecraft:stale_tag".into(),
                vec!["minecraft:stale".into()],
            )]);
            registry.block_entities = std::collections::BTreeSet::from([
                "minecraft:oak_log".into(),
                "minecraft:stale".into(),
            ]);
            // A stale flat damage list beside the bound damage
            // registry: the rebind syncs it to the bound ids.
            registry.damage_types = vec!["minecraft:flat_stale".into()];
        }
        // Ordered block tags alone still hold a block registry.
        items.block_tag_order = HashMap::from([(
            "minecraft:logs".into(),
            vec![
                "minecraft:oak_log".into(),
                "minecraft:spruce_log".into(),
                "minecraft:oak_log".into(),
            ],
        )]);
        items.bind_catalog_component_registry();
        assert_eq!(
            items.component_registry.by_registry["minecraft:block"].ids,
            ["minecraft:oak_log", "minecraft:spruce_log"]
        );
        // `#tag` membership is this table's, in TagLoader order
        // with a repeated member kept only at its first position;
        // the stale export membership and property rows are gone,
        // the bound block's property row survives.
        assert_eq!(
            items.component_registry.block_tag_members["minecraft:logs"],
            ["minecraft:oak_log", "minecraft:spruce_log"]
        );
        assert!(!items
            .component_registry
            .block_tag_members
            .contains_key("minecraft:stale_tag"));
        assert!(items.component_registry.blocks.contains_key("minecraft:oak_log"));
        assert!(!items.component_registry.blocks.contains_key("minecraft:stale"));
        // The block-entity set is pruned to the bound blocks,
        // and the flat damage view syncs to the preserved
        // damage registry instead of keeping its stale list.
        assert_eq!(
            items.component_registry.block_entities,
            std::collections::BTreeSet::from(["minecraft:oak_log".into()])
        );
        assert_eq!(items.component_registry.damage_types, ["minecraft:stale"]);
        // The preserved enchantment registry survives with its
        // flat view synced, like damage above.
        assert_eq!(
            items.component_registry.by_registry["minecraft:enchantment"].ids,
            ["minecraft:stale"]
        );
        assert_eq!(items.component_registry.enchantments, ["minecraft:stale"]);
        assert!(!items
            .component_registry
            .by_registry
            .contains_key("minecraft:instrument"));
        assert!(!items
            .component_registry
            .by_registry
            .contains_key("minecraft:jukebox_song"));
        // Rebinding with no blocks held clears the stale block view;
        // the real-source damage registry survives both rebinds.
        items.block_tag_order.clear();
        items.bind_catalog_component_registry();
        assert!(!items
            .component_registry
            .by_registry
            .contains_key("minecraft:block"));
        assert!(items.component_registry.block_tags.is_empty());
        // The flat block-property view is unbound with the registry.
        assert!(items.component_registry.blocks.is_empty());
        assert!(items.component_registry.block_tag_members.is_empty());
        assert!(items.component_registry.block_entities.is_empty());
        assert_eq!(
            items.component_registry.by_registry["minecraft:damage_type"].ids,
            ["minecraft:stale"]
        );
        assert_eq!(items.component_registry.damage_types, ["minecraft:stale"]);
    }

    #[test]
    fn catalog_bind_keeps_orphan_projected_components_and_syncs_entities() {
        let mut items = super::Items::empty();
        let mut axe = super::ItemInfo::default();
        axe.id = Arc::from("minecraft:iron_axe");
        // Fields read from inside their component at load, with
        // the component's headline field absent from the
        // projection: damage without durability, an axe's
        // blocking disable without projected wear, always-eat
        // without nutrition, creative-break off without rules.
        axe.damage = 7;
        axe.disable_blocking_seconds = 5.0;
        axe.can_always_eat = true;
        axe.can_destroy_blocks_in_creative = false;
        let mut horn = super::ItemInfo::default();
        horn.id = Arc::from("minecraft:goat_horn");
        let mut skull = super::ItemInfo::default();
        skull.id = Arc::from("minecraft:skeleton_skull");
        items.items = Arc::new(HashMap::from([
            (Arc::from("minecraft:iron_axe"), axe),
            (Arc::from("minecraft:goat_horn"), horn),
            (Arc::from("minecraft:skeleton_skull"), skull),
        ]));
        items.insert_mob_visibility_component(
            "minecraft:skeleton_skull",
            &serde_json::json!({
                "minecraft:equippable": { "slot": "head" },
                "minecraft:mob_visibility": {
                    "targeting_entity_types": "minecraft:skeleton",
                    "visibility": 0.5,
                },
            }),
        );
        // A real-source entity registry with a stale flat view:
        // the catalog rebind preserves the ids and syncs the flat
        // list (and prunes `summonable`) to them.
        {
            let registry = Arc::make_mut(&mut items.component_registry);
            registry.by_registry.insert(
                "minecraft:entity_type".into(),
                horizon_client_core::registries::RegistryIds {
                    ids: vec!["minecraft:pig".into(), "example:mod_mob".into()],
                    tags: Vec::new(),
                },
            );
            registry.entity_types = vec!["minecraft:pig".into()];
            registry.summonable = vec!["minecraft:pig".into(), "minecraft:stale".into()];
        }
        items.bind_catalog_component_defaults().unwrap();
        items.bind_catalog_component_registry();

        let prototype = |id: &str| {
            horizon_core::json_nbt::tag_to_json(&horizon_core::nbt::Tag::Compound(
                items.component_defaults[id].clone(),
            ))
            .unwrap()
        };
        let axe = prototype("minecraft:iron_axe");
        assert_eq!(axe["minecraft:damage"], 7);
        assert!(axe.get("minecraft:max_damage").is_none());
        assert_eq!(axe["minecraft:weapon"]["item_damage_per_attack"], 1);
        assert_eq!(axe["minecraft:weapon"]["disable_blocking_for_seconds"], 5.0);
        assert_eq!(axe["minecraft:food"]["can_always_eat"], true);
        assert_eq!(axe["minecraft:tool"]["can_destroy_blocks_in_creative"], false);
        assert_eq!(
            prototype("minecraft:goat_horn")["minecraft:instrument"],
            "minecraft:ponder_goat_horn"
        );
        // The mob head's equippable slot rides from its
        // mob-visibility prototype, not a local head table.
        assert_eq!(
            prototype("minecraft:skeleton_skull")["minecraft:equippable"]["slot"],
            "head"
        );
        let registry = &items.component_registry;
        assert_eq!(
            registry.entity_types,
            ["example:mod_mob", "minecraft:pig"]
        );
        assert_eq!(registry.summonable, ["minecraft:pig"]);
        let components = &registry.by_registry["minecraft:data_component_type"].ids;
        for component in ["minecraft:damage", "minecraft:weapon", "minecraft:instrument"] {
            assert!(
                components.binary_search(&component.to_owned()).is_ok(),
                "{component} missing from bound component registry"
            );
        }
    }

    #[test]
    fn catalog_bind_omits_unset_blocks_attacks_optionals() {
        // The live shield preset leaves `bypassed_by` and both
        // sounds unset; emitting them as explicit null made the
        // prototype-to-compound conversion refuse the nested
        // null, failing the whole catalog bind (the Route B
        // caller expects it to succeed).
        let mut items = super::Items::empty();
        let mut shield = super::ItemInfo::default();
        shield.id = Arc::from("minecraft:shield");
        shield.blocks_attacks = Some(super::BlocksAttacks {
            delay_seconds: 0.25,
            disable_scale: 1.0,
            reductions: vec![super::BlockReduction {
                horizontal_angle: 90.0,
                types: None,
                base: 0.0,
                factor: 1.0,
            }],
            item_damage: (3.0, 1.0, 1.0),
            bypassed_by: None,
            block_sound: None,
            disabled_sound: None,
        });
        let mut ward = super::ItemInfo::default();
        ward.id = Arc::from("example:ward");
        ward.blocks_attacks = Some(super::BlocksAttacks {
            delay_seconds: 0.0,
            disable_scale: 1.0,
            reductions: Vec::new(),
            item_damage: (1.0, 0.0, 1.0),
            bypassed_by: Some(vec!["#minecraft:bypasses_shield".into()]),
            block_sound: Some("minecraft:item.shield.block".into()),
            disabled_sound: Some("minecraft:item.shield.break".into()),
        });
        items.items = Arc::new(HashMap::from([
            (Arc::from("minecraft:shield"), shield),
            (Arc::from("example:ward"), ward),
        ]));
        items.bind_catalog_component_defaults().unwrap();
        let prototype = |id: &str| {
            horizon_core::json_nbt::tag_to_json(&horizon_core::nbt::Tag::Compound(
                items.component_defaults[id].clone(),
            ))
            .unwrap()
        };
        let shield = &prototype("minecraft:shield")["minecraft:blocks_attacks"];
        assert_eq!(shield["block_delay_seconds"], 0.25);
        for optional in ["bypassed_by", "block_sound", "disabled_sound"] {
            assert!(shield.get(optional).is_none(), "{optional} must be absent: {shield}");
        }
        // Set optionals still ride in the prototype.
        let ward = &prototype("example:ward")["minecraft:blocks_attacks"];
        assert_eq!(ward["bypassed_by"][0], "#minecraft:bypasses_shield");
        assert_eq!(ward["block_sound"], "minecraft:item.shield.block");
        assert_eq!(ward["disabled_sound"], "minecraft:item.shield.break");
    }

    #[test]
    fn catalog_bind_keeps_declared_empty_components() {
        // Declared in the prototype but empty/unit in the
        // projection: the registry unions declared components,
        // so the defaults must carry them too or presence and
        // concrete predicates against them miss every stack.
        let mut items = super::Items::empty();
        let mut info = super::ItemInfo::default();
        info.id = Arc::from("example:plain");
        info.components = vec![
            "minecraft:attribute_modifiers".into(),
            // Declared `food` with no projected value binds the
            // loader defaults, not absence.
            "minecraft:food".into(),
            "minecraft:glider".into(),
            "minecraft:bundle_contents".into(),
            // Unit components with no bool projection: declaration
            // alone must bind `{}` (as `glider` does), or the
            // registry lists them while defaults miss every stack.
            "minecraft:unbreakable".into(),
            "minecraft:waxed".into(),
            "minecraft:intangible_projectile".into(),
        ];
        items.items = Arc::new(HashMap::from([(Arc::from("example:plain"), info)]));
        items.bind_catalog_component_defaults().unwrap();
        items.bind_catalog_component_registry();
        let prototype = &items.component_defaults["example:plain"];
        for component in [
            "minecraft:attribute_modifiers",
            "minecraft:food",
            "minecraft:glider",
            "minecraft:bundle_contents",
            "minecraft:unbreakable",
            "minecraft:waxed",
            "minecraft:intangible_projectile",
        ] {
            assert!(
                prototype.contains_key(&horizon_core::nbt::JavaString::from(component)),
                "{component} missing from bound prototype"
            );
            assert!(
                items.component_registry.by_registry["minecraft:data_component_type"]
                    .ids
                    .binary_search(&component.to_owned())
                    .is_ok(),
                "{component} missing from bound component registry"
            );
        }
        // The empty modifier list rides as an empty list, not absent.
        let json = horizon_core::json_nbt::tag_to_json(&horizon_core::nbt::Tag::Compound(
            prototype.clone(),
        ))
        .unwrap();
        assert_eq!(json["minecraft:attribute_modifiers"], serde_json::json!([]));
        assert_eq!(json["minecraft:bundle_contents"]["items"], serde_json::json!([]));
        // Declared `food` rides at the loader defaults for `{}`.
        assert_eq!(json["minecraft:food"]["nutrition"], 0);
        assert_eq!(json["minecraft:food"]["saturation"], 0.0);
        assert_eq!(json["minecraft:food"]["can_always_eat"], false);
        // The unit components ride as empty compounds, not absent.
        for unit in [
            "minecraft:unbreakable",
            "minecraft:waxed",
            "minecraft:intangible_projectile",
        ] {
            assert_eq!(json[unit], serde_json::json!({}), "{unit}");
        }
    }

    #[test]
    fn catalog_bind_jukebox_playable_is_song_record() {
        // The component codec's shape is `{song: <id>}`, not a bare
        // id: the bound prototype must carry the record or a
        // concrete predicate against it misses every disc.
        let mut items = super::Items::empty();
        let mut disc = super::ItemInfo::default();
        disc.id = Arc::from("minecraft:music_disc_cat");
        disc.jukebox_song = Some("minecraft:cat".into());
        items.items = Arc::new(HashMap::from([(
            Arc::from("minecraft:music_disc_cat"),
            disc,
        )]));
        items.bind_catalog_component_defaults().unwrap();
        let json = horizon_core::json_nbt::tag_to_json(&horizon_core::nbt::Tag::Compound(
            items.component_defaults["minecraft:music_disc_cat"].clone(),
        ))
        .unwrap();
        assert_eq!(
            json["minecraft:jukebox_playable"],
            serde_json::json!({ "song": "minecraft:cat" })
        );
    }

    #[test]
    fn catalog_bind_keeps_orphan_use_effects_fields() {
        // `can_sprint`/`interact_vibrations`/`speed_multiplier`
        // are read from inside `use_effects` at load, so a
        // non-default value proves the component even when the
        // projection does not declare it (as with `food`'s
        // `can_always_eat`); at the defaults it stays absent.
        let mut items = super::Items::empty();
        let mut sprinter = super::ItemInfo::default();
        sprinter.id = Arc::from("example:sprinter");
        sprinter.can_sprint = true;
        sprinter.interact_vibrations = false;
        let mut plain = super::ItemInfo::default();
        plain.id = Arc::from("example:plain");
        items.items = Arc::new(HashMap::from([
            (Arc::from("example:sprinter"), sprinter),
            (Arc::from("example:plain"), plain),
        ]));
        items.bind_catalog_component_defaults().unwrap();
        items.bind_catalog_component_registry();
        let json = horizon_core::json_nbt::tag_to_json(&horizon_core::nbt::Tag::Compound(
            items.component_defaults["example:sprinter"].clone(),
        ))
        .unwrap();
        assert_eq!(json["minecraft:use_effects"]["can_sprint"], true);
        assert_eq!(json["minecraft:use_effects"]["interact_vibrations"], false);
        assert!(
            items.items["example:sprinter"]
                .components
                .iter()
                .any(|c| c == "minecraft:use_effects"),
            "bound use_effects must union into declared components"
        );
        assert!(
            items.component_registry.by_registry["minecraft:data_component_type"]
                .ids
                .binary_search(&"minecraft:use_effects".to_owned())
                .is_ok(),
            "bound use_effects must reach the component registry"
        );
        assert!(
            !items.component_defaults["example:plain"]
                .contains_key(&horizon_core::nbt::JavaString::from("minecraft:use_effects")),
            "default use_effects fields must not invent the component"
        );
    }

    #[test]
    fn catalog_bind_keeps_declared_and_orphan_item_model() {
        // The loader defaults `model` to the item id when
        // `item_model` is absent: a declared component with the
        // empty `Default` model binds that id, a model differing
        // from the id proves the component even undeclared, and
        // the id-equal default alone must not invent it.
        let mut items = super::Items::empty();
        let mut declared = super::ItemInfo::default();
        declared.id = Arc::from("example:declared");
        declared.components = vec!["minecraft:item_model".into()];
        let mut orphan = super::ItemInfo::default();
        orphan.id = Arc::from("example:orphan");
        orphan.model = "example:custom_model".into();
        let mut plain = super::ItemInfo::default();
        plain.id = Arc::from("example:plain");
        plain.model = "example:plain".into();
        items.items = Arc::new(HashMap::from([
            (Arc::from("example:declared"), declared),
            (Arc::from("example:orphan"), orphan),
            (Arc::from("example:plain"), plain),
        ]));
        items.bind_catalog_component_defaults().unwrap();
        items.bind_catalog_component_registry();
        let model = |id: &str| {
            horizon_core::json_nbt::tag_to_json(&horizon_core::nbt::Tag::Compound(
                items.component_defaults[id].clone(),
            ))
            .unwrap()["minecraft:item_model"]
                .clone()
        };
        assert_eq!(model("example:declared"), "example:declared");
        assert_eq!(model("example:orphan"), "example:custom_model");
        assert!(
            !items.component_defaults["example:plain"]
                .contains_key(&horizon_core::nbt::JavaString::from("minecraft:item_model")),
            "id-equal default model must not invent the component"
        );
        assert!(
            items.component_registry.by_registry["minecraft:data_component_type"]
                .ids
                .binary_search(&"minecraft:item_model".to_owned())
                .is_ok(),
            "bound item_model must reach the component registry"
        );
    }

    #[test]
    fn catalog_bind_keeps_declared_all_optional_components() {
        // Declared in the prototype but with no projected value:
        // `consumable`, `death_protection` and `blocks_attacks`
        // codecs are all-optional, so the defaults bind their
        // codec defaults (as declared `glider` binds `{}`), or
        // the registry lists them while concrete predicates
        // against the default value miss every stack.
        let mut items = super::Items::empty();
        let mut info = super::ItemInfo::default();
        info.id = Arc::from("example:plain");
        info.components = vec![
            "minecraft:consumable".into(),
            "minecraft:death_protection".into(),
            "minecraft:blocks_attacks".into(),
        ];
        items.items = Arc::new(HashMap::from([(Arc::from("example:plain"), info)]));
        items.bind_catalog_component_defaults().unwrap();
        items.bind_catalog_component_registry();
        let json = horizon_core::json_nbt::tag_to_json(&horizon_core::nbt::Tag::Compound(
            items.component_defaults["example:plain"].clone(),
        ))
        .unwrap();
        assert_eq!(json["minecraft:consumable"]["consume_seconds"], 1.6);
        assert_eq!(json["minecraft:consumable"]["animation"], "eat");
        assert_eq!(
            json["minecraft:consumable"]["sound"],
            "minecraft:entity.generic.eat"
        );
        assert_eq!(json["minecraft:consumable"]["has_consume_particles"], true);
        assert_eq!(
            json["minecraft:consumable"]["on_consume_effects"],
            serde_json::json!([])
        );
        assert_eq!(
            json["minecraft:death_protection"]["death_effects"],
            serde_json::json!([])
        );
        let blocks = &json["minecraft:blocks_attacks"];
        assert_eq!(blocks["block_delay_seconds"], 0.0);
        assert_eq!(blocks["disable_cooldown_scale"], 1.0);
        assert_eq!(
            blocks["damage_reductions"][0]["horizontal_blocking_angle"],
            90.0
        );
        assert_eq!(blocks["damage_reductions"][0]["factor"], 1.0);
        assert!(blocks.get("bypassed_by").is_none(), "{blocks}");
        for component in [
            "minecraft:consumable",
            "minecraft:death_protection",
            "minecraft:blocks_attacks",
        ] {
            assert!(
                items.component_registry.by_registry["minecraft:data_component_type"]
                    .ids
                    .binary_search(&component.to_owned())
                    .is_ok(),
                "{component} missing from bound component registry"
            );
        }
    }
}
