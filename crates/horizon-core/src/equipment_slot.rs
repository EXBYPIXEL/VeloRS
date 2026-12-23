//! Horizon's `EquipmentSlot`: the eight slots a living entity can hold or
//! wear, in `EquipmentSlot.VALUES` order. This is the single owner of the
//! slot names, ordinals and slot-group membership; Bedrock-side code maps
//! onto it instead of keeping its own slot tables.
//!
//! Live production reach (output-affecting, not test-only):
//! `src/entities.rs` `apply_back` resolves each Bedrock armour cell
//! through `from_bedrock_armor_index`/`ordinal` to sync worn items
//! into the Bedrock mob's `armor` fields; `horizon-world::loot`
//! walks `ALL` with `in_group`/`name` for enchantment levels and
//! equipment-drop chances; `horizon-items::equipment` derives its
//! slot names/ordinals from `NAMES`/`ordinal` for the server's
//! equip-slot naming and `/item armor.<name>` resolution;
//! `horizon-gameplay::mob_looting` takes `limit` items when a mob
//! equips picked-up loot (its local armour/hand ternary deleted);
//! `src/inventory.rs` `armor_info` resolves each armour piece's
//! Bedrock cell through `bedrock_armor_index` (its local helmet 0 /
//! chestplate 1 / leggings 2 / boots 3 table deleted), feeding
//! `equip_slot`, worn-armour points and enchantability checks;
//! `horizon-command` validates attribute-modifier/item-predicate
//! slot groups against `EquipmentSlot::GROUP_NAMES`; and
//! `src/commands.rs` `hasitem_matches` names each stack's Bedrock
//! `hasitem=` location through `bedrock_location_name` (its local
//! head/chest/legs/feet location table deleted), and
//! `horizon-command::packrat` validates a `hasitem=` `location=`
//! value through `from_bedrock_location_name` (its restated
//! eight-location table deleted; only the aggregate locations that
//! name no single slot stay listed there). Also live:
//! `horizon-world::inventory_tick` walks `ALL` (skipping the main
//! hand, armour cells via `bedrock_armor_index`) for per-slot item
//! ticks; `horizon-world::player_inventory` resolves menu indices
//! through `from_inventory_slot` and lists `ALL` entries;
//! `horizon-world::player_equipment::bedrock_cell` maps armour
//! slots through `bedrock_armor_index`; `horizon-command::item`
//! validates slot names against `NAMES` (and groups against
//! `GROUP_NAMES`); `horizon-client-lib::mobs` projects its slot
//! enum onto this type for `is_armor`/`name`/`in_group`.
//!
//! Surface audit (grep of `src/` + `crates/` outside this file):
//! every other `pub` surface has a direct external production
//! caller -- `ALL`/`from_inventory_slot` (horizon-world
//! inventory/loot), `NAMES`/`ordinal`/`from_ordinal`/`from_name`
//! (horizon-items equipment projections), `name`/`in_group`/
//! `is_armor`/`limit` (loot, mob-looting, client-lib equip),
//! `GROUP_NAMES` (horizon-command/client-core validation),
//! `bedrock_armor_index` (`src/inventory.rs` armour resolution,
//! horizon-world player-equipment, horizon-items projections),
//! `from_bedrock_armor_index` (`src/entities.rs` armour sync,
//! `src/commands.rs` hasitem naming, horizon-items),
//! `bedrock_location_name` (`src/commands.rs` hasitem naming) and
//! `from_bedrock_location_name` (horizon-command packrat hasitem
//! validation) -- so none is demotable from this file alone:
//! each demotion would break a named non-test caller outside
//! this crate (compile-enforced by that caller, not by a
//! `cfg(test)`/private marker here). The one exception is
//! `inventory_slot`: its only external caller is
//! `src/horizon_adapter.rs::bedrock_equipment_inventory_slot`,
//! itself called only from that file's tests; its production
//! reach is internal, through `from_inventory_slot`. Demoting it
//! (`pub(crate)`/`cfg(test)`) would break that wrapper's non-test
//! compilation, so it stays `pub` until the wrapper is
//! demoted/removed by its owner -- do not count `inventory_slot`
//! itself as externally live.
//!
//! Remaining duplicates outside this file (not deletable from
//! here; their owners must fold them onto this module):
//! `horizon-command::codec` restates the eleven group names as a
//! match pattern instead of validating against `GROUP_NAMES`;
//! `horizon-command::args::slot_ranges`/`bedrock_slot` restate the
//! `weapon.*`/`armor.*`/`saddle` Bedrock slot spellings (the
//! `slot.`-stripped forms of `bedrock_location_name`);
//! `horizon-world::loot::slot_range_equipment` restates the same
//! ranges as slot-name lists; and `horizon-world::datafix`
//! (`schema`/`fixes_b`) restates `NAMES` order for the equipment
//! compound fields; `src/commands.rs` `hasitem_matches`
//! restates `"slot.weapon.offhand"` as a literal in its
//! no-location filter instead of naming
//! `OffHand.bedrock_location_name()` as it does when building
//! the stack list; and `src/inventory.rs::slot_index` restates
//! `"weapon.mainhand"`/`"weapon.offhand"` (the `slot.`-stripped
//! hand locations) as literals, though its `armor.<name>` arm
//! already resolves through the slot-name owner. Until those fold, "single owner" above means
//! the canonical table lives here, not that no copy exists.
//! One further blocker is not a duplicate but a gap in a
//! consumer: `horizon-command::args::bedrock_slot` accepts the
//! `slot.weapon.*`/`slot.armor.*` types (body included) but not
//! `slot.saddle` -- its test pins `slot.saddle` as `Unsupported`
//! -- so this module's saddle location spelling reaches
//! `hasitem=` validation (via `from_bedrock_location_name`)
//! but not `replaceitem` slot resolution. Accepting it needs a
//! saddle home in that owner's inventory lookup, which cannot
//! be added from this file; likewise `limit`'s missing
//! max-stack-size cap (see its doc) needs a signature change
//! its one caller must adopt.

/// A Horizon `EquipmentSlot`, by ordinal: mainhand, offhand, feet, legs,
/// chest, head, body, saddle. The discriminant is the ordinal, so
/// `slot as usize` indexes per-slot arrays laid out in `VALUES` order.
/// Ordering is the ordinal order, as with a Java enum's `compareTo`:
/// without it, sorting slots or keying a `BTreeMap`/`BTreeSet` by slot
/// forced every caller to hand-roll an ordinal key, which could drift
/// from `VALUES` order (e.g. sorting by name puts `body` first).
// exhaustive: EquipmentSlot is the fixed set of eight vanilla slots, not an extensible registry
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[repr(usize)]
pub enum EquipmentSlot {
    MainHand,
    OffHand,
    Feet,
    Legs,
    Chest,
    Head,
    Body,
    Saddle,
}

/// Byte equality for the const reverse lookups in this module
/// (slot by name / Bedrock location, group by name): `&str`
/// equality is not const-callable, and the lookups are `const`
/// like the forward tables they invert, so const tables in
/// consumers can resolve through this owner instead of
/// hand-rolling their own inverse scan (as
/// `horizon-items::equipment::ARMOR` had to for
/// `from_bedrock_armor_index` while it was runtime-only).
///
/// Compares whole words, not one byte at a time: every spelling
/// this serves is 3..=20 bytes, and the byte loop compiled to a
/// compare-and-branch per byte (twenty for
/// `slot.weapon.mainhand`, paid on every successful
/// `from_bedrock_location_name`, eight for `mainhand`). At
/// runtime the candidate spelling is a known constant, so each
/// word load below folds to a single word compare against an
/// immediate -- at most three for the longest location, two
/// for the 4..=7-byte names (first word plus the overlapping
/// final word, which covers the tail with no byte loop), one
/// for a 4- or 8-byte name; only the 3-byte `any` still walks
/// bytes. The loads go through `from_le_bytes` on a copied
/// array, not shift-or assembly: the latter compiled to a
/// byte-at-a-time shift chain for the unaligned final word,
/// defeating the point. Still exact and still `const`: the
/// regression test mutates every byte position of spellings
/// across every length branch (including past 20 bytes, where
/// the chunk loop plus overlapping final word must leave no
/// uncovered gap).
#[inline(always)]
const fn str_eq(a: &str, b: &str) -> bool {
    #[inline(always)]
    const fn load_u64(bytes: &[u8], start: usize) -> u64 {
        let mut word = [0u8; 8];
        let mut index = 0;
        while index < word.len() {
            word[index] = bytes[start + index];
            index += 1;
        }
        u64::from_le_bytes(word)
    }
    #[inline(always)]
    const fn load_u32(bytes: &[u8], start: usize) -> u32 {
        let mut word = [0u8; 4];
        let mut index = 0;
        while index < word.len() {
            word[index] = bytes[start + index];
            index += 1;
        }
        u32::from_le_bytes(word)
    }
    let (a, b) = (a.as_bytes(), b.as_bytes());
    if a.len() != b.len() {
        return false;
    }
    if a.len() >= 8 {
        // Whole 8-byte chunks, then the overlapping final chunk
        // at `len - 8`: together they cover every byte (the
        // final chunk starts before the loop's next chunk
        // would), so no tail loop is needed at any length.
        let mut index = 0;
        while index + 8 < a.len() {
            if load_u64(a, index) != load_u64(b, index) {
                return false;
            }
            index += 8;
        }
        return load_u64(a, a.len() - 8) == load_u64(b, b.len() - 8);
    }
    if a.len() >= 4 {
        // First word plus the overlapping final word covers
        // 4..=7 bytes exactly.
        return load_u32(a, 0) == load_u32(b, 0)
            && load_u32(a, a.len() - 4) == load_u32(b, b.len() - 4);
    }
    let mut index = 0;
    while index < a.len() {
        if a[index] != b[index] {
            return false;
        }
        index += 1;
    }
    true
}

