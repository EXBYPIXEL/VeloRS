//! Item-stack durability storage and mutation ordering. This is the durability
//! projection of a stack, not a replacement for its complete component map.
//!
//! Horizon copy (`ItemStack.hurtAndBreak` / `hurtWithoutBreaking` ordering),
//! harmonized to Bedrock: the catalog max durability and the stack's stored
//! wear (an `i64` side-table value in the live server) project into this
//! stack, creative is the caller's `infinite_materials`, Unbreaking rolls
//! happen in the caller's `process_enchantments` (or before it, with identity
//! there so points are never rolled twice), and the real side-table write /
//! re-id / break-and-purge is the caller's `durability_changed` / `broken`
//! output. Elytra never breaks in Bedrock, so its wear goes through
//! `hurt_without_breaking`, which caps at max-1.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DurabilityStack {
    pub count: i32,
    pub air: bool,
    pub max_damage: Option<i32>,
    pub damage: Option<i32>,
    pub unbreakable: bool,
}

impl DurabilityStack {
    /// Bedrock projection: catalog `max_damage` (<= 0 = undamageable, so no
    /// max/damage components at all) plus stored wear clamped into range.
    /// Air likewise carries no durability components (same contract as
    /// `component_durability::ComponentDurability::bedrock`): a stale
    /// catalog max / side-table wear passed for an air stack previously
    /// stayed readable via `max_damage()`/`damage()` even though the
    /// stack can never wear or break. A count-0 non-air stack keeps its
    /// components so the break verdict survives the break shrink.
    pub fn bedrock(max_damage: i32, stored_damage: i64, count: i32, air: bool) -> Self {
        if max_damage <= 0 || air {
            return Self {
                count,
                air,
                max_damage: None,
                damage: None,
                unbreakable: false,
            };
        }
        Self {
            count,
            air,
            max_damage: Some(max_damage),
            damage: Some(stored_damage.clamp(0, i64::from(max_damage)) as i32),
            unbreakable: false,
        }
    }
    pub fn is_empty(&self) -> bool {
        self.air || self.count <= 0
    }
    pub fn count(&self) -> i32 {
        if self.is_empty() { 0 } else { self.count }
    }
    /// Horizon `getMaxDamage`: a plain component read with no
    /// empty gate (only `is_damageable` gates on emptiness), so
    /// the wear state stays readable after `hurt_and_break`
    /// shrinks a broken stack to count 0 -- the same contract
    /// `component_durability::ComponentDurability` already has.
    /// The empty-gated version here read a just-broken shield
    /// back as pristine (max 0, damage 0, not broken).
    pub fn max_damage(&self) -> i32 {
        self.max_damage.unwrap_or(0)
    }
    /// Horizon `getDamageValue`: component read clamped to
    /// `0..=max`, likewise not empty-gated. A non-positive max
    /// (admitted by the catalog boundary, which rejects only
    /// negative `minecraft:max_damage`) clamps wear to 0
    /// instead of leaking a negative damage value.
    pub fn damage(&self) -> i32 {
        self.damage
            .unwrap_or(0)
            .clamp(0, self.max_damage().max(0))
    }
    pub fn set_damage(&mut self, value: i32) {
        // Never manufacture components: writing wear onto a
        // stack with no max/damage component would make an
        // undamageable stack damageable (and, at max 0,
        // instantly broken). The algorithm only writes after
        // the `is_damageable` gate, so this loses no live path.
        if self.max_damage.is_some() && self.damage.is_some() {
            self.damage = Some(value.clamp(0, self.max_damage().max(0)));
        }
    }
    pub fn is_damageable(&self) -> bool {
        // Max must be positive, matching `bedrock` (<= 0 is
        // undamageable): a struct-literal/catalog `Some(0)` max
        // previously read damageable AND broken (0 >= 0), so
        // any hit shrank and broke the stack.
        !self.is_empty()
            && self.max_damage.is_some_and(|max| max > 0)
            && !self.unbreakable
            && self.damage.is_some()
    }
    pub fn is_damaged(&self) -> bool {
        self.is_damageable() && self.damage() > 0
    }
    /// Break verdict, deliberately NOT empty/count-gated (see
    /// `max_damage`): `hurt_and_break` shrinks the stack as
    /// part of breaking, and the verdict must survive that
    /// shrink for the `broken` callback / caller read-back.
    /// Component-presence, positive-max, unbreakable and air
    /// gates keep undamageable stacks from reading as broken.
    pub fn is_broken(&self) -> bool {
        !self.air
            && self.max_damage.is_some_and(|max| max > 0)
            && !self.unbreakable
            && self.damage.is_some()
            && self.damage() >= self.max_damage()
    }
    /// Horizon `nextDamageWillBreak` parity; no production
    /// caller yet, so crate-visible only.
    #[allow(dead_code)]
    pub(crate) fn next_damage_will_break(&self) -> bool {
        self.is_damageable() && self.damage() >= self.max_damage().saturating_sub(1)
    }
    // Inherent grow/shrink are algorithm-internal (the trait
    // `DurabilityStorage::shrink` is the external surface);
    // saturating, not wrapping: a wrapped count went negative
    // and read as an empty stack instead of a full one, and
    // `shrink(i32::MIN)` wrapped its negation back to MIN.
    // Plain arithmetic on the raw count, not the masked
    // `count()` (0 while empty/air), matching
    // `component_durability`: basing it on the mask shrank an
    // air stack's raw 64 to -1, raised a raw -5 to -1 on
    // `shrink(1)`, and resurrected a below-zero stack to a
    // live count 1 on a single `grow(1)`.
    fn grow(&mut self, amount: i32) {
        self.count = self.count.saturating_add(amount);
    }
    fn shrink(&mut self, amount: i32) {
        self.count = self.count.saturating_sub(amount);
    }
}

