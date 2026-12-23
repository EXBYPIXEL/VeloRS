//! Saved section palettes and storage-level chunk access. Changes here do not
//! run block behavior, lighting, heightmaps, neighbor updates or scheduled ticks.
//!
//! Horizon copy, harmonized to Bedrock: the resident [`BlockSection`] is the
//! section storage inside `worldgen::terrain::TerrainChunk`, which the live
//! generator fills (`fill_run`/`set`) and extracts (`fill_states`) into the
//! Bedrock chunk encoded for the client; [`PalettedContainer`] and
//! [`ChunkData`] are the saved (Java-shaped NBT) form of the same sections.
//! Saving either form follows vanilla `PalettedContainer.pack`: a fresh
//! first-use palette holding only states some cell still holds.
//! [`ChunkData`] itself is reached only from the `horizon-world` CLI
//! (`get-block`/`edit-block-data` in `main.rs`), not the live server path;
//! `legacy_entities` below has no caller yet (chunk-load entity restore
//! is not wired), so it is crate-private dead code kept for that wiring.
pub use crate::block_state_properties::BlockProperties;
use horizon_core::{
    position::{BlockPos, ChunkPos},
    storage::PackedStorage,
    ticks::{ChunkTicks, SavedTick, TickTypeId},
};
use std::collections::HashMap;
use std::io;
use {
    crate::{
        DATA_VERSION,
        compression::invalid,
        registry::{BlockRegistry, BlockStateId},
        tick_data,
        tick_data::TickKind,
    },
    horizon_core::nbt::{Compound, JavaString, NamedTag, Tag},
};

fn key(value: &str) -> JavaString {
    JavaString::from(value)
}
fn bits_for_palette(len: usize, min: u8) -> u8 {
    if len <= 1 {
        0
    } else {
        ((usize::BITS - (len - 1).leading_zeros()) as u8).max(min)
    }
}

/// `PalettedContainer.pack`'s palette rebuild, the one owner for every
/// container in this file: rewrite unpacked slot ids in place to a minimal
/// palette in first-use order, returning the old slots that palette holds,
/// in order. A slot no cell references (a state an edit replaced) is
/// dropped, so the saved bit width is the one for the states that remain.
fn first_use_remap(ids: &mut [u32], palette_len: usize) -> Vec<u32> {
    let mut order = Vec::with_capacity(palette_len.min(ids.len()));
    let mut remap = vec![u32::MAX; palette_len];
    for id in ids {
        let saved = &mut remap[*id as usize];
        if *saved == u32::MAX {
            *saved = order.len() as u32;
            order.push(*id);
        }
        *id = *saved;
    }
    order
}

/// The packed storage for remapped ids, or none when one state is all that
/// remains (configuration bits 0, `ZeroBitStorage`, no `data` written).
fn packed(ids: &[u32], distinct: usize, min_bits: u8) -> io::Result<Option<PackedStorage>> {
    let bits = bits_for_palette(distinct, min_bits);
    if bits == 0 {
        return Ok(None);
    }
    if bits > 32 {
        // `PackedStorage` owns the width range and its error: a wider
        // `min_bits` reaches its constructor exactly as the per-entry
        // build below replaced did, instead of overflowing the word
        // arithmetic.
        return PackedStorage::new(bits, ids.len())
            .map(Some)
            .map_err(|e| invalid(e.to_string()));
    }
    // Build each padded word in a register and store it once: writing
    // entry by entry paid `write`'s bounds check, word/shift locate and
    // read-modify-write of the same word for every one of a section's
    // 4,096 ids on each save, palette-growth re-pack and re-packing
    // load. Entries never cross a word (`PackedStorage`'s padded
    // layout, as `unpack_into` reads it back), values mask to `bits`
    // exactly as `write` masked them, and the tail word's padding
    // stays zero; `from_words` still validates the word count.
    let per_word = 64 / usize::from(bits);
    let word_count = ids.len().div_ceil(per_word);
    let mut words = Vec::new();
    words.try_reserve_exact(word_count).map_err(|_| {
        invalid(format!(
            "could not allocate packed storage of {word_count} words"
        ))
    })?;
    let mask = (1u64 << bits) - 1;
    for chunk in ids.chunks(per_word) {
        let mut word = 0u64;
        let mut shift = 0u32;
        for &id in chunk {
            word |= (u64::from(id) & mask) << shift;
            shift += u32::from(bits);
        }
        words.push(word);
    }
    PackedStorage::from_words(bits, ids.len(), words)
        .map(Some)
        .map_err(|e| invalid(e.to_string()))
}

#[derive(Clone, Debug)]
pub struct PalettedContainer {
    palette: Vec<Tag>,
    // Only loaded input can contain equal tags in multiple slots. Remember the
    // first slot of each such tag without changing the stored ids or bit width.
    // New slots appended by `set` are already unique and need no entry here.
    aliases: Option<Box<[u32]>>,
    storage: Option<PackedStorage>,
    entries: usize,
    min_bits: u8,
    extra: Compound,
}
impl PalettedContainer {
    pub fn uniform(value: Tag, entries: usize, min_bits: u8) -> io::Result<Self> {
        // `min_bits` 0 is the biome configuration: a saved biome palette
        // packs at exactly `ceillog2(palette size)` (1..=3 bits for the
        // list form, no floor as blocks' 4), and every path below
        // (`set` growth, `compact`, `to_nbt`, `from_nbt`) already packs
        // at that width. Rejecting 0 here made such a container
        // unloadable through `from_nbt`, which builds through here.
        if entries == 0 || min_bits > 32 {
            return Err(invalid("invalid palette dimensions"));
        }
        if matches!(value, Tag::End) {
            return Err(invalid("End cannot be a palette entry"));
        }
        Ok(Self {
            palette: vec![value],
            aliases: None,
            storage: None,
            entries,
            min_bits,
            extra: Compound::new(),
        })
    }

    pub fn from_nbt(tag: &Tag, entries: usize, min_bits: u8) -> io::Result<Self> {
        Self::from_nbt_inner(tag, entries, min_bits, true)
    }

    /// `from_nbt`, optionally skipping duplicate-slot alias
    /// resolution. The resident `BlockSection` build consumes only
    /// the palette, storage and extra fields and merges duplicate
    /// saved slots itself while remapping cells, and a
    /// `ChunkData::block` read consumes only the one cell it
    /// returns, so hashing every palette tag into the alias table
    /// on those paths was work whose result was dropped unread.
    /// The saved container keeps the table: its `compact` and
    /// `to_nbt` read a duplicate slot through its first slot.
    /// Validation and its order are the same either way.
    fn from_nbt_inner(
        tag: &Tag,
        entries: usize,
        min_bits: u8,
        resolve_aliases: bool,
    ) -> io::Result<Self> {
        let Tag::Compound(map) = tag else {
            return Err(invalid("palette container is not a compound"));
        };
        let Some(Tag::List(palette)) = map.get(&key("palette")) else {
            return Err(invalid("missing palette list"));
        };
        let first = palette.first().ok_or_else(|| invalid("empty palette"))?;
        let mut result = Self::uniform(first.clone(), entries, min_bits)?;
        if palette.len() > i32::MAX as usize || palette.iter().any(|t| matches!(t, Tag::End)) {
            return Err(invalid("invalid palette"));
        }
        result.palette = palette.clone();
        let bits = bits_for_palette(palette.len(), min_bits);
        if bits == 0 {
            // The saved form of a single value carries no `data`
            // (`pack` writes none), and the resident owner's
            // `from_packed` names a non-empty array beside a
            // one-entry palette as corrupt saved data. Dropping it
            // here instead loaded such a section as uniform and
            // `to_nbt` then erased the evidence, so the same saved
            // container was corrupt or clean depending on which
            // reader reached it. An empty long array is no data.
            match map.get(&key("data")) {
                None => {}
                Some(Tag::LongArray(words)) if words.is_empty() => {}
                Some(Tag::LongArray(_)) => {
                    return Err(invalid("single-entry palette carries data"));
                }
                Some(_) => return Err(invalid("palette data is not a long array")),
            }
        } else {
            let Some(Tag::LongArray(words)) = map.get(&key("data")) else {
                return Err(invalid("nonuniform palette is missing data"));
            };
            let storage =
                PackedStorage::from_words(bits, entries, words.iter().map(|&w| w as u64).collect())
                    .map_err(|e| invalid(e.to_string()))?;
            // Word-wise unpack, as in `compact`: a `get` per cell pays a
            // bounds check and a word/shift locate for every entry.
            let mut stack = [0u32; 4096];
            let mut heap;
            let ids: &[u32] = if entries <= stack.len() {
                let slice = &mut stack[..entries];
                storage.unpack_into(slice);
                slice
            } else {
                heap = storage.unpack();
                &heap
            };
            if ids.iter().any(|&id| id as usize >= palette.len()) {
                return Err(invalid("palette index outside palette"));
            }
            result.aliases = if resolve_aliases {
                duplicate_palette_slots(palette)
            } else {
                None
            };
            result.storage = Some(storage);
        }
        // Keep only the fields beside `palette`/`data`: cloning the
        // whole compound first copied the palette tags and the packed
        // `data` words on every load, only to remove both again.
        let (palette_key, data_key) = (key("palette"), key("data"));
        for (field, value) in map {
            if *field != palette_key && *field != data_key {
                result.extra.insert(field.clone(), value.clone());
            }
        }
        Ok(result)
    }

    pub fn bits(&self) -> u8 {
        self.storage.as_ref().map_or(0, PackedStorage::bits)
    }
    pub fn palette_len(&self) -> usize {
        self.palette.len()
    }
    pub fn get(&self, index: usize) -> io::Result<&Tag> {
        if index >= self.entries {
            return Err(invalid("section index out of bounds"));
        }
        // The storage, when present, holds exactly `entries` cells
        // (every constructor and repack builds it so), so the checked
        // `get` only re-proved the bound checked above.
        let palette_index = self.storage.as_ref().map_or(0, |s| s.read(index)) as usize;
        Ok(&self.palette[palette_index])
    }

    pub fn set(&mut self, index: usize, value: Tag) -> io::Result<Tag> {
        // Writing the value the cell already holds is a no-op: return
        // it as the old value without cloning the stored tag, scanning
        // the whole palette for it, or rewriting its slot. A cell
        // holding a loaded duplicate slot keeps that slot; `get`,
        // `compact` and `to_nbt` already read duplicates through their
        // first slot, so nothing observable changes. The bound check
        // still comes first, as it did through `get`.
        let old = {
            let current = self.get(index)?;
            if *current == value {
                return Ok(value);
            }
            if matches!(value, Tag::End) {
                return Err(invalid("End cannot be a palette entry"));
            }
            current.clone()
        };
        let id = if let Some(id) = self.palette.iter().position(|v| *v == value) {
            id
        } else {
            if self.palette.len() >= i32::MAX as usize {
                return Err(invalid("palette too large"));
            }
            let next_bits = bits_for_palette(self.palette.len() + 1, self.min_bits);
            if next_bits != self.bits() {
                // Word-wise unpack, as in `from_nbt`: copying cell by
                // cell paid a bounds check and a word/shift locate on
                // both the `get` and the `set` of every entry. The
                // distinct count is the palette this growth reaches,
                // so `packed` writes exactly `next_bits`.
                let next = match &self.storage {
                    None => PackedStorage::new(next_bits, self.entries)
                        .map_err(|e| invalid(e.to_string()))?,
                    Some(previous) => {
                        let mut stack = [0u32; 4096];
                        let mut heap;
                        let ids: &[u32] = if self.entries <= stack.len() {
                            let slice = &mut stack[..self.entries];
                            previous.unpack_into(slice);
                            slice
                        } else {
                            heap = previous.unpack();
                            &heap
                        };
                        packed(ids, self.palette.len() + 1, self.min_bits)?
                            .expect("a growing palette packs with storage")
                    }
                };
                debug_assert_eq!(next.bits(), next_bits);
                self.storage = Some(next);
            }
            self.palette.push(value);
            self.palette.len() - 1
        };
        if let Some(storage) = &mut self.storage {
            // `id` is a palette slot and the storage width is the one
            // for the palette size (growth above repacks when the new
            // slot needs a wider one), so the checked `set` could only
            // re-prove the bound and width already established.
            storage.write(index, id as u32);
        }
        Ok(old)
    }