/// Horizon `EquipmentSlot.Type`: what kind of slot this is. It
/// drives the type-relative index (`type_index`) and the Bedrock
/// armour-container projection; hand/armour membership is not
/// restated here — `is_hand`/`is_armor` read it from
/// `EquipmentSlotGroup`'s slot lists, the one membership owner,
/// so the two cannot drift. The saddle's own type is exactly
/// why it is neither a hand nor armour yet still limits to one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum EquipmentSlotType {
    Hand,
    HumanoidArmor,
    AnimalArmor,
    Saddle,
}

/// Horizon `EquipmentSlotGroup`: the named slot sets attribute
/// modifiers and loot conditions select by (`any`, `hand`, `armor`, or
/// one slot's own name), in declaration order. This is the single
/// owner of the group names and membership; stringly-typed callers go
/// through [`EquipmentSlot::in_group`] (membership) and
/// [`EquipmentSlot::GROUP_NAMES`] (the name list) instead of
/// re-listing the slots. The group type itself stays private: no
/// production caller names a group value, only its names/membership.
// exhaustive: EquipmentSlotGroup is the fixed set of eleven vanilla groups
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(usize)]
enum EquipmentSlotGroup {
    Any,
    MainHand,
    OffHand,
    Hand,
    Feet,
    Legs,
    Chest,
    Head,
    Armor,
    Body,
    Saddle,
}

impl EquipmentSlotGroup {
    /// Every group, in `EquipmentSlotGroup` declaration order.
    const ALL: [Self; 11] = [
        Self::Any,
        Self::MainHand,
        Self::OffHand,
        Self::Hand,
        Self::Feet,
        Self::Legs,
        Self::Chest,
        Self::Head,
        Self::Armor,
        Self::Body,
        Self::Saddle,
    ];

    /// The serialized name of every group, in declaration order:
    /// the `slot` enum attribute modifiers and item predicates
    /// validate against. Built from `ALL` (not a second hand-ordered
    /// list) so neither the spellings nor their order can drift from
    /// the groups they name; callers validate against this
    /// (exposed as [`EquipmentSlot::GROUP_NAMES`]) instead of
    /// restating the eleven names.
    const NAMES: [&'static str; 11] = {
        let mut names = [""; 11];
        let mut index = 0;
        while index < Self::ALL.len() {
            names[index] = Self::ALL[index].name();
            index += 1;
        }
        names
    };

    /// `EquipmentSlotGroup.getName`: the serialized name (`any`,
    /// `mainhand`, ..., `hand`, ..., `armor`, ...). Single-slot groups
    /// share their slot's name, so this is not injective over slots
    /// alone — `hand`/`armor`/`any` name no single slot.
    const fn name(self) -> &'static str {
        match self {
            Self::Any => "any",
            Self::Hand => "hand",
            Self::Armor => "armor",
            // Single-slot groups share their slot's serialized name;
            // delegate so the spelling has one owner (`name` below).
            Self::MainHand => EquipmentSlot::MainHand.name(),
            Self::OffHand => EquipmentSlot::OffHand.name(),
            Self::Feet => EquipmentSlot::Feet.name(),
            Self::Legs => EquipmentSlot::Legs.name(),
            Self::Chest => EquipmentSlot::Chest.name(),
            Self::Head => EquipmentSlot::Head.name(),
            Self::Body => EquipmentSlot::Body.name(),
            Self::Saddle => EquipmentSlot::Saddle.name(),
        }
    }

    /// The group with the exact serialized `name`, or `None` for an
    /// unknown name (which then matches no slot, as in Horizon).
    /// Const, like [`EquipmentSlot::in_group`] which reads it.
    /// Dispatches on the first byte instead of scanning all
    /// eleven [`Self::NAMES`] entries: group names share a first
    /// byte with at most one other group (`any`/`armor`,
    /// `hand`/`head`), so at most two candidates are compared.
    /// That matters because [`EquipmentSlot::in_group`] resolves
    /// the group string on every call and its loot caller walks
    /// all eight slots per check, resolving the same string
    /// eight times. The dispatch only narrows the candidates --
    /// the full `str_eq` against the candidate's own `name()`
    /// (the one spelling owner) still decides, so a same-initial
    /// near-miss (`helmet`, `apple`) resolves to `None`, never
    /// to the bucket's group.
    const fn from_name(name: &str) -> Option<Self> {
        let bytes = name.as_bytes();
        if bytes.is_empty() {
            return None;
        }
        match bytes[0] {
            b'a' if str_eq(name, Self::Any.name()) => Some(Self::Any),
            b'a' if str_eq(name, Self::Armor.name()) => Some(Self::Armor),
            b'm' if str_eq(name, Self::MainHand.name()) => Some(Self::MainHand),
            b'o' if str_eq(name, Self::OffHand.name()) => Some(Self::OffHand),
            b'h' if str_eq(name, Self::Hand.name()) => Some(Self::Hand),
            b'h' if str_eq(name, Self::Head.name()) => Some(Self::Head),
            b'f' if str_eq(name, Self::Feet.name()) => Some(Self::Feet),
            b'l' if str_eq(name, Self::Legs.name()) => Some(Self::Legs),
            b'c' if str_eq(name, Self::Chest.name()) => Some(Self::Chest),
            b'b' if str_eq(name, Self::Body.name()) => Some(Self::Body),
            b's' if str_eq(name, Self::Saddle.name()) => Some(Self::Saddle),
            _ => None,
        }
    }

    /// The slots in this group, in `EquipmentSlot.VALUES` order:
    /// `any` is every slot, `hand` both hands, `armor` the four
    /// humanoid pieces plus body (not the saddle), and each remaining
    /// group its one slot. As in Horizon, the group carries this
    /// explicit slot list; [`Self::test`] reads membership from it
    /// (via the mask projected from it) instead of re-deriving it from
    /// slot types/names, and `EquipmentSlot::is_hand`/`is_armor`
    /// go through `test` too, so this table is the one membership
    /// owner (the type enum restates no membership of its own).
    const fn slots(self) -> &'static [EquipmentSlot] {
        match self {
            Self::Any => &EquipmentSlot::ALL,
            Self::MainHand => &[EquipmentSlot::MainHand],
            Self::OffHand => &[EquipmentSlot::OffHand],
            Self::Hand => &[EquipmentSlot::MainHand, EquipmentSlot::OffHand],
            Self::Feet => &[EquipmentSlot::Feet],
            Self::Legs => &[EquipmentSlot::Legs],
            Self::Chest => &[EquipmentSlot::Chest],
            Self::Head => &[EquipmentSlot::Head],
            Self::Armor => &[
                EquipmentSlot::Feet,
                EquipmentSlot::Legs,
                EquipmentSlot::Chest,
                EquipmentSlot::Head,
                EquipmentSlot::Body,
            ],
            Self::Body => &[EquipmentSlot::Body],
            Self::Saddle => &[EquipmentSlot::Saddle],
        }
    }

    /// Every group's ordinal-bit mask, by declaration index:
    /// bit `slot.ordinal()` set for each member slot. Projected
    /// once, at const time, from the group's Horizon filter
    /// mask ([`Self::compute_mask`], folded from [`Self::slots`]
    /// and each slot's `filter_flag`), so the projection cannot
    /// drift from the membership table or from Horizon's flag
    /// values. The ordinal space is what [`Self::test`] reads:
    /// testing a Horizon mask first had to translate the slot
    /// to its filter-flag bit position, which compiled to a
    /// dependent byte-table load before the bit test on every
    /// `is_hand`/`is_armor`/`limit` call and a second load
    /// beside the mask load on every runtime-resolved
    /// [`EquipmentSlot::in_group`] call (whose loot caller
    /// walks all eight slots per check); the ordinal bit is
    /// the slot value itself, so the test is one bit test
    /// against an immediate (statically known group) or the
    /// loaded mask byte (runtime group), with no translation
    /// load. Eight slots fit the byte exactly.
    const MASKS: [u8; 11] = {
        let mut masks = [0; 11];
        let mut index = 0;
        while index < Self::ALL.len() {
            let filter_mask = Self::ALL[index].compute_mask();
            let mut mask = 0u8;
            let mut slot_index = 0;
            while slot_index < EquipmentSlot::ALL.len() {
                let slot = EquipmentSlot::ALL[slot_index];
                if filter_mask & slot.filter_flag() != 0 {
                    mask |= 1u8 << slot.ordinal();
                }
                slot_index += 1;
            }
            masks[index] = mask;
            index += 1;
        }
        masks
    };

    /// The group's Horizon filter mask: the OR of its slots'
    /// [`EquipmentSlot::filter_flag`] bits, folded from [`Self::slots`]
    /// so the mask can never drift from the membership table
    /// (`hand` 33, `armor` 94, `any` 255). Only [`Self::MASKS`]
    /// calls this, at const time, to project it into ordinal
    /// bits; the regression test pins these Horizon values
    /// here and the projection's agreement with them for every
    /// group/slot pair.
    const fn compute_mask(self) -> u32 {
        let slots = self.slots();
        let mut mask = 0;
        let mut index = 0;
        while index < slots.len() {
            mask |= slots[index].filter_flag();
            index += 1;
        }
        mask
    }

    /// The group's precomputed ordinal-bit mask (see
    /// [`Self::MASKS`]).
    const fn mask(self) -> u8 {
        Self::MASKS[self as usize]
    }

    /// `EquipmentSlotGroup.test`: whether `slot` is in this group —
    /// its ordinal bit set in the group's mask. Const so
    /// `is_hand`/`is_armor` can read membership from here.
    const fn test(self, slot: EquipmentSlot) -> bool {
        self.mask() & (1u8 << slot.ordinal()) != 0
    }
}

