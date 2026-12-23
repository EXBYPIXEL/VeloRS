//! O(1) block-state property access over the pinned registry.
//!
//! Vanilla's `StateDefinition` enumerates a block's states as the cartesian
//! product of its properties sorted by name, the last property varying fastest,
//! and the global state registry lists every block's states contiguously. The
//! table below derives each property's stride from that layout and verifies it
//! against every registry descriptor at load, so `setValue` is arithmetic.
//!
//! Horizon copy, harmonized to Bedrock at the lookup boundary: bare and
//! `:path` block ids resolve in the `minecraft:` namespace (exact and foreign
//! ids are never rewritten), `minecraft:`-prefixed property spellings share the
//! unprefixed property key, and Bedrock's integer `facing_direction` reads and
//! writes through the same direction owner as Java's named `facing`.
use crate::{
    compression::invalid,
    registry::{BlockRegistry, BlockStateId},
};
use horizon_core::geometry::{Axis, Direction};
use std::{collections::HashMap, io};

/// Registry-order block index; equals vanilla's `Block` registry ID.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct BlockId(pub u16);

/// Interned property name (`facing`, `waterlogged`, ...), shared by all blocks.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct PropKey(pub u16);

#[derive(Clone, Debug)]
pub struct PropValue {
    pub text: Box<str>,
    pub int: Option<i32>,
    pub boolean: Option<bool>,
    pub direction: Option<Direction>,
}
impl PropValue {
    fn new(text: &str) -> Self {
        Self {
            int: text.parse().ok(),
            boolean: match text {
                "true" => Some(true),
                "false" => Some(false),
                _ => None,
            },
            direction: direction_from_name(text),
            text: text.into(),
        }
    }
}

#[derive(Clone, Debug)]
struct Slot {
    key: PropKey,
    stride: u32,
    values: Vec<PropValue>,
}

#[derive(Clone, Debug)]
pub struct BlockInfo {
    pub name: Box<str>,
    pub base: BlockStateId,
    pub count: u32,
    pub default: BlockStateId,
    slots: Vec<Slot>,
}

pub struct StateTable {
    blocks: Vec<BlockInfo>,
    state_block: Vec<u16>,
    keys: HashMap<String, PropKey>,
    key_names: Vec<String>,
    by_name: HashMap<Box<str>, BlockId>,
}

pub fn direction_from_name(name: &str) -> Option<Direction> {
    Some(match name {
        "down" => Direction::Down,
        "up" => Direction::Up,
        "north" => Direction::North,
        "south" => Direction::South,
        "west" => Direction::West,
        "east" => Direction::East,
        _ => return None,
    })
}
pub const fn direction_name(direction: Direction) -> &'static str {
    match direction {
        Direction::Down => "down",
        Direction::Up => "up",
        Direction::North => "north",
        Direction::South => "south",
        Direction::West => "west",
        Direction::East => "east",
    }
}
/// Bedrock `facing_direction` id (0 down .. 5 east) for a direction.
pub const fn bedrock_facing_id(direction: Direction) -> i64 {
    direction as i64
}
/// Direction for a Bedrock `facing_direction` id; out-of-range ids are
/// refused rather than guessed.
pub fn bedrock_direction_from_facing_id(id: i64) -> Option<Direction> {
    usize::try_from(id).ok().and_then(|i| Direction::ALL.get(i).copied())
}
pub const fn axis_name(axis: Axis) -> &'static str {
    match axis {
        Axis::X => "x",
        Axis::Y => "y",
        Axis::Z => "z",
    }
}

