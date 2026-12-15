//! Complete Bedrock 1.21.50 block/item registry.
//! Data extracted verbatim from server.py embedded blobs
//! (PocketMine BedrockData 2.15.0+bedrock-1.21.50): 1253 blocks,
//! 15162 canonical states, 1789 items. Hashes precomputed in parallel.

use crate::codec::{block_hash, state_byte, state_int, state_str, Writer};
use std::collections::HashMap;
use std::sync::OnceLock;

pub const BLOCK_REGISTRY_TXT: &str = include_str!("../data/block_registry.txt");
pub const ITEM_TABLE_TXT: &str = include_str!("../data/item_table.txt");
// Binary registry/template data is stored base64-encoded as text in
// data/*.b64 so the source tree stays text-only (snapshot pushes and
// code review); decoded once at first use.
/// Base64 decode for embedded data blobs (registry templates and the
/// creative catalog's block-state / item-NBT payloads in
/// inventory.rs). Invalid characters decode as 0; callers that need
/// strictness validate the decoded bytes (the creative tests do).
pub fn decode_base64(text: &str) -> Vec<u8> {
    decode_b64(text)
}

fn decode_b64(text: &str) -> Vec<u8> {
    fn val(c: u8) -> u32 {
        match c {
            b'A'..=b'Z' => (c - b'A') as u32,
            b'a'..=b'z' => (c - b'a' + 26) as u32,
            b'0'..=b'9' => (c - b'0' + 52) as u32,
            b'+' => 62,
            b'/' => 63,
            _ => 0,
        }
    }
    let clean: Vec<u8> = text.bytes().filter(|b| !b.is_ascii_whitespace()).collect();
    let mut out = Vec::with_capacity(clean.len() * 3 / 4);
    for chunk in clean.chunks(4) {
        let mut n: u32 = 0;
        for i in 0..4 {
            n = (n << 6) | if i < chunk.len() && chunk[i] != b'=' { val(chunk[i]) } else { 0 };
        }
        out.push((n >> 16) as u8);
        if chunk.len() > 2 && chunk[2] != b'=' { out.push((n >> 8) as u8); }
        if chunk.len() > 3 && chunk[3] != b'=' { out.push(n as u8); }
    }
    out
}
macro_rules! b64_data {
    ($name:ident, $file:literal) => {
        pub fn $name() -> &'static [u8] {
            static DATA: OnceLock<Vec<u8>> = OnceLock::new();
            DATA.get_or_init(|| decode_b64(include_str!($file)))
        }
    };
}
b64_data!(biome_definitions_nbt, "../data/biome_definitions.nbt.b64");
b64_data!(actor_identifiers_nbt, "../data/actor_identifiers.nbt.b64");
b64_data!(vanilla_templates, "../data/vanilla_templates.bin.b64");
b64_data!(dimension_templates, "../data/dimension_templates.bin.b64");

#[derive(Clone, Debug, PartialEq)]
pub enum StateValue {
    Int(i64),
    Str(String),
}

#[derive(Debug)]
pub struct BlockDef {
    pub name: String,
    pub hardness: f64,
    pub tool: i32,
    pub level: i32,
    pub solid: bool,
    pub default_index: usize,
    pub drops: Vec<String>,
    pub state_keys: Vec<String>,
    pub states: Vec<Vec<StateValue>>, // parallel to state_keys
    pub hashes: Vec<i32>,
}

impl BlockDef {
    pub fn default_hash(&self) -> i32 { self.hashes[self.default_index] }
    pub fn default_states(&self) -> Vec<(String, StateValue)> {
        self.state_keys.iter().cloned()
            .zip(self.states[self.default_index].iter().cloned()).collect()
    }
    /// Index of canonical state matching plain overrides (missing keys
    /// fall back to default), like Python find_state.
    pub fn find_state(&self, plain: &[(String, StateValue)]) -> Option<usize> {
        let mut want = self.states[self.default_index].clone();
        for (k, v) in plain {
            if let Some(i) = self.state_keys.iter().position(|x| x == k) {
                want[i] = v.clone();
            }
        }
        self.states.iter().position(|s| *s == want)
    }
}

pub struct Registry {
    pub blocks: HashMap<String, BlockDef>,
    pub block_order: Vec<String>,
    pub by_hash: HashMap<i32, (String, usize)>,
    pub state_count: usize,
    pub item_stack_sizes: HashMap<String, i32>,
    pub items: Vec<(String, i16, bool)>,
    pub item_by_name: HashMap<String, i16>,
    pub item_by_id: HashMap<i16, String>,
    pub state_key_types: HashMap<String, char>,
}

static REGISTRY: OnceLock<Registry> = OnceLock::new();

pub fn registry() -> &'static Registry {
    REGISTRY.get_or_init(Registry::load)
}

