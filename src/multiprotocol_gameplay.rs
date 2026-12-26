// Gameplay translation for multi-version sessions.
//
// This file is included by `multiprotocol.rs`. It owns the
// substitute identity tables and the per-protocol packet
// translation that lets a non-native session run the same
// server flow as a native 766 session: chunks, inventory,
// creative, movement/auth-input, block break/place and drops
// are translated at the session boundary instead of being
// dropped. Native packets are the internal representation;
// every translated packet is either rewritten into the
// client's family shape or dropped when its shape is not
// verified here (never forwarded in native shape by guess).
//
// Substitute identity rule (EXBY): a block/item the client
// does not know is shown as its substitute, but the stack's
// display name is the ORIGINAL's real name and an NBT marker
// (`velors_original`) carries the original id, so mining,
// the creative menu, drops, pickup, inventory and placement
// all keep the original identity. A genuine substitute stack
// has no marker and stays itself.

use crate::codec::Reader;
use crate::packets::{
    creative_items, item_plain_bytes, item_stack_extra_bytes,
    item_wrapper_bytes, read_item_wrapper, substitute_original_from_nbt,
    substitute_stack_nbt, ItemStack,
};
use crate::registry::registry;
use std::collections::HashMap;

const SUBSTITUTE_NAMES_TSV: &str = include_str!(
    "../tools/bedrock-sidecar/substitutes/block-substitutes-1.26.70-to-1.21.50-names.tsv");
const SUBSTITUTE_STATES_TSV: &str = include_str!(
    "../tools/bedrock-sidecar/substitutes/blocks-1.26.70-to-1.21.50.tsv");

/// First assigned network id for original items that postdate
/// the native registry. Native ids observed in-tree run
/// -1022..=797, so 1000+ cannot collide; 258 originals fit i16.
const ASSIGNED_ITEM_ID_BASE: i16 = 1000;

struct IdentityTables {
    /// Original (post-native) name -> substitute name, TSV order.
    originals: Vec<(String, String)>,
    substitute_by_original: HashMap<String, String>,
    assigned_id_by_original: HashMap<String, i16>,
    original_by_assigned_id: HashMap<i16, String>,
    /// Original state hash -> (original name, substitute hash).
    downgrade_by_hash: HashMap<i32, (String, i32)>,
    /// Native state hash -> newer state hash (same-name schema
    /// changes), for clients newer than native.
    upgrade_by_hash: HashMap<i32, i32>,
    /// Original name -> one representative original state hash.
    representative_hash: HashMap<String, i32>,
}

fn identity_tables() -> &'static IdentityTables {
    static TABLES: OnceLock<IdentityTables> = OnceLock::new();
    TABLES.get_or_init(|| {
        let mut originals: Vec<(String, String)> = Vec::new();
        let mut substitute_by_original: HashMap<String, String> =
            HashMap::new();
        for line in SUBSTITUTE_NAMES_TSV.lines() {
            if line.starts_with('#') || line.starts_with("new_block") {
                continue;
            }
            let mut it = line.split('\t');
            let (Some(orig), Some(sub)) = (it.next(), it.next())
            else {
                continue;
            };
            if substitute_by_original
                .insert(orig.to_string(), sub.to_string())
                .is_none()
            {
                originals.push((orig.to_string(), sub.to_string()));
            }
        }
        let mut assigned_id_by_original = HashMap::new();
        let mut original_by_assigned_id = HashMap::new();
        for (i, (orig, _)) in originals.iter().enumerate() {
            let id = ASSIGNED_ITEM_ID_BASE + i as i16;
            assigned_id_by_original.insert(orig.clone(), id);
            original_by_assigned_id.insert(id, orig.clone());
        }
        let mut downgrade_by_hash = HashMap::new();
        let mut upgrade_by_hash = HashMap::new();
        let mut representative_hash: HashMap<String, i32> =
            HashMap::new();
        for line in SUBSTITUTE_STATES_TSV.lines() {
            if line.starts_with('#') || line.starts_with("direction") {
                continue;
            }
            let f: Vec<&str> = line.split('\t').collect();
            if f.len() < 7 {
                continue;
            }
            let (Ok(from_hash), Ok(to_hash)) =
                (f[1].parse::<i32>(), f[4].parse::<i32>())
            else {
                continue;
            };
            match f[0] {
                "downgrade" => {
                    // Only different-name rows are substitutes;
                    // same-name rows are state-schema remaps of
                    // blocks the native registry already knows.
                    if f[2] != f[5] {
                        downgrade_by_hash.insert(
                            from_hash,
                            (f[2].to_string(), to_hash),
                        );
                        representative_hash
                            .entry(f[2].to_string())
                            .or_insert(from_hash);
                    }
                }
                "upgrade" => {
                    if f[2] == f[5] {
                        upgrade_by_hash.insert(from_hash, to_hash);
                    }
                }
                _ => {}
            }
        }
        // Three originals have no state rows in the table
        // (copper_wall_torch, poplar_sign,
        // poplar_wall_hanging_sign): synthesise a bare-name
        // representative hash so creative placement/mining
        // keep identity instead of failing. A client that
        // knows the original may see a non-canonical state
        // hash for these three (matrix limit).
        for (original, substitute) in &originals {
            if !representative_hash.contains_key(original) {
                let hash = registry().runtime_id(original, &[]);
                representative_hash
                    .insert(original.clone(), hash);
                downgrade_by_hash.entry(hash).or_insert_with(|| {
                    (
                        original.clone(),
                        registry().runtime_id(substitute, &[]),
                    )
                });
            }
        }
        IdentityTables {
            originals,
            substitute_by_original,
            assigned_id_by_original,
            original_by_assigned_id,
            downgrade_by_hash,
            upgrade_by_hash,
            representative_hash,
        }
    })
}

/// Curated substitutes for native-766 content that older
/// clients do not know (pale garden / resin / creaking /
/// eyeblossom from 766, bundles from 748). No per-version
/// registry dump ships in-tree, so this set is curated and
/// labelled as such; every substitute is a native registry
/// item/block (pinned by test).
fn curated_substitute(name: &str) -> Option<&'static str> {
    Some(match name {
        "minecraft:pale_oak_planks" => "minecraft:oak_planks",
        "minecraft:pale_oak_log" => "minecraft:oak_log",
        "minecraft:pale_oak_wood" => "minecraft:oak_wood",
        "minecraft:stripped_pale_oak_log" => {
            "minecraft:stripped_oak_log"
        }
        "minecraft:stripped_pale_oak_wood" => {
            "minecraft:stripped_oak_wood"
        }
        "minecraft:pale_oak_leaves" => "minecraft:oak_leaves",
        "minecraft:pale_oak_sapling" => "minecraft:oak_sapling",
        "minecraft:pale_oak_slab" => "minecraft:oak_slab",
        "minecraft:pale_oak_double_slab" => {
            "minecraft:oak_double_slab"
        }
        "minecraft:pale_oak_stairs" => "minecraft:oak_stairs",
        "minecraft:pale_oak_fence" => "minecraft:oak_fence",
        "minecraft:pale_oak_fence_gate" => "minecraft:fence_gate",
        "minecraft:pale_oak_door" => "minecraft:wooden_door",
        "minecraft:pale_oak_trapdoor" => "minecraft:trapdoor",
        "minecraft:pale_oak_button" => "minecraft:wooden_button",
        "minecraft:pale_oak_pressure_plate" => {
            "minecraft:wooden_pressure_plate"
        }
        "minecraft:pale_oak_standing_sign" => {
            "minecraft:standing_sign"
        }
        "minecraft:pale_oak_wall_sign" => "minecraft:wall_sign",
        "minecraft:pale_oak_hanging_sign" => {
            "minecraft:oak_hanging_sign"
        }
        "minecraft:pale_oak_sign" => "minecraft:oak_sign",
        "minecraft:pale_oak_boat" => "minecraft:oak_boat",
        "minecraft:pale_oak_chest_boat" => {
            "minecraft:oak_chest_boat"
        }
        "minecraft:pale_moss_block" => "minecraft:moss_block",
        "minecraft:pale_moss_carpet" => "minecraft:moss_carpet",
        "minecraft:pale_hanging_moss" => "minecraft:hanging_roots",
        "minecraft:resin_block" => "minecraft:orange_concrete",
        "minecraft:resin_bricks" => "minecraft:brick_block",
        "minecraft:chiseled_resin_bricks" => {
            "minecraft:chiseled_stone_bricks"
        }
        "minecraft:resin_brick_slab" => "minecraft:brick_slab",
        "minecraft:resin_brick_double_slab" => {
            "minecraft:brick_double_slab"
        }
        "minecraft:resin_brick_stairs" => "minecraft:brick_stairs",
        "minecraft:resin_brick_wall" => "minecraft:brick_wall",
        "minecraft:resin_clump" => "minecraft:orange_carpet",
        "minecraft:resin_brick" => "minecraft:brick",
        "minecraft:creaking_heart" => "minecraft:oak_log",
        "minecraft:creaking_spawn_egg" => {
            "minecraft:zombie_spawn_egg"
        }
        "minecraft:closed_eyeblossom" => "minecraft:poppy",
        "minecraft:open_eyeblossom" => "minecraft:orange_tulip",
        _ => return None,
    })
}

fn is_bundle_name(name: &str) -> bool {
    name == "minecraft:bundle"
        || (name.starts_with("minecraft:")
            && name.ends_with("_bundle"))
}

/// Protocol that introduced `name`, as far as in-tree data
/// proves. TSV originals with a known introduction get it;
/// the rest are treated as future content (substituted on
/// every supported client, which is safe against unknown
/// hashes even when a newer client might know the block).
/// Native names not in the curated set are assumed known to
/// every supported client — no per-version dump exists to
/// prove otherwise, and the matrix says so.
pub fn introduction_protocol(name: &str) -> u32 {
    let short = name.rsplit(':').next().unwrap_or(name);
    if is_bundle_name(name) {
        return 748;
    }
    if curated_substitute(name).is_some() {
        return 766;
    }
    if identity_tables()
        .substitute_by_original
        .contains_key(name)
    {
        return match short {
            // Spring to Life (1.21.70).
            "bush" | "cactus_flower" | "firefly_bush"
            | "leaf_litter" | "short_dry_grass"
            | "tall_dry_grass" | "wildflowers" => 786,
            // Chase the Skies (1.21.90).
            "dried_ghast" => 818,
            // Copper Age (1.21.111): copper family + shelves.
            _ if short.contains("copper")
                || short.ends_with("_shelf")
                || short == "iron_chain" =>
            {
                844
            }
            _ => u32::MAX,
        };
    }
    685
}

/// True when a client of `protocol` is assumed to know `name`
/// as itself (no substitute needed).
pub fn client_knows(protocol: u32, name: &str) -> bool {
    protocol >= introduction_protocol(name)
}

/// Substitute shown to a client that does not know `name`:
/// the TSV substitute for post-native originals, the curated
/// substitute for pale/bundle content, else `None`.
pub fn substitute_for(name: &str) -> Option<String> {
    if let Some(sub) = identity_tables()
        .substitute_by_original
        .get(name)
    {
        return Some(sub.clone());
    }
    if is_bundle_name(name) {
        return Some("minecraft:leather".to_string());
    }
    curated_substitute(name).map(str::to_string)
}

/// Substitute as an ITEM name. Block and item names differ
/// for legacy oak door (block `wooden_door`, item
/// `item.wooden_door`); every other substitute shares one
/// name. Stack/wire code must use this, block hashing must
/// use [`substitute_for`].
pub fn substitute_item_for(name: &str) -> Option<String> {
    let substitute = substitute_for(name)?;
    Some(match substitute.as_str() {
        "minecraft:wooden_door" => {
            "minecraft:item.wooden_door".to_string()
        }
        _ => substitute,
    })
}

/// True for post-native originals (TSV) — names the native
/// registry does not contain.
pub fn is_original(name: &str) -> bool {
    identity_tables()
        .substitute_by_original
        .contains_key(name)
}

/// Original name for a state hash the native registry does
/// not know (generated/placed newer block), if the state
/// table knows it.
pub fn original_name_for_hash(hash: i32) -> Option<String> {
    identity_tables()
        .downgrade_by_hash
        .get(&hash)
        .map(|(name, _)| name.clone())
}

/// One representative original state hash for placement.
pub fn representative_hash(name: &str) -> Option<i32> {
    identity_tables()
        .representative_hash
        .get(name)
        .copied()
}

/// Assigned network id for a post-native original item.
pub fn assigned_item_id(name: &str) -> Option<i16> {
    identity_tables()
        .assigned_id_by_original
        .get(name)
        .copied()
}

fn stone_hash() -> i32 {
    registry().runtime_id("minecraft:stone", &[])
}

/// Block state hash as this client must see it: original
/// hashes substitute (state-level where the table has the
/// exact state), pale hashes substitute for pre-766 clients,
/// native hashes upgrade for newer clients whose state
/// schema changed, unknown hashes fail closed to stone.
pub fn block_hash_for_client(protocol: u32, hash: i32) -> i32 {
    let tables = identity_tables();
    if let Some((name, substitute_hash)) =
        tables.downgrade_by_hash.get(&hash)
    {
        if client_knows(protocol, name) {
            return hash;
        }
        // The substitute itself may be pale content an older
        // client does not know (e.g. poplar -> pale oak):
        // substitute once more by name.
        if let Some((sub_name, _)) =
            registry().by_hash.get(substitute_hash)
        {
            if !client_knows(protocol, sub_name) {
                if let Some(sub2) = substitute_for(sub_name) {
                    return registry().runtime_id(&sub2, &[]);
                }
            }
        }
        return *substitute_hash;
    }
    if let Some((name, _)) = registry().by_hash.get(&hash) {
        if !client_knows(protocol, name) {
            if let Some(sub) = substitute_for(name) {
                return registry().runtime_id(&sub, &[]);
            }
            return stone_hash();
        }
        if protocol > NATIVE_PROTOCOL {
            if let Some(upgraded) =
                tables.upgrade_by_hash.get(&hash)
            {
                return *upgraded;
            }
        }
        return hash;
    }
    stone_hash()
}

/// Biome id as this client must see it. Pale garden (193)
/// postdates pre-766 clients; roofed forest (29) is the
/// curated stand-in. Future biomes are not generated here.
pub fn biome_for_client(protocol: u32, biome: i32) -> i32 {
    if protocol < 766 && biome == 193 {
        29
    } else {
        biome
    }
}

// ---------------------------------------------------------------------------
// Substitute stack identity (real name + marker, everywhere)
// ---------------------------------------------------------------------------

/// Stack for an original block/item as the server holds it
/// internally: substitute item, real display name, original
/// marker. `None` when `name` has no substitute (it is a
/// plain native item and needs no identity wrapping).
pub fn substitute_stack(name: &str, count: i32) -> Option<ItemStack> {
    let sub = substitute_item_for(name)?;
    let mut stack = ItemStack::new(sub, count.max(1), 0);
    stack.nbt = Some(substitute_stack_nbt(name));
    Some(stack)
}

/// Drop stack for a mined/dropped name: originals drop as
/// their real-named marked substitute; native names drop as
/// themselves. This is the mining/drop identity rule.
pub fn drop_stack(name: &str, count: i32, meta: u32) -> ItemStack {
    if is_original(name) {
        if let Some(stack) = substitute_stack(name, count) {
            return stack;
        }
    }
    ItemStack::new(name.to_string(), count.max(1), meta)
}

/// Original identity a held stack carries, if any: the NBT
/// marker wins; a bare original name counts too.
pub fn stack_original(stack: &ItemStack) -> Option<String> {
    if let Some(orig) =
        substitute_original_from_nbt(stack.nbt.as_deref())
    {
        return Some(orig);
    }
    if is_original(&stack.name) {
        return Some(stack.name.clone());
    }
    None
}

// --- LE-NBT top-level entry surgery (preserve other entries) ---

fn nbt_payload_end(bytes: &[u8], mut pos: usize, tag: u8)
    -> Option<usize>
{
    let take = |pos: &mut usize, n: usize| -> Option<()> {
        *pos = pos.checked_add(n)?;
        if *pos > bytes.len() {
            return None;
        }
        Some(())
    };
    match tag {
        1 => take(&mut pos, 1)?,
        2 | 5 => take(&mut pos, if tag == 2 { 2 } else { 4 })?,
        3 => take(&mut pos, 4)?,
        4 | 6 => take(&mut pos, 8)?,
        7 => {
            let len = i32::from_le_bytes(
                bytes.get(pos..pos + 4)?.try_into().ok()?);
            take(&mut pos, 4)?;
            take(&mut pos, usize::try_from(len).ok()?)?;
        }
        8 => {
            let len = i16::from_le_bytes(
                bytes.get(pos..pos + 2)?.try_into().ok()?);
            take(&mut pos, 2)?;
            take(&mut pos, usize::try_from(len).ok()?)?;
        }
        9 => {
            let elem = *bytes.get(pos)?;
            let len = i32::from_le_bytes(
                bytes.get(pos + 1..pos + 5)?.try_into().ok()?);
            pos += 5;
            for _ in 0..usize::try_from(len).ok()? {
                pos = nbt_payload_end(bytes, pos, elem)?;
            }
        }
        10 => loop {
            let (next, name) = nbt_entry_end(bytes, pos)?;
            pos = next;
            if name.is_none() {
                break;
            }
        },
        11 => {
            let len = i32::from_le_bytes(
                bytes.get(pos..pos + 4)?.try_into().ok()?);
            take(&mut pos, 4)?;
            take(&mut pos, usize::try_from(len).ok()? * 4)?;
        }
        12 => {
            let len = i32::from_le_bytes(
                bytes.get(pos..pos + 4)?.try_into().ok()?);
            take(&mut pos, 4)?;
            take(&mut pos, usize::try_from(len).ok()? * 8)?;
        }
        _ => return None,
    }
    Some(pos)
}

/// End offset + name of one named NBT entry at `pos`.
/// A zero tag is the compound terminator (name `None`).
fn nbt_entry_end(bytes: &[u8], pos: usize)
    -> Option<(usize, Option<String>)>
{
    let tag = *bytes.get(pos)?;
    if tag == 0 {
        return Some((pos + 1, None));
    }
    let name_len = i16::from_le_bytes(
        bytes.get(pos + 1..pos + 3)?.try_into().ok()?);
    let name_start = pos + 3;
    let name_end = name_start + usize::try_from(name_len).ok()?;
    let name = std::str::from_utf8(bytes.get(name_start..name_end)?)
        .ok()?
        .to_string();
    let end = nbt_payload_end(bytes, name_end, tag)?;
    Some((end, Some(name)))
}

