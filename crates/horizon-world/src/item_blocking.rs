//! Living item-blocking dispatch around direction and component reductions.
//!
//! The trait and `apply` below are the Horizon copy: damage gate,
//! blocking item, component, bypass, piercing-arrow, blocking
//! angle, reduction resolve, hurt the blocking item, then the
//! living attacker's `blockUsingItem` callback, in that order.
//! They are crate-internal: no production caller implements the
//! trait or calls `apply` directly (grep of the live tree shows
//! the sole production surface is [`BedrockShieldBlock`], built
//! by `player.rs` `shield_block_dispatch` for
//! `apply_shield_block` / `shield_blocks_attack` and by
//! `entities.rs` `shield_blocks_bite` for the ravager
//! shield-stun verdict), so they are
//! `pub(crate)`, not a public API. [`BedrockShieldBlock`] is the
//! Bedrock harmonization layer that feeds the live server shield
//! path into that dispatch.
use crate::blocking_rules::{BlockingRules, TypeMatchWorld};
use crate::view_direction;
use horizon_core::geometry::Vec3;
pub(crate) trait ItemBlockingWorld {
    type Error;
    type Item: Copy;
    type Component: Copy;
    type Entity: Copy;
    type Level: Copy;
    type Hand: Copy;
    fn blocking_item(&mut self) -> Result<Option<Self::Item>, Self::Error>;
    fn component(&mut self, item: Self::Item) -> Option<Self::Component>;
    fn bypasses_component(&mut self, component: Self::Component) -> Result<bool, Self::Error>;
    fn direct_entity(&mut self) -> Result<Option<Self::Entity>, Self::Error>;
    fn is_arrow(&self, entity: Self::Entity) -> bool;
    fn pierce_level(&mut self, arrow: Self::Entity) -> Result<i8, Self::Error>;
    fn source_position(&mut self) -> Result<Option<Vec3>, Self::Error>;
    fn head_yaw(&mut self) -> Result<f32, Self::Error>;
    fn position(&mut self) -> Result<Vec3, Self::Error>;
    fn resolve(
        &mut self,
        component: Self::Component,
        damage: f32,
        angle: f64,
    ) -> Result<f32, Self::Error>;
    fn level(&mut self) -> Result<Self::Level, Self::Error>;
    fn used_hand(&mut self) -> Result<Self::Hand, Self::Error>;
    fn hurt_blocking_item(
        &mut self,
        component: Self::Component,
        level: Self::Level,
        item: Self::Item,
        hand: Self::Hand,
        blocked: f32,
    ) -> Result<(), Self::Error>;
    fn source_is_projectile(&mut self) -> Result<bool, Self::Error>;
    fn is_living(&self, entity: Self::Entity) -> bool;
    /// Uses the original server-level argument, not the later virtual level.
    fn block_using_item(
        &mut self,
        attacker: Self::Entity,
        damage: f32,
        fully_blocked: bool,
    ) -> Result<(), Self::Error>;
}
pub(crate) fn apply<W: ItemBlockingWorld>(world: &mut W, damage: f32) -> Result<f32, W::Error> {
    if !damage.is_finite() || damage <= 0.0 {
        return Ok(0.0);
    }
    let Some(item) = world.blocking_item()? else {
        return Ok(0.0);
    };
    let Some(component) = world.component(item) else {
        return Ok(0.0);
    };
    if world.bypasses_component(component)? {
        return Ok(0.0);
    }
    if let Some(entity) = world.direct_entity()?
        && world.is_arrow(entity)
        && world.pierce_level(entity)? > 0
    {
        return Ok(0.0);
    }
    let angle = if let Some(source) = world.source_position()? {
        let yaw = world.head_yaw()?;
        let position = world.position()?;
        view_direction::blocking_angle(source, position, yaw)
    } else {
        view_direction::BLOCKING_FALLBACK_ANGLE
    };
    // A resolve verdict outside `[0, damage]` (NaN from corrupt
    // component data, a negative, or an over-block) must not
    // reach the hurt callback or the return value as-is: hurt
    // would read it as repair/NaN wear and the caller as more
    // blocked than the hit carried. `BlockingRules::resolve`
    // already clamps; this keeps the dispatch honest for any
    // component arithmetic behind the trait. Only NaN fails
    // closed to zero: an over-block that overflowed to `+inf`
    // is still an over-block and clamps to the hit like a
    // finite one, instead of collapsing to blocking nothing.
    let blocked = match world.resolve(component, damage, angle)? {
        blocked if blocked.is_nan() => 0.0,
        blocked => blocked.clamp(0.0, damage),
    };
    let level = world.level()?;
    let hand = world.used_hand()?;
    world.hurt_blocking_item(component, level, item, hand, blocked)?;
    if blocked > 0.0
        && !world.source_is_projectile()?
        && let Some(entity) = world.direct_entity()?
        && world.is_living(entity)
    {
        world.block_using_item(entity, damage, blocked >= damage)?;
    }
    Ok(blocked)
}

