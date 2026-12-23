//! Root loot rolls (`LootTable.getRandomItems`) and the native-mod
//! context a roll builds. Copied from Horizon; the Bedrock harmonization
//! is [`bedrock_roll_inline`], which feeds a codec-validated inline
//! table (vanilla `conditions`/`functions` spelling, bare type ids,
//! SNBT byte booleans) into the same copied roll instead of letting the
//! Bedrock command path materialise entries itself.
use super::*;
impl<R: RandomSource> Context<'_, R> {
    /// The context a mod's own loot kinds see: drawn lazily, only when
    /// the table has a mod's kind, so the random stays untouched without.
    pub(super) fn native_ctx(&mut self) -> LootContext<'_> {
        let seed = self.random.next_long();
        LootContext {
            queried_table_id: self.query.id(),
            queried_stack: self.query.queried_stack.clone(),
            entity: self.entity.map(|e| &e.this),
            damage: self.entity.and_then(|e| e.damage.as_ref()),
            player: self.entity.and_then(|e| e.player.as_ref()),
            tool: self.query.tool.as_ref().map(|stack| LootTool {
                item: stack.item.clone(),
                enchantments: stack.enchantments.clone(),
            }),
            block: None,
            luck: self.luck,
            biome: self.biome,
            seed,
            place: current_native_loot_place(),
        }
    }
}

impl LootContext<'_> {
    /// Queried id, including the unknown fallback before the root completes.
    pub fn table_id(&self) -> &str {
        self.queried_table_id
            .as_deref()
            .unwrap_or(query::UNKNOWN_LOOT_TABLE)
    }
}
impl LootData {
    /// LootTable.getRandomItems with the given random (its state is
    /// advanced), luck and, for fishing, whether the hook is in open water.
    /// Crate-only: no production caller outside horizon-world rolls a
    /// named table through this yet (the live named-table path is still
    /// the structures duplicate); the wired inline entry point is
    /// [`bedrock_roll_inline`].
    pub(crate) fn roll<R: RandomSource + Clone>(
        &self,
        table: &str,
        random: &mut R,
        luck: f32,
        biome: Option<&str>,
        open_water: Option<bool>,
    ) -> Vec<LootStack> {
        let Some(json) = self.tables.get(table) else {
            return Vec::new();
        };
        self.roll_root(table, json, random, luck, biome, open_water, Some(table))
    }

    /// Roll an unnamed root, sharing any caller-supplied queried parameters.
    /// Crate-only: its production caller is [`bedrock_roll_inline`] in
    /// this file; other callers are this crate's tests.
    pub(crate) fn roll_inline<R: RandomSource + Clone>(
        &self,
        table: &Value,
        random: &mut R,
    ) -> Vec<LootStack> {
        self.roll_root("<root>", table, random, 0.0, None, None, None)
    }

    /// One root roll: build the context, run the table through the stack
    /// splitter, then close the query frame with the root's id (`None`
    /// for an unnamed root). The single owner of that ordering for
    /// [`Self::roll`] and [`Self::roll_inline`].
    #[allow(clippy::too_many_arguments)]
    fn roll_root<R: RandomSource + Clone>(
        &self,
        name: &str,
        table: &Value,
        random: &mut R,
        luck: f32,
        biome: Option<&str>,
        open_water: Option<bool>,
        finish: Option<&str>,
    ) -> Vec<LootStack> {
        let mut c = Context {
            query: query::current_query(),
            data: self,
            random: random.clone(),
            biome,
            visited: Vec::new(),
            luck,
            open_water,
            entity: None,
            enchanted_level: None,
            origin: None,
            enchant_level: 0,
        };
        let mut items = Vec::new();
        c.table_raw(name, table, &mut |c, stack| c.data.split(stack, &mut items));
        c.query.finish(finish);
        *random = c.random;
        items
    }
}

/// Roll a codec-validated inline loot table for the Bedrock server,
/// which loads no Java loot catalog: the table is normalised from the
/// vanilla/command spelling (`conditions`/`functions`, bare type ids,
/// SNBT byte booleans) into the copied engine's dialect and rolled for
/// real — weighted choice, pool/entry conditions and functions all run
/// through [`LootData::roll_inline`], so the caller no longer
/// materialises every entry itself. Entries that need the missing
/// catalog (a named nested table, a `tag` or `dynamic` entry, a
/// named modifier or predicate reference) are an honest error,
/// never a silently empty roll; so is `set_contents`,
/// whose container entries the copied engine has no arm for yet and
/// would otherwise drop without a word. Empty stacks (a function
/// set the count to zero) are dropped, as `getRandomItems` drops them.
pub fn bedrock_roll_inline(table: &Value, seed: i64) -> Result<Vec<LootStack>, String> {
    let mut table = table.clone();
    normalize_inline(&mut table);
    validate_inline(&table)?;
    let data = LootData {
        holder_sets: Default::default(),
        tables: Arc::default(),
        modifiers: HashMap::new(),
        predicates: HashMap::new(),
        items: HashMap::new(),
        enchantments: Vec::new(),
        tags: HashMap::new(),
        damage_types: None,
        smelting: Vec::new(),
    };
    Ok(data
        .roll_inline(&table, &mut LegacyRandom::new(seed))
        .into_iter()
        .filter(|stack| !stack.is_empty())
        .collect())
}