/// Top-level entries of a root LE-NBT compound as raw slices
/// with names. `None` when the bytes are not one compound.
fn nbt_root_entries(bytes: &[u8]) -> Option<Vec<(String, &[u8])>> {
    if bytes.first() != Some(&10) {
        return None;
    }
    let name_len = i16::from_le_bytes(
        bytes.get(1..3)?.try_into().ok()?);
    let mut pos = 3 + usize::try_from(name_len).ok()?;
    let mut out = Vec::new();
    loop {
        let (end, name) = nbt_entry_end(bytes, pos)?;
        match name {
            None => {
                if end != bytes.len() {
                    return None;
                }
                return Some(out);
            }
            Some(name) => out.push((name, &bytes[pos..end])),
        }
        pos = end;
    }
}

fn nbt_root_from_entries(entries: &[&[u8]]) -> Vec<u8> {
    let mut out = vec![10u8, 0, 0];
    for entry in entries {
        out.extend_from_slice(entry);
    }
    out.push(0);
    out
}

/// Existing stack NBT with the substitute display name +
/// original marker merged in (other entries preserved).
fn merge_substitute_nbt(
    existing: Option<&[u8]>,
    original: &str,
) -> Vec<u8> {
    let marker = substitute_stack_nbt(original);
    let marker_entries = nbt_root_entries(&marker)
        .unwrap_or_default();
    let mut entries: Vec<&[u8]> = Vec::new();
    if let Some(existing) = existing {
        if let Some(old) = nbt_root_entries(existing) {
            for (name, raw) in old {
                if name != "display"
                    && name != packets::SUBSTITUTE_ORIGINAL_KEY
                {
                    entries.push(raw);
                }
            }
        }
    }
    for (_, raw) in &marker_entries {
        entries.push(raw);
    }
    nbt_root_from_entries(&entries)
}

/// Existing stack NBT with display name + marker removed
/// (other entries preserved); `None` when nothing remains.
fn strip_substitute_nbt(existing: Option<&[u8]>)
    -> Option<Vec<u8>>
{
    let existing = existing?;
    let old = nbt_root_entries(existing)?;
    let entries: Vec<&[u8]> = old
        .into_iter()
        .filter(|(name, _)| {
            name != "display"
                && name != packets::SUBSTITUTE_ORIGINAL_KEY
        })
        .map(|(_, raw)| raw)
        .collect();
    if entries.is_empty() {
        None
    } else {
        Some(nbt_root_from_entries(&entries))
    }
}

// ---------------------------------------------------------------------------
// Stack wire forms per protocol family
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum StackForm {
    /// varint id; empty is a lone 0 (pre-2168 descriptor,
    /// inventory wrapper, plain instance).
    Wrapper,
    /// Plain instance without stack id (creative/results).
    Plain,
    /// Descriptor V2 (975/1001..=2167 inventory/transaction):
    /// lei16 id, optional variant-prefixed stack id.
    DescriptorV2,
    /// 2168+ descriptor: lei16 id, optional plain stack id.
    Descriptor2168,
    /// 2168+ instance: varint id, no empty short-circuit.
    Instance2168,
}

fn stack_form_inventory_content(protocol: u32) -> StackForm {
    if protocol >= 2168 {
        StackForm::Descriptor2168
    } else if protocol >= 1001 {
        StackForm::DescriptorV2
    } else {
        StackForm::Wrapper
    }
}

fn stack_form_inventory_slot(protocol: u32) -> StackForm {
    if protocol >= 2168 {
        StackForm::Descriptor2168
    } else if protocol >= 975 {
        StackForm::DescriptorV2
    } else {
        StackForm::Wrapper
    }
}

/// AddItemActor / AddPlayer held item (plain descriptor).
fn stack_form_equipment(protocol: u32) -> StackForm {
    if protocol >= 2168 {
        StackForm::Descriptor2168
    } else {
        StackForm::Wrapper
    }
}

/// MobEquipment item: descriptor V2 from 975.
fn stack_form_mob_equipment(protocol: u32) -> StackForm {
    if protocol >= 2168 {
        StackForm::Descriptor2168
    } else if protocol >= 975 {
        StackForm::DescriptorV2
    } else {
        StackForm::Wrapper
    }
}

/// MobArmorEquipment items: descriptor V2 from 1001.
fn stack_form_mob_armor(protocol: u32) -> StackForm {
    if protocol >= 2168 {
        StackForm::Descriptor2168
    } else if protocol >= 1001 {
        StackForm::DescriptorV2
    } else {
        StackForm::Wrapper
    }
}

/// InventoryTransaction actions + held item.
fn stack_form_transaction(protocol: u32) -> StackForm {
    if protocol >= 2168 {
        StackForm::Descriptor2168
    } else if protocol >= 1001 {
        StackForm::DescriptorV2
    } else {
        StackForm::Wrapper
    }
}

fn stack_form_creative(protocol: u32) -> StackForm {
    if protocol >= 2168 {
        StackForm::Instance2168
    } else {
        StackForm::Plain
    }
}

struct WireStack {
    id: i16,
    count: i32,
    meta: u32,
    stack_id: i64,
    block_runtime_id: i32,
    /// Stack whose extra data (NBT/lists/shield tick) is sent.
    extra_stack: ItemStack,
}

/// Internal stack as this client must see it. Unknown-to-
/// client originals become their substitute with the real
/// name + marker; known originals become themselves (native
/// id, or the assigned id for post-native originals) with
/// the marker/display stripped.
fn wire_stack_for(
    protocol: u32,
    stack: &ItemStack,
) -> Option<WireStack> {
    if stack.count <= 0 {
        return None;
    }
    let original = stack_original(stack).or_else(|| {
        if !client_knows(protocol, &stack.name)
            && substitute_for(&stack.name).is_some()
        {
            Some(stack.name.clone())
        } else {
            None
        }
    });
    if let Some(original) = original {
        if client_knows(protocol, &original) {
            let id = registry()
                .item_by_name
                .get(&original)
                .copied()
                .or_else(|| assigned_item_id(&original))?;
            if id == 0 {
                return None;
            }
            let mut extra_stack = stack.clone();
            extra_stack.name = original.clone();
            extra_stack.nbt =
                strip_substitute_nbt(stack.nbt.as_deref());
            let block_runtime_id = representative_hash(&original)
                .unwrap_or_else(|| {
                    if stack.block_runtime_id != 0 {
                        block_hash_for_client(
                            protocol,
                            stack.block_runtime_id,
                        )
                    } else {
                        block_hash_for_client(
                            protocol,
                            packets::block_runtime_id_for_item(
                                &original,
                            ),
                        )
                    }
                });
            return Some(WireStack {
                id,
                count: stack.count,
                meta: stack.meta,
                stack_id: stack.stack_id,
                block_runtime_id,
                extra_stack,
            });
        }
        let substitute = substitute_for(&original)
            .unwrap_or_else(|| "minecraft:stone".to_string());
        let substitute_item = substitute_item_for(&original)
            .unwrap_or_else(|| "minecraft:stone".to_string());
        let id = registry()
            .item_by_name
            .get(&substitute_item)
            .copied()
            .filter(|id| *id != 0)
            .unwrap_or_else(|| {
                registry().item_by_name["minecraft:stone"]
            });
        let mut extra_stack = stack.clone();
        extra_stack.name = substitute_item.clone();
        extra_stack.nbt = Some(merge_substitute_nbt(
            stack.nbt.as_deref(),
            &original,
        ));
        let block_runtime_id =
            if registry().blocks.contains_key(&substitute) {
                registry().runtime_id(&substitute, &[])
            } else {
                0
            };
        return Some(WireStack {
            id,
            count: stack.count,
            meta: 0,
            stack_id: stack.stack_id,
            block_runtime_id,
            extra_stack,
        });
    }
    let id = stack.numeric_id();
    if id == 0 {
        return None;
    }
    let native_runtime = if stack.block_runtime_id != 0 {
        stack.block_runtime_id
    } else {
        packets::block_runtime_id_for_item(&stack.name)
    };
    Some(WireStack {
        id,
        count: stack.count,
        meta: stack.meta,
        stack_id: stack.stack_id,
        block_runtime_id: if native_runtime == 0 {
            0
        } else {
            block_hash_for_client(protocol, native_runtime)
        },
        extra_stack: stack.clone(),
    })
}

fn write_wire_stack(
    w: &mut Writer,
    protocol: u32,
    stack: Option<&ItemStack>,
    form: StackForm,
) {
    let wire = stack.and_then(|s| wire_stack_for(protocol, s));
    let Some(wire) = wire else {
        match form {
            StackForm::Wrapper | StackForm::Plain => {
                w.varint(0);
            }
            StackForm::DescriptorV2
            | StackForm::Descriptor2168 => {
                w.lei16(0);
                w.le16(0);
                w.varuint(0);
                w.bool(false);
                w.varuint(0);
                w.varuint(packets::EMPTY_EXTRA_DATA.len() as u64);
                w.bytes(&packets::EMPTY_EXTRA_DATA);
            }
            StackForm::Instance2168 => {
                w.varint(0);
                w.le16(0);
                w.varuint(0);
                w.varint(0);
                w.varuint(packets::EMPTY_EXTRA_DATA.len() as u64);
                w.bytes(&packets::EMPTY_EXTRA_DATA);
            }
        }
        return;
    };
    match form {
        StackForm::Wrapper | StackForm::Plain
        | StackForm::Instance2168 => {
            w.varint(wire.id as i64);
        }
        StackForm::DescriptorV2 | StackForm::Descriptor2168 => {
            w.lei16(wire.id);
        }
    }
    w.le16(wire.count.clamp(0, 0xFFFF) as u16);
    w.varuint(wire.meta as u64);
    match form {
        StackForm::Plain | StackForm::Instance2168 => {}
        StackForm::Wrapper => {
            w.bool(wire.stack_id != 0);
            if wire.stack_id != 0 {
                w.varint(packets::wire_stack_id(wire.stack_id));
            }
        }
        StackForm::DescriptorV2 => {
            w.bool(wire.stack_id != 0);
            if wire.stack_id != 0 {
                w.varuint(0); // ItemStackNetId variant
                w.varint(packets::wire_stack_id(wire.stack_id));
            }
        }
        StackForm::Descriptor2168 => {
            w.bool(wire.stack_id != 0);
            if wire.stack_id != 0 {
                w.varint(packets::wire_stack_id(wire.stack_id));
            }
        }
    }
    match form {
        StackForm::DescriptorV2 | StackForm::Descriptor2168 => {
            w.varuint(wire.block_runtime_id as u32 as u64);
        }
        _ => {
            w.varint(wire.block_runtime_id as i64);
        }
    }
    w.bytes(&item_stack_extra_bytes(&wire.extra_stack));
}

struct RawStack {
    id: i64,
    count: i32,
    meta: u32,
    stack_id: i64,
    extra: Vec<u8>,
}

fn read_raw_stack(r: &mut Reader, form: StackForm)
    -> Option<Option<RawStack>>
{
    let id = match form {
        StackForm::Wrapper | StackForm::Plain
        | StackForm::Instance2168 => r.varint32()? as i64,
        StackForm::DescriptorV2 | StackForm::Descriptor2168 => {
            r.lei16()? as i64
        }
    };
    if id == 0
        && matches!(form, StackForm::Wrapper | StackForm::Plain)
    {
        return Some(None);
    }
    let count = r.le16()? as i32;
    let meta = r.varuint32()?;
    let stack_id = match form {
        StackForm::Plain | StackForm::Instance2168 => 0,
        StackForm::Wrapper | StackForm::Descriptor2168 => {
            if r.bool()? {
                r.varint32()? as i64
            } else {
                0
            }
        }
        StackForm::DescriptorV2 => {
            if r.bool()? {
                let _variant = r.varuint32()?;
                r.varint32()? as i64
            } else {
                0
            }
        }
    };
    let _block_runtime = match form {
        StackForm::DescriptorV2 | StackForm::Descriptor2168 => {
            r.varuint32()? as i64
        }
        _ => r.varint32()? as i64,
    };
    let extra = r.bytes32()?.to_vec();
    if id == 0 || count <= 0 {
        return Some(None);
    }
    Some(Some(RawStack { id, count, meta, stack_id, extra }))
}

/// Raw client stack -> internal stack, identity-normalised:
/// assigned original ids and marked substitutes become the
/// marked substitute the server holds; marked native
/// originals (pale/bundle) become themselves again.
fn internal_stack(raw: RawStack) -> Option<ItemStack> {
    let tables = identity_tables();
    let id16 = i16::try_from(raw.id).ok()?;
    let assigned_original =
        tables.original_by_assigned_id.get(&id16).cloned();
    let native_name =
        registry().item_by_id.get(&id16).cloned();
    let temp_id = if let Some(original) = &assigned_original {
        let substitute = substitute_for(original)?;
        registry().item_by_name.get(&substitute).copied()?
    } else {
        native_name.as_ref()?;
        id16
    };
    // Reuse the native wrapper parser for strict extra-data
    // validation + can-place/can-destroy merge.
    let mut w = Writer::new();
    w.varint(temp_id as i64);
    w.le16(raw.count.clamp(0, 0xFFFF) as u16);
    w.varuint(raw.meta as u64);
    w.bool(raw.stack_id != 0);
    if raw.stack_id != 0 {
        w.varint(raw.stack_id);
    }
    w.varint(0); // block runtime recomputed on send
    w.varuint(raw.extra.len() as u64);
    w.bytes(&raw.extra);
    let bytes = w.finish();
    let mut reader = Reader::new(&bytes);
    let mut stack = read_item_wrapper(&mut reader).ok()??;
    stack.count = raw.count;
    stack.meta = raw.meta;
    if raw.stack_id != 0 {
        stack.stack_id = raw.stack_id;
    }
    if let Some(original) = assigned_original {
        let substitute = substitute_for(&original)?;
        stack.name = substitute;
        stack.meta = 0;
        stack.nbt = Some(merge_substitute_nbt(
            stack.nbt.as_deref(),
            &original,
        ));
        return Some(stack);
    }
    if let Some(original) =
        substitute_original_from_nbt(stack.nbt.as_deref())
    {
        if is_original(&original) {
            let substitute = substitute_for(&original)?;
            stack.name = substitute;
            stack.meta = 0;
            stack.nbt = Some(merge_substitute_nbt(
                stack.nbt.as_deref(),
                &original,
            ));
        } else if registry().item_by_name.contains_key(&original)
        {
            stack.name = original;
            stack.nbt =
                strip_substitute_nbt(stack.nbt.as_deref());
        }
    }
    Some(stack)
}

fn read_internal_stack(r: &mut Reader, form: StackForm)
    -> Option<Option<ItemStack>>
{
    match read_raw_stack(r, form)? {
        None => Some(None),
        Some(raw) => Some(Some(internal_stack(raw)?)),
    }
}

/// Internal stack encoded in native wrapper form (inbound
/// packet reconstruction for the native handlers).
fn native_stack_bytes(stack: Option<&ItemStack>) -> Vec<u8> {
    item_wrapper_bytes(stack)
}

// ---------------------------------------------------------------------------
// Per-version item registry + creative content
// ---------------------------------------------------------------------------

/// StartGame item list for protocols <= 766: native items
/// this client is assumed to know (pale/bundle filtered by
/// introduction). Post-native originals are never advertised
/// here; those clients see substitutes.
pub fn start_game_item_list_bytes(protocol: u32) -> Vec<u8> {
    let items: Vec<&(String, i16, bool)> = registry()
        .items
        .iter()
        .filter(|(name, _, _)| client_knows(protocol, name))
        .collect();
    let mut w = Writer::with_capacity(40_000);
    w.varuint(items.len() as u64);
    for (name, id, component) in items {
        w.string(name);
        w.lei16(*id);
        w.bool(*component);
    }
    w.finish()
}

/// ItemComponent / ItemRegistry (id 162) for protocols
/// >= 776: every native item plus post-native originals at
/// assigned ids, so a client that knows an original can be
/// sent it as itself. Clients that do not know an original
/// still receive its substitute stack.
pub fn item_registry_packet_for(protocol: u32)
    -> Option<Vec<u8>>
{
    if protocol < 776 {
        return None;
    }
    let tables = identity_tables();
    let mut w = Writer::with_capacity(48_000);
    w.packet(PK_ITEM_REGISTRY);
    w.varuint(
        (registry().items.len() + tables.originals.len()) as u64,
    );
    for (name, id, component) in &registry().items {
        w.string(name);
        w.lei16(*id);
        w.bool(*component);
        w.varint(0); // ItemVersion::Legacy
        w.bytes(EMPTY_NBT);
    }
    for (original, _) in &tables.originals {
        w.string(original);
        w.lei16(assigned_item_id(original).unwrap_or(0));
        w.bool(false);
        w.varint(0);
        w.bytes(EMPTY_NBT);
    }
    Some(w.finish())
}

/// CreativeContent in this protocol's shape, entry ids and
/// order identical to native so CreativeCreate echoes map to
/// the same server template. Substitute entries carry the
/// original's real name (or the original itself when the
/// client knows it).
pub fn creative_content_packet_for(protocol: u32) -> Vec<u8> {
    if protocol == NATIVE_PROTOCOL {
        return packets::creative_content_packet();
    }
    let items = creative_items();
    let form = stack_form_creative(protocol);
    let mut w = Writer::with_capacity(64_000);
    w.packet(PK_CREATIVE_CONTENT);
    if protocol < 776 {
        w.varuint(packets::creative_menu().len() as u64);
        for &(i, _) in packets::creative_menu() {
            let stack = &items[i];
            w.varuint(i as u64 + 1);
            let mut one = stack.clone();
            one.count = 1;
            write_wire_stack(&mut w, protocol, Some(&one), form);
        }
        return w.finish();
    }
    // Grouped form: four category groups. Group names/icons
    // are plain category labels (no native group table ships
    // in-tree; labelled unverified in the matrix).
    const GROUPS: [(&str, &str); 4] = [
        ("Construction", "minecraft:oak_planks"),
        ("Nature", "minecraft:oak_sapling"),
        ("Equipment", "minecraft:diamond_sword"),
        ("Items", "minecraft:apple"),
    ];
    w.varuint(GROUPS.len() as u64);
    for (index, (name, icon)) in GROUPS.iter().enumerate() {
        if protocol >= 2168 {
            w.u8(index as u8 + 1);
        } else {
            w.lei32(index as i32 + 1);
        }
        w.string(name);
        let icon_stack = ItemStack::new(icon.to_string(), 1, 0);
        write_wire_stack(
            &mut w,
            protocol,
            Some(&icon_stack),
            form,
        );
    }
    w.varuint(packets::creative_menu().len() as u64);
    for &(i, group) in packets::creative_menu() {
        let stack = &items[i];
        let entry_id = i as u64 + 1;
        w.varuint(entry_id);
        let mut one = stack.clone();
        one.count = 1;
        write_wire_stack(&mut w, protocol, Some(&one), form);
        w.varuint(group as u64);
    }
    w.finish()
}

