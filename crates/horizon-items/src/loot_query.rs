//! Loot-query slice of the items engine (included as `items::loot_query`).
//!
//! Surface audit (grep `src/` + `crates/`, 2026-12-17; compile-enforced
//! demotion, not a live/PASS claim): the only `pub` items are
//! `ItemStack::from_loot` (production caller
//! `horizon-gameplay::api_values::loot_values::queried_stack`) and
//! `bedrock_beehive_interact_loot` (production callers in `src/server.rs`:
//! dispenser `Shear` arm and hand-harvest arm), so neither can demote
//! below `pub` without breaking those callers. The `pub(super)` cluster
//! (`stock_condition`, `evaluate_named_root`, `evaluate_root`,
//! `native_loot_context`, `block_drops_raw`) is called only from the
//! parent `items` module, which is exactly `pub(super)` scope.
//! `Items::interact_loot`/`interact_roll` had no production caller
//! anywhere (only this file's tests), so they are `#[cfg(test)]`
//! private: the loaded-catalog block-interact roll is not a production
//! surface until a real caller wires it and deletes its local duplicate.
//! The server's two harvest arms call `bedrock_beehive_interact_loot`
//! and spawn its drops (output effect); the only other honeycomb
//! literal, `src/block_tick.rs::beehive_harvest`, has no production
//! caller (its own tests only), so this module is the sole live owner.
//! Remaining blockers outside this file: `native_loot_context`'s block
//! id is a borrowed `&str` (parent `items::LootContext` and world
//! `LootContext` own no storage), so a bare block spelling cannot be
//! canonicalised here without leaking an interned string per distinct
//! id — production callers pass registry (`BlockState::name`) names or
//! empty, so no bare spelling reaches it in production; and
//! `apply_loot` (parent `items`) ignores
//! `LootStack::exploration`/`map`, so `from_loot` cannot carry them
//! into an `ItemStack` (which has no such field, and an exploration
//! map additionally needs world-side map allocation) until that owner
//! does. Re-audited 2026-12-17 (live tree, docs/snapshots excluded):
//! no `pub` item here is unused, so no demotion is possible without
//! breaking its callers — `from_loot` at
//! `horizon-gameplay/src/api_values/loot_values.rs:201`
//! (`queried_stack`, itself called at :174), and
//! `bedrock_beehive_interact_loot` at `src/server.rs:24863`
//! (dispenser Shear) and `src/server.rs:25751` (hand harvest), both
//! spawning the returned drops via `drop_at_block`. The `pub(super)`
//! cluster's parent-module callers, same audit: `stock_condition`
//! `items.rs:3188`, `evaluate_root` :2415, `evaluate_named_root`
//! :2780/:2925, `native_loot_context` :3340/:3800, `block_drops_raw`
//! :2525 — but that last caller, `pub(crate) Items::block_drops`, is
//! itself `#[cfg_attr(not(test), allow(dead_code))]` with no production
//! caller (tests only), so the `block_drops_raw` slice is not live
//! until a production caller wires `block_drops`; it stays
//! `pub(super)` only because that parent caller needs it. Duplicate
//! status:
//! `src/block_tick.rs:6159 beehive_harvest` remains tests-only
//! (called only at :6257/:6259), so it is not a second live owner;
//! deleting it is that file's owner's call, not this module's.
use super::*;
impl<R: RandomSource> LootContext<'_, R> {
    pub(super) fn stock_condition(&self, c: &Value) -> Option<bool> {
        // NeoForge's block loot asks the `shears_dig` ability where vanilla's asks for the
        // shears themselves (`BlockLootSubProvider.HAS_SHEARS`), so a mod's shearing tool drops
        // what the shears do; the shears still pass, through the ability's default.
        // Built once: this runs per condition of every block-loot roll.
        static SHEARS_DIG: std::sync::OnceLock<Value> = std::sync::OnceLock::new();
        // Bedrock inline tables carry the bare spellings (and the generic
        // normalisation may prefix `minecraft:`); canonicalise the type
        // through Horizon's `Identifier.parse` owner, as every other id
        // boundary in this module does, so the empty-namespace spelling
        // (`:can_item_perform_ability`) is the same condition too — left
        // raw it fell past this gate into the mod-kind hook, which no
        // vanilla condition may reach. A foreign namespace is preserved
        // and still rejected below; an invalid type is kept, not guessed.
        // Decide from the canonical type before touching the value: this
        // runs for every condition of every roll, and rewriting the type
        // first cloned the whole condition `Value` for every bare-typed
        // condition (`random_chance`, `inverted`, …) only to reject it
        // here, and for the bare stock spellings the condition owner
        // already accepts as written. Only the empty-namespace stock
        // spelling, which that owner does not accept, needs the clone.
        // Compare the owner's borrowed namespace/path parts instead of
        // `parse_or_keep`'s owned canonical `String`: that allocated one
        // string per condition of every roll (stock or not) only to
        // compare it against these constants and drop it. The parts
        // decide identically — bare/empty-namespace default to
        // `minecraft`, a foreign namespace is preserved, and an invalid
        // type (`..:loot_table_id`, a trailing `:`) is `None`, never a
        // stock condition — and the matched arm's constant is the
        // canonical spelling the empty-namespace clone below writes.
        let kind = c["type"].as_str()?;
        let parts = horizon_core::identifier::Identifier::borrowed_parse_parts(kind);
        let shears = parts == Some(("minecraft", "match_tool")) && has_shears_predicate(c);
        let (ability, canonical) = if shears {
            (true, "minecraft:match_tool")
        } else {
            match parts {
                Some(("neoforge", "loot_table_id")) => (false, "neoforge:loot_table_id"),
                Some(("minecraft", "loot_table_id")) => (false, "minecraft:loot_table_id"),
                Some(("neoforge", "can_item_perform_ability")) => {
                    (true, "neoforge:can_item_perform_ability")
                }
                Some(("minecraft", "can_item_perform_ability")) => {
                    (true, "minecraft:can_item_perform_ability")
                }
                _ => return None,
            }
        };
        let normalized;
        let c = if shears {
            SHEARS_DIG.get_or_init(|| {
                serde_json::json!({
                    "type": "neoforge:can_item_perform_ability",
                    "ability": "shears_dig",
                })
            })
        } else if kind.starts_with(':') {
            normalized = {
                let mut value = c.clone();
                value["type"] = Value::String(canonical.to_owned());
                value
            };
            &normalized
        } else {
            c
        };
        // The held stack is this roll's TOOL; only when the roll carries
        // no held slot at all does the shared query's retained tool answer
        // instead, exactly as the world evaluator passes `query.tool` to
        // the same condition owner. (A supplied query tool was silently
        // ignored here, so a nested/`with_query` roll gated on an ability
        // failed where the world evaluator's identical roll passed.) A
        // supplied but empty held stack (count 0, or air) is still this
        // roll's TOOL — vanilla's empty `LootParams.TOOL` — so it must
        // not resurrect the retained tool the caller superseded.
        let tool = ability
            .then(|| match self.held {
                Some(_) => self.held_tool().map(loot_of),
                None => self.retained_tool().cloned(),
            })
            .flatten()
            // The ability hook sees the same canonical stack the
            // native context carries: merged enchantments, not the
            // bare+namespaced duplicates a directly-assigned tool
            // (or a held stack's crafting list) may hold. The tool
            // above is already owned (`loot_of` built it, or the
            // retained tool was cloned), so canonicalise it in
            // place: the borrowed form cloned the whole stack a
            // second time — every enchantment/name/component string
            // and value — per ability condition of every roll.
            .map(canonical_loot_stack_owned);
        horizon_world::loot::query::condition(c, &self.query, tool.as_ref(), |item, ability| {
            self.items.vanilla_can_perform(item, ability)
        })
    }
    /// The held stack as a tool: an empty stack (no count, or air) is no
    /// tool, for `stock_condition` and the native context alike.
    fn held_tool(&self) -> Option<&ItemStack> {
        // Canonicalised compare, as at the module's other id boundaries:
        // the empty-namespace `:air` is the same empty hand, not a tool
        // that answers an ability (or resurrects the retained query
        // tool in `stock_condition`/`native_loot_context`). Borrowed
        // parts, as in `stock_condition`: `parse_or_keep` allocated a
        // canonical `String` per call only to compare it against
        // `minecraft:air` and drop it. The parts decide identically —
        // bare/empty-namespace default to `minecraft`, a foreign
        // namespace is preserved, and an invalid spelling
        // (`minecraft:air:`) is `None`, never air.
        self.held.filter(|s| {
            s.count > 0
                && horizon_core::identifier::Identifier::borrowed_parse_parts(&s.item)
                    != Some(("minecraft", "air"))
        })
    }
    /// The shared query's retained tool under the same empty-stack rule
    /// as `held_tool`: a directly-assigned (pub-field) count-0 or air
    /// stack is vanilla's empty `LootParams.TOOL`, so it answers no
    /// ability in `stock_condition` and reaches no mod hook through
    /// `native_loot_context` — unfiltered, a count-0 shears retained
    /// here sheared where the identical held stack could not.
    fn retained_tool(&self) -> Option<&horizon_world::loot::LootStack> {
        // Borrowed parts, as in `held_tool`: no canonical `String`
        // allocated per call only to compare against `minecraft:air`.
        self.query.tool.as_ref().filter(|s| {
            s.count > 0
                && horizon_core::identifier::Identifier::borrowed_parse_parts(&s.item)
                    != Some(("minecraft", "air"))
        })
    }
    pub(super) fn evaluate_named_root(
        &self,
        table: &Value,
        random: &mut R,
        id: &str,
    ) -> Vec<ItemStack> {
        self.evaluate_root_id(table, random, Some(id))
    }
    pub(super) fn evaluate_root(&self, table: &Value, random: &mut R) -> Vec<ItemStack> {
        self.evaluate_root_id(table, random, None)
    }
    /// One root roll, then the query frame closes with the root's id
    /// (`None` for an unnamed root); the single owner of that ordering.
    fn evaluate_root_id(&self, table: &Value, random: &mut R, id: Option<&str>) -> Vec<ItemStack> {
        let items = self.roll(table, random);
        self.query.finish(id);
        items
    }
    /// The context a mod's own loot kind sees in this engine: the block and
    /// the tool it has, and a seed from the roll's random. The entity, the
    /// damage, the player and the biome belong to the main loot engine's
    /// rolls; they are None here (docs/modding/src/how-to/native-mods.md).
    pub(super) fn native_loot_context(
        &self,
        random: &mut R,
    ) -> horizon_world::loot::LootContext<'_> {
        horizon_world::loot::LootContext {
            queried_table_id: self.query.id(),
            queried_stack: self.query.queried_stack.as_ref().map(canonical_loot_stack),
            entity: None,
            damage: None,
            player: None,
            block: (!self.block.is_empty()).then_some(self.block),
            // Same TOOL precedence as `stock_condition`: a supplied held
            // stack (empty/air included: no tool), else — only with no
            // held slot — the shared query's retained tool. Both
            // spellings are canonicalised through Horizon's
            // `Identifier.parse` owner, as the world evaluator's native
            // context only ever carries the query tool `LootQuery::new`
            // already canonicalised: a Bedrock held stack (`shears`,
            // bare enchantment ids) must reach a mod's hook as the same
            // `minecraft:` tool, not a second bare-spelled one no
            // namespaced comparison matches.
            tool: match self.held {
                Some(_) => self.held_tool().map(|h| {
                    loot_tool(
                        &h.item,
                        // `crafting_enchantments`, as `loot_of` reads
                        // the held stack for `stock_condition`'s
                        // ability hook: an enchanted book's levels
                        // live in `stored_enchantments`, so reading
                        // `enchantments()` here showed the mod hook
                        // an unenchanted book where the ability hook
                        // (and a retained query tool built from the
                        // same stack) saw its stored levels.
                        h.crafting_enchantments()
                            .iter()
                            .map(|(id, lvl)| (&**id, *lvl as i32)),
                    )
                }),
                None => self.retained_tool().map(|t| {
                    loot_tool(
                        &t.item,
                        t.enchantments.iter().map(|(id, lvl)| (id.as_str(), *lvl)),
                    )
                }),
            },
            luck: self.luck,
            biome: None,
            seed: random.next_long(),
            place: horizon_world::loot::current_native_loot_place(),
        }
    }
}

