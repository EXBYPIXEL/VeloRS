//! `EntityEquipment`: the stack in each `EquipmentSlot` of a living entity,
//! and its `equipment` compound (`EntityEquipment.CODEC`).
//!
//! Bedrock status: slot identity itself is owned by
//! `horizon_core::equipment_slot`; this module is the single
//! owner of the name<->ordinal and Bedrock-index<->ordinal
//! projections production callers use, with the former local
//! duplicates deleted in the wiring changes:
//! `src/items.rs::horizon_item_definition` names an item's
//! catalog `equip_slot` via `bedrock_equip_slot_name`;
//! `src/inventory.rs::equip_slot` (right-click equip) and
//! `Inventory::slot_index` (`/item` `armor.<name>`) resolve
//! through `bedrock_equip_index`/`slot_ordinal` (the local
//! `bedrock_equip_index` copy in `src/inventory.rs` is
//! deleted); `src/entities.rs`' `horizon_level` seeds the
//! shadow mob's `Extra::equipment` from Bedrock held/armor/
//! piglin-offhand fields via `MAINHAND`/`ARMOR`/`OFFHAND`
//! (no local slot-pair table), and that `Equipment` is then
//! read/written (`get`/`set`) by the live mob-loot/social
//! passes and `horizon-gameplay` piglins
//! (`bedrock_equippable_ordinal`/`OFFHAND`; its local
//! equippable-slot filter table is deleted). Bedrock mob/player equipment storage and its
//! persistence still live in the server's own fields and save
//! shapes (`src/persistence.rs` `ArmorItems`/held/armor
//! records, local stack type), so there is no genuine seam
//! to route them through this Java-shaped compound without
//! changing the save format -- do not force a token call.
//! Dead surface, kept only as the vendored codec contract
//! and with no caller outside this file's test, is
//! private `#[cfg(test)]` -- no `pub`, so the compiler
//! enforces that no production (or external-test) caller
//! can reach it (like `BODY`): `read`/`write`/`store`,
//! `take_all`, `is_empty`, `iter`/`iter_mut`,
//! `Index`/`IndexMut`, `IntoIterator` and
//! `From<[Option<ItemStack>; SLOT_COUNT]>`. Re-`pub` only together
//! with a real production caller. The live surface is
//! `get`/`set` (`set` canonicalises a bare or
//! defaulted-namespace Bedrock id to Horizon's holder
//! identity, so the held/armour sync-out fields never carry
//! a bare name the Bedrock item registry cannot resolve),
//! `is_present` (the `ItemStack.isEmpty`
//! inverse `horizon-gameplay` mob-looting judges candidate,
//! ground and worn stacks by; its local `is_empty` copy,
//! which knew only count/`minecraft:air`, is deleted --
//! that copy let bare,
//! cave and void air and invalid ids equip, vanish in `set`,
//! and still set persistence/drop rolls), the slot
//! constants, and the
//! name/ordinal/Bedrock-index projections below
//! (`canonical_slot_name` is the exact-name projection
//! `horizon-client-lib`'s `equip::equippable` resolves
//! component/catalog slot names through; its former local
//! slot-name table is deleted).
//! Pub-surface audit (grep over `src/` + `crates/`, this file
//! excluded): every remaining non-test `pub` item has a
//! production caller, so none can be demoted without breaking
//! it -- `MAINHAND`/`ARMOR`/`OFFHAND` in `src/entities.rs`
//! shadow-mob seeding; `FEET`/`LEGS`/`CHEST`/`HEAD` (with
//! `MAINHAND`/`OFFHAND`) re-exported as
//! `horizon-client-lib` `finalize::*` and matched in its
//! `gear_slot`/`set_item`/`head_id`; `SADDLE` in that
//! `set_item`; `canonical_slot_name` in its `equip::equippable`;
//! `slot_ordinal`/`bedrock_equip_index` in `src/inventory.rs`
//! equip/`armor.<name>` resolution; `bedrock_equip_slot_name`
//! in `src/items.rs::horizon_item_definition`;
//! `bedrock_equippable_ordinal` in `horizon-gameplay`
//! piglins; `Equipment`/`get`/`set` as `horizon-client-lib`
//! `Extra::equipment` storage; and `is_present` in
//! `horizon-gameplay` mob-looting, allays, foxes and piglins.
//! `Clone`/`Default`/`Debug`/`PartialEq` are likewise required
//! by `Extra`'s derives, not free-standing vendored surface.
//! The vendored codec surface above carries no `pub` at
//! all (private `#[cfg(test)]` items and trait impls), so
//! grep finding no caller for it is compile-enforced.
#[cfg(test)]
use crate::item_nbt::{item_from_persistent_nbt, item_to_nbt};
use crate::items::ItemStack;
#[cfg(test)]
use horizon_core::nbt::{Compound, Tag};

/// How many slots an `Equipment` holds: the slot owner's
/// cardinality (`EquipmentSlot::ALL`), not a restated `8`.
/// Storage, equality, the codec name table and the
/// array/iterator conversions below all size from this, so
/// none of them can silently keep covering only the first
/// eight ordinals (equality's former `0..8` scan above all)
/// if the owner ever gains a slot -- the same derivation
/// `BEDROCK_OFFHAND_INDEX` already applies to `ARMOR.len()`.
const SLOT_COUNT: usize =
    horizon_core::equipment_slot::EquipmentSlot::ALL.len();

/// The slot names of the compound, by `EquipmentSlot` ordinal:
/// Horizon's single owner is `horizon_core::equipment_slot`.
/// `#[cfg(test)]`: only the vendored codec (`read`/`write`)
/// and `slot_name` read the table; production naming goes
/// through the owner's `EquipmentSlot::name`.
#[cfg(test)]
const SLOT_NAMES: [&str; SLOT_COUNT] =
    horizon_core::equipment_slot::EquipmentSlot::NAMES;
/// The ordinals of `EquipmentSlot`, from the same owner.
pub const MAINHAND: usize =
    horizon_core::equipment_slot::EquipmentSlot::MainHand.ordinal();
pub const OFFHAND: usize =
    horizon_core::equipment_slot::EquipmentSlot::OffHand.ordinal();
pub const FEET: usize =
    horizon_core::equipment_slot::EquipmentSlot::Feet.ordinal();
pub const LEGS: usize =
    horizon_core::equipment_slot::EquipmentSlot::Legs.ordinal();
pub const CHEST: usize =
    horizon_core::equipment_slot::EquipmentSlot::Chest.ordinal();
pub const HEAD: usize =
    horizon_core::equipment_slot::EquipmentSlot::Head.ordinal();
#[cfg(test)]
const BODY: usize =
    horizon_core::equipment_slot::EquipmentSlot::Body.ordinal();
pub const SADDLE: usize =
    horizon_core::equipment_slot::EquipmentSlot::Saddle.ordinal();
/// The armour ordinals by Bedrock armour-container index
/// (head, chest, legs, feet). Built through the owner's
/// `from_bedrock_armor_index` inverse lookup instead of
/// restating that head-first order as a local
/// `[HEAD, CHEST, LEGS, FEET]` table or hand-rolling the
/// inverse scan over `ALL`/`bedrock_armor_index` here: that
/// scan duplicated the owner's inverse-table construction
/// (kept only while the lookup was runtime-only; it is
/// const now, so this table stays const), and the Bedrock
/// container order must have exactly one owner so this list
/// (which `src/entities.rs` seeds shadow-mob armour
/// through) cannot drift from `bedrock_equip_index` below.
/// Const-validated, not default-filled: a missing owner
/// armour index panics at build time instead of leaving
/// the `[0; 4]` seed in a cell -- ordinal 0 is the main
/// hand, so a default-filled cell would silently seed a
/// Bedrock armour piece into the shadow mob's main hand.
pub const ARMOR: [usize; 4] = {
    use horizon_core::equipment_slot::EquipmentSlot;
    let mut armor = [0; 4];
    let mut index = 0;
    while index < armor.len() {
        armor[index] =
            match EquipmentSlot::from_bedrock_armor_index(index) {
                Some(slot) => slot.ordinal(),
                None => panic!(
                    "Bedrock armour container index has no slot"
                ),
            };
        index += 1;
    }
    armor
};

/// The offhand's index in the Bedrock equip layout
/// (`inventory::equip_slot`: armour 0..=3, offhand next).
/// The one local extension of the owner's armour container;
/// both projection directions below read it, so the layout
/// cannot drift between name and index. Derived as the
/// armour container's length (the slot right after it)
/// rather than restating `4`, so it cannot drift from
/// `ARMOR` either.
const BEDROCK_OFFHAND_INDEX: usize = ARMOR.len();

/// Slot name by `EquipmentSlot` ordinal, None out of range.
/// Reads the owner's `NAMES` table through `SLOT_NAMES`
/// (indexed by ordinal, no scan and no local copy).
/// `#[cfg(test)]` only: production naming goes through the
/// owner's `EquipmentSlot::name` directly
/// (`bedrock_equip_slot_name` below formerly re-derived it
/// via this ordinal->table projection, a second naming path
/// for the same owner table), so neither this projection
/// nor `SLOT_NAMES` is exported or production surface.
#[cfg(test)]
fn slot_name(ordinal: usize) -> Option<&'static str> {
    SLOT_NAMES.get(ordinal).copied()
}

/// The canonical slot name for an exact serialized name, or
/// `None`: unlike `slot_ordinal` no `minecraft:` prefix is
/// accepted, matching the strict `EquipmentSlot` codec name
/// an `equippable` component/catalog entry carries.
/// Delegates to the owner's `from_name`; no local scan.
pub fn canonical_slot_name(name: &str) -> Option<&'static str> {
    horizon_core::equipment_slot::EquipmentSlot::from_name(name)
        .map(|slot| slot.name())
}

/// Inverse of the owner's `name`; a `minecraft:` prefix or
/// the defaulted-namespace spelling (`:head`) is accepted,
/// as item ids arrive namespaced on the Bedrock side and
/// `set`/`is_present` already accept that same defaulted
/// spelling for gear ids -- rejecting it here alone made
/// `armor.:head` fail while `armor.minecraft:head` and a
/// `:iron_helmet` equip both resolved. A foreign namespace
/// (`foo:head`) is not a slot name. Delegates to the
/// owner's `from_name`/`ordinal`. The prefix is dispatched
/// on the first byte instead of trying both strips on every
/// name: only a `:`-led spelling can carry the defaulted
/// namespace and only an `m`-led one the `minecraft:`
/// prefix, so a bare name (`head`, the `armor.<name>` form)
/// formerly paid two failed `strip_prefix` attempts before
/// the owner's lookup, and a `:head` spelling a failed
/// `minecraft:` compare before its own strip. An `m`-led
/// bare name (`mainhand`) still tries the one strip that
/// can match it and falls back to itself, exactly as the
/// two-strip form resolved every spelling.
pub fn slot_ordinal(name: &str) -> Option<usize> {
    let short = match name.as_bytes().first() {
        Some(b':') => &name[1..],
        Some(b'm') => name.strip_prefix("minecraft:").unwrap_or(name),
        _ => name,
    };
    horizon_core::equipment_slot::EquipmentSlot::from_name(short)
        .map(|slot| slot.ordinal())
}

/// Name of a Bedrock equip index (0 helmet..3 boots, 4
/// offhand, the `inventory::equip_slot` layout). Armour
/// indices delegate to the `horizon_core::equipment_slot`
/// owner (`from_bedrock_armor_index`) instead of
/// re-deriving the head..feet order from `ARMOR` here, so
/// the armour order has exactly one owner; only the
/// offhand-at-4 extension of that layout is local. The
/// slot is named through the owner's `name` directly, not
/// re-derived ordinal->`SLOT_NAMES` here.
pub fn bedrock_equip_slot_name(index: usize) -> Option<&'static str> {
    use horizon_core::equipment_slot::EquipmentSlot;
    if index == BEDROCK_OFFHAND_INDEX {
        return Some(EquipmentSlot::OffHand.name());
    }
    EquipmentSlot::from_bedrock_armor_index(index)
        .map(|slot| slot.name())
}

/// Inverse of `bedrock_equip_slot_name`: the Bedrock equip
/// index (0 helmet..3 boots, 4 offhand) of a Horizon
/// equipment ordinal, `None` for the main hand, body and
/// saddle, which Bedrock keeps outside that layout.
/// Delegates to the owner's `from_ordinal`/
/// `bedrock_armor_index` (the former `ARMOR` position scan
/// here, like the deleted local copy in
/// `src/inventory.rs`, re-derived the owner's table).
pub fn bedrock_equip_index(ordinal: usize) -> Option<usize> {
    use horizon_core::equipment_slot::EquipmentSlot;
    let slot = EquipmentSlot::from_ordinal(ordinal)?;
    if slot == EquipmentSlot::OffHand {
        return Some(BEDROCK_OFFHAND_INDEX);
    }
    slot.bedrock_armor_index()
}

/// The equipment ordinal Horizon's `getEquipmentSlotForItem`
/// picks for a catalog `equippable` slot name, harmonized to
/// the slots a Bedrock mob actually syncs: an exact humanoid
/// armour or offhand name keeps its ordinal, and everything
/// else -- no equippable component, the main hand itself,
/// animal `body`/`saddle` (no Bedrock mob home in the equip
/// layout above, so equipping there would be lost on sync),
/// an unknown name, or a namespaced spelling the strict
/// component codec never carries -- falls back to the main
/// hand, as a non-equippable stack does in Horizon. One
/// exact-name lookup on the slot owner (`from_name`, the
/// strict codec spelling -- composing `canonical_slot_name`
/// with `slot_ordinal` resolved the same name twice and
/// coupled this strict projection to `slot_ordinal`'s
/// lenient `minecraft:` stripping, which must never widen
/// it), filtered on the slot itself through the owner's
/// `bedrock_armor_index` (plus the local offhand extension,
/// as in `bedrock_equip_index`) instead of restating the
/// armour/offhand name list at each caller -- and instead
/// of converting the slot to its ordinal only for
/// `bedrock_equip_index` to convert it straight back with
/// `from_ordinal` on every piglin equip decision:
/// `horizon-gameplay` piglins' local filter table and its
/// magic main-hand `0` are deleted in favour of this.
pub fn bedrock_equippable_ordinal(equip_slot: Option<&str>) -> usize {
    use horizon_core::equipment_slot::EquipmentSlot;
    match equip_slot.and_then(EquipmentSlot::from_name) {
        Some(slot)
            if slot == EquipmentSlot::OffHand
                || slot.bedrock_armor_index().is_some() =>
        {
            slot.ordinal()
        }
        _ => MAINHAND,
    }
}

