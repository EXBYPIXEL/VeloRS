//! NeoForge's built-in block data maps (`NeoForgeDataMaps`): `neoforge:flammable`,
//! `neoforge:oxidizables` and `neoforge:waxables`, as the open world's data packs
//! give them, with the inverse maps `DataMapHooks` builds for scraping and
//! unwaxing. Installed on [`Behaviours`] for the open world, as its live
//! features are; without files nothing is installed and every reader takes
//! vanilla's own answer.
//!
//! Bedrock harmonization: bare ids are read as `minecraft:` ids (the form
//! Bedrock callers carry), and the vanilla Bedrock copper naming boundary
//! (`bedrock_waxed_variant` and friends) lives here too, so the live
//! honeycomb/axe/weathering paths and the data-map readers share one owner
//! for wax/scrape/oxidation naming. Bedrock has no NeoForge data-map files,
//! so no production installer feeds `from_values` yet; the installed-map
//! readers above stay vanilla until a datapack loader lands.
use super::Behaviours;
use crate::registry::BlockStateId;
use serde_json::Value;
use std::collections::HashMap;
use std::sync::{Arc, RwLock};

/// The three maps by block id (`minecraft:stone`), values decoded.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BlockMaps {
    flammable: HashMap<String, (i32, i32)>,
    oxidizes_to: HashMap<String, String>,
    scrapes_to: HashMap<String, String>,
    waxes_to: HashMap<String, String>,
    unwaxes_to: HashMap<String, String>,
}

/// `minecraft:` for an id written without a namespace. An empty namespace
/// (`:stone`) defaults the same way `Identifier.parse` (and
/// `BlockTable::block_by_name`) defaults it; keeping it verbatim stored the
/// entry under a key no bare or `minecraft:` lookup ever resolved.
fn full(id: &str) -> String {
    match id.split_once(':') {
        Some(("", path)) => format!("minecraft:{path}"),
        Some(_) => id.to_owned(),
        None => format!("minecraft:{id}"),
    }
}

/// Look `block` up, reading a bare or empty-namespace id as its
/// `minecraft:` form.
fn lookup<'a, V>(map: &'a HashMap<String, V>, block: &str) -> Option<&'a V> {
    match block.split_once(':') {
        Some(("", path)) => map.get(&format!("minecraft:{path}")),
        Some(_) => map.get(block),
        None => map.get(&format!("minecraft:{block}")),
    }
}

/// Record that `from` comes back to `to` in an inverse map, keeping the lowest
/// `rank` where several blocks share `from`.
fn inverse(map: &mut HashMap<String, String>, from: String, to: &str, rank: &impl Fn(&str) -> u32) {
    match map.get(&from) {
        Some(kept) if (rank(kept), kept.as_str()) <= (rank(to), to) => {}
        _ => {
            map.insert(from, to.to_owned());
        }
    }
}

/// The loops of a map from each block to one other, each listed once in walk
/// order, sorted for a stable error.
fn cycles(map: &HashMap<String, String>) -> Vec<Vec<String>> {
    let mut starts: Vec<&String> = map.keys().collect();
    starts.sort();
    let mut done = std::collections::HashSet::new();
    let mut found = Vec::new();
    for start in starts {
        let mut path: Vec<&String> = Vec::new();
        let mut at = start;
        while !done.contains(at) {
            if let Some(i) = path.iter().position(|p| *p == at) {
                found.push(path[i..].iter().map(|p| (*p).clone()).collect());
                break;
            }
            path.push(at);
            match map.get(at) {
                Some(next) => at = next,
                None => break,
            }
        }
        done.extend(path);
    }
    found
}

/// The exact vanilla Bedrock copper families, by their unoxidized short
/// name. Prefix arithmetic over any `*copper*` name invented blocks the
/// registry does not carry (`waxed_copper_ore`, `exposed_copper_golem`)
/// and matched foreign namespaces sharing a vanilla short name.
const BEDROCK_COPPER_FAMILIES: [&str; 10] = [
    "copper_block",
    "chiseled_copper",
    "copper_bulb",
    "copper_door",
    "copper_grate",
    "copper_trapdoor",
    "cut_copper",
    "cut_copper_slab",
    "cut_copper_stairs",
    "double_cut_copper_slab",
];