/// Vanilla/command spelling into the engine's dialect, in place:
/// `conditions` becomes the singular `condition` (an array is the
/// all-of form the engine reads), `functions` becomes `modifier`
/// (except a `sequence` function's own `functions` payload, which the
/// engine reads as-is), a bare `type` id gains the `minecraft:`
/// namespace, and an SNBT byte boolean (JSON `0`/`1` after the tag
/// conversion) becomes a JSON boolean for the fields the engine reads
/// with `as_bool`. Component/custom-data payloads are data, not loot
/// structure, and are left untouched.
/// The kind as the engine's `kind_of` reads it: `type`, else the
/// predicate-file `function`/`condition` spellings, with a bare or
/// empty-namespace id read as `minecraft:`'s and a foreign namespace
/// kept whole. Normalisation canonicalises only `type`, so matching
/// `type == "minecraft:..."` alone left the `function` spelling
/// unguarded: a `set_custom_data` written that way had its `tag`
/// rewritten as loot structure (and refused when it merely
/// mentioned a reference), and a `sequence` written that way had
/// its `functions` payload renamed to `modifier`, which the
/// engine's sequence arm never reads — a silent no-op.
fn bare_kind(map: &serde_json::Map<String, Value>) -> Option<&str> {
    let kind = ["type", "function", "condition"]
        .into_iter()
        .find_map(|key| map.get(key).and_then(Value::as_str))?;
    Some(
        kind.strip_prefix("minecraft:")
            .or_else(|| kind.strip_prefix(':'))
            .unwrap_or(kind),
    )
}

/// The data-payload key of a function object, if it has one: the
/// `tag` compound of `set_custom_data` and the text components of
/// `set_name`/`set_lore`/book pages/book cover title are item data,
/// so a payload key spelled `type`, `conditions` or `add` inside
/// them must survive verbatim instead of being read as loot
/// structure. Shared by normalisation and validation so the two
/// cannot drift apart.
fn payload_key(map: &serde_json::Map<String, Value>) -> Option<&'static str> {
    match bare_kind(map) {
        Some("set_custom_data") => Some("tag"),
        Some("set_name") => Some("name"),
        Some("set_lore") => Some("lore"),
        Some("set_written_book_pages" | "set_writable_book_pages") => Some("pages"),
        Some("set_book_cover") => Some("title"),
        _ => None,
    }
}

/// Keys whose value is item/entity data, not loot structure, in
/// either spelling: a `match_tool` predicate names its pattern
/// `minecraft:custom_data` and an entity predicate its component
/// map `minecraft:components`, so guarding only the bare spellings
/// let normalisation rewrite a pattern's loot-shaped keys (`type`,
/// `conditions`, `add`) until it no longer matched the tool's own
/// data, and let the `set_contents` scan refuse a pattern that
/// merely mentions that id as data. Shared by normalisation and
/// validation so the two cannot drift apart.
fn is_data_payload_key(key: &str) -> bool {
    matches!(
        key,
        "components"
            | "custom_data"
            | "item_filter"
            | "minecraft:components"
            | "minecraft:custom_data"
    )
}