/// The equipped stack in a raw slot cell, or `None` for an
/// absent one: the one borrowed read the borrowed
/// canonicalised views (`iter`, `Index`, `is_empty`, and
/// `get`, each for a cell no validating store has vouched
/// for -- see the mask on `Equipment`; a validated cell
/// is present-and-canonical or absent by construction, so
/// those views hand it out without re-running this parse)
/// share, instead of each repeating the `is_present`
/// filter and risking a view that shows phantom air gear
/// the others say is not equipped.
/// `write` reads `canonical_slot` below instead, as it
/// cannot hand out this borrow of the canonical form;
/// `Debug` borrows it for an unvalidated cell whose id is
/// already canonical and falls back to `canonical_slot`
/// only for a bare/defaulted spelling, while a validated
/// cell prints as stored (`PartialEq` likewise compares
/// the borrowed canonical parts, clone-free, only when
/// either side is unvalidated).
fn present(slot: &Option<ItemStack>) -> Option<&ItemStack> {
    slot.as_ref().filter(|s| is_present(s))
}

/// The canonicalised owned form of a raw slot cell: the
/// same form the owned exits (`take_all`/`IntoIterator`)
/// hand out, for the views that cannot hand out a borrow
/// of it (`write`, and `Debug` for a bare/defaulted
/// spelling; `PartialEq` compares the borrowed canonical
/// parts instead, without cloning). A bare or
/// defaulted-namespace id injected past `set` via
/// `IndexMut`/`iter_mut` is the same equipped stack as
/// its canonical spelling, so equality, logs and the
/// saved compound must not split the two spellings the
/// owned exits merge.
fn canonical_slot(slot: &Option<ItemStack>) -> Option<ItemStack> {
    slot.clone().and_then(canonical_present_stack)
}

/// Every slot validated (see `Equipment`'s mask): the mask
/// `Default`/`read`/`From`/`take_all` leave behind, whose
/// cells all passed `canonical_present_stack` (or start /
/// were just emptied to the absent slot).
const VALIDATED_ALL: u64 = if SLOT_COUNT == u64::BITS as usize {
    u64::MAX
} else {
    (1u64 << SLOT_COUNT) - 1
};
// The mask is one bit per slot; a slot owner past 64 slots
// must widen it instead of silently dropping the top bits
// (a dropped bit would only cost `get`/`PartialEq`/`Debug`
// their fast paths, but `1u64 << slot` in `set` would
// overflow first).
const _: () = assert!(SLOT_COUNT <= u64::BITS as usize);

/// A stack for each `EquipmentSlot`, indexed by ordinal. (Horizon
/// semantics: a player holder keeps only body and saddle here;
/// the Bedrock server does not hold players in this type at all,
/// see the module header.)
///
/// The `u64` is a validated-slot mask, one bit per ordinal:
/// a set bit means the cell already passed
/// `canonical_present_stack` (or is the `None` that store
/// left), so it is present-and-canonical or absent and
/// `get` can hand it out without re-running the whole
/// identifier parse + segment scan `present` pays -- the
/// parse `set` just ran to store it, repeated on every
/// mob-loot/piglin `slot_stack` read of the same worn gear.
/// `PartialEq`/`Debug` and the test-only canonicalised
/// views (`is_empty`/`iter`/`Index`, `write`, which
/// borrows a validated cell instead of deep-cloning it
/// through `canonical_slot`, and the owned exits
/// `take_all`/`IntoIterator`, which hand a validated cell
/// out as stored) read the same vouching
/// instead of re-parsing a validated spelling to
/// rediscover that it is canonical or absent. Only the
/// validating stores set
/// a bit (`set`, `Default`'s absent cells, and the
/// test-only `read`/`From`/`take_all`); the raw injection
/// points that can put an unvalidated spelling in a cell
/// (`IndexMut`/`iter_mut`, both test-only) clear the bits
/// they expose, so an injected phantom/bare spelling still
/// goes through `present` exactly as before. `Clone`
/// copies mask and cells together, and the mask is never
/// itself a value: validated and injected spellings of
/// the same gear stay equal and log alike, because an
/// unvalidated side is still canonicalised before either
/// comparison or printing.
#[derive(Clone)]
pub struct Equipment([Option<ItemStack>; SLOT_COUNT], u64);

impl Default for Equipment {
    fn default() -> Self {
        // Every cell starts as the validated absent slot,
        // not an unvalidated one `get`/`PartialEq`/`Debug`
        // would have to filter: `None` is exactly the form
        // `canonical_present_stack` leaves for an absent
        // stack, so the mask can vouch for all of them.
        Self(std::array::from_fn(|_| None), VALIDATED_ALL)
    }
}

/// Debug is canonicalised like `PartialEq`: an empty stack
/// injected via `IndexMut`/`iter_mut` is an absent slot, so a log
/// of a mob's `Extra` must not show phantom air gear that every
/// other read path (and `write`) says is not equipped, and gear
/// injected under a bare/defaulted spelling logs under the
/// canonical holder identity `write`/`take_all` emit, not the
/// bare name the Bedrock item registry cannot resolve.
impl std::fmt::Debug for Equipment {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // The canonical slots stream through a `debug_list`
        // view instead of being collected into a `Vec` first:
        // logging a mob's `Extra` allocated that vector (and
        // held every canonical clone alive at once) only to
        // print and drop it. Streaming alone still cloned
        // every present stack through `canonical_slot` --
        // deep-cloning its components -- even though `set`
        // stores the canonical id, so the common worn stack
        // has a borrowed canonical form already. An entry
        // therefore borrows a canonical or absent slot and
        // clones only a bare/defaulted spelling injected
        // past `set`, which has no borrowed canonical form.
        // A validated entry (see the mask on `Equipment`)
        // is that borrowed form by construction, so it
        // prints as stored without re-running `present`'s
        // identifier parse and the `:` scans below on gear
        // `set` already validated, on every log of a mob's
        // `Extra`; only an unvalidated entry pays them.
        // The printed form is unchanged, pretty (`{:#?}`)
        // included: `Option<&ItemStack>` prints exactly as
        // `Option<ItemStack>` does, in the same tuple list.
        struct CanonicalEntry<'a>(&'a Option<ItemStack>, bool);
        impl std::fmt::Debug for CanonicalEntry<'_> {
            fn fmt(
                &self,
                f: &mut std::fmt::Formatter<'_>,
            ) -> std::fmt::Result {
                if self.1 {
                    return std::fmt::Debug::fmt(self.0, f);
                }
                match present(self.0) {
                    None => {
                        std::fmt::Debug::fmt(&None::<&ItemStack>, f)
                    }
                    // An explicit namespace is already the
                    // canonical holder identity `set` stores
                    // (a present id carries at most one `:`;
                    // the parse in `present` refused a
                    // second), so it prints borrowed.
                    Some(stack)
                        if !stack.item.starts_with(':')
                            && stack.item.contains(':') =>
                    {
                        std::fmt::Debug::fmt(&Some(stack), f)
                    }
                    Some(_) => std::fmt::Debug::fmt(
                        &canonical_slot(self.0),
                        f,
                    ),
                }
            }
        }
        struct CanonicalSlots<'a>(
            &'a [Option<ItemStack>; SLOT_COUNT],
            u64,
        );
        impl std::fmt::Debug for CanonicalSlots<'_> {
            fn fmt(
                &self,
                f: &mut std::fmt::Formatter<'_>,
            ) -> std::fmt::Result {
                let mask = self.1;
                f.debug_list()
                    .entries(self.0.iter().enumerate().map(
                        move |(slot, cell)| {
                            CanonicalEntry(
                                cell,
                                mask >> slot & 1 == 1,
                            )
                        },
                    ))
                    .finish()
            }
        }
        // Every slot validated (the production norm: gear
        // stored through `set`/`Default` and never injected
        // past it) prints the stored array directly: each
        // cell already is its canonical form, so the
        // enumerate/map/`CanonicalEntry` layer above would
        // only re-derive, per slot, the mask bit this one
        // comparison already settled for all of them. The
        // printed form is the same tuple list, pretty
        // included -- an array's `Debug` is that same
        // `debug_list` of its `Option<ItemStack>` cells.
        if self.1 == VALIDATED_ALL {
            return f.debug_tuple("Equipment").field(&self.0).finish();
        }
        f.debug_tuple("Equipment")
            .field(&CanonicalSlots(&self.0, self.1))
            .finish()
    }
}

/// Equality is over equipped stacks only, in canonical form:
/// an empty stack injected via `IndexMut`/`iter_mut` is an
/// absent slot (see `get`), so it must not make two
/// otherwise-identical equipments unequal, and gear injected
/// under a bare/defaulted spelling is the same equipped stack
/// as the canonical spelling `set` stores (and `write`/
/// `take_all` emit), not a different one.
impl PartialEq for Equipment {
    fn eq(&self, other: &Self) -> bool {
        // Borrowed, clone-free: building both canonical owned
        // forms per slot cloned every stack (and allocated the
        // canonical id string for a bare/defaulted spelling)
        // only to compare and drop them. Raw-equal cells are
        // canonically equal, so they skip the presence parse
        // entirely (the common identical/empty comparison).
        // Differing cells that are both validated (see the
        // mask on `Equipment`) skip it too: each already is
        // its canonical form -- a present canonical id or
        // the absent `None`, never an absent/bare spelling
        // -- and `ItemStack` equality already compares
        // exactly the id/count/damage/components the
        // canonical comparison below compares (provenance
        // excluded from both), so raw inequality there is
        // canonical inequality, and parsing both ids only
        // rediscovered it on every comparison of two
        // differently-geared mobs. The shortcut needs both
        // bits: with either side unvalidated, the canonical
        // ids are equal exactly when their `present_parts`
        // are -- canonicalisation is `namespace:path` over
        // those parts, defaulted namespace included -- and
        // count/damage/components compare as above, with an
        // absent cell (`present_parts` `None`) equal only to
        // another absent one, whatever empty spelling each
        // carries. When both sides are validated in every
        // slot (the production norm: gear stored through
        // `set`/`Default` on both mobs), that per-slot
        // verdict is already settled for all of them at
        // once -- canonical equality is raw equality in
        // every cell, per above -- so the arrays compare
        // directly instead of re-deriving the mask bit
        // (and the enumerate/zip scaffolding) per slot.
        // The shared mask is computed once either way, not
        // re-ANDed inside the per-slot closure.
        let both_validated = self.1 & other.1;
        if both_validated == VALIDATED_ALL {
            return self.0 == other.0;
        }
        self.0
            .iter()
            .zip(&other.0)
            .enumerate()
            .all(|(slot, (a, b))| {
                a == b
                    || ((both_validated >> slot) & 1 == 0
                        && match (
                            a.as_ref().and_then(|s| {
                                present_parts(s).map(|p| (s, p))
                            }),
                            b.as_ref().and_then(|s| {
                                present_parts(s).map(|p| (s, p))
                            }),
                        ) {
                            (None, None) => true,
                            (Some((a, a_id)), Some((b, b_id))) => {
                                a_id == b_id
                                    && a.count == b.count
                                    && a.damage == b.damage
                                    && a.same_extra(b)
                            }
                            _ => false,
                        })
            })
    }
}