impl EquipmentSlot {
    /// Every slot, in `EquipmentSlot.VALUES` (ordinal) order.
    pub const ALL: [Self; 8] = [
        Self::MainHand,
        Self::OffHand,
        Self::Feet,
        Self::Legs,
        Self::Chest,
        Self::Head,
        Self::Body,
        Self::Saddle,
    ];

    /// The serialized name of every slot, by ordinal: the names the
    /// `equipment` compound, loot tables and attribute modifiers use.
    /// This table is the one spelling owner, in `VALUES` order;
    /// [`Self::name`] indexes it by ordinal instead of matching on
    /// the slot, which compiled to an indirect jump table (eight
    /// blocks, one per spelling) on a lookup loot/equipment code
    /// runs per slot, where the table is a single indexed load of
    /// the `&str` pair with no branch. The regression test pins
    /// every variant to its own spelling independently of this
    /// table's order, so reordering either the enum or the table
    /// fails there instead of silently renaming a slot.
    pub const NAMES: [&'static str; 8] = [
        "mainhand",
        "offhand",
        "feet",
        "legs",
        "chest",
        "head",
        "body",
        "saddle",
    ];

    /// The serialized name of every `EquipmentSlotGroup`, in
    /// declaration order (`any`, `mainhand`, ..., `hand`, ...,
    /// `armor`, ...): the `slot` enum attribute modifiers and
    /// item predicates validate against. The group type itself
    /// is private (no caller names a group value), so its name
    /// table is exposed here, built from the groups so neither
    /// the spellings nor their order can drift.
    pub const GROUP_NAMES: [&'static str; 11] = EquipmentSlotGroup::NAMES;

    /// The slot's ordinal in `EquipmentSlot.VALUES`.
    #[must_use]
    pub const fn ordinal(self) -> usize {
        self as usize
    }

    /// The slot with ordinal `ordinal`, or `None` past the last slot.
    /// Const, like [`Self::ordinal`] and the tables it indexes, so
    /// const consumer tables resolve ordinals through this owner.
    /// Matched by variant, not indexed from [`Self::ALL`]: the
    /// discriminant *is* the ordinal (`#[repr(usize)]`), so the
    /// match collapses to a range check plus the identity, where
    /// `ALL[ordinal]` compiled to a dependent load from the
    /// eight-entry rodata table on every runtime resolution
    /// (armour sync, menu indices, item projections) -- and the
    /// two arithmetic inverses below delegate here instead of
    /// indexing `ALL` themselves, so they inherit the same
    /// load-free form. The arms stay in `VALUES` order and the
    /// regression test pins each ordinal to its variant
    /// independently of `ALL`'s order, so reordering either the
    /// enum or this match fails there.
    #[must_use]
    pub const fn from_ordinal(ordinal: usize) -> Option<Self> {
        match ordinal {
            0 => Some(Self::MainHand),
            1 => Some(Self::OffHand),
            2 => Some(Self::Feet),
            3 => Some(Self::Legs),
            4 => Some(Self::Chest),
            5 => Some(Self::Head),
            6 => Some(Self::Body),
            7 => Some(Self::Saddle),
            _ => None,
        }
    }

    /// `EquipmentSlot.getName`: the serialized name (`mainhand`, ...),
    /// indexed from [`Self::NAMES`] by ordinal (see its doc for why
    /// this is a table load, not a match). Const-foldable for a
    /// known slot, so the reverse lookups' candidate comparisons
    /// still see the literal spelling.
    #[must_use]
    pub const fn name(self) -> &'static str {
        Self::NAMES[self as usize]
    }

    /// The slot with the exact serialized `name`, or `None`. Namespaced
    /// (`minecraft:chest`) and Bedrock alias (`helmet`, `boots`) spellings
    /// are the caller's to strip or map before this lookup. Const,
    /// like [`Self::name`], so const consumer tables validate names
    /// against this owner instead of restating the name table.
    /// Dispatches on the first byte instead of scanning all eight
    /// slots: every slot name starts with a distinct byte, so at
    /// most one candidate is compared (the scan paid up to eight
    /// `str_eq` calls, e.g. resolving `saddle`). The dispatch only
    /// narrows the candidate -- the full `str_eq` against that
    /// slot's own `name()` (the one spelling owner) still decides,
    /// so a same-initial near-miss (`helmet`, `chestplate`)
    /// resolves to `None`, never to the bucket's slot.
    #[must_use]
    pub const fn from_name(name: &str) -> Option<Self> {
        let bytes = name.as_bytes();
        if bytes.is_empty() {
            return None;
        }
        match bytes[0] {
            b'm' if str_eq(name, Self::MainHand.name()) => Some(Self::MainHand),
            b'o' if str_eq(name, Self::OffHand.name()) => Some(Self::OffHand),
            b'f' if str_eq(name, Self::Feet.name()) => Some(Self::Feet),
            b'l' if str_eq(name, Self::Legs.name()) => Some(Self::Legs),
            b'c' if str_eq(name, Self::Chest.name()) => Some(Self::Chest),
            b'h' if str_eq(name, Self::Head.name()) => Some(Self::Head),
            b'b' if str_eq(name, Self::Body.name()) => Some(Self::Body),
            b's' if str_eq(name, Self::Saddle.name()) => Some(Self::Saddle),
            _ => None,
        }
    }

    /// `EquipmentSlot.getType`.
    const fn slot_type(self) -> EquipmentSlotType {
        match self {
            Self::MainHand | Self::OffHand => EquipmentSlotType::Hand,
            Self::Feet | Self::Legs | Self::Chest | Self::Head => {
                EquipmentSlotType::HumanoidArmor
            }
            Self::Body => EquipmentSlotType::AnimalArmor,
            Self::Saddle => EquipmentSlotType::Saddle,
        }
    }

    /// `EquipmentSlot.getIndex`: this slot's index within its type —
    /// hands main 0 / off 1, humanoid armour feet 0 .. head 3, and
    /// body and saddle each 0 as their type's only slot. Not the
    /// ordinal and not a container index. Derived from the type and
    /// ordinal (each type's slots are contiguous in `VALUES`, hands
    /// first, then humanoid armour) instead of a second index table.
    /// Production-wired: [`Self::inventory_slot`] and
    /// [`Self::bedrock_armor_index`] derive their indices from it.
    const fn type_index(self) -> usize {
        match self.slot_type() {
            EquipmentSlotType::Hand => self.ordinal(),
            EquipmentSlotType::HumanoidArmor => {
                self.ordinal() - Self::Feet.ordinal()
            }
            EquipmentSlotType::AnimalArmor | EquipmentSlotType::Saddle => 0,
        }
    }

    /// `EquipmentSlot.getFilterFlag`: the slot's bit in an equipment
    /// filter mask. The bit positions are Horizon's constructor
    /// arguments, not the ordinal: main hand 0, humanoid armour
    /// 1..=4 (feet..head), off hand 5, body 6, saddle 7 -- so the
    /// off hand's flag (32) sits above the armour flags, and
    /// deriving `1 << ordinal` would hand the off hand the feet
    /// bit and shift every armour bit up one. Production-wired
    /// at const time through `EquipmentSlotGroup::compute_mask`
    /// (whose Horizon values `hand` 33, `armor` 94, `any` 255
    /// the regression test pins), which `MASKS` projects into
    /// ordinal bits for `test`; the projection is derived from
    /// these flags, never restated, so a flag change moves the
    /// runtime mask with it.
    const fn filter_flag(self) -> u32 {
        let bit = match self {
            Self::MainHand => 0,
            Self::OffHand => 5,
            Self::Feet | Self::Legs | Self::Chest | Self::Head => {
                1 + self.type_index()
            }
            Self::Body => 6,
            Self::Saddle => 7,
        };
        1 << bit
    }

    /// Whether this is a hand slot (`EquipmentSlotGroup.HAND`),
    /// read from the group's slot list — the one membership owner.
    const fn is_hand(self) -> bool {
        EquipmentSlotGroup::Hand.test(self)
    }

    /// Whether this is an armour slot (`EquipmentSlotGroup.ARMOR`): the
    /// four humanoid pieces plus animal body armour. The saddle is not
    /// armour, and neither hand is. Read from the group's slot
    /// list — the one membership owner — not restated from the
    /// slot type, so group and predicate cannot drift.
    #[must_use]
    pub const fn is_armor(self) -> bool {
        EquipmentSlotGroup::Armor.test(self)
    }