/// `Identifier.parse` canonicalisation in place on an owned id, with
/// `parse_or_keep`'s exact outcome: only a defaulted namespace (bare
/// or empty-namespace spelling) rewrites, while an already-canonical
/// or invalid id keeps the allocation the clone already paid for.
/// `parse_or_keep` allocated a fresh `String` for every id of every
/// canonicalised stack — item, enchantments, names, components,
/// potion, stew effects, exploration — even when the id was already
/// canonical, which is the production spelling; this runs per
/// ability condition (`stock_condition`'s tool), per native queried
/// stack and per `from_loot`. The length check is `parse_or_keep`'s
/// own proof: an explicit namespace makes the text exactly
/// `namespace:path`, a defaulted one is shorter by the default
/// namespace's length.
fn canonicalise_id(id: &mut String) {
    if let Some((namespace, path)) =
        horizon_core::identifier::Identifier::borrowed_parse_parts(id)
    {
        if id.len() != namespace.len() + 1 + path.len() {
            let canonical = format!("{namespace}:{path}");
            *id = canonical;
        }
    }
}

/// Whether `canonicalise_id` is the identity on `id`: already
/// canonical, or invalid and kept verbatim. The same length proof
/// as there, without taking the id mutably.
fn id_is_canonicalised(id: &str) -> bool {
    match horizon_core::identifier::Identifier::borrowed_parse_parts(id) {
        Some((namespace, path)) => id.len() == namespace.len() + 1 + path.len(),
        None => true,
    }
}

/// One canonicalised copy of a loot stack: every id field (item,
/// enchantments, potion, stew effects, components, and `names` —
/// component ids too, left bare `set_loot_name` stores them in `other`
/// and the modelled `custom_name` field stays empty) plus the
/// exploration destination/decoration, through Horizon's
/// `Identifier.parse` owner. The single owner for `from_loot` and the
/// native context's queried stack: `LootQuery::new` canonicalises on
/// construction, but its fields are `pub`, so a directly-assigned bare
/// Bedrock stack must not reach a mod hook (or `apply_loot`, which
/// would write the bare id back) uncanonicalised. Invalid ids are
/// kept exactly as supplied, never guessed; a foreign namespace is
/// preserved. The destination is a structure tag without `#`
/// (`ExplorationMap::from_json` strips it), so a supplied `#` is
/// dropped before canonicalising, not kept as an invalid id.
fn canonical_loot_stack(
    value: &horizon_world::loot::LootStack,
) -> horizon_world::loot::LootStack {
    canonical_loot_stack_owned(value.clone())
}

/// `canonical_loot_stack` on an already-owned stack, in place: the
/// caller that built or cloned the stack for this boundary
/// (`stock_condition`'s ability tool) pays no second whole-stack
/// clone to canonicalise it.
fn canonical_loot_stack_owned(
    mut value: horizon_world::loot::LootStack,
) -> horizon_world::loot::LootStack {
    canonicalise_id(&mut value.item);
    value.enchantments = canonical_enchantments(std::mem::take(&mut value.enchantments));
    // Count and damage are non-negative on every vanilla stack:
    // `apply_loot` floors both at 0 on the `from_loot` path, so the
    // same directly-assigned stack must not reach a mod hook
    // (native queried stack / ability tool) carrying a negative
    // count or damage no vanilla stack can carry — exactly as the
    // ominous amplifier is clamped below. No upper clamp: a loot
    // `set_count` may legitimately exceed the max stack size, and
    // max damage is item facts this boundary does not carry.
    value.count = value.count.max(0);
    value.damage = value.damage.max(0);
    // The ominous-bottle amplifier is a byte component
    // (`OminousBottleAmplifier`, modelled `Option<u8>`): `apply_loot`
    // clamps a directly-assigned level into 0..=255 on the
    // `from_loot` path, so the same stack must not reach a mod hook
    // (native queried stack / ability tool) carrying 300 or -1, a
    // level no vanilla stack can carry — exactly as enchantment
    // levels are capped above.
    if let Some(amplifier) = &mut value.ominous_amplifier {
        *amplifier = (*amplifier).clamp(0, 255);
    }
    if let Some(id) = &mut value.potion {
        canonicalise_id(id);
    }
    for (id, _) in &mut value.stew_effects {
        canonicalise_id(id);
    }
    for (id, _) in &mut value.components {
        // A component patch's removal entry is `!id`
        // (`DataComponentPatch`): canonicalise the id under the `!`,
        // not the whole key — `parse_or_keep("!custom_name")` keeps
        // the invalid bare removal verbatim, so `apply_loot`'s
        // `set_other` cleared no modelled field and left the removal
        // standing beside the `minecraft:custom_name` it removes.
        // One `!` only: `!!custom_name` is invalid, kept as supplied.
        // In place, as `canonicalise_id`: a removal whose base is
        // already canonical (or invalid) keeps its allocation; only
        // a defaulted namespace under the `!` rewrites.
        if id.starts_with('!') && !id[1..].starts_with('!') {
            if let Some((namespace, path)) =
                horizon_core::identifier::Identifier::borrowed_parse_parts(&id[1..])
            {
                if id.len() - 1 != namespace.len() + 1 + path.len() {
                    let canonical = format!("!{namespace}:{path}");
                    *id = canonical;
                }
            }
        } else {
            canonicalise_id(id);
        }
    }
    value.names = canonical_names(std::mem::take(&mut value.names));
    if let Some(map) = &mut value.exploration {
        // One `#` only: `##tag` is an invalid destination, kept as
        // supplied, not guessed into the valid tag by stripping both
        // (the doubled `#` fails `canonicalise_id`'s parse and is
        // kept verbatim). Dropping the single `#` in place reuses
        // the allocation, as `canonicalise_id` then does for an
        // already-canonical destination.
        if map.destination.starts_with('#') && !map.destination[1..].starts_with('#') {
            map.destination.remove(0);
        }
        canonicalise_id(&mut map.destination);
        canonicalise_id(&mut map.decoration);
    }
    value
}

/// Name components canonicalised as the component map they model,
/// replaying `SetNameFunction`'s retain-then-push in supplied order:
/// the bare, empty-namespace and namespaced spellings of one component
/// (`custom_name`, `:custom_name`, `minecraft:custom_name`) are one
/// entry and the later text replaces the earlier. Renaming the ids
/// alone left both spellings in a directly-assigned stack, so a mod
/// hook saw two values for a component vanilla can carry only once,
/// and a first-match reader took the superseded name. Invalid ids are
/// kept exactly as supplied, as at every other id boundary here.
fn canonical_names(names: Vec<(String, Value)>) -> Vec<(String, Value)> {
    // Already-canonical unique ids (the production spelling) merge
    // to themselves: return the owned Vec instead of allocating a
    // second one and moving every name `Value` into it, per
    // canonicalised stack. The uniqueness scan is the same pairwise
    // id comparison the retain below already paid.
    if names.iter().enumerate().all(|(i, (id, _))| {
        id_is_canonicalised(id) && names[..i].iter().all(|(existing, _)| existing != id)
    }) {
        return names;
    }
    let mut out: Vec<(String, Value)> = Vec::with_capacity(names.len());
    for (mut id, text) in names {
        // In place: an already-canonical name id reuses the owned
        // allocation instead of a fresh `parse_or_keep` string.
        canonicalise_id(&mut id);
        out.retain(|(existing, _)| *existing != id);
        out.push((id, text));
    }
    out
}

/// Enchantments canonicalised as one `ItemEnchantments` map, replaying
/// Horizon's `ItemEnchantments.Mutable.set` in supplied order: the
/// bare and namespaced spellings of one enchantment are one entry
/// (the later level replaces the earlier, in place), a level of 0 or
/// below removes it, and any other level is capped at 255. Renaming
/// the ids alone left both spellings as duplicate entries — the
/// engine's level read takes the first, so `unbreaking` 1 followed by
/// `minecraft:unbreaking` 5 read back as 1, and a directly-assigned
/// level above 255 (or below 1) reached `apply_loot`/a mod hook as a
/// level no vanilla stack can carry. Invalid ids are kept exactly as
/// supplied, as at every other id boundary here.
fn canonical_enchantments(enchantments: Vec<(String, i32)>) -> Vec<(String, i32)> {
    // Owned ids, canonicalised in place: the borrowed-iterator form
    // allocated a fresh `parse_or_keep` string per enchantment even
    // when the caller (`canonical_loot_stack`'s clone, `loot_tool`'s
    // collection) already owned one and the id was already canonical.
    // Already-canonical unique ids with in-range levels (the
    // production spelling) merge to themselves: return the owned
    // Vec instead of allocating a second one and moving every entry
    // into it, per canonicalised stack. The uniqueness scan is the
    // same pairwise id comparison the position search below paid.
    if enchantments.iter().enumerate().all(|(i, (id, lvl))| {
        (1..=255).contains(lvl)
            && id_is_canonicalised(id)
            && enchantments[..i].iter().all(|(existing, _)| existing != id)
    }) {
        return enchantments;
    }
    let mut out: Vec<(String, i32)> = Vec::with_capacity(enchantments.len());
    for (mut id, lvl) in enchantments {
        canonicalise_id(&mut id);
        match out.iter().position(|(e, _)| *e == id) {
            Some(slot) if lvl <= 0 => {
                out.remove(slot);
            }
            Some(slot) => out[slot].1 = lvl.min(255),
            None if lvl > 0 => out.push((id, lvl.min(255))),
            None => {}
        }
    }
    out
}