impl Equipment {
    pub fn get(&self, slot: usize) -> Option<&ItemStack> {
        let cell = self.0.get(slot)?;
        // A validated cell (see the mask on `Equipment`)
        // is present-and-canonical or absent by
        // construction, so it skips the identifier parse
        // `present` would re-run on gear `set` already
        // validated; an unvalidated one -- an empty stack
        // injected via `IndexMut`/`iter_mut` -- is filtered
        // like `write`, an absent slot, not air gear.
        if self.1 >> slot & 1 == 1 {
            cell.as_ref()
        } else {
            present(cell)
        }
    }
    /// Puts `stack` in `slot` (`EntityEquipment.set`); false for a slot out
    /// of range. An empty stack (air or count 0, the crate's
    /// `ItemStack.EMPTY` spellings) clears the slot instead of
    /// being stored: `read` rejects air, so storing one would
    /// make `write`/`read` asymmetric and `is_empty` lie. A
    /// present stack is stored under its canonical identifier:
    /// Horizon's holder identity is namespaced, while Bedrock
    /// setters may pass the bare/defaulted spelling, and the
    /// sync-out held/armour fields (and the item registry
    /// behind the equipment packets) key on the canonical id.
    pub fn set(&mut self, slot: usize, stack: Option<ItemStack>) -> bool {
        match self.0.get_mut(slot) {
            Some(cell) => {
                *cell = stack.and_then(canonical_present_stack);
                // The stored cell is validated (present-and-
                // canonical or absent), so `get` need not
                // re-parse it; see the mask on `Equipment`.
                self.1 |= 1u64 << slot;
                true
            }
            None => false,
        }
    }
    #[cfg(test)]
    fn is_empty(&self) -> bool {
        // `iter_mut`/`IndexMut` can inject an empty stack past
        // `set`, so emptiness is judged on is_present stacks
        // only -- but a validated cell (see the mask on
        // `Equipment`) is present-and-canonical or absent by
        // construction, so it answers from the mask instead
        // of re-running `present`'s identifier parse on gear
        // `set` already validated, as `get` does; only an
        // unvalidated cell pays the filter.
        let mask = self.1;
        !self.0.iter().enumerate().any(|(slot, cell)| {
            if mask >> slot & 1 == 1 {
                cell.is_some()
            } else {
                present(cell).is_some()
            }
        })
    }
    /// Empties every slot and returns what they held, in slot order.
    /// Eager, not a lazy view over the slots: the slots are emptied
    /// by this call itself, so dropping the returned iterator
    /// unconsumed (or only partly consumed) cannot leave gear
    /// behind in a holder the caller believes it just stripped
    /// (e.g. a death-drop path that discards the iterator). The
    /// owned stacks leave in canonical form: a bare or
    /// defaulted-namespace id injected past `set` via
    /// `IndexMut`/`iter_mut` must not drop as a bare name the
    /// Bedrock item registry cannot resolve, when every other
    /// owned exit (`write`/`read`) already canonicalises it.
    #[cfg(test)]
    fn take_all(&mut self) -> impl Iterator<Item = ItemStack> {
        // Eager like the former `Vec` collect (every slot is
        // taken by this call, see above), but the taken slots
        // sit in a fixed array sized from the slot owner
        // instead of a heap vector: stripping a holder
        // allocated only to hand the same stacks back. A
        // validated cell (see the mask on `Equipment`) is
        // present-and-canonical or absent by construction,
        // so it leaves as stored instead of re-running
        // `canonical_present_stack`'s identifier parse and
        // segment scan on gear a validating store already
        // canonicalised, as `get`/`write` already avoid;
        // only an unvalidated cell -- injected past `set`
        // -- pays that owner, exactly as before.
        let mask = self.1;
        let slots: [Option<ItemStack>; SLOT_COUNT] =
            std::array::from_fn(|slot| {
                let cell = self.0[slot].take();
                if mask >> slot & 1 == 1 {
                    cell
                } else {
                    cell.and_then(canonical_present_stack)
                }
            });
        // Every cell is now the validated absent slot, so
        // `get` answers from the mask instead of filtering.
        self.1 = VALIDATED_ALL;
        slots.into_iter().flatten()
    }
    /// Slot-order view, canonicalised like `get`: an empty stack
    /// injected via `IndexMut`/`iter_mut` reads as `None`, never
    /// as phantom air gear a drop/serialise loop would emit.
    #[cfg(test)]
    fn iter(&self) -> impl Iterator<Item = Option<&ItemStack>> {
        // A validated cell (see the mask on `Equipment`)
        // is handed out as stored, without re-running
        // `present`'s identifier parse per slot as `get`
        // already avoids; an unvalidated one -- an empty
        // stack injected via `IndexMut`/`iter_mut` -- is
        // still filtered to an absent slot.
        let mask = self.1;
        self.0.iter().enumerate().map(move |(slot, cell)| {
            if mask >> slot & 1 == 1 {
                cell.as_ref()
            } else {
                present(cell)
            }
        })
    }
    // Vendored contract: private + cfg(test) is the demotion,
    // exercised only by this file's tests, so no production
    // (or external-test) caller can reach it.
    #[cfg(test)]
    fn iter_mut(&mut self) -> std::slice::IterMut<'_, Option<ItemStack>> {
        // Raw injection point: whatever lands in these
        // cells is unvalidated, so no cell keeps its
        // validated bit (see the mask on `Equipment`).
        self.1 = 0;
        self.0.iter_mut()
    }
    /// `EntityEquipment.CODEC` read: the slots of an `equipment` compound.
    #[cfg(test)]
    fn read(tag: &Tag) -> Self {
        let mut out = Self::default();
        for (cell, name) in out.0.iter_mut().zip(SLOT_NAMES) {
            // This is a persistent save codec, so decode strictly:
            // the lenient `item_from_nbt` defaults an out-of-range
            // saved count (0, 100, non-numeric) to 1, fabricating
            // phantom gear from a corrupt/emptied slot, and ignores
            // non-compound `components`. The strict decoder rejects
            // those slots outright (and air);
            // `canonical_present_stack` -- the same owner
            // `set`/`From` store through -- keeps the
            // absent-slot invariant and the canonical holder
            // identity local to this type regardless of the
            // decoder's id spelling, instead of a second
            // filter-only path that trusted it.
            *cell = tag
                .get(name)
                .and_then(item_from_persistent_nbt)
                .and_then(canonical_present_stack);
        }
        // Every cell passed `canonical_present_stack`, so
        // all of them are validated for `get`.
        out.1 = VALIDATED_ALL;
        out
    }
    /// `EntityEquipment.CODEC` write: None when nothing is equipped, as
    /// `LivingEntity.addAdditionalSaveData` omits the key then.
    #[cfg(test)]
    fn write(&self) -> Option<Tag> {
        let mut compound = Compound::new();
        for (slot, stack) in self.0.iter().enumerate() {
            // Encode the canonical form, not the raw cell:
            // the item codec only canonicalises the saved id
            // string, while its prototype-patch elision keys
            // on the exact canonical id (a filled map's empty
            // `map_decorations`, a shield's empty
            // `banner_patterns`), so a bare/defaulted spelling
            // injected past `set` saved the patch the
            // canonical spelling elides -- two equipments
            // `PartialEq` calls the same stack wrote
            // different compounds, and the injected one read
            // back carrying a patch the canonical one drops.
            // A validated cell (see the mask on `Equipment`)
            // already is that canonical form, so it is
            // borrowed instead of deep-cloned (components
            // included) and re-parsed through
            // `canonical_slot` on every save; only an
            // unvalidated cell pays that clone, and the
            // count/damage caps below clone a borrowed cell
            // only when they actually have to cap it.
            let saved = if self.1 >> slot & 1 == 1 {
                stack.as_ref().map(std::borrow::Cow::Borrowed)
            } else {
                canonical_slot(stack).map(std::borrow::Cow::Owned)
            };
            if let Some(mut saved) = saved {
                // The strict reader accepts saved counts
                // 1..=99 only, but a runtime held stack may
                // legitimately exceed that (a piglin's gold
                // nuggets, a dolphin's mouthful seed `set`
                // above 99), so saturate the saved form at
                // 99 instead of emitting a count `read`
                // would drop the whole slot for -- the gear
                // survives the round trip, capped, and the
                // runtime stack itself is untouched. Damage
                // saturates the same way at the saved
                // `minecraft:damage` int's ceiling: the
                // runtime `u32` can exceed `i32::MAX`, and
                // encoding it verbatim wraps to a negative
                // int the reader clamps to 0, so maximally
                // damaged gear would round-trip undamaged
                // (the stripped-component restore below
                // casts `saved.damage` the same way).
                // Clone only when a cap actually bites:
                // writing through the `Cow` unconditionally
                // would deep-clone a borrowed validated cell
                // even when neither cap changes it, which is
                // the clone the borrow above exists to avoid.
                // An owned (unvalidated) cell clones nothing
                // either way.
                if saved.count > 99 || saved.damage > i32::MAX as u32 {
                    let capped = saved.to_mut();
                    capped.count = capped.count.min(99);
                    capped.damage =
                        capped.damage.min(i32::MAX as u32);
                }
                // The same asymmetry one level down: a runtime
                // stack can carry components the strict reader
                // refuses outright (an invalid consume/death
                // effect list, a non-numeric damage patch), and
                // emitting them verbatim would drop the whole
                // slot on read -- gear vanishing for one bad
                // component, exactly what the count cap above
                // prevents for count. Validate the encoded form
                // with the reader itself; on refusal strip the
                // smallest subset of the component keys that
                // reader strict-checks which it then accepts
                // (restoring the scalar damage it would have
                // read when that key is stripped), so a valid
                // death-protection patch is not lost alongside
                // a refused consumable one, nor enchantments,
                // names and the rest of the patch, and fall
                // back to the bare id/count/damage stack only
                // if even stripping all three is refused. The
                // runtime stack is untouched.
                let encoded = item_to_nbt(&*saved);
                let encoded = if item_from_persistent_nbt(&encoded).is_some() {
                    encoded
                } else {
                    const STRICT: [&str; 3] = [
                        "minecraft:consumable",
                        "minecraft:death_protection",
                        "minecraft:damage",
                    ];
                    // Subsets by increasing size: one refused
                    // key must not take the valid ones with it.
                    let mut repaired = None;
                    for mask in
                        [0b001, 0b010, 0b100, 0b011, 0b101, 0b110, 0b111]
                    {
                        let mut stripped = encoded.clone();
                        let mut empty_components = false;
                        if let Tag::Compound(entry) = &mut stripped
                            && let Some(Tag::Compound(components)) =
                                entry.get_mut(&"components".into())
                        {
                            for (bit, key) in STRICT.iter().enumerate() {
                                if mask >> bit & 1 == 1 {
                                    components.remove(&(*key).into());
                                }
                            }
                            if mask & 0b100 != 0 && saved.damage > 0 {
                                components.insert(
                                    "minecraft:damage".into(),
                                    Tag::Int(saved.damage as i32),
                                );
                            }
                            empty_components = components.is_empty();
                        }
                        // Stripping the last component must not
                        // leave `components: {}` behind: the
                        // repaired save is the canonical
                        // bare-stack form encoding the read-back
                        // stack emits (no components key), not a
                        // compound carrying an empty patch the
                        // canonical spelling never writes.
                        if empty_components
                            && let Tag::Compound(entry) = &mut stripped
                        {
                            entry.remove(&"components".into());
                        }
                        if item_from_persistent_nbt(&stripped).is_some() {
                            repaired = Some(stripped);
                            break;
                        }
                    }
                    match repaired {
                        Some(stripped) => stripped,
                        None => {
                            let mut bare =
                                ItemStack::new(&saved.item, saved.count);
                            bare.damage = saved.damage;
                            item_to_nbt(&bare)
                        }
                    }
                };
                compound.insert(SLOT_NAMES[slot].into(), encoded);
            }
        }
        (!compound.is_empty()).then_some(Tag::Compound(compound))
    }
    /// Sets the `equipment` key of an entity's save compound from `write`,
    /// removing a stale one when nothing is equipped.
    // Vendored contract: private + cfg(test) is the demotion,
    // exercised only by this file's tests, so no production
    // (or external-test) caller can reach it.
    #[cfg(test)]
    fn store(&self, entity: &mut Compound) {
        match self.write() {
            Some(tag) => {
                entity.insert("equipment".into(), tag);
            }
            None => {
                entity.remove(&"equipment".into());
            }
        }
    }
}
#[cfg(test)]
impl std::ops::Index<usize> for Equipment {
    type Output = Option<ItemStack>;
    fn index(&self, slot: usize) -> &Self::Output {
        // Canonicalised like `get` (see `iter`): only `IndexMut`
        // exposes the raw cell, as the injection point. A
        // validated cell (see the mask on `Equipment`) is
        // present-and-canonical or absent by construction,
        // so it is handed out as stored instead of
        // re-running `present`'s identifier parse; the
        // cell is indexed first, so an out-of-range slot
        // still panics before the mask shift, as before.
        static ABSENT: Option<ItemStack> = None;
        let cell = &self.0[slot];
        if self.1 >> slot & 1 == 1 {
            cell
        } else {
            match present(cell) {
                Some(_) => cell,
                None => &ABSENT,
            }
        }
    }
}
#[cfg(test)]
impl std::ops::IndexMut<usize> for Equipment {
    fn index_mut(&mut self, slot: usize) -> &mut Self::Output {
        let cell = &mut self.0[slot];
        // Raw injection point: this cell is unvalidated
        // from here, whatever lands in it (see the mask on
        // `Equipment`), so `get` filters it again.
        self.1 &= !(1u64 << slot);
        cell
    }
}
#[cfg(test)]
impl IntoIterator for Equipment {
    type Item = Option<ItemStack>;
    type IntoIter = std::array::IntoIter<Option<ItemStack>, SLOT_COUNT>;
    fn into_iter(self) -> Self::IntoIter {
        // Canonicalised like `take_all` (see there), positions
        // kept: an absent slot reads `None`, and owned gear
        // leaves under its canonical holder identity, never a
        // bare/defaulted spelling injected past `set`. A
        // validated cell (see the mask on `Equipment`)
        // leaves as stored, without re-running
        // `canonical_present_stack`'s parse on gear a
        // validating store already canonicalised; only an
        // unvalidated cell pays it. The cells settle into
        // the fixed array eagerly, as `take_all`'s do:
        // canonicalisation has no observable effect to
        // defer, and the array iterator needs no closure
        // type to name.
        let mask = self.1;
        let mut cells = self.0.into_iter().enumerate();
        let slots: [Option<ItemStack>; SLOT_COUNT] =
            std::array::from_fn(|_| {
                let (slot, cell) =
                    cells.next().expect("one cell per slot");
                if mask >> slot & 1 == 1 {
                    cell
                } else {
                    cell.and_then(canonical_present_stack)
                }
            });
        slots.into_iter()
    }
}
#[cfg(test)]
impl From<[Option<ItemStack>; SLOT_COUNT]> for Equipment {
    fn from(slots: [Option<ItemStack>; SLOT_COUNT]) -> Self {
        // Every cell passes `canonical_present_stack`, so
        // all of them are validated for `get`.
        Self(
            slots.map(|slot| slot.and_then(canonical_present_stack)),
            VALIDATED_ALL,
        )
    }
}

/// Whether `stack` is really there (`!ItemStack.isEmpty`):
/// air and count-0 stacks are `ItemStack.EMPTY`, i.e. an
/// absent slot -- and, for the mob-looting caller, not loot,
/// not an equippable candidate and not worn gear either. Every empty
/// spelling `item_nbt::encode_items` omits counts, not just
/// `minecraft:air`: production setters (`Extra::set_slot_id`,
/// `finalize::set_item`) take bare Bedrock ids, so a bare
/// `air`/`cave_air`/`void_air` (or empty id) must not be
/// stored and read back as phantom gear, and bare gear is
/// stored canonicalised by `set` (see there). The id is judged by
/// the same `identifier` normalisation `encode_items`' owner
/// uses, so the spellings it omits are absent here too: an
/// empty path (`""`, `":"`, `"minecraft:"`), no valid
/// identifier at all (including the lone `..` namespace
/// vanilla refuses, `"..:iron_helmet"`), a degenerate
/// dot-only/empty-segment spelling no Bedrock registry
/// resolves (`"minecraft:.."`, `".:iron_helmet"`, `"a//b"`),
/// a Windows-device or over-255-byte segment the Bedrock
/// gate likewise refuses (`"minecraft:con"`, `"aux:iron_helmet"`),
/// and air under a defaulted namespace (`":air"`). A foreign namespace's air
/// (`"foo:air"`) is a real item there and stays equipped, as
/// in `encode_items`.
pub fn is_present(stack: &ItemStack) -> bool {
    present_parts(stack).is_some()
}