// ---------------------------------------------------------------------------
// Outbound translation (native packet -> client packet)
// ---------------------------------------------------------------------------

fn packet_id_and_payload(packet: &[u8])
    -> Option<(u64, usize)>
{
    let mut r = Reader::new(packet);
    let (pid, sender, target) = r.packet_header()?;
    if sender != 0 || target != 0 {
        return None;
    }
    Some((pid as u64, r.pos))
}

fn read_block_pos_for(
    r: &mut Reader,
    protocol: u32,
) -> Option<(i32, i32, i32)> {
    if protocol >= 944 {
        r.signed_block_pos()
    } else {
        r.block_pos()
    }
}

fn write_block_pos_for(
    w: &mut Writer,
    protocol: u32,
    pos: (i32, i32, i32),
) {
    if protocol >= 944 {
        w.signed_block_pos(pos.0, pos.1, pos.2);
    } else {
        w.block_pos(pos.0, pos.1, pos.2);
    }
}

/// Native block-pos packet prefix rewritten for the client:
/// parse `count` native (unsigned-y) positions at the payload
/// start (after an optional fixed prefix the caller copies),
/// re-encode with the client's y encoding, copy the rest.
fn translate_block_positions(
    protocol: u32,
    packet: &[u8],
    payload_at: usize,
    prefix_len: usize,
    count: usize,
) -> Option<Vec<u8>> {
    if protocol < 944 {
        return Some(packet.to_vec());
    }
    let mut r = Reader::new(packet);
    r.pos = payload_at + prefix_len;
    let mut positions = Vec::new();
    for _ in 0..count {
        positions.push(r.block_pos()?);
    }
    let mut w = Writer::with_capacity(packet.len() + 8);
    w.bytes(&packet[..payload_at + prefix_len]);
    for pos in positions {
        write_block_pos_for(&mut w, protocol, pos);
    }
    w.bytes(&packet[r.pos..]);
    Some(w.finish())
}

/// Returns whether any palette value changed.
fn translate_paletted_storage(
    r: &mut Reader,
    out: &mut Vec<u8>,
    protocol: u32,
    biome: bool,
) -> Option<bool> {
    let header = r.u8()?;
    out.push(header);
    let bits = header >> 1;
    if bits == 0 {
        let value = r.varint32()?;
        let mapped = if biome {
            biome_for_client(protocol, value)
        } else {
            block_hash_for_client(protocol, value)
        };
        let mut w = Writer::new();
        w.varint(mapped as i64);
        out.extend_from_slice(&w.finish());
        return Some(mapped != value);
    }
    if bits > 16 {
        return None;
    }
    let values_per_word = 32 / bits as usize;
    let word_count = 4096usize.div_ceil(values_per_word);
    let words = r.bytes(word_count * 4)?;
    out.extend_from_slice(words);
    // Palette length is a zigzag varint on the wire
    // (worldgen::paletted_storage_into), not a varuint:
    // reading it as varuint desynced every non-uniform
    // storage and dropped the whole chunk.
    let palette_count = r.varint32()?;
    if !(0..=4096).contains(&palette_count) {
        return None;
    }
    let palette_count = palette_count as usize;
    let mut w = Writer::new();
    w.varint(palette_count as i64);
    let mut changed = false;
    for _ in 0..palette_count {
        let value = r.varint32()?;
        let mapped = if biome {
            biome_for_client(protocol, value)
        } else {
            block_hash_for_client(protocol, value)
        };
        changed |= mapped != value;
        w.varint(mapped as i64);
    }
    out.extend_from_slice(&w.finish());
    Some(changed)
}

fn translate_level_chunk<'a>(
    protocol: u32,
    packet: &'a [u8],
    payload_at: usize,
) -> Option<std::borrow::Cow<'a, [u8]>> {
    let mut r = Reader::new(packet);
    r.pos = payload_at;
    let cx = r.varint32()?;
    let cz = r.varint32()?;
    let dimension = r.varint32()?;
    let sub_count = r.varuint32()? as usize;
    let cache = r.bool()?;
    let payload_len = r.varuint32()? as usize;
    let payload_start = r.pos;
    if payload_start + payload_len > packet.len() {
        return None;
    }
    let payload = &packet[payload_start..payload_start + payload_len];
    let mut pr = Reader::new(payload);
    let mut changed = protocol >= 2168;
    let mut out_payload: Vec<u8> =
        Vec::with_capacity(payload.len());
    for _ in 0..sub_count {
        let version = pr.u8()?;
        out_payload.push(version);
        if version != 8 && version != 9 {
            return None;
        }
        let layers = pr.u8()?;
        out_payload.push(layers);
        if version == 9 {
            out_payload.push(pr.u8()?); // subchunk index
        }
        for _ in 0..layers {
            changed |= translate_paletted_storage(
                &mut pr,
                &mut out_payload,
                protocol,
                false,
            )?;
        }
    }
    let biome_subs = match dimension {
        1 => 8,
        2 => 16,
        _ => 24,
    };
    for _ in 0..biome_subs {
        changed |= translate_paletted_storage(
            &mut pr,
            &mut out_payload,
            protocol,
            true,
        )?;
    }
    if !changed {
        // No substitute/upgrade hash in any palette and the
        // header shape is native: zero-copy pass-through.
        // This is the common native-session chunk.
        return Some(std::borrow::Cow::Borrowed(packet));
    }
    // Border byte + block-entity tail ride verbatim.
    out_payload.extend_from_slice(&payload[pr.pos..]);
    let mut w = Writer::with_capacity(out_payload.len() + 24);
    w.packet(PK_LEVEL_CHUNK);
    w.varint(cx as i64);
    w.varint(cz as i64);
    w.varint(dimension as i64);
    w.varuint(sub_count as u64);
    if protocol >= 2168 {
        w.bool(false); // optional subchunk limit: absent
    }
    w.bool(cache);
    if protocol >= 2168 {
        // >=2168 always carries the cache-blob list after
        // cache_enabled (empty here: native never sends
        // blobs); without it the client reads the chunk
        // payload itself as blob hashes and the packet
        // runs off the end.
        w.varuint(0); // cache blobs
    }
    w.varuint(out_payload.len() as u64);
    w.bytes(&out_payload);
    if protocol >= 2225 {
        w.bool(false); // is client biome update
    }
    Some(std::borrow::Cow::Owned(w.finish()))
}

fn translate_update_block<'a>(
    protocol: u32,
    packet: &'a [u8],
    payload_at: usize,
) -> Option<std::borrow::Cow<'a, [u8]>> {
    let mut r = Reader::new(packet);
    r.pos = payload_at;
    let pos = r.block_pos()?;
    let runtime = r.varuint32()? as i32;
    let mapped = block_hash_for_client(protocol, runtime);
    if mapped == runtime && protocol < 944 {
        return Some(std::borrow::Cow::Borrowed(packet));
    }
    let mut w = Writer::with_capacity(packet.len() + 8);
    w.packet(PK_UPDATE_BLOCK);
    write_block_pos_for(&mut w, protocol, pos);
    w.varuint(mapped as u32 as u64);
    w.bytes(&packet[r.pos..]); // flags + data layer
    Some(std::borrow::Cow::Owned(w.finish()))
}

fn translate_level_event<'a>(
    protocol: u32,
    packet: &'a [u8],
    payload_at: usize,
) -> Option<std::borrow::Cow<'a, [u8]>> {
    let mut r = Reader::new(packet);
    r.pos = payload_at;
    let event = r.varint32()?;
    if event != 2001 && event != 2014 {
        return Some(std::borrow::Cow::Borrowed(packet));
    }
    let pos = r.bytes(12)?.to_vec();
    let data = r.varint32()?;
    let mapped = if event == 2001 {
        block_hash_for_client(protocol, data)
    } else {
        let runtime = data & 0xFF_FFFF;
        let face = data & !0xFF_FFFF;
        (block_hash_for_client(protocol, runtime) & 0xFF_FFFF)
            | face
    };
    if mapped == data {
        return Some(std::borrow::Cow::Borrowed(packet));
    }
    let mut w = Writer::new();
    w.packet(PK_LEVEL_EVENT);
    w.varint(event as i64);
    w.bytes(&pos);
    w.varint(mapped as i64);
    w.bytes(&packet[r.pos..]);
    Some(std::borrow::Cow::Owned(w.finish()))
}

