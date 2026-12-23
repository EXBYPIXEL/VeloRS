//! Owned item values. Registry-dependent validation belongs to the game's write boundary.
//!
//! Copied from Horizon `horizon-mod-vocab/src/item/item_stack.rs` with the
//! Wire derives and the host-backed methods (`hurt_and_break`, display
//! name/lore through a host, host-resolved NBT ids) removed; `to_nbt`
//! resolves the id through the shim's intern table instead.
use crate::ItemKey;
use horizon_core::nbt::{Compound, JavaString, Tag};
use horizon_core::provenance::StackId;
use std::num::NonZeroU32;
use std::sync::Arc;

/// A typed descriptor for one component in an item's component patch.
/// Implementations own the conversion between their value and Minecraft NBT.
pub trait Component {
    /// The value returned by this descriptor.
    type Value;
    /// Canonical component name, including its namespace.
    fn id(&self) -> &str;
    /// Decode a component value, refusing an incompatible NBT representation.
    fn decode(&self, value: &Tag) -> Option<Self::Value>;
    /// Encode a component value.
    fn encode(&self, value: Self::Value) -> Tag;
}

/// An owned component patch, independent of the engine's component representation.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct Components {
    patch: Compound,
}

impl Components {
    /// Borrow the raw component patch at an NBT boundary.
    pub fn as_nbt(&self) -> &Compound {
        &self.patch
    }
}
impl From<Compound> for Components {
    fn from(patch: Compound) -> Self {
        Self { patch }
    }
}
impl From<&Components> for Compound {
    fn from(value: &Components) -> Self {
        value.patch.clone()
    }
}

/// A nonempty, owned item value. Maxima are checked when the game accepts a write,
/// not by this record: item definitions and effective component overrides belong to the game.
/// The component patch is shared copy-on-write: `Clone` counts a reference instead of
/// copying it, the first write through a shared stack copies the patch once, and equality
/// of two stacks that still share it is a pointer comparison. An absent patch allocates nothing.
///
/// An untouched mutable stack hook argument retains its engine value without
/// write validation, even when the engine value exceeds effective maxima. Equality
/// with the snapshot passed to the listener determines whether it changed; a changed
/// argument is validated in full before committing any hook outputs.
/// A refused hook output retains its captured engine value. The clicked-slot bridge also
/// stages the slot, cursor and cancellation flags together. Independent host effects,
/// including storage writes, commands and messages, are not undone by output validation.
// no wire: decoding rejects zero counts through new and validates component patches through set_components; damage is applied through set_damage.
#[derive(Clone)]
#[non_exhaustive]
pub struct ItemStack {
    item: ItemKey,
    count: NonZeroU32,
    damage: Option<u32>,
    components: Option<Arc<Components>>,
    origin: StackId,
    nested: Vec<StackId>,
    flagged: bool,
    bundle_selected: i32,
}

impl PartialEq for ItemStack {
    fn eq(&self, other: &Self) -> bool {
        self.item == other.item
            && self.count == other.count
            && self.damage == other.damage
            && self.components == other.components
    }
}

impl Eq for ItemStack {}

impl std::fmt::Debug for ItemStack {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let mut stack = f.debug_struct("ItemStack");
        stack
            .field("item", &self.item)
            .field("count", &self.count)
            .field("damage", &self.damage)
            .field("components", &self.components);
        if self.origin.is_tracked() {
            stack.field("origin", &self.origin);
        }
        stack.finish()
    }
}

/// A stack operation could not represent the requested count.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum StackError {
    /// Empty stacks are represented by `None`, not by a zero-count item.
    Empty,
    /// Adding items would overflow the record's count.
    CountOverflow,
    /// Damage must be a nonnegative integer representable by u32.
    InvalidDamage,
    /// A patch and the damage field (or a patch value and removal) disagree.
    ConflictingDamage,
}
impl std::fmt::Display for StackError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Empty => f.write_str("an item stack must be nonempty"),
            Self::CountOverflow => f.write_str("item stack count overflow"),
            Self::InvalidDamage => f.write_str("invalid item damage"),
            Self::ConflictingDamage => f.write_str("conflicting item damage"),
        }
    }
}
impl std::error::Error for StackError {}