    /// Rebuild a minimal palette in first-use order, preserving every entry.
    pub fn compact(&mut self) -> io::Result<()> {
        let Some(storage) = &self.storage else {
            self.palette.truncate(1);
            self.aliases = None;
            return Ok(());
        };
        let mut stack = [0u32; 4096];
        let mut heap;
        let indices: &mut [u32] = if self.entries <= stack.len() {
            let slice = &mut stack[..self.entries];
            storage.unpack_into(slice);
            slice
        } else {
            heap = storage.unpack();
            &mut heap
        };
        // Loaded duplicate slots alias their first slot, so the remap sees
        // each distinct tag once, exactly as the old tag-hashing rebuild did.
        if let Some(aliases) = &self.aliases {
            for id in indices.iter_mut() {
                if let Some(&first) = aliases.get(*id as usize) {
                    *id = first;
                }
            }
        }
        let order = first_use_remap(indices, self.palette.len());
        let new_palette: Vec<Tag> = order
            .iter()
            .map(|&old| self.palette[old as usize].clone())
            .collect();
        self.storage = packed(indices, new_palette.len(), self.min_bits)?;
        self.palette = new_palette;
        // The rebuilt palette holds each tag once, so no slot aliases another.
        self.aliases = None;
        Ok(())
    }

    /// `PalettedContainer.pack`: the cells re-encoded into a fresh palette in
    /// first-use order, so a slot no cell holds any more is not written and the
    /// bit count is the one for the entries that remain. Saving the palette as
    /// it is would keep a state a block edit replaced and pack wider than
    /// vanilla writes for the same cells.
    pub fn to_nbt(&self) -> Tag {
        let mut map = self.extra.clone();
        let Some(storage) = &self.storage else {
            map.insert(key("palette"), Tag::List(vec![self.palette[0].clone()]));
            return Tag::Compound(map);
        };
        // Stack ids, as in `compact`: `unpack` heap-allocated 16 KiB per
        // saved section (64-entry biomes included) on every save.
        let mut stack = [0u32; 4096];
        let mut heap;
        let ids: &mut [u32] = if self.entries <= stack.len() {
            let slice = &mut stack[..self.entries];
            storage.unpack_into(slice);
            slice
        } else {
            heap = storage.unpack();
            &mut heap
        };
        if let Some(aliases) = &self.aliases {
            for id in ids.iter_mut() {
                if let Some(&first) = aliases.get(*id as usize) {
                    *id = first;
                }
            }
        }
        let order = first_use_remap(ids, self.palette.len());
        let palette: Vec<Tag> = order
            .iter()
            .map(|&old| self.palette[old as usize].clone())
            .collect();
        map.insert(key("palette"), Tag::List(palette));
        if let Some(storage) = packed(ids, order.len(), self.min_bits).unwrap() {
            map.insert(
                key("data"),
                Tag::LongArray(storage.words().iter().map(|&v| v as i64).collect()),
            );
        }
        Tag::Compound(map)
    }
}