fn normalize_inline(value: &mut Value) {
    match value {
        Value::Array(items) => items.iter_mut().for_each(normalize_inline),
        Value::Object(map) => {
            // Canonicalise through Horizon's `Identifier.parse`
            // owner, not a hand-rolled colon check: the
            // empty-namespace spelling (`:item`) contains a colon,
            // so it kept its bare form, validation then refused a
            // valid entry, and `:set_contents` slipped past the
            // refusal below to be dropped silently. A foreign
            // namespace is preserved; an invalid id is kept.
            if let Some(Value::String(kind)) = map.get_mut("type") {
                *kind = parse_or_keep(kind);
            }
            // The copied engine's `killed_by_player` arm reads only
            // whether a player killer exists; it never reads
            // `inverse`, so converting the SNBT byte alone left an
            // inverted condition evaluating as its uninverted self
            // (silently empty without a killer). Translate the
            // vanilla field into the engine's `inverted` wrapper
            // here, dropping `inverse` so a later engine arm that
            // learns the field cannot invert a second time.
            let inverse = match map.get("inverse") {
                Some(Value::Bool(flag)) => *flag,
                Some(Value::Number(n)) => n.as_i64() == Some(1),
                _ => false,
            };
            if inverse && bare_kind(map) == Some("killed_by_player") {
                let mut inner = std::mem::take(map);
                inner.remove("inverse");
                map.insert(
                    "type".to_owned(),
                    Value::String("minecraft:inverted".to_owned()),
                );
                map.insert("term".to_owned(), Value::Object(inner));
            }
            // A pool (`entries`, no `rolls`) rolls once by default in
            // the codec; the engine reads a missing `rolls` as zero.
            if map.contains_key("entries") && !map.contains_key("rolls") {
                map.insert("rolls".to_owned(), Value::from(1));
            }
            let sequence = bare_kind(map) == Some("sequence");
            for (plural, singular) in [("conditions", "condition"), ("functions", "modifier")] {
                if plural == "functions" && sequence {
                    continue;
                }
                if let Some(plural_value) = map.remove(plural) {
                    match map.remove(singular) {
                        Some(existing) => {
                            map.insert(
                                singular.to_owned(),
                                Value::Array(vec![existing, plural_value]),
                            );
                        }
                        None => {
                            map.insert(singular.to_owned(), plural_value);
                        }
                    }
                }
            }
            let payload = payload_key(map);
            for (key, child) in map.iter_mut() {
                if is_data_payload_key(key) || payload == Some(key.as_str())
                {
                    continue;
                }
                // Boolean maps (`toggle_tooltips` toggles keyed by
                // component id, entity `flags` keyed by flag name):
                // every value is an SNBT byte boolean, whatever
                // its key is spelled.
                if matches!(key.as_str(), "toggles" | "flags" | "minecraft:flags")
                    && let Value::Object(values) = child
                {
                    // `set_custom_model_data`'s `flags` is a
                    // ListOperation (`{mode, values: [1b, 0b]}`), not a
                    // boolean map: its byte booleans are the `values`
                    // elements. Treating it as a map skipped them, so
                    // every flag read back false in the engine.
                    if key == "flags"
                        && let Some(Value::Array(flags)) = values.get_mut("values")
                    {
                        flags.iter_mut().for_each(byte_bool);
                    } else {
                        values.values_mut().for_each(byte_bool);
                    }
                    continue;
                }
                if is_boolean_field(key)
                    && let Value::Number(n) = child
                    && matches!(n.as_i64(), Some(0 | 1))
                {
                    *child = Value::Bool(n.as_i64() == Some(1));
                    continue;
                }
                normalize_inline(child);
            }
        }
        _ => {}
    }
}

/// An SNBT byte boolean (JSON `0`/`1`) as a JSON boolean, in place;
/// anything else is left as written.
fn byte_bool(value: &mut Value) {
    if let Value::Number(n) = value
        && matches!(n.as_i64(), Some(0 | 1))
    {
        *value = Value::Bool(n.as_i64() == Some(1));
    }
}

/// Fields the engine reads with `as_bool`, so an SNBT byte boolean
/// (`0`/`1`) must become a JSON boolean before the roll. The list
/// missed `inverse` (`killed_by_player`), `replace`
/// (`set_attributes`) and `has_trail`/`has_twinkle` (firework
/// explosion): those bytes stayed numbers, read back as absent,
/// and the engine silently used its default instead.
fn is_boolean_field(key: &str) -> bool {
    matches!(
        key,
        "add"
            | "append"
            | "can_see_sky"
            | "expand"
            | "expected"
            | "has_raid"
            | "has_trail"
            | "has_twinkle"
            | "in_open_water"
            | "inverse"
            | "is_baby"
            | "is_captain"
            | "is_direct"
            | "is_fall_flying"
            | "is_on_fire"
            | "only_compatible"
            | "raining"
            | "replace"
            | "sheared"
            | "skip_existing_chunks"
            | "smokey"
            | "thundering"
            | "use_input_count"
    )
}

/// The entry shapes [`bedrock_roll_inline`] can roll without a catalog;
/// anything else is refused before the roll, so no entry is silently
/// dropped by the empty catalog behind it.
fn validate_inline(table: &Value) -> Result<(), String> {
    refuse_unmaterialised(table)?;
    let Some(table) = table.as_object() else {
        return Err("inline loot table is not an object".to_owned());
    };
    let Some(pools) = table.get("pools") else {
        return Ok(());
    };
    let pools = pools
        .as_array()
        .ok_or_else(|| "inline loot table pools is not a list".to_owned())?;
    for pool in pools {
        // A pool without an entries list is malformed (the codec
        // requires it), not an empty pool: refuse instead of silently
        // rolling nothing for it.
        let entries = pool
            .get("entries")
            .ok_or_else(|| "inline loot pool has no entries list".to_owned())?;
        let entries = entries
            .as_array()
            .ok_or_else(|| "inline loot pool entries is not a list".to_owned())?;
        for entry in entries {
            validate_inline_entry(entry)?;
        }
    }
    Ok(())
}

