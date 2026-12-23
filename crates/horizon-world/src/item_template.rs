//! Immutable item templates and strict stack validation. Template component
//! patches are interpreted against the current item prototype when used.
//! Component schemas supply typed size queries and contained-item validation.
//!
//! Live wiring (grep-verified): the server eat/drink finish path calls
//! `item_after_use::bedrock_after_use`, which builds the use-remainder
//! `ItemTemplate` and runs `create`/`validate_strict` over it;
//! horizon-items' `apply_components_and_validate` commits a Bedrock
//! component patch only when `validate_bedrock_strict` passes; and
//! horizon-gameplay's stack conversion rejects stackable damageables via
//! `durability_allows_stack_size`. Everything else in this file has no
//! caller outside this crate, so it is crate-private until a real caller
//! appears; `ValidationRules`, `ItemTemplate`, `TemplateError`, and
//! `ValidationError` stay public only because public signatures in
//! `item_after_use`, `item_particles`, and `validate_bedrock_strict`
//! name them. There is no duplicate of this validation order in `src/`:
//! the Bedrock callers above supply fields, this file owns the decision.
use crate::{
    component_patch::{Patch, Prototype},
    item_stack_refs::{ItemStacks, StackRef},
    item_stack_storage::ItemStackData,
};
use std::{fmt, rc::Rc};

pub trait ValidationRules<I, K, V> {
    type ContentsError;
    fn has_max_damage(&self, stack: &ItemStackData<I, K, V>) -> bool;
    /// The component default is one, including on an empty stack.
    fn max_stack_size(&self, stack: &ItemStackData<I, K, V>) -> i32;
    /// Validate container sizes, then bundle sizes and weight, then charged
    /// projectile sizes. Only the immediate contained sizes are checked.
    fn validate_contents(&self, stack: &ItemStackData<I, K, V>) -> Result<(), Self::ContentsError>;
}
pub(crate) type Creation<I, K, V, E> = (StackRef<I, K, V>, Option<ValidationError<E>>);
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ValidationError<E> {
    StackableDamageable,
    Contents(E),
    TooManyItems { count: i32, maximum: i32 },
}
/// `ItemStack.validateComponents`: durability and stackability are exclusive.
pub fn durability_allows_stack_size(has_max_damage: bool, max_stack_size: i64) -> bool {
    !has_max_damage || max_stack_size <= 1
}

pub(crate) fn validate_strict<
    I: Copy + Eq,
    K: Clone + Eq,
    V: Clone + PartialEq,
    R: ValidationRules<I, K, V>,
>(
    stack: &ItemStackData<I, K, V>,
    rules: &R,
) -> Result<(), ValidationError<R::ContentsError>> {
    // An empty stack hides its components in vanilla (`get` returns
    // null, the maximum defaults to one), so strict validation passes
    // without reading components or contents -- the same guard
    // `validate_bedrock_strict` below applies to raw Bedrock fields.
    // Without it, a rules impl reading the raw component map rejected
    // patches on a stack that carries nothing (and `apply_validated`
    // rolled them back), where vanilla commits them.
    if stack.is_empty() {
        return Ok(());
    }
    // Query the maximum once and decide both checks from that snapshot,
    // as `validate_bedrock_strict` does with its single `maximum`. The
    // two reads this replaces doubled the component lookup on every
    // validation and could disagree with each other (a rules impl whose
    // answer changes between calls let a stackable damageable through
    // the first check, or failed the count check against a maximum the
    // durability check never saw).
    let has_max_damage = rules.has_max_damage(stack);
    let maximum = rules.max_stack_size(stack);
    if !durability_allows_stack_size(has_max_damage, i64::from(maximum)) {
        return Err(ValidationError::StackableDamageable);
    }
    rules
        .validate_contents(stack)
        .map_err(ValidationError::Contents)?;
    let count = stack.count();
    if count > maximum {
        return Err(ValidationError::TooManyItems { count, maximum });
    }
    Ok(())
}
/// A rejected patch restores the original raw patch, including redundant entries.
/// The error is returned for the caller's diagnostic logger.
#[allow(dead_code)] // no caller yet: see the module header
pub(crate) fn apply_validated<
    I: Copy + Eq,
    K: Clone + Eq,
    V: Clone + PartialEq,
    R: ValidationRules<I, K, V>,