    /// `EquipmentSlot.limit`, projected onto a stack `count`: how
    /// many items of that stack this slot takes when equipped — a
    /// hand takes the whole stack, every other slot (armour, body,
    /// saddle) takes exactly one. Horizon's own `limit` takes the
    /// stack and caps a hand at its max stack size; this projection
    /// only sees `count`, so an over-stacked hand pile is returned
    /// uncapped — the one production caller
    /// (`horizon-gameplay::mob_looting`) caps the result at one for
    /// Bedrock's name-only equipment homes, so no output depends on
    /// the missing cap today, but a future hand caller must apply
    /// its own max-stack-size cap. Note this is not `is_armor`: the
    /// saddle is not armour but still limits to one, so deriving
    /// the limit from `is_armor` would equip a whole saddle stack.
    /// The result never exceeds `count`: an empty stack takes 0 in
    /// every slot, so equipping from nothing cannot create an item
    /// (a bare non-hand `1` did exactly that for `count == 0`,
    /// forcing callers to re-cap with `.min(count)`).
    #[must_use]
    pub const fn limit(self, count: u32) -> u32 {
        if self.is_hand() {
            count
        } else {
            // `(count != 0) as u32`, not a `count == 0`
            // branch: identical result (empty stack 0, any
            // other stack 1 -- exactly `count.min(1)` for a
            // `u32`) with one branch fewer on the non-hand
            // path, and still const, where `count.min(1)`
            // itself is not const-callable (`Ord` is not a
            // const trait); the regression test pins both
            // the const context and the `min(1)` equivalence.
            (count != 0) as u32
        }
    }

    /// `EquipmentSlotGroup.test`: whether this slot is in the named group
    /// (`any`, `hand`, `armor`, or one slot's own name). An unknown group
    /// matches nothing. Const, like [`Self::is_armor`], so const
    /// consumer tables can test membership through this owner.
    #[must_use]
    pub const fn in_group(self, group: &str) -> bool {
        match EquipmentSlotGroup::from_name(group) {
            Some(group) => group.test(self),
            None => false,
        }
    }

    /// The Horizon (Java) player-`Inventory` container index of this
    /// slot: armour 36..=39 (feet, legs, chest, head), offhand 40,
    /// body 41, saddle 42. The main hand has no fixed index — it is
    /// whichever hotbar slot is selected — so it is `None`. These
    /// are `Inventory` indices (storage 0..=35, then equipment),
    /// NOT `InventoryMenu` slot indices: in the menu window armour
    /// is 5..=8 (head first), the hotbar is 36..=44 and the offhand
    /// is 45, so feeding a menu index here (or this index to a
    /// menu) would silently name a hotbar slot as armour. They are
    /// also not Bedrock container slots; use
    /// [`Self::bedrock_armor_index`] for the Bedrock armour container.
    #[must_use]
    pub const fn inventory_slot(self) -> Option<usize> {
        // Derived from the slot type and `type_index` (Horizon's
        // constructor index argument) instead of a second hand table:
        // humanoid armour sits at 36 + its type index, then offhand,
        // body and saddle follow in ordinal order.
        // Exhaustive over the slots (not the type with a wildcard
        // hand arm), so a future hand slot cannot silently inherit
        // the offhand's index.
        match self {
            Self::MainHand => None,
            Self::OffHand => Some(40),
            Self::Feet | Self::Legs | Self::Chest | Self::Head => {
                Some(36 + self.type_index())
            }
            Self::Body => Some(41),
            Self::Saddle => Some(42),
        }
    }

    /// The slot at Horizon (Java) player-`Inventory` container index
    /// `index` (36..=42), or `None` for hotbar/storage indices and
    /// for `InventoryMenu` slot indices (armour 5..=8, offhand 45),
    /// which live in a different index space (see
    /// [`Self::inventory_slot`]).
    #[must_use]
    pub const fn from_inventory_slot(index: i32) -> Option<Self> {
        // The arithmetic inverse of `inventory_slot`, not a scan
        // over `ALL` re-running its match per slot: humanoid
        // armour sits at `36 + type_index` and its type index is
        // `ordinal - Feet`, so indices 36..=39 map straight to
        // ordinal `Feet + index - 36`, resolved through
        // `from_ordinal` (whose variant match is the identity on
        // the discriminant, so no `ALL` table load remains);
        // offhand/body/saddle follow at 40/41/42 exactly as the
        // forward table lays them out.
        // Const like that table, so const consumer tables invert
        // it through this owner instead of hand-rolling the scan.
        // The regression test pins this against the forward
        // table for every index around the equipment range, so
        // the two directions cannot drift apart silently.
        match index {
            36..=39 => Self::from_ordinal(
                Self::Feet.ordinal() + (index as usize - 36),
            ),
            40 => Some(Self::OffHand),
            41 => Some(Self::Body),
            42 => Some(Self::Saddle),
            _ => None,
        }
    }

    /// This slot's index in Bedrock's four-cell armour container
    /// (head 0, chest 1, legs 2, feet 3), or `None` for the hands, body
    /// and saddle, which Bedrock keeps outside that container. Note the
    /// order is head-first, the reverse of the Java `Inventory`
    /// container indices above.
    #[must_use]
    pub const fn bedrock_armor_index(self) -> Option<usize> {
        // Humanoid armour only, head-first: the reverse of the
        // feet-first `type_index` (head 3 -> 0 .. feet 0 -> 3).
        match self.slot_type() {
            EquipmentSlotType::HumanoidArmor => Some(3 - self.type_index()),
            _ => None,
        }
    }

    /// The slot at Bedrock armour-container index `index` (head 0, chest
    /// 1, legs 2, feet 3), or `None` outside 0..=3.
    #[must_use]
    pub const fn from_bedrock_armor_index(index: usize) -> Option<Self> {
        // The arithmetic inverse of `bedrock_armor_index`, not a
        // scan over `ALL` re-running its type match per slot
        // (the armour sync resolves four cells per mob through
        // here): the forward index is `3 - type_index` over the
        // contiguous feet..head ordinals, head-first, so index
        // `i` is simply ordinal `Head - i`, resolved through
        // `from_ordinal` (identity on the discriminant, so the
        // four-cell armour sync pays no `ALL` table load).
        // Const like the forward table: while this was
        // runtime-only,
        // `horizon-items::equipment::ARMOR` had to hand-roll this
        // inverse scan to build its const armour table. The
        // regression test pins this against the forward table,
        // so the two directions cannot drift apart silently.
        if index <= 3 {
            Self::from_ordinal(Self::Head.ordinal() - index)
        } else {
            None
        }
    }