/// Native full-container-name (container byte + optional
/// dynamic id) parsed from a native packet.
fn read_native_container_name(r: &mut Reader)
    -> Option<(u8, Option<u32>)>
{
    let container = r.u8()?;
    let dynamic = if r.bool()? {
        let b = r.bytes(4)?;
        Some(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    } else {
        None
    };
    Some((container, dynamic))
}

fn write_container_name_for(
    w: &mut Writer,
    protocol: u32,
    container: u8,
    dynamic: Option<u32>,
) {
    w.u8(container);
    if protocol == 712 {
        // FullContainerName at 712: dynamic id is a plain
        // lei32, always present.
        w.lei32(dynamic.unwrap_or(0) as i32);
    } else if protocol >= 729 {
        w.bool(dynamic.is_some());
        if let Some(id) = dynamic {
            w.le32(id);
        }
    }
    // <712 packets carry the container byte alone.
}

fn translate_inventory_content(
    protocol: u32,
    packet: &[u8],
    payload_at: usize,
) -> Option<Vec<u8>> {
    let mut r = Reader::new(packet);
    r.pos = payload_at;
    let window = r.varuint32()?;
    let count = r.varuint32()? as usize;
    if count > 512 {
        return None;
    }
    let mut stacks = Vec::with_capacity(count);
    for _ in 0..count {
        stacks.push(read_internal_stack(
            &mut r,
            StackForm::Wrapper,
        )?);
    }
    let (container, dynamic) = read_native_container_name(&mut r)?;
    let storage = read_internal_stack(&mut r, StackForm::Wrapper)?;
    let form = stack_form_inventory_content(protocol);
    let mut w = Writer::with_capacity(packet.len() + 64);
    w.packet(PK_INVENTORY_CONTENT);
    w.varuint(window as u64);
    w.varuint(stacks.len() as u64);
    for stack in &stacks {
        write_wire_stack(&mut w, protocol, stack.as_ref(), form);
    }
    if protocol <= 686 {
        // 685/686: window + slots only.
        return Some(w.finish());
    }
    if protocol == 712 {
        w.varint(dynamic.unwrap_or(0) as i64);
        return Some(w.finish());
    }
    write_container_name_for(&mut w, protocol, container, dynamic);
    if protocol == 729 {
        w.varuint(if container == 63 {
            stacks.len() as u64
        } else {
            0
        });
        return Some(w.finish());
    }
    write_wire_stack(&mut w, protocol, storage.as_ref(), form);
    Some(w.finish())
}

fn translate_inventory_slot(
    protocol: u32,
    packet: &[u8],
    payload_at: usize,
) -> Option<Vec<u8>> {
    let mut r = Reader::new(packet);
    r.pos = payload_at;
    let window = r.varuint32()?;
    let slot = r.varuint32()?;
    let (container, dynamic) = read_native_container_name(&mut r)?;
    let storage = read_internal_stack(&mut r, StackForm::Wrapper)?;
    let stack = read_internal_stack(&mut r, StackForm::Wrapper)?;
    let form = stack_form_inventory_slot(protocol);
    let mut w = Writer::with_capacity(packet.len() + 32);
    w.packet(PK_INVENTORY_SLOT);
    if protocol <= 686 {
        // Container id enum byte + slot + item.
        w.u8(container);
        w.varuint(slot as u64);
        write_wire_stack(&mut w, protocol, stack.as_ref(), form);
        return Some(w.finish());
    }
    if protocol == 712 {
        w.varint(container as i64);
        w.varuint(slot as u64);
        w.varint(dynamic.unwrap_or(0) as i64);
        write_wire_stack(&mut w, protocol, stack.as_ref(), form);
        return Some(w.finish());
    }
    if protocol == 729 {
        w.varuint(container as u64);
        w.varuint(slot as u64);
        write_container_name_for(
            &mut w, protocol, container, dynamic,
        );
        w.varuint(0); // dynamic container size
        write_wire_stack(&mut w, protocol, stack.as_ref(), form);
        return Some(w.finish());
    }
    if protocol >= 975 {
        w.varuint(container as u64);
        w.varuint(slot as u64);
        w.bool(true);
        write_container_name_for(
            &mut w, protocol, container, dynamic,
        );
        w.bool(true);
        write_wire_stack(&mut w, protocol, storage.as_ref(), form);
        write_wire_stack(&mut w, protocol, stack.as_ref(), form);
        return Some(w.finish());
    }
    // 748..=944 native shape, stacks re-encoded for identity.
    w.varuint(window as u64);
    w.varuint(slot as u64);
    write_container_name_for(&mut w, protocol, container, dynamic);
    write_wire_stack(&mut w, protocol, storage.as_ref(), form);
    write_wire_stack(&mut w, protocol, stack.as_ref(), form);
    Some(w.finish())
}

fn translate_mob_equipment(
    protocol: u32,
    packet: &[u8],
    payload_at: usize,
) -> Option<Vec<u8>> {
    let mut r = Reader::new(packet);
    r.pos = payload_at;
    let runtime = r.varuint()?;
    let stack = read_internal_stack(&mut r, StackForm::Wrapper)?;
    let tail = packet[r.pos..].to_vec();
    let mut w = Writer::new();
    w.packet(PK_MOB_EQUIPMENT);
    w.varuint(runtime);
    write_wire_stack(
        &mut w,
        protocol,
        stack.as_ref(),
        stack_form_mob_equipment(protocol),
    );
    w.bytes(&tail);
    Some(w.finish())
}

fn translate_mob_armor(
    protocol: u32,
    packet: &[u8],
    payload_at: usize,
) -> Option<Vec<u8>> {
    let mut r = Reader::new(packet);
    r.pos = payload_at;
    let runtime = r.varuint()?;
    let mut stacks = Vec::new();
    for _ in 0..5 {
        stacks.push(read_internal_stack(
            &mut r,
            StackForm::Wrapper,
        )?);
    }
    let mut w = Writer::new();
    w.packet(PK_MOB_ARMOR_EQUIPMENT);
    w.varuint(runtime);
    for stack in &stacks {
        write_wire_stack(
            &mut w,
            protocol,
            stack.as_ref(),
            stack_form_mob_armor(protocol),
        );
    }
    w.bytes(&packet[r.pos..]);
    Some(w.finish())
}

fn translate_add_item_actor(
    protocol: u32,
    packet: &[u8],
    payload_at: usize,
) -> Option<Vec<u8>> {
    let mut r = Reader::new(packet);
    r.pos = payload_at;
    let unique = r.varint()?;
    let runtime = r.varuint()?;
    let stack = read_internal_stack(&mut r, StackForm::Wrapper)?;
    let mut w = Writer::new();
    w.packet(PK_ADD_ITEM_ACTOR);
    w.varint(unique);
    w.varuint(runtime);
    write_wire_stack(
        &mut w,
        protocol,
        stack.as_ref(),
        stack_form_equipment(protocol),
    );
    if protocol < 2168 {
        w.bytes(&packet[r.pos..]);
        return Some(w.finish());
    }
    // Tail: position + velocity vec3s, entity metadata
    // (>=2168 entry shape), from-fishing bool.
    w.bytes(r.bytes(12 + 12)?);
    copy_entity_metadata(protocol, &mut r, &mut w)?;
    w.bytes(&packet[r.pos..]);
    Some(w.finish())
}

/// AbilityData (UpdateAbilities body, also embedded in
/// AddPlayer) rewritten from the native 766 layer shape to
/// the >=776 shape: protocol 776 added a vertical fly speed
/// float between the horizontal fly speed and the walk speed
/// of every layer (AbilitiesIndex 19), so a native layer is
/// four bytes short for those clients and the whole packet
/// is rejected as malformed. Reads the native form from `r`
/// and writes the client form to `w`; `None` on any shape
/// this does not recognise (drop, never forward by guess).
fn translate_ability_data(
    r: &mut Reader,
    w: &mut Writer,
) -> Option<()> {
    // lei64 unique id, player/command permission bytes.
    w.bytes(r.bytes(8 + 1 + 1)?);
    let layers = r.u8()?;
    w.u8(layers);
    for _ in 0..layers {
        // le16 layer type, le32 abilities set, le32 values,
        // lef32 fly speed, lef32 walk speed (native).
        let layer = r.bytes(2 + 4 + 4 + 4 + 4)?;
        let set = u32::from_le_bytes([
            layer[2], layer[3], layer[4], layer[5],
        ]) | (1 << 19); // vertical fly speed is set
        w.bytes(&layer[..2]);
        w.le32(set);
        w.bytes(&layer[6..14]); // values + fly speed
        w.lef32(1.0); // base vertical fly speed
        w.bytes(&layer[14..18]); // walk speed
    }
    Some(())
}

/// Copy one native entity-metadata map (varuint count, then
/// key/type/value entries) from `r` to `w` in this client's
/// shape. >=2168 entries carry the type id twice: varuint
/// then a raw u8 of the same value; forwarding the native
/// single-id entry desyncs every following entry and the
/// client rejects the packet. Compound-tag values are not
/// copied: the native metadata never emits them, and
/// guessing an NBT length here would risk forwarding a
/// malformed packet.
fn copy_entity_metadata(
    protocol: u32,
    r: &mut Reader,
    w: &mut Writer,
) -> Option<()> {
    let count = r.varuint()?;
    if count > 256 {
        return None;
    }
    w.varuint(count);
    for _ in 0..count {
        let key = r.varuint()?;
        let kind = r.varuint()?;
        w.varuint(key);
        w.varuint(kind);
        if protocol >= 2168 {
            w.u8(kind as u8);
        }
        match kind {
            0 => { w.bytes(r.bytes(1)?); } // byte
            1 => { w.bytes(r.bytes(2)?); } // int16 LE
            2 => { w.varint(r.varint()?); } // varint32
            3 => { w.bytes(r.bytes(4)?); } // float32 LE
            4 => { w.string(&r.string()?); } // string
            6 => {
                let pos = r.block_pos()?;
                write_block_pos_for(w, protocol, pos);
            } // block position
            7 => { w.varint(r.varint()?); } // varint64
            8 => { w.bytes(r.bytes(12)?); } // vec3
            _ => return None,
        }
    }
    Some(())
}

/// ItemStackResponse (id 148) at 2168+: each entry's
/// container list became optional (2168 double-optional,
/// 2193 single optional), slot net ids became optional
/// the same way, and the custom name became a redactable
/// string (name + optional filtered name). Forwarding
/// the native entry shape desyncs every response.
fn translate_item_stack_response(
    protocol: u32,
    packet: &[u8],
    payload_at: usize,
) -> Option<Vec<u8>> {
    if protocol < 2168 {
        return Some(packet.to_vec());
    }
    let mut r = Reader::new(packet);
    r.pos = payload_at;
    let entries = r.varuint()?;
    if entries > 256 {
        return None;
    }
    let mut w = Writer::with_capacity(packet.len() + 32);
    w.packet(PK_ITEM_STACK_RESPONSE);
    w.varuint(entries);
    for _ in 0..entries {
        let result = r.u8()?;
        let request_id = r.varint32()?;
        w.u8(result);
        w.varint(request_id as i64);
        if result != 0 {
            // No container info on failure; the optional
            // itself is still on the wire.
            w.bool(false);
            continue;
        }
        if protocol >= 2193 {
            w.bool(true);
        } else {
            w.bool(true);
            w.bool(true);
        }
        let containers = r.varuint()?;
        if containers > 256 {
            return None;
        }
        w.varuint(containers);
        for _ in 0..containers {
            let (container, dynamic) =
                read_native_container_name(&mut r)?;
            write_container_name_for(
                &mut w, protocol, container, dynamic,
            );
            let slots = r.varuint()?;
            if slots > 512 {
                return None;
            }
            w.varuint(slots);
            for _ in 0..slots {
                let head = r.bytes(3)?.to_vec();
                let net_id = r.varint32()?;
                let custom = r.string()?;
                let filtered = r.string()?;
                let durability = r.varint32()?;
                w.bytes(&head);
                if protocol >= 2193 {
                    w.bool(true);
                } else {
                    w.bool(true);
                    w.bool(true);
                }
                w.varint(net_id as i64);
                w.string(&custom);
                w.bool(!filtered.is_empty());
                if !filtered.is_empty() {
                    w.string(&filtered);
                }
                w.varint(durability as i64);
            }
        }
    }
    if r.pos != packet.len() {
        return None;
    }
    Some(w.finish())
}

/// UpdateAttributes (id 29): 729 added default-min and
/// default-max floats to every attribute entry. Older
/// clients get those eight bytes stripped per entry;
/// forwarding the native entry desyncs the list.
fn translate_update_attributes(
    protocol: u32,
    packet: &[u8],
    payload_at: usize,
) -> Option<Vec<u8>> {
    if protocol >= 729 {
        return Some(packet.to_vec());
    }
    let mut r = Reader::new(packet);
    r.pos = payload_at;
    let runtime = r.varuint()?;
    let count = r.varuint()?;
    if count > 256 {
        return None;
    }
    let mut w = Writer::with_capacity(packet.len());
    w.packet(PK_UPDATE_ATTRIBUTES);
    w.varuint(runtime);
    w.varuint(count);
    for _ in 0..count {
        // min, max, current (kept); default-min,
        // default-max (729+, stripped); default (kept).
        let head = r.bytes(12)?.to_vec();
        r.bytes(8)?;
        let default = r.bytes(4)?.to_vec();
        let name = r.string()?;
        let modifiers = r.varuint()?;
        if modifiers > 256 {
            return None;
        }
        w.bytes(&head);
        w.bytes(&default);
        w.string(&name);
        w.varuint(modifiers);
        for _ in 0..modifiers {
            let id = r.string()?;
            let mod_name = r.string()?;
            // amount f32, operation lei32, operand lei32,
            // serializable bool: unchanged across families.
            let tail = r.bytes(4 + 4 + 4 + 1)?.to_vec();
            w.string(&id);
            w.string(&mod_name);
            w.bytes(&tail);
        }
    }
    w.bytes(&packet[r.pos..]); // tick
    Some(w.finish())
}

fn translate_add_player(
    protocol: u32,
    packet: &[u8],
    payload_at: usize,
) -> Option<Vec<u8>> {
    if protocol >= 2225 {
        return None; // passenger data insertion unverified
    }
    let mut r = Reader::new(packet);
    r.pos = payload_at;
    let uuid = r.bytes(16)?.to_vec();
    let username = r.string()?;
    let runtime = r.varuint()?;
    let platform = r.string()?;
    let fixed = r.bytes(12 + 12 + 12)?.to_vec();
    let held = read_internal_stack(&mut r, StackForm::Wrapper)?;
    let mut w = Writer::with_capacity(packet.len() + 32);
    w.packet(PK_ADD_PLAYER);
    w.bytes(&uuid);
    w.string(&username);
    w.varuint(runtime);
    w.string(&platform);
    w.bytes(&fixed);
    write_wire_stack(
        &mut w,
        protocol,
        held.as_ref(),
        stack_form_equipment(protocol),
    );
    if protocol < 776 {
        w.bytes(&packet[r.pos..]);
        return Some(w.finish());
    }
    // Tail: varint game type, entity metadata, property
    // sync counts, embedded AbilityData, then links /
    // platform. The AbilityData layers need the >=776
    // vertical fly speed (see translate_ability_data); the
    // rest is copied verbatim once located.
    let gamemode = r.varint()?;
    w.varint(gamemode);
    copy_entity_metadata(protocol, &mut r, &mut w)?;
    // PropertySyncData: int count + entries, float count +
    // entries. The native encoder sends both empty; parse
    // the counts anyway so a future non-empty form is
    // dropped instead of desyncing the AbilityData offset.
    if r.varuint()? != 0 || r.varuint()? != 0 {
        return None;
    }
    w.varuint(0);
    w.varuint(0);
    translate_ability_data(&mut r, &mut w)?;
    w.bytes(&packet[r.pos..]);
    Some(w.finish())
}

/// SetActorData: runtime id, entity metadata, then the
/// synced-property counts and tick verbatim. Only the
/// >=2168 metadata entry shape differs from native.
fn translate_set_actor_data(
    protocol: u32,
    packet: &[u8],
    payload_at: usize,
) -> Option<Vec<u8>> {
    if protocol < 2168 {
        return Some(packet.to_vec());
    }
    let mut r = Reader::new(packet);
    r.pos = payload_at;
    let runtime = r.varuint()?;
    let mut w = Writer::with_capacity(packet.len() + 16);
    w.packet(PK_SET_ACTOR_DATA);
    w.varuint(runtime);
    copy_entity_metadata(protocol, &mut r, &mut w)?;
    w.bytes(&packet[r.pos..]);
    Some(w.finish())
}

/// AddActor for >=2168: native shape with the metadata map
/// rewritten to the >=2168 entry shape; 2225 also gains the
/// trailing optional passenger-of-block byte. Below 2168
/// the native packet is already the client shape.
fn translate_add_actor(
    protocol: u32,
    packet: &[u8],
    payload_at: usize,
) -> Option<Vec<u8>> {
    if protocol < 2168 {
        return Some(packet.to_vec());
    }
    let mut r = Reader::new(packet);
    r.pos = payload_at;
    let unique = r.varint()?;
    let runtime = r.varuint()?;
    let kind = r.string()?;
    // Position, velocity, pitch/yaw/head-yaw/body-yaw.
    let fixed = r.bytes(12 + 12 + 16)?.to_vec();
    let attributes = r.varuint()?;
    if attributes > 64 {
        return None;
    }
    let mut w = Writer::with_capacity(packet.len() + 16);
    w.packet(PK_ADD_ACTOR);
    w.varint(unique);
    w.varuint(runtime);
    w.string(&kind);
    w.bytes(&fixed);
    w.varuint(attributes);
    for _ in 0..attributes {
        w.string(&r.string()?);
        w.bytes(r.bytes(12)?); // min / current / max
    }
    copy_entity_metadata(protocol, &mut r, &mut w)?;
    w.bytes(&packet[r.pos..]); // synced props + links
    if protocol >= 2225 {
        w.bool(false); // optional passenger-of-block: absent
    }
    Some(w.finish())
}

/// CorrectPlayerMovePrediction: >=827 inserts a rotation
/// vec2 and an optional vehicle angular velocity between
/// velocity and on-ground; the native packet is nine bytes
/// short for those clients.
fn translate_correct_player_move_prediction(
    protocol: u32,
    packet: &[u8],
    payload_at: usize,
) -> Option<Vec<u8>> {
    if protocol < 827 {
        return Some(packet.to_vec());
    }
    let mut r = Reader::new(packet);
    r.pos = payload_at;
    let prediction_type = r.u8()?;
    let fixed = r.bytes(12 + 12)?.to_vec(); // position + velocity
    let mut w = Writer::with_capacity(packet.len() + 9);
    w.packet(PK_CORRECT_PLAYER_MOVE_PREDICTION);
    w.u8(prediction_type);
    w.bytes(&fixed);
    w.lef32(0.0); // rotation pitch
    w.lef32(0.0); // rotation yaw
    w.bool(false); // vehicle angular velocity: absent
    w.bytes(&packet[r.pos..]); // on-ground + tick
    Some(w.finish())
}

fn translate_text_outbound(
    protocol: u32,
    packet: &[u8],
    payload_at: usize,
) -> Option<Vec<u8>> {
    if protocol < 898 {
        return Some(packet.to_vec());
    }
    let mut r = Reader::new(packet);
    r.pos = payload_at;
    let text_type = r.u8()?;
    let localize = r.bool()?;
    let source = if matches!(text_type, 1 | 7 | 8) {
        Some(r.string()?)
    } else {
        None
    };
    let message = r.string()?;
    let mut parameters = Vec::new();
    if matches!(text_type, 2 | 3 | 4) && r.remaining() > 0 {
        let count = r.varuint32()? as usize;
        if count > 64 {
            return None;
        }
        for _ in 0..count {
            parameters.push(r.string()?);
        }
    }
    let tail = |r: &mut Reader| -> Option<String> {
        if r.remaining() > 0 {
            r.string()
        } else {
            Some(String::new())
        }
    };
    let xuid = tail(&mut r)?;
    let platform = tail(&mut r)?;
    let filtered = tail(&mut r)?;
    // >=898 shape: localize, then the type discriminant
    // (898 alone; >=924 a category byte before it: chat-like
    // 1, translate-like 2, everything else 0), variant
    // fields, xuid, platform, optional filtered message.
    let category: u8 = match text_type {
        1 | 7 | 8 => 1,
        2 | 3 | 4 => 2,
        _ => 0,
    };
    let mut w = Writer::new();
    w.packet(PK_TEXT);
    w.bool(localize);
    if protocol >= 924 {
        w.u8(category);
    }
    w.u8(text_type);
    if category == 1 {
        w.string(source.as_deref().unwrap_or(""));
    }
    w.string(&message);
    if category == 2 {
        w.varuint(parameters.len() as u64);
        for param in &parameters {
            w.string(param);
        }
    }
    w.string(&xuid);
    w.string(&platform);
    w.bool(!filtered.is_empty());
    if !filtered.is_empty() {
        w.string(&filtered);
    }
    Some(w.finish())
}

fn translate_game_rules_changed(
    protocol: u32,
    packet: &[u8],
    payload_at: usize,
) -> Option<Vec<u8>> {
    if protocol < 844 {
        return Some(packet.to_vec());
    }
    let mut r = Reader::new(packet);
    r.pos = payload_at;
    let count = r.varuint32()? as usize;
    if count > 256 {
        return None;
    }
    let mut w = Writer::new();
    w.packet(PK_GAME_RULES_CHANGED);
    w.varuint(count as u64);
    for _ in 0..count {
        let name = r.string()?;
        let modifiable = r.bool()?;
        let rule_type = r.varuint32()?;
        w.string(&name);
        w.bool(modifiable);
        w.varuint(rule_type as u64);
        match rule_type {
            1 => {
                w.bool(r.bool()?);
            }
            2 => {
                let value = r.varuint32()? as i32;
                if protocol >= 2168 {
                    w.lei32(value);
                } else {
                    w.varint(value as i64);
                }
            }
            _ => return None,
        }
    }
    Some(w.finish())
}

fn translate_animate(
    protocol: u32,
    packet: &[u8],
    payload_at: usize,
) -> Option<Vec<u8>> {
    let mut r = Reader::new(packet);
    r.pos = payload_at;
    let action = r.varint32()?;
    let runtime = r.varuint()?;
    let rowing = matches!(action, 128 | 129);
    let data = if rowing {
        let b = r.bytes(4)?;
        f32::from_le_bytes([b[0], b[1], b[2], b[3]])
    } else {
        0.0
    };
    let mut w = Writer::new();
    w.packet(PK_ANIMATE);
    w.varint(action as i64);
    w.varuint(runtime);
    if protocol >= 859 || rowing {
        w.lef32(data);
    }
    if protocol >= 898 {
        w.bool(false); // optional swing source: absent
    }
    if protocol >= 2225 {
        w.u8(0); // hand
    }
    Some(w.finish())
}

fn translate_move_player_outbound(
    protocol: u32,
    packet: &[u8],
    payload_at: usize,
) -> Option<Vec<u8>> {
    if protocol < 2168 {
        return Some(packet.to_vec());
    }
    let mut r = Reader::new(packet);
    r.pos = payload_at;
    let _runtime = r.varuint()?;
    r.bytes(12 + 12)?; // position + rotation
    let mode = r.u8()?;
    r.bool()?;
    let _riding = r.varuint()?;
    if mode == 2 {
        r.bytes(8)?; // teleport cause + item
    }
    let tick_at = r.pos;
    let mut w = Writer::with_capacity(packet.len() + 1);
    w.bytes(&packet[..tick_at]);
    w.bool(false); // optional teleport data: absent
    w.bytes(&packet[tick_at..]);
    Some(w.finish())
}

/// Outbound translation entry point, called from
/// `Player::send_batch_shared` for every packet. Native
/// sessions still get chunk/update substitute hashing (newer
/// blocks in the world are unknown to 766 too); everything
/// else native passes byte-identical. `None` drops the
/// packet for this client.
pub fn translate_outbound<'a>(
    adapter: &SessionAdapter,
    packet: &'a [u8],
) -> Option<std::borrow::Cow<'a, [u8]>> {
    let protocol = adapter.protocol();
    let (pid, payload_at) = packet_id_and_payload(packet)?;
    if adapter.is_native() {
        return match pid {
            PK_LEVEL_CHUNK => {
                translate_level_chunk(protocol, packet, payload_at)
                    .or_else(|| Some(std::borrow::Cow::Borrowed(packet)))
            }
            PK_UPDATE_BLOCK => {
                translate_update_block(protocol, packet, payload_at)
                    .or_else(|| Some(std::borrow::Cow::Borrowed(packet)))
            }
            PK_LEVEL_EVENT => {
                translate_level_event(protocol, packet, payload_at)
                    .or_else(|| Some(std::borrow::Cow::Borrowed(packet)))
            }
            _ => Some(std::borrow::Cow::Borrowed(packet)),
        };
    }
    match pid {
        // Join packets already encoded per protocol, and
        // packets whose shape is version-stable here.
        PK_PLAY_STATUS | PK_DISCONNECT | PK_RESOURCE_PACKS_INFO
        | PK_RESOURCE_PACK_STACK | PK_START_GAME
        | PK_CHUNK_RADIUS_UPDATED | PK_NETWORK_SETTINGS
        | PK_ITEM_REGISTRY | 337 => Some(std::borrow::Cow::Borrowed(packet)),
        PK_CREATIVE_CONTENT => {
            Some(std::borrow::Cow::Owned(creative_content_packet_for(protocol)))
        }
        PK_LEVEL_CHUNK => {
            translate_level_chunk(protocol, packet, payload_at)
        }
        PK_UPDATE_BLOCK => {
            translate_update_block(protocol, packet, payload_at)
        }
        PK_LEVEL_EVENT => {
            translate_level_event(protocol, packet, payload_at)
        }
        PK_INVENTORY_CONTENT => {
            translate_inventory_content(protocol, packet, payload_at).map(std::borrow::Cow::Owned)
        }
        PK_INVENTORY_SLOT => {
            translate_inventory_slot(protocol, packet, payload_at).map(std::borrow::Cow::Owned)
        }
        PK_MOB_EQUIPMENT => {
            translate_mob_equipment(protocol, packet, payload_at).map(std::borrow::Cow::Owned)
        }
        PK_MOB_ARMOR_EQUIPMENT => {
            translate_mob_armor(protocol, packet, payload_at).map(std::borrow::Cow::Owned)
        }
        PK_ADD_ITEM_ACTOR => {
            translate_add_item_actor(protocol, packet, payload_at).map(std::borrow::Cow::Owned)
        }
        PK_ADD_PLAYER => {
            translate_add_player(protocol, packet, payload_at).map(std::borrow::Cow::Owned)
        }
        PK_ADD_ACTOR => {
            translate_add_actor(protocol, packet, payload_at)
                .map(std::borrow::Cow::Owned)
        }
        PK_SET_ACTOR_DATA => {
            translate_set_actor_data(protocol, packet, payload_at)
                .map(std::borrow::Cow::Owned)
        }
        PK_CORRECT_PLAYER_MOVE_PREDICTION => {
            translate_correct_player_move_prediction(
                protocol, packet, payload_at,
            )
            .map(std::borrow::Cow::Owned)
        }
        PK_ITEM_STACK_RESPONSE => {
            translate_item_stack_response(
                protocol, packet, payload_at,
            )
            .map(std::borrow::Cow::Owned)
        }
        PK_UPDATE_ATTRIBUTES => {
            translate_update_attributes(
                protocol, packet, payload_at,
            )
            .map(std::borrow::Cow::Owned)
        }
        PK_MOVE_PLAYER => {
            translate_move_player_outbound(
                protocol, packet, payload_at,
            ).map(std::borrow::Cow::Owned)
        }
        PK_TEXT => {
            translate_text_outbound(protocol, packet, payload_at).map(std::borrow::Cow::Owned)
        }
        PK_GAME_RULES_CHANGED => {
            translate_game_rules_changed(
                protocol, packet, payload_at,
            ).map(std::borrow::Cow::Owned)
        }
        PK_ANIMATE => {
            translate_animate(protocol, packet, payload_at).map(std::borrow::Cow::Owned)
        }
        PK_MOB_EFFECT => {
            if protocol < 748 {
                None
            } else if protocol >= 898 {
                let mut out = packet.to_vec();
                out.push(0); // ambient
                Some(std::borrow::Cow::Owned(out))
            } else {
                Some(std::borrow::Cow::Borrowed(packet))
            }
        }
        PK_ACTOR_EVENT => {
            if protocol >= 975 {
                let mut out = packet.to_vec();
                out.push(0); // optional fire-at position
                Some(std::borrow::Cow::Owned(out))
            } else {
                Some(std::borrow::Cow::Borrowed(packet))
            }
        }
        PK_PLAYER_LIST => {
            if protocol >= 2168 {
                None
            } else if protocol >= 800 {
                // Single-entry native packet: insert the
                // entry colour before the trusted-skin bool.
                let mut r = Reader::new(packet);
                r.pos = payload_at;
                let action = r.u8()?;
                let count = r.varuint32()?;
                if action != 0 {
                    return Some(std::borrow::Cow::Borrowed(packet));
                }
                if count != 1 || packet.is_empty() {
                    return None;
                }
                let mut out =
                    Vec::with_capacity(packet.len() + 4);
                out.extend_from_slice(
                    &packet[..packet.len() - 1],
                );
                out.extend_from_slice(&[0xFF, 0xFF, 0xFF, 0xFF]);
                out.push(packet[packet.len() - 1]);
                Some(std::borrow::Cow::Owned(out))
            } else {
                Some(std::borrow::Cow::Borrowed(packet))
            }
        }
        PK_PLAYER_SKIN => {
            if protocol >= 2168 {
                None
            } else {
                Some(std::borrow::Cow::Borrowed(packet))
            }
        }
        PK_BIOME_DEFINITION_LIST => {
            if protocol >= 800 {
                None
            } else {
                Some(std::borrow::Cow::Borrowed(packet))
            }
        }
        PK_AVAILABLE_COMMANDS => {
            if protocol >= 898 {
                None
            } else {
                Some(std::borrow::Cow::Borrowed(packet))
            }
        }
        PK_UPDATE_SOFT_ENUM => {
            if protocol >= 898 {
                None
            } else {
                Some(std::borrow::Cow::Borrowed(packet))
            }
        }
        PK_CRAFTING_DATA => {
            if protocol < 766 || protocol >= 2168 {
                None
            } else {
                Some(std::borrow::Cow::Borrowed(packet))
            }
        }
        PK_COMMAND_OUTPUT => {
            if protocol >= 898 {
                None
            } else {
                Some(std::borrow::Cow::Borrowed(packet))
            }
        }
        PK_UPDATE_ABILITIES => {
            if protocol < 776 {
                Some(std::borrow::Cow::Borrowed(packet))
            } else {
                // >=776 layers carry a vertical fly speed
                // float the native shape lacks; forwarding
                // native bytes here is a malformed packet
                // for those clients (join-time kick).
                let mut r = Reader::new(packet);
                r.pos = payload_at;
                let mut w = Writer::with_capacity(packet.len() + 8);
                w.packet(PK_UPDATE_ABILITIES);
                translate_ability_data(&mut r, &mut w)?;
                if r.pos != packet.len() {
                    return None;
                }
                Some(std::borrow::Cow::Owned(w.finish()))
            }
        }
        PK_BOSS_EVENT => {
            if protocol >= 1001 {
                None
            } else if protocol < 776 {
                Some(std::borrow::Cow::Borrowed(packet))
            } else {
                // >=776 show/title events carry a filtered
                // title string after the title; insert the
                // empty form so the rest stays aligned.
                let mut r = Reader::new(packet);
                r.pos = payload_at;
                let _boss = r.varint()?;
                let event = r.varuint()?;
                if event != 0 && event != 5 {
                    return Some(std::borrow::Cow::Borrowed(packet));
                }
                let _title = r.string()?;
                let mut out =
                    Vec::with_capacity(packet.len() + 1);
                out.extend_from_slice(&packet[..r.pos]);
                out.push(0); // filtered title: empty
                out.extend_from_slice(&packet[r.pos..]);
                Some(std::borrow::Cow::Owned(out))
            }
        }
        PK_SET_SCORE => {
            if protocol >= 2168 {
                None
            } else {
                Some(std::borrow::Cow::Borrowed(packet))
            }
        }
        PK_PLAY_SOUND => {
            if protocol >= 975 {
                None
            } else {
                Some(std::borrow::Cow::Borrowed(packet))
            }
        }
        PK_LEVEL_SOUND_EVENT => {
            if protocol >= 2168 {
                // Sound id becomes a tagged variant there;
                // not translated yet.
                None
            } else if protocol >= 786 {
                // 1.21.70+ appends actor unique id (i64 LE,
                // -1 = world) and an optional fire-at-position
                // presence byte. Dropping the packet killed
                // every LevelSoundEvent (eating, bow, block
                // hit/place) on newer clients.
                let mut out =
                    Vec::with_capacity(packet.len() + 9);
                out.extend_from_slice(packet);
                out.extend_from_slice(&(-1i64).to_le_bytes());
                out.push(0);
                Some(std::borrow::Cow::Owned(out))
            } else {
                Some(std::borrow::Cow::Borrowed(packet))
            }
        }
        PK_SET_TITLE | PK_STOP_SOUND => {
            if protocol < 712 {
                None
            } else {
                Some(std::borrow::Cow::Borrowed(packet))
            }
        }
        PK_CHANGE_DIMENSION => {
            if protocol < 712 {
                // Strip the optional loading-screen tail:
                // dimension varint + vec3 + respawn bool.
                let mut r = Reader::new(packet);
                r.pos = payload_at;
                let _dimension = r.varint32()?;
                r.bytes(12)?;
                r.bool()?;
                Some(std::borrow::Cow::Owned(packet[..r.pos].to_vec()))
            } else {
                Some(std::borrow::Cow::Borrowed(packet))
            }
        }
        PK_BLOCK_EVENT | PK_BLOCK_ACTOR_DATA => {
            translate_block_positions(
                protocol, packet, payload_at, 0, 1,
            ).map(std::borrow::Cow::Owned)
        }
        PK_CONTAINER_OPEN => {
            // ContainerOpen payload is window id + container
            // type bytes BEFORE the block position (unlike
            // BlockEvent/BlockActorData, whose position is
            // first). Translating with prefix 0 read the
            // window/type bytes as the position: for the
            // player inventory (type 255) a >=944 client
            // received type 254, a phantom container it
            // silently rejects -- the first open was only
            // the client's local prediction and the second
            // press did nothing, while native 766 (no
            // translation) worked. Skip the 2 prefix bytes.
            translate_block_positions(
                protocol, packet, payload_at, 2, 1,
            ).map(std::borrow::Cow::Owned)
        }
        PK_SET_SPAWN_POSITION => {
            // type varint + pos + dimension varint + pos:
            // translate via a dedicated parse.
            if protocol < 944 {
                Some(std::borrow::Cow::Borrowed(packet))
            } else {
                let mut r = Reader::new(packet);
                r.pos = payload_at;
                let kind = r.varint32()?;
                let first = r.block_pos()?;
                let dimension = r.varint32()?;
                let second = r.block_pos()?;
                let mut w = Writer::new();
                w.packet(PK_SET_SPAWN_POSITION);
                w.varint(kind as i64);
                write_block_pos_for(&mut w, protocol, first);
                w.varint(dimension as i64);
                write_block_pos_for(&mut w, protocol, second);
                w.bytes(&packet[r.pos..]);
                Some(std::borrow::Cow::Owned(w.finish()))
            }
        }
        PK_NETWORK_CHUNK_PUBLISHER_UPDATE => {
            if protocol >= 944 {
                Some(std::borrow::Cow::Borrowed(packet))
            } else {
                let mut r = Reader::new(packet);
                r.pos = payload_at;
                let pos = r.signed_block_pos()?;
                let mut w = Writer::new();
                w.packet(PK_NETWORK_CHUNK_PUBLISHER_UPDATE);
                w.block_pos(pos.0, pos.1, pos.2);
                w.bytes(&packet[r.pos..]);
                Some(std::borrow::Cow::Owned(w.finish()))
            }
        }
        PK_PLAYER_ACTION => {
            if protocol < 944 {
                Some(std::borrow::Cow::Borrowed(packet))
            } else {
                let mut r = Reader::new(packet);
                r.pos = payload_at;
                let runtime = r.varuint()?;
                let action = r.varint32()?;
                let first = r.block_pos()?;
                let second = r.block_pos()?;
                let face = r.varint32()?;
                let mut w = Writer::new();
                w.packet(PK_PLAYER_ACTION);
                w.varuint(runtime);
                w.varint(action as i64);
                write_block_pos_for(&mut w, protocol, first);
                write_block_pos_for(&mut w, protocol, second);
                w.varint(face as i64);
                Some(std::borrow::Cow::Owned(w.finish()))
            }
        }
        PK_COMPLETED_USING_ITEM => {
            let mut r = Reader::new(packet);
            r.pos = payload_at;
            let native_id = r.lei16()?;
            let name = registry()
                .item_by_id
                .get(&native_id)
                .cloned()?;
            let stack = ItemStack::new(name, 1, 0);
            let wire = wire_stack_for(protocol, &stack)?;
            let mut w = Writer::new();
            w.packet(PK_COMPLETED_USING_ITEM);
            w.lei16(wire.id);
            w.bytes(&packet[r.pos..]);
            Some(std::borrow::Cow::Owned(w.finish()))
        }
        // Version-stable-enough gameplay packets.
        PK_SET_TIME | PK_SET_DIFFICULTY
        | PK_SET_PLAYER_GAME_TYPE | PK_SET_DEFAULT_GAME_TYPE
        | PK_SET_HEALTH | PK_PLAYER_HOTBAR
        | PK_CONTAINER_SET_DATA | PK_CONTAINER_CLOSE
        | PK_REMOVE_ACTOR | PK_TAKE_ITEM_ACTOR
        | PK_MOVE_ACTOR_ABSOLUTE | PK_SET_ACTOR_MOTION
        | PK_SET_ACTOR_LINK
        | PK_UPDATE_ADVENTURE_SETTINGS
        | PK_AVAILABLE_ACTOR_IDENTIFIERS
        | PK_RESPAWN
        | PK_TRANSFER
        | PK_SPAWN_PARTICLE_EFFECT | PK_HURT_ARMOR
        | PK_SPAWN_EXPERIENCE_ORB | PK_TOAST_REQUEST
        | PK_DEATH_INFO | PK_SHOW_CREDITS | PK_SET_LAST_HURT_BY
        | PK_PLAYER_START_ITEM_COOLDOWN
        | PK_NETWORK_STACK_LATENCY | PK_EMOTE
        | PK_UPDATE_PLAYER_GAME_TYPE
        | PK_SET_DISPLAY_OBJECTIVE | PK_REMOVE_OBJECTIVE
        | PK_SET_COMMANDS_ENABLED | PK_MODAL_FORM_REQUEST => {
            Some(std::borrow::Cow::Borrowed(packet))
        }
        // Everything else is unverified for this client:
        // drop rather than risk a broken-packet kick.
        _ => None,
    }
}