/// Why the game refused to accept an owned stack at a write boundary.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum StackWriteError {
    /// A text field failed component conversion before this write.
    Text(crate::text::TextFormError),
    /// The host has no game backend for this operation.
    Unavailable,
    /// The process-local key is not present in this game's item registry.
    UnknownItem,
    /// The count is above the effective stack limit.
    CountExceeded {
        /// Effective maximum, including component overrides.
        maximum: u32,
    },
    /// The damage is above the effective durability limit.
    DamageExceeded {
        /// Effective maximum, including component overrides.
        maximum: u32,
    },
    /// A maximum is malformed or negative, or a stack limit lies outside 1..=99.
    InvalidMaximum,
    /// An engine result contained a zero-count stack instead of an empty slot.
    EmptyEngineStack,
    /// An engine snapshot's component patch was malformed or conflicted with its damage.
    InvalidComponents {
        /// The record-level normalization refusal.
        reason: StackError,
    },
    /// A consume or death-protection component could not decode its opaque effect payload.
    InvalidEffectPayload,
    /// A stack carries both maximum durability and a stack limit above one.
    StackableDamageable,
}

impl From<crate::text::TextFormError> for StackWriteError {
    fn from(error: crate::text::TextFormError) -> Self {
        Self::Text(error)
    }
}


/// The two nonempty portions of a consuming split. Either portion can be absent.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct StackSplit {
    /// Up to the requested number of items.
    pub taken: Option<ItemStack>,
    /// Items left after taking that portion.
    pub remainder: Option<ItemStack>,
}

/// The most lore lines the item packet reader takes.
#[allow(dead_code)]
const MAX_LORE_LINES: usize = 256;

impl ItemStack {
    /// Construct a nonempty stack. Registry maxima are validated by the game on writes.
    pub fn new(item: ItemKey, count: u32) -> Option<Self> {
        Some(Self {
            item,
            count: NonZeroU32::new(count)?,
            damage: None,
            components: None,
            origin: StackId::NONE,
            nested: Vec::new(),
            flagged: false,
            bundle_selected: -1,
        })
    }
    /// Construct a single item without a component patch.
    pub fn of(item: ItemKey) -> Self {
        Self {
            item,
            count: NonZeroU32::MIN,
            damage: None,
            components: None,
            origin: StackId::NONE,
            nested: Vec::new(),
            flagged: false,
            bundle_selected: -1,
        }
    }
    pub(crate) fn origin(&self) -> StackId {
        self.origin
    }

    /// The runtime bundle selection index; -1 means none. Carried
    /// separately from the component patch, as vanilla carries it on the
    /// stack snapshot rather than in saved components.
    pub fn bundle_selected(&self) -> i32 {
        self.bundle_selected
    }
    /// Set the runtime bundle selection index.
    pub fn set_bundle_selected(&mut self, selected: i32) {
        self.bundle_selected = selected;
    }

    pub(crate) fn set_origin(&mut self, origin: StackId) {
        self.origin = origin;
    }

    pub(crate) fn nested(&self) -> &[StackId] {
        &self.nested
    }

    pub(crate) fn set_nested(&mut self, nested: Vec<StackId>) {
        self.nested = nested;
    }

    pub(crate) fn set_flagged(&mut self, flagged: bool) {
        self.flagged = flagged;
    }

    /// Whether the server is holding this stack or an item inside it in quarantine.
    pub fn provenance_flagged(&self) -> bool {
        self.flagged
    }