/// Resolve duplicate imported palette tags once, not once per cell on every save.
fn duplicate_palette_slots(palette: &[Tag]) -> Option<Box<[u32]>> {
    use std::collections::hash_map::Entry;

    let mut seen = HashMap::with_capacity(palette.len());
    let mut aliases: Option<Box<[u32]>> = None;
    for (id, tag) in (0u32..).zip(palette) {
        match seen.entry(tag) {
            Entry::Vacant(slot) => {
                slot.insert(id);
            }
            Entry::Occupied(slot) => {
                let aliases = aliases.get_or_insert_with(|| (0..palette.len() as u32).collect());
                aliases[id as usize] = *slot.get();
            }
        }
    }
    aliases
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct BlockState {
    pub name: String,
    pub properties: BlockProperties,
}
impl BlockState {
    pub fn to_nbt(&self) -> Tag {
        let mut map = Compound::new();
        map.insert(key("id"), Tag::String(key(&self.name)));
        if !self.properties.is_empty() {
            map.insert(
                key("properties"),
                Tag::Compound(
                    self.properties
                        .iter()
                        .map(|(k, v)| (key(k), Tag::String(key(v))))
                        .collect(),
                ),
            );
        }
        Tag::Compound(map)
    }
    /// A saved palette entry in any spelling the registry's saved-entry
    /// owner reads (`BlockRegistry::tolerant_state_id_from_nbt`): a bare
    /// name, Horizon's `{id, properties}`, the legacy `{Name, Properties}`,
    /// or Bedrock's `{name, states, version}`. Name precedence and
    /// property-compound order match that owner (legacy name first;
    /// `Properties`, then `states`, then `properties`, later winning), and
    /// Bedrock's typed integer state values read as their decimal string.
    /// Reading only `{id, properties}` here rejected every legacy- or
    /// Bedrock-authored section palette this file is handed, even though
    /// the registry resolves the same entry. Strictness is kept where the
    /// tolerant owner is lossy: a missing name, a non-compound property
    /// field, or a non-scalar property value is still an error, so table
    /// identity checks through this reader do not silently pass.
    pub fn from_nbt(tag: &Tag) -> io::Result<Self> {
        if let Tag::String(name) = tag {
            return Ok(Self {
                name: name.to_string().map_err(|e| invalid(e.to_string()))?,
                properties: BlockProperties::new(),
            });
        }
        let Some(name) = ["Name", "name", "id"]
            .iter()
            .find_map(|field| match tag.get(field) {
                Some(Tag::String(name)) => Some(name),
                _ => None,
            })
        else {
            return Err(invalid("block state is missing id"));
        };
        let mut properties = Vec::new();
        for field in ["Properties", "states", "properties"] {
            let Some(field_tag) = tag.get(field) else {
                continue;
            };
            let Tag::Compound(map) = field_tag else {
                return Err(invalid("block properties are not a compound"));
            };
            for (k, v) in map {
                let value = match v {
                    Tag::String(v) => v.to_string().map_err(|e| invalid(e.to_string()))?,
                    Tag::Byte(v) => v.to_string(),
                    Tag::Short(v) => v.to_string(),
                    Tag::Int(v) => v.to_string(),
                    Tag::Long(v) => v.to_string(),
                    _ => return Err(invalid("block property is not a string")),
                };
                properties.push((
                    k.to_string().map_err(|e| invalid(e.to_string()))?,
                    value,
                ));
            }
        }
        Ok(Self {
            name: name.to_string().map_err(|e| invalid(e.to_string()))?,
            properties: properties.into_iter().collect(),
        })
    }
}

/// `SerializableChunkData.postLoadChunk`: the entities a saved full chunk keeps in its own
/// `entities` list, which `ServerLevel.addLegacyChunkEntities` adds as the chunk loads. Only a
/// chunk last saved before 1.17 gave entities files of their own (`entities/`) has any; saving a
/// full chunk writes no such list.
#[allow(dead_code)] // no caller yet: see the module header
pub(crate) fn legacy_entities(root: &Tag) -> Vec<Tag> {
    match root.get("entities") {
        Some(Tag::List(entities)) => entities.clone(),
        _ => Vec::new(),
    }
}

/// The state an absent section reads as, and the one a created section
/// starts from.
fn air_state() -> BlockState {
    BlockState {
        name: "minecraft:air".to_owned(),
        properties: BlockProperties::new(),
    }
}

#[derive(Clone, Debug)]
pub struct ChunkData {
    root: NamedTag,
    position: ChunkPos,
}
impl ChunkData {
    pub fn new(mut root: NamedTag) -> io::Result<Self> {
        // `SerializableChunkData.parse` reads the position with
        // `getIntOr("xPos", 0)` and `getIntOr("zPos", 0)`, so a chunk that does
        // not carry them is the chunk at 0, 0; `getIntOr` takes every
        // numeric tag, not only `Int` (floats truncate toward zero, see `int_or`).
        let position = ChunkPos::new(
            int_or_zero(&root.tag, "xPos"),
            int_or_zero(&root.tag, "zPos"),
        );
        // `SerializableChunkData.parse` likewise reads
        // `getIntOr("DataVersion", -1)`: any numeric tag carrying the
        // version loads, and a missing or non-numeric one is -1, a
        // version mismatch. Matching only `Int` rejected a chunk whose
        // writer spelled the same version as a `Long` or a `Double`.
        let version = int_or(&root.tag, "DataVersion", -1);
        if version != DATA_VERSION {
            return Err(invalid(format!(
                "expected DataVersion {DATA_VERSION}, got {version}; data fixing is not implemented"
            )));
        }
        // `SerializableChunkData.parse` reads `getListOrEmpty("sections")`, so a
        // chunk without one is a chunk with no sections. Keep an empty list in
        // the tag: that is what the writer would put there, and every reader
        // below finds it.
        if !matches!(root.tag.get("sections"), Some(Tag::List(_))) {
            let Tag::Compound(map) = &mut root.tag else {
                unreachable!()
            };
            map.insert(key("sections"), Tag::List(Vec::new()));
        }
        // `SerializableChunkData.parse` reads each section with
        // `getCompoundOrEmpty` and `getByteOr("Y", (byte) 0)` into the
        // sections array slot for that Y: a section that is not a
        // compound, or whose `Y` is missing or not numeric, is the
        // empty section at Y 0, a numeric `Y` of any width narrows to
        // a byte, and a later section for a Y replaces the earlier
        // one in its slot. Rejecting those shapes made chunks vanilla
        // loads (an `Int` Y from a datafix-era writer, a duplicated
        // section) unreadable here. Normalize to what the writer
        // emits — one compound per Y, `Y` a byte, in ascending `Y`,
        // the sections array's order — so every reader below keeps
        // its exact match and `set_block_data` inserts into the
        // ascending list it assumes. Keeping the input order wrote
        // an unsorted section list back out, which vanilla's
        // array-backed parse and write never produce.
        let Tag::List(sections) = root.tag.get_mut("sections").unwrap() else {
            unreachable!()
        };
        for section in sections.iter_mut() {
            let y = section_y(section);
            match section {
                Tag::Compound(map) => {
                    map.insert(key("Y"), Tag::Byte(y));
                }
                _ => *section = Tag::compound([("Y", Tag::Byte(y))]),
            }
        }
        let mut seen = std::collections::BTreeSet::new();
        let mut keep = vec![true; sections.len()];
        for (index, section) in sections.iter().enumerate().rev() {
            let Some(Tag::Byte(y)) = section.get("Y") else {
                unreachable!()
            };
            keep[index] = seen.insert(*y);
        }
        let mut index = 0;
        sections.retain(|_| {
            let kept = keep[index];
            index += 1;
            kept
        });
        sections.sort_by_key(|section| match section.get("Y") {
            Some(Tag::Byte(y)) => *y,
            _ => unreachable!(),
        });
        Ok(Self { root, position })
    }
    pub fn position(&self) -> ChunkPos {
        self.position
    }
    pub fn into_nbt(self) -> NamedTag {
        self.root
    }
    pub fn root(&self) -> &NamedTag {
        &self.root
    }

    pub fn saved_ticks(
        &self,
        kind: TickKind,
        resolve: impl FnMut(&str) -> Option<TickTypeId>,
    ) -> io::Result<ChunkTicks> {
        // `SerializableChunkData.parse` reads the tick lists with
        // `getListOrEmpty`, as it does `sections` above: a missing
        // field and a field that is not a list are both no ticks.
        // Erroring on the non-list shape made a chunk vanilla loads
        // unreadable here, while the missing field already read as
        // empty, so the same empty tick list loaded or failed
        // depending on how its writer spelled it.
        let Some(tag) = self.root.tag.get(kind.field()) else {
            return Ok(ChunkTicks::default());
        };
        if !matches!(tag, Tag::List(_)) {
            return Ok(ChunkTicks::default());
        }
        let mut ticks = tick_data::read_list(tag, resolve)?;
        ticks.retain(|tick| tick.pos.chunk() == self.position);
        Ok(ChunkTicks::from_saved(ticks))
    }

    pub fn set_saved_ticks(
        &mut self,
        kind: TickKind,
        ticks: &[SavedTick],
        name: impl FnMut(TickTypeId) -> Option<String>,
    ) -> io::Result<()> {
        if ticks.iter().any(|tick| tick.pos.chunk() != self.position) {
            return Err(invalid("saved tick is outside this chunk"));
        }
        let tag = tick_data::write_list(ticks, name)?;
        let Tag::Compound(map) = &mut self.root.tag else {
            unreachable!()
        };
        map.insert(key(kind.field()), tag);
        Ok(())
    }

    fn section_index(&self, block: BlockPos) -> io::Result<Option<usize>> {
        if block.chunk() != self.position {
            return Err(invalid("block is outside this chunk"));
        }
        let section_y = i8::try_from(block.y >> 4)
            .map_err(|_| invalid("block height outside saved section range"))?;
        let Tag::List(sections) = self.root.tag.get("sections").unwrap() else {
            unreachable!()
        };
        // `new` normalizes sections to one compound per `Y` in
        // ascending order and `set_block_data` inserts in that order,
        // so the lookup is a binary search: a linear scan paid a
        // compound `get("Y")` for every section before the target on
        // every block read and write.
        Ok(sections
            .binary_search_by(|s| match s.get("Y") {
                Some(Tag::Byte(y)) => y.cmp(&section_y),
                _ => unreachable!(),
            })
            .ok())
    }

    /// `ChunkAccess.getBlockState`: a section the saved chunk does not
    /// carry, or one saved without `block_states` (vanilla omits it for an
    /// all-air section), reads as air, not as absent data. Returning
    /// `None` there made every read of an empty section an error for the
    /// caller; `None` is kept in the signature for callers that already
    /// handle it, but a block inside this chunk always has a state.
    pub fn block(&self, block: BlockPos) -> io::Result<Option<BlockState>> {
        let Some(index) = self.section_index(block)? else {
            return Ok(Some(air_state()));
        };
        let Tag::List(sections) = self.root.tag.get("sections").unwrap() else {
            unreachable!()
        };
        let Some(container) = sections[index].get("block_states") else {
            return Ok(Some(air_state()));
        };
        // No alias table: this read returns the one cell's tag as
        // stored (a duplicate slot holds the same tag as its first
        // slot), and nothing here compacts or saves the container,
        // so resolving aliases only hashed every palette tag for a
        // table dropped unread. `set_block_data` below keeps the
        // table, as its `to_nbt` merges duplicate slots through it.
        let palette = PalettedContainer::from_nbt_inner(container, 4096, 4, false)?;
        Ok(Some(BlockState::from_nbt(
            palette.get(block.section_index())?,
        )?))
    }

    /// Storage-only mutation. The caller must arrange simulation-derived updates
    /// before treating this as a gameplay block placement. As in
    /// `ChunkAccess.setBlockState`, writing into a section the saved chunk
    /// does not carry creates it (in ascending-`Y` order, as the writer
    /// emits sections), and a section saved without `block_states` starts
    /// from all air; erroring there made empty sections uneditable.
    pub fn set_block_data(&mut self, block: BlockPos, state: BlockState) -> io::Result<BlockState> {
        let index = match self.section_index(block)? {
            Some(index) => index,
            None => {
                // `section_index` already validated the height fits a
                // saved section `Y`.
                let section_y = (block.y >> 4) as i8;
                let Tag::List(sections) = self.root.tag.get_mut("sections").unwrap() else {
                    unreachable!()
                };
                // Ascending, unique `Y` (see `section_index`) and no
                // section at `section_y`, so the insertion point is
                // the first `Y` past it.
                let at = sections.partition_point(|s| {
                    matches!(s.get("Y"), Some(Tag::Byte(y)) if *y < section_y)
                });
                sections.insert(
                    at,
                    Tag::compound([("Y", Tag::Byte(section_y))]),
                );
                at
            }
        };
        let Tag::List(sections) = self.root.tag.get_mut("sections").unwrap() else {
            unreachable!()
        };
        if sections[index].get("block_states").is_none() {
            let Tag::Compound(section) = &mut sections[index] else {
                unreachable!()
            };
            section.insert(
                key("block_states"),
                PalettedContainer::uniform(air_state().to_nbt(), 4096, 4)?.to_nbt(),
            );
        }
        let container = sections[index].get_mut("block_states").unwrap();
        let mut palette = PalettedContainer::from_nbt(container, 4096, 4)?;
        let old = BlockState::from_nbt(palette.get(block.section_index())?)?;
        palette.set(block.section_index(), state.to_nbt())?;
        *container = palette.to_nbt();
        Ok(old)
    }
}

/// Resident section: 4,096 blocks stored as numeric palette entries. Uniform
/// sections have no word array; property strings live in the shared registry.
/// Palettes are almost always tiny, so a local id is a scan of that vector
/// (the resident container does the same) with the last lookup cached: a run
/// of one state costs a compare, and no section allocates a hash table.
fn id_in(
    palette: &[BlockStateId],
    counts: &[u16],
    last: &mut Option<(BlockStateId, u32)>,
    state: BlockStateId,
) -> Option<u32> {
    if let Some((seen, id)) = *last
        && seen == state
        && counts[id as usize] != 0
    {
        return Some(id);
    }
    // A dead slot is still on `free`; reviving it without removing it there
    // would let the next new state overwrite it. Only live slots count.
    let id = palette
        .iter()
        .zip(counts)
        .position(|(&v, &count)| count != 0 && v == state)? as u32;
    *last = Some((state, id));
    Some(id)
}
#[cold]
/// `CompoundTag.getIntOr(name, default)`: any numeric tag through
/// `NumericTag.intValue` — float/double tags truncate toward zero, as
/// the Java `(int)` cast in `FloatTag`/`DoubleTag` does (so -1.5 is
/// -1, not the -2 `Mth.floor` would give; the same reading
/// `block_entities::position_from_compound` documents), long tags keep
/// the low 32 bits — or the default for a missing or non-numeric tag.
/// Reading only the integer tags put a chunk whose `xPos`/`DataVersion`
/// a writer spelled as a float at 0, 0 / rejected it as version -1,
/// where vanilla loads it at the truncated position and version.
fn int_or(tag: &Tag, name: &str, default: i32) -> i32 {
    match tag.get(name) {
        Some(Tag::Byte(v)) => i32::from(*v),
        Some(Tag::Short(v)) => i32::from(*v),
        Some(Tag::Int(v)) => *v,
        Some(Tag::Long(v)) => *v as i32,
        // Rust float-to-int casts match Java's: truncation toward
        // zero, saturation out of range, and NaN as 0.
        Some(Tag::Float(v)) => f32::from_bits(*v) as i32,
        Some(Tag::Double(v)) => f64::from_bits(*v) as i32,
        _ => default,
    }
}
fn int_or_zero(tag: &Tag, name: &str) -> i32 {
    int_or(tag, name, 0)
}

/// `CompoundTag.getByteOr("Y", (byte) 0)` on a section read with
/// `getCompoundOrEmpty`: any numeric tag narrows as Java's
/// `NumericTag.byteValue` does (floats through `intValue` first,
/// which truncates toward zero, so a `Double` Y of -1.5 is section
/// -1, not the -2 flooring would give), and a missing or non-numeric
/// `Y` — or a section that is not a compound at all — is Y 0.
fn section_y(section: &Tag) -> i8 {
    match section.get("Y") {
        Some(Tag::Byte(v)) => *v,
        Some(Tag::Short(v)) => *v as i8,
        Some(Tag::Int(v)) => *v as i8,
        Some(Tag::Long(v)) => *v as i8,
        Some(Tag::Float(v)) => f32::from_bits(*v) as i32 as i8,
        Some(Tag::Double(v)) => f64::from_bits(*v) as i32 as i8,
        _ => 0,
    }
}
fn out_of_bounds() -> io::Error {
    invalid("section index out of bounds")
}
pub struct BlockSection<'r> {
    palette: Vec<BlockStateId>,
    last: Option<(BlockStateId, u32)>,
    counts: Vec<u16>,
    free: Vec<u32>,
    storage: Option<PackedStorage>,
    registry: &'r BlockRegistry,
    extra: Compound,
}
impl<'r> BlockSection<'r> {
    /// The section's heap bytes: its packed storage, and its palette, counts
    /// and free list (`horizon-ctl memory`; extra NBT not counted).
    pub fn heap_bytes(&self) -> [usize; 2] {
        [
            self.storage.as_ref().map_or(0, PackedStorage::heap_bytes),
            self.palette.capacity() * std::mem::size_of::<BlockStateId>()
                + self.counts.capacity() * std::mem::size_of::<u16>()
                + self.free.capacity() * std::mem::size_of::<u32>(),
        ]
    }
    /// Bits per block of its packed storage, 0 for a single-state section.
    pub fn storage_bits(&self) -> u8 {
        self.storage.as_ref().map_or(0, PackedStorage::bits)
    }
    pub fn registry(&self) -> &'r BlockRegistry {
        self.registry
    }
    pub fn uniform(state: BlockStateId, registry: &'r BlockRegistry) -> io::Result<Self> {
        if registry.state(state).is_none() {
            return Err(invalid("state ID outside registry"));
        }
        Ok(Self {
            palette: vec![state],
            last: Some((state, 0)),
            counts: vec![4096],
            free: Vec::new(),
            storage: None,
            registry,
            extra: Compound::new(),
        })
    }
    pub fn from_nbt(tag: &Tag, registry: &'r BlockRegistry) -> io::Result<Self> {
        // No alias table: the remap below merges duplicate saved
        // slots itself, and nothing here reads the table.
        let container = PalettedContainer::from_nbt_inner(tag, 4096, 4, false)?;
        // The registry's saved-entry owner resolves each palette entry:
        // legacy/Bedrock spellings and typed Bedrock values (a boolean
        // state saved as byte 1, which no string form here can decide)
        // resolve as vanilla's tolerant readers do, with an invalid or
        // unknown property keeping its default instead of failing the
        // whole section. The strict `BlockState::from_nbt` + `resolve`
        // duplicate this replaces rejected all of those. An entry with no
        // readable known block name is still an error, as before.
        let PalettedContainer {
            palette: saved_palette,
            storage: saved_storage,
            extra,
            ..
        } = container;
        let resolved = saved_palette
            .iter()
            .map(|tag| {
                registry
                    .saved_state_id(tag)
                    .ok_or_else(|| invalid("unknown block name"))
            })
            .collect::<io::Result<Vec<_>>>()?;
        // Bulk-build the resident section in one pass instead of 4,096
        // `set` calls (each a palette scan, a slot locate and, as the
        // palette crosses a power of two, a full re-pack). The result is
        // the one those calls produced: the palette holds the distinct
        // resolved states in first-use (cell-index) order, counts are
        // their frequencies, no slot is dead or free (a state's first
        // cell is never overwritten), the bit width is the one for the
        // distinct count (no storage for one state), and `last` is the
        // final cell's state, as the final `set` left it. When every
        // used saved slot already is its resident id and the saved
        // width is that width, the saved words are the resident words
        // and are kept as they are.
        let mut palette: Vec<BlockStateId> = Vec::new();
        let mut counts: Vec<u16> = Vec::new();
        let mut ids = [0u32; 4096];
        let mut identity = true;
        if let Some(storage) = &saved_storage {
            storage.unpack_into(&mut ids);
            let mut remap = vec![u32::MAX; resolved.len()];
            for id in &mut ids {
                let saved = *id;
                let slot = &mut remap[saved as usize];
                if *slot == u32::MAX {
                    let state = resolved[saved as usize];
                    *slot = match palette.iter().position(|&s| s == state) {
                        Some(at) => at as u32,
                        None => {
                            palette.push(state);
                            counts.push(0);
                            (palette.len() - 1) as u32
                        }
                    };
                    identity &= *slot == saved;
                }
                *id = *slot;
                counts[*id as usize] += 1;
            }
        } else {
            palette.push(resolved[0]);
            counts.push(4096);
        }
        let last_id = ids[4095];
        let storage = if identity
            && saved_storage
                .as_ref()
                .is_some_and(|s| s.bits() == bits_for_palette(palette.len(), 4))
        {
            saved_storage
        } else {
            packed(&ids, palette.len(), 4)?
        };
        Ok(Self {
            last: Some((palette[last_id as usize], last_id)),
            palette,
            counts,
            free: Vec::new(),
            storage,
            registry,
            extra,
        })
    }
    /// Test current distinct states without unpacking all 4,096 cells. The
    /// predicate should be pure; unused palette slots are intentionally skipped.
    pub fn any_state(&self, mut predicate: impl FnMut(BlockStateId) -> bool) -> bool {
        self.palette
            .iter()
            .zip(&self.counts)
            .any(|(&state, &count)| count != 0 && predicate(state))
    }
    pub fn bits(&self) -> u8 {
        self.storage_bits()
    }
    #[inline]
    pub fn get(&self, index: usize) -> io::Result<BlockStateId> {
        if index >= 4096 {
            return Err(out_of_bounds());
        }
        Ok(self.state(index))
    }
    /// Every state in index order, as [`state`](Self::state) reads them one by
    /// one, unpacked word by word.
    pub(crate) fn fill_states(&self, out: &mut [u32; 4096]) {
        match &self.storage {
            None => out.fill(self.palette[0].0),
            Some(storage) => {
                storage.unpack_into(out);
                // Terrain sections are runs of one state, so cache the
                // last palette id resolved: a repeated id is one compare
                // instead of a palette load per cell. Ids are palette
                // slots (at most 4,096), so `u32::MAX` is no cell's id
                // and the first cell always resolves through the palette.
                let mut last_id = u32::MAX;
                let mut last_state = 0;
                for v in out.iter_mut() {
                    if *v != last_id {
                        last_id = *v;
                        last_state = self.palette[*v as usize].0;
                    }
                    *v = last_state;
                }
            }
        }
    }
    /// The state at `index`, which must be below 4096 (a `local_index`).
    #[inline]
    pub(crate) fn state(&self, index: usize) -> BlockStateId {
        debug_assert!(index < 4096);
        let id = self.storage.as_ref().map_or(0, |s| s.read(index));
        self.palette[id as usize]
    }
    /// The state of every block, when the section stores only one (no
    /// word array).
    #[inline]
    pub(crate) fn uniform_state(&self) -> Option<BlockStateId> {
        self.storage.is_none().then(|| self.palette[0])
    }
    pub fn set(&mut self, index: usize, state: BlockStateId) -> io::Result<BlockStateId> {
        Ok(self.set_with_id(index, state)?.0)
    }
    /// `set`, also returning the palette id `state` holds afterwards
    /// (0 once the section is uniform), so `fill_run` need not scan the
    /// palette again for the id its first write just resolved.
    fn set_with_id(
        &mut self,
        index: usize,
        state: BlockStateId,
    ) -> io::Result<(BlockStateId, u32)> {
        if index >= 4096 {
            return Err(invalid("section index out of bounds"));
        }
        if state.0 as usize >= self.registry.len() {
            return Err(invalid("state ID outside registry"));
        }
        // A uniform section has one palette slot, all 4,096 blocks and no free
        // slots, so a write either matches it or grows it to two states.
        let Some(storage) = self.storage.as_ref() else {
            debug_assert!(self.palette.len() == 1 && self.counts == [4096] && self.free.is_empty());
            let old = self.palette[0];
            if old == state {
                return Ok((old, 0));
            }
            let bits = bits_for_palette(2, 4);
            let mut storage = PackedStorage::new(bits, 4096).map_err(|e| invalid(e.to_string()))?;
            storage.write(index, 1);
            self.storage = Some(storage);
            self.palette.push(state);
            self.counts[0] = 4095;
            self.counts.push(1);
            self.last = Some((state, 1));
            return Ok((old, 1));
        };
        // The slot at `index` is the old state's id, so no palette lookup is
        // needed for it; only the new state has to be resolved. Reading and
        // writing that slot share one position computation; growing the palette
        // re-packs the storage, which looks the position up again.
        let mut slot = storage.slot_of(index);
        let old_id = storage.read_at(slot);
        let old = self.palette[old_id as usize];
        if old == state {
            self.last = Some((state, old_id));
            return Ok((old, old_id));
        }
        let id = match id_in(&self.palette, &self.counts, &mut self.last, state) {
            Some(id) => id,
            None if self.counts[old_id as usize] == 1 => {
                // Replacing the last occurrence can reuse its slot without repacking.
                self.palette[old_id as usize] = state;
                self.last = Some((state, old_id));
                return Ok((old, old_id));
            }
            None => {
                if let Some(id) = self.free.pop() {
                    self.palette[id as usize] = state;
                    self.last = Some((state, id));
                    id
                } else {
                    let id = self.palette.len() as u32;
                    let next_bits = bits_for_palette(self.palette.len() + 1, 4);
                    if next_bits != self.bits() {
                        // Word-wise unpack, as in `compact`: copying
                        // cell by cell paid a word/shift locate on
                        // both the `read` and the `write` of all
                        // 4,096 entries. The distinct count is the
                        // palette this growth reaches, so `packed`
                        // writes exactly `next_bits`.
                        let mut indices = [0u32; 4096];
                        self.storage.as_ref().unwrap().unpack_into(&mut indices);
                        let storage = packed(&indices, self.palette.len() + 1, 4)?
                            .expect("a growing palette packs with storage");
                        debug_assert_eq!(storage.bits(), next_bits);
                        slot = storage.slot_of(index);
                        self.storage = Some(storage);
                    }
                    self.palette.push(state);
                    self.counts.push(0);
                    self.last = Some((state, id));
                    id
                }
            }
        };
        self.storage.as_mut().unwrap().write_at(slot, id);
        // Both counts are read once and written back once: the two checks below
        // use the values this call produced.
        let old_count = self.counts[old_id as usize] - 1;
        self.counts[old_id as usize] = old_count;
        let new_count = self.counts[id as usize] + 1;
        self.counts[id as usize] = new_count;
        if old_count == 0 {
            self.free.push(old_id);
            if self.last == Some((old, old_id)) {
                self.last = None;
            }
        }
        if new_count == 4096 {
            self.palette = vec![state];
            self.last = Some((state, 0));
            self.counts = vec![4096];
            self.free.clear();
            self.storage = None;
        }
        Ok((old, if new_count == 4096 { 0 } else { id }))
    }
    /// Whether `state` is air for the caller's non-air count: the exact
    /// `air` it passes, or any air-family block (Horizon's cave/void air,
    /// which Bedrock harmonizes to air and the caller's single-block path
    /// already treats as air through `is_air`).
    fn is_air_state(registry: &BlockRegistry, state: BlockStateId, air: BlockStateId) -> bool {
        state == air
            || registry.state(state).is_some_and(|s| {
                matches!(
                    s.name.as_str(),
                    "minecraft:air"
                        | "minecraft:cave_air"
                        | "minecraft:void_air"
                        | "air"
                        | "cave_air"
                        | "void_air"
                )
            })
    }
    /// Write `len` consecutive values at (`x`, `y_start..y_start+len`, `z`) with
    /// `state`, all inside this section. Resolves the palette id once, then writes
    /// the rest directly; returns how many blocks changed from air to
    /// `state` (none when `state` is itself air) so the caller can update
    /// its non-air count by that delta. Air is the whole family, not only
    /// the exact `air` passed in: a solid run over cave air (the aquifer's
    /// underground air) counted only exact air, so the caller's non-air
    /// count stayed zero and Bedrock extraction skipped the section as
    /// all-air, dropping the run. The final palette and counts match
    /// `len` calls to `set` in the same top-down order.
    pub fn fill_run(
        &mut self,
        x: i32,
        y_start: i32,
        z: i32,
        len: i32,
        state: BlockStateId,
        air: BlockStateId,
    ) -> io::Result<u16> {
        // `y_start + len` would overflow (panic in debug, wrap past the
        // check in release) for a caller passing a huge `y_start`/`len`;
        // compare against the section height instead, before any write.
        if !(0..16).contains(&x)
            || !(0..16).contains(&z)
            || len <= 0
            || len > 16
            || y_start < 0
            || y_start > 16 - len
        {
            return Err(invalid("section fill outside its bounds"));
        }
        let index = |y: i32| ((y as usize) << 8) | ((z as usize) << 4) | x as usize;
        let top = y_start + len - 1;
        let mut added = 0u16;
        // The first write takes the general path: it may add the state to the
        // palette, allocate storage, or find the section already uniform.
        let state_is_air = Self::is_air_state(self.registry, state, air);
        let (old, id) = self.set_with_id(index(top), state)?;
        // The delta is air -> state: filling with air adds no non-air
        // block, even at the top cell (the paths below already skip
        // air-over-air; counting the top one inflated the caller's
        // non-air count by one for an air run starting on air).
        if !state_is_air && Self::is_air_state(self.registry, old, air) {
            added += 1;
        }
        // Ids are unique among live palette slots, so a cell already holds
        // `state` exactly when it holds `id`, the id the first write
        // resolved. Air-ness is checked only for a slot a cell below
        // actually held (cached for the repeated slot a run usually
        // crosses): resolving every palette slot up front allocated a
        // `Vec<bool>` and a registry name lookup per slot on every run,
        // including one-block and uniform runs that read no slot below.
        let head = index(top);
        // A run in one column moves 256 entries per Y. While a word holds a
        // whole number of those steps (every width generation produces: 1, 2, 4,
        // 8, 16 and 32 bits per entry) the bit shift stays put, so the run walks
        // its words directly. Other widths step the shift as well and go one
        // `set` per block: the palette edits and non-air counts are the same,
        // and the run's state is already in the palette by now.
        const STRIDE: usize = 1 << 8;
        let fixed = match self.storage.as_ref() {
            // No word array: every block already is what the first write wrote.
            None => return Ok(added),
            Some(storage) => storage.fixed_shift(STRIDE),
        };
        if !fixed {
            // Only an air cell overwritten by a non-air state counts, here
            // as at the top block above.
            let mut air_cache: Option<(BlockStateId, bool)> = None;
            for y in (y_start..top).rev() {
                let old = self.set(index(y), state)?;
                if !state_is_air {
                    let old_is_air = match air_cache {
                        Some((seen, is_air)) if seen == old => is_air,
                        _ => {
                            let is_air = Self::is_air_state(self.registry, old, air);
                            air_cache = Some((old, is_air));
                            is_air
                        }
                    };
                    if old_is_air {
                        added += 1;
                    }
                }
            }
            return Ok(added);
        }
        let counts = &mut self.counts;
        let free = &mut self.free;
        let last = &mut self.last;
        let palette = &self.palette;
        let registry = self.registry;
        // `counts[id]` is read nowhere in the loop, so its shares are added up.
        let mut gained = 0u16;
        let mut run = self
            .storage
            .as_mut()
            .expect("the section is not uniform")
            .word_run(head, STRIDE, id);
        // Counted down rather than iterated over the Y range: the range's own
        // bookkeeping was a sixth of the loop's instructions.
        let mut air_cache: Option<(u32, bool)> = None;
        let mut left = top - y_start;
        while left > 0 {
            left -= 1;
            let old_id = run.write_back();
            if old_id == id {
                continue;
            }
            gained += 1;
            let old_count = counts[old_id as usize] - 1;
            counts[old_id as usize] = old_count;
            if !state_is_air {
                let old_is_air = match air_cache {
                    Some((seen, is_air)) if seen == old_id => is_air,
                    _ => {
                        let is_air =
                            Self::is_air_state(registry, palette[old_id as usize], air);
                        air_cache = Some((old_id, is_air));
                        is_air
                    }
                };
                if old_is_air {
                    added += 1;
                }
            }
            if old_count == 0 {
                free.push(old_id);
                if *last == Some((palette[old_id as usize], old_id)) {
                    *last = None;
                }
            }
        }
        counts[id as usize] += gained;
        if self.counts[id as usize] == 4096 {
            self.palette = vec![state];
            self.last = Some((state, 0));
            self.counts = vec![4096];
            self.free.clear();
            self.storage = None;
        }
        Ok(added)
    }
    pub fn compact(&mut self) -> io::Result<()> {
        let Some(storage) = &self.storage else {
            return Ok(());
        };
        let mut indices = [0u32; 4096];
        storage.unpack_into(&mut indices);
        let order = first_use_remap(&mut indices, self.palette.len());
        let new_palette: Vec<BlockStateId> = order
            .iter()
            .map(|&old| self.palette[old as usize])
            .collect();
        // `counts` already holds each slot's cell frequency (every
        // constructor and write path maintains it), and `order` is
        // exactly the slots some cell references, so the compacted
        // counts are those frequencies in `order` — recounting all
        // 4,096 remapped ids only re-derived them.
        let new_counts: Vec<u16> = order.iter().map(|&old| self.counts[old as usize]).collect();
        self.storage = packed(&indices, order.len(), 4)?;
        self.last = new_palette.first().map(|&state| (state, 0));
        self.palette = new_palette;
        self.counts = new_counts;
        self.free.clear();
        Ok(())
    }
    /// `PalettedContainer.pack`, as in [`PalettedContainer::to_nbt`]: the
    /// cells re-encoded into a fresh first-use palette, so a state an edit
    /// replaced (a dead slot still on the free list) is not written and the
    /// bit count is the one for the states that remain. Writing the resident
    /// palette as it stands would save dead states and pack wider than
    /// vanilla writes for the same cells.
    pub fn to_nbt(&self) -> io::Result<Tag> {
        let mut map = self.extra.clone();
        // Stack ids, as in `compact`: `unpack` heap-allocated 16 KiB per
        // saved section on every save.
        let mut ids = [0u32; 4096];
        let mut ids_len = 0;
        let order = match &self.storage {
            None => vec![0],
            Some(storage) => {
                storage.unpack_into(&mut ids);
                ids_len = ids.len();
                first_use_remap(&mut ids, self.palette.len())
            }
        };
        let palette = order
            .iter()
            .map(|&old| {
                self.registry
                    .state(self.palette[old as usize])
                    .map(BlockState::to_nbt)
                    .ok_or_else(|| invalid("state ID outside registry"))
            })
            .collect::<io::Result<Vec<_>>>()?;
        map.insert(key("palette"), Tag::List(palette));
        if let Some(storage) = packed(&ids[..ids_len], order.len(), 4)? {
            map.insert(
                key("data"),
                Tag::LongArray(storage.words().iter().map(|&w| w as i64).collect()),
            );
        }
        Ok(Tag::Compound(map))
    }
}

