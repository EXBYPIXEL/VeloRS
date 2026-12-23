//! Blocking-component durability dispatch bound to stored item durability.
//!
//! Horizon copy of `BlocksAttacks.hurtBlockingItem` ordering, harmonized to
//! Bedrock: the entity is a player on an authoritative server level, so the
//! production adapter (`inventory::ShieldBlockingWorld`, reached from
//! `server::damage_player_from` via `Player::apply_shield_block` ->
//! `item_blocking` dispatch -> `Inventory::damage_shield_at`) reports
//! `is_player`/`is_server_player`/`entity_level_is_server` true and
//! `level_is_client` false. Those four gates are therefore constant
//! on the only Bedrock path: their false/client branches below are
//! retained Horizon ordering, not live Bedrock behaviour, and no
//! caller-less branch here may be cited as wired. One harmonization
//! exception: a player who is not a server player still gets the
//! award (Horizon's award gate is player + non-client level), but
//! never wears here -- `hurt_and_break` only honours creative
//! (`infinite_materials`) and only fires the adapter's
//! `durability_changed` real-wear hook for a server player, so
//! wearing the projection for anyone else would diverge from the
//! real inventory silently (and wear in creative). Fail closed.
//! The `ITEM_USED` award is likewise enacted by `Player::apply_shield_block` (the
//! stats owner) before `damage_shield_at`, so the adapter's
//! `award_item_used` is a no-op to avoid awarding twice; the award
//! call below only preserves Horizon order for other adapters.
//! Creative (`infinite_materials`, gamemode 1 in the adapter) is
//! honoured inside `item_durability::hurt_and_break`, and the real
//! wear / Unbreaking rolls / unbreakable gate / break-and-purge stay
//! in `Inventory::damage_ref`, invoked from the adapter's
//! `durability_changed` hook -- the projection stack the caller
//! builds always reports `unbreakable: false`, so this module's
//! unbreakable test pins the generic gate, not the live one. This
//! function is the sole owner of the dispatch order and gates
//! below; no local reimplementation of them may remain in the caller.
//!
//! Bedrock harmonization: wear points are capped at the stack's full
//! durability. Points past that cannot consume more (the live
//! `damage_ref` already caps its per-point Unbreaking rolls at the
//! same limit, so the cap changes no roll), but an uncapped absurd
//! amount saturates `ItemDamageFunction::apply` to `i32::MAX` and
//! would hand the adapter that as its requested wear. The cap and
//! the corrupt-max guard below apply whether or not the stack
//! reports damageable: `DurabilityStorage` makes no purity promise,
//! so an undamageable-at-read stack whose `is_damageable` flips
//! true inside `hurt_and_break` previously received the raw
//! `i32::MAX` amount there. For a pure undamageable stack this
//! changes nothing observable -- `hurt_and_break`'s own gate
//! already wears nothing and fires no world callback -- it only
//! bounds what a flipping stack can be handed. A stack reporting
//! a non-positive `max_damage` is corrupt or undamageable (the
//! live projection is built from the shield catalog limit, always
//! positive, and `DurabilityStack::is_damageable` already excludes
//! a non-positive max, so this guard covers generic storage whose
//! `is_damageable` does not imply one): it wears and breaks
//! nothing here instead of the old `max(1)` cap forcing one wear
//! point -- and a negative `durability_changed` value -- through
//! `hurt_and_break`. The max is read once for both the guard and
//! the cap: a second read flipping non-positive turned
//! `amount.min(max)` negative, which `hurt_and_break` applies as
//! a repair. The stack's current wear is guarded the same way:
//! generic storage reporting a wear outside `0..=max_damage`
//! previously reached `hurt_and_break`, where a negative wear
//! was floored to a pristine `durability_changed(0)` (a repair
//! notification for a hit that should only wear) and a wear past
//! the max handed the adapter an absolute changed value past
//! `max + capped wear` -- up to `i32::MAX` -- defeating the cap
//! above. It now fails closed after the award, like a corrupt
//! max. Wear exactly at the max is in range and still breaks on
//! the hit. The live projection clamps stored wear into
//! `0..=max` when built (`DurabilityStack::bedrock`), so no
//! production path changes. The same bound applies to the two
//! values `hurt_and_break` hands back through the adapter: the
//! enchantment pipeline's result and the absolute
//! `durability_changed` value. The pipeline is only ever asked
//! to reduce the capped wear (Unbreaking; the live adapter is
//! identity there and rolls in `damage_ref`), so a result past
//! the wear -- or negative, which `hurt_and_break` would apply
//! as a repair -- is clamped to `0..=wear` instead of defeating
//! the cap above. Likewise the changed value is clamped to
//! `current..=current + wear`: for stable storage it already
//! lies there (`current + processed`), so nothing observable
//! changes, but storage whose reported wear flips after the
//! guard read above (or a callback mutating it) cannot hand
//! the adapter a repair-to-pristine or past-the-bound absolute
//! value. The projection's own `set_damage` write still follows
//! storage's flipped report, except in the suppressed-break
//! case below; otherwise only the adapter-facing values are
//! bounded here. The `broken` callback is bounded the same
//! way: it is forwarded only when the guard-read wear plus
//! the clamped processed wear actually reaches the guard-read
//! max. Storage flipping its reported wear (or `set_damage`
//! storing a past-max value) made `is_broken` fire the
//! adapter's break-and-purge for a hit whose bounded changed
//! value sat far below the max; suppressing that callback
//! keeps the real inventory intact, while a genuine
//! reach-the-max hit still breaks exactly as before.
//! Suppression alone was not enough: `hurt_and_break` shrinks
//! the stack before the callback, so a suppressed break still
//! consumed the projection (count 0, flipped past-max wear)
//! while the real stack survived. The suppressed path now
//! undoes that shrink (`shrink(-1)`, Horizon's grow-negative
//! semantics, which `DurabilityStack` mirrors) and restores
//! the projection wear to guard-read current + processed, so
//! projection and real inventory agree the shield survived.
use crate::{
    blocking_rules::ItemDamageFunction,
    item_durability::{self, DurabilityStorage, DurabilityWorld},
};