    /// The process-local identity of this item.
    pub fn item(&self) -> ItemKey {
        self.item
    }
    /// The nonzero item count.
    pub fn count(&self) -> u32 {
        self.count.get()
    }
    /// Change the count without consulting the game. A refusal leaves the value unchanged.
    pub fn set_count(&mut self, count: u32) -> Result<(), StackError> {
        self.count = NonZeroU32::new(count).ok_or(StackError::Empty)?;
        Ok(())
    }
    /// Stored damage, or zero when no numeric damage override is present.
    /// A plain stack inherits its item's default. Some(0) is an explicit present zero;
    /// [`Self::clear_damage`] records removal of the default component instead.
    pub fn damage(&self) -> u32 {
        self.damage.unwrap_or(0)
    }
    /// The numeric damage override: None inherits the prototype unless the patch
    /// contains an explicit removal; Some(0) is a present zero-damage component.
    pub fn damage_component(&self) -> Option<u32> {
        self.damage
    }
    /// Set damage. The game checks the effective maximum when accepting this value.
    pub fn set_damage(&mut self, damage: u32) {
        self.damage = Some(damage);
        self.remove_patch_entries(&[JavaString::from("!minecraft:damage")]);
    }
    /// Remove the effective damage component, including an inherited default.
    /// The patch stores a real NBT removal, never a second numeric damage value.
    pub fn clear_damage(&mut self) {
        self.remove_component_value("minecraft:damage", true);
    }
    /// Whether a nonzero numeric damage override is stored on the stack.
    pub fn is_damaged(&self) -> bool {
        self.damage.is_some_and(|damage| damage != 0)
    }
    /// Add items. Overflow leaves the stack unchanged; registry maxima are checked on writes.
    pub fn grow(&mut self, count: u32) -> Result<(), StackError> {
        let count = self
            .count()
            .checked_add(count)
            .ok_or(StackError::CountOverflow)?;
        self.set_count(count)
    }
    /// Remove items, consuming the value so removing everything needs no empty sentinel.
    pub fn shrink(mut self, count: u32) -> Option<Self> {
        self.count = NonZeroU32::new(self.count().saturating_sub(count))?;
        Some(self)
    }
    /// Take up to `count` items. A full split moves the patch without cloning it.
    pub fn split(mut self, count: u32) -> StackSplit {
        if count == 0 {
            return StackSplit {
                taken: None,
                remainder: Some(self),
            };
        }
        if count >= self.count() {
            return StackSplit {
                taken: Some(self),
                remainder: None,
            };
        }
        let mut taken = self.clone();
        taken.count = NonZeroU32::new(count).expect("partial split is nonzero");
        self.count = NonZeroU32::new(self.count() - count).expect("partial split leaves items");
        StackSplit {
            taken: Some(taken),
            remainder: Some(self),
        }
    }
    /// Compare item identities, independent of count and components.
    pub fn same_item(&self, other: &Self) -> bool {
        self.item == other.item
    }
    /// Compare component patches and damage, independent of count and item identity.
    pub fn same_components(&self, other: &Self) -> bool {
        self.damage == other.damage && self.components == other.components
    }
    /// Whether these values have the same item and component patch.
    /// Capacity is a registry-dependent write-boundary check, not a promise of this predicate.
    pub fn is_stackable_with(&self, other: &Self) -> bool {
        self.same_item(other) && self.same_components(other)
    }
    /// Read a component with its typed descriptor.
    pub fn get<C: Component>(&self, component: &C) -> Option<C::Value> {
        if component.id() == "minecraft:damage" {
            return self
                .damage
                .and_then(|damage| component.decode(&unsigned_tag(damage)));
        }
        component.decode(
            self.components
                .as_ref()?
                .patch
                .get(&JavaString::from(component.id()))?,
        )
    }
    /// Replace a component value. Only stacks with a patch allocate component storage.
    pub fn set<C: Component>(&mut self, component: &C, value: C::Value) -> Result<(), StackError> {
        self.set_component_value(component.id(), component.encode(value))
    }
    pub(crate) fn set_component_value(&mut self, id: &str, value: Tag) -> Result<(), StackError> {
        if id == "minecraft:damage" {
            self.set_damage(damage_value(&value)?);
            return Ok(());
        }
        if id == "!minecraft:damage" {
            if !matches!(&value, Tag::Compound(value) if value.is_empty()) {
                return Err(StackError::InvalidDamage);
            }
            if self.damage.is_some() {
                return Err(StackError::ConflictingDamage);
            }
        }
        if nested_component(id) && self.component_value(id) != Some(&value) {
            self.nested.clear();
        }
        let patch = &mut Arc::make_mut(self.components.get_or_insert_with(Default::default)).patch;
        patch.remove(&JavaString::from(format!("!{id}").as_str()));
        patch.insert(JavaString::from(id), value);
        Ok(())
    }
    /// Remove an override, releasing the patch allocation when its last entry is removed.
    pub fn remove<C: Component>(&mut self, component: &C) {
        self.remove_component_value(component.id(), false);
    }
    pub(crate) fn remove_component_value(&mut self, id: &str, removal: bool) {
        if id == "minecraft:damage" {
            self.damage = None;
        }
        if nested_component(id) && self.component_value(id).is_some() {
            self.nested.clear();
        }
        let removed = JavaString::from(format!("!{id}").as_str());
        if removal {
            let patch =
                &mut Arc::make_mut(self.components.get_or_insert_with(Default::default)).patch;
            patch.remove(&JavaString::from(id));
            patch.insert(removed, Tag::Compound(Compound::new()));
            return;
        }
        self.remove_patch_entries(&[JavaString::from(id), removed]);
    }
    /// Remove entries from an existing patch. A shared patch is copied only when one of
    /// the keys is present; the patch is released when its last entry is removed.
    fn remove_patch_entries(&mut self, keys: &[JavaString]) {
        let Some(components) = &mut self.components else {
            return;
        };
        if !keys.iter().any(|key| components.patch.contains_key(key)) {
            return;
        }
        let patch = &mut Arc::make_mut(components).patch;
        for key in keys {
            patch.remove(key);
        }
        if patch.is_empty() {
            self.components = None;
        }
    }
    /// The component patch, if this stack has overrides.
    pub fn components(&self) -> Option<&Components> {
        self.components.as_deref()
    }
    /// `ItemStack.applyComponents`: merge a patch without discarding other overrides.
    /// Incoming values replace removals and incoming removals replace values. If both
    /// are supplied for one component, removal wins (conflicting damage is refused).
    /// Damage is normalized before any write; a malformed patch leaves this stack unchanged.
    pub fn apply_components(&mut self, patch: &Compound) -> Result<(), StackError> {
        let damage = patch_damage(patch)?;
        for (id, value) in patch {
            let id = id.to_string_lossy();
            if id == "minecraft:damage" {
                continue;
            }
            if let Some(id) = id.strip_prefix('!') {
                self.remove_component_value(id, true);
            } else if !patch.contains_key(&JavaString::from(format!("!{id}").as_str())) {
                self.set_component_value(&id, value.clone())?;
            }
        }
        if let Some(damage) = damage {
            self.set_damage(damage);
        }
        Ok(())
    }
    /// Copy this component's own value or explicit removal from `other`, without
    /// consulting item defaults. If `other` inherits it, clear this stack's override too.
    /// An `id` that is not a namespaced component id (`Damage`, or a removal marker such as
    /// `!minecraft:damage`) changes nothing.
    pub fn copy_component_from(&mut self, other: &Self, id: &str) {
        if crate::Identifier::parse(id).is_err() {
            return;
        }
        if id == "minecraft:damage"
            && let Some(damage) = other.damage
        {
            self.set_damage(damage);
            return;
        }
        let patch = other.components().map(Components::as_nbt);
        let removed = JavaString::from(format!("!{id}").as_str());
        if patch.is_some_and(|patch| patch.contains_key(&removed)) {
            self.remove_component_value(id, true);
        } else if let Some(value) = patch.and_then(|patch| patch.get(&JavaString::from(id))) {
            self.set_component_value(id, value.clone())
                .expect("stored component is normalized");
        } else {
            self.remove_component_value(id, false);
        }
    }
    /// Replace the component patch at an NBT conversion boundary.
    /// Damage is normalized into the scalar field. Malformed or conflicting values
    /// refuse the entire replacement and leave the stack unchanged.
    pub fn set_components(&mut self, mut patch: Compound) -> Result<(), StackError> {
        let damage = patch_damage(&patch)?;
        let removed = patch.contains_key(&JavaString::from("!minecraft:damage"));
        if damage.is_some_and(|value| self.damage.is_some_and(|damage| damage != value))
            || (removed && self.damage.is_some())
        {
            return Err(StackError::ConflictingDamage);
        }
        let next = damage.or(self.damage);
        patch.remove(&JavaString::from("minecraft:damage"));
        if !self.nested.is_empty()
            && NESTED_COMPONENTS
                .into_iter()
                .any(|id| self.component_value(id) != patch.get(&JavaString::from(id)))
        {
            self.nested.clear();
        }
        self.damage = next;
        self.components = (!patch.is_empty()).then(|| Arc::new(Components::from(patch)));
        Ok(())
    }