#[cfg(test)]
mod pack_tests {
    use super::*;

    /// Dead slots (2 and 4 here) drop out, the rest keep first-use order,
    /// and one remaining state packs to no storage at all.
    #[test]
    fn first_use_remap_drops_dead_slots() {
        let mut ids = [3, 0, 3, 1, 0, 3];
        assert_eq!(first_use_remap(&mut ids, 5), vec![3, 0, 1]);
        assert_eq!(ids, [0, 1, 0, 2, 1, 0]);
        assert!(packed(&[0, 0, 0], 1, 4).unwrap().is_none());
        let storage = packed(&ids, 3, 4).unwrap().unwrap();
        assert_eq!(storage.bits(), 4);
        assert_eq!(storage.unpack(), ids);
    }

    /// Word-wise `packed` is the storage the per-entry `write` loop
    /// built, at every width a palette can pack at: the same words
    /// (tail padding zero, values masked to the width), not merely
    /// the same unpacked ids. A width past `PackedStorage`'s range
    /// still errors through its constructor instead of overflowing
    /// the word arithmetic.
    #[test]
    fn packed_builds_each_word_as_the_write_loop_did() {
        // 130 ids: a tail word at every width, values past the
        // narrower widths' masks.
        let ids: Vec<u32> = (0..130).map(|i| (i * 37 + 11) as u32).collect();
        for bits in 1..=32u8 {
            let storage = packed(&ids, 2, bits).unwrap().unwrap();
            let mut want = PackedStorage::new(bits, ids.len()).unwrap();
            for (index, &id) in ids.iter().enumerate() {
                want.write(index, id);
            }
            assert_eq!(storage.bits(), bits);
            assert_eq!(storage.words(), want.words(), "{bits} bits");
            assert_eq!(storage.unpack(), want.unpack(), "{bits} bits");
        }
        assert!(packed(&ids, 2, 33).is_err());
        assert!(packed(&ids, 2, u8::MAX).is_err());
    }