>(
    stack: &mut ItemStackData<I, K, V>,
    patch: &Patch<K, V>,
    rules: &R,
) -> Result<(), ValidationError<R::ContentsError>> {
    // An empty patch changes nothing, so validation alone decides and
    // there is no snapshot to clone or restore on rejection.
    if patch.entries().is_empty() {
        return validate_strict(stack, rules);
    }
    let previous = stack.components.as_patch();
    stack.components.apply_patch(patch);
    let result = validate_strict(stack, rules);
    if result.is_err() {
        stack.components.restore_patch(&previous);
    }
    result
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TemplateError {
    EmptyItem,
    EmptyStack,
}
impl fmt::Display for TemplateError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::EmptyItem => "Item must be non-empty",
            Self::EmptyStack => "Stack must be non-empty",
        })
    }
}
impl std::error::Error for TemplateError {}
#[derive(Debug)]
struct Data<I, K, V> {
    item: I,
    air: I,
    count: i32,
    patch: Patch<K, V>,
}
#[derive(Debug)]
pub struct ItemTemplate<I, K, V>(Rc<Data<I, K, V>>);
impl<I, K, V> Clone for ItemTemplate<I, K, V> {
    fn clone(&self) -> Self {
        Self(self.0.clone())
    }
}
impl<I: Copy + Eq, K: Clone + Eq, V: Clone + PartialEq> ItemTemplate<I, K, V> {
    /// The native constructor rejects zero, but permits negative counts.
    pub(crate) fn new(item: I, air: I, count: i32, patch: Patch<K, V>) -> Result<Self, TemplateError> {
        if item == air || count == 0 {
            return Err(TemplateError::EmptyItem);
        }
        Ok(Self(Rc::new(Data {
            item,
            air,
            count,
            patch,
        })))
    }
    pub(crate) fn from_stack(stack: &ItemStackData<I, K, V>, air: I) -> Result<Self, TemplateError> {
        // Reject before cloning the visible patch: `new` would return
        // the same error, but only after that clone was built and dropped.
        let (item, count) = (stack.item(), stack.count());
        if item == air || count == 0 {
            return Err(TemplateError::EmptyItem);
        }
        Self::new(item, air, count, stack.visible_patch())
    }
    pub(crate) fn from_non_empty_stack(
        stack: &ItemStackData<I, K, V>,
        air: I,
    ) -> Result<Self, TemplateError> {
        if stack.is_empty() {
            return Err(TemplateError::EmptyStack);
        }
        Self::from_stack(stack, air)
    }
    #[allow(dead_code)] // no caller yet: see the module header
    pub(crate) fn from_non_empty_stack_with_count(
        stack: &ItemStackData<I, K, V>,
        air: I,
        count: i32,
    ) -> Result<Self, TemplateError> {
        // Horizon/vanilla `fromNonEmptyStack(stack, count)` guards the
        // resulting template, not just the source: a non-positive count
        // is `EmptyStack` here even though the raw constructor and
        // `with_count` permit negative counts (and reject only zero).
        if stack.is_empty() || count <= 0 {
            return Err(TemplateError::EmptyStack);
        }
        Self::new(stack.item(), air, count, stack.visible_patch())
    }
    #[allow(dead_code)] // only the item_particles tests call it yet
    pub(crate) fn same_reference(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.0, &other.0)
    }
    pub(crate) fn item(&self) -> I {
        self.0.item
    }
    pub(crate) fn count(&self) -> i32 {
        self.0.count
    }
    pub(crate) fn patch(&self) -> &Patch<K, V> {
        &self.0.patch
    }
    #[allow(dead_code)] // no caller yet: see the module header
    pub(crate) fn with_count(&self, count: i32) -> Result<Self, TemplateError> {
        if count == self.count() {
            return Ok(self.clone());
        }
        Self::new(self.item(), self.0.air, count, self.0.patch.clone())
    }
    #[allow(dead_code)] // no caller yet: see the module header
    pub(crate) fn component<'a>(&'a self, prototype: &'a Prototype<K, V>, key: &K) -> Option<&'a V> {
        match self.0.patch.entries().iter().find(|(k, _)| k == key) {
            Some((_, value)) => value.as_ref(),
            None => prototype.get(key),
        }
    }
    /// Invalid creations return the store's canonical EMPTY. The optional error
    /// lets the caller log the rejected template without changing game behavior.
    pub(crate) fn create<R: ValidationRules<I, K, V>>(
        &self,
        stacks: &ItemStacks<I, K, V>,
        prototype: Prototype<K, V>,
        rules: &R,
    ) -> Creation<I, K, V, R::ContentsError> {
        // No base patch: passing `None` instead of a freshly built
        // `Patch::new([])` avoids that empty patch's `Arc` allocation
        // on every plain creation (the eat/drink remainder path).
        self.apply_inner(stacks, prototype, self.count(), None, rules)
    }
    /// The supplied patch is the base; this template's patch takes precedence.
    pub(crate) fn apply<R: ValidationRules<I, K, V>>(
        &self,
        stacks: &ItemStacks<I, K, V>,
        prototype: Prototype<K, V>,
        count: i32,
        base: &Patch<K, V>,
        rules: &R,
    ) -> Creation<I, K, V, R::ContentsError> {
        self.apply_inner(stacks, prototype, count, Some(base), rules)
    }
    fn apply_inner<R: ValidationRules<I, K, V>>(
        &self,
        stacks: &ItemStacks<I, K, V>,
        prototype: Prototype<K, V>,
        count: i32,
        base: Option<&Patch<K, V>>,
        rules: &R,
    ) -> Creation<I, K, V, R::ContentsError> {
        let stack = stacks.create(self.item(), count, prototype);
        // Applying an empty patch is a no-op; skip the write borrow
        // entirely on the common empty/empty path (plain `create`).
        let base = base.filter(|base| !base.entries().is_empty());
        let has_own = !self.patch().entries().is_empty();
        if base.is_some() || has_own {
            let mut data = stack.write();
            if let Some(base) = base {
                data.components.apply_patch(base);
            }
            if has_own {
                data.components.apply_patch(self.patch());
            }
        }
        let error = validate_strict(&stack.read(), rules).err();
        if error.is_some() {
            (stacks.empty(), error)
        } else {
            (stack, None)
        }
    }
}