/// `(waxed, stage 0..=3, family)` for a vanilla Bedrock copper name, bare
/// or `minecraft:`-namespaced, with any `[state]` suffix ignored. The
/// plain block's oxidized spellings drop the `_block` (`exposed_copper`),
/// so that family is recognized under both spellings by stage.
fn bedrock_copper_parts(block_name: &str) -> Option<(bool, u8, &'static str)> {
    let name = block_name.split('[').next()?;
    let short = match name.split_once(':') {
        // An empty namespace defaults to `minecraft:`, as in `full`.
        Some(("" | "minecraft", short)) => short,
        Some(_) => return None,
        None => name,
    };
    let (waxed, short) = match short.strip_prefix("waxed_") {
        Some(rest) => (true, rest),
        None => (false, short),
    };
    let (stage, rest) = if let Some(rest) = short.strip_prefix("exposed_") {
        (1, rest)
    } else if let Some(rest) = short.strip_prefix("weathered_") {
        (2, rest)
    } else if let Some(rest) = short.strip_prefix("oxidized_") {
        (3, rest)
    } else {
        (0, short)
    };
    let family = if stage > 0 && rest == "copper" {
        "copper_block"
    } else {
        *BEDROCK_COPPER_FAMILIES.iter().find(|f| **f == rest)?
    };
    // `exposed_copper_block` is the Java spelling, not a Bedrock block.
    if stage > 0 && rest == "copper_block" {
        return None;
    }
    Some((waxed, stage, family))
}

/// Short name of `family` at `stage`, with the plain block's irregular
/// oxidized spelling (`exposed_copper`, not `exposed_copper_block`).
fn bedrock_copper_stage_name(stage: u8, family: &str) -> String {
    match stage {
        0 => family.to_owned(),
        1 if family == "copper_block" => "exposed_copper".to_owned(),
        2 if family == "copper_block" => "weathered_copper".to_owned(),
        3 if family == "copper_block" => "oxidized_copper".to_owned(),
        1 => format!("exposed_{family}"),
        2 => format!("weathered_{family}"),
        _ => format!("oxidized_{family}"),
    }
}

/// Waxed short name of `family` at `stage`. The plain block at stage 0
/// is irregular here too: Bedrock waxes `copper_block` to `waxed_copper`,
/// not `waxed_copper_block` (the Java name that plain
/// `waxed_{stage_name}` formatting produced); every other stage/family
/// is the regular `waxed_` prefix over its stage name.
fn bedrock_copper_waxed_name(stage: u8, family: &str) -> String {
    if stage == 0 && family == "copper_block" {
        "waxed_copper".to_owned()
    } else {
        format!("waxed_{}", bedrock_copper_stage_name(stage, family))
    }
}