    /// A biome-sized saved container packs with no bit floor: two
    /// entries at 1 bit in one long, three at 2 bits, and the saved
    /// form loads back. `uniform` rejecting `min_bits` 0 made
    /// `from_nbt` refuse every such palette.
    #[test]
    fn biome_container_packs_without_a_bit_floor() {
        let saved = Tag::compound([
            ("palette", Tag::List(vec![Tag::Int(7), Tag::Int(9)])),
            ("data", Tag::LongArray(vec![0b1010])),
        ]);
        let mut biomes = PalettedContainer::from_nbt(&saved, 64, 0).unwrap();
        assert_eq!(biomes.bits(), 1);
        assert_eq!(biomes.get(1).unwrap(), &Tag::Int(9));
        assert_eq!(biomes.get(2).unwrap(), &Tag::Int(7));
        assert_eq!(biomes.to_nbt(), saved);
        biomes.set(2, Tag::Int(11)).unwrap();
        assert_eq!(biomes.bits(), 2);
        let Tag::Compound(map) = biomes.to_nbt() else {
            unreachable!()
        };
        let Some(Tag::LongArray(words)) = map.get(&key("data")) else {
            panic!("no data")
        };
        assert_eq!(words.len(), 2);
        let loaded = PalettedContainer::from_nbt(&biomes.to_nbt(), 64, 0).unwrap();
        for index in 0..64 {
            assert_eq!(loaded.get(index).unwrap(), biomes.get(index).unwrap());
        }
        // Back to one state: no data, as at any other floor.
        for index in 0..64 {
            biomes.set(index, Tag::Int(7)).unwrap();
        }
        assert!(biomes.to_nbt().get("data").is_none());
    }

    /// Fields beside `palette`/`data` survive a load/save round trip
    /// (they are the container's `extra`), for a packed container and
    /// a uniform one alike, while `palette`/`data` are regenerated
    /// from the cells rather than carried in `extra`. Loading keeps
    /// those fields without first cloning the palette and packed
    /// words it then discards.
    #[test]
    fn from_nbt_keeps_extra_fields_beside_palette_and_data() {
        let packed = PalettedContainer::from_nbt(
            &Tag::compound([
                ("palette", Tag::List(vec![Tag::Int(7), Tag::Int(9)])),
                ("data", Tag::LongArray(vec![0b1010])),
                ("custom", Tag::Int(42)),
            ]),
            64,
            0,
        )
        .unwrap();
        let saved = packed.to_nbt();
        assert_eq!(saved.get("custom"), Some(&Tag::Int(42)));
        assert_eq!(
            saved.get("palette"),
            Some(&Tag::List(vec![Tag::Int(7), Tag::Int(9)]))
        );
        assert_eq!(saved.get("data"), Some(&Tag::LongArray(vec![0b1010])));
        let loaded = PalettedContainer::from_nbt(&saved, 64, 0).unwrap();
        for index in 0..64 {
            assert_eq!(loaded.get(index).unwrap(), packed.get(index).unwrap());
        }

        let uniform = PalettedContainer::from_nbt(
            &Tag::compound([
                ("palette", Tag::List(vec![Tag::Int(7)])),
                ("custom", Tag::Int(42)),
            ]),
            64,
            0,
        )
        .unwrap();
        let saved = uniform.to_nbt();
        assert_eq!(saved.get("custom"), Some(&Tag::Int(42)));
        assert_eq!(saved.get("palette"), Some(&Tag::List(vec![Tag::Int(7)])));
        assert!(saved.get("data").is_none());
    }

    /// Writing the value a cell already holds returns it without
    /// cloning the stored tag, scanning the palette, or moving a
    /// loaded duplicate slot to its first slot; the saved form is
    /// the one the duplicate-aliasing pack already wrote. `End` and
    /// an out-of-bounds index still error and write nothing, and a
    /// genuinely new value still grows the palette as before.
    #[test]
    fn set_same_value_is_a_no_op() {
        let stone = Tag::compound([("id", Tag::String("minecraft:stone".into()))]);
        let mut uniform = PalettedContainer::uniform(stone.clone(), 4096, 4).unwrap();
        assert_eq!(uniform.set(7, stone.clone()).unwrap(), stone);
        assert_eq!(uniform.palette_len(), 1);
        assert_eq!(uniform.bits(), 0);
        assert!(uniform.set(7, Tag::End).is_err());
        assert!(uniform.set(4096, stone.clone()).is_err());
        assert_eq!(uniform.get(7).unwrap(), &stone);

        // Palette slots 0 and 2 both hold 7; cell 0 uses the duplicate.
        let mut words = PackedStorage::new(2, 64).unwrap();
        words.write(0, 2);
        words.write(1, 1);
        let saved = Tag::compound([
            (
                "palette",
                Tag::List(vec![Tag::Int(7), Tag::Int(9), Tag::Int(7)]),
            ),
            (
                "data",
                Tag::LongArray(words.words().iter().map(|&w| w as i64).collect()),
            ),
        ]);
        let mut container = PalettedContainer::from_nbt(&saved, 64, 0).unwrap();
        assert_eq!(container.set(0, Tag::Int(7)).unwrap(), Tag::Int(7));
        assert_eq!(container.palette_len(), 3);
        assert_eq!(container.bits(), 2);
        assert_eq!(
            container.to_nbt().get("palette"),
            Some(&Tag::List(vec![Tag::Int(7), Tag::Int(9)]))
        );
        assert!(container.set(0, Tag::End).is_err());
        assert_eq!(container.get(0).unwrap(), &Tag::Int(7));
        // A new value still appends and reads back through the save.
        assert_eq!(container.set(1, Tag::Int(11)).unwrap(), Tag::Int(9));
        assert_eq!(container.palette_len(), 4);
        let loaded = PalettedContainer::from_nbt(&container.to_nbt(), 64, 0).unwrap();
        for index in 0..64 {
            assert_eq!(loaded.get(index).unwrap(), container.get(index).unwrap());
        }
    }

    /// The saved form of a single value carries no `data`: a
    /// non-empty (or non-long-array) `data` beside a one-entry
    /// palette is corrupt saved data, as the resident owner's
    /// `from_packed` already names it, not words to silently drop
    /// while the section loads as uniform. No data, and an empty
    /// array as no data, still load the single value at either
    /// bit floor.
    #[test]
    fn single_palette_rejects_saved_data() {
        let saved = |data: Option<Tag>| {
            let mut fields = vec![("palette", Tag::List(vec![Tag::Int(7)]))];
            if let Some(data) = data {
                fields.push(("data", data));
            }
            Tag::compound(fields)
        };
        for (entries, min_bits) in [(4096, 4), (64, 0)] {
            for data in [None, Some(Tag::LongArray(Vec::new()))] {
                let container =
                    PalettedContainer::from_nbt(&saved(data), entries, min_bits).unwrap();
                assert_eq!(container.bits(), 0);
                assert_eq!(container.get(entries - 1).unwrap(), &Tag::Int(7));
                assert!(container.to_nbt().get("data").is_none());
            }
            assert!(
                PalettedContainer::from_nbt(
                    &saved(Some(Tag::LongArray(vec![0]))),
                    entries,
                    min_bits,
                )
                .is_err()
            );
            assert!(
                PalettedContainer::from_nbt(&saved(Some(Tag::Int(0))), entries, min_bits)
                    .is_err()
            );
        }
    }

    /// A run whose `y_start + len` would overflow `i32` is out of bounds,
    /// not a panic (debug) or a wrapped index into the section (release),
    /// and the rejected run writes nothing.
    #[test]
    fn fill_run_rejects_overflowing_run() {
        let registry = BlockRegistry::from_nbt(&Tag::compound([
            ("DataVersion", Tag::Int(DATA_VERSION)),
            (
                "states",
                Tag::List(vec![
                    Tag::String("minecraft:air".into()),
                    Tag::String("minecraft:stone".into()),
                    Tag::String("minecraft:cave_air".into()),
                ]),
            ),
            (
                "defaults",
                Tag::compound([
                    ("minecraft:air", Tag::Int(0)),
                    ("minecraft:stone", Tag::Int(1)),
                    ("minecraft:cave_air", Tag::Int(2)),
                ]),
            ),
        ]))
        .unwrap();
        let (air, stone) = (BlockStateId(0), BlockStateId(1));
        let mut section = BlockSection::uniform(air, &registry).unwrap();
        for (y_start, len) in [(i32::MAX, 1), (0, i32::MAX), (15, 2), (-1, 1)] {
            assert!(
                section.fill_run(0, y_start, 0, len, stone, air).is_err(),
                "y_start {y_start} len {len}"
            );
        }
        assert_eq!(section.get(0).unwrap(), air);
        assert_eq!(section.fill_run(0, 0, 0, 16, stone, air).unwrap(), 16);
        // An air run is a zero non-air delta, starting on stone or on air.
        assert_eq!(section.fill_run(0, 0, 0, 16, air, air).unwrap(), 0);
        assert_eq!(section.fill_run(0, 0, 0, 16, air, air).unwrap(), 0);
        assert_eq!(section.get(0).unwrap(), air);
        // Cave air is air for the caller's non-air count, so a solid run
        // over it reports every cell; counting only exact `air` left the
        // section looking all-air and its extraction skipped the run.
        let cave_air = BlockStateId(2);
        let mut cave = BlockSection::uniform(cave_air, &registry).unwrap();
        assert_eq!(cave.fill_run(1, 0, 1, 16, stone, air).unwrap(), 16);
        assert_eq!(cave.fill_run(1, 0, 1, 16, cave_air, air).unwrap(), 0);
        assert_eq!(cave.fill_run(1, 0, 1, 16, stone, air).unwrap(), 16);
    }

    /// A run over a mixed air/cave-air/solid column counts exactly the
    /// air-family cells it replaced, on the fixed-shift path and for a
    /// one-block run: air-ness is resolved per slot the run actually
    /// crosses, not for the whole palette up front.
    #[test]
    fn fill_run_counts_air_family_cells_in_a_mixed_column() {
        let registry = BlockRegistry::from_nbt(&Tag::compound([
            ("DataVersion", Tag::Int(DATA_VERSION)),
            (
                "states",
                Tag::List(vec![
                    Tag::String("minecraft:air".into()),
                    Tag::String("minecraft:stone".into()),
                    Tag::String("minecraft:cave_air".into()),
                    Tag::String("minecraft:dirt".into()),
                ]),
            ),
            (
                "defaults",
                Tag::compound([
                    ("minecraft:air", Tag::Int(0)),
                    ("minecraft:stone", Tag::Int(1)),
                    ("minecraft:cave_air", Tag::Int(2)),
                    ("minecraft:dirt", Tag::Int(3)),
                ]),
            ),
        ]))
        .unwrap();
        let (air, stone, cave_air, dirt) = (
            BlockStateId(0),
            BlockStateId(1),
            BlockStateId(2),
            BlockStateId(3),
        );
        let column = [
            stone, air, cave_air, stone, cave_air, air, dirt, cave_air, stone, air, cave_air,
            dirt, air, cave_air, stone, air,
        ];
        let mut section = BlockSection::uniform(air, &registry).unwrap();
        for (y, &state) in column.iter().enumerate() {
            section.set((y << 8) | (2 << 4) | 1, state).unwrap();
        }
        // Ten of the sixteen cells are air or cave air.
        assert_eq!(section.fill_run(1, 0, 2, 16, stone, air).unwrap(), 10);
        for y in 0..16 {
            assert_eq!(section.get((y << 8) | (2 << 4) | 1).unwrap(), stone);
        }
        assert_eq!(section.get(0).unwrap(), air);
        // An air-family run adds nothing; a solid run over it adds all.
        assert_eq!(section.fill_run(1, 0, 2, 16, cave_air, air).unwrap(), 0);
        assert_eq!(section.fill_run(1, 0, 2, 16, dirt, air).unwrap(), 16);
        // One-block runs take the same count.
        assert_eq!(section.fill_run(1, 0, 2, 1, stone, air).unwrap(), 0);
        assert_eq!(section.fill_run(1, 0, 2, 1, air, air).unwrap(), 0);
        assert_eq!(section.fill_run(1, 0, 2, 1, stone, air).unwrap(), 1);
        assert_eq!(section.get((2 << 4) | 1).unwrap(), stone);
        assert_eq!(section.get((1 << 8) | (2 << 4) | 1).unwrap(), dirt);
    }