/// The native context's tool, canonicalised the same way on the held
/// and retained-query paths (the single owner of that construction).
fn loot_tool<'a>(
    item: &str,
    enchantments: impl Iterator<Item = (&'a str, i32)>,
) -> horizon_world::loot::LootTool {
    horizon_world::loot::LootTool {
        item: horizon_core::identifier::parse_or_keep(item),
        // Owned once, then canonicalised in place by the merge: the
        // same one allocation per enchantment `parse_or_keep` paid,
        // with no second string for an already-canonical id.
        enchantments: canonical_enchantments(
            enchantments
                .map(|(id, lvl)| (id.to_owned(), lvl))
                .collect(),
        ),
    }
}

impl ItemStack {
    /// Convert loot facts using the same component write path as native loot functions.
    /// Bedrock callers carry bare ids (`shears`, `sharpness`); canonicalise
    /// them through Horizon's `Identifier.parse` owner first — the same
    /// boundary `horizon_world::loot::query` applies to queried/tool
    /// stacks — so the converted stack meets the namespaced ids every
    /// other engine path compares. Invalid ids are kept exactly as
    /// supplied, never guessed. Canonicalising only the fresh stack
    /// would not hold: `apply_loot` would write the bare id back over it.
    pub fn from_loot(value: &horizon_world::loot::LootStack) -> Self {
        let value = canonical_loot_stack(value);
        let mut stack = Self::new(value.item.as_str(), 1);
        let before = loot_of(&stack);
        apply_loot(&before, &value, &mut stack);
        stack
    }
}

impl Items {
    pub(super) fn block_drops_raw(
        &self,
        registry: &BlockRegistry,
        state: BlockStateId,
        roll: BlockLootRoll<'_>,
        random: &mut impl RandomSource,
        sequences: Option<(&mut crate::random_sequences::RandomSequences, i64)>,
    ) -> Vec<ItemStack> {
        let Some(block) = registry.state(state) else {
            return vec![];
        };
        let table = self.block_loot_table(registry, state);
        let Some(id) = table else {
            return vec![];
        };
        // Through the parent's table owner, not `loot.get` directly:
        // `block_loot_table` found this id via `has_loot_table`, which
        // accepts a catalog that stored the table under the bare
        // Bedrock key (`blocks/beehive`), but `LootTables::get` only
        // canonicalises the queried id, so the canonical
        // `minecraft:blocks/beehive` missed that bare key and the
        // roll returned no drops for a table that exists.
        let Some(table) = self.loot_table_value(&id) else {
            return vec![];
        };
        // LootTable.getRandomItems draws from the table's random sequence.
        roll_named(
            &id,
            table,
            random,
            sequences,
            |random| self.roll_block_table(table, &block.name, &block.properties, roll, random),
            |random| self.roll_block_table(table, &block.name, &block.properties, roll, random),
        )
    }
    /// `Block.dropFromBlockInteractLootTable`: the `block_interact` table `id`
    /// for a right click on `state` (its `match_block` conditions see the
    /// state), from the table's random sequence when it has one. `held` is
    /// the interacting stack (`LootContextParamSets.BLOCK_INTERACT`'s tool):
    /// the vanilla beehive table gates on `HAS_SHEARS`, so a roll without
    /// the held tool could never drop. This module is the single owner of
    /// the interact roll; the Bedrock beehive arm below rolls the same
    /// table shape through `evaluate_named_root` when no catalog is loaded.
    /// No production caller in `src/` or `crates/` yet (only this
    /// module's tests exercise the catalog roll), so it is
    /// `#[cfg(test)]` private, not a production surface at all.
    #[cfg(test)]
    fn interact_loot(
        &self,
        id: &str,
        registry: &BlockRegistry,
        state: BlockStateId,
        held: Option<&ItemStack>,
        random: &mut impl RandomSource,
        sequences: &mut crate::random_sequences::RandomSequences,
        seed: i64,
    ) -> Vec<ItemStack> {
        // Bedrock callers may carry the bare table id (`blocks/beehive`);
        // Horizon's `Identifier.parse` owner canonicalises it, and the
        // parent's table owner then reads the table in either catalog
        // spelling — canonical key or the bare key a Bedrock-seeded
        // catalog stored it under. A hand-rolled lookup here missed
        // that bare key whenever the caller spelled the id qualified
        // (`minecraft:blocks/beehive`, `:blocks/beehive`), the same
        // miss `block_drops_raw` was fixed for. An invalid id is kept,
        // not guessed, and a foreign namespace never falls back.
        let canonical = horizon_core::identifier::parse_or_keep(id);
        let Some(table) = self.loot_table_value(&canonical) else {
            return vec![];
        };
        let id = canonical.as_str();
        let Some(block) = registry.state(state) else {
            return vec![];
        };
        roll_named(
            id,
            table,
            random,
            Some((sequences, seed)),
            |random| self.interact_roll(table, &block.name, &block.properties, held, random),
            |random| self.interact_roll(table, &block.name, &block.properties, held, random),
        )
    }
    #[cfg(test)]
    fn interact_roll<R: RandomSource>(
        &self,
        table: &Value,
        block: &str,
        properties: &horizon_world::chunk::BlockProperties,
        held: Option<&ItemStack>,
        random: &mut R,
    ) -> Vec<ItemStack> {
        let ctx = LootContext {
            query: horizon_world::loot::query::current_query(),
            items: self,
            block,
            properties,
            held,
            killed_by_player: false,
            luck: 0.0,
            explosion_radius: None,
            this_entity: false,
            entity_levels: None,
            block_levels: None,
            target: None,
            interact_target: None,
            interact_actor: None,
            location: None,
            keep_empty: false,
        };
        ctx.roll(table, random)
    }
}

#[cfg(test)]
#[path = "loot_query_tests.rs"]
mod tests;

/// One named root roll: from the table's `random_sequence` stream when it
/// has one and the caller lent the world's sequences, else from the
/// caller's random. The single owner of that choice for block drops and
/// block-interact loot alike.
fn roll_named<R: RandomSource>(
    id: &str,
    table: &Value,
    random: &mut R,
    sequences: Option<(&mut crate::random_sequences::RandomSequences, i64)>,
    roll: impl FnMut(&mut R) -> Vec<ItemStack>,
    seq_roll: impl FnMut(&mut horizon_core::random::XoroshiroRandom) -> Vec<ItemStack>,
) -> Vec<ItemStack> {
    let (mut roll, mut seq_roll) = (roll, seq_roll);
    horizon_world::loot::query::root(id, || {
        // Only a caller that lent the world's sequences can draw from
        // the table's named stream, so only then is its id read:
        // `random_sequence` canonicalises into an owned `String`, and
        // computing it unconditionally allocated that string on every
        // sequence-less roll (the `block_drops_raw` `None` path) only
        // to drop it unused.
        match sequences {
            Some((sequences, seed)) => match random_sequence(table) {
                Some(sequence) => seq_roll(sequences.get(&sequence, seed)),
                None => roll(random),
            },
            None => roll(random),
        }
    })
}

/// The table's `random_sequence` id, if it draws from a named sequence
/// instead of the caller's random (`LootTable.getRandomItems`). The id
/// is canonicalised through Horizon's `Identifier.parse` owner: a bare
/// Bedrock spelling (`blocks/beehive`) is the same sequence as
/// `minecraft:blocks/beehive`, not a second divergent stream seeded
/// from the bare hash. A foreign namespace is preserved and an invalid
/// id is kept exactly as supplied, never guessed. This is the single
/// owner of the accessor for the items engine's rolls.
fn random_sequence(table: &Value) -> Option<String> {
    table
        .get("random_sequence")
        .and_then(Value::as_str)
        .map(horizon_core::identifier::parse_or_keep)
}

/// Whether `c` is vanilla's `HAS_SHEARS`: a `match_tool` whose whole predicate is the shears.
/// The `items` holder set may be written as the single id or as a list of
/// it (both forms the holder-set codec accepts, and the enchant engine's
/// `match_tool` already reads); a list repeating the shears under mixed
/// spellings is still that same one-item set, so it asks `shears_dig`
/// instead of matching the shears item alone — left to the generic
/// `match_tool`, whose array form matches nothing, it dropped for no
/// tool at all and never asked the ability hook.
fn is_has_shears(c: &Value) -> bool {
    // Bedrock inline tables spell both the condition and the item bare;
    // canonicalise both through Horizon's `Identifier.parse` owner, as
    // the beehive arm below does for its block/held ids, so the
    // empty-namespace spellings (`:match_tool`, `:shears`) are the same
    // check instead of a second hand-rolled spelling list. A foreign
    // namespace is preserved and never matches.
    c["type"].as_str().is_some_and(|kind| {
        horizon_core::identifier::Identifier::borrowed_parse_parts(kind)
            == Some(("minecraft", "match_tool"))
    }) && has_shears_predicate(c)
}

/// The predicate half of `is_has_shears`, for a caller that already
/// canonicalised the condition type (`stock_condition`, per condition
/// of every roll) and must not parse it a second time.
fn has_shears_predicate(c: &Value) -> bool {
    // Borrowed parts, as in `stock_condition`: `parse_or_keep` allocated
    // a canonical `String` per listed item only to compare and drop it.
    let shears = |id: &str| {
        horizon_core::identifier::Identifier::borrowed_parse_parts(id)
            == Some(("minecraft", "shears"))
    };
    c["predicate"].as_object().is_some_and(|p| {
        p.len() == 1
            && match p.get("items") {
                Some(Value::String(id)) => shears(id),
                Some(Value::Array(ids)) => {
                    !ids.is_empty() && ids.iter().all(|id| id.as_str().is_some_and(shears))
                }
                _ => false,
            }
    })
}