/// Storage operations used by the native durability algorithm. Component-backed
/// implementations can preserve patch mutations and errors at each write.
pub trait DurabilityStorage: Clone {
    type Error;
    fn is_damageable(&self) -> bool;
    fn damage(&self) -> i32;
    fn max_damage(&self) -> i32;
    fn set_damage(&mut self, value: i32) -> Result<(), Self::Error>;
    fn is_broken(&self) -> bool;
    fn shrink(&mut self, amount: i32);
}
impl DurabilityStorage for DurabilityStack {
    type Error = std::convert::Infallible;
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
        self.set_damage(value);
        Ok(())
    }
    fn is_broken(&self) -> bool {
        self.is_broken()
    }
    fn shrink(&mut self, amount: i32) {
        self.shrink(amount);
    }
}
pub trait DurabilityWorld {
    type Error;
    type Stack: DurabilityStorage;
    fn storage_error(error: <Self::Stack as DurabilityStorage>::Error) -> Self::Error;
    fn infinite_materials(&mut self, stack: &mut Self::Stack) -> Result<bool, Self::Error>;
    /// Positive durability changes pass through the enchantment float pipeline,
    /// including when the stack has no enchantments.
    fn process_enchantments(
        &mut self,
        stack: &mut Self::Stack,
        amount: i32,
    ) -> Result<i32, Self::Error>;
    fn durability_changed(
        &mut self,
        stack: &mut Self::Stack,
        damage: i32,
    ) -> Result<(), Self::Error>;
    /// Called after shrinking the original stack, with the pre-shrink copy.
    fn broken(&mut self, stack: &mut Self::Stack, copy: Self::Stack) -> Result<(), Self::Error>;
}

pub fn unenchanted_change(amount: i32) -> i32 {
    (amount as f32) as i32
}

fn process_change<W: DurabilityWorld>(
    stack: &mut W::Stack,
    world: &mut W,
    amount: i32,
    server_player: bool,
) -> Result<i32, W::Error> {
    if !stack.is_damageable() || (server_player && world.infinite_materials(stack)?) {
        return Ok(0);
    }
    // `infinite_materials` receives `&mut stack`: a stack it
    // flipped undamageable (unbreakable / air / empty /
    // component removed) must not go on to roll enchantments
    // or take wear, even though it returned `false`.
    if server_player && !stack.is_damageable() {
        return Ok(0);
    }
    if amount > 0 {
        world.process_enchantments(stack, amount)
    } else {
        Ok(amount)
    }
}

fn apply_damage<W: DurabilityWorld>(
    stack: &mut W::Stack,
    world: &mut W,
    damage: i32,
    server_player: bool,
) -> Result<(), W::Error> {
    apply_damage_with_break_callback(stack, world, damage, server_player, true)
}

