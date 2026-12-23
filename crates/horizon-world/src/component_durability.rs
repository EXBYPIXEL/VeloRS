//! Durability backed by native-style component prototypes and patches.
//! Other item components and item identity are supplied by the containing stack.
//!
//! Horizon copy (`ItemStack` MAX_DAMAGE / DAMAGE / UNBREAKABLE component
//! reads: `getMaxDamage`, `getDamageValue` clamped to `0..=max`,
//! `isDamageableItem`, `isDamaged`, `nextDamageWillBreak`), harmonized to
//! Bedrock in `ComponentDurability::bedrock`. Wear ordering is NOT
//! duplicated here: `item_durability::hurt_and_break` /
//! `hurt_without_breaking` own it over this storage (live caller:
//! `src/inventory.rs` `Inventory::damage_ref`, whose side-table write /
//! re-id / break-and-purge is the output effect). That path is the only
//! production caller (grep-verified; no re-export): it uses `bedrock`,
//! `is_damageable`, `damage`, `max_damage`, `is_broken`, and the
//! `DurabilityStorage` writes driven by `hurt_and_break` /
//! `hurt_without_breaking`. Everything else here is crate-private until
//! a real caller appears, not public surface by default.
use crate::{
    component_patch::{ComponentMap, MissingPrototype, Patch, Prototype},
    item_durability::DurabilityStorage,
};
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Key {
    MaxDamage,
    Damage,
    Unbreakable,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Change {
    MaxDamage(Option<i32>),
    Damage(Option<i32>),
    Unbreakable(bool),
}
impl Change {
    fn parts(self) -> (Key, Option<i32>) {
        match self {
            Self::MaxDamage(v) => (Key::MaxDamage, v),
            Self::Damage(v) => (Key::Damage, v),
            Self::Unbreakable(v) => (Key::Unbreakable, v.then_some(0)),
        }
    }
    fn from_parts(key: Key, v: Option<i32>) -> Self {
        match key {
            Key::MaxDamage => Self::MaxDamage(v),
            Key::Damage => Self::Damage(v),
            Key::Unbreakable => Self::Unbreakable(v.is_some()),
        }
    }
}
#[derive(Clone, Debug)]
pub(crate) struct DurabilityPrototype(Prototype<Key, i32>);
impl DurabilityPrototype {
    pub(crate) fn new(changes: impl IntoIterator<Item = Change>) -> Self {
        // Only three keys exist, so dedup in a stack array instead
        // of a scratch `Vec`: `Prototype::new` allocates the final
        // storage either way, and the scratch only added a heap
        // allocation to every prototype build. Order is preserved
        // exactly: a duplicate keeps its first insertion position,
        // a removal compacts, and a later reinsertion appends at
        // the end, as the `Vec` version did. A push only happens
        // for an absent key, so `len` never reaches the array size
        // before the push.
        let mut entries: [Option<(Key, i32)>; 3] = [None; 3];
        let mut len = 0;
        for change in changes {
            let (k, v) = change.parts();
            let i = entries[..len]
                .iter()
                .position(|entry| matches!(entry, Some((key, _)) if *key == k));
            match (v, i) {
                (Some(v), Some(i)) => entries[i] = Some((k, v)),
                (Some(v), None) => {
                    entries[len] = Some((k, v));
                    len += 1;
                }
                (None, Some(i)) => {
                    entries.copy_within(i + 1..len, i);
                    len -= 1;
                    entries[len] = None;
                }
                (None, None) => {}
            }
        }
        Self(Prototype::new(entries.into_iter().flatten()))
    }
}
#[derive(Clone, Debug)]
pub(crate) struct DurabilityPatch(Patch<Key, i32>);
impl DurabilityPatch {
    pub(crate) fn new(changes: impl IntoIterator<Item = Change>) -> Self {
        Self(Patch::new(changes.into_iter().map(Change::parts)))
    }
    pub(crate) fn changes(&self) -> impl Iterator<Item = Change> + '_ {
        self.0
            .entries()
            .iter()
            .map(|(k, v)| Change::from_parts(*k, *v))
    }
}
#[derive(Clone, Debug)]
pub struct ComponentDurability {
    pub(crate) count: i32,
    pub(crate) air: bool,
    components: ComponentMap<Key, i32>,
}
impl ComponentDurability {
    pub(crate) fn new(prototype: &DurabilityPrototype, count: i32, air: bool) -> Self {
        Self {
            count,
            air,
            components: ComponentMap::new(prototype.0.clone()),
        }
    }
    pub(crate) fn from_patch(
        prototype: &DurabilityPrototype,
        patch: &DurabilityPatch,
        count: i32,
        air: bool,
    ) -> Self {
        Self {
            count,
            air,
            components: ComponentMap::from_patch(prototype.0.clone(), &patch.0),
        }
    }
    pub(crate) fn is_empty(&self) -> bool {
        self.air || self.count <= 0
    }
    pub(crate) fn count(&self) -> i32 {
        if self.is_empty() { 0 } else { self.count }
    }
    /// Raw storage remains present while the containing item stack is empty.
    pub(crate) fn raw_component(&self, key: Key) -> Option<i32> {
        self.components.get(&key).copied()
    }
    /// Previous effective change, losslessly: `Change` itself encodes
    /// absence (`MaxDamage(None)` / `Unbreakable(false)`), so wrapping
    /// it in `Option` only conflated that with no previous value.
    pub(crate) fn set(&mut self, change: Change) -> Result<Change, MissingPrototype> {
        let (k, v) = change.parts();
        self.components
            .set(k, v)
            .map(|old| Change::from_parts(k, old))
    }
    pub(crate) fn remove(&mut self, key: Key) -> Change {
        Change::from_parts(key, self.components.remove(key))
    }
    pub(crate) fn apply_patch(&mut self, patch: &DurabilityPatch) {
        self.components.apply_patch(&patch.0);
    }
    pub(crate) fn restore_patch(&mut self, patch: &DurabilityPatch) {
        self.components.restore_patch(&patch.0);
    }
    pub(crate) fn as_patch(&self) -> DurabilityPatch {
        DurabilityPatch(self.components.as_patch())
    }
    /// Horizon `getMaxDamage`: a plain component read with no
    /// empty gate (only `isDamageableItem` gates on emptiness),
    /// so the wear state stays readable after `hurt_and_break`
    /// shrinks a broken stack to count 0.
    pub fn max_damage(&self) -> i32 {
        self.raw_component(Key::MaxDamage).unwrap_or(0)
    }
    /// Horizon `getDamageValue`: component read clamped to
    /// `0..=max`, likewise not empty-gated. A non-positive max
    /// (unrepresentable in vanilla component data) clamps wear
    /// to 0 instead of leaking a negative damage value.
    pub fn damage(&self) -> i32 {
        // Absent or non-positive wear clamps to 0 for every max
        // (the clamp ceiling is `max.max(0)`, never negative), so
        // pristine stacks -- the common read -- skip the second
        // component scan for max entirely.
        match self.raw_component(Key::Damage) {
            Some(raw) if raw > 0 => raw.clamp(0, self.max_damage().max(0)),
            _ => 0,
        }
    }
    pub(crate) fn set_damage(&mut self, value: i32) -> Result<(), MissingPrototype> {
        // Never manufacture components (same contract as
        // `item_durability::DurabilityStack::set_damage`): writing
        // wear onto a stack with no max/damage component made an
        // undamageable stack carry a damage patch, and a max-only
        // stack damageable (broken at the cap) -- the wear paths
        // only write after the `is_damageable` gate, so this
        // loses no live path. A damage-only stack keeps its raw
        // wear instead of being clamped to 0 against a missing max.
        // Fetch max once and reuse it for the clamp: each
        // `raw_component` is a linear scan of patch then prototype,
        // and the old shape scanned for max twice per write.
        let Some(max) = self.raw_component(Key::MaxDamage) else {
            return Ok(());
        };
        if self.raw_component(Key::Damage).is_none() {
            return Ok(());
        }
        self.set(Change::Damage(Some(value.clamp(0, max.max(0)))))
            .map(|_| ())
    }
    /// Effective (max, raw wear, unbreakable) for the four verdicts
    /// below, in one `entries()` pass instead of three
    /// `raw_component` scans (each rescanning patch then
    /// prototype): on the live bedrock shape (prototype max+damage,
    /// patch empty or one wear entry) that is 5-6 key comparisons
    /// down to 0-2. `entries()` yields exactly the effective
    /// components -- patched values first, removal markers vanish,
    /// untouched prototype values follow -- and keys are unique by
    /// construction (`Prototype`/`Patch` dedup, `set` maintains
    /// it), so no key can overwrite another. A non-positive max
    /// or an unbreakable marker fails every verdict, so the pass
    /// stops there, keeping the old short-circuit; the returned
    /// tuple is verdict-only, not a general component read.
    fn verdict_components(&self) -> (i32, Option<i32>, bool) {
        let mut max = 0;
        let mut raw_damage = None;
        for (key, value) in self.components.entries() {
            match key {
                Key::MaxDamage => {
                    if *value <= 0 {
                        return (*value, None, false);
                    }
                    max = *value;
                }
                Key::Damage => raw_damage = Some(*value),
                Key::Unbreakable => return (0, None, true),
            }
        }
        (max, raw_damage, false)
    }
    pub fn is_damageable(&self) -> bool {
        if self.is_empty() {
            return false;
        }
        let (max, raw_damage, unbreakable) = self.verdict_components();
        max > 0 && !unbreakable && raw_damage.is_some()
    }
    pub(crate) fn is_damaged(&self) -> bool {
        // `is_damageable() && damage() > 0`: with max > 0 the
        // clamped damage is positive exactly when the raw wear is.
        if self.is_empty() {
            return false;
        }
        let (max, raw_damage, unbreakable) = self.verdict_components();
        max > 0 && !unbreakable && raw_damage.is_some_and(|raw| raw > 0)
    }
    /// Break verdict (`damage >= max` in Horizon's apply-damage
    /// step), deliberately NOT empty-gated: `hurt_and_break`
    /// shrinks the stack to count 0 as part of breaking, and
    /// the live caller reads this verdict afterwards to purge
    /// the slot -- gating on `is_damageable` here made every
    /// count-1 break read back as unbroken with damage 0, so
    /// the item was rewritten pristine instead of breaking.
    /// Component-presence gates keep undamageable/unbreakable
    /// stacks (and air) from ever reading as broken.
    pub fn is_broken(&self) -> bool {
        // With max > 0, clamped damage reaches the cap exactly
        // when raw wear does.
        if self.air {
            return false;
        }
        let (max, raw_damage, unbreakable) = self.verdict_components();
        max > 0 && !unbreakable && raw_damage.is_some_and(|raw| raw >= max)
    }
    pub(crate) fn next_damage_will_break(&self) -> bool {
        // The clamp must stay: negative raw wear clamps to 0,
        // which already breaks next hit when max is 1.
        if self.is_empty() {
            return false;
        }
        let (max, raw_damage, unbreakable) = self.verdict_components();
        max > 0
            && !unbreakable
            && raw_damage.is_some_and(|raw| raw.clamp(0, max) >= max - 1)
    }
    /// Bedrock harmonization: the item catalog's max durability is
    /// the prototype (`minecraft:max_damage` + pristine
    /// `minecraft:damage` 0, both absent when undamageable) and the
    /// stack's stored wear is the patch over it, so a pristine
    /// stack carries no patch entry exactly like a vanilla stack.
    pub fn bedrock(max_damage: i32, damage: i64, count: i32, air: bool) -> Self {
        // Air's prototype carries no durability components, so a
        // stale catalog max / side-table wear passed for an air
        // stack is dropped like an undamageable item's, instead
        // of leaking readable max/damage and a wear patch on a
        // stack that can never wear or break. (A count-0 non-air
        // stack keeps its components: the break verdict and wear
        // reads must survive `hurt_and_break`'s shrink.)
        if max_damage <= 0 || air {
            // The empty prototype is immutable and every mutation
            // lands in the per-stack patch, so share one instead
            // of allocating a fresh `Arc<Vec<_>>` per construction:
            // the live caller builds this for every damage attempt,
            // undamageable and air stacks included, only to read
            // `is_damageable() == false` back. (The empty patch
            // `ComponentMap::new` allocates remains; that storage
            // is `component_patch`'s, not this file's.)
            static EMPTY: std::sync::OnceLock<DurabilityPrototype> =
                std::sync::OnceLock::new();
            let empty = EMPTY.get_or_init(|| DurabilityPrototype::new([]));
            return Self::new(empty, count, air);
        }
        // Keys are distinct by construction, so build the
        // prototype directly instead of paying
        // `DurabilityPrototype::new`'s dedup scan and scratch
        // Vec on every construction.
        let prototype = DurabilityPrototype(Prototype::new([
            (Key::MaxDamage, max_damage),
            (Key::Damage, 0),
        ]));
        // Stored wear is clamped into the component range exactly
        // like `setDamageValue`: negative is pristine (no patch
        // entry), over-cap is stored at the cap, and an
        // undamageable stack never carries a damage patch. A
        // pristine stack skips the empty patch entirely instead
        // of allocating one only for `from_patch` to clone it.
        let worn = damage.clamp(0, i64::from(max_damage)) as i32;
        if worn == 0 {
            Self::new(&prototype, count, air)
        } else {
            let patch = DurabilityPatch::new([Change::Damage(Some(worn))]);
            Self::from_patch(&prototype, &patch, count, air)
        }
    }
    pub(crate) fn grow(&mut self, amount: i32) {
        // Plain count arithmetic like Horizon's grow/shrink: basing
        // this on the masked `count()` (0 while empty) resurrected a
        // stack shrunk below zero and invented count on air.
        self.count = self.count.wrapping_add(amount);
    }
    pub(crate) fn shrink(&mut self, amount: i32) {
        self.grow(amount.wrapping_neg());
    }
}
impl DurabilityStorage for ComponentDurability {
    type Error = MissingPrototype;
    fn is_damageable(&self) -> bool {
        self.is_damageable()
    }
    fn damage(&self) -> i32 {
        self.damage()
    }
    fn max_damage(&self) -> i32 {
        self.max_damage()
    }
    fn set_damage(&mut self, value: i32) -> Result<(), Self::Error> {
        self.set_damage(value)
    }
    fn is_broken(&self) -> bool {
        self.is_broken()
    }
    fn shrink(&mut self, amount: i32) {
        self.shrink(amount);
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bedrock_prototype_and_patch() {
        let pristine = ComponentDurability::bedrock(1561, 0, 1, false);
        assert!(pristine.is_damageable());
        assert_eq!(pristine.max_damage(), 1561);
        assert_eq!(pristine.damage(), 0);
        assert_eq!(pristine.as_patch().changes().count(), 0);
        let worn = ComponentDurability::bedrock(1561, 40, 1, false);
        assert_eq!(worn.damage(), 40);
        assert!(worn.is_damaged());
        assert_eq!(
            worn.as_patch().changes().collect::<Vec<_>>(),
            vec![Change::Damage(Some(40))]
        );
        // Undamageable / air / empty stacks are never damageable,
        // and an undamageable stack carries no damage patch even
        // when stale wear sits in the side table.
        for stack in [
            ComponentDurability::bedrock(0, 40, 1, false),
            ComponentDurability::bedrock(1561, 0, 1, true),
            ComponentDurability::bedrock(1561, 0, 0, false),
        ] {
            assert!(!stack.is_damageable());
        }
        let stick = ComponentDurability::bedrock(0, 40, 1, false);
        assert_eq!(stick.raw_component(Key::Damage), None);
        assert_eq!(stick.as_patch().changes().count(), 0);
        // Air likewise drops stale catalog max / side-table wear:
        // no max/damage components and no wear patch leak onto a
        // stack that can never wear or break.
        let air = ComponentDurability::bedrock(1561, 40, 1, true);
        assert_eq!(air.max_damage(), 0);
        assert_eq!(air.damage(), 0);
        assert_eq!(air.raw_component(Key::MaxDamage), None);
        assert_eq!(air.raw_component(Key::Damage), None);
        assert_eq!(air.as_patch().changes().count(), 0);
        assert!(!air.is_damageable());
        assert!(!air.is_broken());
        // Negative stored wear is pristine: clamped, no patch entry.
        let repaired = ComponentDurability::bedrock(1561, -5, 1, false);
        assert_eq!(repaired.damage(), 0);
        assert_eq!(repaired.as_patch().changes().count(), 0);
        // Undamageable/air stacks share one immutable empty
        // prototype: patching one must not leak components into
        // another built afterwards.
        let mut patched = ComponentDurability::bedrock(0, 0, 1, false);
        patched.set(Change::MaxDamage(Some(5))).unwrap();
        patched.set(Change::Damage(Some(5))).unwrap();
        assert!(patched.is_damageable());
        for stack in [
            ComponentDurability::bedrock(0, 40, 1, false),
            ComponentDurability::bedrock(1561, 40, 1, true),
        ] {
            assert_eq!(stack.raw_component(Key::MaxDamage), None);
            assert_eq!(stack.raw_component(Key::Damage), None);
            assert_eq!(stack.as_patch().changes().count(), 0);
            assert!(!stack.is_damageable());
        }
    }

    #[test]
    fn damage_clamps_breaks_at_cap_and_unbreakable_gates() {
        let mut sword = ComponentDurability::bedrock(10, 9, 1, false);
        assert!(sword.next_damage_will_break());
        assert!(!sword.is_broken());
        sword.set_damage(10).unwrap();
        assert!(sword.is_broken());
        // set_damage clamps into 0..=max like setDamageValue.
        sword.set_damage(99).unwrap();
        assert_eq!(sword.damage(), 10);
        sword.set_damage(-3).unwrap();
        assert_eq!(sword.damage(), 0);
        assert!(!sword.is_damaged());
        // Stored at/over the cap projects at the cap, already broken.
        let stale = ComponentDurability::bedrock(10, 99, 1, false);
        assert_eq!(stale.damage(), 10);
        assert!(stale.is_broken());
        assert_eq!(
            stale.as_patch().changes().collect::<Vec<_>>(),
            vec![Change::Damage(Some(10))]
        );
        // UNBREAKABLE in the prototype gates damageability even with
        // max/damage present (isDamageableItem).
        let prototype = DurabilityPrototype::new([
            Change::MaxDamage(Some(10)),
            Change::Damage(Some(3)),
            Change::Unbreakable(true),
        ]);
        let unbreakable = ComponentDurability::new(&prototype, 1, false);
        assert!(!unbreakable.is_damageable());
        assert!(!unbreakable.is_damaged());
        assert!(!unbreakable.is_broken());
        // set_damage never manufactures components: an undamageable
        // stack gains no damage patch, and a max-only stack does
        // not become damageable/broken by writing wear onto it.
        let mut stick = ComponentDurability::bedrock(0, 0, 1, false);
        stick.set_damage(5).unwrap();
        assert_eq!(stick.raw_component(Key::Damage), None);
        assert_eq!(stick.as_patch().changes().count(), 0);
        assert!(!stick.is_damageable());
        assert!(!stick.is_broken());
        let mut max_only = ComponentDurability::new(
            &DurabilityPrototype::new([Change::MaxDamage(Some(10))]),
            1,
            false,
        );
        max_only.set_damage(10).unwrap();
        assert_eq!(max_only.raw_component(Key::Damage), None);
        assert!(!max_only.is_damageable());
        assert!(!max_only.is_broken());
        // A damage-only stack keeps its raw wear: no max component
        // means no clamp-to-0 overwrite.
        let mut damage_only = ComponentDurability::new(
            &DurabilityPrototype::new([Change::Damage(Some(3))]),
            1,
            false,
        );
        damage_only.set_damage(0).unwrap();
        assert_eq!(damage_only.raw_component(Key::Damage), Some(3));
    }

    #[test]
    fn break_verdict_survives_the_break_shrink() {
        // hurt_and_break order: wear to the cap, verdict, then
        // shrink(1) -- and the live caller (inventory damage_ref)
        // reads is_broken only after that shrink. The verdict
        // and the component reads must survive count reaching 0,
        // while is_damageable (Horizon isDamageableItem) must not.
        let mut sword = ComponentDurability::bedrock(10, 9, 1, false);
        sword.set_damage(10).unwrap();
        assert!(sword.is_broken());
        sword.shrink(1);
        assert_eq!(sword.count(), 0);
        assert!(sword.is_empty());
        assert!(!sword.is_damageable());
        assert!(sword.is_broken());
        assert_eq!(sword.damage(), 10);
        assert_eq!(sword.max_damage(), 10);
        // An empty but unworn stack still reads its components
        // (getMaxDamage/getDamageValue have no empty gate) yet
        // is neither damageable, damaged, nor broken.
        let empty = ComponentDurability::bedrock(10, 4, 0, false);
        assert_eq!(empty.max_damage(), 10);
        assert_eq!(empty.damage(), 4);
        assert!(!empty.is_damageable());
        assert!(!empty.is_damaged());
        assert!(!empty.is_broken());
        // Undamageable and air stacks never read as broken,
        // shrunk or not.
        let mut stick = ComponentDurability::bedrock(0, 0, 1, false);
        stick.shrink(1);
        assert!(!stick.is_broken());
        assert!(!ComponentDurability::bedrock(10, 10, 1, true).is_broken());
        // A non-positive max component clamps wear to 0 rather
        // than leaking negative damage.
        let prototype = DurabilityPrototype::new([
            Change::MaxDamage(Some(-5)),
            Change::Damage(Some(3)),
        ]);
        let mut odd = ComponentDurability::new(&prototype, 1, false);
        assert_eq!(odd.damage(), 0);
        odd.set_damage(3).unwrap();
        assert_eq!(odd.damage(), 0);
        // A non-positive max is undamageable, never broken: wear
        // clamps to 0, and 0 >= max used to read as permanently
        // broken / next-hit-breaks for max 0 and negative max.
        assert!(!odd.is_damageable());
        assert!(!odd.is_broken());
        assert!(!odd.next_damage_will_break());
        let zero = ComponentDurability::new(
            &DurabilityPrototype::new([
                Change::MaxDamage(Some(0)),
                Change::Damage(Some(0)),
            ]),
            1,
            false,
        );
        assert!(!zero.is_damageable());
        assert!(!zero.is_broken());
        assert!(!zero.next_damage_will_break());
    }

    /// Mirrors inventory's `RolledDurabilityWorld`: Unbreaking already
    /// rolled by the caller, identity enchantment pipeline, break
    /// copy recorded instead of purged.
    struct RolledWorld {
        broken_copies: Vec<(i32, i32)>,
    }
    impl crate::item_durability::DurabilityWorld for RolledWorld {
        type Error = crate::component_patch::MissingPrototype;
        type Stack = ComponentDurability;
        fn storage_error(error: Self::Error) -> Self::Error {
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
            Ok(crate::item_durability::unenchanted_change(amount))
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
            copy: Self::Stack,
        ) -> Result<(), Self::Error> {
            self.broken_copies.push((copy.count(), copy.damage()));
            Ok(())
        }
    }

    #[test]
    fn wired_hurt_paths_match_inventory_damage_ref() {
        use crate::item_durability::{hurt_and_break, hurt_without_breaking};
        let mut world = RolledWorld { broken_copies: Vec::new() };
        // Ordinary wear: damage_ref writes durability.damage() back.
        let mut sword = ComponentDurability::bedrock(1561, 40, 1, false);
        hurt_and_break(&mut sword, &mut world, 5, true).unwrap();
        assert_eq!(sword.damage(), 45);
        assert_eq!(sword.count(), 1);
        assert!(!sword.is_broken());
        // Breaking hit: verdict and wear survive the shrink to 0,
        // which is what damage_ref reads to purge the slot; the
        // break copy is the pre-shrink stack.
        let mut worn = ComponentDurability::bedrock(10, 9, 1, false);
        hurt_and_break(&mut worn, &mut world, 1, true).unwrap();
        assert!(worn.is_broken());
        assert_eq!(worn.damage(), 10);
        assert_eq!(worn.count(), 0);
        assert_eq!(world.broken_copies, vec![(1, 10)]);
        // A huge clamped amount breaks, never repairs to pristine.
        let mut worn = ComponentDurability::bedrock(10, 9, 1, false);
        hurt_and_break(&mut worn, &mut world, i32::MAX, true).unwrap();
        assert!(worn.is_broken());
        assert_eq!(worn.damage(), 10);
        // Elytra path: caps at max-1, never breaks, no churn after.
        let mut elytra = ComponentDurability::bedrock(432, 430, 1, false);
        hurt_without_breaking(&mut elytra, &mut world, 5).unwrap();
        assert_eq!(elytra.damage(), 431);
        assert!(!elytra.is_broken());
        assert_eq!(elytra.count(), 1);
        hurt_without_breaking(&mut elytra, &mut world, 5).unwrap();
        assert_eq!(elytra.damage(), 431);
        // Undamageable stacks are untouched by either path.
        let mut stick = ComponentDurability::bedrock(0, 0, 1, false);
        hurt_and_break(&mut stick, &mut world, 5, true).unwrap();
        hurt_without_breaking(&mut stick, &mut world, 5).unwrap();
        assert_eq!(stick.count(), 1);
        assert!(!stick.is_broken());
    }

    #[test]
    fn single_fetch_verdicts_match_clamped_semantics() {
        // Regression for the single-fetch verdict rewrite: raw
        // wear outside 0..=max must keep the clamped verdicts.
        // Negative raw wear clamps to 0: not damaged, not broken,
        // yet at max 1 the next hit still breaks (0 >= max - 1).
        let negative = ComponentDurability::new(
            &DurabilityPrototype::new([
                Change::MaxDamage(Some(1)),
                Change::Damage(Some(-5)),
            ]),
            1,
            false,
        );
        assert_eq!(negative.damage(), 0);
        assert!(!negative.is_damaged());
        assert!(!negative.is_broken());
        assert!(negative.next_damage_will_break());
        // Over-cap raw wear is damaged, broken, and next-breaks;
        // exactly at cap - 1 is damaged and next-breaks unbroken.
        for (raw, broken) in [(9, false), (10, true), (99, true)] {
            let stack = ComponentDurability::new(
                &DurabilityPrototype::new([
                    Change::MaxDamage(Some(10)),
                    Change::Damage(Some(raw)),
                ]),
                1,
                false,
            );
            assert!(stack.is_damaged(), "raw {raw}");
            assert_eq!(stack.is_broken(), broken, "raw {raw}");
            assert!(stack.next_damage_will_break(), "raw {raw}");
        }
        // Unbreakable / empty / air gates survive the rewrite
        // even at over-cap raw wear.
        let unbreakable = ComponentDurability::new(
            &DurabilityPrototype::new([
                Change::MaxDamage(Some(10)),
                Change::Damage(Some(99)),
                Change::Unbreakable(true),
            ]),
            1,
            false,
        );
        assert!(!unbreakable.is_damaged());
        assert!(!unbreakable.is_broken());
        assert!(!unbreakable.next_damage_will_break());
        let empty = ComponentDurability::bedrock(10, 10, 0, false);
        assert!(!empty.is_damaged());
        assert!(!empty.next_damage_will_break());
        assert!(empty.is_broken());
        // Direct bedrock construction keeps the exact component
        // and patch shapes: pristine carries no patch, worn one
        // damage entry, over-cap stored at the cap.
        let pristine = ComponentDurability::bedrock(10, 0, 1, false);
        assert_eq!(pristine.raw_component(Key::MaxDamage), Some(10));
        assert_eq!(pristine.raw_component(Key::Damage), Some(0));
        assert_eq!(pristine.as_patch().changes().count(), 0);
        let over_cap = ComponentDurability::bedrock(10, i64::MAX, 1, false);
        assert_eq!(
            over_cap.as_patch().changes().collect::<Vec<_>>(),
            vec![Change::Damage(Some(10))]
        );
        assert!(over_cap.is_broken());
    }

    #[test]
    fn damage_read_keeps_clamped_values_on_every_branch() {
        // Regression for the pristine short-circuit in `damage()`:
        // absent/non-positive wear reads 0 without consulting max,
        // positive wear still clamps against it. Expected values
        // are the pre-change `raw.clamp(0, max.max(0))` results.
        for (max, raw, expected) in [
            (Some(10), Some(-5), 0),
            (Some(10), Some(0), 0),
            (Some(10), Some(1), 1),
            (Some(10), Some(10), 10),
            (Some(10), Some(99), 10),
            (Some(1), Some(99), 1),
            (Some(0), Some(5), 0),
            (Some(-5), Some(5), 0),
            (Some(-5), Some(-5), 0),
            (None, Some(5), 0),
            (None, Some(-5), 0),
            (Some(10), None, 0),
            (None, None, 0),
        ] {
            let stack = ComponentDurability::new(
                &DurabilityPrototype::new([Change::MaxDamage(max), Change::Damage(raw)]),
                1,
                false,
            );
            assert_eq!(stack.damage(), expected, "max {max:?} raw {raw:?}");
        }
        // Wear removed through the patch (not just absent from the
        // prototype) also reads pristine, and is not damageable.
        let mut worn = ComponentDurability::bedrock(10, 7, 1, false);
        assert_eq!(worn.damage(), 7);
        worn.set(Change::Damage(None)).unwrap();
        assert_eq!(worn.raw_component(Key::Damage), None);
        assert_eq!(worn.damage(), 0);
        assert!(!worn.is_damageable());
        assert!(!worn.is_broken());
    }

    #[test]
    fn prototype_dedup_keeps_values_and_insertion_order() {
        // Regression for the stack-array dedup in
        // `DurabilityPrototype::new` (no scratch `Vec`): the last
        // change per key wins, a duplicate keeps its first
        // insertion position, and all three keys fit at once.
        let prototype = DurabilityPrototype::new([
            Change::MaxDamage(Some(10)),
            Change::Damage(Some(3)),
            Change::Unbreakable(true),
            Change::MaxDamage(Some(20)),
        ]);
        let stack = ComponentDurability::new(&prototype, 1, false);
        assert_eq!(stack.raw_component(Key::MaxDamage), Some(20));
        assert_eq!(stack.raw_component(Key::Damage), Some(3));
        assert_eq!(stack.raw_component(Key::Unbreakable), Some(0));
        assert_eq!(
            stack
                .components
                .entries()
                .map(|(key, _)| *key)
                .collect::<Vec<_>>(),
            vec![Key::MaxDamage, Key::Damage, Key::Unbreakable]
        );
        // A removal compacts and a later reinsertion appends at
        // the end; removing an absent key is a no-op.
        let prototype = DurabilityPrototype::new([
            Change::MaxDamage(Some(10)),
            Change::Damage(Some(3)),
            Change::MaxDamage(None),
            Change::MaxDamage(Some(7)),
            Change::Unbreakable(false),
        ]);
        let stack = ComponentDurability::new(&prototype, 1, false);
        assert_eq!(stack.raw_component(Key::MaxDamage), Some(7));
        assert_eq!(stack.raw_component(Key::Damage), Some(3));
        assert_eq!(stack.raw_component(Key::Unbreakable), None);
        assert_eq!(
            stack
                .components
                .entries()
                .map(|(key, _)| *key)
                .collect::<Vec<_>>(),
            vec![Key::Damage, Key::MaxDamage]
        );
        assert!(stack.is_damageable());
        assert_eq!(stack.damage(), 3);
        // Removing everything leaves an empty prototype.
        let prototype = DurabilityPrototype::new([
            Change::MaxDamage(Some(10)),
            Change::Damage(Some(3)),
            Change::Damage(None),
            Change::MaxDamage(None),
        ]);
        let stack = ComponentDurability::new(&prototype, 1, false);
        assert_eq!(stack.components.entries().count(), 0);
        assert_eq!(stack.raw_component(Key::MaxDamage), None);
        assert_eq!(stack.raw_component(Key::Damage), None);
        assert!(!stack.is_damageable());
    }

    #[test]
    fn verdict_single_pass_matches_raw_component_semantics() {
        // Regression for `verdict_components`: one `entries()`
        // pass (early exit on non-positive max / unbreakable)
        // must keep the old three-scan verdicts for every
        // effective component shape, including patch removals
        // and restored orphan removals. Expected values are the
        // pre-change formulas over `raw_component` reads.
        let check = |stack: &ComponentDurability| {
            let max = stack.max_damage();
            let raw = stack.raw_component(Key::Damage);
            let unbreakable = stack.raw_component(Key::Unbreakable).is_some();
            assert_eq!(
                stack.is_damageable(),
                !stack.is_empty() && max > 0 && !unbreakable && raw.is_some()
            );
            assert_eq!(
                stack.is_damaged(),
                !stack.is_empty()
                    && max > 0
                    && !unbreakable
                    && raw.is_some_and(|raw| raw > 0)
            );
            assert_eq!(
                stack.is_broken(),
                !stack.air
                    && max > 0
                    && !unbreakable
                    && raw.is_some_and(|raw| raw >= max)
            );
            assert_eq!(
                stack.next_damage_will_break(),
                !stack.is_empty()
                    && max > 0
                    && !unbreakable
                    && raw.is_some_and(|raw| raw.clamp(0, max) >= max - 1)
            );
        };
        for max in [None, Some(-5), Some(0), Some(1), Some(10)] {
            for raw in [None, Some(-5), Some(0), Some(9), Some(10), Some(99)] {
                for unbreakable in [false, true] {
                    for (count, air) in [(1, false), (0, false), (1, true)] {
                        check(&ComponentDurability::new(
                            &DurabilityPrototype::new([
                                Change::MaxDamage(max),
                                Change::Damage(raw),
                                Change::Unbreakable(unbreakable),
                            ]),
                            count,
                            air,
                        ));
                    }
                }
            }
        }
        // Patch shapes `entries()` must project like raw reads:
        // worn, wear removed, unbreakable removed over a
        // prototype marker, max removed, restored orphan
        // removals, and a redundant restored patch.
        let mut worn = ComponentDurability::bedrock(10, 10, 1, false);
        check(&worn);
        worn.set(Change::Damage(None)).unwrap();
        check(&worn);
        assert!(!worn.is_broken());
        let mut gated = ComponentDurability::new(
            &DurabilityPrototype::new([
                Change::MaxDamage(Some(10)),
                Change::Damage(Some(10)),
                Change::Unbreakable(true),
            ]),
            1,
            false,
        );
        check(&gated);
        gated.set(Change::Unbreakable(false)).unwrap();
        check(&gated);
        assert!(gated.is_broken());
        let mut no_max = ComponentDurability::bedrock(10, 10, 1, false);
        no_max.set(Change::MaxDamage(None)).unwrap();
        check(&no_max);
        assert!(!no_max.is_broken());
        let mut orphan = ComponentDurability::bedrock(0, 0, 1, false);
        orphan.restore_patch(&DurabilityPatch::new([
            Change::Damage(None),
            Change::Unbreakable(false),
        ]));
        check(&orphan);
        let mut redundant = ComponentDurability::bedrock(10, 0, 1, false);
        redundant.restore_patch(&DurabilityPatch::new([
            Change::Damage(Some(0)),
            Change::MaxDamage(Some(10)),
        ]));
        check(&redundant);
        assert!(redundant.is_damageable());
    }

    #[test]
    fn set_remove_previous_and_count_arithmetic() {
        // Previous change is lossless, including absence: an absent
        // max reads back MaxDamage(None), absent unbreakable false.
        let mut stick = ComponentDurability::bedrock(0, 0, 1, false);
        assert_eq!(
            stick.set(Change::MaxDamage(Some(5))).unwrap(),
            Change::MaxDamage(None)
        );
        assert_eq!(
            stick.set(Change::MaxDamage(Some(6))).unwrap(),
            Change::MaxDamage(Some(5))
        );
        assert_eq!(stick.remove(Key::MaxDamage), Change::MaxDamage(Some(6)));
        assert_eq!(stick.remove(Key::MaxDamage), Change::MaxDamage(None));
        assert_eq!(
            stick.set(Change::Unbreakable(true)).unwrap(),
            Change::Unbreakable(false)
        );
        assert_eq!(
            stick.set(Change::Unbreakable(false)).unwrap(),
            Change::Unbreakable(true)
        );
        // Plain count arithmetic: shrinking below zero then growing
        // back only reaches zero, it does not resurrect the stack;
        // growing air never makes it damageable.
        let mut sword = ComponentDurability::bedrock(10, 0, 1, false);
        sword.shrink(2);
        assert_eq!(sword.count, -1);
        assert_eq!(sword.count(), 0);
        sword.grow(1);
        assert_eq!(sword.count(), 0);
        assert!(!sword.is_damageable());
        sword.grow(1);
        assert_eq!(sword.count(), 1);
        assert!(sword.is_damageable());
        let mut air = ComponentDurability::bedrock(10, 0, 1, true);
        air.grow(5);
        assert!(air.is_empty());
        assert_eq!(air.count(), 0);
        assert!(!air.is_damageable());
        assert!(!air.is_broken());
    }
}