/// Bedrock harmonization of `Block.dropFromBlockInteractLootTable` for a
/// beehive / bee nest (`BeehiveBlock.useItemOn` with shears): the vanilla
/// interact table rolled through this module's own root query, so its
/// `HAS_SHEARS` `match_tool` condition is answered by `stock_condition`
/// as the `shears_dig` ability and its `block_state_property` condition
/// reads the captured `honey_level`. No data bundle is loaded in the
/// Bedrock server, so the one vanilla table this arm rolls is carried
/// here; every other block-interact table would stay with the
/// loaded-catalog `interact_loot` roll, which is `#[cfg(test)]`-only
/// until a production caller wires a catalog. Returns `(item, count)` drops for the server
/// to spawn; empty unless `held` can shear and `honey_level` is 5.
/// The dispenser shears behaviour (`ShearsDispenseItemBehavior`) rolls
/// this same interact table on a full hive, so the server's dispenser
/// Shear arm calls this too — one owner for both harvest paths.
pub fn bedrock_beehive_interact_loot(
    block: &str,
    honey_level: i32,
    held: Option<&str>,
    seed: i64,
) -> Vec<(String, i32)> {
    // Bare Bedrock id or the vanilla namespace only: a foreign
    // `example:beehive` is a different block, not this table.
    // Canonicalise through Horizon's `Identifier.parse` owner, as
    // every other id boundary in this module does: the empty-namespace
    // spelling (`:beehive`) is the same vanilla block, not a foreign
    // one a hand-rolled split would reject. Borrowed parts, as in
    // `stock_condition`: `parse_or_keep` allocated a canonical
    // `String` per harvest only to match it here and lend it to the
    // context below, and the table id was a second `format!`
    // allocation; both spellings are fixed, so statics carry them.
    // The parts decide identically — bare/empty-namespace default to
    // `minecraft`, a foreign namespace is preserved, and an invalid
    // spelling (`minecraft:beehive:`) is `None`, never this table.
    let (block, id, table_index) =
        match horizon_core::identifier::Identifier::borrowed_parse_parts(block) {
            Some(("minecraft", "beehive")) => {
                ("minecraft:beehive", "minecraft:blocks/beehive", 0)
            }
            Some(("minecraft", "bee_nest")) => {
                ("minecraft:bee_nest", "minecraft:blocks/bee_nest", 1)
            }
            _ => return Vec::new(),
        };
    // The table's conditions can only pass at full honey with the
    // shears (see the doc above): its sole tool gate is `HAS_SHEARS`,
    // answered as `shears_dig` against the empty catalog below, whose
    // default passes only the vanilla shears in its bare,
    // empty-namespace or namespaced spelling (borrowed parts, as for
    // the block above — a foreign or invalid spelling is not the
    // shears). A not-full hive, an empty hand or any other held item
    // (the glass bottle of the honey-bottle path included) is an
    // empty roll, decided here instead of building the context,
    // properties, held stack and query frame only to roll it to
    // nothing. A level above vanilla's 0..=5 cap is still full, so
    // only `< 5` exits.
    if honey_level < 5
        || held.is_none_or(|item| {
            horizon_core::identifier::Identifier::borrowed_parse_parts(item)
                != Some(("minecraft", "shears"))
        })
    {
        return Vec::new();
    }
    // Built once, one table per block: this runs on every harvest
    // (hand and dispenser), and rebuilding the `json!` tree plus
    // `Items::empty()`'s maps and `Arc`s per call allocated both only
    // to roll this one fixed table and drop them. The roll only reads
    // the table and the empty catalog (`evaluate_named_root` takes
    // `&Value`, the context `&Items`), so sharing them changes no
    // outcome; the per-block table keeps each block's own
    // `block_state_property` condition.
    // Written in the engine's loaded-table dialect (`type` conditions,
    // `modifier` functions), as the catalog loader normalizes vanilla
    // `condition`/`function` keys to these before a roll.
    static TABLES: std::sync::OnceLock<[Value; 2]> = std::sync::OnceLock::new();
    static EMPTY_ITEMS: std::sync::OnceLock<Items> = std::sync::OnceLock::new();
    let table = &TABLES.get_or_init(|| {
        ["minecraft:beehive", "minecraft:bee_nest"].map(|block| {
            serde_json::json!({
                "pools": [{
                    "rolls": 1,
                    "entries": [{
                        "type": "minecraft:item",
                        "name": "minecraft:honeycomb",
                        "modifier": [{ "type": "minecraft:set_count", "count": 3 }],
                        "conditions": [
                            {
                                "type": "minecraft:block_state_property",
                                "block": block,
                                "properties": { "honey_level": "5" },
                            },
                            {
                                "type": "minecraft:match_tool",
                                "predicate": { "items": "minecraft:shears" },
                            },
                        ],
                    }],
                }],
            })
        })
    })[table_index];
    let items = EMPTY_ITEMS.get_or_init(Items::empty);
    // The gate above already decided the held item is the vanilla
    // shears in one of its spellings, so the held stack carries the
    // canonical id directly: `parse_or_keep` allocated a fresh
    // `String` per harvest only to spell `minecraft:shears` again.
    let held_stack = ItemStack::new("minecraft:shears", 1);
    let mut properties = horizon_world::chunk::BlockProperties::new();
    // Only a full hive reaches here (the `< 5` exit above; a state
    // above vanilla's 0..=5 cap is still full), so the captured
    // level the table's condition reads is always the cap.
    properties.insert("honey_level".to_owned(), "5".to_owned());
    let ctx = LootContext {
        // A root interact roll with no caller-supplied query parameters:
        // never inherit an outer roll's queried id/stack/tool frame.
        query: std::rc::Rc::new(horizon_world::loot::query::LootQuery::default()),
        items,
        block,
        properties: &properties,
        held: Some(&held_stack),
        killed_by_player: false,
        luck: 0.0,
        explosion_radius: None,
        this_entity: false,
        entity_levels: None,
        block_levels: None,
        target: None,
        interact_target: None,
        interact_actor: None,
        location: None,
        keep_empty: false,
    };
    ctx.evaluate_named_root(table, &mut horizon_core::random::LegacyRandom::new(seed), id)
    .into_iter()
    .filter(|stack| stack.count > 0)
    .map(|stack| (stack.item.to_string(), stack.count as i32))
    .collect()
}

#[cfg(test)]
mod bedrock_beehive_tests {
    use super::bedrock_beehive_interact_loot;

    #[test]
    fn shears_at_full_honey_drop_three_honeycomb() {
        for block in ["minecraft:beehive", "bee_nest"] {
            assert_eq!(
                bedrock_beehive_interact_loot(block, 5, Some("minecraft:shears"), 7),
                vec![("minecraft:honeycomb".to_owned(), 3)],
                "{block}"
            );
        }
        // Not full, wrong tool, empty hand, wrong block: no drop.
        assert!(bedrock_beehive_interact_loot(
            "minecraft:beehive", 4, Some("minecraft:shears"), 7
        )
        .is_empty());
        assert!(bedrock_beehive_interact_loot(
            "minecraft:beehive", 5, Some("minecraft:glass_bottle"), 7
        )
        .is_empty());
        assert!(bedrock_beehive_interact_loot("minecraft:beehive", 5, None, 7).is_empty());
        assert!(bedrock_beehive_interact_loot(
            "minecraft:stone", 5, Some("minecraft:shears"), 7
        )
        .is_empty());
        // A foreign namespace is a different block; a level above the
        // vanilla cap is still full; bare Bedrock held id still shears.
        assert!(bedrock_beehive_interact_loot(
            "example:beehive", 5, Some("minecraft:shears"), 7
        )
        .is_empty());
        assert_eq!(
            bedrock_beehive_interact_loot("beehive", 6, Some("shears"), 7),
            vec![("minecraft:honeycomb".to_owned(), 3)]
        );
        // Empty-namespace spellings are the same vanilla ids through
        // `Identifier.parse`, for block and held tool alike.
        assert_eq!(
            bedrock_beehive_interact_loot(":bee_nest", 5, Some(":shears"), 7),
            vec![("minecraft:honeycomb".to_owned(), 3)]
        );
    }

    /// `from_loot` canonicalises bare Bedrock ids (item, enchantment,
    /// potion) to the namespaced form, and keeps count/damage.
    #[test]
    fn from_loot_canonicalises_bare_bedrock_ids() {
        let stack = super::super::ItemStack::from_loot(&horizon_world::loot::LootStack {
            item: "shears".into(),
            count: 2,
            damage: 3,
            enchantments: vec![("unbreaking".into(), 2)],
            potion: Some("water".into()),
            map: false,
            exploration: None,
            ominous_amplifier: None,
            stew_effects: Vec::new(),
            names: vec![("custom_name".into(), serde_json::json!("Snip"))],
            components: Vec::new(),
        });
        assert_eq!(&*stack.item, "minecraft:shears");
        // The bare name id lands in the modelled field, not `other`.
        assert_eq!(
            stack.data().and_then(|d| d.custom_name_plain()),
            Some("Snip".to_owned())
        );
        assert_eq!((stack.count, stack.damage), (2, 3));
        assert!(
            stack
                .enchantments()
                .iter()
                .any(|(id, lvl)| &**id == "minecraft:unbreaking" && *lvl == 2),
            "{:?}",
            stack.enchantments()
        );
        assert_eq!(stack.potion(), Some("minecraft:water"));
    }

    #[test]
    fn has_shears_reads_bare_bedrock_spellings() {
        for c in [
            serde_json::json!({"type": "match_tool", "predicate": {"items": "shears"}}),
            serde_json::json!({"type": "minecraft:match_tool", "predicate": {"items": ["shears"]}}),
            serde_json::json!({"type": "minecraft:match_tool", "predicate": {"items": "minecraft:shears"}}),
            serde_json::json!({"type": ":match_tool", "predicate": {"items": ":shears"}}),
        ] {
            assert!(super::is_has_shears(&c), "{c}");
        }
        // A holder-set list repeating the shears under mixed spellings
        // is the same one-item set; any other entry (or none) is not.
        let repeated = serde_json::json!({"type": "minecraft:match_tool", "predicate": {"items": ["shears", ":shears", "minecraft:shears"]}});
        assert!(super::is_has_shears(&repeated));
        for items in [
            serde_json::json!(["minecraft:shears", "minecraft:stick"]),
            serde_json::json!([]),
        ] {
            let c = serde_json::json!({"type": "minecraft:match_tool", "predicate": {"items": items}});
            assert!(!super::is_has_shears(&c), "{c}");
        }
        let other = serde_json::json!({"type": "match_tool", "predicate": {"items": "example:shears"}});
        assert!(!super::is_has_shears(&other));
    }

    /// The catalog `interact_loot` roll carries the held tool, so a
    /// loaded beehive `block_interact` table's `HAS_SHEARS` gate passes
    /// with shears and fails empty-handed (it rolled tool-less before).
    #[test]
    fn interact_loot_held_tool_answers_has_shears() {
        use super::super::{BlockRegistry, BlockStateId, ItemStack, Items};
        use std::collections::HashMap;
        use std::sync::Arc;
        let registry = BlockRegistry::from_facts_json(
            &br#"{"defaults":{"minecraft:beehive":0},"states":[["beehive",false,false,"","minecraft:beehive"]]}"#[..],
        )
        .unwrap();
        let mut items = Items::for_tests(HashMap::new());
        items.loot = Arc::new(
            [(
                "minecraft:blocks/beehive".into(),
                serde_json::json!({"pools": [{
                    "rolls": 1,
                    "entries": [{
                        "type": "minecraft:item",
                        "name": "minecraft:honeycomb",
                        "modifier": [{ "type": "minecraft:set_count", "count": 3 }],
                        "conditions": [{
                            "type": "minecraft:match_tool",
                            "predicate": { "items": "minecraft:shears" },
                        }],
                    }],
                }]}),
            )]
            .into_iter()
            .collect(),
        );
        let shears = ItemStack::new("minecraft:shears", 1);
        for (held, expected) in [(Some(&shears), 1), (None, 0)] {
            let drops = items.interact_loot(
                "minecraft:blocks/beehive",
                &registry,
                BlockStateId(0),
                held,
                &mut horizon_core::random::LegacyRandom::new(7),
                &mut crate::random_sequences::RandomSequences::default(),
                7,
            );
            assert_eq!(drops.len(), expected, "expected={expected}");
            if expected == 1 {
                assert_eq!((&*drops[0].item, drops[0].count), ("minecraft:honeycomb", 3));
            }
        }
    }