/// Bedrock shield adapter for the Horizon dispatch above.
///
/// Bedrock 1.21.50 has exactly one blocking item (the shield) and
/// one `blocks_attacks` preset, whose reductions carry no damage
/// type set, so the component is `()` and type matching is
/// vacuously true. The caller owns the Bedrock-only gates that
/// Horizon reads off the living entity (raise delay, axe-disable
/// cooldown, shield still in the recorded hand) and passes the
/// already-resolved item slot as `item`; `bypass` is the
/// damage-type bypass verdict (`bypasses_component`), and
/// `piercing_arrow` is a piercing projectile, which Bedrock
/// resolves before the angle exactly as Horizon does.
///
/// Harmonization differences from the Java dispatch, all
/// preserving the live Bedrock behaviour this replaces:
/// - an unknown source position counts as frontal (an explosion
///   centre the caller did not pass), where Horizon falls back to
///   a PI angle and blocks nothing; a source coincident with the
///   blocker horizontally is frontal too, not side-on;
/// - corrupt inputs fail closed: non-finite or non-positive
///   damage, head yaw, position, or source position block
///   nothing and hurt nothing, where the raw Horizon arithmetic
///   would propagate NaN into the blocked amount;
/// - finite extremes keep their direction: the source is fed to
///   the dispatch as its halved horizontal delta from the origin
///   (the angle kernel divides by the largest component) and the
///   head yaw is wrapped into one turn, so huge coordinates
///   cannot overflow the subtraction/normalize into a NaN angle,
///   a source a few microns behind cannot underflow `normalize`
///   into a side-on angle, and a huge finite yaw cannot overflow
///   the trig table index.
///
/// `hurt` enacts `hurtBlockingItem` for the blocked amount (the
/// live caller routes it to the shield's durability), and
/// `block_using` enacts the living attacker's `blockUsingItem`
/// with the incoming damage and whether it was fully blocked.
pub struct BedrockShieldBlock<I, H, B> {
    pub item: Option<I>,
    pub rules: BlockingRules<()>,
    pub bypass: bool,
    pub piercing_arrow: bool,
    pub direct_attacker: bool,
    pub source: Option<Vec3>,
    pub head_yaw: f32,
    pub position: Vec3,
    pub projectile: bool,
    pub living_attacker: bool,
    pub hurt: H,
    pub block_using: B,
}

struct NoTypeSet;

impl TypeMatchWorld for NoTypeSet {
    type Error = std::convert::Infallible;
    type Set = ();
    fn source_in_set(&mut self, _set: ()) -> Result<bool, Self::Error> {
        Ok(true)
    }
}

impl<I, H, B> BedrockShieldBlock<I, H, B>
where
    I: Copy,
    H: FnMut(I, f32),
    B: FnMut(f32, bool),
{
    /// Run the Horizon dispatch for one incoming hit; returns the
    /// blocked amount (`0.0` when nothing blocks).
    pub fn apply(&mut self, damage: f32) -> f32 {
        let finite = |v: Vec3| v.x.is_finite() && v.y.is_finite() && v.z.is_finite();
        if !damage.is_finite()
            || damage <= 0.0
            || !self.head_yaw.is_finite()
            || !finite(self.position)
            || self.source.is_some_and(|source| !finite(source))
        {
            return 0.0;
        }
        apply(self, damage).unwrap_or(0.0)
    }
}