impl<I: PartialEq, K: Eq, V: PartialEq> PartialEq for ItemTemplate<I, K, V> {
    fn eq(&self, other: &Self) -> bool {
        self.0.item == other.0.item
            && self.0.count == other.0.count
            && self.0.patch == other.0.patch
    }
}

/// Bedrock harmonization of `validate_strict` for stored Bedrock stacks,
/// which keep identity/count in plain fields plus side-tables instead of
/// an `ItemStackData` component map. The Horizon order is preserved
/// exactly: stackable-damageable first, then contained-stack validation,
/// then the count against the effective maximum. The caller supplies the
/// effective Bedrock maximum (its table already folds in the component
/// default of one for unstackable items) and whether the item carries
/// `minecraft:max_damage`; contained sizes/weight stay the caller's
/// closure, as in `ValidationRules::validate_contents`. Counts widen to
/// `i64` because stored Bedrock stacks carry `u32` counts: narrowing one
/// above `i32::MAX` to the Java `int` shape would wrap it negative and
/// let an over-maximum stack pass. Only the diagnostic error fields
/// saturate back to `i32`; the comparison itself stays exact. An empty
/// stack (`count <= 0`) passes without reading components or contents,
/// the same guard the generic `validate_strict` above applies: an
/// empty stack hides its components in vanilla (`get` returns null,
/// the maximum defaults to one), while the Bedrock caller supplies raw
/// fields that do not hide anything, so the empty case is restored here
/// instead of rejecting a patch on a stack that carries nothing.
pub fn validate_bedrock_strict<E>(
    count: i64,
    maximum: i64,
    has_max_damage: bool,
    validate_contents: impl FnOnce() -> Result<(), E>,
) -> Result<(), ValidationError<E>> {
    if count <= 0 {
        return Ok(());
    }
    if !durability_allows_stack_size(has_max_damage, maximum) {
        return Err(ValidationError::StackableDamageable);
    }
    validate_contents().map_err(ValidationError::Contents)?;
    if count > maximum {
        return Err(ValidationError::TooManyItems {
            count: count.clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32,
            maximum: maximum.clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32,
        });
    }
    Ok(())
}