    /// A roll carrying no held stack still answers `HAS_SHEARS` from the
    /// shared query's retained tool (the world evaluator's behaviour);
    /// a held non-shears stack wins over that retained tool.
    #[test]
    fn interact_loot_query_tool_answers_has_shears() {
        use super::super::{BlockRegistry, BlockStateId, ItemStack, Items};
        use std::collections::HashMap;
        use std::rc::Rc;
        use std::sync::Arc;
        let registry = BlockRegistry::from_facts_json(
            &br#"{"defaults":{"minecraft:beehive":0},"states":[["beehive",false,false,"","minecraft:beehive"]]}"#[..],
        )
        .unwrap();
        let mut items = Items::for_tests(HashMap::new());
        items.loot = Arc::new(
            [(
                "minecraft:blocks/beehive".into(),
                serde_json::json!({"pools": [{
                    "rolls": 1,
                    "entries": [{
                        "type": "minecraft:item",
                        "name": "minecraft:honeycomb",
                        "modifier": [{ "type": "minecraft:set_count", "count": 3 }],
                        "conditions": [{
                            "type": "minecraft:match_tool",
                            "predicate": { "items": "minecraft:shears" },
                        }],
                    }],
                }]}),
            )]
            .into_iter()
            .collect(),
        );
        let query = Rc::new(horizon_world::loot::query::LootQuery::new(
            None,
            Some(horizon_world::loot::LootStack {
                item: "shears".into(),
                count: 1,
                damage: 0,
                enchantments: Vec::new(),
                potion: None,
                map: false,
                exploration: None,
                ominous_amplifier: None,
                stew_effects: Vec::new(),
                names: Vec::new(),
                components: Vec::new(),
            }),
        ));
        let stick = ItemStack::new("minecraft:stick", 1);
        // A supplied empty held stack is this roll's TOOL (vanilla's
        // empty `LootParams.TOOL`): it must not resurrect the retained
        // query shears, exactly as a held stick supersedes them.
        let empty_shears = ItemStack::new("minecraft:shears", 0);
        let air = ItemStack::new("minecraft:air", 1);
        for (held, expected) in [
            (None, 1),
            (Some(&stick), 0),
            (Some(&empty_shears), 0),
            (Some(&air), 0),
        ] {
            let drops = horizon_world::loot::query::with_query(query.clone(), || {
                items.interact_loot(
                    "minecraft:blocks/beehive",
                    &registry,
                    BlockStateId(0),
                    held,
                    &mut horizon_core::random::LegacyRandom::new(7),
                    &mut crate::random_sequences::RandomSequences::default(),
                    7,
                )
            });
            assert_eq!(drops.len(), expected, "expected={expected}");
        }
    }

    /// Bare Bedrock spellings of the table id and its `random_sequence`
    /// resolve to the canonical catalog key and the canonical sequence
    /// stream, not a missed lookup and a second divergent stream.
    #[test]
    fn interact_loot_bare_ids_meet_canonical_table_and_sequence() {
        use super::super::{BlockRegistry, BlockStateId, Items};
        use std::collections::HashMap;
        use std::sync::Arc;
        let registry = BlockRegistry::from_facts_json(
            &br#"{"defaults":{"minecraft:beehive":0},"states":[["beehive",false,false,"","minecraft:beehive"]]}"#[..],
        )
        .unwrap();
        let mut items = Items::for_tests(HashMap::new());
        items.loot = Arc::new(
            [(
                "minecraft:blocks/beehive".into(),
                serde_json::json!({
                    "random_sequence": "blocks/beehive",
                    "pools": [{
                        "rolls": 1,
                        "entries": [{
                            "type": "minecraft:item",
                            "name": "minecraft:honeycomb",
                            "modifier": [{ "type": "minecraft:set_count", "count": 3 }],
                        }],
                    }],
                }),
            )]
            .into_iter()
            .collect(),
        );
        let mut sequences = crate::random_sequences::RandomSequences::default();
        let drops = items.interact_loot(
            "blocks/beehive",
            &registry,
            BlockStateId(0),
            None,
            &mut horizon_core::random::LegacyRandom::new(7),
            &mut sequences,
            7,
        );
        assert_eq!(drops.len(), 1);
        assert_eq!((&*drops[0].item, drops[0].count), ("minecraft:honeycomb", 3));
        let snapshot = sequences.to_snapshot_text();
        assert!(
            snapshot.contains("\nminecraft:blocks/beehive "),
            "{snapshot}"
        );
        assert!(!snapshot.contains("\nblocks/beehive "), "{snapshot}");
    }

    /// The native context's tool is canonicalised on both paths: a bare
    /// Bedrock held stack (and its bare enchantment ids), and a bare
    /// retained query tool, reach a mod's hook as `minecraft:` ids —
    /// the world evaluator's native context never carries the bare
    /// spelling. A foreign namespace is preserved.
    #[test]
    fn native_context_tool_canonicalises_bare_bedrock_ids() {
        use super::super::{ItemStack, Items, LootContext};
        use std::rc::Rc;
        let items = Items::empty();
        let properties = horizon_world::chunk::BlockProperties::new();
        let mut held = ItemStack::new("shears", 1);
        held.set_crafting_enchantments(vec![("unbreaking".into(), 2)]);
        let mut query = horizon_world::loot::query::LootQuery::default();
        query.tool = Some(horizon_world::loot::LootStack {
            item: "example:clippers".into(),
            count: 1,
            damage: 0,
            enchantments: vec![("silk_touch".into(), 1)],
            potion: None,
            map: false,
            exploration: None,
            ominous_amplifier: None,
            stew_effects: Vec::new(),
            names: Vec::new(),
            components: Vec::new(),
        });
        let query = Rc::new(query);
        for (held, item, enchantments) in [
            (
                Some(&held),
                "minecraft:shears",
                vec![("minecraft:unbreaking".to_owned(), 2)],
            ),
            (
                None,
                "example:clippers",
                vec![("minecraft:silk_touch".to_owned(), 1)],
            ),
        ] {
            let ctx = LootContext {
                query: query.clone(),
                items: &items,
                block: "minecraft:beehive",
                properties: &properties,
                held,
                killed_by_player: false,
                luck: 0.0,
                explosion_radius: None,
                this_entity: false,
                entity_levels: None,
                block_levels: None,
                target: None,
                interact_target: None,
                interact_actor: None,
                location: None,
                keep_empty: false,
            };
            let tool = ctx
                .native_loot_context(&mut horizon_core::random::LegacyRandom::new(7))
                .tool
                .expect("tool");
            assert_eq!(tool.item, item);
            assert_eq!(tool.enchantments, enchantments);
        }
        // A supplied empty held stack supersedes the retained query
        // tool here too: the mod hook sees no tool, not the query's.
        let empty = ItemStack::new("minecraft:shears", 0);
        let ctx = LootContext {
            query: query.clone(),
            items: &items,
            block: "minecraft:beehive",
            properties: &properties,
            held: Some(&empty),
            killed_by_player: false,
            luck: 0.0,
            explosion_radius: None,
            this_entity: false,
            entity_levels: None,
            block_levels: None,
            target: None,
            interact_target: None,
            interact_actor: None,
            location: None,
            keep_empty: false,
        };
        assert!(
            ctx.native_loot_context(&mut horizon_core::random::LegacyRandom::new(7))
                .tool
                .is_none()
        );
    }

    /// Empty-namespace spellings reach the same owners as the bare and
    /// namespaced ones: a `:can_item_perform_ability` condition is
    /// answered by `stock_condition` (not the mod-kind hook), and a
    /// held `:air` stack is the empty hand, so it answers no ability.
    #[test]
    fn empty_namespace_condition_and_air_held() {
        use super::super::{BlockRegistry, BlockStateId, ItemStack, Items};
        use std::collections::HashMap;
        use std::sync::Arc;
        let registry = BlockRegistry::from_facts_json(
            &br#"{"defaults":{"minecraft:beehive":0},"states":[["beehive",false,false,"","minecraft:beehive"]]}"#[..],
        )
        .unwrap();
        let mut items = Items::for_tests(HashMap::new());
        items.loot = Arc::new(
            [(
                "minecraft:blocks/beehive".into(),
                serde_json::json!({"pools": [{
                    "rolls": 1,
                    "entries": [{
                        "type": "minecraft:item",
                        "name": "minecraft:honeycomb",
                        "modifier": [{ "type": "minecraft:set_count", "count": 3 }],
                        "conditions": [{
                            "type": ":can_item_perform_ability",
                            "ability": "shears_dig",
                        }],
                    }],
                }]}),
            )]
            .into_iter()
            .collect(),
        );
        let shears = ItemStack::new(":shears", 1);
        let air = ItemStack::new(":air", 1);
        for (held, expected) in [(Some(&shears), 1), (Some(&air), 0), (None, 0)] {
            let drops = items.interact_loot(
                "minecraft:blocks/beehive",
                &registry,
                BlockStateId(0),
                held,
                &mut horizon_core::random::LegacyRandom::new(7),
                &mut crate::random_sequences::RandomSequences::default(),
                7,
            );
            assert_eq!(drops.len(), expected, "expected={expected}");
        }
    }

    /// A directly-assigned (pub-field) bare queried stack reaches the
    /// native context canonicalised — item, name-component and
    /// exploration ids alike — not as a second bare spelling.
    #[test]
    fn native_context_queried_stack_canonicalises_bare_bedrock_ids() {
        use super::super::{Items, LootContext};
        use std::rc::Rc;
        let items = Items::empty();
        let properties = horizon_world::chunk::BlockProperties::new();
        let mut query = horizon_world::loot::query::LootQuery::default();
        query.queried_stack = Some(horizon_world::loot::LootStack {
            item: "filled_map".into(),
            count: 1,
            damage: 0,
            enchantments: Vec::new(),
            potion: None,
            map: true,
            exploration: Some(Box::new(horizon_world::loot::ExplorationMap {
                destination: "#on_treasure_maps".into(),
                decoration: "mansion".into(),
                zoom: 2,
                search_radius: 50,
                skip_existing_chunks: true,
            })),
            ominous_amplifier: None,
            stew_effects: Vec::new(),
            names: vec![("custom_name".into(), serde_json::json!("Map"))],
            components: Vec::new(),
        });
        let ctx = LootContext {
            query: Rc::new(query),
            items: &items,
            block: "minecraft:beehive",
            properties: &properties,
            held: None,
            killed_by_player: false,
            luck: 0.0,
            explosion_radius: None,
            this_entity: false,
            entity_levels: None,
            block_levels: None,
            target: None,
            interact_target: None,
            interact_actor: None,
            location: None,
            keep_empty: false,
        };
        let stack = ctx
            .native_loot_context(&mut horizon_core::random::LegacyRandom::new(7))
            .queried_stack
            .expect("queried stack");
        assert_eq!(stack.item, "minecraft:filled_map");
        assert_eq!(stack.names[0].0, "minecraft:custom_name");
        let map = stack.exploration.expect("exploration");
        assert_eq!(map.destination, "minecraft:on_treasure_maps");
        assert_eq!(map.decoration, "minecraft:mansion");
        // A doubled `#` is not the tag marker: invalid, kept verbatim.
        let mut bad = horizon_world::loot::LootStack {
            item: "filled_map".into(),
            count: 1,
            damage: 0,
            enchantments: Vec::new(),
            potion: None,
            map: true,
            exploration: Some(Box::new(horizon_world::loot::ExplorationMap {
                destination: "##on_treasure_maps".into(),
                decoration: "mansion".into(),
                zoom: 2,
                search_radius: 50,
                skip_existing_chunks: true,
            })),
            ominous_amplifier: None,
            stew_effects: Vec::new(),
            names: Vec::new(),
            components: Vec::new(),
        };
        bad = super::canonical_loot_stack(&bad);
        assert_eq!(
            bad.exploration.expect("exploration").destination,
            "##on_treasure_maps"
        );
    }

