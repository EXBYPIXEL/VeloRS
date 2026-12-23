//! Registry contents and source state that commands validate and complete
//! arguments against (what the server's registry access holds).
use std::collections::BTreeMap;

/// Registry contents and source state used to validate and complete arguments.
/// A selector token a mod registered: the word after `@` and the base selection it parses to,
/// before its `[...]` options.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SelectorToken {
    pub name: String,
    /// The completion's tooltip, a translation key.
    pub tooltip: String,
    /// Only players are candidates (`type=minecraft:player`).
    pub players_only: bool,
    /// At most this many results (`usize::MAX`: no limit).
    pub limit: usize,
    /// A `sort=` value: `nearest`, `furthest`, `random` or `arbitrary`.
    pub sort: &'static str,
}
/// Who a completion is for, when a mod's own argument type completes the text:
/// the player typing, whose command permission level is [`Registries::permission`].
/// The mod's provider decides what to offer; the game does not filter its answer.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CommandSender {
    /// The player's UUID.
    pub uuid: u128,
    /// Their account name.
    pub name: String,
}
#[derive(Clone, Debug, Default)]
pub struct Registries {
    /// Permission level of the command source.
    pub permission: u8,
    /// The player a completion is for, while a mod's argument type completes the
    /// text; `None` for the console and for a client completing its own commands
    /// before its profile is known.
    pub sender: Option<CommandSender>,
    pub items: Vec<String>,
    pub item_tags: Vec<String>,
    /// Block id -> (property, allowed values).
    pub blocks: BTreeMap<String, Vec<(String, Vec<String>)>>,
    pub block_tags: Vec<String>,
    /// Entity types that `summon` can create.
    pub summonable: Vec<String>,
    /// Every entity type (selector `type=`).
    pub entity_types: Vec<String>,
    pub effects: Vec<String>,
    pub enchantments: Vec<String>,
    pub structures: Vec<String>,
    pub biomes: Vec<String>,
    pub dimensions: Vec<String>,
    pub clocks: Vec<String>,
    pub timelines: Vec<String>,
    pub time_markers: Vec<String>,
    pub advancements: Vec<String>,
    /// Game rule name -> integer-valued.
    pub game_rules: Vec<(String, bool)>,
    pub players: Vec<String>,
    /// A dedicated server's lists, for the completions of `/op`, `/deop`, `/pardon`, `/pardon-ip` and
    /// `/whitelist`: the operators' names, the banned names and addresses, the whitelisted names.
    pub ops: Vec<String>,
    pub banned_players: Vec<String>,
    pub banned_ips: Vec<String>,
    pub whitelisted: Vec<String>,
    /// `ClientSuggestionProvider.customCompletionSuggestions`: the extra chat
    /// completions the server sent (ClientboundCustomChatCompletionsPacket),
    /// each once.
    pub custom_completions: std::collections::BTreeSet<String>,
    /// Scoreboard objective names, team names and tracked score holders.
    pub objectives: Vec<String>,
    pub teams: Vec<String>,
    pub tracked: Vec<String>,
    /// Loaded datapack functions (`ns:path`) and function tags (`ns:path`).
    pub functions: Vec<String>,
    /// `/data ... storage` ids.
    pub storages: Vec<String>,
    /// Boss bar ids and datapack predicate ids.
    pub bossbars: Vec<String>,
    pub predicates: Vec<String>,
    pub item_modifiers: Vec<String>,
    pub schedules: Vec<String>,
    pub stopwatches: Vec<String>,
    pub recipes: Vec<String>,
    pub sounds: Vec<String>,
    pub damage_types: Vec<String>,
    pub attributes: Vec<String>,
    pub loot_tables: Vec<String>,
    pub templates: Vec<String>,
    pub random_sequences: Vec<String>,
    pub datapacks_enabled: Vec<String>,
    pub datapacks_disabled: Vec<String>,
    pub function_tags: Vec<String>,
    /// The block the source is looking at (relevant coordinates).
    pub target_block: Option<[i32; 3]>,
    /// `ClientSuggestionProvider.getSelectedEntities`: the UUID of the
    /// entity under the crosshair (`Entity.getStringUUID`), if any.
    pub selected_entities: Vec<String>,
    /// `ClientSuggestionProvider.getAbsoluteCoordinates`: the exact point of
    /// that block hit, each coordinate as `%.2f` (`Locale.ROOT`).
    pub target_point: Option<[String; 3]>,
    /// Every registry's element and tag ids (`minecraft:item` -> ...), as
    /// the server's registry access and reloadable registries hold them.
    pub by_registry: BTreeMap<String, RegistryIds>,
    /// The selector tokens mods registered (`@allies`), in registration order.
    pub selector_tokens: Vec<SelectorToken>,
    /// Blocks whose default state has a block entity.
    pub block_entities: std::collections::BTreeSet<String>,
    /// Block tag -> member blocks.
    pub block_tag_members: BTreeMap<String, Vec<String>>,
    /// Data component types with a codec (not transient).
    pub persistent_components: Vec<String>,
    /// Recipes `/recipe` can give (not special).
    pub learnable_recipes: Vec<String>,
    /// Advancement id -> criterion names.
    pub advancement_criteria: BTreeMap<String, Vec<String>>,
    /// World clock -> time markers shown in commands.
    pub clock_time_markers: BTreeMap<String, Vec<String>>,
    /// Trigger objectives the source may use (`/trigger` suggestions).
    pub trigger_objectives: Vec<String>,
    /// Objectives with the `trigger` criterion -> holder -> whether its score is locked.
    pub trigger_scores: BTreeMap<String, BTreeMap<String, bool>>,
    /// The `ConfiguredFeature` codec for an inline `minecraft:worldgen/feature`
    /// value (`ResourceOrIdArgument`), where the source has the server's live
    /// features; None leaves the decode to when the command runs.
    pub inline_feature: Option<InlineFeatureCheck>,
}