fn validate_inline_entry(entry: &Value) -> Result<(), String> {
    match entry.get("type").and_then(Value::as_str) {
        Some("minecraft:item") => {
            if entry
                .get("name")
                .and_then(Value::as_str)
                .is_none_or(str::is_empty)
            {
                return Err("inline loot item entry has no name".to_owned());
            }
            Ok(())
        }
        Some("minecraft:empty") => Ok(()),
        Some("minecraft:alternatives" | "minecraft:group" | "minecraft:sequence") => {
            let children = entry
                .get("children")
                .and_then(Value::as_array)
                .ok_or_else(|| "inline loot composite entry has no children list".to_owned())?;
            children.iter().try_for_each(validate_inline_entry)
        }
        Some("minecraft:loot_table") => match entry.get("value") {
            Some(inline @ Value::Object(_)) => validate_inline(inline),
            _ => Err(
                "inline loot entry names a loot table, which needs a loaded catalog"
                    .to_owned(),
            ),
        },
        Some(other) => Err(format!(
            "inline loot entry type is not materialised without a loaded catalog: {other}"
        )),
        None => Err("inline loot entry has no type".to_owned()),
    }
}

/// Refuse what the empty catalog behind [`bedrock_roll_inline`]
/// cannot materialise, anywhere in the table (pool, entry,
/// composite child, nested inline table, `sequence`/`filtered`
/// payload): a `set_contents` function (the copied engine has no
/// arm for it, so its container entries would be dropped silently
/// instead of rolling into the stack) and a named modifier or
/// predicate reference (a string under `modifier`/`condition` and
/// their branch keys, or a `reference` condition), which the
/// engine reads as a registry lookup — a silent no-op or a silent
/// false when nothing is registered. The predicate-file kind
/// spellings (`{"function": ...}`, `{"condition": ...}` with no
/// `type`) name a kind, not a reference, and are read as the
/// engine reads them. Data payloads are item data, not loot
/// structure, and are not scanned — a `set_contents`-shaped
/// compound inside `set_custom_data` is the player's data and
/// rolls as written.
fn refuse_unmaterialised(value: &Value) -> Result<(), String> {
    match value {
        Value::Array(items) => items.iter().try_for_each(refuse_unmaterialised),
        Value::Object(map) => {
            // The kind as `kind_of` reads it: `type`, else the
            // predicate-file `function`/`condition` spellings. Those
            // two are not canonicalised by normalisation, so strip
            // the namespace the same way before comparing.
            let kind_key = ["type", "function", "condition"]
                .into_iter()
                .find(|key| map.get(*key).is_some_and(|v| v.is_string()));
            if let Some(kind) = kind_key.and_then(|key| map.get(key)).and_then(Value::as_str) {
                let bare = kind
                    .strip_prefix("minecraft:")
                    .or_else(|| kind.strip_prefix(':'))
                    .unwrap_or(kind);
                match bare {
                    "set_contents" => {
                        return Err(
                            "inline loot set_contents is not materialised by the loot engine yet"
                                .to_owned(),
                        );
                    }
                    "reference" => {
                        let named = map.get("name").and_then(Value::as_str).unwrap_or(kind);
                        return Err(format!(
                            "inline loot reference is not materialised without a loaded catalog: {named}"
                        ));
                    }
                    _ => {}
                }
            }
            let payload = payload_key(map);
            for (key, child) in map {
                if is_data_payload_key(key) || payload == Some(key.as_str()) {
                    continue;
                }
                // A string in a modifier/condition position is a
                // registry reference; the `condition` kind spelling
                // above is the one string there that is not.
                if matches!(
                    key.as_str(),
                    "modifier" | "condition" | "on_pass" | "on_fail" | "term" | "terms"
                        | "functions"
                ) && !(key == "condition" && kind_key == Some("condition"))
                {
                    refuse_reference_value(child)?;
                }
                refuse_unmaterialised(child)?;
            }
            Ok(())
        }
        _ => Ok(()),
    }
}

/// A string (or nested list of strings) in a modifier/condition
/// position names a registered modifier/predicate the inline roll
/// has no catalog for.
fn refuse_reference_value(value: &Value) -> Result<(), String> {
    match value {
        Value::String(id) => Err(format!(
            "inline loot reference is not materialised without a loaded catalog: {id}"
        )),
        Value::Array(items) => items.iter().try_for_each(refuse_reference_value),
        _ => Ok(()),
    }
}

#[cfg(test)]
mod bedrock_inline_tests {
    use super::{LootStack, bedrock_roll_inline, normalize_inline, query};
    use serde_json::json;