    /// This slot's Bedrock `hasitem=`/`replaceitem` location name:
    /// hands are `slot.weapon.<name>`, armour (humanoid and body)
    /// `slot.armor.<name>`, and the saddle `slot.saddle`. The single
    /// owner of these spellings; Bedrock-side callers name a stack's
    /// location through this instead of restating the eight strings
    /// (the aggregate `slot.inventory`-style locations name no
    /// single slot and stay the caller's; bare `slot.armor` is the
    /// body slot's alias, see [`Self::from_bedrock_location_name`]).
    #[must_use]
    pub const fn bedrock_location_name(self) -> &'static str {
        // Indexed from the ordinal-ordered table below, like
        // `name` from `NAMES`: the match form compiled to an
        // indirect jump table on a lookup `hasitem=` naming runs
        // per stack, where this is one indexed `&str` load with
        // no branch. Const-foldable for a known slot, so
        // `from_bedrock_location_name`'s candidate comparisons
        // still see the literal spelling; the regression test
        // pins every variant to its own location independently
        // of the table's order.
        Self::BEDROCK_LOCATION_NAMES[self as usize]
    }

    /// Every slot's Bedrock location spelling, by ordinal: the
    /// one owner [`Self::bedrock_location_name`] indexes.
    const BEDROCK_LOCATION_NAMES: [&'static str; 8] = [
        "slot.weapon.mainhand",
        "slot.weapon.offhand",
        "slot.armor.feet",
        "slot.armor.legs",
        "slot.armor.chest",
        "slot.armor.head",
        "slot.armor.body",
        "slot.saddle",
    ];

    /// The slot whose Bedrock `hasitem=`/`replaceitem` location is
    /// exactly `location`, or `None` for an aggregate location
    /// (`slot.inventory`, ...), which names no single slot, and
    /// for any unknown spelling. Case folding is the caller's, as
    /// with [`Self::from_name`]. Bare `slot.armor` is NOT an
    /// aggregate in Bedrock: it is the horse-armour (body) slot
    /// (the slot-type table lists it "horses only; item in it can
    /// only be a horse armor", slot 0 in `hasitem`), while
    /// `slot.armor.body` is the same slot's spelled-out name in
    /// the `EntityEquipmentSlot` enum, so both resolve to
    /// [`Self::Body`] here; treating `slot.armor` as "any armour"
    /// would let a `hasitem=`/`replaceitem` body-armour filter
    /// match humanoid pieces instead.
    #[must_use]
    pub const fn from_bedrock_location_name(location: &str) -> Option<Self> {
        // Dispatch on length instead of scanning all eight
        // locations (plus the bare `slot.armor` alias): every
        // spelling has a distinct length except the four
        // 15-byte armour locations (`feet`/`legs`/`head`/`body`),
        // whose first suffix byte at index 11 is also distinct,
        // so at most one candidate is ever compared. The
        // dispatch only narrows the candidate -- the full
        // `str_eq` against that slot's own
        // `bedrock_location_name()` (the one forward table)
        // still decides, so a same-length, same-initial
        // near-miss (`slot.armor.fake`, `slot.weapon.mainhanx`)
        // resolves to `None`, never to the bucket's slot. If a
        // spelling ever changes length, the round-trip and
        // length-pinning regression tests fail instead of this
        // dispatch silently misrouting it. Const like the
        // forward table, so const consumer tables resolve
        // locations through this owner instead of restating
        // the spellings.
        let bytes = location.as_bytes();
        match bytes.len() {
            10 if str_eq(location, "slot.armor") => Some(Self::Body),
            11 if str_eq(location, Self::Saddle.bedrock_location_name()) => {
                Some(Self::Saddle)
            }
            15 => match bytes[11] {
                b'f' if str_eq(location, Self::Feet.bedrock_location_name()) => {
                    Some(Self::Feet)
                }
                b'l' if str_eq(location, Self::Legs.bedrock_location_name()) => {
                    Some(Self::Legs)
                }
                b'h' if str_eq(location, Self::Head.bedrock_location_name()) => {
                    Some(Self::Head)
                }
                b'b' if str_eq(location, Self::Body.bedrock_location_name()) => {
                    Some(Self::Body)
                }
                _ => None,
            },
            16 if str_eq(location, Self::Chest.bedrock_location_name()) => {
                Some(Self::Chest)
            }
            19 if str_eq(location, Self::OffHand.bedrock_location_name()) => {
                Some(Self::OffHand)
            }
            20 if str_eq(location, Self::MainHand.bedrock_location_name()) => {
                Some(Self::MainHand)
            }
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{str_eq, EquipmentSlot, EquipmentSlotGroup, EquipmentSlotType};

    #[test]
    fn limit_hands_take_whole_stack_others_take_one() {
        for slot in EquipmentSlot::ALL {
            let expected = if slot.is_hand() { 64 } else { 1 };
            assert_eq!(slot.limit(64), expected, "{}", slot.name());
        }
        // The saddle is not armour, but still limits to one.
        assert!(!EquipmentSlot::Saddle.is_armor());
        assert_eq!(EquipmentSlot::Saddle.limit(64), 1);
        assert_eq!(EquipmentSlot::MainHand.limit(0), 0);
        // An empty stack takes nothing in any slot: a non-hand
        // slot must not conjure one item from `count == 0`.
        assert_eq!(EquipmentSlot::Feet.limit(0), 0);
        assert_eq!(EquipmentSlot::Saddle.limit(0), 0);
    }

    #[test]
    fn limit_never_exceeds_the_stack_count() {
        for slot in EquipmentSlot::ALL {
            for count in [0, 1, 2, 16, 64, u32::MAX] {
                let taken = slot.limit(count);
                assert!(taken <= count, "{} limit({count}) = {taken}", slot.name());
                let expected = if slot.is_hand() {
                    count
                } else {
                    count.min(1)
                };
                assert_eq!(taken, expected, "{} limit({count})", slot.name());
            }
        }
    }

    #[test]
    fn limit_cap_form_is_const_usable_and_exact() {
        // Regression: the non-hand cap is `(count != 0) as u32`,
        // not a `count == 0` branch. That form must stay const-usable
        // (these const items fail to compile if it regresses to
        // a runtime-only cap) and must keep the empty-stack
        // result at 0 in every non-hand slot, saddle included,
        // while hands still take the whole stack uncapped.
        const HAND_EMPTY: u32 = EquipmentSlot::MainHand.limit(0);
        const HAND_STACK: u32 = EquipmentSlot::OffHand.limit(u32::MAX);
        const ARMOR_EMPTY: u32 = EquipmentSlot::Head.limit(0);
        const SADDLE_STACK: u32 = EquipmentSlot::Saddle.limit(u32::MAX);
        assert_eq!(
            [HAND_EMPTY, HAND_STACK, ARMOR_EMPTY, SADDLE_STACK],
            [0, u32::MAX, 0, 1]
        );
        for slot in EquipmentSlot::ALL {
            for count in [0, 1, 2, u32::MAX] {
                let expected = if slot.is_hand() {
                    count
                } else {
                    count.min(1)
                };
                assert_eq!(slot.limit(count), expected, "{} limit({count})", slot.name());
            }
        }
    }

    #[test]
    fn type_index_and_filter_flag_match_horizon() {
        use EquipmentSlot::*;
        use EquipmentSlotType::*;
        let expected = [
            (MainHand, Hand, 0, 1),
            (OffHand, Hand, 1, 32),
            (Feet, HumanoidArmor, 0, 2),
            (Legs, HumanoidArmor, 1, 4),
            (Chest, HumanoidArmor, 2, 8),
            (Head, HumanoidArmor, 3, 16),
            (Body, AnimalArmor, 0, 64),
            (EquipmentSlot::Saddle, EquipmentSlotType::Saddle, 0, 128),
        ];
        for (slot, ty, index, flag) in expected {
            assert_eq!(slot.slot_type(), ty, "{}", slot.name());
            assert_eq!(slot.type_index(), index, "{}", slot.name());
            assert_eq!(slot.filter_flag(), flag, "{}", slot.name());
            assert_eq!(slot.is_hand(), ty == Hand, "{}", slot.name());
            // Membership has one owner: the group slot lists.
            assert_eq!(
                EquipmentSlotGroup::Hand.test(slot),
                slot.is_hand(),
                "{}",
                slot.name()
            );
            assert_eq!(
                EquipmentSlotGroup::Armor.test(slot),
                slot.is_armor(),
                "{}",
                slot.name()
            );
        }
    }

    #[test]
    fn names_ordinals_groups_and_containers_round_trip() {
        for (ordinal, slot) in EquipmentSlot::ALL.into_iter().enumerate() {
            assert_eq!(slot.ordinal(), ordinal);
            assert_eq!(EquipmentSlot::from_ordinal(ordinal), Some(slot));
            assert_eq!(EquipmentSlot::from_name(slot.name()), Some(slot));
            assert!(slot.in_group("any"));
            assert!(slot.in_group(slot.name()));
            assert_eq!(slot.in_group("hand"), slot.is_hand());
            assert_eq!(slot.in_group("armor"), slot.is_armor());
            if let Some(index) = slot.inventory_slot() {
                assert_eq!(EquipmentSlot::from_inventory_slot(index as i32), Some(slot));
            }
            if let Some(index) = slot.bedrock_armor_index() {
                assert_eq!(EquipmentSlot::from_bedrock_armor_index(index), Some(slot));
            }
        }
        assert_eq!(EquipmentSlot::from_ordinal(8), None);
        assert_eq!(EquipmentSlot::from_name("minecraft:chest"), None);
        assert_eq!(EquipmentSlot::from_name("helmet"), None);
        assert!(!EquipmentSlot::Head.in_group("bogus"));
        assert_eq!(EquipmentSlot::MainHand.inventory_slot(), None);
        assert_eq!(EquipmentSlot::from_inventory_slot(35), None);
        assert_eq!(EquipmentSlot::from_bedrock_armor_index(4), None);
    }

    #[test]
    fn inventory_slot_is_inventory_index_not_menu_index() {
        use EquipmentSlot::*;
        // `Inventory` container space: storage 0..=35, then
        // equipment feet-first 36..=42. The `InventoryMenu` window
        // uses a different space (armour 5..=8 head-first, hotbar
        // 36..=44, offhand 45); none of its equipment indices may
        // resolve here, and 36 must be feet, not hotbar slot 0.
        let expected = [
            (Feet, 36),
            (Legs, 37),
            (Chest, 38),
            (Head, 39),
            (OffHand, 40),
            (Body, 41),
            (Saddle, 42),
        ];
        for (slot, index) in expected {
            assert_eq!(slot.inventory_slot(), Some(index), "{}", slot.name());
            assert_eq!(
                EquipmentSlot::from_inventory_slot(index as i32),
                Some(slot),
                "{index}"
            );
        }
        for menu_index in [5, 6, 7, 8, 45] {
            assert_eq!(
                EquipmentSlot::from_inventory_slot(menu_index),
                None,
                "menu index {menu_index}"
            );
        }
    }

    #[test]
    fn bedrock_location_names_match_hasitem_locations() {
        use EquipmentSlot::*;
        let expected = [
            (MainHand, "slot.weapon.mainhand"),
            (OffHand, "slot.weapon.offhand"),
            (Feet, "slot.armor.feet"),
            (Legs, "slot.armor.legs"),
            (Chest, "slot.armor.chest"),
            (Head, "slot.armor.head"),
            (Body, "slot.armor.body"),
            (Saddle, "slot.saddle"),
        ];
        for (slot, location) in expected {
            assert_eq!(slot.bedrock_location_name(), location, "{}", slot.name());
            assert_eq!(
                EquipmentSlot::from_bedrock_location_name(location),
                Some(slot),
                "{location}"
            );
            // Every location ends in the slot's own serialized name,
            // so the two spellings cannot drift apart.
            assert!(location.ends_with(slot.name()), "{location}");
        }
        // Bare `slot.armor` is Bedrock's horse-armour (body) slot,
        // not an "any armour" aggregate: it aliases `slot.armor.body`.
        assert_eq!(
            EquipmentSlot::from_bedrock_location_name("slot.armor"),
            Some(Body)
        );
        // Aggregate locations name no single slot, and unknown or
        // un-folded spellings match nothing.
        for location in [
            "slot.inventory",
            "slot.hotbar",
            "slot.weapon",
            "SLOT.ARMOR.HEAD",
            "armor.head",
            "",
        ] {
            assert_eq!(
                EquipmentSlot::from_bedrock_location_name(location),
                None,
                "{location}"
            );
        }
        // The armour-container order names head first.
        let container: Vec<&str> = (0..4)
            .map(|index| {
                EquipmentSlot::from_bedrock_armor_index(index)
                    .unwrap()
                    .bedrock_location_name()
            })
            .collect();
        assert_eq!(
            container,
            [
                "slot.armor.head",
                "slot.armor.chest",
                "slot.armor.legs",
                "slot.armor.feet"
            ]
        );
    }

    #[test]
    fn published_tables_are_exact_and_bijective() {
        use EquipmentSlot::*;
        // Independent expected tables (not derived from the code):
        // a renamed/reordered slot or group must fail here even if
        // every round-trip above still agrees with itself.
        assert_eq!(
            EquipmentSlot::NAMES,
            ["mainhand", "offhand", "feet", "legs", "chest", "head", "body", "saddle"]
        );
        assert_eq!(
            EquipmentSlot::GROUP_NAMES,
            [
                "any", "mainhand", "offhand", "hand", "feet", "legs", "chest", "head",
                "armor", "body", "saddle"
            ]
        );
        let inventory: [Option<usize>; 8] = [
            None,
            Some(40),
            Some(36),
            Some(37),
            Some(38),
            Some(39),
            Some(41),
            Some(42),
        ];
        let bedrock_armor: [Option<usize>; 8] = [
            None,
            None,
            Some(3),
            Some(2),
            Some(1),
            Some(0),
            None,
            None,
        ];
        for (index, slot) in EquipmentSlot::ALL.into_iter().enumerate() {
            assert_eq!(slot.inventory_slot(), inventory[index], "{}", slot.name());
            assert_eq!(
                slot.bedrock_armor_index(),
                bedrock_armor[index],
                "{}",
                slot.name()
            );
            // Names and Bedrock locations are unique per slot, so
            // the reverse lookups can never be ambiguous.
            for other in EquipmentSlot::ALL {
                if other != slot {
                    assert_ne!(other.name(), slot.name());
                    assert_ne!(
                        other.bedrock_location_name(),
                        slot.bedrock_location_name()
                    );
                }
            }
        }
        assert_eq!(EquipmentSlot::from_inventory_slot(-1), None);
        assert_eq!(EquipmentSlot::from_inventory_slot(43), None);
        assert_eq!(EquipmentSlot::from_bedrock_armor_index(usize::MAX), None);
        // Group lookup is exact-case, like the slot-name lookup.
        assert!(!Head.in_group("Armor"));
        assert!(!Head.in_group("ANY"));
    }

    #[test]
    fn reverse_lookups_are_const_usable() {
        use EquipmentSlot::*;
        // Every reverse lookup must work in a const context, like
        // the forward tables it inverts: while they were
        // runtime-only, const consumer tables (e.g.
        // `horizon-items::equipment::ARMOR`) had to hand-roll the
        // inverse scan. These const items fail to compile if any
        // lookup regresses to runtime-only.
        const BY_ORDINAL: Option<EquipmentSlot> =
            EquipmentSlot::from_ordinal(5);
        const BY_NAME: Option<EquipmentSlot> =
            EquipmentSlot::from_name("saddle");
        const BY_INVENTORY: Option<EquipmentSlot> =
            EquipmentSlot::from_inventory_slot(40);
        const BY_BEDROCK_ARMOR: Option<EquipmentSlot> =
            EquipmentSlot::from_bedrock_armor_index(0);
        const BY_LOCATION: Option<EquipmentSlot> =
            EquipmentSlot::from_bedrock_location_name("slot.armor");
        const IN_ARMOR: bool = Body.in_group("armor");
        const IN_HAND: bool = Body.in_group("hand");
        assert_eq!(BY_ORDINAL, Some(Head));
        assert_eq!(BY_NAME, Some(Saddle));
        assert_eq!(BY_INVENTORY, Some(OffHand));
        assert_eq!(BY_BEDROCK_ARMOR, Some(Head));
        assert_eq!(BY_LOCATION, Some(Body));
        assert!(IN_ARMOR && !IN_HAND);
        // The byte-wise const comparison is still exact: empty,
        // prefixed, suffixed and non-ASCII spellings match
        // nothing, and extreme indices resolve to `None`.
        assert_eq!(EquipmentSlot::from_name(""), None);
        assert_eq!(EquipmentSlot::from_name("head "), None);
        assert_eq!(EquipmentSlot::from_name("head\0"), None);
        assert_eq!(EquipmentSlot::from_name("héad"), None);
        assert_eq!(
            EquipmentSlot::from_bedrock_location_name("slot.armor."),
            None
        );
        assert_eq!(EquipmentSlot::from_inventory_slot(i32::MIN), None);
        assert_eq!(EquipmentSlot::from_inventory_slot(i32::MAX), None);
        assert_eq!(EquipmentSlot::from_ordinal(usize::MAX), None);
        assert!(!Head.in_group(""));
    }

    #[test]
    fn groups_match_horizon_membership_and_names() {
        use EquipmentSlot::*;
        use EquipmentSlotGroup as G;
        let expected: [(G, &str, &[EquipmentSlot]); 11] = [
            (G::Any, "any", &EquipmentSlot::ALL),
            (G::MainHand, "mainhand", &[MainHand]),
            (G::OffHand, "offhand", &[OffHand]),
            (G::Hand, "hand", &[MainHand, OffHand]),
            (G::Feet, "feet", &[Feet]),
            (G::Legs, "legs", &[Legs]),
            (G::Chest, "chest", &[Chest]),
            (G::Head, "head", &[Head]),
            (G::Armor, "armor", &[Feet, Legs, Chest, Head, Body]),
            (G::Body, "body", &[Body]),
            (G::Saddle, "saddle", &[Saddle]),
        ];
        assert_eq!(G::ALL.len(), expected.len());
        for (index, (group, name, slots)) in expected.into_iter().enumerate() {
            assert_eq!(G::ALL[index], group);
            assert_eq!(G::NAMES[index], name);
            assert_eq!(group.name(), name);
            assert_eq!(G::from_name(name), Some(group));
            assert_eq!(group.slots(), slots, "{name}");
            for slot in EquipmentSlot::ALL {
                assert_eq!(group.test(slot), slots.contains(&slot), "{name}/{}", slot.name());
                // The stringly-typed entry point agrees with the typed one.
                assert_eq!(slot.in_group(name), group.test(slot), "{name}/{}", slot.name());
            }
        }
        // The folded Horizon filter masks carry Horizon's
        // filter-flag values: `hand` is main (1) | off (32),
        // `armor` the four humanoid bits (2|4|8|16) plus body (64).
        // The precomputed runtime table is their ordinal-bit
        // projection, indexed by declaration order, and agrees
        // with `mask()` for every group.
        for group in G::ALL {
            assert_eq!(G::MASKS[group as usize], group.mask(), "{}", group.name());
        }
        assert_eq!(G::Hand.compute_mask(), 33);
        assert_eq!(G::Armor.compute_mask(), 94);
        assert_eq!(G::Any.compute_mask(), 255);
        // The saddle is in `any` and its own group, but not `armor`/`hand`.
        assert!(G::Any.test(Saddle) && G::Saddle.test(Saddle));
        assert!(!G::Armor.test(Saddle) && !G::Hand.test(Saddle));
        // Unknown / namespaced group names match nothing.
        assert_eq!(G::from_name("bogus"), None);
        assert_eq!(G::from_name("minecraft:armor"), None);
        assert!(!Head.in_group("minecraft:armor"));
    }

    #[test]
    fn ordinal_mask_projection_matches_horizon_filter_mask() {
        // Regression for the ordinal-bit `MASKS` projection:
        // `test` no longer translates a slot to its filter-flag
        // bit position at runtime, so the projected byte must
        // agree with the Horizon filter mask for every
        // group/slot pair -- a projection that permuted bits
        // (e.g. keeping the off hand at Horizon's bit 5 instead
        // of ordinal bit 1) would silently move membership
        // between slots while each mask still looked plausible.
        use EquipmentSlotGroup as G;
        // Exact projected bytes, in declaration order: `any`
        // all eight bits, single-slot groups their ordinal bit,
        // `hand` bits 0|1, `armor` bits 2..=6 (feet..body, not
        // the saddle's bit 7).
        assert_eq!(
            G::MASKS,
            [0xFF, 0x01, 0x02, 0x03, 0x04, 0x08, 0x10, 0x20, 0x7C, 0x40, 0x80]
        );
        for group in G::ALL {
            for slot in EquipmentSlot::ALL {
                let horizon_member =
                    group.compute_mask() & slot.filter_flag() != 0;
                assert_eq!(
                    group.test(slot),
                    horizon_member,
                    "{}/{}",
                    group.name(),
                    slot.name()
                );
                assert_eq!(
                    group.mask() & (1u8 << slot.ordinal()) != 0,
                    horizon_member,
                    "{}/{}",
                    group.name(),
                    slot.name()
                );
            }
        }
        // The statically known groups `is_hand`/`is_armor` read
        // carry the projected immediates, not Horizon's 33/94.
        assert_eq!(G::Hand.mask(), 0b0000_0011);
        assert_eq!(G::Armor.mask(), 0b0111_1100);
    }

    #[test]
    fn ordering_is_ordinal_order_not_name_order() {
        use EquipmentSlot::*;
        // Java enum `compareTo` is ordinal order: a shuffled set of
        // slots sorts back to `VALUES` order, which name order would
        // not (`body` < `chest` < ... < `saddle` alphabetically, and
        // the off hand's filter flag sits above the armour flags, so
        // neither spelling nor flag order may leak into `Ord`).
        let mut shuffled = [Saddle, Head, MainHand, Body, Feet, OffHand, Chest, Legs];
        shuffled.sort();
        assert_eq!(shuffled, EquipmentSlot::ALL);
        assert!(MainHand < OffHand && OffHand < Feet && Head < Body && Body < Saddle);
        for slot in EquipmentSlot::ALL {
            for other in EquipmentSlot::ALL {
                assert_eq!(
                    slot.cmp(&other),
                    slot.ordinal().cmp(&other.ordinal()),
                    "{}/{}",
                    slot.name(),
                    other.name()
                );
            }
        }
        // Slots key ordered collections directly, deduplicating by
        // identity and iterating in `VALUES` order.
        let set: std::collections::BTreeSet<EquipmentSlot> =
            [Head, MainHand, Head, Saddle, Feet].into_iter().collect();
        assert_eq!(
            set.into_iter().collect::<Vec<_>>(),
            [MainHand, Feet, Head, Saddle]
        );
    }

    #[test]
    fn group_only_names_are_not_slot_names() {
        // `any`/`hand`/`armor` name groups, not slots: they must
        // resolve through `in_group`/`GROUP_NAMES` only, never
        // through `from_name`, or a caller validating an
        // equippable-slot/equipment-compound field against
        // `from_name` would accept a group where exactly one slot
        // is required. Conversely every slot name is also a
        // single-slot group name, so the group table is exactly
        // the slot names plus those three.
        for group_only in ["any", "hand", "armor"] {
            assert_eq!(
                EquipmentSlot::from_name(group_only),
                None,
                "{group_only}"
            );
            assert!(EquipmentSlot::GROUP_NAMES.contains(&group_only));
            assert!(!EquipmentSlot::NAMES.contains(&group_only));
        }
        for slot in EquipmentSlot::ALL {
            assert!(
                EquipmentSlot::GROUP_NAMES.contains(&slot.name()),
                "{}",
                slot.name()
            );
            assert!(slot.in_group(slot.name()), "{}", slot.name());
        }
        assert_eq!(
            EquipmentSlot::GROUP_NAMES.len(),
            EquipmentSlot::NAMES.len() + 3
        );
    }

    #[test]
    fn group_from_name_dispatch_is_exact() {
        use EquipmentSlotGroup as G;
        // Regression: `from_name` dispatches on the first byte,
        // so the bucket for a shared initial (`any`/`armor`,
        // `hand`/`head`) is load-bearing -- a wrong bucket would
        // resolve a group name to the wrong group (e.g. `hand`
        // to `head`) while every name still looked valid. Pin
        // each name to its own group and position, and pin
        // near-miss spellings to `None`.
        for (index, group) in G::ALL.into_iter().enumerate() {
            assert_eq!(G::NAMES[index], group.name(), "{index}");
            assert_eq!(EquipmentSlot::GROUP_NAMES[index], group.name(), "{index}");
            assert_eq!(G::from_name(group.name()), Some(group), "{}", group.name());
            assert_eq!(G::from_name(G::NAMES[index]), Some(G::ALL[index]), "{index}");
            let name = group.name();
            assert_eq!(G::from_name(&name[..name.len() - 1]), None, "{name} truncated");
            assert_eq!(G::from_name(&format!("{name}x")), None, "{name} extended");
            assert_eq!(G::from_name(&name.to_uppercase()), None, "{name} uppercased");
            for slot in EquipmentSlot::ALL {
                assert_eq!(
                    slot.in_group(name),
                    group.test(slot),
                    "{name}/{}",
                    slot.name()
                );
            }
        }
        // Same-length confusables resolve to distinct groups, not
        // to whichever the scan reaches first.
        assert_eq!(G::from_name("hand"), Some(G::Hand));
        assert_eq!(G::from_name("head"), Some(G::Head));
        assert_eq!(G::from_name("feet"), Some(G::Feet));
        assert_eq!(G::from_name("legs"), Some(G::Legs));
        assert_eq!(G::from_name("body"), Some(G::Body));
        assert_eq!(G::from_name("chest"), Some(G::Chest));
        assert_eq!(G::from_name("armor"), Some(G::Armor));
    }

    #[test]
    fn group_from_name_first_byte_dispatch_never_guesses() {
        use EquipmentSlot::*;
        use EquipmentSlotGroup as G;
        // Regression for the first-byte dispatch: sharing an
        // initial with a group must never resolve to that group
        // without the full name matching, and the two shared
        // buckets (`any`/`armor`, `hand`/`head`) must stay
        // distinct in membership, not just in identity.
        const ARMOR: Option<G> = G::from_name("armor");
        assert_eq!(ARMOR, Some(G::Armor));
        for near_miss in [
            "", "a", "an", "anyx", "arm", "armorx", "apple", "axe", "h", "hands",
            "heads", "helmet", "main", "off", "leg", "chestplate", "bodyx",
            "saddles", "éarmor",
        ] {
            assert_eq!(G::from_name(near_miss), None, "{near_miss:?}");
            for slot in EquipmentSlot::ALL {
                assert!(!slot.in_group(near_miss), "{near_miss:?}/{}", slot.name());
            }
        }
        assert!(MainHand.in_group("any") && !MainHand.in_group("armor"));
        assert!(Body.in_group("any") && Body.in_group("armor"));
        assert!(Saddle.in_group("any") && !Saddle.in_group("armor"));
        assert!(MainHand.in_group("hand") && !MainHand.in_group("head"));
        assert!(Head.in_group("head") && !Head.in_group("hand"));
    }

    #[test]
    fn reverse_lookups_dispatch_and_arithmetic_inverses_are_exact() {
        use EquipmentSlot::*;
        // Regression: `from_name` dispatches on the first byte,
        // which is only sound while every slot name starts with
        // a distinct byte -- pin that precondition, each name to
        // its own slot, and same-initial near-misses to `None`
        // (a wrong bucket would resolve e.g. `helmet` to `head`
        // or `chestplate` to `chest`).
        for slot in EquipmentSlot::ALL {
            assert_eq!(EquipmentSlot::from_name(slot.name()), Some(slot));
            for other in EquipmentSlot::ALL {
                if other != slot {
                    assert_ne!(
                        other.name().as_bytes()[0],
                        slot.name().as_bytes()[0],
                        "{}/{} share an initial",
                        slot.name(),
                        other.name()
                    );
                }
            }
        }
        for near_miss in [
            "", "m", "main", "mainhandx", "off", "fee", "leg", "chestplate",
            "helmet", "bod", "saddles", "boots", "Head", "éhead",
        ] {
            assert_eq!(
                EquipmentSlot::from_name(near_miss),
                None,
                "{near_miss:?}"
            );
        }
        // Regression: the index inverses are arithmetic, not
        // scans of the forward tables, so pin them against
        // those tables over the whole neighbourhood of the
        // equipment range -- an off-by-one at a boundary
        // (35/36, 39/40, 42/43, armour 3/4) must fail here
        // even though each direction looks plausible alone.
        for index in -5..=50 {
            let expected = usize::try_from(index).ok().and_then(|index| {
                EquipmentSlot::ALL
                    .into_iter()
                    .find(|slot| slot.inventory_slot() == Some(index))
            });
            assert_eq!(
                EquipmentSlot::from_inventory_slot(index),
                expected,
                "inventory index {index}"
            );
        }
        for index in 0..=16 {
            let expected = EquipmentSlot::ALL
                .into_iter()
                .find(|slot| slot.bedrock_armor_index() == Some(index));
            assert_eq!(
                EquipmentSlot::from_bedrock_armor_index(index),
                expected,
                "bedrock armour index {index}"
            );
        }
        assert_eq!(
            [0, 1, 2, 3].map(EquipmentSlot::from_bedrock_armor_index),
            [Some(Head), Some(Chest), Some(Legs), Some(Feet)]
        );
        assert_eq!(EquipmentSlot::from_inventory_slot(39), Some(Head));
        assert_eq!(EquipmentSlot::from_inventory_slot(40), Some(OffHand));
    }

    #[test]
    fn bedrock_location_length_dispatch_never_guesses() {
        use EquipmentSlot::*;
        // Regression: `from_bedrock_location_name` dispatches
        // on length (plus byte 11 for the four 15-byte armour
        // locations) instead of scanning every spelling, which
        // is only sound while those lengths/initials stay as
        // pinned here -- a respelled location must fail this
        // test, not silently fall into the wrong bucket. Pin
        // each spelling's length, its slot, and (for the
        // shared length) its distinguishing byte.
        let expected = [
            (MainHand, "slot.weapon.mainhand", 20),
            (OffHand, "slot.weapon.offhand", 19),
            (Feet, "slot.armor.feet", 15),
            (Legs, "slot.armor.legs", 15),
            (Chest, "slot.armor.chest", 16),
            (Head, "slot.armor.head", 15),
            (Body, "slot.armor.body", 15),
            (Saddle, "slot.saddle", 11),
        ];
        for (slot, location, len) in expected {
            assert_eq!(slot.bedrock_location_name(), location, "{}", slot.name());
            assert_eq!(location.len(), len, "{location}");
            assert_eq!(
                EquipmentSlot::from_bedrock_location_name(location),
                Some(slot),
                "{location}"
            );
        }
        for (slot, initial) in [(Feet, b'f'), (Legs, b'l'), (Head, b'h'), (Body, b'b')] {
            assert_eq!(
                slot.bedrock_location_name().as_bytes()[11],
                initial,
                "{}",
                slot.name()
            );
        }
        // The 10-byte bare alias still resolves to the body
        // slot, and const evaluation still works through the
        // dispatch.
        const ALIAS: Option<EquipmentSlot> =
            EquipmentSlot::from_bedrock_location_name("slot.armor");
        const SADDLE: Option<EquipmentSlot> =
            EquipmentSlot::from_bedrock_location_name("slot.saddle");
        assert_eq!(ALIAS, Some(Body));
        assert_eq!(SADDLE, Some(Saddle));
        // Same-length (and, for armour, same-initial)
        // near-misses must resolve to `None`, never to the
        // bucket's slot: the dispatch narrows, the full
        // comparison decides.
        for near_miss in [
            "slot.armoX",           // 10, alias bucket
            "slot.saddlx",          // 11, saddle bucket
            "slot.armor.fake",      // 15, feet bucket
            "slot.armor.legx",      // 15, legs bucket
            "slot.armor.helm",      // 15, head bucket
            "slot.armor.bodx",      // 15, body bucket
            "slot.armor.chesx",     // 16, chest bucket
            "slot.weapon.offhanx",  // 19, offhand bucket
            "slot.weapon.mainhanx", // 20, mainhand bucket
            "xxxx.armor.feet",      // right length/initial, wrong prefix
            "slotXarmor.feet",
            "slot.armor.feetx", // 16, but not chest
            "slot.armor.fee",   // truncated
            "slot.saddle.",     // extended into no bucket
            "",
        ] {
            assert_eq!(
                EquipmentSlot::from_bedrock_location_name(near_miss),
                None,
                "{near_miss:?}"
            );
        }
    }

    #[test]
    fn str_eq_word_chunks_are_exact_at_every_position() {
        // Regression: `str_eq` compares whole words (8-byte
        // chunks plus an overlapping final chunk at >= 8 bytes,
        // first/final 4-byte words at 4..=7, bytes below that)
        // instead of one byte at a time. A chunk-boundary slip
        // (e.g. a final chunk that starts past the loop's
        // coverage) would silently accept a spelling differing
        // only in the uncovered gap, so mutate every byte
        // position of a spelling from every length branch --
        // including lengths past the longest real spelling
        // (20), where the chunk loop iterates more than twice.
        const LONG_EQ: bool = str_eq("slot.weapon.mainhand", "slot.weapon.mainhand");
        const LONG_NE: bool = str_eq("slot.weapon.mainhanx", "slot.weapon.mainhand");
        assert!(LONG_EQ && !LONG_NE);
        for spelling in [
            "any",                    // 3: byte loop
            "head",                   // 4: one word
            "chest",                  // 5: overlapping words
            "saddle",                 // 6
            "offhand",                // 7
            "mainhand",               // 8: one chunk
            "slot.armor",             // 10: chunk + overlap
            "slot.saddle",            // 11
            "slot.armor.head",        // 15
            "slot.armor.chest",       // 16: two chunks
            "slot.weapon.offhand",    // 19
            "slot.weapon.mainhand",   // 20: longest real spelling
            "slot.weapon.mainhandx",  // 21: past every real spelling
            "0123456789abcdef0123456789abcdef", // 32: loop + final chunk
        ] {
            assert!(str_eq(spelling, spelling), "{spelling}");
            assert!(!str_eq(spelling, &format!("{spelling}x")), "{spelling} extended");
            assert!(
                !str_eq(spelling, &spelling[..spelling.len() - 1]),
                "{spelling} truncated"
            );
            for position in 0..spelling.len() {
                let mut mutated = spelling.as_bytes().to_vec();
                mutated[position] = if mutated[position] == b'x' { b'y' } else { b'x' };
                let mutated = String::from_utf8(mutated).unwrap();
                assert!(
                    !str_eq(&mutated, spelling),
                    "{spelling} mutated at {position}: {mutated}"
                );
                assert!(
                    !str_eq(spelling, &mutated),
                    "{spelling} mutated at {position} (swapped): {mutated}"
                );
            }
        }
        assert!(str_eq("", ""));
        assert!(!str_eq("", "any"));
    }

    #[test]
    fn spelling_tables_are_indexed_by_ordinal_without_drift() {
        use EquipmentSlot::*;
        // Regression: `name`/`bedrock_location_name` index the
        // ordinal-ordered `NAMES`/`BEDROCK_LOCATION_NAMES` tables
        // instead of matching on the slot (the match compiled to
        // an indirect jump table per lookup). The tables are now
        // the spelling owners, so pin every variant to its own
        // name/location with expectations keyed by variant, not
        // by position: reordering the enum or either table must
        // fail here, not silently rename a slot or its Bedrock
        // location while every round-trip still agrees.
        const HEAD_NAME: &str = Head.name();
        const HEAD_LOCATION: &str = Head.bedrock_location_name();
        assert_eq!(HEAD_NAME, "head");
        assert_eq!(HEAD_LOCATION, "slot.armor.head");
        for slot in EquipmentSlot::ALL {
            let (name, location) = match slot {
                MainHand => ("mainhand", "slot.weapon.mainhand"),
                OffHand => ("offhand", "slot.weapon.offhand"),
                Feet => ("feet", "slot.armor.feet"),
                Legs => ("legs", "slot.armor.legs"),
                Chest => ("chest", "slot.armor.chest"),
                Head => ("head", "slot.armor.head"),
                Body => ("body", "slot.armor.body"),
                Saddle => ("saddle", "slot.saddle"),
            };
            assert_eq!(slot.name(), name, "{slot:?}");
            assert_eq!(slot.bedrock_location_name(), location, "{slot:?}");
            assert_eq!(EquipmentSlot::NAMES[slot.ordinal()], name, "{slot:?}");
            assert_eq!(
                EquipmentSlot::BEDROCK_LOCATION_NAMES[slot.ordinal()],
                location,
                "{slot:?}"
            );
            // The reverse lookups still resolve through the
            // indexed spellings to this exact slot.
            assert_eq!(EquipmentSlot::from_name(name), Some(slot), "{name}");
            assert_eq!(
                EquipmentSlot::from_bedrock_location_name(location),
                Some(slot),
                "{location}"
            );
        }
    }

    #[test]
    fn ordinal_match_and_delegating_inverses_are_exact() {
        use EquipmentSlot::*;
        // Regression: `from_ordinal` matches by variant instead
        // of indexing `ALL` (the discriminant is the ordinal, so
        // the match is a range check plus the identity, with no
        // dependent table load), and the inventory/Bedrock-armour
        // inverses delegate to it with a computed ordinal. Pin
        // every ordinal to its variant independently of `ALL`'s
        // order -- a swapped match arm would otherwise silently
        // rename a slot in all three lookups at once -- and pin
        // the delegated inverses and their boundaries exactly.
        const BY_ORDINAL: [Option<EquipmentSlot>; 8] = [
            EquipmentSlot::from_ordinal(0),
            EquipmentSlot::from_ordinal(1),
            EquipmentSlot::from_ordinal(2),
            EquipmentSlot::from_ordinal(3),
            EquipmentSlot::from_ordinal(4),
            EquipmentSlot::from_ordinal(5),
            EquipmentSlot::from_ordinal(6),
            EquipmentSlot::from_ordinal(7),
        ];
        assert_eq!(
            BY_ORDINAL,
            [
                Some(MainHand),
                Some(OffHand),
                Some(Feet),
                Some(Legs),
                Some(Chest),
                Some(Head),
                Some(Body),
                Some(Saddle),
            ]
        );
        for (ordinal, slot) in BY_ORDINAL.into_iter().enumerate() {
            assert_eq!(slot.map(EquipmentSlot::ordinal), Some(ordinal));
            assert_eq!(EquipmentSlot::ALL[ordinal].ordinal(), ordinal);
        }
        assert_eq!(EquipmentSlot::from_ordinal(8), None);
        assert_eq!(EquipmentSlot::from_ordinal(usize::MAX), None);
        // The delegating inverses land on the same variants the
        // forward tables name, at and past their boundaries.
        assert_eq!(
            [36, 37, 38, 39, 40, 41, 42]
                .map(EquipmentSlot::from_inventory_slot),
            [
                Some(Feet),
                Some(Legs),
                Some(Chest),
                Some(Head),
                Some(OffHand),
                Some(Body),
                Some(Saddle),
            ]
        );
        assert_eq!(EquipmentSlot::from_inventory_slot(35), None);
        assert_eq!(EquipmentSlot::from_inventory_slot(43), None);
        assert_eq!(
            [0, 1, 2, 3].map(EquipmentSlot::from_bedrock_armor_index),
            [Some(Head), Some(Chest), Some(Legs), Some(Feet)]
        );
        assert_eq!(EquipmentSlot::from_bedrock_armor_index(4), None);
        assert_eq!(
            EquipmentSlot::from_bedrock_armor_index(usize::MAX),
            None
        );
    }
}
