//! Inventory / creative logic layer, ported from server.py:
//! item helpers (7074-7347), creative content (8422-8510), the Server
//! inventory methods (10289-10989) and the legacy normal-transaction
//! applier (11982-12066). No network code: packet *builders/parsers*
//! stay in `packets`; this module owns the state and the semantics.
//!
//! Provenance (honest, BH inventory lane): this file is the
//! Bedrock boundary -- packet slot ids, the 1713-entry creative
//! catalog, stack identity/side-tables and transaction semantics
//! are local/adapted, NOT a Velors copy. Direct vendored calls
//! from this file: `velors_core::equipment_slot` slot
//! identity/ordinals/names, and `velors_items::equipment`
//! slot projections (`bedrock_equip_index`/`slot_ordinal` in
//! `equip_slot`/`slot_index`; its `Equipment` slot-storage/NBT
//! codec itself has no caller in this file and no
//! armor-points/offhand-whitelist equivalent, so
//! `armor_info`/`equip_slot`/`offhand_allowed` below remain
//! the live local Bedrock owner), shield durability via wired
//! `velors-world` `blocking_item_damage` + `blocking_rules`
//! (`ShieldBlockingWorld` below, preset via `crate::velors_adapter`).
//! Likewise `velors_items::properties` (damageable/damage_bar/
//! repairable, wired in `items.rs` over this file's local
//! `max_durability` table, which remains the live owner) and
//! `velors_items::use_animation` (via `items::item_use_animation`,
//! no production caller yet) have no duplicate and no caller
//! in this file; neither is wired into inventory semantics.
//! Live through the submodules declared below: bundle
//! weight/room/insert (incl. enchanted/damaged max-stack-1
//! stacks, inner stack_id carrying their side-tables) in
//! stack-request Move runs
//! `items::BundleContents`, whose weight/room is direct
//! `velors_items::bundle::CustomBundleContents` (insert/remove
//! list surgery is a local identity-preserving adaptation, see
//! items.rs); enchant applicability/compatibility/curse/mending
//! run `gameplay.rs`, whose registry is a real
//! `velors_items::enchant::Enchantments` fed Bedrock tables
//! (no Java datapack/catalog is loaded, Java values differ).
//! `velors_gameplay` has no player-inventory system (its item
//! code is mob looting), so nothing here calls it directly;
//! forcing it would be a token call. Max-durability values and
//! EPF per-level factors stay LOCAL Bedrock tables: earlier
//! inject-the-local-value-into-`velors_items`-and-read-it-back
//! wrappers were tautologies and stay removed.
//!
//! Slot-mapping contract (the final Python fix, PocketMine
//! ItemStackContainerIdTranslator): hotbar (28), inventory (29) and
//! combined (12) container slot ids are ABSOLUTE inventory indexes
//! 0-35 (0-8 hotbar, 9-35 main) — there is no +9 offset for the
//! inventory container. Crafting input (13) uses UI offsets 28-31
//! (2x2) / 32-35 (3x3 first row). The staged creative item lives in
//! created_output (60) slot 50; recipe-grid containers (15-21, 64-66)
//! are aliases for that staged item as a source and "put it back"
//! (destroy) as a destination.

use crate::packets::{
    self, container_name, creative_items, is_bundle_name,
    is_recipe_grid_container,
    new_stack_id, InventoryAction, InventoryTransaction, ItemStack, PlayerState, SlotInfo,
    StackAction, StackRequest, StackResponseContainer, StackResponseEntry, StackResponseSlot,
    CONTAINER_ARMOR, CONTAINER_COMBINED, CONTAINER_CRAFTING_INPUT, CONTAINER_CREATED_OUTPUT,
    CONTAINER_CURSOR, CONTAINER_HOTBAR, CONTAINER_INVENTORY, CONTAINER_OFFHAND, WINDOW_ID_UI,
};
use crate::registry::registry;

/// 0.5.5 gameplay logic (spawn eggs, enchants, PvP, creative order).
#[path = "gameplay.rs"]
pub mod gameplay;
/// Vanilla item/system tables (food/potions/buckets/tools/redstone/
/// doors/beds), audit 2026-12-14; see docs/VANILLA_GAPS.md.
#[path = "items.rs"]
pub mod items;
use std::collections::HashMap;

pub use crate::packets::{
    block_runtime_id_for_item, is_block_item, is_placeable_item,
    item_to_block_name, max_stack_size, resolve_item_name,
};

/// UI slot of the staged creative item inside created_output (60).
pub const CREATED_OUTPUT_SLOT: u8 = 50;

// ---------------------------------------------------------------------------
// Wire remap hook (Geyser item-send fallback, inventory-owned sends)
// ---------------------------------------------------------------------------
//
// server.rs owns the fetched GeyserMC item table and its
// crosswalk-agreed sendable subset; its own slot/equipment
// wrappers remap through it, but `Inventory::sync_packets`
// below built its content/slot/equipment packets registry-only,
// so a Java spelling (e.g. `minecraft:dirt_path` from
// loot/Velors) empty-formed there even when the server
// wrapper would have sent the agreed Bedrock pair. This hook
// closes that gap without duplicating the table here: the
// server integrator installs a closure over its sendable map
// with `geyser_wire_item` semantics -- a registry-known name
// sends as itself, an unknown crosswalk-agreed pair sends as
// its Bedrock id+data, anything else is `None` (empty form).
// Until installed, `wire_remapped` is an identity clone and
// the packets builders keep their exact registry-only
// empty-form behaviour; no pair is fabricated in this file.
// Wiring checked 2026-12-18: server.rs
// `install_geyser_item_table` installs this hook and the
// packets hook together over the same adapter, and clears
// both with the table on a missing/malformed file, so the
// remap is live through that call, not this file alone.
// Registry-first, mirroring packets `wire_stack`: a
// registry-known stack sends as itself and the hook is not
// even called for it (it previously ran for every stack,
// so a hook returning `None`/a rename for a known name
// would have emptied/renamed it here, against the contract
// above, and every sync paid a lock + Arc clone + hook
// allocation per slot). The hook is consulted only for a
// live registry-unknown stack, and its answer is validated
// fail-closed: a target that still does not resolve sends
// the empty form instead of chaining into the packets hook
// as a second, different remap. Bundle inner stacks are
// not remapped (parity with the server wrapper; they are
// not serialized on the wire yet either).

/// `(name, meta) -> Option<(wire name, wire meta)>`;
/// `None` sends the empty form. See the section note.
pub type WireRemapHook = std::sync::Arc<
    dyn Fn(&str, u32) -> Option<(String, u32)> + Send + Sync>;

static WIRE_REMAP_HOOK:
    std::sync::RwLock<Option<WireRemapHook>> =
    std::sync::RwLock::new(None);

/// Install (or clear, with `None`) the wire remap hook.
/// Server startup owns this; see the section note.
pub fn install_wire_remap_hook(hook: Option<WireRemapHook>) {
    *WIRE_REMAP_HOOK.write().unwrap() = hook;
}

/// Installed hook, cloned out so it never runs under the
/// lock. Callers snapshot once per sync (and only when a
/// live unknown stack actually needs it), not per slot.
fn wire_remap_hook() -> Option<WireRemapHook> {
    WIRE_REMAP_HOOK.read().unwrap().clone()
}

/// True when `stack` is a live stack the registry cannot
/// resolve -- the only case the hook may be consulted.
/// Ghosts (`count <= 0`) empty-form in the packets
/// builders regardless of name, so they never need it.
fn needs_wire_remap(stack: Option<&ItemStack>) -> bool {
    matches!(stack, Some(s) if s.count > 0 && s.numeric_id() == 0)
}

/// Stack as it may go on the wire from this module:
/// borrowed untouched for a known/ghost stack or when no
/// hook is installed (the packets builders then apply
/// their own hook / empty form exactly as before), owned
/// only for an actual remap. `None` is the empty form.
/// A remap clears `block_runtime_id` -- it described the
/// old name/meta's block form, not the pair's.
fn wire_remapped_cow<'a>(
    stack: Option<&'a ItemStack>,
    hook: Option<&WireRemapHook>,
) -> Option<std::borrow::Cow<'a, ItemStack>> {
    let s = stack?;
    if !needs_wire_remap(Some(s)) {
        return Some(std::borrow::Cow::Borrowed(s));
    }
    let Some(hook) = hook else {
        return Some(std::borrow::Cow::Borrowed(s));
    };
    let (name, meta) = hook(&s.name, s.meta)?;
    // Fail closed like packets `remap_unknown_item`: an
    // identity answer or a target the registry still
    // cannot resolve is the empty form, never a name
    // forwarded for the packets hook to remap a second
    // time into something else.
    if registry().item_by_name.get(&name).copied()
        .unwrap_or(0) == 0
    {
        return None;
    }
    let mut out = s.clone();
    if out.name != name || out.meta != meta {
        out.block_runtime_id = 0;
    }
    out.name = name;
    out.meta = meta;
    Some(std::borrow::Cow::Owned(out))
}

/// Owned form for tests; production sends borrow via
/// `wire_remapped_cow` / `wire_remapped_all`.
#[cfg(test)]
fn wire_remapped(
    stack: Option<&ItemStack>,
) -> Option<ItemStack> {
    // No lock at all for the common known/empty stack.
    let hook = needs_wire_remap(stack)
        .then(wire_remap_hook)
        .flatten();
    wire_remapped_cow(stack, hook.as_ref())
        .map(|s| s.into_owned())
}

fn wire_remapped_all(
    stacks: &[Option<ItemStack>],
    hook: Option<&WireRemapHook>,
) -> Vec<Option<ItemStack>> {
    stacks.iter()
        .map(|s| wire_remapped_cow(s.as_ref(), hook)
            .map(|s| s.into_owned()))
        .collect()
}

// ---------------------------------------------------------------------------
// Item helpers (Python 7105-7348; tables already in packets, re-exported
// above, plus the pieces packets kept private)
// ---------------------------------------------------------------------------

/// Short item/cause name: the part after the last `:`
/// (`minecraft:shield` and bare `shield` resolve alike).
/// Single owner of the namespace-strip every table below
/// (`max_durability`, `armor_info`, `equip_slot`,
/// `offhand_allowed`, shield/elytra checks) used to spell
/// out as `rsplit(':').next()`.
fn short_name(name: &str) -> &str {
    name.rsplit(':').next().unwrap_or(name)
}

/// `<material>_<piece>` -> `<piece>` for the material tables
/// (`max_durability`, `armor_info`); no allocation, unlike
/// the `strip_prefix(&format!("{}_", mat))` both used.
fn material_piece<'a>(short: &'a str, material: &str) -> Option<&'a str> {
    short.strip_prefix(material)?.strip_prefix('_')
}

/// Python `make_stack` (fresh stack id). None for an unregistered item
/// name (Python raises KeyError there) and for a non-positive
/// count: `stack_from_id` already refuses count<=0, but this
/// minted a fresh-id ghost stack (count<=0) that callers could
/// place as a live-looking empty cell with its own identity.
pub fn make_stack(name: &str, count: i32, meta: u32) -> Option<ItemStack> {
    if count <= 0 {
        return None;
    }
    if registry().item_by_name.contains_key(name) {
        Some(ItemStack::new(name, count, meta))
    } else {
        None
    }
}

/// Python `clone_stack` (keeps a real stack id unless the
/// caller re-ids). An id-0 template clone is a new live
/// stack, not another alias of the sentinel shared by
/// every catalog template, so it takes a fresh id (key-0
/// side-data belongs to no stack; bundle contents ride
/// on-stack and survive).
pub fn clone_stack(stack: &ItemStack, count: Option<i32>) -> ItemStack {
    let mut cloned =
        stack.clone_count(count.unwrap_or(stack.count));
    if cloned.stack_id == 0 {
        cloned.stack_id = new_stack_id();
    }
    cloned
}

/// Python `same_item`: name + meta + bundle contents.
/// Delegates to packets `ItemStack::same_item`, the single
/// bundle-identity implementation: contents compare
/// recursively (order and inner name/meta/count/NBT/block
/// form matter, empty inner stacks ignored, `None` ==
/// `Some(items=[])` at every level, nesting past the depth
/// cap compares unequal) with `stack_id` and bundle
/// `selected` excluded at every depth. NBT of the outer
/// stack is not identity here; merge callers gate it.
pub fn same_item(a: &ItemStack, b: &ItemStack) -> bool {
    a.same_item(b)
}

/// Bundle state lives ON the stack: packets
/// `ItemStack.bundle: Option<Box<BundleData>>`,
/// `BundleData { items: Vec<ItemStack>, selected: i32 }`
/// (`selected` is UI-only and not identity; identity is
/// packets `ItemStack::same_item` / `BundleData: PartialEq`).
/// `None` and `Some(items=[])` are both "bundle empty": only a
/// bundle actually holding items is side-data that a merge or
/// split must never duplicate or drop. (Damage/enchantments, by
/// contrast, are NOT on the stack -- see `Inventory::damage`.)
pub fn bundle_is_empty(stack: &ItemStack) -> bool {
    stack.bundle_is_empty()
}

/// Non-empty bundle contents (see `bundle_is_empty`).
pub fn bundle_non_empty(stack: &ItemStack) -> bool {
    !bundle_is_empty(stack)
}

/// Bundle fullness 0.0..=1.0 (0 for a non-bundle / empty
/// bundle): `items::BundleContents::weight_fraction`, i.e.
/// direct `velors_items::bundle::CustomBundleContents`
/// exact-fraction weight over Bedrock max-stack components.
/// Production use here is the bundle-insert log note's
/// fullness figure (with Velors shown/bar/full beside it);
/// the insert decision itself is Velors
/// `try_insert_with_limit` via `items::BundleContents`
/// (identity mapped back to Bedrock stacks, see items.rs).
pub fn bundle_weight_fraction(stack: &ItemStack) -> f64 {
    if !is_bundle_name(&stack.name) {
        return 0.0;
    }
    items::BundleContents::take_from(stack).weight_fraction()
}

/// Pieces of `offered_name` that still fit in this bundle
/// (Velors `room_for` via `items::BundleContents`; 0 for a
/// non-bundle). Name-only probe: a bundle name reads as an
/// empty nested bundle (1/16 weight), a filled bundle offered
/// for insert is rejected by `try_insert`, not here.
/// Test-only: grep of src/+crates/ shows no production
/// caller (the live insert path calls `try_insert` directly).
#[cfg(test)]
pub fn bundle_room_for(stack: &ItemStack, offered_name: &str) -> i32 {
    if !is_bundle_name(&stack.name) {
        return 0;
    }
    items::BundleContents::take_from(stack).room_for(offered_name)
}

/// Clone `count` pieces off `stack` for a move/drop/leftover
/// where the remainder stays behind. Whole-stack clone
/// (`count >= stack.count`) keeps bundle + stack_id, so
/// `set_ref` can transfer the damage/enchantment side-tables
/// keyed by that id. Partial clone gets a FRESH stack_id and
/// NO bundle: contents and side-tables stay with the remainder
/// (a partial `clone_count` previously duplicated the bundle
/// and let `set_ref` steal the remainder's side-data).
pub fn split_clone_count(stack: &ItemStack, count: i32) -> ItemStack {
    // Conservation: a split can never yield more (or fewer
    // than zero) pieces than the source holds -- an over-count
    // request is a whole-stack split, not a duplication.
    let count = count.clamp(0, stack.count.max(0));
    let mut part = stack.clone_count(count);
    if count < stack.count {
        part.stack_id = new_stack_id();
        part.bundle = None;
    } else if part.stack_id == 0 {
        // Whole clone of an id-0 template: the clone is a
        // real stack now (drop / leftover / credit), and
        // key-0 side-data belongs to no stack, so keeping
        // the sentinel would alias it with every other
        // template. Bundle contents ride on-stack and
        // survive the fresh id.
        part.stack_id = new_stack_id();
    }
    part
}

/// Python `_stack_from_id`.
pub fn stack_from_id(nid: i16, count: i32, meta: u32, stack_id: i64) -> Option<ItemStack> {
    if nid == 0 || count <= 0 {
        return None;
    }
    let name = registry().item_by_id.get(&nid)?;
    Some(ItemStack::with_id(
        name.clone(),
        count,
        meta,
        if stack_id != 0 { stack_id } else { new_stack_id() },
    ))
}

/// Max durability (0 = indestructible / not damageable):
/// LOCAL Bedrock 1.21.50 table below, the source of truth
/// (Java/Velors prototype values differ for e.g.
/// shield/elytra and no Velors item catalog is loaded to
/// read them from; `items::item_max_durability` is the
/// Velors `durability::stack_max_damage` view of this
/// table). Shape-gated: a material prefix alone is not
/// gear -- `iron_ingot`/`diamond_block`/`golden_carrot`/
/// horse armor read 0, only tool/armor pieces wear.
pub fn max_durability(name: &str) -> i64 {
    // Match the short name throughout: bare `shield` (and every
    // other special below) must resolve like `minecraft:shield`,
    // as the material-tool path already did.
    let short = short_name(name);
    match short {
        "bow" => return 384,
        "fishing_rod" | "flint_and_steel" => return 64,
        "shears" => return 238,
        "trident" => return 250,
        "shield" => return 336,
        "elytra" => return 432,
        "turtle_helmet" => return 275,
        "crossbow" => return 465,
        "brush" => return 64,
        "mace" => return 500,
        "carrot_on_a_stick" => return 25,
        "warped_fungus_on_a_stick" => return 100,
        "wolf_armor" => return 64,
        _ => {}
    }
    const MAT: &[(&str, i64)] = &[
        ("wooden", 59), ("stone", 131), ("iron", 250), ("golden", 32),
        ("diamond", 1561), ("netherite", 2031), ("leather", 55),
        ("chainmail", 165),
    ];
    for (mat, base) in MAT {
        if let Some(piece) = material_piece(short, mat) {
            let armor_base = match piece {
                "helmet" => Some(11),
                "chestplate" => Some(16),
                "leggings" => Some(15),
                "boots" => Some(13),
                _ => None,
            };
            if let Some(ab) = armor_base {
                let mult = match *mat {
                    "leather" => 5,
                    "chainmail" | "iron" => 15,
                    "golden" => 7,
                    "diamond" => 33,
                    "netherite" => 37,
                    _ => 0,
                };
                return ab * mult;
            }
            // Tool pieces only (leather/chainmail have no
            // tools; their non-armor names are not gear).
            if matches!(piece, "pickaxe" | "axe" | "shovel"
                | "hoe" | "sword")
                && !matches!(*mat, "leather" | "chainmail")
            {
                return *base;
            }
            return 0;
        }
    }
    0
}

/// Python `ARMOR_ITEMS`: (armor slot 0-3, armor points) for an item.
/// Live local Bedrock owner: `velors_items::equipment` has
/// no armor-points table (slot storage/codec only, unwired).
pub fn armor_info(name: &str) -> Option<(usize, i32)> {
    use velors_core::equipment_slot::EquipmentSlot;
    // Short-name match like `max_durability`/`equip_slot`:
    // bare `turtle_helmet` must resolve like the namespaced
    // form (it was the one piece only matched in full, so
    // `equip_slot("turtle_helmet")` was None and gameplay/
    // items carried workarounds for exactly this).
    if short_name(name) == "turtle_helmet" {
        // Bedrock armour cell from the Velors slot owner
        // (`equipment_slot::bedrock_armor_index`: head 0).
        return Some((EquipmentSlot::Head.bedrock_armor_index()?, 2));
    }
    // material -> points for (helmet, chestplate, leggings, boots)
    const MATS: &[(&str, [i32; 4])] = &[
        ("leather", [1, 3, 2, 1]),
        ("chainmail", [2, 5, 4, 1]),
        ("iron", [2, 6, 5, 2]),
        ("golden", [2, 5, 3, 1]),
        ("diamond", [3, 8, 6, 3]),
        ("netherite", [3, 8, 6, 3]),
    ];
    let short = short_name(name);
    for (mat, points) in MATS {
        if let Some(piece) = material_piece(short, mat) {
            // Piece -> Velors slot; the Bedrock armour cell
            // (head 0 .. feet 3) is the slot owner's table, not
            // a local 0..=3 restatement.
            let slot = match piece {
                "helmet" => EquipmentSlot::Head,
                "chestplate" => EquipmentSlot::Chest,
                "leggings" => EquipmentSlot::Legs,
                "boots" => EquipmentSlot::Feet,
                _ => continue,
            }
            .bedrock_armor_index()?;
            return Some((slot, points[slot]));
        }
    }
    None
}

/// Equipment slot an item right-click-equips into (worker-3):
/// 0 helmet, 1 chestplate, 2 leggings, 3 boots, 4 offhand.
/// Elytra is chest, carved pumpkin/mob heads are helmet, shield and
/// totem go offhand; armor_info alone missed all of those.
/// Which item equips where is the Bedrock table; the slot
/// ordinals are Velors's (`velors_items::equipment::bedrock_equip_index`).
pub fn equip_slot(name: &str) -> Option<usize> {
    use velors_core::equipment_slot::EquipmentSlot;
    if let Some((slot, _)) = armor_info(name) {
        return Some(slot);
    }
    let short = short_name(name);
    let ordinal = match short {
        "elytra" => EquipmentSlot::Chest,
        "carved_pumpkin" => EquipmentSlot::Head,
        "shield" | "totem_of_undying" => EquipmentSlot::OffHand,
        // Explicit vanilla wearable heads/skulls only: a
        // `_head`/`_skull` suffix rule also matched technical
        // and wall block forms in the registry
        // (`piston_head`, `cave_vines_head`, `*_wall_head`,
        // `*_wall_skull`, `wither_skull`), letting those
        // stacks equip into the helmet slot via
        // set_ref/Move/right-click equip.
        "creeper_head" | "dragon_head" | "piglin_head"
        | "player_head" | "zombie_head" | "skeleton_skull"
        | "wither_skeleton_skull" => EquipmentSlot::Head,
        _ => return None,
    };
    velors_items::equipment::bedrock_equip_index(ordinal.ordinal())
}

/// Bedrock offhand whitelist (much narrower than Java): shield,
/// totem, maps, arrows/fireworks for crossbow/bow, nautilus shell.
/// Live local owner: no `velors_items::equipment` equivalent.
pub fn offhand_allowed(name: &str) -> bool {
    let short = short_name(name);
    matches!(short, "shield" | "totem_of_undying" | "filled_map"
        | "empty_map" | "arrow" | "tipped_arrow" | "spectral_arrow"
        | "firework_rocket" | "nautilus_shell")
}

// ---------------------------------------------------------------------------
// Damage-cause taxonomy (0.7.0 player survival)
//
// Entity events carry the mob short name as the cause ("zombie",
// "vindicator", ...), so an allow-list of literal causes can never
// cover mob melee (that is why shields did not block it). Instead:
// known environment/bypass causes are listed, and every other cause
// is treated as an entity attack (armor applies, shield blocks).
// ---------------------------------------------------------------------------

/// How one damage cause interacts with armor / EPF / Resistance /
/// absorption / shield / hurt i-frames / exhaustion. One owner:
/// Velors `damage_source::bedrock_profile` (the Bedrock cause
/// taxonomy harmonized to Velors's damage-type tags); the local
/// duplicate table that lived here is deleted.
pub type DamageProfile =
    velors_world::damage_source::BedrockDamageProfile;

/// Classify a `damage_player` cause string via Velors
/// `damage_source`. Unknown causes are entity attacks (mob short
/// names, "player", "melee", ...).
pub fn damage_profile(cause: &str) -> DamageProfile {
    velors_world::damage_source::bedrock_profile(cause)
}

/// Armor durability lost per worn piece for one hit:
/// `max(1, floor(incoming / 4))`, only for armor-reducible causes.
/// `incoming` is the pre-reduction amount.
pub fn armor_durability_loss(amount: f64, cause: &str) -> i64 {
    // `!(amount > 0.0)`, not `amount <= 0.0`: a NaN amount
    // passed the old test and `floor(NaN) as i64` = 0 was
    // maxed to 1, wearing every armor piece on a NaN hit.
    // (+inf stays a real, armor-breaking hit.)
    if !(amount > 0.0) || !damage_profile(cause).armor_applies {
        return 0;
    }
    ((amount / 4.0).floor() as i64).max(1)
}

/// Bedrock adapter for Velors `blocking_item_damage::hurt`
/// (`BlocksAttacks.hurtBlockingItem`): the sole production caller
/// chain is server `damage_player_from` -> `damage_shield_at` ->
/// here. Bedrock harmonization: authoritative server player (no
/// client level), no `ITEM_USED` stat owner so the award is a
/// no-op, creative is `infinite_materials`, and the real wear
/// (per-point Unbreaking rolls, re-id, break-and-purge) stays in
/// `damage_ref`, applied from `durability_changed` with the amount
/// `process_enchantments` captured -- identity there, so Unbreaking
/// is never rolled twice. The projection stack's own break flag is
/// not trusted: `damage_ref`'s verdict (`broke`) is, since
/// Unbreaking may have saved the real shield.
struct ShieldBlockingWorld<'a> {
    inv: &'a mut Inventory,
    slot: SlotRef,
    requested: i32,
    broke: bool,
}

impl velors_world::item_durability::DurabilityWorld
    for ShieldBlockingWorld<'_>
{
    type Error = std::convert::Infallible;
    type Stack = velors_world::item_durability::DurabilityStack;
    fn storage_error(
        error: std::convert::Infallible,
    ) -> std::convert::Infallible {
        match error {}
    }
    fn infinite_materials(
        &mut self,
        _stack: &mut Self::Stack,
    ) -> Result<bool, Self::Error> {
        Ok(self.inv.gamemode == 1)
    }
    fn process_enchantments(
        &mut self,
        _stack: &mut Self::Stack,
        amount: i32,
    ) -> Result<i32, Self::Error> {
        self.requested = amount;
        Ok(velors_world::item_durability::unenchanted_change(amount))
    }
    fn durability_changed(
        &mut self,
        _stack: &mut Self::Stack,
        _damage: i32,
    ) -> Result<(), Self::Error> {
        if self.requested > 0 {
            self.broke =
                self.inv.damage_ref(self.slot, i64::from(self.requested));
        }
        Ok(())
    }
    fn broken(
        &mut self,
        _stack: &mut Self::Stack,
        _copy: Self::Stack,
    ) -> Result<(), Self::Error> {
        // Real break (if any) already applied and purged by
        // `damage_ref` in `durability_changed` above.
        Ok(())
    }
}

/// Bedrock adapter for Velors `item_durability::hurt_and_break` /
/// `hurt_without_breaking` over the component-backed stack: creative
/// is already gated by `damage_ref`, Unbreaking points are already
/// rolled there (identity here, never rolled twice), and the real
/// side-table write / re-id / break-and-purge stays in `damage_ref`,
/// which reads the outcome off the mutated stack.
struct RolledDurabilityWorld;

impl velors_world::item_durability::DurabilityWorld
    for RolledDurabilityWorld
{
    type Error = velors_world::component_patch::MissingPrototype;
    type Stack = velors_world::component_durability::ComponentDurability;
    fn storage_error(
        error: Self::Error,
    ) -> Self::Error {
        error
    }
    fn infinite_materials(
        &mut self,
        _stack: &mut Self::Stack,
    ) -> Result<bool, Self::Error> {
        Ok(false)
    }
    fn process_enchantments(
        &mut self,
        _stack: &mut Self::Stack,
        amount: i32,
    ) -> Result<i32, Self::Error> {
        Ok(velors_world::item_durability::unenchanted_change(amount))
    }
    fn durability_changed(
        &mut self,
        _stack: &mut Self::Stack,
        _damage: i32,
    ) -> Result<(), Self::Error> {
        Ok(())
    }
    fn broken(
        &mut self,
        _stack: &mut Self::Stack,
        _copy: Self::Stack,
    ) -> Result<(), Self::Error> {
        Ok(())
    }
}

impl velors_world::blocking_item_damage::BlockingItemDamageWorld
    for ShieldBlockingWorld<'_>
{
    type Level = ();
    fn is_player(&self) -> bool {
        true
    }
    fn is_server_player(&self) -> bool {
        true
    }
    fn level_is_client(
        &mut self,
        _stack: &mut Self::Stack,
        _level: (),
    ) -> Result<bool, Self::Error> {
        Ok(false)
    }
    fn award_item_used(
        &mut self,
        _stack: &mut Self::Stack,
    ) -> Result<(), Self::Error> {
        Ok(())
    }
    fn entity_level_is_server(
        &mut self,
        _stack: &mut Self::Stack,
    ) -> Result<bool, Self::Error> {
        Ok(true)
    }
}

/// One independent Unbreaking roll in [0, 1): splitmix64 over
/// a process-wide atomic counter, so consecutive rolls (and
/// rolls from concurrent player threads) are independent of
/// each other and of any stack's id/damage state. Not seeded
/// from entropy -- vanilla durability RNG is not a security
/// boundary, and a fixed stream keeps behaviour reproducible
/// in aggregate; interleaving across players/threads makes
/// individual outcomes unpredictable in practice.
fn unbreaking_roll() -> f64 {
    use std::sync::atomic::{AtomicU64, Ordering};
    static STATE: AtomicU64 = AtomicU64::new(0x853c_49e6_748f_ea9b);
    let mut z = STATE
        .fetch_add(0x9e37_79b9_7f4a_7c15, Ordering::Relaxed)
        .wrapping_add(0x9e37_79b9_7f4a_7c15);
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    z ^= z >> 31;
    (z >> 11) as f64 / (1u64 << 53) as f64
}

/// XP orbs dropped on death: `min(7 * level, 100)`.
pub fn death_xp_drop(level: i64) -> i64 {
    7i64.saturating_mul(level.max(0)).min(100)
}

/// XP level for a total (vanilla curve, via packets).
pub fn xp_level_of(total: i64) -> i64 {
    packets::xp_level_and_progress(total).0
}

// ---------------------------------------------------------------------------
// Creative content: vanilla 1.21.50 catalog (072-creative)
//
// ROOT CAUSE of the messy / textureless creative menu EXBY reported:
// packets::creative_items dumped the whole item registry (1621
// entries) with meta 0, no NBT and the default block state, sorted by
// a heuristic family key. That list contained 111 items vanilla never
// shows (legacy meta-family ids like minecraft:wool / planks / log /
// dye / boat / skull / spawn_egg, technical blocks like allow / deny
// / border_block / camera / chalkboard / command blocks / structure
// block / jigsaw / barrier / info_update / unknown / deprecated_*,
// crop blocks, coral wall fans, double slabs, agent/npc eggs) and
// was missing every variant entry: 238 meta variants (46x3 potions,
// 42 tipped arrows, 16 beds, 16 banner colours, firework stars,
// goat horns, ominous bottles, locator map), 441 block-state forms
// (walls, slabs, stairs, candles, heads, glazed terracotta, ...)
// and 172 NBT forms (122 enchanted books, 17 banners incl. ominous,
// 17 firework rockets, 16 firework stars) — all rendered as their
// meta-0 / stateless / NBT-less form, i.e. wrong or textureless.
//
// The catalog below is the exact vanilla Bedrock 1.21.50 creative
// list in packet order (PocketMine BedrockData 2.15.0+bedrock-1.21.50
// creativeitems.json, the same source as our item/block registry),
// minus the 241 Education Edition entries (elements, compounds,
// balloons, glow sticks, hard glass, chemistry tables, ...) which a
// vanilla world does not show. 1713 entries: Construction 473,
// Nature 398, Equipment 315, Items 527. Protocol 766 CreativeContent
// has no group field (groups arrived in later protocols); the client
// assigns tabs itself and packet order is the in-tab order, so this
// order IS the menu order. Spawn eggs are the 81 vanilla eggs (no
// agent/npc/legacy spawn_egg); wither + ender-dragon eggs and the
// debug stick close the Items tab, as in vanilla.
//
// Line format: name|meta|block_states_b64|nbt_b64, with #1..#4 tab
// markers (1 construction, 2 nature, 3 equipment, 4 items).
// block_states_b64 is LE-NBT of the block states the client must be
// sent as the stack's block runtime id; nbt_b64 is LE-NBT for the
// item extra data (FF FF 01 + payload, gophertunnel protocol 766
// Writer.Item). packets.rs still builds the old list — see
// PARALLEL_NOTES.md 072-creative for the exact hook; until it lands,
// creative_category() below already returns true vanilla tabs so the
// old list at least groups correctly and junk sinks to the end.
// ---------------------------------------------------------------------------

/// Vanilla creative tab. Discriminants match the historical
/// creative_category() numbering.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
#[repr(i32)]
pub enum CreativeCategory {
    Construction = 1,
    Nature = 2,
    Equipment = 3,
    Items = 4,
}

/// One vanilla creative-menu entry, in menu order.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CreativeEntry {
    pub name: &'static str,
    /// Aux/meta selecting the variant (potion type, colour, ...).
    pub meta: u32,
    pub category: CreativeCategory,
    /// Base64 LE-NBT block states for the stack's block runtime id,
    /// when the vanilla form is not the block's default state.
    pub block_states_b64: Option<&'static str>,
    /// Base64 LE-NBT item data for the stack extra data
    /// (enchanted books, banners, fireworks).
    pub nbt_b64: Option<&'static str>,
}

const CREATIVE_CATALOG_DATA: &str = "#1
minecraft:oak_planks|||
minecraft:spruce_planks|||
minecraft:birch_planks|||
minecraft:jungle_planks|||
minecraft:acacia_planks|||
minecraft:dark_oak_planks|||
minecraft:mangrove_planks|||
minecraft:cherry_planks|||
minecraft:pale_oak_planks|||
minecraft:bamboo_planks|||
minecraft:bamboo_mosaic|||
minecraft:crimson_planks|||
minecraft:warped_planks|||
minecraft:cobblestone_wall||CgAACBkAd2FsbF9jb25uZWN0aW9uX3R5cGVfZWFzdAQAbm9uZQgaAHdhbGxfY29ubmVjdGlvbl90eXBlX25vcnRoBABub25lCBoAd2FsbF9jb25uZWN0aW9uX3R5cGVfc291dGgEAG5vbmUIGQB3YWxsX2Nvbm5lY3Rpb25fdHlwZV93ZXN0BABub25lAQ0Ad2FsbF9wb3N0X2JpdAAA|
minecraft:mossy_cobblestone_wall||CgAACBkAd2FsbF9jb25uZWN0aW9uX3R5cGVfZWFzdAQAbm9uZQgaAHdhbGxfY29ubmVjdGlvbl90eXBlX25vcnRoBABub25lCBoAd2FsbF9jb25uZWN0aW9uX3R5cGVfc291dGgEAG5vbmUIGQB3YWxsX2Nvbm5lY3Rpb25fdHlwZV93ZXN0BABub25lAQ0Ad2FsbF9wb3N0X2JpdAAA|
minecraft:granite_wall||CgAACBkAd2FsbF9jb25uZWN0aW9uX3R5cGVfZWFzdAQAbm9uZQgaAHdhbGxfY29ubmVjdGlvbl90eXBlX25vcnRoBABub25lCBoAd2FsbF9jb25uZWN0aW9uX3R5cGVfc291dGgEAG5vbmUIGQB3YWxsX2Nvbm5lY3Rpb25fdHlwZV93ZXN0BABub25lAQ0Ad2FsbF9wb3N0X2JpdAAA|
minecraft:diorite_wall||CgAACBkAd2FsbF9jb25uZWN0aW9uX3R5cGVfZWFzdAQAbm9uZQgaAHdhbGxfY29ubmVjdGlvbl90eXBlX25vcnRoBABub25lCBoAd2FsbF9jb25uZWN0aW9uX3R5cGVfc291dGgEAG5vbmUIGQB3YWxsX2Nvbm5lY3Rpb25fdHlwZV93ZXN0BABub25lAQ0Ad2FsbF9wb3N0X2JpdAAA|
minecraft:andesite_wall||CgAACBkAd2FsbF9jb25uZWN0aW9uX3R5cGVfZWFzdAQAbm9uZQgaAHdhbGxfY29ubmVjdGlvbl90eXBlX25vcnRoBABub25lCBoAd2FsbF9jb25uZWN0aW9uX3R5cGVfc291dGgEAG5vbmUIGQB3YWxsX2Nvbm5lY3Rpb25fdHlwZV93ZXN0BABub25lAQ0Ad2FsbF9wb3N0X2JpdAAA|
minecraft:sandstone_wall||CgAACBkAd2FsbF9jb25uZWN0aW9uX3R5cGVfZWFzdAQAbm9uZQgaAHdhbGxfY29ubmVjdGlvbl90eXBlX25vcnRoBABub25lCBoAd2FsbF9jb25uZWN0aW9uX3R5cGVfc291dGgEAG5vbmUIGQB3YWxsX2Nvbm5lY3Rpb25fdHlwZV93ZXN0BABub25lAQ0Ad2FsbF9wb3N0X2JpdAAA|
minecraft:red_sandstone_wall||CgAACBkAd2FsbF9jb25uZWN0aW9uX3R5cGVfZWFzdAQAbm9uZQgaAHdhbGxfY29ubmVjdGlvbl90eXBlX25vcnRoBABub25lCBoAd2FsbF9jb25uZWN0aW9uX3R5cGVfc291dGgEAG5vbmUIGQB3YWxsX2Nvbm5lY3Rpb25fdHlwZV93ZXN0BABub25lAQ0Ad2FsbF9wb3N0X2JpdAAA|
minecraft:stone_brick_wall||CgAACBkAd2FsbF9jb25uZWN0aW9uX3R5cGVfZWFzdAQAbm9uZQgaAHdhbGxfY29ubmVjdGlvbl90eXBlX25vcnRoBABub25lCBoAd2FsbF9jb25uZWN0aW9uX3R5cGVfc291dGgEAG5vbmUIGQB3YWxsX2Nvbm5lY3Rpb25fdHlwZV93ZXN0BABub25lAQ0Ad2FsbF9wb3N0X2JpdAAA|
minecraft:mossy_stone_brick_wall||CgAACBkAd2FsbF9jb25uZWN0aW9uX3R5cGVfZWFzdAQAbm9uZQgaAHdhbGxfY29ubmVjdGlvbl90eXBlX25vcnRoBABub25lCBoAd2FsbF9jb25uZWN0aW9uX3R5cGVfc291dGgEAG5vbmUIGQB3YWxsX2Nvbm5lY3Rpb25fdHlwZV93ZXN0BABub25lAQ0Ad2FsbF9wb3N0X2JpdAAA|
minecraft:brick_wall||CgAACBkAd2FsbF9jb25uZWN0aW9uX3R5cGVfZWFzdAQAbm9uZQgaAHdhbGxfY29ubmVjdGlvbl90eXBlX25vcnRoBABub25lCBoAd2FsbF9jb25uZWN0aW9uX3R5cGVfc291dGgEAG5vbmUIGQB3YWxsX2Nvbm5lY3Rpb25fdHlwZV93ZXN0BABub25lAQ0Ad2FsbF9wb3N0X2JpdAAA|
minecraft:nether_brick_wall||CgAACBkAd2FsbF9jb25uZWN0aW9uX3R5cGVfZWFzdAQAbm9uZQgaAHdhbGxfY29ubmVjdGlvbl90eXBlX25vcnRoBABub25lCBoAd2FsbF9jb25uZWN0aW9uX3R5cGVfc291dGgEAG5vbmUIGQB3YWxsX2Nvbm5lY3Rpb25fdHlwZV93ZXN0BABub25lAQ0Ad2FsbF9wb3N0X2JpdAAA|
minecraft:red_nether_brick_wall||CgAACBkAd2FsbF9jb25uZWN0aW9uX3R5cGVfZWFzdAQAbm9uZQgaAHdhbGxfY29ubmVjdGlvbl90eXBlX25vcnRoBABub25lCBoAd2FsbF9jb25uZWN0aW9uX3R5cGVfc291dGgEAG5vbmUIGQB3YWxsX2Nvbm5lY3Rpb25fdHlwZV93ZXN0BABub25lAQ0Ad2FsbF9wb3N0X2JpdAAA|
minecraft:end_stone_brick_wall||CgAACBkAd2FsbF9jb25uZWN0aW9uX3R5cGVfZWFzdAQAbm9uZQgaAHdhbGxfY29ubmVjdGlvbl90eXBlX25vcnRoBABub25lCBoAd2FsbF9jb25uZWN0aW9uX3R5cGVfc291dGgEAG5vbmUIGQB3YWxsX2Nvbm5lY3Rpb25fdHlwZV93ZXN0BABub25lAQ0Ad2FsbF9wb3N0X2JpdAAA|
minecraft:prismarine_wall||CgAACBkAd2FsbF9jb25uZWN0aW9uX3R5cGVfZWFzdAQAbm9uZQgaAHdhbGxfY29ubmVjdGlvbl90eXBlX25vcnRoBABub25lCBoAd2FsbF9jb25uZWN0aW9uX3R5cGVfc291dGgEAG5vbmUIGQB3YWxsX2Nvbm5lY3Rpb25fdHlwZV93ZXN0BABub25lAQ0Ad2FsbF9wb3N0X2JpdAAA|
minecraft:blackstone_wall||CgAACBkAd2FsbF9jb25uZWN0aW9uX3R5cGVfZWFzdAQAbm9uZQgaAHdhbGxfY29ubmVjdGlvbl90eXBlX25vcnRoBABub25lCBoAd2FsbF9jb25uZWN0aW9uX3R5cGVfc291dGgEAG5vbmUIGQB3YWxsX2Nvbm5lY3Rpb25fdHlwZV93ZXN0BABub25lAQ0Ad2FsbF9wb3N0X2JpdAAA|
minecraft:polished_blackstone_wall||CgAACBkAd2FsbF9jb25uZWN0aW9uX3R5cGVfZWFzdAQAbm9uZQgaAHdhbGxfY29ubmVjdGlvbl90eXBlX25vcnRoBABub25lCBoAd2FsbF9jb25uZWN0aW9uX3R5cGVfc291dGgEAG5vbmUIGQB3YWxsX2Nvbm5lY3Rpb25fdHlwZV93ZXN0BABub25lAQ0Ad2FsbF9wb3N0X2JpdAAA|
minecraft:polished_blackstone_brick_wall||CgAACBkAd2FsbF9jb25uZWN0aW9uX3R5cGVfZWFzdAQAbm9uZQgaAHdhbGxfY29ubmVjdGlvbl90eXBlX25vcnRoBABub25lCBoAd2FsbF9jb25uZWN0aW9uX3R5cGVfc291dGgEAG5vbmUIGQB3YWxsX2Nvbm5lY3Rpb25fdHlwZV93ZXN0BABub25lAQ0Ad2FsbF9wb3N0X2JpdAAA|
minecraft:cobbled_deepslate_wall||CgAACBkAd2FsbF9jb25uZWN0aW9uX3R5cGVfZWFzdAQAbm9uZQgaAHdhbGxfY29ubmVjdGlvbl90eXBlX25vcnRoBABub25lCBoAd2FsbF9jb25uZWN0aW9uX3R5cGVfc291dGgEAG5vbmUIGQB3YWxsX2Nvbm5lY3Rpb25fdHlwZV93ZXN0BABub25lAQ0Ad2FsbF9wb3N0X2JpdAAA|
minecraft:deepslate_tile_wall||CgAACBkAd2FsbF9jb25uZWN0aW9uX3R5cGVfZWFzdAQAbm9uZQgaAHdhbGxfY29ubmVjdGlvbl90eXBlX25vcnRoBABub25lCBoAd2FsbF9jb25uZWN0aW9uX3R5cGVfc291dGgEAG5vbmUIGQB3YWxsX2Nvbm5lY3Rpb25fdHlwZV93ZXN0BABub25lAQ0Ad2FsbF9wb3N0X2JpdAAA|
minecraft:polished_deepslate_wall||CgAACBkAd2FsbF9jb25uZWN0aW9uX3R5cGVfZWFzdAQAbm9uZQgaAHdhbGxfY29ubmVjdGlvbl90eXBlX25vcnRoBABub25lCBoAd2FsbF9jb25uZWN0aW9uX3R5cGVfc291dGgEAG5vbmUIGQB3YWxsX2Nvbm5lY3Rpb25fdHlwZV93ZXN0BABub25lAQ0Ad2FsbF9wb3N0X2JpdAAA|
minecraft:deepslate_brick_wall||CgAACBkAd2FsbF9jb25uZWN0aW9uX3R5cGVfZWFzdAQAbm9uZQgaAHdhbGxfY29ubmVjdGlvbl90eXBlX25vcnRoBABub25lCBoAd2FsbF9jb25uZWN0aW9uX3R5cGVfc291dGgEAG5vbmUIGQB3YWxsX2Nvbm5lY3Rpb25fdHlwZV93ZXN0BABub25lAQ0Ad2FsbF9wb3N0X2JpdAAA|
minecraft:tuff_wall||CgAACBkAd2FsbF9jb25uZWN0aW9uX3R5cGVfZWFzdAQAbm9uZQgaAHdhbGxfY29ubmVjdGlvbl90eXBlX25vcnRoBABub25lCBoAd2FsbF9jb25uZWN0aW9uX3R5cGVfc291dGgEAG5vbmUIGQB3YWxsX2Nvbm5lY3Rpb25fdHlwZV93ZXN0BABub25lAQ0Ad2FsbF9wb3N0X2JpdAAA|
minecraft:tuff_brick_wall||CgAACBkAd2FsbF9jb25uZWN0aW9uX3R5cGVfZWFzdAQAbm9uZQgaAHdhbGxfY29ubmVjdGlvbl90eXBlX25vcnRoBABub25lCBoAd2FsbF9jb25uZWN0aW9uX3R5cGVfc291dGgEAG5vbmUIGQB3YWxsX2Nvbm5lY3Rpb25fdHlwZV93ZXN0BABub25lAQ0Ad2FsbF9wb3N0X2JpdAAA|
minecraft:polished_tuff_wall||CgAACBkAd2FsbF9jb25uZWN0aW9uX3R5cGVfZWFzdAQAbm9uZQgaAHdhbGxfY29ubmVjdGlvbl90eXBlX25vcnRoBABub25lCBoAd2FsbF9jb25uZWN0aW9uX3R5cGVfc291dGgEAG5vbmUIGQB3YWxsX2Nvbm5lY3Rpb25fdHlwZV93ZXN0BABub25lAQ0Ad2FsbF9wb3N0X2JpdAAA|
minecraft:mud_brick_wall||CgAACBkAd2FsbF9jb25uZWN0aW9uX3R5cGVfZWFzdAQAbm9uZQgaAHdhbGxfY29ubmVjdGlvbl90eXBlX25vcnRoBABub25lCBoAd2FsbF9jb25uZWN0aW9uX3R5cGVfc291dGgEAG5vbmUIGQB3YWxsX2Nvbm5lY3Rpb25fdHlwZV93ZXN0BABub25lAQ0Ad2FsbF9wb3N0X2JpdAAA|
minecraft:resin_brick_wall||CgAACBkAd2FsbF9jb25uZWN0aW9uX3R5cGVfZWFzdAQAbm9uZQgaAHdhbGxfY29ubmVjdGlvbl90eXBlX25vcnRoBABub25lCBoAd2FsbF9jb25uZWN0aW9uX3R5cGVfc291dGgEAG5vbmUIGQB3YWxsX2Nvbm5lY3Rpb25fdHlwZV93ZXN0BABub25lAQ0Ad2FsbF9wb3N0X2JpdAAA|
minecraft:oak_fence|||
minecraft:spruce_fence|||
minecraft:birch_fence|||
minecraft:jungle_fence|||
minecraft:acacia_fence|||
minecraft:dark_oak_fence|||
minecraft:mangrove_fence|||
minecraft:cherry_fence|||
minecraft:pale_oak_fence|||
minecraft:bamboo_fence|||
minecraft:nether_brick_fence|||
minecraft:crimson_fence|||
minecraft:warped_fence|||
minecraft:fence_gate||CgAAAwkAZGlyZWN0aW9uAAAAAAELAGluX3dhbGxfYml0AAEIAG9wZW5fYml0AAA=|
minecraft:spruce_fence_gate||CgAAAwkAZGlyZWN0aW9uAAAAAAELAGluX3dhbGxfYml0AAEIAG9wZW5fYml0AAA=|
minecraft:birch_fence_gate||CgAAAwkAZGlyZWN0aW9uAAAAAAELAGluX3dhbGxfYml0AAEIAG9wZW5fYml0AAA=|
minecraft:jungle_fence_gate||CgAAAwkAZGlyZWN0aW9uAAAAAAELAGluX3dhbGxfYml0AAEIAG9wZW5fYml0AAA=|
minecraft:acacia_fence_gate||CgAAAwkAZGlyZWN0aW9uAAAAAAELAGluX3dhbGxfYml0AAEIAG9wZW5fYml0AAA=|
minecraft:dark_oak_fence_gate||CgAAAwkAZGlyZWN0aW9uAAAAAAELAGluX3dhbGxfYml0AAEIAG9wZW5fYml0AAA=|
minecraft:mangrove_fence_gate||CgAAAwkAZGlyZWN0aW9uAAAAAAELAGluX3dhbGxfYml0AAEIAG9wZW5fYml0AAA=|
minecraft:cherry_fence_gate||CgAAAwkAZGlyZWN0aW9uAAAAAAELAGluX3dhbGxfYml0AAEIAG9wZW5fYml0AAA=|
minecraft:pale_oak_fence_gate||CgAAAwkAZGlyZWN0aW9uAAAAAAELAGluX3dhbGxfYml0AAEIAG9wZW5fYml0AAA=|
minecraft:bamboo_fence_gate||CgAAAwkAZGlyZWN0aW9uAAAAAAELAGluX3dhbGxfYml0AAEIAG9wZW5fYml0AAA=|
minecraft:crimson_fence_gate||CgAAAwkAZGlyZWN0aW9uAAAAAAELAGluX3dhbGxfYml0AAEIAG9wZW5fYml0AAA=|
minecraft:warped_fence_gate||CgAAAwkAZGlyZWN0aW9uAAAAAAELAGluX3dhbGxfYml0AAEIAG9wZW5fYml0AAA=|
minecraft:normal_stone_stairs||CgAAAQ8AdXBzaWRlX2Rvd25fYml0AAMQAHdlaXJkb19kaXJlY3Rpb24AAAAAAA==|
minecraft:stone_stairs||CgAAAQ8AdXBzaWRlX2Rvd25fYml0AAMQAHdlaXJkb19kaXJlY3Rpb24AAAAAAA==|
minecraft:mossy_cobblestone_stairs||CgAAAQ8AdXBzaWRlX2Rvd25fYml0AAMQAHdlaXJkb19kaXJlY3Rpb24AAAAAAA==|
minecraft:oak_stairs||CgAAAQ8AdXBzaWRlX2Rvd25fYml0AAMQAHdlaXJkb19kaXJlY3Rpb24AAAAAAA==|
minecraft:spruce_stairs||CgAAAQ8AdXBzaWRlX2Rvd25fYml0AAMQAHdlaXJkb19kaXJlY3Rpb24AAAAAAA==|
minecraft:birch_stairs||CgAAAQ8AdXBzaWRlX2Rvd25fYml0AAMQAHdlaXJkb19kaXJlY3Rpb24AAAAAAA==|
minecraft:jungle_stairs||CgAAAQ8AdXBzaWRlX2Rvd25fYml0AAMQAHdlaXJkb19kaXJlY3Rpb24AAAAAAA==|
minecraft:acacia_stairs||CgAAAQ8AdXBzaWRlX2Rvd25fYml0AAMQAHdlaXJkb19kaXJlY3Rpb24AAAAAAA==|
minecraft:dark_oak_stairs||CgAAAQ8AdXBzaWRlX2Rvd25fYml0AAMQAHdlaXJkb19kaXJlY3Rpb24AAAAAAA==|
minecraft:mangrove_stairs||CgAAAQ8AdXBzaWRlX2Rvd25fYml0AAMQAHdlaXJkb19kaXJlY3Rpb24AAAAAAA==|
minecraft:cherry_stairs||CgAAAQ8AdXBzaWRlX2Rvd25fYml0AAMQAHdlaXJkb19kaXJlY3Rpb24AAAAAAA==|
minecraft:pale_oak_stairs||CgAAAQ8AdXBzaWRlX2Rvd25fYml0AAMQAHdlaXJkb19kaXJlY3Rpb24AAAAAAA==|
minecraft:bamboo_stairs||CgAAAQ8AdXBzaWRlX2Rvd25fYml0AAMQAHdlaXJkb19kaXJlY3Rpb24AAAAAAA==|
minecraft:bamboo_mosaic_stairs||CgAAAQ8AdXBzaWRlX2Rvd25fYml0AAMQAHdlaXJkb19kaXJlY3Rpb24AAAAAAA==|
minecraft:stone_brick_stairs||CgAAAQ8AdXBzaWRlX2Rvd25fYml0AAMQAHdlaXJkb19kaXJlY3Rpb24AAAAAAA==|
minecraft:mossy_stone_brick_stairs||CgAAAQ8AdXBzaWRlX2Rvd25fYml0AAMQAHdlaXJkb19kaXJlY3Rpb24AAAAAAA==|
minecraft:sandstone_stairs||CgAAAQ8AdXBzaWRlX2Rvd25fYml0AAMQAHdlaXJkb19kaXJlY3Rpb24AAAAAAA==|
minecraft:smooth_sandstone_stairs||CgAAAQ8AdXBzaWRlX2Rvd25fYml0AAMQAHdlaXJkb19kaXJlY3Rpb24AAAAAAA==|
minecraft:red_sandstone_stairs||CgAAAQ8AdXBzaWRlX2Rvd25fYml0AAMQAHdlaXJkb19kaXJlY3Rpb24AAAAAAA==|
minecraft:smooth_red_sandstone_stairs||CgAAAQ8AdXBzaWRlX2Rvd25fYml0AAMQAHdlaXJkb19kaXJlY3Rpb24AAAAAAA==|
minecraft:granite_stairs||CgAAAQ8AdXBzaWRlX2Rvd25fYml0AAMQAHdlaXJkb19kaXJlY3Rpb24AAAAAAA==|
minecraft:polished_granite_stairs||CgAAAQ8AdXBzaWRlX2Rvd25fYml0AAMQAHdlaXJkb19kaXJlY3Rpb24AAAAAAA==|
minecraft:diorite_stairs||CgAAAQ8AdXBzaWRlX2Rvd25fYml0AAMQAHdlaXJkb19kaXJlY3Rpb24AAAAAAA==|
minecraft:polished_diorite_stairs||CgAAAQ8AdXBzaWRlX2Rvd25fYml0AAMQAHdlaXJkb19kaXJlY3Rpb24AAAAAAA==|
minecraft:andesite_stairs||CgAAAQ8AdXBzaWRlX2Rvd25fYml0AAMQAHdlaXJkb19kaXJlY3Rpb24AAAAAAA==|
minecraft:polished_andesite_stairs||CgAAAQ8AdXBzaWRlX2Rvd25fYml0AAMQAHdlaXJkb19kaXJlY3Rpb24AAAAAAA==|
minecraft:brick_stairs||CgAAAQ8AdXBzaWRlX2Rvd25fYml0AAMQAHdlaXJkb19kaXJlY3Rpb24AAAAAAA==|
minecraft:nether_brick_stairs||CgAAAQ8AdXBzaWRlX2Rvd25fYml0AAMQAHdlaXJkb19kaXJlY3Rpb24AAAAAAA==|
minecraft:red_nether_brick_stairs||CgAAAQ8AdXBzaWRlX2Rvd25fYml0AAMQAHdlaXJkb19kaXJlY3Rpb24AAAAAAA==|
minecraft:end_brick_stairs||CgAAAQ8AdXBzaWRlX2Rvd25fYml0AAMQAHdlaXJkb19kaXJlY3Rpb24AAAAAAA==|
minecraft:quartz_stairs||CgAAAQ8AdXBzaWRlX2Rvd25fYml0AAMQAHdlaXJkb19kaXJlY3Rpb24AAAAAAA==|
minecraft:smooth_quartz_stairs||CgAAAQ8AdXBzaWRlX2Rvd25fYml0AAMQAHdlaXJkb19kaXJlY3Rpb24AAAAAAA==|
minecraft:purpur_stairs||CgAAAQ8AdXBzaWRlX2Rvd25fYml0AAMQAHdlaXJkb19kaXJlY3Rpb24AAAAAAA==|
minecraft:prismarine_stairs||CgAAAQ8AdXBzaWRlX2Rvd25fYml0AAMQAHdlaXJkb19kaXJlY3Rpb24AAAAAAA==|
minecraft:dark_prismarine_stairs||CgAAAQ8AdXBzaWRlX2Rvd25fYml0AAMQAHdlaXJkb19kaXJlY3Rpb24AAAAAAA==|
minecraft:prismarine_bricks_stairs||CgAAAQ8AdXBzaWRlX2Rvd25fYml0AAMQAHdlaXJkb19kaXJlY3Rpb24AAAAAAA==|
minecraft:crimson_stairs||CgAAAQ8AdXBzaWRlX2Rvd25fYml0AAMQAHdlaXJkb19kaXJlY3Rpb24AAAAAAA==|
minecraft:warped_stairs||CgAAAQ8AdXBzaWRlX2Rvd25fYml0AAMQAHdlaXJkb19kaXJlY3Rpb24AAAAAAA==|
minecraft:blackstone_stairs||CgAAAQ8AdXBzaWRlX2Rvd25fYml0AAMQAHdlaXJkb19kaXJlY3Rpb24AAAAAAA==|
minecraft:polished_blackstone_stairs||CgAAAQ8AdXBzaWRlX2Rvd25fYml0AAMQAHdlaXJkb19kaXJlY3Rpb24AAAAAAA==|
minecraft:polished_blackstone_brick_stairs||CgAAAQ8AdXBzaWRlX2Rvd25fYml0AAMQAHdlaXJkb19kaXJlY3Rpb24AAAAAAA==|
minecraft:cobbled_deepslate_stairs||CgAAAQ8AdXBzaWRlX2Rvd25fYml0AAMQAHdlaXJkb19kaXJlY3Rpb24AAAAAAA==|
minecraft:deepslate_tile_stairs||CgAAAQ8AdXBzaWRlX2Rvd25fYml0AAMQAHdlaXJkb19kaXJlY3Rpb24AAAAAAA==|
minecraft:polished_deepslate_stairs||CgAAAQ8AdXBzaWRlX2Rvd25fYml0AAMQAHdlaXJkb19kaXJlY3Rpb24AAAAAAA==|
minecraft:deepslate_brick_stairs||CgAAAQ8AdXBzaWRlX2Rvd25fYml0AAMQAHdlaXJkb19kaXJlY3Rpb24AAAAAAA==|
minecraft:tuff_stairs||CgAAAQ8AdXBzaWRlX2Rvd25fYml0AAMQAHdlaXJkb19kaXJlY3Rpb24AAAAAAA==|
minecraft:polished_tuff_stairs||CgAAAQ8AdXBzaWRlX2Rvd25fYml0AAMQAHdlaXJkb19kaXJlY3Rpb24AAAAAAA==|
minecraft:tuff_brick_stairs||CgAAAQ8AdXBzaWRlX2Rvd25fYml0AAMQAHdlaXJkb19kaXJlY3Rpb24AAAAAAA==|
minecraft:mud_brick_stairs||CgAAAQ8AdXBzaWRlX2Rvd25fYml0AAMQAHdlaXJkb19kaXJlY3Rpb24AAAAAAA==|
minecraft:cut_copper_stairs||CgAAAQ8AdXBzaWRlX2Rvd25fYml0AAMQAHdlaXJkb19kaXJlY3Rpb24AAAAAAA==|
minecraft:exposed_cut_copper_stairs||CgAAAQ8AdXBzaWRlX2Rvd25fYml0AAMQAHdlaXJkb19kaXJlY3Rpb24AAAAAAA==|
minecraft:weathered_cut_copper_stairs||CgAAAQ8AdXBzaWRlX2Rvd25fYml0AAMQAHdlaXJkb19kaXJlY3Rpb24AAAAAAA==|
minecraft:oxidized_cut_copper_stairs||CgAAAQ8AdXBzaWRlX2Rvd25fYml0AAMQAHdlaXJkb19kaXJlY3Rpb24AAAAAAA==|
minecraft:waxed_cut_copper_stairs||CgAAAQ8AdXBzaWRlX2Rvd25fYml0AAMQAHdlaXJkb19kaXJlY3Rpb24AAAAAAA==|
minecraft:waxed_exposed_cut_copper_stairs||CgAAAQ8AdXBzaWRlX2Rvd25fYml0AAMQAHdlaXJkb19kaXJlY3Rpb24AAAAAAA==|
minecraft:waxed_weathered_cut_copper_stairs||CgAAAQ8AdXBzaWRlX2Rvd25fYml0AAMQAHdlaXJkb19kaXJlY3Rpb24AAAAAAA==|
minecraft:waxed_oxidized_cut_copper_stairs||CgAAAQ8AdXBzaWRlX2Rvd25fYml0AAMQAHdlaXJkb19kaXJlY3Rpb24AAAAAAA==|
minecraft:resin_brick_stairs||CgAAAQ8AdXBzaWRlX2Rvd25fYml0AAMQAHdlaXJkb19kaXJlY3Rpb24AAAAAAA==|
minecraft:wooden_door|||
minecraft:spruce_door|||
minecraft:birch_door|||
minecraft:jungle_door|||
minecraft:acacia_door|||
minecraft:dark_oak_door|||
minecraft:mangrove_door|||
minecraft:cherry_door|||
minecraft:pale_oak_door|||
minecraft:bamboo_door|||
minecraft:iron_door|||
minecraft:crimson_door|||
minecraft:warped_door|||
minecraft:copper_door|||
minecraft:exposed_copper_door|||
minecraft:weathered_copper_door|||
minecraft:oxidized_copper_door|||
minecraft:waxed_copper_door|||
minecraft:waxed_exposed_copper_door|||
minecraft:waxed_weathered_copper_door|||
minecraft:waxed_oxidized_copper_door|||
minecraft:trapdoor||CgAAAwkAZGlyZWN0aW9uAAAAAAEIAG9wZW5fYml0AAEPAHVwc2lkZV9kb3duX2JpdAAA|
minecraft:spruce_trapdoor||CgAAAwkAZGlyZWN0aW9uAAAAAAEIAG9wZW5fYml0AAEPAHVwc2lkZV9kb3duX2JpdAAA|
minecraft:birch_trapdoor||CgAAAwkAZGlyZWN0aW9uAAAAAAEIAG9wZW5fYml0AAEPAHVwc2lkZV9kb3duX2JpdAAA|
minecraft:jungle_trapdoor||CgAAAwkAZGlyZWN0aW9uAAAAAAEIAG9wZW5fYml0AAEPAHVwc2lkZV9kb3duX2JpdAAA|
minecraft:acacia_trapdoor||CgAAAwkAZGlyZWN0aW9uAAAAAAEIAG9wZW5fYml0AAEPAHVwc2lkZV9kb3duX2JpdAAA|
minecraft:dark_oak_trapdoor||CgAAAwkAZGlyZWN0aW9uAAAAAAEIAG9wZW5fYml0AAEPAHVwc2lkZV9kb3duX2JpdAAA|
minecraft:mangrove_trapdoor||CgAAAwkAZGlyZWN0aW9uAAAAAAEIAG9wZW5fYml0AAEPAHVwc2lkZV9kb3duX2JpdAAA|
minecraft:cherry_trapdoor||CgAAAwkAZGlyZWN0aW9uAAAAAAEIAG9wZW5fYml0AAEPAHVwc2lkZV9kb3duX2JpdAAA|
minecraft:pale_oak_trapdoor||CgAAAwkAZGlyZWN0aW9uAAAAAAEIAG9wZW5fYml0AAEPAHVwc2lkZV9kb3duX2JpdAAA|
minecraft:bamboo_trapdoor||CgAAAwkAZGlyZWN0aW9uAAAAAAEIAG9wZW5fYml0AAEPAHVwc2lkZV9kb3duX2JpdAAA|
minecraft:iron_trapdoor||CgAAAwkAZGlyZWN0aW9uAAAAAAEIAG9wZW5fYml0AAEPAHVwc2lkZV9kb3duX2JpdAAA|
minecraft:crimson_trapdoor||CgAAAwkAZGlyZWN0aW9uAAAAAAEIAG9wZW5fYml0AAEPAHVwc2lkZV9kb3duX2JpdAAA|
minecraft:warped_trapdoor||CgAAAwkAZGlyZWN0aW9uAAAAAAEIAG9wZW5fYml0AAEPAHVwc2lkZV9kb3duX2JpdAAA|
minecraft:copper_trapdoor||CgAAAwkAZGlyZWN0aW9uAAAAAAEIAG9wZW5fYml0AAEPAHVwc2lkZV9kb3duX2JpdAAA|
minecraft:exposed_copper_trapdoor||CgAAAwkAZGlyZWN0aW9uAAAAAAEIAG9wZW5fYml0AAEPAHVwc2lkZV9kb3duX2JpdAAA|
minecraft:weathered_copper_trapdoor||CgAAAwkAZGlyZWN0aW9uAAAAAAEIAG9wZW5fYml0AAEPAHVwc2lkZV9kb3duX2JpdAAA|
minecraft:oxidized_copper_trapdoor||CgAAAwkAZGlyZWN0aW9uAAAAAAEIAG9wZW5fYml0AAEPAHVwc2lkZV9kb3duX2JpdAAA|
minecraft:waxed_copper_trapdoor||CgAAAwkAZGlyZWN0aW9uAAAAAAEIAG9wZW5fYml0AAEPAHVwc2lkZV9kb3duX2JpdAAA|
minecraft:waxed_exposed_copper_trapdoor||CgAAAwkAZGlyZWN0aW9uAAAAAAEIAG9wZW5fYml0AAEPAHVwc2lkZV9kb3duX2JpdAAA|
minecraft:waxed_weathered_copper_trapdoor||CgAAAwkAZGlyZWN0aW9uAAAAAAEIAG9wZW5fYml0AAEPAHVwc2lkZV9kb3duX2JpdAAA|
minecraft:waxed_oxidized_copper_trapdoor||CgAAAwkAZGlyZWN0aW9uAAAAAAEIAG9wZW5fYml0AAEPAHVwc2lkZV9kb3duX2JpdAAA|
minecraft:iron_bars|||
minecraft:glass|||
minecraft:white_stained_glass|||
minecraft:light_gray_stained_glass|||
minecraft:gray_stained_glass|||
minecraft:black_stained_glass|||
minecraft:brown_stained_glass|||
minecraft:red_stained_glass|||
minecraft:orange_stained_glass|||
minecraft:yellow_stained_glass|||
minecraft:lime_stained_glass|||
minecraft:green_stained_glass|||
minecraft:cyan_stained_glass|||
minecraft:light_blue_stained_glass|||
minecraft:blue_stained_glass|||
minecraft:purple_stained_glass|||
minecraft:magenta_stained_glass|||
minecraft:pink_stained_glass|||
minecraft:tinted_glass|||
minecraft:glass_pane|||
minecraft:white_stained_glass_pane|||
minecraft:light_gray_stained_glass_pane|||
minecraft:gray_stained_glass_pane|||
minecraft:black_stained_glass_pane|||
minecraft:brown_stained_glass_pane|||
minecraft:red_stained_glass_pane|||
minecraft:orange_stained_glass_pane|||
minecraft:yellow_stained_glass_pane|||
minecraft:lime_stained_glass_pane|||
minecraft:green_stained_glass_pane|||
minecraft:cyan_stained_glass_pane|||
minecraft:light_blue_stained_glass_pane|||
minecraft:blue_stained_glass_pane|||
minecraft:purple_stained_glass_pane|||
minecraft:magenta_stained_glass_pane|||
minecraft:pink_stained_glass_pane|||
minecraft:ladder||CgAAAxAAZmFjaW5nX2RpcmVjdGlvbgAAAAAA|
minecraft:scaffolding||CgAAAwkAc3RhYmlsaXR5AAAAAAEPAHN0YWJpbGl0eV9jaGVjawAA|
minecraft:brick_block|||
minecraft:smooth_stone_slab||CgAACBcAbWluZWNyYWZ0OnZlcnRpY2FsX2hhbGYGAGJvdHRvbQA=|
minecraft:normal_stone_slab||CgAACBcAbWluZWNyYWZ0OnZlcnRpY2FsX2hhbGYGAGJvdHRvbQA=|
minecraft:cobblestone_slab||CgAACBcAbWluZWNyYWZ0OnZlcnRpY2FsX2hhbGYGAGJvdHRvbQA=|
minecraft:mossy_cobblestone_slab||CgAACBcAbWluZWNyYWZ0OnZlcnRpY2FsX2hhbGYGAGJvdHRvbQA=|
minecraft:oak_slab||CgAACBcAbWluZWNyYWZ0OnZlcnRpY2FsX2hhbGYGAGJvdHRvbQA=|
minecraft:spruce_slab||CgAACBcAbWluZWNyYWZ0OnZlcnRpY2FsX2hhbGYGAGJvdHRvbQA=|
minecraft:birch_slab||CgAACBcAbWluZWNyYWZ0OnZlcnRpY2FsX2hhbGYGAGJvdHRvbQA=|
minecraft:jungle_slab||CgAACBcAbWluZWNyYWZ0OnZlcnRpY2FsX2hhbGYGAGJvdHRvbQA=|
minecraft:acacia_slab||CgAACBcAbWluZWNyYWZ0OnZlcnRpY2FsX2hhbGYGAGJvdHRvbQA=|
minecraft:dark_oak_slab||CgAACBcAbWluZWNyYWZ0OnZlcnRpY2FsX2hhbGYGAGJvdHRvbQA=|
minecraft:mangrove_slab||CgAACBcAbWluZWNyYWZ0OnZlcnRpY2FsX2hhbGYGAGJvdHRvbQA=|
minecraft:cherry_slab||CgAACBcAbWluZWNyYWZ0OnZlcnRpY2FsX2hhbGYGAGJvdHRvbQA=|
minecraft:pale_oak_slab||CgAACBcAbWluZWNyYWZ0OnZlcnRpY2FsX2hhbGYGAGJvdHRvbQA=|
minecraft:bamboo_slab||CgAACBcAbWluZWNyYWZ0OnZlcnRpY2FsX2hhbGYGAGJvdHRvbQA=|
minecraft:bamboo_mosaic_slab||CgAACBcAbWluZWNyYWZ0OnZlcnRpY2FsX2hhbGYGAGJvdHRvbQA=|
minecraft:stone_brick_slab||CgAACBcAbWluZWNyYWZ0OnZlcnRpY2FsX2hhbGYGAGJvdHRvbQA=|
minecraft:mossy_stone_brick_slab||CgAACBcAbWluZWNyYWZ0OnZlcnRpY2FsX2hhbGYGAGJvdHRvbQA=|
minecraft:sandstone_slab||CgAACBcAbWluZWNyYWZ0OnZlcnRpY2FsX2hhbGYGAGJvdHRvbQA=|
minecraft:cut_sandstone_slab||CgAACBcAbWluZWNyYWZ0OnZlcnRpY2FsX2hhbGYGAGJvdHRvbQA=|
minecraft:smooth_sandstone_slab||CgAACBcAbWluZWNyYWZ0OnZlcnRpY2FsX2hhbGYGAGJvdHRvbQA=|
minecraft:red_sandstone_slab||CgAACBcAbWluZWNyYWZ0OnZlcnRpY2FsX2hhbGYGAGJvdHRvbQA=|
minecraft:cut_red_sandstone_slab||CgAACBcAbWluZWNyYWZ0OnZlcnRpY2FsX2hhbGYGAGJvdHRvbQA=|
minecraft:smooth_red_sandstone_slab||CgAACBcAbWluZWNyYWZ0OnZlcnRpY2FsX2hhbGYGAGJvdHRvbQA=|
minecraft:granite_slab||CgAACBcAbWluZWNyYWZ0OnZlcnRpY2FsX2hhbGYGAGJvdHRvbQA=|
minecraft:polished_granite_slab||CgAACBcAbWluZWNyYWZ0OnZlcnRpY2FsX2hhbGYGAGJvdHRvbQA=|
minecraft:diorite_slab||CgAACBcAbWluZWNyYWZ0OnZlcnRpY2FsX2hhbGYGAGJvdHRvbQA=|
minecraft:polished_diorite_slab||CgAACBcAbWluZWNyYWZ0OnZlcnRpY2FsX2hhbGYGAGJvdHRvbQA=|
minecraft:andesite_slab||CgAACBcAbWluZWNyYWZ0OnZlcnRpY2FsX2hhbGYGAGJvdHRvbQA=|
minecraft:polished_andesite_slab||CgAACBcAbWluZWNyYWZ0OnZlcnRpY2FsX2hhbGYGAGJvdHRvbQA=|
minecraft:brick_slab||CgAACBcAbWluZWNyYWZ0OnZlcnRpY2FsX2hhbGYGAGJvdHRvbQA=|
minecraft:nether_brick_slab||CgAACBcAbWluZWNyYWZ0OnZlcnRpY2FsX2hhbGYGAGJvdHRvbQA=|
minecraft:red_nether_brick_slab||CgAACBcAbWluZWNyYWZ0OnZlcnRpY2FsX2hhbGYGAGJvdHRvbQA=|
minecraft:end_stone_brick_slab||CgAACBcAbWluZWNyYWZ0OnZlcnRpY2FsX2hhbGYGAGJvdHRvbQA=|
minecraft:quartz_slab||CgAACBcAbWluZWNyYWZ0OnZlcnRpY2FsX2hhbGYGAGJvdHRvbQA=|
minecraft:smooth_quartz_slab||CgAACBcAbWluZWNyYWZ0OnZlcnRpY2FsX2hhbGYGAGJvdHRvbQA=|
minecraft:purpur_slab||CgAACBcAbWluZWNyYWZ0OnZlcnRpY2FsX2hhbGYGAGJvdHRvbQA=|
minecraft:prismarine_slab||CgAACBcAbWluZWNyYWZ0OnZlcnRpY2FsX2hhbGYGAGJvdHRvbQA=|
minecraft:dark_prismarine_slab||CgAACBcAbWluZWNyYWZ0OnZlcnRpY2FsX2hhbGYGAGJvdHRvbQA=|
minecraft:prismarine_brick_slab||CgAACBcAbWluZWNyYWZ0OnZlcnRpY2FsX2hhbGYGAGJvdHRvbQA=|
minecraft:crimson_slab||CgAACBcAbWluZWNyYWZ0OnZlcnRpY2FsX2hhbGYGAGJvdHRvbQA=|
minecraft:warped_slab||CgAACBcAbWluZWNyYWZ0OnZlcnRpY2FsX2hhbGYGAGJvdHRvbQA=|
minecraft:blackstone_slab||CgAACBcAbWluZWNyYWZ0OnZlcnRpY2FsX2hhbGYGAGJvdHRvbQA=|
minecraft:polished_blackstone_slab||CgAACBcAbWluZWNyYWZ0OnZlcnRpY2FsX2hhbGYGAGJvdHRvbQA=|
minecraft:polished_blackstone_brick_slab||CgAACBcAbWluZWNyYWZ0OnZlcnRpY2FsX2hhbGYGAGJvdHRvbQA=|
minecraft:cobbled_deepslate_slab||CgAACBcAbWluZWNyYWZ0OnZlcnRpY2FsX2hhbGYGAGJvdHRvbQA=|
minecraft:polished_deepslate_slab||CgAACBcAbWluZWNyYWZ0OnZlcnRpY2FsX2hhbGYGAGJvdHRvbQA=|
minecraft:deepslate_tile_slab||CgAACBcAbWluZWNyYWZ0OnZlcnRpY2FsX2hhbGYGAGJvdHRvbQA=|
minecraft:deepslate_brick_slab||CgAACBcAbWluZWNyYWZ0OnZlcnRpY2FsX2hhbGYGAGJvdHRvbQA=|
minecraft:tuff_slab||CgAACBcAbWluZWNyYWZ0OnZlcnRpY2FsX2hhbGYGAGJvdHRvbQA=|
minecraft:polished_tuff_slab||CgAACBcAbWluZWNyYWZ0OnZlcnRpY2FsX2hhbGYGAGJvdHRvbQA=|
minecraft:tuff_brick_slab||CgAACBcAbWluZWNyYWZ0OnZlcnRpY2FsX2hhbGYGAGJvdHRvbQA=|
minecraft:mud_brick_slab||CgAACBcAbWluZWNyYWZ0OnZlcnRpY2FsX2hhbGYGAGJvdHRvbQA=|
minecraft:cut_copper_slab||CgAACBcAbWluZWNyYWZ0OnZlcnRpY2FsX2hhbGYGAGJvdHRvbQA=|
minecraft:exposed_cut_copper_slab||CgAACBcAbWluZWNyYWZ0OnZlcnRpY2FsX2hhbGYGAGJvdHRvbQA=|
minecraft:weathered_cut_copper_slab||CgAACBcAbWluZWNyYWZ0OnZlcnRpY2FsX2hhbGYGAGJvdHRvbQA=|
minecraft:oxidized_cut_copper_slab||CgAACBcAbWluZWNyYWZ0OnZlcnRpY2FsX2hhbGYGAGJvdHRvbQA=|
minecraft:waxed_cut_copper_slab||CgAACBcAbWluZWNyYWZ0OnZlcnRpY2FsX2hhbGYGAGJvdHRvbQA=|
minecraft:waxed_exposed_cut_copper_slab||CgAACBcAbWluZWNyYWZ0OnZlcnRpY2FsX2hhbGYGAGJvdHRvbQA=|
minecraft:waxed_weathered_cut_copper_slab||CgAACBcAbWluZWNyYWZ0OnZlcnRpY2FsX2hhbGYGAGJvdHRvbQA=|
minecraft:waxed_oxidized_cut_copper_slab||CgAACBcAbWluZWNyYWZ0OnZlcnRpY2FsX2hhbGYGAGJvdHRvbQA=|
minecraft:resin_brick_slab||CgAACBcAbWluZWNyYWZ0OnZlcnRpY2FsX2hhbGYGAGJvdHRvbQA=|
minecraft:stone_bricks|||
minecraft:mossy_stone_bricks|||
minecraft:cracked_stone_bricks|||
minecraft:chiseled_stone_bricks|||
minecraft:smooth_stone|||
minecraft:end_bricks|||
minecraft:polished_blackstone_bricks|||
minecraft:cracked_polished_blackstone_bricks|||
minecraft:gilded_blackstone|||
minecraft:chiseled_polished_blackstone|||
minecraft:deepslate_tiles|||
minecraft:cracked_deepslate_tiles|||
minecraft:deepslate_bricks|||
minecraft:tuff_bricks|||
minecraft:cracked_deepslate_bricks|||
minecraft:chiseled_deepslate|||
minecraft:chiseled_tuff|||
minecraft:chiseled_tuff_bricks|||
minecraft:cobblestone|||
minecraft:mossy_cobblestone|||
minecraft:cobbled_deepslate|||
minecraft:sandstone|||
minecraft:chiseled_sandstone|||
minecraft:cut_sandstone|||
minecraft:smooth_sandstone|||
minecraft:red_sandstone|||
minecraft:chiseled_red_sandstone|||
minecraft:cut_red_sandstone|||
minecraft:smooth_red_sandstone|||
minecraft:coal_block|||
minecraft:dried_kelp_block|||
minecraft:copper_block|||
minecraft:weathered_copper|||
minecraft:exposed_copper|||
minecraft:oxidized_copper|||
minecraft:waxed_copper|||
minecraft:waxed_exposed_copper|||
minecraft:waxed_weathered_copper|||
minecraft:waxed_oxidized_copper|||
minecraft:copper_grate|||
minecraft:exposed_copper_grate|||
minecraft:weathered_copper_grate|||
minecraft:oxidized_copper_grate|||
minecraft:waxed_copper_grate|||
minecraft:waxed_exposed_copper_grate|||
minecraft:waxed_weathered_copper_grate|||
minecraft:waxed_oxidized_copper_grate|||
minecraft:cut_copper|||
minecraft:exposed_cut_copper|||
minecraft:weathered_cut_copper|||
minecraft:oxidized_cut_copper|||
minecraft:waxed_cut_copper|||
minecraft:waxed_exposed_cut_copper|||
minecraft:waxed_weathered_cut_copper|||
minecraft:waxed_oxidized_cut_copper|||
minecraft:chiseled_copper|||
minecraft:exposed_chiseled_copper|||
minecraft:weathered_chiseled_copper|||
minecraft:oxidized_chiseled_copper|||
minecraft:waxed_chiseled_copper|||
minecraft:waxed_exposed_chiseled_copper|||
minecraft:waxed_oxidized_chiseled_copper|||
minecraft:waxed_weathered_chiseled_copper|||
minecraft:copper_bulb||CgAAAQMAbGl0AAELAHBvd2VyZWRfYml0AAA=|
minecraft:exposed_copper_bulb||CgAAAQMAbGl0AAELAHBvd2VyZWRfYml0AAA=|
minecraft:weathered_copper_bulb||CgAAAQMAbGl0AAELAHBvd2VyZWRfYml0AAA=|
minecraft:oxidized_copper_bulb||CgAAAQMAbGl0AAELAHBvd2VyZWRfYml0AAA=|
minecraft:waxed_copper_bulb||CgAAAQMAbGl0AAELAHBvd2VyZWRfYml0AAA=|
minecraft:waxed_exposed_copper_bulb||CgAAAQMAbGl0AAELAHBvd2VyZWRfYml0AAA=|
minecraft:waxed_weathered_copper_bulb||CgAAAQMAbGl0AAELAHBvd2VyZWRfYml0AAA=|
minecraft:waxed_oxidized_copper_bulb||CgAAAQMAbGl0AAELAHBvd2VyZWRfYml0AAA=|
minecraft:iron_block|||
minecraft:gold_block|||
minecraft:emerald_block|||
minecraft:diamond_block|||
minecraft:lapis_block|||
minecraft:raw_copper_block|||
minecraft:raw_iron_block|||
minecraft:raw_gold_block|||
minecraft:quartz_block||CgAACAsAcGlsbGFyX2F4aXMBAHkA|
minecraft:quartz_bricks|||
minecraft:quartz_pillar||CgAACAsAcGlsbGFyX2F4aXMBAHkA|
minecraft:chiseled_quartz_block||CgAACAsAcGlsbGFyX2F4aXMBAHkA|
minecraft:smooth_quartz||CgAACAsAcGlsbGFyX2F4aXMBAHkA|
minecraft:prismarine|||
minecraft:prismarine_bricks|||
minecraft:dark_prismarine|||
minecraft:slime|||
minecraft:honey_block|||
minecraft:honeycomb_block|||
minecraft:resin_block|||
minecraft:hay_block||CgAAAwoAZGVwcmVjYXRlZAAAAAAICwBwaWxsYXJfYXhpcwEAeQA=|
minecraft:bone_block||CgAAAwoAZGVwcmVjYXRlZAAAAAAICwBwaWxsYXJfYXhpcwEAeQA=|
minecraft:resin_bricks|||
minecraft:chiseled_resin_bricks|||
minecraft:nether_brick|||
minecraft:red_nether_brick|||
minecraft:chiseled_nether_bricks|||
minecraft:cracked_nether_bricks|||
minecraft:netherite_block|||
minecraft:lodestone|||
minecraft:white_wool|||
minecraft:light_gray_wool|||
minecraft:gray_wool|||
minecraft:black_wool|||
minecraft:brown_wool|||
minecraft:red_wool|||
minecraft:orange_wool|||
minecraft:yellow_wool|||
minecraft:lime_wool|||
minecraft:green_wool|||
minecraft:cyan_wool|||
minecraft:light_blue_wool|||
minecraft:blue_wool|||
minecraft:purple_wool|||
minecraft:magenta_wool|||
minecraft:pink_wool|||
minecraft:white_carpet|||
minecraft:light_gray_carpet|||
minecraft:gray_carpet|||
minecraft:black_carpet|||
minecraft:brown_carpet|||
minecraft:red_carpet|||
minecraft:orange_carpet|||
minecraft:yellow_carpet|||
minecraft:lime_carpet|||
minecraft:green_carpet|||
minecraft:cyan_carpet|||
minecraft:light_blue_carpet|||
minecraft:blue_carpet|||
minecraft:purple_carpet|||
minecraft:magenta_carpet|||
minecraft:pink_carpet|||
minecraft:white_concrete_powder|||
minecraft:light_gray_concrete_powder|||
minecraft:gray_concrete_powder|||
minecraft:black_concrete_powder|||
minecraft:brown_concrete_powder|||
minecraft:red_concrete_powder|||
minecraft:orange_concrete_powder|||
minecraft:yellow_concrete_powder|||
minecraft:lime_concrete_powder|||
minecraft:green_concrete_powder|||
minecraft:cyan_concrete_powder|||
minecraft:light_blue_concrete_powder|||
minecraft:blue_concrete_powder|||
minecraft:purple_concrete_powder|||
minecraft:magenta_concrete_powder|||
minecraft:pink_concrete_powder|||
minecraft:white_concrete|||
minecraft:light_gray_concrete|||
minecraft:gray_concrete|||
minecraft:black_concrete|||
minecraft:brown_concrete|||
minecraft:red_concrete|||
minecraft:orange_concrete|||
minecraft:yellow_concrete|||
minecraft:lime_concrete|||
minecraft:green_concrete|||
minecraft:cyan_concrete|||
minecraft:light_blue_concrete|||
minecraft:blue_concrete|||
minecraft:purple_concrete|||
minecraft:magenta_concrete|||
minecraft:pink_concrete|||
minecraft:hardened_clay|||
minecraft:white_terracotta|||
minecraft:light_gray_terracotta|||
minecraft:gray_terracotta|||
minecraft:black_terracotta|||
minecraft:brown_terracotta|||
minecraft:red_terracotta|||
minecraft:orange_terracotta|||
minecraft:yellow_terracotta|||
minecraft:lime_terracotta|||
minecraft:green_terracotta|||
minecraft:cyan_terracotta|||
minecraft:light_blue_terracotta|||
minecraft:blue_terracotta|||
minecraft:purple_terracotta|||
minecraft:magenta_terracotta|||
minecraft:pink_terracotta|||
minecraft:white_glazed_terracotta||CgAAAxAAZmFjaW5nX2RpcmVjdGlvbgAAAAAA|
minecraft:silver_glazed_terracotta||CgAAAxAAZmFjaW5nX2RpcmVjdGlvbgAAAAAA|
minecraft:gray_glazed_terracotta||CgAAAxAAZmFjaW5nX2RpcmVjdGlvbgAAAAAA|
minecraft:black_glazed_terracotta||CgAAAxAAZmFjaW5nX2RpcmVjdGlvbgAAAAAA|
minecraft:brown_glazed_terracotta||CgAAAxAAZmFjaW5nX2RpcmVjdGlvbgAAAAAA|
minecraft:red_glazed_terracotta||CgAAAxAAZmFjaW5nX2RpcmVjdGlvbgAAAAAA|
minecraft:orange_glazed_terracotta||CgAAAxAAZmFjaW5nX2RpcmVjdGlvbgAAAAAA|
minecraft:yellow_glazed_terracotta||CgAAAxAAZmFjaW5nX2RpcmVjdGlvbgAAAAAA|
minecraft:lime_glazed_terracotta||CgAAAxAAZmFjaW5nX2RpcmVjdGlvbgAAAAAA|
minecraft:green_glazed_terracotta||CgAAAxAAZmFjaW5nX2RpcmVjdGlvbgAAAAAA|
minecraft:cyan_glazed_terracotta||CgAAAxAAZmFjaW5nX2RpcmVjdGlvbgAAAAAA|
minecraft:light_blue_glazed_terracotta||CgAAAxAAZmFjaW5nX2RpcmVjdGlvbgAAAAAA|
minecraft:blue_glazed_terracotta||CgAAAxAAZmFjaW5nX2RpcmVjdGlvbgAAAAAA|
minecraft:purple_glazed_terracotta||CgAAAxAAZmFjaW5nX2RpcmVjdGlvbgAAAAAA|
minecraft:magenta_glazed_terracotta||CgAAAxAAZmFjaW5nX2RpcmVjdGlvbgAAAAAA|
minecraft:pink_glazed_terracotta||CgAAAxAAZmFjaW5nX2RpcmVjdGlvbgAAAAAA|
minecraft:purpur_block||CgAACAsAcGlsbGFyX2F4aXMBAHkA|
minecraft:purpur_pillar||CgAACAsAcGlsbGFyX2F4aXMBAHkA|
minecraft:packed_mud|||
minecraft:mud_bricks|||
minecraft:nether_wart_block|||
minecraft:warped_wart_block|||
minecraft:shroomlight|||
minecraft:crimson_nylium|||
minecraft:warped_nylium|||
minecraft:netherrack|||
minecraft:soul_soil|||
#2
minecraft:grass_block|||
minecraft:podzol|||
minecraft:mycelium|||
minecraft:grass_path|||
minecraft:dirt|||
minecraft:coarse_dirt|||
minecraft:dirt_with_roots|||
minecraft:farmland||CgAAAxIAbW9pc3R1cml6ZWRfYW1vdW50AAAAAAA=|
minecraft:mud|||
minecraft:clay|||
minecraft:iron_ore|||
minecraft:gold_ore|||
minecraft:diamond_ore|||
minecraft:lapis_ore|||
minecraft:redstone_ore|||
minecraft:coal_ore|||
minecraft:copper_ore|||
minecraft:emerald_ore|||
minecraft:quartz_ore|||
minecraft:nether_gold_ore|||
minecraft:ancient_debris|||
minecraft:deepslate_iron_ore|||
minecraft:deepslate_gold_ore|||
minecraft:deepslate_diamond_ore|||
minecraft:deepslate_lapis_ore|||
minecraft:deepslate_redstone_ore|||
minecraft:deepslate_emerald_ore|||
minecraft:deepslate_coal_ore|||
minecraft:deepslate_copper_ore|||
minecraft:stone|||
minecraft:granite|||
minecraft:diorite|||
minecraft:andesite|||
minecraft:blackstone|||
minecraft:deepslate||CgAACAsAcGlsbGFyX2F4aXMBAHkA|
minecraft:tuff|||
minecraft:basalt||CgAACAsAcGlsbGFyX2F4aXMBAHkA|
minecraft:polished_granite|||
minecraft:polished_diorite|||
minecraft:polished_andesite|||
minecraft:polished_blackstone|||
minecraft:polished_deepslate|||
minecraft:polished_tuff|||
minecraft:polished_basalt||CgAACAsAcGlsbGFyX2F4aXMBAHkA|
minecraft:smooth_basalt|||
minecraft:gravel|||
minecraft:sand|||
minecraft:red_sand|||
minecraft:cactus||CgAAAwMAYWdlAAAAAAA=|
minecraft:oak_log||CgAACAsAcGlsbGFyX2F4aXMBAHkA|
minecraft:stripped_oak_log||CgAACAsAcGlsbGFyX2F4aXMBAHkA|
minecraft:spruce_log||CgAACAsAcGlsbGFyX2F4aXMBAHkA|
minecraft:stripped_spruce_log||CgAACAsAcGlsbGFyX2F4aXMBAHkA|
minecraft:birch_log||CgAACAsAcGlsbGFyX2F4aXMBAHkA|
minecraft:stripped_birch_log||CgAACAsAcGlsbGFyX2F4aXMBAHkA|
minecraft:jungle_log||CgAACAsAcGlsbGFyX2F4aXMBAHkA|
minecraft:stripped_jungle_log||CgAACAsAcGlsbGFyX2F4aXMBAHkA|
minecraft:acacia_log||CgAACAsAcGlsbGFyX2F4aXMBAHkA|
minecraft:stripped_acacia_log||CgAACAsAcGlsbGFyX2F4aXMBAHkA|
minecraft:dark_oak_log||CgAACAsAcGlsbGFyX2F4aXMBAHkA|
minecraft:stripped_dark_oak_log||CgAACAsAcGlsbGFyX2F4aXMBAHkA|
minecraft:mangrove_log||CgAACAsAcGlsbGFyX2F4aXMBAHkA|
minecraft:stripped_mangrove_log||CgAACAsAcGlsbGFyX2F4aXMBAHkA|
minecraft:cherry_log||CgAACAsAcGlsbGFyX2F4aXMBAHkA|
minecraft:stripped_cherry_log||CgAACAsAcGlsbGFyX2F4aXMBAHkA|
minecraft:pale_oak_log||CgAACAsAcGlsbGFyX2F4aXMBAHkA|
minecraft:stripped_pale_oak_log||CgAACAsAcGlsbGFyX2F4aXMBAHkA|
minecraft:crimson_stem||CgAACAsAcGlsbGFyX2F4aXMBAHkA|
minecraft:stripped_crimson_stem||CgAACAsAcGlsbGFyX2F4aXMBAHkA|
minecraft:warped_stem||CgAACAsAcGlsbGFyX2F4aXMBAHkA|
minecraft:stripped_warped_stem||CgAACAsAcGlsbGFyX2F4aXMBAHkA|
minecraft:oak_wood||CgAACAsAcGlsbGFyX2F4aXMBAHkA|
minecraft:stripped_oak_wood||CgAACAsAcGlsbGFyX2F4aXMBAHkA|
minecraft:spruce_wood||CgAACAsAcGlsbGFyX2F4aXMBAHkA|
minecraft:stripped_spruce_wood||CgAACAsAcGlsbGFyX2F4aXMBAHkA|
minecraft:birch_wood||CgAACAsAcGlsbGFyX2F4aXMBAHkA|
minecraft:stripped_birch_wood||CgAACAsAcGlsbGFyX2F4aXMBAHkA|
minecraft:jungle_wood||CgAACAsAcGlsbGFyX2F4aXMBAHkA|
minecraft:stripped_jungle_wood||CgAACAsAcGlsbGFyX2F4aXMBAHkA|
minecraft:acacia_wood||CgAACAsAcGlsbGFyX2F4aXMBAHkA|
minecraft:stripped_acacia_wood||CgAACAsAcGlsbGFyX2F4aXMBAHkA|
minecraft:dark_oak_wood||CgAACAsAcGlsbGFyX2F4aXMBAHkA|
minecraft:stripped_dark_oak_wood||CgAACAsAcGlsbGFyX2F4aXMBAHkA|
minecraft:mangrove_wood||CgAACAsAcGlsbGFyX2F4aXMBAHkA|
minecraft:stripped_mangrove_wood||CgAACAsAcGlsbGFyX2F4aXMBAHkA|
minecraft:cherry_wood||CgAACAsAcGlsbGFyX2F4aXMBAHkA|
minecraft:stripped_cherry_wood||CgAACAsAcGlsbGFyX2F4aXMBAHkA|
minecraft:pale_oak_wood||CgAACAsAcGlsbGFyX2F4aXMBAHkA|
minecraft:stripped_pale_oak_wood||CgAACAsAcGlsbGFyX2F4aXMBAHkA|
minecraft:crimson_hyphae||CgAACAsAcGlsbGFyX2F4aXMBAHkA|
minecraft:stripped_crimson_hyphae||CgAACAsAcGlsbGFyX2F4aXMBAHkA|
minecraft:warped_hyphae||CgAACAsAcGlsbGFyX2F4aXMBAHkA|
minecraft:stripped_warped_hyphae||CgAACAsAcGlsbGFyX2F4aXMBAHkA|
minecraft:bamboo_block||CgAACAsAcGlsbGFyX2F4aXMBAHkA|
minecraft:stripped_bamboo_block||CgAACAsAcGlsbGFyX2F4aXMBAHkA|
minecraft:oak_leaves||CgAAAQ4AcGVyc2lzdGVudF9iaXQAAQoAdXBkYXRlX2JpdAAA|
minecraft:spruce_leaves||CgAAAQ4AcGVyc2lzdGVudF9iaXQAAQoAdXBkYXRlX2JpdAAA|
minecraft:birch_leaves||CgAAAQ4AcGVyc2lzdGVudF9iaXQAAQoAdXBkYXRlX2JpdAAA|
minecraft:jungle_leaves||CgAAAQ4AcGVyc2lzdGVudF9iaXQAAQoAdXBkYXRlX2JpdAAA|
minecraft:acacia_leaves||CgAAAQ4AcGVyc2lzdGVudF9iaXQAAQoAdXBkYXRlX2JpdAAA|
minecraft:dark_oak_leaves||CgAAAQ4AcGVyc2lzdGVudF9iaXQAAQoAdXBkYXRlX2JpdAAA|
minecraft:mangrove_leaves||CgAAAQ4AcGVyc2lzdGVudF9iaXQAAQoAdXBkYXRlX2JpdAAA|
minecraft:cherry_leaves||CgAAAQ4AcGVyc2lzdGVudF9iaXQAAQoAdXBkYXRlX2JpdAAA|
minecraft:pale_oak_leaves||CgAAAQ4AcGVyc2lzdGVudF9iaXQAAQoAdXBkYXRlX2JpdAAA|
minecraft:azalea_leaves||CgAAAQ4AcGVyc2lzdGVudF9iaXQAAQoAdXBkYXRlX2JpdAAA|
minecraft:azalea_leaves_flowered||CgAAAQ4AcGVyc2lzdGVudF9iaXQAAQoAdXBkYXRlX2JpdAAA|
minecraft:oak_sapling||CgAAAQcAYWdlX2JpdAAA|
minecraft:spruce_sapling||CgAAAQcAYWdlX2JpdAAA|
minecraft:birch_sapling||CgAAAQcAYWdlX2JpdAAA|
minecraft:jungle_sapling||CgAAAQcAYWdlX2JpdAAA|
minecraft:acacia_sapling||CgAAAQcAYWdlX2JpdAAA|
minecraft:dark_oak_sapling||CgAAAQcAYWdlX2JpdAAA|
minecraft:mangrove_propagule||CgAAAQcAaGFuZ2luZwADDwBwcm9wYWd1bGVfc3RhZ2UAAAAAAA==|
minecraft:cherry_sapling||CgAAAQcAYWdlX2JpdAAA|
minecraft:pale_oak_sapling||CgAAAQcAYWdlX2JpdAAA|
minecraft:bee_nest||CgAAAwkAZGlyZWN0aW9uAAAAAAMLAGhvbmV5X2xldmVsAAAAAAA=|
minecraft:wheat_seeds|||
minecraft:pumpkin_seeds|||
minecraft:melon_seeds|||
minecraft:beetroot_seeds|||
minecraft:torchflower_seeds|||
minecraft:pitcher_pod|||
minecraft:wheat|||
minecraft:beetroot|||
minecraft:potato|||
minecraft:poisonous_potato|||
minecraft:carrot|||
minecraft:golden_carrot|||
minecraft:apple|||
minecraft:golden_apple|||
minecraft:enchanted_golden_apple|||
minecraft:melon_block|||
minecraft:melon_slice|||
minecraft:glistering_melon_slice|||
minecraft:sweet_berries|||
minecraft:glow_berries|||
minecraft:pumpkin||CgAACBwAbWluZWNyYWZ0OmNhcmRpbmFsX2RpcmVjdGlvbgUAc291dGgA|
minecraft:carved_pumpkin||CgAACBwAbWluZWNyYWZ0OmNhcmRpbmFsX2RpcmVjdGlvbgUAc291dGgA|
minecraft:lit_pumpkin||CgAACBwAbWluZWNyYWZ0OmNhcmRpbmFsX2RpcmVjdGlvbgUAc291dGgA|
minecraft:honeycomb|||
minecraft:resin_clump||CgAAAxkAbXVsdGlfZmFjZV9kaXJlY3Rpb25fYml0cwAAAAAA|
minecraft:fern|||
minecraft:large_fern||CgAAAQ8AdXBwZXJfYmxvY2tfYml0AAA=|
minecraft:short_grass|||
minecraft:tall_grass||CgAAAQ8AdXBwZXJfYmxvY2tfYml0AAA=|
minecraft:nether_sprouts|||
minecraft:fire_coral|||
minecraft:brain_coral|||
minecraft:bubble_coral|||
minecraft:tube_coral|||
minecraft:horn_coral|||
minecraft:dead_fire_coral|||
minecraft:dead_brain_coral|||
minecraft:dead_bubble_coral|||
minecraft:dead_tube_coral|||
minecraft:dead_horn_coral|||
minecraft:fire_coral_fan||CgAAAxMAY29yYWxfZmFuX2RpcmVjdGlvbgAAAAAA|
minecraft:brain_coral_fan||CgAAAxMAY29yYWxfZmFuX2RpcmVjdGlvbgAAAAAA|
minecraft:bubble_coral_fan||CgAAAxMAY29yYWxfZmFuX2RpcmVjdGlvbgAAAAAA|
minecraft:tube_coral_fan||CgAAAxMAY29yYWxfZmFuX2RpcmVjdGlvbgAAAAAA|
minecraft:horn_coral_fan||CgAAAxMAY29yYWxfZmFuX2RpcmVjdGlvbgAAAAAA|
minecraft:dead_fire_coral_fan||CgAAAxMAY29yYWxfZmFuX2RpcmVjdGlvbgAAAAAA|
minecraft:dead_brain_coral_fan||CgAAAxMAY29yYWxfZmFuX2RpcmVjdGlvbgAAAAAA|
minecraft:dead_bubble_coral_fan||CgAAAxMAY29yYWxfZmFuX2RpcmVjdGlvbgAAAAAA|
minecraft:dead_tube_coral_fan||CgAAAxMAY29yYWxfZmFuX2RpcmVjdGlvbgAAAAAA|
minecraft:dead_horn_coral_fan||CgAAAxMAY29yYWxfZmFuX2RpcmVjdGlvbgAAAAAA|
minecraft:crimson_roots|||
minecraft:warped_roots|||
minecraft:dandelion|||
minecraft:poppy|||
minecraft:blue_orchid|||
minecraft:allium|||
minecraft:azure_bluet|||
minecraft:red_tulip|||
minecraft:orange_tulip|||
minecraft:white_tulip|||
minecraft:pink_tulip|||
minecraft:oxeye_daisy|||
minecraft:cornflower|||
minecraft:lily_of_the_valley|||
minecraft:sunflower||CgAAAQ8AdXBwZXJfYmxvY2tfYml0AAA=|
minecraft:lilac||CgAAAQ8AdXBwZXJfYmxvY2tfYml0AAA=|
minecraft:rose_bush||CgAAAQ8AdXBwZXJfYmxvY2tfYml0AAA=|
minecraft:peony||CgAAAQ8AdXBwZXJfYmxvY2tfYml0AAA=|
minecraft:pitcher_plant||CgAAAQ8AdXBwZXJfYmxvY2tfYml0AAA=|
minecraft:pink_petals||CgAAAwYAZ3Jvd3RoAAAAAAgcAG1pbmVjcmFmdDpjYXJkaW5hbF9kaXJlY3Rpb24FAHNvdXRoAA==|
minecraft:wither_rose|||
minecraft:torchflower|||
minecraft:closed_eyeblossom|||
minecraft:open_eyeblossom|||
minecraft:white_dye|||
minecraft:light_gray_dye|||
minecraft:gray_dye|||
minecraft:black_dye|||
minecraft:brown_dye|||
minecraft:red_dye|||
minecraft:orange_dye|||
minecraft:yellow_dye|||
minecraft:lime_dye|||
minecraft:green_dye|||
minecraft:cyan_dye|||
minecraft:light_blue_dye|||
minecraft:blue_dye|||
minecraft:purple_dye|||
minecraft:magenta_dye|||
minecraft:pink_dye|||
minecraft:ink_sac|||
minecraft:glow_ink_sac|||
minecraft:cocoa_beans|||
minecraft:lapis_lazuli|||
minecraft:bone_meal|||
minecraft:vine||CgAAAxMAdmluZV9kaXJlY3Rpb25fYml0cwAAAAAA|
minecraft:weeping_vines||CgAAAxEAd2VlcGluZ192aW5lc19hZ2UAAAAAAA==|
minecraft:twisting_vines||CgAAAxIAdHdpc3RpbmdfdmluZXNfYWdlAAAAAAA=|
minecraft:waterlily|||
minecraft:seagrass||CgAACA4Ac2VhX2dyYXNzX3R5cGUHAGRlZmF1bHQA|
minecraft:kelp|||
minecraft:deadbush|||
minecraft:bamboo||CgAAAQcAYWdlX2JpdAAIEABiYW1ib29fbGVhZl9zaXplCQBub19sZWF2ZXMIFgBiYW1ib29fc3RhbGtfdGhpY2tuZXNzBAB0aGluAA==|
minecraft:snow|||
minecraft:ice|||
minecraft:packed_ice|||
minecraft:blue_ice|||
minecraft:snow_layer||CgAAAQsAY292ZXJlZF9iaXQAAwYAaGVpZ2h0AAAAAAA=|
minecraft:pointed_dripstone||CgAACBMAZHJpcHN0b25lX3RoaWNrbmVzcwMAdGlwAQcAaGFuZ2luZwEA|
minecraft:dripstone_block|||
minecraft:moss_carpet|||
minecraft:moss_block|||
minecraft:pale_moss_carpet||CgAACBoAcGFsZV9tb3NzX2NhcnBldF9zaWRlX2Vhc3QEAG5vbmUIGwBwYWxlX21vc3NfY2FycGV0X3NpZGVfbm9ydGgEAG5vbmUIGwBwYWxlX21vc3NfY2FycGV0X3NpZGVfc291dGgEAG5vbmUIGgBwYWxlX21vc3NfY2FycGV0X3NpZGVfd2VzdAQAbm9uZQEPAHVwcGVyX2Jsb2NrX2JpdAAA|
minecraft:pale_moss_block|||
minecraft:pale_hanging_moss||CgAAAQMAdGlwAAA=|
minecraft:hanging_roots|||
minecraft:mangrove_roots|||
minecraft:muddy_mangrove_roots||CgAACAsAcGlsbGFyX2F4aXMBAHkA|
minecraft:big_dripleaf||CgAAAREAYmlnX2RyaXBsZWFmX2hlYWQBCBEAYmlnX2RyaXBsZWFmX3RpbHQEAG5vbmUIHABtaW5lY3JhZnQ6Y2FyZGluYWxfZGlyZWN0aW9uBQBzb3V0aAA=|
minecraft:small_dripleaf_block||CgAACBwAbWluZWNyYWZ0OmNhcmRpbmFsX2RpcmVjdGlvbgQAZWFzdAEPAHVwcGVyX2Jsb2NrX2JpdAEA|
minecraft:spore_blossom|||
minecraft:azalea|||
minecraft:flowering_azalea|||
minecraft:glow_lichen||CgAAAxkAbXVsdGlfZmFjZV9kaXJlY3Rpb25fYml0cz8AAAAA|
minecraft:amethyst_block|||
minecraft:budding_amethyst|||
minecraft:amethyst_cluster||CgAACBQAbWluZWNyYWZ0OmJsb2NrX2ZhY2UCAHVwAA==|
minecraft:large_amethyst_bud||CgAACBQAbWluZWNyYWZ0OmJsb2NrX2ZhY2UCAHVwAA==|
minecraft:medium_amethyst_bud||CgAACBQAbWluZWNyYWZ0OmJsb2NrX2ZhY2UCAHVwAA==|
minecraft:small_amethyst_bud||CgAACBQAbWluZWNyYWZ0OmJsb2NrX2ZhY2UCAHVwAA==|
minecraft:calcite|||
minecraft:chicken|||
minecraft:porkchop|||
minecraft:beef|||
minecraft:mutton|||
minecraft:rabbit|||
minecraft:cod|||
minecraft:salmon|||
minecraft:tropical_fish|||
minecraft:pufferfish|||
minecraft:brown_mushroom|||
minecraft:red_mushroom|||
minecraft:crimson_fungus|||
minecraft:warped_fungus|||
minecraft:brown_mushroom_block||CgAAAxIAaHVnZV9tdXNocm9vbV9iaXRzDgAAAAA=|
minecraft:red_mushroom_block||CgAAAxIAaHVnZV9tdXNocm9vbV9iaXRzDgAAAAA=|
minecraft:mushroom_stem||CgAAAxIAaHVnZV9tdXNocm9vbV9iaXRzDwAAAAA=|
minecraft:egg|||
minecraft:sugar_cane|||
minecraft:sugar|||
minecraft:rotten_flesh|||
minecraft:bone|||
minecraft:web|||
minecraft:spider_eye|||
minecraft:mob_spawner|||
minecraft:trial_spawner||CgAAAQcAb21pbm91cwADEwB0cmlhbF9zcGF3bmVyX3N0YXRlAAAAAAA=|
minecraft:vault||CgAACBwAbWluZWNyYWZ0OmNhcmRpbmFsX2RpcmVjdGlvbgUAc291dGgBBwBvbWlub3VzAAgLAHZhdWx0X3N0YXRlCABpbmFjdGl2ZQA=|
minecraft:creaking_heart||CgAAAQYAYWN0aXZlAAEHAG5hdHVyYWwACAsAcGlsbGFyX2F4aXMBAHkA|
minecraft:end_portal_frame||CgAAARIAZW5kX3BvcnRhbF9leWVfYml0AAgcAG1pbmVjcmFmdDpjYXJkaW5hbF9kaXJlY3Rpb24FAHNvdXRoAA==|
minecraft:infested_stone|||
minecraft:infested_cobblestone|||
minecraft:infested_stone_bricks|||
minecraft:infested_mossy_stone_bricks|||
minecraft:infested_cracked_stone_bricks|||
minecraft:infested_chiseled_stone_bricks|||
minecraft:infested_deepslate||CgAACAsAcGlsbGFyX2F4aXMBAHkA|
minecraft:dragon_egg|||
minecraft:turtle_egg||CgAACA0AY3JhY2tlZF9zdGF0ZQkAbm9fY3JhY2tzCBAAdHVydGxlX2VnZ19jb3VudAcAb25lX2VnZwA=|
minecraft:sniffer_egg||CgAACA0AY3JhY2tlZF9zdGF0ZQkAbm9fY3JhY2tzAA==|
minecraft:frog_spawn|||
minecraft:pearlescent_froglight||CgAACAsAcGlsbGFyX2F4aXMBAHkA|
minecraft:verdant_froglight||CgAACAsAcGlsbGFyX2F4aXMBAHkA|
minecraft:ochre_froglight||CgAACAsAcGlsbGFyX2F4aXMBAHkA|
minecraft:chicken_spawn_egg|||
minecraft:bee_spawn_egg|||
minecraft:cow_spawn_egg|||
minecraft:pig_spawn_egg|||
minecraft:sheep_spawn_egg|||
minecraft:wolf_spawn_egg|||
minecraft:polar_bear_spawn_egg|||
minecraft:ocelot_spawn_egg|||
minecraft:cat_spawn_egg|||
minecraft:mooshroom_spawn_egg|||
minecraft:bat_spawn_egg|||
minecraft:parrot_spawn_egg|||
minecraft:rabbit_spawn_egg|||
minecraft:llama_spawn_egg|||
minecraft:horse_spawn_egg|||
minecraft:donkey_spawn_egg|||
minecraft:mule_spawn_egg|||
minecraft:skeleton_horse_spawn_egg|||
minecraft:zombie_horse_spawn_egg|||
minecraft:tropical_fish_spawn_egg|||
minecraft:cod_spawn_egg|||
minecraft:pufferfish_spawn_egg|||
minecraft:salmon_spawn_egg|||
minecraft:dolphin_spawn_egg|||
minecraft:turtle_spawn_egg|||
minecraft:panda_spawn_egg|||
minecraft:fox_spawn_egg|||
minecraft:creeper_spawn_egg|||
minecraft:enderman_spawn_egg|||
minecraft:silverfish_spawn_egg|||
minecraft:skeleton_spawn_egg|||
minecraft:wither_skeleton_spawn_egg|||
minecraft:stray_spawn_egg|||
minecraft:slime_spawn_egg|||
minecraft:spider_spawn_egg|||
minecraft:zombie_spawn_egg|||
minecraft:zombie_pigman_spawn_egg|||
minecraft:husk_spawn_egg|||
minecraft:drowned_spawn_egg|||
minecraft:squid_spawn_egg|||
minecraft:glow_squid_spawn_egg|||
minecraft:cave_spider_spawn_egg|||
minecraft:witch_spawn_egg|||
minecraft:guardian_spawn_egg|||
minecraft:elder_guardian_spawn_egg|||
minecraft:endermite_spawn_egg|||
minecraft:magma_cube_spawn_egg|||
minecraft:strider_spawn_egg|||
minecraft:hoglin_spawn_egg|||
minecraft:piglin_spawn_egg|||
minecraft:zoglin_spawn_egg|||
minecraft:piglin_brute_spawn_egg|||
minecraft:goat_spawn_egg|||
minecraft:axolotl_spawn_egg|||
minecraft:warden_spawn_egg|||
minecraft:allay_spawn_egg|||
minecraft:frog_spawn_egg|||
minecraft:tadpole_spawn_egg|||
minecraft:trader_llama_spawn_egg|||
minecraft:camel_spawn_egg|||
minecraft:ghast_spawn_egg|||
minecraft:blaze_spawn_egg|||
minecraft:shulker_spawn_egg|||
minecraft:vindicator_spawn_egg|||
minecraft:evoker_spawn_egg|||
minecraft:vex_spawn_egg|||
minecraft:villager_spawn_egg|||
minecraft:wandering_trader_spawn_egg|||
minecraft:zombie_villager_spawn_egg|||
minecraft:phantom_spawn_egg|||
minecraft:pillager_spawn_egg|||
minecraft:ravager_spawn_egg|||
minecraft:iron_golem_spawn_egg|||
minecraft:snow_golem_spawn_egg|||
minecraft:sniffer_spawn_egg|||
minecraft:breeze_spawn_egg|||
minecraft:armadillo_spawn_egg|||
minecraft:bogged_spawn_egg|||
minecraft:creaking_spawn_egg|||
minecraft:obsidian|||
minecraft:crying_obsidian|||
minecraft:bedrock||CgAAAQ4AaW5maW5pYnVybl9iaXQAAA==|
minecraft:soul_sand|||
minecraft:magma|||
minecraft:nether_wart|||
minecraft:end_stone|||
minecraft:chorus_flower||CgAAAwMAYWdlAAAAAAA=|
minecraft:chorus_plant|||
minecraft:chorus_fruit|||
minecraft:popped_chorus_fruit|||
minecraft:sponge|||
minecraft:wet_sponge|||
minecraft:tube_coral_block|||
minecraft:brain_coral_block|||
minecraft:bubble_coral_block|||
minecraft:fire_coral_block|||
minecraft:horn_coral_block|||
minecraft:dead_tube_coral_block|||
minecraft:dead_brain_coral_block|||
minecraft:dead_bubble_coral_block|||
minecraft:dead_fire_coral_block|||
minecraft:dead_horn_coral_block|||
minecraft:sculk|||
minecraft:sculk_vein||CgAAAxkAbXVsdGlfZmFjZV9kaXJlY3Rpb25fYml0cwAAAAAA|
minecraft:sculk_catalyst||CgAAAQUAYmxvb20AAA==|
minecraft:sculk_shrieker||CgAAAQYAYWN0aXZlAAEKAGNhbl9zdW1tb24AAA==|
minecraft:sculk_sensor||CgAAAxIAc2N1bGtfc2Vuc29yX3BoYXNlAAAAAAA=|
minecraft:calibrated_sculk_sensor||CgAACBwAbWluZWNyYWZ0OmNhcmRpbmFsX2RpcmVjdGlvbgUAc291dGgDEgBzY3Vsa19zZW5zb3JfcGhhc2UAAAAAAA==|
minecraft:reinforced_deepslate|||
#3
minecraft:leather_helmet|||
minecraft:chainmail_helmet|||
minecraft:iron_helmet|||
minecraft:golden_helmet|||
minecraft:diamond_helmet|||
minecraft:netherite_helmet|||
minecraft:leather_chestplate|||
minecraft:chainmail_chestplate|||
minecraft:iron_chestplate|||
minecraft:golden_chestplate|||
minecraft:diamond_chestplate|||
minecraft:netherite_chestplate|||
minecraft:leather_leggings|||
minecraft:chainmail_leggings|||
minecraft:iron_leggings|||
minecraft:golden_leggings|||
minecraft:diamond_leggings|||
minecraft:netherite_leggings|||
minecraft:leather_boots|||
minecraft:chainmail_boots|||
minecraft:iron_boots|||
minecraft:golden_boots|||
minecraft:diamond_boots|||
minecraft:netherite_boots|||
minecraft:wooden_sword|||
minecraft:stone_sword|||
minecraft:iron_sword|||
minecraft:golden_sword|||
minecraft:diamond_sword|||
minecraft:netherite_sword|||
minecraft:wooden_axe|||
minecraft:stone_axe|||
minecraft:iron_axe|||
minecraft:golden_axe|||
minecraft:diamond_axe|||
minecraft:netherite_axe|||
minecraft:wooden_pickaxe|||
minecraft:stone_pickaxe|||
minecraft:iron_pickaxe|||
minecraft:golden_pickaxe|||
minecraft:diamond_pickaxe|||
minecraft:netherite_pickaxe|||
minecraft:wooden_shovel|||
minecraft:stone_shovel|||
minecraft:iron_shovel|||
minecraft:golden_shovel|||
minecraft:diamond_shovel|||
minecraft:netherite_shovel|||
minecraft:wooden_hoe|||
minecraft:stone_hoe|||
minecraft:iron_hoe|||
minecraft:golden_hoe|||
minecraft:diamond_hoe|||
minecraft:netherite_hoe|||
minecraft:bow|||
minecraft:crossbow|||
minecraft:mace|||
minecraft:arrow|||
minecraft:arrow|6||
minecraft:arrow|7||
minecraft:arrow|8||
minecraft:arrow|9||
minecraft:arrow|10||
minecraft:arrow|11||
minecraft:arrow|12||
minecraft:arrow|13||
minecraft:arrow|14||
minecraft:arrow|15||
minecraft:arrow|16||
minecraft:arrow|17||
minecraft:arrow|18||
minecraft:arrow|19||
minecraft:arrow|20||
minecraft:arrow|21||
minecraft:arrow|22||
minecraft:arrow|23||
minecraft:arrow|24||
minecraft:arrow|25||
minecraft:arrow|26||
minecraft:arrow|27||
minecraft:arrow|28||
minecraft:arrow|29||
minecraft:arrow|30||
minecraft:arrow|31||
minecraft:arrow|32||
minecraft:arrow|33||
minecraft:arrow|34||
minecraft:arrow|35||
minecraft:arrow|36||
minecraft:arrow|37||
minecraft:arrow|38||
minecraft:arrow|39||
minecraft:arrow|40||
minecraft:arrow|41||
minecraft:arrow|42||
minecraft:arrow|43||
minecraft:arrow|44||
minecraft:arrow|45||
minecraft:arrow|46||
minecraft:arrow|47||
minecraft:shield|||
minecraft:cooked_chicken|||
minecraft:cooked_porkchop|||
minecraft:cooked_beef|||
minecraft:cooked_mutton|||
minecraft:cooked_rabbit|||
minecraft:cooked_cod|||
minecraft:cooked_salmon|||
minecraft:bread|||
minecraft:mushroom_stew|||
minecraft:beetroot_soup|||
minecraft:rabbit_stew|||
minecraft:baked_potato|||
minecraft:cookie|||
minecraft:pumpkin_pie|||
minecraft:cake|||
minecraft:dried_kelp|||
minecraft:fishing_rod|||
minecraft:carrot_on_a_stick|||
minecraft:warped_fungus_on_a_stick|||
minecraft:snowball|||
minecraft:wind_charge|||
minecraft:shears|||
minecraft:flint_and_steel|||
minecraft:lead|||
minecraft:clock|||
minecraft:compass|||
minecraft:recovery_compass|||
minecraft:goat_horn|||
minecraft:goat_horn|1||
minecraft:goat_horn|2||
minecraft:goat_horn|3||
minecraft:goat_horn|4||
minecraft:goat_horn|5||
minecraft:goat_horn|6||
minecraft:goat_horn|7||
minecraft:empty_map|||
minecraft:empty_map|2||
minecraft:saddle|||
minecraft:bundle|||
minecraft:white_bundle|||
minecraft:light_gray_bundle|||
minecraft:gray_bundle|||
minecraft:black_bundle|||
minecraft:brown_bundle|||
minecraft:red_bundle|||
minecraft:orange_bundle|||
minecraft:yellow_bundle|||
minecraft:lime_bundle|||
minecraft:green_bundle|||
minecraft:cyan_bundle|||
minecraft:light_blue_bundle|||
minecraft:blue_bundle|||
minecraft:purple_bundle|||
minecraft:magenta_bundle|||
minecraft:pink_bundle|||
minecraft:leather_horse_armor|||
minecraft:iron_horse_armor|||
minecraft:golden_horse_armor|||
minecraft:diamond_horse_armor|||
minecraft:wolf_armor|||
minecraft:trident|||
minecraft:turtle_helmet|||
minecraft:elytra|||
minecraft:totem_of_undying|||
minecraft:glass_bottle|||
minecraft:experience_bottle|||
minecraft:potion|||
minecraft:potion|1||
minecraft:potion|2||
minecraft:potion|3||
minecraft:potion|4||
minecraft:potion|5||
minecraft:potion|6||
minecraft:potion|7||
minecraft:potion|8||
minecraft:potion|9||
minecraft:potion|10||
minecraft:potion|11||
minecraft:potion|12||
minecraft:potion|13||
minecraft:potion|14||
minecraft:potion|15||
minecraft:potion|16||
minecraft:potion|17||
minecraft:potion|18||
minecraft:potion|19||
minecraft:potion|20||
minecraft:potion|21||
minecraft:potion|22||
minecraft:potion|23||
minecraft:potion|24||
minecraft:potion|25||
minecraft:potion|26||
minecraft:potion|27||
minecraft:potion|28||
minecraft:potion|29||
minecraft:potion|30||
minecraft:potion|31||
minecraft:potion|32||
minecraft:potion|33||
minecraft:potion|34||
minecraft:potion|35||
minecraft:potion|36||
minecraft:potion|37||
minecraft:potion|38||
minecraft:potion|39||
minecraft:potion|40||
minecraft:potion|41||
minecraft:potion|42||
minecraft:potion|43||
minecraft:potion|44||
minecraft:potion|45||
minecraft:potion|46||
minecraft:splash_potion|||
minecraft:splash_potion|1||
minecraft:splash_potion|2||
minecraft:splash_potion|3||
minecraft:splash_potion|4||
minecraft:splash_potion|5||
minecraft:splash_potion|6||
minecraft:splash_potion|7||
minecraft:splash_potion|8||
minecraft:splash_potion|9||
minecraft:splash_potion|10||
minecraft:splash_potion|11||
minecraft:splash_potion|12||
minecraft:splash_potion|13||
minecraft:splash_potion|14||
minecraft:splash_potion|15||
minecraft:splash_potion|16||
minecraft:splash_potion|17||
minecraft:splash_potion|18||
minecraft:splash_potion|19||
minecraft:splash_potion|20||
minecraft:splash_potion|21||
minecraft:splash_potion|22||
minecraft:splash_potion|23||
minecraft:splash_potion|24||
minecraft:splash_potion|25||
minecraft:splash_potion|26||
minecraft:splash_potion|27||
minecraft:splash_potion|28||
minecraft:splash_potion|29||
minecraft:splash_potion|30||
minecraft:splash_potion|31||
minecraft:splash_potion|32||
minecraft:splash_potion|33||
minecraft:splash_potion|34||
minecraft:splash_potion|35||
minecraft:splash_potion|36||
minecraft:splash_potion|37||
minecraft:splash_potion|38||
minecraft:splash_potion|39||
minecraft:splash_potion|40||
minecraft:splash_potion|41||
minecraft:splash_potion|42||
minecraft:splash_potion|43||
minecraft:splash_potion|44||
minecraft:splash_potion|45||
minecraft:splash_potion|46||
minecraft:lingering_potion|||
minecraft:lingering_potion|1||
minecraft:lingering_potion|2||
minecraft:lingering_potion|3||
minecraft:lingering_potion|4||
minecraft:lingering_potion|5||
minecraft:lingering_potion|6||
minecraft:lingering_potion|7||
minecraft:lingering_potion|8||
minecraft:lingering_potion|9||
minecraft:lingering_potion|10||
minecraft:lingering_potion|11||
minecraft:lingering_potion|12||
minecraft:lingering_potion|13||
minecraft:lingering_potion|14||
minecraft:lingering_potion|15||
minecraft:lingering_potion|16||
minecraft:lingering_potion|17||
minecraft:lingering_potion|18||
minecraft:lingering_potion|19||
minecraft:lingering_potion|20||
minecraft:lingering_potion|21||
minecraft:lingering_potion|22||
minecraft:lingering_potion|23||
minecraft:lingering_potion|24||
minecraft:lingering_potion|25||
minecraft:lingering_potion|26||
minecraft:lingering_potion|27||
minecraft:lingering_potion|28||
minecraft:lingering_potion|29||
minecraft:lingering_potion|30||
minecraft:lingering_potion|31||
minecraft:lingering_potion|32||
minecraft:lingering_potion|33||
minecraft:lingering_potion|34||
minecraft:lingering_potion|35||
minecraft:lingering_potion|36||
minecraft:lingering_potion|37||
minecraft:lingering_potion|38||
minecraft:lingering_potion|39||
minecraft:lingering_potion|40||
minecraft:lingering_potion|41||
minecraft:lingering_potion|42||
minecraft:lingering_potion|43||
minecraft:lingering_potion|44||
minecraft:lingering_potion|45||
minecraft:lingering_potion|46||
minecraft:ominous_bottle|||
minecraft:ominous_bottle|1||
minecraft:ominous_bottle|2||
minecraft:ominous_bottle|3||
minecraft:ominous_bottle|4||
minecraft:spyglass|||
minecraft:brush|||
#4
minecraft:stick|||
minecraft:bed|||
minecraft:bed|8||
minecraft:bed|7||
minecraft:bed|15||
minecraft:bed|12||
minecraft:bed|14||
minecraft:bed|1||
minecraft:bed|4||
minecraft:bed|5||
minecraft:bed|13||
minecraft:bed|9||
minecraft:bed|3||
minecraft:bed|11||
minecraft:bed|10||
minecraft:bed|2||
minecraft:bed|6||
minecraft:torch||CgAACBYAdG9yY2hfZmFjaW5nX2RpcmVjdGlvbgcAdW5rbm93bgA=|
minecraft:soul_torch||CgAACBYAdG9yY2hfZmFjaW5nX2RpcmVjdGlvbgcAdW5rbm93bgA=|
minecraft:sea_pickle||CgAAAw0AY2x1c3Rlcl9jb3VudAAAAAABCABkZWFkX2JpdAAA|
minecraft:lantern||CgAAAQcAaGFuZ2luZwAA|
minecraft:soul_lantern||CgAAAQcAaGFuZ2luZwAA|
minecraft:candle||CgAAAwcAY2FuZGxlcwAAAAABAwBsaXQAAA==|
minecraft:white_candle||CgAAAwcAY2FuZGxlcwAAAAABAwBsaXQAAA==|
minecraft:orange_candle||CgAAAwcAY2FuZGxlcwAAAAABAwBsaXQAAA==|
minecraft:magenta_candle||CgAAAwcAY2FuZGxlcwAAAAABAwBsaXQAAA==|
minecraft:light_blue_candle||CgAAAwcAY2FuZGxlcwAAAAABAwBsaXQAAA==|
minecraft:yellow_candle||CgAAAwcAY2FuZGxlcwAAAAABAwBsaXQAAA==|
minecraft:lime_candle||CgAAAwcAY2FuZGxlcwAAAAABAwBsaXQAAA==|
minecraft:pink_candle||CgAAAwcAY2FuZGxlcwAAAAABAwBsaXQAAA==|
minecraft:gray_candle||CgAAAwcAY2FuZGxlcwAAAAABAwBsaXQAAA==|
minecraft:light_gray_candle||CgAAAwcAY2FuZGxlcwAAAAABAwBsaXQAAA==|
minecraft:cyan_candle||CgAAAwcAY2FuZGxlcwAAAAABAwBsaXQAAA==|
minecraft:purple_candle||CgAAAwcAY2FuZGxlcwAAAAABAwBsaXQAAA==|
minecraft:blue_candle||CgAAAwcAY2FuZGxlcwAAAAABAwBsaXQAAA==|
minecraft:brown_candle||CgAAAwcAY2FuZGxlcwAAAAABAwBsaXQAAA==|
minecraft:green_candle||CgAAAwcAY2FuZGxlcwAAAAABAwBsaXQAAA==|
minecraft:red_candle||CgAAAwcAY2FuZGxlcwAAAAABAwBsaXQAAA==|
minecraft:black_candle||CgAAAwcAY2FuZGxlcwAAAAABAwBsaXQAAA==|
minecraft:crafting_table|||
minecraft:cartography_table|||
minecraft:fletching_table|||
minecraft:smithing_table|||
minecraft:beehive||CgAAAwkAZGlyZWN0aW9uAAAAAAMLAGhvbmV5X2xldmVsAAAAAAA=|
minecraft:suspicious_sand||CgAAAxAAYnJ1c2hlZF9wcm9ncmVzcwAAAAABBwBoYW5naW5nAQA=|
minecraft:suspicious_gravel||CgAAAxAAYnJ1c2hlZF9wcm9ncmVzcwAAAAABBwBoYW5naW5nAQA=|
minecraft:campfire|||
minecraft:soul_campfire|||
minecraft:furnace||CgAACBwAbWluZWNyYWZ0OmNhcmRpbmFsX2RpcmVjdGlvbgUAc291dGgA|
minecraft:blast_furnace||CgAACBwAbWluZWNyYWZ0OmNhcmRpbmFsX2RpcmVjdGlvbgUAc291dGgA|
minecraft:smoker||CgAACBwAbWluZWNyYWZ0OmNhcmRpbmFsX2RpcmVjdGlvbgUAc291dGgA|
minecraft:respawn_anchor||CgAAAxUAcmVzcGF3bl9hbmNob3JfY2hhcmdlAAAAAAA=|
minecraft:brewing_stand|||
minecraft:anvil||CgAACBwAbWluZWNyYWZ0OmNhcmRpbmFsX2RpcmVjdGlvbgUAc291dGgA|
minecraft:chipped_anvil||CgAACBwAbWluZWNyYWZ0OmNhcmRpbmFsX2RpcmVjdGlvbgUAc291dGgA|
minecraft:damaged_anvil||CgAACBwAbWluZWNyYWZ0OmNhcmRpbmFsX2RpcmVjdGlvbgUAc291dGgA|
minecraft:grindstone||CgAACAoAYXR0YWNobWVudAgAc3RhbmRpbmcDCQBkaXJlY3Rpb24AAAAAAA==|
minecraft:enchanting_table|||
minecraft:bookshelf|||
minecraft:chiseled_bookshelf||CgAAAwwAYm9va3Nfc3RvcmVkAAAAAAMJAGRpcmVjdGlvbgAAAAAA|
minecraft:lectern||CgAACBwAbWluZWNyYWZ0OmNhcmRpbmFsX2RpcmVjdGlvbgUAc291dGgBCwBwb3dlcmVkX2JpdAAA|
minecraft:cauldron|||
minecraft:composter||CgAAAxQAY29tcG9zdGVyX2ZpbGxfbGV2ZWwAAAAAAA==|
minecraft:chest||CgAACBwAbWluZWNyYWZ0OmNhcmRpbmFsX2RpcmVjdGlvbgUAbm9ydGgA|
minecraft:trapped_chest||CgAACBwAbWluZWNyYWZ0OmNhcmRpbmFsX2RpcmVjdGlvbgUAbm9ydGgA|
minecraft:ender_chest||CgAACBwAbWluZWNyYWZ0OmNhcmRpbmFsX2RpcmVjdGlvbgUAbm9ydGgA|
minecraft:barrel||CgAAAxAAZmFjaW5nX2RpcmVjdGlvbgAAAAABCABvcGVuX2JpdAAA|
minecraft:undyed_shulker_box|||
minecraft:white_shulker_box|||
minecraft:light_gray_shulker_box|||
minecraft:gray_shulker_box|||
minecraft:black_shulker_box|||
minecraft:brown_shulker_box|||
minecraft:red_shulker_box|||
minecraft:orange_shulker_box|||
minecraft:yellow_shulker_box|||
minecraft:lime_shulker_box|||
minecraft:green_shulker_box|||
minecraft:cyan_shulker_box|||
minecraft:light_blue_shulker_box|||
minecraft:blue_shulker_box|||
minecraft:purple_shulker_box|||
minecraft:magenta_shulker_box|||
minecraft:pink_shulker_box|||
minecraft:armor_stand|||
minecraft:noteblock|||
minecraft:jukebox|||
minecraft:music_disc_13|||
minecraft:music_disc_cat|||
minecraft:music_disc_blocks|||
minecraft:music_disc_chirp|||
minecraft:music_disc_far|||
minecraft:music_disc_mall|||
minecraft:music_disc_mellohi|||
minecraft:music_disc_stal|||
minecraft:music_disc_strad|||
minecraft:music_disc_ward|||
minecraft:music_disc_11|||
minecraft:music_disc_wait|||
minecraft:music_disc_otherside|||
minecraft:music_disc_5|||
minecraft:music_disc_pigstep|||
minecraft:music_disc_relic|||
minecraft:music_disc_creator|||
minecraft:music_disc_creator_music_box|||
minecraft:music_disc_precipice|||
minecraft:disc_fragment_5|||
minecraft:glowstone_dust|||
minecraft:glowstone|||
minecraft:redstone_lamp|||
minecraft:sea_lantern|||
minecraft:oak_sign|||
minecraft:spruce_sign|||
minecraft:birch_sign|||
minecraft:jungle_sign|||
minecraft:acacia_sign|||
minecraft:dark_oak_sign|||
minecraft:mangrove_sign|||
minecraft:cherry_sign|||
minecraft:pale_oak_sign|||
minecraft:bamboo_sign|||
minecraft:crimson_sign|||
minecraft:warped_sign|||
minecraft:oak_hanging_sign|||
minecraft:spruce_hanging_sign|||
minecraft:birch_hanging_sign|||
minecraft:jungle_hanging_sign|||
minecraft:acacia_hanging_sign|||
minecraft:dark_oak_hanging_sign|||
minecraft:mangrove_hanging_sign|||
minecraft:cherry_hanging_sign|||
minecraft:pale_oak_hanging_sign|||
minecraft:bamboo_hanging_sign|||
minecraft:crimson_hanging_sign|||
minecraft:warped_hanging_sign|||
minecraft:painting|||
minecraft:frame|||
minecraft:glow_frame|||
minecraft:honey_bottle|||
minecraft:flower_pot|||
minecraft:bowl|||
minecraft:bucket|||
minecraft:milk_bucket|||
minecraft:water_bucket|||
minecraft:lava_bucket|||
minecraft:cod_bucket|||
minecraft:salmon_bucket|||
minecraft:tropical_fish_bucket|||
minecraft:pufferfish_bucket|||
minecraft:powder_snow_bucket|||
minecraft:axolotl_bucket|||
minecraft:tadpole_bucket|||
minecraft:player_head||CgAAAxAAZmFjaW5nX2RpcmVjdGlvbgAAAAAA|
minecraft:zombie_head||CgAAAxAAZmFjaW5nX2RpcmVjdGlvbgAAAAAA|
minecraft:creeper_head||CgAAAxAAZmFjaW5nX2RpcmVjdGlvbgAAAAAA|
minecraft:dragon_head||CgAAAxAAZmFjaW5nX2RpcmVjdGlvbgAAAAAA|
minecraft:skeleton_skull||CgAAAxAAZmFjaW5nX2RpcmVjdGlvbgAAAAAA|
minecraft:wither_skeleton_skull||CgAAAxAAZmFjaW5nX2RpcmVjdGlvbgAAAAAA|
minecraft:piglin_head||CgAAAxAAZmFjaW5nX2RpcmVjdGlvbgAAAAAA|
minecraft:beacon|||
minecraft:bell||CgAACAoAYXR0YWNobWVudAgAc3RhbmRpbmcDCQBkaXJlY3Rpb24AAAAAAQoAdG9nZ2xlX2JpdAAA|
minecraft:conduit|||
minecraft:stonecutter_block||CgAACBwAbWluZWNyYWZ0OmNhcmRpbmFsX2RpcmVjdGlvbgUAbm9ydGgA|
minecraft:coal|||
minecraft:charcoal|||
minecraft:diamond|||
minecraft:iron_nugget|||
minecraft:raw_iron|||
minecraft:raw_gold|||
minecraft:raw_copper|||
minecraft:copper_ingot|||
minecraft:iron_ingot|||
minecraft:netherite_scrap|||
minecraft:netherite_ingot|||
minecraft:gold_nugget|||
minecraft:gold_ingot|||
minecraft:emerald|||
minecraft:quartz|||
minecraft:clay_ball|||
minecraft:brick|||
minecraft:netherbrick|||
minecraft:resin_brick|||
minecraft:prismarine_shard|||
minecraft:amethyst_shard|||
minecraft:prismarine_crystals|||
minecraft:nautilus_shell|||
minecraft:heart_of_the_sea|||
minecraft:turtle_scute|||
minecraft:armadillo_scute|||
minecraft:phantom_membrane|||
minecraft:string|||
minecraft:feather|||
minecraft:flint|||
minecraft:gunpowder|||
minecraft:leather|||
minecraft:rabbit_hide|||
minecraft:rabbit_foot|||
minecraft:fire_charge|||
minecraft:blaze_rod|||
minecraft:breeze_rod|||
minecraft:heavy_core|||
minecraft:blaze_powder|||
minecraft:magma_cream|||
minecraft:fermented_spider_eye|||
minecraft:echo_shard|||
minecraft:dragon_breath|||
minecraft:shulker_shell|||
minecraft:ghast_tear|||
minecraft:slime_ball|||
minecraft:ender_pearl|||
minecraft:ender_eye|||
minecraft:nether_star|||
minecraft:end_rod||CgAAAxAAZmFjaW5nX2RpcmVjdGlvbgAAAAAA|
minecraft:lightning_rod||CgAAAxAAZmFjaW5nX2RpcmVjdGlvbgAAAAAA|
minecraft:end_crystal|||
minecraft:paper|||
minecraft:book|||
minecraft:writable_book|||
minecraft:enchanted_book|||CgAACQQAZW5jaAoBAAAAAgIAaWQAAAIDAGx2bAEAAAA=
minecraft:enchanted_book|||CgAACQQAZW5jaAoBAAAAAgIAaWQAAAIDAGx2bAIAAAA=
minecraft:enchanted_book|||CgAACQQAZW5jaAoBAAAAAgIAaWQAAAIDAGx2bAMAAAA=
minecraft:enchanted_book|||CgAACQQAZW5jaAoBAAAAAgIAaWQAAAIDAGx2bAQAAAA=
minecraft:enchanted_book|||CgAACQQAZW5jaAoBAAAAAgIAaWQBAAIDAGx2bAEAAAA=
minecraft:enchanted_book|||CgAACQQAZW5jaAoBAAAAAgIAaWQBAAIDAGx2bAIAAAA=
minecraft:enchanted_book|||CgAACQQAZW5jaAoBAAAAAgIAaWQBAAIDAGx2bAMAAAA=
minecraft:enchanted_book|||CgAACQQAZW5jaAoBAAAAAgIAaWQBAAIDAGx2bAQAAAA=
minecraft:enchanted_book|||CgAACQQAZW5jaAoBAAAAAgIAaWQCAAIDAGx2bAEAAAA=
minecraft:enchanted_book|||CgAACQQAZW5jaAoBAAAAAgIAaWQCAAIDAGx2bAIAAAA=
minecraft:enchanted_book|||CgAACQQAZW5jaAoBAAAAAgIAaWQCAAIDAGx2bAMAAAA=
minecraft:enchanted_book|||CgAACQQAZW5jaAoBAAAAAgIAaWQCAAIDAGx2bAQAAAA=
minecraft:enchanted_book|||CgAACQQAZW5jaAoBAAAAAgIAaWQDAAIDAGx2bAEAAAA=
minecraft:enchanted_book|||CgAACQQAZW5jaAoBAAAAAgIAaWQDAAIDAGx2bAIAAAA=
minecraft:enchanted_book|||CgAACQQAZW5jaAoBAAAAAgIAaWQDAAIDAGx2bAMAAAA=
minecraft:enchanted_book|||CgAACQQAZW5jaAoBAAAAAgIAaWQDAAIDAGx2bAQAAAA=
minecraft:enchanted_book|||CgAACQQAZW5jaAoBAAAAAgIAaWQEAAIDAGx2bAEAAAA=
minecraft:enchanted_book|||CgAACQQAZW5jaAoBAAAAAgIAaWQEAAIDAGx2bAIAAAA=
minecraft:enchanted_book|||CgAACQQAZW5jaAoBAAAAAgIAaWQEAAIDAGx2bAMAAAA=
minecraft:enchanted_book|||CgAACQQAZW5jaAoBAAAAAgIAaWQEAAIDAGx2bAQAAAA=
minecraft:enchanted_book|||CgAACQQAZW5jaAoBAAAAAgIAaWQFAAIDAGx2bAEAAAA=
minecraft:enchanted_book|||CgAACQQAZW5jaAoBAAAAAgIAaWQFAAIDAGx2bAIAAAA=
minecraft:enchanted_book|||CgAACQQAZW5jaAoBAAAAAgIAaWQFAAIDAGx2bAMAAAA=
minecraft:enchanted_book|||CgAACQQAZW5jaAoBAAAAAgIAaWQGAAIDAGx2bAEAAAA=
minecraft:enchanted_book|||CgAACQQAZW5jaAoBAAAAAgIAaWQGAAIDAGx2bAIAAAA=
minecraft:enchanted_book|||CgAACQQAZW5jaAoBAAAAAgIAaWQGAAIDAGx2bAMAAAA=
minecraft:enchanted_book|||CgAACQQAZW5jaAoBAAAAAgIAaWQHAAIDAGx2bAEAAAA=
minecraft:enchanted_book|||CgAACQQAZW5jaAoBAAAAAgIAaWQHAAIDAGx2bAIAAAA=
minecraft:enchanted_book|||CgAACQQAZW5jaAoBAAAAAgIAaWQHAAIDAGx2bAMAAAA=
minecraft:enchanted_book|||CgAACQQAZW5jaAoBAAAAAgIAaWQIAAIDAGx2bAEAAAA=
minecraft:enchanted_book|||CgAACQQAZW5jaAoBAAAAAgIAaWQJAAIDAGx2bAEAAAA=
minecraft:enchanted_book|||CgAACQQAZW5jaAoBAAAAAgIAaWQJAAIDAGx2bAIAAAA=
minecraft:enchanted_book|||CgAACQQAZW5jaAoBAAAAAgIAaWQJAAIDAGx2bAMAAAA=
minecraft:enchanted_book|||CgAACQQAZW5jaAoBAAAAAgIAaWQJAAIDAGx2bAQAAAA=
minecraft:enchanted_book|||CgAACQQAZW5jaAoBAAAAAgIAaWQJAAIDAGx2bAUAAAA=
minecraft:enchanted_book|||CgAACQQAZW5jaAoBAAAAAgIAaWQKAAIDAGx2bAEAAAA=
minecraft:enchanted_book|||CgAACQQAZW5jaAoBAAAAAgIAaWQKAAIDAGx2bAIAAAA=
minecraft:enchanted_book|||CgAACQQAZW5jaAoBAAAAAgIAaWQKAAIDAGx2bAMAAAA=
minecraft:enchanted_book|||CgAACQQAZW5jaAoBAAAAAgIAaWQKAAIDAGx2bAQAAAA=
minecraft:enchanted_book|||CgAACQQAZW5jaAoBAAAAAgIAaWQKAAIDAGx2bAUAAAA=
minecraft:enchanted_book|||CgAACQQAZW5jaAoBAAAAAgIAaWQLAAIDAGx2bAEAAAA=
minecraft:enchanted_book|||CgAACQQAZW5jaAoBAAAAAgIAaWQLAAIDAGx2bAIAAAA=
minecraft:enchanted_book|||CgAACQQAZW5jaAoBAAAAAgIAaWQLAAIDAGx2bAMAAAA=
minecraft:enchanted_book|||CgAACQQAZW5jaAoBAAAAAgIAaWQLAAIDAGx2bAQAAAA=
minecraft:enchanted_book|||CgAACQQAZW5jaAoBAAAAAgIAaWQLAAIDAGx2bAUAAAA=
minecraft:enchanted_book|||CgAACQQAZW5jaAoBAAAAAgIAaWQMAAIDAGx2bAEAAAA=
minecraft:enchanted_book|||CgAACQQAZW5jaAoBAAAAAgIAaWQMAAIDAGx2bAIAAAA=
minecraft:enchanted_book|||CgAACQQAZW5jaAoBAAAAAgIAaWQNAAIDAGx2bAEAAAA=
minecraft:enchanted_book|||CgAACQQAZW5jaAoBAAAAAgIAaWQNAAIDAGx2bAIAAAA=
minecraft:enchanted_book|||CgAACQQAZW5jaAoBAAAAAgIAaWQOAAIDAGx2bAEAAAA=
minecraft:enchanted_book|||CgAACQQAZW5jaAoBAAAAAgIAaWQOAAIDAGx2bAIAAAA=
minecraft:enchanted_book|||CgAACQQAZW5jaAoBAAAAAgIAaWQOAAIDAGx2bAMAAAA=
minecraft:enchanted_book|||CgAACQQAZW5jaAoBAAAAAgIAaWQPAAIDAGx2bAEAAAA=
minecraft:enchanted_book|||CgAACQQAZW5jaAoBAAAAAgIAaWQPAAIDAGx2bAIAAAA=
minecraft:enchanted_book|||CgAACQQAZW5jaAoBAAAAAgIAaWQPAAIDAGx2bAMAAAA=
minecraft:enchanted_book|||CgAACQQAZW5jaAoBAAAAAgIAaWQPAAIDAGx2bAQAAAA=
minecraft:enchanted_book|||CgAACQQAZW5jaAoBAAAAAgIAaWQPAAIDAGx2bAUAAAA=
minecraft:enchanted_book|||CgAACQQAZW5jaAoBAAAAAgIAaWQQAAIDAGx2bAEAAAA=
minecraft:enchanted_book|||CgAACQQAZW5jaAoBAAAAAgIAaWQRAAIDAGx2bAEAAAA=
minecraft:enchanted_book|||CgAACQQAZW5jaAoBAAAAAgIAaWQRAAIDAGx2bAIAAAA=
minecraft:enchanted_book|||CgAACQQAZW5jaAoBAAAAAgIAaWQRAAIDAGx2bAMAAAA=
minecraft:enchanted_book|||CgAACQQAZW5jaAoBAAAAAgIAaWQSAAIDAGx2bAEAAAA=
minecraft:enchanted_book|||CgAACQQAZW5jaAoBAAAAAgIAaWQSAAIDAGx2bAIAAAA=
minecraft:enchanted_book|||CgAACQQAZW5jaAoBAAAAAgIAaWQSAAIDAGx2bAMAAAA=
minecraft:enchanted_book|||CgAACQQAZW5jaAoBAAAAAgIAaWQTAAIDAGx2bAEAAAA=
minecraft:enchanted_book|||CgAACQQAZW5jaAoBAAAAAgIAaWQTAAIDAGx2bAIAAAA=
minecraft:enchanted_book|||CgAACQQAZW5jaAoBAAAAAgIAaWQTAAIDAGx2bAMAAAA=
minecraft:enchanted_book|||CgAACQQAZW5jaAoBAAAAAgIAaWQTAAIDAGx2bAQAAAA=
minecraft:enchanted_book|||CgAACQQAZW5jaAoBAAAAAgIAaWQTAAIDAGx2bAUAAAA=
minecraft:enchanted_book|||CgAACQQAZW5jaAoBAAAAAgIAaWQUAAIDAGx2bAEAAAA=
minecraft:enchanted_book|||CgAACQQAZW5jaAoBAAAAAgIAaWQUAAIDAGx2bAIAAAA=
minecraft:enchanted_book|||CgAACQQAZW5jaAoBAAAAAgIAaWQVAAIDAGx2bAEAAAA=
minecraft:enchanted_book|||CgAACQQAZW5jaAoBAAAAAgIAaWQWAAIDAGx2bAEAAAA=
minecraft:enchanted_book|||CgAACQQAZW5jaAoBAAAAAgIAaWQXAAIDAGx2bAEAAAA=
minecraft:enchanted_book|||CgAACQQAZW5jaAoBAAAAAgIAaWQXAAIDAGx2bAIAAAA=
minecraft:enchanted_book|||CgAACQQAZW5jaAoBAAAAAgIAaWQXAAIDAGx2bAMAAAA=
minecraft:enchanted_book|||CgAACQQAZW5jaAoBAAAAAgIAaWQYAAIDAGx2bAEAAAA=
minecraft:enchanted_book|||CgAACQQAZW5jaAoBAAAAAgIAaWQYAAIDAGx2bAIAAAA=
minecraft:enchanted_book|||CgAACQQAZW5jaAoBAAAAAgIAaWQYAAIDAGx2bAMAAAA=
minecraft:enchanted_book|||CgAACQQAZW5jaAoBAAAAAgIAaWQZAAIDAGx2bAEAAAA=
minecraft:enchanted_book|||CgAACQQAZW5jaAoBAAAAAgIAaWQZAAIDAGx2bAIAAAA=
minecraft:enchanted_book|||CgAACQQAZW5jaAoBAAAAAgIAaWQaAAIDAGx2bAEAAAA=
minecraft:enchanted_book|||CgAACQQAZW5jaAoBAAAAAgIAaWQbAAIDAGx2bAEAAAA=
minecraft:enchanted_book|||CgAACQQAZW5jaAoBAAAAAgIAaWQcAAIDAGx2bAEAAAA=
minecraft:enchanted_book|||CgAACQQAZW5jaAoBAAAAAgIAaWQdAAIDAGx2bAEAAAA=
minecraft:enchanted_book|||CgAACQQAZW5jaAoBAAAAAgIAaWQdAAIDAGx2bAIAAAA=
minecraft:enchanted_book|||CgAACQQAZW5jaAoBAAAAAgIAaWQdAAIDAGx2bAMAAAA=
minecraft:enchanted_book|||CgAACQQAZW5jaAoBAAAAAgIAaWQdAAIDAGx2bAQAAAA=
minecraft:enchanted_book|||CgAACQQAZW5jaAoBAAAAAgIAaWQdAAIDAGx2bAUAAAA=
minecraft:enchanted_book|||CgAACQQAZW5jaAoBAAAAAgIAaWQeAAIDAGx2bAEAAAA=
minecraft:enchanted_book|||CgAACQQAZW5jaAoBAAAAAgIAaWQeAAIDAGx2bAIAAAA=
minecraft:enchanted_book|||CgAACQQAZW5jaAoBAAAAAgIAaWQeAAIDAGx2bAMAAAA=
minecraft:enchanted_book|||CgAACQQAZW5jaAoBAAAAAgIAaWQfAAIDAGx2bAEAAAA=
minecraft:enchanted_book|||CgAACQQAZW5jaAoBAAAAAgIAaWQfAAIDAGx2bAIAAAA=
minecraft:enchanted_book|||CgAACQQAZW5jaAoBAAAAAgIAaWQfAAIDAGx2bAMAAAA=
minecraft:enchanted_book|||CgAACQQAZW5jaAoBAAAAAgIAaWQgAAIDAGx2bAEAAAA=
minecraft:enchanted_book|||CgAACQQAZW5jaAoBAAAAAgIAaWQhAAIDAGx2bAEAAAA=
minecraft:enchanted_book|||CgAACQQAZW5jaAoBAAAAAgIAaWQiAAIDAGx2bAEAAAA=
minecraft:enchanted_book|||CgAACQQAZW5jaAoBAAAAAgIAaWQiAAIDAGx2bAIAAAA=
minecraft:enchanted_book|||CgAACQQAZW5jaAoBAAAAAgIAaWQiAAIDAGx2bAMAAAA=
minecraft:enchanted_book|||CgAACQQAZW5jaAoBAAAAAgIAaWQiAAIDAGx2bAQAAAA=
minecraft:enchanted_book|||CgAACQQAZW5jaAoBAAAAAgIAaWQjAAIDAGx2bAEAAAA=
minecraft:enchanted_book|||CgAACQQAZW5jaAoBAAAAAgIAaWQjAAIDAGx2bAIAAAA=
minecraft:enchanted_book|||CgAACQQAZW5jaAoBAAAAAgIAaWQjAAIDAGx2bAMAAAA=
minecraft:enchanted_book|||CgAACQQAZW5jaAoBAAAAAgIAaWQkAAIDAGx2bAEAAAA=
minecraft:enchanted_book|||CgAACQQAZW5jaAoBAAAAAgIAaWQkAAIDAGx2bAIAAAA=
minecraft:enchanted_book|||CgAACQQAZW5jaAoBAAAAAgIAaWQkAAIDAGx2bAMAAAA=
minecraft:enchanted_book|||CgAACQQAZW5jaAoBAAAAAgIAaWQlAAIDAGx2bAEAAAA=
minecraft:enchanted_book|||CgAACQQAZW5jaAoBAAAAAgIAaWQlAAIDAGx2bAIAAAA=
minecraft:enchanted_book|||CgAACQQAZW5jaAoBAAAAAgIAaWQlAAIDAGx2bAMAAAA=
minecraft:enchanted_book|||CgAACQQAZW5jaAoBAAAAAgIAaWQmAAIDAGx2bAEAAAA=
minecraft:enchanted_book|||CgAACQQAZW5jaAoBAAAAAgIAaWQmAAIDAGx2bAIAAAA=
minecraft:enchanted_book|||CgAACQQAZW5jaAoBAAAAAgIAaWQmAAIDAGx2bAMAAAA=
minecraft:enchanted_book|||CgAACQQAZW5jaAoBAAAAAgIAaWQnAAIDAGx2bAEAAAA=
minecraft:enchanted_book|||CgAACQQAZW5jaAoBAAAAAgIAaWQnAAIDAGx2bAIAAAA=
minecraft:enchanted_book|||CgAACQQAZW5jaAoBAAAAAgIAaWQnAAIDAGx2bAMAAAA=
minecraft:enchanted_book|||CgAACQQAZW5jaAoBAAAAAgIAaWQnAAIDAGx2bAQAAAA=
minecraft:enchanted_book|||CgAACQQAZW5jaAoBAAAAAgIAaWQnAAIDAGx2bAUAAAA=
minecraft:enchanted_book|||CgAACQQAZW5jaAoBAAAAAgIAaWQoAAIDAGx2bAEAAAA=
minecraft:enchanted_book|||CgAACQQAZW5jaAoBAAAAAgIAaWQoAAIDAGx2bAIAAAA=
minecraft:enchanted_book|||CgAACQQAZW5jaAoBAAAAAgIAaWQoAAIDAGx2bAMAAAA=
minecraft:enchanted_book|||CgAACQQAZW5jaAoBAAAAAgIAaWQoAAIDAGx2bAQAAAA=
minecraft:oak_boat|||
minecraft:spruce_boat|||
minecraft:birch_boat|||
minecraft:jungle_boat|||
minecraft:acacia_boat|||
minecraft:dark_oak_boat|||
minecraft:mangrove_boat|||
minecraft:cherry_boat|||
minecraft:pale_oak_boat|||
minecraft:bamboo_raft|||
minecraft:oak_chest_boat|||
minecraft:spruce_chest_boat|||
minecraft:birch_chest_boat|||
minecraft:jungle_chest_boat|||
minecraft:acacia_chest_boat|||
minecraft:dark_oak_chest_boat|||
minecraft:mangrove_chest_boat|||
minecraft:cherry_chest_boat|||
minecraft:pale_oak_chest_boat|||
minecraft:bamboo_chest_raft|||
minecraft:rail||CgAAAw4AcmFpbF9kaXJlY3Rpb24AAAAAAA==|
minecraft:golden_rail||CgAAAQ0AcmFpbF9kYXRhX2JpdAADDgByYWlsX2RpcmVjdGlvbgAAAAAA|
minecraft:detector_rail||CgAAAQ0AcmFpbF9kYXRhX2JpdAADDgByYWlsX2RpcmVjdGlvbgAAAAAA|
minecraft:activator_rail||CgAAAQ0AcmFpbF9kYXRhX2JpdAADDgByYWlsX2RpcmVjdGlvbgAAAAAA|
minecraft:minecart|||
minecraft:chest_minecart|||
minecraft:hopper_minecart|||
minecraft:tnt_minecart|||
minecraft:redstone|||
minecraft:redstone_block|||
minecraft:redstone_torch||CgAACBYAdG9yY2hfZmFjaW5nX2RpcmVjdGlvbgcAdW5rbm93bgA=|
minecraft:lever||CgAACA8AbGV2ZXJfZGlyZWN0aW9uDgBkb3duX2Vhc3Rfd2VzdAEIAG9wZW5fYml0AAA=|
minecraft:wooden_button||CgAAARIAYnV0dG9uX3ByZXNzZWRfYml0AAMQAGZhY2luZ19kaXJlY3Rpb24AAAAAAA==|
minecraft:spruce_button||CgAAARIAYnV0dG9uX3ByZXNzZWRfYml0AAMQAGZhY2luZ19kaXJlY3Rpb24AAAAAAA==|
minecraft:birch_button||CgAAARIAYnV0dG9uX3ByZXNzZWRfYml0AAMQAGZhY2luZ19kaXJlY3Rpb24AAAAAAA==|
minecraft:jungle_button||CgAAARIAYnV0dG9uX3ByZXNzZWRfYml0AAMQAGZhY2luZ19kaXJlY3Rpb24AAAAAAA==|
minecraft:acacia_button||CgAAARIAYnV0dG9uX3ByZXNzZWRfYml0AAMQAGZhY2luZ19kaXJlY3Rpb24AAAAAAA==|
minecraft:dark_oak_button||CgAAARIAYnV0dG9uX3ByZXNzZWRfYml0AAMQAGZhY2luZ19kaXJlY3Rpb24AAAAAAA==|
minecraft:mangrove_button||CgAAARIAYnV0dG9uX3ByZXNzZWRfYml0AAMQAGZhY2luZ19kaXJlY3Rpb24AAAAAAA==|
minecraft:cherry_button||CgAAARIAYnV0dG9uX3ByZXNzZWRfYml0AAMQAGZhY2luZ19kaXJlY3Rpb24AAAAAAA==|
minecraft:pale_oak_button||CgAAARIAYnV0dG9uX3ByZXNzZWRfYml0AAMQAGZhY2luZ19kaXJlY3Rpb24AAAAAAA==|
minecraft:bamboo_button||CgAAARIAYnV0dG9uX3ByZXNzZWRfYml0AAMQAGZhY2luZ19kaXJlY3Rpb24AAAAAAA==|
minecraft:stone_button||CgAAARIAYnV0dG9uX3ByZXNzZWRfYml0AAMQAGZhY2luZ19kaXJlY3Rpb24AAAAAAA==|
minecraft:crimson_button||CgAAARIAYnV0dG9uX3ByZXNzZWRfYml0AAMQAGZhY2luZ19kaXJlY3Rpb24AAAAAAA==|
minecraft:warped_button||CgAAARIAYnV0dG9uX3ByZXNzZWRfYml0AAMQAGZhY2luZ19kaXJlY3Rpb24AAAAAAA==|
minecraft:polished_blackstone_button||CgAAARIAYnV0dG9uX3ByZXNzZWRfYml0AAMQAGZhY2luZ19kaXJlY3Rpb24AAAAAAA==|
minecraft:tripwire_hook||CgAAAQwAYXR0YWNoZWRfYml0AAMJAGRpcmVjdGlvbgAAAAABCwBwb3dlcmVkX2JpdAAA|
minecraft:wooden_pressure_plate||CgAAAw8AcmVkc3RvbmVfc2lnbmFsAAAAAAA=|
minecraft:spruce_pressure_plate||CgAAAw8AcmVkc3RvbmVfc2lnbmFsAAAAAAA=|
minecraft:birch_pressure_plate||CgAAAw8AcmVkc3RvbmVfc2lnbmFsAAAAAAA=|
minecraft:jungle_pressure_plate||CgAAAw8AcmVkc3RvbmVfc2lnbmFsAAAAAAA=|
minecraft:acacia_pressure_plate||CgAAAw8AcmVkc3RvbmVfc2lnbmFsAAAAAAA=|
minecraft:dark_oak_pressure_plate||CgAAAw8AcmVkc3RvbmVfc2lnbmFsAAAAAAA=|
minecraft:mangrove_pressure_plate||CgAAAw8AcmVkc3RvbmVfc2lnbmFsAAAAAAA=|
minecraft:cherry_pressure_plate||CgAAAw8AcmVkc3RvbmVfc2lnbmFsAAAAAAA=|
minecraft:pale_oak_pressure_plate||CgAAAw8AcmVkc3RvbmVfc2lnbmFsAAAAAAA=|
minecraft:bamboo_pressure_plate||CgAAAw8AcmVkc3RvbmVfc2lnbmFsAAAAAAA=|
minecraft:crimson_pressure_plate||CgAAAw8AcmVkc3RvbmVfc2lnbmFsAAAAAAA=|
minecraft:warped_pressure_plate||CgAAAw8AcmVkc3RvbmVfc2lnbmFsAAAAAAA=|
minecraft:stone_pressure_plate||CgAAAw8AcmVkc3RvbmVfc2lnbmFsAAAAAAA=|
minecraft:light_weighted_pressure_plate||CgAAAw8AcmVkc3RvbmVfc2lnbmFsAAAAAAA=|
minecraft:heavy_weighted_pressure_plate||CgAAAw8AcmVkc3RvbmVfc2lnbmFsAAAAAAA=|
minecraft:polished_blackstone_pressure_plate||CgAAAw8AcmVkc3RvbmVfc2lnbmFsAAAAAAA=|
minecraft:observer||CgAACBoAbWluZWNyYWZ0OmZhY2luZ19kaXJlY3Rpb24EAGRvd24BCwBwb3dlcmVkX2JpdAAA|
minecraft:daylight_detector||CgAAAw8AcmVkc3RvbmVfc2lnbmFsAAAAAAA=|
minecraft:repeater|||
minecraft:comparator|||
minecraft:hopper|||
minecraft:dropper||CgAAAxAAZmFjaW5nX2RpcmVjdGlvbgMAAAABDQB0cmlnZ2VyZWRfYml0AAA=|
minecraft:dispenser||CgAAAxAAZmFjaW5nX2RpcmVjdGlvbgMAAAABDQB0cmlnZ2VyZWRfYml0AAA=|
minecraft:crafter||CgAAAQgAY3JhZnRpbmcACAsAb3JpZW50YXRpb24JAGRvd25fZWFzdAENAHRyaWdnZXJlZF9iaXQAAA==|
minecraft:piston||CgAAAxAAZmFjaW5nX2RpcmVjdGlvbgEAAAAA|
minecraft:sticky_piston||CgAAAxAAZmFjaW5nX2RpcmVjdGlvbgEAAAAA|
minecraft:tnt||CgAAAQsAZXhwbG9kZV9iaXQAAA==|
minecraft:name_tag|||
minecraft:loom||CgAAAwkAZGlyZWN0aW9uAAAAAAA=|
minecraft:banner|||CgAAAwQAVHlwZQAAAAAA
minecraft:banner|8||CgAAAwQAVHlwZQAAAAAA
minecraft:banner|7||CgAAAwQAVHlwZQAAAAAA
minecraft:banner|15||CgAAAwQAVHlwZQAAAAAA
minecraft:banner|12||CgAAAwQAVHlwZQAAAAAA
minecraft:banner|14||CgAAAwQAVHlwZQAAAAAA
minecraft:banner|1||CgAAAwQAVHlwZQAAAAAA
minecraft:banner|4||CgAAAwQAVHlwZQAAAAAA
minecraft:banner|5||CgAAAwQAVHlwZQAAAAAA
minecraft:banner|13||CgAAAwQAVHlwZQAAAAAA
minecraft:banner|9||CgAAAwQAVHlwZQAAAAAA
minecraft:banner|3||CgAAAwQAVHlwZQAAAAAA
minecraft:banner|11||CgAAAwQAVHlwZQAAAAAA
minecraft:banner|10||CgAAAwQAVHlwZQAAAAAA
minecraft:banner|2||CgAAAwQAVHlwZQAAAAAA
minecraft:banner|6||CgAAAwQAVHlwZQAAAAAA
minecraft:banner|15||CgAAAwQAVHlwZQEAAAAA
minecraft:creeper_banner_pattern|||
minecraft:skull_banner_pattern|||
minecraft:flower_banner_pattern|||
minecraft:mojang_banner_pattern|||
minecraft:field_masoned_banner_pattern|||
minecraft:bordure_indented_banner_pattern|||
minecraft:piglin_banner_pattern|||
minecraft:globe_banner_pattern|||
minecraft:flow_banner_pattern|||
minecraft:guster_banner_pattern|||
minecraft:angler_pottery_sherd|||
minecraft:archer_pottery_sherd|||
minecraft:arms_up_pottery_sherd|||
minecraft:blade_pottery_sherd|||
minecraft:brewer_pottery_sherd|||
minecraft:burn_pottery_sherd|||
minecraft:danger_pottery_sherd|||
minecraft:explorer_pottery_sherd|||
minecraft:flow_pottery_sherd|||
minecraft:friend_pottery_sherd|||
minecraft:guster_pottery_sherd|||
minecraft:heart_pottery_sherd|||
minecraft:heartbreak_pottery_sherd|||
minecraft:howl_pottery_sherd|||
minecraft:miner_pottery_sherd|||
minecraft:mourner_pottery_sherd|||
minecraft:plenty_pottery_sherd|||
minecraft:prize_pottery_sherd|||
minecraft:scrape_pottery_sherd|||
minecraft:sheaf_pottery_sherd|||
minecraft:shelter_pottery_sherd|||
minecraft:skull_pottery_sherd|||
minecraft:snort_pottery_sherd|||
minecraft:netherite_upgrade_smithing_template|||
minecraft:sentry_armor_trim_smithing_template|||
minecraft:vex_armor_trim_smithing_template|||
minecraft:wild_armor_trim_smithing_template|||
minecraft:coast_armor_trim_smithing_template|||
minecraft:dune_armor_trim_smithing_template|||
minecraft:wayfinder_armor_trim_smithing_template|||
minecraft:shaper_armor_trim_smithing_template|||
minecraft:raiser_armor_trim_smithing_template|||
minecraft:host_armor_trim_smithing_template|||
minecraft:ward_armor_trim_smithing_template|||
minecraft:silence_armor_trim_smithing_template|||
minecraft:tide_armor_trim_smithing_template|||
minecraft:snout_armor_trim_smithing_template|||
minecraft:rib_armor_trim_smithing_template|||
minecraft:eye_armor_trim_smithing_template|||
minecraft:spire_armor_trim_smithing_template|||
minecraft:flow_armor_trim_smithing_template|||
minecraft:bolt_armor_trim_smithing_template|||
minecraft:firework_rocket|||CgAACgkARmlyZXdvcmtzCQoARXhwbG9zaW9ucwAAAAAAAQYARmxpZ2h0AQAA
minecraft:firework_rocket|||CgAACgkARmlyZXdvcmtzCQoARXhwbG9zaW9ucwoBAAAABw0ARmlyZXdvcmtDb2xvcgEAAAAABwwARmlyZXdvcmtGYWRlAAAAAAEPAEZpcmV3b3JrRmxpY2tlcgABDQBGaXJld29ya1RyYWlsAAEMAEZpcmV3b3JrVHlwZQAAAQYARmxpZ2h0AQAA
minecraft:firework_rocket|||CgAACgkARmlyZXdvcmtzCQoARXhwbG9zaW9ucwoBAAAABw0ARmlyZXdvcmtDb2xvcgEAAAAIBwwARmlyZXdvcmtGYWRlAAAAAAEPAEZpcmV3b3JrRmxpY2tlcgABDQBGaXJld29ya1RyYWlsAAEMAEZpcmV3b3JrVHlwZQAAAQYARmxpZ2h0AQAA
minecraft:firework_rocket|||CgAACgkARmlyZXdvcmtzCQoARXhwbG9zaW9ucwoBAAAABw0ARmlyZXdvcmtDb2xvcgEAAAAHBwwARmlyZXdvcmtGYWRlAAAAAAEPAEZpcmV3b3JrRmxpY2tlcgABDQBGaXJld29ya1RyYWlsAAEMAEZpcmV3b3JrVHlwZQAAAQYARmxpZ2h0AQAA
minecraft:firework_rocket|||CgAACgkARmlyZXdvcmtzCQoARXhwbG9zaW9ucwoBAAAABw0ARmlyZXdvcmtDb2xvcgEAAAAPBwwARmlyZXdvcmtGYWRlAAAAAAEPAEZpcmV3b3JrRmxpY2tlcgABDQBGaXJld29ya1RyYWlsAAEMAEZpcmV3b3JrVHlwZQAAAQYARmxpZ2h0AQAA
minecraft:firework_rocket|||CgAACgkARmlyZXdvcmtzCQoARXhwbG9zaW9ucwoBAAAABw0ARmlyZXdvcmtDb2xvcgEAAAAMBwwARmlyZXdvcmtGYWRlAAAAAAEPAEZpcmV3b3JrRmxpY2tlcgABDQBGaXJld29ya1RyYWlsAAEMAEZpcmV3b3JrVHlwZQAAAQYARmxpZ2h0AQAA
minecraft:firework_rocket|||CgAACgkARmlyZXdvcmtzCQoARXhwbG9zaW9ucwoBAAAABw0ARmlyZXdvcmtDb2xvcgEAAAAOBwwARmlyZXdvcmtGYWRlAAAAAAEPAEZpcmV3b3JrRmxpY2tlcgABDQBGaXJld29ya1RyYWlsAAEMAEZpcmV3b3JrVHlwZQAAAQYARmxpZ2h0AQAA
minecraft:firework_rocket|||CgAACgkARmlyZXdvcmtzCQoARXhwbG9zaW9ucwoBAAAABw0ARmlyZXdvcmtDb2xvcgEAAAABBwwARmlyZXdvcmtGYWRlAAAAAAEPAEZpcmV3b3JrRmxpY2tlcgABDQBGaXJld29ya1RyYWlsAAEMAEZpcmV3b3JrVHlwZQAAAQYARmxpZ2h0AQAA
minecraft:firework_rocket|||CgAACgkARmlyZXdvcmtzCQoARXhwbG9zaW9ucwoBAAAABw0ARmlyZXdvcmtDb2xvcgEAAAAEBwwARmlyZXdvcmtGYWRlAAAAAAEPAEZpcmV3b3JrRmxpY2tlcgABDQBGaXJld29ya1RyYWlsAAEMAEZpcmV3b3JrVHlwZQAAAQYARmxpZ2h0AQAA
minecraft:firework_rocket|||CgAACgkARmlyZXdvcmtzCQoARXhwbG9zaW9ucwoBAAAABw0ARmlyZXdvcmtDb2xvcgEAAAAFBwwARmlyZXdvcmtGYWRlAAAAAAEPAEZpcmV3b3JrRmxpY2tlcgABDQBGaXJld29ya1RyYWlsAAEMAEZpcmV3b3JrVHlwZQAAAQYARmxpZ2h0AQAA
minecraft:firework_rocket|||CgAACgkARmlyZXdvcmtzCQoARXhwbG9zaW9ucwoBAAAABw0ARmlyZXdvcmtDb2xvcgEAAAANBwwARmlyZXdvcmtGYWRlAAAAAAEPAEZpcmV3b3JrRmxpY2tlcgABDQBGaXJld29ya1RyYWlsAAEMAEZpcmV3b3JrVHlwZQAAAQYARmxpZ2h0AQAA
minecraft:firework_rocket|||CgAACgkARmlyZXdvcmtzCQoARXhwbG9zaW9ucwoBAAAABw0ARmlyZXdvcmtDb2xvcgEAAAAJBwwARmlyZXdvcmtGYWRlAAAAAAEPAEZpcmV3b3JrRmxpY2tlcgABDQBGaXJld29ya1RyYWlsAAEMAEZpcmV3b3JrVHlwZQAAAQYARmxpZ2h0AQAA
minecraft:firework_rocket|||CgAACgkARmlyZXdvcmtzCQoARXhwbG9zaW9ucwoBAAAABw0ARmlyZXdvcmtDb2xvcgEAAAADBwwARmlyZXdvcmtGYWRlAAAAAAEPAEZpcmV3b3JrRmxpY2tlcgABDQBGaXJld29ya1RyYWlsAAEMAEZpcmV3b3JrVHlwZQAAAQYARmxpZ2h0AQAA
minecraft:firework_rocket|||CgAACgkARmlyZXdvcmtzCQoARXhwbG9zaW9ucwoBAAAABw0ARmlyZXdvcmtDb2xvcgEAAAALBwwARmlyZXdvcmtGYWRlAAAAAAEPAEZpcmV3b3JrRmxpY2tlcgABDQBGaXJld29ya1RyYWlsAAEMAEZpcmV3b3JrVHlwZQAAAQYARmxpZ2h0AQAA
minecraft:firework_rocket|||CgAACgkARmlyZXdvcmtzCQoARXhwbG9zaW9ucwoBAAAABw0ARmlyZXdvcmtDb2xvcgEAAAAKBwwARmlyZXdvcmtGYWRlAAAAAAEPAEZpcmV3b3JrRmxpY2tlcgABDQBGaXJld29ya1RyYWlsAAEMAEZpcmV3b3JrVHlwZQAAAQYARmxpZ2h0AQAA
minecraft:firework_rocket|||CgAACgkARmlyZXdvcmtzCQoARXhwbG9zaW9ucwoBAAAABw0ARmlyZXdvcmtDb2xvcgEAAAACBwwARmlyZXdvcmtGYWRlAAAAAAEPAEZpcmV3b3JrRmxpY2tlcgABDQBGaXJld29ya1RyYWlsAAEMAEZpcmV3b3JrVHlwZQAAAQYARmxpZ2h0AQAA
minecraft:firework_rocket|||CgAACgkARmlyZXdvcmtzCQoARXhwbG9zaW9ucwoBAAAABw0ARmlyZXdvcmtDb2xvcgEAAAAGBwwARmlyZXdvcmtGYWRlAAAAAAEPAEZpcmV3b3JrRmxpY2tlcgABDQBGaXJld29ya1RyYWlsAAEMAEZpcmV3b3JrVHlwZQAAAQYARmxpZ2h0AQAA
minecraft:firework_star|||CgAACg0ARmlyZXdvcmtzSXRlbQcNAEZpcmV3b3JrQ29sb3IBAAAAAAcMAEZpcmV3b3JrRmFkZQAAAAABDwBGaXJld29ya0ZsaWNrZXIAAQ0ARmlyZXdvcmtUcmFpbAABDABGaXJld29ya1R5cGUAAAMLAGN1c3RvbUNvbG9yIR0d/wA=
minecraft:firework_star|8||CgAACg0ARmlyZXdvcmtzSXRlbQcNAEZpcmV3b3JrQ29sb3IBAAAACAcMAEZpcmV3b3JrRmFkZQAAAAABDwBGaXJld29ya0ZsaWNrZXIAAQ0ARmlyZXdvcmtUcmFpbAABDABGaXJld29ya1R5cGUAAAMLAGN1c3RvbUNvbG9yUk9H/wA=
minecraft:firework_star|7||CgAACg0ARmlyZXdvcmtzSXRlbQcNAEZpcmV3b3JrQ29sb3IBAAAABwcMAEZpcmV3b3JrRmFkZQAAAAABDwBGaXJld29ya0ZsaWNrZXIAAQ0ARmlyZXdvcmtUcmFpbAABDABGaXJld29ya1R5cGUAAAMLAGN1c3RvbUNvbG9yl52d/wA=
minecraft:firework_star|15||CgAACg0ARmlyZXdvcmtzSXRlbQcNAEZpcmV3b3JrQ29sb3IBAAAADwcMAEZpcmV3b3JrRmFkZQAAAAABDwBGaXJld29ya0ZsaWNrZXIAAQ0ARmlyZXdvcmtUcmFpbAABDABGaXJld29ya1R5cGUAAAMLAGN1c3RvbUNvbG9y8PDw/wA=
minecraft:firework_star|12||CgAACg0ARmlyZXdvcmtzSXRlbQcNAEZpcmV3b3JrQ29sb3IBAAAADAcMAEZpcmV3b3JrRmFkZQAAAAABDwBGaXJld29ya0ZsaWNrZXIAAQ0ARmlyZXdvcmtUcmFpbAABDABGaXJld29ya1R5cGUAAAMLAGN1c3RvbUNvbG9y2rM6/wA=
minecraft:firework_star|14||CgAACg0ARmlyZXdvcmtzSXRlbQcNAEZpcmV3b3JrQ29sb3IBAAAADgcMAEZpcmV3b3JrRmFkZQAAAAABDwBGaXJld29ya0ZsaWNrZXIAAQ0ARmlyZXdvcmtUcmFpbAABDABGaXJld29ya1R5cGUAAAMLAGN1c3RvbUNvbG9yHYD5/wA=
minecraft:firework_star|1||CgAACg0ARmlyZXdvcmtzSXRlbQcNAEZpcmV3b3JrQ29sb3IBAAAAAQcMAEZpcmV3b3JrRmFkZQAAAAABDwBGaXJld29ya0ZsaWNrZXIAAQ0ARmlyZXdvcmtUcmFpbAABDABGaXJld29ya1R5cGUAAAMLAGN1c3RvbUNvbG9yJi6w/wA=
minecraft:firework_star|4||CgAACg0ARmlyZXdvcmtzSXRlbQcNAEZpcmV3b3JrQ29sb3IBAAAABAcMAEZpcmV3b3JrRmFkZQAAAAABDwBGaXJld29ya0ZsaWNrZXIAAQ0ARmlyZXdvcmtUcmFpbAABDABGaXJld29ya1R5cGUAAAMLAGN1c3RvbUNvbG9yqkQ8/wA=
minecraft:firework_star|5||CgAACg0ARmlyZXdvcmtzSXRlbQcNAEZpcmV3b3JrQ29sb3IBAAAABQcMAEZpcmV3b3JrRmFkZQAAAAABDwBGaXJld29ya0ZsaWNrZXIAAQ0ARmlyZXdvcmtUcmFpbAABDABGaXJld29ya1R5cGUAAAMLAGN1c3RvbUNvbG9yuDKJ/wA=
minecraft:firework_star|13||CgAACg0ARmlyZXdvcmtzSXRlbQcNAEZpcmV3b3JrQ29sb3IBAAAADQcMAEZpcmV3b3JrRmFkZQAAAAABDwBGaXJld29ya0ZsaWNrZXIAAQ0ARmlyZXdvcmtUcmFpbAABDABGaXJld29ya1R5cGUAAAMLAGN1c3RvbUNvbG9yvU7H/wA=
minecraft:firework_star|9||CgAACg0ARmlyZXdvcmtzSXRlbQcNAEZpcmV3b3JrQ29sb3IBAAAACQcMAEZpcmV3b3JrRmFkZQAAAAABDwBGaXJld29ya0ZsaWNrZXIAAQ0ARmlyZXdvcmtUcmFpbAABDABGaXJld29ya1R5cGUAAAMLAGN1c3RvbUNvbG9yqovz/wA=
minecraft:firework_star|3||CgAACg0ARmlyZXdvcmtzSXRlbQcNAEZpcmV3b3JrQ29sb3IBAAAAAwcMAEZpcmV3b3JrRmFkZQAAAAABDwBGaXJld29ya0ZsaWNrZXIAAQ0ARmlyZXdvcmtUcmFpbAABDABGaXJld29ya1R5cGUAAAMLAGN1c3RvbUNvbG9yMlSD/wA=
minecraft:firework_star|11||CgAACg0ARmlyZXdvcmtzSXRlbQcNAEZpcmV3b3JrQ29sb3IBAAAACwcMAEZpcmV3b3JrRmFkZQAAAAABDwBGaXJld29ya0ZsaWNrZXIAAQ0ARmlyZXdvcmtUcmFpbAABDABGaXJld29ya1R5cGUAAAMLAGN1c3RvbUNvbG9yPdj+/wA=
minecraft:firework_star|10||CgAACg0ARmlyZXdvcmtzSXRlbQcNAEZpcmV3b3JrQ29sb3IBAAAACgcMAEZpcmV3b3JrRmFkZQAAAAABDwBGaXJld29ya0ZsaWNrZXIAAQ0ARmlyZXdvcmtUcmFpbAABDABGaXJld29ya1R5cGUAAAMLAGN1c3RvbUNvbG9yH8eA/wA=
minecraft:firework_star|2||CgAACg0ARmlyZXdvcmtzSXRlbQcNAEZpcmV3b3JrQ29sb3IBAAAAAgcMAEZpcmV3b3JrRmFkZQAAAAABDwBGaXJld29ya0ZsaWNrZXIAAQ0ARmlyZXdvcmtUcmFpbAABDABGaXJld29ya1R5cGUAAAMLAGN1c3RvbUNvbG9yFnxe/wA=
minecraft:firework_star|6||CgAACg0ARmlyZXdvcmtzSXRlbQcNAEZpcmV3b3JrQ29sb3IBAAAABgcMAEZpcmV3b3JrRmFkZQAAAAABDwBGaXJld29ya0ZsaWNrZXIAAQ0ARmlyZXdvcmtUcmFpbAABDABGaXJld29ya1R5cGUAAAMLAGN1c3RvbUNvbG9ynJwW/wA=
minecraft:chain|||
minecraft:target|||
minecraft:decorated_pot||CgAAAwkAZGlyZWN0aW9uAAAAAAA=|
minecraft:trial_key|||
minecraft:ominous_trial_key|||
minecraft:lodestone_compass|||
minecraft:wither_spawn_egg|||
minecraft:ender_dragon_spawn_egg|||
minecraft:debug_stick|||";

/// The full vanilla creative catalog in menu (packet) order.
/// Entry id on the wire is index + 1.
pub fn creative_catalog() -> &'static [CreativeEntry] {
    use std::sync::OnceLock;
    static CATALOG: OnceLock<Vec<CreativeEntry>> = OnceLock::new();
    CATALOG.get_or_init(|| {
        let mut out = Vec::with_capacity(1713);
        let mut category = CreativeCategory::Construction;
        for line in CREATIVE_CATALOG_DATA.lines() {
            if let Some(tab) = line.strip_prefix('#') {
                category = match tab {
                    "1" => CreativeCategory::Construction,
                    "2" => CreativeCategory::Nature,
                    "3" => CreativeCategory::Equipment,
                    _ => CreativeCategory::Items,
                };
                continue;
            }
            let mut f = line.split('|');
            let name = f.next().unwrap_or_default();
            let meta: u32 = f.next().unwrap_or_default().parse().unwrap_or(0);
            let bs = f.next().unwrap_or_default();
            let nbt = f.next().unwrap_or_default();
            out.push(CreativeEntry {
                name,
                meta,
                category,
                block_states_b64: if bs.is_empty() { None } else { Some(bs) },
                nbt_b64: if nbt.is_empty() { None } else { Some(nbt) },
            });
        }
        out
    })
}

/// Catalog entry by 1-based wire entry id.
pub fn creative_catalog_entry(entry_id: u64) -> Option<&'static CreativeEntry> {
    if entry_id == 0 {
        return None;
    }
    // Checked conversion: `as usize` truncated a huge wire
    // id on 32-bit targets (2^32+1 wrapped to entry 1).
    creative_catalog().get(usize::try_from(entry_id - 1).ok()?)
}

/// First catalog index of an item name (its earliest menu slot), for
/// ordering / category lookups of plain stacks.
pub fn creative_catalog_index(name: &str) -> Option<usize> {
    use std::collections::HashMap;
    use std::sync::OnceLock;
    static FIRST: OnceLock<HashMap<&'static str, usize>> = OnceLock::new();
    FIRST
        .get_or_init(|| {
            let mut m = HashMap::new();
            for (i, e) in creative_catalog().iter().enumerate() {
                m.entry(e.name).or_insert(i);
            }
            m
        })
        .get(name)
        .copied()
}

/// True when the item appears in the vanilla creative menu at all.
/// Legacy/technical/education ids (minecraft:wool, minecraft:allow,
/// minecraft:element_1, minecraft:agent_spawn_egg, ...) are false.
pub fn in_creative_catalog(name: &str) -> bool {
    creative_catalog_index(name).is_some()
}

impl CreativeEntry {
    /// Strictly decoded catalog NBT payload, if any:
    /// non-canonical base64 is a corrupt catalog entry and
    /// panics (see `stack`), never a lenient decode.
    fn decoded_nbt(&self) -> Option<Vec<u8>> {
        self.nbt_b64.map(|nbt| {
            crate::registry::decode_base64_strict(nbt)
                .unwrap_or_else(|| {
                    panic!(
                        "creative entry {} has non-canonical \
                         NBT base64",
                        self.name
                    )
                })
        })
    }

    /// Plain stack template for this entry (stack_id 0; clone with a
    /// fresh id when staging a creative pick). Count is the vanilla
    /// creative stack size (max stack size).
    pub fn stack(&self) -> ItemStack {
        let mut stack = ItemStack::with_id(
            self.name.to_string(),
            max_stack_size(self.name),
            self.meta,
            0,
        );
        // 072-creative integrator: carry the catalog form so the
        // wire stack renders the right pose / NBT variant.
        // Strict end to end: a stored NBT payload that is not
        // canonical base64 is a corrupt catalog entry, never a
        // lenient decode into plausible bytes (wrong variant) or
        // a silently dropped payload. The catalog is shipped
        // static data, so failing loudly here is the visible
        // failure; every shipped payload is canonical (pinned
        // by `catalog_every_entry_resolves`).
        stack.block_runtime_id = self.block_runtime_id();
        stack.nbt = self.decoded_nbt();
        stack
    }

    /// Block runtime id the client must be sent for this entry so it
    /// renders the right form: the catalog block-state form when one
    /// is specified, else the placed block's default state, else 0
    /// for pure items. (packets::block_runtime_id_for_item only ever
    /// returns the default state — walls/slabs/candles/heads came out
    /// in their default pose.)
    ///
    /// Strict via `Registry::creative_block_runtime_id`: a present
    /// block-state payload must be canonical base64 decoding to a
    /// strict canonical registered state, and a payload-free entry
    /// must name a registered block. There is NO silent fallback
    /// to the default pose (or a bare-name hash) on any failure —
    /// that rendered a corrupted catalog entry wrong/textureless
    /// with nothing to see. The catalog is shipped static data,
    /// so an unresolvable form panics loudly instead; every
    /// shipped entry resolves (pinned by
    /// `catalog_every_entry_resolves` and the registry-side
    /// strict-form audit).
    pub fn block_runtime_id(&self) -> i32 {
        let Some(block) = item_to_block_name(self.name) else {
            return 0;
        };
        registry()
            .creative_block_runtime_id(&block, self.block_states_b64)
            .unwrap_or_else(|| {
                panic!(
                    "creative entry {} (block {}) has no strict \
                     canonical block-state form",
                    self.name, block
                )
            })
    }

    /// Item extra-data payload for the wire: FF FF 01 + LE-NBT when
    /// the entry carries NBT (enchanted book / banner / firework),
    /// else the empty form. Caller appends can-place/can-destroy
    /// (two u32 lengths) and, for the shield, the blocking tick.
    /// Same strict decode as `stack`: non-canonical stored NBT
    /// panics instead of lenient-decoding into plausible bytes.
    pub fn extra_data_nbt_prefix(&self) -> Vec<u8> {
        match self.decoded_nbt() {
            Some(bytes) => {
                let mut v = vec![0xFF, 0xFF, 0x01];
                v.extend_from_slice(&bytes);
                v
            }
            None => vec![0, 0],
        }
    }
}

/// Every catalog entry as a stack template, in menu order. This is
/// what packets::creative_items must return (PARALLEL_NOTES.md
/// 072-creative); entry_id = index + 1 then matches the catalog.
pub fn creative_catalog_stacks() -> Vec<ItemStack> {
    creative_catalog().iter().map(|e| e.stack()).collect()
}

/// Creative entry templates currently sent by packets (old registry
/// dump until the 072-creative packets hook lands). Kept so entry
/// ids the client echoes back still resolve against what was sent.
pub fn creative_content_list() -> &'static [ItemStack] {
    creative_items()
}

/// Sent list in exact vanilla catalog order (072-creative hook
/// landed: packets::creative_items is the catalog, so no re-sort).
pub fn creative_content_list_sorted() -> Vec<ItemStack> {
    creative_items().to_vec()
}

/// Python `_in_creative`, now vanilla-truth: catalog membership.
pub fn in_creative(name: &str) -> bool {
    in_creative_catalog(name)
}

/// entry_id (1-based) of a creative item name in the list currently
/// sent by packets, if present. (Catalog ids take over once the
/// packets hook lands; see creative_catalog_entry.)
/// First-position index over that same sent list, built once:
/// the old per-call linear `position` scan walked up to all
/// 1713 sent stacks (string compare each) for every lookup,
/// while `creative_catalog_index` already proved the
/// first-wins map shape. Source stays `creative_items()`, not
/// the catalog, so a sent name the catalog lacks keeps its
/// entry id exactly as the scan returned it; duplicate names
/// (variant forms, e.g. 47 `minecraft:potion` entries) keep
/// the FIRST position, as `position` did.
pub fn creative_entry_id(name: &str) -> Option<u64> {
    use std::collections::HashMap;
    use std::sync::OnceLock;
    static FIRST: OnceLock<HashMap<&'static str, u64>> =
        OnceLock::new();
    FIRST
        .get_or_init(|| {
            let mut m = HashMap::new();
            for (i, s) in creative_items().iter().enumerate() {
                m.entry(s.name.as_str())
                    .or_insert(i as u64 + 1);
            }
            m
        })
        .get(name)
        .copied()
}

/// Vanilla creative tab: 1 construction, 2 nature, 3 equipment,
/// 4 items; 5 for anything vanilla never shows (legacy/technical/
/// education ids) so junk in the old sent list sinks below Items
/// instead of polluting a real tab. (Not sent in protocol 766; the
/// client assigns tabs, packet order is in-tab order.)
pub fn creative_category(name: &str) -> i32 {
    match creative_catalog_index(name) {
        Some(i) => creative_catalog()[i].category as i32,
        None => 5,
    }
}

/// Exact vanilla menu rank of an item's first entry (0-based), or
/// usize::MAX for non-catalog items. gameplay::creative_sort_key
/// should sort by this (PARALLEL_NOTES.md 072-creative) so in-tab
/// order is vanilla order, not family/alphabetical.
pub fn creative_order_rank(name: &str) -> usize {
    creative_catalog_index(name).unwrap_or(usize::MAX)
}

// ---------------------------------------------------------------------------
// Inventory state
// ---------------------------------------------------------------------------

/// Result of [`Inventory::take_death_drops`].
#[derive(Clone, Debug, Default)]
pub struct DeathDrops {
    /// Stacks to spawn as item entities at the corpse.
    pub drops: Vec<ItemStack>,
    /// Curse of Vanishing stacks destroyed instead of dropped.
    pub vanished: usize,
}

/// A resolved storage location inside an [`Inventory`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SlotRef {
    /// Absolute inventory index 0-35.
    Inventory(usize),
    Armor(usize),
    Offhand,
    Crafting(usize),
    Cursor,
    /// Staged creative item (created_output / recipe grid).
    Created,
}

/// Python `_resolve_slot`.
pub fn resolve_slot(container_id: u8, slot: u8) -> Option<SlotRef> {
    let slot = slot as usize;
    match container_id {
        CONTAINER_COMBINED | CONTAINER_HOTBAR | CONTAINER_INVENTORY => {
            if slot < 36 {
                Some(SlotRef::Inventory(slot))
            } else {
                None
            }
        }
        CONTAINER_ARMOR => {
            if slot < 4 {
                Some(SlotRef::Armor(slot))
            } else {
                None
            }
        }
        // Single-slot containers have exactly one wire slot:
        // any other slot used to alias the real cell, so a
        // stale/malformed request addressed (and the response
        // echoed) a slot the client does not have.
        CONTAINER_OFFHAND => {
            if slot == 0 { Some(SlotRef::Offhand) } else { None }
        }
        CONTAINER_CRAFTING_INPUT => {
            let idx = if (28..=31).contains(&slot) {
                slot - 28
            } else if (32..=35).contains(&slot) {
                slot - 32
            } else {
                slot
            };
            if idx < 4 {
                Some(SlotRef::Crafting(idx))
            } else {
                None
            }
        }
        CONTAINER_CURSOR => {
            if slot == 0 { Some(SlotRef::Cursor) } else { None }
        }
        // The staged creative item lives only at slot 50;
        // other created_output slots are not aliases for it.
        // Recipe-grid containers keep any-slot tolerance:
        // their slot is a grid position, not a fixed cell.
        CONTAINER_CREATED_OUTPUT => {
            if slot == CREATED_OUTPUT_SLOT as usize {
                Some(SlotRef::Created)
            } else {
                None
            }
        }
        c if is_recipe_grid_container(c) => Some(SlotRef::Created),
        _ => None,
    }
}

/// True for created_output / recipe-grid containers (creative staging).
pub fn is_created_container(container_id: u8) -> bool {
    container_id == CONTAINER_CREATED_OUTPUT || is_recipe_grid_container(container_id)
}

/// Python `container_label`.
pub fn container_label(container_id: u8, slot: u8, stack_id: Option<i64>) -> String {
    match stack_id {
        Some(sid) => format!("{}/{}#{}", container_name(container_id), slot, sid),
        None => format!("{}/{}", container_name(container_id), slot),
    }
}

/// Provenance of the bytes currently in a stack's `nbt`:
/// the exact bytes a side-data stamp wrote there, and
/// whether this module may clear them on its own.
///
/// Debt this closes (server lane): `stamp_inventory_nbt`
/// only overwrites `stack.nbt` when the side data is
/// non-empty, so removing the last enchant / repairing
/// damage to 0 / clearing a name left the old stamped
/// NBT on the stack forever (stale glint/tooltip). It
/// cannot just clear on empty: catalog NBT (enchanted
/// book, banner, firework forms) is also `stack.nbt`
/// and must survive. Only bytes recorded here as
/// stamped may ever be cleared, and only while the
/// stack still carries exactly those bytes -- catalog
/// or externally-written NBT is never recorded, hence
/// never cleared.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NbtProvenance {
    /// Stamp bytes this module observed while the stack
    /// carried enchantment/damage side data (the two
    /// side-tables owned here), recorded by
    /// `reconcile_stamped_nbt` during `sync_packets` --
    /// which production only calls immediately after
    /// the server stamp. When that side data is gone
    /// and the bytes are unchanged, they are provably
    /// stale and this module clears them itself.
    SideData(Vec<u8>),
    /// Stamp bytes recorded through `apply_nbt_stamp`
    /// (the server's full side data, incl. the custom
    /// name / banner patterns this module cannot see).
    /// Only an explicit `apply_nbt_stamp(.., None)`
    /// from that same owner may clear these: from here
    /// a name-only stamp is indistinguishable from
    /// catalog NBT, so auto-clearing could delete a
    /// live custom name.
    External(Vec<u8>),
}

impl NbtProvenance {
    /// The exact stamped bytes, either kind.
    pub fn bytes(&self) -> &[u8] {
        match self {
            NbtProvenance::SideData(b)
            | NbtProvenance::External(b) => b,
        }
    }
}

/// Apply one side-data stamp to `stack`, tracking
/// provenance in `ledger` (keyed by `stack_id`, the
/// `Inventory::nbt_provenance` table). This is the
/// entry point the server stamp should call instead
/// of writing `stack.nbt` directly:
///
/// ```ignore
/// let mut ledger = std::mem::take(&mut inv.nbt_provenance);
/// // in the existing per-stack closure:
/// inventory::apply_nbt_stamp(&mut ledger, stack,
///     stack_nbt_bytes(&e, name, &pat, d));
/// inv.nbt_provenance = ledger;
/// ```
///
/// `Some(bytes)` installs the stamp and records it.
/// `None` (side data now empty) unstamps `stack.nbt`
/// (side entries only, via item_data, so merged-over
/// Trim/catalog entries survive; no NBT when nothing
/// else remains) only if it still holds exactly the recorded
/// stamped bytes; unrecorded (catalog/external) NBT
/// is left untouched. A recorded stamp whose bytes
/// no longer match was superseded externally, so the
/// record is dropped rather than risk clearing the
/// replacement later. `stack_id` 0 is the unassigned
/// sentinel shared by unrelated stacks: stamps still
/// install, but nothing is recorded or cleared for
/// it. Returns true when `stack.nbt` changed.
pub fn apply_nbt_stamp(
    ledger: &mut HashMap<i64, NbtProvenance>,
    stack: &mut ItemStack,
    stamped: Option<Vec<u8>>,
) -> bool {
    match stamped {
        Some(bytes) => {
            let changed = stack.nbt.as_deref()
                != Some(bytes.as_slice());
            if stack.stack_id != 0 {
                ledger.insert(
                    stack.stack_id,
                    NbtProvenance::External(bytes.clone()),
                );
            }
            stack.nbt = Some(bytes);
            changed
        }
        None => {
            if stack.stack_id == 0 {
                return false;
            }
            match ledger.remove(&stack.stack_id) {
                Some(prov)
                    if stack.nbt.as_deref()
                        == Some(prov.bytes()) =>
                {
                    // Unstamp, never flatten: the stamp
                    // merged over Trim/catalog entries,
                    // and item_data owns which keys it
                    // wrote (ench/Patterns/Damage/
                    // display.Name).
                    stack.nbt = velors_items::item_data::
                        bedrock_stack_nbt_without_side_entries(
                            stack.nbt.as_deref());
                    true
                }
                // No record (catalog NBT) or superseded
                // bytes: never clear what we did not
                // provably stamp.
                _ => false,
            }
        }
    }
}

/// One player's inventory state (Python Session inventory fields).
#[derive(Clone, Debug)]
pub struct Inventory {
    /// 36 slots: 0-8 hotbar, 9-35 main.
    pub inventory: Vec<Option<ItemStack>>,
    /// 4 slots: helmet, chestplate, leggings, boots.
    pub armor: Vec<Option<ItemStack>>,
    /// 1 slot.
    pub offhand: Vec<Option<ItemStack>>,
    pub cursor: Option<ItemStack>,
    /// 2x2 crafting grid, 4 slots.
    pub crafting: Vec<Option<ItemStack>>,
    /// Staged creative-create item (created_output slot 50).
    pub created_item: Option<ItemStack>,
    pub selected_slot: usize,
    /// Effective gamemode: 0 survival, 1 creative, 2 adventure, 3 spectator.
    pub gamemode: i32,
    /// SPLIT STATE, by design of the packets type: `ItemStack`
    /// carries name/count/meta/nbt/bundle on-stack, but has NO
    /// damage or enchantment field, so those live in these two
    /// side-tables keyed by `stack_id`. Consequences callers
    /// must honour: a stack cloned with the same id aliases the
    /// same side-data (use `split_clone_count` for partial
    /// clones); `set_ref`/`reid_preserving` MOVE entries to the
    /// new id; a stack leaving the inventory (drop/death) keeps
    /// its id so `damage_of` still resolves, and its entries
    /// are orphaned here until overwritten. Unifying this onto
    /// the stack needs a packets-lane field, not an inventory
    /// workaround.
    pub damage: HashMap<i64, i64>,
    /// Enchantments by stack_id; see `damage` (split state).
    pub enchantments: HashMap<i64, gameplay::EnchantList>,
    /// Stamped-NBT provenance by stack_id; see
    /// `NbtProvenance`. Moves with the damage/enchant
    /// tables in `set_ref`/`reid_preserving` and dies
    /// with them in `purge_side_data_id`, so the record
    /// follows the stack it describes. Absence of an
    /// entry means `stack.nbt` (if any) is catalog or
    /// external and must never be auto-cleared.
    pub nbt_provenance: HashMap<i64, NbtProvenance>,
    /// Velors `ItemStack.popTime` by stack_id (same split-state
    /// side-table pattern as `damage`): set to 5 when a stack is
    /// added/picked up (`inventory_pickup`), decremented once per
    /// player tick by `tick_inventory_items` via
    /// `velors_world::inventory_tick`, entry dropped at 0. Moves
    /// with the other tables in `set_ref`/`reid_preserving`, dies
    /// in `purge_side_data_id`. Not persisted (Java popTime is
    /// transient) and not on the Bedrock wire (the client plays
    /// its pickup animation from TakeItemActor).
    /// Set when a stack request touched the held slot (Python
    /// `_stack_held_dirty`): server re-asserts MobEquipment+hotbar.
    pub held_dirty: bool,
    /// Velors bundle sound ids (`velors_items::bundle::INSERT`)
    /// queued by a stack-request bundle insert/pickup for the
    /// server to play at the player (volume/pitch and the
    /// Bedrock wire name are Velors's, `bundle::sound_volume_pitch`
    /// / `bundle::bedrock_sound_name`); drained by
    /// `server::apply_stack_requests` after each request.
    pub pending_bundle_sounds: Vec<&'static str>,
    pub pop_time: HashMap<i64, i32>,
}

/// The four `stack_id`-keyed side-tables of one stack,
/// detached for a re-id / copy (`Inventory::take_side_data`).
#[derive(Default)]
struct SideData {
    damage: Option<i64>,
    enchantments: Option<gameplay::EnchantList>,
    provenance: Option<NbtProvenance>,
    pop_time: Option<i32>,
}

impl Default for Inventory {
    fn default() -> Self {
        Self::new(0)
    }
}

impl Inventory {
    pub fn new(gamemode: i32) -> Self {
        Self {
            inventory: vec![None; 36],
            armor: vec![None; 4],
            offhand: vec![None; 1],
            cursor: None,
            crafting: vec![None; 4],
            created_item: None,
            selected_slot: 0,
            gamemode,
            damage: HashMap::new(),
            enchantments: HashMap::new(),
            nbt_provenance: HashMap::new(),
            held_dirty: false,
            pending_bundle_sounds: Vec::new(),
            pop_time: HashMap::new(),
        }
    }

    /// Snapshot the inventory fields of a packets::PlayerState.
    /// LOSSY by construction: PlayerState has no damage/
    /// enchantment side-tables and no staged creative item,
    /// so a from_player -> apply_to_player round-trip drops
    /// them (the live Inventory in player.rs is authoritative;
    /// apply_to_player only syncs the packet view). Do not
    /// use this to rebuild a live inventory.
    pub fn from_player(player: &PlayerState) -> Self {
        let mut inv = Self::new(player.gamemode);
        inv.inventory = padded(&player.inventory, 36);
        inv.armor = padded(&player.armor, 4);
        inv.offhand = padded(&player.offhand, 1);
        inv.cursor = player.cursor.clone();
        inv.crafting = padded(&player.crafting, 4);
        inv.selected_slot = player.selected_slot;
        // Imported live cells must not retain the id-0
        // template sentinel (a grandfathered / plugin
        // PlayerState can carry catalog clones): each
        // gets its own fresh id, as sync_packets would
        // assign, instead of aliasing every other
        // template. Ghosts (count<=0) hold nothing and
        // are left for the usual purge paths.
        for cell in inv.inventory.iter_mut()
            .chain(inv.armor.iter_mut())
            .chain(inv.offhand.iter_mut())
            .chain(inv.crafting.iter_mut())
            .chain(std::iter::once(&mut inv.cursor))
        {
            if let Some(stack) = cell {
                if stack.count > 0 && stack.stack_id == 0 {
                    stack.stack_id = new_stack_id();
                }
            }
        }
        inv
    }

    /// Write the state back into a packets::PlayerState.
    pub fn apply_to_player(&self, player: &mut PlayerState) {
        player.inventory = self.inventory.clone();
        player.armor = self.armor.clone();
        player.offhand = self.offhand.clone();
        player.cursor = self.cursor.clone();
        player.crafting = self.crafting.clone();
        player.selected_slot = self.selected_slot;
        player.gamemode = self.gamemode;
    }

    pub fn held_item(&self) -> Option<&ItemStack> {
        // A grandfathered count<=0 stack is an empty hand:
        // it must not be usable / rendered as held gear.
        // Hand dispatch is Velors `player_equipment::get_hand`
        // over the plain Bedrock cells (selected hotbar cell).
        velors_world::player_equipment::plain_get_hand(
            &self.inventory,
            &self.armor,
            &self.offhand,
            self.selected_slot,
            velors_world::player_equipment::InteractionHand::Main,
        )
        .filter(|s| s.count > 0)
    }

    /// The piece actually WORN in armor slot `i`: present,
    /// count > 0, and equipping into exactly this slot
    /// (`equip_slot`: elytra=chest, pumpkin/heads=helmet).
    /// A grandfathered ghost (count<=0) or a plugin-placed
    /// wrong-slot piece is not worn -- it gave armor points
    /// only via the slot check in `armor_points`, while
    /// toughness/EPF/respiration/leather/turtle and armor
    /// durability read the raw cell and counted it anyway.
    /// Slots past 3 are never worn armor either: the armor
    /// vec is pub, and an extended vec's cell 4 holding a
    /// shield/totem (`equip_slot` = 4, offhand) passed the
    /// slot-equality filter, so the unbounded
    /// `0..armor.len()` readers (points/toughness/EPF)
    /// counted its Protection as worn-armor EPF.
    fn worn_piece(&self, i: usize) -> Option<&ItemStack> {
        if i >= 4 {
            return None;
        }
        self.armor.get(i).and_then(|s| s.as_ref())
            .filter(|s| s.count > 0 && equip_slot(&s.name) == Some(i))
    }

    pub fn get_ref(&self, slot: SlotRef) -> Option<&ItemStack> {
        match slot {
            SlotRef::Inventory(i) => self.inventory.get(i).and_then(|s| s.as_ref()),
            SlotRef::Armor(i) => self.armor.get(i).and_then(|s| s.as_ref()),
            SlotRef::Offhand => self.offhand.first().and_then(|s| s.as_ref()),
            SlotRef::Crafting(i) => self.crafting.get(i).and_then(|s| s.as_ref()),
            SlotRef::Cursor => self.cursor.as_ref(),
            SlotRef::Created => self.created_item.as_ref(),
        }
    }

    fn get_ref_mut(&mut self, slot: SlotRef) -> Option<&mut ItemStack> {
        match slot {
            SlotRef::Inventory(i) => self.inventory.get_mut(i).and_then(|s| s.as_mut()),
            SlotRef::Armor(i) => self.armor.get_mut(i).and_then(|s| s.as_mut()),
            SlotRef::Offhand => self.offhand.first_mut().and_then(|s| s.as_mut()),
            SlotRef::Crafting(i) => self.crafting.get_mut(i).and_then(|s| s.as_mut()),
            SlotRef::Cursor => self.cursor.as_mut(),
            SlotRef::Created => self.created_item.as_mut(),
        }
    }

    /// Python `_get_slot`.
    pub fn get_slot(&self, container_id: u8, slot: u8) -> Option<&ItemStack> {
        self.get_ref(resolve_slot(container_id, slot)?)
    }

    /// Python `_set_slot`: clones, assigns a FRESH stack id, count<=0
    /// becomes empty. Returns false for an unresolvable slot.
    ///
    /// Side-table contract (dupe/loss audit): the incoming
    /// stack's damage/enchantment entries MOVE to the fresh id
    /// (not copy), so the caller must be moving that stack, not
    /// cloning a stack that stays live elsewhere -- a live alias
    /// carrying the incoming id loses its entries to this write.
    /// The DISPLACED occupant's entries are deliberately NOT
    /// purged here: swap/place-swap write the displaced stack
    /// into the other cell next (its entries must survive this
    /// first write), and `remove_from_slot` whole-removal is
    /// also how a dropped stack leaves (its entries must stay
    /// for the item entity). Purging the displaced occupant in
    /// `set_ref` would break both. A caller that DESTROYS the
    /// displaced stack must purge it after the write
    /// (`purge_side_data`, alias-aware; creative replace/swap,
    /// breakage and destroy paths already do). The one safe
    /// in-write purge is an incoming count<=0 ghost: it holds
    /// nothing and is destroyed by this write, so its tables
    /// die with it unless a live alias still carries its id.
    pub fn set_ref(&mut self, slot: SlotRef, stack: Option<ItemStack>) -> bool {
        // Range first: an out-of-range slot used to return false
        // only AFTER the incoming stack's side-data had been
        // removed from the tables below, silently deleting its
        // enchantments/damage on a rejected write.
        if !self.slot_in_range(slot) {
            return false;
        }
        // Vanilla slot validation: armor slots only accept their
        // equip_slot piece (elytra=chest, pumpkin/heads=helmet),
        // offhand only the Bedrock whitelist.
        if let Some(s) = &stack {
            if s.count > 0 {
                match slot {
                    SlotRef::Armor(i) if equip_slot(&s.name) != Some(i) => {
                        return false;
                    }
                    SlotRef::Offhand if !offhand_allowed(&s.name) => {
                        return false;
                    }
                    _ => {}
                }
            }
        }
        // Incoming ghost (count<=0): destroyed by this write;
        // its side-tables are purged after the write lands
        // (alias-aware, so a live stack sharing the id keeps
        // its tables). Id 0 is the unassigned sentinel shared
        // by unrelated stacks -- never purge on it.
        let ghost_id = match &stack {
            Some(s) if s.count <= 0 && s.stack_id != 0 => {
                Some(s.stack_id)
            }
            _ => None,
        };
        let stack = match stack {
            Some(s) if s.count > 0 => {
                // BH-lane16: move (not copy) side-data to the
                // new id; provenance/pop_time move with it
                // (orphaning provenance made stamped bytes
                // indistinguishable from catalog NBT, never
                // clearable again). Id 0 is the unassigned
                // sentinel shared by unrelated templates:
                // `take_side_data` neither adopts nor
                // deletes key-0 entries.
                let side = self.take_side_data(s.stack_id, false);
                let mut s = s;
                s.stack_id = new_stack_id();
                self.insert_side_data(s.stack_id, side);
                Some(s)
            }
            _ => None,
        };
        match slot {
            SlotRef::Inventory(i) => match self.inventory.get_mut(i) {
                Some(cell) => *cell = stack,
                None => return false,
            },
            SlotRef::Armor(i) => match self.armor.get_mut(i) {
                Some(cell) => *cell = stack,
                None => return false,
            },
            SlotRef::Offhand => {
                if self.offhand.is_empty() {
                    self.offhand.push(None);
                }
                self.offhand[0] = stack;
            }
            SlotRef::Crafting(i) => match self.crafting.get_mut(i) {
                Some(cell) => *cell = stack,
                None => return false,
            },
            SlotRef::Cursor => self.cursor = stack,
            SlotRef::Created => self.created_item = stack,
        }
        if let Some(sid) = ghost_id {
            self.purge_side_data_id(sid);
        }
        true
    }

    /// Is `slot` backed by the current vec lengths? The slot
    /// vecs are pub and a truncated vec (bad restore / plugin
    /// write) resolves via `resolve_slot` yet has no cell:
    /// multi-write paths (Swap) must check this BEFORE the
    /// first write, or the second write fails after the first
    /// already destroyed a stack.
    fn slot_in_range(&self, slot: SlotRef) -> bool {
        match slot {
            SlotRef::Inventory(i) => i < self.inventory.len(),
            SlotRef::Armor(i) => i < self.armor.len(),
            SlotRef::Crafting(i) => i < self.crafting.len(),
            SlotRef::Offhand | SlotRef::Cursor | SlotRef::Created => true,
        }
    }

    pub fn set_slot(&mut self, container_id: u8, slot: u8, stack: Option<ItemStack>) -> bool {
        match resolve_slot(container_id, slot) {
            Some(r) => self.set_ref(r, stack),
            None => false,
        }
    }

    /// BH-lane16: fresh stack id for the stack in `slot`, carrying its
    /// damage/enchantment side-data to the new id. Plain re-iding
    /// (remove_from_slot, merge-into, pick-block swap) orphaned the
    /// side tables, silently deleting enchantments/durability.
    fn reid_preserving(&mut self, slot: SlotRef) {
        let Some(old) = self.get_ref(slot).map(|s| s.stack_id) else { return };
        // Alias-aware: a live stack in another cell carrying
        // the same id (grandfathered clone / plugin write)
        // keeps its tables -- clone the entries to the fresh
        // id instead of moving (stealing) them. Swap-safe:
        // Swap/place-swap do not re-id through here, and
        // pick-block's two sequential re-ids of same-id cells
        // now both keep their tables (first clones because
        // the second cell is still a live alias, second moves
        // once the first cell has its fresh id).
        let alias = self.live_alias_excluding(old, Some(slot));
        // Clone when a live alias keeps the tables, move
        // otherwise; id 0 adopts nothing (`take_side_data`).
        let side = self.take_side_data(old, alias);
        if let Some(s) = self.get_ref_mut(slot) {
            s.stack_id = new_stack_id();
            let new = s.stack_id;
            self.insert_side_data(new, side);
        }
    }

    /// BH-lane16: would `set_ref(slot, stack)` accept this stack?
    /// Checked BEFORE mutating in Move/Swap: previously a move into
    /// a wrong armor/offhand slot failed set_slot but still removed
    /// the source stack, destroying the item.
    fn slot_accepts(&self, slot: SlotRef, stack: &ItemStack) -> bool {
        match slot {
            SlotRef::Armor(i) => equip_slot(&stack.name) == Some(i),
            SlotRef::Offhand => offhand_allowed(&stack.name),
            _ => true,
        }
    }

    pub fn damage_of(&self, stack: &ItemStack) -> i64 {
        // Id 0 is the unassigned sentinel (creative catalog
        // templates): side-data keyed by 0 belongs to no
        // stack and must not read as every template's
        // damage (the server mending lane already refuses
        // key-0 candidates for the same reason).
        if stack.stack_id == 0 {
            return 0;
        }
        self.damage.get(&stack.stack_id).copied().unwrap_or(0)
    }

    /// True when `stack` carries any enchantment, without
    /// cloning the list: `enchantments_of` returns an owned
    /// `Vec<(String, i32)>`, and the emptiness probes below
    /// (`has_enchant_damage_side_data` per cell on every
    /// add, `suitable_hotbar_slot` per hotbar cell) paid a
    /// vec + per-enchant `String` allocation just to read
    /// `is_empty`. Same verdict, id-0 guard included: a
    /// template stack reads unenchanted even with a key-0
    /// entry present, and a present-but-empty entry is
    /// unenchanted, exactly as the cloned list read.
    fn has_enchantments(&self, stack: &ItemStack) -> bool {
        stack.stack_id != 0
            && self.enchantments.get(&stack.stack_id)
                .map_or(false, |list| !list.is_empty())
    }

    /// Python `add_to_inventory`: merge into matching stacks first,
    /// then empty slots (hotbar first). Returns leftover count.
    /// 072: a stack carrying side-data (damage/enchantments keyed
    /// by stack_id) must never merge into a plain stack or be
    /// re-idded on placement — that silently deleted enchantments
    /// and durability when e.g. closing a container returned an
    /// enchanted tool to the inventory.
    /// Damage/enchantment side-data only (not bundle contents):
    /// the part keyed by `stack_id` in the side-tables.
    fn has_enchant_damage_side_data(&self, stack: &ItemStack) -> bool {
        // Guarded accessors: key-0 entries never make a
        // template stack side-data-bearing (which blocked
        // it from merging / placed it whole by sentinel id).
        self.damage_of(stack) != 0
            || self.has_enchantments(stack)
    }

    /// Drop the damage/enchantment side-tables for a stack that
    /// is being DESTROYED (Destroy action, /clear, curse of
    /// vanishing, last consume, creative replace): orphaned
    /// entries otherwise resolve again for any stale clone
    /// carrying the id and grow without bound. NOT for stacks
    /// leaving alive (drop/death): those keep their id so
    /// `damage_of`/`enchantments_of` still resolve for the
    /// spawned item entity (see `damage` field doc).
    fn purge_side_data(&mut self, stack: &ItemStack) {
        self.purge_side_data_id(stack.stack_id);
    }

    /// Alias-aware purge: a duplicate `stack_id` (grandfathered
    /// clone / plugin write -- `clone_stack` keeps the id, see
    /// the `damage` field doc) may still be carried by a LIVE
    /// stack in another cell. Destroying one copy (a ghost
    /// cell, a displaced stack, a cleared stack) must not
    /// strip the surviving copy's enchantments/damage, so the
    /// tables are only dropped when no live cell carries the
    /// id. Callers purge AFTER the destroyed stack leaves its
    /// cell (or while it is a count<=0 ghost, which is not
    /// live), so the destroyed copy itself never blocks this.
    fn purge_side_data_id(&mut self, stack_id: i64) {
        // Id 0 is the shared unassigned sentinel: destroying
        // one template stack never purges key-0 entries.
        if stack_id == 0 {
            return;
        }
        if !self.live_alias_excluding(stack_id, None) {
            self.damage.remove(&stack_id);
            self.enchantments.remove(&stack_id);
            // A surviving provenance record would let a
            // stale clone reusing this id have its NBT
            // cleared as if stamped; it dies with the
            // other side-tables.
            self.nbt_provenance.remove(&stack_id);
            self.pop_time.remove(&stack_id);
        }
    }

    /// Is a live (count > 0) stack carrying `stack_id` present
    /// in any cell other than `exclude`? The single alias
    /// probe behind the alias-aware purge and the alias-aware
    /// re-id/damage transfers: destroying or re-iding one copy
    /// must never strip a surviving copy's side-tables.
    /// Bundle CONTENTS count too: an inner stack is a live
    /// stack carrying its own id, and a duplicate inner id
    /// survives `sync_packets` (which normalizes outer cells
    /// only; contents normalize on bundle rewrite), so wear
    /// or a purge keyed by that id would otherwise share /
    /// strip the inner copy's tables. The excluded cell's
    /// inners are distinct stacks from its outer stack and
    /// are still probed.
    fn live_alias_excluding(
        &self,
        stack_id: i64,
        exclude: Option<SlotRef>,
    ) -> bool {
        fn inner_alias(
            stack: &ItemStack,
            stack_id: i64,
            depth: u32,
        ) -> bool {
            // Same depth cap as bundle identity /
            // normalize_bundle_contents.
            if depth > 32 {
                return false;
            }
            stack.bundle_items().iter().any(|inner| {
                (inner.count > 0
                    && inner.stack_id == stack_id)
                    || inner_alias(inner, stack_id, depth + 1)
            })
        }
        let live = |c: &Option<ItemStack>| {
            c.as_ref().map_or(false, |st| {
                st.count > 0 && st.stack_id == stack_id
            })
        };
        let inners = |c: &Option<ItemStack>| {
            c.as_ref().map_or(false, |st| {
                inner_alias(st, stack_id, 0)
            })
        };
        // Every cell with its SlotRef, in the original probe
        // order. Only offhand cell 0 is the Offhand SlotRef;
        // extra grandfathered cells are still live stacks,
        // so they carry no SlotRef and can never be the
        // excluded cell. The excluded cell's bundle inners
        // are still probed (`inners` is not gated).
        let mut cells = self.inventory.iter().enumerate()
            .map(|(i, c)| (Some(SlotRef::Inventory(i)), c))
            .chain(self.armor.iter().enumerate()
                .map(|(i, c)| (Some(SlotRef::Armor(i)), c)))
            .chain(self.offhand.iter().enumerate().map(|(i, c)| {
                (if i == 0 { Some(SlotRef::Offhand) } else { None }, c)
            }))
            .chain(self.crafting.iter().enumerate()
                .map(|(i, c)| (Some(SlotRef::Crafting(i)), c)))
            .chain(std::iter::once((Some(SlotRef::Cursor), &self.cursor)))
            .chain(std::iter::once(
                (Some(SlotRef::Created), &self.created_item),
            ));
        cells.any(|(slot, c)| (exclude != slot && live(c)) || inners(c))
    }

    /// Detach all four side-tables for `stack_id`: moved
    /// out, or cloned when `clone` (a live alias keeps its
    /// tables). Id 0 is the unassigned sentinel: key-0
    /// entries belong to no stack, so nothing is adopted,
    /// cloned or deleted for it. Single owner of the
    /// four-table walk `set_ref` / `reid_preserving` /
    /// `copy_side_data` each used to spell out.
    fn take_side_data(&mut self, stack_id: i64, clone: bool) -> SideData {
        if stack_id == 0 {
            return SideData::default();
        }
        if clone {
            SideData {
                damage: self.damage.get(&stack_id).copied(),
                enchantments: self.enchantments.get(&stack_id).cloned(),
                provenance: self.nbt_provenance.get(&stack_id).cloned(),
                pop_time: self.pop_time.get(&stack_id).copied(),
            }
        } else {
            SideData {
                damage: self.damage.remove(&stack_id),
                enchantments: self.enchantments.remove(&stack_id),
                provenance: self.nbt_provenance.remove(&stack_id),
                pop_time: self.pop_time.remove(&stack_id),
            }
        }
    }

    /// Install detached side-data under `stack_id`, dropping
    /// empty entries (damage/pop_time 0, empty enchant
    /// list) as the re-id paths always have; provenance
    /// installs unconditionally. An absent/empty entry
    /// leaves any existing entry under `stack_id` untouched
    /// (the `copy_side_data` contract).
    fn insert_side_data(&mut self, stack_id: i64, data: SideData) {
        if let Some(d) = data.damage {
            if d != 0 {
                self.damage.insert(stack_id, d);
            }
        }
        if let Some(e) = data.enchantments {
            if !e.is_empty() {
                self.enchantments.insert(stack_id, e);
            }
        }
        if let Some(p) = data.provenance {
            self.nbt_provenance.insert(stack_id, p);
        }
        if let Some(pop) = data.pop_time {
            if pop != 0 {
                self.pop_time.insert(stack_id, pop);
            }
        }
    }

    /// Copy (not move) the side-tables from one stack id to
    /// another. Used after a same-id alias swap: the first
    /// `set_ref` moved the shared entries to the first cell's
    /// fresh id and the second write found none left for the
    /// other copy. All three tables copy, provenance
    /// included: copying only damage/enchantments left the
    /// second copy's stamped NBT unrecorded, so a later
    /// sync re-recorded it as `SideData` and clearing the
    /// side data could then wipe a live custom-name stamp
    /// that was recorded `External`.
    fn copy_side_data(&mut self, from_id: i64, to_id: i64) {
        // Neither side may be the id-0 sentinel: key-0
        // entries are no stack's side-data to copy, and
        // writing under 0 would arm every template stack.
        if from_id == to_id || from_id == 0 || to_id == 0 {
            return;
        }
        let side = self.take_side_data(from_id, true);
        self.insert_side_data(to_id, side);
    }

    /// Bundle contents rewritten by a stack-request insert /
    /// pickup: `try_insert` merging keeps the EXISTING inner
    /// stack's identity, so merging into a grandfathered
    /// id-0 inner template grew a live stack on the sentinel
    /// (the bundle-cell edition of the merge-into-template-
    /// cell fix in `add_to_inventory`), and split chunks /
    /// grandfathered contents can carry one real `stack_id`
    /// on several live inner stacks, aliasing each other's
    /// side-tables. Fresh-id id-0 live inners and every
    /// duplicate live id after the first (copying its
    /// side-tables, as the same-id alias swap does); key-0
    /// entries belong to no stack, ghosts (count<=0) hold
    /// nothing and stay for the usual purge paths, and the
    /// first carrier of a real id keeps it so its tables
    /// never move. Nesting recurses to the same depth cap
    /// packets uses for bundle identity
    /// (`MAX_BUNDLE_IDENTITY_DEPTH`, 32).
    fn normalize_bundle_contents(
        &mut self,
        contents: &mut items::BundleContents,
    ) {
        fn walk(
            items: &mut [ItemStack],
            seen: &mut Vec<i64>,
            copies: &mut Vec<(i64, i64)>,
            depth: u32,
        ) {
            if depth > 32 {
                return;
            }
            for stack in items.iter_mut() {
                if stack.count > 0 {
                    if stack.stack_id == 0 {
                        stack.stack_id = new_stack_id();
                        seen.push(stack.stack_id);
                    } else if seen.contains(&stack.stack_id) {
                        let old = stack.stack_id;
                        stack.stack_id = new_stack_id();
                        seen.push(stack.stack_id);
                        copies.push((old, stack.stack_id));
                    } else {
                        seen.push(stack.stack_id);
                    }
                }
                if let Some(data) = &mut stack.bundle {
                    walk(&mut data.items, seen, copies,
                         depth + 1);
                }
            }
        }
        let mut seen = Vec::new();
        let mut copies = Vec::new();
        walk(&mut contents.items, &mut seen, &mut copies, 0);
        for (from, to) in copies {
            self.copy_side_data(from, to);
        }
    }

    /// Destroy the staged creative item outright (mode switch,
    /// re-stage, death, menu close in survival, request-end
    /// discard of a taken stage): its side-tables die with it
    /// instead of orphaning. Safe after a whole-stack take:
    /// `set_ref` already moved the entries to the destination's
    /// fresh id, so purging the staged id is a no-op there;
    /// after a partial take it removes the destroyed
    /// remainder's entries (the taken part got a fresh id).
    fn discard_created_item(&mut self) {
        if let Some(staged) = self.created_item.take() {
            self.purge_side_data(&staged);
        }
    }

    fn has_side_data(&self, stack: &ItemStack) -> bool {
        self.has_enchant_damage_side_data(stack)
            // BH INVENTORY-BUNDLE: a non-empty bundle is side-data:
            // placed whole, never merged into a plain stack (the
            // contents would be lost) nor re-idded away.
            || bundle_non_empty(stack)
    }

    pub fn add_to_inventory(&mut self, stack: &ItemStack) -> i32 {
        if stack.count <= 0 {
            // Nothing to add: a negative count previously
            // *subtracted* from a merge target / placed a
            // negative stack in an empty slot.
            return 0;
        }
        // Velors `Inventory.add(-1, stack)` owns the ordering/amount
        // decision (velors_world::inventory_pickup::bedrock_pickup_plan:
        // merge selected -> offhand -> slots, then first free main slot;
        // identity-bearing stacks placed whole, never merged/split).
        // This caller only snapshots cells and executes placements,
        // preserving Bedrock stack identity: side-tables keyed by
        // stack_id, ghost purging, and id-0 template re-id. The local
        // merge-then-fill loops that used to decide this are deleted.
        use velors_world::inventory_pickup::{
            bedrock_pickup_plan, BedrockPickupCell, BedrockPickupPlacement,
            BedrockPickupSlot,
        };
        let whole = self.has_side_data(stack);
        let cell_of = |inv: &Self, cur: &Option<ItemStack>| match cur {
            Some(cur) if cur.count > 0 => BedrockPickupCell {
                count: cur.count,
                // Never merge plain pieces into a side-data stack (they
                // would inherit its enchantments/damage/contents), and
                // NBT forms never merge into a plain same-name stack.
                mergeable: !whole
                    && !inv.has_side_data(cur)
                    && same_item(cur, stack)
                    && cur.nbt == stack.nbt
                    && bundle_is_empty(cur)
                    && bundle_is_empty(stack),
                empty: false,
            },
            // Absent or ghost (count<=0): empty, as everywhere else.
            _ => BedrockPickupCell::EMPTY,
        };
        let cells: Vec<BedrockPickupCell> = self
            .inventory
            .iter()
            .take(36)
            .map(|cur| cell_of(self, cur))
            .collect();
        let offhand = self.offhand.first().map(|cur| cell_of(self, cur));
        let plan = bedrock_pickup_plan(
            self.selected_slot % 9,
            &cells,
            offhand,
            stack.count,
            max_stack_size(&stack.name),
            whole,
        );
        for placement in plan.placements {
            match placement {
                BedrockPickupPlacement::Merge { slot, amount } => {
                    let cell = match slot {
                        BedrockPickupSlot::Inventory(i) => {
                            self.inventory.get_mut(i)
                        }
                        BedrockPickupSlot::Offhand => self.offhand.first_mut(),
                    };
                    if let Some(Some(cur)) = cell {
                        cur.count = cur.count.saturating_add(amount);
                        // Merging into an id-0 template cell grows a live
                        // stack on the sentinel; key-0 entries belong to
                        // no stack, so a fresh id loses nothing. A real
                        // id stays stable for its side-tables.
                        if cur.stack_id == 0 {
                            cur.stack_id = new_stack_id();
                        }
                        // Velors pickup: target popTime = 5.
                        let id = cur.stack_id;
                        self.pop_time.insert(id, 5);
                    }
                }
                BedrockPickupPlacement::Place { slot, amount } => {
                    if let Some(ghost) = self.inventory[slot].take() {
                        self.purge_side_data(&ghost);
                    }
                    // Keep nbt/block form, not a plain stack.
                    let mut placed = split_clone_count(stack, amount);
                    placed.stack_id = new_stack_id();
                    self.pop_time.insert(placed.stack_id, 5);
                    self.inventory[slot] = Some(placed);
                }
                BedrockPickupPlacement::PlaceWhole { slot } => {
                    if let Some(ghost) = self.inventory[slot].take() {
                        // Same id as the incoming side-data stack: the
                        // tables are the incoming stack's own, not the
                        // ghost's to kill.
                        if ghost.stack_id != stack.stack_id {
                            self.purge_side_data(&ghost);
                        }
                    }
                    // Place whole, preserving stack_id (side-data key).
                    // A filled-bundle template still has the id-0
                    // sentinel: placing it whole must not leave a live
                    // cell aliased with every other template.
                    let mut placed = stack.clone();
                    if placed.stack_id == 0 {
                        placed.stack_id = new_stack_id();
                    }
                    self.pop_time.insert(placed.stack_id, 5);
                    self.inventory[slot] = Some(placed);
                }
            }
        }
        plan.leftover
    }

    /// One player tick of Velors inventory/equipment ticking
    /// (`velors_world::inventory_tick::bedrock_tick_inventory` /
    /// `bedrock_tick_equipment`, the single owner of scan order,
    /// empty/air gate, selected-hotbar MainHand, equipment order,
    /// and the pop-time decrement): every non-empty ordinary,
    /// armour, and offhand stack's pop-time counts down from the 5
    /// set on add/pickup and its entry is dropped at 0. Server-only
    /// item dispatch is collected and returned in scan order as
    /// `(name, inventory index, equipment slot)`; the only vanilla
    /// `inventoryTick` item is the filled map, whose map-data
    /// update has no owner yet (no server map data; see
    /// PK_MAP_INFO_REQUEST in server.rs), so the caller drops the
    /// list until map data exists -- the pop-time scan itself is
    /// the live effect, not a synthetic always-zero scan.
    pub fn tick_inventory_items(
        &mut self,
    ) -> Vec<(String, Option<usize>,
              Option<velors_core::equipment_slot::EquipmentSlot>)> {
        use velors_world::inventory_tick::{
            bedrock_tick_equipment, bedrock_tick_inventory, BedrockTickSlot,
        };
        // Fixed 41-cell scan (36 inventory + 4 armor + 1 offhand)
        // borrowing names in place. The previous snapshot cloned
        // every occupied cell's name and allocated four Vecs on
        // every player tick, then re-inserted/removed every live
        // pop-time entry even when nothing changed. Cells past
        // each cap and short vecs (padded empty) behave exactly
        // as the old resize(36/4/1) snapshot did.
        let mut ids = [0i64; 41];
        let mut pops = [0i32; 41];
        let mut present = [false; 41];
        // Pop entries live only ~5 ticks after a pickup, so the
        // table is empty on almost every tick: skip the per-cell
        // hash lookups entirely then (all pops stay 0, which the
        // Velors decrement leaves alone, and write-back below
        // is a no-op for absent entries).
        let track = !self.pop_time.is_empty();
        for (cells, offset, cap) in [
            (&self.inventory, 0usize, 36usize),
            (&self.armor, 36, 4),
            (&self.offhand, 40, 1),
        ] {
            for (i, cell) in cells.iter().take(cap).enumerate() {
                if let Some(st) = cell {
                    // Id-0 templates own no entry (key 0 belongs
                    // to no stack) and are never written back.
                    if st.stack_id != 0 {
                        ids[offset + i] = st.stack_id;
                        if track {
                            if let Some(&pop) =
                                self.pop_time.get(&st.stack_id)
                            {
                                pops[offset + i] = pop;
                                present[offset + i] = true;
                            }
                        }
                    }
                }
            }
        }
        let initial = pops;
        let selected = self.selected_slot;
        let mut dispatched = Vec::new();
        {
            let (inv_pops, rest) = pops.split_at_mut(36);
            let (armor_pops, off_pops) = rest.split_at_mut(4);
            // IterMut yields cells with the pops borrow's lifetime,
            // so each slot can escape the FnMut closure; indexing
            // the captured slice would tie every cell to the
            // closure borrow.
            let mut inv_iter = inv_pops.iter_mut();
            let inventory = &self.inventory;
            let mut slots: [BedrockTickSlot<'_>; 36] =
                std::array::from_fn(|i| BedrockTickSlot {
                    stack: inventory.get(i)
                        .and_then(|cell| cell.as_ref())
                        .map(|st| (st.name.as_str(), st.count)),
                    pop_time: inv_iter.next()
                        .expect("36 inventory pops above"),
                });
            bedrock_tick_inventory(
                &mut slots, selected, true,
                &mut |name, index, equipment| {
                    dispatched.push((name.to_owned(), index, equipment));
                });
            let mut armor_iter = armor_pops.iter_mut();
            let armor = &self.armor;
            let mut armor_slots: [BedrockTickSlot<'_>; 4] =
                std::array::from_fn(|i| BedrockTickSlot {
                    stack: armor.get(i)
                        .and_then(|cell| cell.as_ref())
                        .map(|st| (st.name.as_str(), st.count)),
                    pop_time: armor_iter.next()
                        .expect("4 armor pops above"),
                });
            let mut off_slot = BedrockTickSlot {
                stack: self.offhand.first()
                    .and_then(|cell| cell.as_ref())
                    .map(|st| (st.name.as_str(), st.count)),
                pop_time: &mut off_pops[0],
            };
            bedrock_tick_equipment(
                &mut armor_slots, &mut off_slot, true,
                &mut |name, index, equipment| {
                    dispatched.push((name.to_owned(), index, equipment));
                });
        }
        // Write pop-times back by stack_id; 0 (expired or never
        // set) drops the entry so the table cannot grow stale.
        // Only the last cell carrying an id decides its final
        // entry (alias copies tick independently: a ghost/air
        // alias after a live one keeps the undecremented value,
        // exactly as the old in-order insert chain left it), so
        // scan in reverse and write each id once -- and only
        // when the entry actually changes, plus the standing
        // removal of a present 0 entry.
        let mut seen = [0i64; 41];
        let mut seen_len = 0usize;
        for i in (0..41).rev() {
            let id = ids[i];
            if id == 0 || seen[..seen_len].contains(&id) {
                continue;
            }
            seen[seen_len] = id;
            seen_len += 1;
            if pops[i] != 0 {
                if !(present[i] && initial[i] == pops[i]) {
                    self.pop_time.insert(id, pops[i]);
                }
            } else if present[i] {
                self.pop_time.remove(&id);
            }
        }
        dispatched
    }

    /// Python `_add_prefer_selected`: selected hotbar slot first, so a
    /// creative pick returned on menu close ends up in the hand.
    pub fn add_prefer_selected(&mut self, stack: &ItemStack) -> i32 {
        if stack.count <= 0 {
            return 0;
        }
        if self.has_side_data(stack) {
            return self.add_to_inventory(stack);
        }
        let slot = self.selected_slot % 9;
        if slot >= self.inventory.len() {
            return self.add_to_inventory(stack);
        }
        // Ghost in the selected slot is an empty hand, not a
        // merge debt / occupied slot (see add_to_inventory).
        if self.inventory[slot].as_ref()
            .map_or(false, |s| s.count <= 0)
        {
            let ghost = self.inventory[slot].take().unwrap();
            self.purge_side_data(&ghost);
        }
        match &self.inventory[slot] {
            None => {
                // Cap at the vanilla stack limit (was: whole
                // over-limit stack placed in the selected
                // slot); the rest merges/fills normally.
                let moved = max_stack_size(&stack.name).min(stack.count);
                let mut placed = split_clone_count(stack, moved);
                placed.stack_id = new_stack_id();
                self.pop_time.insert(placed.stack_id, 5);
                self.inventory[slot] = Some(placed);
                if moved == stack.count {
                    0
                } else {
                    let rest = split_clone_count(stack, stack.count - moved);
                    self.add_to_inventory(&rest)
                }
            }
            // Never merge plain pieces into a side-data stack:
            // they would inherit its enchantments/damage
            // (add_to_inventory and Move already gate this).
            Some(cur) if same_item(cur, stack) && cur.nbt == stack.nbt
                && bundle_is_empty(cur) && bundle_is_empty(stack)
                && !self.has_side_data(cur) => {
                let room = max_stack_size(&stack.name)
                    .saturating_sub(cur.count);
                let moved = room.min(stack.count);
                if moved > 0 {
                    let cell = self.inventory[slot].as_mut().unwrap();
                    cell.count = cell.count.saturating_add(moved);
                    self.reid_preserving(SlotRef::Inventory(slot));
                    if let Some(cell) = self.inventory[slot].as_ref() {
                        let id = cell.stack_id;
                        self.pop_time.insert(id, 5);
                    }
                    if moved == stack.count {
                        return 0;
                    }
                    let rest = split_clone_count(stack, stack.count - moved);
                    return self.add_to_inventory(&rest);
                }
                self.add_to_inventory(stack)
            }
            _ => self.add_to_inventory(stack),
        }
    }

    /// Python `_return_cursor_and_crafting`: closing returns
    /// cursor/created/crafting items to the inventory in every
    /// gamemode. Returns stacks that did not fit (server drops them).
    pub fn return_cursor_and_crafting(&mut self) -> Vec<ItemStack> {
        let mut drops = Vec::new();
        if let Some(cursor) = self.cursor.take() {
            if cursor.count <= 0 {
                // Ghost cursor: destroyed on close, tables too
                // (add_* reporting 0 leftover orphaned them).
                self.purge_side_data(&cursor);
            } else {
                let leftover = self.add_prefer_selected(&cursor);
                if leftover > 0 {
                    drops.push(split_clone_count(&cursor, leftover));
                }
            }
        }
        if let Some(created) = self.created_item.take() {
            // creative-create staged but never placed (menu closed
            // mid-pick): deliver it instead of deleting it -- but
            // only while still creative. Staging in creative then
            // switching to survival before closing was a free
            // full stack (the take paths below gate the same way).
            if self.gamemode == 1 && created.count > 0 {
                let leftover = self.add_prefer_selected(&created);
                if leftover > 0 {
                    drops.push(split_clone_count(&created, leftover));
                }
            } else {
                // Staged pick discarded (mode switch / ghost
                // stage): side-tables die with it, crafting
                // still returns below.
                self.purge_side_data(&created);
            }
        }
        for i in 0..self.crafting.len().min(4) {
            if let Some(stack) = self.crafting[i].take() {
                if stack.count <= 0 {
                    self.purge_side_data(&stack);
                    continue;
                }
                let leftover = self.add_to_inventory(&stack);
                if leftover > 0 {
                    drops.push(split_clone_count(&stack, leftover));
                }
            }
        }
        drops
    }

    /// Python `handle_block_pick` logic (middle-click), minus packets:
    /// select the hotbar slot holding it, swap it in from the main
    /// inventory, or (creative) give a full stack. True if changed.
    pub fn pick_block(&mut self, block_name: &str) -> bool {
        if block_name == "minecraft:air" {
            return false;
        }
        // Newer-than-native original block: pick gives the
        // real-named marked substitute stack.
        let original_pick =
            crate::multiprotocol::is_original(block_name);
        let item_name = if original_pick {
            crate::multiprotocol::substitute_for(block_name)
        } else if registry().item_by_name.contains_key(block_name) {
            Some(block_name.to_string())
        } else {
            // reverse _ITEM_TO_BLOCK lookup
            let mut found = None;
            for (name, _, _) in &registry().items {
                if item_to_block_name(name).as_deref() == Some(block_name) {
                    found = Some(name.clone());
                    break;
                }
            }
            found
        };
        let item_name = match item_name {
            Some(n) => n,
            None => return false,
        };
        let existing = (0..self.inventory.len().min(36)).find(|&i| {
            self.inventory[i]
                .as_ref()
                .map(|s| {
                    s.count > 0
                        && if original_pick {
                            crate::multiprotocol::stack_original(s)
                                .as_deref()
                                == Some(block_name)
                        } else {
                            s.name == item_name
                                && crate::multiprotocol::stack_original(s)
                                    .is_none()
                        }
                })
                .unwrap_or(false)
        });
        let selected = self.selected_slot % 9;
        match existing {
            Some(i) if i < 9 => {
                self.selected_slot = i;
                // Selecting an id-0 template already in
                // the hotbar makes it the live held
                // stack: fresh id instead of retaining
                // the sentinel (the main-inventory swap
                // arm below re-ids both cells; this arm
                // was the retention path that did not).
                if let Some(stack) =
                    self.inventory[i].as_mut()
                {
                    if stack.stack_id == 0 {
                        stack.stack_id = new_stack_id();
                    }
                }
            }
            Some(i) => {
                if selected >= self.inventory.len() {
                    // Truncated slot vec: the selected cell
                    // has no backing, swap would panic.
                    return false;
                }
                self.inventory.swap(selected, i);
                // BH-lane16: re-id without orphaning side-data.
                self.reid_preserving(SlotRef::Inventory(selected));
                self.reid_preserving(SlotRef::Inventory(i));
            }
            None if self.gamemode == 1 => {
                // BH-lane16: exact catalog form (meta/NBT/block pose),
                // placed via Velors's suitable_hotbar; a displaced
                // stack moves to a free slot instead of vanishing.
                let mut stack = if original_pick {
                    let mut marked =
                        crate::multiprotocol::drop_stack(
                            block_name, 64, 0);
                    marked.count =
                        max_stack_size(&item_name).min(64);
                    marked
                } else {
                    creative_catalog_index(&item_name)
                        .map(|i| creative_catalog()[i].stack())
                        .unwrap_or_else(|| ItemStack::new(
                            &item_name,
                            max_stack_size(&item_name), 0))
                };
                stack.stack_id = new_stack_id();
                let target = self.suitable_hotbar_slot();
                if target >= self.inventory.len() {
                    return false;
                }
                // Ghost displaced: destroyed, not relocated
                // to the free slot. (Written without a
                // `filter` closure capturing `&mut self` while
                // indexing `self.inventory` -- a needless
                // borrow-checker risk in unverified code.)
                if let Some(ghost) = self.inventory[target]
                    .as_ref().filter(|d| d.count <= 0).cloned()
                {
                    self.purge_side_data(&ghost);
                    self.inventory[target] = None;
                }
                if let Some(mut displaced) =
                    self.inventory[target].take()
                {
                    // Relocating a displaced template to a
                    // free slot is a placement: fresh id
                    // instead of the id-0 sentinel (a real
                    // id keeps its side-tables).
                    if displaced.stack_id == 0 {
                        displaced.stack_id = new_stack_id();
                    }
                    // The just-emptied target is itself None:
                    // searching from 0 found IT whenever it
                    // preceded the real free slot, put the
                    // displaced stack back, and the write
                    // below overwrote (destroyed) it even
                    // though a free slot existed.
                    // A ghost cell is a free slot here too:
                    // searching only for `None` creative-
                    // replaced the displaced stack while a
                    // count<=0 cell sat empty.
                    if let Some(free) = (0..self.inventory.len().min(36))
                        .find(|&i| i != target
                            && self.inventory[i].as_ref()
                                .map_or(true, |st| st.count <= 0)) {
                        if let Some(ghost) =
                            self.inventory[free].take()
                        {
                            self.purge_side_data(&ghost);
                        }
                        self.inventory[free] = Some(displaced);
                    } else {
                        // Creative replace: displaced is
                        // discarded, side-tables die with it.
                        self.purge_side_data(&displaced);
                    }
                }
                self.inventory[target] = Some(stack);
                self.selected_slot = target;
            }
            None => return false,
        }
        true
    }

    /// Velors `PlayerInventory::suitable_hotbar` (velors-world
    /// player_inventory.rs, LGPL-3.0-or-later), adapted: first empty
    /// hotbar slot scanning from the selected one, else first
    /// unenchanted hotbar slot, else the selected slot itself.
    pub fn suitable_hotbar_slot(&self) -> usize {
        // Decision owned by velors-world player_inventory
        // (plain_suitable_hotbar); only cell facts are gathered here.
        // Ghost cell (count<=0) is empty: pick-block used to skip it
        // and displace a real stack instead. A missing cell is not
        // empty but counts as unenchanted, as before.
        let empty = std::array::from_fn(|i| {
            self.inventory.get(i).map_or(false, |c| {
                c.as_ref().map_or(true, |s| s.count <= 0)
            })
        });
        let enchanted = std::array::from_fn(|i| {
            self.inventory.get(i)
                .and_then(|c| c.as_ref())
                .map(|s| self.has_enchantments(s))
                .unwrap_or(false)
        });
        velors_world::player_inventory::plain_suitable_hotbar(
            self.selected_slot, empty, enchanted)
    }

    /// Python `armor_points`.
    pub fn armor_points(&self) -> i32 {
        // One `armor_info` walk per cell, capped at the
        // four real armor slots: the old shape first ran
        // `worn_piece` (whose `equip_slot` itself starts
        // with `armor_info`) and then `armor_info` again,
        // over an unbounded `armor.len()` whose cells
        // past 3 `worn_piece` always rejects. Equivalent
        // verdicts: `armor_info` returning this cell's
        // slot is exactly the worn case that scored --
        // `equip_slot` answers that same slot for it --
        // while elytra/pumpkin/heads (worn, no armor
        // points), wrong-slot pieces and ghosts
        // (count<=0) score nothing, as before.
        self.armor.iter().take(4).enumerate()
            .filter_map(|(i, cell)| {
                let stack = cell.as_ref()
                    .filter(|s| s.count > 0)?;
                match armor_info(&stack.name) {
                    Some((slot, points)) if slot == i => {
                        Some(points)
                    }
                    _ => None,
                }
            })
            .sum()
    }

    /// Enchantments stored on a stack (empty if none).
    pub fn enchantments_of(&self, stack: &ItemStack) -> gameplay::EnchantList {
        // Id-0 sentinel guard, as in `damage_of`: key-0
        // entries granted their enchantments (protection,
        // soul_speed, curse of vanishing, binding, ...)
        // to every unassigned template stack.
        if stack.stack_id == 0 {
            return gameplay::EnchantList::default();
        }
        self.enchantments.get(&stack.stack_id).cloned().unwrap_or_default()
    }

    pub fn held_enchantments(&self) -> gameplay::EnchantList {
        self.held_item().map(|s| self.enchantments_of(s)).unwrap_or_default()
    }

    /// Enchantments of the piece actually WORN in armor
    /// slot `slot` (0 helmet .. 3 boots), empty otherwise.
    /// Guarded like every other worn reader (`worn_piece`):
    /// an out-of-range slot, an empty cell, a ghost
    /// (count<=0) stack, or a piece equipping into a
    /// different slot yields no enchantments, even though
    /// its side-table entry still exists. Callers outside
    /// this module must use this instead of reading the
    /// raw `armor[slot]` cell through `enchantments_of`,
    /// which would grant a carried/ghost piece's enchants
    /// (soul_speed, frost_walker, thorns, ...) as worn.
    pub fn worn_enchantments(&self, slot: usize) -> gameplay::EnchantList {
        if slot >= 4 {
            return gameplay::EnchantList::default();
        }
        self.worn_piece(slot)
            .map(|s| self.enchantments_of(s))
            .unwrap_or_default()
    }

    /// Enchant the held item (server hook for /enchant + anvil/table).
    pub fn enchant_held(
        &mut self,
        enchant: &str,
        level: i32,
        allow_any: bool,
    ) -> Result<(), String> {
        let slot = SlotRef::Inventory(self.selected_slot % 9);
        let stack = self.get_ref(slot).cloned()
            .filter(|s| s.count > 0)
            .ok_or_else(|| "no held item".to_string())?;
        let mut list = self.enchantments_of(&stack);
        gameplay::apply_enchantment(&mut list, &stack.name, enchant, level, allow_any)?;
        // Fresh stack id (side-data carried by reid_preserving)
        // so the client re-renders the enchantment NBT instead
        // of keeping the pre-enchant stack image; held slot is
        // dirty for MobEquipment re-assert. Re-id BEFORE
        // inserting the new list: inserting under the old id
        // first also enchanted any live alias copy sharing
        // that id (and reid_preserving then cloned the new
        // list onto the held stack, leaving the alias
        // enchanted for free).
        self.reid_preserving(slot);
        if let Some(sid) = self.get_ref(slot).map(|s| s.stack_id) {
            self.enchantments.insert(sid, list);
        }
        self.held_dirty = true;
        Ok(())
    }

    /// Total armor toughness of worn pieces (diamond 2, netherite 3).
    pub fn armor_toughness_total(&self) -> f64 {
        // Capped at the four real slots, as in
        // `armor_points`: `worn_piece` rejects every
        // cell past 3, so scanning an extended armor
        // vec further only burned the damage path.
        (0..self.armor.len().min(4))
            .filter_map(|i| self.worn_piece(i))
            .map(|s| gameplay::armor_toughness(&s.name)).sum()
    }

    /// Total enchantment protection factor for a damage kind.
    /// `kind` is a `DamageProfile::epf_kind` or a raw cause (mapped
    /// through the profile). Fireballs take Fire + Projectile
    /// Protection on top of Protection; Protection is counted once.
    pub fn protection_epf_total(&self, kind: &str) -> i32 {
        let kind = match kind {
            "fire" | "blast" | "projectile" | "fall" | "fireball"
            | "generic" | "" => kind,
            other => damage_profile(other).epf_kind,
        };
        if kind.is_empty() || self.enchantments.is_empty() {
            // Empty enchantment table: every worn piece's
            // list is the empty default, whose EPF total
            // is 0 -- skip the Vec + per-piece list clones
            // below on the common unenchanted damage path.
            return 0;
        }
        // One owner: Velors's `minecraft:damage_protection`
        // effects in the enchant registry, evaluated by
        // `velors_items::enchant::Enchantments::modify_value_with`
        // via `gameplay::armor_epf_total` (cap 20, fireball arm
        // included). The inline per-level factor loop that
        // duplicated those definitions here is deleted.
        let pieces: Vec<gameplay::EnchantList> =
            (0..self.armor.len().min(4))
                .filter_map(|i| self.worn_piece(i))
                .map(|stack| self.enchantments_of(stack))
                .collect();
        gameplay::armor_epf_total(&pieces, kind)
    }

    /// Vanilla damage after armor+toughness+EPF+resistance for a
    /// cause string. Armor points only apply to armor-reducible
    /// causes (fire/lava/magma included; fall/campfire/drown/etc.
    /// bypass points but keep their EPF); void/starve ignore
    /// Resistance too.
    pub fn damage_after_armor(&self, amount: f64, kind: &str, resistance: i32) -> f64 {
        let p = damage_profile(kind);
        gameplay::damage_after_armor(
            amount,
            if p.armor_applies { self.armor_points() } else { 0 },
            if p.armor_applies { self.armor_toughness_total() } else { 0.0 },
            self.protection_epf_total(p.epf_kind),
            if p.resistance_applies { resistance } else { 0 },
        )
    }

    /// Enchantment level on one armor piece (0 helmet .. 3 boots).
    /// Worn pieces only (`worn_piece`): reading the raw cell let
    /// a ghost (count<=0) or wrong-slot piece grant soul_speed /
    /// frost_walker / aqua_affinity, unlike every other worn
    /// reader (points/toughness/EPF/respiration).
    pub fn armor_enchant_level(&self, slot: usize, enchant: &str) -> i32 {
        gameplay::enchant_level(&self.worn_enchantments(slot), enchant)
    }

    /// Respiration level on the worn helmet (air drain divisor).
    pub fn respiration_level(&self) -> i32 {
        // Only a piece actually worn on the head counts
        // (armor_enchant_level alone read any cell content).
        self.worn_piece(0)
            .map(|s| gameplay::enchant_level(
                &self.enchantments_of(s), "respiration"))
            .unwrap_or(0)
    }

    /// True when the worn boots are leather (powder-snow freeze /
    /// sink immunity).
    pub fn wearing_leather_boots(&self) -> bool {
        // Short-name, like `equip_slot`/`worn_piece`: a bare
        // `leather_boots` piece is worn (equip slot 3) and
        // must grant the immunity too.
        self.worn_piece(3)
            .map(|s| short_name(&s.name) == "leather_boots")
            .unwrap_or(false)
    }

    /// True when the worn helmet is a turtle shell (10 s Water
    /// Breathing on entering water).
    pub fn wearing_turtle_helmet(&self) -> bool {
        self.worn_piece(0)
            .map(|s| short_name(&s.name) == "turtle_helmet")
            .unwrap_or(false)
    }

    /// Damage every worn armor piece for one incoming hit
    /// (`armor_durability_loss` per piece; netherite is exempt on
    /// magma). Returns the slots whose piece broke, for sync.
    pub fn damage_armor_for_hit(&mut self, amount: f64, cause: &str) -> Vec<usize> {
        let loss = armor_durability_loss(amount, cause);
        if loss <= 0 {
            return Vec::new();
        }
        let short = short_name(cause);
        let mut broken = Vec::new();
        for i in 0..4 {
            let netherite = self.worn_piece(i)
                .map(|s| s.name.contains("netherite_"))
                .unwrap_or(false);
            if netherite && matches!(short, "magma" | "hot_floor") {
                continue;
            }
            if self.worn_piece(i).is_some()
                && self.damage_ref(SlotRef::Armor(i), loss)
            {
                broken.push(i);
            }
        }
        broken
    }

    /// Slot holding a shield: main hand first, then offhand.
    pub fn shield_slot(&self) -> Option<SlotRef> {
        let held = SlotRef::Inventory(self.selected_slot % 9);
        // Short-name, like `offhand_allowed`/`equip_slot`.
        if velors_world::player_equipment::plain_get_hand(
            &self.inventory,
            &self.armor,
            &self.offhand,
            self.selected_slot,
            velors_world::player_equipment::InteractionHand::Main,
        )
            .filter(|s| s.count > 0)
            .map(|s| short_name(&s.name)) == Some("shield")
        {
            return Some(held);
        }
        if velors_world::player_equipment::plain_get_hand(
            &self.inventory,
            &self.armor,
            &self.offhand,
            self.selected_slot,
            velors_world::player_equipment::InteractionHand::Off,
        )
            .filter(|s| s.count > 0)
            .map(|s| short_name(&s.name)) == Some("shield")
        {
            return Some(SlotRef::Offhand);
        }
        None
    }

    /// Apply shield durability for one blocked hit at `slot`.
    /// Returns (durability actually lost, broke).
    ///
    /// Only a live shield in a hand can wear: the selected
    /// hotbar slot or the offhand (either hand, not just
    /// `shield_slot`'s main-hand-first pick -- a recorded
    /// offhand block must still wear the offhand shield
    /// when the main hand also holds one). Before this
    /// guard any addressed cell wore at the shield rate:
    /// a sword/armor/cursor/crafting stack, a shield
    /// sitting in a non-selected slot, and even an empty
    /// or ghost cell all took (or reported) shield loss,
    /// and creative reported a loss `damage_ref` never
    /// applied. The reported loss is measured, not the
    /// attempted rate, so Unbreaking rolls that consume
    /// fewer points and a break near the limit report
    /// what the shield really lost.
    pub fn damage_shield_at(&mut self, slot: SlotRef, amount: f64) -> (i64, bool) {
        let in_hand = slot == SlotRef::Offhand
            || slot == SlotRef::Inventory(self.selected_slot % 9);
        if !in_hand {
            return (0, false);
        }
        let before = match self.get_ref(slot) {
            Some(s) if s.count > 0
                && short_name(&s.name) == "shield" =>
            {
                self.damage_of(s).max(0)
            }
            _ => return (0, false),
        };
        // Break-report limit via Velors
        // `durability::stack_max_damage`
        // (`items::item_max_durability`), the same owner
        // `damage_ref` breaks against -- not the local
        // table read directly.
        let limit = i64::from(
            items::item_max_durability("minecraft:shield"));
        // Velors dispatch owns the gates and the item-damage
        // function (free below 3 blocked, else floor(1 + blocked);
        // NaN applies to 0); `ShieldBlockingWorld` above is the
        // Bedrock adapter, `damage_ref` the real wear.
        let mut stack = velors_world::item_durability::DurabilityStack::bedrock(
            limit as i32,
            before,
            1,
            false,
        );
        let mut world = ShieldBlockingWorld {
            inv: self,
            slot,
            requested: 0,
            broke: false,
        };
        let _ = velors_world::blocking_item_damage::hurt(
            &mut stack,
            &mut world,
            (),
            amount as f32,
            crate::velors_adapter::shield_rules().item_damage,
        );
        if world.broke {
            return ((limit - before).max(0), true);
        }
        let after = world.inv.get_ref(slot)
            .map(|s| world.inv.damage_of(s).max(0))
            .unwrap_or(before);
        ((after - before).max(0), false)
    }

    /// True when a stack carries Curse of Vanishing
    /// (`gameplay::death_item_fate` Destroy, the enchant
    /// registry in gameplay.rs being Velors's).
    pub fn has_curse_of_vanishing(&self, stack: &ItemStack) -> bool {
        gameplay::death_item_fate(&self.enchantments_of(stack), false)
            == gameplay::DeathItemFate::Destroy
    }

    /// Bedrock `minecraft:item_lock` gate (velors-command item
    /// module, single owner of the component compound):
    /// lock_in_slot blocks every relocation, lock_in_inventory
    /// blocks only leaving the player's inventory. Creative is
    /// exempt, mirroring `binding_locked`; server-side paths
    /// (death, commands, breakage) never consult this.
    fn item_lock_blocks(&self, slot: SlotRef, leaves_inventory: bool) -> bool {
        self.gamemode != 1
            && self.get_ref(slot).filter(|st| st.count > 0).is_some_and(|st| {
                velors_command::item::bedrock_item_lock_blocks(
                    st.nbt.as_deref(), leaves_inventory)
            })
    }

    /// Slots that count as "inside the player's inventory" for
    /// lock_in_inventory: inventory/armor/offhand/cursor.
    /// Crafting, creative staging and unresolvable (container)
    /// ends are outside it.
    fn slot_is_player_inventory(slot: Option<SlotRef>) -> bool {
        matches!(slot, Some(SlotRef::Inventory(_) | SlotRef::Armor(_)
            | SlotRef::Offhand | SlotRef::Cursor))
    }

    /// Curse of Binding lock on a worn armor slot: survival/
    /// adventure clients cannot move/swap/drop/destroy the
    /// piece out of its armor slot (`gameplay::
    /// can_unequip_armor`; creative may, death drops it --
    /// `take_death_drops`/`set_ref` stay server-side and
    /// unlocked, so breakage/clear/death still work).
    fn binding_locked(&self, slot: SlotRef) -> bool {
        if !matches!(slot, SlotRef::Armor(_)) {
            return false;
        }
        match self.get_ref(slot).filter(|s| s.count > 0) {
            Some(stack) => !gameplay::can_unequip_armor(
                &self.enchantments_of(stack),
                self.gamemode == 1,
                false,
            ),
            None => false,
        }
    }

    /// Death drops: inventory + armor + offhand + cursor + crafting
    /// grid (the old kill path dropped only 0-35 and kept the rest
    /// through respawn). Curse of Vanishing stacks are destroyed
    /// instead, including under keepInventory. The staged creative
    /// item is not a real stack: it is cleared, never dropped.
    pub fn take_death_drops(&mut self, keep_inventory: bool) -> DeathDrops {
        let mut out = DeathDrops::default();
        self.discard_created_item();
        let mut vanished_ids: Vec<i64> = Vec::new();
        let take = |out: &mut DeathDrops,
                        cell: &mut Option<ItemStack>,
                        inv: &Inventory,
                        vanished_ids: &mut Vec<i64>| {
            if let Some(stack) = cell.take() {
                if stack.count <= 0 {
                    // Grandfathered empty stack: never
                    // dropped/kept as a zombie; purge its
                    // side-tables via vanished_ids (not
                    // counted as a vanishing curse).
                    vanished_ids.push(stack.stack_id);
                    return;
                }
                // gameplay::death_item_fate: vanishing destroys
                // even under keepInventory, binding never saves.
                // Bedrock keep_on_death (velors-command item
                // module) keeps the stack like keepInventory.
                let keep = keep_inventory
                    || velors_command::item::bedrock_keep_on_death(
                        stack.nbt.as_deref());
                match gameplay::death_item_fate(
                    &inv.enchantments_of(&stack), keep)
                {
                    gameplay::DeathItemFate::Destroy => {
                        out.vanished += 1;
                        vanished_ids.push(stack.stack_id);
                    }
                    gameplay::DeathItemFate::Keep => {
                        // Kept (keepInventory) template is
                        // still a live stack after respawn:
                        // fresh id, not the sentinel.
                        let mut stack = stack;
                        if stack.stack_id == 0 {
                            stack.stack_id = new_stack_id();
                        }
                        *cell = Some(stack);
                    }
                    gameplay::DeathItemFate::Drop => {
                        // A dropped id-0 template becomes a
                        // real item entity: fresh id, so it
                        // never aliases other templates
                        // (its side-data reads were guarded
                        // empty; bundle rides on-stack).
                        let mut stack = stack;
                        if stack.stack_id == 0 {
                            stack.stack_id = new_stack_id();
                        }
                        out.drops.push(stack);
                    }
                }
            }
        };
        // Borrow dance: check vanishing against a snapshot of the
        // enchantment side-table instead of &self while mutating.
        let ench = self.enchantments.clone();
        let probe = Inventory {
            enchantments: ench,
            ..Inventory::new(self.gamemode)
        };
        for i in 0..self.inventory.len() {
            let mut cell = self.inventory[i].take();
            take(&mut out, &mut cell, &probe, &mut vanished_ids);
            self.inventory[i] = cell;
        }
        for i in 0..self.armor.len() {
            let mut cell = self.armor[i].take();
            take(&mut out, &mut cell, &probe, &mut vanished_ids);
            self.armor[i] = cell;
        }
        for i in 0..self.offhand.len() {
            let mut cell = self.offhand[i].take();
            take(&mut out, &mut cell, &probe, &mut vanished_ids);
            self.offhand[i] = cell;
        }
        for i in 0..self.crafting.len() {
            let mut cell = self.crafting[i].take();
            take(&mut out, &mut cell, &probe, &mut vanished_ids);
            self.crafting[i] = cell;
        }
        let mut cell = self.cursor.take();
        take(&mut out, &mut cell, &probe, &mut vanished_ids);
        self.cursor = cell;
        // Vanished stacks are destroyed, not dropped: their
        // side-tables must not outlive them (dropped stacks
        // keep theirs for the item entity).
        for sid in vanished_ids {
            // A dropped alias carrying the same id keeps its
            // side-tables for the item entity; purge_side_data_id
            // covers a kept alias still in a cell.
            if !out.drops.iter().any(|st| st.stack_id == sid) {
                self.purge_side_data_id(sid);
            }
        }
        out
    }

    /// Python `_damage_stack` on a resolved slot. True if it broke.
    pub fn damage_ref(&mut self, slot: SlotRef, amount: i64) -> bool {
        if self.gamemode == 1 || amount <= 0 {
            // amount <= 0 previously *repaired* (negative damage
            // stored, has_side_data stuck on); repair is
            // mending/anvil/grindstone, never damage_ref.
            return false;
        }
        let (name, sid, count, unbreakable) = match self.get_ref(slot) {
            // Ghost stack: nothing to wear out (it used to
            // "break" and purge as if a real piece died).
            Some(s) if s.count > 0 => (
                s.name.clone(),
                s.stack_id,
                s.count,
                // Velors `properties::damageable`'s unbreakable
                // gate, read off the stack's own NBT root: a
                // stack carrying `minecraft:unbreakable` never
                // wears or breaks, whatever slot it sits in.
                velors_items::properties::unbreakable_from_stack_nbt(
                    s.nbt.as_deref()),
            ),
            _ => return false,
        };
        if unbreakable {
            return false;
        }
        // Velors component durability owns the wear state:
        // catalog max + pristine damage are the prototype, the
        // stored side-table wear is the patch over it
        // (`velors_world::component_durability`). Guarded read:
        // a template (id 0) stack starts undamaged whatever sits
        // under key 0.
        let stored = if sid == 0 {
            0
        } else {
            self.damage.get(&sid).copied().unwrap_or(0)
        };
        let mut durability =
            velors_world::component_durability::ComponentDurability::bedrock(
                items::item_max_durability(&name),
                stored,
                count,
                short_name(&name) == "air",
            );
        if !durability.is_damageable() {
            return false;
        }
        let limit = i64::from(durability.max_damage());
        // Unbreaking rolls PER durability point (vanilla): a
        // 5-point armor/shield hit is five independent rolls,
        // not one roll negating all 5. Same probability table
        // (gameplay::durability_consume_chance). Each roll MUST
        // be independent of the stack's current state: the old
        // roll was a pure function of (stack_id, current
        // damage), so a failed 1-point roll changed neither
        // and repeated identically forever -- ~75% of
        // Unbreaking III tools (first roll failed) never wore
        // at all. Rolls now come from a process-wide splitmix
        // stream (one fresh value per point, thread-safe).
        let unbreaking = if sid == 0 {
            0
        } else {
            self.enchantments.get(&sid)
                .map(|l| gameplay::enchant_level(l, "unbreaking"))
                .unwrap_or(0)
        };
        let mut consumed = amount;
        if unbreaking > 0 {
            // Elytra is worn armor for the Unbreaking formula
            // (60% + 40/(level+1)), not a tool; armor_info
            // alone missed it (it has no armor points).
            let is_armor = armor_info(&name).is_some()
                || short_name(&name) == "elytra";
            let chance = gameplay::durability_consume_chance(unbreaking, is_armor);
            consumed = 0;
            // Roll once per incoming point, stopping once
            // the consumed points reach the remaining
            // durability (further points cannot change
            // the break/cap outcome). Capping the ROLLS
            // at `limit` instead was wrong: a failed roll
            // consumes nothing, so a hit far past the
            // limit could only break the item if every
            // one of the `limit` rolls succeeded (e.g.
            // Unbreaking III golden sword, limit 32,
            // chance 0.25: a 100_000-point hit consumed
            // ~8 and survived). `max(1)`: a grandfathered
            // stack already at/past the limit still needs
            // one consumed point to reach the break path.
            let cap = (limit
                - i64::from(durability.damage())).max(1);
            for _point in 0..amount {
                if consumed >= cap {
                    break;
                }
                if unbreaking_roll() < chance {
                    consumed += 1;
                }
            }
        }
        if consumed <= 0 {
            return false;
        }
        // Velors `hurtAndBreak` owns the wear ordering and break
        // decision over the component stack. Elytra never breaks
        // (vanilla): `hurtWithoutBreaking` caps wear at max-1 and
        // it merely stops gliding.
        let before = durability.damage();
        if short_name(&name) == "elytra"
            && before >= durability.max_damage().saturating_sub(1)
        {
            return false; // elytra at/over max-1: no churn, never breaks
        }
        let points = i32::try_from(consumed).unwrap_or(i32::MAX);
        let mut world = RolledDurabilityWorld;
        let applied = if short_name(&name) == "elytra" {
            velors_world::item_durability::hurt_without_breaking(
                &mut durability,
                &mut world,
                points,
            )
        } else {
            velors_world::item_durability::hurt_and_break(
                &mut durability,
                &mut world,
                points,
                true,
            )
        };
        if applied.is_err() {
            return false;
        }
        if durability.is_broken() {
            // Broken: side-tables die with the stack (they
            // were orphaned here, so a stale clone still
            // resolved enchantments_of/damage_of after
            // breakage).
            self.set_ref(slot, None);
            self.purge_side_data_id(sid);
            return true;
        }
        if durability.damage() == before {
            return false; // elytra already at max-1: no churn
        }
        let dmg = i64::from(durability.damage());
        {
            // Move (not copy) side-data to the fresh id: the old
            // entries were left behind as duplicates. Alias-
            // aware like reid_preserving: a live copy sharing
            // the id keeps its (pre-hit) damage/enchantments
            // instead of being stripped by this stack's wear.
            // Provenance moves/clones with them (this manual
            // re-id was the one transfer that dropped it:
            // the record stayed orphaned under the old id,
            // so the worn stack's stamped NBT read as
            // catalog/external and a later sync re-recorded
            // an `External` name stamp as `SideData`).
            // Pop-time is the fourth side-table and moves/
            // clones the same way: leaving it under the old
            // id orphaned the entry (never ticked down,
            // table grew stale) and the worn stack lost its
            // pickup pop, unlike every `reid_preserving` /
            // `set_ref` transfer.
            let alias = self.live_alias_excluding(sid, Some(slot));
            // Id-0 template: wear lands on the fresh id
            // below; key-0 entries are neither adopted
            // nor deleted.
            let (ench, prov, pop) = if sid == 0 {
                (None, None, None)
            } else if alias {
                (self.enchantments.get(&sid).cloned(),
                 self.nbt_provenance.get(&sid).cloned(),
                 self.pop_time.get(&sid).copied())
            } else {
                self.damage.remove(&sid);
                (self.enchantments.remove(&sid),
                 self.nbt_provenance.remove(&sid),
                 self.pop_time.remove(&sid))
            };
            if let Some(s) = self.get_ref_mut(slot) {
                s.stack_id = new_stack_id();
                let new_sid = s.stack_id;
                self.damage.insert(new_sid, dmg);
                if let Some(e) = ench {
                    if !e.is_empty() {
                        self.enchantments.insert(new_sid, e);
                    }
                }
                if let Some(p) = prov {
                    self.nbt_provenance.insert(new_sid, p);
                }
                if let Some(pop) = pop {
                    if pop != 0 {
                        self.pop_time.insert(new_sid, pop);
                    }
                }
            }
            false
        }
    }

    pub fn damage_held(&mut self, amount: i64) -> bool {
        self.damage_ref(SlotRef::Inventory(self.selected_slot % 9), amount)
    }

    /// Python `_consume_one_held`: returns the consumed item name.
    pub fn consume_one_held(&mut self) -> Option<String> {
        let slot = self.selected_slot % 9;
        if slot >= self.inventory.len() {
            return None;
        }
        // A grandfathered count<=0 held stack is nothing to
        // consume: it used to report a free eat/use and only
        // then clear. Clear the zombie, report none.
        if self.inventory[slot].as_ref()
            .map(|s| s.count <= 0).unwrap_or(false)
        {
            let gone = self.inventory[slot].take().unwrap();
            self.purge_side_data(&gone);
            return None;
        }
        let name = self.inventory[slot].as_ref()?.name.clone();
        // 072-gamemode: only consumes_items modes (0|2) spend.
        if gameplay::gamemode_rules(self.gamemode).consumes_items {
            let stack = self.inventory[slot].as_mut().unwrap();
            stack.count -= 1;
            if stack.count <= 0 {
                let gone = self.inventory[slot].take().unwrap();
                self.purge_side_data(&gone);
            } else {
                // Split-off-one: remainder keeps its
                // enchantment/damage side-data (bare re-id
                // orphaned them, e.g. enchanted food stack).
                self.reid_preserving(SlotRef::Inventory(slot));
            }
        }
        Some(name)
    }

    /// Python `cmd_clear` per-target core: remove up to `max_count`
    /// (negative = all) of `item` (None = everything) from
    /// inventory+armor+offhand. Returns removed count.
    pub fn clear_items(&mut self, item: Option<&str>, max_count: i32) -> i32 {
        // An explicit zero limit removes nothing -- ghost
        // cells included (they used to be swept anyway).
        if max_count == 0 {
            return 0;
        }
        let mut removed = 0;
        let mut cleared_ids: Vec<i64> = Vec::new();
        for slots in [&mut self.inventory, &mut self.armor, &mut self.offhand] {
            for cell in slots.iter_mut() {
                if max_count >= 0 && removed >= max_count {
                    // Limit reached: stop before touching
                    // any further cell in any slot vec. The
                    // old check sat after the ghost sweep
                    // and only broke the inner loop, so
                    // armor/offhand ghosts were still
                    // cleared once the limit was met.
                    break;
                }
                let stack = match cell {
                    Some(s) => s,
                    None => continue,
                };
                if let Some(item) = item {
                    if stack.name != item {
                        continue;
                    }
                }
                if stack.count <= 0 {
                    // Grandfathered empty stack: clear the
                    // cell + side-tables, count nothing
                    // (a negative take used to make the
                    // removed total go backwards).
                    cleared_ids.push(stack.stack_id);
                    *cell = None;
                    continue;
                }
                let take = if max_count < 0 {
                    stack.count
                } else {
                    stack.count.min(max_count - removed)
                };
                // Saturating: clear-all over grandfathered
                // near-i32::MAX stacks overflowed the total.
                removed = removed.saturating_add(take);
                stack.count -= take;
                if stack.count <= 0 {
                    // Fully cleared = destroyed: side-tables
                    // die too (a partial clear keeps them on
                    // the remainder, same stack_id).
                    cleared_ids.push(stack.stack_id);
                    *cell = None;
                } else if stack.stack_id == 0 {
                    // Partial-clear remainder of a template
                    // is a live stack: it must not stay on
                    // the id-0 sentinel (key-0 entries are
                    // no stack's, so nothing is lost).
                    stack.stack_id = new_stack_id();
                }
            }
        }
        for sid in cleared_ids {
            self.purge_side_data_id(sid);
        }
        removed
    }

    pub fn count_item(&self, name: &str) -> i32 {
        // Velors PlayerInventory::count_item, plain-data form in
        // velors-world player_inventory (ghost clamp + saturating
        // total live there, not in a local copy).
        velors_world::player_inventory::plain_count_item(
            self.inventory
                .iter()
                .chain(self.armor.iter())
                .chain(self.offhand.iter())
                .filter_map(|s| s.as_ref())
                .map(|s| (s.name == name, s.count)),
        )
    }

    /// Python `_slot_index` for /item: Java slot name -> SlotRef.
    pub fn slot_index(&self, slot_name: &str) -> Option<SlotRef> {
        let slot = slot_name.to_lowercase();
        if slot == "weapon.mainhand" || slot == "weapon" {
            return Some(SlotRef::Inventory(self.selected_slot % 9));
        }
        if slot == "weapon.offhand" {
            return Some(SlotRef::Offhand);
        }
        if let Some(rest) = slot.strip_prefix("container.") {
            let i: usize = rest.parse().ok()?;
            return if i < 36 { Some(SlotRef::Inventory(i)) } else { None };
        }
        if let Some(rest) = slot.strip_prefix("hotbar.") {
            let i: usize = rest.parse().ok()?;
            return if i < 9 { Some(SlotRef::Inventory(i)) } else { None };
        }
        if let Some(rest) = slot.strip_prefix("inventory.") {
            // Checked: `inventory.<usize::MAX>` from a command
            // overflowed the +9 (debug panic / release wrap
            // into a real slot) instead of rejecting.
            let i: usize = rest.parse::<usize>().ok()?.checked_add(9)?;
            return if (9..36).contains(&i) {
                Some(SlotRef::Inventory(i))
            } else {
                None
            };
        }
        // armor.<name>: <name> is a Velors equipment slot
        // name (head/chest/legs/feet; Bedrock also accepts
        // body). Name->ordinal and ordinal->Bedrock armor
        // index are both `velors_items::equipment`'s single
        // owner projections; no local slot table here.
        let armor_name = match slot.as_str() {
            "armor.body" => "chest",
            other => match other.strip_prefix("armor.") {
                Some(name) => name,
                None => return None,
            },
        };
        let ordinal =
            velors_items::equipment::slot_ordinal(armor_name)?;
        velors_items::equipment::bedrock_equip_index(ordinal)
            .filter(|&i| i < 4)
            .map(SlotRef::Armor)
    }

    /// Stamp one detached stack through this inventory's
    /// provenance ledger; see `apply_nbt_stamp`. For
    /// stacks inside the cells, the server stamp takes
    /// the ledger out with `mem::take` instead (it
    /// cannot borrow a cell and the ledger at once).
    pub fn stamp_stack_nbt(
        &mut self,
        stack: &mut ItemStack,
        stamped: Option<Vec<u8>>,
    ) -> bool {
        apply_nbt_stamp(&mut self.nbt_provenance, stack, stamped)
    }

    /// Reconcile stamped-NBT provenance against the
    /// enchantment/damage side-tables, clearing stamps
    /// that provably went stale. Runs at the head of
    /// `sync_packets`, whose only production caller is
    /// the server's `sync_inventory` immediately after
    /// `stamp_inventory_nbt` -- so bytes observed here
    /// on a stack carrying enchant/damage side data
    /// are the stamp that call just wrote, and are
    /// recorded as `NbtProvenance::SideData`. When the
    /// side data later vanishes:
    ///
    /// - bytes unchanged since the stamp: the stamp
    ///   wrote nothing this time (empty side data), so
    ///   the recorded bytes are stale glint/tooltip --
    ///   clear them;
    /// - bytes changed: something re-stamped (a custom
    ///   name / banner pattern this module cannot see)
    ///   or replaced the NBT externally -- demote the
    ///   record to `External`, never auto-clear it;
    /// - no record: catalog/external NBT, untouched.
    ///
    /// Known limit, by design: a name/pattern-only
    /// stamp is never observed with side data here, so
    /// clearing the last name/pattern still leaves its
    /// bytes until the server stamp adopts
    /// `apply_nbt_stamp` (which records those too).
    /// Enchant/damage removal -- the reported stale-
    /// glint case -- is fully closed by this pass.
    fn reconcile_stamped_nbt(&mut self) {
        // Fast path: with no damage, no enchantments and
        // no provenance record, every stack below would
        // note `has_side == false` with no ledger entry
        // and fall through to the no-op arm -- yet the
        // scan still paid two hash lookups and an NBT
        // clone per live stack on every sync (the common
        // unenchanted/undamaged inventory). Provenance
        // must be part of the test: a stale stamp whose
        // side data was just removed has empty damage/
        // enchantment tables but a live ledger entry,
        // and clearing it is this pass's whole job.
        if self.damage.is_empty()
            && self.enchantments.is_empty()
            && self.nbt_provenance.is_empty()
        {
            return;
        }
        // Snapshot first: decisions read the side-tables
        // and ledger while the clear pass mutates cells.
        let mut seen: Vec<(i64, bool, Option<Vec<u8>>)> =
            Vec::new();
        let mut note = |stack: &ItemStack,
                        damage: &HashMap<i64, i64>,
                        enchantments: &HashMap<
                            i64,
                            gameplay::EnchantList,
                        >,
                        provenance: &HashMap<
                            i64,
                            NbtProvenance,
                        >| {
            if stack.count <= 0 || stack.stack_id == 0 {
                return;
            }
            // Mirrors the server stamp's emptiness test
            // for the two tables owned here: damage
            // only stamps when positive, enchants only
            // when at least one id is Bedrock-known
            // (an all-unknown list stamps nothing, so
            // catalog NBT under it must not be recorded
            // as stamped).
            let has_side = damage
                .get(&stack.stack_id)
                .copied()
                .unwrap_or(0)
                > 0
                || enchantments
                    .get(&stack.stack_id)
                    .map(|e| {
                        e.iter().any(|(name, _)| {
                            gameplay::enchant_id(name).is_some()
                        })
                    })
                    .unwrap_or(false);
            // No side data and no ledger entry: the
            // decision loop's only arm for this stack is
            // the no-op fallthrough, so snapshotting it
            // (an NBT clone per plain stack, every sync)
            // buys nothing. A ledger entry alone still
            // snapshots: its stale-stamp clear / demote
            // decision needs the current bytes.
            if !has_side
                && !provenance.contains_key(&stack.stack_id)
            {
                return;
            }
            seen.push((
                stack.stack_id,
                has_side,
                stack.nbt.clone(),
            ));
        };
        for stack in self.inventory.iter().flatten() {
            note(stack, &self.damage, &self.enchantments,
                 &self.nbt_provenance);
        }
        for stack in self.armor.iter().flatten() {
            note(stack, &self.damage, &self.enchantments,
                 &self.nbt_provenance);
        }
        for stack in self.offhand.iter().flatten() {
            note(stack, &self.damage, &self.enchantments,
                 &self.nbt_provenance);
        }
        for stack in self.crafting.iter().flatten() {
            note(stack, &self.damage, &self.enchantments,
                 &self.nbt_provenance);
        }
        if let Some(stack) = &self.cursor {
            note(stack, &self.damage, &self.enchantments,
                 &self.nbt_provenance);
        }
        let mut clear: Vec<i64> = Vec::new();
        for (stack_id, has_side, nbt) in seen {
            if has_side {
                match nbt {
                    Some(bytes) => {
                        self.nbt_provenance.insert(
                            stack_id,
                            NbtProvenance::SideData(bytes),
                        );
                    }
                    // Side data present but no NBT: the
                    // stamp was cleared externally; any
                    // record no longer describes the stack.
                    None => {
                        self.nbt_provenance.remove(&stack_id);
                    }
                }
                continue;
            }
            match self.nbt_provenance.get(&stack_id).cloned() {
                Some(NbtProvenance::SideData(bytes)) => {
                    match nbt {
                        Some(cur) if cur == bytes => {
                            self.nbt_provenance
                                .remove(&stack_id);
                            clear.push(stack_id);
                        }
                        Some(cur) => {
                            self.nbt_provenance.insert(
                                stack_id,
                                NbtProvenance::External(cur),
                            );
                        }
                        None => {
                            self.nbt_provenance
                                .remove(&stack_id);
                        }
                    }
                }
                Some(NbtProvenance::External(_))
                    if nbt.is_none() =>
                {
                    self.nbt_provenance.remove(&stack_id);
                }
                _ => {}
            }
        }
        if clear.is_empty() {
            return;
        }
        let mut wipe = |stack: &mut ItemStack| {
            if clear.contains(&stack.stack_id) {
                // Unstamp side entries only (item_data
                // owns the stamp's keys): a Trim/catalog
                // entry the stamp merged over survives
                // the stale-stamp clear.
                stack.nbt = velors_items::item_data::
                    bedrock_stack_nbt_without_side_entries(
                        stack.nbt.as_deref());
            }
        };
        for stack in self.inventory.iter_mut().flatten() {
            wipe(stack);
        }
        for stack in self.armor.iter_mut().flatten() {
            wipe(stack);
        }
        for stack in self.offhand.iter_mut().flatten() {
            wipe(stack);
        }
        for stack in self.crafting.iter_mut().flatten() {
            wipe(stack);
        }
        if let Some(stack) = &mut self.cursor {
            wipe(stack);
        }
    }

    /// Normalize live outer-cell stack ids before a sync
    /// renders them (the outer-cell edition of
    /// `normalize_bundle_contents`): grandfathered /
    /// plugin-written cells can carry the id-0 template
    /// sentinel or one real `stack_id` on several live
    /// stacks, so the contents packets sent the client
    /// the same identity twice and every side-table
    /// (damage / enchantments / stamped-NBT provenance)
    /// resolved as shared -- `reconcile_stamped_nbt`
    /// even wiped by shared id, clearing one copy's
    /// stamp because the other copy's went stale.
    /// First live carrier of a real id keeps it (ids
    /// stay stable across syncs, 072-wave2-D); each
    /// later duplicate takes a fresh id with the
    /// side-tables copied, never stripped or shared.
    /// Id-0 live stacks take a fresh id and adopt
    /// nothing (key-0 entries belong to no stack).
    /// Ghosts (count<=0) hold nothing: a synced ghost
    /// keeps the old id-0 -> fresh behaviour, but a
    /// ghost's real id is never de-aliased (its tables
    /// must stay purgeable by that id) and never
    /// blocks a live carrier from keeping the id.
    /// The staged created item is not rendered, but it
    /// is a live stack: a duplicate id there is
    /// de-aliased too (a ghost stage is left for
    /// `discard_created_item`'s purge).
    fn normalize_live_cell_ids(&mut self) {
        fn visit(
            cell: &mut Option<ItemStack>,
            seen: &mut Vec<i64>,
            copies: &mut Vec<(i64, i64)>,
            ghost_id0_fresh: bool,
        ) {
            let Some(stack) = cell else { return };
            if stack.count <= 0 {
                if ghost_id0_fresh && stack.stack_id == 0 {
                    stack.stack_id = new_stack_id();
                }
                return;
            }
            if stack.stack_id == 0 {
                stack.stack_id = new_stack_id();
                seen.push(stack.stack_id);
            } else if seen.contains(&stack.stack_id) {
                let old = stack.stack_id;
                stack.stack_id = new_stack_id();
                seen.push(stack.stack_id);
                copies.push((old, stack.stack_id));
            } else {
                seen.push(stack.stack_id);
            }
        }
        let mut seen: Vec<i64> = Vec::new();
        let mut copies: Vec<(i64, i64)> = Vec::new();
        for cell in self.inventory.iter_mut()
            .chain(self.armor.iter_mut())
            .chain(self.offhand.iter_mut())
            .chain(self.crafting.iter_mut())
        {
            visit(cell, &mut seen, &mut copies, true);
        }
        visit(&mut self.cursor, &mut seen, &mut copies, true);
        visit(&mut self.created_item, &mut seen, &mut copies,
              false);
        for (from, to) in copies {
            self.copy_side_data(from, to);
        }
    }

    /// Python `sync_inventory` packet sequence (clear-first then real
    /// contents, fresh stack ids everywhere). Mutates stack ids.
    pub fn sync_packets(&mut self, runtime_id: i64) -> Vec<Vec<u8>> {
        // De-alias live cell ids first (id-0 templates and
        // duplicate real ids; unique real ids stay stable
        // across syncs, 072-wave2-D -- re-iding every stack
        // here orphaned the side tables), so the reconcile
        // below judges each copy's stamped NBT on its own
        // id instead of wiping by a shared one.
        self.normalize_live_cell_ids();
        // Clear provably-stale stamped NBT before the
        // contents packets render it (see
        // `reconcile_stamped_nbt`).
        self.reconcile_stamped_nbt();
        let mut packets = Vec::new();
        // One hook snapshot per sync, and only when a live
        // registry-unknown stack needs it; the ordinary
        // all-known sync takes no lock, calls no hook and
        // clones no stack (the packets builders borrow the
        // live cells and apply their own hook/empty form).
        // Live cells keep their own names/ids either way.
        // Each container's remap flag is computed ONCE and
        // reused for both the hook decision and the packet
        // loop below: `needs_wire_remap` is a registry hash
        // lookup per live stack, and the old shape paid it
        // twice for every inventory/armor/offhand cell on
        // every sync (the all-known common case scans all
        // 41 cells both times). Same predicates, same
        // short-circuit `any`, no side effects to reorder.
        let remap_flags = [
            self.inventory.iter()
                .any(|s| needs_wire_remap(s.as_ref())),
            self.armor.iter()
                .any(|s| needs_wire_remap(s.as_ref())),
            self.offhand.iter()
                .any(|s| needs_wire_remap(s.as_ref())),
        ];
        let hook = (remap_flags.iter().any(|f| *f)
            || self.crafting.iter()
                .any(|s| needs_wire_remap(s.as_ref()))
            || needs_wire_remap(self.cursor.as_ref())
            || needs_wire_remap(self.held_item()))
        .then(wire_remap_hook)
        .flatten();
        // 072-crafting hook 4: real FullContainerName ids
        // (combined 12 / armor 6 / offhand 34, was anvil_input 0).
        for ((window_id, stacks, container_id), needs_remap) in [
            (0u64, &self.inventory, packets::CONTAINER_COMBINED),
            (120, &self.armor, packets::CONTAINER_ARMOR),
            (119, &self.offhand, packets::CONTAINER_OFFHAND),
        ]
        .into_iter()
        .zip(remap_flags)
        {
            if needs_remap {
                let wire = wire_remapped_all(
                    stacks, hook.as_ref());
                packets.push(packets::inventory_content_packet(
                    window_id, &wire, container_id));
            } else {
                packets.push(packets::inventory_content_packet(
                    window_id, stacks, container_id));
            }
        }
        let cursor_wire = wire_remapped_cow(
            self.cursor.as_ref(), hook.as_ref());
        packets.push(packets::inventory_slot_packet(
            WINDOW_ID_UI,
            0,
            cursor_wire.as_deref(),
            packets::CONTAINER_CURSOR,
        ));
        for i in 0..self.crafting.len().min(4) {
            let wire = wire_remapped_cow(
                self.crafting[i].as_ref(), hook.as_ref());
            packets.push(packets::inventory_slot_packet(
                WINDOW_ID_UI,
                28 + i as u64,
                wire.as_deref(),
                packets::CONTAINER_CRAFTING_INPUT,
            ));
        }
        let slot = (self.selected_slot % 9) as u8;
        let held_wire = wire_remapped_cow(
            self.held_item(), hook.as_ref());
        packets.push(packets::mob_equipment_raw(
            runtime_id,
            held_wire.as_deref(),
            slot,
            slot,
            0,
        ));
        // Same %9 the MobEquipment slot above uses: a raw
        // selected_slot > 8 (bad restore / plugin write) sent
        // an out-of-range hotbar selection to the client.
        packets.push(packets::player_hotbar_raw(slot as u64));
        packets
    }

    // -- ItemStackRequest application (Python _apply_stack_actions) -------

    fn remove_from_slot(&mut self, info: SlotInfo, count: i32) {
        let slot = match resolve_slot(info.container_id, info.slot) {
            Some(s) => s,
            None => return,
        };
        // A ghost cell is cleared outright instead of
        // arithmetic on a negative count (`-3 -= min(1, -3)`
        // only landed on 0 by accident) -- even for a
        // non-positive removal: Destroy with count 0 used to
        // purge the ghost's side-tables yet leave the ghost
        // cell itself in place, rendered at the next sync.
        // The purge is alias-aware, so a live stack sharing
        // the ghost's id keeps its tables.
        match self.get_ref(slot) {
            Some(s) if s.count <= 0 => {
                let ghost = s.clone();
                self.set_ref(slot, None);
                self.purge_side_data(&ghost);
                return;
            }
            Some(_) => {}
            None => return,
        }
        // A non-positive removal of a live stack must never
        // *add* pieces (`count -= negative`) and is a no-op.
        if count <= 0 {
            return;
        }
        let stack = match self.get_ref_mut(slot) {
            Some(s) => s,
            None => return,
        };
        stack.count -= count.min(stack.count);
        if stack.count <= 0 {
            self.set_ref(slot, None);
        } else {
            // BH-lane16: partial removal must keep enchants/damage.
            self.reid_preserving(slot);
        }
    }

    fn select_if_hotbar(&mut self, dst: SlotInfo, enabled: bool) {
        // A creative pick landing in a hotbar slot becomes the held item
        // (touch tap-to-hotbar); ordinary moves keep selection.
        if enabled
            && matches!(
                dst.container_id,
                CONTAINER_HOTBAR | CONTAINER_COMBINED | CONTAINER_INVENTORY
            )
            && dst.slot <= 8
            && self.selected_slot != dst.slot as usize
        {
            self.selected_slot = dst.slot as usize;
            self.held_dirty = true;
        }
    }

    /// Apply one ItemStackRequest; returns the response entry plus
    /// notes/drops for the server to log/spawn. Individual impossible
    /// actions are noted and skipped instead of failing the request
    /// (per-action tolerance, exactly like Python).
    pub fn apply_stack_request(&mut self, request: &StackRequest) -> StackRequestOutcome {
        let (touched, notes, drops) = self.apply_stack_actions(&request.actions);
        // Response: confirm every touched container/slot with its final
        // count and stack id; created-output/recipe-grid never reported.
        let mut containers: Vec<StackResponseContainer> = Vec::new();
        for (container_id, slot) in &touched {
            if is_created_container(*container_id) {
                continue;
            }
            if resolve_slot(*container_id, *slot).is_none() {
                continue;
            }
            let entry = match containers
                .iter_mut()
                .find(|c| c.container_id == *container_id)
            {
                Some(e) => e,
                None => {
                    containers.push(StackResponseContainer {
                        container_id: *container_id,
                        slots: Vec::new(),
                    });
                    containers.last_mut().unwrap()
                }
            };
            if entry.slots.iter().any(|s| s.slot == *slot) {
                continue;
            }
            let stack = self.get_slot(*container_id, *slot);
            entry.slots.push(StackResponseSlot {
                slot: *slot,
                // Clamp, never wrap: a grandfathered
                // over-limit stack (count > 255) cast to u8
                // reported a small count to the client.
                count: stack
                    .map(|s| s.count.clamp(0, 255) as u8)
                    .unwrap_or(0),
                stack_id: stack.map(|s| s.stack_id).unwrap_or(0),
                custom_name: String::new(),
                filtered_custom_name: String::new(),
                damage: stack
                    .map(|s| self.damage_of(s).max(0))
                    .unwrap_or(0),
            });
        }
        StackRequestOutcome {
            response: StackResponseEntry {
                request_id: request.request_id,
                result: 0,
                containers,
            },
            touched,
            notes,
            drops,
            held_dirty: self.held_dirty,
        }
    }

    /// Python `_apply_stack_actions`. Returns (touched, notes, drops)
    /// where drops are (stack, randomly) for the server to spawn.
    pub fn apply_stack_actions(
        &mut self,
        actions: &[StackAction],
    ) -> (Vec<(u8, u8)>, Vec<String>, Vec<(ItemStack, bool)>) {
        let mut touched: Vec<(u8, u8)> = Vec::new();
        let mut notes: Vec<String> = Vec::new();
        let mut drops: Vec<(ItemStack, bool)> = Vec::new();
        let mut created_taken = false;
        // One staged creative item funds at most its own count
        // across the whole request (a drag may split it over
        // slots, parity with the legacy marker one-max-stack
        // cap). Without this, N Move actions from created_output
        // in one request each took a full stack. A fresh
        // CreativeCreate re-stages and resets the budget.
        let mut created_budget: Option<i32> = None;
        // Spectator / unknown gamemode: no inventory mutation
        // at this layer either (legacy already rejects). The
        // standalone packet path gates in server.rs, but the
        // PlayerAuthInput-embedded request reaches here ungated.
        // Touched slots are still reported so the response
        // re-asserts authoritative counts to the client.
        if !matches!(self.gamemode, 0 | 1 | 2) {
            let mut touched: Vec<(u8, u8)> = Vec::new();
            for action in actions {
                let infos: &[SlotInfo] = match action {
                    StackAction::Move { src, dst, .. }
                    | StackAction::Swap { src, dst } => {
                        // leak-free two-slot touch below
                        for info in [src, dst] {
                            let key = (info.container_id, info.slot);
                            if !touched.contains(&key) {
                                touched.push(key);
                            }
                        }
                        &[]
                    }
                    StackAction::Drop { src, .. }
                    | StackAction::Destroy { src, .. } => {
                        std::slice::from_ref(src)
                    }
                    _ => &[],
                };
                for info in infos {
                    let key = (info.container_id, info.slot);
                    if !touched.contains(&key) {
                        touched.push(key);
                    }
                }
            }
            return (touched, vec![format!(
                "stack request while gamemode={} rejected",
                self.gamemode)], Vec::new());
        }
        let touch = |touched: &mut Vec<(u8, u8)>, info: SlotInfo| {
            let key = (info.container_id, info.slot);
            if !touched.contains(&key) {
                touched.push(key);
            }
        };
        // mark_held needs &mut self; inline via a small closure-free check
        macro_rules! mark_held {
            ($info:expr) => {
                if matches!(
                    $info.container_id,
                    CONTAINER_COMBINED | CONTAINER_HOTBAR | CONTAINER_INVENTORY
                ) && $info.slot as usize == self.selected_slot % 9
                {
                    self.held_dirty = true;
                }
            };
        }

        // Stack-id validation (audit R4): Move/Swap/Drop/Destroy
        // used to act on whatever stack currently occupied the
        // named slot, ignoring the client's stack_id -- a stale
        // or replayed request moved/destroyed a stack the client
        // never saw. A nonzero claimed id must now name the
        // occupant (raw or wire form: the client echoes
        // `wire_stack_id`). Tolerances, so legit shapes keep
        // working: claimed 0 (internal/test callers, MineBlock
        // precedent), created-output/recipe-grid (the staged id
        // is never reported to the client), and ids known from
        // earlier in THIS request whose recorded identity
        // (name+meta) matches the occupant -- a drag/chain
        // re-ids slots mid-request (partial remove, merge) and
        // later actions still claim the id they started with.
        // An empty slot accepts only a this-request-known id
        // (or the cursor->created alias below). Mismatch skips
        // the action; touched echo re-asserts authoritative
        // counts/ids so the client resyncs.
        fn record_ids(
            inv: &Inventory,
            known: &mut HashMap<i64, (String, u32)>,
        ) {
            let mut push = |s: &Option<ItemStack>,
                            known: &mut HashMap<i64, (String, u32)>| {
                if let Some(s) = s {
                    if s.stack_id != 0 {
                        // record_ids runs before EVERY action
                        // in the request, but a stack already
                        // recorded under both its raw and
                        // wire id cannot change the map
                        // (both or_insert below would be
                        // no-ops), so skip its name clone
                        // and entry hashing. Only a stack
                        // first seen mid-request (fresh id
                        // from a re-id / merge / create)
                        // pays the clone. First-recorded
                        // identity still wins: a known id
                        // is never overwritten.
                        let wire =
                            packets::wire_stack_id(s.stack_id);
                        if known.contains_key(&s.stack_id)
                            && (wire == s.stack_id
                                || known.contains_key(&wire))
                        {
                            return;
                        }
                        let id = (s.name.clone(), s.meta);
                        known.entry(s.stack_id)
                            .or_insert_with(|| id.clone());
                        known.entry(wire).or_insert(id);
                    }
                }
            };
            for s in inv.inventory.iter()
                .chain(inv.armor.iter())
                .chain(inv.offhand.iter())
                .chain(inv.crafting.iter())
            {
                push(s, known);
            }
            push(&inv.cursor, known);
            push(&inv.created_item, known);
        }
        fn stack_id_ok(
            inv: &Inventory,
            known: &HashMap<i64, (String, u32)>,
            info: SlotInfo,
        ) -> bool {
            if info.stack_id == 0
                || is_created_container(info.container_id)
            {
                return true;
            }
            let Some(slot) = resolve_slot(info.container_id, info.slot)
            else {
                return true; // existing unresolvable-skip paths
            };
            match inv.get_ref(slot) {
                Some(s) => {
                    info.stack_id == s.stack_id
                        || info.stack_id
                            == packets::wire_stack_id(s.stack_id)
                        || known.get(&info.stack_id).is_some_and(
                            |(name, meta)| {
                                *name == s.name && *meta == s.meta
                            },
                        )
                }
                None => {
                    known.contains_key(&info.stack_id)
                        || (info.container_id == CONTAINER_CURSOR
                            && inv.created_item.is_some())
                }
            }
        }
        let mut known_ids: HashMap<i64, (String, u32)> =
            HashMap::new();

        for action in actions {
            record_ids(self, &mut known_ids);
            let claimed: &[SlotInfo] = match action {
                StackAction::Move { src, dst, .. }
                | StackAction::Swap { src, dst } => {
                    // two-slot check inline below via array
                    if !(stack_id_ok(self, &known_ids, *src)
                        && stack_id_ok(self, &known_ids, *dst))
                    {
                        touch(&mut touched, *src);
                        touch(&mut touched, *dst);
                        mark_held!(*src);
                        mark_held!(*dst);
                        notes.push(format!(
                            "stack request {} rejected \
                             (stack_id mismatch)",
                            describe_stack_action(action)));
                        continue;
                    }
                    &[]
                }
                StackAction::Drop { src, .. }
                | StackAction::Destroy { src, .. } => {
                    std::slice::from_ref(src)
                }
                _ => &[],
            };
            if claimed.iter()
                .any(|info| !stack_id_ok(self, &known_ids, *info))
            {
                for info in claimed {
                    touch(&mut touched, *info);
                    mark_held!(*info);
                }
                notes.push(format!(
                    "stack request {} rejected \
                     (stack_id mismatch)",
                    describe_stack_action(action)));
                continue;
            }
            match action {
                StackAction::Noop { .. } => {}
                StackAction::MineBlock {
                    hotbar_slot,
                    durability,
                    ..
                } => {
                    if (0..=8).contains(hotbar_slot) {
                        let idx = *hotbar_slot as usize;
                        if let Some(stack) = self.inventory.get(idx)
                            .and_then(|c| c.as_ref())
                            .filter(|s| s.count > 0) {
                            let limit = i64::from(items::item_max_durability(&stack.name));
                            // Client-reported remaining durability
                            // may only ever *increase* damage:
                            // reporting a higher durability than
                            // the server has was a free repair.
                            // A nonzero action stack_id must name
                            // the stack actually in the slot.
                            let action_sid = match action {
                                StackAction::MineBlock { stack_id, .. } =>
                                    *stack_id,
                                _ => 0,
                            };
                            // Creative tools never wear
                            // (damage_ref gates the same way;
                            // this path bypassed it), and
                            // neither does an unbreakable
                            // stack: damage_ref refuses it,
                            // but this client-reported path
                            // recorded wear on it and broke
                            // it outright at durability 0.
                            // The claimed id may be the wire
                            // form, like Move/Swap/Drop/Destroy.
                            if self.gamemode != 1 && limit != 0
                                && !velors_items::properties::
                                    unbreakable_from_stack_nbt(
                                        stack.nbt.as_deref())
                                && *durability >= 0
                                && *durability <= limit
                                && (action_sid == 0
                                    || action_sid == stack.stack_id
                                    || action_sid
                                        == packets::wire_stack_id(
                                            stack.stack_id))
                            {
                                let sid = stack.stack_id;
                                let name = stack.name.clone();
                                // Guarded read/write for the
                                // id-0 template sentinel:
                                // key-0 damage is no stack's,
                                // and recording wear under 0
                                // armed every template stack.
                                // A worn template gets a real
                                // id first (as sync_packets
                                // would assign it).
                                let cur = if sid == 0 {
                                    0
                                } else {
                                    self.damage.get(&sid)
                                        .copied().unwrap_or(0)
                                        .max(0)
                                };
                                let reported = limit - durability;
                                // Elytra caps at limit-1, never
                                // breaks (damage_ref rule).
                                let elytra =
                                    short_name(&name) == "elytra";
                                let effective = if elytra {
                                    reported.min(limit - 1)
                                } else {
                                    reported
                                };
                                if reported > cur {
                                    if !elytra
                                        && reported >= limit
                                    {
                                        // Wear reaching the
                                        // limit breaks the tool:
                                        // it used to linger as a
                                        // zombie stack with
                                        // damage == limit. The
                                        // purge is alias-aware:
                                        // a duplicate copy (outer
                                        // cell or bundle inner)
                                        // keeps its pre-break
                                        // tables under the id.
                                        let gone = self.inventory[idx]
                                            .take().unwrap();
                                        self.purge_side_data(&gone);
                                        notes.push(format!(
                                            "mine-block broke {}",
                                            name));
                                    } else if effective > cur {
                                        // Duplicate-id wear must
                                        // not share: writing the
                                        // new damage under a sid
                                        // another live copy
                                        // carries (introduced
                                        // after the last sync's
                                        // outer-cell de-alias, or
                                        // a bundle inner sync
                                        // never reaches) wore
                                        // that copy too --
                                        // damage_ref already
                                        // de-aliased, this path
                                        // did not. The worn stack
                                        // takes a fresh id with
                                        // the side-tables COPIED
                                        // (enchantments /
                                        // provenance follow it;
                                        // the alias keeps the
                                        // pre-wear damage under
                                        // the old id). A unique
                                        // sid stays stable, so
                                        // the client's claimed id
                                        // remains valid. At the
                                        // elytra cap effective ==
                                        // cur, so no id churn.
                                        let sid = if sid == 0 {
                                            let fresh =
                                                new_stack_id();
                                            if let Some(s) = self
                                                .inventory[idx]
                                                .as_mut()
                                            {
                                                s.stack_id = fresh;
                                            }
                                            fresh
                                        } else if self
                                            .live_alias_excluding(
                                                sid,
                                                Some(SlotRef::
                                                    Inventory(idx)))
                                        {
                                            let fresh =
                                                new_stack_id();
                                            if let Some(s) = self
                                                .inventory[idx]
                                                .as_mut()
                                            {
                                                s.stack_id = fresh;
                                            }
                                            self.copy_side_data(
                                                sid, fresh);
                                            fresh
                                        } else {
                                            sid
                                        };
                                        self.damage.insert(
                                            sid, effective);
                                    }
                                }
                            }
                        }
                        touch(&mut touched, SlotInfo {
                            container_id: CONTAINER_HOTBAR,
                            slot: idx as u8,
                            stack_id: 0,
                            dynamic_id: None,
                        });
                    }
                }
                StackAction::CreativeCreate { entry_id, .. } => {
                    // BH-lane16: vanilla/PocketMine creative-create is
                    // creative-only. Honouring it in survival let any
                    // client mint arbitrary catalog items. inv.gamemode
                    // is synced at join and on set_gamemode.
                    if self.gamemode != 1 {
                        notes.push(format!(
                            "creative-create while gamemode={} rejected",
                            self.gamemode
                        ));
                        continue;
                    }
                    let entry_id = *entry_id;
                    // Checked catalog resolution, not
                    // packets::creative_item: that casts
                    // `entry_id - 1` to usize, so on 32-bit
                    // targets a huge wire id wrapped onto a
                    // real entry and staged the wrong item.
                    // Substitute entries past the catalog
                    // (real-named originals) stage from the
                    // creative template list, marker intact.
                    let substitute_template =
                        if creative_catalog_entry(entry_id).is_none()
                        {
                            crate::packets::creative_item(entry_id)
                                .cloned()
                        } else {
                            None
                        };
                    // Resolve against the list actually sent in
                    // CreativeContent: catalog entries first,
                    // then the appended substitute entries
                    // (entry ids past the catalog), which used
                    // to render in the menu but fail every pick
                    // as "out of range".
                    let template = creative_catalog_entry(entry_id)
                        .map(|entry| entry.stack())
                        .or_else(|| {
                            // Length-checked first so a huge
                            // wire id cannot wrap onto a real
                            // entry on 32-bit targets.
                            (entry_id
                                <= packets::creative_items().len()
                                    as u64)
                                .then(|| {
                                    packets::creative_item(entry_id)
                                        .cloned()
                                })
                                .flatten()
                        });
                    match template {
                        Some(template) => {
                            // Repetitions ignored: staged item is one
                            // full stack. BH-lane16: clone the exact
                            // catalog form (meta + block pose + NBT:
                            // enchanted books/banners/fireworks/walls
                            // previously staged as plain stacks).
                            let mut staged = template;
                            // Substitute templates carry count 1
                            // (menu form); stage a full stack
                            // like catalog entries.
                            staged.count = staged.count.max(
                                max_stack_size(&staged.name));
                            staged.stack_id = new_stack_id();
                            // Re-staging destroys the old stage
                            // (or its post-take remainder).
                            self.discard_created_item();
                            self.created_item = Some(staged);
                            created_budget = None;
                            created_taken = false;
                        }
                        None => match substitute_template {
                            Some(template) => {
                                let mut staged = template;
                                staged.stack_id = new_stack_id();
                                self.discard_created_item();
                                self.created_item = Some(staged);
                                created_budget = None;
                                created_taken = false;
                            }
                            None => notes.push(format!(
                                "creative entry {} out of range",
                                entry_id
                            )),
                        },
                    }
                }
                StackAction::Move { count, src, dst, .. } => {
                    let count = *count as i32;
                    let (mut src, dst) = (*src, *dst);
                    touch(&mut touched, src);
                    touch(&mut touched, dst);
                    mark_held!(dst);
                    mark_held!(src);
                    if resolve_slot(dst.container_id, dst.slot)
                        == Some(SlotRef::Created)
                    {
                        // Dragged back onto the creative grid:
                        // destroy src -- creative only. In other
                        // modes this was an ungated trash path
                        // that also bypassed curse-of-binding
                        // (remove_from_slot has no binding check).
                        if self.gamemode != 1 {
                            notes.push(
                                "move onto creative grid while \
                                 not creative rejected".into());
                            continue;
                        }
                        // Whole-stack trash destroys the
                        // side-tables too; a partial trash
                        // leaves them on the remainder.
                        let trashed = self
                            .get_slot(src.container_id, src.slot)
                            .filter(|st| count >= st.count)
                            .cloned();
                        self.remove_from_slot(src, count);
                        if let Some(st) = trashed {
                            self.purge_side_data(&st);
                        }
                        self.discard_created_item();
                        created_budget = Some(0);
                        continue;
                    }
                    if resolve_slot(dst.container_id, dst.slot).is_none() {
                        notes.push(format!(
                            "move to unresolvable {} skipped",
                            container_label(dst.container_id, dst.slot, None)
                        ));
                        continue;
                    }
                    let mut src_stack = self.get_slot(src.container_id, src.slot).cloned();
                    if src_stack.is_none()
                        && src.container_id == CONTAINER_CURSOR
                        && self.created_item.is_some()
                    {
                        // place straight from cursor right after a
                        // creative-create in the same request
                        src = SlotInfo {
                            container_id: CONTAINER_CREATED_OUTPUT,
                            slot: CREATED_OUTPUT_SLOT,
                            stack_id: src.stack_id,
                            dynamic_id: None,
                        };
                        src_stack = self.created_item.clone();
                        touch(&mut touched, src);
                    }
                    if src_stack.is_none()
                        && src.container_id == CONTAINER_CREATED_OUTPUT
                        && src.slot == CREATED_OUTPUT_SLOT
                        && self.cursor.is_some()
                    {
                        // created already taken to cursor in an earlier
                        // request, client still references created-output
                        src = SlotInfo {
                            container_id: CONTAINER_CURSOR,
                            slot: 0,
                            stack_id: src.stack_id,
                            dynamic_id: None,
                        };
                        src_stack = self.cursor.clone();
                        touch(&mut touched, src);
                    }
                    let src_stack = match src_stack {
                        // A grandfathered count<=0 stack is
                        // empty: it must not license a
                        // place-swap (count >= its count was
                        // trivially true) or a bundle insert.
                        Some(s) if count > 0 && s.count > 0 => s,
                        _ => {
                            notes.push(format!(
                                "move from empty {} x{} skipped",
                                container_label(src.container_id, src.slot, None),
                                count
                            ));
                            continue;
                        }
                    };
                    let from_created = resolve_slot(
                        src.container_id, src.slot)
                        == Some(SlotRef::Created);
                    // Creative take is creative-only at take time
                    // too, not just at CreativeCreate: staging a
                    // pick, switching to survival, then moving it
                    // out minted a free stack. Discard the stage.
                    if from_created && self.gamemode != 1 {
                        self.discard_created_item();
                        notes.push(
                            "creative take while not creative \
                             rejected".into());
                        continue;
                    }
                    // Cap this take by the staged item's
                    // remaining budget for the request (see
                    // created_budget); exhausted = no-op.
                    let count = if from_created {
                        let budget = *created_budget
                            .get_or_insert(src_stack.count);
                        if budget <= 0 {
                            notes.push(
                                "creative take past staged stack \
                                 skipped".into());
                            continue;
                        }
                        count.min(budget)
                    } else {
                        count
                    };
                    // BH-lane16: move onto itself is a no-op (was:
                    // count added then removed, re-id churn).
                    if !from_created
                        && resolve_slot(src.container_id, src.slot)
                            == resolve_slot(dst.container_id, dst.slot)
                    {
                        continue;
                    }
                    // BH-lane16: reject wrong armor/offhand dst before
                    // any mutation (source used to be destroyed).
                    if let Some(dst_ref) = resolve_slot(dst.container_id, dst.slot) {
                        if !self.slot_accepts(dst_ref, &src_stack) {
                            notes.push(format!(
                                "move of {} into {} rejected (slot type)",
                                src_stack.name,
                                container_label(dst.container_id, dst.slot, None)
                            ));
                            continue;
                        }
                    }
                    // Curse of Binding: worn armor cannot be
                    // moved out, nor swapped/replaced by a place
                    // onto it (creative exempt, see binding_locked).
                    let src_ref = resolve_slot(src.container_id, src.slot);
                    let dst_ref = resolve_slot(dst.container_id, dst.slot);
                    if [src_ref, dst_ref].iter().flatten()
                        .any(|r| self.binding_locked(*r))
                    {
                        notes.push(
                            "move involving curse-of-binding armor rejected"
                                .into());
                        continue;
                    }
                    // Bedrock item_lock: lock_in_slot never moves;
                    // lock_in_inventory moves only within the
                    // player's inventory (either end locked).
                    if src_ref.is_some_and(|r| self.item_lock_blocks(
                            r, !Self::slot_is_player_inventory(dst_ref)))
                        || dst_ref.is_some_and(|r| self.item_lock_blocks(
                            r, !Self::slot_is_player_inventory(src_ref)))
                    {
                        notes.push(
                            "move involving item-locked stack rejected"
                                .into());
                        continue;
                    }
                    // Ghost destination (count<=0) is empty:
                    // merging into it ate pieces, place-swap
                    // onto it rejected, bundle pickup offered
                    // it as an item. Clear it (side-tables
                    // die with it) and place into the cell.
                    if let Some(dr) = dst_ref {
                        if self.get_ref(dr)
                            .map_or(false, |s| s.count <= 0)
                        {
                            let ghost = self.get_ref(dr).unwrap().clone();
                            self.purge_side_data(&ghost);
                            self.set_ref(dr, None);
                        }
                    }
                    // Bundle UI (BH77): placing an item onto a
                    // bundle inserts it (Velors room/weight via
                    // items::BundleContents::try_insert), and
                    // placing a bundle onto an item picks that
                    // item up into the bundle. Enchanted/damaged
                    // stacks DO insert (vanilla: a sword fills
                    // the bundle): the inner stack keeps its
                    // stack_id, so the damage/enchantment
                    // side-tables stay keyed to it inside the
                    // bundle and resolve again on remove_one
                    // (same preservation the server bundle
                    // air-use path already relies on). Only
                    // whole, max-stack-1 side-data stacks take
                    // this path: a partial insert or a merge
                    // into a plain inner stack would alias /
                    // orphan the side-data. A filled bundle
                    // never inserts (try_insert rejects it).
                    // Inserting 0 (full bundle / filled bundle
                    // offered) falls through to swap/replace.
                    if let (Some(sr), Some(dr)) = (src_ref, dst_ref) {
                        if !matches!(dr, SlotRef::Armor(_)
                            | SlotRef::Offhand)
                            && !matches!(sr, SlotRef::Armor(_))
                        {
                            let dst_now = self.get_ref(dr).cloned();
                            if let Some(d) = &dst_now {
                                let src_side = self
                                    .has_enchant_damage_side_data(
                                        &src_stack);
                                if is_bundle_name(&d.name)
                                    && d.count == 1
                                    && !bundle_non_empty(&src_stack)
                                    && (!src_side
                                        || (!from_created
                                            && count >= src_stack.count
                                            && max_stack_size(
                                                &src_stack.name) == 1))
                                {
                                    let want = if from_created {
                                        count
                                    } else {
                                        count.min(src_stack.count)
                                    };
                                    let mut offered =
                                        split_clone_count(&src_stack, want);
                                    // Side-data: inner stack keeps
                                    // the id its side-tables key on.
                                    offered.stack_id = if src_side {
                                        src_stack.stack_id
                                    } else {
                                        new_stack_id()
                                    };
                                    let mut contents =
                                        items::BundleContents::take_from(d);
                                    let inserted =
                                        contents.try_insert(&offered);
                                    if inserted > 0
                                        && (!src_side
                                            || inserted == want)
                                    {
                                        // Merging kept the
                                        // existing inner
                                        // identity: an id-0
                                        // inner template or
                                        // duplicate live
                                        // inner ids must not
                                        // survive the rewrite.
                                        self.normalize_bundle_contents(
                                            &mut contents);
                                        if let Some(cell) =
                                            self.get_ref_mut(dr)
                                        {
                                            contents.store_into(cell);
                                        }
                                        self.reid_preserving(dr);
                                        if from_created {
                                            created_taken = true;
                                            if let Some(b) =
                                                &mut created_budget {
                                                *b -= inserted;
                                            }
                                        } else {
                                            self.remove_from_slot(
                                                src, inserted);
                                        }
                                        self.pending_bundle_sounds.push(
                                            velors_items::bundle::INSERT);
                                        notes.push(format!(
                                            "bundle insert {} x{} -> {} \
                                             (fullness {:.3}, shown {}, \
                                             bar {:?}, full {})",
                                            src_stack.name, inserted,
                                            container_label(
                                                dst.container_id,
                                                dst.slot, None),
                                            self.get_ref(dr)
                                                .map(bundle_weight_fraction)
                                                .unwrap_or(0.0),
                                            contents.shown_count(),
                                            contents.bar(),
                                            contents.is_full(),
                                        ));
                                        continue;
                                    }
                                }
                                let dst_side = self
                                    .has_enchant_damage_side_data(d);
                                if is_bundle_name(&src_stack.name)
                                    && src_stack.count == 1
                                    && !from_created
                                    && !is_bundle_name(&d.name)
                                    && !bundle_non_empty(d)
                                    && (!dst_side
                                        || max_stack_size(&d.name) == 1)
                                {
                                    let mut offered = d.clone();
                                    offered.stack_id = if dst_side {
                                        d.stack_id
                                    } else {
                                        new_stack_id()
                                    };
                                    let mut contents =
                                        items::BundleContents::take_from(
                                            &src_stack);
                                    let inserted =
                                        contents.try_insert(&offered);
                                    // Side-data pickup is whole or
                                    // nothing: a partial pickup
                                    // would alias the side-tables
                                    // between bundle and remainder.
                                    if inserted > 0
                                        && (!dst_side
                                            || inserted == d.count)
                                    {
                                        // As in the insert
                                        // arm: merging kept
                                        // the existing inner
                                        // identity (id-0 /
                                        // duplicate live ids
                                        // fresh-idded here).
                                        self.normalize_bundle_contents(
                                            &mut contents);
                                        if let Some(cell) =
                                            self.get_ref_mut(sr)
                                        {
                                            contents.store_into(cell);
                                        }
                                        self.reid_preserving(sr);
                                        self.remove_from_slot(dst, inserted);
                                        self.pending_bundle_sounds.push(
                                            velors_items::bundle::INSERT);
                                        notes.push(format!(
                                            "bundle pickup {} x{} from {}",
                                            d.name, inserted,
                                            container_label(
                                                dst.container_id,
                                                dst.slot, None),
                                        ));
                                        continue;
                                    }
                                }
                            }
                        }
                    }
                    let mut dst_stack = self.get_slot(dst.container_id, dst.slot).cloned();
                    if let Some(d) = &dst_stack {
                        // BH-lane16: NBT/side-data mismatch = different
                        // item (swap/replace), never a merge that
                        // deletes enchantments.
                        let mergeable = same_item(d, &src_stack)
                            && d.nbt == src_stack.nbt
                            && bundle_is_empty(d)
                            && bundle_is_empty(&src_stack)
                            && !self.has_side_data(d)
                            && !self.has_side_data(&src_stack);
                        if !mergeable {
                            if from_created {
                                // creative pick onto an occupied slot
                                // replaces it
                                notes.push(format!(
                                    "creative replace {} ({} -> {})",
                                    container_label(dst.container_id, dst.slot, None),
                                    d.name,
                                    src_stack.name
                                ));
                                // Displaced stack is destroyed
                                // by the replace: purge its
                                // side-tables, not orphan them.
                                // Clear first: the alias-aware
                                // purge must not see the
                                // displaced stack itself as a
                                // live alias and skip.
                                self.set_slot(dst.container_id, dst.slot, None);
                                self.purge_side_data(d);
                                dst_stack = None;
                            } else if count >= src_stack.count {
                                // Click-swap expressed as a place.
                                // BOTH directions must accept: dst
                                // was checked above, but src was
                                // not -- moving a worn helmet /
                                // offhand shield whole onto dirt
                                // made set_slot(src, dirt) fail
                                // silently (slot-type) while
                                // set_slot(dst, helmet) succeeded,
                                // duplicating the gear. Reject
                                // with zero mutation instead, and
                                // never ignore a set result here.
                                let src_accepts = src_ref
                                    .map(|r| self.slot_accepts(r, d))
                                    .unwrap_or(false);
                                if !src_accepts
                                    || d.count <= 0
                                {
                                    notes.push(format!(
                                        "place-swap {} -> {} rejected \
                                         (src slot type)",
                                        container_label(
                                            src.container_id,
                                            src.slot, None),
                                        container_label(
                                            dst.container_id,
                                            dst.slot, None)
                                    ));
                                    continue;
                                }
                                if !self.set_slot(
                                    src.container_id,
                                    src.slot,
                                    Some(d.clone()),
                                ) || !self.set_slot(
                                    dst.container_id,
                                    dst.slot,
                                    Some(src_stack.clone()),
                                ) {
                                    // Unreachable after the
                                    // accepts checks; if it ever
                                    // fires, the first write
                                    // already landed -- say so
                                    // loudly instead of claiming
                                    // a clean swap.
                                    notes.push(
                                        "place-swap set failed \
                                         after accepts check"
                                            .into());
                                    continue;
                                }
                                // Same-id alias copies: the
                                // first write moved the shared
                                // side-tables to the src cell's
                                // fresh id, leaving none for
                                // the dst copy -- copy them
                                // across so both keep theirs.
                                if d.stack_id == src_stack.stack_id {
                                    if let (Some(sr), Some(dr)) =
                                        (src_ref, dst_ref)
                                    {
                                        let from = self.get_ref(sr)
                                            .map(|s| s.stack_id);
                                        let to = self.get_ref(dr)
                                            .map(|s| s.stack_id);
                                        if let (Some(f), Some(t)) =
                                            (from, to)
                                        {
                                            self.copy_side_data(f, t);
                                        }
                                    }
                                }
                                notes.push(format!(
                                    "place onto different item -> swap {} <-> {}",
                                    container_label(src.container_id, src.slot, None),
                                    container_label(dst.container_id, dst.slot, None)
                                ));
                                continue;
                            } else {
                                notes.push(
                                    "partial place onto different item skipped".into(),
                                );
                                continue;
                            }
                        }
                    }
                    let limit = max_stack_size(&src_stack.name);
                    let room = limit.saturating_sub(
                        dst_stack.as_ref().map(|d| d.count).unwrap_or(0));
                    // Creative takes are not limited by the staged stack.
                    let moved = if from_created {
                        count.min(room)
                    } else {
                        count.min(src_stack.count).min(room)
                    };
                    if moved <= 0 {
                        notes.push(format!(
                            "move x{} into full {} skipped",
                            count,
                            container_label(dst.container_id, dst.slot, None)
                        ));
                        continue;
                    }
                    if dst_stack.is_none() {
                        // BH-lane16: preserve nbt/block form; if the
                        // set still fails, do not remove the source.
                        if !self.set_slot(
                            dst.container_id,
                            dst.slot,
                            Some(split_clone_count(&src_stack, moved)),
                        ) {
                            notes.push("move dst set failed, source kept".into());
                            continue;
                        }
                    } else {
                        let dst_ref = resolve_slot(dst.container_id, dst.slot).unwrap();
                        if let Some(d) = self.get_ref_mut(dst_ref) {
                            d.count = d.count.saturating_add(moved);
                        }
                        self.reid_preserving(dst_ref);
                    }
                    if from_created {
                        created_taken = true;
                        if let Some(b) = &mut created_budget {
                            *b -= moved;
                        }
                    } else {
                        self.remove_from_slot(src, moved);
                    }
                    self.select_if_hotbar(dst, from_created);
                }
                StackAction::Swap { src, dst } => {
                    let (a, b) = (*src, *dst);
                    touch(&mut touched, a);
                    touch(&mut touched, b);
                    mark_held!(a);
                    mark_held!(b);
                    if resolve_slot(a.container_id, a.slot).is_none()
                        || resolve_slot(b.container_id, b.slot).is_none()
                    {
                        notes.push("swap with unresolvable slot skipped".into());
                        continue;
                    }
                    // Ghost occupants (count<=0) are empty
                    // cells: swapping used to carry the ghost
                    // to the other slot (and a ghost wrong-
                    // type piece failed the accepts check, so
                    // it could never be swapped out at all).
                    let stack_a = self.get_slot(a.container_id, a.slot)
                        .filter(|s| s.count > 0).cloned();
                    let stack_b = self.get_slot(b.container_id, b.slot)
                        .filter(|s| s.count > 0).cloned();
                    // BH-lane16: self-swap no-op; validate both
                    // directions before mutating (a failed armor/
                    // offhand set used to destroy the other stack).
                    if resolve_slot(a.container_id, a.slot)
                        == resolve_slot(b.container_id, b.slot)
                    {
                        continue;
                    }
                    if [a, b].iter().any(|info| {
                        resolve_slot(info.container_id, info.slot)
                            .map_or(true, |r| !self.slot_in_range(r))
                    }) {
                        // Resolvable but unbacked cell (truncated
                        // slot vec): the first set would land
                        // and the second fail, destroying the
                        // stack. Reject with zero mutation --
                        // the staged creative item included.
                        notes.push(
                            "swap with unbacked slot skipped".into());
                        continue;
                    }
                    {
                        let sa = &stack_a;
                        let sb = &stack_b;
                        let ok_a = sb.as_ref().map(|s| self.slot_accepts(
                            resolve_slot(a.container_id, a.slot).unwrap(), s))
                            .unwrap_or(true);
                        let ok_b = sa.as_ref().map(|s| self.slot_accepts(
                            resolve_slot(b.container_id, b.slot).unwrap(), s))
                            .unwrap_or(true);
                        if !ok_a || !ok_b {
                            notes.push("swap rejected (slot type)".into());
                            continue;
                        }
                    }
                    // Curse of Binding armor cannot swap out.
                    if [resolve_slot(a.container_id, a.slot),
                        resolve_slot(b.container_id, b.slot)]
                        .iter().flatten()
                        .any(|r| self.binding_locked(*r))
                    {
                        notes.push(
                            "swap involving curse-of-binding armor \
                             rejected".into());
                        continue;
                    }
                    // Bedrock item_lock, as in Move above.
                    let (a_ref, b_ref) = (
                        resolve_slot(a.container_id, a.slot),
                        resolve_slot(b.container_id, b.slot));
                    if a_ref.is_some_and(|r| self.item_lock_blocks(
                            r, !Self::slot_is_player_inventory(b_ref)))
                        || b_ref.is_some_and(|r| self.item_lock_blocks(
                            r, !Self::slot_is_player_inventory(a_ref)))
                    {
                        notes.push(
                            "swap involving item-locked stack rejected"
                                .into());
                        continue;
                    }
                    let a_created = resolve_slot(a.container_id, a.slot)
                        == Some(SlotRef::Created);
                    let b_created = resolve_slot(b.container_id, b.slot)
                        == Some(SlotRef::Created);
                    if (a_created || b_created) && self.gamemode != 1 {
                        // Staged creative pick swapped out after a
                        // mode switch: same mint as Move take.
                        self.discard_created_item();
                        notes.push(
                            "creative swap while not creative \
                             rejected".into());
                        continue;
                    }
                    if a_created || b_created {
                        // swapping with the creative output: created item
                        // lands in the other slot, displaced item is
                        // destroyed, nothing stays staged. The
                        // staged budget still caps the take: a
                        // partial Move/bundle-insert earlier in
                        // this request then a Swap used to hand
                        // out a second full stack on top.
                        let created = if a_created { stack_a } else { stack_b };
                        let other = if a_created { b } else { a };
                        if let Some(created) = created {
                            let budget = *created_budget
                                .get_or_insert(created.count);
                            if budget > 0 {
                                let give = split_clone_count(
                                    &created,
                                    budget.min(created.count));
                                let occ = self.get_slot(
                                    other.container_id, other.slot)
                                    .cloned();
                                if self.set_slot(
                                    other.container_id,
                                    other.slot, Some(give))
                                {
                                    // Displaced occupant destroyed
                                    // (purged only once the give
                                    // actually landed).
                                    if let Some(occ) = occ {
                                        self.purge_side_data(&occ);
                                    }
                                    self.select_if_hotbar(other, true);
                                } else {
                                    notes.push(
                                        "creative swap set failed, \
                                         stage kept".into());
                                    continue;
                                }
                            } else {
                                notes.push(
                                    "creative swap past staged \
                                     stack skipped".into());
                            }
                        }
                        self.discard_created_item();
                        created_budget = Some(0);
                        continue;
                    }
                    // Ghost occupants are destroyed by the
                    // swap (normalized to None above): their
                    // side-tables die with them, not orphaned.
                    for info in [a, b] {
                        if let Some(ghost) = self
                            .get_slot(info.container_id, info.slot)
                            .filter(|s| s.count <= 0).cloned()
                        {
                            self.purge_side_data(&ghost);
                        }
                    }
                    // Pre-validated above (range + slot type),
                    // so both sets must land: `set_ref` fails
                    // only on an unbacked slot or a live
                    // stack the slot type rejects, which is
                    // exactly what the checks above excluded
                    // for both directions (stack_a/stack_b
                    // are live-or-None), and the first write
                    // cannot shrink a slot vec (an empty
                    // offhand vec only grows), so it cannot
                    // invalidate the second write's checks.
                    // The whole-Inventory clone this used to
                    // take for a rollback was therefore dead
                    // weight on every Swap (all cells plus
                    // the four side-table maps) -- and an
                    // incomplete rollback anyway, since it
                    // was taken after the ghost purge above.
                    let same_id = matches!(
                        (&stack_a, &stack_b),
                        (Some(x), Some(y))
                            if x.stack_id == y.stack_id
                    );
                    if !self.set_slot(a.container_id, a.slot, stack_b)
                        || !self.set_slot(b.container_id, b.slot, stack_a)
                    {
                        // Unreachable after the checks above;
                        // if it ever fires, the first write
                        // already landed -- say so loudly
                        // instead of claiming a clean swap.
                        notes.push(
                            "swap set failed after \
                             pre-validation".into());
                    } else if same_id {
                        // Same-id alias copies: the first
                        // write moved the shared side-tables
                        // to a's fresh id, leaving none for
                        // b's copy -- copy them across so
                        // both keep theirs.
                        let ar = resolve_slot(a.container_id, a.slot);
                        let br = resolve_slot(b.container_id, b.slot);
                        if let (Some(ar), Some(br)) = (ar, br) {
                            let from = self.get_ref(ar)
                                .map(|s| s.stack_id);
                            let to = self.get_ref(br)
                                .map(|s| s.stack_id);
                            if let (Some(f), Some(t)) = (from, to) {
                                self.copy_side_data(f, t);
                            }
                        }
                    }
                }
                StackAction::Drop {
                    count,
                    src,
                    randomly,
                } => {
                    let count = *count as i32;
                    touch(&mut touched, *src);
                    mark_held!(*src);
                    let src_stack = match self.get_slot(src.container_id, src.slot).cloned()
                    {
                        Some(s) if count > 0 && s.count > 0 => s,
                        Some(s) if s.count <= 0 => {
                            // Ghost cell is empty, as in
                            // Move/Swap/Destroy: clear it (and
                            // its side-tables, alias-aware)
                            // instead of skipping past it --
                            // the ghost stayed in the cell and
                            // rendered at the next sync, even
                            // for a count-0 drop, where
                            // Destroy already clears it via
                            // `remove_from_slot`.
                            self.remove_from_slot(*src, count);
                            notes.push(format!(
                                "drop from empty {} skipped",
                                container_label(src.container_id, src.slot, None)
                            ));
                            continue;
                        }
                        _ => {
                            notes.push(format!(
                                "drop from empty {} skipped",
                                container_label(src.container_id, src.slot, None)
                            ));
                            continue;
                        }
                    };
                    let from_created = resolve_slot(
                        src.container_id, src.slot)
                        == Some(SlotRef::Created);
                    if from_created && self.gamemode != 1 {
                        self.discard_created_item();
                        notes.push(
                            "creative drop while not creative \
                             rejected".into());
                        continue;
                    }
                    if !from_created
                        && resolve_slot(src.container_id, src.slot)
                            .map(|r| self.binding_locked(r))
                            .unwrap_or(false)
                    {
                        notes.push(
                            "drop of curse-of-binding armor rejected"
                                .into());
                        continue;
                    }
                    // Bedrock item_lock: neither mode may drop.
                    if !from_created
                        && resolve_slot(src.container_id, src.slot)
                            .is_some_and(|r| self.item_lock_blocks(r, true))
                    {
                        notes.push(
                            "drop of item-locked stack rejected"
                                .into());
                        continue;
                    }
                    // BH-lane16: creative drop capped at one vanilla
                    // stack (count is a raw u8: 255 diamonds before);
                    // dropped stack keeps its nbt/block form. The
                    // thrown count is Velors's handleKeybinds drop
                    // decision, Bedrock-harmonized to this explicit
                    // request count (`bedrock_drop_count` in
                    // velors-items items.rs; the inline clamps that
                    // lived here are deleted). Spectators throw
                    // nothing (the whole request is already gated
                    // above; this keeps the arm correct on its own).
                    let cap = if from_created {
                        // Also bounded by the request budget: a
                        // partial Move take then a Drop in the
                        // same request cannot exceed the stage.
                        let budget = *created_budget
                            .get_or_insert(src_stack.count);
                        max_stack_size(&src_stack.name)
                            .min(budget.max(0))
                    } else {
                        src_stack.count
                    };
                    let Some(dropped_count) =
                        velors_items::items::bedrock_drop_count(
                            src_stack.count,
                            count,
                            cap,
                            self.gamemode == 3,
                        )
                    else {
                        continue;
                    };
                    drops.push((split_clone_count(&src_stack, dropped_count), *randomly));
                    if from_created {
                        self.created_item = None;
                        if dropped_count < src_stack.count {
                            // Partial creative drop: the staged
                            // remainder is destroyed (the drop
                            // got a fresh id). A whole drop
                            // keeps the staged id, so its
                            // side-tables stay for the entity.
                            self.purge_side_data(&src_stack);
                        }
                        created_budget = Some(0);
                    } else {
                        self.remove_from_slot(*src, dropped_count);
                    }
                }
                StackAction::Destroy { count, src, .. } => {
                    touch(&mut touched, *src);
                    mark_held!(*src);
                    if resolve_slot(src.container_id, src.slot)
                        == Some(SlotRef::Created)
                    {
                        self.discard_created_item();
                    } else if resolve_slot(src.container_id, src.slot)
                        .map(|r| self.binding_locked(r))
                        .unwrap_or(false)
                    {
                        notes.push(
                            "destroy of curse-of-binding armor \
                             rejected".into());
                    } else if resolve_slot(src.container_id, src.slot)
                        .is_some_and(|r| self.item_lock_blocks(r, true))
                    {
                        notes.push(
                            "destroy of item-locked stack rejected"
                                .into());
                    } else {
                        // Destroyed whole = side-tables die;
                        // partial destroy keeps them on the
                        // remainder.
                        let gone = self
                            .get_slot(src.container_id, src.slot)
                            .filter(|st| {
                                *count as i32 >= st.count
                            })
                            .cloned();
                        self.remove_from_slot(*src, *count as i32);
                        if let Some(st) = gone {
                            self.purge_side_data(&st);
                        }
                    }
                }
            }
        }
        if created_taken {
            // PocketMine discards the staged created item at request
            // end; keeping it would deliver a duplicate on menu close.
            // A create with no take stays staged (split-request and
            // close-rescue tolerance).
            self.discard_created_item();
        }
        (touched, notes, drops)
    }

    // -- Legacy InventoryTransaction (Python _apply_normal_transaction) ---

    /// Validate + atomically apply normal (type 0) legacy actions.
    /// `current_window_id` is the open inventory window id, if any
    /// (its slots are the inventory); exact contract: `None` or
    /// 1..=99, anything else rejects the whole packet.
    ///
    /// P0 fix (docs/INVENTORY_TRANSACTION_VALIDATION_SPEC.md +
    /// INVENTORY_SECURITY_REVIEW.md A1-A4): the client is never
    /// trusted. `old_item` is an assertion against server state
    /// (wire identity = name/meta/nbt + count; bundle contents and
    /// damage/enchantment side-data are server-only and are taken
    /// from the debited server stack, never the claim, and the
    /// claimed `stack_id` is never a lookup key). `new_item` is a
    /// claim whose per-identity delta must be paid for by debits
    /// (or a world drop) in the same packet: conservation ledger,
    /// all-or-nothing. Result stacks are derived from debited
    /// server objects, so a filled bundle / enchanted stack keeps
    /// its contents/side-data exactly once (split remainder keeps
    /// them, the credit is plain; merging plain items into a
    /// side-data/bundle stack rejects; side-data is never spread
    /// over an assembled multi-debit credit). Creative source-3
    /// markers license exactly their claimed count of one
    /// identity's net creation (catalog identity only) or net
    /// destruction, and reject the whole packet in any other
    /// gamemode. Spectator/unknown gamemodes, bad source/window/
    /// slot, duplicate slots (exact restatements collapse),
    /// over-stack credits (grandfathered non-increasing restate/
    /// debit excepted), armor/offhand slot-type violations and
    /// curse-of-binding removal all reject with zero mutation and
    /// zero drops; the caller resyncs authoritative state.
    /// Container-window actions reject here (no container view is
    /// passed in) and fail closed instead of minting: a packet
    /// touching an open container must go through
    /// [`Self::apply_legacy_actions_with_container`] as ONE whole
    /// transaction. `current_window_id` here is the *inventory*
    /// window only -- never pass an open container's window id
    /// (its slots would be misread as player inventory).
    pub fn apply_legacy_actions(
        &mut self,
        actions: &[InventoryAction],
        current_window_id: Option<i64>,
    ) -> LegacyOutcome {
        let out = self.apply_legacy_actions_inner(
            actions, current_window_id, None);
        LegacyOutcome { drops: out.drops, valid: out.valid }
    }

    /// Whole-transaction legacy validation across the player /
    /// open-container boundary (spec principle 4, one pipeline):
    /// same conservation ledger, old-item assertion, bounds,
    /// slot-type, binding and creative-marker rules as
    /// [`Self::apply_legacy_actions`], with container slots
    /// resolved by `container.window_id` into `container.slots`
    /// (index = wire slot; `slot >= slots.len()` rejects).
    /// Atomic across BOTH sides: on `valid == false` neither
    /// `self` nor `container.slots` changed and `drops` is
    /// empty; on success `container.slots` already holds the
    /// derived final stacks and `container_writes` lists exactly
    /// the indices that changed (restatements excluded).
    ///
    /// SERVER CONTRACT (container branch, P0 -- exact;
    /// `server.rs::handle_inventory_transaction` implements
    /// 1-4, this API now enforces the parts it can see):
    /// 0. `container.window_id` MUST be in 1..=99 (the server
    ///    window allocator's cycle) and `current_window_id`
    ///    MUST be `None` here; either violation rejects the
    ///    whole packet with zero mutation. Symmetrically,
    ///    [`Self::apply_legacy_actions`] rejects a
    ///    `current_window_id` outside 1..=99. View slots MUST
    ///    be normalised (`None` = empty): an addressed view
    ///    slot holding a `count <= 0` stack rejects instead of
    ///    reading as empty. An addressed old stack whose
    ///    side-data/bundle-bearing `stack_id` (non-zero) is
    ///    also carried by any other live stack -- addressed
    ///    or not, player cell, container-view slot, bundle
    ///    inner on either side, or the staged created item
    ///    -- rejects the whole packet (capture/apply would
    ///    otherwise duplicate the identity across the
    ///    carriers); ghost carriers and the id-0 template
    ///    sentinel do not count.
    /// 1. Delete the split branch: never apply container actions
    ///    directly / player actions one-by-one
    ///    (`apply_legacy_actions(slice::from_ref(action), ..)`);
    ///    a single action cannot balance a cross-boundary move
    ///    and direct `new_item` writes mint. Every type-0 packet
    ///    while a container is open -- even one with no
    ///    container-window action -- goes through ONE call here
    ///    (pass `current_window_id: None`; player slots resolve
    ///    via window 0, container window wins any collision).
    /// 2. Before the call: `view = container_view(open)`;
    ///    `inject_side` for every occupied view slot (side-data
    ///    must be in the player tables keyed by the view stack
    ///    id, or enchant/damage/name/patterns are invisible to
    ///    the ledger and lost on a move to the player);
    ///    `take_only`/`accepts` from the container-kind slot
    ///    table (furnace/brewing/station result = take-only,
    ///    fuel/ingredient/lapis restrictions via `accepts`;
    ///    preview positions are not view slots and must not be
    ///    addressable). Do not clear side tables between the
    ///    call and write-back.
    /// 3. On valid: for each `idx` in `container_writes`, in
    ///    order, `capture_side(addr, open, idx, view[idx]
    ///    .as_ref())` then CHECK `container_set(open, idx,
    ///    view[idx].clone())` -- a `false` is a bug: log loudly
    ///    and resync both sides. Then spawn `drops` as derived
    ///    (do not re-id before side capture/registration),
    ///    `sync_inventory`, `sync_container` for ALL viewers of
    ///    the container (not just the actor), and iff
    ///    `request_id != 0` a success response (`result 0`)
    ///    built from final server state (player slots from the
    ///    inventory, container slots from the written view /
    ///    `container_get`) -- not blindly from client
    ///    `changed_slots`, whose container entries the old
    ///    response builder read as count 0.
    /// 4. On invalid: no write-back, no drops. Iff
    ///    `request_id != 0`, ONE failure response (`result !=
    ///    0`, no container info -- containers after a failure
    ///    status is the broken-packet shape); then
    ///    `sync_inventory` + `sync_container` (all viewers)
    ///    regardless of `request_id`. The old branch sent
    ///    `result 0` unconditionally and discarded `valid` on
    ///    the non-container path too -- both must become
    ///    conditional on this outcome.
    pub fn apply_legacy_actions_with_container(
        &mut self,
        actions: &[InventoryAction],
        current_window_id: Option<i64>,
        container: LegacyContainer<'_>,
    ) -> LegacyContainerOutcome {
        self.apply_legacy_actions_inner(
            actions, current_window_id, Some(container))
    }

    fn apply_legacy_actions_inner(
        &mut self,
        actions: &[InventoryAction],
        current_window_id: Option<i64>,
        container: Option<LegacyContainer<'_>>,
    ) -> LegacyContainerOutcome {
        fn reject() -> LegacyContainerOutcome {
            LegacyContainerOutcome {
                drops: Vec::new(),
                valid: false,
                container_writes: Vec::new(),
            }
        }
        // Container view, destructured so the ledger below sees
        // one location space. Exact window contract (BH wave5):
        // server window ids cycle 1..=99, so a container window
        // outside that (incl. the fixed 0/119/120/124 player
        // windows) is ambiguous and fails closed; with a
        // container open `current_window_id` must be None
        // (player slots resolve via window 0, container window
        // wins), and without one it must be None or 1..=99.
        // `take_only` must be empty (= none) or view-length.
        let (container_window, mut container_slots, take_only,
             accepts) = match container {
            Some(c) => {
                if !(1..=99).contains(&c.window_id)
                    || current_window_id.is_some()
                    || (!c.take_only.is_empty()
                        && c.take_only.len() != c.slots.len())
                {
                    return reject();
                }
                (Some(c.window_id), Some(c.slots), c.take_only,
                 c.accepts)
            }
            None => {
                if current_window_id
                    .map_or(false, |w| !(1..=99).contains(&w))
                {
                    return reject();
                }
                (None, None, &[][..], None)
            }
        };
        type WireId = (String, u32, Option<Vec<u8>>);
        fn wire_id(s: &ItemStack) -> WireId {
            (s.name.clone(), s.meta, s.nbt.clone())
        }
        fn claim_ok(s: &ItemStack) -> bool {
            s.count >= 1
                && registry().item_by_name.contains_key(&s.name)
                && bundle_is_empty(s)
                && s.nbt.as_ref().map_or(true, |n| n.len() <= 65_536)
        }
        fn claim_eq(a: &Option<ItemStack>, b: &Option<ItemStack>) -> bool {
            match (a, b) {
                (None, None) => true,
                (Some(x), Some(y)) => {
                    x.count == y.count && wire_id(x) == wire_id(y)
                }
                _ => false,
            }
        }
        #[derive(Clone, Copy)]
        enum CreditDest {
            Slot(usize),
            Drop,
        }
        #[derive(Clone, Copy, PartialEq, Eq)]
        enum Loc {
            Player(SlotRef),
            Container(usize),
        }
        struct Plan {
            slot: Loc,
            old: Option<ItemStack>,
            new_claim: Option<ItemStack>,
            /// None = restatement, no write. Some(x) = write x.
            write: Option<Option<ItemStack>>,
        }
        struct Credit {
            dest: CreditDest,
            id: WireId,
            amount: i64,
            merge_existing: bool,
            seq: usize,
        }
        struct Debit {
            id: WireId,
            remaining: i64,
            object: ItemStack,
            carries_side: bool,
            side_taken: bool,
            /// Already paid into an earlier credit: a split
            /// debit's identity (stack_id) may land on at most
            /// one resulting stack.
            used: bool,
        }

        if !matches!(self.gamemode, 0 | 1 | 2) || actions.len() > 128 {
            return reject();
        }
        if actions.is_empty() {
            return LegacyContainerOutcome {
                drops: Vec::new(),
                valid: true,
                container_writes: Vec::new(),
            };
        }
        // Collapse exact duplicate slot restatements/assertions.
        let mut acts: Vec<&InventoryAction> = Vec::new();
        for a in actions {
            if matches!(a.source, 0 | 99999)
                && acts.iter().any(|b| {
                    matches!(b.source, 0 | 99999)
                        && b.window == a.window
                        && b.slot == a.slot
                        && claim_eq(&b.old_item, &a.old_item)
                        && claim_eq(&b.new_item, &a.new_item)
                })
            {
                continue;
            }
            acts.push(a);
        }

        let mut plans: Vec<Plan> = Vec::new();
        let mut drop_claims: Vec<(WireId, i64, usize)> = Vec::new();
        #[derive(Clone, Copy, PartialEq, Eq)]
        enum MarkerDir {
            Create,
            Delete,
            // old == new restatement framing: direction is not
            // observable from the marker alone (capture owed);
            // identity + exact count still bind either way.
            Either,
        }
        let mut markers: Vec<(WireId, i64, MarkerDir)> = Vec::new();
        for (seq, action) in acts.iter().enumerate() {
            match action.source {
                2 => {
                    // World drop: a debit claim, paid by the ledger.
                    if action.flags != Some(0) || action.new_item.is_some() {
                        return reject();
                    }
                    let Some(old) = &action.old_item else {
                        return reject();
                    };
                    if !claim_ok(old)
                        || old.count > max_stack_size(&old.name)
                    {
                        return reject();
                    }
                    // Bedrock item_lock: neither mode may drop
                    // (creative exempt, as in the stack-request
                    // gates).
                    if self.gamemode != 1
                        && velors_command::item::bedrock_item_lock_blocks(
                            old.nbt.as_deref(), true)
                    {
                        return reject();
                    }
                    drop_claims.push((wire_id(old), old.count as i64, seq));
                }
                3 => {
                    if self.gamemode != 1 {
                        return reject();
                    }
                    // Direction binds (supervisor deviation fix):
                    // creation is None -> item, deletion is
                    // item -> None, matching slot-action delta
                    // semantics; a new-only marker can no longer
                    // license destruction or vice versa.
                    let (marker, dir) =
                        match (&action.old_item, &action.new_item) {
                            (None, Some(s)) => (s, MarkerDir::Create),
                            (Some(s), None) => (s, MarkerDir::Delete),
                            (Some(a), Some(b))
                                if a.count == b.count
                                    && wire_id(a) == wire_id(b) =>
                            {
                                (a, MarkerDir::Either)
                            }
                            _ => return reject(),
                        };
                    if !claim_ok(marker) {
                        return reject();
                    }
                    // Creative cap, explicit at the marker: a
                    // Create marker licenses at most one
                    // max-stack of net creation (spec section
                    // 8); the ledger re-checks the net delta
                    // below, so a spread of smaller credits
                    // summing past the cap rejects there too.
                    // Delete markers stay bounded by the debit.
                    if dir == MarkerDir::Create
                        && marker.count
                            > max_stack_size(&marker.name)
                    {
                        return reject();
                    }
                    markers.push((
                        wire_id(marker),
                        marker.count as i64,
                        dir,
                    ));
                }
                0 | 99999 => {
                    let Some(window) = action.window else {
                        return reject();
                    };
                    // Ambiguous window id (inventory window colliding
                    // with a fixed UI/armor/offhand id) fails closed.
                    if Some(window) == current_window_id
                        && matches!(window, 119 | 120 | 124)
                    {
                        return reject();
                    }
                    // Container window first: while a container
                    // is open its window id is also the player's
                    // current window, and reading those slots as
                    // player inventory was the split-branch bug.
                    let loc = if Some(window) == container_window {
                        let len = container_slots
                            .as_ref().map_or(0, |v| v.len());
                        (action.slot < len as u64)
                            .then_some(Loc::Container(
                                action.slot as usize))
                    } else if window == WINDOW_ID_UI as i64 {
                        match action.slot {
                            0 => Some(Loc::Player(SlotRef::Cursor)),
                            28..=31 => Some(Loc::Player(
                                SlotRef::Crafting(
                                    (action.slot - 28) as usize))),
                            _ => None,
                        }
                    } else if window == 120 {
                        (action.slot < 4).then_some(Loc::Player(
                            SlotRef::Armor(action.slot as usize)))
                    } else if window == 119 {
                        (action.slot < 1)
                            .then_some(Loc::Player(SlotRef::Offhand))
                    } else if window == 0
                        || (Some(window) == current_window_id
                            && container_window.is_none())
                    {
                        (action.slot < 36).then_some(Loc::Player(
                            SlotRef::Inventory(action.slot as usize)))
                    } else {
                        None
                    };
                    let Some(loc) = loc else {
                        return reject();
                    };
                    if plans.iter().any(|p| p.slot == loc) {
                        return reject();
                    }
                    let server = match loc {
                        Loc::Player(r) => self.get_ref(r).cloned(),
                        Loc::Container(idx) => {
                            let cell = container_slots
                                .as_ref()
                                .and_then(|v| v.get(idx))
                                .cloned()
                                .flatten();
                            // BH wave5: an addressed view slot
                            // holding a non-positive stack is
                            // corrupt state, not empty (parity
                            // with the player side, where the
                            // old-item assertion already fails
                            // closed). Reading it as empty let
                            // a credit silently overwrite it on
                            // write-back.
                            if cell.as_ref()
                                .map_or(false, |st| st.count <= 0)
                            {
                                return reject();
                            }
                            cell
                        }
                    };
                    // BH wave5 + next audit: an addressed
                    // old stack sharing its side-data/
                    // bundle-bearing stack_id with ANY other
                    // live carrier aliases one identity;
                    // applying the packet (or restating the
                    // addressed copy while the other stays)
                    // would duplicate enchantments / damage
                    // / bundle contents across the carriers.
                    // Wave5 only observed the other
                    // ADDRESSED old stacks, so a duplicate
                    // the packet never mentions -- an
                    // unaddressed player cell, an
                    // unaddressed container-view slot, a
                    // bundle inner on either side, the
                    // staged created item -- was invisible
                    // and a container take minted a second
                    // live carrier of the identity (sync
                    // de-aliases player outer cells only,
                    // never the container view, so the
                    // cross-boundary duplicate survives
                    // syncs). Observation now covers the
                    // whole player state (the same
                    // inner-aware probe the alias-aware
                    // purge uses) plus every container-view
                    // cell and its bundle inners. Ghost
                    // (count<=0) carriers hold nothing and
                    // do not block, the id-0 template
                    // sentinel is shared by design (key-0
                    // entries belong to no stack; the
                    // credit/container write re-ids it),
                    // and plain duplicate ids carry no
                    // identity and stay legal.
                    if let Some(srv) = &server {
                        if srv.stack_id != 0
                            && self.has_side_data(srv)
                        {
                            fn inner_alias(
                                stack: &ItemStack,
                                stack_id: i64,
                                depth: u32,
                            ) -> bool {
                                if depth > 32 {
                                    return false;
                                }
                                stack.bundle_items().iter().any(
                                    |inner| {
                                        (inner.count > 0
                                            && inner.stack_id
                                                == stack_id)
                                            || inner_alias(
                                                inner, stack_id,
                                                depth + 1)
                                    })
                            }
                            let player_alias = match loc {
                                Loc::Player(r) => self
                                    .live_alias_excluding(
                                        srv.stack_id, Some(r)),
                                Loc::Container(_) => self
                                    .live_alias_excluding(
                                        srv.stack_id, None),
                            };
                            let container_alias =
                                container_slots.as_ref().map_or(
                                    false,
                                    |view| {
                                        view.iter()
                                            .enumerate()
                                            .any(|(i, cell)| {
                                                cell.as_ref().map_or(
                                                    false,
                                                    |st| {
                                                        (st.count > 0
                                                            && st.stack_id
                                                                == srv
                                                                    .stack_id
                                                            && loc
                                                                != Loc::Container(
                                                                    i))
                                                            || inner_alias(
                                                                st,
                                                                srv.stack_id,
                                                                0)
                                                    })
                                            })
                                    });
                            if player_alias || container_alias {
                                return reject();
                            }
                        }
                    }
                    // Old-item assertion (wire identity + count).
                    match (&server, &action.old_item) {
                        (None, None) => {}
                        (Some(srv), Some(claim))
                            if srv.count >= 1
                                && claim_ok(claim)
                                && srv.count == claim.count
                                && wire_id(srv) == wire_id(claim) => {}
                        _ => return reject(),
                    }
                    if let Some(new) = &action.new_item {
                        if !claim_ok(new) {
                            return reject();
                        }
                        // A credit is a new claim that is not a
                        // restatement and not a same-identity
                        // partial debit; only credits face
                        // slot-type / take-only / accepts rules
                        // (debiting a hopper-placed stack out of
                        // a restricted slot stays legal).
                        let is_credit = !claim_eq(
                            &action.old_item, &action.new_item)
                            && !matches!(&server, Some(srv)
                                if wire_id(srv) == wire_id(new)
                                    && new.count < srv.count);
                        // Slot-type rules gate credits only, on
                        // both sides (BH wave5): restating or
                        // debiting a stack that already sits in
                        // a slot it would not be accepted into
                        // (plugin-placed wrong armor piece,
                        // hopper-placed restricted stack) must
                        // not poison an otherwise balanced
                        // packet.
                        if is_credit {
                            match loc {
                                Loc::Player(r) => {
                                    if !self.slot_accepts(r, new) {
                                        return reject();
                                    }
                                }
                                Loc::Container(idx) => {
                                    if take_only.get(idx)
                                            .copied().unwrap_or(false)
                                        || accepts.map_or(false, |f| {
                                            !f(idx, new)
                                        })
                                    {
                                        return reject();
                                    }
                                }
                            }
                        }
                        let grandfathered = server.as_ref().map_or(false, |srv| {
                            srv.count > max_stack_size(&srv.name)
                                && wire_id(srv) == wire_id(new)
                                && new.count <= srv.count
                        });
                        if new.count > max_stack_size(&new.name)
                            && !grandfathered
                        {
                            return reject();
                        }
                    }
                    if matches!(loc, Loc::Player(r)
                            if self.binding_locked(r))
                        && !claim_eq(&action.old_item, &action.new_item)
                    {
                        return reject();
                    }
                    // Bedrock item_lock (legacy path): a
                    // lock_in_slot stack's player slot never
                    // changes, and a locked stack is never
                    // credited into a container (lock_in_inventory
                    // rearrangement between player slots stays
                    // legal; its drop is rejected at source 2).
                    let item_lock_change = match loc {
                        Loc::Player(r) => self.item_lock_blocks(r, false),
                        Loc::Container(_) => self.gamemode != 1
                            && action.new_item.as_ref().is_some_and(|n| {
                                velors_command::item::bedrock_item_lock_blocks(
                                    n.nbt.as_deref(), true)
                            }),
                    };
                    if item_lock_change
                        && !claim_eq(&action.old_item, &action.new_item)
                    {
                        return reject();
                    }
                    plans.push(Plan {
                        slot: loc,
                        old: server,
                        new_claim: action.new_item.clone(),
                        write: None,
                    });
                    let _ = seq;
                }
                _ => return reject(),
            }
        }

        // Conservation ledger: net delta per wire identity.
        let mut net: HashMap<WireId, i64> = HashMap::new();
        for p in &plans {
            match (&p.old, &p.new_claim) {
                (Some(o), Some(n)) if wire_id(o) == wire_id(n) => {
                    *net.entry(wire_id(o)).or_insert(0) +=
                        n.count as i64 - o.count as i64;
                }
                _ => {
                    if let Some(o) = &p.old {
                        *net.entry(wire_id(o)).or_insert(0) -= o.count as i64;
                    }
                    if let Some(n) = &p.new_claim {
                        *net.entry(wire_id(n)).or_insert(0) += n.count as i64;
                    }
                }
            }
        }
        for (id, count, _) in &drop_claims {
            *net.entry(id.clone()).or_insert(0) += count;
        }
        // Creative markers license exactly one identity's exact net.
        let mut marker_map: HashMap<WireId, (i64, MarkerDir)> =
            HashMap::new();
        for (id, count, dir) in &markers {
            if marker_map.insert(id.clone(), (*count, *dir)).is_some() {
                return reject();
            }
        }
        let mut synthetic: Vec<Debit> = Vec::new();
        let mut destroy_allow: HashMap<WireId, i64> = HashMap::new();
        for (id, delta) in &net {
            if *delta == 0 {
                if marker_map.contains_key(id) {
                    return reject();
                }
                continue;
            }
            let licensed = self.gamemode == 1
                && match marker_map.get(id) {
                    Some((count, dir)) => {
                        *count == delta.abs()
                            && match dir {
                                MarkerDir::Create => *delta > 0,
                                MarkerDir::Delete => *delta < 0,
                                MarkerDir::Either => true,
                            }
                    }
                    None => false,
                };
            if !licensed {
                return reject();
            }
            if *delta > 0 {
                // Spec section 8 cap (supervisor deviation fix):
                // one marker licenses at most one max-stack of
                // NET creation; a drag spreading that total
                // over several slots is fine, a spread summing
                // past the cap rejects. Destruction stays
                // bounded by the debit itself.
                if *delta > i64::from(max_stack_size(&id.0)) {
                    return reject();
                }
                // Creation only from the exact catalog template.
                let Some(template) = creative_items()
                    .iter()
                    .find(|t| wire_id(t) == *id)
                else {
                    return reject();
                };
                synthetic.push(Debit {
                    id: id.clone(),
                    remaining: *delta,
                    object: template.clone(),
                    carries_side: false,
                    side_taken: false,
                    used: false,
                });
            } else {
                destroy_allow.insert(id.clone(), -*delta);
            }
        }
        if marker_map.keys().any(|id| !net.contains_key(id)) {
            return reject();
        }

        // Debits (server objects) and credits (claims to satisfy).
        let mut debits: Vec<Debit> = Vec::new();
        let mut credits: Vec<Credit> = Vec::new();
        for (idx, p) in plans.iter_mut().enumerate() {
            let old_c = p.old.clone();
            let new_c = p.new_claim.clone();
            match (&old_c, &new_c) {
                (None, None) => {}
                (Some(o), Some(n)) if wire_id(o) == wire_id(n) => {
                    let delta = n.count as i64 - o.count as i64;
                    if delta < 0 {
                        // Partial debit: remainder (written back
                        // below) keeps bundle/side-data; the credit
                        // side is plain (split_clone_count fresh id,
                        // no bundle).
                        debits.push(Debit {
                            id: wire_id(o),
                            remaining: -delta,
                            object: split_clone_count(o, (-delta) as i32),
                            carries_side: false,
                            side_taken: false,
                            used: false,
                        });
                        p.write = Some(Some(o.clone_count(n.count)));
                    } else if delta > 0 {
                        if self.has_side_data(o) {
                            // Plain items merged into a bundle/
                            // enchanted stack would acquire its
                            // properties (A3 property mint).
                            return reject();
                        }
                        credits.push(Credit {
                            dest: CreditDest::Slot(idx),
                            id: wire_id(o),
                            amount: delta,
                            merge_existing: true,
                            seq: idx,
                        });
                    }
                }
                _ => {
                    if let Some(o) = &p.old {
                        debits.push(Debit {
                            id: wire_id(o),
                            remaining: o.count as i64,
                            object: o.clone(),
                            carries_side: self.has_side_data(o),
                            side_taken: false,
                            used: false,
                        });
                    }
                    match &p.new_claim {
                        Some(n) => credits.push(Credit {
                            dest: CreditDest::Slot(idx),
                            id: wire_id(n),
                            amount: n.count as i64,
                            merge_existing: false,
                            seq: idx,
                        }),
                        None => p.write = Some(None),
                    }
                }
            }
        }
        debits.extend(synthetic);
        for (id, count, seq) in &drop_claims {
            credits.push(Credit {
                dest: CreditDest::Drop,
                id: id.clone(),
                amount: *count,
                merge_existing: false,
                seq: 1000 + seq,
            });
        }
        credits.sort_by_key(|c| c.seq);

        // Assign debits to credits deterministically: plain debits
        // first (packet order), side-data/bundle debits last; a
        // merge-into-existing credit may only consume plain debits.
        let mut drops_out: Vec<(usize, ItemStack)> = Vec::new();
        for credit in &credits {
            let mut candidates: Vec<usize> = debits
                .iter()
                .enumerate()
                .filter(|(_, d)| {
                    d.id == credit.id
                        && d.remaining > 0
                        && !(credit.merge_existing
                            && d.carries_side
                            && !d.side_taken)
                })
                .map(|(i, _)| i)
                .collect();
            candidates
                .sort_by_key(|&i| debits[i].carries_side && !debits[i].side_taken);
            let mut need = credit.amount;
            // (debit, take, side_take, split_identity):
            // split_identity = this debit's stack_id identity
            // is being split (already paid an earlier credit,
            // or a remainder still owes another credit /
            // licensed destruction), so a plain result must
            // not keep the debit object's id -- two resulting
            // stacks sharing one id alias each other's future
            // side-tables (enchant one, both resolve it).
            let mut consumed: Vec<(usize, i64, bool, bool)> =
                Vec::new();
            for i in candidates {
                if need == 0 {
                    break;
                }
                let take = debits[i].remaining.min(need);
                let side_take =
                    debits[i].carries_side && !debits[i].side_taken;
                if side_take {
                    debits[i].side_taken = true;
                }
                debits[i].remaining -= take;
                need -= take;
                let split_identity = debits[i].used
                    || debits[i].remaining > 0;
                debits[i].used = true;
                consumed.push((i, take, side_take, split_identity));
            }
            if need != 0 {
                return reject();
            }
            // Side-data/contents land on exactly one resulting
            // stack, whole: never spread over an assembled credit.
            if consumed.iter().any(|(_, _, side, _)| *side)
                && consumed.len() != 1
            {
                return reject();
            }
            let result = if consumed.len() == 1 {
                let (i, _, side_take, split_identity) = consumed[0];
                let mut obj =
                    debits[i].object.clone_count(credit.amount as i32);
                // Plain part of a side-data debit (contents
                // already assigned to an earlier credit) or
                // any split-identity plain part gets a fresh
                // id. A side_take result keeps the debit id
                // even with a remainder owing: the container
                // write-back / cleanup purge keys on that id.
                if !side_take
                    && (debits[i].carries_side || split_identity)
                {
                    obj.bundle = None;
                    obj.stack_id = new_stack_id();
                }
                obj
            } else {
                let mut obj = debits[consumed[0].0]
                    .object
                    .clone_count(credit.amount as i32);
                obj.bundle = None;
                obj.stack_id = new_stack_id();
                obj
            };
            // Creative creation debits the exact catalog
            // template (id 0): the credited / dropped stack
            // is real and must not keep the sentinel.
            // (A real debit id is untouched: side-data
            // transfer keys on it.)
            let mut result = result;
            if result.stack_id == 0 {
                result.stack_id = new_stack_id();
            }
            match credit.dest {
                CreditDest::Drop => drops_out.push((credit.seq, result)),
                CreditDest::Slot(idx) => {
                    let write_val = if credit.merge_existing {
                        // Existing plain stack grows; consumed plain
                        // debits are discarded.
                        let old = plans[idx].old.as_ref().unwrap();
                        let new = plans[idx].new_claim.as_ref().unwrap();
                        old.clone_count(new.count)
                    } else {
                        result
                    };
                    plans[idx].write = Some(Some(write_val));
                }
            }
        }
        // Leftover debits only as licensed creative destruction.
        let mut cleanup_ids: Vec<i64> = Vec::new();
        let mut leftover: HashMap<WireId, i64> = HashMap::new();
        for d in &debits {
            if d.remaining > 0 {
                *leftover.entry(d.id.clone()).or_insert(0) += d.remaining;
                if d.carries_side && !d.side_taken {
                    cleanup_ids.push(d.object.stack_id);
                }
            }
        }
        if leftover != destroy_allow {
            return reject();
        }

        // Atomic apply across both sides, pre-validated
        // instead of snapshot-restored: this used to clone
        // the WHOLE Inventory (every cell plus the four
        // side-table maps) and the container view on every
        // packet that reached apply, only to roll back if a
        // write failed. A write can fail in exactly two
        // ways, both decidable before any mutation and
        // neither changed by an earlier write (no write
        // shrinks a slot vec -- an empty offhand vec only
        // grows -- and duplicate locations already
        // rejected above): a player slot with no backing
        // cell (truncated vec; `slot_in_range`, the same
        // check `set_ref` runs first) or a live result the
        // slot type rejects (`slot_accepts`, mirroring
        // `set_ref`'s armor/offhand gate; a partial-debit
        // remainder in a grandfathered wrong-type slot is
        // the case the credit-only plan check above does
        // not cover), and a container index past the view
        // (unreachable: bounded when the plan was made,
        // the view never resizes). Rejecting here is the
        // same zero-mutation verdict the rollback produced.
        for p in &plans {
            if let Some(result) = &p.write {
                let ok = match p.slot {
                    Loc::Player(r) => self.slot_in_range(r)
                        && result.as_ref().map_or(true, |s| {
                            s.count <= 0
                                || self.slot_accepts(r, s)
                        }),
                    Loc::Container(idx) => container_slots
                        .as_ref()
                        .map_or(false, |v| idx < v.len()),
                };
                if !ok {
                    return reject();
                }
            }
        }
        let mut wrote = false;
        let mut container_writes: Vec<usize> = Vec::new();
        for p in plans {
            if let Some(result) = p.write {
                let ok = match p.slot {
                    Loc::Player(r) => {
                        let ok = self.set_ref(r, result);
                        wrote |= ok;
                        ok
                    }
                    Loc::Container(idx) => match container_slots
                        .as_deref_mut()
                        .and_then(|v| v.get_mut(idx))
                    {
                        Some(cell) => {
                            // Container cells bypass
                            // `set_ref`'s fresh id: a
                            // template remainder / merged
                            // template cell must not stay
                            // on the id-0 sentinel.
                            *cell = result
                                .filter(|st| st.count > 0)
                                .map(|mut st| {
                                    if st.stack_id == 0 {
                                        st.stack_id =
                                            new_stack_id();
                                    }
                                    st
                                });
                            container_writes.push(idx);
                            true
                        }
                        None => false,
                    },
                };
                if !ok {
                    // Unreachable after the pre-validation
                    // above (same predicates `set_ref` and
                    // the container index check use); if it
                    // ever fires, earlier writes already
                    // landed, so reject loudly rather than
                    // claim a clean apply.
                    return reject();
                }
            }
        }
        for sid in cleanup_ids {
            self.purge_side_data_id(sid);
        }
        if wrote {
            self.held_dirty = true;
        }
        drops_out.sort_by_key(|(seq, _)| *seq);
        LegacyContainerOutcome {
            drops: drops_out.into_iter().map(|(_, s)| s).collect(),
            valid: true,
            container_writes,
        }
    }

    /// Dispatch a parsed InventoryTransaction like Python
    /// `handle_inventory_transaction`, minus the world interaction:
    /// use-item/use-on-entity/release are reported for the server.
    pub fn apply_inventory_transaction(
        &mut self,
        tx: &InventoryTransaction,
        current_window_id: Option<i64>,
    ) -> TransactionOutcome {
        match tx.transaction_type {
            0 => {
                let out = self.apply_legacy_actions(&tx.actions, current_window_id);
                TransactionOutcome::Normal {
                    drops: out.drops,
                    valid: out.valid,
                    send_response: tx.request_id != 0,
                    container_writes: Vec::new(),
                }
            }
            1 => TransactionOutcome::Mismatch, // resync
            2 => TransactionOutcome::UseItem,
            3 => {
                if let Some(packets::TransactionData::UseOnEntity(d)) = &tx.data {
                    if (0..=8).contains(&d.hotbar_slot) {
                        self.selected_slot = d.hotbar_slot as usize;
                    }
                }
                TransactionOutcome::UseOnEntity {
                    send_response: tx.request_id != 0,
                }
            }
            4 => {
                if let Some(packets::TransactionData::Release(d)) = &tx.data {
                    if (0..=8).contains(&d.hotbar_slot) {
                        self.selected_slot = d.hotbar_slot as usize;
                    }
                }
                TransactionOutcome::Release
            }
            _ => TransactionOutcome::Mismatch,
        }
    }

    /// [`Self::apply_inventory_transaction`] with an open
    /// container view: type 0 validates/applies the WHOLE
    /// packet (player + container) in one ledger -- the only
    /// entry the server container branch may use (see the
    /// SERVER OWED contract on
    /// [`Self::apply_legacy_actions_with_container`]); types
    /// 1-4 do not touch container slots and delegate unchanged.
    /// `Normal.container_writes` carries the write-back list;
    /// `Normal.valid` MUST gate the response result and any
    /// write-back/drop (false = failure response + resync
    /// both sides, nothing applied).
    pub fn apply_inventory_transaction_with_container(
        &mut self,
        tx: &InventoryTransaction,
        container: LegacyContainer<'_>,
    ) -> TransactionOutcome {
        if tx.transaction_type != 0 {
            return self.apply_inventory_transaction(tx, None);
        }
        let out = self.apply_legacy_actions_with_container(
            &tx.actions, None, container);
        TransactionOutcome::Normal {
            drops: out.drops,
            valid: out.valid,
            send_response: tx.request_id != 0,
            container_writes: out.container_writes,
        }
    }
}

fn padded(stacks: &[Option<ItemStack>], len: usize) -> Vec<Option<ItemStack>> {
    let mut out: Vec<Option<ItemStack>> = stacks.iter().take(len).cloned().collect();
    out.resize(len, None);
    out
}

/// Result of applying one ItemStackRequest.
#[derive(Clone, Debug)]
pub struct StackRequestOutcome {
    /// ItemStackResponse entry (result 0, final slot infos).
    pub response: StackResponseEntry,
    pub touched: Vec<(u8, u8)>,
    /// Per-action tolerance notes (skipped/replaced/swapped...).
    pub notes: Vec<String>,
    /// (stack, randomly) the server should spawn as item entities.
    pub drops: Vec<(ItemStack, bool)>,
    pub held_dirty: bool,
}

#[derive(Clone, Debug, Default)]
pub struct LegacyOutcome {
    pub drops: Vec<ItemStack>,
    pub valid: bool,
}

/// Open-container view handed to
/// [`Inventory::apply_legacy_actions_with_container`] for one
/// whole legacy transaction. `window_id` must be 1..=99 (the
/// server allocator cycle) or the packet rejects. `slots` is
/// the server's `container_view` (wire slot = index, `None` =
/// empty; an addressed non-positive stack rejects); it is
/// mutated in place only on success. `take_only` is empty or
/// view-length (result slots: debits/restatements only,
/// credits reject). `accepts` optionally restricts credits per
/// slot (fuel / ingredient / lapis tables); `None` accepts any
/// identity the ledger + bounds already allow.
pub struct LegacyContainer<'a> {
    pub window_id: i64,
    pub slots: &'a mut [Option<ItemStack>],
    pub take_only: &'a [bool],
    pub accepts: Option<&'a dyn Fn(usize, &ItemStack) -> bool>,
}

/// Result of a whole-transaction legacy apply with a container
/// view. `container_writes` is empty on rejection (view
/// untouched) and lists the changed view indices on success,
/// in packet order, for server write-back.
#[derive(Clone, Debug, Default)]
pub struct LegacyContainerOutcome {
    pub drops: Vec<ItemStack>,
    pub valid: bool,
    pub container_writes: Vec<usize>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum TransactionOutcome {
    Normal {
        drops: Vec<ItemStack>,
        valid: bool,
        send_response: bool,
        /// Changed open-container view indices (empty unless
        /// applied via the with-container entry; write back
        /// exactly these, only when `valid`).
        container_writes: Vec<usize>,
    },
    /// Inventory mismatch: server resyncs.
    Mismatch,
    /// Server handles block placement / item use from tx.data.
    UseItem,
    UseOnEntity {
        send_response: bool,
    },
    Release,
}

/// Python `_describe_stack_action` (for server logging).
pub fn describe_stack_action(action: &StackAction) -> String {
    let name = packets::stack_action_name(action.raw_type());
    match action {
        StackAction::Move { count, src, dst, .. } => format!(
            "{} x{} {} -> {}",
            name,
            count,
            container_label(src.container_id, src.slot, Some(src.stack_id)),
            container_label(dst.container_id, dst.slot, Some(dst.stack_id))
        ),
        StackAction::Swap { src, dst } => format!(
            "{} {} <-> {}",
            name,
            container_label(src.container_id, src.slot, Some(src.stack_id)),
            container_label(dst.container_id, dst.slot, Some(dst.stack_id))
        ),
        StackAction::Drop {
            count,
            src,
            randomly,
        } => format!(
            "{} x{} {} randomly={}",
            name,
            count,
            container_label(src.container_id, src.slot, Some(src.stack_id)),
            randomly
        ),
        StackAction::Destroy { count, src, .. } => format!(
            "{} x{} {}",
            name,
            count,
            container_label(src.container_id, src.slot, Some(src.stack_id))
        ),
        StackAction::CreativeCreate {
            entry_id,
            repetitions,
        } => {
            let item = creative_catalog_entry(*entry_id)
                .map(|e| e.name)
                .unwrap_or("?");
            format!(
                "{} entry={} ({}) repetitions={}",
                name, entry_id, item, repetitions
            )
        }
        StackAction::MineBlock {
            hotbar_slot,
            durability,
            stack_id,
        } => format!(
            "{} hotbar={} durability={} stack#{}",
            name, hotbar_slot, durability, stack_id
        ),
        StackAction::Noop { .. } => name.to_string(),
    }
}


// ---------------------------------------------------------------------------
// Stack split + mending/XP helpers. (Dead `merge_stacks`/
// `merge_stacks_nbt` deleted in supervisor-C audit: no live
// caller -- live merging is add_to_inventory / stack-request
// Move above, with bundle+side-data guards there. Their
// velors bundle-fraction room arithmetic was not wired in.)
// ---------------------------------------------------------------------------

/// Split `amount` off a stack (fresh stack id for the taken
/// part; nbt/block form kept). Bundle: partial split leaves
/// `BundleData.items` with the original, taken part gets none
/// (never duplicate); whole-stack split moves the bundle to
/// the taken part and clears the emptied original (never drop
/// it). Free function: damage/enchantment side-tables are not
/// touched -- they stay keyed to the original stack_id, so a
/// whole-stack split caller must transfer them (split state,
/// see `Inventory::damage`).
pub fn split_stack(stack: &mut ItemStack, amount: i32)
    -> Option<ItemStack>
{
    if amount <= 0 || stack.count <= 0 { return None; }
    let whole = amount >= stack.count;
    let taken = amount.min(stack.count);
    stack.count -= taken;
    if !whole && stack.stack_id == 0 {
        // Partial-split remainder of a template stays
        // live (bundle contents included): it must not
        // retain the id-0 sentinel while the taken part
        // gets a fresh id below. Key-0 side-data
        // belongs to no stack, so nothing is lost; a
        // real id stays put for its side-tables.
        stack.stack_id = new_stack_id();
    }
    let mut part = stack.clone_count(taken);
    if whole {
        // Whole take: the taken part IS the stack now, so
        // it keeps the identity (damage/enchantment
        // side-tables are keyed by stack_id; minting a
        // fresh id here orphaned them, unlike
        // `split_clone_count`'s whole clone). An id-0
        // template takes a fresh id (key-0 side-data
        // belongs to no stack). The emptied remainder
        // must not keep aliasing that identity, so it
        // gets its own fresh id as a count-0 ghost.
        if part.stack_id == 0 {
            part.stack_id = new_stack_id();
        }
        stack.stack_id = new_stack_id();
        part.bundle = stack.bundle.take();
    } else {
        part.stack_id = new_stack_id();
        part.bundle = None;
    }
    Some(part)
}

/// Mending: XP orb value repairs 2 durability per XP point on one
/// randomly chosen damaged mending item (caller picks); leftover XP
/// goes to the player. Returns (durability_repaired, xp_leftover).
/// Delegates to `gameplay::mending_repair` (single owner of the
/// enchant arithmetic); inputs clamp to its i32 range, far above
/// any real damage/XP-orb value.
pub fn mending_repair(damage: i64, xp: i64) -> (i64, i64) {
    let (repaired, _consumed, leftover) = gameplay::mending_repair(
        damage.clamp(0, i64::from(i32::MAX / 2)) as i32,
        xp.clamp(0, i64::from(i32::MAX / 2)) as i32,
    );
    (i64::from(repaired), i64::from(leftover))
}

/// XP orb merge/pickup values: orb denominations vanilla splits
/// into (Velors `ExperienceOrb.getExperienceValue`, level::removal).
pub fn xp_orb_split(total: i64) -> Vec<i64> {
    velors_world::level::removal::bedrock_orb_split(total)
}

/// Total XP points needed to reach `level` from 0 (vanilla
/// curve). Delegates to `packets::xp_total_for_level`, the
/// single owner server/commands already use (exact i128,
/// saturating at i64::MAX): the local saturating-i64 copy
/// overflowed its `9*l*l` intermediate long before the
/// total itself left i64 range, so it plateaued near
/// i64::MAX/2, then fell as the `325*l` term kept growing
/// (2220 at i64::MAX) -- not the monotone cap its comment
/// claimed, and `xp_deduct_levels` at a huge total read a
/// level span billions of points too small.
pub fn xp_total_for_level(level: i64) -> i64 {
    packets::xp_total_for_level(level)
}
/// XP points from `level` to `level + 1`.
pub fn xp_for_next_level(level: i64) -> i64 {
    xp_total_for_level(level.saturating_add(1))
        .saturating_sub(xp_total_for_level(level))
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_071_stacks {
    use super::*;
    #[test]
    fn merge_split_mending_xp() {
        // Live merge path (add_to_inventory), not the deleted
        // dead merge_stacks: 60 + 10 stone fills to 64, 6 left.
        let mut inv = Inventory::new(0);
        inv.inventory[0] = Some(ItemStack::new("minecraft:stone", 60, 0));
        assert_eq!(
            inv.add_to_inventory(&ItemStack::new("minecraft:stone", 10, 0)),
            0);
        assert_eq!(inv.inventory[0].as_ref().unwrap().count, 64);
        assert_eq!(inv.inventory[1].as_ref().unwrap().count, 6);
        let mut eggs = ItemStack::new("minecraft:egg", 16, 0);
        let taken = split_stack(&mut eggs, 5).unwrap();
        assert_eq!((eggs.count, taken.count), (11, 5));
        assert_eq!(mending_repair(10, 3), (6, 0));
        assert_eq!(mending_repair(3, 10), (3, 8));
        assert_eq!(xp_orb_split(10), vec![7, 3]);
        assert_eq!(xp_total_for_level(16), 352);
        assert_eq!(xp_total_for_level(30), 1395);
        assert_eq!(xp_for_next_level(0), 7);
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_inventory_tick_w11 {
    use super::*;
    #[test]
    fn pickup_pop_time_ticks_down_and_expires() {
        let mut inv = Inventory::new(0);
        assert_eq!(
            inv.add_to_inventory(
                &ItemStack::new("minecraft:stone", 10, 0)), 0);
        let id = inv.inventory[0].as_ref().unwrap().stack_id;
        assert_ne!(id, 0);
        assert_eq!(inv.pop_time.get(&id), Some(&5));
        // Merge target re-pops to 5 (Velors pickup), no second cell.
        inv.tick_inventory_items();
        inv.tick_inventory_items();
        assert_eq!(inv.pop_time.get(&id), Some(&3));
        assert_eq!(
            inv.add_to_inventory(
                &ItemStack::new("minecraft:stone", 1, 0)), 0);
        assert_eq!(inv.pop_time.get(&id), Some(&5));
        for expect in [4, 3, 2, 1] {
            inv.tick_inventory_items();
            assert_eq!(inv.pop_time.get(&id), Some(&expect));
        }
        inv.tick_inventory_items();
        assert_eq!(inv.pop_time.get(&id), None);
        // Expired: further ticks keep it absent, never negative.
        inv.tick_inventory_items();
        assert_eq!(inv.pop_time.get(&id), None);
    }
    #[test]
    fn equipment_and_dispatch_scan_order() {
        let mut inv = Inventory::new(0);
        inv.selected_slot = 2;
        let mut map = ItemStack::new("minecraft:filled_map", 1, 0);
        map.stack_id = new_stack_id();
        let map_id = map.stack_id;
        inv.inventory[2] = Some(map);
        inv.pop_time.insert(map_id, 2);
        let mut helm = ItemStack::new("minecraft:iron_helmet", 1, 0);
        helm.stack_id = new_stack_id();
        let helm_id = helm.stack_id;
        inv.armor[0] = Some(helm);
        inv.pop_time.insert(helm_id, 1);
        let seen = inv.tick_inventory_items();
        assert_eq!(seen.len(), 2);
        assert_eq!(seen[0].0, "minecraft:filled_map");
        assert_eq!(seen[0].1, Some(2));
        assert_eq!(seen[0].2,
            Some(velors_core::equipment_slot::EquipmentSlot::MainHand));
        assert_eq!(seen[1].0, "minecraft:iron_helmet");
        assert_eq!(seen[1].1, None);
        assert_eq!(seen[1].2,
            Some(velors_core::equipment_slot::EquipmentSlot::Head));
        assert_eq!(inv.pop_time.get(&map_id), Some(&1));
        assert_eq!(inv.pop_time.get(&helm_id), None);
    }
    #[test]
    fn tick_pop_time_alias_ghost_and_zero_entry() {
        // Alias copies sharing one id tick independently and
        // the last cell in scan order owns the final entry:
        // a ghost alias after the live cell never decrements,
        // so the entry stays 5 (not the live cell's 4).
        let mut inv = Inventory::new(0);
        let mut live = ItemStack::new("minecraft:stone", 1, 0);
        live.stack_id = new_stack_id();
        let id = live.stack_id;
        let mut ghost = live.clone();
        ghost.count = 0;
        inv.inventory[0] = Some(live);
        inv.inventory[1] = Some(ghost);
        inv.pop_time.insert(id, 5);
        // A present 0 entry is dropped by the tick even
        // though its value never changes.
        let mut helm = ItemStack::new("minecraft:iron_helmet", 1, 0);
        helm.stack_id = new_stack_id();
        let helm_id = helm.stack_id;
        inv.armor[0] = Some(helm);
        inv.pop_time.insert(helm_id, 0);
        inv.tick_inventory_items();
        assert_eq!(inv.pop_time.get(&id), Some(&5));
        assert_eq!(inv.pop_time.get(&helm_id), None);
        // Once the ghost alias is gone the live cell counts
        // down normally again.
        inv.inventory[1] = None;
        inv.tick_inventory_items();
        assert_eq!(inv.pop_time.get(&id), Some(&4));
    }
    #[test]
    fn pop_time_follows_set_ref_and_dies_on_purge() {
        let mut inv = Inventory::new(0);
        inv.add_to_inventory(&ItemStack::new("minecraft:dirt", 3, 0));
        let stack = inv.inventory[0].clone().unwrap();
        assert!(inv.set_ref(SlotRef::Inventory(5), Some(stack)));
        let moved = inv.inventory[5].as_ref().unwrap().stack_id;
        assert_eq!(inv.pop_time.get(&moved), Some(&5));
        assert_eq!(inv.pop_time.len(), 1);
        let gone = inv.inventory[5].take().unwrap();
        inv.purge_side_data(&gone);
        assert!(inv.pop_time.is_empty());
    }
    #[test]
    fn pop_time_follows_damage_ref_reid() {
        // Wear re-ids the stack (damage_ref manual transfer);
        // pop_time must move to the fresh id, not orphan
        // under the old one.
        let mut inv = Inventory::new(0);
        inv.add_to_inventory(
            &ItemStack::new("minecraft:iron_pickaxe", 1, 0));
        let old = inv.inventory[0].as_ref().unwrap().stack_id;
        assert_eq!(inv.pop_time.get(&old), Some(&5));
        assert!(!inv.damage_ref(SlotRef::Inventory(0), 1));
        let new = inv.inventory[0].as_ref().unwrap().stack_id;
        assert_ne!(new, old);
        assert_eq!(inv.pop_time.get(&new), Some(&5));
        assert_eq!(inv.pop_time.get(&old), None);
        assert_eq!(inv.pop_time.len(), 1);
        // Alias copy sharing the id keeps its entry; the
        // worn stack's fresh id gets a clone.
        inv.inventory[1] = inv.inventory[0].clone();
        assert!(!inv.damage_ref(SlotRef::Inventory(0), 1));
        let newer = inv.inventory[0].as_ref().unwrap().stack_id;
        assert_ne!(newer, new);
        assert_eq!(inv.pop_time.get(&newer), Some(&5));
        assert_eq!(inv.pop_time.get(&new), Some(&5));
        assert_eq!(inv.pop_time.len(), 2);
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests {
    use super::*;

    fn info(container_id: u8, slot: u8) -> SlotInfo {
        SlotInfo {
            container_id,
            slot,
            stack_id: 0,
            dynamic_id: None,
        }
    }
    fn req(actions: Vec<StackAction>) -> StackRequest {
        StackRequest {
            request_id: -7,
            actions,
            filter_strings: vec![],
            filter_cause: 0,
        }
    }
    fn creative_pick(entry: u64, dst: SlotInfo, count: u8) -> Vec<StackAction> {
        vec![
            StackAction::CreativeCreate {
                entry_id: entry,
                repetitions: 1,
            },
            StackAction::Move {
                raw_type: 0,
                count,
                src: info(CONTAINER_CREATED_OUTPUT, CREATED_OUTPUT_SLOT),
                dst,
            },
        ]
    }

    #[test]
    fn item_helpers() {
        assert_eq!(max_stack_size("minecraft:diamond_sword"), 1);
        assert_eq!(max_stack_size("minecraft:egg"), 16);
        assert_eq!(max_stack_size("minecraft:stone"), 64);
        assert_eq!(
            item_to_block_name("minecraft:wheat_seeds").as_deref(),
            Some("minecraft:wheat")
        );
        assert_eq!(
            item_to_block_name("minecraft:oak_sign").as_deref(),
            Some("minecraft:standing_sign")
        );
        assert!(is_placeable_item("minecraft:stone"));
        assert!(!is_placeable_item("minecraft:diamond_sword"));
        assert!(!is_placeable_item("minecraft:air"));
        assert!(is_block_item("minecraft:stone"));
        assert!(!is_block_item("minecraft:redstone"));
        assert_ne!(block_runtime_id_for_item("minecraft:stone"), 0);
        assert_eq!(max_durability("minecraft:diamond_pickaxe"), 1561);
        assert_eq!(max_durability("minecraft:iron_chestplate"), 240);
        // Bare names resolve like namespaced ones (shield was 0).
        assert_eq!(max_durability("minecraft:shield"), 336);
        assert_eq!(max_durability("shield"), 336);
        assert_eq!(max_durability("bow"), 384);
        assert_eq!(max_durability("elytra"), 432);
        assert_eq!(armor_info("minecraft:diamond_helmet"), Some((0, 3)));
    }

    #[test]
    fn creative_list_matches_packets() {
        let list = creative_content_list();
        assert!(list.len() > 1000);
        assert!(!in_creative("minecraft:air"));
        assert!(in_creative("minecraft:diamond"));
        let entry = creative_entry_id("minecraft:diamond").unwrap();
        assert_eq!(packets::creative_item(entry).unwrap().name, "minecraft:diamond");
        assert_eq!(packets::creative_item(entry).unwrap().count, 64);
    }

    #[test]
    fn container_slot_mapping_absolute() {
        // Final Python fix: inventory/hotbar/combined slots are absolute.
        assert_eq!(resolve_slot(CONTAINER_INVENTORY, 9), Some(SlotRef::Inventory(9)));
        assert_eq!(resolve_slot(CONTAINER_HOTBAR, 35), Some(SlotRef::Inventory(35)));
        assert_eq!(resolve_slot(CONTAINER_COMBINED, 0), Some(SlotRef::Inventory(0)));
        assert_eq!(resolve_slot(CONTAINER_INVENTORY, 36), None);
        assert_eq!(resolve_slot(CONTAINER_ARMOR, 3), Some(SlotRef::Armor(3)));
        assert_eq!(resolve_slot(CONTAINER_OFFHAND, 0), Some(SlotRef::Offhand));
        assert_eq!(resolve_slot(CONTAINER_CRAFTING_INPUT, 28), Some(SlotRef::Crafting(0)));
        assert_eq!(resolve_slot(CONTAINER_CRAFTING_INPUT, 35), Some(SlotRef::Crafting(3)));
        assert_eq!(resolve_slot(CONTAINER_CURSOR, 0), Some(SlotRef::Cursor));
        assert_eq!(
            resolve_slot(CONTAINER_CREATED_OUTPUT, CREATED_OUTPUT_SLOT),
            Some(SlotRef::Created)
        );
        assert_eq!(resolve_slot(15, 0), Some(SlotRef::Created)); // recipe grid
        assert_eq!(resolve_slot(30, 0), None); // shulker box: unresolvable
    }

    #[test]
    fn creative_tap_to_hotbar() {
        let mut inv = Inventory::new(1);
        let entry = creative_entry_id("minecraft:diamond_block").unwrap();
        let out = inv.apply_stack_request(&req(creative_pick(
            entry,
            info(CONTAINER_HOTBAR, 3),
            64,
        )));
        let held = inv.inventory[3].as_ref().unwrap();
        assert_eq!(held.name, "minecraft:diamond_block");
        assert_eq!(held.count, 64);
        assert_eq!(inv.selected_slot, 3, "tap-to-hotbar selects the slot");
        assert!(inv.created_item.is_none(), "staged item discarded after take");
        // Response confirms hotbar/3, never created_output.
        assert_eq!(out.response.result, 0);
        assert_eq!(out.response.request_id, -7);
        assert!(out
            .response
            .containers
            .iter()
            .all(|c| c.container_id != CONTAINER_CREATED_OUTPUT));
        let hotbar = out
            .response
            .containers
            .iter()
            .find(|c| c.container_id == CONTAINER_HOTBAR)
            .unwrap();
        assert_eq!(hotbar.slots[0].slot, 3);
        assert_eq!(hotbar.slots[0].count, 64);
        assert_ne!(hotbar.slots[0].stack_id, 0);
    }

    #[test]
    fn creative_cursor_then_close_rescue() {
        let mut inv = Inventory::new(1);
        inv.selected_slot = 2;
        let entry = creative_entry_id("minecraft:golden_apple").unwrap();
        // create + take to cursor
        inv.apply_stack_request(&req(creative_pick(
            entry,
            info(CONTAINER_CURSOR, 0),
            64,
        )));
        assert_eq!(inv.cursor.as_ref().unwrap().name, "minecraft:golden_apple");
        // close: cursor returns preferring the selected slot
        let drops = inv.return_cursor_and_crafting();
        assert!(drops.is_empty());
        assert!(inv.cursor.is_none());
        assert_eq!(
            inv.inventory[2].as_ref().unwrap().name,
            "minecraft:golden_apple"
        );
        // create only, then close: staged item is delivered, not deleted
        inv.apply_stack_request(&req(vec![StackAction::CreativeCreate {
            entry_id: creative_entry_id("minecraft:emerald").unwrap(),
            repetitions: 1,
        }]));
        assert!(inv.created_item.is_some());
        let drops = inv.return_cursor_and_crafting();
        assert!(drops.is_empty());
        assert!(inv.created_item.is_none());
        assert_eq!(inv.count_item("minecraft:emerald"), 64);
    }

    #[test]
    fn creative_replace_occupied() {
        let mut inv = Inventory::new(1);
        inv.inventory[0] = Some(ItemStack::new("minecraft:dirt", 12, 0));
        let entry = creative_entry_id("minecraft:diamond_sword").unwrap();
        let out = inv.apply_stack_request(&req(creative_pick(
            entry,
            info(CONTAINER_COMBINED, 0),
            1,
        )));
        let slot = inv.inventory[0].as_ref().unwrap();
        assert_eq!(slot.name, "minecraft:diamond_sword");
        assert_eq!(slot.count, 1);
        assert!(out.notes.iter().any(|n| n.contains("creative replace")));
        assert_eq!(inv.count_item("minecraft:dirt"), 0);
    }

    #[test]
    fn stack_merge_split_swap_drop_destroy() {
        let mut inv = Inventory::new(0);
        inv.inventory[0] = Some(ItemStack::new("minecraft:stone", 64, 0));
        inv.inventory[1] = Some(ItemStack::new("minecraft:stone", 10, 0));
        // take half of slot0 to cursor (split)
        inv.apply_stack_request(&req(vec![StackAction::Move {
            raw_type: 0,
            count: 32,
            src: info(CONTAINER_HOTBAR, 0),
            dst: info(CONTAINER_CURSOR, 0),
        }]));
        assert_eq!(inv.inventory[0].as_ref().unwrap().count, 32);
        assert_eq!(inv.cursor.as_ref().unwrap().count, 32);
        // place cursor onto slot1: merges, capped at 64, remainder stays
        inv.apply_stack_request(&req(vec![StackAction::Move {
            raw_type: 1,
            count: 32,
            src: info(CONTAINER_CURSOR, 0),
            dst: info(CONTAINER_INVENTORY, 1),
        }]));
        assert_eq!(inv.inventory[1].as_ref().unwrap().count, 42);
        assert!(inv.cursor.is_none());
        // swap slot0/slot1
        inv.apply_stack_request(&req(vec![StackAction::Swap {
            src: info(CONTAINER_HOTBAR, 0),
            dst: info(CONTAINER_HOTBAR, 1),
        }]));
        assert_eq!(inv.inventory[0].as_ref().unwrap().count, 42);
        assert_eq!(inv.inventory[1].as_ref().unwrap().count, 32);
        // drop 5 from slot0, destroy 2 from slot1, consume rest of slot1
        let out = inv.apply_stack_request(&req(vec![
            StackAction::Drop {
                count: 5,
                src: info(CONTAINER_HOTBAR, 0),
                randomly: false,
            },
            StackAction::Destroy {
                raw_type: 4,
                count: 2,
                src: info(CONTAINER_HOTBAR, 1),
            },
            StackAction::Destroy {
                raw_type: 5,
                count: 99,
                src: info(CONTAINER_HOTBAR, 1),
            },
        ]));
        assert_eq!(out.drops.len(), 1);
        assert_eq!(out.drops[0].0.count, 5);
        assert_eq!(inv.inventory[0].as_ref().unwrap().count, 37);
        assert!(inv.inventory[1].is_none());
        // impossible action is skipped, not fatal
        let out = inv.apply_stack_request(&req(vec![StackAction::Move {
            raw_type: 0,
            count: 1,
            src: info(CONTAINER_HOTBAR, 8),
            dst: info(CONTAINER_CURSOR, 0),
        }]));
        assert_eq!(out.response.result, 0);
        assert!(!out.notes.is_empty());
    }

    #[test]
    fn add_to_inventory_merge_then_empty() {
        let mut inv = Inventory::new(0);
        inv.inventory[5] = Some(ItemStack::new("minecraft:stone", 60, 0));
        let leftover = inv.add_to_inventory(&ItemStack::new("minecraft:stone", 100, 0));
        assert_eq!(leftover, 0);
        assert_eq!(inv.inventory[5].as_ref().unwrap().count, 64);
        assert_eq!(inv.inventory[0].as_ref().unwrap().count, 64);
        assert_eq!(inv.inventory[1].as_ref().unwrap().count, 32);
        // full inventory -> leftover
        for i in 0..36 {
            inv.inventory[i] = Some(ItemStack::new("minecraft:dirt", 64, 0));
        }
        assert_eq!(
            inv.add_to_inventory(&ItemStack::new("minecraft:stone", 10, 0)),
            10
        );
    }

    #[test]
    fn legacy_transaction_rejects_mint_and_accepts_balanced() {
        // Security regression (P0): this test previously enshrined
        // survival minting via legacy type-0. It now asserts the
        // opposite -- rejection with zero mutation/drops -- plus
        // honest balanced moves still working. Not a weakening:
        // the old assertions were the vulnerability.
        let action = |source, window, flags, slot, old, new| InventoryAction {
            source,
            window,
            flags,
            slot,
            old_item: old,
            new_item: new,
        };
        let stack = |name: &str, count: i32| {
            Some(ItemStack::new(name.to_string(), count, 0))
        };
        let mut inv = Inventory::new(0);
        // Mint packet: slot + cursor creation, forged drop,
        // creative marker in survival. All rejected atomically.
        let out = inv.apply_legacy_actions(
            &[
                action(0, Some(0), None, 4, None,
                       stack("minecraft:apple", 3)),
                action(0, Some(124), None, 0, None,
                       stack("minecraft:stone", 1)),
                action(2, None, Some(0), 0,
                       stack("minecraft:dirt", 2), None),
                action(3, None, None, 0, None, None),
            ],
            None,
        );
        assert!(!out.valid);
        assert!(out.drops.is_empty());
        assert!(inv.inventory[4].is_none());
        assert!(inv.cursor.is_none());
        // Morph dirt -> diamond and count inflation reject.
        inv.inventory[4] = stack("minecraft:dirt", 64);
        let morph = [
            action(0, Some(0), None, 4, stack("minecraft:dirt", 64),
                   stack("minecraft:diamond_block", 64)),
        ];
        assert!(!inv.apply_legacy_actions(&morph, None).valid);
        assert_eq!(inv.inventory[4].as_ref().unwrap().name,
                   "minecraft:dirt");
        // Balanced pickup slot -> cursor accepts (claimed stack
        // ids are ignored); replaying it then rejects.
        inv.inventory[4] = stack("minecraft:apple", 3);
        let pickup = [
            action(0, Some(0), None, 4, stack("minecraft:apple", 3),
                   None),
            action(0, Some(124), None, 0, None,
                   stack("minecraft:apple", 3)),
        ];
        let out = inv.apply_legacy_actions(&pickup, None);
        assert!(out.valid && out.drops.is_empty());
        assert!(inv.inventory[4].is_none());
        assert_eq!(inv.cursor.as_ref().unwrap().count, 3);
        assert!(!inv.apply_legacy_actions(&pickup, None).valid);
        assert_eq!(inv.cursor.as_ref().unwrap().count, 3);
        // Paid drop-one accepts; the drop is the debited stack.
        let drop_one = [
            action(0, Some(124), None, 0, stack("minecraft:apple", 3),
                   stack("minecraft:apple", 2)),
            action(2, None, Some(0), 0, stack("minecraft:apple", 1),
                   None),
        ];
        let out = inv.apply_legacy_actions(&drop_one, None);
        assert!(out.valid);
        assert_eq!(out.drops.len(), 1);
        assert_eq!(out.drops[0].name, "minecraft:apple");
        assert_eq!(inv.cursor.as_ref().unwrap().count, 2);
        // Enchanted sword + filled bundle move whole: side-data /
        // contents preserved exactly once, from the server stack.
        let mut inv = Inventory::new(0);
        let sword = ItemStack::new("minecraft:diamond_sword", 1, 0);
        inv.enchantments.insert(
            sword.stack_id, vec![("sharpness".into(), 5)]);
        inv.inventory[0] = Some(sword);
        let mut bundle = ItemStack::new("minecraft:bundle", 1, 0);
        bundle.bundle = Some(Box::new(packets::BundleData {
            items: vec![ItemStack::new("minecraft:stone", 3, 0)],
            selected: 0,
        }));
        inv.inventory[1] = Some(bundle);
        let out = inv.apply_legacy_actions(
            &[
                action(0, Some(0), None, 0,
                       stack("minecraft:diamond_sword", 1), None),
                action(0, Some(0), None, 5, None,
                       stack("minecraft:diamond_sword", 1)),
                action(0, Some(0), None, 1,
                       stack("minecraft:bundle", 1), None),
                action(0, Some(0), None, 6, None,
                       stack("minecraft:bundle", 1)),
            ],
            None,
        );
        assert!(out.valid);
        let moved = inv.inventory[5].as_ref().unwrap();
        assert_eq!(
            gameplay::enchant_level(&inv.enchantments_of(moved),
                                    "sharpness"),
            5
        );
        assert_eq!(
            inv.inventory[6].as_ref().unwrap().bundle_items()[0].count,
            3
        );
        // Creative: exact-count catalog marker licenses creation;
        // marker in survival (above) and wrong count reject.
        let mut inv = Inventory::new(1);
        let create = [
            action(3, None, None, 0, None,
                   stack("minecraft:apple", 3)),
            action(0, Some(0), None, 4, None,
                   stack("minecraft:apple", 3)),
        ];
        assert!(inv.apply_legacy_actions(&create, None).valid);
        assert_eq!(inv.inventory[4].as_ref().unwrap().count, 3);
        let wrong_count = [
            action(3, None, None, 0, None,
                   stack("minecraft:apple", 1)),
            action(0, Some(0), None, 5, None,
                   stack("minecraft:apple", 64)),
        ];
        assert!(!inv.apply_legacy_actions(&wrong_count, None).valid);
        assert!(inv.inventory[5].is_none());
        // Over-stack credit rejects in creative too.
        let over = [
            action(3, None, None, 0, None,
                   stack("minecraft:apple", 99)),
            action(0, Some(0), None, 5, None,
                   stack("minecraft:apple", 99)),
        ];
        assert!(!inv.apply_legacy_actions(&over, None).valid);
        assert!(inv.inventory[5].is_none());
    }

    #[test]
    fn legacy_container_whole_transaction_and_marker_direction() {
        // Container branch P0: cross-boundary moves validate as
        // ONE ledger; minting into the chest or out of it
        // rejects with zero mutation on either side.
        let action = |source, window, slot, old, new| InventoryAction {
            source,
            window,
            flags: None,
            slot,
            old_item: old,
            new_item: new,
        };
        let stack = |name: &str, count: i32| {
            Some(ItemStack::new(name.to_string(), count, 0))
        };
        let mut inv = Inventory::new(0);
        let mut view = vec![stack("minecraft:apple", 3), None, None];
        // Chest slot 0 -> cursor, whole packet.
        let out = inv.apply_legacy_actions_with_container(
            &[
                action(0, Some(7), 0, stack("minecraft:apple", 3),
                       None),
                action(0, Some(124), 0, None,
                       stack("minecraft:apple", 3)),
            ],
            None,
            LegacyContainer {
                window_id: 7,
                slots: &mut view,
                take_only: &[],
                accepts: None,
            },
        );
        assert!(out.valid);
        assert_eq!(out.container_writes, vec![0]);
        assert!(view[0].is_none());
        assert_eq!(inv.cursor.as_ref().unwrap().count, 3);
        // Mint into chest (no debit) rejects; both sides intact.
        let out = inv.apply_legacy_actions_with_container(
            &[action(0, Some(7), 1, None,
                     stack("minecraft:diamond_block", 64))],
            None,
            LegacyContainer {
                window_id: 7,
                slots: &mut view,
                take_only: &[],
                accepts: None,
            },
        );
        assert!(!out.valid && out.container_writes.is_empty());
        assert!(view[1].is_none());
        assert_eq!(inv.cursor.as_ref().unwrap().count, 3);
        // Out-of-view slot and stale window reject.
        for (window, slot) in [(7, 3), (8, 0)] {
            let out = inv.apply_legacy_actions_with_container(
                &[action(0, Some(window), slot, None, None)],
                None,
                LegacyContainer {
                    window_id: 7,
                    slots: &mut view,
                    take_only: &[],
                    accepts: None,
                },
            );
            assert!(!out.valid);
        }
        // Take-only result slot: credit rejects, debit paired
        // with a player credit accepts; accepts() restricts
        // credits only.
        view[2] = stack("minecraft:iron_ingot", 2);
        let take_only = [false, false, true];
        let out = inv.apply_legacy_actions_with_container(
            &[
                action(0, Some(124), 0, stack("minecraft:apple", 3),
                       None),
                action(0, Some(7), 2, stack("minecraft:iron_ingot", 2),
                       stack("minecraft:apple", 3)),
            ],
            None,
            LegacyContainer {
                window_id: 7,
                slots: &mut view,
                take_only: &take_only,
                accepts: None,
            },
        );
        assert!(!out.valid);
        assert_eq!(view[2].as_ref().unwrap().count, 2);
        let out = inv.apply_legacy_actions_with_container(
            &[
                action(0, Some(7), 2, stack("minecraft:iron_ingot", 2),
                       None),
                action(0, Some(0), 4, None,
                       stack("minecraft:iron_ingot", 2)),
            ],
            None,
            LegacyContainer {
                window_id: 7,
                slots: &mut view,
                take_only: &take_only,
                accepts: Some(&|_, _| false),
            },
        );
        assert!(out.valid);
        assert!(view[2].is_none());
        assert_eq!(inv.inventory[4].as_ref().unwrap().count, 2);
        // Creative marker direction + creation cap: old-only
        // marker cannot create, new-only cannot delete, and
        // one marker cannot license 128 spread over two slots.
        let mut inv = Inventory::new(1);
        let bad_dir_create = [
            action(3, None, 0, stack("minecraft:apple", 3), None),
            action(0, Some(0), 4, None, stack("minecraft:apple", 3)),
        ];
        assert!(!inv.apply_legacy_actions(&bad_dir_create, None).valid);
        assert!(inv.inventory[4].is_none());
        inv.inventory[4] = stack("minecraft:apple", 3);
        let bad_dir_delete = [
            action(3, None, 0, None, stack("minecraft:apple", 3)),
            action(0, Some(0), 4, stack("minecraft:apple", 3), None),
        ];
        assert!(!inv.apply_legacy_actions(&bad_dir_delete, None).valid);
        assert_eq!(inv.inventory[4].as_ref().unwrap().count, 3);
        let good_delete = [
            action(3, None, 0, stack("minecraft:apple", 3), None),
            action(0, Some(0), 4, stack("minecraft:apple", 3), None),
        ];
        assert!(inv.apply_legacy_actions(&good_delete, None).valid);
        assert!(inv.inventory[4].is_none());
        let spread = [
            action(3, None, 0, None, stack("minecraft:apple", 128)),
            action(0, Some(0), 4, None, stack("minecraft:apple", 64)),
            action(0, Some(0), 5, None, stack("minecraft:apple", 64)),
        ];
        assert!(!inv.apply_legacy_actions(&spread, None).valid);
        assert!(inv.inventory[4].is_none() && inv.inventory[5].is_none());
    }

    #[test]
    fn legacy_container_api_hardening_and_creative_caps() {
        // BH wave5: exact window contract, corrupt view slot,
        // side-data id aliasing, credit-only slot-type rules,
        // whole-transaction atomicity, creative cap boundaries.
        let action = |source, window, slot, old, new| InventoryAction {
            source,
            window,
            flags: None,
            slot,
            old_item: old,
            new_item: new,
        };
        let stack = |name: &str, count: i32| {
            Some(ItemStack::new(name.to_string(), count, 0))
        };
        fn chest<'a>(
            view: &'a mut Vec<Option<ItemStack>>,
        ) -> LegacyContainer<'a> {
            LegacyContainer {
                window_id: 7,
                slots: view.as_mut_slice(),
                take_only: &[],
                accepts: None,
            }
        }
        // Window contract: container window outside 1..=99, or
        // a current_window_id alongside a container, rejects
        // with zero mutation; same range for the plain entry.
        let mut inv = Inventory::new(0);
        inv.inventory[4] = stack("minecraft:apple", 3);
        let pickup = [
            action(0, Some(7), 0, stack("minecraft:apple", 3), None),
            action(0, Some(124), 0, None, stack("minecraft:apple", 3)),
        ];
        for bad_window in [0, 100, -1, 119, 120, 124] {
            let mut view = vec![stack("minecraft:apple", 3)];
            let out = inv.apply_legacy_actions_with_container(
                &pickup,
                None,
                LegacyContainer {
                    window_id: bad_window,
                    slots: &mut view,
                    take_only: &[],
                    accepts: None,
                },
            );
            assert!(!out.valid && out.container_writes.is_empty());
            assert_eq!(view[0].as_ref().unwrap().count, 3);
            assert!(inv.cursor.is_none());
        }
        let mut view = vec![stack("minecraft:apple", 3)];
        let out = inv.apply_legacy_actions_with_container(
            &pickup, Some(7), chest(&mut view));
        assert!(!out.valid && inv.cursor.is_none());
        for bad_current in [0, 100, 119, 120, 124] {
            let out = inv.apply_legacy_actions(
                &[action(0, Some(0), 4,
                         stack("minecraft:apple", 3), None),
                  action(0, Some(124), 0, None,
                         stack("minecraft:apple", 3))],
                Some(bad_current),
            );
            assert!(!out.valid && inv.cursor.is_none());
        }
        // In-range inventory window still resolves its slots.
        let out = inv.apply_legacy_actions(
            &[action(0, Some(7), 4, stack("minecraft:apple", 3), None),
              action(0, Some(124), 0, None,
                     stack("minecraft:apple", 3))],
            Some(7),
        );
        assert!(out.valid && inv.cursor.is_some());
        inv.cursor = None;
        // Corrupt addressed view slot (count <= 0) rejects even
        // as a None/None restatement; unaddressed corrupt slot
        // does not poison a balanced move elsewhere.
        let mut view = vec![stack("minecraft:apple", 0),
                            stack("minecraft:stone", 2)];
        let out = inv.apply_legacy_actions_with_container(
            &[action(0, Some(7), 0, None, None)],
            None, chest(&mut view));
        assert!(!out.valid);
        let out = inv.apply_legacy_actions_with_container(
            &[action(0, Some(7), 1, stack("minecraft:stone", 2), None),
              action(0, Some(124), 0, None,
                     stack("minecraft:stone", 2))],
            None, chest(&mut view));
        assert!(out.valid && out.container_writes == vec![1]);
        assert_eq!(view[0].as_ref().unwrap().count, 0);
        inv.cursor = None;
        // Whole-transaction atomicity: valid chest->cursor leg
        // plus a minting leg rejects; neither side moves.
        let mut view = vec![stack("minecraft:apple", 3), None];
        let out = inv.apply_legacy_actions_with_container(
            &[action(0, Some(7), 0, stack("minecraft:apple", 3), None),
              action(0, Some(124), 0, None,
                     stack("minecraft:apple", 3)),
              action(0, Some(7), 1, None,
                     stack("minecraft:diamond_block", 64))],
            None, chest(&mut view));
        assert!(!out.valid && out.drops.is_empty()
            && out.container_writes.is_empty());
        assert_eq!(view[0].as_ref().unwrap().count, 3);
        assert!(view[1].is_none() && inv.cursor.is_none());
        // container_writes in packet order, not slot order.
        inv.inventory[5] = stack("minecraft:dirt", 1);
        let mut view = vec![stack("minecraft:apple", 3), None, None];
        let out = inv.apply_legacy_actions_with_container(
            &[action(0, Some(7), 2, None, stack("minecraft:dirt", 1)),
              action(0, Some(0), 5, stack("minecraft:dirt", 1), None),
              action(0, Some(7), 0, stack("minecraft:apple", 3), None),
              action(0, Some(0), 6, None,
                     stack("minecraft:apple", 3))],
            None, chest(&mut view));
        assert!(out.valid && out.container_writes == vec![2, 0]);
        // Side-data id aliasing: restating the player's
        // enchanted sword while moving a same-id sword out of
        // the chest would duplicate the identity; reject.
        let mut inv = Inventory::new(0);
        let sword = ItemStack::new("minecraft:diamond_sword", 1, 0);
        inv.enchantments.insert(
            sword.stack_id, vec![("sharpness".into(), 5)]);
        inv.inventory[0] = Some(sword.clone());
        let mut view = vec![Some(sword)];
        let out = inv.apply_legacy_actions_with_container(
            &[action(0, Some(0), 0,
                     stack("minecraft:diamond_sword", 1),
                     stack("minecraft:diamond_sword", 1)),
              action(0, Some(7), 0,
                     stack("minecraft:diamond_sword", 1), None),
              action(0, Some(0), 5, None,
                     stack("minecraft:diamond_sword", 1))],
            None, chest(&mut view));
        assert!(!out.valid && inv.inventory[5].is_none());
        assert!(view[0].is_some() && inv.inventory[0].is_some());
        // Credit-only slot-type: a wrong armor piece already
        // worn (plugin-placed) may be restated / unequipped,
        // but crediting one into armor still rejects.
        let mut inv = Inventory::new(0);
        inv.armor[0] = stack("minecraft:diamond_boots", 1);
        inv.inventory[4] = stack("minecraft:apple", 3);
        let out = inv.apply_legacy_actions(
            &[action(0, Some(120), 0,
                     stack("minecraft:diamond_boots", 1),
                     stack("minecraft:diamond_boots", 1)),
              action(0, Some(0), 4, stack("minecraft:apple", 3), None),
              action(0, Some(124), 0, None,
                     stack("minecraft:apple", 3))],
            None,
        );
        assert!(out.valid);
        let out = inv.apply_legacy_actions(
            &[action(0, Some(120), 0,
                     stack("minecraft:diamond_boots", 1), None),
              action(0, Some(0), 5, None,
                     stack("minecraft:diamond_boots", 1))],
            None,
        );
        assert!(out.valid && inv.armor[0].is_none());
        inv.inventory[6] = stack("minecraft:diamond_boots", 1);
        let out = inv.apply_legacy_actions(
            &[action(0, Some(0), 6,
                     stack("minecraft:diamond_boots", 1), None),
              action(0, Some(120), 0, None,
                     stack("minecraft:diamond_boots", 1))],
            None,
        );
        assert!(!out.valid && inv.armor[0].is_none()
            && inv.inventory[6].is_some());
        // Creative caps: net creation per identity <= max
        // stack, at every stack-size class; spread within the
        // cap passes, spread past it rejects even when each
        // credit alone fits; deletion bounded only by debit.
        assert_eq!(max_stack_size("minecraft:egg"), 16);
        assert_eq!(max_stack_size("minecraft:diamond_sword"), 1);
        let mut inv = Inventory::new(1);
        let create = |inv: &mut Inventory, name: &str,
                      marker: i32, credits: &[(u64, i32)]| {
            let mut acts = vec![action(
                3, None, 0, None, stack(name, marker))];
            for (slot, count) in credits {
                acts.push(action(0, Some(0), *slot, None,
                                 stack(name, *count)));
            }
            inv.apply_legacy_actions(&acts, None).valid
        };
        assert!(create(&mut inv, "minecraft:egg", 16, &[(4, 16)]));
        assert!(!create(&mut inv, "minecraft:egg", 17, &[(5, 9), (6, 8)]));
        assert!(inv.inventory[5].is_none()
            && inv.inventory[6].is_none());
        assert!(create(&mut inv, "minecraft:apple", 64,
                       &[(5, 32), (6, 32)]));
        assert!(!create(&mut inv, "minecraft:apple", 65,
                        &[(7, 33), (8, 32)]));
        assert!(inv.inventory[7].is_none()
            && inv.inventory[8].is_none());
        assert!(create(&mut inv, "minecraft:diamond_sword", 1,
                       &[(7, 1)]));
        assert!(!create(&mut inv, "minecraft:diamond_sword", 2,
                        &[(8, 1), (9, 1)]));
        assert!(inv.inventory[8].is_none()
            && inv.inventory[9].is_none());
        // Creation into a container slot obeys the same cap.
        let mut view = vec![None, None];
        let out = inv.apply_legacy_actions_with_container(
            &[action(3, None, 0, None, stack("minecraft:apple", 64)),
              action(0, Some(7), 0, None,
                     stack("minecraft:apple", 64))],
            None, chest(&mut view));
        assert!(out.valid && out.container_writes == vec![0]);
        let out = inv.apply_legacy_actions_with_container(
            &[action(3, None, 0, None, stack("minecraft:egg", 17)),
              action(0, Some(7), 1, None, stack("minecraft:egg", 9)),
              action(0, Some(0), 10, None,
                     stack("minecraft:egg", 8))],
            None, chest(&mut view));
        assert!(!out.valid && view[1].is_none()
            && inv.inventory[10].is_none());
        // Deletion past one max-stack, bounded by the debit.
        inv.inventory[11] = stack("minecraft:apple", 64);
        inv.inventory[12] = stack("minecraft:apple", 64);
        let out = inv.apply_legacy_actions(
            &[action(3, None, 0, stack("minecraft:apple", 128), None),
              action(0, Some(0), 11,
                     stack("minecraft:apple", 64), None),
              action(0, Some(0), 12,
                     stack("minecraft:apple", 64), None)],
            None,
        );
        assert!(out.valid && inv.inventory[11].is_none()
            && inv.inventory[12].is_none());
        // Catalog templates are wire-unique, so the creative
        // template lookup can never pick an ambiguous form.
        let mut seen = std::collections::HashSet::new();
        for t in creative_items() {
            assert!(seen.insert(
                (t.name.clone(), t.meta, t.nbt.clone())),
                "duplicate creative wire identity {}", t.name);
        }
    }

    #[test]
    fn pick_block_and_clear() {
        let mut inv = Inventory::new(0);
        inv.inventory[12] = Some(ItemStack::new("minecraft:stone", 5, 0));
        assert!(inv.pick_block("minecraft:stone"));
        assert_eq!(inv.inventory[0].as_ref().unwrap().name, "minecraft:stone");
        assert!(!inv.pick_block("minecraft:diamond_block")); // survival, absent
        inv.gamemode = 1;
        assert!(inv.pick_block("minecraft:diamond_block"));
        assert_eq!(inv.count_item("minecraft:diamond_block"), 64);
        assert_eq!(inv.clear_items(Some("minecraft:stone"), 3), 3);
        assert_eq!(inv.count_item("minecraft:stone"), 2);
        assert!(inv.clear_items(None, -1) > 0);
        assert_eq!(inv.count_item("minecraft:diamond_block"), 0);
    }

    #[test]
    fn enchant_held_and_armor_math() {
        let mut inv = Inventory::new(0);
        inv.inventory[0] = Some(ItemStack::new("minecraft:diamond_sword", 1, 0));
        inv.enchant_held("sharpness", 5, false).unwrap();
        assert!(inv.enchant_held("smite", 5, false).is_err());
        assert_eq!(gameplay::enchant_level(&inv.held_enchantments(), "sharpness"), 5);
        // survives set_ref re-id
        let stack = inv.inventory[0].clone().unwrap();
        inv.set_ref(SlotRef::Inventory(1), Some(stack));
        let moved = inv.inventory[1].as_ref().unwrap();
        assert_eq!(gameplay::enchant_level(&inv.enchantments_of(moved), "sharpness"), 5);
        // full diamond + protection
        for (i, piece) in ["diamond_helmet","diamond_chestplate","diamond_leggings","diamond_boots"].iter().enumerate() {
            inv.armor[i] = Some(ItemStack::new(format!("minecraft:{}", piece), 1, 0));
        }
        assert_eq!(inv.armor_points(), 20);
        assert_eq!(inv.armor_toughness_total(), 8.0);
        // Velors reduction chain is f32 (Java float), so the
        // exact 3.0 carries f32 rounding: 1e-5, not 1e-9.
        assert!((inv.damage_after_armor(10.0, "player", 0) - 3.0).abs() < 1e-5);
    }

    #[test]
    fn creative_sorted_grouped() {
        let list = creative_content_list_sorted();
        assert_eq!(list.len(), creative_content_list().len());
        let cats: Vec<i32> = list.iter().map(|s| creative_category(&s.name)).collect();
        assert!(cats.windows(2).all(|w| w[0] <= w[1]));
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod survival_tests {
    use super::*;

    #[test]
    fn damage_cause_taxonomy() {
        // Mob melee carries the mob short name: shield-blockable,
        // armor applies (the P0-5 shield bug).
        for cause in ["zombie", "vindicator", "player", "melee"] {
            let p = damage_profile(cause);
            assert!(p.armor_applies && p.shield_blockable, "{cause}");
        }
        // Standing in fire/lava/magma: armor points DO apply.
        for cause in ["fire", "in_fire", "lava", "magma"] {
            let p = damage_profile(cause);
            assert!(p.armor_applies, "{cause}");
            assert_eq!(p.epf_kind, "fire");
            assert!(!p.shield_blockable);
        }
        // Burning is different: Velors `damage_source::bedrock_profile`
        // classifies `on_fire` as `bypasses_armor` + `is_fire`, so the
        // burn tick ignores armor points and only Fire Protection EPF
        // reduces it (same shape as campfire below).
        let p = damage_profile("on_fire");
        assert!(!p.armor_applies);
        assert_eq!(p.epf_kind, "fire");
        assert!(!p.shield_blockable);
        // Campfire bypasses armor points but keeps fire EPF.
        let p = damage_profile("campfire");
        assert!(!p.armor_applies && p.epf_kind == "fire");
        // Fall/drown/suffocation/freeze/magic: EPF only.
        assert_eq!(damage_profile("fall").epf_kind, "fall");
        for cause in ["drown", "suffocation", "freeze", "magic"] {
            let p = damage_profile(cause);
            assert!(!p.armor_applies && p.resistance_applies, "{cause}");
        }
        // Void/starve: nothing reduces them, no i-frames.
        for cause in ["void", "starve"] {
            let p = damage_profile(cause);
            assert!(!p.armor_applies && !p.resistance_applies);
            assert!(!p.hurt_frames_apply && !p.shield_blockable);
        }
        assert!(!damage_profile("void").absorption_applies);
        assert!(damage_profile("starve").absorption_applies);
        // Explosion/projectile/fireball blockable with their EPF.
        assert_eq!(damage_profile("explosion").epf_kind, "blast");
        assert_eq!(damage_profile("trident").epf_kind, "projectile");
        assert_eq!(damage_profile("fireball").epf_kind, "fireball");
        assert!(damage_profile("explosion").shield_blockable);
    }

    #[test]
    fn armor_reduction_and_durability_rules() {
        let mut inv = Inventory::new(0);
        for (i, piece) in ["diamond_helmet", "diamond_chestplate",
            "diamond_leggings", "diamond_boots"].iter().enumerate() {
            inv.armor[i] =
                Some(ItemStack::new(format!("minecraft:{piece}"), 1, 0));
        }
        // Fire damage is reduced by armor points (20 pts, tough 8):
        // 4 * (1 - max(4, 20 - 4/4)/20... ) via the vanilla formula.
        let fire = inv.damage_after_armor(4.0, "lava", 0);
        assert!(fire < 1.0, "lava through diamond: {fire}");
        // Fall ignores armor points entirely (no enchants here).
        assert_eq!(inv.damage_after_armor(7.0, "fall", 0), 7.0);
        // Void/starve ignore Resistance too.
        assert_eq!(inv.damage_after_armor(4.0, "void", 5), 4.0);
        assert_eq!(inv.damage_after_armor(1.0, "starve", 5), 1.0);
        // Durability: max(1, floor(amount/4)), armor causes only.
        assert_eq!(armor_durability_loss(3.0, "zombie"), 1);
        assert_eq!(armor_durability_loss(10.0, "zombie"), 2);
        assert_eq!(armor_durability_loss(10.0, "fall"), 0);
        assert_eq!(armor_durability_loss(10.0, "campfire"), 0);
        assert_eq!(armor_durability_loss(4.0, "lava"), 1);
        let broken = inv.damage_armor_for_hit(10.0, "zombie");
        assert!(broken.is_empty());
        for piece in inv.armor.iter().flatten() {
            assert_eq!(inv.damage_of(piece), 2);
        }
        // Fall hit damages no armor.
        inv.damage_armor_for_hit(20.0, "fall");
        for piece in inv.armor.iter().flatten() {
            assert_eq!(inv.damage_of(piece), 2);
        }
        // Shield durability: free below 3, floor+1 at/above,
        // via Velors blocking_item_damage::hurt.
        inv.offhand[0] = Some(ItemStack::new("minecraft:shield", 1, 0));
        assert_eq!(inv.damage_shield_at(SlotRef::Offhand, 2.9), (0, false));
        assert_eq!(inv.damage_shield_at(SlotRef::Offhand, 3.0), (4, false));
        assert_eq!(inv.damage_shield_at(SlotRef::Offhand, 10.5), (11, false));
    }

    #[test]
    fn death_drops_and_xp() {
        let mut inv = Inventory::new(0);
        inv.inventory[0] = Some(ItemStack::new("minecraft:diamond", 3, 0));
        inv.armor[0] =
            Some(ItemStack::new("minecraft:diamond_helmet", 1, 0));
        inv.offhand[0] = Some(ItemStack::new("minecraft:shield", 1, 0));
        inv.cursor = Some(ItemStack::new("minecraft:stone", 5, 0));
        inv.crafting[0] = Some(ItemStack::new("minecraft:stick", 2, 0));
        let cursed = ItemStack::new("minecraft:diamond_sword", 1, 0);
        inv.enchantments.insert(
            cursed.stack_id, vec![("curse_of_vanishing".into(), 1)]);
        inv.inventory[1] = Some(cursed);
        let out = inv.take_death_drops(false);
        assert_eq!(out.drops.len(), 5); // inv+armor+offhand+cursor+craft
        assert_eq!(out.vanished, 1);
        assert!(inv.inventory.iter().all(|s| s.is_none()));
        assert!(inv.armor.iter().all(|s| s.is_none()));
        assert!(inv.offhand.iter().all(|s| s.is_none()));
        assert!(inv.cursor.is_none());
        // keepInventory keeps stacks, vanishing still destroys.
        inv.inventory[0] = Some(ItemStack::new("minecraft:diamond", 1, 0));
        let cursed = ItemStack::new("minecraft:diamond_sword", 1, 0);
        inv.enchantments.insert(
            cursed.stack_id, vec![("curse_of_vanishing".into(), 1)]);
        inv.inventory[1] = Some(cursed);
        let out = inv.take_death_drops(true);
        assert!(out.drops.is_empty());
        assert_eq!(out.vanished, 1);
        assert!(inv.inventory[0].is_some());
        assert!(inv.inventory[1].is_none());
        // Death XP: min(7*level, 100).
        assert_eq!(death_xp_drop(0), 0);
        assert_eq!(death_xp_drop(10), 70);
        assert_eq!(death_xp_drop(30), 100);
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_072_side_data {
    use super::*;
    #[test]
    fn enchanted_stack_not_merged_or_reidded() {
        let mut inv = Inventory::new(0);
        // Plain stack of the same item already present.
        inv.inventory[0] = Some(ItemStack::new(
            "minecraft:diamond_sword", 1, 0));
        let ench = ItemStack::new("minecraft:diamond_sword", 1, 0);
        let id = ench.stack_id;
        inv.enchantments.insert(id, vec![("sharpness".into(), 5)]);
        inv.damage.insert(id, 42);
        assert_eq!(inv.add_to_inventory(&ench), 0);
        // Placed whole in an empty slot, same stack_id, side-data
        // still resolves; plain stack untouched.
        let placed = inv.inventory.iter().flatten()
            .find(|s| s.stack_id == id).expect("placed");
        assert_eq!(placed.count, 1);
        assert_eq!(inv.damage_of(placed), 42);
        assert_eq!(inv.enchantments_of(placed).len(), 1);
        assert_eq!(inv.inventory[0].as_ref().unwrap().count, 1);
        // Plain items still merge as before.
        let mut inv2 = Inventory::new(0);
        inv2.inventory[0] = Some(ItemStack::new("minecraft:stone", 60, 0));
        assert_eq!(inv2.add_to_inventory(
            &ItemStack::new("minecraft:stone", 10, 0)), 0);
        assert_eq!(inv2.inventory[0].as_ref().unwrap().count, 64);
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_072_creative {
    use super::*;
    use std::collections::HashSet;

    /// Every catalog entry must resolve to a real item id, a valid
    /// variant meta, a canonical block-state form (when specified)
    /// and decodable NBT — i.e. a texture-bearing vanilla form.
    #[test]
    fn catalog_every_entry_resolves() {
        let cat = creative_catalog();
        assert_eq!(cat.len(), 1713);
        let reg = registry();
        let mut seen: HashSet<(&str, u32, Option<&str>, Option<&str>)> =
            HashSet::new();
        for (i, e) in cat.iter().enumerate() {
            assert!(
                reg.item_by_name.contains_key(e.name),
                "entry {} {} not in item registry", i + 1, e.name);
            assert_ne!(
                reg.item_by_name[e.name], 0,
                "entry {} {} has air id", i + 1, e.name);
            assert!(
                items::creative_meta_valid(e.name, e.meta),
                "entry {} {} meta {} is not a real variant",
                i + 1, e.name, e.meta);
            assert!(
                seen.insert((e.name, e.meta, e.block_states_b64, e.nbt_b64)),
                "duplicate catalog entry {} {} meta {}",
                i + 1, e.name, e.meta);
            if let Some(bs) = e.block_states_b64 {
                let block = item_to_block_name(e.name).unwrap_or_else(|| {
                    panic!("entry {} {} has block states but no block",
                        i + 1, e.name)
                });
                let bytes = crate::registry::decode_base64_strict(bs)
                    .unwrap_or_else(|| panic!(
                        "entry {} {} block-states base64 not canonical",
                        i + 1, e.name));
                let states = crate::registry::parse_block_states_nbt(&bytes)
                    .unwrap_or_else(|| panic!(
                        "entry {} {} block-states NBT does not parse",
                        i + 1, e.name));
                assert!(
                    reg.state_index(&block, &states).is_some(),
                    "entry {} {} states {:?} not a canonical state of {}",
                    i + 1, e.name, states, block);
                assert_ne!(e.block_runtime_id(), 0,
                    "entry {} {} block runtime id 0", i + 1, e.name);
                assert!(reg.by_hash.contains_key(&e.block_runtime_id()),
                    "entry {} {} runtime id not a canonical hash",
                    i + 1, e.name);
            }
            if let Some(nbt) = e.nbt_b64 {
                let bytes = crate::registry::decode_base64_strict(nbt)
                    .unwrap_or_else(|| panic!(
                        "entry {} {} NBT base64 not canonical",
                        i + 1, e.name));
                assert_eq!(bytes.first(), Some(&10),
                    "entry {} {} NBT is not a compound", i + 1, e.name);
                assert_eq!(*bytes.last().unwrap(), 0,
                    "entry {} {} NBT not terminated", i + 1, e.name);
                let prefix = e.extra_data_nbt_prefix();
                assert_eq!(&prefix[..3], &[0xFF, 0xFF, 0x01]);
                assert_eq!(&prefix[3..], &bytes[..]);
            }
            // Stack template: right name/meta, sane count, and
            // the strict registry form end to end — block pose
            // is exactly `creative_block_runtime_id` for every
            // block-mapped entry (payload or not, no default-pose
            // fallback hiding anywhere), 0 only for pure items,
            // and stack NBT is exactly the strict decode.
            let s = e.stack();
            assert_eq!(s.name, e.name);
            assert_eq!(s.meta, e.meta);
            assert!(s.count >= 1 && s.count <= 64,
                "entry {} {} count {}", i + 1, e.name, s.count);
            match item_to_block_name(e.name) {
                Some(block) => assert_eq!(
                    Some(e.block_runtime_id()),
                    reg.creative_block_runtime_id(
                        &block, e.block_states_b64),
                    "entry {} {} strict block form", i + 1, e.name),
                None => assert_eq!(e.block_runtime_id(), 0,
                    "entry {} {} pure item runtime id", i + 1, e.name),
            }
            assert_eq!(s.block_runtime_id, e.block_runtime_id(),
                "entry {} {} stack block form", i + 1, e.name);
            assert_eq!(
                s.nbt,
                e.nbt_b64.map(|nbt|
                    crate::registry::decode_base64_strict(nbt)
                        .expect("canonical NBT base64")),
                "entry {} {} stack NBT", i + 1, e.name);
        }
    }

    /// Corrupted stored forms fail loudly, never silently:
    /// no default-pose fallback for a bad block-state payload,
    /// no lenient decode / dropped payload for bad NBT.
    #[test]
    #[should_panic(expected = "no strict canonical block-state form")]
    fn creative_corrupt_block_states_panic_not_default_pose() {
        let e = CreativeEntry {
            name: "minecraft:cobblestone_wall",
            meta: 0,
            category: CreativeCategory::Construction,
            block_states_b64: Some("!!!!"),
            nbt_b64: None,
        };
        let _ = e.block_runtime_id();
    }

    #[test]
    #[should_panic(expected = "no strict canonical block-state form")]
    fn creative_empty_block_states_panic_not_default_pose() {
        // Canonical base64 of an empty compound `{}`: present
        // payload carrying no state is not the default pose.
        let e = CreativeEntry {
            name: "minecraft:stone",
            meta: 0,
            category: CreativeCategory::Construction,
            block_states_b64: Some("CgAAAA=="),
            nbt_b64: None,
        };
        let _ = e.block_runtime_id();
    }

    #[test]
    #[should_panic(expected = "non-canonical NBT base64")]
    fn creative_corrupt_nbt_stack_panics_not_lenient() {
        let e = CreativeEntry {
            name: "minecraft:enchanted_book",
            meta: 0,
            category: CreativeCategory::Items,
            block_states_b64: None,
            nbt_b64: Some("CgA!"),
        };
        let _ = e.stack();
    }

    #[test]
    #[should_panic(expected = "non-canonical NBT base64")]
    fn creative_corrupt_nbt_extra_data_panics_not_lenient() {
        let e = CreativeEntry {
            name: "minecraft:enchanted_book",
            meta: 0,
            category: CreativeCategory::Items,
            block_states_b64: None,
            nbt_b64: Some("CgA!"),
        };
        let _ = e.extra_data_nbt_prefix();
    }

    #[test]
    fn catalog_tabs_and_order() {
        let cat = creative_catalog();
        // Tabs are contiguous and in vanilla order.
        assert!(cat.windows(2).all(|w| w[0].category <= w[1].category));
        let count = |c: CreativeCategory| {
            cat.iter().filter(|e| e.category == c).count()
        };
        assert_eq!(count(CreativeCategory::Construction), 473);
        assert_eq!(count(CreativeCategory::Nature), 398);
        assert_eq!(count(CreativeCategory::Equipment), 315);
        assert_eq!(count(CreativeCategory::Items), 527);
        // Tab anchors (first entry of each vanilla tab).
        assert_eq!(cat[0].name, "minecraft:oak_planks");
        let nature = cat.iter().position(|e| e.category == CreativeCategory::Nature).unwrap();
        assert_eq!(cat[nature].name, "minecraft:grass_block");
        let equip = cat.iter().position(|e| e.category == CreativeCategory::Equipment).unwrap();
        assert_eq!(cat[equip].name, "minecraft:leather_helmet");
        let items_tab = cat.iter().position(|e| e.category == CreativeCategory::Items).unwrap();
        assert_eq!(cat[items_tab].name, "minecraft:stick");
        // Items tab closes with wither/dragon eggs + debug stick.
        assert_eq!(cat[cat.len() - 3].name, "minecraft:wither_spawn_egg");
        assert_eq!(cat[cat.len() - 2].name, "minecraft:ender_dragon_spawn_egg");
        assert_eq!(cat[cat.len() - 1].name, "minecraft:debug_stick");
        // Category lookup agrees with the catalog; junk is 5.
        assert_eq!(creative_category("minecraft:oak_planks"), 1);
        assert_eq!(creative_category("minecraft:grass_block"), 2);
        assert_eq!(creative_category("minecraft:diamond_sword"), 3);
        assert_eq!(creative_category("minecraft:stick"), 4);
        assert_eq!(creative_category("minecraft:allow"), 5);
        assert!(creative_order_rank("minecraft:oak_planks")
            < creative_order_rank("minecraft:grass_block"));
    }

    #[test]
    fn catalog_no_wrong_or_technical_items() {
        // Legacy meta-family ids, technical/education blocks and
        // crop/wall-fan/double-slab forms vanilla never shows.
        for name in [
            "minecraft:wool", "minecraft:planks", "minecraft:log",
            "minecraft:log2", "minecraft:leaves", "minecraft:leaves2",
            "minecraft:sapling", "minecraft:dye", "minecraft:boat",
            "minecraft:chest_boat", "minecraft:skull",
            "minecraft:spawn_egg", "minecraft:banner_pattern",
            "minecraft:carpet", "minecraft:concrete",
            "minecraft:concrete_powder", "minecraft:stained_glass",
            "minecraft:stonebrick", "minecraft:wood", "minecraft:fence",
            "minecraft:allow", "minecraft:deny", "minecraft:border_block",
            "minecraft:camera", "minecraft:chalkboard", "minecraft:board",
            "minecraft:command_block", "minecraft:chain_command_block",
            "minecraft:repeating_command_block",
            "minecraft:command_block_minecart",
            "minecraft:structure_block", "minecraft:jigsaw",
            "minecraft:barrier", "minecraft:info_update",
            "minecraft:info_update2", "minecraft:unknown",
            "minecraft:deprecated_anvil", "minecraft:glowingobsidian",
            "minecraft:netherreactor", "minecraft:monster_egg",
            "minecraft:agent_spawn_egg", "minecraft:npc_spawn_egg",
            "minecraft:element_1", "minecraft:compound",
            "minecraft:balloon", "minecraft:chemistry_table",
            "minecraft:hard_glass", "minecraft:carrots",
            "minecraft:potatoes", "minecraft:melon_stem",
            "minecraft:pumpkin_stem", "minecraft:cocoa",
            "minecraft:sweet_berry_bush", "minecraft:cave_vines",
            "minecraft:tube_coral_wall_fan", "minecraft:redstone_wire",
            "minecraft:trip_wire", "minecraft:powder_snow",
            "minecraft:filled_map", "minecraft:written_book",
            "minecraft:double_stone_block_slab", "minecraft:air",
        ] {
            assert!(!in_creative(name), "{} must not be in creative", name);
        }
        // Bedrock / mob spawner ARE vanilla Nature entries.
        assert!(in_creative("minecraft:bedrock"));
        assert!(in_creative("minecraft:mob_spawner"));
        assert!(in_creative("minecraft:diamond"));
    }

    #[test]
    fn catalog_variant_families_complete() {
        let cat = creative_catalog();
        let family = |name: &str| -> Vec<&CreativeEntry> {
            cat.iter().filter(|e| e.name == name).collect()
        };
        // Potions: 47 aux each form (water .. infested).
        for form in ["minecraft:potion", "minecraft:splash_potion",
                     "minecraft:lingering_potion"] {
            let f = family(form);
            assert_eq!(f.len(), 47, "{}", form);
            assert_eq!(f.first().unwrap().meta, 0);
            assert_eq!(f.last().unwrap().meta, 46);
        }
        // Arrows: plain + 42 tipped (meta 6..=47).
        let arrows = family("minecraft:arrow");
        assert_eq!(arrows.len(), 43);
        assert_eq!(arrows[0].meta, 0);
        assert_eq!(arrows[1].meta, 6);
        assert_eq!(arrows.last().unwrap().meta, 47);
        // Beds and banners: all 16 colours; banners carry NBT and
        // the 17th is the ominous banner (meta 15 + pattern NBT).
        assert_eq!(family("minecraft:bed").len(), 16);
        let banners = family("minecraft:banner");
        assert_eq!(banners.len(), 17);
        assert!(banners.iter().all(|e| e.nbt_b64.is_some()));
        let mut banner_metas: Vec<u32> =
            banners.iter().map(|e| e.meta).collect();
        banner_metas.sort_unstable();
        assert_eq!(banner_metas,
            vec![0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 15]);
        // Banner patterns are the 10 real pattern items.
        let patterns = cat.iter()
            .filter(|e| e.name.ends_with("_banner_pattern")).count();
        assert_eq!(patterns, 10);
        // Enchanted books: 122, all with ench NBT.
        let books = family("minecraft:enchanted_book");
        assert_eq!(books.len(), 122);
        assert!(books.iter().all(|e| e.nbt_b64.is_some() && e.meta == 0));
        // Fireworks: 17 rockets + 16 stars, all NBT.
        assert_eq!(family("minecraft:firework_rocket").len(), 17);
        let stars = family("minecraft:firework_star");
        assert_eq!(stars.len(), 16);
        assert!(stars.iter().all(|e| e.nbt_b64.is_some()));
        // Spawn eggs: exactly the 81 vanilla eggs, meta 0.
        let eggs: Vec<&CreativeEntry> = cat.iter()
            .filter(|e| e.name.ends_with("_spawn_egg")).collect();
        assert_eq!(eggs.len(), 81);
        assert!(eggs.iter().all(|e| e.meta == 0));
        // Shield: single plain entry (pattern comes from banner NBT
        // when combined; vanilla menu shield has no NBT).
        let shield = family("minecraft:shield");
        assert_eq!(shield.len(), 1);
        assert_eq!(shield[0].meta, 0);
        assert!(shield[0].nbt_b64.is_none());
        // Heads/skulls carry block-state forms.
        for head in ["minecraft:player_head", "minecraft:zombie_head",
                     "minecraft:creeper_head", "minecraft:dragon_head",
                     "minecraft:piglin_head", "minecraft:skeleton_skull",
                     "minecraft:wither_skeleton_skull"] {
            let f = family(head);
            assert_eq!(f.len(), 1, "{}", head);
            assert!(f[0].block_states_b64.is_some(), "{}", head);
        }
        // Goat horns 8, ominous bottles 5, maps: empty + locator.
        assert_eq!(family("minecraft:goat_horn").len(), 8);
        assert_eq!(family("minecraft:ominous_bottle").len(), 5);
        let maps = family("minecraft:empty_map");
        assert_eq!(maps.len(), 2);
        assert_eq!(maps[1].meta, 2);
    }

    #[test]
    fn catalog_stacks_match_entries() {
        let stacks = creative_catalog_stacks();
        assert_eq!(stacks.len(), creative_catalog().len());
        assert_eq!(stacks[0].name, "minecraft:oak_planks");
        assert_eq!(stacks[0].count, 64);
        // A meta variant keeps its meta in the template (the old
        // list sent meta 0 for everything).
        let idx = creative_catalog().iter()
            .position(|e| e.name == "minecraft:potion" && e.meta == 21)
            .unwrap();
        assert_eq!(stacks[idx].meta, 21);
        assert_eq!(creative_catalog_entry(idx as u64 + 1).unwrap().meta, 21);
        assert!(creative_catalog_entry(0).is_none());
        assert!(creative_catalog_entry(1714).is_none());
    }
}

// ---------------------------------------------------------------------------
// 072-wave2-A: XP level deduction for enchanting/anvil (checklist
// #91/#92/#160) and NBT-aware stack merging (W52 groundwork).
// ---------------------------------------------------------------------------

/// Deduct whole levels from a total-XP balance (enchanting table
/// slot charge, anvil cost), preserving the within-level progress
/// fraction like vanilla. Returns the new total, or None when the
/// player has fewer levels than the cost (creative bypasses at the
/// call site).
pub fn xp_deduct_levels(total_xp: i64, levels: i64) -> Option<i64> {
    if levels <= 0 {
        return Some(total_xp.max(0));
    }
    let level = xp_level_of(total_xp);
    if level < levels {
        return None;
    }
    let into = total_xp - xp_total_for_level(level);
    let span = xp_for_next_level(level).max(1);
    let new_level = level - levels;
    let new_into =
        (into as f64 / span as f64 * xp_for_next_level(new_level) as f64)
            .floor() as i64;
    Some(xp_total_for_level(new_level) + new_into)
}

/// On-stack fields merge-compatible: name, meta, item NBT and
/// bundle all match (`None` bundle == `Some(items=[])`; filled
/// bundle never matches empty/plain; `selected` and inner
/// `stack_id`s ignored). Predicate ONLY: damage/enchant
/// side-tables are not on the stack and are not compared --
/// live merge paths additionally require both bundles empty
/// and no side-data (`has_side_data`), so equal filled bundles
/// still never actually merge.
pub fn stacks_mergeable(a: &ItemStack, b: &ItemStack) -> bool {
    // same_item (packets) = name+meta+bundle (empty-normalised,
    // selected and inner stack_ids ignored); NBT gated here.
    same_item(a, b) && a.nbt == b.nbt
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_072_wave2_inventory {
    use super::*;

    #[test]
    fn xp_level_deduction() {
        // Level 30 exactly (1395) minus 3 levels = level 27 total.
        assert_eq!(
            xp_deduct_levels(1395, 3),
            Some(xp_total_for_level(27))
        );
        // Halfway through level 30 stays halfway through level 27.
        let half = 1395 + xp_for_next_level(30) / 2;
        let after = xp_deduct_levels(half, 3).unwrap();
        assert_eq!(xp_level_of(after), 27);
        let into = after - xp_total_for_level(27);
        assert!(into > 0 && into < xp_for_next_level(27));
        // Not enough levels.
        assert_eq!(xp_deduct_levels(100, 30), None);
        assert_eq!(xp_deduct_levels(100, 0), Some(100));
    }

    #[test]
    fn nbt_merge_rules() {
        let plain = ItemStack::new("minecraft:stone", 60, 0);
        let mut named = ItemStack::new("minecraft:stone", 10, 0);
        named.nbt = Some(vec![1, 2, 3]);
        assert!(!stacks_mergeable(&plain, &named));
        let mut named2 = ItemStack::new("minecraft:stone", 10, 0);
        named2.nbt = Some(vec![1, 2, 3]);
        assert!(stacks_mergeable(&named, &named2));
    }
}

// ---------------------------------------------------------------------------
// Stamped-NBT provenance (server-lane debt): removing the last
// enchant / repairing damage must clear the stamped stack.nbt,
// catalog NBT must never be cleared. Bytes here are opaque
// stand-ins for the server stamp's LE-NBT output.
// ---------------------------------------------------------------------------
#[cfg(all(test, feature = "core-tests"))]
mod tests_nbt_provenance {
    use super::*;

    fn stamped_sword(inv: &mut Inventory) -> i64 {
        let mut sword =
            ItemStack::new("minecraft:diamond_sword", 1, 0);
        sword.nbt = Some(vec![0x0A, 1, 2, 3]);
        let id = sword.stack_id;
        inv.enchantments.insert(
            id,
            vec![("sharpness".to_string(), 5)],
        );
        inv.inventory[0] = Some(sword);
        id
    }

    #[test]
    fn enchant_stamp_cleared_when_enchant_removed() {
        let mut inv = Inventory::new(0);
        let id = stamped_sword(&mut inv);
        inv.sync_packets(7);
        // Observed with side data: recorded, kept.
        assert_eq!(
            inv.nbt_provenance.get(&id),
            Some(&NbtProvenance::SideData(vec![0x0A, 1, 2, 3]))
        );
        assert!(inv.inventory[0].as_ref().unwrap().nbt.is_some());
        // Enchant removed; server stamp writes nothing,
        // reconciliation must clear the stale bytes.
        inv.enchantments.remove(&id);
        inv.sync_packets(7);
        assert_eq!(inv.inventory[0].as_ref().unwrap().nbt, None);
        assert!(!inv.nbt_provenance.contains_key(&id));
    }

    #[test]
    fn damage_stamp_cleared_when_repaired() {
        let mut inv = Inventory::new(0);
        let mut pick =
            ItemStack::new("minecraft:diamond_pickaxe", 1, 0);
        pick.nbt = Some(vec![0x0A, 9]);
        let id = pick.stack_id;
        inv.damage.insert(id, 40);
        inv.inventory[0] = Some(pick);
        inv.sync_packets(7);
        assert!(inv.nbt_provenance.contains_key(&id));
        inv.damage.insert(id, 0);
        inv.sync_packets(7);
        assert_eq!(inv.inventory[0].as_ref().unwrap().nbt, None);
        assert!(!inv.nbt_provenance.contains_key(&id));
    }

    #[test]
    fn catalog_nbt_never_recorded_or_cleared() {
        let mut inv = Inventory::new(0);
        let mut book =
            ItemStack::new("minecraft:enchanted_book", 1, 0);
        book.nbt = Some(vec![0x0A, 5, 5]);
        inv.inventory[0] = Some(book);
        inv.sync_packets(7);
        inv.sync_packets(7);
        assert_eq!(
            inv.inventory[0].as_ref().unwrap().nbt,
            Some(vec![0x0A, 5, 5])
        );
        assert!(inv.nbt_provenance.is_empty());
    }

    #[test]
    fn catalog_under_unknown_enchant_not_recorded() {
        // sweeping_edge has no Bedrock id: the server
        // stamp writes nothing for it, so the catalog
        // bytes under it are not a stamp.
        let mut inv = Inventory::new(0);
        let mut book =
            ItemStack::new("minecraft:enchanted_book", 1, 0);
        book.nbt = Some(vec![0x0A, 5, 5]);
        let id = book.stack_id;
        inv.enchantments.insert(
            id,
            vec![("sweeping_edge".to_string(), 3)],
        );
        inv.inventory[0] = Some(book);
        inv.sync_packets(7);
        assert!(inv.nbt_provenance.is_empty());
        inv.enchantments.remove(&id);
        inv.sync_packets(7);
        assert_eq!(
            inv.inventory[0].as_ref().unwrap().nbt,
            Some(vec![0x0A, 5, 5])
        );
    }

    #[test]
    fn restamped_bytes_demoted_not_cleared() {
        // Enchant removed but a custom name remains: the
        // server re-stamps name-only bytes. Changed
        // bytes must demote to External, never clear.
        let mut inv = Inventory::new(0);
        let id = stamped_sword(&mut inv);
        inv.sync_packets(7);
        inv.enchantments.remove(&id);
        inv.inventory[0].as_mut().unwrap().nbt =
            Some(vec![0x0A, 7, 7]);
        inv.sync_packets(7);
        assert_eq!(
            inv.inventory[0].as_ref().unwrap().nbt,
            Some(vec![0x0A, 7, 7])
        );
        assert_eq!(
            inv.nbt_provenance.get(&id),
            Some(&NbtProvenance::External(vec![0x0A, 7, 7]))
        );
        inv.sync_packets(7);
        assert_eq!(
            inv.inventory[0].as_ref().unwrap().nbt,
            Some(vec![0x0A, 7, 7])
        );
    }

    #[test]
    fn apply_nbt_stamp_external_lifecycle() {
        let mut inv = Inventory::new(0);
        // Name-only stamp via the explicit API: recorded
        // External, cleared only by an explicit None.
        let mut stone = ItemStack::new("minecraft:stone", 1, 0);
        assert!(inv.stamp_stack_nbt(
            &mut stone,
            Some(vec![0x0A, 3])
        ));
        assert_eq!(stone.nbt, Some(vec![0x0A, 3]));
        assert!(inv.stamp_stack_nbt(&mut stone, None));
        assert_eq!(stone.nbt, None);
        assert!(inv.nbt_provenance.is_empty());
        // Catalog NBT with no record: None is a no-op.
        let mut book =
            ItemStack::new("minecraft:enchanted_book", 1, 0);
        book.nbt = Some(vec![0x0A, 5]);
        assert!(!inv.stamp_stack_nbt(&mut book, None));
        assert_eq!(book.nbt, Some(vec![0x0A, 5]));
        // Superseded bytes: external replacement after
        // stamping is not cleared, record is dropped.
        let mut named = ItemStack::new("minecraft:stone", 1, 0);
        inv.stamp_stack_nbt(&mut named, Some(vec![0x0A, 3]));
        named.nbt = Some(vec![0x0A, 8, 8]);
        assert!(!inv.stamp_stack_nbt(&mut named, None));
        assert_eq!(named.nbt, Some(vec![0x0A, 8, 8]));
        assert!(inv.nbt_provenance.is_empty());
        // Id 0 sentinel: installs, never records/clears.
        let mut anon = ItemStack::with_id(
            "minecraft:stone".to_string(),
            1,
            0,
            0,
        );
        inv.stamp_stack_nbt(&mut anon, Some(vec![0x0A, 1]));
        assert_eq!(anon.nbt, Some(vec![0x0A, 1]));
        assert!(inv.nbt_provenance.is_empty());
        assert!(!inv.stamp_stack_nbt(&mut anon, None));
        assert_eq!(anon.nbt, Some(vec![0x0A, 1]));
    }

    #[test]
    fn provenance_moves_with_set_ref_then_clears() {
        let mut inv = Inventory::new(0);
        let id = stamped_sword(&mut inv);
        inv.sync_packets(7);
        assert!(inv.nbt_provenance.contains_key(&id));
        // Move through set_ref: fresh id, record follows.
        let sword = inv.inventory[0].take();
        assert!(inv.set_ref(SlotRef::Inventory(5), sword));
        let new_id =
            inv.inventory[5].as_ref().unwrap().stack_id;
        assert_ne!(new_id, id);
        assert!(inv.nbt_provenance.contains_key(&new_id));
        assert!(!inv.nbt_provenance.contains_key(&id));
        inv.enchantments.remove(&new_id);
        inv.sync_packets(7);
        assert_eq!(inv.inventory[5].as_ref().unwrap().nbt, None);
    }

    #[test]
    fn purge_drops_provenance_with_side_tables() {
        let mut inv = Inventory::new(0);
        let id = stamped_sword(&mut inv);
        inv.sync_packets(7);
        assert!(inv.nbt_provenance.contains_key(&id));
        inv.inventory[0] = None;
        inv.purge_side_data_id(id);
        assert!(!inv.nbt_provenance.contains_key(&id));
        assert!(!inv.enchantments.contains_key(&id));
    }

    #[test]
    fn armor_and_cursor_stamps_reconciled() {
        let mut inv = Inventory::new(0);
        let mut chest =
            ItemStack::new("minecraft:diamond_chestplate", 1, 0);
        chest.nbt = Some(vec![0x0A, 4]);
        let chest_id = chest.stack_id;
        inv.damage.insert(chest_id, 10);
        inv.armor[1] = Some(chest);
        let mut sword =
            ItemStack::new("minecraft:diamond_sword", 1, 0);
        sword.nbt = Some(vec![0x0A, 6]);
        let sword_id = sword.stack_id;
        inv.enchantments.insert(
            sword_id,
            vec![("sharpness".to_string(), 1)],
        );
        inv.cursor = Some(sword);
        inv.sync_packets(7);
        assert_eq!(inv.nbt_provenance.len(), 2);
        inv.damage.remove(&chest_id);
        inv.enchantments.remove(&sword_id);
        inv.sync_packets(7);
        assert_eq!(inv.armor[1].as_ref().unwrap().nbt, None);
        assert_eq!(inv.cursor.as_ref().unwrap().nbt, None);
        assert!(inv.nbt_provenance.is_empty());
    }
}

// ---------------------------------------------------------------------------
// BH-lane16: creative exactness + transaction atomicity (2026-12-15).
// Velors read: velors-world player_inventory.rs (304 lines,
// suitable_hotbar/add_and_pick adapted above) + velors-client
// creative.rs (2390 lines, Java tab/search UI — Bedrock menu order is
// the 1713-entry catalog above, no group field in protocol 766).
// ---------------------------------------------------------------------------
#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_lane16 {
    use super::*;
    fn info(c: u8, slot: u8) -> SlotInfo {
        SlotInfo { container_id: c, slot, stack_id: 0, dynamic_id: None }
    }
    fn mv(count: u8, src: SlotInfo, dst: SlotInfo) -> StackAction {
        StackAction::Move { raw_type: 0, count, src, dst }
    }

    #[test]
    fn creative_create_exact_form_and_creative_only() {
        // Enchanted book entry carries NBT; staged + placed stack keep it.
        let idx = creative_catalog().iter()
            .position(|e| e.name == "minecraft:enchanted_book" && e.nbt_b64.is_some())
            .unwrap();
        let mut inv = Inventory::new(1);
        inv.apply_stack_actions(&[
            StackAction::CreativeCreate { entry_id: idx as u64 + 1, repetitions: 1 },
            mv(1, info(CONTAINER_CREATED_OUTPUT, CREATED_OUTPUT_SLOT),
               info(CONTAINER_HOTBAR, 0)),
        ]);
        let placed = inv.inventory[0].as_ref().unwrap();
        assert_eq!(placed.name, "minecraft:enchanted_book");
        assert!(placed.nbt.is_some(), "NBT form lost in creative pick");
        // Wall entry keeps its block-state pose.
        let widx = creative_catalog().iter()
            .position(|e| e.name == "minecraft:cobblestone_wall").unwrap();
        let mut inv = Inventory::new(1);
        inv.apply_stack_actions(&[
            StackAction::CreativeCreate { entry_id: widx as u64 + 1, repetitions: 1 },
        ]);
        assert_ne!(inv.created_item.as_ref().unwrap().block_runtime_id, 0);
        // Survival cannot mint catalog items; entry 0 is not entry 1.
        let mut surv = Inventory::new(0);
        let (_, notes, _) = surv.apply_stack_actions(&[
            StackAction::CreativeCreate { entry_id: 1, repetitions: 1 },
        ]);
        assert!(surv.created_item.is_none());
        assert!(notes.iter().any(|n| n.contains("rejected")));
        let mut inv = Inventory::new(1);
        inv.apply_stack_actions(&[
            StackAction::CreativeCreate { entry_id: 0, repetitions: 1 },
        ]);
        assert!(inv.created_item.is_none());
    }

    #[test]
    fn move_swap_into_wrong_slot_never_destroys() {
        let mut inv = Inventory::new(0);
        inv.inventory[0] = Some(ItemStack::new("minecraft:diamond", 5, 0));
        // Diamond into helmet slot / offhand: rejected, source intact.
        inv.apply_stack_actions(&[mv(5, info(CONTAINER_HOTBAR, 0), info(CONTAINER_ARMOR, 0))]);
        assert_eq!(inv.inventory[0].as_ref().unwrap().count, 5);
        assert!(inv.armor[0].is_none());
        inv.apply_stack_actions(&[mv(5, info(CONTAINER_HOTBAR, 0), info(CONTAINER_OFFHAND, 0))]);
        assert_eq!(inv.inventory[0].as_ref().unwrap().count, 5);
        // Swap diamond with worn helmet: rejected both ways.
        inv.armor[0] = Some(ItemStack::new("minecraft:iron_helmet", 1, 0));
        inv.apply_stack_actions(&[StackAction::Swap {
            src: info(CONTAINER_HOTBAR, 0), dst: info(CONTAINER_ARMOR, 0),
        }]);
        assert_eq!(inv.inventory[0].as_ref().unwrap().name, "minecraft:diamond");
        assert_eq!(inv.armor[0].as_ref().unwrap().name, "minecraft:iron_helmet");
        // Valid equip move still works.
        inv.inventory[1] = Some(ItemStack::new("minecraft:diamond_boots", 1, 0));
        inv.apply_stack_actions(&[mv(1, info(CONTAINER_HOTBAR, 1), info(CONTAINER_ARMOR, 3))]);
        assert_eq!(inv.armor[3].as_ref().unwrap().name, "minecraft:diamond_boots");
        // Self-move / self-swap are no-ops.
        inv.apply_stack_actions(&[mv(2, info(CONTAINER_HOTBAR, 0), info(CONTAINER_HOTBAR, 0))]);
        assert_eq!(inv.inventory[0].as_ref().unwrap().count, 5);
    }

    #[test]
    fn partial_move_and_merge_keep_enchants_and_nbt() {
        let mut inv = Inventory::new(0);
        let mut sword = ItemStack::new("minecraft:diamond_sword", 1, 0);
        sword.nbt = Some(vec![9, 9]);
        let sid = sword.stack_id;
        inv.inventory[0] = Some(sword);
        inv.enchantments.insert(sid, vec![("sharpness".into(), 5)]);
        inv.damage.insert(sid, 40);
        // Move to empty slot: nbt + side-data follow.
        inv.apply_stack_actions(&[mv(1, info(CONTAINER_HOTBAR, 0), info(CONTAINER_HOTBAR, 2))]);
        let moved = inv.inventory[2].as_ref().unwrap();
        assert_eq!(moved.nbt.as_deref(), Some(&[9u8, 9][..]));
        assert_eq!(inv.damage_of(moved), 40);
        assert!(!inv.enchantments_of(moved).is_empty());
        // Partial move of a plain stack keeps remainder; NBT stack
        // does not merge into plain same-name stack (swap instead).
        let mut inv = Inventory::new(0);
        let mut named = ItemStack::new("minecraft:stone", 10, 0);
        named.nbt = Some(vec![1]);
        inv.inventory[0] = Some(named);
        inv.inventory[1] = Some(ItemStack::new("minecraft:stone", 10, 0));
        inv.apply_stack_actions(&[mv(10, info(CONTAINER_HOTBAR, 0), info(CONTAINER_HOTBAR, 1))]);
        assert_eq!(inv.inventory[0].as_ref().unwrap().count, 10);
        assert_eq!(inv.inventory[1].as_ref().unwrap().count, 10);
        assert!(inv.inventory[1].as_ref().unwrap().nbt.is_some());
        // add_to_inventory: NBT form placed whole, not merged/plain.
        let mut inv = Inventory::new(0);
        inv.inventory[0] = Some(ItemStack::new("minecraft:enchanted_book", 1, 0));
        let mut book = ItemStack::new("minecraft:enchanted_book", 1, 0);
        book.nbt = Some(vec![7]);
        assert_eq!(inv.add_to_inventory(&book), 0);
        assert!(inv.inventory.iter().flatten().any(|s| s.nbt.as_deref() == Some(&[7u8][..])));
    }

    #[test]
    fn creative_drop_capped_and_suitable_hotbar() {
        let mut inv = Inventory::new(1);
        let entry = creative_entry_id("minecraft:diamond").unwrap();
        let (_, _, drops) = inv.apply_stack_actions(&[
            StackAction::CreativeCreate { entry_id: entry, repetitions: 1 },
            StackAction::Drop {
                count: 255,
                src: info(CONTAINER_CREATED_OUTPUT, CREATED_OUTPUT_SLOT),
                randomly: false,
            },
        ]);
        assert_eq!(drops.len(), 1);
        assert_eq!(drops[0].0.count, 64);
        // Velors suitable_hotbar: empty scan, then unenchanted.
        let mut inv = Inventory::new(1);
        for i in 0..9 {
            inv.inventory[i] = Some(ItemStack::new("minecraft:stone", 1, 0));
        }
        let sid = inv.inventory[3].as_ref().unwrap().stack_id;
        inv.enchantments.insert(sid, vec![("sharpness".into(), 1)]);
        inv.selected_slot = 3;
        assert_eq!(inv.suitable_hotbar_slot(), 4);
        inv.inventory[5] = None;
        assert_eq!(inv.suitable_hotbar_slot(), 5);
        // Creative pick-block lands in suitable slot, selected.
        assert!(inv.pick_block("minecraft:diamond_block"));
        assert_eq!(inv.selected_slot, 5);
        assert_eq!(inv.inventory[5].as_ref().unwrap().name, "minecraft:diamond_block");
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_lane_i_velors {
    use super::*;
    #[test]
    fn shield_durability_via_velors_blocking_rules() {
        let mut inv = Inventory::new(0);
        inv.offhand[0] = Some(ItemStack::new("minecraft:shield", 1, 0));
        assert_eq!(inv.damage_shield_at(SlotRef::Offhand, 2.9), (0, false));
        assert_eq!(inv.damage_shield_at(SlotRef::Offhand, 3.0), (4, false));
        assert_eq!(inv.damage_shield_at(SlotRef::Offhand, 10.5), (11, false));
    }
    #[test]
    fn epf_velors_damage_protection_factors() {
        // Velors damage_protection definitions: level L
        // contributes factor*L (via gameplay::armor_epf_total).
        // Protection IV = 4 generic; fire adds
        // Fire Protection IV at 2/level = 8, total 12.
        let mut inv = Inventory::new(0);
        let chest = ItemStack::new("minecraft:diamond_chestplate", 1, 0);
        inv.enchantments.insert(chest.stack_id, vec![
            ("protection".into(), 4),
            ("fire_protection".into(), 4),
        ]);
        inv.armor[1] = Some(chest);
        assert_eq!(inv.protection_epf_total("generic"), 4);
        assert_eq!(inv.protection_epf_total("fire"), 12);
        assert_eq!(inv.protection_epf_total("lava"), 12);
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_inventory_bundle {
    use super::*;
    fn filled_bundle(name: &str, count: i32) -> ItemStack {
        let mut a = ItemStack::new(name, count, 0);
        a.bundle = Some(Box::new(packets::BundleData {
            items: vec![ItemStack::new("minecraft:stone", 3, 0)],
            selected: 0,
        }));
        a
    }
    #[test]
    fn bundle_items_field_empty_vs_filled() {
        let plain = ItemStack::new("minecraft:bundle", 1, 0);
        let mut empty_some = ItemStack::new("minecraft:bundle", 1, 0);
        empty_some.bundle = Some(Box::default());
        let filled = filled_bundle("minecraft:bundle", 1);
        assert!(bundle_is_empty(&plain) && bundle_is_empty(&empty_some));
        assert!(bundle_non_empty(&filled));
        assert_eq!(filled.bundle_items()[0].count, 3);
        // None == Some(empty) mergeable; filled != empty.
        assert!(stacks_mergeable(&plain, &empty_some));
        assert!(!stacks_mergeable(&plain, &filled));
        // selected is UI-only: equal items, other selection.
        let mut other_sel = filled_bundle("minecraft:bundle", 1);
        other_sel.bundle.as_mut().unwrap().selected = -1;
        assert!(stacks_mergeable(&filled, &other_sel));
    }
    #[test]
    fn same_item_delegates_bundle_identity_to_packets() {
        // Independently built (fresh inner/outer ids, other
        // selection) nested bundles are the same item; order
        // and inner count are identity.
        let nested = |selected: i32, inner_count: i32| {
            let mut inner =
                ItemStack::new("minecraft:bundle", 1, 0);
            inner.bundle = Some(Box::new(packets::BundleData {
                items: vec![ItemStack::new(
                    "minecraft:stone",
                    inner_count,
                    0,
                )],
                selected,
            }));
            let mut outer =
                ItemStack::new("minecraft:bundle", 1, 0);
            outer.bundle = Some(Box::new(packets::BundleData {
                items: vec![
                    inner,
                    ItemStack::new("minecraft:dirt", 2, 0),
                ],
                selected,
            }));
            outer
        };
        let a = nested(0, 3);
        assert!(same_item(&a, &nested(-1, 3)));
        assert!(stacks_mergeable(&a, &nested(-1, 3)));
        assert!(!same_item(&a, &nested(0, 4)));
        let mut reordered = nested(0, 3);
        reordered.bundle.as_mut().unwrap().items.reverse();
        assert!(!same_item(&a, &reordered));
        // Outer NBT is not same_item identity (callers gate it).
        let mut nbt = nested(0, 3);
        nbt.nbt = Some(vec![1]);
        assert!(same_item(&a, &nbt));
        assert!(!stacks_mergeable(&a, &nbt));
    }
    #[test]
    fn filled_bundle_split_and_partial_clone_never_duplicate() {
        // Partial split: contents stay with original.
        let mut a = filled_bundle("minecraft:bundle", 2);
        let part = split_stack(&mut a, 1).unwrap();
        assert!(part.bundle.is_none() && bundle_non_empty(&a));
        assert_ne!(part.stack_id, a.stack_id);
        // Whole split: contents move, original cleared.
        let mut b = filled_bundle("minecraft:bundle", 1);
        let whole = split_stack(&mut b, 1).unwrap();
        assert!(bundle_non_empty(&whole) && b.bundle.is_none());
        // split_clone_count: partial fresh+no bundle, whole keeps.
        let c = filled_bundle("minecraft:bundle", 2);
        let pc = split_clone_count(&c, 1);
        assert!(pc.bundle.is_none() && pc.stack_id != c.stack_id);
        let wc = split_clone_count(&c, 2);
        assert!(bundle_non_empty(&wc) && wc.stack_id == c.stack_id);
    }
    #[test]
    fn filled_bundle_add_placed_whole_never_merged() {
        let mut inv = Inventory::new(0);
        inv.inventory[0] =
            Some(ItemStack::new("minecraft:bundle", 1, 0));
        let filled = filled_bundle("minecraft:bundle", 1);
        assert_eq!(inv.add_to_inventory(&filled), 0);
        // Not merged into slot 0; placed whole in slot 1, id kept.
        assert_eq!(inv.inventory[0].as_ref().unwrap().count, 1);
        let placed = inv.inventory[1].as_ref().unwrap();
        assert!(bundle_non_empty(placed));
        assert_eq!(placed.stack_id, filled.stack_id);
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_merge_split_audit {
    use super::*;

    #[test]
    fn add_nonpositive_never_subtracts_or_places() {
        let mut inv = Inventory::new(0);
        inv.inventory[0] =
            Some(ItemStack::new("minecraft:stone", 10, 0));
        assert_eq!(inv.add_to_inventory(
            &ItemStack::new("minecraft:stone", -5, 0)), 0);
        assert_eq!(inv.add_prefer_selected(
            &ItemStack::new("minecraft:stone", 0, 0)), 0);
        assert_eq!(inv.inventory[0].as_ref().unwrap().count, 10);
        assert!(inv.inventory[1].is_none());
    }

    #[test]
    fn prefer_selected_caps_at_stack_limit() {
        // 100 stone, selected slot empty: 64 there, 36 in the
        // next empty slot, never a 100-stack in one slot.
        let mut inv = Inventory::new(0);
        inv.selected_slot = 4;
        assert_eq!(inv.add_prefer_selected(
            &ItemStack::new("minecraft:stone", 100, 0)), 0);
        assert_eq!(inv.inventory[4].as_ref().unwrap().count, 64);
        assert_eq!(inv.count_item("minecraft:stone"), 100);
        assert!(inv.inventory.iter().flatten()
            .all(|s| s.count <= 64));
        // 16-limit item caps at 16 in the selected slot.
        let mut inv = Inventory::new(0);
        assert_eq!(inv.add_prefer_selected(
            &ItemStack::new("minecraft:egg", 20, 0)), 0);
        assert_eq!(inv.inventory[0].as_ref().unwrap().count, 16);
        assert_eq!(inv.count_item("minecraft:egg"), 20);
    }

    #[test]
    fn prefer_selected_never_merges_into_side_data() {
        // Enchanted selected stack + plain incoming: plain
        // pieces must not inherit the enchantment by merging.
        let mut inv = Inventory::new(0);
        let cur = ItemStack::new("minecraft:stone", 10, 0);
        inv.enchantments.insert(
            cur.stack_id, vec![("sharpness".into(), 1)]);
        inv.inventory[0] = Some(cur);
        assert_eq!(inv.add_prefer_selected(
            &ItemStack::new("minecraft:stone", 5, 0)), 0);
        assert_eq!(inv.inventory[0].as_ref().unwrap().count, 10);
        let plain = inv.inventory.iter().flatten()
            .find(|s| s.count == 5).unwrap();
        assert!(inv.enchantments_of(plain).is_empty());
    }

    #[test]
    fn over_limit_side_data_add_is_leftover_whole() {
        // Two enchanted swords (limit 1) as one stack: not
        // placed over-limit, not split (side-data would be
        // lost/duplicated) -- all leftover for caller drop.
        let mut inv = Inventory::new(0);
        let sword = ItemStack::new("minecraft:diamond_sword", 2, 0);
        inv.enchantments.insert(
            sword.stack_id, vec![("sharpness".into(), 5)]);
        assert_eq!(inv.add_to_inventory(&sword), 2);
        assert!(inv.inventory.iter().all(|s| s.is_none()));
    }

    #[test]
    fn split_clone_count_conserves_pieces() {
        let stack = ItemStack::new("minecraft:stone", 10, 0);
        assert_eq!(split_clone_count(&stack, 64).count, 10);
        assert_eq!(split_clone_count(&stack, -3).count, 0);
        assert_eq!(split_clone_count(&stack, 4).count, 4);
    }

    #[test]
    fn consume_one_keeps_remainder_enchants() {
        let mut inv = Inventory::new(0);
        let food =
            ItemStack::new("minecraft:enchanted_golden_apple", 3, 0);
        inv.enchantments.insert(
            food.stack_id, vec![("protection".into(), 1)]);
        inv.inventory[0] = Some(food);
        assert_eq!(inv.consume_one_held().as_deref(),
            Some("minecraft:enchanted_golden_apple"));
        let rest = inv.inventory[0].as_ref().unwrap();
        assert_eq!(rest.count, 2);
        assert!(!inv.enchantments_of(rest).is_empty());
    }

    #[test]
    fn merge_caps_and_split_conservation_via_move() {
        // 60 + move 10 onto it: dst caps at 64, 6 stay on src.
        let mut inv = Inventory::new(0);
        inv.inventory[0] =
            Some(ItemStack::new("minecraft:stone", 10, 0));
        inv.inventory[1] =
            Some(ItemStack::new("minecraft:stone", 60, 0));
        let info = |slot: u8| SlotInfo {
            container_id: CONTAINER_HOTBAR, slot,
            stack_id: 0, dynamic_id: None,
        };
        inv.apply_stack_actions(&[StackAction::Move {
            raw_type: 0, count: 10, src: info(0), dst: info(1),
        }]);
        assert_eq!(inv.inventory[1].as_ref().unwrap().count, 64);
        assert_eq!(inv.inventory[0].as_ref().unwrap().count, 6);
        // Different meta never merges (swap on whole move).
        let mut inv = Inventory::new(0);
        inv.inventory[0] =
            Some(ItemStack::new("minecraft:stone", 10, 1));
        inv.inventory[1] =
            Some(ItemStack::new("minecraft:stone", 10, 0));
        inv.apply_stack_actions(&[StackAction::Move {
            raw_type: 0, count: 10, src: info(0), dst: info(1),
        }]);
        assert_eq!(inv.inventory[0].as_ref().unwrap().meta, 0);
        assert_eq!(inv.inventory[1].as_ref().unwrap().meta, 1);
    }
}

// ---------------------------------------------------------------------------
// BH inventory lane: bundle Move insert/pickup (Velors room via
// items::BundleContents), curse-of-binding lock, durability shape
// gate, Velors equipment ordinals. Checklist BH04/BH71/BH77/BH85.
// ---------------------------------------------------------------------------
#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_inventory_velors {
    use super::*;
    fn info(c: u8, slot: u8) -> SlotInfo {
        SlotInfo { container_id: c, slot, stack_id: 0, dynamic_id: None }
    }
    fn mv(count: u8, src: SlotInfo, dst: SlotInfo) -> StackAction {
        StackAction::Move { raw_type: 0, count, src, dst }
    }
    fn bundle_with(items: Vec<ItemStack>) -> ItemStack {
        let mut b = ItemStack::new("minecraft:bundle", 1, 0);
        items::BundleContents { items, selected: -1 }.store_into(&mut b);
        b
    }

    #[test]
    fn bundle_move_insert_partial_by_velors_room() {
        // 60 stone inside (60/64); an egg weighs 4/64, so of
        // 16 eggs exactly 1 fits, 15 stay on the cursor.
        let mut inv = Inventory::new(0);
        inv.inventory[0] = Some(bundle_with(vec![
            ItemStack::new("minecraft:stone", 60, 0)]));
        inv.cursor = Some(ItemStack::new("minecraft:egg", 16, 0));
        assert_eq!(bundle_room_for(
            inv.inventory[0].as_ref().unwrap(), "minecraft:egg"), 1);
        let (_, notes, _) = inv.apply_stack_actions(&[mv(
            16, info(CONTAINER_CURSOR, 0), info(CONTAINER_HOTBAR, 0))]);
        assert!(notes.iter().any(|n| n.contains("bundle insert")),
            "{notes:?}");
        assert_eq!(inv.pending_bundle_sounds,
            vec![velors_items::bundle::INSERT]);
        assert_eq!(inv.cursor.as_ref().unwrap().count, 15);
        let bundle = inv.inventory[0].as_ref().unwrap();
        assert_eq!(bundle.name, "minecraft:bundle");
        assert_eq!(bundle_weight_fraction(bundle), 1.0);
        let contents = items::BundleContents::take_from(bundle);
        assert_eq!(contents.items.iter()
            .map(|s| (s.name.as_str(), s.count)).collect::<Vec<_>>(),
            vec![("minecraft:egg", 1), ("minecraft:stone", 60)]);
    }

    #[test]
    fn bundle_move_pickup_and_side_data_never_inserts() {
        // Cursor bundle placed onto stone picks the stone up.
        let mut inv = Inventory::new(0);
        inv.inventory[2] = Some(ItemStack::new("minecraft:stone", 10, 0));
        inv.cursor = Some(ItemStack::new("minecraft:bundle", 1, 0));
        inv.apply_stack_actions(&[mv(
            1, info(CONTAINER_CURSOR, 0), info(CONTAINER_HOTBAR, 2))]);
        assert!(inv.inventory[2].is_none());
        let bundle = inv.cursor.as_ref().unwrap();
        assert_eq!(bundle_weight_fraction(bundle), 10.0 / 64.0);
        assert_eq!(items::BundleContents::take_from(bundle)
            .items[0].count, 10);
        // Enchanted sword onto an empty bundle: inserts and
        // fills it, side-data keyed to the inner stack id
        // (wave2; was click-swap, enchantments preserved
        // either way -- detail in tests_wave2_bundle_enchant).
        let mut inv = Inventory::new(0);
        inv.inventory[0] = Some(ItemStack::new("minecraft:bundle", 1, 0));
        let sword = ItemStack::new("minecraft:diamond_sword", 1, 0);
        inv.enchantments.insert(
            sword.stack_id, vec![("sharpness".into(), 5)]);
        inv.cursor = Some(sword);
        inv.apply_stack_actions(&[mv(
            1, info(CONTAINER_CURSOR, 0), info(CONTAINER_HOTBAR, 0))]);
        assert!(inv.cursor.is_none());
        let bundle = inv.inventory[0].as_ref().unwrap();
        assert_eq!(bundle.name, "minecraft:bundle");
        assert_eq!(bundle_weight_fraction(bundle), 1.0);
        let inner = &items::BundleContents::take_from(bundle).items[0];
        assert_eq!(inner.name, "minecraft:diamond_sword");
        assert!(!inv.enchantments_of(inner).is_empty());
    }

    #[test]
    fn curse_of_binding_locks_worn_armor() {
        let mut inv = Inventory::new(0);
        let helmet = ItemStack::new("minecraft:iron_helmet", 1, 0);
        inv.enchantments.insert(
            helmet.stack_id, vec![("curse_of_binding".into(), 1)]);
        inv.armor[0] = Some(helmet);
        // Move out, swap out, drop: all rejected, helmet stays.
        inv.apply_stack_actions(&[mv(
            1, info(CONTAINER_ARMOR, 0), info(CONTAINER_HOTBAR, 0))]);
        inv.apply_stack_actions(&[StackAction::Swap {
            src: info(CONTAINER_ARMOR, 0),
            dst: info(CONTAINER_HOTBAR, 0),
        }]);
        let (_, _, drops) = inv.apply_stack_actions(
            &[StackAction::Drop {
                count: 1, src: info(CONTAINER_ARMOR, 0),
                randomly: false,
            }]);
        assert!(drops.is_empty());
        assert_eq!(inv.armor[0].as_ref().unwrap().name,
            "minecraft:iron_helmet");
        assert!(inv.inventory[0].is_none());
        // Legacy removal is invalid too; restating it is fine.
        let remove = InventoryAction {
            source: 0, window: Some(120), flags: None, slot: 0,
            old_item: None, new_item: None,
        };
        assert!(!inv.apply_legacy_actions(&[remove], None).valid);
        assert!(inv.armor[0].is_some());
        // Creative may remove it; death still drops it.
        inv.gamemode = 1;
        inv.apply_stack_actions(&[mv(
            1, info(CONTAINER_ARMOR, 0), info(CONTAINER_HOTBAR, 0))]);
        assert!(inv.armor[0].is_none());
        assert_eq!(inv.inventory[0].as_ref().unwrap().name,
            "minecraft:iron_helmet");
    }

    #[test]
    fn durability_shape_gate_and_equipment_ordinals() {
        assert_eq!(max_durability("minecraft:diamond_pickaxe"), 1561);
        assert_eq!(max_durability("minecraft:leather_helmet"), 55);
        for name in ["minecraft:iron_ingot", "minecraft:diamond_block",
                     "minecraft:golden_carrot",
                     "minecraft:iron_horse_armor",
                     "minecraft:chainmail_sword", "minecraft:stone"] {
            assert_eq!(max_durability(name), 0, "{name}");
        }
        assert_eq!(equip_slot("minecraft:elytra"), Some(1));
        assert_eq!(equip_slot("minecraft:shield"), Some(4));
        assert_eq!(equip_slot("minecraft:zombie_head"), Some(0));
        let inv = Inventory::new(0);
        assert_eq!(inv.slot_index("armor.head"),
            Some(SlotRef::Armor(0)));
        assert_eq!(inv.slot_index("armor.body"),
            Some(SlotRef::Armor(1)));
        assert_eq!(inv.slot_index("armor.feet"),
            Some(SlotRef::Armor(3)));
        assert_eq!(inv.slot_index("armor.mainhand"), None);
        assert_eq!(inv.slot_index("armor.saddle"), None);
    }
}

// ---------------------------------------------------------------------------
// BH wave2 inventory: bundle enchant/damage side-data, per-point
// Unbreaking, MineBlock anti-repair, enchant re-id.
// ---------------------------------------------------------------------------
#[cfg(all(test, feature = "core-tests"))]
mod tests_wave2_bundle_enchant {
    use super::*;
    fn info(c: u8, slot: u8) -> SlotInfo {
        SlotInfo { container_id: c, slot, stack_id: 0, dynamic_id: None }
    }
    fn mv(count: u8, src: SlotInfo, dst: SlotInfo) -> StackAction {
        StackAction::Move { raw_type: 0, count, src, dst }
    }

    #[test]
    fn enchanted_damaged_sword_bundle_round_trip() {
        // Insert: enchanted+damaged sword fills empty bundle,
        // inner stack keeps id so side-tables resolve inside.
        let mut inv = Inventory::new(0);
        inv.inventory[0] = Some(ItemStack::new("minecraft:bundle", 1, 0));
        let sword = ItemStack::new("minecraft:diamond_sword", 1, 0);
        let sid = sword.stack_id;
        inv.enchantments.insert(sid, vec![("sharpness".into(), 5)]);
        inv.damage.insert(sid, 40);
        inv.cursor = Some(sword);
        inv.apply_stack_actions(&[mv(
            1, info(CONTAINER_CURSOR, 0), info(CONTAINER_HOTBAR, 0))]);
        assert!(inv.cursor.is_none());
        let bundle = inv.inventory[0].as_ref().unwrap().clone();
        assert_eq!(bundle_weight_fraction(&bundle), 1.0);
        let mut contents = items::BundleContents::take_from(&bundle);
        let inner = contents.remove_one().unwrap();
        assert_eq!(inner.stack_id, sid);
        assert_eq!(inv.damage_of(&inner), 40);
        assert_eq!(
            gameplay::enchant_level(&inv.enchantments_of(&inner), "sharpness"),
            5);
        // Pickup: cursor bundle onto enchanted sword picks it up
        // whole; onto a non-empty bundle it cannot fit (swap).
        let mut inv = Inventory::new(0);
        let sword = ItemStack::new("minecraft:diamond_sword", 1, 0);
        inv.enchantments.insert(
            sword.stack_id, vec![("sharpness".into(), 5)]);
        inv.inventory[2] = Some(sword);
        inv.cursor = Some(ItemStack::new("minecraft:bundle", 1, 0));
        inv.apply_stack_actions(&[mv(
            1, info(CONTAINER_CURSOR, 0), info(CONTAINER_HOTBAR, 2))]);
        assert!(inv.inventory[2].is_none());
        let bundle = inv.cursor.as_ref().unwrap();
        let inner = &items::BundleContents::take_from(bundle).items[0];
        assert!(!inv.enchantments_of(inner).is_empty());
        // Non-empty bundle (1 stone) + sword: room 0, click-swap,
        // sword and its enchantment survive the swap.
        let mut inv = Inventory::new(0);
        let mut b = ItemStack::new("minecraft:bundle", 1, 0);
        items::BundleContents {
            items: vec![ItemStack::new("minecraft:stone", 1, 0)],
            selected: -1,
        }.store_into(&mut b);
        inv.inventory[0] = Some(b);
        let sword = ItemStack::new("minecraft:diamond_sword", 1, 0);
        inv.enchantments.insert(
            sword.stack_id, vec![("sharpness".into(), 5)]);
        inv.cursor = Some(sword);
        inv.apply_stack_actions(&[mv(
            1, info(CONTAINER_CURSOR, 0), info(CONTAINER_HOTBAR, 0))]);
        let placed = inv.inventory[0].as_ref().unwrap();
        assert_eq!(placed.name, "minecraft:diamond_sword");
        assert!(!inv.enchantments_of(placed).is_empty());
        assert!(bundle_non_empty(inv.cursor.as_ref().unwrap()));
    }

    #[test]
    fn damage_ref_unbreaking_per_point_and_no_orphans() {
        // Non-positive amount never repairs / stores negative.
        let mut inv = Inventory::new(0);
        inv.inventory[0] =
            Some(ItemStack::new("minecraft:diamond_sword", 1, 0));
        assert!(!inv.damage_ref(SlotRef::Inventory(0), -10));
        assert!(!inv.damage_ref(SlotRef::Inventory(0), 0));
        assert_eq!(
            inv.damage_of(inv.inventory[0].as_ref().unwrap()), 0);
        // Plain multi-point damage: exact, old id entries gone.
        let old_sid = inv.inventory[0].as_ref().unwrap().stack_id;
        inv.enchantments.insert(old_sid, vec![("sharpness".into(), 5)]);
        assert!(!inv.damage_ref(SlotRef::Inventory(0), 5));
        let cur = inv.inventory[0].as_ref().unwrap().clone();
        assert_eq!(inv.damage_of(&cur), 5);
        assert!(!inv.damage.contains_key(&old_sid));
        assert!(!inv.enchantments.contains_key(&old_sid));
        assert!(!inv.enchantments_of(&cur).is_empty());
        // Break: slot empty and side-tables removed, not orphaned.
        let sid = cur.stack_id;
        assert!(inv.damage_ref(SlotRef::Inventory(0), 100_000));
        assert!(inv.inventory[0].is_none());
        assert!(!inv.damage.contains_key(&sid));
        assert!(!inv.enchantments.contains_key(&sid));
        // Unbreaking III armor, 100-point hit: per-point rolls
        // consume some but (chance 0.7) not all-or-nothing:
        // P(all 100 consumed) = 0.7^100, P(none) = 0.3^100.
        let mut inv = Inventory::new(0);
        let chest = ItemStack::new("minecraft:diamond_chestplate", 1, 0);
        inv.enchantments.insert(
            chest.stack_id, vec![("unbreaking".into(), 3)]);
        inv.armor[1] = Some(chest);
        assert!(!inv.damage_ref(SlotRef::Armor(1), 100));
        let dmg = inv.damage_of(inv.armor[1].as_ref().unwrap());
        assert!(dmg > 0 && dmg < 100, "per-point unbreaking dmg={dmg}");
    }

    #[test]
    fn elytra_caps_at_limit_minus_one_never_breaks() {
        let mut inv = Inventory::new(0);
        inv.armor[1] = Some(ItemStack::new("minecraft:elytra", 1, 0));
        assert!(!inv.damage_ref(SlotRef::Armor(1), 100_000));
        let e = inv.armor[1].as_ref().unwrap();
        assert_eq!(inv.damage_of(e), max_durability("minecraft:elytra") - 1);
    }

    #[test]
    fn mine_block_never_repairs_and_enchant_reids() {
        let mut inv = Inventory::new(0);
        let sword = ItemStack::new("minecraft:diamond_sword", 1, 0);
        let sid = sword.stack_id;
        inv.damage.insert(sid, 100);
        inv.inventory[0] = Some(sword);
        // Client claims full durability (1561): no repair.
        inv.apply_stack_actions(&[StackAction::MineBlock {
            hotbar_slot: 0, durability: 1561,
            stack_id: sid,
        }]);
        assert_eq!(
            inv.damage_of(inv.inventory[0].as_ref().unwrap()), 100);
        // Client reports one more point of wear: accepted.
        inv.apply_stack_actions(&[StackAction::MineBlock {
            hotbar_slot: 0, durability: 1561 - 101,
            stack_id: sid,
        }]);
        assert_eq!(
            inv.damage_of(inv.inventory[0].as_ref().unwrap()), 101);
        // Wrong stack_id: ignored even though it reports wear.
        inv.apply_stack_actions(&[StackAction::MineBlock {
            hotbar_slot: 0, durability: 1561 - 500,
            stack_id: sid + 999_999,
        }]);
        assert_eq!(
            inv.damage_of(inv.inventory[0].as_ref().unwrap()), 101);
        // enchant_held: fresh id, enchantment follows, held dirty.
        let before = inv.inventory[0].as_ref().unwrap().stack_id;
        inv.held_dirty = false;
        inv.enchant_held("sharpness", 5, false).unwrap();
        let held = inv.inventory[0].as_ref().unwrap();
        assert_ne!(held.stack_id, before);
        assert_eq!(
            gameplay::enchant_level(&inv.enchantments_of(held), "sharpness"),
            5);
        assert_eq!(inv.damage_of(held), 101);
        assert!(inv.held_dirty);
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_container_creative_audit {
    use super::*;
    fn info(c: u8, slot: u8) -> SlotInfo {
        SlotInfo { container_id: c, slot, stack_id: 0, dynamic_id: None }
    }
    fn mv(count: u8, src: SlotInfo, dst: SlotInfo) -> StackAction {
        StackAction::Move { raw_type: 0, count, src, dst }
    }
    fn created() -> SlotInfo { info(CONTAINER_CREATED_OUTPUT, CREATED_OUTPUT_SLOT) }
    fn stage_diamonds(inv: &mut Inventory) {
        let entry = creative_entry_id("minecraft:diamond").unwrap();
        inv.apply_stack_actions(&[StackAction::CreativeCreate {
            entry_id: entry, repetitions: 1 }]);
        assert!(inv.created_item.is_some());
    }

    #[test]
    fn one_stage_funds_one_stack_per_request() {
        // Two full-stack Moves from one stage: second is a no-op;
        // a split drag (32+32) still works.
        let mut inv = Inventory::new(1);
        stage_diamonds(&mut inv);
        inv.apply_stack_actions(&[
            mv(64, created(), info(CONTAINER_HOTBAR, 0)),
            mv(64, created(), info(CONTAINER_HOTBAR, 1)),
        ]);
        assert_eq!(inv.inventory[0].as_ref().unwrap().count, 64);
        assert!(inv.inventory[1].is_none());
        let mut inv = Inventory::new(1);
        stage_diamonds(&mut inv);
        inv.apply_stack_actions(&[
            mv(32, created(), info(CONTAINER_HOTBAR, 0)),
            mv(32, created(), info(CONTAINER_HOTBAR, 1)),
            mv(1, created(), info(CONTAINER_HOTBAR, 2)),
        ]);
        assert_eq!(inv.inventory[0].as_ref().unwrap().count, 32);
        assert_eq!(inv.inventory[1].as_ref().unwrap().count, 32);
        assert!(inv.inventory[2].is_none());
    }

    #[test]
    fn creative_take_after_mode_switch_mints_nothing() {
        for action in [
            mv(64, created(), info(CONTAINER_HOTBAR, 0)),
            StackAction::Swap { src: created(),
                dst: info(CONTAINER_HOTBAR, 0) },
            StackAction::Drop { count: 64, src: created(),
                randomly: false },
        ] {
            let mut inv = Inventory::new(1);
            stage_diamonds(&mut inv);
            inv.gamemode = 0;
            let (_, _, drops) = inv.apply_stack_actions(&[action]);
            assert!(inv.inventory[0].is_none());
            assert!(drops.is_empty());
            assert!(inv.created_item.is_none());
        }
        // Menu close after mode switch: stage discarded,
        // crafting still returns.
        let mut inv = Inventory::new(1);
        stage_diamonds(&mut inv);
        inv.crafting[0] = Some(ItemStack::new("minecraft:stone", 3, 0));
        inv.gamemode = 0;
        let drops = inv.return_cursor_and_crafting();
        assert!(drops.is_empty());
        assert!(inv.inventory.iter().flatten()
            .all(|s| s.name != "minecraft:diamond"));
        assert!(inv.inventory.iter().flatten()
            .any(|s| s.name == "minecraft:stone" && s.count == 3));
    }

    #[test]
    fn spectator_stack_request_mutates_nothing() {
        let mut inv = Inventory::new(3);
        inv.inventory[0] = Some(ItemStack::new("minecraft:stone", 10, 0));
        let (touched, _, drops) = inv.apply_stack_actions(&[
            mv(10, info(CONTAINER_HOTBAR, 0), info(CONTAINER_CURSOR, 0)),
            StackAction::Drop { count: 10,
                src: info(CONTAINER_HOTBAR, 0), randomly: false },
        ]);
        assert_eq!(inv.inventory[0].as_ref().unwrap().count, 10);
        assert!(inv.cursor.is_none() && drops.is_empty());
        assert!(!touched.is_empty()); // response re-asserts slots
    }

    #[test]
    fn stale_stack_id_rejected_fresh_and_chained_accepted() {
        fn with_id(mut i: SlotInfo, id: i64) -> SlotInfo {
            i.stack_id = id;
            i
        }
        // Stale/forged id: move, drop and destroy all skip with
        // zero mutation (previously they acted on the occupant).
        let mut inv = Inventory::new(0);
        inv.inventory[0] =
            Some(ItemStack::new("minecraft:diamond", 10, 0));
        let real = inv.inventory[0].as_ref().unwrap().stack_id;
        let stale = real + 999_999;
        let (touched, notes, drops) = inv.apply_stack_actions(&[
            mv(10, with_id(info(CONTAINER_HOTBAR, 0), stale),
               info(CONTAINER_HOTBAR, 1)),
            StackAction::Drop { count: 10, randomly: false,
                src: with_id(info(CONTAINER_HOTBAR, 0), stale) },
            StackAction::Destroy { raw_type: 4, count: 10,
                src: with_id(info(CONTAINER_HOTBAR, 0), stale) },
            // Stale dst id on an occupied slot also rejects.
            mv(1, with_id(info(CONTAINER_HOTBAR, 0), real),
               with_id(info(CONTAINER_HOTBAR, 0), stale)),
        ]);
        assert_eq!(inv.inventory[0].as_ref().unwrap().count, 10);
        assert!(inv.inventory[1].is_none() && drops.is_empty());
        assert_eq!(notes.iter()
            .filter(|n| n.contains("stack_id mismatch")).count(), 4);
        assert!(!touched.is_empty()); // echo resyncs the client
        // Correct id moves; a chained drag in one request may
        // keep claiming the starting id after the partial
        // remove re-ids the source.
        let (_, notes, _) = inv.apply_stack_actions(&[
            mv(4, with_id(info(CONTAINER_HOTBAR, 0), real),
               info(CONTAINER_HOTBAR, 1)),
            mv(3, with_id(info(CONTAINER_HOTBAR, 0), real),
               info(CONTAINER_HOTBAR, 2)),
        ]);
        assert!(notes.iter()
            .all(|n| !n.contains("stack_id mismatch")), "{notes:?}");
        assert_eq!(inv.inventory[0].as_ref().unwrap().count, 3);
        assert_eq!(inv.inventory[1].as_ref().unwrap().count, 4);
        assert_eq!(inv.inventory[2].as_ref().unwrap().count, 3);
        // Claimed 0 stays tolerated (internal callers).
        inv.apply_stack_actions(&[
            mv(3, info(CONTAINER_HOTBAR, 0), info(CONTAINER_HOTBAR, 3))]);
        assert!(inv.inventory[0].is_none());
        assert_eq!(inv.inventory[3].as_ref().unwrap().count, 3);
    }

    #[test]
    fn survival_move_onto_creative_grid_destroys_nothing() {
        let mut inv = Inventory::new(0);
        inv.inventory[0] = Some(ItemStack::new("minecraft:stone", 10, 0));
        inv.apply_stack_actions(&[
            mv(10, info(CONTAINER_HOTBAR, 0), created())]);
        assert_eq!(inv.inventory[0].as_ref().unwrap().count, 10);
    }
}

/// Regression pin for the `knockback_candidate_rows_and_lore`
/// failure (bh-test-full4): the test expected Density IV's cost
/// window as 25..=45, but vanilla Density is weight 5 with
/// min_cost base 5 + 8 per level above first and max = min + 20
/// (I 5..=25, II 13..=33, III 21..=41, IV 29..=49, V 37..=57),
/// so production returning Some(29) was correct and the
/// expectation was the bug. Pin the whole ladder plus the exact
/// modified levels where the Bedrock table candidate flips, so
/// nobody "fixes" this by moving the production base to 1.
#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_density_cost_ladder {
    #[test]
    fn density_cost_window_is_the_vanilla_ladder() {
        for (level, min, max) in [
            (1, 5, 25),
            (2, 13, 33),
            (3, 21, 41),
            (4, 29, 49),
            (5, 37, 57),
        ] {
            assert_eq!(
                super::gameplay::enchant_min_cost("density", level),
                Some(min),
                "density {level} min_cost",
            );
            assert_eq!(
                super::gameplay::enchant_max_cost("density", level),
                Some(max),
                "density {level} max_cost",
            );
        }
        // Bedrock selection is min-cost-only: the candidate level
        // flips exactly at each level's min cost.
        for (modified, level) in [(28, 3), (29, 4), (36, 4), (37, 5)] {
            let rows = super::gameplay::enchant_candidate_rows(
                "minecraft:mace", modified);
            let density = rows.iter()
                .find(|r| r.name == "density")
                .expect("density row");
            assert_eq!(density.level, level,
                       "density level at modified {modified}");
            assert_eq!(density.weight, 5);
            assert!(!density.treasure);
        }
    }
}

// ---------------------------------------------------------------------------
// BH inventory lane (continued): created-budget Swap cap, MineBlock
// creative/break rules, destroyed-stack side-table purge, set_ref
// range-before-side-data. No Velors claim: Bedrock transaction
// semantics, local/adapted as the rest of this file.
// ---------------------------------------------------------------------------
#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_inventory_gaps2 {
    use super::*;
    fn info(c: u8, slot: u8) -> SlotInfo {
        SlotInfo { container_id: c, slot, stack_id: 0, dynamic_id: None }
    }
    fn created() -> SlotInfo {
        info(CONTAINER_CREATED_OUTPUT, CREATED_OUTPUT_SLOT)
    }

    #[test]
    fn partial_move_then_swap_created_never_exceeds_stage() {
        // One stage funds one stack across the WHOLE request,
        // whatever action shape takes it: Move 32 + Swap used
        // to yield 32 + 64.
        let mut inv = Inventory::new(1);
        let entry = creative_entry_id("minecraft:diamond").unwrap();
        inv.apply_stack_actions(&[
            StackAction::CreativeCreate {
                entry_id: entry, repetitions: 1 },
            StackAction::Move {
                raw_type: 0, count: 32, src: created(),
                dst: info(CONTAINER_HOTBAR, 0) },
            StackAction::Swap {
                src: created(), dst: info(CONTAINER_HOTBAR, 1) },
        ]);
        assert_eq!(inv.inventory[0].as_ref().unwrap().count, 32);
        assert_eq!(inv.inventory[1].as_ref().unwrap().count, 32);
        assert!(inv.created_item.is_none());
        // Full Move first: the Swap then gives nothing and the
        // occupant it would have displaced survives.
        let mut inv = Inventory::new(1);
        inv.inventory[1] =
            Some(ItemStack::new("minecraft:stone", 5, 0));
        inv.apply_stack_actions(&[
            StackAction::CreativeCreate {
                entry_id: entry, repetitions: 1 },
            StackAction::Move {
                raw_type: 0, count: 64, src: created(),
                dst: info(CONTAINER_HOTBAR, 0) },
            StackAction::Swap {
                src: created(), dst: info(CONTAINER_HOTBAR, 1) },
        ]);
        assert_eq!(inv.inventory[0].as_ref().unwrap().count, 64);
        let occ = inv.inventory[1].as_ref().unwrap();
        assert_eq!((occ.name.as_str(), occ.count),
            ("minecraft:stone", 5));
    }

    #[test]
    fn mine_block_creative_immune_and_breaks_at_limit() {
        // Creative: reported wear is ignored entirely.
        let mut inv = Inventory::new(1);
        inv.inventory[0] =
            Some(ItemStack::new("minecraft:diamond_sword", 1, 0));
        inv.apply_stack_actions(&[StackAction::MineBlock {
            hotbar_slot: 0, durability: 0, stack_id: 0 }]);
        let s = inv.inventory[0].as_ref().unwrap();
        assert_eq!(inv.damage_of(s), 0);
        // Survival at zero remaining durability: the tool
        // breaks and its side-tables die with it (no zombie
        // stack at damage == limit).
        let mut inv = Inventory::new(0);
        let sword = ItemStack::new("minecraft:diamond_sword", 1, 0);
        let sid = sword.stack_id;
        inv.enchantments.insert(
            sid, vec![("sharpness".into(), 5)]);
        inv.inventory[0] = Some(sword);
        inv.apply_stack_actions(&[StackAction::MineBlock {
            hotbar_slot: 0, durability: 0, stack_id: 0 }]);
        assert!(inv.inventory[0].is_none());
        assert!(!inv.damage.contains_key(&sid));
        assert!(!inv.enchantments.contains_key(&sid));
        // Elytra caps at limit-1 and never breaks this way.
        let mut inv = Inventory::new(0);
        inv.inventory[0] =
            Some(ItemStack::new("minecraft:elytra", 1, 0));
        inv.apply_stack_actions(&[StackAction::MineBlock {
            hotbar_slot: 0, durability: 0, stack_id: 0 }]);
        let e = inv.inventory[0].as_ref().unwrap();
        assert_eq!(inv.damage_of(e),
            max_durability("minecraft:elytra") - 1);
    }

    #[test]
    fn destroyed_stacks_purge_side_data_partial_keeps_it() {
        // Destroy whole: enchantments/damage gone.
        let mut inv = Inventory::new(0);
        let sword = ItemStack::new("minecraft:diamond_sword", 1, 0);
        let sid = sword.stack_id;
        inv.damage.insert(sid, 10);
        inv.enchantments.insert(
            sid, vec![("sharpness".into(), 5)]);
        inv.inventory[0] = Some(sword);
        inv.apply_stack_actions(&[StackAction::Destroy {
            raw_type: 4, count: 1,
            src: info(CONTAINER_HOTBAR, 0) }]);
        assert!(inv.inventory[0].is_none());
        assert!(!inv.damage.contains_key(&sid));
        assert!(!inv.enchantments.contains_key(&sid));
        // Partial destroy: remainder keeps its side-data.
        let mut inv = Inventory::new(0);
        let food =
            ItemStack::new("minecraft:enchanted_golden_apple", 3, 0);
        inv.enchantments.insert(
            food.stack_id, vec![("protection".into(), 1)]);
        inv.inventory[0] = Some(food);
        inv.apply_stack_actions(&[StackAction::Destroy {
            raw_type: 4, count: 1,
            src: info(CONTAINER_HOTBAR, 0) }]);
        let rest = inv.inventory[0].as_ref().unwrap();
        assert_eq!(rest.count, 2);
        assert!(!inv.enchantments_of(rest).is_empty());
        // /clear whole + last consume + vanishing all purge.
        let mut inv = Inventory::new(0);
        let sword = ItemStack::new("minecraft:diamond_sword", 1, 0);
        let sid = sword.stack_id;
        inv.enchantments.insert(
            sid, vec![("sharpness".into(), 5)]);
        inv.inventory[0] = Some(sword);
        assert_eq!(inv.clear_items(None, -1), 1);
        assert!(!inv.enchantments.contains_key(&sid));
        let mut inv = Inventory::new(0);
        let food =
            ItemStack::new("minecraft:enchanted_golden_apple", 1, 0);
        let sid = food.stack_id;
        inv.enchantments.insert(
            sid, vec![("protection".into(), 1)]);
        inv.inventory[0] = Some(food);
        assert!(inv.consume_one_held().is_some());
        assert!(inv.inventory[0].is_none());
        assert!(!inv.enchantments.contains_key(&sid));
        let mut inv = Inventory::new(0);
        let cursed = ItemStack::new("minecraft:diamond_sword", 1, 0);
        let sid = cursed.stack_id;
        inv.enchantments.insert(
            sid, vec![("curse_of_vanishing".into(), 1)]);
        inv.inventory[0] = Some(cursed);
        let out = inv.take_death_drops(false);
        assert_eq!(out.vanished, 1);
        assert!(out.drops.is_empty());
        assert!(!inv.enchantments.contains_key(&sid));
    }

    #[test]
    fn set_ref_out_of_range_keeps_side_data() {
        // A rejected write must not eat the incoming stack's
        // enchantments/damage.
        let mut inv = Inventory::new(0);
        let sword = ItemStack::new("minecraft:diamond_sword", 1, 0);
        let sid = sword.stack_id;
        inv.damage.insert(sid, 42);
        inv.enchantments.insert(
            sid, vec![("sharpness".into(), 5)]);
        assert!(!inv.set_ref(SlotRef::Inventory(99), Some(sword)));
        assert_eq!(inv.damage.get(&sid), Some(&42));
        assert!(inv.enchantments.contains_key(&sid));
        assert!(!inv.set_ref(
            SlotRef::Armor(9),
            Some(ItemStack::new("minecraft:diamond_helmet", 1, 0))));
        assert!(!inv.set_ref(
            SlotRef::Crafting(9),
            Some(ItemStack::new("minecraft:stone", 1, 0))));
    }

    #[test]
    fn place_swap_from_armor_offhand_never_duplicates() {
        fn mv(count: u8, src: SlotInfo, dst: SlotInfo)
            -> StackAction
        {
            StackAction::Move { raw_type: 0, count, src, dst }
        }
        // Worn helmet moved whole onto dirt: the return
        // write into the armor slot is slot-type-invalid,
        // so the whole place-swap must reject with zero
        // mutation (it used to duplicate the helmet).
        let mut inv = Inventory::new(0);
        let helmet =
            ItemStack::new("minecraft:iron_helmet", 1, 0);
        inv.enchantments.insert(
            helmet.stack_id, vec![("protection".into(), 2)]);
        inv.armor[0] = Some(helmet);
        inv.inventory[0] =
            Some(ItemStack::new("minecraft:dirt", 5, 0));
        inv.apply_stack_actions(&[mv(
            1, info(CONTAINER_ARMOR, 0),
            info(CONTAINER_HOTBAR, 0))]);
        assert_eq!(inv.armor[0].as_ref().unwrap().name,
            "minecraft:iron_helmet");
        assert_eq!(inv.inventory[0].as_ref().unwrap().name,
            "minecraft:dirt");
        assert_eq!(inv.inventory[0].as_ref().unwrap().count, 5);
        // Exactly one helmet exists (the worn one).
        assert_eq!(inv.count_item("minecraft:iron_helmet"), 1);
        assert!(!inv.enchantments_of(
            inv.armor[0].as_ref().unwrap()).is_empty());
        // Same hole via the offhand whitelist.
        let mut inv = Inventory::new(0);
        inv.offhand[0] =
            Some(ItemStack::new("minecraft:shield", 1, 0));
        inv.inventory[0] =
            Some(ItemStack::new("minecraft:dirt", 5, 0));
        inv.apply_stack_actions(&[mv(
            1, info(CONTAINER_OFFHAND, 0),
            info(CONTAINER_HOTBAR, 0))]);
        assert_eq!(inv.offhand[0].as_ref().unwrap().name,
            "minecraft:shield");
        assert_eq!(inv.inventory[0].as_ref().unwrap().name,
            "minecraft:dirt");
        // Legit shapes still work: helmet onto another
        // helmet swaps, helmet to an empty slot moves,
        // inventory<->inventory place-swap swaps.
        let mut inv = Inventory::new(0);
        inv.armor[0] =
            Some(ItemStack::new("minecraft:iron_helmet", 1, 0));
        inv.inventory[0] =
            Some(ItemStack::new("minecraft:diamond_helmet", 1, 0));
        inv.apply_stack_actions(&[mv(
            1, info(CONTAINER_ARMOR, 0),
            info(CONTAINER_HOTBAR, 0))]);
        assert_eq!(inv.armor[0].as_ref().unwrap().name,
            "minecraft:diamond_helmet");
        assert_eq!(inv.inventory[0].as_ref().unwrap().name,
            "minecraft:iron_helmet");
        inv.apply_stack_actions(&[mv(
            1, info(CONTAINER_ARMOR, 0),
            info(CONTAINER_HOTBAR, 1))]);
        assert!(inv.armor[0].is_none());
        assert_eq!(inv.inventory[1].as_ref().unwrap().name,
            "minecraft:diamond_helmet");
        inv.inventory[2] =
            Some(ItemStack::new("minecraft:stone", 3, 0));
        inv.apply_stack_actions(&[mv(
            1, info(CONTAINER_HOTBAR, 0),
            info(CONTAINER_HOTBAR, 2))]);
        assert_eq!(inv.inventory[0].as_ref().unwrap().name,
            "minecraft:stone");
        assert_eq!(inv.inventory[2].as_ref().unwrap().name,
            "minecraft:iron_helmet");
    }

    #[test]
    fn nonpositive_stacks_hold_nothing() {
        fn mv(count: u8, src: SlotInfo, dst: SlotInfo)
            -> StackAction
        {
            StackAction::Move { raw_type: 0, count, src, dst }
        }
        // A count<=0 stack cannot license a place-swap.
        let mut inv = Inventory::new(0);
        inv.inventory[0] =
            Some(ItemStack::new("minecraft:stone", 0, 0));
        inv.inventory[1] =
            Some(ItemStack::new("minecraft:dirt", 5, 0));
        inv.apply_stack_actions(&[mv(
            1, info(CONTAINER_HOTBAR, 0),
            info(CONTAINER_HOTBAR, 1))]);
        assert_eq!(inv.inventory[1].as_ref().unwrap().name,
            "minecraft:dirt");
        assert_eq!(inv.inventory[1].as_ref().unwrap().count, 5);
        // count_item / clear / consume / death drops all
        // read it as empty, and clear/death purge it.
        let mut inv = Inventory::new(0);
        let ghost =
            ItemStack::new("minecraft:apple", -3, 0);
        let sid = ghost.stack_id;
        inv.enchantments.insert(
            sid, vec![("protection".into(), 1)]);
        inv.inventory[0] = Some(ghost);
        inv.inventory[1] =
            Some(ItemStack::new("minecraft:apple", 2, 0));
        assert_eq!(inv.count_item("minecraft:apple"), 2);
        assert!(inv.consume_one_held().is_none());
        assert!(inv.inventory[0].is_none());
        assert!(!inv.enchantments.contains_key(&sid));
        let mut inv = Inventory::new(0);
        inv.inventory[0] =
            Some(ItemStack::new("minecraft:apple", -3, 0));
        inv.inventory[1] =
            Some(ItemStack::new("minecraft:apple", 2, 0));
        assert_eq!(inv.clear_items(
            Some("minecraft:apple"), -1), 2);
        assert!(inv.inventory[0].is_none());
        assert!(inv.inventory[1].is_none());
        let mut inv = Inventory::new(0);
        inv.inventory[0] =
            Some(ItemStack::new("minecraft:apple", 0, 0));
        let out = inv.take_death_drops(false);
        assert!(out.drops.is_empty());
        assert_eq!(out.vanished, 0);
        assert!(inv.inventory[0].is_none());
    }
}

// ---------------------------------------------------------------------------
// Dupe-audit continuation: pick-block displaced-stack loss,
// swap atomicity against unbacked (truncated-vec) cells, and
// saturating arithmetic on grandfathered extreme counts.
// ---------------------------------------------------------------------------
#[cfg(all(test, feature = "core-tests"))]
mod tests_dupe_audit_continuation {
    use super::*;

    fn info(container_id: u8, slot: u8) -> SlotInfo {
        SlotInfo { container_id, slot, stack_id: 0, dynamic_id: None }
    }

    #[test]
    fn pick_block_displaced_moves_to_real_free_slot() {
        // Hotbar full, one free main slot AFTER the target:
        // the displaced stack used to be put back into the
        // just-emptied target and overwritten (destroyed).
        let mut inv = Inventory::new(1);
        for i in 0..36 {
            if i != 20 {
                inv.inventory[i] =
                    Some(ItemStack::new("minecraft:dirt", 1, 0));
            }
        }
        assert!(inv.pick_block("minecraft:diamond_block"));
        assert_eq!(inv.inventory[0].as_ref().unwrap().name,
            "minecraft:diamond_block");
        assert_eq!(inv.inventory[20].as_ref().unwrap().name,
            "minecraft:dirt");
        assert_eq!(inv.count_item("minecraft:dirt"), 35);
        // Completely full: displaced is creative-replaced and
        // its side-tables die with it (no orphan resurrection).
        let mut inv = Inventory::new(1);
        for i in 0..36 {
            inv.inventory[i] =
                Some(ItemStack::new("minecraft:dirt", 1, 0));
        }
        let sid = inv.inventory[0].as_ref().unwrap().stack_id;
        inv.damage.insert(sid, 3);
        assert!(inv.pick_block("minecraft:diamond_block"));
        assert_eq!(inv.count_item("minecraft:dirt"), 35);
        assert!(!inv.damage.contains_key(&sid));
    }

    #[test]
    fn swap_with_unbacked_slot_mutates_nothing() {
        // Truncated slot vec: hotbar/5 resolves but has no
        // cell. The first set used to land (clearing slot 0)
        // and the second fail, destroying the stack.
        let mut inv = Inventory::new(0);
        inv.inventory[0] =
            Some(ItemStack::new("minecraft:dirt", 5, 0));
        inv.inventory.truncate(1);
        inv.apply_stack_actions(&[StackAction::Swap {
            src: info(CONTAINER_HOTBAR, 0),
            dst: info(CONTAINER_HOTBAR, 5),
        }]);
        assert_eq!(inv.inventory[0].as_ref().unwrap().name,
            "minecraft:dirt");
        assert_eq!(inv.inventory[0].as_ref().unwrap().count, 5);
        // Creative swap onto an unbacked slot keeps the stage.
        let mut inv = Inventory::new(1);
        inv.inventory.truncate(1);
        inv.apply_stack_actions(&[
            StackAction::CreativeCreate {
                entry_id: creative_entry_id("minecraft:diamond")
                    .unwrap(),
                repetitions: 1,
            },
            StackAction::Swap {
                src: info(CONTAINER_CREATED_OUTPUT,
                    CREATED_OUTPUT_SLOT),
                dst: info(CONTAINER_HOTBAR, 5),
            },
        ]);
        assert!(inv.created_item.is_some());
        assert!(inv.inventory[0].is_none());
    }

    #[test]
    fn extreme_counts_saturate_never_overflow() {
        // Grandfathered near-i32::MIN merge target: room
        // arithmetic overflowed (debug panic / release wrap).
        // Now a ghost (count<=0) is empty, not a merge debt:
        // the add replaces it whole, nothing is eaten.
        let mut inv = Inventory::new(0);
        inv.inventory[0] = Some(ItemStack::new(
            "minecraft:stone", i32::MIN, 0));
        let leftover = inv.add_to_inventory(
            &ItemStack::new("minecraft:stone", 10, 0));
        assert_eq!(leftover, 0);
        assert_eq!(inv.inventory[0].as_ref().unwrap().count, 10);
        // count_item / clear-all over near-i32::MAX stacks.
        let mut inv = Inventory::new(0);
        inv.inventory[0] = Some(ItemStack::new(
            "minecraft:stone", i32::MAX, 0));
        inv.inventory[1] = Some(ItemStack::new(
            "minecraft:stone", i32::MAX, 0));
        assert_eq!(inv.count_item("minecraft:stone"), i32::MAX);
        assert_eq!(inv.clear_items(None, -1), i32::MAX);
        assert!(inv.inventory[0].is_none());
        assert!(inv.inventory[1].is_none());
        // Move onto a near-i32::MIN ghost: destination is
        // empty, the whole stack lands (no merge debt).
        let mut inv = Inventory::new(0);
        inv.inventory[0] =
            Some(ItemStack::new("minecraft:stone", 64, 0));
        inv.inventory[1] = Some(ItemStack::new(
            "minecraft:stone", i32::MIN, 0));
        inv.apply_stack_actions(&[StackAction::Move {
            raw_type: 0,
            count: 64,
            src: info(CONTAINER_HOTBAR, 0),
            dst: info(CONTAINER_HOTBAR, 1),
        }]);
        assert!(inv.inventory[0].is_none());
        assert_eq!(inv.inventory[1].as_ref().unwrap().count, 64);
        // XP helpers cap instead of overflowing.
        assert_eq!(death_xp_drop(i64::MAX), 100);
        assert!(xp_total_for_level(i64::MAX) > 0);
        assert_eq!(xp_for_next_level(i64::MAX), 0);
    }
}

// ---------------------------------------------------------------------------
// Ghost / wrong-slot worn gear + truncated-vec panics: a
// grandfathered count<=0 stack (or a plugin-placed piece in
// the wrong armor slot) is not worn, not held, not a shield;
// MineBlock/pick_block must not index past a truncated vec.
// ---------------------------------------------------------------------------
#[cfg(all(test, feature = "core-tests"))]
mod tests_ghost_worn_gear {
    use super::*;

    fn worn(inv: &mut Inventory, slot: usize, name: &str,
            count: i32, ench: &[(&str, i32)]) {
        let s = ItemStack::new(name, count, 0);
        if !ench.is_empty() {
            inv.enchantments.insert(s.stack_id,
                ench.iter().map(|(n, l)| (n.to_string(), *l)).collect());
        }
        inv.armor[slot] = Some(s);
    }

    #[test]
    fn ghost_and_wrong_slot_armor_gives_nothing() {
        // Ghost diamond set: no points/toughness/EPF, and a
        // hit does not wear (or break) the ghosts.
        let mut inv = Inventory::new(0);
        worn(&mut inv, 0, "minecraft:diamond_helmet", 0,
            &[("protection", 4), ("respiration", 3)]);
        worn(&mut inv, 1, "minecraft:diamond_chestplate", -1,
            &[("protection", 4)]);
        worn(&mut inv, 3, "minecraft:leather_boots", 0,
            &[("feather_falling", 4)]);
        assert_eq!(inv.armor_points(), 0);
        assert_eq!(inv.armor_toughness_total(), 0.0);
        assert_eq!(inv.protection_epf_total("generic"), 0);
        assert_eq!(inv.protection_epf_total("fall"), 0);
        assert_eq!(inv.respiration_level(), 0);
        assert!(!inv.wearing_leather_boots());
        assert!(inv.damage_armor_for_hit(20.0, "zombie").is_empty());
        assert!(inv.armor[0].is_some() && inv.armor[1].is_some());
        // Wrong slot: real diamond helmet in the boots cell
        // is carried, not worn.
        let mut inv = Inventory::new(0);
        worn(&mut inv, 3, "minecraft:diamond_helmet", 1,
            &[("protection", 4), ("respiration", 3)]);
        worn(&mut inv, 0, "minecraft:turtle_helmet", 0, &[]);
        assert_eq!(inv.armor_points(), 0);
        assert_eq!(inv.armor_toughness_total(), 0.0);
        assert_eq!(inv.protection_epf_total("generic"), 0);
        assert!(!inv.wearing_turtle_helmet());
        assert!(inv.damage_armor_for_hit(20.0, "zombie").is_empty());
        assert!(inv.damage.is_empty());
        // Correctly worn pieces still count in full.
        let mut inv = Inventory::new(0);
        worn(&mut inv, 0, "minecraft:diamond_helmet", 1,
            &[("protection", 4), ("respiration", 3)]);
        worn(&mut inv, 3, "minecraft:leather_boots", 1, &[]);
        assert_eq!(inv.armor_points(), 3 + 1);
        assert_eq!(inv.armor_toughness_total(), 2.0);
        assert_eq!(inv.protection_epf_total("generic"), 4);
        assert_eq!(inv.respiration_level(), 3);
        assert!(inv.wearing_leather_boots());
    }

    #[test]
    fn extra_armor_cell_shield_is_not_worn() {
        // Extended armor vec (grandfathered/plugin): cell 4
        // is not an armor slot, but a shield there matched
        // equip_slot == 4 (offhand), so worn_piece returned
        // it and protection_epf_total counted its Protection
        // as worn-armor EPF. Real worn pieces still count.
        let mut inv = Inventory::new(0);
        worn(&mut inv, 0, "minecraft:diamond_helmet", 1,
            &[("protection", 4)]);
        let shield = ItemStack::new("minecraft:shield", 1, 0);
        inv.enchantments.insert(shield.stack_id,
            [("protection", 4)].iter()
                .map(|(n, l)| (n.to_string(), *l)).collect());
        inv.armor.push(Some(shield));
        assert_eq!(inv.armor.len(), 5);
        assert_eq!(inv.armor_points(), 3);
        assert_eq!(inv.armor_toughness_total(), 2.0);
        assert_eq!(inv.protection_epf_total("generic"), 4);
        assert!(inv.worn_enchantments(4).is_empty());
    }

    #[test]
    fn ghost_held_shield_and_binding_are_empty() {
        let mut inv = Inventory::new(0);
        inv.inventory[0] =
            Some(ItemStack::new("minecraft:shield", 0, 0));
        inv.offhand[0] =
            Some(ItemStack::new("minecraft:shield", -2, 0));
        assert!(inv.held_item().is_none());
        assert!(inv.shield_slot().is_none());
        assert!(inv.enchant_held("unbreaking", 1, true).is_err());
        assert!(!inv.damage_held(10));
        // Ghost binding-cursed armor does not lock its slot:
        // it can be destroyed out (cleanup path).
        let mut inv = Inventory::new(0);
        worn(&mut inv, 0, "minecraft:iron_helmet", 0,
            &[("curse_of_binding", 1)]);
        inv.apply_stack_actions(&[StackAction::Destroy {
            raw_type: 4, count: 1,
            src: SlotInfo { container_id: CONTAINER_ARMOR,
                slot: 0, stack_id: 0, dynamic_id: None },
        }]);
        assert!(inv.armor[0].is_none());
    }

    #[test]
    fn truncated_vec_mine_block_and_pick_block_no_panic() {
        // MineBlock past the backed cells: noted/touched,
        // no index panic, nothing worn.
        let mut inv = Inventory::new(0);
        inv.inventory.truncate(2);
        inv.apply_stack_actions(&[StackAction::MineBlock {
            hotbar_slot: 8, durability: 0, stack_id: 0 }]);
        assert_eq!(inv.inventory.len(), 2);
        // Pick-block swap-in from a truncated (21-cell)
        // restore still works.
        let mut inv = Inventory::new(0);
        inv.inventory[20] =
            Some(ItemStack::new("minecraft:stone", 5, 0));
        inv.inventory.truncate(21);
        inv.selected_slot = 8;
        assert!(inv.pick_block("minecraft:stone"));
        assert_eq!(inv.inventory[8].as_ref().unwrap().name,
            "minecraft:stone");
        // Ghost match does not satisfy pick-block: creative
        // gives a real stack instead of selecting the ghost.
        let mut inv = Inventory::new(1);
        inv.inventory[3] =
            Some(ItemStack::new("minecraft:stone", 0, 0));
        assert!(inv.pick_block("minecraft:stone"));
        let held = inv.held_item().unwrap();
        assert_eq!(held.name, "minecraft:stone");
        assert!(held.count > 0);
    }
}

// ---------------------------------------------------------------------------
// Ghost cells are empty everywhere + worn-only enchant reads +
// command slot-name overflow: armor_enchant_level read the raw
// cell (ghost/wrong-slot soul_speed), slot_index("inventory.
// <usize::MAX>") overflowed, sync_packets sent a raw >8 hotbar
// selection, and ghost cells blocked/ate add/move/swap.
// ---------------------------------------------------------------------------
#[cfg(all(test, feature = "core-tests"))]
mod tests_ghost_cells_empty {
    use super::*;

    fn info(container_id: u8, slot: u8) -> SlotInfo {
        SlotInfo { container_id, slot, stack_id: 0, dynamic_id: None }
    }

    #[test]
    fn armor_enchant_level_worn_only() {
        let mut inv = Inventory::new(0);
        // Ghost boots with soul_speed: not worn.
        let ghost = ItemStack::new("minecraft:diamond_boots", 0, 0);
        inv.enchantments.insert(ghost.stack_id,
            vec![("soul_speed".to_string(), 3)]);
        inv.armor[3] = Some(ghost);
        assert_eq!(inv.armor_enchant_level(3, "soul_speed"), 0);
        // Real boots in the helmet cell: carried, not worn.
        let wrong = ItemStack::new("minecraft:diamond_boots", 1, 0);
        inv.enchantments.insert(wrong.stack_id,
            vec![("frost_walker".to_string(), 2)]);
        inv.armor[0] = Some(wrong);
        assert_eq!(inv.armor_enchant_level(0, "frost_walker"), 0);
        // Correctly worn boots still read in full.
        let worn = ItemStack::new("minecraft:diamond_boots", 1, 0);
        inv.enchantments.insert(worn.stack_id,
            vec![("soul_speed".to_string(), 3)]);
        inv.armor[3] = Some(worn);
        assert_eq!(inv.armor_enchant_level(3, "soul_speed"), 3);
        assert_eq!(inv.armor_enchant_level(9, "soul_speed"), 0);
    }

    #[test]
    fn slot_index_huge_inventory_number_rejects() {
        let inv = Inventory::new(0);
        assert_eq!(inv.slot_index("inventory.0"),
            Some(SlotRef::Inventory(9)));
        assert_eq!(inv.slot_index("inventory.26"),
            Some(SlotRef::Inventory(35)));
        assert_eq!(inv.slot_index("inventory.27"), None);
        // Was: +9 overflow (debug panic / release wrap).
        assert_eq!(inv.slot_index(
            &format!("inventory.{}", usize::MAX)), None);
        assert_eq!(inv.slot_index(
            &format!("container.{}", usize::MAX)), None);
        assert_eq!(inv.slot_index(
            &format!("hotbar.{}", usize::MAX)), None);
    }

    #[test]
    fn sync_packets_wire_remap_hook_remaps_java_spelling() {
        // Hook contract mirror of server `geyser_wire_item`:
        // only the agreed pair remaps. Registry-known stacks
        // in parallel sync_packets tests never reach the
        // hook, and an identity answer for an unknown name
        // fail-closes to the same empty form the packets
        // builders would have sent, so they are unaffected;
        // the real closure returns None for
        // unknown-unagreed names instead.
        install_wire_remap_hook(Some(std::sync::Arc::new(
            |name: &str, meta: u32| {
                if name == "minecraft:dirt_path" {
                    Some(("minecraft:grass_path".to_string(), 0))
                } else {
                    Some((name.to_string(), meta))
                }
            })));
        let mut inv = Inventory::new(0);
        let mut stack =
            ItemStack::new("minecraft:dirt_path", 3, 0);
        stack.block_runtime_id = 999;
        let id = stack.stack_id;
        inv.inventory[0] = Some(stack);
        let packets = inv.sync_packets(7);
        install_wire_remap_hook(None);
        // First packet is the combined InventoryContent: it
        // must carry the remapped Bedrock pair (stale block
        // form cleared), not the registry-only empty form.
        let mut expected: Vec<Option<ItemStack>> =
            vec![None; 36];
        let mut wire =
            ItemStack::new("minecraft:grass_path", 3, 0);
        wire.stack_id = id;
        expected[0] = Some(wire);
        assert_eq!(packets[0], packets::inventory_content_packet(
            0, &expected, packets::CONTAINER_COMBINED));
        // Live cell untouched: remap is wire-only.
        let live = inv.inventory[0].as_ref().unwrap();
        assert_eq!(live.name, "minecraft:dirt_path");
        assert_eq!(live.block_runtime_id, 999);
        // No hook installed: identity clone, so the packets
        // builders keep registry-only empty-form behaviour.
        let raw = ItemStack::new("minecraft:dirt_path", 1, 0);
        assert_eq!(
            wire_remapped(Some(&raw)).unwrap().name,
            "minecraft:dirt_path");
        assert!(wire_remapped(None).is_none());
    }

    #[test]
    fn sync_packets_hotbar_selection_wraps_to_hotbar() {
        let mut a = Inventory::new(0);
        a.selected_slot = 11;
        let mut b = Inventory::new(0);
        b.selected_slot = 2;
        let pa = a.sync_packets(7);
        let pb = b.sync_packets(7);
        assert_eq!(pa.len(), pb.len());
        // MobEquipment + PlayerHotbar tail identical to the
        // in-range selection (11 % 9 == 2).
        assert_eq!(pa[pa.len() - 1], pb[pb.len() - 1]);
        assert_eq!(pa[pa.len() - 2], pb[pb.len() - 2]);
    }

    #[test]
    fn add_into_ghost_cells_conserves() {
        // Every cell a ghost: plain add lands whole in slot 0,
        // ghost side-tables purged.
        let mut inv = Inventory::new(0);
        for i in 0..36 {
            let g = ItemStack::new("minecraft:dirt", -3, 0);
            inv.damage.insert(g.stack_id, 5);
            inv.inventory[i] = Some(g);
        }
        assert_eq!(inv.add_to_inventory(
            &ItemStack::new("minecraft:stone", 10, 0)), 0);
        assert_eq!(inv.inventory[0].as_ref().unwrap().name,
            "minecraft:stone");
        assert_eq!(inv.count_item("minecraft:stone"), 10);
        // Side-data stack also places into a ghost cell whole.
        let sword = ItemStack::new("minecraft:diamond_sword", 1, 0);
        inv.enchantments.insert(sword.stack_id,
            vec![("sharpness".to_string(), 5)]);
        assert_eq!(inv.add_to_inventory(&sword), 0);
        assert_eq!(inv.inventory[1].as_ref().unwrap().name,
            "minecraft:diamond_sword");
        assert_eq!(gameplay::enchant_level(
            &inv.enchantments_of(inv.inventory[1].as_ref().unwrap()),
            "sharpness"), 5);
        // Prefer-selected: ghost selected slot is an empty hand.
        let mut inv = Inventory::new(0);
        inv.inventory[0] =
            Some(ItemStack::new("minecraft:stone", -10, 0));
        assert_eq!(inv.add_prefer_selected(
            &ItemStack::new("minecraft:stone", 10, 0)), 0);
        assert_eq!(inv.inventory[0].as_ref().unwrap().count, 10);
        // Suitable hotbar: ghost counts as the empty slot.
        let mut inv = Inventory::new(1);
        for i in 0..9 {
            inv.inventory[i] =
                Some(ItemStack::new("minecraft:dirt", 1, 0));
        }
        inv.inventory[4] =
            Some(ItemStack::new("minecraft:dirt", 0, 0));
        assert_eq!(inv.suitable_hotbar_slot(), 4);
    }

    #[test]
    fn move_and_swap_onto_ghost_cells() {
        // Whole move of a different item onto a ghost: was
        // rejected as a place-swap against nothing.
        let mut inv = Inventory::new(0);
        inv.inventory[0] =
            Some(ItemStack::new("minecraft:stone", 64, 0));
        let ghost = ItemStack::new("minecraft:dirt", 0, 0);
        inv.damage.insert(ghost.stack_id, 9);
        let ghost_sid = ghost.stack_id;
        inv.inventory[1] = Some(ghost);
        inv.apply_stack_actions(&[StackAction::Move {
            raw_type: 0, count: 64,
            src: info(CONTAINER_HOTBAR, 0),
            dst: info(CONTAINER_HOTBAR, 1),
        }]);
        assert!(inv.inventory[0].is_none());
        assert_eq!(inv.inventory[1].as_ref().unwrap().name,
            "minecraft:stone");
        assert_eq!(inv.inventory[1].as_ref().unwrap().count, 64);
        assert!(!inv.damage.contains_key(&ghost_sid));
        // Partial move onto a ghost lands exactly the count.
        let mut inv = Inventory::new(0);
        inv.inventory[0] =
            Some(ItemStack::new("minecraft:stone", 64, 0));
        inv.inventory[1] =
            Some(ItemStack::new("minecraft:stone", -20, 0));
        inv.apply_stack_actions(&[StackAction::Move {
            raw_type: 0, count: 10,
            src: info(CONTAINER_HOTBAR, 0),
            dst: info(CONTAINER_HOTBAR, 1),
        }]);
        assert_eq!(inv.inventory[0].as_ref().unwrap().count, 54);
        assert_eq!(inv.inventory[1].as_ref().unwrap().count, 10);
        // Swap a ghost wrong-type armor piece out to an empty
        // slot: ghost clears, side-tables purged, no rejection.
        let mut inv = Inventory::new(0);
        let ghost = ItemStack::new("minecraft:diamond_helmet", 0, 0);
        inv.enchantments.insert(ghost.stack_id,
            vec![("protection".to_string(), 4)]);
        let ghost_sid = ghost.stack_id;
        inv.armor[3] = Some(ghost);
        inv.apply_stack_actions(&[StackAction::Swap {
            src: info(CONTAINER_ARMOR, 3),
            dst: info(CONTAINER_HOTBAR, 0),
        }]);
        assert!(inv.armor[3].is_none());
        assert!(inv.inventory[0].is_none());
        assert!(!inv.enchantments.contains_key(&ghost_sid));
    }
}

// ---------------------------------------------------------------------------
// Unbreaking roll independence: the roll used to be a pure
// function of (stack_id, current damage), so a failed
// 1-point roll repeated identically forever and most
// Unbreaking tools never wore. Elytra also took the tool
// formula instead of the worn-armor one.
// ---------------------------------------------------------------------------
#[cfg(all(test, feature = "core-tests"))]
mod tests_unbreaking_roll_independence {
    use super::*;

    fn enchanted(inv: &mut Inventory, slot: SlotRef, name: &str) {
        let s = ItemStack::new(name, 1, 0);
        inv.enchantments.insert(s.stack_id,
            vec![("unbreaking".to_string(), 3)]);
        match slot {
            SlotRef::Inventory(i) => inv.inventory[i] = Some(s),
            SlotRef::Armor(i) => inv.armor[i] = Some(s),
            _ => unreachable!(),
        }
    }

    #[test]
    fn repeated_one_point_hits_eventually_wear() {
        // Unbreaking III tool: consume chance 0.25 per hit.
        // 400 hits -> mean 100, sd ~8.7; bounds are >9 sigma.
        // Before the fix this was 0 whenever the first roll
        // failed (~75% of swords), forever.
        let mut inv = Inventory::new(0);
        enchanted(&mut inv, SlotRef::Inventory(0),
            "minecraft:diamond_sword");
        for _ in 0..400 {
            assert!(!inv.damage_ref(SlotRef::Inventory(0), 1));
        }
        let dmg = inv.damage_of(inv.inventory[0].as_ref().unwrap());
        assert!(dmg > 20 && dmg < 200,
            "unbreaking III sword wear after 400 hits: {dmg}");
        // Enchantment survived every re-id along the way.
        let cur = inv.inventory[0].as_ref().unwrap();
        assert_eq!(gameplay::enchant_level(
            &inv.enchantments_of(cur), "unbreaking"), 3);
    }

    #[test]
    fn elytra_uses_armor_unbreaking_formula() {
        // Worn-armor chance at III is 0.7, tool chance 0.25.
        // 40 elytra x 10 one-point hits: mean wear 280 under
        // the armor formula, 100 under the tool formula;
        // sd ~9.2, so 190 separates them by >9 sigma.
        let mut total = 0i64;
        for _ in 0..40 {
            let mut inv = Inventory::new(0);
            enchanted(&mut inv, SlotRef::Armor(1),
                "minecraft:elytra");
            for _ in 0..10 {
                assert!(!inv.damage_ref(SlotRef::Armor(1), 1));
            }
            total += inv.damage_of(inv.armor[1].as_ref().unwrap());
        }
        assert!(total > 190,
            "elytra wear over 400 hits (armor formula): {total}");
    }

    #[test]
    fn rolls_are_in_range_and_vary() {
        let rolls: Vec<f64> = (0..1000).map(|_| unbreaking_roll())
            .collect();
        assert!(rolls.iter().all(|r| *r >= 0.0 && *r < 1.0));
        // Mean of 1000 uniform rolls: 0.5, sd ~0.009.
        let mean = rolls.iter().sum::<f64>() / rolls.len() as f64;
        assert!(mean > 0.44 && mean < 0.56, "roll mean {mean}");
    }
}

// ---------------------------------------------------------------------------
// Dupe/loss audit continuation: alias-aware side-table purge
// (destroying a ghost/displaced/cleared copy whose stack_id is
// still carried by a live stack stripped that stack's
// enchantments), staged creative item destruction orphaning
// its side-tables on every discard path, pick-block displaced
// stack ignoring ghost free slots, and remove_from_slot
// arithmetic on non-positive counts / ghost cells.
// ---------------------------------------------------------------------------
#[cfg(all(test, feature = "core-tests"))]
mod tests_alias_purge_and_staged_discard {
    use super::*;

    fn info(container_id: u8, slot: u8) -> SlotInfo {
        SlotInfo { container_id, slot, stack_id: 0, dynamic_id: None }
    }

    fn enchanted_sword(inv: &mut Inventory) -> ItemStack {
        let sword = ItemStack::new("minecraft:diamond_sword", 1, 0);
        inv.enchantments.insert(sword.stack_id,
            vec![("sharpness".to_string(), 5)]);
        sword
    }

    fn sharpness(inv: &Inventory, stack: &ItemStack) -> i32 {
        gameplay::enchant_level(&inv.enchantments_of(stack), "sharpness")
    }

    #[test]
    fn ghost_purge_preserves_live_alias() {
        // Ghost cell sharing the live sword's stack_id: filling
        // the ghost cell must not strip the sword.
        let mut inv = Inventory::new(0);
        let sword = enchanted_sword(&mut inv);
        let mut ghost = sword.clone();
        ghost.count = 0;
        inv.inventory[0] = Some(ghost);
        inv.inventory[1] = Some(sword);
        assert_eq!(inv.add_to_inventory(
            &ItemStack::new("minecraft:stone", 10, 0)), 0);
        assert_eq!(inv.inventory[0].as_ref().unwrap().name,
            "minecraft:stone");
        assert_eq!(sharpness(&inv,
            inv.inventory[1].as_ref().unwrap()), 5);
        // Moving the sword whole onto its own ghost alias.
        let mut inv = Inventory::new(0);
        let sword = enchanted_sword(&mut inv);
        let mut ghost = sword.clone();
        ghost.count = -2;
        inv.inventory[0] = Some(sword);
        inv.inventory[1] = Some(ghost);
        inv.apply_stack_actions(&[StackAction::Move {
            raw_type: 0, count: 1,
            src: info(CONTAINER_HOTBAR, 0),
            dst: info(CONTAINER_HOTBAR, 1),
        }]);
        assert!(inv.inventory[0].is_none());
        assert_eq!(sharpness(&inv,
            inv.inventory[1].as_ref().unwrap()), 5);
        // Side-data add into a ghost cell carrying its own id.
        let mut inv = Inventory::new(0);
        let sword = enchanted_sword(&mut inv);
        let mut ghost = sword.clone();
        ghost.count = 0;
        inv.inventory[0] = Some(ghost);
        assert_eq!(inv.add_to_inventory(&sword), 0);
        assert_eq!(sharpness(&inv,
            inv.inventory[0].as_ref().unwrap()), 5);
        // /clear of one copy keeps the alias copy's tables.
        let mut inv = Inventory::new(0);
        let sword = enchanted_sword(&mut inv);
        let mut alias = sword.clone();
        alias.name = "minecraft:dirt".to_string();
        inv.inventory[0] = Some(sword);
        inv.inventory[1] = Some(alias);
        assert_eq!(inv.clear_items(
            Some("minecraft:diamond_sword"), -1), 1);
        assert!(inv.inventory[0].is_none());
        assert_eq!(sharpness(&inv,
            inv.inventory[1].as_ref().unwrap()), 5);
        // Creative replace still purges the displaced stack
        // itself (clear-then-purge ordering).
        let mut inv = Inventory::new(1);
        let sword = enchanted_sword(&mut inv);
        let sid = sword.stack_id;
        inv.inventory[0] = Some(sword);
        inv.apply_stack_actions(&[
            StackAction::CreativeCreate {
                entry_id: creative_entry_id("minecraft:diamond")
                    .unwrap(),
                repetitions: 1,
            },
            StackAction::Move {
                raw_type: 0, count: 64,
                src: info(CONTAINER_CREATED_OUTPUT,
                    CREATED_OUTPUT_SLOT),
                dst: info(CONTAINER_HOTBAR, 0),
            },
        ]);
        assert_eq!(inv.inventory[0].as_ref().unwrap().name,
            "minecraft:diamond");
        assert!(!inv.enchantments.contains_key(&sid));
    }

    #[test]
    fn staged_created_destroy_paths_purge_side_data() {
        // Re-staging destroys the old stage's tables.
        let mut inv = Inventory::new(1);
        inv.apply_stack_actions(&[StackAction::CreativeCreate {
            entry_id: creative_entry_id("minecraft:diamond").unwrap(),
            repetitions: 1,
        }]);
        let sid = inv.created_item.as_ref().unwrap().stack_id;
        inv.enchantments.insert(sid,
            vec![("sharpness".to_string(), 5)]);
        inv.apply_stack_actions(&[StackAction::CreativeCreate {
            entry_id: creative_entry_id("minecraft:emerald").unwrap(),
            repetitions: 1,
        }]);
        assert!(!inv.enchantments.contains_key(&sid));
        assert_eq!(inv.created_item.as_ref().unwrap().name,
            "minecraft:emerald");
        // Death discards the stage and its tables.
        let mut inv = Inventory::new(1);
        let sword = enchanted_sword(&mut inv);
        let sid = sword.stack_id;
        inv.created_item = Some(sword);
        let out = inv.take_death_drops(false);
        assert!(out.drops.is_empty());
        assert!(inv.created_item.is_none());
        assert!(!inv.enchantments.contains_key(&sid));
        // Menu close in survival: staged pick + ghost cursor +
        // ghost crafting cell all purge, nothing drops.
        let mut inv = Inventory::new(0);
        let sword = enchanted_sword(&mut inv);
        let sid_created = sword.stack_id;
        inv.created_item = Some(sword);
        let cursor = ItemStack::new("minecraft:apple", 0, 0);
        let sid_cursor = cursor.stack_id;
        inv.enchantments.insert(sid_cursor,
            vec![("protection".to_string(), 1)]);
        inv.cursor = Some(cursor);
        let cell = ItemStack::new("minecraft:dirt", -1, 0);
        let sid_cell = cell.stack_id;
        inv.damage.insert(sid_cell, 7);
        inv.crafting[0] = Some(cell);
        assert!(inv.return_cursor_and_crafting().is_empty());
        assert!(inv.created_item.is_none()
            && inv.cursor.is_none() && inv.crafting[0].is_none());
        assert!(!inv.enchantments.contains_key(&sid_created));
        assert!(!inv.enchantments.contains_key(&sid_cursor));
        assert!(!inv.damage.contains_key(&sid_cell));
        // Partial creative drop destroys the staged remainder's
        // tables; a whole drop keeps them for the item entity.
        let mut inv = Inventory::new(1);
        inv.apply_stack_actions(&[StackAction::CreativeCreate {
            entry_id: creative_entry_id("minecraft:diamond").unwrap(),
            repetitions: 1,
        }]);
        let sid = inv.created_item.as_ref().unwrap().stack_id;
        inv.enchantments.insert(sid,
            vec![("sharpness".to_string(), 5)]);
        let (_, _, drops) = inv.apply_stack_actions(
            &[StackAction::Drop {
                count: 1,
                src: info(CONTAINER_CREATED_OUTPUT,
                    CREATED_OUTPUT_SLOT),
                randomly: false,
            }]);
        assert_eq!(drops.len(), 1);
        assert_eq!(drops[0].0.count, 1);
        assert!(inv.created_item.is_none());
        assert!(!inv.enchantments.contains_key(&sid));
        let mut inv = Inventory::new(1);
        inv.apply_stack_actions(&[StackAction::CreativeCreate {
            entry_id: creative_entry_id("minecraft:diamond_sword")
                .unwrap(),
            repetitions: 1,
        }]);
        let sid = inv.created_item.as_ref().unwrap().stack_id;
        inv.enchantments.insert(sid,
            vec![("sharpness".to_string(), 5)]);
        let (_, _, drops) = inv.apply_stack_actions(
            &[StackAction::Drop {
                count: 1,
                src: info(CONTAINER_CREATED_OUTPUT,
                    CREATED_OUTPUT_SLOT),
                randomly: false,
            }]);
        assert_eq!(drops.len(), 1);
        assert_eq!(drops[0].0.stack_id, sid);
        assert_eq!(sharpness(&inv, &drops[0].0), 5);
    }

    #[test]
    fn pick_block_displaced_uses_ghost_free_slot() {
        // Full of real stacks except one ghost cell: the
        // displaced stack relocates into the ghost cell
        // instead of being creative-replaced.
        let mut inv = Inventory::new(1);
        for i in 0..36 {
            inv.inventory[i] =
                Some(ItemStack::new("minecraft:dirt", 1, 0));
        }
        let ghost = ItemStack::new("minecraft:dirt", 0, 0);
        let ghost_sid = ghost.stack_id;
        inv.damage.insert(ghost_sid, 4);
        inv.inventory[20] = Some(ghost);
        assert!(inv.pick_block("minecraft:diamond_block"));
        assert_eq!(inv.inventory[0].as_ref().unwrap().name,
            "minecraft:diamond_block");
        assert_eq!(inv.inventory[20].as_ref().unwrap().name,
            "minecraft:dirt");
        assert_eq!(inv.inventory[20].as_ref().unwrap().count, 1);
        assert_eq!(inv.count_item("minecraft:dirt"), 35);
        assert!(!inv.damage.contains_key(&ghost_sid));
    }

    #[test]
    fn remove_from_slot_nonpositive_and_ghost() {
        let mut inv = Inventory::new(0);
        inv.inventory[0] =
            Some(ItemStack::new("minecraft:stone", 5, 0));
        // Non-positive removal adds nothing.
        inv.remove_from_slot(info(CONTAINER_HOTBAR, 0), -5);
        inv.remove_from_slot(info(CONTAINER_HOTBAR, 0), 0);
        assert_eq!(inv.inventory[0].as_ref().unwrap().count, 5);
        // Ghost cell clears with its tables, neighbour intact.
        let ghost = ItemStack::new("minecraft:apple", -3, 0);
        let sid = ghost.stack_id;
        inv.enchantments.insert(sid,
            vec![("protection".to_string(), 1)]);
        inv.inventory[1] = Some(ghost);
        inv.remove_from_slot(info(CONTAINER_HOTBAR, 1), 1);
        assert!(inv.inventory[1].is_none());
        assert!(!inv.enchantments.contains_key(&sid));
        assert_eq!(inv.inventory[0].as_ref().unwrap().count, 5);
    }
}

// ---------------------------------------------------------------------------
// Dupe/loss audit continuation: alias copies sharing one
// stack_id lost their side-tables when the other copy was
// re-idded (reid_preserving / damage_ref moved the shared
// entries), enchanted for free (enchant_held inserted under
// the shared id), or swapped (first set_ref moved the shared
// entries, second found none); set_ref with an incoming
// ghost orphaned the ghost's tables; a legacy split paid one
// debit identity (stack_id) into two resulting stacks.
// set_ref's displaced occupant is still NOT purged in-write:
// the manual two-write swap below pins why (swap/drop
// re-home the displaced stack, its entries must survive).
// ---------------------------------------------------------------------------
#[cfg(all(test, feature = "core-tests"))]
mod tests_dupe_loss_audit_next {
    use super::*;

    fn info(container_id: u8, slot: u8) -> SlotInfo {
        SlotInfo { container_id, slot, stack_id: 0, dynamic_id: None }
    }

    fn enchanted_sword(inv: &mut Inventory) -> ItemStack {
        let sword = ItemStack::new("minecraft:diamond_sword", 1, 0);
        inv.enchantments.insert(sword.stack_id,
            vec![("sharpness".to_string(), 5)]);
        inv.damage.insert(sword.stack_id, 10);
        sword
    }

    fn sharpness(inv: &Inventory, stack: &ItemStack) -> i32 {
        gameplay::enchant_level(&inv.enchantments_of(stack), "sharpness")
    }

    #[test]
    fn reid_and_damage_preserve_live_alias() {
        // Re-iding one alias copy clones the tables; the
        // surviving copy keeps its enchantments/damage.
        let mut inv = Inventory::new(0);
        let sword = enchanted_sword(&mut inv);
        inv.inventory[0] = Some(sword.clone());
        inv.inventory[1] = Some(sword);
        inv.reid_preserving(SlotRef::Inventory(0));
        let a = inv.inventory[0].as_ref().unwrap();
        let b = inv.inventory[1].as_ref().unwrap();
        assert_ne!(a.stack_id, b.stack_id);
        assert_eq!(sharpness(&inv, a), 5);
        assert_eq!(sharpness(&inv, b), 5);
        assert_eq!(inv.damage_of(a), 10);
        assert_eq!(inv.damage_of(b), 10);
        // Wearing one copy down does not strip or wear the
        // alias copy.
        assert!(!inv.damage_ref(SlotRef::Inventory(0), 5));
        let a = inv.inventory[0].as_ref().unwrap();
        let b = inv.inventory[1].as_ref().unwrap();
        assert_eq!(inv.damage_of(a), 15);
        assert_eq!(inv.damage_of(b), 10);
        assert_eq!(sharpness(&inv, a), 5);
        assert_eq!(sharpness(&inv, b), 5);
    }

    #[test]
    fn enchant_held_does_not_enchant_alias() {
        let mut inv = Inventory::new(0);
        let sword = ItemStack::new("minecraft:diamond_sword", 1, 0);
        inv.inventory[0] = Some(sword.clone());
        inv.inventory[1] = Some(sword);
        inv.enchant_held("sharpness", 5, false).unwrap();
        assert_eq!(sharpness(&inv,
            inv.inventory[0].as_ref().unwrap()), 5);
        assert_eq!(sharpness(&inv,
            inv.inventory[1].as_ref().unwrap()), 0);
    }

    #[test]
    fn same_id_alias_swap_both_keep_side_data() {
        // Swap action between two same-id copies.
        let mut inv = Inventory::new(0);
        let sword = enchanted_sword(&mut inv);
        inv.inventory[0] = Some(sword.clone());
        inv.inventory[1] = Some(sword);
        inv.apply_stack_actions(&[StackAction::Swap {
            src: info(CONTAINER_HOTBAR, 0),
            dst: info(CONTAINER_HOTBAR, 1),
        }]);
        let a = inv.inventory[0].as_ref().unwrap();
        let b = inv.inventory[1].as_ref().unwrap();
        assert_ne!(a.stack_id, b.stack_id);
        assert_eq!(sharpness(&inv, a), 5);
        assert_eq!(sharpness(&inv, b), 5);
        assert_eq!(inv.damage_of(a), 10);
        assert_eq!(inv.damage_of(b), 10);
        // Place-swap (whole Move onto a different item)
        // between same-id copies.
        let mut inv = Inventory::new(0);
        let sword = enchanted_sword(&mut inv);
        let mut dirt = sword.clone();
        dirt.name = "minecraft:dirt".to_string();
        inv.inventory[0] = Some(sword);
        inv.inventory[1] = Some(dirt);
        inv.apply_stack_actions(&[StackAction::Move {
            raw_type: 0, count: 1,
            src: info(CONTAINER_HOTBAR, 0),
            dst: info(CONTAINER_HOTBAR, 1),
        }]);
        assert_eq!(inv.inventory[0].as_ref().unwrap().name,
            "minecraft:dirt");
        assert_eq!(inv.inventory[1].as_ref().unwrap().name,
            "minecraft:diamond_sword");
        assert_eq!(sharpness(&inv,
            inv.inventory[0].as_ref().unwrap()), 5);
        assert_eq!(sharpness(&inv,
            inv.inventory[1].as_ref().unwrap()), 5);
    }

    #[test]
    fn set_ref_ghost_purge_and_swap_contract() {
        // Incoming ghost: cell cleared, ghost tables purged.
        let mut inv = Inventory::new(0);
        let ghost = ItemStack::new("minecraft:apple", 0, 0);
        let sid = ghost.stack_id;
        inv.enchantments.insert(sid,
            vec![("protection".to_string(), 1)]);
        assert!(inv.set_ref(SlotRef::Inventory(0), Some(ghost)));
        assert!(inv.inventory[0].is_none());
        assert!(!inv.enchantments.contains_key(&sid));
        // Ghost clone of a live stack: live copy keeps tables.
        let mut inv = Inventory::new(0);
        let sword = enchanted_sword(&mut inv);
        let mut ghost = sword.clone();
        ghost.count = 0;
        inv.inventory[1] = Some(sword);
        assert!(inv.set_ref(SlotRef::Inventory(2), Some(ghost)));
        assert!(inv.inventory[2].is_none());
        assert_eq!(sharpness(&inv,
            inv.inventory[1].as_ref().unwrap()), 5);
        // Manual two-write swap through set_ref: the displaced
        // occupant's entries survive the first write and land
        // with it in the other cell (why set_ref must not
        // purge the displaced occupant in-write).
        let mut inv = Inventory::new(0);
        let sword = enchanted_sword(&mut inv);
        let axe = ItemStack::new("minecraft:diamond_axe", 1, 0);
        inv.enchantments.insert(axe.stack_id,
            vec![("efficiency".to_string(), 4)]);
        inv.inventory[0] = Some(sword.clone());
        inv.inventory[1] = Some(axe.clone());
        assert!(inv.set_ref(SlotRef::Inventory(0), Some(axe)));
        assert!(inv.set_ref(SlotRef::Inventory(1), Some(sword)));
        assert_eq!(inv.inventory[0].as_ref().unwrap().name,
            "minecraft:diamond_axe");
        assert_eq!(gameplay::enchant_level(
            &inv.enchantments_of(
                inv.inventory[0].as_ref().unwrap()),
            "efficiency"), 4);
        assert_eq!(sharpness(&inv,
            inv.inventory[1].as_ref().unwrap()), 5);
    }

    #[test]
    fn legacy_split_never_shares_stack_id() {
        let action = |source, window, slot, old, new| {
            InventoryAction {
                source,
                window,
                flags: if source == 2 { Some(0) } else { None },
                slot,
                old_item: old,
                new_item: new,
            }
        };
        let stack = |count: i32| {
            Some(ItemStack::new("minecraft:dirt".to_string(),
                                count, 0))
        };
        // One 64 stack split into two 32 slots: distinct ids.
        let mut inv = Inventory::new(0);
        inv.inventory[4] = stack(64);
        let out = inv.apply_legacy_actions(&[
            action(0, Some(0), 4, stack(64), None),
            action(0, Some(0), 5, None, stack(32)),
            action(0, Some(0), 6, None, stack(32)),
        ], None);
        assert!(out.valid);
        let a = inv.inventory[5].as_ref().unwrap();
        let b = inv.inventory[6].as_ref().unwrap();
        assert_eq!((a.count, b.count), (32, 32));
        assert_ne!(a.stack_id, b.stack_id);
        // Split into a slot plus a world drop: drop id is its
        // own, not the slot stack's.
        let mut inv = Inventory::new(0);
        inv.inventory[4] = stack(64);
        let out = inv.apply_legacy_actions(&[
            action(0, Some(0), 4, stack(64), None),
            action(0, Some(0), 5, None, stack(32)),
            action(2, None, 0, stack(32), None),
        ], None);
        assert!(out.valid);
        assert_eq!(out.drops.len(), 1);
        assert_eq!(out.drops[0].count, 32);
        assert_ne!(out.drops[0].stack_id,
                   inv.inventory[5].as_ref().unwrap().stack_id);
    }
}

// ---------------------------------------------------------------------------
// BH inventory lane (2026-12-16): equip_slot head/skull suffix
// overmatch. `_head`/`_skull` suffixes matched technical and
// wall block forms, so e.g. a piston_head stack could equip
// into the helmet slot; only the explicit vanilla wearable
// heads/skulls are helmet pieces.
// ---------------------------------------------------------------------------
#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_equip_head_suffix {
    use super::*;

    #[test]
    fn only_vanilla_heads_equip_as_helmet() {
        for head in [
            "minecraft:creeper_head",
            "minecraft:dragon_head",
            "minecraft:piglin_head",
            "minecraft:player_head",
            "minecraft:zombie_head",
            "minecraft:skeleton_skull",
            "minecraft:wither_skeleton_skull",
            "minecraft:carved_pumpkin",
        ] {
            assert_eq!(equip_slot(head), Some(0), "{head}");
        }
        for not_head in [
            "minecraft:piston_head",
            "minecraft:cave_vines_head",
            "minecraft:creeper_wall_head",
            "minecraft:dragon_wall_head",
            "minecraft:zombie_wall_head",
            "minecraft:skeleton_wall_head",
            "minecraft:creeper_wall_skull",
            "minecraft:wither_skull",
            "minecraft:skull_banner_pattern",
            "minecraft:skull_pottery_sherd",
        ] {
            assert_eq!(equip_slot(not_head), None, "{not_head}");
        }
        // Live path: set_ref into the helmet slot follows
        // equip_slot, so the technical form is rejected and
        // a real head is accepted.
        let mut inv = Inventory::new(0);
        assert!(!inv.set_ref(
            SlotRef::Armor(0),
            Some(ItemStack::new("minecraft:piston_head", 1, 0)),
        ));
        assert!(inv.armor[0].is_none());
        assert!(inv.set_ref(
            SlotRef::Armor(0),
            Some(ItemStack::new("minecraft:zombie_head", 1, 0)),
        ));
        assert_eq!(
            inv.armor[0].as_ref().map(|s| s.name.as_str()),
            Some("minecraft:zombie_head"),
        );
    }
}

// ---------------------------------------------------------------------------
// BH inventory lane (2026-12-16): public guarded
// `worn_enchantments(slot)` accessor, the worn counterpart of
// `held_enchantments`. External callers reading the raw
// `armor[slot]` cell through `enchantments_of` granted ghost /
// wrong-slot pieces' enchants as worn; this accessor goes
// through `worn_piece` so only a piece actually worn in that
// slot contributes.
// ---------------------------------------------------------------------------
#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_worn_enchantments {
    use super::*;

    fn worn(inv: &mut Inventory, slot: usize, name: &str,
            count: i32, ench: &[(&str, i32)]) {
        let s = ItemStack::new(name, count, 0);
        if !ench.is_empty() {
            inv.enchantments.insert(s.stack_id,
                ench.iter().map(|(n, l)| (n.to_string(), *l)).collect());
        }
        inv.armor[slot] = Some(s);
    }

    #[test]
    fn worn_piece_enchantments_returned_per_slot() {
        let mut inv = Inventory::new(0);
        worn(&mut inv, 0, "minecraft:diamond_helmet", 1,
            &[("protection", 4), ("respiration", 3)]);
        worn(&mut inv, 3, "minecraft:diamond_boots", 1,
            &[("soul_speed", 3), ("feather_falling", 4)]);
        // Elytra is worn in the chest slot (equip_slot = 1).
        worn(&mut inv, 1, "minecraft:elytra", 1,
            &[("unbreaking", 3)]);
        assert_eq!(inv.worn_enchantments(0), vec![
            ("protection".to_string(), 4),
            ("respiration".to_string(), 3),
        ]);
        assert_eq!(gameplay::enchant_level(
            &inv.worn_enchantments(3), "soul_speed"), 3);
        assert_eq!(gameplay::enchant_level(
            &inv.worn_enchantments(1), "unbreaking"), 3);
        // Empty leggings cell: nothing, and no leak from
        // the neighbouring slots' side-tables.
        assert!(inv.worn_enchantments(2).is_empty());
        // Consistent with the level accessor built on it.
        assert_eq!(inv.armor_enchant_level(0, "respiration"), 3);
        assert_eq!(inv.armor_enchant_level(2, "respiration"), 0);
    }

    #[test]
    fn ghost_wrong_slot_and_unenchanted_give_nothing() {
        let mut inv = Inventory::new(0);
        // Ghosts (count <= 0) keep their side-table entry
        // but are not worn.
        worn(&mut inv, 0, "minecraft:diamond_helmet", 0,
            &[("protection", 4)]);
        worn(&mut inv, 3, "minecraft:diamond_boots", -1,
            &[("soul_speed", 3)]);
        assert!(inv.worn_enchantments(0).is_empty());
        assert!(inv.worn_enchantments(3).is_empty());
        // Wrong slot: real pieces carried in the wrong
        // cell are not worn there (elytra on the head,
        // helmet on the feet).
        let mut inv = Inventory::new(0);
        worn(&mut inv, 0, "minecraft:elytra", 1,
            &[("unbreaking", 3)]);
        worn(&mut inv, 3, "minecraft:diamond_helmet", 1,
            &[("protection", 4)]);
        assert!(inv.worn_enchantments(0).is_empty());
        assert!(inv.worn_enchantments(3).is_empty());
        // Worn but unenchanted: empty, not an error.
        let mut inv = Inventory::new(0);
        worn(&mut inv, 2, "minecraft:iron_leggings", 1, &[]);
        assert!(inv.worn_enchantments(2).is_empty());
    }

    #[test]
    fn out_of_range_slot_is_empty_not_panic() {
        let mut inv = Inventory::new(0);
        worn(&mut inv, 0, "minecraft:diamond_helmet", 1,
            &[("protection", 4)]);
        // 4 is the offhand equip index, not an armor slot;
        // anything past the armor cells reads empty.
        assert!(inv.worn_enchantments(4).is_empty());
        assert!(inv.worn_enchantments(usize::MAX).is_empty());
        // Truncated (grandfathered restore) armor vec.
        inv.armor.truncate(1);
        assert_eq!(gameplay::enchant_level(
            &inv.worn_enchantments(0), "protection"), 4);
        assert!(inv.worn_enchantments(3).is_empty());
    }
}

// ---------------------------------------------------------------------------
// BH inventory lane (2026-12-16): stamped-NBT provenance was
// the third side-table, but two transfers moved only
// damage/enchantments -- `damage_ref`'s manual re-id on wear
// and `copy_side_data` after a same-id alias swap. The worn /
// second copy's stamp record was orphaned (or never copied),
// so its stamped bytes read as catalog NBT and a later sync
// could re-record an `External` custom-name stamp as
// `SideData`, clearable when the side data went away.
// Local velors file, not a Velors copy.
// ---------------------------------------------------------------------------
#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_provenance_transfer {
    use super::*;

    fn info(container_id: u8, slot: u8) -> SlotInfo {
        SlotInfo { container_id, slot, stack_id: 0, dynamic_id: None }
    }

    /// Enchanted, damaged sword whose NBT stamp is recorded
    /// `External` (e.g. a custom name the server stamped).
    fn stamped_sword(inv: &mut Inventory) -> ItemStack {
        let mut sword =
            ItemStack::new("minecraft:diamond_sword", 1, 0);
        sword.nbt = Some(vec![0x0A, 3, 3]);
        inv.enchantments.insert(sword.stack_id,
            vec![("sharpness".to_string(), 5)]);
        inv.damage.insert(sword.stack_id, 10);
        inv.nbt_provenance.insert(sword.stack_id,
            NbtProvenance::External(vec![0x0A, 3, 3]));
        sword
    }

    fn provenance(inv: &Inventory, stack: &ItemStack)
        -> Option<NbtProvenance>
    {
        inv.nbt_provenance.get(&stack.stack_id).cloned()
    }

    #[test]
    fn wear_moves_provenance_to_fresh_id() {
        let mut inv = Inventory::new(0);
        let sword = stamped_sword(&mut inv);
        let old_id = sword.stack_id;
        inv.inventory[0] = Some(sword);
        assert!(!inv.damage_ref(SlotRef::Inventory(0), 5));
        let worn = inv.inventory[0].as_ref().unwrap();
        assert_ne!(worn.stack_id, old_id);
        assert_eq!(inv.damage_of(worn), 15);
        assert_eq!(provenance(&inv, worn),
            Some(NbtProvenance::External(vec![0x0A, 3, 3])));
        // No orphan left under the old id.
        assert!(!inv.nbt_provenance.contains_key(&old_id));
        assert!(!inv.enchantments.contains_key(&old_id));
    }

    #[test]
    fn wear_clones_provenance_for_live_alias() {
        // Two copies share one id; wearing one must not
        // strip the other's stamp record (or enchants).
        let mut inv = Inventory::new(0);
        let sword = stamped_sword(&mut inv);
        inv.inventory[0] = Some(sword.clone());
        inv.inventory[1] = Some(sword);
        assert!(!inv.damage_ref(SlotRef::Inventory(0), 5));
        let a = inv.inventory[0].as_ref().unwrap();
        let b = inv.inventory[1].as_ref().unwrap();
        assert_ne!(a.stack_id, b.stack_id);
        assert_eq!((inv.damage_of(a), inv.damage_of(b)), (15, 10));
        for stack in [a, b] {
            assert_eq!(provenance(&inv, stack),
                Some(NbtProvenance::External(vec![0x0A, 3, 3])));
            assert_eq!(gameplay::enchant_level(
                &inv.enchantments_of(stack), "sharpness"), 5);
        }
    }

    #[test]
    fn alias_swap_and_place_swap_copy_provenance() {
        // Swap action between two same-id copies: both keep
        // the stamp record, not just damage/enchantments.
        let mut inv = Inventory::new(0);
        let sword = stamped_sword(&mut inv);
        inv.inventory[0] = Some(sword.clone());
        inv.inventory[1] = Some(sword);
        inv.apply_stack_actions(&[StackAction::Swap {
            src: info(CONTAINER_HOTBAR, 0),
            dst: info(CONTAINER_HOTBAR, 1),
        }]);
        for i in [0, 1] {
            let stack = inv.inventory[i].as_ref().unwrap();
            assert_eq!(provenance(&inv, stack),
                Some(NbtProvenance::External(vec![0x0A, 3, 3])),
                "slot {i}");
            assert_eq!(inv.damage_of(stack), 10);
        }
        // Place-swap (whole Move onto a different item)
        // between same-id copies takes the other
        // copy_side_data caller; same expectation.
        let mut inv = Inventory::new(0);
        let sword = stamped_sword(&mut inv);
        let mut dirt = sword.clone();
        dirt.name = "minecraft:dirt".to_string();
        inv.inventory[0] = Some(sword);
        inv.inventory[1] = Some(dirt);
        inv.apply_stack_actions(&[StackAction::Move {
            raw_type: 0, count: 1,
            src: info(CONTAINER_HOTBAR, 0),
            dst: info(CONTAINER_HOTBAR, 1),
        }]);
        assert_eq!(inv.inventory[0].as_ref().unwrap().name,
            "minecraft:dirt");
        assert_eq!(inv.inventory[1].as_ref().unwrap().name,
            "minecraft:diamond_sword");
        for i in [0, 1] {
            let stack = inv.inventory[i].as_ref().unwrap();
            assert_eq!(provenance(&inv, stack),
                Some(NbtProvenance::External(vec![0x0A, 3, 3])),
                "slot {i}");
        }
    }
}

// ---------------------------------------------------------------------------
// BH inventory lane (2026-12-16, next audit): name-resolution
// and non-finite/wire-id edges. `armor_info` matched
// `turtle_helmet` only namespaced while `max_durability`/
// `equip_slot`/`offhand_allowed` match the short name, so a
// bare turtle shell could not equip and gameplay/items
// carried workarounds; the worn readers (`wearing_*`,
// `shield_slot`) had the same full-name-only checks.
// A NaN hit wore armor (`floor(NaN) as i64` maxed to 1).
// `creative_catalog_entry` truncated a huge wire id with
// `as usize` (32-bit wrap to entry 1). Local velors file,
// not a Velors copy.
// ---------------------------------------------------------------------------
#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_name_and_nonfinite_audit {
    use super::*;

    #[test]
    fn bare_turtle_helmet_equips_and_counts() {
        assert_eq!(armor_info("turtle_helmet"), Some((0, 2)));
        assert_eq!(
            armor_info("minecraft:turtle_helmet"),
            Some((0, 2))
        );
        assert_eq!(equip_slot("turtle_helmet"), Some(0));
        let mut inv = Inventory::new(0);
        assert!(inv.set_ref(
            SlotRef::Armor(0),
            Some(ItemStack::new("turtle_helmet", 1, 0)),
        ));
        assert_eq!(inv.armor_points(), 2);
        assert!(inv.wearing_turtle_helmet());
    }

    #[test]
    fn bare_worn_pieces_and_shield_resolve() {
        let mut inv = Inventory::new(0);
        inv.armor[3] =
            Some(ItemStack::new("leather_boots", 1, 0));
        assert!(inv.wearing_leather_boots());
        // Bare shield in the offhand / held hand.
        inv.offhand[0] = Some(ItemStack::new("shield", 1, 0));
        assert_eq!(inv.shield_slot(), Some(SlotRef::Offhand));
        inv.inventory[0] = Some(ItemStack::new("shield", 1, 0));
        assert_eq!(
            inv.shield_slot(),
            Some(SlotRef::Inventory(0))
        );
    }

    #[test]
    fn nan_hit_wears_nothing() {
        assert_eq!(armor_durability_loss(f64::NAN, "zombie"), 0);
        let mut shield_inv = Inventory::new(0);
        shield_inv.offhand[0] =
            Some(ItemStack::new("minecraft:shield", 1, 0));
        assert_eq!(
            shield_inv.damage_shield_at(SlotRef::Offhand, f64::NAN),
            (0, false));
        // Real hits unchanged.
        assert_eq!(armor_durability_loss(10.0, "zombie"), 2);
        assert_eq!(
            shield_inv.damage_shield_at(SlotRef::Offhand, 10.5),
            (11, false));
        let mut inv = Inventory::new(0);
        inv.armor[1] = Some(ItemStack::new(
            "minecraft:diamond_chestplate", 1, 0,
        ));
        assert!(inv
            .damage_armor_for_hit(f64::NAN, "zombie")
            .is_empty());
        let chest = inv.armor[1].as_ref().unwrap();
        assert_eq!(inv.damage_of(chest), 0);
    }

    #[test]
    fn huge_creative_entry_id_never_wraps() {
        assert!(creative_catalog_entry(1).is_some());
        assert!(creative_catalog_entry(u64::MAX).is_none());
        // 2^32+1 wrapped to entry 1 under `as usize` on
        // 32-bit targets; must stay out of range everywhere.
        assert!(creative_catalog_entry(
            u64::from(u32::MAX) + 2
        )
        .is_none());
    }
}

// ---------------------------------------------------------------------------
// BH inventory lane (2026-12-16, next audit): stack_id 0 is
// the unassigned sentinel (creative catalog templates), and
// apply_nbt_stamp / ghost purge / reconcile already treat
// key-0 side-data as belonging to no stack -- but the
// damage/enchantment accessors and transfers did not, so
// entries keyed by 0 granted their damage/enchantments to
// every template stack, set_ref/reid/damage_ref adopted or
// deleted them, and MineBlock recorded wear under key 0.
// Local velors file, not a Velors copy.
// ---------------------------------------------------------------------------
#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_template_id0_side_data {
    use super::*;

    fn template(name: &str, count: i32) -> ItemStack {
        let mut s = ItemStack::new(name, count, 0);
        s.stack_id = 0;
        s
    }

    fn seed_key0(inv: &mut Inventory) {
        inv.damage.insert(0, 10);
        inv.enchantments.insert(0,
            vec![("protection".to_string(), 4)]);
    }

    fn key0_intact(inv: &Inventory) {
        assert_eq!(inv.damage.get(&0), Some(&10));
        assert_eq!(
            gameplay::enchant_level(
                inv.enchantments.get(&0).unwrap(),
                "protection"),
            4);
    }

    #[test]
    fn key0_grants_nothing_to_templates() {
        let mut inv = Inventory::new(0);
        seed_key0(&mut inv);
        inv.armor[1] =
            Some(template("minecraft:diamond_chestplate", 1));
        inv.inventory[0] =
            Some(template("minecraft:diamond_sword", 1));
        let chest = inv.armor[1].as_ref().unwrap();
        let sword = inv.inventory[0].as_ref().unwrap();
        assert_eq!(inv.damage_of(chest), 0);
        assert_eq!(inv.damage_of(sword), 0);
        assert!(inv.enchantments_of(chest).is_empty());
        assert!(inv.worn_enchantments(1).is_empty());
        assert!(inv.held_enchantments().is_empty());
        // The piece itself still counts; only the key-0
        // enchantment does not.
        assert_eq!(inv.armor_points(), 8);
        assert_eq!(inv.protection_epf_total("generic"), 0);
        // A template stack is not side-data-bearing: it
        // merges like a plain stack instead of being
        // placed whole under the sentinel id.
        let mut inv = Inventory::new(0);
        seed_key0(&mut inv);
        inv.inventory[0] =
            Some(ItemStack::new("minecraft:stone", 60, 0));
        assert_eq!(inv.add_to_inventory(
            &template("minecraft:stone", 10)), 0);
        assert_eq!(inv.inventory[0].as_ref().unwrap().count, 64);
        assert_eq!(inv.inventory[1].as_ref().unwrap().count, 6);
        key0_intact(&inv);
    }

    #[test]
    fn transfers_neither_adopt_nor_delete_key0() {
        // set_ref fresh-ids the template without adopting
        // (or removing) the key-0 entries.
        let mut inv = Inventory::new(0);
        seed_key0(&mut inv);
        assert!(inv.set_ref(SlotRef::Inventory(0),
            Some(template("minecraft:diamond_sword", 1))));
        let placed = inv.inventory[0].as_ref().unwrap();
        assert_ne!(placed.stack_id, 0);
        assert_eq!(inv.damage_of(placed), 0);
        assert!(inv.enchantments_of(placed).is_empty());
        key0_intact(&inv);
        // Wear on a template starts from 0, not key-0's 10,
        // and leaves key 0 untouched.
        let mut inv = Inventory::new(0);
        seed_key0(&mut inv);
        inv.inventory[2] =
            Some(template("minecraft:diamond_sword", 1));
        assert!(!inv.damage_ref(SlotRef::Inventory(2), 5));
        let worn = inv.inventory[2].as_ref().unwrap();
        assert_ne!(worn.stack_id, 0);
        assert_eq!(inv.damage_of(worn), 5);
        assert!(inv.enchantments_of(worn).is_empty());
        key0_intact(&inv);
        // Destroying a template (clear) purges nothing
        // under key 0.
        assert_eq!(inv.clear_items(
            Some("minecraft:diamond_sword"), -1), 1);
        key0_intact(&inv);
    }

    #[test]
    fn mine_block_wear_never_lands_under_key0() {
        let mut inv = Inventory::new(0);
        seed_key0(&mut inv);
        inv.inventory[0] =
            Some(template("minecraft:diamond_pickaxe", 1));
        // Report 3 points of wear (limit 1561).
        inv.apply_stack_actions(&[StackAction::MineBlock {
            hotbar_slot: 0, durability: 1561 - 3,
            stack_id: 0,
        }]);
        let pick = inv.inventory[0].as_ref().unwrap();
        assert_ne!(pick.stack_id, 0);
        assert_eq!(inv.damage_of(pick), 3);
        key0_intact(&inv);
    }
}

// ---------------------------------------------------------------------------
// BH inventory lane (2026-12-16, next audit): the id-0
// side-data guards above covered reads/transfers, but
// whole-stack placements and drops still emitted live
// stacks carrying the sentinel -- a filled-bundle template
// placed whole by add_to_inventory, a whole split_clone_count
// of a template, a death-dropped template, and a legacy
// creative creation credited into a container cell (which
// bypasses set_ref's fresh id) all aliased every other
// template stack. They now take a fresh id; bundle contents
// ride on-stack and key-0 entries belong to no stack, so
// nothing is lost. Local velors file, not a Velors copy.
// ---------------------------------------------------------------------------
#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_template_id0_placement {
    use super::*;

    fn filled_bundle_template() -> ItemStack {
        let mut s = ItemStack::new("minecraft:bundle", 1, 0);
        s.stack_id = 0;
        s.bundle = Some(Box::new(packets::BundleData {
            items: vec![ItemStack::new("minecraft:stone", 3, 0)],
            selected: 0,
        }));
        s
    }

    fn seed_key0(inv: &mut Inventory) {
        inv.damage.insert(0, 10);
        inv.enchantments.insert(0,
            vec![("curse_of_vanishing".to_string(), 1)]);
    }

    fn key0_intact(inv: &Inventory) {
        assert_eq!(inv.damage.get(&0), Some(&10));
        assert_eq!(
            gameplay::enchant_level(
                inv.enchantments.get(&0).unwrap(),
                "curse_of_vanishing"),
            1);
    }

    #[test]
    fn filled_bundle_template_placed_whole_gets_fresh_id() {
        let mut inv = Inventory::new(0);
        seed_key0(&mut inv);
        assert_eq!(inv.add_to_inventory(
            &filled_bundle_template()), 0);
        assert_eq!(inv.add_to_inventory(
            &filled_bundle_template()), 0);
        let a = inv.inventory[0].as_ref().unwrap();
        let b = inv.inventory[1].as_ref().unwrap();
        assert_ne!(a.stack_id, 0);
        assert_ne!(b.stack_id, 0);
        assert_ne!(a.stack_id, b.stack_id);
        assert!(bundle_non_empty(a) && bundle_non_empty(b));
        assert_eq!(a.bundle_items()[0].count, 3);
        assert_eq!(inv.damage_of(a), 0);
        assert!(inv.enchantments_of(a).is_empty());
        key0_intact(&inv);
    }

    #[test]
    fn whole_split_clone_of_template_gets_fresh_id() {
        let whole = split_clone_count(
            &filled_bundle_template(), 1);
        assert_ne!(whole.stack_id, 0);
        assert!(bundle_non_empty(&whole));
        // A real id is still kept whole: side-tables key
        // on it and set_ref transfers them.
        let mut real = filled_bundle_template();
        real.stack_id = new_stack_id();
        let kept = split_clone_count(&real, 1);
        assert_eq!(kept.stack_id, real.stack_id);
        assert!(bundle_non_empty(&kept));
    }

    #[test]
    fn death_dropped_template_gets_fresh_id() {
        let mut inv = Inventory::new(0);
        seed_key0(&mut inv);
        let mut sword =
            ItemStack::new("minecraft:diamond_sword", 1, 0);
        sword.stack_id = 0;
        inv.inventory[0] = Some(sword);
        // Key-0 curse of vanishing is no stack's curse:
        // the template drops, it does not vanish.
        let out = inv.take_death_drops(false);
        assert_eq!(out.vanished, 0);
        assert_eq!(out.drops.len(), 1);
        let drop = &out.drops[0];
        assert_ne!(drop.stack_id, 0);
        assert_eq!(inv.damage_of(drop), 0);
        assert!(inv.enchantments_of(drop).is_empty());
        key0_intact(&inv);
    }

    #[test]
    fn legacy_creative_creation_into_container_gets_fresh_id() {
        let action = |source, window, slot, old, new| {
            InventoryAction {
                source,
                window,
                flags: None,
                slot,
                old_item: old,
                new_item: new,
            }
        };
        let stack = |name: &str, count: i32| {
            Some(ItemStack::new(name.to_string(), count, 0))
        };
        let mut inv = Inventory::new(1);
        let mut view: Vec<Option<ItemStack>> = vec![None];
        let out = inv.apply_legacy_actions_with_container(
            &[
                action(3, None, 0, None,
                       stack("minecraft:apple", 3)),
                action(0, Some(7), 0, None,
                       stack("minecraft:apple", 3)),
            ],
            None,
            LegacyContainer {
                window_id: 7,
                slots: &mut view,
                take_only: &[],
                accepts: None,
            },
        );
        assert!(out.valid);
        let placed = view[0].as_ref().unwrap();
        assert_eq!(placed.count, 3);
        assert_ne!(placed.stack_id, 0);
    }
}

// ---------------------------------------------------------------------------
// BH inventory lane (2026-12-16, next audit): whole-stack
// placements/drops fresh-id id-0 templates (above), but
// in-place growth/retention still left live stacks on the
// sentinel -- add_to_inventory merging INTO a template cell
// (the only merge path that never re-idded), a partial
// /clear remainder, pick-block relocating a displaced
// template to a free slot, and a keepInventory-kept
// template. All now take a fresh id when (and only when)
// the stack carries id 0; real ids keep their side-tables
// and key-0 entries belong to no stack. Local velors file,
// not a Velors copy.
// ---------------------------------------------------------------------------
#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_template_id0_merge_retention {
    use super::*;

    fn template(name: &str, count: i32) -> ItemStack {
        let mut s = ItemStack::new(name, count, 0);
        s.stack_id = 0;
        s
    }

    fn seed_key0(inv: &mut Inventory) {
        inv.damage.insert(0, 10);
        inv.enchantments.insert(0,
            vec![("curse_of_vanishing".to_string(), 1)]);
    }

    fn key0_intact(inv: &Inventory) {
        assert_eq!(inv.damage.get(&0), Some(&10));
        assert_eq!(
            gameplay::enchant_level(
                inv.enchantments.get(&0).unwrap(),
                "curse_of_vanishing"),
            1);
    }

    #[test]
    fn merge_into_template_cell_fresh_ids_it() {
        let mut inv = Inventory::new(0);
        seed_key0(&mut inv);
        inv.inventory[0] =
            Some(template("minecraft:stone", 60));
        assert_eq!(inv.add_to_inventory(
            &ItemStack::new("minecraft:stone", 10, 0)), 0);
        let grown = inv.inventory[0].as_ref().unwrap();
        assert_eq!(grown.count, 64);
        assert_ne!(grown.stack_id, 0);
        assert_eq!(inv.inventory[1].as_ref().unwrap().count, 6);
        assert_eq!(inv.damage_of(grown), 0);
        assert!(inv.enchantments_of(grown).is_empty());
        key0_intact(&inv);
    }

    #[test]
    fn partial_clear_template_remainder_fresh_id() {
        let mut inv = Inventory::new(0);
        seed_key0(&mut inv);
        inv.inventory[0] =
            Some(template("minecraft:stone", 10));
        assert_eq!(inv.clear_items(
            Some("minecraft:stone"), 4), 4);
        let rest = inv.inventory[0].as_ref().unwrap();
        assert_eq!(rest.count, 6);
        assert_ne!(rest.stack_id, 0);
        key0_intact(&inv);
    }

    #[test]
    fn pick_block_displaced_template_fresh_id() {
        // Creative, hotbar full of plain stacks: pick-block
        // displaces the selected template to a free main
        // slot instead of destroying it.
        let mut inv = Inventory::new(1);
        seed_key0(&mut inv);
        inv.inventory[0] =
            Some(template("minecraft:dirt", 5));
        for i in 1..9 {
            inv.inventory[i] = Some(
                ItemStack::new("minecraft:stone", 1, 0));
        }
        assert!(inv.pick_block("minecraft:diamond_block"));
        assert_eq!(
            inv.inventory[0].as_ref().unwrap().name,
            "minecraft:diamond_block");
        let moved = inv.inventory[9].as_ref().unwrap();
        assert_eq!(moved.name, "minecraft:dirt");
        assert_eq!(moved.count, 5);
        assert_ne!(moved.stack_id, 0);
        assert!(inv.enchantments_of(moved).is_empty());
        key0_intact(&inv);
    }

    #[test]
    fn death_kept_template_fresh_id() {
        let mut inv = Inventory::new(0);
        seed_key0(&mut inv);
        inv.inventory[0] =
            Some(template("minecraft:diamond_sword", 1));
        // Key-0 curse of vanishing is no stack's curse:
        // under keepInventory the template is kept, with a
        // real id for the respawned live stack.
        let out = inv.take_death_drops(true);
        assert_eq!(out.vanished, 0);
        assert!(out.drops.is_empty());
        let kept = inv.inventory[0].as_ref().unwrap();
        assert_ne!(kept.stack_id, 0);
        assert_eq!(inv.damage_of(kept), 0);
        assert!(inv.enchantments_of(kept).is_empty());
        key0_intact(&inv);
    }
}

// ---------------------------------------------------------------------------
// BH inventory lane (2026-12-16, next audit): merge/placement
// retention fresh-ids id-0 templates (above), but clone /
// partial-split / hotbar pick-select / PlayerState import
// still retained or minted live stacks on the sentinel --
// clone_stack copied id 0 verbatim, split_stack's partial
// remainder stayed on 0 while its taken part got a fresh
// id, pick_block selecting a template already in the
// hotbar never re-idded it (the main-inventory swap arm
// did), and from_player imported id-0 cells as-is. All
// now take fresh ids; real ids and key-0 entries are
// untouched. Local velors file, not a Velors copy.
// ---------------------------------------------------------------------------
#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_template_id0_clone_split_import {
    use super::*;

    fn template(name: &str, count: i32) -> ItemStack {
        let mut s = ItemStack::new(name, count, 0);
        s.stack_id = 0;
        s
    }

    #[test]
    fn clone_and_partial_split_of_template_fresh_id() {
        let cloned = clone_stack(
            &template("minecraft:stone", 10), Some(4));
        assert_eq!(cloned.count, 4);
        assert_ne!(cloned.stack_id, 0);
        // A real id is still kept (alias contract).
        let real = ItemStack::new("minecraft:stone", 10, 0);
        assert_eq!(
            clone_stack(&real, None).stack_id, real.stack_id);
        // Partial split: remainder AND taken part are
        // live stacks with distinct real ids; the
        // bundle stays with the remainder.
        let mut bundle = template("minecraft:bundle", 2);
        bundle.bundle = Some(Box::new(packets::BundleData {
            items: vec![
                ItemStack::new("minecraft:stone", 3, 0)],
            selected: 0,
        }));
        let part = split_stack(&mut bundle, 1).unwrap();
        assert_eq!(bundle.count, 1);
        assert_ne!(bundle.stack_id, 0);
        assert!(bundle_non_empty(&bundle));
        assert_ne!(part.stack_id, 0);
        assert_ne!(part.stack_id, bundle.stack_id);
        assert!(part.bundle.is_none());
    }

    #[test]
    fn pick_block_selecting_hotbar_template_fresh_id() {
        let mut inv = Inventory::new(0);
        inv.damage.insert(0, 10);
        inv.inventory[3] =
            Some(template("minecraft:dirt", 5));
        assert!(inv.pick_block("minecraft:dirt"));
        assert_eq!(inv.selected_slot, 3);
        let held = inv.inventory[3].as_ref().unwrap();
        assert_eq!(held.count, 5);
        assert_ne!(held.stack_id, 0);
        assert_eq!(inv.damage_of(held), 0);
        // Key-0 entries belong to no stack: untouched.
        assert_eq!(inv.damage.get(&0), Some(&10));
    }

    #[test]
    fn from_player_import_fresh_ids_templates() {
        let mut player = PlayerState::default();
        player.inventory[0] =
            Some(template("minecraft:stone", 10));
        player.inventory[1] =
            Some(template("minecraft:stone", 10));
        player.armor[1] = Some(
            template("minecraft:diamond_chestplate", 1));
        player.cursor =
            Some(template("minecraft:apple", 3));
        player.crafting[0] =
            Some(template("minecraft:dirt", 2));
        let real = ItemStack::new("minecraft:apple", 1, 0);
        player.inventory[2] = Some(real.clone());
        let inv = Inventory::from_player(&player);
        let a = inv.inventory[0].as_ref().unwrap();
        let b = inv.inventory[1].as_ref().unwrap();
        assert_ne!(a.stack_id, 0);
        assert_ne!(b.stack_id, 0);
        assert_ne!(a.stack_id, b.stack_id);
        assert_ne!(
            inv.armor[1].as_ref().unwrap().stack_id, 0);
        assert_ne!(inv.cursor.as_ref().unwrap().stack_id, 0);
        assert_ne!(
            inv.crafting[0].as_ref().unwrap().stack_id, 0);
        // Real ids survive the import unchanged.
        assert_eq!(
            inv.inventory[2].as_ref().unwrap().stack_id,
            real.stack_id);
    }
}

// ---------------------------------------------------------------------------
// BH inventory lane (2026-12-16, next audit): outer-stack
// merge/placement/clone/split/pick/import fresh-id id-0
// templates (above), but bundle CONTENTS rewritten by a
// stack-request insert/pickup were not -- try_insert
// merging keeps the existing inner stack's identity, so
// merging into a grandfathered id-0 inner template grew
// a live inner stack on the sentinel, and duplicate live
// inner ids (split chunks / grandfathered contents)
// aliased each other's side-tables. Contents are now
// normalized on both rewrite arms; first carrier of a
// real id keeps it, duplicates copy side-tables, key-0
// entries belong to no stack. Local velors file, not a
// Velors copy.
// ---------------------------------------------------------------------------
#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_template_id0_bundle_contents {
    use super::*;

    fn info(c: u8, slot: u8) -> SlotInfo {
        SlotInfo { container_id: c, slot, stack_id: 0, dynamic_id: None }
    }

    fn mv(count: u8, src: SlotInfo, dst: SlotInfo) -> StackAction {
        StackAction::Move { raw_type: 0, count, src, dst }
    }

    fn template(name: &str, count: i32) -> ItemStack {
        let mut s = ItemStack::new(name, count, 0);
        s.stack_id = 0;
        s
    }

    fn bundle_with(items: Vec<ItemStack>) -> ItemStack {
        let mut b = ItemStack::new("minecraft:bundle", 1, 0);
        items::BundleContents { items, selected: -1 }
            .store_into(&mut b);
        b
    }

    fn seed_key0(inv: &mut Inventory) {
        inv.damage.insert(0, 10);
        inv.enchantments.insert(0,
            vec![("protection".to_string(), 4)]);
    }

    fn key0_intact(inv: &Inventory) {
        assert_eq!(inv.damage.get(&0), Some(&10));
        assert_eq!(
            gameplay::enchant_level(
                inv.enchantments.get(&0).unwrap(),
                "protection"),
            4);
    }

    #[test]
    fn bundle_insert_merging_into_id0_inner_fresh_ids_it() {
        // 60 template stone inside; of 10 cursor stone
        // exactly 4 fit (weight), merging into the inner
        // template cell instead of landing as a new stack.
        let mut inv = Inventory::new(0);
        seed_key0(&mut inv);
        inv.inventory[0] = Some(bundle_with(vec![
            template("minecraft:stone", 60)]));
        inv.cursor =
            Some(ItemStack::new("minecraft:stone", 10, 0));
        let (_, notes, _) = inv.apply_stack_actions(&[mv(
            10, info(CONTAINER_CURSOR, 0),
            info(CONTAINER_HOTBAR, 0))]);
        assert!(notes.iter().any(|n| n.contains("bundle insert")),
            "{notes:?}");
        assert_eq!(inv.cursor.as_ref().unwrap().count, 6);
        let bundle = inv.inventory[0].as_ref().unwrap();
        let contents = items::BundleContents::take_from(bundle);
        assert_eq!(contents.items.len(), 1);
        let inner = &contents.items[0];
        assert_eq!(inner.count, 64);
        assert_ne!(inner.stack_id, 0);
        assert_eq!(inv.damage_of(inner), 0);
        assert!(inv.enchantments_of(inner).is_empty());
        key0_intact(&inv);
    }

    #[test]
    fn bundle_pickup_merging_into_id0_inner_fresh_ids_it() {
        // Cursor bundle holding 60 template stone picks up
        // the 4 stone in the hotbar, merging into the
        // inner template cell.
        let mut inv = Inventory::new(0);
        seed_key0(&mut inv);
        inv.inventory[2] =
            Some(ItemStack::new("minecraft:stone", 4, 0));
        inv.cursor = Some(bundle_with(vec![
            template("minecraft:stone", 60)]));
        inv.apply_stack_actions(&[mv(
            1, info(CONTAINER_CURSOR, 0),
            info(CONTAINER_HOTBAR, 2))]);
        assert!(inv.inventory[2].is_none());
        let bundle = inv.cursor.as_ref().unwrap();
        let contents = items::BundleContents::take_from(bundle);
        assert_eq!(contents.items.len(), 1);
        let inner = &contents.items[0];
        assert_eq!(inner.count, 64);
        assert_ne!(inner.stack_id, 0);
        assert_eq!(inv.damage_of(inner), 0);
        assert!(inv.enchantments_of(inner).is_empty());
        key0_intact(&inv);
    }

    #[test]
    fn bundle_rewrite_dealiases_duplicate_inner_ids() {
        // Grandfathered contents: stone and dirt share one
        // real id (and its side-tables). Inserting an egg
        // rewrites the contents; the first carrier keeps
        // the id, the duplicate takes a fresh id with the
        // side-tables copied, not stripped or shared.
        let mut inv = Inventory::new(0);
        let shared = new_stack_id();
        let mut stone = ItemStack::new("minecraft:stone", 10, 0);
        stone.stack_id = shared;
        let mut dirt = ItemStack::new("minecraft:dirt", 10, 0);
        dirt.stack_id = shared;
        inv.damage.insert(shared, 7);
        inv.enchantments.insert(shared,
            vec![("protection".to_string(), 4)]);
        inv.inventory[0] = Some(bundle_with(vec![stone, dirt]));
        inv.cursor =
            Some(ItemStack::new("minecraft:egg", 1, 0));
        inv.apply_stack_actions(&[mv(
            1, info(CONTAINER_CURSOR, 0),
            info(CONTAINER_HOTBAR, 0))]);
        let bundle = inv.inventory[0].as_ref().unwrap();
        let contents = items::BundleContents::take_from(bundle);
        assert_eq!(contents.items.len(), 3);
        let egg = &contents.items[0];
        let stone = &contents.items[1];
        let dirt = &contents.items[2];
        assert_eq!(stone.stack_id, shared);
        assert_ne!(dirt.stack_id, 0);
        assert_ne!(dirt.stack_id, shared);
        assert_ne!(egg.stack_id, 0);
        assert_ne!(egg.stack_id, shared);
        assert_ne!(egg.stack_id, dirt.stack_id);
        for inner in [stone, dirt] {
            assert_eq!(inv.damage_of(inner), 7);
            assert_eq!(
                gameplay::enchant_level(
                    &inv.enchantments_of(inner), "protection"),
                4);
        }
    }

    #[test]
    fn normalize_reaches_nested_contents_ghosts_untouched() {
        let mut inv = Inventory::new(0);
        let mut contents = items::BundleContents {
            items: vec![
                bundle_with(vec![template("minecraft:stone", 3)]),
                template("minecraft:dirt", 0),
            ],
            selected: -1,
        };
        let outer_id = contents.items[0].stack_id;
        inv.normalize_bundle_contents(&mut contents);
        // First carrier of a real id keeps it; the nested
        // id-0 template is fresh-idded; the ghost holds
        // nothing and stays for the usual purge paths.
        assert_eq!(contents.items[0].stack_id, outer_id);
        let nested = &contents.items[0].bundle_items()[0];
        assert_eq!(nested.count, 3);
        assert_ne!(nested.stack_id, 0);
        assert_ne!(nested.stack_id, outer_id);
        assert_eq!(contents.items[1].count, 0);
        assert_eq!(contents.items[1].stack_id, 0);
    }
}

// ---------------------------------------------------------------------------
// BH inventory lane (2026-12-16, next audit): bundle
// CONTENTS are normalized on rewrite (above), but live
// OUTER cells still rendered duplicate identities at
// sync -- grandfathered / plugin-written cells sharing
// one real stack_id sent the client the same id twice,
// shared every side-table, and reconcile wiped stamped
// NBT by the shared id. sync_packets now normalizes
// live cell ids first (first carrier keeps its id,
// duplicates fresh-id with side-tables copied, id-0
// templates fresh-id adopting nothing); unique real
// ids stay stable and ghosts keep their real id for
// the purge paths. Local velors file, not a Velors
// copy.
// ---------------------------------------------------------------------------
#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_sync_live_cell_ids {
    use super::*;

    fn template(name: &str, count: i32) -> ItemStack {
        let mut s = ItemStack::new(name, count, 0);
        s.stack_id = 0;
        s
    }

    #[test]
    fn duplicate_live_cells_dealiased_side_data_copied() {
        let mut inv = Inventory::new(0);
        let sword =
            ItemStack::new("minecraft:diamond_sword", 1, 0);
        let shared = sword.stack_id;
        inv.damage.insert(shared, 7);
        inv.enchantments.insert(shared,
            vec![("sharpness".to_string(), 5)]);
        inv.inventory[0] = Some(sword.clone());
        inv.inventory[1] = Some(sword.clone());
        // The staged creative item is a live stack too:
        // sharing the cell id must not alias it either.
        inv.created_item = Some(sword);
        inv.sync_packets(7);
        let a = inv.inventory[0].as_ref().unwrap();
        let b = inv.inventory[1].as_ref().unwrap();
        let staged = inv.created_item.as_ref().unwrap();
        // First carrier keeps the id; duplicates are
        // fresh, distinct, and keep their own copy of
        // the side-tables (not stripped, not shared).
        assert_eq!(a.stack_id, shared);
        assert_ne!(b.stack_id, 0);
        assert_ne!(b.stack_id, shared);
        assert_ne!(staged.stack_id, 0);
        assert_ne!(staged.stack_id, shared);
        assert_ne!(staged.stack_id, b.stack_id);
        for stack in [a, b, staged] {
            assert_eq!(inv.damage_of(stack), 7);
            assert_eq!(
                gameplay::enchant_level(
                    &inv.enchantments_of(stack), "sharpness"),
                5);
        }
        // Ids are stable once normalized: a second sync
        // re-ids nothing.
        let ids = (a.stack_id, b.stack_id, staged.stack_id);
        inv.sync_packets(7);
        assert_eq!(ids, (
            inv.inventory[0].as_ref().unwrap().stack_id,
            inv.inventory[1].as_ref().unwrap().stack_id,
            inv.created_item.as_ref().unwrap().stack_id,
        ));
    }

    #[test]
    fn duplicate_stamp_reconcile_judges_each_copy() {
        // Two copies share one id and one SideData stamp
        // record; the first copy's bytes were superseded
        // (custom name), the second still holds the
        // stale stamp, and the side data is gone.
        // Reconcile used to wipe by the shared id,
        // clearing the live name bytes too.
        let mut inv = Inventory::new(0);
        let mut named =
            ItemStack::new("minecraft:diamond_sword", 1, 0);
        named.nbt = Some(vec![0x0A, 7, 7]);
        let shared = named.stack_id;
        let mut stale = named.clone();
        stale.nbt = Some(vec![0x0A, 1, 2, 3]);
        inv.inventory[0] = Some(named);
        inv.inventory[1] = Some(stale);
        inv.nbt_provenance.insert(shared,
            NbtProvenance::SideData(vec![0x0A, 1, 2, 3]));
        inv.sync_packets(7);
        let a = inv.inventory[0].as_ref().unwrap();
        let b = inv.inventory[1].as_ref().unwrap();
        assert_eq!(a.stack_id, shared);
        assert_eq!(a.nbt, Some(vec![0x0A, 7, 7]));
        assert_eq!(
            inv.nbt_provenance.get(&shared),
            Some(&NbtProvenance::External(vec![0x0A, 7, 7])));
        assert_ne!(b.stack_id, shared);
        assert_eq!(b.nbt, None);
        assert!(!inv.nbt_provenance.contains_key(&b.stack_id));
    }

    #[test]
    fn id0_templates_and_ghost_fresh_key0_intact() {
        let mut inv = Inventory::new(0);
        inv.damage.insert(0, 10);
        inv.enchantments.insert(0,
            vec![("protection".to_string(), 4)]);
        inv.inventory[0] =
            Some(template("minecraft:stone", 10));
        inv.inventory[1] =
            Some(template("minecraft:stone", 10));
        inv.cursor = Some(template("minecraft:apple", 3));
        inv.crafting[0] = Some(template("minecraft:dirt", 0));
        let real = ItemStack::new("minecraft:egg", 1, 0);
        let real_id = real.stack_id;
        inv.inventory[2] = Some(real);
        inv.sync_packets(7);
        let a = inv.inventory[0].as_ref().unwrap();
        let b = inv.inventory[1].as_ref().unwrap();
        let cursor = inv.cursor.as_ref().unwrap();
        let ghost = inv.crafting[0].as_ref().unwrap();
        // Live templates and the synced ghost all leave
        // the sentinel with distinct ids; the unique
        // real id is untouched.
        for stack in [a, b, cursor, ghost] {
            assert_ne!(stack.stack_id, 0);
        }
        assert_ne!(a.stack_id, b.stack_id);
        assert_ne!(a.stack_id, cursor.stack_id);
        assert_eq!(
            inv.inventory[2].as_ref().unwrap().stack_id,
            real_id);
        // Key-0 entries belong to no stack: not adopted
        // by the fresh ids, not deleted.
        assert_eq!(inv.damage_of(a), 0);
        assert!(inv.enchantments_of(a).is_empty());
        assert_eq!(inv.damage.get(&0), Some(&10));
        assert_eq!(
            gameplay::enchant_level(
                inv.enchantments.get(&0).unwrap(),
                "protection"),
            4);
    }
}

// ---------------------------------------------------------------------------
// BH inventory lane (2026-12-16, next audit): the ghost
// (count<=0) cluster. `make_stack` minted a fresh-id ghost
// for count<=0 while `stack_from_id` refused it, and a
// Destroy with count 0 on a ghost cell purged its
// side-tables but left the ghost cell in place (the
// non-positive early return in `remove_from_slot` ran
// before the ghost clear). make_stack now refuses
// count<=0, and remove_from_slot clears a ghost cell
// before the non-positive no-op (alias-aware purge, so a
// live stack sharing the ghost's id keeps its tables;
// Destroy count 0 on a live stack stays a no-op).
// Local velors file, not a Velors copy.
// ---------------------------------------------------------------------------
#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_ghost_count_cluster {
    use super::*;

    fn info(container_id: u8, slot: u8) -> SlotInfo {
        SlotInfo { container_id, slot, stack_id: 0, dynamic_id: None }
    }

    fn destroy0(inv: &mut Inventory, slot: u8) {
        inv.apply_stack_actions(&[StackAction::Destroy {
            raw_type: 4, count: 0,
            src: info(CONTAINER_HOTBAR, slot) }]);
    }

    #[test]
    fn make_stack_refuses_nonpositive_count() {
        assert!(make_stack("minecraft:stone", 0, 0).is_none());
        assert!(make_stack("minecraft:stone", -3, 0).is_none());
        let live = make_stack("minecraft:stone", 1, 0).unwrap();
        assert_eq!(live.count, 1);
        assert_ne!(live.stack_id, 0);
        assert!(make_stack(
            "minecraft:not_a_real_item_xyz", 1, 0).is_none());
    }

    #[test]
    fn destroy_count0_clears_ghost_cell_and_tables() {
        let mut inv = Inventory::new(0);
        inv.inventory[0] =
            Some(ItemStack::new("minecraft:stone", 5, 0));
        for (slot, count) in [(1usize, 0), (2, -3)] {
            let ghost =
                ItemStack::new("minecraft:apple", count, 0);
            let sid = ghost.stack_id;
            inv.damage.insert(sid, 4);
            inv.enchantments.insert(sid,
                vec![("protection".to_string(), 1)]);
            inv.inventory[slot] = Some(ghost);
            destroy0(&mut inv, slot as u8);
            assert!(inv.inventory[slot].is_none(),
                "ghost count {count} cell must clear");
            assert!(!inv.damage.contains_key(&sid));
            assert!(!inv.enchantments.contains_key(&sid));
        }
        // Neighbour live stack untouched.
        assert_eq!(inv.inventory[0].as_ref().unwrap().count, 5);
        // Direct non-positive removal clears a ghost too,
        // and stays a no-op on the live neighbour.
        let ghost = ItemStack::new("minecraft:dirt", 0, 0);
        inv.inventory[3] = Some(ghost);
        inv.remove_from_slot(info(CONTAINER_HOTBAR, 3), -5);
        assert!(inv.inventory[3].is_none());
        inv.remove_from_slot(info(CONTAINER_HOTBAR, 0), 0);
        assert_eq!(inv.inventory[0].as_ref().unwrap().count, 5);
    }

    #[test]
    fn destroy_count0_live_stack_is_noop() {
        let mut inv = Inventory::new(0);
        let sword =
            ItemStack::new("minecraft:diamond_sword", 1, 0);
        let sid = sword.stack_id;
        inv.damage.insert(sid, 7);
        inv.enchantments.insert(sid,
            vec![("sharpness".to_string(), 5)]);
        inv.inventory[0] = Some(sword);
        destroy0(&mut inv, 0);
        let rest = inv.inventory[0].as_ref().unwrap();
        assert_eq!(rest.count, 1);
        assert_eq!(rest.stack_id, sid);
        assert_eq!(inv.damage_of(rest), 7);
        assert_eq!(
            gameplay::enchant_level(
                &inv.enchantments_of(rest), "sharpness"),
            5);
    }

    #[test]
    fn destroy_count0_ghost_alias_and_id0_tables_survive() {
        // Ghost sharing a live stack's id: the ghost cell
        // clears, the live alias keeps its side-tables.
        let mut inv = Inventory::new(0);
        let sword =
            ItemStack::new("minecraft:diamond_sword", 1, 0);
        let sid = sword.stack_id;
        inv.damage.insert(sid, 9);
        inv.enchantments.insert(sid,
            vec![("sharpness".to_string(), 3)]);
        let mut ghost = sword.clone();
        ghost.count = 0;
        inv.inventory[0] = Some(sword);
        inv.inventory[1] = Some(ghost);
        destroy0(&mut inv, 1);
        assert!(inv.inventory[1].is_none());
        let live = inv.inventory[0].as_ref().unwrap();
        assert_eq!(live.stack_id, sid);
        assert_eq!(inv.damage_of(live), 9);
        assert_eq!(
            gameplay::enchant_level(
                &inv.enchantments_of(live), "sharpness"),
            3);
        // Id-0 ghost: cell clears, key-0 entries (no
        // stack's) are not purged.
        inv.damage.insert(0, 10);
        let mut template =
            ItemStack::new("minecraft:stone", 0, 0);
        template.stack_id = 0;
        inv.inventory[2] = Some(template);
        destroy0(&mut inv, 2);
        assert!(inv.inventory[2].is_none());
        assert_eq!(inv.damage.get(&0), Some(&10));
    }
}

// ---------------------------------------------------------------------------
// BH inventory lane (2026-12-16, next audit): MineBlock
// sid wear sharing with a duplicate. sync_packets
// de-aliases live OUTER cells, but a duplicate can be
// introduced after that sync (clone_stack / plugin
// write) or survive it as a bundle INNER (contents
// normalize only on bundle rewrite). MineBlock then
// wrote the new damage under the shared sid, wearing
// every copy at once -- damage_ref already de-aliased
// its wear, this path did not. MineBlock wear now
// de-aliases like damage_ref (worn stack fresh-id with
// side-tables copied, alias keeps pre-wear damage; a
// unique sid stays stable), the alias probe also sees
// bundle inners, and a breaking MineBlock leaves a
// surviving alias's tables intact. Local velors file,
// not a Velors copy.
// ---------------------------------------------------------------------------
#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_mine_block_duplicate_sid {
    use super::*;

    fn mine(inv: &mut Inventory, durability: i64, sid: i64) {
        inv.apply_stack_actions(&[StackAction::MineBlock {
            hotbar_slot: 0, durability, stack_id: sid }]);
    }

    fn worn_sword(inv: &mut Inventory) -> ItemStack {
        let sword =
            ItemStack::new("minecraft:diamond_sword", 1, 0);
        inv.damage.insert(sword.stack_id, 10);
        inv.enchantments.insert(sword.stack_id,
            vec![("sharpness".to_string(), 5)]);
        sword
    }

    fn bundle_with(inner: ItemStack) -> ItemStack {
        let mut b = ItemStack::new("minecraft:bundle", 1, 0);
        items::BundleContents {
            items: vec![inner], selected: -1,
        }.store_into(&mut b);
        b
    }

    fn assert_sharp5(inv: &Inventory, stack: &ItemStack) {
        assert_eq!(
            gameplay::enchant_level(
                &inv.enchantments_of(stack), "sharpness"),
            5);
    }

    #[test]
    fn duplicate_after_sync_wear_does_not_share() {
        let mut inv = Inventory::new(0);
        let sword = worn_sword(&mut inv);
        let shared = sword.stack_id;
        inv.inventory[0] = Some(sword);
        inv.sync_packets(7);
        // Unique at sync: id stable. The duplicate is
        // introduced only afterwards (clone/plugin), so
        // no sync de-alias stands between it and wear.
        assert_eq!(
            inv.inventory[0].as_ref().unwrap().stack_id,
            shared);
        let prov =
            inv.nbt_provenance.get(&shared).cloned();
        inv.inventory[1] = inv.inventory[0].clone();
        mine(&mut inv, 1561 - 50, shared);
        let worn = inv.inventory[0].as_ref().unwrap();
        let alias = inv.inventory[1].as_ref().unwrap();
        assert_ne!(worn.stack_id, 0);
        assert_ne!(worn.stack_id, shared);
        assert_eq!(inv.damage_of(worn), 50);
        assert_sharp5(&inv, worn);
        // Alias keeps the shared id, its pre-wear
        // damage, enchantments and provenance record;
        // the worn copy carries its own provenance copy.
        assert_eq!(alias.stack_id, shared);
        assert_eq!(inv.damage_of(alias), 10);
        assert_sharp5(&inv, alias);
        assert_eq!(
            inv.nbt_provenance.get(&shared), prov.as_ref());
        assert_eq!(
            inv.nbt_provenance.get(&worn.stack_id),
            prov.as_ref());
    }

    #[test]
    fn bundle_inner_duplicate_survives_sync_not_worn() {
        let mut inv = Inventory::new(0);
        let sword = worn_sword(&mut inv);
        let shared = sword.stack_id;
        inv.inventory[0] = Some(sword.clone());
        inv.inventory[1] = Some(bundle_with(sword));
        inv.sync_packets(7);
        // Outer cells were unique, so sync changed
        // nothing: the inner duplicate is still live
        // under the worn stack's sid after the sync.
        assert_eq!(
            inv.inventory[0].as_ref().unwrap().stack_id,
            shared);
        let inner = inv.inventory[1].as_ref().unwrap()
            .bundle_items()[0].clone();
        assert_eq!(inner.stack_id, shared);
        mine(&mut inv, 1561 - 50, shared);
        let worn = inv.inventory[0].as_ref().unwrap();
        assert_ne!(worn.stack_id, shared);
        assert_eq!(inv.damage_of(worn), 50);
        assert_sharp5(&inv, worn);
        let inner = inv.inventory[1].as_ref().unwrap()
            .bundle_items()[0].clone();
        assert_eq!(inner.stack_id, shared);
        assert_eq!(inv.damage_of(&inner), 10);
        assert_sharp5(&inv, &inner);
    }

    #[test]
    fn breaking_mine_block_alias_tables_survive() {
        // Outer duplicate: the worn copy breaks, the
        // alias keeps its pre-break tables (not purged,
        // not advanced to the limit).
        let mut inv = Inventory::new(0);
        let sword = worn_sword(&mut inv);
        let shared = sword.stack_id;
        inv.inventory[0] = Some(sword.clone());
        inv.inventory[1] = Some(sword);
        mine(&mut inv, 0, shared);
        assert!(inv.inventory[0].is_none());
        let alias = inv.inventory[1].as_ref().unwrap();
        assert_eq!(alias.stack_id, shared);
        assert_eq!(inv.damage_of(alias), 10);
        assert_sharp5(&inv, alias);
        // Bundle-inner duplicate: same survival through
        // the inner-aware alias probe in the purge.
        let mut inv = Inventory::new(0);
        let sword = worn_sword(&mut inv);
        let shared = sword.stack_id;
        inv.inventory[0] = Some(sword.clone());
        inv.inventory[1] = Some(bundle_with(sword));
        mine(&mut inv, 0, shared);
        assert!(inv.inventory[0].is_none());
        let inner = inv.inventory[1].as_ref().unwrap()
            .bundle_items()[0].clone();
        assert_eq!(inner.stack_id, shared);
        assert_eq!(inv.damage_of(&inner), 10);
        assert_sharp5(&inv, &inner);
    }

    #[test]
    fn elytra_duplicate_caps_dealiased_no_id_churn() {
        let limit = max_durability("minecraft:elytra");
        let mut inv = Inventory::new(0);
        let elytra = ItemStack::new("minecraft:elytra", 1, 0);
        let shared = elytra.stack_id;
        inv.damage.insert(shared, 10);
        inv.inventory[0] = Some(elytra.clone());
        inv.inventory[1] = Some(elytra);
        mine(&mut inv, 0, shared);
        let worn = inv.inventory[0].as_ref().unwrap();
        let worn_id = worn.stack_id;
        assert_ne!(worn_id, shared);
        assert_eq!(inv.damage_of(worn), limit - 1);
        let alias = inv.inventory[1].as_ref().unwrap();
        assert_eq!(alias.stack_id, shared);
        assert_eq!(inv.damage_of(alias), 10);
        // Already at the cap: reporting zero durability
        // again wears nothing and must not re-id.
        mine(&mut inv, 0, worn_id);
        let worn = inv.inventory[0].as_ref().unwrap();
        assert_eq!(worn.stack_id, worn_id);
        assert_eq!(inv.damage_of(worn), limit - 1);
    }

    #[test]
    fn unique_sid_wear_keeps_stable_id() {
        let mut inv = Inventory::new(0);
        let sword = worn_sword(&mut inv);
        let sid = sword.stack_id;
        inv.inventory[0] = Some(sword);
        mine(&mut inv, 1561 - 50, sid);
        let worn = inv.inventory[0].as_ref().unwrap();
        assert_eq!(worn.stack_id, sid);
        assert_eq!(inv.damage_of(worn), 50);
        assert_sharp5(&inv, worn);
    }

    #[test]
    fn damage_ref_bundle_inner_alias_not_stripped() {
        // The inner-aware probe also covers the sibling
        // wear path: damage_ref copies instead of
        // moving when only a bundle inner shares the id.
        let mut inv = Inventory::new(0);
        let sword = worn_sword(&mut inv);
        let shared = sword.stack_id;
        inv.inventory[0] = Some(sword.clone());
        inv.inventory[1] = Some(bundle_with(sword));
        assert!(!inv.damage_ref(SlotRef::Inventory(0), 5));
        let worn = inv.inventory[0].as_ref().unwrap();
        assert_ne!(worn.stack_id, shared);
        assert_eq!(inv.damage_of(worn), 15);
        assert_sharp5(&inv, worn);
        let inner = inv.inventory[1].as_ref().unwrap()
            .bundle_items()[0].clone();
        assert_eq!(inner.stack_id, shared);
        assert_eq!(inv.damage_of(&inner), 10);
        assert_sharp5(&inv, &inner);
    }
}

// ---------------------------------------------------------------------------
// BH inventory lane (2026-12-16, next audit): legacy-
// container duplicate observation. The wave5 alias check
// only observed the other ADDRESSED old stacks, so a
// side-data stack_id duplicated by a carrier the packet
// never mentions (unaddressed player cell, unaddressed
// container-view slot, bundle inner on either side,
// staged created item) was invisible: taking the
// container copy minted a second live carrier of one
// enchantment/damage identity, and sync de-aliases
// player outer cells only, never the container view.
// Observation now covers the whole player state plus
// every view cell and its bundle inners; ghost carriers,
// the id-0 template sentinel and plain duplicate ids
// stay legal (existing boundary). Local velors file,
// not a Velors copy.
// ---------------------------------------------------------------------------
#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_legacy_container_duplicate_observation {
    use super::*;

    fn action(
        window: i64,
        slot: u64,
        old: Option<ItemStack>,
        new: Option<ItemStack>,
    ) -> InventoryAction {
        InventoryAction {
            source: 0,
            window: Some(window),
            flags: None,
            slot,
            old_item: old,
            new_item: new,
        }
    }

    fn claim(name: &str, count: i32) -> Option<ItemStack> {
        Some(ItemStack::new(name.to_string(), count, 0))
    }

    fn chest<'a>(
        view: &'a mut Vec<Option<ItemStack>>,
    ) -> LegacyContainer<'a> {
        LegacyContainer {
            window_id: 7,
            slots: view.as_mut_slice(),
            take_only: &[],
            accepts: None,
        }
    }

    fn enchanted_sword(inv: &mut Inventory) -> ItemStack {
        let sword =
            ItemStack::new("minecraft:diamond_sword", 1, 0);
        inv.enchantments.insert(
            sword.stack_id,
            vec![("sharpness".to_string(), 5)]);
        sword
    }

    fn bundle_with(inner: ItemStack) -> ItemStack {
        let mut b = ItemStack::new("minecraft:bundle", 1, 0);
        items::BundleContents {
            items: vec![inner], selected: -1,
        }.store_into(&mut b);
        b
    }

    fn sharp5(inv: &Inventory, stack: &ItemStack) -> bool {
        gameplay::enchant_level(
            &inv.enchantments_of(stack), "sharpness") == 5
    }

    fn take_chest_sword(
        inv: &mut Inventory,
        view: &mut Vec<Option<ItemStack>>,
    ) -> LegacyContainerOutcome {
        inv.apply_legacy_actions_with_container(
            &[
                action(7, 0,
                       claim("minecraft:diamond_sword", 1), None),
                action(124, 0, None,
                       claim("minecraft:diamond_sword", 1)),
            ],
            None,
            chest(view),
        )
    }

    #[test]
    fn unaddressed_player_duplicate_blocks_container_take() {
        // The packet never mentions player slot 0, yet its
        // sword shares the chest sword's identity: taking
        // the chest copy would leave two live carriers.
        let mut inv = Inventory::new(0);
        let sword = enchanted_sword(&mut inv);
        inv.inventory[0] = Some(sword.clone());
        let mut view = vec![Some(sword)];
        // Even a pure restatement of the player copy
        // rejects while the duplicate stands unaddressed
        // in the view.
        let out = inv.apply_legacy_actions_with_container(
            &[action(0, 0,
                     claim("minecraft:diamond_sword", 1),
                     claim("minecraft:diamond_sword", 1))],
            None,
            chest(&mut view),
        );
        assert!(!out.valid && out.container_writes.is_empty());
        let out = take_chest_sword(&mut inv, &mut view);
        assert!(!out.valid && out.drops.is_empty()
            && out.container_writes.is_empty());
        assert!(view[0].is_some() && inv.cursor.is_none());
        let kept = inv.inventory[0].as_ref().unwrap();
        assert!(sharp5(&inv, kept));
    }

    #[test]
    fn unaddressed_container_duplicate_blocks_player_move() {
        // Mirror image: the duplicate sits in an
        // unaddressed view slot while the player copy
        // moves player-side into the container.
        let mut inv = Inventory::new(0);
        let sword = enchanted_sword(&mut inv);
        inv.inventory[0] = Some(sword.clone());
        let mut view = vec![None, Some(sword)];
        let out = inv.apply_legacy_actions_with_container(
            &[
                action(0, 0,
                       claim("minecraft:diamond_sword", 1), None),
                action(7, 0, None,
                       claim("minecraft:diamond_sword", 1)),
            ],
            None,
            chest(&mut view),
        );
        assert!(!out.valid && out.container_writes.is_empty());
        assert!(inv.inventory[0].is_some());
        assert!(view[0].is_none() && view[1].is_some());
    }

    #[test]
    fn bundle_inner_and_created_duplicates_block() {
        // Duplicate survives as a bundle INNER in the
        // player inventory (sync normalizes outer cells
        // only): the chest take still rejects.
        let mut inv = Inventory::new(0);
        let sword = enchanted_sword(&mut inv);
        inv.inventory[1] = Some(bundle_with(sword.clone()));
        let mut view = vec![Some(sword.clone())];
        let out = take_chest_sword(&mut inv, &mut view);
        assert!(!out.valid && view[0].is_some()
            && inv.cursor.is_none());
        // Duplicate as a bundle inner in the VIEW blocks
        // moving the player copy.
        let mut inv = Inventory::new(0);
        let sword = enchanted_sword(&mut inv);
        inv.inventory[0] = Some(sword.clone());
        let mut view = vec![Some(bundle_with(sword.clone()))];
        let out = inv.apply_legacy_actions_with_container(
            &[
                action(0, 0,
                       claim("minecraft:diamond_sword", 1), None),
                action(0, 5, None,
                       claim("minecraft:diamond_sword", 1)),
            ],
            None,
            chest(&mut view),
        );
        assert!(!out.valid && inv.inventory[0].is_some()
            && inv.inventory[5].is_none());
        // Duplicate staged as the created item blocks too.
        let mut inv = Inventory::new(0);
        let sword = enchanted_sword(&mut inv);
        inv.created_item = Some(sword.clone());
        let mut view = vec![Some(sword)];
        let out = take_chest_sword(&mut inv, &mut view);
        assert!(!out.valid && view[0].is_some()
            && inv.cursor.is_none());
    }

    #[test]
    fn unique_enchanted_container_take_still_works() {
        // Control: no duplicate anywhere, the take lands
        // whole with its side-data exactly once.
        let mut inv = Inventory::new(0);
        let sword = enchanted_sword(&mut inv);
        let mut view = vec![Some(sword)];
        let out = take_chest_sword(&mut inv, &mut view);
        assert!(out.valid && out.container_writes == vec![0]);
        assert!(view[0].is_none());
        let cursor = inv.cursor.as_ref().unwrap();
        assert!(sharp5(&inv, cursor));
    }

    #[test]
    fn ghost_id0_and_plain_duplicates_do_not_block() {
        // Ghost (count<=0) carrier holds nothing: the
        // tables are the chest sword's own.
        let mut inv = Inventory::new(0);
        let sword = enchanted_sword(&mut inv);
        let mut ghost = sword.clone();
        ghost.count = 0;
        inv.inventory[1] = Some(ghost);
        let mut view = vec![Some(sword)];
        let out = take_chest_sword(&mut inv, &mut view);
        assert!(out.valid && view[0].is_none());
        assert!(sharp5(&inv, inv.cursor.as_ref().unwrap()));
        // Id-0 filled-bundle templates share the sentinel
        // by design; the credited copy is re-idded.
        let template = || {
            let mut b =
                ItemStack::new("minecraft:bundle", 1, 0);
            b.bundle = Some(Box::new(packets::BundleData {
                items: vec![
                    ItemStack::new("minecraft:stone", 3, 0)],
                selected: 0,
            }));
            b.stack_id = 0;
            b
        };
        let mut inv = Inventory::new(0);
        inv.inventory[1] = Some(template());
        let mut view = vec![Some(template())];
        let out = inv.apply_legacy_actions_with_container(
            &[
                action(7, 0, claim("minecraft:bundle", 1), None),
                action(124, 0, None, claim("minecraft:bundle", 1)),
            ],
            None,
            chest(&mut view),
        );
        assert!(out.valid && view[0].is_none());
        let cursor = inv.cursor.as_ref().unwrap();
        assert_ne!(cursor.stack_id, 0);
        assert_eq!(cursor.bundle_items()[0].count, 3);
        // Plain duplicate ids carry no identity (existing
        // boundary): no tables ride on either copy.
        let mut inv = Inventory::new(0);
        let sword =
            ItemStack::new("minecraft:diamond_sword", 1, 0);
        inv.inventory[0] = Some(sword.clone());
        let mut view = vec![Some(sword)];
        let out = take_chest_sword(&mut inv, &mut view);
        assert!(out.valid && view[0].is_none()
            && inv.cursor.is_some());
    }
}

// ---------------------------------------------------------------------------
// BH inventory lane (2026-12-16, next audit): shield wear
// addressing. `damage_shield_at` applied the shield rate
// to ANY addressed cell and reported the attempted loss
// even when nothing wore: a selected sword, a shield in
// a non-selected/armor/cursor cell, an empty/ghost hand
// and creative mode all took or reported shield loss.
// Wear now requires a live shield in a hand (selected
// hotbar or offhand -- either hand, so a recorded
// offhand block still wears when both hands hold
// shields) outside creative, and the reported loss is
// the measured durability change (Unbreaking rolls and
// the break cap included). Local velors file, not a
// Velors copy.
// ---------------------------------------------------------------------------
#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_shield_wear_addressing {
    use super::*;

    fn shield(inv: &mut Inventory, damage: i64) -> ItemStack {
        let s = ItemStack::new("minecraft:shield", 1, 0);
        if damage > 0 {
            inv.damage.insert(s.stack_id, damage);
        }
        s
    }

    #[test]
    fn wrong_cells_never_wear_or_report() {
        // Selected sword: not a shield, no wear at shield
        // rate, no reported loss.
        let mut inv = Inventory::new(0);
        let sword =
            ItemStack::new("minecraft:diamond_sword", 1, 0);
        inv.damage.insert(sword.stack_id, 10);
        inv.inventory[0] = Some(sword);
        assert_eq!(
            inv.damage_shield_at(SlotRef::Inventory(0), 10.5),
            (0, false));
        let kept = inv.inventory[0].as_ref().unwrap();
        assert_eq!(inv.damage_of(kept), 10);
        // Shield outside a hand: non-selected hotbar,
        // armor cell and cursor never wear.
        for slot in [SlotRef::Inventory(3), SlotRef::Armor(0),
                     SlotRef::Cursor, SlotRef::Crafting(0),
                     SlotRef::Created] {
            let mut inv = Inventory::new(0);
            let s = shield(&mut inv, 10);
            match slot {
                SlotRef::Inventory(i) => inv.inventory[i] = Some(s),
                SlotRef::Armor(i) => inv.armor[i] = Some(s),
                SlotRef::Crafting(i) => inv.crafting[i] = Some(s),
                SlotRef::Cursor => inv.cursor = Some(s),
                SlotRef::Created => inv.created_item = Some(s),
                SlotRef::Offhand => unreachable!(),
            }
            assert_eq!(inv.damage_shield_at(slot, 10.5),
                (0, false), "{slot:?}");
            let kept = inv.get_ref(slot).unwrap();
            assert_eq!(inv.damage_of(kept), 10, "{slot:?}");
        }
        // Empty and ghost hands report nothing.
        let mut inv = Inventory::new(0);
        assert_eq!(
            inv.damage_shield_at(SlotRef::Offhand, 10.5),
            (0, false));
        let mut ghost = shield(&mut inv, 10);
        ghost.count = 0;
        inv.offhand[0] = Some(ghost);
        assert_eq!(
            inv.damage_shield_at(SlotRef::Offhand, 10.5),
            (0, false));
        assert!(inv.offhand[0].is_some());
    }

    #[test]
    fn either_hand_wears_only_that_shield() {
        // Both hands hold shields: a recorded offhand
        // block wears the offhand one even though
        // `shield_slot` picks the main hand first.
        let mut inv = Inventory::new(0);
        inv.inventory[0] = Some(shield(&mut inv, 0));
        inv.offhand[0] = Some(shield(&mut inv, 0));
        assert_eq!(inv.shield_slot(),
            Some(SlotRef::Inventory(0)));
        assert_eq!(
            inv.damage_shield_at(SlotRef::Offhand, 10.5),
            (11, false));
        let main = inv.inventory[0].as_ref().unwrap();
        assert_eq!(inv.damage_of(main), 0);
        let off = inv.offhand[0].as_ref().unwrap();
        assert_eq!(inv.damage_of(off), 11);
        assert_eq!(
            inv.damage_shield_at(SlotRef::Inventory(0), 3.0),
            (4, false));
        let main = inv.inventory[0].as_ref().unwrap();
        assert_eq!(inv.damage_of(main), 4);
        // Bare `shield` name resolves like the namespaced
        // form, as in `shield_slot`.
        let mut inv = Inventory::new(0);
        inv.offhand[0] =
            Some(ItemStack::new("shield", 1, 0));
        assert_eq!(
            inv.damage_shield_at(SlotRef::Offhand, 3.0),
            (4, false));
    }

    #[test]
    fn creative_threshold_and_nan_wear_nothing() {
        let mut inv = Inventory::new(1);
        inv.offhand[0] = Some(shield(&mut inv, 10));
        assert_eq!(
            inv.damage_shield_at(SlotRef::Offhand, 10.5),
            (0, false));
        let kept = inv.offhand[0].as_ref().unwrap();
        assert_eq!(inv.damage_of(kept), 10);
        let mut inv = Inventory::new(0);
        inv.offhand[0] = Some(shield(&mut inv, 10));
        for amount in [2.9, 0.0, -5.0, f64::NAN] {
            assert_eq!(
                inv.damage_shield_at(SlotRef::Offhand, amount),
                (0, false), "{amount}");
        }
        let kept = inv.offhand[0].as_ref().unwrap();
        assert_eq!(inv.damage_of(kept), 10);
    }

    #[test]
    fn reported_loss_is_measured_not_attempted() {
        // Break near the limit: attempted loss is 11,
        // the shield only had 6 points left to lose.
        let limit = max_durability("minecraft:shield");
        let mut inv = Inventory::new(0);
        let s = shield(&mut inv, limit - 6);
        let sid = s.stack_id;
        inv.enchantments.insert(sid,
            vec![("unbreaking".to_string(), 0)]);
        inv.offhand[0] = Some(s);
        assert_eq!(
            inv.damage_shield_at(SlotRef::Offhand, 10.5),
            (6, true));
        assert!(inv.offhand[0].is_none());
        assert!(!inv.damage.contains_key(&sid));
        // Unbreaking III: reported loss equals the real
        // damage delta, never above the attempted rate.
        let mut inv = Inventory::new(0);
        let s = shield(&mut inv, 10);
        inv.enchantments.insert(s.stack_id,
            vec![("unbreaking".to_string(), 3)]);
        inv.offhand[0] = Some(s);
        let (lost, broke) =
            inv.damage_shield_at(SlotRef::Offhand, 10.5);
        assert!(!broke);
        assert!((0..=11).contains(&lost));
        let kept = inv.offhand[0].as_ref().unwrap();
        assert_eq!(inv.damage_of(kept), 10 + lost);
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_creative_slot_addressing {
    use super::*;
    fn info(c: u8, slot: u8) -> SlotInfo {
        SlotInfo { container_id: c, slot, stack_id: 0, dynamic_id: None }
    }

    #[test]
    fn single_slot_containers_do_not_alias() {
        assert_eq!(resolve_slot(CONTAINER_OFFHAND, 0), Some(SlotRef::Offhand));
        assert_eq!(resolve_slot(CONTAINER_OFFHAND, 1), None);
        assert_eq!(resolve_slot(CONTAINER_CURSOR, 0), Some(SlotRef::Cursor));
        assert_eq!(resolve_slot(CONTAINER_CURSOR, 1), None);
        assert_eq!(
            resolve_slot(CONTAINER_CREATED_OUTPUT, CREATED_OUTPUT_SLOT),
            Some(SlotRef::Created));
        assert_eq!(resolve_slot(CONTAINER_CREATED_OUTPUT, 0), None);
        assert_eq!(resolve_slot(CONTAINER_CREATED_OUTPUT, 49), None);
        // Recipe-grid slot is a grid position: tolerance kept.
        assert_eq!(resolve_slot(15, 37), Some(SlotRef::Created));

        // A wrong created_output slot neither trashes the
        // dragged stack nor discards the staged pick, and a
        // wrong-slot Destroy cannot discard it either; the
        // real slot 50 still does.
        let mut inv = Inventory::new(1);
        let entry = creative_entry_id("minecraft:diamond").unwrap();
        inv.apply_stack_actions(&[StackAction::CreativeCreate {
            entry_id: entry, repetitions: 1 }]);
        assert!(inv.created_item.is_some());
        inv.inventory[0] = Some(ItemStack::new("minecraft:dirt", 12, 0));
        inv.apply_stack_actions(&[StackAction::Move {
            raw_type: 0, count: 12,
            src: info(CONTAINER_HOTBAR, 0),
            dst: info(CONTAINER_CREATED_OUTPUT, 0) }]);
        assert_eq!(inv.count_item("minecraft:dirt"), 12);
        assert!(inv.created_item.is_some());
        inv.apply_stack_actions(&[StackAction::Destroy {
            raw_type: 4, count: 64,
            src: info(CONTAINER_CREATED_OUTPUT, 0) }]);
        assert!(inv.created_item.is_some());
        inv.apply_stack_actions(&[StackAction::Destroy {
            raw_type: 4, count: 64,
            src: info(CONTAINER_CREATED_OUTPUT, CREATED_OUTPUT_SLOT) }]);
        assert!(inv.created_item.is_none());
        // Wrong cursor slot cannot be written through set_slot.
        assert!(!inv.set_slot(CONTAINER_CURSOR, 1,
            Some(ItemStack::new("minecraft:stone", 1, 0))));
        assert!(inv.cursor.is_none());
    }

    #[test]
    fn huge_creative_entry_stages_nothing_variant_exact() {
        let mut inv = Inventory::new(1);
        for entry_id in [(1u64 << 32) + 1, u64::MAX, 1714] {
            inv.apply_stack_actions(&[StackAction::CreativeCreate {
                entry_id, repetitions: 1 }]);
            assert!(inv.created_item.is_none(), "entry {entry_id}");
        }
        // Exact variant form through the checked catalog path:
        // a meta-5 potion stages as meta 5, not the first
        // same-name entry.
        let pos = creative_catalog().iter()
            .position(|e| e.name == "minecraft:potion" && e.meta == 5)
            .unwrap();
        inv.apply_stack_actions(&[StackAction::CreativeCreate {
            entry_id: pos as u64 + 1, repetitions: 1 }]);
        let staged = inv.created_item.as_ref().unwrap();
        assert_eq!(staged.name, "minecraft:potion");
        assert_eq!(staged.meta, 5);
    }

    #[test]
    fn clear_limit_is_a_hard_stop() {
        let mut inv = Inventory::new(0);
        inv.inventory[0] = Some(ItemStack::new("minecraft:stone", 64, 0));
        inv.armor[0] = Some(ItemStack::new("minecraft:stone", 0, 0));
        inv.offhand[0] = Some(ItemStack::new("minecraft:stone", 0, 0));
        // Zero limit: nothing swept, ghosts included.
        assert_eq!(inv.clear_items(None, 0), 0);
        assert!(inv.inventory[0].is_some());
        assert!(inv.armor[0].is_some());
        // Limit met in the inventory vec: armor/offhand
        // ghosts past it are not swept either.
        assert_eq!(inv.clear_items(Some("minecraft:stone"), 64), 64);
        assert!(inv.inventory[0].is_none());
        assert!(inv.armor[0].is_some());
        assert!(inv.offhand[0].is_some());
    }
}

// ---------------------------------------------------------------------------
// XP curve extremes: the local saturating-i64 copy of
// xp_total_for_level overflowed its 9*l*l intermediate
// before the total left i64 range, plateauing near
// i64::MAX/2 and then falling to 2220 at i64::MAX;
// xp_deduct_levels at such a total read a ~0 level span
// and overflowed. Delegation to packets (exact i128,
// saturate at i64::MAX) is the single owner.
// ---------------------------------------------------------------------------
#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_xp_curve_extremes {
    use super::*;

    #[test]
    fn xp_total_exact_monotone_and_capped() {
        // Region boundaries + a large exact total whose
        // 9*l*l intermediate overflows i64 while the
        // total itself still fits.
        assert_eq!(xp_total_for_level(-1), 0);
        assert_eq!(xp_total_for_level(16), 352);
        assert_eq!(xp_total_for_level(17), 394);
        assert_eq!(xp_total_for_level(31), 1507);
        assert_eq!(xp_total_for_level(32), 1628);
        assert_eq!(
            xp_total_for_level(123_456_789),
            68_587_084_314_131_352);
        assert_eq!(
            xp_total_for_level(1_430_000_000),
            9_202_049_767_625_002_220);
        // Monotone non-decreasing, capped at i64::MAX
        // (never falling back toward 2220).
        let levels = [0, 16, 17, 31, 32, 1_000_000,
                      1_430_000_000, 2_000_000_000, i64::MAX];
        for pair in levels.windows(2) {
            assert!(xp_total_for_level(pair[0])
                    <= xp_total_for_level(pair[1]),
                    "{pair:?}");
        }
        assert_eq!(xp_total_for_level(i64::MAX), i64::MAX);
        assert_eq!(xp_for_next_level(30), 112);
        assert_eq!(xp_for_next_level(i64::MAX), 0);
    }

    #[test]
    fn xp_deduct_at_huge_total_stays_exact() {
        // Exactly at a huge level boundary: deducting
        // one level lands exactly on the previous
        // boundary, no overflow / span collapse.
        let total = xp_total_for_level(1_430_000_000);
        assert_eq!(xp_level_of(total), 1_430_000_000);
        let after = xp_deduct_levels(total, 1).unwrap();
        assert_eq!(after, xp_total_for_level(1_429_999_999));
        assert_eq!(xp_level_of(after), 1_429_999_999);
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_split_stack_whole_identity {
    use super::*;

    #[test]
    fn whole_split_keeps_identity_partial_fresh() {
        // Whole take keeps stack_id so damage/enchant
        // side-tables keyed by it follow the taken part;
        // the emptied remainder must not alias it.
        let mut sword =
            ItemStack::new("minecraft:diamond_sword", 1, 0);
        let id = sword.stack_id;
        assert_ne!(id, 0);
        let part = split_stack(&mut sword, 1).unwrap();
        assert_eq!(part.stack_id, id);
        assert_eq!(sword.count, 0);
        assert_ne!(sword.stack_id, id);
        assert_ne!(sword.stack_id, 0);
        // Over-amount is still a whole take, same rule.
        let mut stone =
            ItemStack::new("minecraft:stone", 3, 0);
        let sid = stone.stack_id;
        let part = split_stack(&mut stone, 99).unwrap();
        assert_eq!(part.count, 3);
        assert_eq!(part.stack_id, sid);
        assert_eq!(stone.count, 0);
        assert_ne!(stone.stack_id, sid);
        // Id-0 template whole take: fresh real id.
        let mut tpl =
            ItemStack::new("minecraft:dirt", 2, 0);
        tpl.stack_id = 0;
        let part = split_stack(&mut tpl, 2).unwrap();
        assert_ne!(part.stack_id, 0);
        assert_ne!(tpl.stack_id, 0);
        assert_ne!(part.stack_id, tpl.stack_id);
        // Partial split unchanged: remainder keeps id,
        // taken part is a fresh identity.
        let mut eggs =
            ItemStack::new("minecraft:egg", 10, 0);
        let eid = eggs.stack_id;
        let part = split_stack(&mut eggs, 4).unwrap();
        assert_eq!(eggs.stack_id, eid);
        assert_eq!(eggs.count, 6);
        assert_ne!(part.stack_id, eid);
        assert_ne!(part.stack_id, 0);
    }
}

// ---------------------------------------------------------------------------
// MineBlock unbreakable gate: damage_ref refuses to wear an
// unbreakable stack, but the client-reported MineBlock path
// recorded wear on one and broke it outright at reported
// durability 0 -- the one wear path that bypassed the gate.
// ---------------------------------------------------------------------------
#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_mine_block_unbreakable {
    use super::*;

    #[test]
    fn mine_block_never_wears_or_breaks_unbreakable() {
        // Bedrock LE-NBT root compound carrying the legacy
        // `Unbreakable` byte flag beside the item data.
        let mut nbt = vec![10u8, 0, 0, 1, 11, 0];
        nbt.extend_from_slice(b"Unbreakable");
        nbt.extend_from_slice(&[1, 0]);
        assert!(velors_items::properties::
            unbreakable_from_stack_nbt(Some(&nbt)));

        let mut inv = Inventory::new(0);
        let mut pick =
            ItemStack::new("minecraft:diamond_pickaxe", 1, 0);
        pick.nbt = Some(nbt);
        let sid = pick.stack_id;
        inv.inventory[0] = Some(pick);
        // Partial wear report, then a break report: neither
        // records damage, breaks, or re-ids the stack.
        for durability in [100, 0] {
            inv.apply_stack_actions(&[StackAction::MineBlock {
                hotbar_slot: 0, durability, stack_id: sid,
            }]);
            let held = inv.inventory[0].as_ref()
                .expect("unbreakable pickaxe survives MineBlock");
            assert_eq!(held.stack_id, sid);
            assert_eq!(inv.damage_of(held), 0);
        }
        // Control: the same report breaks a plain pickaxe,
        // so the gate above is the unbreakable flag, not a
        // dead MineBlock path.
        let mut inv = Inventory::new(0);
        let pick =
            ItemStack::new("minecraft:diamond_pickaxe", 1, 0);
        let sid = pick.stack_id;
        inv.inventory[0] = Some(pick);
        inv.apply_stack_actions(&[StackAction::MineBlock {
            hotbar_slot: 0, durability: 0, stack_id: sid,
        }]);
        assert!(inv.inventory[0].is_none());
    }
}

// ---------------------------------------------------------------------------
// Drop-from-ghost: the Drop arm matched any occupant when the
// request count was positive, so a grandfathered count<=0
// ghost fell through to `bedrock_drop_count` (None) and was
// skipped with the ghost cell -- and its side-tables -- left
// in place to render at the next sync. Move/Swap treat a
// ghost as empty and Destroy clears it via
// `remove_from_slot`; Drop now clears it the same way.
// ---------------------------------------------------------------------------
#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_drop_from_ghost {
    use super::*;

    fn info(slot: u8) -> SlotInfo {
        SlotInfo {
            container_id: CONTAINER_HOTBAR,
            slot,
            stack_id: 0,
            dynamic_id: None,
        }
    }

    #[test]
    fn drop_clears_ghost_cell_and_side_tables() {
        // Positive-count drop from a count-0 ghost.
        let mut inv = Inventory::new(0);
        let ghost = ItemStack::new("minecraft:dirt", 0, 0);
        let ghost_sid = ghost.stack_id;
        inv.damage.insert(ghost_sid, 9);
        inv.inventory[0] = Some(ghost);
        let (_, _, drops) = inv.apply_stack_actions(
            &[StackAction::Drop {
                count: 5,
                src: info(0),
                randomly: false,
            }]);
        assert!(drops.is_empty());
        assert!(inv.inventory[0].is_none());
        assert!(!inv.damage.contains_key(&ghost_sid));
        // Count-0 drop from a negative ghost clears it too
        // (Destroy already did; Drop skipped past it).
        let mut inv = Inventory::new(0);
        inv.inventory[0] =
            Some(ItemStack::new("minecraft:dirt", -3, 0));
        let (_, _, drops) = inv.apply_stack_actions(
            &[StackAction::Drop {
                count: 0,
                src: info(0),
                randomly: false,
            }]);
        assert!(drops.is_empty());
        assert!(inv.inventory[0].is_none());
        // A live alias carrying the ghost's id keeps its
        // side-tables, and a live drop still drops.
        let mut inv = Inventory::new(0);
        let live = ItemStack::new("minecraft:stone", 10, 0);
        let mut ghost = live.clone();
        ghost.count = 0;
        inv.enchantments.insert(live.stack_id,
            vec![("sharpness".to_string(), 5)]);
        inv.inventory[0] = Some(ghost);
        inv.inventory[1] = Some(live);
        let (_, _, drops) = inv.apply_stack_actions(
            &[StackAction::Drop {
                count: 5,
                src: info(0),
                randomly: false,
            }]);
        assert!(drops.is_empty());
        assert!(inv.inventory[0].is_none());
        let kept = inv.inventory[1].as_ref().unwrap();
        assert_eq!(kept.count, 10);
        assert_eq!(gameplay::enchant_level(
            &inv.enchantments_of(kept), "sharpness"), 5);
        let (_, _, drops) = inv.apply_stack_actions(
            &[StackAction::Drop {
                count: 3,
                src: info(1),
                randomly: false,
            }]);
        assert_eq!(drops.len(), 1);
        assert_eq!(drops[0].0.count, 3);
        assert_eq!(inv.inventory[1].as_ref().unwrap().count, 7);
    }
}

// ---------------------------------------------------------------------------
// Geyser hook registry-first: the hook used to run for
// every stack in sync_packets (lock + Arc clone + hook
// allocation per slot), so a hook answering None/a rename
// for a registry-known name emptied/renamed it here,
// against the "registry-known sends as itself" contract
// packets `wire_stack` already honoured. Now known stacks
// never reach the hook, an unknown stack remaps through
// it once per sync, and an unresolvable target fail-closes
// to the empty form instead of chaining into the packets
// hook as a second remap.
// ---------------------------------------------------------------------------
#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_geyser_hook_registry_wins {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    #[test]
    fn known_stack_skips_hook_unknown_remaps_or_empties() {
        // Parallel-safe probe: known stacks must not reach
        // the hook at all (counted for stone, which the
        // hook would empty if consulted); other names get
        // identity, which fail-closes unknown ones to the
        // same empty form packets would have sent anyway.
        let stone_calls = std::sync::Arc::new(AtomicUsize::new(0));
        let probe = stone_calls.clone();
        install_wire_remap_hook(Some(std::sync::Arc::new(
            move |name: &str, meta: u32| {
                match name {
                    "minecraft:stone" => {
                        probe.fetch_add(1, Ordering::SeqCst);
                        None
                    }
                    "minecraft:dirt_path" => Some((
                        "minecraft:grass_path".to_string(), 0)),
                    // Unresolvable target: must empty-form,
                    // not forward for a second remap.
                    "minecraft:bh_made_up_item" => Some((
                        "minecraft:bh_also_unknown".to_string(),
                        meta)),
                    _ => Some((name.to_string(), meta)),
                }
            })));
        let mut inv = Inventory::new(0);
        let stone = ItemStack::new("minecraft:stone", 5, 0);
        let stone_id = stone.stack_id;
        inv.inventory[0] = Some(stone);
        let mut dirt =
            ItemStack::new("minecraft:dirt_path", 3, 0);
        dirt.block_runtime_id = 999;
        let dirt_id = dirt.stack_id;
        inv.inventory[1] = Some(dirt);
        inv.inventory[2] = Some(ItemStack::new(
            "minecraft:bh_made_up_item", 2, 0));
        // Ghost unknown stack: empty form, no hook needed.
        inv.inventory[3] = Some(ItemStack::new(
            "minecraft:dirt_path", 0, 0));
        let packets = inv.sync_packets(7);
        let known = wire_remapped(
            Some(&ItemStack::new("minecraft:stone", 1, 0)));
        install_wire_remap_hook(None);

        assert_eq!(stone_calls.load(Ordering::SeqCst), 0,
            "registry-known stack reached the hook");
        assert_eq!(known.unwrap().name, "minecraft:stone");
        // Combined content: stone untouched (not emptied by
        // the hook), dirt_path remapped with id preserved
        // and stale block form cleared, unresolvable
        // target and ghost both empty.
        let mut expected: Vec<Option<ItemStack>> =
            vec![None; 36];
        let mut wire_stone =
            ItemStack::new("minecraft:stone", 5, 0);
        wire_stone.stack_id = stone_id;
        expected[0] = Some(wire_stone);
        let mut wire_dirt =
            ItemStack::new("minecraft:grass_path", 3, 0);
        wire_dirt.stack_id = dirt_id;
        expected[1] = Some(wire_dirt);
        assert_eq!(packets[0], packets::inventory_content_packet(
            0, &expected, packets::CONTAINER_COMBINED));
        // Live cells untouched: remap is wire-only.
        assert_eq!(inv.inventory[1].as_ref().unwrap().name,
            "minecraft:dirt_path");
        assert_eq!(inv.inventory[2].as_ref().unwrap().name,
            "minecraft:bh_made_up_item");
    }
}

// ---------------------------------------------------------------------------
// sync_packets remap flags computed once (speed lane): the
// per-container `needs_wire_remap` scan used to run twice
// per sync (hook decision + packet loop), a registry hash
// lookup per live cell each time. The flags are now
// computed once and zipped into the packet loop; this pins
// the zip routing -- an unknown stack in exactly one
// container must remap in THAT container's packet (a
// misrouted/under-true flag empty-forms it) while the
// other containers stay plain.
// ---------------------------------------------------------------------------
#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_sync_remap_flags {
    use super::*;

    #[test]
    fn unknown_in_one_container_remaps_only_there() {
        install_wire_remap_hook(Some(std::sync::Arc::new(
            |name: &str, meta: u32| {
                if name == "minecraft:dirt_path" {
                    Some(("minecraft:grass_path".to_string(), 0))
                } else {
                    Some((name.to_string(), meta))
                }
            })));
        // (container index in sync order, place unknown,
        //  window id, container id, cell count)
        for which in 0..3 {
            let mut inv = Inventory::new(0);
            let stone =
                ItemStack::new("minecraft:stone", 5, 0);
            let stone_id = stone.stack_id;
            inv.inventory[0] = Some(stone);
            let mut dirt =
                ItemStack::new("minecraft:dirt_path", 3, 0);
            dirt.block_runtime_id = 999;
            let dirt_id = dirt.stack_id;
            match which {
                0 => inv.inventory[1] = Some(dirt),
                1 => inv.armor[0] = Some(dirt),
                _ => inv.offhand[0] = Some(dirt),
            }
            let packets = inv.sync_packets(7);

            let mut wire_dirt =
                ItemStack::new("minecraft:grass_path", 3, 0);
            wire_dirt.stack_id = dirt_id;
            let mut wire_stone =
                ItemStack::new("minecraft:stone", 5, 0);
            wire_stone.stack_id = stone_id;

            let mut exp_inv: Vec<Option<ItemStack>> =
                vec![None; 36];
            exp_inv[0] = Some(wire_stone);
            if which == 0 {
                exp_inv[1] = Some(wire_dirt.clone());
            }
            assert_eq!(packets[0],
                packets::inventory_content_packet(
                    0, &exp_inv,
                    packets::CONTAINER_COMBINED),
                "inventory packet, unknown in {which}");

            let mut exp_armor: Vec<Option<ItemStack>> =
                vec![None; 4];
            if which == 1 {
                exp_armor[0] = Some(wire_dirt.clone());
            }
            assert_eq!(packets[1],
                packets::inventory_content_packet(
                    120, &exp_armor,
                    packets::CONTAINER_ARMOR),
                "armor packet, unknown in {which}");

            let exp_offhand: Vec<Option<ItemStack>> =
                if which == 2 {
                    vec![Some(wire_dirt)]
                } else {
                    vec![None]
                };
            assert_eq!(packets[2],
                packets::inventory_content_packet(
                    119, &exp_offhand,
                    packets::CONTAINER_OFFHAND),
                "offhand packet, unknown in {which}");
        }
        install_wire_remap_hook(None);
    }
}

// ---------------------------------------------------------------------------
// reconcile_stamped_nbt fast path (speed lane): sync used
// to scan every live cell (two hash lookups + an NBT
// clone each) even when damage/enchantments/provenance
// were all empty and the pass could not mutate anything.
// The fast path must key on ALL THREE tables: a stale
// stamp left after its side data was removed has empty
// damage/enchantment tables and only a provenance entry,
// and clearing/demoting it is the pass's whole job. The
// per-stack snapshot skip has the same boundary: plain
// stacks beside a ledger stack are skipped, the ledger
// stack is not.
// ---------------------------------------------------------------------------
#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_reconcile_fast_path {
    use super::*;

    #[test]
    fn empty_tables_leave_external_nbt_untouched() {
        let mut inv = Inventory::new(0);
        let mut book =
            ItemStack::new("minecraft:enchanted_book", 1, 0);
        book.nbt = Some(vec![0x0A, 5, 5]);
        let book_id = book.stack_id;
        inv.inventory[0] = Some(book);
        let mut helm =
            ItemStack::new("minecraft:diamond_helmet", 1, 0);
        helm.nbt = Some(vec![0x0A, 6]);
        inv.armor[0] = Some(helm);
        let mut cursor =
            ItemStack::new("minecraft:stone", 3, 0);
        cursor.nbt = Some(vec![0x0A, 7]);
        inv.cursor = Some(cursor);
        assert!(inv.damage.is_empty());
        assert!(inv.enchantments.is_empty());
        assert!(inv.nbt_provenance.is_empty());
        inv.sync_packets(7);
        inv.sync_packets(7);
        assert_eq!(
            inv.inventory[0].as_ref().unwrap().nbt,
            Some(vec![0x0A, 5, 5]));
        assert_eq!(inv.inventory[0].as_ref().unwrap().stack_id,
                   book_id);
        assert_eq!(inv.armor[0].as_ref().unwrap().nbt,
                   Some(vec![0x0A, 6]));
        assert_eq!(inv.cursor.as_ref().unwrap().nbt,
                   Some(vec![0x0A, 7]));
        assert!(inv.nbt_provenance.is_empty());
    }

    #[test]
    fn provenance_only_stale_stamp_still_clears_and_demotes() {
        // Damage/enchantment tables empty, provenance
        // alone present: the fast path must NOT fire.
        let mut inv = Inventory::new(0);
        // Plain neighbours (snapshot-skipped) around the
        // ledger stack must not disturb its decision.
        let mut plain =
            ItemStack::new("minecraft:enchanted_book", 1, 0);
        plain.nbt = Some(vec![0x0A, 5, 5]);
        inv.inventory[0] = Some(plain);
        let mut sword =
            ItemStack::new("minecraft:diamond_sword", 1, 0);
        sword.nbt = Some(vec![0x0A, 1, 2, 3]);
        let id = sword.stack_id;
        inv.inventory[1] = Some(sword);
        inv.nbt_provenance.insert(
            id,
            NbtProvenance::SideData(vec![0x0A, 1, 2, 3]),
        );
        assert!(inv.damage.is_empty());
        assert!(inv.enchantments.is_empty());
        inv.sync_packets(7);
        // Unchanged stale stamp cleared, record dropped;
        // the plain neighbour's catalog NBT untouched.
        assert_eq!(inv.inventory[1].as_ref().unwrap().nbt, None);
        assert!(!inv.nbt_provenance.contains_key(&id));
        assert_eq!(
            inv.inventory[0].as_ref().unwrap().nbt,
            Some(vec![0x0A, 5, 5]));

        // Changed bytes under a provenance-only record
        // demote to External, never clear.
        inv.inventory[1].as_mut().unwrap().nbt =
            Some(vec![0x0A, 7, 7]);
        inv.nbt_provenance.insert(
            id,
            NbtProvenance::SideData(vec![0x0A, 1, 2, 3]),
        );
        inv.sync_packets(7);
        assert_eq!(
            inv.inventory[1].as_ref().unwrap().nbt,
            Some(vec![0x0A, 7, 7]));
        assert_eq!(
            inv.nbt_provenance.get(&id),
            Some(&NbtProvenance::External(vec![0x0A, 7, 7])));
    }
}

// ---------------------------------------------------------------------------
// record_ids already-known skip (speed lane): record_ids
// rescans every cell before every action in a request and
// used to clone each occupied cell's name even when both
// its raw and wire ids were already recorded (both
// or_insert calls no-ops). The skip must keep the exact
// validation semantics: a later action in the same request
// claiming the ORIGINAL id of a stack re-idded by an
// earlier partial move still passes (known identity), and
// claiming another stack's recorded id against a different
// occupant still rejects.
// ---------------------------------------------------------------------------
#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_record_ids_known_skip {
    use super::*;

    fn info(slot: u8, stack_id: i64) -> SlotInfo {
        SlotInfo {
            container_id: CONTAINER_HOTBAR,
            slot,
            stack_id,
            dynamic_id: None,
        }
    }

    #[test]
    fn multi_action_chain_and_mismatch_unchanged() {
        // Chain: partial move re-ids the source remainder;
        // the second move claims the original id and must
        // still be honoured via the recorded identity.
        let mut inv = Inventory::new(0);
        let stone = ItemStack::new("minecraft:stone", 64, 0);
        let orig_id = stone.stack_id;
        assert_ne!(orig_id, 0);
        inv.inventory[0] = Some(stone);
        // Unrelated occupied neighbours: recorded once,
        // then skipped on every later rescan.
        inv.inventory[5] =
            Some(ItemStack::new("minecraft:dirt", 3, 0));
        inv.armor[0] =
            Some(ItemStack::new("minecraft:diamond_helmet", 1, 0));
        let (_touched, notes, drops) = inv.apply_stack_actions(&[
            StackAction::Move {
                raw_type: 0,
                count: 32,
                src: info(0, orig_id),
                dst: info(1, 0),
            },
            StackAction::Move {
                raw_type: 0,
                count: 32,
                src: info(0, orig_id),
                dst: info(2, 0),
            },
        ]);
        assert!(drops.is_empty(), "{notes:?}");
        assert!(inv.inventory[0].is_none(), "{notes:?}");
        assert_eq!(
            inv.inventory[1].as_ref().unwrap().count, 32);
        assert_eq!(
            inv.inventory[2].as_ref().unwrap().count, 32);
        assert_eq!(
            inv.inventory[5].as_ref().unwrap().count, 3);

        // Mismatch: claiming the stone's recorded id
        // against the dirt occupant rejects, zero mutation
        // (the recorded identity is stone, occupant dirt).
        let mut inv = Inventory::new(0);
        let stone = ItemStack::new("minecraft:stone", 64, 0);
        let stone_id = stone.stack_id;
        inv.inventory[0] = Some(stone);
        inv.inventory[1] =
            Some(ItemStack::new("minecraft:dirt", 5, 0));
        let (_touched, notes, drops) = inv.apply_stack_actions(&[
            // First action records every id; the second
            // rescan takes the already-known skip for all
            // of them and must not lose the identity.
            StackAction::Noop { raw_type: 0 },
            StackAction::Move {
                raw_type: 0,
                count: 5,
                src: info(1, stone_id),
                dst: info(2, 0),
            },
        ]);
        assert!(drops.is_empty());
        assert!(notes.iter().any(|n| n.contains(
            "stack_id mismatch")), "{notes:?}");
        assert_eq!(
            inv.inventory[0].as_ref().unwrap().count, 64);
        assert_eq!(
            inv.inventory[1].as_ref().unwrap().count, 5);
        assert!(inv.inventory[2].is_none());
    }
}

// ---------------------------------------------------------------------------
// `has_enchantments` clone-free probe: the emptiness checks in
// `has_enchant_damage_side_data` (per cell on every add) and
// `suitable_hotbar_slot` (per hotbar cell) used to clone the
// whole `EnchantList` (`Vec<(String, i32)>`) just to read
// `is_empty`. The borrowed probe must keep the exact verdicts:
// no entry and a present-but-empty entry are unenchanted, a
// non-empty entry is enchanted, and the id-0 template sentinel
// reads unenchanted even with a key-0 entry present (the guard
// `enchantments_of` applied before cloning).
// ---------------------------------------------------------------------------
#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_has_enchantments_probe {
    use super::*;

    #[test]
    fn probe_matches_cloned_list_verdicts() {
        let mut inv = Inventory::new(0);
        let sword = ItemStack::new("minecraft:diamond_sword", 1, 0);
        assert_ne!(sword.stack_id, 0);
        // No entry: unenchanted, no side-data.
        assert!(!inv.has_enchantments(&sword));
        assert!(!inv.has_enchant_damage_side_data(&sword));
        // Present-but-empty entry: still unenchanted.
        inv.enchantments.insert(sword.stack_id, Vec::new());
        assert!(!inv.has_enchantments(&sword));
        assert!(!inv.has_enchant_damage_side_data(&sword));
        // Non-empty entry: enchanted side-data, and the
        // cloned accessor still returns the same list.
        inv.enchantments.insert(
            sword.stack_id,
            vec![("sharpness".into(), 5), ("unbreaking".into(), 3)],
        );
        assert!(inv.has_enchantments(&sword));
        assert!(inv.has_enchant_damage_side_data(&sword));
        assert_eq!(inv.enchantments_of(&sword).len(), 2);
        // Id-0 template: key-0 entry never arms it.
        inv.enchantments
            .insert(0, vec![("sharpness".into(), 5)]);
        let template =
            ItemStack::with_id("minecraft:diamond_sword".into(), 1, 0, 0);
        assert!(!inv.has_enchantments(&template));
        assert!(!inv.has_enchant_damage_side_data(&template));
        assert!(inv.enchantments_of(&template).is_empty());
    }

    #[test]
    fn probe_drives_merge_gate_and_hotbar_scan() {
        // Merge gate: plain pieces never merge into an
        // enchanted same-name stack (they would inherit
        // the enchantments); they land in the next cell.
        let mut inv = Inventory::new(0);
        let held = ItemStack::new("minecraft:diamond", 10, 0);
        let held_id = held.stack_id;
        inv.inventory[0] = Some(held);
        inv.enchantments
            .insert(held_id, vec![("sharpness".into(), 1)]);
        let offered = ItemStack::new("minecraft:diamond", 5, 0);
        assert_eq!(inv.add_to_inventory(&offered), 0);
        assert_eq!(inv.inventory[0].as_ref().unwrap().count, 10);
        assert_eq!(inv.inventory[1].as_ref().unwrap().count, 5);
        // Empty-list entry is not side-data: merging into
        // that stack proceeds as before.
        let mut inv = Inventory::new(0);
        let held = ItemStack::new("minecraft:diamond", 10, 0);
        let held_id = held.stack_id;
        inv.inventory[0] = Some(held);
        inv.enchantments.insert(held_id, Vec::new());
        let offered = ItemStack::new("minecraft:diamond", 5, 0);
        assert_eq!(inv.add_to_inventory(&offered), 0);
        assert_eq!(inv.inventory[0].as_ref().unwrap().count, 15);
        // Hotbar scan: an enchanted selected cell is
        // skipped for the next unenchanted one; clearing
        // the entry to an empty list makes it suitable.
        let mut inv = Inventory::new(0);
        for i in 0..9 {
            inv.inventory[i] =
                Some(ItemStack::new("minecraft:stone", 1, 0));
        }
        let sid = inv.inventory[3].as_ref().unwrap().stack_id;
        inv.enchantments
            .insert(sid, vec![("sharpness".into(), 1)]);
        inv.selected_slot = 3;
        assert_eq!(inv.suitable_hotbar_slot(), 4);
        inv.enchantments.insert(sid, Vec::new());
        assert_eq!(inv.suitable_hotbar_slot(), 3);
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_armor_readers_fast_path {
    use super::*;

    fn wear(inv: &mut Inventory, slot: usize, name: &str,
            count: i32) -> i64 {
        let stack = ItemStack::new(name, count, 0);
        let sid = stack.stack_id;
        inv.armor[slot] = Some(stack);
        sid
    }

    #[test]
    fn points_single_walk_matches_worn_verdicts() {
        // Full diamond set, empty enchantment table:
        // points/toughness in full, EPF fast path 0.
        let mut inv = Inventory::new(0);
        wear(&mut inv, 0, "minecraft:diamond_helmet", 1);
        wear(&mut inv, 1, "minecraft:diamond_chestplate", 1);
        wear(&mut inv, 2, "minecraft:diamond_leggings", 1);
        wear(&mut inv, 3, "minecraft:diamond_boots", 1);
        assert!(inv.enchantments.is_empty());
        assert_eq!(inv.armor_points(), 20);
        assert_eq!(inv.armor_toughness_total(), 8.0);
        assert_eq!(inv.protection_epf_total("generic"), 0);
        // Worn but point-less head/chest (pumpkin/elytra),
        // a ghost boots cell, and an extended-vec extra
        // cell: only the real leggings score.
        let mut inv = Inventory::new(0);
        wear(&mut inv, 0, "minecraft:carved_pumpkin", 1);
        wear(&mut inv, 1, "minecraft:elytra", 1);
        wear(&mut inv, 2, "minecraft:diamond_leggings", 1);
        wear(&mut inv, 3, "minecraft:diamond_boots", 0);
        inv.armor.push(Some(ItemStack::new(
            "minecraft:diamond_chestplate", 1, 0)));
        assert_eq!(inv.armor_points(), 6);
        assert_eq!(inv.armor_toughness_total(), 2.0);
        // Turtle helmet still scores its 2; a wrong-slot
        // helmet in the boots cell scores nothing.
        let mut inv = Inventory::new(0);
        wear(&mut inv, 0, "minecraft:turtle_helmet", 1);
        wear(&mut inv, 3, "minecraft:diamond_helmet", 1);
        assert_eq!(inv.armor_points(), 2);
        assert_eq!(inv.armor_toughness_total(), 0.0);
        // Truncated armor vec: present cells still read.
        let mut inv = Inventory::new(0);
        wear(&mut inv, 0, "minecraft:diamond_helmet", 1);
        wear(&mut inv, 1, "minecraft:diamond_chestplate", 1);
        inv.armor.truncate(2);
        assert_eq!(inv.armor_points(), 3 + 8);
        assert_eq!(inv.armor_toughness_total(), 4.0);
        assert_eq!(inv.protection_epf_total("generic"), 0);
    }

    #[test]
    fn epf_fast_path_only_for_empty_table() {
        // Non-empty table, but the Protection sits on an
        // extra-vec cell and on an unrelated id: the worn
        // unenchanted helmet contributes 0, exactly as
        // the cloned-list path read it.
        let mut inv = Inventory::new(0);
        wear(&mut inv, 0, "minecraft:diamond_helmet", 1);
        let shield = ItemStack::new("minecraft:shield", 1, 0);
        inv.enchantments.insert(shield.stack_id,
            vec![("protection".into(), 4)]);
        inv.armor.push(Some(shield));
        inv.enchantments.insert(i64::MAX,
            vec![("protection".into(), 4)]);
        assert_eq!(inv.protection_epf_total("generic"), 0);
        // Protection on the worn piece itself still
        // counts through the full path.
        let sid = inv.armor[0].as_ref().unwrap().stack_id;
        inv.enchantments.insert(sid,
            vec![("protection".into(), 4)]);
        assert_eq!(inv.protection_epf_total("generic"), 4);
        assert_eq!(inv.armor_points(), 3);
    }
}

// ---------------------------------------------------------------------------
// Unbreaking roll cap: rolls were capped at `limit`, but a
// failed roll consumes nothing, so a hit far past the limit
// could only break an Unbreaking item if every capped roll
// succeeded. Rolls now run per incoming point and stop once
// consumed points reach the remaining durability.
// ---------------------------------------------------------------------------
#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_unbreaking_huge_hit_breaks {
    use super::*;

    #[test]
    fn huge_hit_breaks_unbreaking_item() {
        // Golden sword: limit 32, Unbreaking III tool
        // chance 0.25. Old cap rolled only 32 times
        // (mean consumed 8; breaking needed all 32 to
        // succeed, p = 0.25^32), so a 100_000-point hit
        // left it alive. Per-point rolls reach the
        // 32 consumed points after ~128 rolls on
        // average; not breaking in 100_000 rolls is
        // astronomically unlikely.
        let mut inv = Inventory::new(0);
        let sword =
            ItemStack::new("minecraft:golden_sword", 1, 0);
        let sid = sword.stack_id;
        inv.enchantments.insert(
            sid, vec![("unbreaking".into(), 3)]);
        inv.inventory[0] = Some(sword);
        assert!(inv.damage_ref(SlotRef::Inventory(0), 100_000));
        assert!(inv.inventory[0].is_none());
        assert!(!inv.enchantments.contains_key(&sid));
        assert!(!inv.damage.contains_key(&sid));
    }
}

// ---------------------------------------------------------------------------
// Swap without the whole-Inventory snapshot clone: both writes
// are pre-validated (range + slot type, both directions), which
// is exactly `set_ref`'s failure set, so the rollback clone was
// unreachable dead weight on every Swap. These pin the swap
// outcomes the clone removal must not change: side-data follows
// each stack, same-id aliases both keep theirs, a ghost cell
// swaps as empty and is purged, an unbacked (empty-vec) offhand
// still receives, and a slot-type mismatch rejects untouched.
// ---------------------------------------------------------------------------
#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_swap_no_snapshot_clone {
    use super::*;

    fn info(container_id: u8, slot: u8) -> SlotInfo {
        SlotInfo {
            container_id,
            slot,
            stack_id: 0,
            dynamic_id: None,
        }
    }

    #[test]
    fn swap_moves_stacks_and_side_data() {
        let mut inv = Inventory::new(0);
        let sword =
            ItemStack::new("minecraft:diamond_sword", 1, 0);
        inv.enchantments.insert(
            sword.stack_id, vec![("sharpness".into(), 5)]);
        inv.damage.insert(sword.stack_id, 40);
        inv.inventory[0] = Some(sword);
        inv.inventory[1] =
            Some(ItemStack::new("minecraft:stone", 64, 0));
        let (_t, notes, drops) = inv.apply_stack_actions(&[
            StackAction::Swap {
                src: info(CONTAINER_HOTBAR, 0),
                dst: info(CONTAINER_HOTBAR, 1),
            },
        ]);
        assert!(drops.is_empty(), "{notes:?}");
        assert_eq!(
            inv.inventory[0].as_ref().unwrap().name,
            "minecraft:stone");
        let moved = inv.inventory[1].as_ref().unwrap();
        assert_eq!(moved.name, "minecraft:diamond_sword");
        assert_eq!(inv.enchantments_of(moved).len(), 1);
        assert_eq!(inv.damage_of(moved), 40);
    }

    #[test]
    fn swap_same_id_alias_keeps_both_side_tables() {
        let mut inv = Inventory::new(0);
        let a = ItemStack::new("minecraft:diamond_sword", 1, 0);
        let shared = a.stack_id;
        let mut b =
            ItemStack::new("minecraft:diamond_sword", 1, 0);
        b.stack_id = shared;
        inv.enchantments.insert(
            shared, vec![("unbreaking".into(), 3)]);
        inv.inventory[0] = Some(a);
        inv.inventory[1] = Some(b);
        let (_t, notes, _d) = inv.apply_stack_actions(&[
            StackAction::Swap {
                src: info(CONTAINER_HOTBAR, 0),
                dst: info(CONTAINER_HOTBAR, 1),
            },
        ]);
        for i in [0, 1] {
            let s = inv.inventory[i].as_ref().unwrap();
            assert_eq!(
                inv.enchantments_of(s).len(), 1,
                "cell {i} lost side-data: {notes:?}");
        }
        assert_ne!(
            inv.inventory[0].as_ref().unwrap().stack_id,
            inv.inventory[1].as_ref().unwrap().stack_id);
    }

    #[test]
    fn swap_ghost_and_empty_offhand_and_reject() {
        // Ghost destination swaps as empty; its
        // side-tables are purged, the live stack lands.
        let mut inv = Inventory::new(0);
        inv.inventory[0] =
            Some(ItemStack::new("minecraft:stone", 10, 0));
        let ghost = ItemStack::new("minecraft:dirt", 0, 0);
        let ghost_id = ghost.stack_id;
        inv.enchantments.insert(
            ghost_id, vec![("sharpness".into(), 1)]);
        inv.inventory[1] = Some(ghost);
        inv.apply_stack_actions(&[StackAction::Swap {
            src: info(CONTAINER_HOTBAR, 0),
            dst: info(CONTAINER_HOTBAR, 1),
        }]);
        assert!(inv.inventory[0].is_none());
        assert_eq!(
            inv.inventory[1].as_ref().unwrap().name,
            "minecraft:stone");
        assert!(!inv.enchantments.contains_key(&ghost_id));

        // Empty offhand vec (unbacked but range-true):
        // the shield still lands there.
        let mut inv = Inventory::new(0);
        inv.offhand.clear();
        inv.inventory[0] =
            Some(ItemStack::new("minecraft:shield", 1, 0));
        inv.apply_stack_actions(&[StackAction::Swap {
            src: info(CONTAINER_HOTBAR, 0),
            dst: info(CONTAINER_OFFHAND, 0),
        }]);
        assert!(inv.inventory[0].is_none());
        assert_eq!(
            inv.offhand[0].as_ref().unwrap().name,
            "minecraft:shield");

        // Slot-type mismatch (helmet into boots cell)
        // rejects with zero mutation.
        let mut inv = Inventory::new(0);
        let helm =
            ItemStack::new("minecraft:diamond_helmet", 1, 0);
        let helm_id = helm.stack_id;
        inv.inventory[0] = Some(helm);
        inv.armor[3] =
            Some(ItemStack::new("minecraft:diamond_boots", 1, 0));
        let (_t, notes, _d) = inv.apply_stack_actions(&[
            StackAction::Swap {
                src: info(CONTAINER_HOTBAR, 0),
                dst: info(CONTAINER_ARMOR, 3),
            },
        ]);
        assert!(notes.iter().any(|n| n.contains("slot type")),
                "{notes:?}");
        assert_eq!(
            inv.inventory[0].as_ref().unwrap().stack_id,
            helm_id);
        assert_eq!(
            inv.armor[3].as_ref().unwrap().name,
            "minecraft:diamond_boots");
    }
}

// ---------------------------------------------------------------------------
// `creative_entry_id` first-position index (speed lane): the
// per-call linear scan over the 1713-stack sent list is now a
// once-built first-wins map over that same list. These pin
// the scan's exact verdicts for the WHOLE sent list, not a
// sample: every name resolves to its first position (variant
// duplicates included), and absent/bare/empty names stay
// `None`.
// ---------------------------------------------------------------------------
#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_creative_entry_id_index {
    use super::*;

    #[test]
    fn entry_id_is_first_position_for_whole_sent_list() {
        let list = creative_content_list();
        assert!(!list.is_empty());
        assert_eq!(
            creative_entry_id(&list[0].name), Some(1));
        let mut first: std::collections::HashMap<&str, u64> =
            std::collections::HashMap::new();
        let mut duplicates = 0usize;
        for (i, s) in list.iter().enumerate() {
            let expected = *first
                .entry(s.name.as_str())
                .or_insert(i as u64 + 1);
            if expected != i as u64 + 1 {
                duplicates += 1;
            }
            assert_eq!(
                creative_entry_id(&s.name),
                Some(expected),
                "{}", s.name);
        }
        // Variant forms repeat names in the sent list
        // (e.g. potions); first-wins must actually have
        // been exercised, not vacuously passed.
        assert!(duplicates > 0);
        assert_eq!(creative_entry_id(""), None);
        assert_eq!(creative_entry_id("diamond"), None);
        assert_eq!(
            creative_entry_id(
                "minecraft:definitely_not_a_creative_item"),
            None);
    }
}

// ---------------------------------------------------------------------------
// Legacy apply pre-validation (speed lane): the atomic apply
// used to clone the whole Inventory + container view on every
// packet reaching apply, rolling back if a write failed. The
// two write-failure modes (unbacked player slot, live result
// the slot type rejects) are now decided before any mutation.
// These pin the rollback's exact verdicts: a packet whose
// LAST write would fail rejects with zero mutation even though
// its earlier writes are individually fine, and a balanced
// packet still applies with side-data intact.
// ---------------------------------------------------------------------------
#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_legacy_apply_prevalidate {
    use super::*;

    fn action(
        window: i64,
        slot: u64,
        old: Option<ItemStack>,
        new: Option<ItemStack>,
    ) -> InventoryAction {
        InventoryAction {
            source: 0,
            window: Some(window),
            flags: None,
            slot,
            old_item: old,
            new_item: new,
        }
    }

    fn stack(name: &str, count: i32) -> Option<ItemStack> {
        Some(ItemStack::new(name.to_string(), count, 0))
    }

    #[test]
    fn unbacked_last_write_rejects_with_zero_mutation() {
        // Balanced split apple x3 -> cursor x2 + slot 20 x1,
        // but the inventory vec is truncated to 10 cells, so
        // slot 20 (a legal wire slot) has no backing cell.
        // The old snapshot path wrote slot 4 and the cursor
        // first, then rolled both back; pre-validation must
        // leave exactly that state, untouched.
        let mut inv = Inventory::new(0);
        inv.inventory[4] = stack("minecraft:apple", 3);
        let held_id = inv.inventory[4].as_ref().unwrap().stack_id;
        inv.inventory.truncate(10);
        let out = inv.apply_legacy_actions(
            &[
                action(0, 4, stack("minecraft:apple", 3), None),
                action(124, 0, None, stack("minecraft:apple", 2)),
                action(0, 20, None, stack("minecraft:apple", 1)),
            ],
            None,
        );
        assert!(!out.valid);
        assert!(out.drops.is_empty());
        let held = inv.inventory[4].as_ref().unwrap();
        assert_eq!(held.count, 3);
        assert_eq!(held.stack_id, held_id);
        assert!(inv.cursor.is_none());
        assert!(!inv.held_dirty);
    }

    #[test]
    fn wrong_type_remainder_rejects_with_zero_mutation() {
        // Grandfathered dirt in the helmet slot, partial
        // debit dirt x10 -> x9 with the piece to the cursor.
        // The remainder write is not a credit, so the plan
        // stage never slot-type-checked it; `set_ref` would
        // reject it at apply. Cursor credit is ordered
        // first: it must not land either.
        let mut inv = Inventory::new(0);
        inv.armor[0] = stack("minecraft:dirt", 10);
        let out = inv.apply_legacy_actions(
            &[
                action(124, 0, None, stack("minecraft:dirt", 1)),
                action(
                    120,
                    0,
                    stack("minecraft:dirt", 10),
                    stack("minecraft:dirt", 9),
                ),
            ],
            None,
        );
        assert!(!out.valid);
        assert!(out.drops.is_empty());
        assert_eq!(inv.armor[0].as_ref().unwrap().count, 10);
        assert!(inv.cursor.is_none());
        assert!(!inv.held_dirty);
    }

    #[test]
    fn balanced_move_still_applies_with_side_data() {
        // The pre-validation must not reject (or strip) an
        // ordinary balanced move: enchanted sword slot ->
        // cursor keeps its enchantments on the moved stack.
        let mut inv = Inventory::new(0);
        let sword =
            ItemStack::new("minecraft:diamond_sword", 1, 0);
        inv.enchantments.insert(
            sword.stack_id,
            vec![("sharpness".to_string(), 5)],
        );
        inv.inventory[0] = Some(sword);
        let out = inv.apply_legacy_actions(
            &[
                action(
                    0,
                    0,
                    stack("minecraft:diamond_sword", 1),
                    None,
                ),
                action(
                    124,
                    0,
                    None,
                    stack("minecraft:diamond_sword", 1),
                ),
            ],
            None,
        );
        assert!(out.valid);
        assert!(inv.inventory[0].is_none());
        let cursor = inv.cursor.as_ref().unwrap();
        assert_eq!(
            inv.enchantments_of(cursor),
            vec![("sharpness".to_string(), 5)]
        );
        assert!(inv.held_dirty);
    }
}