    #[test]
    fn inline_table_rolls_for_real() {
        // Vanilla spelling: plural conditions/functions, a bare
        // condition type, and an SNBT byte boolean on `add`.
        let table = json!({"pools": [{
            "rolls": 2,
            "conditions": [{"type": "random_chance", "chance": 1.0}],
            "entries": [{
                "type": "minecraft:item",
                "name": "minecraft:diamond",
                "functions": [
                    {"type": "minecraft:set_count", "count": 2, "add": 1},
                    {"type": "minecraft:sequence", "functions": [
                        {"type": "minecraft:set_count", "count": 5},
                        {"type": "minecraft:limit_count", "limit": {"max": 3}},
                    ]},
                ],
            }],
        }]});
        let drops = bedrock_roll_inline(&table, 7).unwrap();
        assert_eq!(drops.len(), 2);
        assert!(drops.iter().all(|s| s.item == "minecraft:diamond" && s.count == 3));

        // Weighted choice picks one entry per roll, not every entry.
        let weighted = json!({"pools": [{
            "rolls": 1,
            "entries": [
                {"type": "minecraft:item", "name": "minecraft:diamond", "weight": 1},
                {"type": "minecraft:item", "name": "minecraft:apple", "weight": 1},
            ],
        }]});
        let drops = bedrock_roll_inline(&weighted, 7).unwrap();
        assert_eq!(drops.len(), 1);
        // Same seed, same roll.
        assert_eq!(bedrock_roll_inline(&weighted, 7).unwrap(), drops);

        // A failing condition contributes nothing; a zero count is dropped.
        let gated = json!({"pools": [
            {"rolls": 1,
             "conditions": [{"type": "minecraft:random_chance", "chance": 0.0}],
             "entries": [{"type": "minecraft:item", "name": "minecraft:diamond"}]},
            {"rolls": 1,
             "entries": [{"type": "minecraft:item", "name": "minecraft:apple",
                          "functions": [{"type": "minecraft:set_count", "count": 0}]}]},
        ]});
        assert!(bedrock_roll_inline(&gated, 7).unwrap().is_empty());
    }

    #[test]
    fn data_payloads_and_boolean_maps_survive_normalisation() {
        // `set_custom_data`'s compound is item data: loot-shaped
        // keys inside it (`type`, `conditions`, `add`) stay
        // verbatim, and a `toggle_tooltips` SNBT byte `0` really
        // hides the component instead of reading as no boolean.
        let table = json!({"pools": [{"rolls": 1, "entries": [{
            "type": "minecraft:item",
            "name": "minecraft:stick",
            "functions": [
                {"type": "minecraft:set_custom_data",
                 "tag": {"type": "keep", "conditions": [1], "add": 1}},
                {"type": "minecraft:toggle_tooltips",
                 "toggles": {"minecraft:lore": 0}},
            ],
        }]}]});
        let drops = bedrock_roll_inline(&table, 7).unwrap();
        assert_eq!(drops.len(), 1);
        let component = |id: &str| {
            drops[0]
                .components
                .iter()
                .find(|(k, _)| k == id)
                .and_then(|(_, v)| v.as_ref())
                .map(|tag| horizon_core::json_nbt::tag_to_json(tag).unwrap())
        };
        assert_eq!(
            component("minecraft:custom_data"),
            Some(json!({"type": "keep", "conditions": [1], "add": 1}))
        );
        assert_eq!(
            component("minecraft:tooltip_display"),
            Some(json!({"hidden_components": ["minecraft:lore"]}))
        );
    }

    #[test]
    fn written_book_pages_payload_survives_normalisation() {
        // A written book's pages are text components, not loot
        // structure: a component's bare `type` (`translatable`, not
        // a loot kind id) must reach the book verbatim instead of
        // gaining the `minecraft:` namespace normalisation gives
        // loot `type` ids. The payload guard named a nonexistent
        // `set_book_pages` function, so written pages were walked
        // as loot structure while writable pages were protected.
        let page = json!({"raw": {"type": "translatable",
                                  "translate": "item.minecraft.diamond"}});
        let table = json!({"pools": [{"rolls": 1, "entries": [{
            "type": "minecraft:item",
            "name": "minecraft:written_book",
            "functions": [{"type": "minecraft:set_written_book_pages",
                           "mode": "replace_all", "pages": [page.clone()]}],
        }]}]});
        let drops = bedrock_roll_inline(&table, 7).unwrap();
        assert_eq!(drops.len(), 1);
        let component = drops[0]
            .components
            .iter()
            .find(|(k, _)| k == "minecraft:written_book_content")
            .and_then(|(_, v)| v.as_ref())
            .map(|tag| horizon_core::json_nbt::tag_to_json(tag).unwrap());
        assert_eq!(component, Some(json!({"pages": [page]})));
    }