    /// Legacy `{Name, Properties}` and Bedrock `{name, states, version}`
    /// palette entries load through the same saved-entry owner the
    /// registry resolves them with: a boolean state saved as Bedrock
    /// byte 1 is the open door, and an invalid property value keeps its
    /// default while its valid sibling applies. Reading only Horizon's
    /// `{id, properties}` spelling rejected the whole section.
    #[test]
    fn legacy_and_bedrock_palette_entries_load() {
        let door = |open: &str| {
            Tag::compound([
                ("id", Tag::String("test:door".into())),
                (
                    "properties",
                    Tag::compound([
                        ("facing", Tag::String("north".into())),
                        ("open", Tag::String(open.into())),
                    ]),
                ),
            ])
        };
        let registry = BlockRegistry::from_nbt(&Tag::compound([
            ("DataVersion", Tag::Int(DATA_VERSION)),
            (
                "states",
                Tag::List(vec![
                    Tag::String("minecraft:air".into()),
                    door("false"),
                    door("true"),
                ]),
            ),
            (
                "defaults",
                Tag::compound([
                    ("minecraft:air", Tag::Int(0)),
                    ("test:door", Tag::Int(1)),
                ]),
            ),
        ]))
        .unwrap();
        let legacy = Tag::compound([
            ("Name", Tag::String("test:door".into())),
            (
                "Properties",
                Tag::compound([("open", Tag::String("true".into()))]),
            ),
        ]);
        let bedrock = Tag::compound([
            ("name", Tag::String("test:door".into())),
            ("states", Tag::compound([("open", Tag::Byte(1))])),
            ("version", Tag::Int(18_060_001)),
        ]);
        // The string form keeps the typed value's decimal spelling; only
        // the registry owner can tell it is the boolean `true`.
        assert_eq!(BlockState::from_nbt(&legacy).unwrap().name, "test:door");
        assert_eq!(
            BlockState::from_nbt(&bedrock)
                .unwrap()
                .properties
                .get("open")
                .map(String::as_str),
            Some("1")
        );
        let mut words = PackedStorage::new(4, 4096).unwrap();
        words.set(1, 1).unwrap();
        words.set(2, 2).unwrap();
        words.set(3, 3).unwrap();
        let section = BlockSection::from_nbt(
            &Tag::compound([
                (
                    "palette",
                    Tag::List(vec![
                        legacy,
                        bedrock,
                        Tag::compound([
                            ("id", Tag::String("test:door".into())),
                            (
                                "properties",
                                Tag::compound([
                                    ("facing", Tag::String("east".into())),
                                    ("open", Tag::String("true".into())),
                                ]),
                            ),
                        ]),
                        Tag::String("minecraft:air".into()),
                    ]),
                ),
                (
                    "data",
                    Tag::LongArray(words.words().iter().map(|&w| w as i64).collect()),
                ),
            ]),
            &registry,
        )
        .unwrap();
        // Legacy, Bedrock-typed and invalid-sibling entries are all the
        // open door (state 2); the rest of the section is that door too.
        for index in [0, 1, 2, 4095] {
            assert_eq!(section.get(index).unwrap(), BlockStateId(2), "{index}");
        }
        assert_eq!(section.get(3).unwrap(), BlockStateId(0));
        // An entry with no known block name still fails the section.
        assert!(
            BlockSection::from_nbt(
                &Tag::compound([(
                    "palette",
                    Tag::List(vec![Tag::String("test:nope".into())]),
                )]),
                &registry,
            )
            .is_err()
        );
    }

    /// A saved chunk omits all-air sections, and a carried section may
    /// omit `block_states`: both read as air, and writing into either
    /// creates what is missing instead of erroring, keeping sections in
    /// ascending-`Y` order and every other cell air.
    #[test]
    fn absent_sections_read_and_write_as_air() {
        let state = |name: &str| BlockState {
            name: name.to_owned(),
            properties: BlockProperties::new(),
        };
        let mut chunk = ChunkData::new(NamedTag {
            name: key(""),
            tag: Tag::compound([
                ("DataVersion", Tag::Int(DATA_VERSION)),
                ("xPos", Tag::Int(0)),
                ("zPos", Tag::Int(0)),
                (
                    "sections",
                    Tag::List(vec![Tag::compound([("Y", Tag::Byte(0))])]),
                ),
            ]),
        })
        .unwrap();
        // Section Y=0 carried without block_states; Y=1 not carried.
        assert_eq!(
            chunk.block(BlockPos::new(0, 0, 0)).unwrap(),
            Some(state("minecraft:air"))
        );
        assert_eq!(
            chunk.block(BlockPos::new(0, 16, 0)).unwrap(),
            Some(state("minecraft:air"))
        );
        // Writing creates Y=1 after Y=0 and fills Y=0 from air.
        let old = chunk
            .set_block_data(BlockPos::new(1, 17, 2), state("minecraft:stone"))
            .unwrap();
        assert_eq!(old, state("minecraft:air"));
        let old = chunk
            .set_block_data(BlockPos::new(2, 3, 4), state("minecraft:dirt"))
            .unwrap();
        assert_eq!(old, state("minecraft:air"));
        assert_eq!(
            chunk.block(BlockPos::new(1, 17, 2)).unwrap(),
            Some(state("minecraft:stone"))
        );
        assert_eq!(
            chunk.block(BlockPos::new(2, 3, 4)).unwrap(),
            Some(state("minecraft:dirt"))
        );
        assert_eq!(
            chunk.block(BlockPos::new(0, 16, 0)).unwrap(),
            Some(state("minecraft:air"))
        );
        assert_eq!(
            chunk.block(BlockPos::new(0, 0, 0)).unwrap(),
            Some(state("minecraft:air"))
        );
        let root = chunk.into_nbt();
        let Some(Tag::List(sections)) = root.tag.get("sections") else {
            unreachable!()
        };
        let ys: Vec<_> = sections.iter().map(|s| s.get("Y").cloned()).collect();
        assert_eq!(ys, vec![Some(Tag::Byte(0)), Some(Tag::Byte(1))]);
        // A block outside the chunk is still an error, not air.
        let chunk = ChunkData::new(root).unwrap();
        assert!(chunk.block(BlockPos::new(16, 0, 0)).is_err());
    }

    /// A `ChunkData::block` read skips duplicate-slot alias
    /// resolution (it returns the one cell's tag as stored, and a
    /// duplicate slot holds the same tag as its first slot), but
    /// validation is not weakened with it: a cell naming a slot
    /// outside the palette and a single-entry palette carrying
    /// `data` still error. `set_block_data` keeps the alias table,
    /// so its save still merges the duplicate slot away.
    #[test]
    fn chunk_block_reads_duplicate_slots_without_alias_table() {
        let entry = |name: &str| Tag::compound([("id", Tag::String(name.into()))]);
        let state = |name: &str| BlockState {
            name: name.to_owned(),
            properties: BlockProperties::new(),
        };
        let chunk_with = |palette: Vec<Tag>, slots: &[(usize, u32)]| {
            let mut words = PackedStorage::new(4, 4096).unwrap();
            for &(index, slot) in slots {
                words.write(index, slot);
            }
            ChunkData::new(NamedTag {
                name: key(""),
                tag: Tag::compound([
                    ("DataVersion", Tag::Int(DATA_VERSION)),
                    (
                        "sections",
                        Tag::List(vec![Tag::compound([
                            ("Y", Tag::Byte(0)),
                            (
                                "block_states",
                                Tag::compound([
                                    ("palette", Tag::List(palette)),
                                    (
                                        "data",
                                        Tag::LongArray(
                                            words.words().iter().map(|&w| w as i64).collect(),
                                        ),
                                    ),
                                ]),
                            ),
                        ])]),
                    ),
                ]),
            })
            .unwrap()
        };
        // Slots 0 and 2 both hold stone; cell 0 uses the duplicate.
        let mut chunk = chunk_with(
            vec![
                entry("minecraft:stone"),
                entry("minecraft:dirt"),
                entry("minecraft:stone"),
                entry("minecraft:gravel"),
            ],
            &[(0, 2), (1, 1), (2, 3)],
        );
        let name = |chunk: &ChunkData, x: i32| {
            chunk.block(BlockPos::new(x, 0, 0)).unwrap().unwrap().name
        };
        assert_eq!(name(&chunk, 0), "minecraft:stone");
        assert_eq!(name(&chunk, 1), "minecraft:dirt");
        assert_eq!(name(&chunk, 2), "minecraft:gravel");
        assert_eq!(name(&chunk, 3), "minecraft:stone");
        // Writing dirt's cell to gravel saves one stone entry, not
        // the duplicate slot the read above left in place.
        chunk
            .set_block_data(BlockPos::new(1, 0, 0), state("minecraft:gravel"))
            .unwrap();
        let root = chunk.into_nbt();
        let Some(Tag::List(sections)) = root.tag.get("sections") else {
            unreachable!()
        };
        assert_eq!(
            sections[0]
                .get("block_states")
                .and_then(|container| container.get("palette")),
            Some(&Tag::List(vec![
                entry("minecraft:stone"),
                entry("minecraft:gravel"),
            ]))
        );
        // A slot outside the palette is still corrupt on a read of
        // a different, valid cell, as is `data` beside one entry.
        let corrupt = chunk_with(
            vec![entry("minecraft:stone"), entry("minecraft:dirt")],
            &[(7, 2)],
        );
        assert!(corrupt.block(BlockPos::new(0, 0, 0)).is_err());
        let corrupt = chunk_with(vec![entry("minecraft:stone")], &[]);
        assert!(corrupt.block(BlockPos::new(0, 0, 0)).is_err());
    }

    /// `SerializableChunkData.parse` section shapes: an `Int` or
    /// `Long` `Y` narrows to a byte, a missing `Y` and a section
    /// that is not a compound are the empty section at Y 0, and a
    /// later section for a Y replaces the earlier one. Rejecting
    /// any of those made a chunk vanilla loads unreadable here.
    #[test]
    fn section_y_reads_as_vanilla_get_byte_or() {
        let uniform = |name: &str| {
            Tag::compound([(
                "block_states",
                Tag::compound([(
                    "palette",
                    Tag::List(vec![Tag::compound([(
                        "id",
                        Tag::String(name.into()),
                    )])]),
                )]),
            )])
        };
        let with_y = |y: Tag, name: &str| {
            let Tag::Compound(mut map) = uniform(name) else {
                unreachable!()
            };
            map.insert(key("Y"), y);
            Tag::Compound(map)
        };
        let chunk = ChunkData::new(NamedTag {
            name: key(""),
            tag: Tag::compound([
                ("DataVersion", Tag::Int(DATA_VERSION)),
                (
                    "sections",
                    Tag::List(vec![
                        with_y(Tag::Int(1), "minecraft:stone"),
                        // Missing Y: the dirt section at Y 0...
                        uniform("minecraft:dirt"),
                        // ...replaced by this non-compound empty
                        // section, itself replaced by the gravel one.
                        Tag::Int(7),
                        with_y(Tag::Byte(0), "minecraft:gravel"),
                        // 258 narrows to Y 2, as `byteValue` does.
                        with_y(Tag::Long(258), "minecraft:sand"),
                        // A float Y truncates through `intValue`
                        // first: -1.5 is section -1, not -2.
                        with_y(Tag::Double((-1.5f64).to_bits()), "minecraft:bedrock"),
                    ]),
                ),
            ]),
        })
        .unwrap();
        let name = |y: i32| chunk.block(BlockPos::new(0, y, 0)).unwrap().unwrap().name;
        assert_eq!(name(0), "minecraft:gravel");
        assert_eq!(name(16), "minecraft:stone");
        assert_eq!(name(32), "minecraft:sand");
        assert_eq!(name(-1), "minecraft:bedrock");
        assert_eq!(name(-17), "minecraft:air");
        // Normalized to the writer's form: one compound per Y, byte Y.
        let root = chunk.into_nbt();
        let Some(Tag::List(sections)) = root.tag.get("sections") else {
            unreachable!()
        };
        assert_eq!(sections.len(), 4);
        for section in sections {
            assert!(matches!(section.get("Y"), Some(Tag::Byte(_))));
        }
    }