impl Registry {
    fn load() -> Self {
        let mut key_names: Vec<String> = Vec::new();
        let mut key_string_values: Vec<Vec<String>> = Vec::new();
        let mut state_key_types: HashMap<String, char> = HashMap::new();
        let mut hardness_values: Vec<f64> = Vec::new();
        let mut item_stack_sizes: HashMap<String, i32> = HashMap::new();
        let mut raw_blocks: Vec<(String, f64, i32, i32, bool, usize, Vec<String>, Vec<String>, Vec<Vec<StateValue>>)> = Vec::new();

        for line in BLOCK_REGISTRY_TXT.lines() {
            if let Some(rest) = line.strip_prefix("K|") {
                for entry in rest.split(';') {
                    let parts: Vec<&str> = entry.split('~').collect();
                    key_names.push(parts[0].to_string());
                    state_key_types.insert(parts[0].to_string(),
                        parts[1].chars().next().unwrap_or('i'));
                    key_string_values.push(if parts.len() > 2 {
                        parts[2].split(',').map(|s| s.to_string()).collect()
                    } else { Vec::new() });
                }
            } else if let Some(rest) = line.strip_prefix("H|") {
                hardness_values = rest.split(',').filter_map(|v| v.parse().ok()).collect();
            } else if let Some(rest) = line.strip_prefix("S|") {
                for entry in rest.split(';') {
                    if let Some((name, size)) = entry.rsplit_once(':') {
                        if let Ok(size) = size.parse() {
                            item_stack_sizes.insert(name.to_string(), size);
                        }
                    }
                }
            } else if !line.is_empty() {
                let f: Vec<&str> = line.split('|').collect();
                if f.len() < 9 { continue; }
                let skey_idx: Vec<usize> = if f[7].is_empty() { Vec::new() }
                    else { f[7].split(',').filter_map(|i| i.parse().ok()).collect() };
                let skeys: Vec<String> = skey_idx.iter().map(|&i| key_names[i].clone()).collect();
                let mut states: Vec<Vec<StateValue>> = Vec::new();
                for enc in f[8].split(';') {
                    let mut plain: Vec<StateValue> = Vec::new();
                    if !skeys.is_empty() {
                        for (j, v) in enc.split(',').enumerate() {
                            let ki = skey_idx[j];
                            let k = &skeys[j];
                            if state_key_types.get(k) == Some(&'s') {
                                let idx: usize = v.parse().unwrap_or(0);
                                plain.push(StateValue::Str(
                                    key_string_values[ki].get(idx).cloned().unwrap_or_default()));
                            } else {
                                plain.push(StateValue::Int(v.parse().unwrap_or(0)));
                            }
                        }
                    }
                    states.push(plain);
                }
                raw_blocks.push((
                    format!("minecraft:{}", f[0]),
                    hardness_values.get(f[1].parse::<usize>().unwrap_or(0)).copied().unwrap_or(0.0),
                    f[2].parse().unwrap_or(0),
                    f[3].parse().unwrap_or(0),
                    f[4] == "1",
                    f[5].parse().unwrap_or(0),
                    if f[6].is_empty() { Vec::new() }
                    else { f[6].split(',').map(|d| format!("minecraft:{}", d)).collect() },
                    skeys,
                    states,
                ));
            }
        }

        // Precompute all 15162 state hashes in parallel.
        use rayon::prelude::*;
        let key_types = &state_key_types;
        let blocks_vec: Vec<BlockDef> = raw_blocks.into_par_iter().map(|(name, hardness, tool, level, solid, default_index, drops, state_keys, states)| {
            let hashes: Vec<i32> = states.iter().map(|st| {
                let enc: Vec<(String, u8, Vec<u8>)> = state_keys.iter().zip(st.iter()).map(|(k, v)| {
                    let (tag, bytes) = match v {
                        StateValue::Str(s) => state_str(s),
                        StateValue::Int(i) => {
                            if key_types.get(k) == Some(&'b') { state_byte(*i) } else { state_int(*i) }
                        }
                    };
                    (k.clone(), tag, bytes)
                }).collect();
                block_hash(&name, &enc)
            }).collect();
            BlockDef { name, hardness, tool, level, solid, default_index, drops, state_keys, states, hashes }
        }).collect();

        let mut blocks: HashMap<String, BlockDef> = HashMap::with_capacity(blocks_vec.len());
        let mut block_order: Vec<String> = Vec::with_capacity(blocks_vec.len());
        let mut by_hash: HashMap<i32, (String, usize)> = HashMap::new();
        let mut state_count = 0usize;
        for b in blocks_vec {
            state_count += b.states.len();
            for (i, h) in b.hashes.iter().enumerate() {
                by_hash.entry(*h).or_insert_with(|| (b.name.clone(), i));
            }
            block_order.push(b.name.clone());
            blocks.insert(b.name.clone(), b);
        }

        let mut items: Vec<(String, i16, bool)> = Vec::new();
        let mut item_by_name: HashMap<String, i16> = HashMap::new();
        let mut item_by_id: HashMap<i16, String> = HashMap::new();
        for line in ITEM_TABLE_TXT.lines() {
            let mut it = line.rsplitn(3, ',');
            let comp = it.next().unwrap_or("0");
            let nid: i16 = it.next().unwrap_or("0").parse().unwrap_or(0);
            let name = it.next().unwrap_or("").to_string();
            if name.is_empty() { continue; }
            item_by_name.insert(name.clone(), nid);
            item_by_id.entry(nid).or_insert_with(|| name.clone());
            items.push((name, nid, comp == "1"));
        }

        Registry {
            blocks, block_order, by_hash, state_count, item_stack_sizes,
            items, item_by_name, item_by_id, state_key_types,
        }
    }

