//! The 1.21.50 item table: string id ↔ network numeric id, max stack size,
//! and the [`ItemTypeEntry`] list the server advertises in StartGame.
//!
//! Data is PrismarineJS/minecraft-data's Bedrock `items.json`. minecraft-data
//! has no 1.21.50 item dump, so the nearest published list (1.21.60) is
//! vendored gzipped; the item id space is stable across these point releases.
//! Since 1.16.100 the server's advertised item table defines the network ids
//! for the session (pmmp `ItemTypeDictionary`), so the client maps its items
//! by string name onto whatever ids we send — as long as the wire uses the
//! same table, vanilla items resolve correctly.

use std::collections::HashMap;
use std::io::Read as _;
use std::sync::OnceLock;

/// One item type: its string id, network numeric id, and stack limit.
#[derive(Debug, Clone)]
pub struct ItemType {
    /// Namespaced-less string id (e.g. `diamond_sword`).
    pub name: String,
    /// Network numeric id (the on-wire item id for this session).
    pub numeric_id: i32,
    /// Maximum stack size (1–64).
    pub max_stack: u8,
}

/// One entry in the StartGame item table (string id, numeric id, component flag).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ItemTypeEntry {
    /// String id.
    pub string_id: String,
    /// Numeric id.
    pub numeric_id: i16,
    /// Whether the item is data-driven (component-based); vanilla items are not.
    pub component_based: bool,
}

/// The loaded item table.
pub struct ItemTable {
    items: Vec<ItemType>,
    by_name: HashMap<String, usize>,
    by_id: HashMap<i32, usize>,
}

static TABLE: OnceLock<ItemTable> = OnceLock::new();

impl ItemTable {
    /// The process-wide item table, parsed on first use (~1.8k entries).
    pub fn global() -> &'static ItemTable {
        TABLE.get_or_init(|| Self::parse().expect("vendored items.json.gz must parse"))
    }

    fn parse() -> Result<Self, String> {
        let gz = include_bytes!("../data/items.json.gz");
        let mut json = String::with_capacity(128 * 1024);
        flate2::read::GzDecoder::new(gz.as_slice())
            .read_to_string(&mut json)
            .map_err(|e| e.to_string())?;
        let raw: Vec<RawItem> = serde_json::from_str(&json).map_err(|e| e.to_string())?;

        let mut items = Vec::with_capacity(raw.len());
        let mut by_name = HashMap::with_capacity(raw.len());
        let mut by_id = HashMap::with_capacity(raw.len());
        for entry in raw {
            let index = items.len();
            by_name.insert(entry.name.clone(), index);
            by_id.insert(entry.id, index);
            items.push(ItemType {
                name: entry.name,
                numeric_id: entry.id,
                max_stack: entry.stack.clamp(1, 64),
            });
        }
        Ok(Self {
            items,
            by_name,
            by_id,
        })
    }

    /// Number of item types.
    pub fn len(&self) -> usize {
        self.items.len()
    }

    /// True when the table is empty (never, for valid data).
    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    /// Looks up an item by string id (accepts a `minecraft:` prefix).
    pub fn by_name(&self, name: &str) -> Option<&ItemType> {
        let name = name.strip_prefix("minecraft:").unwrap_or(name);
        self.by_name.get(name).map(|&i| &self.items[i])
    }

    /// Looks up an item by network numeric id.
    pub fn by_numeric_id(&self, id: i32) -> Option<&ItemType> {
        self.by_id.get(&id).map(|&i| &self.items[i])
    }

    /// All item types, in numeric-id order.
    pub fn items(&self) -> &[ItemType] {
        &self.items
    }

    /// Builds the StartGame item table. Vanilla items are not component-based.
    pub fn start_game_entries(&self) -> Vec<ItemTypeEntry> {
        self.items
            .iter()
            .filter_map(|item| {
                i16::try_from(item.numeric_id)
                    .ok()
                    .map(|numeric_id| ItemTypeEntry {
                        string_id: format!("minecraft:{}", item.name),
                        numeric_id,
                        component_based: false,
                    })
            })
            .collect()
    }
}

#[derive(serde::Deserialize)]
struct RawItem {
    name: String,
    id: i32,
    stack: u8,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn table_loads_and_resolves_known_items() {
        let table = ItemTable::global();
        assert!(table.len() > 1000, "full vanilla item list");
        assert_eq!(table.by_name("air").unwrap().numeric_id, 0);
        assert_eq!(table.by_name("minecraft:stone").unwrap().numeric_id, 1);
        assert_eq!(table.by_name("diamond_sword").unwrap().max_stack, 1);
        assert_eq!(table.by_name("apple").unwrap().max_stack, 64);
        assert!(table.by_name("velors:not_real").is_none());
    }

    #[test]
    fn numeric_lookup_roundtrips() {
        let table = ItemTable::global();
        let stone = table.by_name("stone").unwrap();
        assert_eq!(table.by_numeric_id(stone.numeric_id).unwrap().name, "stone");
    }

    #[test]
    fn start_game_entries_are_prefixed_and_non_component() {
        let table = ItemTable::global();
        let entries = table.start_game_entries();
        assert_eq!(entries.len(), table.len());
        let stone = entries
            .iter()
            .find(|e| e.string_id == "minecraft:stone")
            .unwrap();
        assert_eq!(stone.numeric_id, 1);
        assert!(!stone.component_based);
    }
}