    /// `SerializableChunkData.parse` reads the version with
    /// `getIntOr("DataVersion", -1)`, as it does `xPos`/`zPos`: the
    /// same version spelled as a `Long` or a float loads (floats
    /// truncate toward zero), while a missing, non-numeric or
    /// different version is still rejected. A float `xPos` truncates
    /// too: -1.5 is chunk -1, not the 0 reading only integer tags
    /// gave and not the -2 flooring would give.
    #[test]
    fn data_version_reads_as_vanilla_get_int_or() {
        let chunk = |version: Option<Tag>| {
            let mut fields = Vec::new();
            if let Some(version) = version {
                fields.push(("DataVersion", version));
            }
            ChunkData::new(NamedTag {
                name: key(""),
                tag: Tag::compound(fields),
            })
        };
        assert!(chunk(Some(Tag::Int(DATA_VERSION))).is_ok());
        assert!(chunk(Some(Tag::Long(i64::from(DATA_VERSION)))).is_ok());
        assert!(chunk(Some(Tag::Double((f64::from(DATA_VERSION) + 0.9).to_bits()))).is_ok());
        assert!(chunk(Some(Tag::Float((DATA_VERSION as f32 + 0.9).to_bits()))).is_ok());
        assert!(chunk(Some(Tag::Long(i64::from(DATA_VERSION) + 1))).is_err());
        assert!(chunk(Some(Tag::String(DATA_VERSION.to_string().into()))).is_err());
        assert!(chunk(None).is_err());
        let placed = ChunkData::new(NamedTag {
            name: key(""),
            tag: Tag::compound([
                ("DataVersion", Tag::Int(DATA_VERSION)),
                ("xPos", Tag::Double((-1.5f64).to_bits())),
                ("zPos", Tag::Float(2.9f32.to_bits())),
            ]),
        })
        .unwrap();
        assert_eq!(placed.position(), ChunkPos::new(-1, 2));
    }

    /// `SerializableChunkData.parse` puts each section in the slot
    /// for its `Y` and the writer emits that array in order, so a
    /// saved list in any other order loads — and writes back — in
    /// ascending `Y`. Keeping the input order also broke
    /// `set_block_data`, which inserts a created section into the
    /// ascending list it assumes.
    #[test]
    fn sections_normalize_to_ascending_y() {
        let section = |y: i8, name: &str| {
            Tag::compound([
                ("Y", Tag::Byte(y)),
                (
                    "block_states",
                    Tag::compound([(
                        "palette",
                        Tag::List(vec![Tag::compound([(
                            "id",
                            Tag::String(name.into()),
                        )])]),
                    )]),
                ),
            ])
        };
        let mut chunk = ChunkData::new(NamedTag {
            name: key(""),
            tag: Tag::compound([
                ("DataVersion", Tag::Int(DATA_VERSION)),
                (
                    "sections",
                    Tag::List(vec![
                        section(2, "minecraft:sand"),
                        section(-1, "minecraft:bedrock"),
                        section(0, "minecraft:stone"),
                    ]),
                ),
            ]),
        })
        .unwrap();
        // Reads still find each section by its Y...
        let name = |y: i32| chunk.block(BlockPos::new(0, y, 0)).unwrap().unwrap().name;
        assert_eq!(name(-16), "minecraft:bedrock");
        assert_eq!(name(0), "minecraft:stone");
        assert_eq!(name(32), "minecraft:sand");
        // ...and a created section lands between its neighbours.
        chunk
            .set_block_data(
                BlockPos::new(0, 16, 0),
                BlockState {
                    name: "minecraft:dirt".to_owned(),
                    properties: BlockProperties::new(),
                },
            )
            .unwrap();
        let root = chunk.into_nbt();
        let Some(Tag::List(sections)) = root.tag.get("sections") else {
            unreachable!()
        };
        let ys: Vec<_> = sections.iter().map(|s| s.get("Y").cloned()).collect();
        assert_eq!(
            ys,
            vec![
                Some(Tag::Byte(-1)),
                Some(Tag::Byte(0)),
                Some(Tag::Byte(1)),
                Some(Tag::Byte(2)),
            ]
        );
    }
    /// Section lookup is a binary search over the ascending, unique
    /// `Y` list `new` normalizes to: the first, middle and last
    /// sections are found, gaps below, between and above them read
    /// as air, and a section created in a gap (or past either end)
    /// lands in order without disturbing its neighbours.
    #[test]
    fn section_lookup_finds_edges_and_gaps() {
        let section = |y: i8, name: &str| {
            Tag::compound([
                ("Y", Tag::Byte(y)),
                (
                    "block_states",
                    Tag::compound([(
                        "palette",
                        Tag::List(vec![Tag::compound([(
                            "id",
                            Tag::String(name.into()),
                        )])]),
                    )]),
                ),
            ])
        };
        let mut chunk = ChunkData::new(NamedTag {
            name: key(""),
            tag: Tag::compound([
                ("DataVersion", Tag::Int(DATA_VERSION)),
                (
                    "sections",
                    Tag::List(vec![
                        section(7, "minecraft:sand"),
                        section(-4, "minecraft:bedrock"),
                        section(15, "minecraft:gravel"),
                        section(0, "minecraft:stone"),
                        section(3, "minecraft:dirt"),
                        section(-1, "minecraft:clay"),
                    ]),
                ),
            ]),
        })
        .unwrap();
        let name = |chunk: &ChunkData, y: i32| {
            chunk.block(BlockPos::new(0, y, 0)).unwrap().unwrap().name
        };
        // Carried sections: first, middle and last of the sorted list.
        assert_eq!(name(&chunk, -64), "minecraft:bedrock");
        assert_eq!(name(&chunk, -16), "minecraft:clay");
        assert_eq!(name(&chunk, 0), "minecraft:stone");
        assert_eq!(name(&chunk, 48), "minecraft:dirt");
        assert_eq!(name(&chunk, 112), "minecraft:sand");
        assert_eq!(name(&chunk, 240), "minecraft:gravel");
        // Gaps below, between and above them are air.
        for y in [-80, -32, 16, 64, 128, 256] {
            assert_eq!(name(&chunk, y), "minecraft:air", "y {y}");
        }
        // Creating sections in a middle gap and past both ends keeps
        // ascending order and leaves the neighbours reading as before.
        let state = |name: &str| BlockState {
            name: name.to_owned(),
            properties: BlockProperties::new(),
        };
        chunk
            .set_block_data(BlockPos::new(0, 16, 0), state("minecraft:glass"))
            .unwrap();
        chunk
            .set_block_data(BlockPos::new(0, -80, 0), state("minecraft:obsidian"))
            .unwrap();
        chunk
            .set_block_data(BlockPos::new(0, 256, 0), state("minecraft:ice"))
            .unwrap();
        assert_eq!(name(&chunk, 16), "minecraft:glass");
        assert_eq!(name(&chunk, -80), "minecraft:obsidian");
        assert_eq!(name(&chunk, 256), "minecraft:ice");
        assert_eq!(name(&chunk, 0), "minecraft:stone");
        assert_eq!(name(&chunk, 48), "minecraft:dirt");
        assert_eq!(name(&chunk, -64), "minecraft:bedrock");
        assert_eq!(name(&chunk, 240), "minecraft:gravel");
        let root = chunk.into_nbt();
        let Some(Tag::List(sections)) = root.tag.get("sections") else {
            unreachable!()
        };
        let ys: Vec<_> = sections.iter().map(|s| s.get("Y").cloned()).collect();
        assert_eq!(
            ys,
            [-5, -4, -1, 0, 1, 3, 7, 15, 16]
                .iter()
                .map(|&y| Some(Tag::Byte(y)))
                .collect::<Vec<_>>()
        );
    }

    /// `NumericTag.intValue`/`byteValue` on float/double tags is the
    /// Java `(int)` cast: truncation toward zero (and NaN as 0), not
    /// `Mth.floor`. Flooring put a chunk/section a writer spelled
    /// with a negative fractional float one chunk/section too low.
    #[test]
    fn numeric_tags_truncate_toward_zero_like_java_cast() {
        let int_tag = |tag: Tag| int_or(&Tag::compound([("x", tag)]), "x", 7);
        assert_eq!(int_tag(Tag::Double((-1.5f64).to_bits())), -1);
        assert_eq!(int_tag(Tag::Float((-1.5f32).to_bits())), -1);
        assert_eq!(int_tag(Tag::Double(1.9f64.to_bits())), 1);
        assert_eq!(int_tag(Tag::Double(f64::NAN.to_bits())), 0);
        assert_eq!(int_tag(Tag::String("1".into())), 7);
        let y_tag = |tag: Tag| section_y(&Tag::compound([("Y", tag)]));
        assert_eq!(y_tag(Tag::Double((-1.5f64).to_bits())), -1);
        assert_eq!(y_tag(Tag::Float((-1.5f32).to_bits())), -1);
        assert_eq!(y_tag(Tag::Double(258.9f64.to_bits())), 2);
    }

    /// `SerializableChunkData.parse` reads `block_ticks`/`fluid_ticks`
    /// with `getListOrEmpty`, as it does `sections`: a field that is
    /// not a list is no ticks, like a missing field, not an error.
    /// A real list still reads, keeping only this chunk's ticks.
    #[test]
    fn saved_tick_field_reads_as_vanilla_get_list_or_empty() {
        let with_ticks = |block_ticks: Tag, fluid_ticks: Tag| {
            ChunkData::new(NamedTag {
                name: key(""),
                tag: Tag::compound([
                    ("DataVersion", Tag::Int(DATA_VERSION)),
                    ("block_ticks", block_ticks),
                    ("fluid_ticks", fluid_ticks),
                ]),
            })
            .unwrap()
        };
        let resolve = |_: &str| Some(TickTypeId(0));
        let chunk = with_ticks(
            Tag::Int(7),
            Tag::compound([("i", Tag::String("minecraft:sand".into()))]),
        );
        assert_eq!(
            chunk.saved_ticks(TickKind::Block, resolve).unwrap().count(),
            0
        );
        assert_eq!(
            chunk.saved_ticks(TickKind::Fluid, resolve).unwrap().count(),
            0
        );
        let tick = |x: i32| {
            Tag::compound([
                ("i", Tag::String("minecraft:sand".into())),
                ("x", Tag::Int(x)),
                ("y", Tag::Int(64)),
                ("z", Tag::Int(2)),
                ("t", Tag::Int(1)),
                ("p", Tag::Int(0)),
            ])
        };
        // x=1 is this chunk (0, 0); x=100 is another chunk's tick.
        let chunk = with_ticks(Tag::List(vec![tick(1), tick(100)]), Tag::List(Vec::new()));
        assert_eq!(
            chunk.saved_ticks(TickKind::Block, resolve).unwrap().count(),
            1
        );
    }