    /// A retained query tool that is an empty stack (count 0, or air)
    /// is no tool, exactly as a held one: it answers no
    /// `can_item_perform_ability` and the native context carries none.
    #[test]
    fn retained_empty_query_tool_is_no_tool() {
        use super::super::{Items, LootContext};
        use std::rc::Rc;
        let items = Items::empty();
        let properties = horizon_world::chunk::BlockProperties::new();
        for (item, count) in [("minecraft:shears", 0), (":air", 1)] {
            let mut query = horizon_world::loot::query::LootQuery::default();
            query.tool = Some(horizon_world::loot::LootStack {
                item: item.into(),
                count,
                damage: 0,
                enchantments: Vec::new(),
                potion: None,
                map: false,
                exploration: None,
                ominous_amplifier: None,
                stew_effects: Vec::new(),
                names: Vec::new(),
                components: Vec::new(),
            });
            let ctx = LootContext {
                query: Rc::new(query),
                items: &items,
                block: "minecraft:beehive",
                properties: &properties,
                held: None,
                killed_by_player: false,
                luck: 0.0,
                explosion_radius: None,
                this_entity: false,
                entity_levels: None,
                block_levels: None,
                target: None,
                interact_target: None,
                interact_actor: None,
                location: None,
                keep_empty: false,
            };
            let c = serde_json::json!({
                "type": "neoforge:can_item_perform_ability",
                "ability": "shears_dig",
            });
            assert_eq!(ctx.stock_condition(&c), Some(false), "{item} x{count}");
            assert!(
                ctx.native_loot_context(&mut horizon_core::random::LegacyRandom::new(7))
                    .tool
                    .is_none(),
                "{item} x{count}"
            );
        }
    }

    /// Mixed bare/namespaced spellings of one enchantment are one
    /// `ItemEnchantments` entry: the later level wins (not the first,
    /// as a duplicate list read back), levels cap at 255, and a
    /// non-positive level removes the entry — on the queried-stack
    /// and native-tool paths alike.
    #[test]
    fn canonical_enchantments_merge_mixed_spellings() {
        let stack = super::canonical_loot_stack(&horizon_world::loot::LootStack {
            item: "shears".into(),
            count: 1,
            damage: 0,
            enchantments: vec![
                ("unbreaking".into(), 1),
                ("minecraft:unbreaking".into(), 5),
                ("sharpness".into(), 300),
                ("mending".into(), 1),
                (":mending".into(), 0),
                ("example:curse".into(), 2),
            ],
            potion: None,
            map: false,
            exploration: None,
            ominous_amplifier: None,
            stew_effects: Vec::new(),
            names: Vec::new(),
            components: Vec::new(),
        });
        assert_eq!(
            stack.enchantments,
            vec![
                ("minecraft:unbreaking".to_owned(), 5),
                ("minecraft:sharpness".to_owned(), 255),
                ("example:curse".to_owned(), 2),
            ]
        );
        // `from_loot` carries the merged entry, not both spellings.
        let converted = super::super::ItemStack::from_loot(&stack);
        assert_eq!(
            converted
                .enchantments()
                .iter()
                .map(|(id, lvl)| (&**id, *lvl))
                .collect::<Vec<_>>(),
            vec![
                ("minecraft:unbreaking", 5),
                ("minecraft:sharpness", 255),
                ("example:curse", 2),
            ]
        );
        let tool = super::loot_tool(
            "shears",
            [("unbreaking", 1), ("minecraft:unbreaking", 3)].into_iter(),
        );
        assert_eq!(
            tool.enchantments,
            vec![("minecraft:unbreaking".to_owned(), 3)]
        );
    }

    /// Mixed spellings of one name component are one component-map
    /// entry: the later `set_name` text wins, at the later position,
    /// while a distinct name component and a foreign namespace remain.
    #[test]
    fn canonical_names_merge_mixed_spellings() {
        let stack = super::canonical_loot_stack(&horizon_world::loot::LootStack {
            item: "shears".into(),
            count: 1,
            damage: 0,
            enchantments: Vec::new(),
            potion: None,
            map: false,
            exploration: None,
            ominous_amplifier: None,
            stew_effects: Vec::new(),
            names: vec![
                ("custom_name".into(), serde_json::json!("First")),
                ("item_name".into(), serde_json::json!("Base")),
                (":custom_name".into(), serde_json::json!("Second")),
                ("example:custom_name".into(), serde_json::json!("Foreign")),
                ("minecraft:custom_name".into(), serde_json::json!("Last")),
            ],
            components: Vec::new(),
        });
        assert_eq!(
            stack.names,
            vec![
                (
                    "minecraft:item_name".to_owned(),
                    serde_json::json!("Base")
                ),
                (
                    "example:custom_name".to_owned(),
                    serde_json::json!("Foreign")
                ),
                (
                    "minecraft:custom_name".to_owned(),
                    serde_json::json!("Last")
                ),
            ]
        );
        // `from_loot` carries the merged entry's text, not the first.
        let converted = super::super::ItemStack::from_loot(&stack);
        assert_eq!(
            converted.data().and_then(|d| d.custom_name_plain()),
            Some("Last".to_owned())
        );
    }

    /// A catalog that stored the block table under the bare Bedrock
    /// key (`blocks/beehive`) still drops: `block_loot_table` finds
    /// it through the bare-key fallback, so the roll must read it
    /// through that same owner instead of missing it with a direct
    /// canonical-id lookup.
    #[test]
    fn block_drops_raw_reads_bare_catalog_key() {
        use super::super::{BlockLootRoll, BlockRegistry, BlockStateId, Items};
        use std::collections::HashMap;
        use std::sync::Arc;
        let registry = BlockRegistry::from_facts_json(
            &br#"{"defaults":{"minecraft:beehive":0},"states":[["beehive",false,false,"","minecraft:beehive"]]}"#[..],
        )
        .unwrap();
        let mut items = Items::for_tests(HashMap::new());
        items.loot = Arc::new(
            [(
                "blocks/beehive".into(),
                serde_json::json!({"pools": [{
                    "rolls": 1,
                    "entries": [{
                        "type": "minecraft:item",
                        "name": "minecraft:honeycomb",
                        "modifier": [{ "type": "minecraft:set_count", "count": 3 }],
                    }],
                }]}),
            )]
            .into_iter()
            .collect(),
        );
        let drops = items.block_drops_raw(
            &registry,
            BlockStateId(0),
            BlockLootRoll::default(),
            &mut horizon_core::random::LegacyRandom::new(7),
            None,
        );
        assert_eq!(drops.len(), 1);
        assert_eq!((&*drops[0].item, drops[0].count), ("minecraft:honeycomb", 3));
    }

    /// A catalog that stored the interact table under the bare Bedrock
    /// key (`blocks/beehive`) still drops when the caller spells the
    /// id qualified or empty-namespace, not only when it spells it
    /// bare: the roll reads through the parent's table owner, as
    /// `block_drops_raw` does, instead of missing the bare key with a
    /// direct canonical-id lookup.
    #[test]
    fn interact_loot_reads_bare_catalog_key_for_qualified_id() {
        use super::super::{BlockRegistry, BlockStateId, Items};
        use std::collections::HashMap;
        use std::sync::Arc;
        let registry = BlockRegistry::from_facts_json(
            &br#"{"defaults":{"minecraft:beehive":0},"states":[["beehive",false,false,"","minecraft:beehive"]]}"#[..],
        )
        .unwrap();
        let mut items = Items::for_tests(HashMap::new());
        items.loot = Arc::new(
            [(
                "blocks/beehive".into(),
                serde_json::json!({"pools": [{
                    "rolls": 1,
                    "entries": [{
                        "type": "minecraft:item",
                        "name": "minecraft:honeycomb",
                        "modifier": [{ "type": "minecraft:set_count", "count": 3 }],
                    }],
                }]}),
            )]
            .into_iter()
            .collect(),
        );
        for id in ["minecraft:blocks/beehive", ":blocks/beehive", "blocks/beehive"] {
            let drops = items.interact_loot(
                id,
                &registry,
                BlockStateId(0),
                None,
                &mut horizon_core::random::LegacyRandom::new(7),
                &mut crate::random_sequences::RandomSequences::default(),
                7,
            );
            assert_eq!(drops.len(), 1, "{id}");
            assert_eq!(
                (&*drops[0].item, drops[0].count),
                ("minecraft:honeycomb", 3),
                "{id}"
            );
        }
        // A foreign namespace is a different table: no bare fallback.
        let drops = items.interact_loot(
            "example:blocks/beehive",
            &registry,
            BlockStateId(0),
            None,
            &mut horizon_core::random::LegacyRandom::new(7),
            &mut crate::random_sequences::RandomSequences::default(),
            7,
        );
        assert!(drops.is_empty());
    }

    /// A component patch's bare removal entry (`!custom_name`,
    /// `!:item_name`) canonicalises under its `!`, so it removes the
    /// namespaced component instead of standing beside it as an
    /// invalid key that clears nothing; a foreign namespace is
    /// preserved and a doubled `!` is kept verbatim.
    #[test]
    fn canonical_components_canonicalise_bare_removal_ids() {
        let empty = || Some(horizon_core::nbt::Tag::Compound(Default::default()));
        let stack = super::canonical_loot_stack(&horizon_world::loot::LootStack {
            item: "shears".into(),
            count: 1,
            damage: 0,
            enchantments: Vec::new(),
            potion: None,
            map: false,
            exploration: None,
            ominous_amplifier: None,
            stew_effects: Vec::new(),
            names: vec![("custom_name".into(), serde_json::json!("Snip"))],
            components: vec![
                ("!custom_name".into(), empty()),
                ("!:item_name".into(), empty()),
                ("!example:custom_name".into(), empty()),
                ("!!custom_name".into(), empty()),
            ],
        });
        assert_eq!(
            stack
                .components
                .iter()
                .map(|(id, _)| id.as_str())
                .collect::<Vec<_>>(),
            vec![
                "!minecraft:custom_name",
                "!minecraft:item_name",
                "!example:custom_name",
                "!!custom_name",
            ]
        );
        // The removal lands on the modelled name the same stack set:
        // `from_loot` carries no custom name, not "Snip" beside a
        // bare removal key.
        let converted = super::super::ItemStack::from_loot(&stack);
        assert_eq!(converted.data().and_then(|d| d.custom_name_plain()), None);
    }