/// The canonical identifier parts of a present stack, or
/// `None` for an absent one: the one presence judge both
/// `is_present` and `set`'s canonicalisation read, so the
/// air/invalid verdicts cannot drift between them.
fn present_parts(stack: &ItemStack) -> Option<(&str, &str)> {
    if stack.count == 0 {
        return None;
    }
    // The same normalisation/validation as
    // `horizon_world::datafix::identifier` (which delegates to
    // `horizon_core::identifier::Identifier::try_parse`), via
    // the owner's allocation-free borrowed parse: `get`/`set`
    // run on the hot mob passes, so judging presence must not
    // allocate per call. The split, the defaulted namespace
    // and both charset checks (including the lone-`..`
    // namespace refusal) are the owner's; no local copy of
    // any of them remains here. Its verdicts match the former
    // local split exactly, trailing colon included: `foo:`
    // is refused as the invalid path `foo:` instead of an
    // empty path, and both spellings are an absent slot.
    let (namespace, path) =
        horizon_core::identifier::Identifier::borrowed_parse_parts(&stack.item)?;
    // Borrowed parse is vanilla's, so it accepts degenerate
    // spellings (`minecraft:..`, `.:iron_helmet`, `a//b`) that
    // no Bedrock registry resolves -- the segment rule
    // `Identifier::parse_namespaced` owns for a fully qualified
    // Bedrock id, applied here to the borrowed parts (that
    // owner allocates and demands an explicit namespace, while
    // bare/defaulted spellings are present here). That rule
    // refuses a namespace or path segment ending in `.`, not
    // only a dot-only one: `minecraft:iron_helmet.` and
    // `my.mod.:iron_helmet` otherwise passed here while the
    // Bedrock gate refused them, so `set` stored them verbatim
    // and the sync-out held/armour fields carried a name the
    // Bedrock item registry cannot resolve (and which aliases
    // the undotted id where a trailing dot is stripped),
    // exactly what canonicalising bare gear exists to prevent;
    // mob-looting likewise judged them equippable loot.
    // Dotted/slashed real ids (`my.mod:dir/item.v2`) are
    // unaffected: no segment of theirs ends in `.`.
    // The rest of that same segment rule applies too, not
    // only its trailing-dot half: a Windows-device stem
    // (`minecraft:con`, `aux:iron_helmet`, `dir/aux.txt`)
    // or a segment over the 255-byte component limit
    // cannot name a pack file/folder on a Bedrock platform
    // either, so `parse_namespaced` refuses them while
    // this judge formerly stored them verbatim into the
    // sync-out held/armour fields (and mob-looting judged
    // them equippable loot). The device table stays with
    // its owner (`level_id::is_windows_device_name`, the
    // table `parse_namespaced` itself consults); only the
    // borrowed-parts application is local, as above.
    // Near-miss stems (`console`, `com10`, `auxiliary`)
    // are no device name and stay equipped.
    let degenerate = |segment: &str| {
        segment.is_empty()
            || segment.ends_with('.')
            || segment.len() > 255
            // The owner judges the stem before the first
            // `.`, and a segment reaching here already
            // passed the borrowed parse's identifier
            // charset (`[a-z0-9_.-]`, plus `/` between path
            // segments), so the table's `$`-suffixed names
            // (`conin$`/`conout$`/`clock$`) and superscript
            // ports can never occur in it: the only
            // reachable device stems are the 3-byte
            // `con`/`prn`/`aux`/`nul` and the 4-byte
            // `com<digit>`/`lpt<digit>`. A stem of any
            // other length (`stone`, `saddle`,
            // `abcdef.txt`, `iron_helmet`) therefore
            // cannot be a device name: skip that owner's
            // trim/rsplit/table scan on the hot
            // `get`/`is_present` path instead of running
            // it for every segment of at most 7 bytes or
            // with a dot in its first 8, as the former
            // gate did. A 3/4-byte stem still goes through
            // the owner verbatim, however long its
            // extension (`con.<100 bytes>` stays absent):
            // it is exactly a dotless 3/4-byte segment or
            // a `.` at byte 3 or 4, so no scan of the
            // segment (up to the 255-byte limit above) is
            // needed to find it, on top of the borrowed
            // parse's own scan of the same bytes. Even then
            // only a segment opening with a reachable device
            // stem's three bytes (`con`/`com`, `prn`, `aux`,
            // `nul`, `lpt` -- the `$`/superscript spellings
            // are already unreachable above) can be one, so
            // a short ordinary segment skips the owner's
            // scan too: not only one whose initial no stem
            // has (`egg`, `bow`, `egg.txt`, a `dir`/`map`
            // path piece), but also a device-initial
            // near-miss the former initial-only gate still
            // sent through that scan (`axe`, `cod`, `lava`,
            // `lead`, `cat.txt`, a foreign `air`). The
            // prefix match runs before the stem-shape test:
            // the former shape-first order paid that test
            // (the length match, the dot scan of a 3/4-byte
            // segment, and both indexed dot probes of a
            // longer one) for every segment, then the
            // prefix match on top for a short ordinary one
            // (`egg`), while the prefix match alone refuses
            // an ordinary segment of any length -- shorter
            // than a stem (`a`, `ab`) included -- before
            // the shape test is reached. Only a segment
            // actually opening with a device prefix pays
            // both tests, as a true device stem must and a
            // long near-miss (`console`, `compass`) did
            // not before; the owner still decides every
            // segment that reaches it, this only refuses
            // openings no reachable stem in its table has.
            || ({
                let bytes = segment.as_bytes();
                matches!(
                    bytes,
                    [b'c', b'o', b'n' | b'm', ..]
                        | [b'p', b'r', b'n', ..]
                        | [b'a', b'u', b'x', ..]
                        | [b'n', b'u', b'l', ..]
                        | [b'l', b'p', b't', ..]
                ) && ((matches!(bytes.len(), 3 | 4)
                    && !bytes.contains(&b'.'))
                    || bytes.get(3) == Some(&b'.')
                    || bytes.get(4) == Some(&b'.'))
            } && horizon_core::level_id::is_windows_device_name(segment))
    };
    // The common canonical id skips work whose verdict is
    // already known, and one namespace comparison decides
    // both skips: the two verdicts are mutually exclusive,
    // so the former pair of guards -- `== "minecraft"` for
    // the air verdict, then `!= "minecraft"` again for the
    // namespace segment check -- compared the namespace
    // twice on every present stack on the hot
    // `is_present`/`set` path. In the `minecraft` branch
    // only the air verdict runs (it needs no segment
    // check, none of the three air paths being degenerate,
    // and it is taken before the path scan instead of
    // after it), because `minecraft` itself is never a
    // degenerate segment (9 bytes, no dot, stem past the
    // device table). In the foreign branch only the
    // namespace is segment-checked, because a foreign
    // namespace's air is a real item there and takes no
    // air verdict. The path scan below runs either way.
    if namespace == "minecraft" {
        if matches!(path, "air" | "cave_air" | "void_air") {
            return None;
        }
    } else if degenerate(namespace) {
        return None;
    }
    // The path segments feed the same `degenerate` judge
    // either way; only the scan that finds their boundaries
    // differs by length. An ordinary item path is short
    // (`iron_chestplate`, `diamond_boots`), and there the
    // `split('/')` iterator's per-segment search setup
    // costs more than the segment checks themselves, so a
    // plain byte pass closes each segment at its `/` (an
    // ASCII byte, so both slice ends are char boundaries)
    // and hands it to the same judge. A long path keeps
    // the `split` form, whose memchr scan wins once there
    // are enough bytes to amortise that setup. The
    // verdicts are segment-for-segment identical: empty,
    // dot-ending, device and over-long segments refuse in
    // both, at the start, middle and end of the path.
    let degenerate_path = if path.len() <= 32 {
        let mut start = 0;
        let mut found = false;
        for (index, &byte) in path.as_bytes().iter().enumerate() {
            if byte == b'/' {
                if degenerate(&path[start..index]) {
                    found = true;
                    break;
                }
                start = index + 1;
            }
        }
        found || degenerate(&path[start..])
    } else {
        path.split('/').any(degenerate)
    };
    (!degenerate_path).then_some((namespace, path))
}