fn apply_damage_with_break_callback<W: DurabilityWorld>(
    stack: &mut W::Stack,
    world: &mut W,
    damage: i32,
    server_player: bool,
    notify_break: bool,
) -> Result<(), W::Error> {
    if server_player {
        world.durability_changed(stack, damage)?;
    }
    stack.set_damage(damage).map_err(W::storage_error)?;
    // The without-breaking path must not shrink either: Horizon
    // `hurtWithoutBreaking` only writes the capped damage value.
    // Shrinking here broke (consumed) an elytra whenever storage
    // reported broken after the capped write -- e.g. a max that
    // flipped during the world callbacks above, so the cap no
    // longer sat below the max `is_broken` reads.
    if notify_break && stack.is_broken() {
        let copy = stack.clone();
        stack.shrink(1);
        world.broken(stack, copy)?;
    }
    Ok(())
}

/// The server-level overload; callers supply the already selected player kind.
pub fn hurt_and_break<W: DurabilityWorld>(
    stack: &mut W::Stack,
    world: &mut W,
    amount: i32,
    server_player: bool,
) -> Result<(), W::Error> {
    let amount = process_change(stack, world, amount, server_player)?;
    // `process_enchantments` also receives `&mut stack`:
    // re-check damageability before writing, or a stack flipped
    // unbreakable/air/empty there still took wear, fired the
    // `durability_changed` side-table write, and (count flipped
    // to 0) shrank below zero with a `broken` callback.
    if amount != 0 && stack.is_damageable() {
        // Saturating, not wrapping: the Bedrock caller clamps an
        // i64 wear amount to i32::MAX, so a worn stack's
        // damage + amount overflowed negative and set_damage
        // clamped it to 0 -- a huge hit fully repaired the item
        // instead of breaking it. Floored at 0 for the mirror
        // case: a negative amount (or a negative enchantment
        // result) is a repair, but past pristine it handed
        // `durability_changed` -- the caller's side-table write
        // -- and generic storage a negative wear value; only
        // some storages clamp in `set_damage`. Over-max stays
        // unclamped: the break verdict and the changed value
        // carry the full hit.
        let damage = stack.damage().saturating_add(amount).max(0);
        apply_damage(stack, world, damage, server_player)?;
    }
    Ok(())
}