#[cfg(test)]
mod bedrock_tests {
    use super::*;
    use std::cell::Cell;

    #[test]
    fn bedrock_strict_keeps_horizon_order() {
        // Stackable damageable rejects before contents are even read.
        let contents_read = Cell::new(false);
        let result = validate_bedrock_strict(1, 64, true, || {
            contents_read.set(true);
            Ok::<(), ()>(())
        });
        assert_eq!(result, Err(ValidationError::StackableDamageable));
        assert!(!contents_read.get());
        // Contents error beats the over-count error.
        let result = validate_bedrock_strict(65, 64, false, || Err("contents"));
        assert_eq!(result, Err(ValidationError::Contents("contents")));
        // Then the count against the effective maximum.
        let result = validate_bedrock_strict(65, 64, false, || Ok::<(), ()>(()));
        assert_eq!(
            result,
            Err(ValidationError::TooManyItems {
                count: 65,
                maximum: 64
            })
        );
        // Damageable at maximum one and a full plain stack both pass;
        // a negative count passes strict validation, as in Horizon
        // (only template construction rejects zero/air).
        assert_eq!(
            validate_bedrock_strict(1, 1, true, || Ok::<(), ()>(())),
            Ok(())
        );
        assert_eq!(
            validate_bedrock_strict(64, 64, false, || Ok::<(), ()>(())),
            Ok(())
        );
        assert_eq!(
            validate_bedrock_strict(-3, 64, false, || Ok::<(), ()>(())),
            Ok(())
        );
        // A stored Bedrock u32 count above i32::MAX must not wrap
        // negative and slip past the maximum; the comparison is exact
        // even when both sides exceed the Java int diagnostic fields.
        let result = validate_bedrock_strict(i64::from(u32::MAX), 99, false, || Ok::<(), ()>(()));
        assert_eq!(
            result,
            Err(ValidationError::TooManyItems {
                count: i32::MAX,
                maximum: 99
            })
        );
        let result = validate_bedrock_strict(3_000_000_000, 2_500_000_000, false, || {
            Ok::<(), ()>(())
        });
        assert_eq!(
            result,
            Err(ValidationError::TooManyItems {
                count: i32::MAX,
                maximum: i32::MAX
            })
        );
        assert_eq!(
            validate_bedrock_strict(3_000_000_000, 3_000_000_000, false, || Ok::<(), ()>(())),
            Ok(())
        );
    }
    struct Rules {
        has_damage: bool,
        maximum: i32,
        contents: Result<(), &'static str>,
    }
    impl ValidationRules<u32, u8, i32> for Rules {
        type ContentsError = &'static str;
        fn has_max_damage(&self, _stack: &ItemStackData<u32, u8, i32>) -> bool {
            self.has_damage
        }
        fn max_stack_size(&self, _stack: &ItemStackData<u32, u8, i32>) -> i32 {
            self.maximum
        }
        fn validate_contents(
            &self,
            _stack: &ItemStackData<u32, u8, i32>,
        ) -> Result<(), &'static str> {
            self.contents
        }
    }
    fn rules(has_damage: bool, maximum: i32) -> Rules {
        Rules {
            has_damage,
            maximum,
            contents: Ok(()),
        }
    }

    #[test]
    fn bedrock_strict_empty_stack_hides_components() {
        // Empty (zero or negative count) passes even with a
        // stackable-damageable shape and invalid contents, and the
        // contents are not even read, matching Horizon's empty stack
        // hiding its components.
        for count in [0, -3] {
            let contents_read = Cell::new(false);
            let result = validate_bedrock_strict(count, 64, true, || {
                contents_read.set(true);
                Err("contents")
            });
            assert_eq!(result, Ok(()));
            assert!(!contents_read.get());
        }
    }

    #[test]
    fn create_runs_the_wired_remainder_path_and_rejects_to_canonical_empty() {
        // The shape `item_after_use::bedrock_after_use` drives: a
        // one-count remainder template over an empty prototype.
        let stacks = ItemStacks::<u32, u8, i32>::new(0);
        let template = ItemTemplate::<u32, u8, i32>::new(2, 0, 1, Patch::new([])).unwrap();
        let (stack, error) = template.create(&stacks, Prototype::new([]), &rules(false, 64));
        assert_eq!(error, None);
        assert_eq!((stack.read().item(), stack.read().count()), (2, 1));
        // Over the maximum, and stackable-damageable, both collapse to
        // the store's canonical EMPTY with the diagnostic error kept.
        let big = ItemTemplate::<u32, u8, i32>::new(2, 0, 65, Patch::new([])).unwrap();
        let (stack, error) = big.create(&stacks, Prototype::new([]), &rules(false, 64));
        assert!(stack.same_reference(&stacks.empty()));
        assert_eq!(
            error,
            Some(ValidationError::TooManyItems {
                count: 65,
                maximum: 64
            })
        );
        let (stack, error) = template.create(&stacks, Prototype::new([]), &rules(true, 64));
        assert!(stack.same_reference(&stacks.empty()));
        assert_eq!(error, Some(ValidationError::StackableDamageable));
        // Contents errors surface through create unchanged.
        let bad_contents = Rules {
            has_damage: false,
            maximum: 64,
            contents: Err("contents"),
        };
        let (stack, error) = template.create(&stacks, Prototype::new([]), &bad_contents);
        assert!(stack.same_reference(&stacks.empty()));
        assert_eq!(error, Some(ValidationError::Contents("contents")));
    }

    #[test]
    fn create_applies_own_patch_without_a_base_patch() {
        // Regression guard for the no-base `create` path (it used to
        // build an empty `Patch::new([])` just to pass as the base):
        // the template's own patch still applies over the prototype,
        // including an explicit removal, and an explicitly empty base
        // through `apply` behaves the same.
        let stacks = ItemStacks::<u32, u8, i32>::new(0);
        let template = ItemTemplate::<u32, u8, i32>::new(
            7,
            0,
            1,
            Patch::new([(1, Some(20)), (2, None)]),
        )
        .unwrap();
        let prototype = Prototype::new([(1, 10), (2, 30)]);
        let (stack, error) = template.create(&stacks, prototype.clone(), &rules(false, 64));
        assert_eq!(error, None);
        assert_eq!(stack.read().component(&1), Some(&20));
        assert_eq!(stack.read().component(&2), None);
        let (stack, error) =
            template.apply(&stacks, prototype, 1, &Patch::new([]), &rules(false, 64));
        assert_eq!(error, None);
        assert_eq!(stack.read().component(&1), Some(&20));
        assert_eq!(stack.read().component(&2), None);
    }

    #[test]
    fn apply_validated_rolls_back_the_raw_patch_on_rejection() {
        let mut stack =
            ItemStackData::<u32, u8, i32>::new(7, 0, 1, Prototype::new([(1, 10)]));
        // Redundant entries (a set equal to the prototype, a removal of
        // an absent key) survive a rollback exactly as they were.
        stack
            .components
            .restore_patch(&Patch::new([(1, Some(10)), (2, None)]));
        let patch = Patch::new([(1, Some(20))]);
        let result = apply_validated(&mut stack, &patch, &rules(true, 64));
        assert_eq!(result, Err(ValidationError::StackableDamageable));
        assert_eq!(
            stack.components.as_patch().entries(),
            &[(1, Some(10)), (2, None)][..]
        );
        // A valid patch commits.
        assert_eq!(apply_validated(&mut stack, &patch, &rules(false, 64)), Ok(()));
        assert_eq!(stack.component(&1), Some(&20));
    }

    #[test]
    fn empty_patch_paths_preserve_raw_patch_and_apply_precedence() {
        // Empty patch: validation still decides, and the raw patch
        // (redundant entries included) is untouched either way.
        let mut stack =
            ItemStackData::<u32, u8, i32>::new(7, 0, 1, Prototype::new([(1, 10)]));
        stack
            .components
            .restore_patch(&Patch::new([(1, Some(10)), (2, None)]));
        let empty = Patch::new([]);
        assert_eq!(
            apply_validated(&mut stack, &empty, &rules(true, 64)),
            Err(ValidationError::StackableDamageable)
        );
        assert_eq!(apply_validated(&mut stack, &empty, &rules(false, 64)), Ok(()));
        assert_eq!(
            stack.components.as_patch().entries(),
            &[(1, Some(10)), (2, None)][..]
        );
        // `apply`: the template patch wins over the base, and an empty
        // template patch leaves the base values in place.
        let stacks = ItemStacks::<u32, u8, i32>::new(0);
        let base = Patch::new([(1, Some(10)), (2, Some(5))]);
        let template =
            ItemTemplate::<u32, u8, i32>::new(7, 0, 1, Patch::new([(1, Some(20))])).unwrap();
        let (stack, error) =
            template.apply(&stacks, Prototype::new([]), 1, &base, &rules(false, 64));
        assert_eq!(error, None);
        assert_eq!(stack.read().component(&1), Some(&20));
        assert_eq!(stack.read().component(&2), Some(&5));
        let plain = ItemTemplate::<u32, u8, i32>::new(7, 0, 1, Patch::new([])).unwrap();
        let (stack, error) =
            plain.apply(&stacks, Prototype::new([]), 1, &base, &rules(false, 64));
        assert_eq!(error, None);
        assert_eq!(stack.read().component(&1), Some(&10));
        // `from_stack` rejects air and zero count as EmptyItem, and
        // otherwise carries item and count over.
        let air = ItemStackData::<u32, u8, i32>::new(0, 0, 3, Prototype::new([]));
        assert_eq!(
            ItemTemplate::from_stack(&air, 0).err(),
            Some(TemplateError::EmptyItem)
        );
        let zero = ItemStackData::<u32, u8, i32>::new(7, 0, 0, Prototype::new([]));
        assert_eq!(
            ItemTemplate::from_stack(&zero, 0).err(),
            Some(TemplateError::EmptyItem)
        );
        let live = ItemStackData::<u32, u8, i32>::new(7, 0, 3, Prototype::new([]));
        let template = ItemTemplate::from_stack(&live, 0).unwrap();
        assert_eq!((template.item(), template.count()), (7, 3));
    }

    #[test]
    fn template_count_rules_agree_across_constructors() {
        let stack = ItemStackData::<u32, u8, i32>::new(7, 0, 3, Prototype::new([]));
        // Horizon/vanilla `fromNonEmptyStack(stack, count)` rejects a
        // non-positive count as EmptyStack, unlike the raw constructor
        // and `with_count` below, which permit negative counts.
        for count in [-2, 0] {
            assert_eq!(
                ItemTemplate::from_non_empty_stack_with_count(&stack, 0, count).err(),
                Some(TemplateError::EmptyStack)
            );
        }
        assert_eq!(
            ItemTemplate::from_non_empty_stack_with_count(&stack, 0, 2)
                .unwrap()
                .count(),
            2
        );
        let empty = ItemStackData::<u32, u8, i32>::new(7, 0, 0, Prototype::new([]));
        assert_eq!(
            ItemTemplate::from_non_empty_stack_with_count(&empty, 0, 5).err(),
            Some(TemplateError::EmptyStack)
        );
        assert_eq!(
            ItemTemplate::<u32, u8, i32>::new(0, 0, 1, Patch::new([])).err(),
            Some(TemplateError::EmptyItem)
        );
        // with_count: same count keeps the reference, zero rejects,
        // negative constructs.
        let template = ItemTemplate::<u32, u8, i32>::new(7, 0, 3, Patch::new([])).unwrap();
        assert!(template.with_count(3).unwrap().same_reference(&template));
        assert_eq!(template.with_count(0).err(), Some(TemplateError::EmptyItem));
        assert_eq!(template.with_count(-1).unwrap().count(), -1);
    }

    #[test]
    fn component_reads_patch_over_prototype() {
        let template = ItemTemplate::<u32, u8, i32>::new(
            7,
            0,
            1,
            Patch::new([(1, Some(20)), (2, None)]),
        )
        .unwrap();
        let prototype = Prototype::new([(1, 10), (2, 30), (3, 40)]);
        assert_eq!(template.component(&prototype, &1), Some(&20));
        // An explicit removal beats the prototype value.
        assert_eq!(template.component(&prototype, &2), None);
        assert_eq!(template.component(&prototype, &3), Some(&40));
        assert_eq!(template.component(&prototype, &4), None);
    }

    #[test]
    fn validate_strict_empty_stack_hides_components_like_bedrock() {
        // Rules that reject every live stack: stackable-damageable and
        // invalid contents. An empty stack (zero/negative count, or
        // air with a positive count) still passes, matching vanilla's
        // hidden components and `validate_bedrock_strict` above; before
        // the guard, the raw-component rules rejected it.
        let rejecting = Rules {
            has_damage: true,
            maximum: 64,
            contents: Err("contents"),
        };
        for (item, count) in [(7, 0), (7, -3), (0, 5)] {
            let stack =
                ItemStackData::<u32, u8, i32>::new(item, 0, count, Prototype::new([(1, 10)]));
            assert_eq!(validate_strict(&stack, &rejecting), Ok(()));
        }
        // So a patch on an empty stack commits instead of rolling back.
        let mut empty =
            ItemStackData::<u32, u8, i32>::new(7, 0, 0, Prototype::new([(1, 10)]));
        let patch = Patch::new([(1, Some(20))]);
        assert_eq!(apply_validated(&mut empty, &patch, &rejecting), Ok(()));
        assert_eq!(empty.components.as_patch().entries(), &[(1, Some(20))][..]);
        // And creating a negative-count template (the constructor
        // permits it) yields its empty stack with no error, not the
        // canonical EMPTY plus a spurious rejection.
        let stacks = ItemStacks::<u32, u8, i32>::new(0);
        let template = ItemTemplate::<u32, u8, i32>::new(7, 0, -1, Patch::new([])).unwrap();
        let (stack, error) = template.create(&stacks, Prototype::new([]), &rejecting);
        assert_eq!(error, None);
        assert!(stack.read().is_empty());
        assert!(!stack.same_reference(&stacks.empty()));
    }

    #[test]
    fn validate_strict_queries_maximum_once_for_both_checks() {
        // Regression: the maximum used to be read twice -- once for the
        // stackable-damageable check, once for the count check -- so a
        // rules impl whose answer changes between reads failed this
        // two-count stack against a maximum of 1 that the first check
        // never saw (and paid the component lookup twice). Both checks
        // now decide from the single first snapshot.
        struct ShiftingRules {
            calls: Cell<u32>,
        }
        impl ValidationRules<u32, u8, i32> for ShiftingRules {
            type ContentsError = &'static str;
            fn has_max_damage(&self, _stack: &ItemStackData<u32, u8, i32>) -> bool {
                false
            }
            fn max_stack_size(&self, _stack: &ItemStackData<u32, u8, i32>) -> i32 {
                let call = self.calls.get();
                self.calls.set(call + 1);
                if call == 0 { 64 } else { 1 }
            }
            fn validate_contents(
                &self,
                _stack: &ItemStackData<u32, u8, i32>,
            ) -> Result<(), &'static str> {
                Ok(())
            }
        }
        let rules = ShiftingRules { calls: Cell::new(0) };
        let stack = ItemStackData::<u32, u8, i32>::new(7, 0, 2, Prototype::new([]));
        assert_eq!(validate_strict(&stack, &rules), Ok(()));
        assert_eq!(rules.calls.get(), 1);
    }
}