    #[test]
    fn custom_model_data_flags_and_malformed_shapes() {
        // `flags` is a ListOperation of SNBT byte booleans: `1b`
        // must reach the component as a set flag, not read false.
        let table = json!({"pools": [{"rolls": 1, "entries": [{
            "type": "minecraft:item",
            "name": "minecraft:stick",
            "functions": [{"type": "minecraft:set_custom_model_data",
                           "flags": {"mode": "replace_all", "values": [1, 0, 1]}}],
        }]}]});
        let drops = bedrock_roll_inline(&table, 7).unwrap();
        assert_eq!(drops.len(), 1);
        let component = drops[0]
            .components
            .iter()
            .find(|(k, _)| k == "minecraft:custom_model_data")
            .and_then(|(_, v)| v.as_ref())
            .map(|tag| horizon_core::json_nbt::tag_to_json(tag).unwrap());
        assert_eq!(component, Some(json!({"flags": [1, 0, 1]})));

        // Malformed shapes are refused, never a silently empty roll.
        for table in [
            json!([]),
            json!({"pools": [{"rolls": 1}]}),
            json!({"pools": [42]}),
            json!({"pools": [{"rolls": 1, "entries": [
                {"type": "minecraft:item", "name": ""}]}]}),
        ] {
            assert!(bedrock_roll_inline(&table, 7).is_err(), "{table}");
        }
        // An empty table / empty entries list stays a valid empty roll.
        assert!(bedrock_roll_inline(&json!({}), 7).unwrap().is_empty());
        assert!(
            bedrock_roll_inline(&json!({"pools": [{"entries": []}]}), 7)
                .unwrap()
                .is_empty()
        );
    }

    #[test]
    fn catalog_bound_entries_are_refused_not_dropped() {
        for entry in [
            json!({"type": "minecraft:tag", "items": "minecraft:logs"}),
            json!({"type": "minecraft:loot_table", "value": "minecraft:chests/simple_dungeon"}),
            json!({"type": "minecraft:dynamic", "name": "minecraft:contents"}),
            json!({"type": "minecraft:bogus"}),
            json!({"name": "minecraft:diamond"}),
        ] {
            let table = json!({"pools": [{"rolls": 1, "entries": [entry]}]});
            assert!(bedrock_roll_inline(&table, 7).is_err(), "{table}");
        }
        // A nested inline table rolls through the same owner.
        let nested = json!({"pools": [{"rolls": 1, "entries": [
            {"type": "minecraft:loot_table", "value": {"pools": [
                {"rolls": 1, "entries": [{"type": "minecraft:item", "name": "minecraft:apple"}]},
            ]}},
        ]}]});
        let drops = bedrock_roll_inline(&nested, 7).unwrap();
        assert_eq!(drops.len(), 1);
        assert_eq!(drops[0].item, "minecraft:apple");
    }

    #[test]
    fn set_contents_is_refused_not_silently_dropped() {
        // The codec accepts `set_contents`, but the copied engine
        // has no arm for it: rolling would hand back the container
        // with its contents silently missing. Refuse it wherever it
        // hides — entry, pool and composite-child functions alike.
        for table in [
            json!({"pools": [{"rolls": 1, "entries": [{
                "type": "minecraft:item", "name": "minecraft:shulker_box",
                "functions": [{"type": "minecraft:set_contents", "entries": [
                    {"type": "minecraft:item", "name": "minecraft:stone"}]}],
            }]}]}),
            json!({"pools": [{"rolls": 1,
                "functions": [{"type": "set_contents", "entries": [
                    {"type": "minecraft:item", "name": "minecraft:stone"}]}],
                "entries": [{"type": "minecraft:item", "name": "minecraft:shulker_box"}]}]}),
            json!({"pools": [{"rolls": 1, "entries": [{
                "type": "minecraft:alternatives", "children": [{
                    "type": "minecraft:item", "name": "minecraft:shulker_box",
                    "functions": [{"type": "minecraft:sequence", "functions": [
                        {"type": "minecraft:set_contents", "entries": [
                            {"type": "minecraft:item", "name": "minecraft:stone"}]}]}],
                }],
            }]}]}),
        ] {
            assert!(bedrock_roll_inline(&table, 7).is_err(), "{table}");
        }
        // The same shape inside a data payload is item data, not a
        // function: it rolls verbatim.
        let table = json!({"pools": [{"rolls": 1, "entries": [{
            "type": "minecraft:item", "name": "minecraft:stick",
            "functions": [{"type": "minecraft:set_custom_data", "tag": {
                "type": "minecraft:set_contents", "entries": []}}],
        }]}]});
        assert_eq!(bedrock_roll_inline(&table, 7).unwrap().len(), 1);
    }