/// The body after the server-player/level checks of hurtWithoutBreaking.
pub fn hurt_without_breaking<W: DurabilityWorld>(
    stack: &mut W::Stack,
    world: &mut W,
    amount: i32,
) -> Result<(), W::Error> {
    let amount = process_change(stack, world, amount, true)?;
    // Same post-callback damageability re-check as
    // `hurt_and_break`: a stack flipped undamageable inside
    // `process_enchantments` must not take the capped write.
    if amount != 0 && stack.is_damageable() {
        // Read the max once, after the world callbacks in
        // `process_change` (which receive `&mut stack`): a max
        // that flipped non-positive there made the old
        // `wrapping_sub(1)` cap negative -- a full repair via
        // `durability_changed(negative)` + clamped write -- or,
        // at i32::MIN, i32::MAX, letting the write reach the
        // break verdict. Fail closed instead: no positive max,
        // no wear. Saturating add for the same i32::MAX-clamped
        // caller amount as hurt_and_break.
        let max_damage = stack.max_damage();
        if max_damage <= 0 {
            return Ok(());
        }
        // Clamped, not just capped: a negative amount past
        // pristine likewise produced a negative wear value
        // for `durability_changed` / generic storage.
        let damage = stack
            .damage()
            .saturating_add(amount)
            .clamp(0, max_damage.saturating_sub(1));
        apply_damage_with_break_callback(stack, world, damage, true, false)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Default)]
    struct World {
        infinite: bool,
        enchant_delta: i32,
        flip_unbreakable_in_infinite: bool,
        flip_unbreakable_in_enchant: bool,
        events: Vec<String>,
    }
    impl DurabilityWorld for World {
        type Error = std::convert::Infallible;
        type Stack = DurabilityStack;
        fn storage_error(error: std::convert::Infallible) -> Self::Error {
            match error {}
        }
        fn infinite_materials(
            &mut self,
            stack: &mut Self::Stack,
        ) -> Result<bool, Self::Error> {
            self.events.push("infinite".into());
            if self.flip_unbreakable_in_infinite {
                stack.unbreakable = true;
            }
            Ok(self.infinite)
        }
        fn process_enchantments(
            &mut self,
            stack: &mut Self::Stack,
            amount: i32,
        ) -> Result<i32, Self::Error> {
            self.events.push(format!("enchant:{amount}"));
            if self.flip_unbreakable_in_enchant {
                stack.unbreakable = true;
            }
            Ok(amount + self.enchant_delta)
        }
        fn durability_changed(
            &mut self,
            stack: &mut Self::Stack,
            damage: i32,
        ) -> Result<(), Self::Error> {
            // Horizon order: notification before the write lands.
            self.events
                .push(format!("changed:{}->{}", stack.damage(), damage));
            Ok(())
        }
        fn broken(
            &mut self,
            stack: &mut Self::Stack,
            copy: Self::Stack,
        ) -> Result<(), Self::Error> {
            self.events
                .push(format!("broken:{}:{}", stack.count(), copy.count()));
            Ok(())
        }
    }

    #[test]
    fn bedrock_projection_clamps_and_undamageable_has_no_components() {
        let worn = DurabilityStack::bedrock(336, 999, 1, false);
        assert_eq!(worn.damage(), 336);
        assert!(worn.is_broken());
        assert_eq!(DurabilityStack::bedrock(336, -5, 1, false).damage(), 0);
        let stick = DurabilityStack::bedrock(0, 5, 1, false);
        assert!(!stick.is_damageable());
        assert_eq!(stick.max_damage(), 0);
    }

    #[test]
    fn hurt_and_break_ordering_gates_and_break_copy() {
        // Creative server player: infinite gate stops everything.
        let mut stack = DurabilityStack::bedrock(10, 9, 2, false);
        let mut world = World {
            infinite: true,
            ..Default::default()
        };
        hurt_and_break(&mut stack, &mut world, 5, true).unwrap();
        assert_eq!(stack.damage(), 9);
        assert_eq!(world.events, ["infinite"]);
        // Non-server-player ignores infinite materials, enchantments run,
        // changed fires before the write, broken sees the pre-shrink copy.
        let mut world = World {
            infinite: true,
            enchant_delta: -4,
            ..Default::default()
        };
        hurt_and_break(&mut stack, &mut world, 5, false).unwrap();
        assert_eq!(stack.count(), 1);
        assert_eq!(
            world.events,
            ["enchant:5", "broken:1:2"]
        );
        // Zero processed amount applies nothing.
        let mut stack = DurabilityStack::bedrock(10, 3, 1, false);
        let mut world = World {
            enchant_delta: -5,
            ..Default::default()
        };
        hurt_and_break(&mut stack, &mut world, 5, true).unwrap();
        assert_eq!(stack.damage(), 3);
        assert_eq!(world.events, ["infinite", "enchant:5"]);
    }

    #[test]
    fn hurt_without_breaking_caps_at_max_minus_one() {
        // Elytra path: caps below max, never shrinks, no broken callback.
        let mut stack = DurabilityStack::bedrock(432, 430, 1, false);
        let mut world = World::default();
        hurt_without_breaking(&mut stack, &mut world, 5).unwrap();
        assert_eq!(stack.damage(), 431);
        assert_eq!(stack.count(), 1);
        assert_eq!(
            world.events,
            ["infinite", "enchant:5", "changed:430->431"]
        );
        // Already at the cap: same value rewritten, still no break.
        hurt_without_breaking(&mut stack, &mut world, 1).unwrap();
        assert_eq!(stack.damage(), 431);
        assert!(!stack.is_broken());
    }

    #[test]
    fn huge_amount_breaks_or_caps_instead_of_repairing() {
        // The live caller clamps i64 wear to i32::MAX; on an
        // already-worn stack that must break (or cap), never
        // wrap negative and clamp back to pristine.
        let mut stack = DurabilityStack::bedrock(10, 9, 1, false);
        let mut world = World::default();
        hurt_and_break(&mut stack, &mut world, i32::MAX, true).unwrap();
        assert_eq!(stack.count(), 0);
        assert!(world.events.iter().any(|e| e.starts_with("broken:")));

        let mut stack = DurabilityStack::bedrock(432, 430, 1, false);
        let mut world = World::default();
        hurt_without_breaking(&mut stack, &mut world, i32::MAX).unwrap();
        assert_eq!(stack.damage(), 431);
        assert_eq!(stack.count(), 1);
    }

    #[test]
    fn broken_verdict_survives_the_break_shrink() {
        // Count-1 break: shrink lands on 0, but the verdict and
        // wear must still read back broken (the shield adapter's
        // `broken` callback and any caller read-back see the
        // shrunk stack), not pristine/empty.
        let mut stack = DurabilityStack::bedrock(10, 9, 1, false);
        let mut world = World::default();
        hurt_and_break(&mut stack, &mut world, 5, true).unwrap();
        assert_eq!(stack.count(), 0);
        assert!(stack.is_broken());
        assert_eq!(stack.damage(), 10);
        assert_eq!(stack.max_damage(), 10);
        assert_eq!(
            world.events,
            ["infinite", "enchant:5", "changed:9->14", "broken:0:1"]
        );
    }

    #[test]
    fn nonpositive_max_component_is_never_damageable_or_broken() {
        // Catalog/struct-literal boundary can carry Some(0) (or
        // a negative) max: that is undamageable like `bedrock`
        // <= 0, never instantly broken, and a hit is a no-op
        // before any world callback fires.
        for max in [0, -3] {
            let mut stack = DurabilityStack {
                count: 1,
                air: false,
                max_damage: Some(max),
                damage: Some(2),
                unbreakable: false,
            };
            assert!(!stack.is_damageable());
            assert!(!stack.is_broken());
            assert!(!stack.next_damage_will_break());
            assert_eq!(stack.damage(), 0);
            let mut world = World::default();
            hurt_and_break(&mut stack, &mut world, 5, true).unwrap();
            assert_eq!(stack.count(), 1);
            assert!(world.events.is_empty());
        }
        // set_damage must not manufacture a damage component
        // onto a stack that has none.
        let mut stack = DurabilityStack {
            count: 1,
            air: false,
            max_damage: Some(10),
            damage: None,
            unbreakable: false,
        };
        stack.set_damage(5);
        assert_eq!(stack.damage, None);
        assert!(!stack.is_damageable());
    }

    #[test]
    fn grow_saturates_instead_of_wrapping_to_empty() {
        let mut stack = DurabilityStack::bedrock(10, 0, i32::MAX, false);
        stack.grow(1);
        assert_eq!(stack.count(), i32::MAX);
        assert!(!stack.is_empty());
    }

    #[test]
    fn grow_shrink_use_raw_count_not_the_masked_empty_count() {
        // Shrinking below zero then growing back only reaches
        // zero; it does not resurrect the stack in one step
        // (the masked `count()` base turned raw -1 + grow(1)
        // into a live count 1).
        let mut stack = DurabilityStack::bedrock(10, 0, 1, false);
        stack.shrink(2);
        assert_eq!(stack.count, -1);
        assert_eq!(stack.count(), 0);
        stack.grow(1);
        assert_eq!(stack.count, 0);
        assert_eq!(stack.count(), 0);
        assert!(!stack.is_damageable());
        stack.grow(1);
        assert_eq!(stack.count(), 1);
        assert!(stack.is_damageable());
        // A raw negative count keeps decreasing on shrink
        // instead of jumping up to -1, and stays empty.
        let mut drained = DurabilityStack::bedrock(10, 0, -5, false);
        drained.shrink(1);
        assert_eq!(drained.count, -6);
        drained.grow(1);
        assert_eq!(drained.count, -5);
        assert!(drained.is_empty());
        // Air keeps plain raw arithmetic (masked base shrank
        // raw 64 to -1) while still reading empty/undamageable.
        let mut air = DurabilityStack::bedrock(10, 0, 64, true);
        air.shrink(1);
        assert_eq!(air.count, 63);
        air.grow(5);
        assert_eq!(air.count, 68);
        assert_eq!(air.count(), 0);
        assert!(air.is_empty());
        assert!(!air.is_damageable());
        // Saturation at both ends, including shrink(i32::MIN).
        let mut stack = DurabilityStack::bedrock(10, 0, 1, false);
        stack.shrink(i32::MIN);
        assert_eq!(stack.count, i32::MAX);
        let mut stack = DurabilityStack::bedrock(10, 0, -5, false);
        stack.grow(i32::MIN);
        assert_eq!(stack.count, i32::MIN);
        assert!(stack.is_empty());
    }

    #[test]
    fn bedrock_air_projection_drops_durability_components() {
        // Air with a stale catalog max / stored wear must read
        // component-less like an undamageable item, not leak
        // max/damage through the non-empty-gated reads.
        let air = DurabilityStack::bedrock(336, 200, 1, true);
        assert_eq!(air.max_damage, None);
        assert_eq!(air.damage, None);
        assert_eq!(air.max_damage(), 0);
        assert_eq!(air.damage(), 0);
        assert!(!air.is_damageable());
        assert!(!air.is_broken());
        // Count-0 non-air keeps its components: the break
        // verdict/wear read-back after the break shrink.
        let broken = DurabilityStack::bedrock(10, 10, 0, false);
        assert_eq!(broken.max_damage(), 10);
        assert_eq!(broken.damage(), 10);
        assert!(broken.is_broken());
    }

    /// Storage whose max / broken verdict can flip inside the
    /// world callbacks (`process_enchantments` receives
    /// `&mut stack`), like the flipping storage
    /// `blocking_item_damage` already guards against.
    #[derive(Clone)]
    struct FlippingStack {
        damage: i32,
        max_damage: i32,
        broken: bool,
        shrinks: i32,
    }
    impl DurabilityStorage for FlippingStack {
        type Error = std::convert::Infallible;
        fn is_damageable(&self) -> bool {
            true
        }
        fn damage(&self) -> i32 {
            self.damage
        }
        fn max_damage(&self) -> i32 {
            self.max_damage
        }
        fn set_damage(&mut self, value: i32) -> Result<(), Self::Error> {
            self.damage = value;
            Ok(())
        }
        fn is_broken(&self) -> bool {
            self.broken
        }
        fn shrink(&mut self, amount: i32) {
            self.shrinks += amount;
        }
    }
    #[derive(Default)]
    struct FlippingWorld {
        flip_max_to: Option<i32>,
        changed: Vec<i32>,
        broken_calls: u32,
    }
    impl DurabilityWorld for FlippingWorld {
        type Error = std::convert::Infallible;
        type Stack = FlippingStack;
        fn storage_error(error: std::convert::Infallible) -> Self::Error {
            match error {}
        }
        fn infinite_materials(
            &mut self,
            _stack: &mut Self::Stack,
        ) -> Result<bool, Self::Error> {
            Ok(false)
        }
        fn process_enchantments(
            &mut self,
            stack: &mut Self::Stack,
            amount: i32,
        ) -> Result<i32, Self::Error> {
            if let Some(max) = self.flip_max_to {
                stack.max_damage = max;
            }
            Ok(amount)
        }
        fn durability_changed(
            &mut self,
            _stack: &mut Self::Stack,
            damage: i32,
        ) -> Result<(), Self::Error> {
            self.changed.push(damage);
            Ok(())
        }
        fn broken(
            &mut self,
            _stack: &mut Self::Stack,
            _copy: Self::Stack,
        ) -> Result<(), Self::Error> {
            self.broken_calls += 1;
            Ok(())
        }
    }

    #[test]
    fn hurt_without_breaking_never_repairs_shrinks_or_breaks_on_flipped_max() {
        // Max flips non-positive inside process_enchantments:
        // no wear, no negative durability_changed repair, no
        // shrink -- for 0, a negative, and i32::MIN alike.
        for flipped in [0, -3, i32::MIN] {
            let mut stack = FlippingStack {
                damage: 430,
                max_damage: 432,
                broken: false,
                shrinks: 0,
            };
            let mut world = FlippingWorld {
                flip_max_to: Some(flipped),
                ..Default::default()
            };
            hurt_without_breaking(&mut stack, &mut world, 5).unwrap();
            assert_eq!(stack.damage, 430, "flipped max {flipped}");
            assert_eq!(stack.shrinks, 0, "flipped max {flipped}");
            assert!(world.changed.is_empty(), "flipped max {flipped}");
            assert_eq!(world.broken_calls, 0, "flipped max {flipped}");
        }
        // Storage reporting broken after the capped write still
        // must not shrink or fire broken: without-breaking only
        // writes the capped value (431), exactly like Horizon.
        let mut stack = FlippingStack {
            damage: 430,
            max_damage: 432,
            broken: true,
            shrinks: 0,
        };
        let mut world = FlippingWorld::default();
        hurt_without_breaking(&mut stack, &mut world, 5).unwrap();
        assert_eq!(stack.damage, 431);
        assert_eq!(stack.shrinks, 0);
        assert_eq!(world.changed, [431]);
        assert_eq!(world.broken_calls, 0);
    }

    #[test]
    fn negative_amount_repairs_to_pristine_not_negative_wear() {
        // A repair past pristine floors at 0 in the value handed
        // to `durability_changed` (the side-table write), never
        // negative -- for a raw negative amount, a negative
        // enchantment result, and the without-breaking path.
        let mut stack = DurabilityStack::bedrock(10, 3, 1, false);
        let mut world = World::default();
        hurt_and_break(&mut stack, &mut world, i32::MIN, true).unwrap();
        assert_eq!(stack.damage(), 0);
        assert_eq!(stack.count(), 1);
        assert!(!stack.is_broken());
        assert_eq!(world.events, ["infinite", "changed:3->0"]);

        let mut stack = DurabilityStack::bedrock(10, 3, 1, false);
        let mut world = World {
            enchant_delta: -10,
            ..Default::default()
        };
        hurt_and_break(&mut stack, &mut world, 5, true).unwrap();
        assert_eq!(stack.damage(), 0);
        assert_eq!(world.events, ["infinite", "enchant:5", "changed:3->0"]);

        let mut stack = DurabilityStack::bedrock(432, 2, 1, false);
        let mut world = World::default();
        hurt_without_breaking(&mut stack, &mut world, -10).unwrap();
        assert_eq!(stack.damage(), 0);
        assert_eq!(stack.count(), 1);
        assert_eq!(world.events, ["infinite", "changed:2->0"]);
    }

    #[test]
    fn stack_flipped_undamageable_in_callback_never_wears() {
        // Both world callbacks receive `&mut stack`. A stack
        // flipped unbreakable inside `process_enchantments`
        // previously still took wear and fired the
        // `durability_changed` side-table write (changed:9->14,
        // damage clamped to 10); flipped inside
        // `infinite_materials` (returning false) it even went
        // on to roll enchantments first.
        let mut stack = DurabilityStack::bedrock(10, 9, 1, false);
        let mut world = World {
            flip_unbreakable_in_enchant: true,
            ..Default::default()
        };
        hurt_and_break(&mut stack, &mut world, 5, true).unwrap();
        assert_eq!(stack.damage(), 9);
        assert_eq!(stack.count(), 1);
        assert!(!stack.is_broken());
        assert_eq!(world.events, ["infinite", "enchant:5"]);

        let mut stack = DurabilityStack::bedrock(10, 9, 1, false);
        let mut world = World {
            flip_unbreakable_in_infinite: true,
            ..Default::default()
        };
        hurt_and_break(&mut stack, &mut world, 5, true).unwrap();
        assert_eq!(stack.damage(), 9);
        assert_eq!(stack.count(), 1);
        assert_eq!(world.events, ["infinite"]);

        // Without-breaking path: no capped write either.
        let mut stack = DurabilityStack::bedrock(432, 430, 1, false);
        let mut world = World {
            flip_unbreakable_in_enchant: true,
            ..Default::default()
        };
        hurt_without_breaking(&mut stack, &mut world, 5).unwrap();
        assert_eq!(stack.damage(), 430);
        assert_eq!(stack.count(), 1);
        assert_eq!(world.events, ["infinite", "enchant:5"]);
    }

    #[test]
    fn unenchanted_change_is_the_float_pipeline() {
        assert_eq!(unenchanted_change(5), 5);
        // 2^24 + 1 rounds down through f32, exactly like Java's float cast.
        assert_eq!(unenchanted_change(16_777_217), 16_777_216);
    }
}