// ---------------------------------------------------------------------------
// Inbound translation (client packet -> native packet)
// ---------------------------------------------------------------------------

fn read_inventory_source(
    r: &mut Reader,
    protocol: u32,
    standalone: bool,
    out: &mut Writer,
) -> Option<()> {
    let source = r.varuint32()?;
    out.varuint(source as u64);
    if protocol >= 2193 {
        // source_type, container_id Option<i8>,
        // flags Option<varuint> -- both always on the wire.
        let container = if r.bool()? {
            r.bytes(1)?[0] as i8 as i64
        } else {
            0
        };
        let flags = if r.bool()? { r.varuint32()? } else { 0 };
        match source {
            0 | 99999 => {
                out.varint(container);
            }
            2 => {
                out.varuint(flags as u64);
            }
            _ => {}
        }
    } else if protocol >= 1001 {
        // source_type, container_id Option<Option<i8>>,
        // flags Option<Option<varuint>>.
        let container = if r.bool()? && r.bool()? {
            r.bytes(1)?[0] as i8 as i64
        } else {
            0
        };
        let flags = if r.bool()? && r.bool()? {
            r.varuint32()?
        } else {
            0
        };
        match source {
            0 | 99999 => {
                out.varint(container);
            }
            2 => {
                out.varuint(flags as u64);
            }
            _ => {}
        }
    } else {
        match source {
            0 | 100 | 99999 => {
                let window = r.varint32()?;
                if source != 100 {
                    out.varint(window as i64);
                }
            }
            2 => {
                let flags = r.varuint32()?;
                out.varuint(flags as u64);
            }
            _ => {}
        }
    }
    if standalone && matches!(source, 100 | 99999) {
        out.varint(0); // craft action expected by native parser
    }
    Some(())
}

fn translate_inventory_action(
    r: &mut Reader,
    protocol: u32,
    standalone: bool,
    out: &mut Writer,
) -> Option<()> {
    read_inventory_source(r, protocol, standalone, out)?;
    let slot = r.varuint32()?;
    out.varuint(slot as u64);
    let form = stack_form_transaction(protocol);
    let old = read_internal_stack(r, form)?;
    let new = read_internal_stack(r, form)?;
    out.bytes(&native_stack_bytes(old.as_ref()));
    out.bytes(&native_stack_bytes(new.as_ref()));
    Some(())
}

fn translate_use_item_data(
    r: &mut Reader,
    protocol: u32,
    out: &mut Writer,
    auth: bool,
) -> Option<()> {
    let action = r.varint32()?;
    let trigger = if protocol >= 1001 {
        r.u8()? as u64
    } else if protocol >= 712 {
        r.varuint32()? as u64
    } else {
        0
    };
    // Auth-embedded item interaction carries a signed
    // BlockPos at every protocol (766 included); the
    // standalone transaction switched to signed at 944.
    let pos = if auth {
        r.signed_block_pos()?
    } else {
        read_block_pos_for(r, protocol)?
    };
    let face = if protocol >= 1001 {
        r.u8()? as i64
    } else {
        r.varint32()? as i64
    };
    let hotbar = r.varint32()?;
    if protocol >= 2193 {
        r.u8()?; // hand
    }
    let held = read_internal_stack(
        r,
        stack_form_transaction(protocol),
    )?;
    let player_pos = r.bytes(12)?.to_vec();
    let click_pos = r.bytes(12)?.to_vec();
    let runtime = r.varuint32()? as i32;
    let prediction = if protocol >= 1001 {
        let value = r.u8()? as u64;
        r.u8()?; // cooldown
        value
    } else if protocol >= 944 {
        let value = r.varuint32()? as u64;
        r.u8()?; // cooldown
        value
    } else if protocol >= 712 {
        r.varuint32()? as u64
    } else {
        0
    };
    // Native 766 UseItemData: signed BlockPos inside
    // PlayerAuthInput, UBlockPos in the standalone
    // InventoryTransaction packet.
    out.varuint(action as u64);
    out.varuint(trigger);
    if auth {
        out.signed_block_pos(pos.0, pos.1, pos.2);
    } else {
        out.block_pos(pos.0, pos.1, pos.2);
    }
    out.varint(face);
    out.varint(hotbar as i64);
    out.bytes(&native_stack_bytes(held.as_ref()));
    out.bytes(&player_pos);
    out.bytes(&click_pos);
    out.varuint(
        block_hash_for_client(NATIVE_PROTOCOL, runtime) as u32
            as u64,
    );
    out.varuint(prediction);
    Some(())
}

fn translate_use_on_entity_data(
    r: &mut Reader,
    protocol: u32,
    out: &mut Writer,
) -> Option<()> {
    let runtime = r.varuint()?;
    let action = r.varint32()?;
    let hotbar = r.varint32()?;
    if protocol >= 2225 {
        r.u8()?; // hand
    }
    let held = read_internal_stack(
        r,
        stack_form_transaction(protocol),
    )?;
    let player_pos = r.bytes(12)?.to_vec();
    let click_pos = r.bytes(12)?.to_vec();
    out.varuint(runtime);
    out.varint(action as i64);
    out.varint(hotbar as i64);
    out.bytes(&native_stack_bytes(held.as_ref()));
    out.bytes(&player_pos);
    out.bytes(&click_pos);
    Some(())
}

fn translate_release_data(
    r: &mut Reader,
    protocol: u32,
    out: &mut Writer,
) -> Option<()> {
    let action = r.varint32()?;
    let hotbar = r.varint32()?;
    let held = read_internal_stack(
        r,
        stack_form_transaction(protocol),
    )?;
    let head_pos = r.bytes(12)?.to_vec();
    if protocol >= 2225 {
        r.u8()?; // hand
    }
    out.varint(action as i64);
    out.varint(hotbar as i64);
    out.bytes(&native_stack_bytes(held.as_ref()));
    out.bytes(&head_pos);
    Some(())
}

fn read_legacy_slots(
    r: &mut Reader,
    protocol: u32,
    request_id: i32,
) -> Option<Vec<(i8, Vec<i8>)>> {
    let mut changed = Vec::new();
    if protocol >= 1001 {
        if r.bool()? {
            let count = r.varuint32()? as usize;
            if count > 256 {
                return None;
            }
            for _ in 0..count {
                let container = r.bytes(1)?[0] as i8;
                let slots_count = r.varuint32()? as usize;
                if slots_count > 256 {
                    return None;
                }
                let mut slots = Vec::new();
                for _ in 0..slots_count {
                    slots.push(r.bytes(1)?[0] as i8);
                }
                changed.push((container, slots));
            }
        }
    } else if request_id < -1 && request_id & 1 == 0 {
        let count = r.varuint32()? as usize;
        if count > 256 {
            return None;
        }
        for _ in 0..count {
            let container = r.bytes(1)?[0] as i8;
            let slots_count = r.varuint32()? as usize;
            if slots_count > 256 {
                return None;
            }
            let mut slots = Vec::new();
            for _ in 0..slots_count {
                slots.push(r.bytes(1)?[0] as i8);
            }
            changed.push((container, slots));
        }
    }
    Some(changed)
}