    /// The bulk `BlockSection::from_nbt` build is the section 4,096
    /// `set` calls produced: distinct resolved states in first-use
    /// order (saved duplicates merge, a dead saved slot drops out),
    /// counts are the frequencies, the width is the distinct count's,
    /// and `last` is the final cell. A saved palette already in
    /// first-use order at that width keeps its words untouched; a
    /// palette wider than its used states re-packs narrower.
    #[test]
    fn block_section_from_nbt_bulk_build_matches_cell_by_cell() {
        let registry = BlockRegistry::from_nbt(&Tag::compound([
            ("DataVersion", Tag::Int(DATA_VERSION)),
            (
                "states",
                Tag::List(
                    (0..20)
                        .map(|i| Tag::String(format!("test:b{i}").into()))
                        .collect(),
                ),
            ),
            (
                "defaults",
                Tag::compound((0..20).map(|i| (format!("test:b{i}"), Tag::Int(i)))),
            ),
        ]))
        .unwrap();
        let entry = |state: i32| Tag::String(format!("test:b{state}").into());
        let saved = |palette: Vec<Tag>, slots: &[u32]| {
            let bits = bits_for_palette(palette.len(), 4);
            let mut words = PackedStorage::new(bits, 4096).unwrap();
            for (index, &slot) in slots.iter().enumerate() {
                words.write(index, slot);
            }
            (
                Tag::compound([
                    ("palette", Tag::List(palette)),
                    (
                        "data",
                        Tag::LongArray(words.words().iter().map(|&w| w as i64).collect()),
                    ),
                ]),
                words.words().to_vec(),
            )
        };
        // 23 saved slots: 20 states scrambled, two duplicates of early
        // states, one dead slot no cell references.
        let mut saved_states: Vec<i32> = (0..20).map(|i| (i * 7) % 20).collect();
        saved_states.push(saved_states[3]);
        saved_states.push(saved_states[3]);
        saved_states.push(19);
        let slots: Vec<u32> = (0..4096).map(|i| ((i * 37) % 22) as u32).collect();
        let (tag, _) = saved(saved_states.iter().map(|&s| entry(s)).collect(), &slots);
        let section = BlockSection::from_nbt(&tag, &registry).unwrap();
        let mut want_palette: Vec<BlockStateId> = Vec::new();
        let mut want_counts: Vec<u16> = Vec::new();
        for &slot in &slots {
            let state = BlockStateId(saved_states[slot as usize] as u32);
            let at = match want_palette.iter().position(|&s| s == state) {
                Some(at) => at,
                None => {
                    want_palette.push(state);
                    want_counts.push(0);
                    want_palette.len() - 1
                }
            };
            want_counts[at] += 1;
        }
        assert_eq!(section.palette, want_palette);
        assert_eq!(section.counts, want_counts);
        assert!(section.free.is_empty());
        assert_eq!(section.storage_bits(), 5);
        let last_state = BlockStateId(saved_states[slots[4095] as usize] as u32);
        assert_eq!(
            section.last,
            Some((
                last_state,
                want_palette.iter().position(|&s| s == last_state).unwrap() as u32
            ))
        );
        for (index, &slot) in slots.iter().enumerate() {
            assert_eq!(
                section.get(index).unwrap(),
                BlockStateId(saved_states[slot as usize] as u32),
                "{index}"
            );
        }
        // Already first-use at the target width: words kept as saved.
        let first_use: Vec<u32> = (0..4096).map(|i| (i % 20) as u32).collect();
        let (tag, words) = saved((0..20).map(entry).collect(), &first_use);
        let section = BlockSection::from_nbt(&tag, &registry).unwrap();
        assert_eq!(section.storage.as_ref().unwrap().words(), words.as_slice());
        assert_eq!(section.counts.iter().sum::<u16>(), 4096);
        // 17 saved slots at 5 bits, only two states used: re-packs to
        // the 4-bit floor with just those states, first-use ordered.
        let two: Vec<u32> = (0..4096).map(|i| if i % 3 == 0 { 16 } else { 5 }).collect();
        let (tag, _) = saved((0..17).map(entry).collect(), &two);
        let section = BlockSection::from_nbt(&tag, &registry).unwrap();
        assert_eq!(section.palette, vec![BlockStateId(16), BlockStateId(5)]);
        assert_eq!(section.storage_bits(), 4);
        assert_eq!(section.get(0).unwrap(), BlockStateId(16));
        assert_eq!(section.get(1).unwrap(), BlockStateId(5));
        // One used state through a wide saved palette is uniform.
        let (tag, _) = saved((0..17).map(entry).collect(), &[9; 4096]);
        let section = BlockSection::from_nbt(&tag, &registry).unwrap();
        assert_eq!(section.palette, vec![BlockStateId(9)]);
        assert_eq!(section.counts, vec![4096]);
        assert_eq!(section.storage_bits(), 0);
        assert_eq!(section.last, Some((BlockStateId(9), 0)));
    }

    /// The resident build merges duplicate saved slots while
    /// remapping cells and never reads the saved container's alias
    /// table, so it loads without resolving aliases: duplicates
    /// still merge to one resident slot in first-use order with
    /// merged counts, extra fields survive the round trip, and the
    /// saved-container path still packs duplicates through their
    /// first slot.
    #[test]
    fn block_section_from_nbt_merges_duplicates_without_alias_table() {
        let registry = BlockRegistry::from_nbt(&Tag::compound([
            ("DataVersion", Tag::Int(DATA_VERSION)),
            (
                "states",
                Tag::List(
                    (0..4)
                        .map(|i| Tag::String(format!("test:b{i}").into()))
                        .collect(),
                ),
            ),
            (
                "defaults",
                Tag::compound((0..4).map(|i| (format!("test:b{i}"), Tag::Int(i)))),
            ),
        ]))
        .unwrap();
        // Saved slots 0 and 2 both hold b1; cells cycle 2, 1, 3, 0,
        // so b1 is first used through its duplicate slot.
        let mut words = PackedStorage::new(4, 4096).unwrap();
        for index in 0..4096 {
            words.write(index, [2, 1, 3, 0][index % 4]);
        }
        let saved = Tag::compound([
            (
                "palette",
                Tag::List(vec![
                    Tag::String("test:b1".into()),
                    Tag::String("test:b2".into()),
                    Tag::String("test:b1".into()),
                    Tag::String("test:b0".into()),
                ]),
            ),
            (
                "data",
                Tag::LongArray(words.words().iter().map(|&w| w as i64).collect()),
            ),
            ("custom", Tag::Int(42)),
        ]);
        let section = BlockSection::from_nbt(&saved, &registry).unwrap();
        assert_eq!(
            section.palette,
            vec![BlockStateId(1), BlockStateId(2), BlockStateId(0)]
        );
        assert_eq!(section.counts, vec![2048, 1024, 1024]);
        for index in 0..4096 {
            assert_eq!(
                section.get(index).unwrap(),
                BlockStateId([1, 2, 0, 1][index % 4]),
                "{index}"
            );
        }
        let written = section.to_nbt().unwrap();
        assert_eq!(written.get("custom"), Some(&Tag::Int(42)));
        assert_eq!(
            written.get("palette"),
            Some(&Tag::List(
                ["test:b1", "test:b2", "test:b0"]
                    .iter()
                    .map(|name| Tag::compound([("id", Tag::String((*name).into()))]))
                    .collect()
            ))
        );
        let loaded = BlockSection::from_nbt(&written, &registry).unwrap();
        for index in 0..4096 {
            assert_eq!(loaded.get(index).unwrap(), section.get(index).unwrap());
        }
        // The saved container still resolves aliases: its pack
        // merges the duplicate slot through the first slot.
        let container = PalettedContainer::from_nbt(&saved, 4096, 4).unwrap();
        assert_eq!(container.get(0).unwrap(), &Tag::String("test:b1".into()));
        let packed = container.to_nbt();
        assert_eq!(packed.get("custom"), Some(&Tag::Int(42)));
        assert_eq!(
            packed.get("palette"),
            Some(&Tag::List(vec![
                Tag::String("test:b1".into()),
                Tag::String("test:b2".into()),
                Tag::String("test:b0".into()),
            ]))
        );
    }

    /// Growing either container past a bit-width boundary (16 states
    /// at 4 bits to 17 at 5) re-packs every cell: the word-wise
    /// unpack copy must preserve all 4,096 entries exactly, counts
    /// included, not only the cell the growing write touched.
    #[test]
    fn palette_growth_repack_preserves_every_cell() {
        // Saved container: a scrambled 16-state pattern, then the
        // 17th state written over one cell.
        let mut container = PalettedContainer::uniform(Tag::Int(0), 4096, 4).unwrap();
        for index in 0..4096 {
            container.set(index, Tag::Int(((index * 37) % 16) as i32)).unwrap();
        }
        assert_eq!(container.bits(), 4);
        container.set(4095, Tag::Int(16)).unwrap();
        assert_eq!(container.bits(), 5);
        assert_eq!(container.palette_len(), 17);
        for index in 0..4095 {
            assert_eq!(
                container.get(index).unwrap(),
                &Tag::Int(((index * 37) % 16) as i32),
                "{index}"
            );
        }
        assert_eq!(container.get(4095).unwrap(), &Tag::Int(16));
        let loaded = PalettedContainer::from_nbt(&container.to_nbt(), 4096, 4).unwrap();
        for index in 0..4096 {
            assert_eq!(loaded.get(index).unwrap(), container.get(index).unwrap());
        }

        // Resident section: the same crossing through `set`.
        let registry = BlockRegistry::from_nbt(&Tag::compound([
            ("DataVersion", Tag::Int(DATA_VERSION)),
            (
                "states",
                Tag::List(
                    (0..20)
                        .map(|i| Tag::String(format!("test:b{i}").into()))
                        .collect(),
                ),
            ),
            (
                "defaults",
                Tag::compound((0..20).map(|i| (format!("test:b{i}"), Tag::Int(i)))),
            ),
        ]))
        .unwrap();
        let mut section = BlockSection::uniform(BlockStateId(0), &registry).unwrap();
        for index in 0..4096 {
            section.set(index, BlockStateId(((index * 37) % 16) as u32)).unwrap();
        }
        assert_eq!(section.storage_bits(), 4);
        section.set(4095, BlockStateId(16)).unwrap();
        assert_eq!(section.storage_bits(), 5);
        assert_eq!(section.palette.len(), 17);
        assert_eq!(section.counts.iter().sum::<u16>(), 4096);
        assert_eq!(section.counts[16], 1);
        for index in 0..4095 {
            assert_eq!(
                section.get(index).unwrap(),
                BlockStateId(((index * 37) % 16) as u32),
                "{index}"
            );
        }
        assert_eq!(section.get(4095).unwrap(), BlockStateId(16));
        assert_eq!(section.last, Some((BlockStateId(16), 16)));
    }

    /// `compact` takes the compacted counts from the resident
    /// per-slot frequencies in first-use order instead of recounting
    /// every cell: a dead slot drops out, the surviving counts keep
    /// their exact frequencies (not first-use positions), and every
    /// cell still reads the state it held before.
    #[test]
    fn compact_carries_counts_in_first_use_order() {
        let registry = BlockRegistry::from_nbt(&Tag::compound([
            ("DataVersion", Tag::Int(DATA_VERSION)),
            (
                "states",
                Tag::List(
                    (0..4)
                        .map(|i| Tag::String(format!("test:b{i}").into()))
                        .collect(),
                ),
            ),
            (
                "defaults",
                Tag::compound((0..4).map(|i| (format!("test:b{i}"), Tag::Int(i)))),
            ),
        ]))
        .unwrap();
        let mut section = BlockSection::uniform(BlockStateId(0), &registry).unwrap();
        for index in 0..1000 {
            section.set(index, BlockStateId(1)).unwrap();
        }
        // State 2 enters the palette, then every cell holding it is
        // overwritten, leaving its slot dead on the free list.
        for index in 1000..1100 {
            section.set(index, BlockStateId(2)).unwrap();
        }
        for index in 1000..1100 {
            section.set(index, BlockStateId(1)).unwrap();
        }
        assert_eq!(section.palette, vec![BlockStateId(0), BlockStateId(1), BlockStateId(2)]);
        assert_eq!(section.counts, vec![2996, 1100, 0]);
        assert_eq!(section.free, vec![2]);

        section.compact().unwrap();

        // First use is state 1 (cell 0), then state 0 (cell 1100).
        assert_eq!(section.palette, vec![BlockStateId(1), BlockStateId(0)]);
        assert_eq!(section.counts, vec![1100, 2996]);
        assert_eq!(section.counts.iter().sum::<u16>(), 4096);
        assert!(section.free.is_empty());
        assert_eq!(section.last, Some((BlockStateId(1), 0)));
        for index in 0..4096 {
            let want = if index < 1100 { 1 } else { 0 };
            assert_eq!(section.get(index).unwrap(), BlockStateId(want), "{index}");
        }
    }

    /// `fill_states` caches the last palette id it resolved, so the
    /// cache must turn over at every run boundary: long runs, a
    /// one-cell run, an alternating stretch, a return to an earlier
    /// state, and a distinct final cell all extract as `get` reads
    /// them, not as the state the previous run ended on.
    #[test]
    fn fill_states_turns_its_run_cache_over_at_boundaries() {
        let registry = BlockRegistry::from_nbt(&Tag::compound([
            ("DataVersion", Tag::Int(DATA_VERSION)),
            (
                "states",
                Tag::List(
                    (0..4)
                        .map(|i| Tag::String(format!("test:b{i}").into()))
                        .collect(),
                ),
            ),
            (
                "defaults",
                Tag::compound((0..4).map(|i| (format!("test:b{i}"), Tag::Int(i)))),
            ),
        ]))
        .unwrap();
        let mut section = BlockSection::uniform(BlockStateId(0), &registry).unwrap();
        // (state, run length) covering all 4,096 cells exactly.
        let runs = [
            (1u32, 1000usize),
            (2, 1),
            (1, 999),
            (3, 500),
            (0, 1),
            (3, 594),
            (2, 1000),
            (0, 1),
        ];
        assert_eq!(runs.iter().map(|&(_, len)| len).sum::<usize>(), 4096);
        let mut index = 0;
        for &(state, len) in &runs {
            for _ in 0..len {
                section.set(index, BlockStateId(state)).unwrap();
                index += 1;
            }
        }
        // An alternating stretch over the singleton and the run after it.
        for index in 2500..2516 {
            section.set(index, BlockStateId((index % 2) as u32 + 1)).unwrap();
        }
        let mut out = [u32::MAX; 4096];
        section.fill_states(&mut out);
        for (index, &state) in out.iter().enumerate() {
            assert_eq!(state, section.get(index).unwrap().0, "{index}");
        }
        // The boundary cells themselves, not only the whole-array match.
        assert_eq!(out[999], 1);
        assert_eq!(out[1000], 2);
        assert_eq!(out[1001], 1);
        assert_eq!(out[2499], 3);
        assert_eq!(out[2500], 1);
        assert_eq!(out[2501], 2);
        assert_eq!(out[4094], 2);
        assert_eq!(out[4095], 0);
    }
}

#[cfg(test)]
mod tests;