impl BlockMaps {
    /// The maps from their merged values (block id to the value a file gave
    /// it). A value of another shape is skipped with a warning, as a codec
    /// error leaves the entry out. The inverse maps are derived here, never
    /// declared: where several blocks share a next stage or a waxed twin, the
    /// one with the lowest `rank` (its block registry id) is the one scraping
    /// or unwaxing gives back, a Horizon choice where NeoForge keeps whichever
    /// its map iteration met last. An oxidation chain that loops (a block its
    /// own next stage included) is refused with an error naming the map and the
    /// blocks: its scraping steps are left out, so no walk back can hang.
    pub fn from_values<'a>(
        flammable: impl IntoIterator<Item = (&'a str, &'a Value)>,
        oxidizables: impl IntoIterator<Item = (&'a str, &'a Value)>,
        waxables: impl IntoIterator<Item = (&'a str, &'a Value)>,
        rank: impl Fn(&str) -> u32,
    ) -> Self {
        let mut maps = Self::default();
        let int = |v: &Value| v.as_i64().and_then(|n| i32::try_from(n).ok());
        for (block, value) in flammable {
            match (int(&value["ignite_odds"]), int(&value["burn_odds"])) {
                (Some(ignite), Some(burn)) => {
                    maps.flammable.insert(full(block), (ignite, burn));
                }
                _ => log::warn!("Horizon: neoforge:flammable {block}: not a Flammable, skipped"),
            }
        }
        for (block, value) in oxidizables {
            match value["next_oxidation_stage"].as_str() {
                Some(next) => {
                    maps.oxidizes_to.insert(full(block), full(next));
                }
                None => {
                    log::warn!("Horizon: neoforge:oxidizables {block}: not an Oxidizable, skipped")
                }
            }
        }
        for (block, value) in waxables {
            match value["waxed"].as_str() {
                Some(waxed) => {
                    maps.waxes_to.insert(full(block), full(waxed));
                }
                None => log::warn!("Horizon: neoforge:waxables {block}: not a Waxable, skipped"),
            }
        }
        // Derive the inverses from the final forward maps only. Building
        // them entry by entry left a stale inverse behind when one block
        // was given twice (e.g. bare `copper_block` and then
        // `minecraft:copper_block`, which normalize to one key): scraping
        // the superseded stage still gave the block back.
        for (block, next) in &maps.oxidizes_to {
            inverse(&mut maps.scrapes_to, next.clone(), block, &rank);
        }
        for (block, waxed) in &maps.waxes_to {
            inverse(&mut maps.unwaxes_to, waxed.clone(), block, &rank);
        }
        for cycle in cycles(&maps.scrapes_to) {
            log::error!(
                "Horizon: neoforge:oxidizables: the oxidation chain loops through {}; scraping is left out for those blocks",
                cycle.join(" -> ")
            );
            for block in &cycle {
                maps.scrapes_to.remove(block);
            }
        }
        maps
    }
    /// Whether no map gives any block a value.
    pub fn is_empty(&self) -> bool {
        self.flammable.is_empty() && self.oxidizes_to.is_empty() && self.waxes_to.is_empty()
    }
    /// `neoforge:flammable`: the block's ignite and burn odds.
    pub fn flammable(&self, block: &str) -> Option<(i32, i32)> {
        lookup(&self.flammable, block).copied()
    }
    /// `DataMapHooks.getNextOxidizedStage`: the block one oxidation step on.
    pub fn next_oxidation(&self, block: &str) -> Option<&str> {
        lookup(&self.oxidizes_to, block).map(String::as_str)
    }
    /// `DataMapHooks.getPreviousOxidizedStage`: the block one step back (scraping).
    pub fn previous_oxidation(&self, block: &str) -> Option<&str> {
        lookup(&self.scrapes_to, block).map(String::as_str)
    }
    /// `DataMapHooks.getBlockWaxed`: the block's waxed twin.
    pub fn waxed(&self, block: &str) -> Option<&str> {
        lookup(&self.waxes_to, block).map(String::as_str)
    }
    /// `DataMapHooks.getBlockUnwaxed`: the block a waxed one unwaxes to.
    pub fn unwaxed(&self, block: &str) -> Option<&str> {
        lookup(&self.unwaxes_to, block).map(String::as_str)
    }
    /// Vanilla Bedrock honeycomb result for copper, full id out. Plain
    /// copper is irregular: `copper_block` waxes to `waxed_copper`, not
    /// `waxed_copper_block` (the Java name). Only the exact vanilla copper
    /// families wax: copper ore, raw copper, the ingot item, foreign
    /// namespaces and invented `*copper*` names give `None`.
    pub fn bedrock_waxed_variant(block_name: &str) -> Option<String> {
        let (waxed, stage, family) = bedrock_copper_parts(block_name)?;
        if waxed {
            return None;
        }
        Some(format!(
            "minecraft:{}",
            bedrock_copper_waxed_name(stage, family)
        ))
    }
    /// Vanilla Bedrock axe-scrape result for copper, full id out: waxed
    /// unwaxes first, else one oxidation stage down. The plain block is
    /// irregular both ways (`waxed_copper`/`exposed_copper` scrape back to
    /// `copper_block`).
    pub fn bedrock_scraped_variant(block_name: &str) -> Option<String> {
        let (waxed, stage, family) = bedrock_copper_parts(block_name)?;
        let stage = if waxed {
            stage
        } else {
            stage.checked_sub(1)?
        };
        Some(format!(
            "minecraft:{}",
            bedrock_copper_stage_name(stage, family)
        ))
    }
    /// Weathering stage 0..=3 of a Bedrock copper block name, or `None` if
    /// it does not weather: waxed copper, copper ore and raw copper.
    pub fn bedrock_weather_stage(short: &str) -> Option<i32> {
        let (waxed, stage, _) = bedrock_copper_parts(short)?;
        if waxed {
            None
        } else {
            Some(i32::from(stage))
        }
    }
    /// Next oxidation stage by Bedrock registry naming, short name out:
    /// `copper_block -> exposed_copper`, `exposed_X -> weathered_X`,
    /// `weathered_X -> oxidized_X`, other weathering `X -> exposed_X`;
    /// oxidized, waxed and non-weathering blocks give `None`.
    pub fn bedrock_next_oxidation_name(short: &str) -> Option<String> {
        let (waxed, stage, family) = bedrock_copper_parts(short)?;
        if waxed || stage == 3 {
            return None;
        }
        Some(bedrock_copper_stage_name(stage + 1, family))
    }
}