fn write_native_changed_slots(
    out: &mut Writer,
    request_id: i32,
    changed: &[(i8, Vec<i8>)],
) {
    // Native layout carries legacy changed-slots only for
    // request ids below -1 that are even; a real click
    // (request_id = -1) has no block, and writing the count
    // byte anyway shifted every following field and broke
    // the native parse (bow / portal lighting).
    if !(request_id < -1 && request_id & 1 == 0) {
        return;
    }
    out.varuint(changed.len() as u64);
    for (container, slots) in changed {
        out.bytes(&[*container as u8]);
        out.varuint(slots.len() as u64);
        for slot in slots {
            out.bytes(&[*slot as u8]);
        }
    }
}

fn translate_inventory_transaction(
    protocol: u32,
    packet: &[u8],
    payload_at: usize,
) -> Option<Vec<u8>> {
    let mut r = Reader::new(packet);
    r.pos = payload_at;
    let request_id = r.varint32()?;
    let changed = read_legacy_slots(&mut r, protocol, request_id)?;
    if protocol >= 1001 && protocol < 2193 {
        if !r.bool()? {
            return None;
        }
    }
    let txn_type = r.varuint32()?;
    if protocol >= 1001 && protocol < 2193 {
        if !r.bool()? {
            return None;
        }
    }
    let action_count = r.varuint32()? as usize;
    if action_count > 512 {
        return None;
    }
    let mut actions = Writer::new();
    for _ in 0..action_count {
        translate_inventory_action(
            &mut r, protocol, true, &mut actions,
        )?;
    }
    let mut payload = Writer::new();
    // Bedrock transaction types: 0 normal, 1 mismatch,
    // 2 use-item, 3 use-on-entity, 4 release. The native
    // parser uses the same numbering.
    match txn_type {
        0 | 1 => {}
        2 => {
            translate_use_item_data(
                &mut r, protocol, &mut payload, false,
            )?;
        }
        3 => {
            translate_use_on_entity_data(
                &mut r, protocol, &mut payload,
            )?;
        }
        4 => {
            translate_release_data(
                &mut r, protocol, &mut payload,
            )?;
        }
        _ => return None,
    }
    let mut w = Writer::with_capacity(packet.len() + 32);
    w.packet(PK_INVENTORY_TRANSACTION);
    w.varint(request_id as i64);
    write_native_changed_slots(&mut w, request_id, &changed);
    w.varuint(txn_type as u64);
    w.varuint(action_count as u64);
    w.bytes(&actions.finish());
    w.bytes(&payload.finish());
    Some(w.finish())
}

fn read_slot_info(
    r: &mut Reader,
    protocol: u32,
    out: &mut Writer,
) -> Option<()> {
    let (container, dynamic) = if protocol == 712 {
        // FullContainerName at 712: container byte + plain
        // lei32 dynamic id (not optional).
        let container = r.u8()?;
        let b = r.bytes(4)?;
        let dynamic =
            i32::from_le_bytes([b[0], b[1], b[2], b[3]]);
        (container, Some(dynamic as u32))
    } else if protocol >= 729 {
        read_native_container_name(r)?
    } else {
        (r.u8()?, None)
    };
    let slot = r.bytes(1)?[0];
    let stack_id = if protocol >= 2168 {
        let b = r.bytes(4)?;
        i32::from_le_bytes([b[0], b[1], b[2], b[3]]) as i64
    } else {
        r.varint32()? as i64
    };
    out.u8(container);
    out.bool(dynamic.is_some());
    if let Some(id) = dynamic {
        out.le32(id);
    }
    out.u8(slot);
    out.varint(stack_id);
    Some(())
}

fn translate_stack_request_action(
    r: &mut Reader,
    protocol: u32,
    out: &mut Writer,
) -> Option<bool> {
    // Returns false when the action must be skipped
    // (deprecated no-field container actions).
    if protocol >= 2168 {
        let new_type = r.varuint32()?;
        let _legacy = r.u8()?;
        let native_type = match new_type {
            0..=6 => new_type,
            7 => 9,
            8 => 10,
            9 => 11,
            10 => 12,
            11 => 13,
            12 => 14,
            13 => 15,
            14 => 16,
            15 => 17,
            16 => 18,
            17 => 19,
            _ => return None,
        };
        out.u8(native_type as u8);
        match new_type {
            0 | 1 => {
                let amount = r.bytes(1)?[0];
                out.u8(amount);
                read_slot_info(r, protocol, out)?;
                read_slot_info(r, protocol, out)?;
            }
            2 => {
                read_slot_info(r, protocol, out)?;
                read_slot_info(r, protocol, out)?;
            }
            3 => {
                let amount = r.bytes(1)?[0];
                out.u8(amount);
                read_slot_info(r, protocol, out)?;
                out.bool(r.bool()?);
            }
            4 | 5 => {
                let amount = r.bytes(1)?[0];
                out.u8(amount);
                read_slot_info(r, protocol, out)?;
            }
            6 => {
                let slot = r.bytes(1)?[0];
                out.u8(slot);
            }
            7 => {}
            8 => {
                out.varint(r.varint32()? as i64);
                out.varint(r.varint32()? as i64);
            }
            9 => {
                out.varint(r.varint32()? as i64);
                out.varint(r.varint32()? as i64);
                let b = r.bytes(4)?;
                out.varint(
                    i32::from_le_bytes([b[0], b[1], b[2], b[3]])
                        as i64,
                );
            }
            10 => {
                let recipe = r.varuint32()?;
                let crafts = r.bytes(1)?[0];
                out.varint(recipe as i64);
                out.u8(crafts);
            }
            11 => {
                let recipe = r.varuint32()?;
                let crafts = r.bytes(1)?[0];
                let ingredients = r.varuint32()? as usize;
                if ingredients > 64 {
                    return None;
                }
                let mut ingredient_bytes = Writer::new();
                for _ in 0..ingredients {
                    let descriptor = read_internal_stack(
                        r,
                        StackForm::Plain,
                    )?;
                    ingredient_bytes.bytes(
                        &packets::item_descriptor_bytes(
                            descriptor.as_ref(),
                        ),
                    );
                }
                out.varint(recipe as i64);
                out.u8(crafts);
                out.u8(crafts);
                out.varuint(ingredients as u64);
                out.bytes(&ingredient_bytes.finish());
            }
            12 => {
                let entry = r.varuint32()?;
                let crafts = r.bytes(1)?[0];
                out.varuint(entry as u64);
                out.u8(crafts);
            }
            13 => {
                let recipe = r.varuint32()?;
                let b = r.bytes(4)?;
                out.varint(recipe as i64);
                out.bytes(&b);
            }
            14 => {
                let b = r.bytes(4)?;
                let recipe =
                    i32::from_le_bytes([b[0], b[1], b[2], b[3]]);
                let crafts = r.bytes(1)?[0];
                let cost = r.varint32()?;
                out.varint(recipe as i64);
                out.u8(crafts);
                out.varint(cost as i64);
            }
            15 => {
                let pattern = r.string()?;
                let crafts = r.bytes(1)?[0];
                out.string(&pattern);
                out.u8(crafts);
            }
            16 => {}
            17 => {
                let results = r.varuint32()? as usize;
                if results > 64 {
                    return None;
                }
                let mut result_bytes = Writer::new();
                for _ in 0..results {
                    let stack = read_internal_stack(
                        r,
                        StackForm::Instance2168,
                    )?;
                    result_bytes.bytes(&item_plain_bytes(
                        stack.as_ref(),
                    ));
                }
                let times = r.bytes(1)?[0];
                out.varuint(results as u64);
                out.bytes(&result_bytes.finish());
                out.u8(times);
            }
            _ => return None,
        }
        return Some(true);
    }
    let action_type = r.u8()?;
    match action_type {
        7 | 8 => {
            // Deprecated place/take-in-item-container: no
            // fields, no native equivalent. Skip the action.
            return Some(false);
        }
        0..=19 => {}
        _ => return None,
    }
    out.u8(action_type);
    match action_type {
        0 | 1 => {
            let amount = r.bytes(1)?[0];
            out.u8(amount);
            read_slot_info(r, protocol, out)?;
            read_slot_info(r, protocol, out)?;
        }
        2 => {
            read_slot_info(r, protocol, out)?;
            read_slot_info(r, protocol, out)?;
        }
        3 => {
            let amount = r.bytes(1)?[0];
            out.u8(amount);
            read_slot_info(r, protocol, out)?;
            out.bool(r.bool()?);
        }
        4 | 5 => {
            let amount = r.bytes(1)?[0];
            out.u8(amount);
            read_slot_info(r, protocol, out)?;
        }
        6 => {
            let slot = r.bytes(1)?[0];
            out.u8(slot);
        }
        9 => {}
        10 => {
            out.varint(r.varint32()? as i64);
            out.varint(r.varint32()? as i64);
        }
        11 => {
            out.varint(r.varint32()? as i64);
            out.varint(r.varint32()? as i64);
            out.varint(r.varint32()? as i64);
        }
        12 => {
            let recipe = r.varint32()?;
            out.varint(recipe as i64);
            if protocol >= 712 {
                out.u8(r.bytes(1)?[0]);
            } else {
                out.u8(1);
            }
        }
        13 => {
            let recipe = r.varint32()?;
            let (crafts, times) = if protocol >= 712 {
                let crafts = r.bytes(1)?[0];
                let times = r.bytes(1)?[0];
                (crafts, times)
            } else {
                let times = r.bytes(1)?[0];
                (times, times)
            };
            let ingredients = if protocol >= 712 {
                r.u8()? as usize
            } else {
                r.u8()? as usize
            };
            if ingredients > 64 {
                return None;
            }
            let mut ingredient_bytes = Writer::new();
            for _ in 0..ingredients {
                let descriptor = read_internal_stack(
                    r,
                    StackForm::Plain,
                )?;
                ingredient_bytes.bytes(
                    &packets::item_descriptor_bytes(
                        descriptor.as_ref(),
                    ),
                );
            }
            out.varint(recipe as i64);
            out.u8(crafts);
            out.u8(times);
            out.varuint(ingredients as u64);
            out.bytes(&ingredient_bytes.finish());
        }
        14 => {
            let entry = r.varint32()?;
            out.varuint(entry as u64);
            if protocol >= 712 {
                out.u8(r.bytes(1)?[0]);
            } else {
                out.u8(1);
            }
        }
        15 => {
            let recipe = r.varint32()?;
            let b = r.bytes(4)?.to_vec();
            out.varint(recipe as i64);
            out.bytes(&b);
        }
        16 => {
            let recipe = r.varint32()?;
            if protocol >= 712 {
                let crafts = r.bytes(1)?[0];
                let cost = r.varint32()?;
                out.varint(recipe as i64);
                out.u8(crafts);
                out.varint(cost as i64);
            } else {
                let cost = r.varint32()?;
                out.varint(recipe as i64);
                out.u8(1);
                out.varint(cost as i64);
            }
        }
        17 => {
            let pattern = r.string()?;
            out.string(&pattern);
            if protocol >= 712 {
                out.u8(r.bytes(1)?[0]);
            } else {
                out.u8(1);
            }
        }
        18 | 19 => {}
        _ => return None,
    }
    Some(true)
}

fn translate_item_stack_request(
    protocol: u32,
    packet: &[u8],
    payload_at: usize,
) -> Option<Vec<u8>> {
    let mut r = Reader::new(packet);
    r.pos = payload_at;
    let request_count = r.varuint32()? as usize;
    if request_count > 64 {
        return None;
    }
    let mut w = Writer::with_capacity(packet.len() + 32);
    w.packet(PK_ITEM_STACK_REQUEST);
    w.varuint(request_count as u64);
    for _ in 0..request_count {
        let request_id = r.varint32()?;
        let action_count = r.varuint32()? as usize;
        if action_count > 512 {
            return None;
        }
        let mut actions = Writer::new();
        let mut kept = 0usize;
        for _ in 0..action_count {
            let mut one = Writer::new();
            if translate_stack_request_action(
                &mut r, protocol, &mut one,
            )? {
                actions.bytes(&one.finish());
                kept += 1;
            }
        }
        let filter_count = r.varuint32()? as usize;
        if filter_count > 256 {
            return None;
        }
        let mut filters = Vec::new();
        for _ in 0..filter_count {
            filters.push(r.string()?);
        }
        let cause = r.bytes(4)?.to_vec();
        w.varint(request_id as i64);
        w.varuint(kept as u64);
        w.bytes(&actions.finish());
        w.varuint(filters.len() as u64);
        for filter in &filters {
            w.string(filter);
        }
        w.bytes(&cause);
    }
    Some(w.finish())
}

fn translate_block_actions(
    r: &mut Reader,
    protocol: u32,
    out: &mut Writer,
) -> Option<()> {
    let count = r.varuint32()? as usize;
    if count > 256 {
        return None;
    }
    // Native parser reads the count as zigzag varint32.
    out.varint(count as i64);
    for _ in 0..count {
        let action = r.varint32()?;
        out.varint(action as i64);
        // PlayerBlockAction pos is a signed BlockPos at
        // every protocol (766 included), and the native
        // auth parser now reads it signed too. Crack (18)
        // carries pos+face like the other break actions;
        // omitting it desynced the whole auth packet for
        // protocols below 2168 while mining.
        if protocol >= 2168
            || matches!(action, 0 | 1 | 2 | 18 | 26 | 27)
        {
            let pos = r.signed_block_pos()?;
            let face = r.varint32()?;
            out.signed_block_pos(pos.0, pos.1, pos.2);
            out.varint(face as i64);
        } else {
            // Native parser expects pos+face unconditionally.
            out.signed_block_pos(0, 0, 0);
            out.varint(0);
        }
    }
    Some(())
}

fn translate_auth_input(
    protocol: u32,
    packet: &[u8],
    payload_at: usize,
) -> Option<Vec<u8>> {
    let mut r = Reader::new(packet);
    r.pos = payload_at;
    let rotation = r.bytes(8)?.to_vec();
    let position = r.bytes(12)?.to_vec();
    let move_vector = r.bytes(8)?.to_vec();
    let head_rotation = r.bytes(4)?.to_vec();
    let flags: u128 = if protocol >= 2193 {
        let count = r.varuint32()? as usize;
        if count > 128 {
            return None;
        }
        let mut bits: u128 = 0;
        for _ in 0..count {
            let value = r.varint32()?;
            if (0..128).contains(&value) {
                bits |= 1u128 << value;
            }
        }
        bits
    } else if protocol >= 2168 {
        if !r.bool()? {
            0
        } else {
            let count = r.varuint32()? as usize;
            if count > 128 {
                return None;
            }
            let mut bits: u128 = 0;
            for _ in 0..count {
                let value = r.varint32()?;
                if (0..128).contains(&value) {
                    bits |= 1u128 << value;
                }
            }
            bits
        }
    } else if protocol >= 766 {
        // 65-bit LEB128 bitset, same as native.
        let mut bits: u128 = 0;
        let mut shift = 0;
        loop {
            let byte = r.u8()?;
            bits |= ((byte & 0x7F) as u128) << shift;
            shift += 7;
            if byte & 0x80 == 0 {
                break;
            }
            if shift > 70 {
                return None;
            }
        }
        bits
    } else {
        let b = r.bytes(8)?;
        u64::from_le_bytes([
            b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7],
        ]) as u128
    };
    let input_mode = r.varuint32()?;
    let play_mode = r.varuint32()?;
    let interaction_mode = r.varuint32()?;
    if protocol < 748 && play_mode == 4 {
        r.bytes(12)?; // VR gaze direction
    }
    let interact_rotation = if protocol >= 748 {
        r.bytes(8)?.to_vec()
    } else {
        vec![0u8; 8]
    };
    let tick = r.varuint()?;
    let delta = r.bytes(12)?.to_vec();
    // Tail options. 2168 wraps each in a true-marker bool;
    // older families gate on flag bits.
    let mut option_present = |r: &mut Reader,
                              flag: u32|
     -> Option<bool> {
        if protocol >= 2168 && protocol < 2193 {
            if !r.bool()? {
                return Some(false);
            }
            r.bool()
        } else if protocol >= 2193 {
            r.bool()
        } else {
            Some(flags & (1u128 << flag) != 0)
        }
    };
    let mut item_txn: Option<Vec<u8>> = None;
    if option_present(&mut r, 34)? {
        let mut out = Writer::new();
        let request_id = r.varint32()?;
        let changed =
            read_legacy_slots(&mut r, protocol, request_id)?;
        if protocol >= 1001 && protocol < 2193 {
            if !r.bool()? {
                return None;
            }
        }
        let action_count = r.varuint32()? as usize;
        if action_count > 512 {
            return None;
        }
        let mut actions = Writer::new();
        for _ in 0..action_count {
            translate_inventory_action(
                &mut r, protocol, false, &mut actions,
            )?;
        }
        if protocol >= 1001 && protocol < 2193 {
            if !r.bool()? {
                return None;
            }
        }
        out.varint(request_id as i64);
        write_native_changed_slots(
            &mut out, request_id, &changed,
        );
        out.varuint(action_count as u64);
        out.bytes(&actions.finish());
        translate_use_item_data(&mut r, protocol, &mut out, true)?;
        item_txn = Some(out.finish());
    }
    let mut stack_request: Option<Vec<u8>> = None;
    if option_present(&mut r, 36)? {
        // Embedded single request: reuse the standalone
        // translator by framing it as a one-request packet.
        let start = r.pos;
        // Parse in place with the same routine: build a
        // synthetic packet from the remaining bytes is not
        // possible (request has no length), so parse here.
        let request_id = r.varint32()?;
        let action_count = r.varuint32()? as usize;
        if action_count > 512 {
            return None;
        }
        let mut actions = Writer::new();
        let mut kept = 0usize;
        for _ in 0..action_count {
            let mut one = Writer::new();
            if translate_stack_request_action(
                &mut r, protocol, &mut one,
            )? {
                actions.bytes(&one.finish());
                kept += 1;
            }
        }
        let filter_count = r.varuint32()? as usize;
        if filter_count > 256 {
            return None;
        }
        let mut filters = Vec::new();
        for _ in 0..filter_count {
            filters.push(r.string()?);
        }
        let cause = r.bytes(4)?.to_vec();
        let _ = start;
        let mut out = Writer::new();
        out.varint(request_id as i64);
        out.varuint(kept as u64);
        out.bytes(&actions.finish());
        out.varuint(filters.len() as u64);
        for filter in &filters {
            out.string(filter);
        }
        out.bytes(&cause);
        stack_request = Some(out.finish());
    }
    let mut block_actions: Option<Vec<u8>> = None;
    if option_present(&mut r, 35)? {
        let mut out = Writer::new();
        translate_block_actions(&mut r, protocol, &mut out)?;
        block_actions = Some(out.finish());
    }
    if protocol >= 2168 {
        // vehicle_rotation option (no native equivalent).
        if option_present(&mut r, 0)? {
            r.bytes(8)?;
        }
    }
    let mut vehicle: Option<Vec<u8>> = None;
    if option_present(&mut r, 45)? {
        // Client order: vehicle id, then rotation vec2.
        // Native parser order: rotation, then id.
        let vehicle_id = r.varuint()?;
        let rotation = r.bytes(8)?.to_vec();
        let mut out = Writer::new();
        out.bytes(&rotation);
        out.varuint(vehicle_id);
        vehicle = Some(out.finish());
    }
    let analog = if r.remaining() >= 8 {
        r.bytes(8)?.to_vec()
    } else {
        vec![0u8; 8]
    };
    let camera = if protocol >= 748 && r.remaining() >= 12 {
        r.bytes(12)?.to_vec()
    } else {
        vec![0u8; 12]
    };
    let raw = if protocol >= 766 && r.remaining() >= 8 {
        r.bytes(8)?.to_vec()
    } else {
        analog.clone()
    };
    // Re-encode native 766.
    let mut w = Writer::with_capacity(packet.len() + 64);
    w.packet(PK_PLAYER_AUTH_INPUT);
    w.bytes(&rotation);
    w.bytes(&position);
    w.bytes(&move_vector);
    w.bytes(&head_rotation);
    let native_flags = flags & ((1u128 << 65) - 1);
    let mut value = native_flags;
    loop {
        let mut byte = (value & 0x7F) as u8;
        value >>= 7;
        if value != 0 {
            byte |= 0x80;
        }
        w.u8(byte);
        if value == 0 {
            break;
        }
    }
    w.varuint(input_mode as u64);
    w.varuint(play_mode as u64);
    w.varuint(interaction_mode as u64);
    w.bytes(&interact_rotation);
    w.varuint(tick);
    w.bytes(&delta);
    if let Some(txn) = &item_txn {
        w.bytes(txn);
    }
    if let Some(request) = &stack_request {
        w.bytes(request);
    }
    if let Some(actions) = &block_actions {
        w.bytes(actions);
    }
    if let Some(vehicle) = &vehicle {
        w.bytes(vehicle);
    }
    w.bytes(&analog);
    w.bytes(&camera);
    w.bytes(&raw);
    Some(w.finish())
}