    /// The decimal numbers of the stack's `minecraft:custom_model_data` (its `floats`; the first
    /// is Bukkit's `getCustomModelData`), empty when it has none of its own.
    pub fn custom_model_data_floats(&self) -> Vec<f32> {
        let Some(Tag::Compound(data)) = self.component_value("minecraft:custom_model_data") else {
            return Vec::new();
        };
        let Some(Tag::List(floats)) = data.get(&JavaString::from("floats")) else {
            return Vec::new();
        };
        floats
            .iter()
            .filter_map(|tag| match tag {
                // Vanilla's float codec takes any numeric tag.
                Tag::Byte(v) => Some(f32::from(*v)),
                Tag::Short(v) => Some(f32::from(*v)),
                Tag::Int(v) => Some(*v as f32),
                Tag::Long(v) => Some(*v as f32),
                Tag::Float(bits) => Some(f32::from_bits(*bits)),
                Tag::Double(bits) => Some(f64::from_bits(*bits) as f32),
                _ => None,
            })
            .collect()
    }
    /// The strings of the stack's `minecraft:custom_model_data` (its `strings`, which a resource
    /// pack's item model selects on), empty when it has none of its own.
    pub fn custom_model_data_strings(&self) -> Vec<String> {
        let Some(Tag::Compound(data)) = self.component_value("minecraft:custom_model_data") else {
            return Vec::new();
        };
        let Some(Tag::List(strings)) = data.get(&JavaString::from("strings")) else {
            return Vec::new();
        };
        strings
            .iter()
            .filter_map(|tag| match tag {
                Tag::String(s) => Some(s.to_string_lossy()),
                _ => None,
            })
            .collect()
    }
    /// This stack's own value of component `id` as raw NBT, None when its patch has none (a prototype
    /// default is not read) or the patch removes it.
    fn component_value(&self, id: &str) -> Option<&Tag> {
        let patch = self.components()?.as_nbt();
        if patch.contains_key(&JavaString::from(format!("!{id}").as_str())) {
            return None;
        }
        patch.get(&JavaString::from(id))
    }
    /// Encode the item NBT escape using this host's canonical id, never a process-local key.
    /// Returns None when id metadata is unavailable. Only components present on the
    /// stack are written; effective defaults and maxima belong to the items host area.
    pub fn to_nbt(&self) -> Option<Compound> {
        let id = self.item.id()?;
        if id.is_empty() {
            return None;
        }
        let mut value = Compound::new();
        value.insert(JavaString::from("id"), Tag::String(id.into()));
        value.insert(JavaString::from("count"), unsigned_tag(self.count()));
        let mut patch = self
            .components()
            .map(|patch| patch.as_nbt().clone())
            .unwrap_or_default();
        if let Some(damage) = self.damage {
            patch.insert(JavaString::from("minecraft:damage"), unsigned_tag(damage));
        }
        if !patch.is_empty() {
            value.insert(JavaString::from("components"), Tag::Compound(patch));
        }
        Some(value)
    }