    pub fn block(&self, name: &str) -> Option<&BlockDef> { self.blocks.get(name) }

    /// Canonical state index matching plain overrides exactly (after
    /// default fill), or None when the override set is not a real
    /// state of the block. `runtime_id` silently falls back to the
    /// default state; creative-catalog validation uses this strict
    /// form so a wrong block-state payload (which renders with the
    /// wrong / missing texture in the creative menu) cannot pass.
    pub fn state_index(&self, name: &str, plain: &[(String, StateValue)]) -> Option<usize> {
        self.blocks.get(name)?.find_state(plain)
    }

    pub fn runtime_id(&self, name: &str, plain: &[(String, StateValue)]) -> i32 {
        match self.blocks.get(name) {
            Some(d) => {
                if plain.is_empty() { return d.default_hash(); }
                match d.find_state(plain) {
                    Some(i) => d.hashes[i],
                    None => d.default_hash(),
                }
            }
            None => block_hash(name, &[]),
        }
    }

    pub fn item_table_bytes(&self) -> Vec<u8> {
        let mut w = Writer::with_capacity(40_000);
        w.varuint(self.items.len() as u64);
        for (name, nid, comp) in &self.items {
            w.string(name); w.lei16(*nid); w.bool(*comp);
        }
        w.finish()
    }

    pub fn resolve_item(&self, text: &str) -> Option<String> {
        let name = text.trim().to_lowercase();
        if self.item_by_name.contains_key(&name) { return Some(name); }
        let full = format!("minecraft:{}", name);
        if self.item_by_name.contains_key(&full) { return Some(full); }
        None
    }
}

pub fn air_hash() -> i32 { block_hash("minecraft:air", &[]) }

/// Parse a little-endian NBT compound of scalar block states — the
/// exact payload PocketMine BedrockData stores base64-encoded in
/// creativeitems.json `block_states`, and the same LE-NBT form the
/// client expects inside item extra data. Only the scalar tags block
/// states use are accepted (byte / int / string); anything else, a
/// truncated buffer, or trailing garbage returns None.
pub fn parse_block_states_nbt(bytes: &[u8]) -> Option<Vec<(String, StateValue)>> {
    fn u16le(b: &[u8], p: &mut usize) -> Option<usize> {
        let v = u16::from_le_bytes([*b.get(*p)?, *b.get(*p + 1)?]) as usize;
        *p += 2;
        Some(v)
    }
    fn text(b: &[u8], p: &mut usize) -> Option<String> {
        let n = u16le(b, p)?;
        let s = std::str::from_utf8(b.get(*p..*p + n)?).ok()?.to_string();
        *p += n;
        Some(s)
    }
    if bytes.first() != Some(&10) {
        return None;
    }
    let mut p = 1usize;
    let _root_name = text(bytes, &mut p)?;
    let mut out = Vec::new();
    loop {
        let tag = *bytes.get(p)?;
        p += 1;
        if tag == 0 {
            break;
        }
        let name = text(bytes, &mut p)?;
        let value = match tag {
            1 => {
                let v = *bytes.get(p)? as i8;
                p += 1;
                StateValue::Int(v as i64)
            }
            3 => {
                let v = i32::from_le_bytes([
                    *bytes.get(p)?, *bytes.get(p + 1)?,
                    *bytes.get(p + 2)?, *bytes.get(p + 3)?,
                ]);
                p += 4;
                StateValue::Int(v as i64)
            }
            8 => StateValue::Str(text(bytes, &mut p)?),
            _ => return None,
        };
        out.push((name, value));
    }
    if p != bytes.len() {
        return None;
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn registry_counts() {
        let r = registry();
        assert_eq!(r.blocks.len(), 1253);
        assert_eq!(r.state_count, 15162);
        assert_eq!(r.items.len(), 1789);
        assert_eq!(r.runtime_id("minecraft:stone", &[]), -2144268767);
    }
}