/// A codec check of an inline value: its error message when it does not decode.
#[derive(Clone)]
pub struct InlineFeatureCheck(
    std::sync::Arc<dyn Fn(&horizon_core::nbt::Tag) -> Result<(), String> + Send + Sync>,
);
impl InlineFeatureCheck {
    pub fn new(
        check: impl Fn(&horizon_core::nbt::Tag) -> Result<(), String> + Send + Sync + 'static,
    ) -> Self {
        Self(std::sync::Arc::new(check))
    }
    pub fn check(&self, value: &horizon_core::nbt::Tag) -> Result<(), String> {
        (self.0)(value)
    }
}
impl std::fmt::Debug for InlineFeatureCheck {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("InlineFeatureCheck(..)")
    }
}
/// The ids and tag ids of one registry.
#[derive(Clone, Debug, Default)]
pub struct RegistryIds {
    pub ids: Vec<String>,
    pub tags: Vec<String>,
}
const EMPTY: &[String] = &[];
/// ClientboundCustomChatCompletionsPacket.Action.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CustomCompletionAction {
    Add,
    Remove,
    Set,
}
impl CustomCompletionAction {
    /// `Action.BY_ID`: `ByIdMap.continuous` with `OutOfBoundsStrategy.ZERO`,
    /// so an unknown id is `ADD`.
    pub fn from_id(id: i32) -> Self {
        match id {
            1 => Self::Remove,
            2 => Self::Set,
            _ => Self::Add,
        }
    }
}
/// `ClientSuggestionProvider.modifyCustomCompletions`: the server adds,
/// removes or replaces the extra chat completions.
pub fn modify_custom_completions(
    set: &mut std::collections::BTreeSet<String>,
    action: CustomCompletionAction,
    entries: &[String],
) {
    match action {
        CustomCompletionAction::Add => set.extend(entries.iter().cloned()),
        CustomCompletionAction::Remove => {
            for e in entries {
                set.remove(e);
            }
        }
        CustomCompletionAction::Set => {
            set.clear();
            set.extend(entries.iter().cloned());
        }
    }
}
impl Registries {
    /// `ClientSuggestionProvider.getCustomTabSuggestions`: what chat (not a
    /// command) completes, the online players' names with the server's custom
    /// completions, each once.
    pub fn custom_tab_suggestions(&self) -> std::collections::BTreeSet<&str> {
        self.players
            .iter()
            .chain(&self.custom_completions)
            .map(String::as_str)
            .collect()
    }
    /// Fill what the game did not build itself from vanilla's exported
    /// registries (`command-registries.json`, written by
    /// `VanillaCommandParseOracle registries`): built-in registries such as
    /// mob effects, data component types and dialogs, block entities and tag
    /// members. Registries that data packs reload stay with the game.
    pub fn fill_from_export(&mut self, r: &serde_json::Value) {
        fn strings(v: &serde_json::Value) -> Vec<String> {
            v.as_array()
                .map(|a| {
                    a.iter()
                        .filter_map(|x| x.as_str().map(str::to_owned))
                        .collect()
                })
                .unwrap_or_default()
        }
        let fill = |field: &mut Vec<String>, key: &str| {
            if field.is_empty() {
                *field = strings(&r[key]);
            }
        };
        fill(&mut self.effects, "effects");
        fill(&mut self.enchantments, "enchantments");
        fill(&mut self.attributes, "attributes");
        fill(&mut self.damage_types, "damage_types");
        fill(&mut self.templates, "templates");
        fill(&mut self.persistent_components, "persistent_components");
        fill(&mut self.learnable_recipes, "learnable_recipes");
        if self.summonable.is_empty() {
            self.summonable = strings(&r["summonable"]);
            self.summonable.sort();
            self.summonable.dedup();
        }
        if self.entity_types.is_empty() {
            self.entity_types = strings(&r["entity_types"]);
            self.entity_types.sort();
            self.entity_types.dedup();
        }
        const RELOADED: [&str; 5] = [
            "minecraft:advancement",
            "minecraft:recipe",
            "minecraft:loot_table",
            "minecraft:predicate",
            "minecraft:item_modifier",
        ];
        for (name, entry) in r["by_registry"].as_object().into_iter().flatten() {
            if RELOADED.contains(&name.as_str()) || self.by_registry.contains_key(name) {
                continue;
            }
            let ids = strings(&entry["ids"]);
            let tags = strings(&entry["tags"]);
            // An entry with neither ids nor tags carries nothing: keeping
            // it would shadow the flat fields in `ids`/`tags` and block a
            // later export fill (`contains_key` above) from supplying the
            // real lists. Absent, not authoritative-empty.
            if ids.is_empty() && tags.is_empty() {
                continue;
            }
            self.by_registry
                .insert(name.clone(), RegistryIds { ids, tags });
        }
        if self.block_entities.is_empty() {
            self.block_entities = strings(&r["block_entities"]).into_iter().collect();
        }
        if self.block_tag_members.is_empty() {
            for (tag, members) in r["block_tag_members"].as_object().into_iter().flatten() {
                self.block_tag_members.insert(tag.clone(), strings(members));
            }
        }
        if self.clock_time_markers.is_empty() {
            for (clock, markers) in r["clock_time_markers"].as_object().into_iter().flatten() {
                self.clock_time_markers
                    .insert(clock.clone(), strings(markers));
            }
        }
        if self.advancement_criteria.is_empty() {
            for (id, criteria) in r["advancement_criteria"].as_object().into_iter().flatten() {
                self.advancement_criteria
                    .insert(id.clone(), strings(criteria));
            }
        }
    }
    /// Only what [`Self::fill_from_export`] takes from an export, to keep
    /// in place of the export itself (a third of its memory).
    pub fn from_export(r: &serde_json::Value) -> Self {
        let mut out = Self::default();
        out.fill_from_export(r);
        out
    }
    /// [`Self::fill_from_export`] from an export already read with
    /// [`Self::from_export`]: each field the game left empty, each registry
    /// it did not list.
    pub fn fill_from_exported(&mut self, e: &Self) {
        let fill = |field: &mut Vec<String>, from: &Vec<String>| {
            if field.is_empty() {
                field.clone_from(from);
            }
        };
        fill(&mut self.effects, &e.effects);
        fill(&mut self.enchantments, &e.enchantments);
        fill(&mut self.attributes, &e.attributes);
        fill(&mut self.damage_types, &e.damage_types);
        fill(&mut self.templates, &e.templates);
        fill(&mut self.persistent_components, &e.persistent_components);
        fill(&mut self.learnable_recipes, &e.learnable_recipes);
        if self.summonable.is_empty() {
            self.summonable.clone_from(&e.summonable);
            self.summonable.sort();
            self.summonable.dedup();
        }
        if self.entity_types.is_empty() {
            self.entity_types.clone_from(&e.entity_types);
            self.entity_types.sort();
            self.entity_types.dedup();
        }
        for (name, ids) in &e.by_registry {
            // As in `fill_from_export`: a both-empty entry must not be
            // copied in, or it blocks every later fill of that registry.
            if (ids.ids.is_empty() && ids.tags.is_empty())
                || self.by_registry.contains_key(name)
            {
                continue;
            }
            self.by_registry.insert(name.clone(), ids.clone());
        }
        if self.block_entities.is_empty() {
            self.block_entities.clone_from(&e.block_entities);
        }
        if self.block_tag_members.is_empty() {
            self.block_tag_members.clone_from(&e.block_tag_members);
        }
        if self.clock_time_markers.is_empty() {
            self.clock_time_markers.clone_from(&e.clock_time_markers);
        }
        if self.advancement_criteria.is_empty() {
            self.advancement_criteria
                .clone_from(&e.advancement_criteria);
        }
    }
    /// Add the damage catalog's types ([`Self::damage_types`]: content mods'
    /// and the world's packs' with vanilla's) to the commands'
    /// `minecraft:damage_type` ids, which the export lists for vanilla alone.
    /// `ResourceArgument` looks a type up in the server's registries, so
    /// `/damage` takes every type the world has. The export's tags stay. The
    /// ids are replaced, not extended: `by_registry` outlives a world, and a
    /// pack's type must not stay accepted in the next world opened. An empty
    /// catalog therefore clears the ids too; only the tags stay.
    pub fn sync_damage_type_ids(&mut self) {
        let mut ids = self.damage_types.clone();
        ids.sort();
        ids.dedup();
        self.replace_registry_ids("minecraft:damage_type", ids);
    }
    /// Replace one registry's ids, keeping its tags. Clearing the ids of
    /// a registry with no tags removes the entry instead of leaving a
    /// both-empty one behind: such an entry shadows the flat fields in
    /// `ids`/`tags` and blocks a later export fill from supplying the
    /// real lists (absent, not authoritative-empty). With tags present
    /// the entry stays, ids cleared, as `sync_damage_type_ids` promises.
    fn replace_registry_ids(&mut self, registry: &str, ids: Vec<String>) {
        if ids.is_empty() {
            match self.by_registry.get_mut(registry) {
                Some(entry) if !entry.tags.is_empty() => entry.ids.clear(),
                Some(_) => {
                    self.by_registry.remove(registry);
                }
                None => {}
            }
            return;
        }
        // `get_mut` first: `entry(registry.into())` would allocate the
        // key string even when the registry is already present.
        if let Some(entry) = self.by_registry.get_mut(registry) {
            entry.ids = ids;
        } else {
            self.by_registry.insert(
                registry.into(),
                RegistryIds {
                    ids,
                    tags: Vec::new(),
                },
            );
        }
    }
    /// Replace both enchantment ID views (`enchantments` and
    /// `by_registry["minecraft:enchantment"].ids`) with the active sorted,
    /// deduplicated set while keeping existing registry tags intact.
    pub fn set_enchantment_ids(&mut self, mut ids: Vec<String>) {
        ids.sort();
        ids.dedup();
        self.enchantments = ids.clone();
        self.replace_registry_ids("minecraft:enchantment", ids);
    }
    /// The element ids of a registry (sorted).
    pub fn ids(&self, registry: &str) -> &[String] {
        if let Some(r) = self.by_registry.get(registry) {
            return &r.ids;
        }
        match registry {
            "minecraft:item" => &self.items,
            "minecraft:entity_type" => &self.entity_types,
            "minecraft:mob_effect" => &self.effects,
            "minecraft:enchantment" => &self.enchantments,
            "minecraft:worldgen/structure" => &self.structures,
            "minecraft:worldgen/biome" => &self.biomes,
            "minecraft:world_clock" => &self.clocks,
            "minecraft:timeline" => &self.timelines,
            "minecraft:attribute" => &self.attributes,
            "minecraft:damage_type" => &self.damage_types,
            "minecraft:sound_event" => &self.sounds,
            "minecraft:predicate" => &self.predicates,
            "minecraft:item_modifier" => &self.item_modifiers,
            "minecraft:loot_table" => &self.loot_tables,
            "minecraft:recipe" => &self.recipes,
            "minecraft:advancement" => &self.advancements,
            _ => EMPTY,
        }
    }
    /// The tag ids of a registry (sorted).
    pub fn tags(&self, registry: &str) -> &[String] {
        if let Some(r) = self.by_registry.get(registry) {
            return &r.tags;
        }
        match registry {
            "minecraft:item" => &self.item_tags,
            "minecraft:block" => &self.block_tags,
            _ => EMPTY,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Registries;

    /// A content mod's damage type joins vanilla's in the commands' ids, the
    /// export's tags stay, and a second world open lists each type once.
    #[test]
    fn damage_type_ids_take_the_catalogs_types() {
        let export = Registries::from_export(&serde_json::json!({
            "by_registry": {"minecraft:damage_type": {
                "ids": ["minecraft:fall", "minecraft:magic"],
                "tags": ["minecraft:is_fall"],
            }},
        }));
        let mut reg = Registries {
            damage_types: vec![
                "minecraft:magic".into(),
                "example:test".into(),
                "minecraft:fall".into(),
            ],
            ..Registries::default()
        };
        reg.fill_from_exported(&export);
        assert_eq!(
            reg.ids("minecraft:damage_type"),
            ["minecraft:fall", "minecraft:magic"],
            "the export alone lists vanilla's types"
        );
        for _ in 0..2 {
            reg.sync_damage_type_ids();
            assert_eq!(
                reg.ids("minecraft:damage_type"),
                ["example:test", "minecraft:fall", "minecraft:magic"]
            );
            assert_eq!(reg.tags("minecraft:damage_type"), ["minecraft:is_fall"]);
        }
        // The next world, without the pack: its type is no longer accepted.
        reg.damage_types = vec!["minecraft:fall".into(), "minecraft:magic".into()];
        reg.sync_damage_type_ids();
        assert_eq!(
            reg.ids("minecraft:damage_type"),
            ["minecraft:fall", "minecraft:magic"]
        );
    }

    /// An empty catalog is a world with no damage types, not a reason to
    /// keep the previous world's ids accepted: syncing clears them (the
    /// export's tags still stay).
    #[test]
    fn empty_damage_catalog_clears_synced_ids() {
        let export = Registries::from_export(&serde_json::json!({
            "by_registry": {"minecraft:damage_type": {
                "ids": ["minecraft:fall"],
                "tags": ["minecraft:is_fall"],
            }},
        }));
        let mut reg = Registries {
            damage_types: vec!["example:test".into()],
            ..Registries::default()
        };
        reg.fill_from_exported(&export);
        reg.sync_damage_type_ids();
        assert_eq!(reg.ids("minecraft:damage_type"), ["example:test"]);
        reg.damage_types.clear();
        reg.sync_damage_type_ids();
        assert!(reg.ids("minecraft:damage_type").is_empty());
        assert_eq!(reg.tags("minecraft:damage_type"), ["minecraft:is_fall"]);
    }

    /// A both-empty `by_registry` entry is absent, not authoritative:
    /// none of the fill/sync paths may create or copy one in, or it
    /// shadows the flat fields and blocks a later export fill from
    /// supplying that registry's real ids and tags. Clearing ids while
    /// tags remain still keeps the entry (tags intact, ids empty).
    #[test]
    fn empty_registry_entries_do_not_block_later_export_fill() {
        let mut reg = Registries::default();
        reg.fill_from_export(&serde_json::json!({
            "by_registry": {"minecraft:damage_type": {"ids": [], "tags": []}},
        }));
        assert!(!reg.by_registry.contains_key("minecraft:damage_type"));
        reg.sync_damage_type_ids();
        assert!(!reg.by_registry.contains_key("minecraft:damage_type"));
        reg.set_enchantment_ids(vec!["minecraft:sharpness".into()]);
        assert!(reg.by_registry.contains_key("minecraft:enchantment"));
        reg.set_enchantment_ids(Vec::new());
        assert!(!reg.by_registry.contains_key("minecraft:enchantment"));
        assert!(reg.enchantments.is_empty());

        let mut export = Registries::from_export(&serde_json::json!({
            "by_registry": {
                "minecraft:damage_type": {
                    "ids": ["minecraft:fall"],
                    "tags": ["minecraft:is_fall"],
                },
                "minecraft:enchantment": {
                    "ids": ["minecraft:sharpness"],
                    "tags": ["minecraft:exclusive_set/damage"],
                },
            },
        }));
        export.by_registry.insert(
            "minecraft:mob_effect".into(),
            super::RegistryIds::default(),
        );
        reg.fill_from_exported(&export);
        assert_eq!(reg.ids("minecraft:damage_type"), ["minecraft:fall"]);
        assert_eq!(reg.tags("minecraft:damage_type"), ["minecraft:is_fall"]);
        assert_eq!(reg.ids("minecraft:enchantment"), ["minecraft:sharpness"]);
        assert!(!reg.by_registry.contains_key("minecraft:mob_effect"));

        reg.set_enchantment_ids(Vec::new());
        assert!(reg.ids("minecraft:enchantment").is_empty());
        assert_eq!(
            reg.tags("minecraft:enchantment"),
            ["minecraft:exclusive_set/damage"]
        );
    }
}