/// The open world's maps on [`Behaviours`]: replaced whole by each data load.
#[derive(Default)]
pub(super) struct Slot(RwLock<Option<Arc<BlockMaps>>>);

impl Behaviours {
    /// Install the open world's NeoForge block maps, replacing the last
    /// load's; `None` where its packs give none.
    pub fn set_block_maps(&self, maps: Option<Arc<BlockMaps>>) {
        *self
            .block_maps
            .0
            .write()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = maps;
    }
    /// The installed maps. Take them once per operation and reuse them.
    pub fn block_maps(&self) -> Option<Arc<BlockMaps>> {
        self.block_maps
            .0
            .read()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone()
    }
    /// `read` over the installed maps without taking a reference count: the
    /// per-block readers' path, one uncontended lock read when none are installed.
    pub(crate) fn read_block_maps<R>(
        &self,
        read: impl FnOnce(&BlockMaps) -> Option<R>,
    ) -> Option<R> {
        self.block_maps
            .0
            .read()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .as_deref()
            .and_then(read)
    }
    /// `HoneycombItem.getWaxed` through `DataMapHooks.getBlockWaxed`: the
    /// `neoforge:waxables` twin of `state`'s block, its properties kept; none
    /// where the installed maps give the block none.
    pub fn mapped_waxed(&self, state: BlockStateId) -> Option<BlockStateId> {
        self.mapped(state, BlockMaps::waxed)
    }
    /// The axe's scrape through `DataMapHooks.getPreviousOxidizedStage`: the
    /// stage before `state`'s block in the derived `neoforge:oxidizables`
    /// inverse, its properties kept.
    pub fn mapped_scraped(&self, state: BlockStateId) -> Option<BlockStateId> {
        self.mapped(state, BlockMaps::previous_oxidation)
    }
    /// The axe's wax-off through `DataMapHooks.getBlockUnwaxed`: the block the
    /// derived `neoforge:waxables` inverse unwaxes `state`'s block to, its
    /// properties kept.
    pub fn mapped_unwaxed(&self, state: BlockStateId) -> Option<BlockStateId> {
        self.mapped(state, BlockMaps::unwaxed)
    }
    fn mapped(
        &self,
        state: BlockStateId,
        to: impl for<'m> Fn(&'m BlockMaps, &str) -> Option<&'m str>,
    ) -> Option<BlockStateId> {
        self.read_block_maps(|maps| {
            let block = self
                .table
                .block_by_name(to(maps, self.table.name(state))?)?;
            Some(self.table.with_properties_of(block, state))
        })
    }
    /// Whether `state` is a waxed block: vanilla's `waxed_` blocks, and every
    /// block the installed `neoforge:waxables` map waxes to.
    pub fn is_waxed(&self, state: BlockStateId) -> bool {
        let name = self.table.name(state);
        name.starts_with("minecraft:waxed_")
            || self
                .read_block_maps(|maps| maps.unwaxed(name).map(drop))
                .is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn values_decode_and_the_inverse_maps_follow() {
        let flammable = json!({"ignite_odds": 5, "burn_odds": 20});
        let bad = json!({"ignite_odds": 5});
        let oxidizes = json!({"next_oxidation_stage": "test:tin_dull"});
        let waxes = json!({"waxed": "test:waxed_tin"});
        let maps = BlockMaps::from_values(
            [("minecraft:stone", &flammable), ("minecraft:dirt", &bad)],
            [("test:tin", &oxidizes)],
            [("test:tin", &waxes)],
            |_| 0,
        );
        assert_eq!(maps.flammable("minecraft:stone"), Some((5, 20)));
        assert_eq!(maps.flammable("minecraft:dirt"), None);
        assert_eq!(maps.next_oxidation("test:tin"), Some("test:tin_dull"));
        assert_eq!(maps.previous_oxidation("test:tin_dull"), Some("test:tin"));
        assert_eq!(maps.waxed("test:tin"), Some("test:waxed_tin"));
        assert_eq!(maps.unwaxed("test:waxed_tin"), Some("test:tin"));
        assert!(!maps.is_empty() && BlockMaps::default().is_empty());
    }

    #[test]
    fn a_shared_stage_scrapes_back_to_the_lowest_registry_id() {
        let to_dull = json!({"next_oxidation_stage": "test:dull"});
        let to_waxed = json!({"waxed": "test:waxed"});
        let rank = |block: &str| match block {
            "test:tin" => 7,
            "test:zinc" => 3,
            _ => 100,
        };
        // Whichever order the files list them, zinc (id 3) wins over tin (id 7).
        for (first, second) in [("test:tin", "test:zinc"), ("test:zinc", "test:tin")] {
            let maps = BlockMaps::from_values(
                [],
                [(first, &to_dull), (second, &to_dull)],
                [(first, &to_waxed), (second, &to_waxed)],
                rank,
            );
            assert_eq!(maps.previous_oxidation("test:dull"), Some("test:zinc"));
            assert_eq!(maps.unwaxed("test:waxed"), Some("test:zinc"));
            assert_eq!(maps.next_oxidation("test:tin"), Some("test:dull"));
        }
    }

    #[test]
    fn a_looping_oxidation_chain_loses_its_scraping_steps_at_load() {
        let next = |to: &str| json!({ "next_oxidation_stage": to });
        let (b, c, a, s) = (
            next("test:b"),
            next("test:c"),
            next("test:a"),
            next("test:self"),
        );
        // test:a -> b -> c -> a loops, test:self is its own next stage, test:d -> a does not.
        let maps = BlockMaps::from_values(
            [],
            [
                ("test:a", &b),
                ("test:b", &c),
                ("test:c", &a),
                ("test:self", &s),
                ("test:d", &a),
            ],
            [],
            |_| 0,
        );
        for block in ["test:a", "test:b", "test:c", "test:self"] {
            assert_eq!(maps.previous_oxidation(block), None, "{block}");
        }
        // Oxidizing still moves one step, so the loop only alternates.
        assert_eq!(maps.next_oxidation("test:c"), Some("test:a"));
        assert_eq!(maps.next_oxidation("test:self"), Some("test:self"));
        let (a, b) = ("test:a".to_owned(), "test:b".to_owned());
        let loops = cycles(&HashMap::from([(a.clone(), b.clone()), (b, a)]));
        assert_eq!(loops, [["test:a", "test:b"]]);
    }

    #[test]
    fn bare_bedrock_ids_resolve_like_their_namespaced_form() {
        let flammable = json!({"ignite_odds": 5, "burn_odds": 20});
        let oxidizes = json!({"next_oxidation_stage": "exposed_copper"});
        let waxes = json!({"waxed": "waxed_copper"});
        let maps = BlockMaps::from_values(
            [("stone", &flammable)],
            [("copper_block", &oxidizes)],
            [("copper_block", &waxes)],
            |_| 0,
        );
        assert_eq!(maps.flammable("stone"), Some((5, 20)));
        assert_eq!(maps.flammable("minecraft:stone"), Some((5, 20)));
        assert_eq!(
            maps.next_oxidation("copper_block"),
            Some("minecraft:exposed_copper")
        );
        assert_eq!(
            maps.previous_oxidation("minecraft:exposed_copper"),
            Some("minecraft:copper_block")
        );
        assert_eq!(maps.waxed("copper_block"), Some("minecraft:waxed_copper"));
        assert_eq!(
            maps.unwaxed("waxed_copper"),
            Some("minecraft:copper_block")
        );
        assert_eq!(maps.flammable("test:stone"), None);
    }

    #[test]
    fn empty_namespace_ids_default_to_minecraft_like_bare_ids() {
        // `Identifier.parse` defaults `:stone` to `minecraft:stone`; an
        // entry or target written that way must resolve under every
        // spelling, not sit under a verbatim `:stone` key nothing reads.
        let flammable = json!({"ignite_odds": 5, "burn_odds": 20});
        let oxidizes = json!({"next_oxidation_stage": ":exposed_copper"});
        let waxes = json!({"waxed": ":waxed_copper"});
        let maps = BlockMaps::from_values(
            [(":stone", &flammable)],
            [(":copper_block", &oxidizes)],
            [(":copper_block", &waxes)],
            |_| 0,
        );
        for spelling in ["stone", ":stone", "minecraft:stone"] {
            assert_eq!(maps.flammable(spelling), Some((5, 20)), "{spelling}");
        }
        assert_eq!(
            maps.next_oxidation(":copper_block"),
            Some("minecraft:exposed_copper")
        );
        assert_eq!(
            maps.previous_oxidation(":exposed_copper"),
            Some("minecraft:copper_block")
        );
        assert_eq!(maps.waxed(":copper_block"), Some("minecraft:waxed_copper"));
        assert_eq!(
            maps.unwaxed(":waxed_copper"),
            Some("minecraft:copper_block")
        );
        assert_eq!(
            BlockMaps::bedrock_waxed_variant(":copper_block").as_deref(),
            Some("minecraft:waxed_copper")
        );
        assert_eq!(
            BlockMaps::bedrock_scraped_variant(":waxed_copper").as_deref(),
            Some("minecraft:copper_block")
        );
        assert_eq!(BlockMaps::bedrock_weather_stage(":exposed_copper"), Some(1));
    }

    #[test]
    fn a_superseded_entry_leaves_no_stale_inverse() {
        // Bare and namespaced spellings normalize to one key; the second
        // value wins, and scraping/unwaxing the superseded target must
        // not still give the block back.
        let first = json!({"next_oxidation_stage": "exposed_copper"});
        let second = json!({"next_oxidation_stage": "weathered_copper"});
        let wax_first = json!({"waxed": "waxed_copper"});
        let wax_second = json!({"waxed": "waxed_exposed_copper"});
        let maps = BlockMaps::from_values(
            [],
            [
                ("copper_block", &first),
                ("minecraft:copper_block", &second),
            ],
            [
                ("copper_block", &wax_first),
                ("minecraft:copper_block", &wax_second),
            ],
            |_| 0,
        );
        assert_eq!(
            maps.next_oxidation("copper_block"),
            Some("minecraft:weathered_copper")
        );
        assert_eq!(maps.previous_oxidation("exposed_copper"), None);
        assert_eq!(
            maps.previous_oxidation("weathered_copper"),
            Some("minecraft:copper_block")
        );
        assert_eq!(maps.unwaxed("waxed_copper"), None);
        assert_eq!(
            maps.unwaxed("waxed_exposed_copper"),
            Some("minecraft:copper_block")
        );
    }

    #[test]
    fn bedrock_copper_naming_keeps_the_irregular_plain_block() {
        assert_eq!(
            BlockMaps::bedrock_waxed_variant("minecraft:copper_block").as_deref(),
            Some("minecraft:waxed_copper")
        );
        // Bare stage-0 form too, and only stage 0 is irregular: the
        // oxidized plain block waxes regularly.
        assert_eq!(
            BlockMaps::bedrock_waxed_variant("copper_block").as_deref(),
            Some("minecraft:waxed_copper")
        );
        assert_eq!(
            BlockMaps::bedrock_waxed_variant("exposed_copper").as_deref(),
            Some("minecraft:waxed_exposed_copper")
        );
        assert_eq!(
            BlockMaps::bedrock_waxed_variant("exposed_cut_copper").as_deref(),
            Some("minecraft:waxed_exposed_cut_copper")
        );
        for name in [
            "minecraft:waxed_copper",
            "minecraft:copper_ore",
            "minecraft:raw_copper_block",
            "minecraft:copper_ingot",
            "minecraft:stone",
        ] {
            assert_eq!(BlockMaps::bedrock_waxed_variant(name), None, "{name}");
        }
        assert_eq!(
            BlockMaps::bedrock_scraped_variant("minecraft:waxed_copper").as_deref(),
            Some("minecraft:copper_block")
        );
        assert_eq!(
            BlockMaps::bedrock_scraped_variant("minecraft:waxed_exposed_copper").as_deref(),
            Some("minecraft:exposed_copper")
        );
        assert_eq!(
            BlockMaps::bedrock_scraped_variant("minecraft:oxidized_cut_copper").as_deref(),
            Some("minecraft:weathered_cut_copper")
        );
        assert_eq!(
            BlockMaps::bedrock_scraped_variant("minecraft:exposed_copper").as_deref(),
            Some("minecraft:copper_block")
        );
        assert_eq!(
            BlockMaps::bedrock_scraped_variant("minecraft:copper_block"),
            None
        );
        assert_eq!(BlockMaps::bedrock_weather_stage("copper_block"), Some(0));
        assert_eq!(BlockMaps::bedrock_weather_stage("exposed_copper"), Some(1));
        assert_eq!(BlockMaps::bedrock_weather_stage("waxed_copper"), None);
        assert_eq!(BlockMaps::bedrock_weather_stage("copper_ore"), None);
        assert_eq!(
            BlockMaps::bedrock_next_oxidation_name("copper_block").as_deref(),
            Some("exposed_copper")
        );
        assert_eq!(
            BlockMaps::bedrock_next_oxidation_name("weathered_copper_bulb").as_deref(),
            Some("oxidized_copper_bulb")
        );
        assert_eq!(
            BlockMaps::bedrock_next_oxidation_name("oxidized_copper"),
            None
        );
        // Exact families only: no invented, foreign or ore/raw results,
        // and a state suffix does not hide a real copper block.
        for name in [
            "custom:copper_block",
            "custom:waxed_copper",
            "minecraft:waxed_copper_ore",
            "minecraft:waxed_raw_copper_block",
            "minecraft:exposed_copper_ore",
            "minecraft:copper_golem",
            "minecraft:exposed_copper_block",
        ] {
            assert_eq!(BlockMaps::bedrock_waxed_variant(name), None, "{name}");
            assert_eq!(BlockMaps::bedrock_scraped_variant(name), None, "{name}");
            assert_eq!(BlockMaps::bedrock_weather_stage(name), None, "{name}");
            assert_eq!(
                BlockMaps::bedrock_next_oxidation_name(name),
                None,
                "{name}"
            );
        }
        assert_eq!(
            BlockMaps::bedrock_waxed_variant("minecraft:copper_door[open_bit=1]").as_deref(),
            Some("minecraft:waxed_copper_door")
        );
        assert_eq!(
            BlockMaps::bedrock_scraped_variant(
                "minecraft:waxed_double_cut_copper_slab[top_slot_bit=1]"
            )
            .as_deref(),
            Some("minecraft:double_cut_copper_slab")
        );
        assert_eq!(
            BlockMaps::bedrock_next_oxidation_name("double_cut_copper_slab").as_deref(),
            Some("exposed_double_cut_copper_slab")
        );
    }
}