fn translate_text_inbound(
    protocol: u32,
    packet: &[u8],
    payload_at: usize,
) -> Option<Vec<u8>> {
    if protocol < 898 {
        return Some(packet.to_vec());
    }
    let mut r = Reader::new(packet);
    r.pos = payload_at;
    let localize = r.bool()?;
    // >=924 carries a category byte before the type
    // discriminant; 898 has the discriminant alone. The
    // category is derived from the type, never trusted.
    if protocol >= 924 {
        let _category = r.u8()?;
    }
    let text_type = r.u8()?;
    let category: u8 = match text_type {
        1 | 7 | 8 => 1,
        2 | 3 | 4 => 2,
        _ => 0,
    };
    let source = if category == 1 {
        Some(r.string()?)
    } else {
        None
    };
    let message = r.string()?;
    let mut parameters = Vec::new();
    if category == 2 {
        let count = r.varuint32()? as usize;
        if count > 64 {
            return None;
        }
        for _ in 0..count {
            parameters.push(r.string()?);
        }
    }
    let xuid = if r.remaining() > 0 {
        r.string()?
    } else {
        String::new()
    };
    let platform = if r.remaining() > 0 {
        r.string()?
    } else {
        String::new()
    };
    let filtered = if r.remaining() > 0 && r.bool()? {
        r.string()?
    } else {
        String::new()
    };
    let mut w = Writer::new();
    w.packet(PK_TEXT);
    w.u8(text_type);
    w.bool(localize);
    if let Some(source) = &source {
        w.string(source);
    }
    w.string(&message);
    if category == 2 {
        w.varuint(parameters.len() as u64);
        for param in &parameters {
            w.string(param);
        }
    }
    w.string(&xuid);
    w.string(&platform);
    w.string(&filtered);
    Some(w.finish())
}

fn translate_command_request(
    protocol: u32,
    packet: &[u8],
    payload_at: usize,
) -> Option<Vec<u8>> {
    if protocol < 898 {
        return Some(packet.to_vec());
    }
    let mut r = Reader::new(packet);
    r.pos = payload_at;
    let command = r.string()?;
    let origin_type = r.varuint32()?;
    let uuid = r.bytes(16)?.to_vec();
    let request_id = r.string()?;
    let player_id = {
        let b = r.bytes(8)?;
        i64::from_le_bytes([
            b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7],
        ])
    };
    let internal = if r.remaining() > 0 {
        r.bool()?
    } else {
        false
    };
    if r.remaining() > 0 {
        r.string()?; // version string
    }
    let mut w = Writer::new();
    w.packet(PK_COMMAND_REQUEST);
    w.string(&command);
    w.varuint(origin_type as u64);
    w.bytes(&uuid);
    w.string(&request_id);
    if matches!(origin_type, 1 | 13) {
        // DevConsole / Test: native expects varint64 player id.
        w.varint(player_id);
    }
    w.bool(internal);
    w.varint(0); // numeric version
    Some(w.finish())
}

fn translate_interact(
    protocol: u32,
    packet: &[u8],
    payload_at: usize,
) -> Option<Vec<u8>> {
    if protocol < 898 {
        return Some(packet.to_vec());
    }
    let mut r = Reader::new(packet);
    r.pos = payload_at;
    let action = r.u8()?;
    let target = r.varuint()?;
    // Optional mouse position rides along; native only
    // carries a position for LeaveVehicle/MouseOverEntity,
    // whose action values do not exist in the 898 enum, so
    // the mouse position is dropped.
    let native_action = match action {
        3 => 3, // StopRiding -> LeaveVehicle
        5 => 5, // NpcOpen
        6 => 6, // OpenInventory
        _ => return None,
    };
    let mut w = Writer::new();
    w.packet(PK_INTERACT);
    w.u8(native_action);
    w.varuint(target);
    if native_action == 3 {
        w.bytes(&[0u8; 12]);
    }
    Some(w.finish())
}

fn translate_mob_equipment_inbound(
    protocol: u32,
    packet: &[u8],
    payload_at: usize,
) -> Option<Vec<u8>> {
    let mut r = Reader::new(packet);
    r.pos = payload_at;
    let runtime = r.varuint()?;
    let stack = read_internal_stack(
        &mut r,
        stack_form_mob_equipment(protocol),
    )?;
    let tail = packet[r.pos..].to_vec();
    let mut w = Writer::new();
    w.packet(PK_MOB_EQUIPMENT);
    w.varuint(runtime);
    w.bytes(&native_stack_bytes(stack.as_ref()));
    w.bytes(&tail);
    Some(w.finish())
}

/// Inbound translation entry point. `None` drops the packet;
/// the native handlers only ever see native-shaped bytes.
pub fn translate_inbound(
    adapter: &SessionAdapter,
    packet: &[u8],
) -> Option<Vec<u8>> {
    if adapter.is_native() {
        return Some(packet.to_vec());
    }
    let protocol = adapter.protocol();
    let (pid, payload_at) = packet_id_and_payload(packet)?;
    match pid {
        // Join handshake passes byte-identical.
        PK_REQUEST_NETWORK_SETTINGS | PK_LOGIN
        | PK_RESOURCE_PACK_CLIENT_RESPONSE
        | PK_REQUEST_CHUNK_RADIUS
        | PK_SET_LOCAL_PLAYER_AS_INITIALIZED
        | PK_CLIENT_CACHE_STATUS | PK_NETWORK_STACK_LATENCY
        | PK_CONTAINER_CLOSE | PK_PLAYER_HOTBAR
        | PK_REQUEST_ABILITY | PK_EMOTE
        | PK_MODAL_FORM_RESPONSE | PK_ACTOR_PICK_REQUEST
        | PK_REQUEST_PERMISSIONS
        | PK_SERVERBOUND_LOADING_SCREEN
        | PK_PLAYER_TOGGLE_CRAFTER_SLOT_REQUEST
        // Respawn (pos + state byte), Animate (action +
        // runtime) and MapInfoRequest are read by the native
        // handlers as a stable prefix only; family tails are
        // ignored there, so these pass byte-identical. Without
        // Respawn a translated player wedges on the death
        // screen.
        | PK_RESPAWN | PK_ANIMATE | PK_MAP_INFO_REQUEST => {
            Some(packet.to_vec())
        }
        PK_PLAYER_AUTH_INPUT => {
            translate_auth_input(protocol, packet, payload_at)
        }
        PK_INVENTORY_TRANSACTION => {
            translate_inventory_transaction(
                protocol, packet, payload_at,
            )
        }
        PK_ITEM_STACK_REQUEST => {
            translate_item_stack_request(
                protocol, packet, payload_at,
            )
        }
        PK_TEXT => {
            translate_text_inbound(protocol, packet, payload_at)
        }
        PK_COMMAND_REQUEST => {
            translate_command_request(protocol, packet, payload_at)
        }
        PK_INTERACT => {
            translate_interact(protocol, packet, payload_at)
        }
        PK_MOB_EQUIPMENT => {
            translate_mob_equipment_inbound(
                protocol, packet, payload_at,
            )
        }
        PK_MOVE_PLAYER => {
            translate_move_player_outbound(
                protocol, packet, payload_at,
            )
        }
        PK_PLAYER_ACTION => {
            if protocol < 944 {
                Some(packet.to_vec())
            } else {
                let mut r = Reader::new(packet);
                r.pos = payload_at;
                let runtime = r.varuint()?;
                let action = r.varint32()?;
                let first = read_block_pos_for(&mut r, protocol)?;
                let second =
                    read_block_pos_for(&mut r, protocol)?;
                let face = r.varint32()?;
                let mut w = Writer::new();
                w.packet(PK_PLAYER_ACTION);
                w.varuint(runtime);
                w.varint(action as i64);
                w.block_pos(first.0, first.1, first.2);
                w.block_pos(second.0, second.1, second.2);
                w.varint(face as i64);
                Some(w.finish())
            }
        }
        PK_BLOCK_PICK_REQUEST => {
            if protocol < 944 {
                Some(packet.to_vec())
            } else {
                let mut r = Reader::new(packet);
                r.pos = payload_at;
                let pos = read_block_pos_for(&mut r, protocol)?;
                let mut w = Writer::new();
                w.packet(PK_BLOCK_PICK_REQUEST);
                w.block_pos(pos.0, pos.1, pos.2);
                w.bytes(&packet[r.pos..]);
                Some(w.finish())
            }
        }
        _ => None,
    }
}

// ---------------------------------------------------------------------------
// Capability matrix (honest, per protocol)
// ---------------------------------------------------------------------------

pub struct VersionCapability {
    pub protocol: u32,
    pub version: &'static str,
    pub gameplay: &'static str,
    pub limits: &'static str,
}

/// What this lane wires per version. "Wired" means packets
/// are translated/passed in the verified shape; it is not a
/// phone proof. Every non-native row still needs a real
/// client of that version before anyone calls it playable.
pub fn capability_matrix() -> Vec<VersionCapability> {
    SUPPORTED
        .iter()
        .map(|(protocol, version)| {
            let protocol = *protocol;
            let version = *version;
            let (gameplay, limits) = if protocol == NATIVE_PROTOCOL
            {
                (
                    "native full gameplay",
                    "newer-than-766 blocks show as real-named \
                     substitutes; phone test is ground truth",
                )
            } else if protocol < 712 {
                (
                    "join+chunks+movement+inventory+creative \
                     wired",
                    "no crafting data, no title/sound, no mob \
                     effects, dynamic-container size unverified",
                )
            } else if protocol < 766 {
                (
                    "join+chunks+movement+inventory+creative \
                     wired",
                    "no crafting data (recipes reference \
                     newer items), pale/bundle content \
                     substituted",
                )
            } else if protocol < 898 {
                (
                    "join+chunks+movement+inventory+creative \
                     +crafting wired",
                    "grouped creative group names/icons \
                     unverified, sound events dropped",
                )
            } else if protocol < 1001 {
                (
                    "join+chunks+movement+inventory+creative \
                     +crafting wired",
                    "no command list/output, no biome list, \
                     boss bar/sound dropped",
                )
            } else if protocol < 2168 {
                (
                    "join+chunks+movement+inventory+creative \
                     +crafting wired",
                    "no command list/output, boss bar/sound \
                     dropped",
                )
            } else if protocol < 2225 {
                (
                    "join+chunks+movement+inventory+creative \
                     wired",
                    "no crafting data, no player list/skin, \
                     no command list/output, scoreboard \
                     dropped",
                )
            } else {
                (
                    "join+chunks+movement+inventory+creative \
                     wired",
                    "no crafting data, other players may be \
                     invisible (AddPlayer dropped), no player \
                     list/skin",
                )
            };
            VersionCapability {
                protocol,
                version,
                gameplay,
                limits,
            }
        })
        .collect()
}

#[cfg(test)]
mod gameplay_tests {
    use super::*;

    #[test]
    fn leaf_litter_keeps_real_name_everywhere() {
        // Drop form: brown carpet item, "Leaf Litter" name,
        // original marker.
        let drop = drop_stack("minecraft:leaf_litter", 1, 0);
        assert_eq!(drop.name, "minecraft:brown_carpet");
        let nbt = drop.nbt.as_deref().unwrap();
        assert_eq!(
            substitute_original_from_nbt(Some(nbt)).as_deref(),
            Some("minecraft:leaf_litter")
        );
        assert!(
            String::from_utf8_lossy(nbt).contains("Leaf Litter")
        );
        // Genuine brown carpet stays itself.
        let genuine =
            drop_stack("minecraft:brown_carpet", 1, 0);
        assert_eq!(genuine.name, "minecraft:brown_carpet");
        assert!(genuine.nbt.is_none());
        // Creative menu entry carries the same identity.
        let entry = creative_items()
            .iter()
            .find(|stack| {
                substitute_original_from_nbt(
                    stack.nbt.as_deref(),
                )
                .as_deref()
                    == Some("minecraft:leaf_litter")
            })
            .expect("leaf litter creative entry");
        assert_eq!(entry.name, "minecraft:brown_carpet");
        // A client that knows leaf litter (786+) receives it
        // as itself at its assigned id, marker stripped.
        let wire = wire_stack_for(786, &drop).unwrap();
        assert_eq!(
            Some(wire.id),
            assigned_item_id("minecraft:leaf_litter")
        );
        assert!(wire.extra_stack.nbt.is_none());
        // A client that does not know it receives the
        // real-named substitute.
        let wire = wire_stack_for(766, &drop).unwrap();
        assert_eq!(
            wire.id,
            registry().item_by_name["minecraft:brown_carpet"]
        );
        assert_eq!(
            substitute_original_from_nbt(
                wire.extra_stack.nbt.as_deref()
            )
            .as_deref(),
            Some("minecraft:leaf_litter")
        );
    }

    #[test]
    fn every_substitute_resolves_to_a_native_item() {
        let tables = identity_tables();
        assert_eq!(tables.originals.len(), 258);
        for (original, substitute) in &tables.originals {
            assert!(
                registry().item_by_name.contains_key(substitute),
                "{original} -> {substitute} not a native item"
            );
            assert!(representative_hash(original).is_some());
            assert!(assigned_item_id(original).is_some());
        }
        for name in [
            "minecraft:pale_oak_planks",
            "minecraft:pale_oak_log",
            "minecraft:pale_oak_wood",
            "minecraft:stripped_pale_oak_log",
            "minecraft:stripped_pale_oak_wood",
            "minecraft:pale_oak_leaves",
            "minecraft:pale_oak_sapling",
            "minecraft:pale_oak_slab",
            "minecraft:pale_oak_double_slab",
            "minecraft:pale_oak_stairs",
            "minecraft:pale_oak_fence",
            "minecraft:pale_oak_fence_gate",
            "minecraft:pale_oak_door",
            "minecraft:pale_oak_trapdoor",
            "minecraft:pale_oak_button",
            "minecraft:pale_oak_pressure_plate",
            "minecraft:pale_oak_standing_sign",
            "minecraft:pale_oak_wall_sign",
            "minecraft:pale_oak_hanging_sign",
            "minecraft:pale_oak_sign",
            "minecraft:pale_oak_boat",
            "minecraft:pale_oak_chest_boat",
            "minecraft:pale_moss_block",
            "minecraft:pale_moss_carpet",
            "minecraft:pale_hanging_moss",
            "minecraft:resin_block",
            "minecraft:resin_bricks",
            "minecraft:chiseled_resin_bricks",
            "minecraft:resin_brick_slab",
            "minecraft:resin_brick_double_slab",
            "minecraft:resin_brick_stairs",
            "minecraft:resin_brick_wall",
            "minecraft:resin_clump",
            "minecraft:resin_brick",
            "minecraft:creaking_heart",
            "minecraft:creaking_spawn_egg",
            "minecraft:closed_eyeblossom",
            "minecraft:open_eyeblossom",
        ] {
            let substitute = substitute_item_for(name)
                .unwrap_or_else(|| panic!("no substitute {name}"));
            assert!(
                registry().item_by_name.contains_key(&substitute),
                "curated {name} -> {substitute} not native"
            );
        }
        assert!(is_bundle_name("minecraft:red_bundle"));
        assert_eq!(
            substitute_for("minecraft:pale_oak_log").as_deref(),
            Some("minecraft:oak_log")
        );
    }