    /// Encode native mod storage with provenance. Use `to_nbt` for vanilla data.
    pub fn to_saved_nbt(&self) -> Option<Compound> {
        let mut value = self.to_nbt()?;
        if self.origin.is_tracked() || self.nested.iter().any(|id| id.is_tracked()) {
            let ids = std::iter::once(self.origin)
                .chain(self.nested.iter().copied())
                .map(|id| id.raw() as i64)
                .collect();
            if !self.nested.is_empty()
                && let Some(binding) = saved_child_binding(&value)
            {
                value.insert(JavaString::from("horizon:provenance_binding"), binding);
            }
            value.insert(JavaString::from("horizon:provenance"), Tag::LongArray(ids));
        }
        Some(value)
    }
}

fn saved_child_binding(value: &Compound) -> Option<Tag> {
    let Tag::Compound(patch) = value.get(&JavaString::from("components"))? else {
        return None;
    };
    let children: Compound = NESTED_COMPONENTS
        .into_iter()
        .filter_map(|key| {
            let key = JavaString::from(key);
            Some((key.clone(), patch.get(&key)?.clone()))
        })
        .collect();
    (!children.is_empty()).then_some(Tag::Compound(children))
}

/// Every component whose value holds child stacks, in the order
/// `visit_provenance` walks them: container slots, bundle contents, a
/// crossbow's charged projectiles and a decorated pot's decorations.
/// The nested provenance ids are positional over all four, so changing
/// any of them invalidates the ids, and the saved child binding must
/// cover all four — checking only container/bundle let a replaced
/// charged/pot child keep the provenance id of the stack it replaced.
const NESTED_COMPONENTS: [&str; 4] = [
    "minecraft:container",
    "minecraft:bundle_contents",
    "minecraft:charged_projectiles",
    "minecraft:pot_decorations",
];