    /// A directly-assigned ominous-bottle amplifier outside the byte
    /// component's 0..=255 range is clamped by canonicalisation, as
    /// `apply_loot` already clamps it on the `from_loot` path, so a
    /// mod hook never sees a level no vanilla stack can carry; an
    /// in-range level and an absent amplifier pass through unchanged.
    #[test]
    fn canonical_ominous_amplifier_clamps_to_byte_range() {
        let stack = |amplifier| horizon_world::loot::LootStack {
            item: "ominous_bottle".into(),
            count: 1,
            damage: 0,
            enchantments: Vec::new(),
            potion: None,
            map: false,
            exploration: None,
            ominous_amplifier: amplifier,
            stew_effects: Vec::new(),
            names: Vec::new(),
            components: Vec::new(),
        };
        for (assigned, expected) in [
            (Some(300), Some(255)),
            (Some(-1), Some(0)),
            (Some(3), Some(3)),
            (None, None),
        ] {
            assert_eq!(
                super::canonical_loot_stack(&stack(assigned)).ominous_amplifier,
                expected,
                "{assigned:?}"
            );
        }
    }

    /// A held enchanted book's levels live in `stored_enchantments`:
    /// the native context's tool carries them, as `loot_of` (the
    /// `stock_condition` ability hook's stack) and a retained query
    /// tool built from the same stack do — reading the plain
    /// `enchantments` component showed the mod hook an unenchanted
    /// book.
    #[test]
    fn native_context_tool_reads_enchanted_book_stored_levels() {
        use super::super::{ItemStack, Items, LootContext};
        use std::rc::Rc;
        let items = Items::empty();
        let properties = horizon_world::chunk::BlockProperties::new();
        let mut held = ItemStack::new("minecraft:enchanted_book", 1);
        held.set_crafting_enchantments(vec![("sharpness".into(), 5)]);
        assert!(held.enchantments().is_empty());
        let ctx = LootContext {
            query: Rc::new(horizon_world::loot::query::LootQuery::default()),
            items: &items,
            block: "minecraft:beehive",
            properties: &properties,
            held: Some(&held),
            killed_by_player: false,
            luck: 0.0,
            explosion_radius: None,
            this_entity: false,
            entity_levels: None,
            block_levels: None,
            target: None,
            interact_target: None,
            interact_actor: None,
            location: None,
            keep_empty: false,
        };
        let tool = ctx
            .native_loot_context(&mut horizon_core::random::LegacyRandom::new(7))
            .tool
            .expect("tool");
        assert_eq!(tool.item, "minecraft:enchanted_book");
        assert_eq!(
            tool.enchantments,
            vec![("minecraft:sharpness".to_owned(), 5)]
        );
    }

    /// A directly-assigned negative count or damage is floored at 0
    /// by canonicalisation, as `apply_loot` already floors both on
    /// the `from_loot` path, so a mod hook never sees a stack no
    /// vanilla stack can carry; a legitimate over-max-stack count
    /// and an in-range damage pass through unchanged.
    #[test]
    fn canonical_count_and_damage_floor_at_zero() {
        let stack = |count, damage| horizon_world::loot::LootStack {
            item: "shears".into(),
            count,
            damage,
            enchantments: Vec::new(),
            potion: None,
            map: false,
            exploration: None,
            ominous_amplifier: None,
            stew_effects: Vec::new(),
            names: Vec::new(),
            components: Vec::new(),
        };
        for (assigned, expected) in [
            ((-3, -2), (0, 0)),
            ((0, 0), (0, 0)),
            ((100, 7), (100, 7)),
        ] {
            let canonical = super::canonical_loot_stack(&stack(assigned.0, assigned.1));
            assert_eq!(
                (canonical.count, canonical.damage),
                expected,
                "{assigned:?}"
            );
            // `from_loot` agrees with the canonicalised stack, not
            // with the negative values as assigned.
            let converted = super::super::ItemStack::from_loot(&stack(assigned.0, assigned.1));
            assert_eq!(
                (converted.count, converted.damage),
                (expected.0 as u32, expected.1 as u32),
                "{assigned:?}"
            );
        }
    }

    /// `stock_condition` decides from the canonical type alone, without
    /// rewriting the condition value first: the bare and
    /// empty-namespace spellings of both stock conditions answer as
    /// the namespaced ones do, `HAS_SHEARS` still asks `shears_dig`,
    /// and a bare non-stock condition (or a foreign stock spelling)
    /// still falls through unanswered instead of being claimed here.
    #[test]
    fn stock_condition_spellings_answer_without_rewrite() {
        use super::super::{ItemStack, Items, LootContext};
        use std::rc::Rc;
        let items = Items::empty();
        let properties = horizon_world::chunk::BlockProperties::new();
        let held = ItemStack::new("minecraft:shears", 1);
        let query = horizon_world::loot::query::LootQuery::default();
        query.set_id("minecraft:blocks/beehive");
        let ctx = LootContext {
            query: Rc::new(query),
            items: &items,
            block: "minecraft:beehive",
            properties: &properties,
            held: Some(&held),
            killed_by_player: false,
            luck: 0.0,
            explosion_radius: None,
            this_entity: false,
            entity_levels: None,
            block_levels: None,
            target: None,
            interact_target: None,
            interact_actor: None,
            location: None,
            keep_empty: false,
        };
        for kind in [
            "loot_table_id",
            ":loot_table_id",
            "minecraft:loot_table_id",
            "neoforge:loot_table_id",
        ] {
            let c = serde_json::json!({
                "type": kind,
                "loot_table_id": "blocks/beehive",
            });
            assert_eq!(ctx.stock_condition(&c), Some(true), "{kind}");
        }
        for kind in [
            "can_item_perform_ability",
            ":can_item_perform_ability",
            "minecraft:can_item_perform_ability",
            "neoforge:can_item_perform_ability",
        ] {
            let c = serde_json::json!({
                "type": kind,
                "ability": "shears_dig",
            });
            assert_eq!(ctx.stock_condition(&c), Some(true), "{kind}");
        }
        let shears = serde_json::json!({
            "type": ":match_tool",
            "predicate": { "items": ":shears" },
        });
        assert_eq!(ctx.stock_condition(&shears), Some(true));
        for c in [
            serde_json::json!({ "type": "random_chance", "chance": 1.0 }),
            serde_json::json!({ "type": ":random_chance", "chance": 1.0 }),
            serde_json::json!({
                "type": "example:loot_table_id",
                "loot_table_id": "blocks/beehive",
            }),
            serde_json::json!({ "type": "match_tool", "predicate": { "items": "stick" } }),
            // Invalid spellings of a stock type are not that condition:
            // the borrowed-parts decision must reject exactly what the
            // owned canonicalisation kept verbatim (a refused `..`
            // namespace, a trailing/second `:`, an uppercase namespace),
            // never guess them into the stock arm.
            serde_json::json!({
                "type": "..:loot_table_id",
                "loot_table_id": "blocks/beehive",
            }),
            serde_json::json!({
                "type": "minecraft:loot_table_id:",
                "loot_table_id": "blocks/beehive",
            }),
            serde_json::json!({
                "type": "minecraft::can_item_perform_ability",
                "ability": "shears_dig",
            }),
            serde_json::json!({
                "type": "MINECRAFT:can_item_perform_ability",
                "ability": "shears_dig",
            }),
            // Likewise an invalid shears spelling in the predicate is
            // not `HAS_SHEARS`, so it asks no ability here.
            serde_json::json!({
                "type": "minecraft:match_tool",
                "predicate": { "items": "minecraft:shears:" },
            }),
            serde_json::json!({
                "type": "minecraft:match_tool",
                "predicate": { "items": ["shears", "..:shears"] },
            }),
        ] {
            assert_eq!(ctx.stock_condition(&c), None, "{c}");
        }
    }

    /// Repeated harvests share the cached per-block tables and empty
    /// catalog: interleaving beehive and bee-nest rolls (with a
    /// failing roll between) drops the same three honeycomb every
    /// time, so neither block's condition leaks into the other's
    /// table and no roll consumes or mutates the shared state.
    #[test]
    fn beehive_interact_loot_repeated_calls_share_cached_tables() {
        for _ in 0..3 {
            for block in ["minecraft:beehive", "bee_nest", ":beehive"] {
                assert_eq!(
                    bedrock_beehive_interact_loot(block, 5, Some("shears"), 7),
                    vec![("minecraft:honeycomb".to_owned(), 3)],
                    "{block}"
                );
            }
            assert!(
                bedrock_beehive_interact_loot("minecraft:bee_nest", 4, Some("shears"), 7)
                    .is_empty()
            );
            assert!(
                bedrock_beehive_interact_loot("minecraft:beehive", 5, None, 7).is_empty()
            );
        }
    }

    /// In-place canonicalisation reuses the owned allocation for an
    /// already-canonical (or invalid, or foreign) id — the clone's
    /// string is kept, not replaced by a fresh `parse_or_keep` one —
    /// while a defaulted namespace still rewrites to exactly
    /// `parse_or_keep`'s outcome, in the enchantment/name merges and
    /// across a whole stack (removal base and `#` destination
    /// included) alike.
    #[test]
    fn canonicalise_id_reuses_allocation_and_matches_parse_or_keep() {
        for (assigned, expected, reused) in [
            ("minecraft:shears", "minecraft:shears", true),
            ("example:clippers", "example:clippers", true),
            ("minecraft:shears:", "minecraft:shears:", true),
            ("shears", "minecraft:shears", false),
            (":shears", "minecraft:shears", false),
            ("", "minecraft:", false),
        ] {
            let mut id = assigned.to_owned();
            let ptr = id.as_ptr();
            super::canonicalise_id(&mut id);
            assert_eq!(id, expected, "{assigned}");
            assert_eq!(
                id,
                horizon_core::identifier::parse_or_keep(assigned),
                "{assigned}"
            );
            if reused {
                assert_eq!(id.as_ptr(), ptr, "{assigned}");
            }
        }
        // The merge keeps the first entry's allocation when a later
        // bare spelling replaces its level in place.
        let first = "minecraft:unbreaking".to_owned();
        let ptr = first.as_ptr();
        let merged = super::canonical_enchantments(vec![
            (first, 1),
            ("unbreaking".into(), 5),
            ("sharpness".into(), 300),
            ("mending".into(), 0),
        ]);
        assert_eq!(
            merged,
            vec![
                ("minecraft:unbreaking".to_owned(), 5),
                ("minecraft:sharpness".to_owned(), 255),
            ]
        );
        assert_eq!(merged[0].0.as_ptr(), ptr);
        let name = "minecraft:custom_name".to_owned();
        let ptr = name.as_ptr();
        let names = super::canonical_names(vec![(name, serde_json::json!("Snip"))]);
        assert_eq!(names[0].0.as_ptr(), ptr);
        // Whole stack: already-canonical removal base and `#`
        // destination pass through unchanged, bare ids canonicalise.
        let stack = super::canonical_loot_stack(&horizon_world::loot::LootStack {
            item: "minecraft:shears".into(),
            count: 1,
            damage: 0,
            enchantments: Vec::new(),
            potion: Some("water".into()),
            map: true,
            exploration: Some(Box::new(horizon_world::loot::ExplorationMap {
                destination: "#minecraft:on_treasure_maps".into(),
                decoration: "mansion".into(),
                zoom: 2,
                search_radius: 50,
                skip_existing_chunks: true,
            })),
            ominous_amplifier: None,
            stew_effects: vec![("poison".into(), 100), ("minecraft:speed".into(), 50)],
            names: Vec::new(),
            components: vec![
                ("!minecraft:custom_name".into(), None),
                ("item_name".into(), None),
                ("!!custom_name".into(), None),
            ],
        });
        assert_eq!(stack.potion.as_deref(), Some("minecraft:water"));
        assert_eq!(
            stack.stew_effects,
            vec![
                ("minecraft:poison".to_owned(), 100),
                ("minecraft:speed".to_owned(), 50),
            ]
        );
        assert_eq!(
            stack
                .components
                .iter()
                .map(|(id, _)| id.as_str())
                .collect::<Vec<_>>(),
            vec![
                "!minecraft:custom_name",
                "minecraft:item_name",
                "!!custom_name",
            ]
        );
        let map = stack.exploration.expect("exploration");
        assert_eq!(map.destination, "minecraft:on_treasure_maps");
        assert_eq!(map.decoration, "minecraft:mansion");
    }