impl StateTable {
    pub fn new(registry: &BlockRegistry) -> io::Result<Self> {
        let mut table = Self {
            blocks: Vec::new(),
            state_block: Vec::with_capacity(registry.len()),
            keys: HashMap::new(),
            key_names: Vec::new(),
            by_name: HashMap::new(),
        };
        let mut index = 0;
        while index < registry.len() {
            let first = registry.state(BlockStateId(index as u32)).unwrap();
            let mut end = index + 1;
            while end < registry.len()
                && registry.state(BlockStateId(end as u32)).unwrap().name == first.name
            {
                end += 1;
            }
            let count = (end - index) as u32;
            let names: Vec<&String> = first.properties.keys().collect();
            let mut slots = Vec::with_capacity(names.len());
            let mut stride = count;
            for name in &names {
                let mut values = Vec::new();
                // Values of this property cycle with period (stride / len); the
                // first states with stride steps give each value in order.
                let mut seen = Vec::<&str>::new();
                for offset in 0..count {
                    let value = registry
                        .state(BlockStateId(index as u32 + offset))
                        .unwrap()
                        .properties[*name]
                        .as_str();
                    if !seen.contains(&value) {
                        seen.push(value);
                    }
                }
                stride /= seen.len() as u32;
                for value in seen {
                    values.push(PropValue::new(value));
                }
                let key = table.key_or_insert(name);
                slots.push(Slot {
                    key,
                    stride,
                    values,
                });
            }
            if stride != 1 {
                return Err(invalid("block state count is not a property product"));
            }
            // Order of values: derive from the states at multiples of stride.
            for slot in &mut slots {
                let len = slot.values.len() as u32;
                let name = &table.key_names[slot.key.0 as usize];
                slot.values = (0..len)
                    .map(|i| {
                        PropValue::new(
                            &registry
                                .state(BlockStateId(index as u32 + i * slot.stride))
                                .unwrap()
                                .properties[name],
                        )
                    })
                    .collect();
            }
            let block =
                BlockId(u16::try_from(table.blocks.len()).map_err(|_| invalid("too many blocks"))?);
            let default = registry
                .default_state(&first.name)
                .ok_or_else(|| invalid("block without default state"))?;
            let info = BlockInfo {
                name: first.name.as_str().into(),
                base: BlockStateId(index as u32),
                count,
                default,
                slots,
            };
            for offset in 0..count {
                let state = registry.state(BlockStateId(index as u32 + offset)).unwrap();
                for slot in &info.slots {
                    let value =
                        &slot.values[((offset / slot.stride) % slot.values.len() as u32) as usize];
                    if *value.text != *state.properties[&table.key_names[slot.key.0 as usize]] {
                        return Err(invalid(
                            "registry state order differs from vanilla's state definition",
                        ));
                    }
                }
                table.state_block.push(block.0);
            }
            if table.by_name.insert(info.name.clone(), block).is_some() {
                return Err(invalid("block states are not contiguous"));
            }
            table.blocks.push(info);
            index = end;
        }
        Ok(table)
    }
    fn key_or_insert(&mut self, name: &str) -> PropKey {
        if let Some(key) = self.keys.get(name) {
            return *key;
        }
        let key = PropKey(self.key_names.len() as u16);
        self.key_names.push(name.to_owned());
        self.keys.insert(name.to_owned(), key);
        key
    }
    /// Property keys absent from every block resolve to an unused key, so
    /// lookups through them simply report "no such property".
    pub fn key(&mut self, name: &str) -> PropKey {
        if let Some(key) = self.key_of(name) {
            return key;
        }
        // Intern the unprefixed spelling so the Bedrock and Java forms of a
        // property can never become two keys for one slot.
        self.key_or_insert(name.strip_prefix("minecraft:").unwrap_or(name))
    }
    /// An existing property key, without interning a new one. Bedrock's
    /// `minecraft:`-prefixed property spelling resolves to the same key.
    pub fn key_of(&self, name: &str) -> Option<PropKey> {
        self.keys
            .get(name)
            .or_else(|| name.strip_prefix("minecraft:").and_then(|n| self.keys.get(n)))
            .copied()
    }
    pub fn state_count(&self) -> usize {
        self.state_block.len()
    }
    pub fn block_count(&self) -> usize {
        self.blocks.len()
    }
    pub fn block(&self, state: BlockStateId) -> BlockId {
        BlockId(self.state_block[state.0 as usize])
    }
    pub fn info(&self, block: BlockId) -> &BlockInfo {
        &self.blocks[block.0 as usize]
    }
    pub fn name(&self, state: BlockStateId) -> &str {
        &self.info(self.block(state)).name
    }
    pub fn block_by_name(&self, name: &str) -> Option<BlockId> {
        if let Some(block) = self.by_name.get(name) {
            return Some(*block);
        }
        // Bedrock ids are commonly bare; `Identifier.parse` defaults those
        // (and `:path`) to `minecraft:`. A foreign namespace is not guessed.
        let path = match name.split_once(':') {
            None => Some(name),
            Some(("", path)) => Some(path),
            Some(_) => None,
        }?;
        self.by_name.get(format!("minecraft:{path}").as_str()).copied()
    }
    pub fn default_state(&self, block: BlockId) -> BlockStateId {
        self.info(block).default
    }
    pub fn is(&self, state: BlockStateId, block: BlockId) -> bool {
        self.state_block[state.0 as usize] == block.0
    }
    fn slot(&self, state: BlockStateId, key: PropKey) -> Option<&Slot> {
        self.info(self.block(state))
            .slots
            .iter()
            .find(|slot| slot.key == key)
    }
    pub fn has(&self, state: BlockStateId, key: PropKey) -> bool {
        self.slot(state, key).is_some()
    }
    fn index_in(&self, state: BlockStateId, slot: &Slot) -> u32 {
        let base = self.info(self.block(state)).base.0;
        ((state.0 - base) / slot.stride) % slot.values.len() as u32
    }
    pub fn value(&self, state: BlockStateId, key: PropKey) -> Option<&PropValue> {
        let slot = self.slot(state, key)?;
        Some(&slot.values[self.index_in(state, slot) as usize])
    }
    pub fn text(&self, state: BlockStateId, key: PropKey) -> &str {
        self.value(state, key).map_or("", |v| &v.text)
    }
    /// Missing boolean properties read as false.
    pub fn bool(&self, state: BlockStateId, key: PropKey) -> bool {
        self.value(state, key)
            .and_then(|v| v.boolean)
            .unwrap_or(false)
    }
    /// Missing integer properties read as 0.
    pub fn int(&self, state: BlockStateId, key: PropKey) -> i32 {
        self.value(state, key).and_then(|v| v.int).unwrap_or(0)
    }
    pub fn dir(&self, state: BlockStateId, key: PropKey) -> Option<Direction> {
        let value = self.value(state, key)?;
        value.direction.or_else(|| {
            // Bedrock spells facing as the integer `facing_direction`.
            (self.key_names[key.0 as usize] == "facing_direction")
                .then(|| value.int.and_then(|i| bedrock_direction_from_facing_id(i.into())))
                .flatten()
        })
    }
    /// Number of values and minimum/maximum for integer properties.
    pub fn int_range(&self, state: BlockStateId, key: PropKey) -> Option<(i32, i32)> {
        let slot = self.slot(state, key)?;
        let ints = slot.values.iter().filter_map(|v| v.int);
        Some((ints.clone().min()?, ints.max()?))
    }
    pub fn values(&self, block: BlockId, key: PropKey) -> impl Iterator<Item = &PropValue> {
        self.info(block)
            .slots
            .iter()
            .filter(move |slot| slot.key == key)
            .flat_map(|slot| slot.values.iter())
    }
    fn with_index(&self, state: BlockStateId, slot: &Slot, index: u32) -> BlockStateId {
        let current = self.index_in(state, slot);
        BlockStateId(state.0 - current * slot.stride + index * slot.stride)
    }
    /// `setValue` by text; None if the block lacks the property or value.
    pub fn with_text(&self, state: BlockStateId, key: PropKey, text: &str) -> Option<BlockStateId> {
        let slot = self.slot(state, key)?;
        if let Some(index) = slot.values.iter().position(|v| &*v.text == text) {
            return Some(self.with_index(state, slot, index as u32));
        }
        // Bedrock state values are typed: a byte boolean arrives as 0/1 and
        // `facing_direction` as an integer, where Java stores true/false and
        // a direction name. Resolve those spellings through the typed owners,
        // gated on the slot actually holding that kind of value: an integer
        // id only names a direction on a direction-valued slot, and a
        // direction name only becomes an id on `facing_direction` itself —
        // never on an unrelated integer property (`power`, `age`, ...).
        if slot.values.iter().any(|v| v.direction.is_some()) {
            if let Some(direction) = text
                .parse::<i64>()
                .ok()
                .and_then(bedrock_direction_from_facing_id)
            {
                return self.with_text(state, key, direction_name(direction));
            }
        }
        match text {
            "0" => self.with_bool(state, key, false),
            "1" => self.with_bool(state, key, true),
            _ if self.key_names[key.0 as usize] == "facing_direction" => {
                direction_from_name(text)
                    .and_then(|d| self.with_int(state, key, bedrock_facing_id(d) as i32))
            }
            _ => None,
        }
    }
    pub fn with_int(&self, state: BlockStateId, key: PropKey, value: i32) -> Option<BlockStateId> {
        let slot = self.slot(state, key)?;
        let index = slot.values.iter().position(|v| v.int == Some(value))?;
        Some(self.with_index(state, slot, index as u32))
    }
    pub fn with_bool(
        &self,
        state: BlockStateId,
        key: PropKey,
        value: bool,
    ) -> Option<BlockStateId> {
        let slot = self.slot(state, key)?;
        let index = slot.values.iter().position(|v| v.boolean == Some(value))?;
        Some(self.with_index(state, slot, index as u32))
    }
    pub fn with_dir(
        &self,
        state: BlockStateId,
        key: PropKey,
        value: Direction,
    ) -> Option<BlockStateId> {
        self.with_text(state, key, direction_name(value)).or_else(|| {
            // The integer spelling is Bedrock's `facing_direction` alone;
            // falling back on any integer slot would let a direction write
            // leak into an unrelated property (`power`, `age`, ...).
            let is_facing_direction = self
                .key_names
                .get(key.0 as usize)
                .is_some_and(|name| name.strip_prefix("minecraft:").unwrap_or(name) == "facing_direction");
            is_facing_direction
                .then(|| self.with_int(state, key, bedrock_facing_id(value) as i32))
                .flatten()
        })
    }
    /// Vanilla `setValue` callers always pass legal values; when Horizon's port
    /// would compute an illegal one the state is returned unchanged.
    pub fn set_text(&self, state: BlockStateId, key: PropKey, text: &str) -> BlockStateId {
        self.with_text(state, key, text).unwrap_or(state)
    }
    pub fn set_int(&self, state: BlockStateId, key: PropKey, value: i32) -> BlockStateId {
        self.with_int(state, key, value).unwrap_or(state)
    }
    pub fn set_bool(&self, state: BlockStateId, key: PropKey, value: bool) -> BlockStateId {
        self.with_bool(state, key, value).unwrap_or(state)
    }
    pub fn set_dir(&self, state: BlockStateId, key: PropKey, value: Direction) -> BlockStateId {
        self.with_dir(state, key, value).unwrap_or(state)
    }
    /// `cycle`: the next value in definition order, wrapping around.
    pub fn cycle(&self, state: BlockStateId, key: PropKey) -> BlockStateId {
        let Some(slot) = self.slot(state, key) else {
            return state;
        };
        let next = (self.index_in(state, slot) + 1) % slot.values.len() as u32;
        self.with_index(state, slot, next)
    }
    /// `Block.withPropertiesOf`: copy every property the target block shares.
    pub fn with_properties_of(&self, target: BlockId, source: BlockStateId) -> BlockStateId {
        let mut result = self.default_state(target);
        for slot in &self.info(self.block(source)).slots {
            let value = &slot.values[self.index_in(source, slot) as usize];
            if let Some(next) = self.with_text(result, slot.key, &value.text) {
                result = next;
                continue;
            }
            // Java `facing` and Bedrock `facing_direction` are one property
            // under two keys; copy across the spelling through the direction
            // owner when the target only carries the other form.
            let alias = match self.key_names[slot.key.0 as usize].as_str() {
                "facing" => Some("facing_direction"),
                "facing_direction" => Some("facing"),
                _ => None,
            };
            if let Some(next) = alias
                .and_then(|name| self.key_of(name))
                .zip(self.dir(source, slot.key))
                .and_then(|(key, direction)| self.with_dir(result, key, direction))
            {
                result = next;
            }
        }
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bedrock_facing_ids_round_trip_and_refuse_out_of_range() {
        for direction in Direction::ALL {
            assert_eq!(
                bedrock_direction_from_facing_id(bedrock_facing_id(direction)),
                Some(direction)
            );
        }
        assert_eq!(bedrock_direction_from_facing_id(-1), None);
        assert_eq!(bedrock_direction_from_facing_id(6), None);
    }

    #[test]
    fn bare_bedrock_block_ids_resolve_without_guessing_foreign_names() {
        let mut table = StateTable {
            blocks: Vec::new(),
            state_block: Vec::new(),
            keys: HashMap::new(),
            key_names: Vec::new(),
            by_name: HashMap::new(),
        };
        table.by_name.insert("minecraft:stone".into(), BlockId(7));
        assert_eq!(table.block_by_name("stone"), Some(BlockId(7)));
        assert_eq!(table.block_by_name(":stone"), Some(BlockId(7)));
        assert_eq!(table.block_by_name("minecraft:stone"), Some(BlockId(7)));
        assert_eq!(table.block_by_name("custom:stone"), None);
        let facing = table.key("facing");
        assert_eq!(table.key("minecraft:facing"), facing);
        assert_eq!(table.key_of("minecraft:facing"), Some(facing));
    }

    #[test]
    fn bedrock_facing_spellings_convert_both_ways_without_leaking() {
        let slot = |key: u16, values: &[&str]| Slot {
            key: PropKey(key),
            stride: 1,
            values: values.iter().map(|v| PropValue::new(v)).collect(),
        };
        let block = |name: &str, base: u32, count: u32, slot: Slot| BlockInfo {
            name: name.into(),
            base: BlockStateId(base),
            count,
            default: BlockStateId(base),
            slots: vec![slot],
        };
        let table = StateTable {
            blocks: vec![
                block(
                    "minecraft:java_facing",
                    0,
                    4,
                    slot(0, &["north", "south", "east", "west"]),
                ),
                block(
                    "minecraft:bedrock_facing",
                    4,
                    4,
                    slot(1, &["2", "3", "4", "5"]),
                ),
                block("minecraft:wire", 8, 2, slot(2, &["0", "5"])),
            ],
            state_block: vec![0, 0, 0, 0, 1, 1, 1, 1, 2, 2],
            keys: HashMap::from([
                ("facing".to_owned(), PropKey(0)),
                ("facing_direction".to_owned(), PropKey(1)),
                ("power".to_owned(), PropKey(2)),
            ]),
            key_names: vec![
                "facing".to_owned(),
                "facing_direction".to_owned(),
                "power".to_owned(),
            ],
            by_name: HashMap::new(),
        };
        // Bedrock integer id onto Java named facing, and the reverse.
        assert_eq!(
            table.with_text(BlockStateId(0), PropKey(0), "5"),
            Some(BlockStateId(2))
        );
        assert_eq!(
            table.with_text(BlockStateId(4), PropKey(1), "east"),
            Some(BlockStateId(7))
        );
        // A direction name is not a value of an unrelated integer property.
        assert_eq!(table.with_text(BlockStateId(8), PropKey(2), "east"), None);
        // Nor may a typed direction write leak its Bedrock id into one:
        // east is id 5, which `power` happens to hold, yet must refuse.
        assert_eq!(table.with_dir(BlockStateId(8), PropKey(2), Direction::East), None);
        assert_eq!(
            table.with_dir(BlockStateId(4), PropKey(1), Direction::East),
            Some(BlockStateId(7))
        );
        assert_eq!(
            table.with_dir(BlockStateId(0), PropKey(0), Direction::East),
            Some(BlockStateId(2))
        );
        // `withPropertiesOf` copies across the facing spelling split.
        assert_eq!(
            table.with_properties_of(BlockId(1), BlockStateId(2)),
            BlockStateId(7)
        );
        assert_eq!(
            table.with_properties_of(BlockId(0), BlockStateId(7)),
            BlockStateId(2)
        );
    }
}