fn nested_component(id: &str) -> bool {
    NESTED_COMPONENTS.contains(&id)
}

pub(crate) fn unsigned_tag(value: u32) -> Tag {
    i32::try_from(value).map_or_else(|_| Tag::Long(i64::from(value)), Tag::Int)
}

fn damage_value(value: &Tag) -> Result<u32, StackError> {
    let value = match value {
        Tag::Byte(value) => i64::from(*value),
        Tag::Short(value) => i64::from(*value),
        Tag::Int(value) => i64::from(*value),
        Tag::Long(value) => *value,
        _ => return Err(StackError::InvalidDamage),
    };
    u32::try_from(value).map_err(|_| StackError::InvalidDamage)
}

/// Validate the raw damage entries before either a replacement or a merge mutates a stack.
fn patch_damage(patch: &Compound) -> Result<Option<u32>, StackError> {
    let damage = patch.get(&JavaString::from("minecraft:damage"));
    let removal = patch.get(&JavaString::from("!minecraft:damage"));
    if removal.is_some_and(|value| !matches!(value, Tag::Compound(value) if value.is_empty())) {
        return Err(StackError::InvalidDamage);
    }
    let damage = damage.map(damage_value).transpose()?;
    if damage.is_some() && removal.is_some() {
        return Err(StackError::ConflictingDamage);
    }
    Ok(damage)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn patch(id: &str, value: Tag) -> Compound {
        let mut patch = Compound::new();
        patch.insert(JavaString::from(id), value);
        patch
    }

    /// A stack carrying one child-bearing component and the nested
    /// provenance id of the child it currently holds.
    fn tracked_stack(id: &str) -> ItemStack {
        let mut stack = ItemStack::of(ItemKey::intern("velors-test:nested-components"));
        stack
            .set_components(patch(id, Tag::List(vec![Tag::Int(1)])))
            .unwrap();
        stack.set_nested(vec![StackId::from_raw(7)]);
        stack
    }

    /// Regression: `set_components` compared only container/bundle
    /// contents, so replacing a crossbow's charged projectiles or a
    /// pot's decorations kept the nested provenance ids of the children
    /// they replaced. An unchanged component must keep them.
    #[test]
    fn set_components_clears_nested_ids_when_charged_or_pot_children_change() {
        for id in ["minecraft:charged_projectiles", "minecraft:pot_decorations"] {
            let mut unchanged = tracked_stack(id);
            unchanged
                .set_components(patch(id, Tag::List(vec![Tag::Int(1)])))
                .unwrap();
            assert_eq!(
                unchanged.nested().iter().map(|id| id.raw()).collect::<Vec<_>>(),
                vec![7],
                "{id}: unchanged children keep their provenance ids"
            );

            let mut replaced = tracked_stack(id);
            replaced
                .set_components(patch(id, Tag::List(vec![Tag::Int(2)])))
                .unwrap();
            assert!(
                replaced.nested().is_empty(),
                "{id}: replaced children must not keep the old provenance ids"
            );

            let mut removed = tracked_stack(id);
            removed.set_components(Compound::new()).unwrap();
            assert!(
                removed.nested().is_empty(),
                "{id}: removed children must not keep the old provenance ids"
            );
        }
    }

    /// The single-component write paths share the same invalidation:
    /// setting or removing charged projectiles / pot decorations drops
    /// the nested ids, while an identical value keeps them.
    #[test]
    fn component_writes_clear_nested_ids_for_charged_and_pot() {
        for id in ["minecraft:charged_projectiles", "minecraft:pot_decorations"] {
            let mut unchanged = tracked_stack(id);
            unchanged
                .set_component_value(id, Tag::List(vec![Tag::Int(1)]))
                .unwrap();
            assert_eq!(unchanged.nested().len(), 1, "{id}: identical value keeps ids");

            let mut replaced = tracked_stack(id);
            replaced
                .set_component_value(id, Tag::List(vec![Tag::Int(2)]))
                .unwrap();
            assert!(replaced.nested().is_empty(), "{id}: set clears ids");

            let mut removed = tracked_stack(id);
            removed.remove_component_value(id, false);
            assert!(removed.nested().is_empty(), "{id}: remove clears ids");
        }
    }

    /// The saved child binding covers charged projectiles and pot
    /// decorations too, not only container/bundle contents.
    #[test]
    fn saved_child_binding_includes_charged_and_pot() {
        let mut components = Compound::new();
        components.insert(
            JavaString::from("minecraft:charged_projectiles"),
            Tag::List(vec![Tag::Int(1)]),
        );
        components.insert(
            JavaString::from("minecraft:pot_decorations"),
            Tag::List(vec![Tag::Int(2)]),
        );
        let mut value = Compound::new();
        value.insert(JavaString::from("components"), Tag::Compound(components));

        let Some(Tag::Compound(binding)) = saved_child_binding(&value) else {
            panic!("charged/pot children must produce a saved child binding");
        };
        assert_eq!(
            binding.get(&JavaString::from("minecraft:charged_projectiles")),
            Some(&Tag::List(vec![Tag::Int(1)]))
        );
        assert_eq!(
            binding.get(&JavaString::from("minecraft:pot_decorations")),
            Some(&Tag::List(vec![Tag::Int(2)]))
        );
    }
}