    /// The allocation-free borrowed-parts decisions agree with the
    /// owned canonicalisation they replaced: an invalid or foreign
    /// spelling is never guessed into the vanilla id. A held/retained
    /// `minecraft:air:` or `example:air` stack is a (useless) tool,
    /// not the empty hand, while every air spelling is no tool; an
    /// invalid beehive spelling drops nothing at full honey; and the
    /// not-full/empty-hand early exit stays empty even below zero.
    #[test]
    fn borrowed_parts_decisions_reject_invalid_spellings() {
        use super::super::{ItemStack, Items, LootContext};
        use std::rc::Rc;
        let items = Items::empty();
        let properties = horizon_world::chunk::BlockProperties::new();
        for (item, is_tool) in [
            ("air", false),
            (":air", false),
            ("minecraft:air", false),
            ("minecraft:air:", true),
            ("example:air", true),
        ] {
            let held = ItemStack::new(item, 1);
            for held in [Some(&held), None] {
                let mut query = horizon_world::loot::query::LootQuery::default();
                query.tool = Some(horizon_world::loot::LootStack {
                    item: item.into(),
                    count: 1,
                    damage: 0,
                    enchantments: Vec::new(),
                    potion: None,
                    map: false,
                    exploration: None,
                    ominous_amplifier: None,
                    stew_effects: Vec::new(),
                    names: Vec::new(),
                    components: Vec::new(),
                });
                let ctx = LootContext {
                    query: Rc::new(query),
                    items: &items,
                    block: "minecraft:beehive",
                    properties: &properties,
                    held,
                    killed_by_player: false,
                    luck: 0.0,
                    explosion_radius: None,
                    this_entity: false,
                    entity_levels: None,
                    block_levels: None,
                    target: None,
                    interact_target: None,
                    interact_actor: None,
                    location: None,
                    keep_empty: false,
                };
                assert_eq!(
                    ctx.native_loot_context(&mut horizon_core::random::LegacyRandom::new(7))
                        .tool
                        .is_some(),
                    is_tool,
                    "{item} held={}",
                    held.is_some()
                );
            }
        }
        for block in ["minecraft:beehive:", "..:beehive", "MINECRAFT:beehive"] {
            assert!(
                bedrock_beehive_interact_loot(block, 5, Some("shears"), 7).is_empty(),
                "{block}"
            );
        }
        assert!(bedrock_beehive_interact_loot("beehive", -1, Some("shears"), 7).is_empty());
        assert!(bedrock_beehive_interact_loot("bee_nest", 5, None, 7).is_empty());
    }

    /// The owned canonicalisation `stock_condition`'s ability tool
    /// takes reuses the stack it was handed — item, enchantment and
    /// component strings keep their allocations instead of being
    /// cloned a second time — while producing exactly the borrowed
    /// form's outcome (merged enchantments, clamped amplifier,
    /// floored count).
    #[test]
    fn canonical_loot_stack_owned_reuses_allocations() {
        let stack = horizon_world::loot::LootStack {
            item: "minecraft:shears".into(),
            count: -1,
            damage: 0,
            enchantments: vec![
                ("minecraft:unbreaking".into(), 1),
                ("unbreaking".into(), 5),
            ],
            potion: None,
            map: false,
            exploration: None,
            ominous_amplifier: Some(300),
            stew_effects: Vec::new(),
            names: Vec::new(),
            components: vec![("!minecraft:custom_name".into(), None)],
        };
        let item_ptr = stack.item.as_ptr();
        let enchantment_ptr = stack.enchantments[0].0.as_ptr();
        let component_ptr = stack.components[0].0.as_ptr();
        let expected = super::canonical_loot_stack(&stack);
        let owned = super::canonical_loot_stack_owned(stack);
        assert_eq!(owned.item.as_ptr(), item_ptr);
        assert_eq!(owned.enchantments[0].0.as_ptr(), enchantment_ptr);
        assert_eq!(owned.components[0].0.as_ptr(), component_ptr);
        assert_eq!(owned.item, expected.item);
        assert_eq!(owned.enchantments, expected.enchantments);
        assert_eq!(
            owned
                .components
                .iter()
                .map(|(id, _)| id.as_str())
                .collect::<Vec<_>>(),
            expected
                .components
                .iter()
                .map(|(id, _)| id.as_str())
                .collect::<Vec<_>>()
        );
        assert_eq!((owned.count, owned.ominous_amplifier), (0, Some(255)));
    }

    /// Already-canonical unique enchantments/names merge to
    /// themselves: the owned Vec is returned as-is (same allocation,
    /// no second Vec built per canonicalised stack), while any
    /// duplicate, bare spelling, or out-of-range level still takes
    /// the merging path with its exact outcome.
    #[test]
    fn canonical_merges_return_canonical_unique_vec_unchanged() {
        let enchantments = vec![
            ("minecraft:unbreaking".to_owned(), 3),
            ("example:curse".to_owned(), 255),
            ("minecraft:sharpness:".to_owned(), 1),
        ];
        let ptr = enchantments.as_ptr();
        let merged = super::canonical_enchantments(enchantments);
        assert_eq!(merged.as_ptr(), ptr);
        assert_eq!(
            merged,
            vec![
                ("minecraft:unbreaking".to_owned(), 3),
                ("example:curse".to_owned(), 255),
                ("minecraft:sharpness:".to_owned(), 1),
            ]
        );
        let names = vec![
            ("minecraft:custom_name".to_owned(), serde_json::json!("A")),
            ("example:custom_name".to_owned(), serde_json::json!("B")),
        ];
        let ptr = names.as_ptr();
        let merged = super::canonical_names(names);
        assert_eq!(merged.as_ptr(), ptr);
        assert_eq!(merged.len(), 2);
        // Not the fast path: a bare spelling that canonicalises onto
        // an existing entry, a duplicate, and a capped/removed level
        // still merge exactly as before.
        assert_eq!(
            super::canonical_enchantments(vec![
                ("minecraft:unbreaking".into(), 1),
                ("unbreaking".into(), 300),
                ("minecraft:mending".into(), 1),
                ("minecraft:mending".into(), 0),
            ]),
            vec![("minecraft:unbreaking".to_owned(), 255)]
        );
        assert_eq!(
            super::canonical_names(vec![
                ("minecraft:custom_name".into(), serde_json::json!("First")),
                ("custom_name".into(), serde_json::json!("Last")),
            ]),
            vec![(
                "minecraft:custom_name".to_owned(),
                serde_json::json!("Last")
            )]
        );
        assert!(super::canonical_enchantments(Vec::new()).is_empty());
        assert!(super::canonical_names(Vec::new()).is_empty());
    }

    /// The wrong-tool early exit decides exactly what the rolled
    /// table's `HAS_SHEARS` gate decided: every shears spelling
    /// drops, and no other held item does — not the glass bottle,
    /// not a foreign/invalid/uppercase shears spelling, not air or
    /// an empty id — on either block.
    #[test]
    fn beehive_wrong_tool_early_exit_matches_has_shears_gate() {
        for block in ["minecraft:beehive", "minecraft:bee_nest"] {
            for held in ["shears", ":shears", "minecraft:shears"] {
                assert_eq!(
                    bedrock_beehive_interact_loot(block, 5, Some(held), 7),
                    vec![("minecraft:honeycomb".to_owned(), 3)],
                    "{block} {held}"
                );
            }
            for held in [
                "minecraft:glass_bottle",
                "minecraft:stick",
                "minecraft:air",
                "example:shears",
                "minecraft:shears:",
                "MINECRAFT:shears",
                "Shears",
                "",
            ] {
                assert!(
                    bedrock_beehive_interact_loot(block, 5, Some(held), 7).is_empty(),
                    "{block} {held}"
                );
            }
        }
    }

    /// A sequence-less roll never draws from the table's named
    /// stream (and no longer canonicalises its id into a dropped
    /// `String`): the caller's random rolls even when the table
    /// names a `random_sequence`, while a caller that lent the
    /// sequences still draws from that stream.
    #[test]
    fn roll_named_without_sequences_uses_caller_random() {
        let table = serde_json::json!({
            "random_sequence": "blocks/beehive",
            "pools": [],
        });
        let drops = super::roll_named(
            "minecraft:blocks/beehive",
            &table,
            &mut horizon_core::random::LegacyRandom::new(7),
            None,
            |_| vec![super::super::ItemStack::new("minecraft:honeycomb", 3)],
            |_| panic!("sequence stream drawn without lent sequences"),
        );
        assert_eq!(drops.len(), 1);
        assert_eq!((&*drops[0].item, drops[0].count), ("minecraft:honeycomb", 3));
        let mut sequences = crate::random_sequences::RandomSequences::default();
        let drops = super::roll_named(
            "minecraft:blocks/beehive",
            &table,
            &mut horizon_core::random::LegacyRandom::new(7),
            Some((&mut sequences, 7)),
            |_| panic!("caller random used despite lent sequences"),
            |_| vec![super::super::ItemStack::new("minecraft:honeycomb", 3)],
        );
        assert_eq!(drops.len(), 1);
        assert!(
            sequences
                .to_snapshot_text()
                .contains("\nminecraft:blocks/beehive "),
            "{}",
            sequences.to_snapshot_text()
        );
    }
}