impl<I, H, B> ItemBlockingWorld for BedrockShieldBlock<I, H, B>
where
    I: Copy,
    H: FnMut(I, f32),
    B: FnMut(f32, bool),
{
    type Error = std::convert::Infallible;
    type Item = I;
    type Component = ();
    type Entity = ();
    type Level = ();
    type Hand = ();

    fn blocking_item(&mut self) -> Result<Option<I>, Self::Error> {
        Ok(self.item)
    }
    fn component(&mut self, _item: I) -> Option<()> {
        Some(())
    }
    fn bypasses_component(&mut self, _component: ()) -> Result<bool, Self::Error> {
        Ok(self.bypass)
    }
    fn direct_entity(&mut self) -> Result<Option<()>, Self::Error> {
        // A piercing arrow is a direct entity even when the
        // caller has no attacker position for it: gating the
        // pierce check on `direct_attacker` alone let a piercing
        // projectile with an unknown source fall through to the
        // frontal unknown-source angle and block in full.
        Ok((self.direct_attacker || self.piercing_arrow).then_some(()))
    }
    fn is_arrow(&self, _entity: ()) -> bool {
        self.piercing_arrow
    }
    fn pierce_level(&mut self, _arrow: ()) -> Result<i8, Self::Error> {
        Ok(i8::from(self.piercing_arrow))
    }
    fn source_position(&mut self) -> Result<Option<Vec3>, Self::Error> {
        // Unknown or horizontally coincident source: frontal, per
        // the harmonization note on the struct. A known source is
        // returned as its halved horizontal delta from the origin
        // (`position` below is the origin), which is all the
        // dispatch's blocking angle reads: halving before the
        // subtraction keeps finite extremes from overflowing to
        // infinity, and the angle kernel's own largest-component
        // scaling keeps both huge and micron-scale deltas inside
        // `normalize`'s working range instead of collapsing to a
        // NaN or side-on angle. Pre-dividing by that component
        // here too was a second, redundant normalization (two
        // f64 divisions on every known-source hit): the kernel
        // halves and rescales whatever it is fed, and scaling
        // numerator and denominator by a power of two leaves the
        // quotient bit-identical, so the angle is unchanged. The
        // coincident threshold is unchanged (1e-6 blocks, halved
        // with the delta).
        // The frontal vector is only for an unknown or
        // coincident source: computing it unconditionally
        // wasted `view_vector`'s four trig-table lookups on
        // every known-source hit (the common path), where the
        // scaled delta below is returned instead.
        let frontal = || {
            view_direction::view_vector(0.0, view_direction::bedrock_yaw(self.head_yaw))
        };
        let Some(source) = self.source else {
            return Ok(Some(frontal()));
        };
        let dx = source.x * 0.5 - self.position.x * 0.5;
        let dz = source.z * 0.5 - self.position.z * 0.5;
        // `hypot` is a libm call, yet it only decides the
        // coincident threshold here: when either component
        // already exceeds it, the hypotenuse (never smaller
        // than a component) exceeds it too, so the common
        // known-source path skips the call. Both components
        // within the threshold still take the exact `hypot`
        // verdict, so the diagonal boundary is unchanged.
        if dx.abs() <= 5e-7 && dz.abs() <= 5e-7 && dx.hypot(dz) <= 5e-7 {
            return Ok(Some(frontal()));
        }
        Ok(Some(Vec3::new(dx, 0.0, dz)))
    }
    fn head_yaw(&mut self) -> Result<f32, Self::Error> {
        Ok(view_direction::bedrock_yaw(self.head_yaw))
    }
    fn position(&mut self) -> Result<Vec3, Self::Error> {
        // Origin: `source_position` already returns the delta
        // from the blocker's real position (see above).
        Ok(Vec3::ZERO)
    }
    fn resolve(
        &mut self,
        _component: (),
        damage: f32,
        angle: f64,
    ) -> Result<f32, Self::Error> {
        self.rules.resolve(&mut NoTypeSet, damage, angle)
    }
    fn level(&mut self) -> Result<(), Self::Error> {
        Ok(())
    }
    fn used_hand(&mut self) -> Result<(), Self::Error> {
        Ok(())
    }
    fn hurt_blocking_item(
        &mut self,
        _component: (),
        _level: (),
        item: I,
        _hand: (),
        blocked: f32,
    ) -> Result<(), Self::Error> {
        (self.hurt)(item, blocked);
        Ok(())
    }
    fn source_is_projectile(&mut self) -> Result<bool, Self::Error> {
        // `piercing_arrow` already says the source is a
        // projectile; do not let a caller that set only that
        // flag also trigger the living-attacker callback.
        Ok(self.projectile || self.piercing_arrow)
    }
    fn is_living(&self, _entity: ()) -> bool {
        self.living_attacker
    }
    fn block_using_item(
        &mut self,
        _attacker: (),
        damage: f32,
        fully_blocked: bool,
    ) -> Result<(), Self::Error> {
        (self.block_using)(damage, fully_blocked);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::blocking_rules::{DamageReduction, ItemDamageFunction};
    use std::cell::RefCell;
    use std::rc::Rc;

    type Log = Rc<RefCell<Vec<String>>>;

    fn shield_rules() -> BlockingRules<()> {
        BlockingRules {
            delay_seconds: 0.25,
            disable_scale: 1.0,
            reductions: vec![DamageReduction {
                horizontal_angle: 90.0,
                types: None,
                base: 0.0,
                factor: 1.0,
            }],
            item_damage: ItemDamageFunction {
                threshold: 3.0,
                base: 1.0,
                factor: 1.0,
            },
        }
    }

    fn block(
        source: Option<Vec3>,
        log: &Log,
    ) -> BedrockShieldBlock<&'static str, impl FnMut(&'static str, f32), impl FnMut(f32, bool)>
    {
        let hurt_log = Rc::clone(log);
        let using_log = Rc::clone(log);
        BedrockShieldBlock {
            item: Some("offhand"),
            rules: shield_rules(),
            bypass: false,
            piercing_arrow: false,
            direct_attacker: source.is_some(),
            source,
            head_yaw: 0.0, // facing +Z
            position: Vec3::new(0.5, 64.0, 0.5),
            projectile: false,
            living_attacker: source.is_some(),
            hurt: move |item, blocked| {
                hurt_log.borrow_mut().push(format!("hurt {item} {blocked}"));
            },
            block_using: move |damage, fully| {
                using_log
                    .borrow_mut()
                    .push(format!("using {damage} {fully}"));
            },
        }
    }

    #[test]
    fn frontal_hit_blocks_hurts_and_notifies_attacker() {
        let log: Log = Rc::default();
        let mut world = block(Some(Vec3::new(0.5, 64.0, 2.5)), &log);
        assert_eq!(world.apply(10.0), 10.0);
        assert_eq!(
            log.borrow().as_slice(),
            ["hurt offhand 10", "using 10 true"]
        );
    }

    #[test]
    fn behind_and_side_on_follow_the_ninety_degree_arc() {
        let log: Log = Rc::default();
        let mut behind = block(Some(Vec3::new(0.5, 64.0, -2.5)), &log);
        assert_eq!(behind.apply(10.0), 0.0);
        // Horizon still hurts the blocking item with the resolved
        // (zero) amount; the attacker callback does not fire.
        assert_eq!(log.borrow().as_slice(), ["hurt offhand 0"]);

        let log: Log = Rc::default();
        let mut side = block(Some(Vec3::new(2.5, 64.0, 0.5)), &log);
        assert_eq!(side.apply(10.0), 10.0, "exactly side-on blocks");
    }

    #[test]
    fn unknown_or_coincident_source_counts_frontal() {
        for source in [None, Some(Vec3::new(0.5, 64.0, 0.5))] {
            let log: Log = Rc::default();
            let mut world = block(source, &log);
            assert_eq!(world.apply(10.0), 10.0, "source {source:?}");
        }
    }

    #[test]
    fn coincident_threshold_boundary_is_frontal_and_beyond_is_directional() {
        // Pins both sides of the lazy frontal branch: at
        // exactly the 1e-6 coincident threshold a source
        // behind still counts frontal, while just past it the
        // known-source delta decides and blocks nothing.
        let log: Log = Rc::default();
        let mut world = block(Some(Vec3::new(0.0, 64.0, -1e-6)), &log);
        world.position = Vec3::new(0.0, 64.0, 0.0);
        assert_eq!(world.apply(10.0), 10.0);
        world.source = Some(Vec3::new(0.0, 64.0, -1.1e-6));
        assert_eq!(world.apply(10.0), 0.0);
    }

    #[test]
    fn coincident_diagonal_uses_hypotenuse_not_component_max() {
        // The coincident fast path skips `hypot` only when a
        // component alone exceeds the threshold; a diagonal
        // source whose components each fit but whose
        // hypotenuse does not must stay directional (here
        // behind-diagonal, so it blocks nothing), while a
        // diagonal inside the hypotenuse threshold still
        // counts frontal despite pointing behind.
        let log: Log = Rc::default();
        let mut world = block(Some(Vec3::new(-8e-7, 64.0, -8e-7)), &log);
        world.position = Vec3::new(0.0, 64.0, 0.0);
        assert_eq!(world.apply(10.0), 0.0);
        world.source = Some(Vec3::new(-6e-7, 64.0, -6e-7));
        assert_eq!(world.apply(10.0), 10.0);
    }

    #[test]
    fn known_source_direction_is_scale_invariant() {
        // Regression pin for dropping the adapter's redundant
        // largest-component pre-division (the angle kernel
        // rescales the halved delta itself): the same diagonal
        // direction must give the same verdict from microns to
        // near f64::MAX, ratio intact, not just axis-aligned.
        let log: Log = Rc::default();
        let mut world = block(Some(Vec3::new(1.0, 64.0, 1.0)), &log);
        world.position = Vec3::new(0.0, 64.0, 0.0);
        for m in [2e-6, 1e-3, 1.0, 1e6, 1e150, 1e308] {
            world.source = Some(Vec3::new(m, 64.0, m));
            assert_eq!(world.apply(10.0), 10.0, "front-diagonal m={m:e}");
            world.source = Some(Vec3::new(-m, 64.0, -m));
            assert_eq!(world.apply(10.0), 0.0, "behind-diagonal m={m:e}");
            // 3:4 ratio kept finite at m = 1e308 (3.0 * m
            // would overflow to a non-finite source).
            world.source = Some(Vec3::new(0.75 * m, 64.0, -m));
            assert_eq!(world.apply(10.0), 0.0, "behind-side 3-4-5 m={m:e}");
        }
    }

    #[test]
    fn bypass_piercing_and_no_item_never_hurt_the_shield() {
        let log: Log = Rc::default();
        let mut bypassed = block(Some(Vec3::new(0.5, 64.0, 2.5)), &log);
        bypassed.bypass = true;
        assert_eq!(bypassed.apply(10.0), 0.0);

        let mut piercing = block(Some(Vec3::new(0.5, 64.0, 2.5)), &log);
        piercing.piercing_arrow = true;
        piercing.projectile = true;
        assert_eq!(piercing.apply(10.0), 0.0);

        let mut empty = block(Some(Vec3::new(0.5, 64.0, 2.5)), &log);
        empty.item = None;
        assert_eq!(empty.apply(10.0), 0.0);

        assert!(log.borrow().is_empty());
    }

    #[test]
    fn projectile_block_skips_the_attacker_callback() {
        let log: Log = Rc::default();
        let mut world = block(Some(Vec3::new(0.5, 64.0, 2.5)), &log);
        world.projectile = true;
        assert_eq!(world.apply(10.0), 10.0);
        assert_eq!(log.borrow().as_slice(), ["hurt offhand 10"]);
    }

    #[test]
    fn finite_extremes_keep_their_direction() {
        // A source a few microns behind is behind, not the
        // side-on angle `normalize`'s zero-length cutoff used
        // to produce for deltas under ~1e-5.
        let log: Log = Rc::default();
        let mut tiny_behind = block(Some(Vec3::new(0.5, 64.0, 0.5 - 5e-6)), &log);
        assert_eq!(tiny_behind.apply(10.0), 0.0);

        // Finite coordinates near f64::MAX: the raw subtraction
        // overflowed to infinity and the angle went NaN (block
        // nothing even head-on); the scaled delta keeps facing.
        let log: Log = Rc::default();
        let mut huge_frontal = block(Some(Vec3::new(0.0, 64.0, 1.7e308)), &log);
        huge_frontal.position = Vec3::new(0.0, 64.0, -1.7e308);
        assert_eq!(huge_frontal.apply(10.0), 10.0);
        let mut huge_behind = block(Some(Vec3::new(1e308, 64.0, -1e308)), &log);
        huge_behind.position = Vec3::new(1e308, 64.0, 1e308);
        assert_eq!(huge_behind.apply(10.0), 0.0);

        // Whole turns of yaw wrap to the same facing instead of
        // overflowing the trig table.
        let log: Log = Rc::default();
        let mut spun = block(Some(Vec3::new(0.5, 64.0, 2.5)), &log);
        spun.head_yaw = 720.0;
        assert_eq!(spun.apply(10.0), 10.0);
        spun.head_yaw = -360.0;
        spun.source = Some(Vec3::new(0.5, 64.0, -2.5));
        assert_eq!(spun.apply(10.0), 0.0);
        // Yaw wrap is owned by `view_direction::bedrock_yaw`
        // (the same owner the duplicate angle path reads), not
        // a local copy: 36090 wraps to 90, facing -X, so a
        // source on -X is frontal and one on +X is behind.
        spun.head_yaw = 36090.0;
        spun.source = Some(Vec3::new(-1.5, 64.0, 0.5));
        assert_eq!(spun.apply(10.0), 10.0);
        spun.source = Some(Vec3::new(2.5, 64.0, 0.5));
        assert_eq!(spun.apply(10.0), 0.0);
    }

    #[test]
    fn piercing_arrow_with_unknown_source_blocks_nothing() {
        // Regression: the pierce gate keyed on `direct_attacker`,
        // so a piercing projectile whose source position the
        // caller did not pass counted as the frontal
        // unknown-source case and blocked (and wore) in full.
        let log: Log = Rc::default();
        let mut world = block(None, &log);
        world.piercing_arrow = true;
        world.living_attacker = true;
        assert_eq!(world.apply(10.0), 0.0);
        assert!(log.borrow().is_empty());
    }

    #[test]
    fn partial_reduction_hurts_and_reports_not_fully_blocked() {
        let log: Log = Rc::default();
        let mut world = block(Some(Vec3::new(0.5, 64.0, 2.5)), &log);
        world.rules.reductions[0].base = 1.0;
        world.rules.reductions[0].factor = 0.5;
        assert_eq!(world.apply(10.0), 6.0);
        assert_eq!(
            log.borrow().as_slice(),
            ["hurt offhand 6", "using 10 false"]
        );
        // An over-blocking reduction clamps to the hit, never
        // past it, in both the return and the hurt amount.
        world.rules.reductions[0].base = 100.0;
        assert_eq!(world.apply(10.0), 10.0);
        assert_eq!(log.borrow().last().map(String::as_str), Some("using 10 true"));
    }

    #[test]
    fn negative_in_range_yaw_keeps_its_facing() {
        // Yaw -90 faces +X (the stored-yaw convention the
        // duplicate `bedrock_blocking_angle_degrees` path reads
        // bit-exact); a source on +X is frontal, on -X behind.
        let log: Log = Rc::default();
        let mut world = block(Some(Vec3::new(2.5, 64.0, 0.5)), &log);
        world.head_yaw = -90.0;
        assert_eq!(world.apply(10.0), 10.0);
        world.source = Some(Vec3::new(-1.5, 64.0, 0.5));
        assert_eq!(world.apply(10.0), 0.0);
    }

    #[test]
    fn non_living_or_absent_attacker_skips_callback_but_still_hurts() {
        // Horizon gates `blockUsingItem` on a living direct
        // attacker; the hurt callback runs regardless once the
        // dispatch reaches resolve.
        for (direct, living) in [(true, false), (false, true)] {
            let log: Log = Rc::default();
            let mut world = block(Some(Vec3::new(0.5, 64.0, 2.5)), &log);
            world.direct_attacker = direct;
            world.living_attacker = living;
            assert_eq!(world.apply(10.0), 10.0);
            assert_eq!(log.borrow().as_slice(), ["hurt offhand 10"]);
        }
    }

    #[test]
    fn corrupt_inputs_fail_closed() {
        let log: Log = Rc::default();
        let mut world = block(Some(Vec3::new(0.5, 64.0, 2.5)), &log);
        assert_eq!(world.apply(f32::NAN), 0.0);
        assert_eq!(world.apply(f32::INFINITY), 0.0);
        assert_eq!(world.apply(-1.0), 0.0);
        world.head_yaw = f32::NAN;
        assert_eq!(world.apply(10.0), 0.0);
        world.head_yaw = 0.0;
        world.source = Some(Vec3::new(f64::INFINITY, 64.0, 2.5));
        assert_eq!(world.apply(10.0), 0.0);
        assert!(log.borrow().is_empty());
    }

    /// Minimal dispatch world whose resolve verdict is set
    /// directly, to pin how `apply` sanitizes verdicts the
    /// Bedrock adapter's own `BlockingRules::resolve` clamp
    /// would never emit.
    struct ResolveWorld {
        resolved: f32,
        hurt: Option<f32>,
        using: Option<(f32, bool)>,
    }

    impl ItemBlockingWorld for ResolveWorld {
        type Error = std::convert::Infallible;
        type Item = ();
        type Component = ();
        type Entity = ();
        type Level = ();
        type Hand = ();

        fn blocking_item(&mut self) -> Result<Option<()>, Self::Error> {
            Ok(Some(()))
        }
        fn component(&mut self, _item: ()) -> Option<()> {
            Some(())
        }
        fn bypasses_component(&mut self, _component: ()) -> Result<bool, Self::Error> {
            Ok(false)
        }
        fn direct_entity(&mut self) -> Result<Option<()>, Self::Error> {
            Ok(Some(()))
        }
        fn is_arrow(&self, _entity: ()) -> bool {
            false
        }
        fn pierce_level(&mut self, _arrow: ()) -> Result<i8, Self::Error> {
            Ok(0)
        }
        fn source_position(&mut self) -> Result<Option<Vec3>, Self::Error> {
            Ok(Some(Vec3::new(0.0, 0.0, 1.0)))
        }
        fn head_yaw(&mut self) -> Result<f32, Self::Error> {
            Ok(0.0)
        }
        fn position(&mut self) -> Result<Vec3, Self::Error> {
            Ok(Vec3::ZERO)
        }
        fn resolve(
            &mut self,
            _component: (),
            _damage: f32,
            _angle: f64,
        ) -> Result<f32, Self::Error> {
            Ok(self.resolved)
        }
        fn level(&mut self) -> Result<(), Self::Error> {
            Ok(())
        }
        fn used_hand(&mut self) -> Result<(), Self::Error> {
            Ok(())
        }
        fn hurt_blocking_item(
            &mut self,
            _component: (),
            _level: (),
            _item: (),
            _hand: (),
            blocked: f32,
        ) -> Result<(), Self::Error> {
            self.hurt = Some(blocked);
            Ok(())
        }
        fn source_is_projectile(&mut self) -> Result<bool, Self::Error> {
            Ok(false)
        }
        fn is_living(&self, _entity: ()) -> bool {
            true
        }
        fn block_using_item(
            &mut self,
            _attacker: (),
            damage: f32,
            fully_blocked: bool,
        ) -> Result<(), Self::Error> {
            self.using = Some((damage, fully_blocked));
            Ok(())
        }
    }

    #[test]
    fn infinite_over_block_clamps_to_the_hit_not_to_zero() {
        // Component arithmetic that overflows to +inf is the
        // limit of a finite over-block, which clamps to the
        // hit; it must not collapse to blocking nothing (and
        // hurting the shield for zero) while a merely large
        // finite verdict fully blocks. NaN and -inf stay
        // fail-closed at zero.
        for (resolved, want) in [
            (f32::INFINITY, 10.0),
            (f32::NEG_INFINITY, 0.0),
            (f32::NAN, 0.0),
        ] {
            let mut world = ResolveWorld {
                resolved,
                hurt: None,
                using: None,
            };
            assert_eq!(apply(&mut world, 10.0), Ok(want), "resolved {resolved}");
            assert_eq!(world.hurt, Some(want), "resolved {resolved}");
            assert_eq!(
                world.using,
                (want > 0.0).then_some((10.0, true)),
                "resolved {resolved}"
            );
        }
    }
}