/// `stack` as an equipped slot stores it: `None` when absent
/// (see `present_parts`), else the stack with a bare or
/// defaulted-namespace id rewritten to its canonical
/// `namespace:path` holder identity. An already-namespaced
/// id (foreign namespaces included) is stored verbatim and
/// allocates nothing. The defaulted spellings are exactly
/// the ones `present_parts` validated with no namespace
/// (`path`, so the written id is exactly `path` long) or an
/// empty one (`:path`); testing that spelling directly --
/// a leading `:` or a written length equal to `path`'s,
/// both O(1) -- instead of scanning the id for a `:` the
/// parse above already located keeps the rewrite tied to
/// the id as written on the hot `set` path. An explicit
/// namespace is never either: it neither leads with `:`
/// nor fits in `path`'s length, as `namespace:` precedes it.
fn canonical_present_stack(mut stack: ItemStack) -> Option<ItemStack> {
    let canonical = {
        let (namespace, path) = present_parts(&stack)?;
        (stack.item.starts_with(':') || stack.item.len() == path.len())
            .then(|| {
                // The destination is the stack's `Arc<str>`,
                // so building a `String` first allocated
                // twice per rewrite -- the exact-capacity
                // string, then the `Arc` copy of it, freeing
                // the string -- on every bare Bedrock id the
                // production setters pass through `set`.
                // A short canonical id (the defaulted
                // `minecraft:` plus an ordinary path)
                // assembles in a stack buffer instead, so
                // only the `Arc` allocation itself remains;
                // a longer one keeps the exact-capacity
                // `String` build, where the buffer would
                // not hold it. `format!`'s write machinery
                // buys nothing for three known pieces either
                // way.
                let total = namespace.len() + 1 + path.len();
                if total <= 64 {
                    let mut buffer = [0u8; 64];
                    buffer[..namespace.len()]
                        .copy_from_slice(namespace.as_bytes());
                    buffer[namespace.len()] = b':';
                    buffer[namespace.len() + 1..total]
                        .copy_from_slice(path.as_bytes());
                    // Both pieces are `&str` slices and the
                    // separator is ASCII, so the assembled
                    // bytes are valid UTF-8 by construction.
                    std::sync::Arc::from(
                        std::str::from_utf8(&buffer[..total])
                            .expect("identifier parts are UTF-8"),
                    )
                } else {
                    let mut canonical =
                        String::with_capacity(total);
                    canonical.push_str(namespace);
                    canonical.push(':');
                    canonical.push_str(path);
                    canonical.into()
                }
            })
    };
    if let Some(canonical) = canonical {
        stack.item = canonical;
    }
    Some(stack)
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_compound_round_trips_and_omits_empty_slots() {
        let mut e = Equipment::default();
        assert!(e.write().is_none());
        let mut saddle = ItemStack::new("minecraft:saddle", 1);
        saddle.damage = 2;
        assert!(e.set(SADDLE, Some(saddle)));
        assert!(e.set(BODY, Some(ItemStack::new("minecraft:iron_horse_armor", 1))));
        assert!(!e.set(SLOT_COUNT, None));
        let tag = e.write().unwrap();
        assert!(tag.get("head").is_none() && tag.get("saddle").is_some());
        assert_eq!(Equipment::read(&tag), e);
        // Real gear still shows in Debug (canonicalising only
        // hides absent slots, it does not blank the type).
        assert!(format!("{e:?}").contains("minecraft:saddle"));
        assert_eq!(e.take_all().count(), 2);
        assert!(e.is_empty());
    }

    #[test]
    fn slot_names_round_trip_and_bedrock_index_names() {
        for (ordinal, name) in SLOT_NAMES.iter().enumerate() {
            assert_eq!(slot_name(ordinal), Some(*name));
            assert_eq!(slot_ordinal(name), Some(ordinal));
        }
        assert_eq!(slot_name(SLOT_COUNT), None);
        // Exact-name projection: canonical names pass through,
        // the namespaced spelling `slot_ordinal` accepts and
        // unknown names do not.
        assert_eq!(canonical_slot_name("head"), Some("head"));
        assert_eq!(canonical_slot_name("minecraft:head"), None);
        assert_eq!(canonical_slot_name("hotbar"), None);
        assert_eq!(slot_ordinal("minecraft:saddle"), Some(SADDLE));
        assert_eq!(slot_ordinal("minecraft:hotbar"), None);
        // Defaulted namespace resolves like the gear ids
        // `set` accepts; foreign/double-colon spellings do not.
        assert_eq!(slot_ordinal(":saddle"), Some(SADDLE));
        assert_eq!(slot_ordinal("foo:saddle"), None);
        assert_eq!(slot_ordinal("::saddle"), None);
        // First-byte dispatch edges: the one `m`-led bare
        // name falls back to itself, both prefixed spellings
        // of it resolve, and near-miss/empty prefixes do not.
        assert_eq!(slot_ordinal("minecraft:mainhand"), Some(MAINHAND));
        assert_eq!(slot_ordinal(":mainhand"), Some(MAINHAND));
        assert_eq!(slot_ordinal("minecraft::head"), None);
        assert_eq!(slot_ordinal("minecraf:head"), None);
        assert_eq!(slot_ordinal("m:head"), None);
        assert_eq!(slot_ordinal("minecraft:"), None);
        assert_eq!(slot_ordinal(":"), None);
        assert_eq!(slot_ordinal(""), None);
        assert_eq!(
            (0..=4).map(bedrock_equip_slot_name).collect::<Vec<_>>(),
            [Some("head"), Some("chest"), Some("legs"),
             Some("feet"), Some("offhand")]
        );
        assert_eq!(bedrock_equip_slot_name(5), None);
        // The inverse projection round-trips every Bedrock
        // index and rejects the slots Bedrock keeps outside
        // the equip layout (main hand, body, saddle).
        for index in 0..=4 {
            let ordinal = slot_ordinal(bedrock_equip_slot_name(index).unwrap());
            assert_eq!(ordinal.and_then(bedrock_equip_index), Some(index));
        }
        // `ARMOR` is the owner's Bedrock container order, not a
        // local table: each entry is the ordinal whose Bedrock
        // equip index is its position, head first.
        assert_eq!(ARMOR, [HEAD, CHEST, LEGS, FEET]);
        for (index, ordinal) in ARMOR.iter().enumerate() {
            assert_eq!(bedrock_equip_index(*ordinal), Some(index));
            assert_eq!(
                bedrock_equip_slot_name(index),
                slot_name(*ordinal)
            );
            // And it is the owner's inverse lookup itself,
            // not a local scan that could drift from it.
            assert_eq!(
                horizon_core::equipment_slot::EquipmentSlot::from_bedrock_armor_index(
                    index
                )
                .map(|slot| slot.ordinal()),
                Some(*ordinal)
            );
        }
        // The offhand sits right after the armour container.
        assert_eq!(bedrock_equip_index(OFFHAND), Some(ARMOR.len()));
        assert_eq!(bedrock_equip_index(MAINHAND), None);
        assert_eq!(bedrock_equip_index(BODY), None);
        assert_eq!(bedrock_equip_index(SADDLE), None);
        assert_eq!(bedrock_equip_index(SLOT_COUNT), None);
        // `getEquipmentSlotForItem`, Bedrock-harmonized: exact
        // armour/offhand equippable names keep their ordinal;
        // no component, mainhand/body/saddle, unknown and
        // namespaced spellings all fall back to the main hand
        // (body/saddle have no Bedrock mob equip home).
        for (name, ordinal) in [
            ("head", HEAD), ("chest", CHEST), ("legs", LEGS),
            ("feet", FEET), ("offhand", OFFHAND),
        ] {
            assert_eq!(bedrock_equippable_ordinal(Some(name)), ordinal);
        }
        for name in [
            None, Some("mainhand"), Some("body"), Some("saddle"),
            Some("hotbar"), Some("minecraft:head"), Some("HEAD"),
        ] {
            assert_eq!(bedrock_equippable_ordinal(name), MAINHAND);
        }
        // Regression for filtering on the slot itself
        // (`bedrock_armor_index`/offhand) instead of the
        // ordinal round-trip through `bedrock_equip_index`:
        // every slot name must agree with that projection --
        // its own ordinal exactly when Bedrock has an equip
        // index for it, the main hand otherwise.
        for (ordinal, name) in SLOT_NAMES.iter().enumerate() {
            let expected = if bedrock_equip_index(ordinal).is_some() {
                ordinal
            } else {
                MAINHAND
            };
            assert_eq!(
                bedrock_equippable_ordinal(Some(name)),
                expected,
                "{name}"
            );
        }
    }

    #[test]
    fn empty_stacks_are_absent_slots() {
        let mut e = Equipment::default();
        assert!(e.set(HEAD, Some(ItemStack::new("minecraft:air", 1))));
        assert!(e.set(CHEST, Some(ItemStack::new("minecraft:iron_chestplate", 0))));
        assert!(e.get(HEAD).is_none() && e.get(CHEST).is_none());
        // Bare/empty empty-spellings (the ids production
        // setters pass) are absent slots too, not gear.
        for empty in ["", "air", "cave_air", "void_air",
                      "minecraft:cave_air", "minecraft:void_air",
                      // Spellings `encode_items` omits via its
                      // identifier normalisation: empty path,
                      // defaulted-namespace air, no valid id.
                      // A foreign trailing colon (`foo:`) is
                      // absent too, exactly as the owner's
                      // borrowed parse refuses it.
                      ":", "minecraft:", "foo:", ":air", "not an id!"] {
            assert!(e.set(HEAD, Some(ItemStack::new(empty, 1))));
            assert!(e.get(HEAD).is_none(), "{empty:?} read as gear");
        }
        // A foreign namespace's air is a real item there,
        // stored verbatim (only a defaulted namespace is
        // rewritten, below).
        assert!(e.set(HEAD, Some(ItemStack::new("foo:air", 1))));
        assert_eq!(e.get(HEAD).map(|s| &*s.item), Some("foo:air"));
        // Bare/defaulted-namespace gear is stored under
        // Horizon's canonical holder identity, not the
        // spelling the Bedrock setter passed: the same
        // equipment as the namespaced spelling, and stable
        // through the codec (whose read canonicalises too),
        // so sync-out never hands the Bedrock held/armour
        // fields a bare name its item registry cannot
        // resolve.
        for bare in ["iron_helmet", ":iron_helmet"] {
            assert!(e.set(HEAD, Some(ItemStack::new(bare, 1))));
            assert_eq!(
                e.get(HEAD).map(|s| &*s.item),
                Some("minecraft:iron_helmet"),
                "{bare:?} stored verbatim"
            );
        }
        let mut canonical = Equipment::default();
        assert!(canonical.set(
            HEAD,
            Some(ItemStack::new("minecraft:iron_helmet", 1))
        ));
        assert_eq!(e, canonical);
        assert_eq!(Equipment::read(&e.write().unwrap()), e);
        // The array constructor stores through the same
        // canonicalisation, not a second filter.
        // Sized/placed from the slot owner (`SLOT_COUNT`/
        // `MAINHAND`), not a restated eight-cell array with
        // the sword assumed to sit at ordinal 0.
        let mut bare_slots: [Option<ItemStack>; SLOT_COUNT] =
            std::array::from_fn(|_| None);
        bare_slots[MAINHAND] = Some(ItemStack::new("iron_sword", 1));
        let from_bare = Equipment::from(bare_slots);
        assert_eq!(
            from_bare.get(MAINHAND).map(|s| &*s.item),
            Some("minecraft:iron_sword")
        );
        // The exported judge itself, as mob-looting reads it:
        // every EMPTY spelling above is absent, real gear is not.
        for empty in ["air", "minecraft:cave_air", "minecraft:void_air"] {
            assert!(!is_present(&ItemStack::new(empty, 3)), "{empty}");
        }
        assert!(!is_present(&ItemStack::new("minecraft:iron_helmet", 0)));
        assert!(is_present(&ItemStack::new("minecraft:iron_helmet", 1)));
        // The allocation-free `is_present` keeps `identifier`'s
        // exact verdicts: uppercase, a second colon, or the
        // lone `..` namespace vanilla refuses is no valid
        // identifier (absent), while a path merely starting
        // with `air/` is a real item.
        for invalid in [
            "MINECRAFT:air", "minecraft:AIR", "foo:bar:baz",
            "..:iron_helmet", "..:air",
        ] {
            assert!(e.set(HEAD, Some(ItemStack::new(invalid, 1))));
            assert!(e.get(HEAD).is_none(), "{invalid:?} read as gear");
        }
        assert!(e.set(HEAD, Some(ItemStack::new("minecraft:air/extra", 1))));
        assert!(e.get(HEAD).is_some());
        // Degenerate spellings vanilla's identifier parse
        // accepts but no Bedrock registry resolves are absent
        // too, bare or namespaced: storing one would hand the
        // sync-out held/armour fields an unresolvable name.
        for degenerate in [
            "..", ".", "/", "minecraft:..", ".:iron_helmet",
            "...:iron_helmet", "minecraft:a//b",
            "minecraft:a/./b", "minecraft:/iron_helmet",
            "minecraft:iron_helmet/",
            // A segment merely ending in `.` is refused by
            // the Bedrock gate too, not only a dot-only one:
            // bare, namespaced, in the namespace, and in a
            // middle path segment alike.
            "iron_helmet.", "minecraft:iron_helmet.",
            "my.mod.:iron_helmet", "minecraft:dir./iron_helmet",
            // The rest of the Bedrock segment rule: a
            // Windows-device stem, bare, namespaced, in
            // the namespace (with an extension), and in a
            // middle path segment alike.
            "con", "minecraft:con", "aux:iron_helmet",
            "con.txt:iron_helmet", "minecraft:dir/aux.txt",
            "minecraft:com1", "minecraft:lpt9",
        ] {
            assert!(e.set(HEAD, Some(ItemStack::new(degenerate, 1))));
            assert!(e.get(HEAD).is_none(), "{degenerate:?} read as gear");
            assert!(!is_present(&ItemStack::new(degenerate, 1)));
        }
        // Dotted/slashed real ids stay equipped, as do
        // near-miss device stems.
        assert!(is_present(&ItemStack::new("my.mod:dir/item.v2", 1)));
        for near_miss in [
            "minecraft:console", "minecraft:com10",
            "minecraft:auxiliary", "console:iron_helmet",
            // Long-stem spellings the device-scan shortcut
            // skips, and short stems it must not wave
            // through: `conout`/`clock` without the `$`
            // the identifier charset refuses are ordinary
            // ids, while a device stem keeps refusing
            // however long its extension runs.
            "minecraft:console.txt", "minecraft:conout",
            "minecraft:clock",
        ] {
            assert!(is_present(&ItemStack::new(near_miss, 1)), "{near_miss}");
        }
        // The exact-stem device gate keeps the device
        // verdict at its stem-length boundary: only a
        // 3/4-byte stem can be a reachable device name
        // (the `$`/superscript table entries cannot pass
        // the identifier charset), so 5/6-byte dotless
        // stems and 5+-byte stems with an extension stay
        // equipped without consulting the owner, while
        // every 3/4-byte device stem -- dotless, with a
        // short or long extension, in the namespace, and
        // the zero-numbered ports included -- is still
        // absent, as is minecraft air judged ahead of
        // the path segment scan.
        for present in [
            "minecraft:stone",
            "minecraft:saddle",
            "minecraft:abcdef.txt",
            "minecraft:abcdefg.txt",
            "minecraft:abcdefgh.txt",
            "minecraft:abcdefgh",
            "abcdefg.txt:iron_helmet",
            "abcdefgh.txt:iron_helmet",
            "minecraft:ab.cd",
            "minecraft:conin",
        ] {
            assert!(is_present(&ItemStack::new(present, 1)), "{present}");
        }
        for absent in [
            "minecraft:con.txt",
            "minecraft:com1.txt",
            "minecraft:prn",
            "minecraft:nul.x",
            "minecraft:com0",
            "minecraft:lpt0.x",
            "nul:iron_helmet",
            "minecraft:air",
            "minecraft:cave_air",
            "minecraft:void_air",
        ] {
            assert!(!is_present(&ItemStack::new(absent, 1)), "{absent}");
            assert!(e.set(HEAD, Some(ItemStack::new(absent, 1))));
            assert!(e.get(HEAD).is_none(), "{absent} stored as gear");
        }
        for device in [
            format!("minecraft:con.{}", "a".repeat(100)),
            format!("minecraft:com1.{}", "a".repeat(100)),
            format!("aux.{}.x:iron_helmet", "a".repeat(100)),
        ] {
            assert!(
                !is_present(&ItemStack::new(&device, 1)),
                "{device} read as gear"
            );
            assert!(e.set(HEAD, Some(ItemStack::new(&device, 1))));
            assert!(e.get(HEAD).is_none(), "{device} stored as gear");
        }
        // A segment over the 255-byte component limit is
        // absent in either part (bare path included);
        // exactly 255 still equips.
        let longest = "a".repeat(255);
        let overlong = "a".repeat(256);
        assert!(is_present(&ItemStack::new(
            &format!("minecraft:{longest}"),
            1
        )));
        assert!(is_present(&ItemStack::new(
            &format!("{longest}:iron_helmet"),
            1
        )));
        for degenerate in [
            overlong.clone(),
            format!("minecraft:{overlong}"),
            format!("{overlong}:iron_helmet"),
            format!("minecraft:dir/{overlong}"),
        ] {
            assert!(
                !is_present(&ItemStack::new(&degenerate, 1)),
                "{degenerate} read as gear"
            );
            assert!(e.set(HEAD, Some(ItemStack::new(&degenerate, 1))));
            assert!(e.get(HEAD).is_none(), "{degenerate} stored as gear");
        }
        assert!(e.set(HEAD, None));
        assert!(e.is_empty() && e.write().is_none());
        // Injected past `set` via IndexMut: still not written,
        // counted, or handed back as a phantom drop.
        e[HEAD] = Some(ItemStack::new("minecraft:air", 0));
        assert!(e.is_empty() && e.write().is_none());
        // Every read path canonicalises the phantom slot, not
        // just `get`: indexing, borrowing and consuming alike.
        assert!(e[HEAD].is_none());
        // Debug too: the phantom slot logs as absent, exactly
        // like a default (empty) equipment.
        assert_eq!(format!("{e:?}"), format!("{:?}", Equipment::default()));
        assert!(e.iter().all(|slot| slot.is_none()));
        assert_eq!(e.clone().into_iter().filter(Option::is_some).count(), 0);
        assert_eq!(e.take_all().count(), 0);
        // Owned exits canonicalise like `set`/`write` do: gear
        // injected past `set` under a bare or defaulted-namespace
        // spelling drops/consumes under its canonical holder
        // identity, not a bare name the Bedrock item registry
        // cannot resolve.
        e[HEAD] = Some(ItemStack::new("iron_helmet", 1));
        assert_eq!(
            e.take_all().next().map(|s| s.item.to_string()),
            Some("minecraft:iron_helmet".to_string())
        );
        e[MAINHAND] = Some(ItemStack::new(":iron_sword", 1));
        assert_eq!(
            e.into_iter()
                .nth(MAINHAND)
                .flatten()
                .map(|s| s.item.to_string()),
            Some("minecraft:iron_sword".to_string())
        );
        // Equality and Debug canonicalise the same injected
        // spellings the owned exits do: bare/defaulted gear
        // injected past `set` is the same equipped stack as
        // the canonical spelling `set` stores, so it compares
        // (and logs) equal to it instead of splitting two
        // equipments whose `write`/`take_all` are identical.
        for bare in ["iron_helmet", ":iron_helmet"] {
            let mut injected = Equipment::default();
            injected[HEAD] = Some(ItemStack::new(bare, 1));
            assert_eq!(injected, canonical, "{bare:?} unequal");
            assert_eq!(
                format!("{injected:?}"),
                format!("{canonical:?}"),
                "{bare:?} logged verbatim"
            );
        }
        // `write` encodes that same canonical form, not the
        // raw injected cell: the item codec elides a filled
        // map's empty `map_decorations` prototype patch only
        // under the exact canonical id, so encoding the bare
        // spelling verbatim saved a patch the canonical
        // spelling drops -- equal equipments, different
        // compounds, and the bare one read back patched.
        for bare in ["filled_map", ":filled_map"] {
            let mut map = ItemStack::new(bare, 1);
            map.data_mut().other.push((
                "minecraft:map_decorations".into(),
                Tag::compound([]),
            ));
            let mut injected = Equipment::default();
            injected[MAINHAND] = Some(map);
            let mut canonical_map =
                ItemStack::new("minecraft:filled_map", 1);
            canonical_map.data_mut().other.push((
                "minecraft:map_decorations".into(),
                Tag::compound([]),
            ));
            let mut canonical_map_eq = Equipment::default();
            assert!(canonical_map_eq.set(MAINHAND, Some(canonical_map)));
            assert_eq!(injected, canonical_map_eq, "{bare:?} unequal");
            assert_eq!(
                injected.write(),
                canonical_map_eq.write(),
                "{bare:?} saved a different compound"
            );
            assert!(
                injected
                    .write()
                    .unwrap()
                    .get("mainhand")
                    .unwrap()
                    .get("components")
                    .is_none(),
                "{bare:?} kept the elided prototype patch"
            );
        }
        // take_all empties eagerly: discarding its iterator
        // unconsumed still strips every slot (a lazy iterator
        // would leave the gear in place), and a partly consumed
        // one leaves nothing behind either.
        let mut stripped = Equipment::default();
        assert!(stripped.set(HEAD, Some(ItemStack::new("minecraft:iron_helmet", 1))));
        assert!(stripped.set(SADDLE, Some(ItemStack::new("minecraft:saddle", 1))));
        drop(stripped.take_all());
        assert!(stripped.is_empty() && stripped.write().is_none());
        assert!(stripped.set(HEAD, Some(ItemStack::new("minecraft:iron_helmet", 1))));
        assert!(stripped.set(SADDLE, Some(ItemStack::new("minecraft:saddle", 1))));
        assert_eq!(stripped.take_all().next().map(|s| s.count), Some(1));
        assert!(stripped.is_empty());
        let mut air_slots: [Option<ItemStack>; SLOT_COUNT] =
            std::array::from_fn(|_| None);
        air_slots[MAINHAND] =
            Some(ItemStack::new("minecraft:air", 1));
        let from = Equipment::from(air_slots);
        assert!(from.is_empty());
    }

    #[test]
    fn store_and_iter_mut_are_exercised_and_set_preserves_the_stack() {
        // `store` writes the compound under `equipment` and
        // removes a stale one once nothing is equipped, exactly
        // as `write`'s None contract requires of the save shape.
        let mut e = Equipment::default();
        let mut helmet = ItemStack::new("iron_helmet", 1);
        helmet.damage = 7;
        assert!(e.set(HEAD, Some(helmet)));
        // Canonicalising the bare Bedrock id rewrites only the
        // id: count and damage ride through untouched, so the
        // sync-out armour field names the same worn stack.
        let worn = e.get(HEAD).unwrap();
        assert_eq!(&*worn.item, "minecraft:iron_helmet");
        assert_eq!((worn.count, worn.damage), (1, 7));
        // A foreign namespace's cave air is a real item there,
        // like its air above; only the defaulted/minecraft
        // spellings are absent slots.
        assert!(is_present(&ItemStack::new("foo:cave_air", 1)));
        // Out-of-range access neither reads nor disturbs a slot.
        assert!(e.get(SLOT_COUNT).is_none());
        assert!(!e.set(SLOT_COUNT, Some(ItemStack::new("minecraft:stone", 1))));
        assert_eq!(e.get(HEAD).map(|s| s.damage), Some(7));
        let mut entity = Compound::new();
        e.store(&mut entity);
        let saved = Tag::Compound(entity.clone());
        assert_eq!(
            Equipment::read(saved.get("equipment").unwrap()),
            e
        );
        assert!(e.set(HEAD, None));
        e.store(&mut entity);
        assert!(Tag::Compound(entity).get("equipment").is_none());
        // `iter_mut` is a raw injection point like `IndexMut`:
        // a phantom injected through it is still an absent slot
        // on every canonicalised read, and real gear injected
        // through it is equipped.
        *e.iter_mut().nth(HEAD).unwrap() =
            Some(ItemStack::new("minecraft:air", 0));
        assert!(e.get(HEAD).is_none() && e.is_empty());
        *e.iter_mut().nth(HEAD).unwrap() =
            Some(ItemStack::new("minecraft:iron_helmet", 1));
        assert_eq!(
            e.get(HEAD).map(|s| &*s.item),
            Some("minecraft:iron_helmet")
        );
        // The codec read canonicalises a bare saved id the same
        // way `set` does, so a summoned/command save naming
        // `iron_helmet` equips the canonical holder identity.
        let bare = Tag::compound([(
            "head",
            Tag::compound([(
                "id",
                Tag::String("iron_helmet".into()),
            )]),
        )]);
        assert_eq!(
            Equipment::read(&bare).get(HEAD).map(|s| &*s.item),
            Some("minecraft:iron_helmet")
        );
    }

    #[test]
    fn read_rejects_corrupt_saved_slots_instead_of_fabricating_gear() {
        let slot = |count: Tag| {
            Tag::compound([(
                "head",
                Tag::compound([
                    ("id", Tag::String("minecraft:iron_helmet".into())),
                    ("count", count),
                ]),
            )])
        };
        // Out-of-range / non-numeric saved counts are a corrupt or
        // emptied slot, not a helmet of count 1.
        for bad in [Tag::Int(0), Tag::Int(100), Tag::String("1".into())] {
            assert!(Equipment::read(&slot(bad)).is_empty());
        }
        // Non-compound components likewise reject the slot.
        let bad_components = Tag::compound([(
            "head",
            Tag::compound([
                ("id", Tag::String("minecraft:iron_helmet".into())),
                ("components", Tag::Int(1)),
            ]),
        )]);
        assert!(Equipment::read(&bad_components).is_empty());
        // A valid saved slot still reads (missing count defaults 1).
        let ok = Equipment::read(&slot(Tag::Int(1)));
        assert_eq!(ok.get(HEAD).map(|s| s.count), Some(1));
        // A runtime stack above the saved-count ceiling (a
        // piglin's nuggets) keeps its full count in the slot,
        // but `write` saturates the saved form at 99 so the
        // strict reader does not drop the gear entirely.
        let mut over = Equipment::default();
        assert!(over.set(
            OFFHAND,
            Some(ItemStack::new("minecraft:gold_nugget", 128))
        ));
        assert_eq!(over.get(OFFHAND).map(|s| s.count), Some(128));
        let back = Equipment::read(&over.write().unwrap());
        assert_eq!(back.get(OFFHAND).map(|s| s.count), Some(99));
        assert_eq!(
            back.get(OFFHAND).map(|s| &*s.item),
            Some("minecraft:gold_nugget")
        );
        // Damage past the saved int's ceiling saturates the
        // same way instead of wrapping negative and reading
        // back undamaged; the runtime stack keeps its value.
        let mut worn_out = Equipment::default();
        let mut helmet = ItemStack::new("minecraft:iron_helmet", 1);
        helmet.damage = u32::MAX;
        assert!(worn_out.set(HEAD, Some(helmet)));
        let back = Equipment::read(&worn_out.write().unwrap());
        assert_eq!(
            back.get(HEAD).map(|s| s.damage),
            Some(i32::MAX as u32)
        );
        assert_eq!(worn_out.get(HEAD).map(|s| s.damage), Some(u32::MAX));
        // A runtime stack carrying a component the strict
        // reader refuses (an invalid consume-effect list)
        // likewise survives `write`/`read` instead of the
        // whole slot vanishing: only the refused component
        // is stripped, id/count/damage and the rest of the
        // patch (here a custom name) ride through, and the
        // runtime stack keeps its component untouched.
        let mut patched = Equipment::default();
        let mut helmet = ItemStack::new("minecraft:iron_helmet", 1);
        helmet.damage = 7;
        // Pushed past `set_other` (which refuses the invalid
        // payload itself), as a leniently decoded runtime
        // stack can carry it in the preserved patch.
        helmet.data_mut().other.push((
            "minecraft:consumable".into(),
            Tag::compound([(
                "on_consume_effects",
                Tag::List(vec![Tag::compound([])]),
            )]),
        ));
        helmet.data_mut().set_other(
            "minecraft:item_name",
            Some(Tag::String("Keepsake".into())),
        );
        assert!(patched.set(HEAD, Some(helmet)));
        let written = patched.write().unwrap();
        let components = written
            .get("head")
            .and_then(|head| head.get("components"))
            .unwrap();
        assert!(components.get("minecraft:consumable").is_none());
        assert!(components.get("minecraft:item_name").is_some());
        let back = Equipment::read(&written);
        let worn = back.get(HEAD).unwrap();
        assert_eq!(&*worn.item, "minecraft:iron_helmet");
        assert_eq!((worn.count, worn.damage), (1, 7));
        assert!(
            patched
                .get(HEAD)
                .unwrap()
                .data()
                .and_then(|d| d.other("minecraft:consumable"))
                .is_some()
        );
        // Only the refused key is stripped: a valid
        // death-protection patch beside the invalid
        // consumable one survives `write` (stripping every
        // strict-checked key at once lost it too), and the
        // slot still reads back.
        let mut guarded = Equipment::default();
        let mut helmet = ItemStack::new("minecraft:iron_helmet", 1);
        helmet.data_mut().other.push((
            "minecraft:consumable".into(),
            Tag::compound([(
                "on_consume_effects",
                Tag::List(vec![Tag::compound([])]),
            )]),
        ));
        helmet.data_mut().other.push((
            "minecraft:death_protection".into(),
            Tag::compound([(
                "death_effects",
                Tag::List(vec![Tag::compound([(
                    "type",
                    Tag::String("minecraft:clear_all_effects".into()),
                )])]),
            )]),
        ));
        assert!(guarded.set(HEAD, Some(helmet)));
        let written = guarded.write().unwrap();
        let components = written
            .get("head")
            .and_then(|head| head.get("components"))
            .unwrap();
        assert!(components.get("minecraft:consumable").is_none());
        assert!(components.get("minecraft:death_protection").is_some());
        assert!(Equipment::read(&written).get(HEAD).is_some());
        // Stripping the only component must not leave an
        // empty `components` compound behind: the repaired
        // save is the canonical bare-stack form, and the
        // gear still reads back.
        let mut only_bad = Equipment::default();
        let mut helmet = ItemStack::new("minecraft:iron_helmet", 1);
        helmet.data_mut().other.push((
            "minecraft:consumable".into(),
            Tag::compound([(
                "on_consume_effects",
                Tag::List(vec![Tag::compound([])]),
            )]),
        ));
        assert!(only_bad.set(HEAD, Some(helmet)));
        let written = only_bad.write().unwrap();
        assert!(match written
            .get("head")
            .and_then(|head| head.get("components"))
        {
            None => true,
            Some(Tag::Compound(components)) => !components.is_empty(),
            Some(_) => false,
        });
        let back = Equipment::read(&written);
        assert_eq!(
            back.get(HEAD).map(|s| (&*s.item, s.count, s.damage)),
            Some(("minecraft:iron_helmet", 1, 0))
        );
    }

    #[test]
    fn equality_is_canonical_and_absent_spellings_match() {
        // Regression for the clone-free `PartialEq`: the
        // borrowed-parts comparison must keep exactly the
        // canonical-form semantics the cloned comparison had.
        let mut canonical = Equipment::default();
        assert!(canonical.set(
            HEAD,
            Some(ItemStack::new("minecraft:iron_helmet", 1))
        ));
        // Identical raw cells (the fast path), and bare /
        // defaulted spellings injected past `set`.
        assert_eq!(canonical, canonical.clone());
        for bare in ["iron_helmet", ":iron_helmet"] {
            let mut injected = Equipment::default();
            injected[HEAD] = Some(ItemStack::new(bare, 1));
            assert_eq!(injected, canonical, "{bare:?}");
        }
        // Every absent spelling equals an empty slot and
        // every other absent spelling, whatever its count.
        for absent in [
            ItemStack::new("minecraft:air", 1),
            ItemStack::new("cave_air", 3),
            ItemStack::new("minecraft:iron_helmet", 0),
            ItemStack::new("not an id!", 1),
        ] {
            let mut injected = Equipment::default();
            injected[HEAD] = Some(absent);
            assert_eq!(injected, Equipment::default());
            assert_ne!(injected, canonical);
        }
        // A foreign namespace's air is present gear: unequal
        // to an empty slot and to the minecraft air spelling.
        let mut foreign = Equipment::default();
        foreign[HEAD] = Some(ItemStack::new("foo:air", 1));
        assert_ne!(foreign, Equipment::default());
        // Count, damage, components and slot placement all
        // still distinguish otherwise-identical gear.
        let mut counted = Equipment::default();
        assert!(counted.set(
            HEAD,
            Some(ItemStack::new("minecraft:iron_helmet", 2))
        ));
        assert_ne!(counted, canonical);
        let mut damaged = ItemStack::new("iron_helmet", 1);
        damaged.damage = 7;
        let mut worn = Equipment::default();
        worn[HEAD] = Some(damaged);
        assert_ne!(worn, canonical);
        let mut named = ItemStack::new("iron_helmet", 1);
        named.data_mut().set_other(
            "minecraft:item_name",
            Some(Tag::String("Keepsake".into())),
        );
        let mut keepsake = Equipment::default();
        keepsake[HEAD] = Some(named);
        assert_ne!(keepsake, canonical);
        let mut misplaced = Equipment::default();
        assert!(misplaced.set(
            CHEST,
            Some(ItemStack::new("minecraft:iron_helmet", 1))
        ));
        assert_ne!(misplaced, canonical);
    }

    #[test]
    fn debug_prints_the_exact_canonical_list_without_collecting() {
        // Regression for the allocation-free `Debug`: the
        // streamed `debug_list` view must print byte-for-byte
        // what the former collected `Vec` printed, in both
        // the compact and pretty forms, with absent slots as
        // `None` and gear under its canonical identity.
        let empty = Equipment::default();
        assert_eq!(
            format!("{empty:?}"),
            format!("Equipment([{}])", ["None"; SLOT_COUNT].join(", "))
        );
        let pretty = format!("{empty:#?}");
        assert!(
            pretty.starts_with("Equipment(\n    [\n        None,\n")
                && pretty.ends_with("    ],\n)"),
            "{pretty}"
        );
        assert_eq!(pretty.matches("        None,").count(), SLOT_COUNT);
        // One worn stack, injected under a bare spelling past
        // `set`: it logs canonical, in its own slot position,
        // and a phantom air slot beside it logs absent.
        let mut e = Equipment::default();
        let mut saddle = ItemStack::new("saddle", 1);
        saddle.damage = 2;
        e[SADDLE] = Some(saddle);
        e[HEAD] = Some(ItemStack::new("minecraft:air", 1));
        let mut cells = vec!["None".to_string(); SLOT_COUNT];
        cells[SADDLE] = "Some(ItemStack { item: \"minecraft:saddle\", \
                         count: 1, damage: 2, extra: None })"
            .to_string();
        assert_eq!(
            format!("{e:?}"),
            format!("Equipment([{}])", cells.join(", "))
        );
        // `take_all` over the fixed array keeps the eager,
        // slot-order, canonical contract the `Vec` form had:
        // discarding it unconsumed still strips the holder,
        // and consuming it yields only the present gear.
        drop(e.take_all());
        assert!(e.is_empty());
        e[SADDLE] = Some(ItemStack::new("saddle", 1));
        e[HEAD] = Some(ItemStack::new("minecraft:air", 1));
        assert_eq!(
            e.take_all().map(|s| s.item.to_string()).collect::<Vec<_>>(),
            ["minecraft:saddle"]
        );
        assert!(e.is_empty());
    }

    #[test]
    fn canonicalisation_rewrite_decision_is_exact_for_short_ids() {
        // Regression for the O(1) rewrite decision in
        // `canonical_present_stack` (leading `:` or written
        // length equal to the path's, replacing the `:` scan):
        // at the shortest lengths a bare or defaulted id must
        // still gain the canonical namespace, and an explicit
        // namespace -- foreign or minecraft -- must still be
        // stored verbatim, never rewritten or dropped.
        let mut e = Equipment::default();
        for (written, stored) in [
            ("a", "minecraft:a"),
            (":a", "minecraft:a"),
            ("x:a", "x:a"),
            ("minecraft:a", "minecraft:a"),
            ("dir/item.v2", "minecraft:dir/item.v2"),
            (":dir/item.v2", "minecraft:dir/item.v2"),
            ("my.mod:dir/item.v2", "my.mod:dir/item.v2"),
        ] {
            assert!(e.set(HEAD, Some(ItemStack::new(written, 1))));
            assert_eq!(
                e.get(HEAD).map(|s| &*s.item),
                Some(stored),
                "{written:?} stored wrong"
            );
        }
    }

    #[test]
    fn canonicalisation_is_exact_across_the_stack_buffer_boundary() {
        // Regression for assembling a short canonical id in
        // a stack buffer (one `Arc` allocation) instead of
        // building a `String` the `Arc` then copied (two):
        // the stored id must be byte-for-byte the canonical
        // spelling on both sides of the 64-byte buffer
        // boundary -- `minecraft:` plus a 54-byte path fills
        // it exactly, a 55-byte path falls back to the
        // `String` build -- for bare and defaulted spellings
        // alike, slashed paths included, and the rewrite
        // still touches only the id.
        let mut e = Equipment::default();
        for path in [
            "a".repeat(54),
            "a".repeat(55),
            format!("dir/{}", "a".repeat(50)),
            format!("dir/{}", "a".repeat(51)),
            "a".repeat(200),
        ] {
            for written in [path.clone(), format!(":{path}")] {
                let mut stack = ItemStack::new(&written, 3);
                stack.damage = 7;
                assert!(e.set(HEAD, Some(stack)));
                let worn = e.get(HEAD).unwrap();
                assert_eq!(
                    &*worn.item,
                    format!("minecraft:{path}"),
                    "{written:?} stored wrong"
                );
                assert_eq!((worn.count, worn.damage), (3, 7));
            }
        }
    }

    #[test]
    fn debug_borrows_canonical_slots_without_changing_the_printed_form() {
        // Regression for the clone-free `Debug` entry: a
        // canonical (or foreign-namespaced) stack prints
        // borrowed instead of deep-cloning through
        // `canonical_slot`, a bare/defaulted spelling of
        // the same stack still prints canonicalised, and
        // an absent spelling prints `None` -- byte-for-byte
        // the form the cloned entry printed, pretty form
        // included, damage and components riding through.
        let worn = |id: &str| {
            let mut stack = ItemStack::new(id, 1);
            stack.damage = 7;
            stack.data_mut().set_other(
                "minecraft:item_name",
                Some(Tag::String("Keepsake".into())),
            );
            stack
        };
        let mut canonical = Equipment::default();
        canonical[HEAD] = Some(worn("minecraft:iron_helmet"));
        canonical[CHEST] = Some(ItemStack::new("foo:air", 1));
        canonical[LEGS] = Some(ItemStack::new("minecraft:air", 1));
        let printed = format!("{canonical:?}");
        assert!(printed.contains("minecraft:iron_helmet"), "{printed}");
        assert!(printed.contains("foo:air"), "{printed}");
        for bare in ["iron_helmet", ":iron_helmet"] {
            let mut injected = Equipment::default();
            injected[HEAD] = Some(worn(bare));
            injected[CHEST] = Some(ItemStack::new("foo:air", 1));
            injected[LEGS] = Some(ItemStack::new(":air", 1));
            assert_eq!(format!("{injected:?}"), printed, "{bare:?}");
            assert_eq!(
                format!("{injected:#?}"),
                format!("{canonical:#?}"),
                "{bare:?} pretty"
            );
        }
    }

    #[test]
    fn validated_mask_never_vouches_for_an_injected_cell() {
        // Regression for the validated-slot mask `get`
        // trusts instead of re-parsing gear `set` already
        // validated: every raw injection over a validated
        // cell must drop that vouching, or `get` would hand
        // back the phantom/bare spelling the filter exists
        // to hide, and every validating store must restore
        // it without changing what `get` returns.
        let mut e = Equipment::default();
        assert!(e.set(
            HEAD,
            Some(ItemStack::new("minecraft:iron_helmet", 1))
        ));
        assert_eq!(
            e.get(HEAD).map(|s| &*s.item),
            Some("minecraft:iron_helmet")
        );
        assert_eq!(e.clone().get(HEAD).map(|s| s.count), Some(1));
        // Injected over the validated cell: phantom air is
        // absent again, and bare gear reads back raw (the
        // unvalidated filter path), not as the validated
        // canonical cell it replaced.
        e[HEAD] = Some(ItemStack::new("minecraft:air", 1));
        assert!(e.get(HEAD).is_none());
        e[HEAD] = Some(ItemStack::new("iron_helmet", 1));
        assert_eq!(e.get(HEAD).map(|s| &*s.item), Some("iron_helmet"));
        // A validating store over the injection clears and
        // revalidates: air stores absent, gear canonical.
        assert!(e.set(HEAD, Some(ItemStack::new("air", 1))));
        assert!(e.get(HEAD).is_none());
        assert!(e.set(HEAD, Some(ItemStack::new("iron_helmet", 1))));
        assert_eq!(
            e.get(HEAD).map(|s| &*s.item),
            Some("minecraft:iron_helmet")
        );
        // `iter_mut` exposes every cell, so it drops every
        // vouching: a phantom injected through it is
        // absent, and the untouched validated gear beside
        // it still reads present through the filter.
        assert!(e.set(
            CHEST,
            Some(ItemStack::new("minecraft:iron_chestplate", 1))
        ));
        *e.iter_mut().nth(CHEST).unwrap() =
            Some(ItemStack::new("minecraft:air", 1));
        assert!(e.get(CHEST).is_none());
        assert_eq!(
            e.get(HEAD).map(|s| &*s.item),
            Some("minecraft:iron_helmet")
        );
        // Out-of-range access neither vouches nor disturbs.
        assert!(e.get(SLOT_COUNT).is_none());
        assert!(!e.set(
            SLOT_COUNT,
            Some(ItemStack::new("minecraft:stone", 1))
        ));
        assert!(e.get(HEAD).is_some());
        // The other validating stores (`From`/`read`) vouch
        // for their canonical cells the same way, and an
        // injection over one of those is filtered again.
        let mut slots: [Option<ItemStack>; SLOT_COUNT] =
            std::array::from_fn(|_| None);
        slots[HEAD] = Some(ItemStack::new("iron_helmet", 1));
        let mut from = Equipment::from(slots);
        assert_eq!(
            from.get(HEAD).map(|s| &*s.item),
            Some("minecraft:iron_helmet")
        );
        from[HEAD] = Some(ItemStack::new("cave_air", 1));
        assert!(from.get(HEAD).is_none());
        let mut read = Equipment::read(&e.write().unwrap());
        assert_eq!(
            read.get(HEAD).map(|s| &*s.item),
            Some("minecraft:iron_helmet")
        );
        read[HEAD] = Some(ItemStack::new("void_air", 1));
        assert!(read.get(HEAD).is_none());
        // `take_all` leaves validated absent cells, and a
        // later injection into one is still filtered.
        assert_eq!(e.take_all().count(), 1);
        assert!(e.get(HEAD).is_none() && e.get(CHEST).is_none());
        e[HEAD] = Some(ItemStack::new("minecraft:air", 1));
        assert!(e.get(HEAD).is_none());
        // The device-stem initial gate in `present_parts`:
        // a short segment whose initial no device stem has
        // stays equipped without consulting the owner,
        // while every device initial still reaches it and
        // is refused, extension and namespace included.
        for present in [
            "minecraft:egg",
            "minecraft:bow",
            "minecraft:map",
            "minecraft:egg.txt",
            "minecraft:dir/egg",
            "egg:iron_helmet",
            "bow.txt:iron_helmet",
        ] {
            assert!(is_present(&ItemStack::new(present, 1)), "{present}");
        }
        for absent in [
            "minecraft:aux.txt",
            "minecraft:con.txt",
            "minecraft:lpt1.txt",
            "minecraft:nul.txt",
            "minecraft:prn.txt",
            "aux.txt:iron_helmet",
            "minecraft:dir/con.txt",
        ] {
            assert!(!is_present(&ItemStack::new(absent, 1)), "{absent}");
            assert!(e.set(HEAD, Some(ItemStack::new(absent, 1))));
            assert!(e.get(HEAD).is_none(), "{absent} stored as gear");
        }
    }

    #[test]
    fn validated_mask_equality_and_debug_keep_canonical_semantics() {
        // Regression for `PartialEq`/`Debug` reading the
        // validated mask (and `Default` vouching for its
        // absent cells) instead of re-parsing a validated
        // spelling: the shortcut is sound only while a
        // validated cell really is its canonical form and
        // an unvalidated side is still canonicalised, so
        // every pairing of the two must keep the semantics
        // the parsing comparison/printing had.
        let mut helmet = Equipment::default();
        assert!(helmet.set(
            HEAD,
            Some(ItemStack::new("minecraft:iron_helmet", 1))
        ));
        // Both validated, differing: gear vs other gear,
        // gear vs the absent default, and count alone.
        let mut chestplate = Equipment::default();
        assert!(chestplate.set(
            HEAD,
            Some(ItemStack::new("minecraft:iron_chestplate", 1))
        ));
        assert_ne!(helmet, chestplate);
        assert_ne!(helmet, Equipment::default());
        let mut counted = Equipment::default();
        assert!(counted.set(
            HEAD,
            Some(ItemStack::new("minecraft:iron_helmet", 2))
        ));
        assert_ne!(helmet, counted);
        // Both validated, same canonical form reached by
        // different stores (`set` bare vs `From` canonical,
        // and a slot cleared back to absent vs `Default`).
        let mut bare_set = Equipment::default();
        assert!(bare_set.set(
            HEAD,
            Some(ItemStack::new("iron_helmet", 1))
        ));
        assert_eq!(helmet, bare_set);
        let mut cleared = helmet.clone();
        assert!(cleared.set(HEAD, None));
        assert_eq!(cleared, Equipment::default());
        assert_eq!(
            format!("{cleared:?}"),
            format!("{:?}", Equipment::default())
        );
        // One side unvalidated: a bare spelling injected
        // past `set` still equals and logs as the validated
        // canonical gear, and an absent spelling injected
        // into the default still equals and logs as the
        // validated absent slot.
        let mut injected = Equipment::default();
        injected[HEAD] = Some(ItemStack::new("iron_helmet", 1));
        assert_eq!(injected, helmet);
        assert_eq!(format!("{injected:?}"), format!("{helmet:?}"));
        assert_eq!(
            format!("{injected:#?}"),
            format!("{helmet:#?}")
        );
        let mut phantom = Equipment::default();
        phantom[HEAD] = Some(ItemStack::new("minecraft:air", 1));
        assert_eq!(phantom, Equipment::default());
        assert_ne!(phantom, helmet);
        assert_eq!(
            format!("{phantom:?}"),
            format!("{:?}", Equipment::default())
        );
        // Injection over a validated cell drops its
        // vouching for equality and Debug too, not only
        // `get`: phantom air reads absent, bare gear reads
        // as its canonical form, neither as the validated
        // helmet they replaced.
        let mut overwritten = helmet.clone();
        overwritten[HEAD] =
            Some(ItemStack::new("minecraft:air", 1));
        assert_eq!(overwritten, Equipment::default());
        assert_eq!(
            format!("{overwritten:?}"),
            format!("{:?}", Equipment::default())
        );
        overwritten[HEAD] =
            Some(ItemStack::new("iron_sword", 1));
        let mut sword = Equipment::default();
        assert!(sword.set(
            HEAD,
            Some(ItemStack::new("minecraft:iron_sword", 1))
        ));
        assert_eq!(overwritten, sword);
        assert_ne!(overwritten, helmet);
        assert_eq!(format!("{overwritten:?}"), format!("{sword:?}"));
        // Both sides validated in every slot take the
        // direct array comparison/print instead of the
        // per-slot mask walk: it must still see every
        // slot, the last one included -- gear there alone
        // differs from the absent default, matches the
        // same gear stored the same way, and prints
        // exactly as the unvalidated spelling of it does,
        // pretty form included.
        let mut saddled = Equipment::default();
        assert!(saddled.set(
            SADDLE,
            Some(ItemStack::new("minecraft:saddle", 1))
        ));
        assert_ne!(saddled, Equipment::default());
        assert_eq!(saddled, saddled.clone());
        let mut saddled_bare = Equipment::default();
        saddled_bare[SADDLE] =
            Some(ItemStack::new("saddle", 1));
        assert_eq!(saddled, saddled_bare);
        assert_eq!(
            format!("{saddled:?}"),
            format!("{saddled_bare:?}")
        );
        assert_eq!(
            format!("{saddled:#?}"),
            format!("{saddled_bare:#?}")
        );
    }

    #[test]
    fn short_and_long_path_segment_scans_agree() {
        // Regression for the length-split segment scan in
        // `present_parts` (a plain byte pass closing each
        // segment at its `/` for a path of at most 32
        // bytes, the `split('/')` memchr form past that):
        // both scans feed the same degenerate judge, so a
        // refused segment must refuse at the start, middle
        // and end of the path on both sides of the
        // boundary, and an ordinary slashed/dotted path
        // must stay equipped on both.
        let mut e = Equipment::default();
        for absent in [
            // Short paths (manual scan).
            "minecraft:con/dir",
            "minecraft:dir/con",
            "minecraft:dir./item",
            "minecraft:dir//item",
            "minecraft:/item",
            "minecraft:item/",
            "minecraft:dir/aux.txt",
            // Exactly at the boundary: a 32-byte path.
            &format!("minecraft:{}/con", "a".repeat(28)),
            &format!("minecraft:{}.", "a".repeat(31)),
            // Long paths (split scan), one byte past it
            // and well past it.
            &format!("minecraft:{}/con", "a".repeat(29)),
            &format!("minecraft:{}.", "a".repeat(32)),
            &format!("minecraft:dir/{}/aux.txt", "a".repeat(40)),
            &format!("minecraft:dir//{}", "a".repeat(40)),
            &format!("minecraft:{}/", "a".repeat(40)),
        ] {
            assert!(
                !is_present(&ItemStack::new(absent, 1)),
                "{absent} read as gear"
            );
            assert!(e.set(HEAD, Some(ItemStack::new(absent, 1))));
            assert!(e.get(HEAD).is_none(), "{absent} stored as gear");
        }
        for present in [
            "minecraft:dir/item.v2",
            "minecraft:iron_chestplate",
            &format!("minecraft:{}", "a".repeat(32)),
            &format!("minecraft:{}", "a".repeat(33)),
            &format!("minecraft:{}/item.v2", "a".repeat(40)),
            &format!("minecraft:dir/{}/item", "a".repeat(40)),
        ] {
            assert!(
                is_present(&ItemStack::new(present, 1)),
                "{present} read as absent"
            );
            assert!(e.set(HEAD, Some(ItemStack::new(present, 1))));
            assert_eq!(
                e.get(HEAD).map(|s| &*s.item),
                Some(present),
                "{present} stored wrong"
            );
        }
    }

    #[test]
    fn device_prefix_gate_keeps_near_miss_and_device_verdicts() {
        // Regression for narrowing `present_parts`' device
        // gate from a device stem's initial to its three
        // opening bytes (`con`/`com`, `prn`, `aux`, `nul`,
        // `lpt`), and for running that prefix match before
        // the stem-shape test instead of after it: a short
        // device-initial near-miss no longer reaches the
        // owner's scan, but must stay equipped exactly as
        // before -- bare path, dotted path, foreign air,
        // namespace and middle path segment alike -- as
        // must a segment shorter than any stem (`a`, `ab`,
        // which the prefix match now refuses on length
        // alone) and a long device-prefix near-miss
        // (`console`, `compass`, `conduit`, which now pays
        // both gate tests), while every reachable device
        // stem still refuses in each of those positions.
        let mut e = Equipment::default();
        for present in [
            "minecraft:axe",
            "minecraft:cod",
            "minecraft:lava",
            "minecraft:lead",
            "minecraft:cat.txt",
            "minecraft:pig.txt",
            "minecraft:clo.txt",
            "minecraft:a",
            "minecraft:ab",
            "minecraft:console",
            "minecraft:compass",
            "minecraft:conduit",
            "foo:air",
            "axe:iron_helmet",
            "cod:iron_helmet",
            "ab:iron_helmet",
            "compass:iron_helmet",
            "minecraft:dir/axe",
            "minecraft:dir/cat.txt",
            "minecraft:dir/ab",
            "minecraft:dir/compass",
        ] {
            assert!(
                is_present(&ItemStack::new(present, 1)),
                "{present} read as absent"
            );
            assert!(e.set(HEAD, Some(ItemStack::new(present, 1))));
            assert_eq!(
                e.get(HEAD).map(|s| &*s.item),
                Some(present),
                "{present} stored wrong"
            );
        }
        for absent in [
            "minecraft:con",
            "minecraft:prn.txt",
            "minecraft:aux",
            "minecraft:nul.x",
            "minecraft:com1",
            "minecraft:com1.txt",
            "minecraft:lpt9",
            "minecraft:lpt0.txt",
            "con:iron_helmet",
            "com1:iron_helmet",
            "minecraft:dir/con",
            "minecraft:dir/aux.txt",
            "minecraft:dir/com1.txt",
        ] {
            assert!(
                !is_present(&ItemStack::new(absent, 1)),
                "{absent} read as gear"
            );
            assert!(e.set(HEAD, Some(ItemStack::new(absent, 1))));
            assert!(e.get(HEAD).is_none(), "{absent} stored as gear");
        }
    }

    #[test]
    fn one_namespace_comparison_keeps_both_branch_verdicts() {
        // Regression for deciding the air verdict and the
        // namespace segment check from one `minecraft`
        // comparison in `present_parts` (the former pair of
        // guards compared the namespace twice per present
        // stack): the branches are mutually exclusive, so
        // each must keep exactly its own verdict -- air is
        // absent only under the defaulted/`minecraft`
        // namespace, a degenerate namespace refuses only
        // foreign spellings, and the path segment scan
        // below the branch runs for both namespaces.
        let mut e = Equipment::default();
        // Minecraft branch: every air spelling absent,
        // ordinary gear present and stored canonical.
        for absent in [
            "air", ":air", "minecraft:air",
            "minecraft:cave_air", "minecraft:void_air",
        ] {
            assert!(
                !is_present(&ItemStack::new(absent, 1)),
                "{absent} read as gear"
            );
            assert!(e.set(HEAD, Some(ItemStack::new(absent, 1))));
            assert!(e.get(HEAD).is_none(), "{absent} stored as gear");
        }
        assert!(e.set(
            HEAD,
            Some(ItemStack::new("minecraft:iron_helmet", 1))
        ));
        assert_eq!(
            e.get(HEAD).map(|s| &*s.item),
            Some("minecraft:iron_helmet")
        );
        // Foreign branch: air is a real item there and is
        // stored verbatim, but a degenerate foreign
        // namespace (device stem, trailing dot) refuses
        // even an air path -- the segment check, not an
        // air verdict, is what refuses it.
        for present in ["foo:air", "foo:cave_air", "foo:void_air"] {
            assert!(
                is_present(&ItemStack::new(present, 1)),
                "{present} read as absent"
            );
            assert!(e.set(HEAD, Some(ItemStack::new(present, 1))));
            assert_eq!(
                e.get(HEAD).map(|s| &*s.item),
                Some(present),
                "{present} stored wrong"
            );
        }
        for absent in [
            "con:air",
            "aux.txt:air",
            "my.mod.:air",
            "con:iron_helmet",
            "my.mod.:iron_helmet",
        ] {
            assert!(
                !is_present(&ItemStack::new(absent, 1)),
                "{absent} read as gear"
            );
            assert!(e.set(HEAD, Some(ItemStack::new(absent, 1))));
            assert!(e.get(HEAD).is_none(), "{absent} stored as gear");
        }
        // The path scan runs under a foreign namespace
        // too: a degenerate path segment refuses there
        // exactly as under `minecraft`, and an ordinary
        // slashed/dotted foreign path stays equipped.
        for absent in [
            "foo:con",
            "foo:dir/aux.txt",
            "foo:iron_helmet.",
            "foo:dir//item",
        ] {
            assert!(
                !is_present(&ItemStack::new(absent, 1)),
                "{absent} read as gear"
            );
            assert!(e.set(HEAD, Some(ItemStack::new(absent, 1))));
            assert!(e.get(HEAD).is_none(), "{absent} stored as gear");
        }
        for present in ["foo:iron_helmet", "foo:dir/item.v2"] {
            assert!(
                is_present(&ItemStack::new(present, 1)),
                "{present} read as absent"
            );
            assert!(e.set(HEAD, Some(ItemStack::new(present, 1))));
            assert_eq!(
                e.get(HEAD).map(|s| &*s.item),
                Some(present),
                "{present} stored wrong"
            );
        }
    }

    #[test]
    fn validated_mask_views_and_write_keep_canonical_semantics() {
        // Regression for `is_empty`/`iter`/`Index` answering
        // a validated cell from the mask (as `get` already
        // did) instead of re-running `present`'s parse, and
        // for `write` borrowing a validated cell instead of
        // deep-cloning it through `canonical_slot`, cloning
        // only when the count/damage caps bite: every
        // pairing of validated and injected cells must keep
        // exactly the canonical semantics the parsing /
        // cloning forms had.
        let mut e = Equipment::default();
        assert!(e.is_empty() && e.iter().all(|slot| slot.is_none()));
        assert!(e[HEAD].is_none() && e.write().is_none());
        let mut helmet = ItemStack::new("iron_helmet", 1);
        helmet.damage = 7;
        helmet.data_mut().set_other(
            "minecraft:item_name",
            Some(Tag::String("Keepsake".into())),
        );
        assert!(e.set(HEAD, Some(helmet)));
        assert!(!e.is_empty());
        assert_eq!(
            e.iter().nth(HEAD).flatten().map(|s| &*s.item),
            Some("minecraft:iron_helmet")
        );
        assert_eq!(
            e[HEAD].as_ref().map(|s| &*s.item),
            Some("minecraft:iron_helmet")
        );
        // Borrowed validated write: id, damage and the
        // component patch all ride through the round trip.
        let back = Equipment::read(&e.write().unwrap());
        assert_eq!(back, e);
        // Injected over the validated cell, the mask no
        // longer vouches: phantom air is absent on every
        // view and in the compound, bare gear is present
        // raw on the borrowed views and canonical in the
        // compound, exactly as before the fast paths.
        e[HEAD] = Some(ItemStack::new("minecraft:air", 1));
        assert!(e.is_empty() && e[HEAD].is_none());
        assert!(e.iter().all(|slot| slot.is_none()));
        assert!(e.write().is_none());
        e[HEAD] = Some(ItemStack::new("iron_helmet", 1));
        assert!(!e.is_empty());
        assert_eq!(e[HEAD].as_ref().map(|s| &*s.item), Some("iron_helmet"));
        assert_eq!(
            e.iter().nth(HEAD).flatten().map(|s| &*s.item),
            Some("iron_helmet")
        );
        assert_eq!(
            Equipment::read(&e.write().unwrap())
                .get(HEAD)
                .map(|s| &*s.item),
            Some("minecraft:iron_helmet")
        );
        // The caps clone a borrowed validated cell only
        // when they bite, and the runtime stack is never
        // capped: count and damage past the saved ceilings
        // saturate in the compound alone, component patch
        // included, while an injected over-cap bare stack
        // (the owned form) caps and canonicalises alike.
        let mut over = ItemStack::new("minecraft:gold_nugget", 128);
        over.damage = u32::MAX;
        over.data_mut().set_other(
            "minecraft:item_name",
            Some(Tag::String("Keepsake".into())),
        );
        assert!(e.set(HEAD, Some(over)));
        let back = Equipment::read(&e.write().unwrap());
        let saved = back.get(HEAD).unwrap();
        assert_eq!((saved.count, saved.damage), (99, i32::MAX as u32));
        assert!(
            saved
                .data()
                .and_then(|d| d.other("minecraft:item_name"))
                .is_some()
        );
        let runtime = e.get(HEAD).unwrap();
        assert_eq!((runtime.count, runtime.damage), (128, u32::MAX));
        e[HEAD] = Some(ItemStack::new("gold_nugget", 128));
        let back = Equipment::read(&e.write().unwrap());
        assert_eq!(
            back.get(HEAD).map(|s| (&*s.item, s.count)),
            Some(("minecraft:gold_nugget", 99))
        );
    }

    #[test]
    fn validated_mask_owned_exits_keep_canonical_semantics() {
        // Regression for `take_all`/`IntoIterator` handing a
        // validated cell out as stored (see the mask on
        // `Equipment`) instead of re-running
        // `canonical_present_stack` on every slot: the
        // shortcut is sound only while a validated cell
        // really is its canonical form and an unvalidated
        // cell beside it is still canonicalised, so a
        // holder mixing both must drop/consume exactly what
        // the parsing exits did -- validated gear verbatim
        // (count/damage included), injected bare/defaulted
        // gear canonical, injected phantom air absent, in
        // slot order with positions kept.
        let mixed = || {
            let mut e = Equipment::default();
            let mut helmet = ItemStack::new("iron_helmet", 1);
            helmet.damage = 7;
            assert!(e.set(HEAD, Some(helmet)));
            e[CHEST] = Some(ItemStack::new(":iron_chestplate", 1));
            e[LEGS] = Some(ItemStack::new("minecraft:air", 1));
            assert!(e.set(
                FEET,
                Some(ItemStack::new("minecraft:iron_boots", 1))
            ));
            e
        };
        let mut stripped = mixed();
        let dropped: Vec<_> = stripped
            .take_all()
            .map(|s| (s.item.to_string(), s.count, s.damage))
            .collect();
        // Slot order is ordinal order, not HEAD-first:
        // sort by id so the assertion pins the set of
        // stacks and their fields, not ordinal numbering.
        let mut dropped = dropped;
        dropped.sort();
        assert_eq!(
            dropped,
            [
                ("minecraft:iron_boots".to_string(), 1, 0),
                ("minecraft:iron_chestplate".to_string(), 1, 0),
                ("minecraft:iron_helmet".to_string(), 1, 7),
            ]
        );
        assert!(stripped.is_empty());
        // Consuming keeps positions: the phantom legs slot
        // and every untouched slot read `None`, the mixed
        // validated/injected gear reads canonical in place.
        let consumed: Vec<_> = mixed()
            .into_iter()
            .map(|slot| slot.map(|s| s.item.to_string()))
            .collect();
        assert_eq!(consumed.len(), SLOT_COUNT);
        assert_eq!(
            consumed[HEAD].as_deref(),
            Some("minecraft:iron_helmet")
        );
        assert_eq!(
            consumed[CHEST].as_deref(),
            Some("minecraft:iron_chestplate")
        );
        assert_eq!(consumed[LEGS], None);
        assert_eq!(
            consumed[FEET].as_deref(),
            Some("minecraft:iron_boots")
        );
        // Validated absent cells leave absent on both
        // exits, and an injection over one is still
        // filtered/canonicalised, not vouched for.
        let mut e = Equipment::default();
        assert_eq!(e.take_all().count(), 0);
        assert!(
            Equipment::default()
                .into_iter()
                .all(|slot| slot.is_none())
        );
        e[HEAD] = Some(ItemStack::new("cave_air", 1));
        assert_eq!(e.take_all().count(), 0);
        e[HEAD] = Some(ItemStack::new("iron_helmet", 1));
        assert_eq!(
            e.into_iter()
                .nth(HEAD)
                .flatten()
                .map(|s| s.item.to_string()),
            Some("minecraft:iron_helmet".to_string())
        );
    }
}