pub trait BlockingItemDamageWorld: DurabilityWorld {
    type Level: Copy;
    fn is_player(&self) -> bool;
    fn is_server_player(&self) -> bool;
    fn level_is_client(
        &mut self,
        stack: &mut Self::Stack,
        level: Self::Level,
    ) -> Result<bool, Self::Error>;
    /// Implementations capture the stack's current item type before awarding it.
    fn award_item_used(&mut self, stack: &mut Self::Stack) -> Result<(), Self::Error>;
    fn entity_level_is_server(&mut self, stack: &mut Self::Stack) -> Result<bool, Self::Error>;
}

/// Adapter-facing bound for one `hurt_and_break` call (see
/// module docs): forwards every callback unchanged except the
/// enchantment result, clamped to `0..=wear`, the absolute
/// changed value, clamped to `current..=current + wear`, and
/// the `broken` callback, forwarded only when
/// `current + processed` reaches `max_damage` (a suppressed
/// break also undoes `hurt_and_break`'s pre-callback shrink
/// and restores the projection wear; see module docs). All
/// three bounds are no-ops for stable storage and a reducing
/// enchantment pipeline, which is every live path.
struct BoundedWearWorld<'a, W> {
    inner: &'a mut W,
    wear: i32,
    current: i32,
    max_damage: i32,
    processed: i32,
}

impl<W: DurabilityWorld> DurabilityWorld for BoundedWearWorld<'_, W> {
    type Error = W::Error;
    type Stack = W::Stack;
    fn storage_error(error: <Self::Stack as DurabilityStorage>::Error) -> Self::Error {
        W::storage_error(error)
    }
    fn infinite_materials(&mut self, stack: &mut Self::Stack) -> Result<bool, Self::Error> {
        self.inner.infinite_materials(stack)
    }
    fn process_enchantments(
        &mut self,
        stack: &mut Self::Stack,
        amount: i32,
    ) -> Result<i32, Self::Error> {
        let processed = self.inner.process_enchantments(stack, amount)?;
        self.processed = processed.clamp(0, amount.min(self.wear).max(0));
        Ok(self.processed)
    }
    fn durability_changed(
        &mut self,
        stack: &mut Self::Stack,
        damage: i32,
    ) -> Result<(), Self::Error> {
        let bound = self.current.saturating_add(self.wear);
        self.inner
            .durability_changed(stack, damage.clamp(self.current, bound))
    }
    fn broken(&mut self, stack: &mut Self::Stack, copy: Self::Stack) -> Result<(), Self::Error> {
        // Only a hit whose bounded wear genuinely reaches the
        // guard-read max may purge the real stack (see module
        // docs); a flipped `is_broken` report below that bound
        // is suppressed, never forwarded.
        if self.current.saturating_add(self.processed) >= self.max_damage {
            self.inner.broken(stack, copy)
        } else {
            // `hurt_and_break` already shrank the stack and
            // wrote the flipped wear before this callback:
            // undo both, or the suppressed break still
            // consumes the projection while the real stack
            // survives (see module docs).
            stack.shrink(-1);
            stack
                .set_damage(self.current.saturating_add(self.processed))
                .map_err(W::storage_error)
        }
    }
}