    #[test]
    fn catalog_references_are_refused_not_silently_dropped() {
        // A named modifier/predicate reference needs the catalog the
        // inline roll does not load: the engine reads a string
        // modifier as a registry lookup (a silent no-op when absent)
        // and a string condition as a predicate lookup (silently
        // false), so each spelling is refused wherever it hides.
        for table in [
            json!({"pools": [{"rolls": 1, "entries": [{
                "type": "minecraft:item", "name": "minecraft:diamond",
                "functions": ["minecraft:some_modifier"]}]}]}),
            json!({"pools": [{"rolls": 1,
                "conditions": ["minecraft:some_predicate"],
                "entries": [{"type": "minecraft:item", "name": "minecraft:diamond"}]}]}),
            json!({"pools": [{"rolls": 1, "entries": [{
                "type": "minecraft:item", "name": "minecraft:diamond",
                "conditions": [{"type": "minecraft:reference",
                                "name": "minecraft:some_predicate"}]}]}]}),
            json!({"pools": [{"rolls": 1, "entries": [{
                "type": "minecraft:item", "name": "minecraft:diamond",
                "functions": [{"type": "minecraft:sequence",
                               "functions": ["minecraft:some_modifier"]}]}]}]}),
            json!({"pools": [{"rolls": 1, "entries": [{
                "type": "minecraft:item", "name": "minecraft:diamond",
                "functions": [{"type": "minecraft:filtered",
                               "item_filter": {"items": "minecraft:diamond"},
                               "on_pass": "minecraft:some_modifier"}]}]}]}),
            // The predicate-file kind spelling of `set_contents`
            // escapes a `type`-only scan the same way.
            json!({"pools": [{"rolls": 1, "entries": [{
                "type": "minecraft:item", "name": "minecraft:shulker_box",
                "functions": [{"function": "set_contents", "entries": [
                    {"type": "minecraft:item", "name": "minecraft:stone"}]}]}]}]}),
        ] {
            assert!(bedrock_roll_inline(&table, 7).is_err(), "{table}");
        }
        // The kind spellings themselves are not references: a
        // predicate-spelling condition and a function-spelling
        // modifier roll for real, and a reference-shaped string
        // inside a data payload is item data.
        let table = json!({"pools": [{"rolls": 1,
            "conditions": [{"condition": "minecraft:random_chance", "chance": 1.0}],
            "entries": [{"type": "minecraft:item", "name": "minecraft:diamond",
                "functions": [
                    {"function": "minecraft:set_count", "count": 2},
                    {"type": "minecraft:set_custom_data",
                     "tag": {"modifier": "minecraft:some_modifier"}},
                ]}]}]});
        let drops = bedrock_roll_inline(&table, 7).unwrap();
        assert_eq!(drops.len(), 1);
        assert_eq!(drops[0].count, 2);
    }

    #[test]
    fn empty_namespace_type_ids_canonicalise() {
        // `Identifier.parse` reads `:item` as `minecraft:item`:
        // the entry rolls instead of being refused as an unknown
        // type, and `:set_contents` is refused like its namespaced
        // spelling instead of escaping the check and dropping its
        // contents silently.
        let table = json!({"pools": [{"rolls": 1, "entries": [
            {"type": ":item", "name": ":diamond"},
        ]}]});
        let drops = bedrock_roll_inline(&table, 7).unwrap();
        assert_eq!(drops.len(), 1);
        assert_eq!(drops[0].item, "minecraft:diamond");

        let table = json!({"pools": [{"rolls": 1, "entries": [{
            "type": ":item", "name": "minecraft:shulker_box",
            "functions": [{"type": ":set_contents", "entries": [
                {"type": ":item", "name": "minecraft:stone"}]}],
        }]}]});
        assert!(bedrock_roll_inline(&table, 7).is_err());
    }

    #[test]
    fn namespaced_custom_data_predicate_pattern_survives_normalisation() {
        // A `match_tool` pattern is named `minecraft:custom_data`,
        // not the bare `custom_data` the data-payload guard knew:
        // normalisation rewrote the pattern's loot-shaped keys
        // (`type` gained the namespace, `conditions` became
        // `condition`) until it no longer matched the tool's own
        // data, and the pool silently rolled nothing.
        let pattern = json!({"type": "keep", "conditions": [1], "add": 1});
        let mut tool = LootStack::new("minecraft:stick");
        tool.components.push((
            "minecraft:custom_data".to_owned(),
            Some(horizon_core::json_nbt::json_to_tag(&pattern).unwrap()),
        ));
        let table = json!({"pools": [{"rolls": 1,
            "conditions": [{"type": "minecraft:match_tool", "predicate": {
                "predicates": {"minecraft:custom_data": pattern}}}],
            "entries": [{"type": "minecraft:item", "name": "minecraft:diamond"}]}]});
        let query = std::rc::Rc::new(query::LootQuery::new(None, Some(tool)));
        let drops = query::with_query(query, || bedrock_roll_inline(&table, 7)).unwrap();
        assert_eq!(drops.len(), 1);
        assert_eq!(drops[0].item, "minecraft:diamond");

        // The same pattern merely mentioning `set_contents` as data
        // is not a function: it must not be refused either. Without
        // a tool carrying that data the condition simply fails.
        let table = json!({"pools": [{"rolls": 1,
            "conditions": [{"type": "minecraft:match_tool", "predicate": {
                "predicates": {"minecraft:custom_data": {
                    "type": "minecraft:set_contents"}}}}],
            "entries": [{"type": "minecraft:item", "name": "minecraft:diamond"}]}]});
        assert!(bedrock_roll_inline(&table, 7).unwrap().is_empty());
    }