    #[test]
    fn block_hash_substitution_and_upgrade() {
        let leaf = representative_hash("minecraft:leaf_litter")
            .unwrap();
        assert_eq!(
            original_name_for_hash(leaf).as_deref(),
            Some("minecraft:leaf_litter")
        );
        // Native client sees brown carpet hash.
        let native = block_hash_for_client(766, leaf);
        assert_eq!(
            registry()
                .by_hash
                .get(&native)
                .map(|(name, _)| name.as_str()),
            Some("minecraft:brown_carpet")
        );
        // 786 client knows leaf litter: original hash.
        assert_eq!(block_hash_for_client(786, leaf), leaf);
        // Pale oak log before 766 becomes oak log.
        let pale = registry().runtime_id("minecraft:pale_oak_log", &[]);
        let old = block_hash_for_client(748, pale);
        assert_eq!(
            registry()
                .by_hash
                .get(&old)
                .map(|(name, _)| name.as_str()),
            Some("minecraft:oak_log")
        );
        assert_eq!(block_hash_for_client(766, pale), pale);
        assert_eq!(biome_for_client(748, 193), 29);
        assert_eq!(biome_for_client(766, 193), 193);
    }

    #[test]
    fn stack_forms_round_trip_identity() {
        let drop = drop_stack("minecraft:leaf_litter", 3, 0);
        for (protocol, form) in [
            (685, StackForm::Wrapper),
            (1001, StackForm::DescriptorV2),
            (2168, StackForm::Descriptor2168),
            (776, StackForm::Plain),
            (2168, StackForm::Instance2168),
        ] {
            let mut w = Writer::new();
            write_wire_stack(&mut w, protocol, Some(&drop), form);
            let bytes = w.finish();
            let mut r = Reader::new(&bytes);
            let back = read_internal_stack(&mut r, form)
                .unwrap()
                .unwrap();
            assert_eq!(r.remaining(), 0, "{protocol} {form:?}");
            assert_eq!(back.count, 3);
            if protocol >= 786 {
                // Client knew the original; the server still
                // stores the marked substitute.
                assert_eq!(back.name, "minecraft:brown_carpet");
            }
            assert_eq!(
                substitute_original_from_nbt(back.nbt.as_deref())
                    .as_deref(),
                Some("minecraft:leaf_litter"),
                "{protocol} {form:?}"
            );
        }
        // Empty stacks in every form.
        for form in [
            StackForm::Wrapper,
            StackForm::Plain,
            StackForm::DescriptorV2,
            StackForm::Descriptor2168,
            StackForm::Instance2168,
        ] {
            let mut w = Writer::new();
            write_wire_stack(&mut w, 766, None, form);
            let bytes = w.finish();
            let mut r = Reader::new(&bytes);
            assert!(read_internal_stack(&mut r, form)
                .unwrap()
                .is_none());
            assert_eq!(r.remaining(), 0, "{form:?}");
        }
    }

    #[test]
    fn creative_and_registry_packets_build() {
        for (protocol, _) in SUPPORTED {
            let packet = creative_content_packet_for(*protocol);
            let (pid, _) =
                packet_id_and_payload(&packet).unwrap();
            assert_eq!(pid, PK_CREATIVE_CONTENT);
            assert!(packet.len() > 10_000, "{protocol}");
            let form = stack_form_creative(*protocol);
            let mut r = Reader::new(&packet);
            assert_eq!(r.varuint(), Some(PK_CREATIVE_CONTENT));
            if *protocol >= 776 {
                assert_eq!(r.varuint(), Some(4));
                for tab in 1..=4 {
                    let category = if *protocol >= 2168 {
                        r.u8().map(i32::from)
                    } else {
                        r.lei32()
                    };
                    assert_eq!(category, Some(tab));
                    assert!(!r.string().unwrap().is_empty());
                    assert!(read_raw_stack(&mut r, form).unwrap().is_some());
                }
            }
            let menu = packets::creative_menu();
            assert_eq!(r.varuint(), Some(menu.len() as u64));
            for &(i, group) in menu {
                assert_eq!(r.varuint(), Some(i as u64 + 1));
                let stack = read_raw_stack(&mut r, form).unwrap()
                    .unwrap_or_else(|| panic!("{protocol}: air at {i}"));
                assert_eq!(stack.count, 1);
                if *protocol >= 776 {
                    assert_eq!(r.varuint(), Some(group as u64));
                }
            }
            assert_eq!(r.remaining(), 0, "trailing bytes on {protocol}");
            if *protocol >= 776 {
                let registry_packet =
                    item_registry_packet_for(*protocol).unwrap();
                let (pid, _) =
                    packet_id_and_payload(&registry_packet)
                        .unwrap();
                assert_eq!(pid, PK_ITEM_REGISTRY);
            } else {
                assert!(item_registry_packet_for(*protocol)
                    .is_none());
                assert!(
                    start_game_item_list_bytes(*protocol).len()
                        > 10_000
                );
            }
        }
        // Older StartGame list filters pale/bundle items.
        let old = start_game_item_list_bytes(685);
        assert!(
            !String::from_utf8_lossy(&old)
                .contains("pale_oak_log")
        );
        let native = start_game_item_list_bytes(766);
        assert!(
            String::from_utf8_lossy(&native)
                .contains("pale_oak_log")
        );
    }

    #[test]
    fn join_packets_gain_2168_family_fields() {
        // Regression (issue 7): a 2193 client was kicked at
        // join. Reference-decoding the whole join burst
        // showed the native shapes forwarded unchanged were
        // malformed at 2168+: metadata entries missing the
        // duplicated type byte, CorrectPlayerMovePrediction
        // missing rotation/vehicle fields (827+), Text
        // carrying the 898-only category name strings
        // (924+), and ItemStackResponse missing its
        // optional wrappers. (ResourcePacksInfo count and
        // LevelChunk cache-blob vec are covered by the
        // family-shape test in multiprotocol.rs and the
        // capture decode respectively.)
        let out = |protocol: u32, packet: &[u8]| {
            translate_outbound(
                &SessionAdapter::for_protocol(protocol),
                packet,
            )
            .unwrap_or_else(|| panic!("dropped at {protocol}"))
            .into_owned()
        };

        // SetActorData with two metadata entries.
        let mut w = Writer::new();
        w.packet(PK_SET_ACTOR_DATA);
        w.varuint(1);
        w.varuint(2);
        w.varuint(0);
        w.varuint(7);
        w.varint(12345);
        w.varuint(4);
        w.varuint(4);
        w.string("MV");
        w.varuint(0);
        w.varuint(0);
        w.varuint(0);
        let packet = w.finish();
        assert_eq!(out(818, &packet), packet);
        let fixed = out(2193, &packet);
        assert_eq!(fixed.len(), packet.len() + 2);
        // Duplicated type bytes after each entry type.
        assert!(fixed.windows(3).any(|b| b == [0, 7, 7]));
        assert!(fixed.windows(3).any(|b| b == [4, 4, 4]));

        // CorrectPlayerMovePrediction.
        let mut w = Writer::new();
        w.packet(PK_CORRECT_PLAYER_MOVE_PREDICTION);
        w.u8(0);
        w.vec3(0.5, 80.0, 0.5);
        w.vec3(0.0, 0.0, 0.0);
        w.bool(true);
        w.varuint(7);
        let packet = w.finish();
        assert_eq!(out(818, &packet), packet);
        let fixed = out(2193, &packet);
        assert_eq!(fixed.len(), packet.len() + 9);
        assert_eq!(&fixed[fixed.len() - 2..], &[1, 7]);

        // ItemStackResponse: one success, one error entry.
        let mut w = Writer::new();
        w.packet(PK_ITEM_STACK_RESPONSE);
        w.varuint(2);
        w.u8(0);
        w.varint(-2);
        w.varuint(1); // containers
        w.u8(0);
        w.bool(false); // no dynamic id
        w.varuint(1); // slots
        w.bytes(&[1, 1, 64]);
        w.varint(7); // net id
        w.string("");
        w.string("");
        w.varint(0);
        w.u8(1);
        w.varint(-4);
        let packet = w.finish();
        assert_eq!(out(818, &packet), packet);
        assert_eq!(out(2193, &packet).len(), packet.len() + 3);
        assert_eq!(out(2168, &packet).len(), packet.len() + 5);

        // Text: 898 is localize + type; 924+ inserts a
        // category byte before the type.
        let mut w = Writer::new();
        w.packet(PK_TEXT);
        w.u8(1); // chat
        w.bool(false);
        w.string("MV");
        w.string("hi");
        w.string("");
        w.string("");
        w.string("");
        let packet = w.finish();
        let at898 = out(898, &packet);
        let at2193 = out(2193, &packet);
        assert_eq!(at2193.len() - at898.len(), 1);
    }


    #[test]
    fn ability_layers_gain_vertical_fly_speed_from_776() {
        // Regression (issue 6): protocol 776 added a vertical
        // fly speed float to every ability layer. The native
        // UpdateAbilities / AddPlayer bytes forwarded unchanged
        // are four bytes short per layer for >=776 clients
        // (818 included), which reject the packet and kick
        // during join, before spawn.
        let player = PlayerState::default();
        let abilities =
            crate::packets::update_abilities_packet(&player);
        let add_player =
            crate::packets::add_player_packet(&player);
        let boss = crate::packets::boss_event_packet(
            7, 0, "Boss", 1.0, 5, 0, 0,
        );
        for (protocol, _) in SUPPORTED {
            let adapter = SessionAdapter::for_protocol(*protocol);
            let out = translate_outbound(&adapter, &abilities)
                .unwrap_or_else(|| {
                    panic!("abilities dropped at {protocol}")
                });
            if *protocol < 776 {
                assert_eq!(&*out, &abilities[..], "{protocol}");
            } else {
                assert_eq!(
                    out.len(),
                    abilities.len() + 4,
                    "{protocol}"
                );
                // Layer: after header, lei64, two permission
                // bytes and the layer count comes le16 type,
                // le32 set, le32 values, fly, vertical, walk.
                let (_, at) = packet_id_and_payload(&out).unwrap();
                let layer = at + 8 + 1 + 1 + 1;
                let set = u32::from_le_bytes([
                    out[layer + 2],
                    out[layer + 3],
                    out[layer + 4],
                    out[layer + 5],
                ]);
                assert_ne!(set & (1 << 19), 0, "{protocol}");
                let vertical = f32::from_le_bytes([
                    out[layer + 14],
                    out[layer + 15],
                    out[layer + 16],
                    out[layer + 17],
                ]);
                assert_eq!(vertical, 1.0, "{protocol}");
                // Walk speed is the native packet's last float.
                assert_eq!(
                    &out[out.len() - 4..],
                    &abilities[abilities.len() - 4..],
                    "{protocol}"
                );
            }
            // AddPlayer embeds the same AbilityData.
            let out = translate_outbound(&adapter, &add_player);
            if *protocol >= 2225 {
                assert!(out.is_none(), "{protocol}");
            } else if *protocol < 776 {
                assert_eq!(
                    &*out.unwrap(),
                    &add_player[..],
                    "{protocol}"
                );
            } else if *protocol < 2168 {
                assert_eq!(
                    out.unwrap().len(),
                    add_player.len() + 4,
                    "{protocol}"
                );
            } else {
                // >=2168 also rewrites the held stack into
                // descriptor form, so length is not +4.
                assert!(out.is_some(), "{protocol}");
            }
            // BossEvent show gained a filtered-title string
            // at the same boundary.
            let out = translate_outbound(&adapter, &boss);
            if *protocol >= 1001 {
                assert!(out.is_none(), "{protocol}");
            } else if *protocol < 776 {
                assert_eq!(&*out.unwrap(), &boss[..], "{protocol}");
            } else {
                assert_eq!(
                    out.unwrap().len(),
                    boss.len() + 1,
                    "{protocol}"
                );
            }
        }
    }

    #[test]
    fn auth_input_old_and_new_normalize() {
        // 685: u64 flags, no interact rotation, analog tail.
        let mut w = Writer::new();
        w.packet(PK_PLAYER_AUTH_INPUT);
        w.bytes(&[0u8; 8]); // rotation
        w.vec3(0.5, 64.0, 0.5);
        w.bytes(&[0u8; 8]); // move vector
        w.lef32(0.0); // head rotation
        w.le64(1u64 << 35); // block actions flag
        w.varuint(1); // input mode
        w.varuint(0); // play mode
        w.varuint(0); // interaction mode
        w.varuint(7); // tick
        w.bytes(&[0u8; 12]); // delta
        w.varuint(1); // one block action
        w.varint(0); // start destroy
        w.block_pos(1, 63, 1);
        w.varint(1); // face
        w.bytes(&[0u8; 8]); // analog move
        let packet = w.finish();
        let adapter = SessionAdapter::for_protocol(685);
        let native =
            translate_inbound(&adapter, &packet).unwrap();
        let (_, at) = packet_id_and_payload(&native).unwrap();
        let parsed =
            packets::parse_player_auth_input(&native[at..])
                .expect("native parser accepts 685 input");
        assert_eq!(parsed.block_actions.len(), 1);

        // 2193: flag vec + plain options.
        let mut w = Writer::new();
        w.packet(PK_PLAYER_AUTH_INPUT);
        w.bytes(&[0u8; 8]);
        w.vec3(0.5, 64.0, 0.5);
        w.bytes(&[0u8; 8]);
        w.lef32(0.0);
        w.varuint(1);
        w.varint(35);
        w.varuint(1);
        w.varuint(0);
        w.varuint(0);
        w.bytes(&[0u8; 8]); // interact rotation
        w.varuint(9);
        w.bytes(&[0u8; 12]);
        w.bool(false); // item transaction
        w.bool(false); // stack request
        w.bool(true); // block actions
        w.varuint(1);
        w.varint(0);
        w.signed_block_pos(2, 63, 2);
        w.varint(1);
        w.bool(false); // vehicle rotation
        w.bool(false); // predicted vehicle
        w.bytes(&[0u8; 28]);
        let packet = w.finish();
        let adapter = SessionAdapter::for_protocol(2193);
        let native =
            translate_inbound(&adapter, &packet).unwrap();
        let (_, at) = packet_id_and_payload(&native).unwrap();
        let parsed =
            packets::parse_player_auth_input(&native[at..])
                .expect("native parser accepts 2193 input");
        assert_eq!(parsed.block_actions.len(), 1);
    }

    #[test]
    fn level_chunk_palette_translation() {
        // One subchunk, bits=1 storage, palette
        // [stone, leaf_litter], then 24 uniform biome
        // storages and the border byte.
        let stone = registry().runtime_id("minecraft:stone", &[]);
        let leaf = representative_hash("minecraft:leaf_litter")
            .unwrap();
        let mut payload = Vec::new();
        payload.extend_from_slice(&[8, 1]); // v8, one layer
        payload.push((1 << 1) | 1); // bits=1
        payload.extend_from_slice(&[0u8; 512]); // words
        let mut pw = Writer::new();
        pw.varint(2);
        pw.varint(stone as i64);
        pw.varint(leaf as i64);
        payload.extend_from_slice(&pw.finish());
        for _ in 0..24 {
            payload.push(0x01); // uniform biome
            let mut bw = Writer::new();
            bw.varint(1);
            payload.extend_from_slice(&bw.finish());
        }
        payload.push(0); // border
        let mut w = Writer::new();
        w.packet(PK_LEVEL_CHUNK);
        w.varint(0);
        w.varint(0);
        w.varint(0);
        w.varuint(1);
        w.bool(false);
        w.varuint(payload.len() as u64);
        w.bytes(&payload);
        let packet = w.finish();
        // Native client: leaf litter becomes brown carpet.
        let adapter = SessionAdapter::for_protocol(766);
        let out = translate_outbound(&adapter, &packet)
            .expect("chunk translates");
        let carpet = registry()
            .runtime_id("minecraft:brown_carpet", &[]);
        let mut cw = Writer::new();
        cw.varint(carpet as i64);
        let carpet_bytes = cw.finish();
        assert!(
            out.windows(carpet_bytes.len())
                .any(|win| win == carpet_bytes.as_slice()),
            "carpet hash in translated palette"
        );
        // 786 client knows leaf litter: chunk unchanged.
        let adapter = SessionAdapter::for_protocol(786);
        let out = translate_outbound(&adapter, &packet)
            .expect("chunk translates");
        assert_eq!(&*out, packet.as_slice());
    }

    #[test]
    fn container_open_translation_keeps_window_and_type() {
        // Regression: ContainerOpen was translated with
        // prefix 0 like BlockEvent, so at >=944 the
        // window/type bytes were read as the block
        // position and the player inventory (type 255)
        // reached the client as phantom type 254, which
        // it silently rejects (second inventory press
        // dead on 1.26+ clients, fine on native 766).
        for protocol in [944, 1001, 2225] {
            // Player inventory: window 1, type 255,
            // pos (0,0,0), entity 419. Signed-y encoding
            // of (0,0,0) is byte-identical, so the whole
            // packet must pass through unchanged.
            let mut w = Writer::new();
            w.packet(PK_CONTAINER_OPEN);
            w.u8(1);
            w.u8(255);
            w.block_pos(0, 0, 0);
            w.varint(419);
            let packet = w.finish();
            let out = translate_outbound(
                &SessionAdapter::for_protocol(protocol),
                &packet,
            )
            .expect("container open translates");
            assert_eq!(&*out, packet.as_slice(), "{protocol}");
            // Block container: window 2, type 0 (chest),
            // pos (10,64,-3), entity -1. Only the y
            // encoding flips to signed at >=944.
            let mut w = Writer::new();
            w.packet(PK_CONTAINER_OPEN);
            w.u8(2);
            w.u8(0);
            w.block_pos(10, 64, -3);
            w.varint(-1);
            let packet = w.finish();
            let mut ew = Writer::new();
            ew.packet(PK_CONTAINER_OPEN);
            ew.u8(2);
            ew.u8(0);
            ew.signed_block_pos(10, 64, -3);
            ew.varint(-1);
            let expected = ew.finish();
            let out = translate_outbound(
                &SessionAdapter::for_protocol(protocol),
                &packet,
            )
            .expect("chest open translates");
            assert_eq!(&*out, expected.as_slice(), "{protocol}");
        }
    }

    #[test]
    fn matrix_covers_every_protocol() {
        let matrix = capability_matrix();
        assert_eq!(matrix.len(), SUPPORTED.len());
        assert_eq!(matrix.len(), 23);
    }
}