pub fn hurt<W: BlockingItemDamageWorld>(
    stack: &mut W::Stack,
    world: &mut W,
    level: W::Level,
    damage: f32,
    rule: ItemDamageFunction,
) -> Result<(), W::Error> {
    if !world.is_player() {
        return Ok(());
    }
    if !world.level_is_client(stack, level)? {
        world.award_item_used(stack)?;
    }
    let amount = rule.apply(damage);
    if amount > 0 && world.entity_level_is_server(stack)? {
        // Fail closed for a non-server player (see module
        // docs): the award above already fired, but creative
        // and the adapter's real-wear hook only exist for a
        // server player, so the projection must not wear
        // silently.
        if !world.is_server_player() {
            return Ok(());
        }
        // Cap at full durability and fail closed on a
        // non-positive max (award above already fired, as in
        // Horizon order), damageable or not: the raw amount must
        // never reach `hurt_and_break`, whose own `is_damageable`
        // read may disagree with one made here (see module docs).
        // Read once: the guard and the cap must agree on the
        // same max.
        let max_damage = stack.max_damage();
        if max_damage <= 0 {
            return Ok(());
        }
        // Fail closed on corrupt current wear too (see module
        // docs): outside `0..=max_damage` the absolute changed
        // value `hurt_and_break` reports is either a repair to
        // pristine or past the cap's bound. Exactly at the max
        // stays in range and breaks on this hit.
        let current = stack.damage();
        if !(0..=max_damage).contains(&current) {
            return Ok(());
        }
        let wear = amount.min(max_damage);
        let mut bounded = BoundedWearWorld {
            inner: world,
            wear,
            current,
            max_damage,
            processed: 0,
        };
        item_durability::hurt_and_break(stack, &mut bounded, wear, true)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::item_durability::{unenchanted_change, DurabilityStack};
    use std::convert::Infallible;

    /// Vanilla shield preset: free below 3 blocked, else floor(1 + blocked).
    const SHIELD: ItemDamageFunction = ItemDamageFunction {
        threshold: 3.0,
        base: 1.0,
        factor: 1.0,
    };

    #[derive(Default)]
    struct World {
        player: bool,
        server_player: bool,
        client_level: bool,
        entity_server: bool,
        infinite: bool,
        awards: u32,
        changed: Vec<i32>,
        broken: u32,
        events: Vec<&'static str>,
    }

    impl World {
        fn bedrock_server_player() -> Self {
            Self {
                player: true,
                server_player: true,
                entity_server: true,
                ..Self::default()
            }
        }
    }

    impl DurabilityWorld for World {
        type Error = Infallible;
        type Stack = DurabilityStack;
        fn storage_error(error: Infallible) -> Infallible {
            match error {}
        }
        fn infinite_materials(&mut self, _stack: &mut DurabilityStack) -> Result<bool, Infallible> {
            Ok(self.infinite)
        }
        fn process_enchantments(
            &mut self,
            _stack: &mut DurabilityStack,
            amount: i32,
        ) -> Result<i32, Infallible> {
            Ok(unenchanted_change(amount))
        }
        fn durability_changed(
            &mut self,
            _stack: &mut DurabilityStack,
            damage: i32,
        ) -> Result<(), Infallible> {
            self.changed.push(damage);
            self.events.push("changed");
            Ok(())
        }
        fn broken(
            &mut self,
            _stack: &mut DurabilityStack,
            _copy: DurabilityStack,
        ) -> Result<(), Infallible> {
            self.broken += 1;
            self.events.push("broken");
            Ok(())
        }
    }

    impl BlockingItemDamageWorld for World {
        type Level = ();
        fn is_player(&self) -> bool {
            self.player
        }
        fn is_server_player(&self) -> bool {
            self.server_player
        }
        fn level_is_client(
            &mut self,
            _stack: &mut DurabilityStack,
            _level: (),
        ) -> Result<bool, Infallible> {
            Ok(self.client_level)
        }
        fn award_item_used(&mut self, _stack: &mut DurabilityStack) -> Result<(), Infallible> {
            self.awards += 1;
            self.events.push("award");
            Ok(())
        }
        fn entity_level_is_server(
            &mut self,
            _stack: &mut DurabilityStack,
        ) -> Result<bool, Infallible> {
            Ok(self.entity_server)
        }
    }

    fn shield(damage: i32, max_damage: i32) -> DurabilityStack {
        DurabilityStack {
            count: 1,
            air: false,
            max_damage: Some(max_damage),
            damage: Some(damage),
            unbreakable: false,
        }
    }

    #[test]
    fn below_threshold_awards_but_wears_nothing() {
        let mut world = World::bedrock_server_player();
        let mut stack = shield(0, 336);
        hurt(&mut stack, &mut world, (), 2.9, SHIELD).unwrap();
        assert_eq!(world.awards, 1);
        assert_eq!(stack.damage(), 0);
        assert!(world.changed.is_empty());
        // A NaN blocked amount applies to 0, never to a wear.
        hurt(&mut stack, &mut world, (), f32::NAN, SHIELD).unwrap();
        assert_eq!(stack.damage(), 0);
    }

    #[test]
    fn blocked_hit_wears_floor_one_plus_blocked() {
        let mut world = World::bedrock_server_player();
        let mut stack = shield(0, 336);
        hurt(&mut stack, &mut world, (), 3.0, SHIELD).unwrap();
        assert_eq!(stack.damage(), 4);
        hurt(&mut stack, &mut world, (), 10.5, SHIELD).unwrap();
        assert_eq!(stack.damage(), 15);
        assert_eq!(world.awards, 2);
        assert_eq!(world.changed, vec![4, 15]);
        assert_eq!(world.broken, 0);
    }

    #[test]
    fn non_player_and_client_level_gates() {
        // Non-player: no award, no wear, whatever the hit.
        let mut world = World::bedrock_server_player();
        world.player = false;
        let mut stack = shield(0, 336);
        hurt(&mut stack, &mut world, (), 10.5, SHIELD).unwrap();
        assert_eq!((world.awards, stack.damage()), (0, 0));
        // Client level alone: no award, but the entity-level server
        // gate still lets the wear through (the two level reads are
        // distinct in Horizon: argument level vs entity level).
        let mut world = World::bedrock_server_player();
        world.client_level = true;
        hurt(&mut stack, &mut world, (), 10.5, SHIELD).unwrap();
        assert_eq!((world.awards, stack.damage()), (0, 11));
        // Entity not on a server level alone: award still fires,
        // no wear.
        let mut world = World::bedrock_server_player();
        world.entity_server = false;
        let mut stack = shield(0, 336);
        hurt(&mut stack, &mut world, (), 10.5, SHIELD).unwrap();
        assert_eq!((world.awards, stack.damage()), (1, 0));
        assert!(world.changed.is_empty());
    }

    #[test]
    fn non_server_player_awards_but_never_wears_silently() {
        // Player on a server level but not a server player:
        // Horizon's award gate (player + non-client level)
        // still fires, but wear fails closed -- `hurt_and_break`
        // honours creative and fires the adapter's
        // `durability_changed` real-wear hook only for a server
        // player, so wearing here would diverge the projection
        // from the real inventory with no notification (and
        // wear in creative). Both survival and creative.
        for infinite in [false, true] {
            let mut world = World::bedrock_server_player();
            world.server_player = false;
            world.infinite = infinite;
            let mut stack = shield(0, 336);
            hurt(&mut stack, &mut world, (), 10.5, SHIELD).unwrap();
            assert_eq!(world.awards, 1, "infinite {infinite}");
            assert_eq!(stack.damage(), 0, "infinite {infinite}");
            assert_eq!(stack.count(), 1, "infinite {infinite}");
            assert!(world.changed.is_empty(), "infinite {infinite}");
            assert_eq!(world.broken, 0, "infinite {infinite}");
            assert_eq!(world.events, vec!["award"], "infinite {infinite}");
        }
    }

    #[test]
    fn unbreakable_shield_awards_but_never_wears() {
        let mut world = World::bedrock_server_player();
        let mut stack = shield(0, 336);
        stack.unbreakable = true;
        hurt(&mut stack, &mut world, (), 10.5, SHIELD).unwrap();
        assert_eq!(world.awards, 1);
        assert_eq!(stack.damage(), 0);
        assert!(world.changed.is_empty());
        assert_eq!(world.broken, 0);
    }

    #[test]
    fn creative_infinite_materials_wears_nothing() {
        let mut world = World::bedrock_server_player();
        world.infinite = true;
        let mut stack = shield(0, 336);
        hurt(&mut stack, &mut world, (), 10.5, SHIELD).unwrap();
        assert_eq!(world.awards, 1);
        assert_eq!(stack.damage(), 0);
        assert!(world.changed.is_empty());
    }

    #[test]
    fn wear_past_max_breaks_and_shrinks() {
        let mut world = World::bedrock_server_player();
        let mut stack = shield(334, 336);
        hurt(&mut stack, &mut world, (), 3.0, SHIELD).unwrap();
        assert_eq!(world.broken, 1);
        assert_eq!(stack.count(), 0);
        // Horizon order: the ITEM_USED award captures the item
        // before wear, and the break callback runs last.
        assert_eq!(world.events, vec!["award", "changed", "broken"]);
    }

    #[test]
    fn huge_blocked_hit_breaks_worn_shield_never_repairs_it() {
        // `apply` saturates a huge blocked amount to i32::MAX;
        // capped at full durability the requested wear handed to
        // the adapter stays bounded, the shield breaks, and the
        // changed notification carries worn + full.
        let mut world = World::bedrock_server_player();
        let mut stack = shield(100, 336);
        hurt(&mut stack, &mut world, (), f32::MAX, SHIELD).unwrap();
        assert_eq!(world.broken, 1);
        assert_eq!(stack.count(), 0);
        assert_eq!(world.changed, vec![436]);
        assert_eq!(world.events, vec!["award", "changed", "broken"]);
        // Just past full durability caps the same way.
        let mut world = World::bedrock_server_player();
        let mut stack = shield(100, 336);
        hurt(&mut stack, &mut world, (), 400.0, SHIELD).unwrap();
        assert_eq!(world.broken, 1);
        assert_eq!(world.changed, vec![436]);
    }

    #[test]
    fn corrupt_nonpositive_max_damage_wears_and_breaks_nothing() {
        // Damageable in shape (max/damage present) but with a
        // non-positive limit. `DurabilityStack::is_damageable`
        // already excludes this, so the dispatch's own corrupt
        // guard is pinned separately below with a generic stack;
        // either way it fails closed and the award fired first.
        for max_damage in [0, -336] {
            let mut world = World::bedrock_server_player();
            let mut stack = shield(0, max_damage);
            hurt(&mut stack, &mut world, (), 10.5, SHIELD).unwrap();
            assert_eq!(world.awards, 1, "max {max_damage}");
            assert_eq!(stack.count(), 1, "max {max_damage}");
            assert!(world.changed.is_empty(), "max {max_damage}");
            assert_eq!(world.broken, 0, "max {max_damage}");
        }
    }

    #[test]
    fn non_finite_or_negative_blocked_amount_never_wears() {
        // `ItemDamageFunction::apply` fails closed on these, so
        // the dispatch awards (Horizon order) but wears nothing;
        // a finite huge amount breaking the shield is pinned by
        // `huge_blocked_hit_breaks_worn_shield_never_repairs_it`.
        for blocked in [f32::INFINITY, f32::NEG_INFINITY, -10.5, 0.0] {
            let mut world = World::bedrock_server_player();
            let mut stack = shield(0, 336);
            hurt(&mut stack, &mut world, (), blocked, SHIELD).unwrap();
            assert_eq!(world.awards, 1, "blocked {blocked}");
            assert_eq!(stack.damage(), 0, "blocked {blocked}");
            assert!(world.changed.is_empty(), "blocked {blocked}");
            assert_eq!(world.broken, 0, "blocked {blocked}");
        }
    }

    #[test]
    fn wear_landing_exactly_on_max_breaks() {
        // Wired boundary: 332 worn + floor(1 + 3.0) = 336 = max,
        // so the shield breaks on this hit, not the next one.
        let mut world = World::bedrock_server_player();
        let mut stack = shield(332, 336);
        hurt(&mut stack, &mut world, (), 3.0, SHIELD).unwrap();
        assert_eq!(world.changed, vec![336]);
        assert_eq!(world.broken, 1);
        assert_eq!(stack.count(), 0);
        assert_eq!(world.events, vec!["award", "changed", "broken"]);
        // One point short of the limit survives the same hit.
        let mut world = World::bedrock_server_player();
        let mut stack = shield(331, 336);
        hurt(&mut stack, &mut world, (), 3.0, SHIELD).unwrap();
        assert_eq!(stack.damage(), 335);
        assert_eq!(world.broken, 0);
        assert_eq!(stack.count(), 1);
    }

    /// Generic storage whose `is_damageable` does not imply a
    /// positive max, and whose `max_damage` answer can change
    /// between reads (`DurabilityStorage` promises no purity).
    #[derive(Clone)]
    struct FlipStack {
        damage: i32,
        count: i32,
        reads: std::cell::Cell<u32>,
        max_first: i32,
        max_rest: i32,
        damageable_first: bool,
    }

    impl DurabilityStorage for FlipStack {
        type Error = Infallible;
        fn is_damageable(&self) -> bool {
            // Flips true once `max_damage` has been read (see
            // the flipping test): the old dispatch read
            // `is_damageable` before the max, `hurt_and_break`
            // reads it after.
            self.reads.get() > 0 || self.damageable_first
        }
        fn damage(&self) -> i32 {
            self.damage
        }
        fn max_damage(&self) -> i32 {
            let read = self.reads.get();
            self.reads.set(read + 1);
            if read == 0 { self.max_first } else { self.max_rest }
        }
        fn set_damage(&mut self, value: i32) -> Result<(), Infallible> {
            self.damage = value;
            Ok(())
        }
        fn is_broken(&self) -> bool {
            self.damage >= 336
        }
        fn shrink(&mut self, amount: i32) {
            // Real shrink semantics (negative grows), not a
            // no-op: a no-op here hid the suppressed break
            // still consuming the projection stack.
            self.count = self.count.saturating_sub(amount);
        }
    }

    #[derive(Default)]
    struct FlipWorld {
        awards: u32,
        changed: Vec<i32>,
        broken: u32,
        /// Enchantment result override; `None` is the identity
        /// pipeline every live adapter uses.
        enchant_result: Option<i32>,
        /// Wear value the enchantment callback writes into the
        /// stack, simulating storage that flips after the
        /// dispatch's guard read.
        enchant_mutates_damage: Option<i32>,
    }

    impl DurabilityWorld for FlipWorld {
        type Error = Infallible;
        type Stack = FlipStack;
        fn storage_error(error: Infallible) -> Infallible {
            match error {}
        }
        fn infinite_materials(&mut self, _stack: &mut FlipStack) -> Result<bool, Infallible> {
            Ok(false)
        }
        fn process_enchantments(
            &mut self,
            stack: &mut FlipStack,
            amount: i32,
        ) -> Result<i32, Infallible> {
            if let Some(damage) = self.enchant_mutates_damage {
                stack.damage = damage;
            }
            Ok(self
                .enchant_result
                .unwrap_or_else(|| unenchanted_change(amount)))
        }
        fn durability_changed(
            &mut self,
            _stack: &mut FlipStack,
            damage: i32,
        ) -> Result<(), Infallible> {
            self.changed.push(damage);
            Ok(())
        }
        fn broken(
            &mut self,
            _stack: &mut FlipStack,
            _copy: FlipStack,
        ) -> Result<(), Infallible> {
            self.broken += 1;
            Ok(())
        }
    }

    impl BlockingItemDamageWorld for FlipWorld {
        type Level = ();
        fn is_player(&self) -> bool {
            true
        }
        fn is_server_player(&self) -> bool {
            true
        }
        fn level_is_client(
            &mut self,
            _stack: &mut FlipStack,
            _level: (),
        ) -> Result<bool, Infallible> {
            Ok(false)
        }
        fn award_item_used(&mut self, _stack: &mut FlipStack) -> Result<(), Infallible> {
            self.awards += 1;
            Ok(())
        }
        fn entity_level_is_server(
            &mut self,
            _stack: &mut FlipStack,
        ) -> Result<bool, Infallible> {
            Ok(true)
        }
    }

    #[test]
    fn generic_corrupt_or_flipping_max_never_repairs() {
        // Damageable generic storage with a non-positive max:
        // the dispatch guard itself (not `DurabilityStack`'s
        // gate) fails closed after the award.
        for max_damage in [0, -336] {
            let mut world = FlipWorld::default();
            let mut stack = FlipStack {
                damage: 0,
                count: 1,
                reads: std::cell::Cell::new(0),
                max_first: max_damage,
                max_rest: max_damage,
                damageable_first: true,
            };
            hurt(&mut stack, &mut world, (), 10.5, SHIELD).unwrap();
            assert_eq!(world.awards, 1, "max {max_damage}");
            assert_eq!(stack.damage, 0, "max {max_damage}");
            assert!(world.changed.is_empty(), "max {max_damage}");
        }
        // Max flips negative on a second read: guard and cap
        // share the one read, so wear is the capped 11, never
        // `min(11, -336)` applied as a repair.
        let mut world = FlipWorld::default();
        let mut stack = FlipStack {
            damage: 0,
            count: 1,
            reads: std::cell::Cell::new(0),
            max_first: 336,
            max_rest: -336,
            damageable_first: true,
        };
        hurt(&mut stack, &mut world, (), 10.5, SHIELD).unwrap();
        assert_eq!(world.awards, 1);
        assert_eq!(stack.damage, 11);
        assert_eq!(world.changed, vec![11]);
        // Undamageable before the max read (where the old
        // dispatch read it), damageable by `hurt_and_break`'s
        // later read: the wear handed over is still
        // capped at full durability, never the raw saturated
        // `i32::MAX` the old undamageable branch passed through.
        let mut world = FlipWorld::default();
        let mut stack = FlipStack {
            damage: 0,
            count: 1,
            reads: std::cell::Cell::new(0),
            max_first: 336,
            max_rest: 336,
            damageable_first: false,
        };
        hurt(&mut stack, &mut world, (), f32::MAX, SHIELD).unwrap();
        assert_eq!(world.awards, 1);
        assert_eq!(stack.damage, 336);
        assert_eq!(world.changed, vec![336]);
        // Same flip with a non-positive max at the dispatch
        // read: fails closed after the award instead of handing
        // `hurt_and_break` a wear amount against a max that only
        // turns positive on a later read.
        let mut world = FlipWorld::default();
        let mut stack = FlipStack {
            damage: 0,
            count: 1,
            reads: std::cell::Cell::new(0),
            max_first: 0,
            max_rest: 336,
            damageable_first: false,
        };
        hurt(&mut stack, &mut world, (), 10.5, SHIELD).unwrap();
        assert_eq!(world.awards, 1);
        assert_eq!(stack.damage, 0);
        assert!(world.changed.is_empty());
    }

    #[test]
    fn generic_corrupt_current_wear_fails_closed_after_award() {
        // Current wear outside `0..=max_damage` from generic
        // storage: a negative wear used to be floored inside
        // `hurt_and_break` to a pristine `changed(0)` repair
        // notification, and a wear past the max handed the
        // adapter an absolute changed value past the cap's
        // bound (up to `i32::MAX`). Both now fail closed after
        // the award, damageable-at-read or flipping alike.
        for (damage, damageable_first) in
            [(-100, true), (-1, false), (337, true), (i32::MAX, false)]
        {
            let mut world = FlipWorld::default();
            let mut stack = FlipStack {
                damage,
                count: 1,
                reads: std::cell::Cell::new(0),
                max_first: 336,
                max_rest: 336,
                damageable_first,
            };
            hurt(&mut stack, &mut world, (), 10.5, SHIELD).unwrap();
            assert_eq!(world.awards, 1, "damage {damage}");
            assert_eq!(stack.damage, damage, "damage {damage}");
            assert!(world.changed.is_empty(), "damage {damage}");
        }
        // Boundary not weakened: wear exactly at the max is in
        // range and still breaks on this hit.
        let mut world = World::bedrock_server_player();
        let mut stack = shield(336, 336);
        hurt(&mut stack, &mut world, (), 3.0, SHIELD).unwrap();
        assert_eq!(world.awards, 1);
        assert_eq!(world.changed, vec![340]);
        assert_eq!(world.broken, 1);
        assert_eq!(stack.count(), 0);
        assert_eq!(world.events, vec!["award", "changed", "broken"]);
    }

    #[test]
    fn enchantment_result_and_changed_value_stay_within_the_cap() {
        // The pipeline is only asked to reduce the capped wear
        // (11 for a 10.5 block): a result past it used to defeat
        // the cap (`changed(i32::MAX)`), and a negative result
        // was applied as a repair to pristine. Both clamp to
        // `0..=wear`; an in-range reduction is untouched.
        for (result, damage, changed) in [
            (i32::MAX, 111, vec![111]),
            (-100, 100, Vec::new()),
            (5, 105, vec![105]),
            (0, 100, Vec::new()),
        ] {
            let mut world = FlipWorld {
                enchant_result: Some(result),
                ..FlipWorld::default()
            };
            let mut stack = FlipStack {
                damage: 100,
                count: 1,
                reads: std::cell::Cell::new(0),
                max_first: 336,
                max_rest: 336,
                damageable_first: true,
            };
            hurt(&mut stack, &mut world, (), 10.5, SHIELD).unwrap();
            assert_eq!(world.awards, 1, "result {result}");
            assert_eq!(stack.damage, damage, "result {result}");
            assert_eq!(world.changed, changed, "result {result}");
        }
        // Wear flipping after the guard read (here mutated by
        // the enchantment callback): the absolute changed value
        // handed to the adapter stays within
        // `current..=current + wear` instead of a pristine
        // repair or a past-the-bound `i32::MAX`, and the
        // flipped past-max report does not fire the adapter's
        // break-and-purge: 100 + 11 never reaches the 336 max.
        // The suppressed break also undoes `hurt_and_break`'s
        // pre-callback shrink and restores the projection wear
        // to 100 + 11, instead of leaving the projection
        // consumed at count 0 with the flipped `i32::MAX` wear
        // while the real stack survives.
        for (mutated, changed, final_damage) in [(-1000, 100, 0), (i32::MAX, 111, 111)] {
            let mut world = FlipWorld {
                enchant_mutates_damage: Some(mutated),
                ..FlipWorld::default()
            };
            let mut stack = FlipStack {
                damage: 100,
                count: 1,
                reads: std::cell::Cell::new(0),
                max_first: 336,
                max_rest: 336,
                damageable_first: true,
            };
            hurt(&mut stack, &mut world, (), 10.5, SHIELD).unwrap();
            assert_eq!(world.awards, 1, "mutated {mutated}");
            assert_eq!(world.changed, vec![changed], "mutated {mutated}");
            assert_eq!(world.broken, 0, "mutated {mutated}");
            assert_eq!(stack.count, 1, "mutated {mutated}");
            assert_eq!(stack.damage, final_damage, "mutated {mutated}");
        }
        // Boundary not weakened: bounded wear genuinely
        // reaching the max (330 + 11 >= 336) still forwards
        // the break callback exactly once.
        let mut world = FlipWorld::default();
        let mut stack = FlipStack {
            damage: 330,
            count: 1,
            reads: std::cell::Cell::new(0),
            max_first: 336,
            max_rest: 336,
            damageable_first: true,
        };
        hurt(&mut stack, &mut world, (), 10.5, SHIELD).unwrap();
        assert_eq!(world.changed, vec![341]);
        assert_eq!(world.broken, 1);
        assert_eq!(stack.count, 0);
    }
}