    #[test]
    fn missing_boolean_fields_survive_normalisation() {
        // `inverse`, `replace` and `has_trail`/`has_twinkle` were
        // absent from the boolean-field list, so their SNBT byte
        // booleans stayed numbers and the engine read its default
        // instead of the written value. A non-boolean numeric field
        // and an out-of-range byte stay exactly as written.
        let mut value = json!({"inverse": 1, "replace": 0,
                               "has_trail": 1, "has_twinkle": 0,
                               "weight": 1, "add": 2});
        normalize_inline(&mut value);
        assert_eq!(
            value,
            json!({"inverse": true, "replace": false,
                   "has_trail": true, "has_twinkle": false,
                   "weight": 1, "add": 2})
        );

        // Observable end to end: with no killer in the inline
        // context, `killed_by_player` only passes when its byte
        // boolean `inverse: 1b` really reaches the engine as true.
        let table = |inverse: i64| {
            json!({"pools": [{"rolls": 1,
                "conditions": [{"type": "minecraft:killed_by_player",
                                "inverse": inverse}],
                "entries": [{"type": "minecraft:item",
                             "name": "minecraft:diamond"}]}]})
        };
        let drops = bedrock_roll_inline(&table(1), 7).unwrap();
        assert_eq!(drops.len(), 1);
        assert_eq!(drops[0].item, "minecraft:diamond");
        assert!(bedrock_roll_inline(&table(0), 7).unwrap().is_empty());

        // The JSON-boolean spelling and the predicate-file kind
        // spelling invert the same way, and an explicit `inverted`
        // wrapper around an inverted condition cancels out instead
        // of inverting twice.
        for condition in [
            json!({"type": "minecraft:killed_by_player", "inverse": true}),
            json!({"condition": "killed_by_player", "inverse": 1}),
        ] {
            let table = json!({"pools": [{"rolls": 1, "conditions": [condition],
                "entries": [{"type": "minecraft:item",
                             "name": "minecraft:diamond"}]}]});
            assert_eq!(bedrock_roll_inline(&table, 7).unwrap().len(), 1, "{table}");
        }
        let table = json!({"pools": [{"rolls": 1,
            "conditions": [{"type": "minecraft:inverted", "term":
                {"type": "minecraft:killed_by_player", "inverse": 1}}],
            "entries": [{"type": "minecraft:item",
                         "name": "minecraft:diamond"}]}]});
        assert!(bedrock_roll_inline(&table, 7).unwrap().is_empty());
    }

    #[test]
    fn function_spelling_payload_and_sequence_survive_normalisation() {
        // The engine reads a modifier's kind from `function` when
        // no `type` is written (bare, `:path` and namespaced alike),
        // but the payload guard and the `sequence` check matched
        // only `type: "minecraft:..."`: a `set_custom_data` written
        // with `function` had its `tag` rewritten as loot structure
        // — and refused outright for merely mentioning a reference
        // as data — while a `sequence` written that way had its
        // `functions` renamed to `modifier` and silently did
        // nothing.
        let tag = json!({"type": "keep", "conditions": [1], "add": 1,
                         "modifier": "minecraft:some_modifier"});
        let table = json!({"pools": [{"rolls": 1, "entries": [{
            "type": "minecraft:item",
            "name": "minecraft:stick",
            "functions": [
                {"function": "set_custom_data", "tag": tag.clone()},
                {"function": ":sequence", "functions": [
                    {"function": "minecraft:set_count", "count": 2},
                ]},
            ],
        }]}]});
        let drops = bedrock_roll_inline(&table, 7).unwrap();
        assert_eq!(drops.len(), 1);
        assert_eq!(drops[0].count, 2);
        let component = drops[0]
            .components
            .iter()
            .find(|(k, _)| k == "minecraft:custom_data")
            .and_then(|(_, v)| v.as_ref())
            .map(|tag| horizon_core::json_nbt::tag_to_json(tag).unwrap());
        assert_eq!(component, Some(tag));
    }

    #[test]
    fn book_cover_title_payload_survives_normalisation() {
        // A book cover's title is a text component, not loot
        // structure: like `set_name`'s name and the book pages, its
        // loot-shaped keys must survive verbatim instead of gaining
        // the `minecraft:` namespace, being renamed, or reading as
        // an SNBT byte boolean — and a reference-shaped string
        // inside it is item data, not a catalog reference to refuse.
        let title = json!({"type": "translatable",
                           "translate": "item.minecraft.diamond",
                           "conditions": [1], "add": 1,
                           "modifier": "minecraft:some_modifier"});
        let mut value = json!({"type": "minecraft:set_book_cover",
                               "title": title.clone(),
                               "author": "EXBY", "generation": 1});
        normalize_inline(&mut value);
        assert_eq!(value["title"], title);

        let table = json!({"pools": [{"rolls": 1, "entries": [{
            "type": "minecraft:item",
            "name": "minecraft:written_book",
            "functions": [{"function": "set_book_cover",
                           "title": title, "author": "EXBY"}],
        }]}]});
        assert_eq!(bedrock_roll_inline(&table, 7).unwrap().len(), 1);
    }
}
#[cfg(test)]
#[path = "loot_query_tests.rs"]
mod tests;
