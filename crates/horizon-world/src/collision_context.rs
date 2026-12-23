//! Collision queries over a captured entity state. Entity lifecycle, mutable
//! inventory ownership and experimental minecart contexts are supplied separately
//! (no minecart caller exists yet). `position` mirrors vanilla's
//! `positionContext(y)`; carrying `descending`/entity kind on it
//! ([`CollisionContext::with_descending`]/[`CollisionContext::with_entity_kind`])
//! is a Bedrock-side extension vanilla's position context does not have, and
//! such a context still has no entity or held item — so the light-block rule
//! that reads `is_holding_item` cannot answer true on the live movement path
//! until a caller supplies a real player entity context.
use crate::{entity_obstruction::EntityIdentity, fluid::FluidState};
use horizon_core::{
    geometry::{Axis, VoxelShape},
    position::BlockPos,
};

/// A main-hand stack snapshot. Item names must be canonical registry identifiers.
#[derive(Clone, Copy, Debug)]
pub struct CollisionItem<'a> {
    pub item: &'a str,
    pub count: i32,
}
impl CollisionItem<'_> {
    pub const EMPTY: Self = Self {
        item: "minecraft:air",
        count: 0,
    };

    pub(crate) fn is_item(self, item: &str) -> bool {
        // ItemStack.typeHolder substitutes AIR for every empty stack, including
        // stacks whose stored item is non-air but whose count is nonpositive.
        let held = if self.count <= 0 {
            "minecraft:air"
        } else {
            self.item
        };
        held == item
    }
}

/// Classification supplied by the caller that owns the actual entity, never inferred
/// from its runtime ID. Living means a non-player living entity. None preserves
/// defaults for entity-less queries and callers which have not captured a class.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EntityContextKind {
    Item,
    Player,
    Living,
    Other,
    None,
}
impl EntityContextKind {
    pub(crate) fn index(self) -> Option<usize> {
        match self {
            Self::Item => Some(0),
            Self::Player => Some(1),
            Self::Living => Some(2),
            Self::Other => Some(3),
            Self::None => None,
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct CollisionEntity<'a> {
    pub identity: EntityIdentity,
    pub kind: EntityContextKind,
    /// Entity.getY(), not the minimum Y of its bounding box.
    pub y: f64,
    pub descending: bool,
    /// The captured main hand, when the caller read one: Some(EMPTY) for an
    /// empty-handed entity, None when no hand was captured. Living-ness is
    /// the entity class (`kind`), never the presence of a hand: Horizon's
    /// `getLivingEntity`/`canStandOnFluid` test `instanceof LivingEntity`,
    /// so a player whose hand was not captured is still living, and a
    /// nonliving entity carrying a stack snapshot is still not.
    pub main_hand: Option<CollisionItem<'a>>,
}

#[derive(Clone, Copy, Debug)]
pub struct CollisionContext<'a> {
    /// The entity/placement Y when `has_height` is set; meaningless
    /// (0.0) for an empty context, whose `is_above` defers to the
    /// caller's default. A plain `f64` plus the flag — which fits in
    /// the padding beside the other bools — instead of an
    /// `enum { Default, Bottom(f64) }` (16 bytes: tag plus payload)
    /// shrinks every context copy from 56 to 48 bytes on the hot
    /// movement/collision path. The flag, not a NaN/infinity sentinel
    /// in the height itself, carries the distinction, so a captured
    /// NaN or infinite Y keeps answering exactly as the enum did.
    height: f64,
    has_height: bool,
    descending: bool,
    placement: bool,
    always_fluid: bool,
    /// The captured main hand's effective item name, normalized once at
    /// construction: `None` when no hand was captured, otherwise the item
    /// name with Horizon's empty-stack substitution already applied (a
    /// nonpositive count reads as air, exactly as
    /// [`CollisionItem::is_item`] answers). The count itself is read
    /// nowhere else, so storing it would only widen every context copy
    /// and re-pay the `count <= 0` branch on each of the ~70
    /// `is_holding_item` calls a light-block query makes; the normalized
    /// name also keeps the context 8 bytes narrower than storing the
    /// whole stack would.
    held: Option<&'a str>,
    entity: Option<EntityIdentity>,
    living: bool,
    /// Precomputed `is_holding_item` gate: Horizon's
    /// `entity instanceof Player`, plus the uncaptured-class hand fallback
    /// (see `for_entity`). The light-block rule calls `is_holding_item`
    /// once per legacy item-name variant (~70 calls per query), so the
    /// kind/living re-derivation is paid once at construction instead of
    /// on every call. It fits in the existing padding. A position
    /// context's declared class never sets it — `with_entity_kind`
    /// relabels shapes only, it holds nothing.
    player: bool,
    kind: EntityContextKind,
    position_only: bool,
}
impl<'a> CollisionContext<'a> {
    pub const fn empty(always_fluid: bool) -> Self {
        Self {
            height: 0.0,
            has_height: false,
            descending: false,
            placement: false,
            always_fluid,
            held: None,
            entity: None,
            living: false,
            player: false,
            kind: EntityContextKind::None,
            position_only: false,
        }
    }

    pub const fn position(y: f64) -> Self {
        Self {
            height: y,
            has_height: true,
            position_only: true,
            ..Self::empty(false)
        }
    }

    /// The same context for an entity that is (or is not) sneaking. Only block
    /// shapes that read `isDescending` (scaffolding) see the difference. An
    /// entity-less empty context has no sneaking entity, so it is unchanged
    /// (Horizon's empty context always answers `isDescending == false`); a
    /// position context stands for an entity's feet and may carry it.
    /// Live caller: `src/player.rs` movement resolve.
    pub const fn with_descending(mut self, descending: bool) -> Self {
        if self.entity.is_some() || self.position_only {
            self.descending = descending;
        }
        self
    }

    /// The entity class a position context stands for, so declared context shapes for that class
    /// (`collision_context_shapes`, a mod's vanilla block shapes) apply. Nothing else changes: the
    /// context still has no entity for the rules that read one (powder snow, liquids).
    /// Live caller: `src/player.rs` movement resolve. Relabeling a
    /// real entity or empty context is refused: `kind` must stay consistent
    /// with the captured entity/`living` fact, never diverge from it.
    pub const fn with_entity_kind(mut self, kind: EntityContextKind) -> Self {
        if self.position_only {
            self.kind = kind;
        }
        self
    }

    /// Ordinary EntityCollisionContext. The native factory overload taking an
    /// explicit fluid flag also uses this path for experimental minecarts.
    pub fn for_entity(entity: CollisionEntity<'a>, always_fluid: bool) -> Self {
        Self {
            height: entity.y,
            has_height: true,
            descending: entity.descending,
            placement: false,
            always_fluid,
            // Normalize the empty-stack substitution once (see `held`):
            // ItemStack.typeHolder substitutes AIR for every empty stack,
            // including a stored non-air item with a nonpositive count.
            held: entity.main_hand.map(|hand| {
                if hand.count <= 0 {
                    "minecraft:air"
                } else {
                    hand.item
                }
            }),
            entity: Some(entity.identity),
            // Horizon: `entity instanceof LivingEntity`. The captured class
            // is the single owner of that fact; only an uncaptured class
            // (None) falls back to whether a hand was captured, preserving
            // callers that classify by hand alone.
            living: match entity.kind {
                EntityContextKind::Player | EntityContextKind::Living => true,
                EntityContextKind::Item | EntityContextKind::Other => false,
                EntityContextKind::None => entity.main_hand.is_some(),
            },
            // Same uncaptured-class fallback as `living`: a captured hand
            // with no class keeps Horizon's hand-based holding answer.
            player: match entity.kind {
                EntityContextKind::Player => true,
                EntityContextKind::None => entity.main_hand.is_some(),
                EntityContextKind::Item
                | EntityContextKind::Living
                | EntityContextKind::Other => false,
            },
            kind: entity.kind,
            position_only: false,
        }
    }

    /// `player`, when present, must describe a player (and thus a living entity).
    pub(crate) fn placement(player: Option<CollisionEntity<'a>>) -> Self {
        let y = player.map_or(-f64::MAX, |player| player.y);
        player
            .map_or_else(|| Self::empty(false), |player| Self::for_entity(player, false))
            .with_position(y)
    }

    /// Native `withPosition(y)` is an instance method: both
    /// `EmptyCollisionContext.withPosition(y)` and
    /// `EntityCollisionContext.withPosition(y)` build a placement context
    /// at height `y` carrying the original context's entity and its
    /// `alwaysCollideWithFluid` flag (only `placementContext(null)`, i.e.
    /// [`Self::placement`]`(None)`, stands at `-Double.MAX_VALUE`). The
    /// previous static form took only an entity snapshot, so it silently
    /// dropped that flag: `emptyWithFluidCollisions().withPosition(y)`
    /// and `of(entity, true).withPosition(y)` both answered
    /// `always_collide_with_fluid == false`, and a liquid shape query
    /// under such a context fell back to the empty shape instead of the
    /// full cube. A position context is an entity-less
    /// `EntityCollisionContext` underneath, so its Bedrock-side
    /// descending/entity-kind extensions do not survive into the
    /// placement context either.
    pub(crate) fn with_position(mut self, y: f64) -> Self {
        self.height = y;
        self.has_height = true;
        self.placement = true;
        if self.position_only {
            self.position_only = false;
            self.descending = false;
            self.kind = EntityContextKind::None;
        }
        self
    }

    // The plain getters and `is_above` are read cross-crate on the hot
    // movement/collision path; without `#[inline]` they cannot inline
    // across the crate boundary absent LTO.
    #[inline]
    pub fn entity_kind(&self) -> EntityContextKind {
        self.kind
    }

    #[inline]
    pub fn entity(&self) -> Option<EntityIdentity> {
        self.entity
    }
    #[inline]
    pub fn living_entity(&self) -> Option<EntityIdentity> {
        self.entity.filter(|_| self.living)
    }
    #[inline]
    pub fn is_descending(&self) -> bool {
        self.descending
    }
    #[inline]
    pub fn is_placement(&self) -> bool {
        self.placement
    }
    #[inline]
    pub fn always_collide_with_fluid(&self) -> bool {
        self.always_fluid
    }
    /// Read by the light-block rule in `block_collision`; crate-private
    /// because no caller outside this crate supplies a player context yet.
    #[inline]
    pub(crate) fn is_holding_item(&self, item: &str) -> bool {
        // Horizon EntityCollisionContext.isHoldingItem:
        // `entity instanceof Player player && player.getMainHandItem().is(item)`
        // — player-only (the light block's collision reads this), so a mob
        // or a nonliving entity holding the item, and every entity-less or
        // position context, answer false even for air. The player gate
        // (including the uncaptured-class hand fallback) is precomputed in
        // `player` at construction, and only `for_entity` ever sets it,
        // always alongside `entity: Some(..)`; `empty`/`position` and
        // every transition (`with_descending`, `with_entity_kind`,
        // `with_position`, `placement`) leave it false for entity-less
        // contexts. So `player` already implies an entity exists and
        // re-testing `entity.is_some()` would only re-pay a load and
        // branch on each of the ~70 calls a light-block query makes;
        // the invariant is pinned by the holding-gate test and checked
        // in debug builds. An uncaptured hand (`held == None`) still
        // answers false even for air.
        debug_assert!(!self.player || self.entity.is_some());
        self.player && self.held == Some(item)
    }

    #[inline]
    pub fn is_above(&self, shape: &VoxelShape, position: BlockPos, default: bool) -> bool {
        if !self.has_height {
            return default;
        }
        // Vanilla/Horizon subtract the double literal 1.0E-5.
        // Widening an f32 1.0e-5 instead subtracts
        // 9.999999747e-6, raising the threshold by ~2.5e-13 and
        // answering false for feet in that sliver above the
        // vanilla threshold (scaffolding/powder-snow/liquid
        // solidity flips there).
        self.height > (f64::from(position.y) + shape.max(Axis::Y) - 1.0e-5)
    }

    /// The living-entity callback receives the second fluid even when both fluid
    /// types belong to the same family. Preserve its side effects and failures.
    pub fn can_stand_on_fluid<E>(
        &self,
        first: FluidState,
        second: FluidState,
        mut entity_can_stand: impl FnMut(EntityIdentity, FluidState) -> Result<bool, E>,
    ) -> Result<bool, E> {
        // `living` is only set alongside a captured entity; if that
        // invariant is ever broken, answer false instead of panicking in
        // the liquid-collision production path.
        let Some(entity) = self.entity.filter(|_| self.living) else {
            return Ok(false);
        };
        // Horizon compares the exact fluid types (`getType() != getType()`),
        // not their family: flowing water above still water is a different
        // type, so it must not veto standing the way the identical type does.
        Ok(entity_can_stand(entity, second)? && first.kind() != second.kind())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_position_context_with_a_class_picks_its_shapes_and_keeps_no_entity() {
        let context = CollisionContext::position(64.0)
            .with_descending(true)
            .with_entity_kind(EntityContextKind::Player);
        assert_eq!(context.entity_kind(), EntityContextKind::Player);
        assert!(context.is_descending());
        assert!(context.entity().is_none());
        assert!(context.living_entity().is_none());
        assert_eq!(
            CollisionContext::position(64.0).entity_kind(),
            EntityContextKind::None
        );
    }

    fn player(y: f64, item: &'static str, count: i32) -> CollisionEntity<'static> {
        CollisionEntity {
            identity: EntityIdentity(7),
            kind: EntityContextKind::Player,
            y,
            descending: true,
            main_hand: Some(CollisionItem { item, count }),
        }
    }

    #[test]
    fn empty_and_position_contexts_carry_no_entity_or_held_item() {
        let empty = CollisionContext::empty(true);
        assert!(empty.always_collide_with_fluid());
        assert!(!empty.is_descending());
        assert!(!empty.is_placement());
        assert_eq!(empty.entity(), None);
        assert_eq!(empty.living_entity(), None);
        assert_eq!(empty.entity_kind(), EntityContextKind::None);
        // No captured height defers to the caller's default either way.
        let pos = BlockPos::new(0, 64, 0);
        assert!(empty.is_above(&VoxelShape::block(), pos, true));
        assert!(!empty.is_above(&VoxelShape::block(), pos, false));
        // A position context never reports a held item, not even air.
        let position = CollisionContext::position(65.0);
        assert!(!position.is_holding_item("minecraft:air"));
        assert!(!position.always_collide_with_fluid());
    }

    #[test]
    fn is_above_uses_the_shape_top_minus_the_vanilla_epsilon() {
        let pos = BlockPos::new(0, 64, 0);
        let block = VoxelShape::block();
        // Top is 65.0; the epsilon is vanilla's double literal 1.0E-5.
        let threshold = 65.0 - 1.0e-5;
        assert!(CollisionContext::position(65.0).is_above(&block, pos, false));
        assert!(!CollisionContext::position(threshold).is_above(&block, pos, true));
        assert!(CollisionContext::position(threshold + 1.0e-9).is_above(&block, pos, false));
        // Regression: feet between the vanilla threshold and the higher
        // f32-widened threshold (65.0 - 9.999999747e-6) are above; the
        // f32 epsilon answered false here.
        assert!(CollisionContext::position(65.0 - 9.99999987e-6).is_above(&block, pos, false));
        assert!(!CollisionContext::position(64.2).is_above(&block, pos, true));
        // The height is a plain f64 gated by `has_height`, not a NaN
        // sentinel: a captured NaN/infinite Y still compares as a
        // height (NaN and -inf are above nothing, +inf is above
        // everything) instead of falling back to the caller's default
        // the way an empty context does.
        assert!(!CollisionContext::position(f64::NAN).is_above(&block, pos, true));
        assert!(!CollisionContext::position(f64::NEG_INFINITY).is_above(&block, pos, true));
        assert!(CollisionContext::position(f64::INFINITY).is_above(&block, pos, false));
        assert!(CollisionContext::empty(false).is_above(&block, pos, true));
    }

    #[test]
    fn entity_context_reads_height_descending_kind_and_main_hand() {
        let context = CollisionContext::for_entity(player(65.0, "minecraft:light", 1), true);
        assert_eq!(context.entity(), Some(EntityIdentity(7)));
        assert_eq!(context.living_entity(), Some(EntityIdentity(7)));
        assert_eq!(context.entity_kind(), EntityContextKind::Player);
        assert!(context.is_descending());
        assert!(!context.is_placement());
        assert!(context.always_collide_with_fluid());
        assert!(context.is_holding_item("minecraft:light"));
        assert!(!context.is_holding_item("minecraft:air"));
        assert!(context.is_above(&VoxelShape::block(), BlockPos::new(0, 64, 0), false));
        // A nonpositive count is an empty stack: typeHolder substitutes air.
        let drained = CollisionContext::for_entity(player(65.0, "minecraft:light", 0), false);
        assert!(!drained.is_holding_item("minecraft:light"));
        assert!(drained.is_holding_item("minecraft:air"));
        // The class owns living-ness, not the hand: a nonliving entity is
        // not living and holds nothing for isHoldingItem, even with a stack
        // snapshot captured; a living mob holding light is not a player, so
        // isHoldingItem (player-only in Horizon) still answers false.
        let marker = CollisionContext::for_entity(
            CollisionEntity {
                kind: EntityContextKind::Other,
                ..player(65.0, "minecraft:light", 1)
            },
            false,
        );
        assert_eq!(marker.entity(), Some(EntityIdentity(7)));
        assert_eq!(marker.living_entity(), None);
        assert!(!marker.is_holding_item("minecraft:light"));
        assert!(!marker.is_holding_item("minecraft:air"));
        let mob = CollisionContext::for_entity(
            CollisionEntity {
                kind: EntityContextKind::Living,
                ..player(65.0, "minecraft:light", 1)
            },
            false,
        );
        assert_eq!(mob.living_entity(), Some(EntityIdentity(7)));
        assert!(!mob.is_holding_item("minecraft:light"));
        // A player whose hand was not captured is still a living entity.
        let uncaptured = CollisionContext::for_entity(
            CollisionEntity {
                main_hand: None,
                ..player(65.0, "minecraft:light", 1)
            },
            false,
        );
        assert_eq!(uncaptured.living_entity(), Some(EntityIdentity(7)));
        // But an uncaptured hand is not a captured empty hand: it must not
        // claim the player is holding air (or anything else).
        assert!(!uncaptured.is_holding_item("minecraft:air"));
        assert!(!uncaptured.is_holding_item("minecraft:light"));
        let captured_empty = CollisionContext::for_entity(player(65.0, "minecraft:air", 0), false);
        assert!(captured_empty.is_holding_item("minecraft:air"));
        // The held name is normalized at construction, so a negative
        // count substitutes air exactly like zero, and a (degenerate)
        // positive-count air stack still reads as holding air — the
        // same answers `CollisionItem::is_item` gives per call.
        let negative = CollisionContext::for_entity(player(65.0, "minecraft:light", -3), false);
        assert!(!negative.is_holding_item("minecraft:light"));
        assert!(negative.is_holding_item("minecraft:air"));
        let air_stack = CollisionContext::for_entity(player(65.0, "minecraft:air", 2), false);
        assert!(air_stack.is_holding_item("minecraft:air"));
        assert!(!air_stack.is_holding_item("minecraft:light"));
        // An uncaptured class with a captured hand keeps the hand-based
        // fallback for both living-ness and isHoldingItem; with no hand
        // captured it holds nothing, not even air.
        let unclassified = CollisionContext::for_entity(
            CollisionEntity {
                kind: EntityContextKind::None,
                ..player(65.0, "minecraft:light", 1)
            },
            false,
        );
        assert_eq!(unclassified.living_entity(), Some(EntityIdentity(7)));
        assert!(unclassified.is_holding_item("minecraft:light"));
        let unclassified_bare = CollisionContext::for_entity(
            CollisionEntity {
                kind: EntityContextKind::None,
                main_hand: None,
                ..player(65.0, "minecraft:light", 1)
            },
            false,
        );
        assert_eq!(unclassified_bare.living_entity(), None);
        assert!(!unclassified_bare.is_holding_item("minecraft:light"));
        assert!(!unclassified_bare.is_holding_item("minecraft:air"));
    }

    #[test]
    fn placement_and_with_position_are_placement_contexts() {
        let pos = BlockPos::new(0, 64, 0);
        let block = VoxelShape::block();
        // Placement with a player stands at the player's Y.
        let placed = CollisionContext::placement(Some(player(65.0, "minecraft:air", 0)));
        assert!(placed.is_placement());
        assert!(placed.is_above(&block, pos, false));
        assert_eq!(placed.living_entity(), Some(EntityIdentity(7)));
        // Placement without one is at -MAX: above nothing, no entity.
        let bare = CollisionContext::placement(None);
        assert!(bare.is_placement());
        assert!(!bare.is_above(&block, pos, true));
        assert_eq!(bare.entity(), None);
        // withPosition overrides the height but keeps the entity.
        let moved =
            CollisionContext::for_entity(player(10.0, "minecraft:air", 0), false)
                .with_position(65.0);
        assert!(moved.is_placement());
        assert!(moved.is_above(&block, pos, false));
    }

    #[test]
    fn with_position_without_an_entity_stands_at_the_supplied_y() {
        // Regression: entity-less withPosition discarded y and stood at
        // -MAX like placement(None), so is_above was always false. Native
        // EmptyCollisionContext.withPosition(y) is a placement context at
        // height y with no entity; only placementContext(null) is -MAX.
        let pos = BlockPos::new(0, 64, 0);
        let block = VoxelShape::block();
        let orphan = CollisionContext::empty(false).with_position(65.0);
        assert!(orphan.is_placement());
        assert!(orphan.is_above(&block, pos, false));
        assert_eq!(orphan.entity(), None);
        assert_eq!(orphan.living_entity(), None);
        assert!(!orphan.is_descending());
        assert!(!orphan.always_collide_with_fluid());
        assert!(!orphan.is_holding_item("minecraft:air"));
        // Below the shape top it is not above, and placement(None) keeps
        // its distinct -MAX height.
        assert!(!CollisionContext::empty(false)
            .with_position(64.2)
            .is_above(&block, pos, true));
        assert!(!CollisionContext::placement(None).is_above(&block, pos, true));
        // Regression: withPosition is an instance method and carries the
        // original alwaysCollideWithFluid flag. The static form dropped
        // it, so emptyWithFluidCollisions().withPosition(y) and
        // of(entity, true).withPosition(y) lost the full-cube liquid
        // fallback; entity, descending, kind and held item carry too.
        let fluid_orphan = CollisionContext::empty(true).with_position(65.0);
        assert!(fluid_orphan.is_placement());
        assert!(fluid_orphan.always_collide_with_fluid());
        assert_eq!(fluid_orphan.entity(), None);
        let fluid_player =
            CollisionContext::for_entity(player(10.0, "minecraft:light", 1), true)
                .with_position(65.0);
        assert!(fluid_player.is_placement());
        assert!(fluid_player.always_collide_with_fluid());
        assert!(fluid_player.is_above(&block, pos, false));
        assert_eq!(fluid_player.living_entity(), Some(EntityIdentity(7)));
        assert_eq!(fluid_player.entity_kind(), EntityContextKind::Player);
        assert!(fluid_player.is_descending());
        assert!(fluid_player.is_holding_item("minecraft:light"));
        // A position context's Bedrock-side extensions do not survive:
        // underneath it is an entity-less context, so the placement
        // context neither descends nor carries a class.
        let from_position = CollisionContext::position(10.0)
            .with_descending(true)
            .with_entity_kind(EntityContextKind::Player)
            .with_position(65.0);
        assert!(from_position.is_placement());
        assert!(from_position.is_above(&block, pos, false));
        assert!(!from_position.is_descending());
        assert_eq!(from_position.entity_kind(), EntityContextKind::None);
        assert_eq!(from_position.entity(), None);
    }

    #[test]
    fn can_stand_on_fluid_calls_back_with_the_second_fluid_only_for_living() {
        use crate::fluid::FluidKind;
        let water = FluidState::new(FluidKind::Water, 8, false);
        let flowing = FluidState::new(FluidKind::FlowingWater, 4, false);
        let lava = FluidState::new(FluidKind::Lava, 8, false);
        let living = CollisionContext::for_entity(player(65.0, "minecraft:air", 0), false);
        // Different families: the callback verdict decides, and it receives
        // the second fluid (the one being stood on), not the first.
        let mut seen = Vec::new();
        let stands = living.can_stand_on_fluid(water, lava, |entity, fluid| {
            seen.push((entity, fluid.kind()));
            Ok::<bool, ()>(true)
        });
        assert_eq!(stands, Ok(true));
        assert_eq!(seen, vec![(EntityIdentity(7), FluidKind::Lava)]);
        // Same family but different exact types (flowing above still):
        // Horizon compares `getType()`, so this does not veto standing.
        let mut calls = 0;
        let stands = living.can_stand_on_fluid(flowing, water, |_, _| {
            calls += 1;
            Ok::<bool, ()>(true)
        });
        assert_eq!(stands, Ok(true));
        assert_eq!(calls, 1);
        // The identical type above still vetoes, after the callback.
        let mut calls = 0;
        let stands = living.can_stand_on_fluid(water, water, |_, _| {
            calls += 1;
            Ok::<bool, ()>(true)
        });
        assert_eq!(stands, Ok(false));
        assert_eq!(calls, 1);
        // Callback failure propagates.
        let failed = living.can_stand_on_fluid(water, lava, |_, _| Err::<bool, _>("boom"));
        assert_eq!(failed, Err("boom"));
        // A player with no captured hand is still living: it calls back.
        let uncaptured = CollisionContext::for_entity(
            CollisionEntity {
                main_hand: None,
                ..player(65.0, "minecraft:air", 0)
            },
            false,
        );
        assert_eq!(
            uncaptured.can_stand_on_fluid(water, lava, |_, _| Ok::<bool, ()>(true)),
            Ok(true)
        );
        // Nonliving and empty contexts never call back, even when a stack
        // snapshot was captured for the nonliving entity.
        for context in [
            CollisionContext::empty(false),
            CollisionContext::position(65.0),
            CollisionContext::for_entity(
                CollisionEntity {
                    kind: EntityContextKind::Other,
                    ..player(65.0, "minecraft:air", 0)
                },
                false,
            ),
        ] {
            let stands: Result<bool, ()> = context.can_stand_on_fluid(water, lava, |_, _| {
                panic!("nonliving context must not call back")
            });
            assert_eq!(stands, Ok(false));
        }
    }

    #[test]
    fn entity_less_contexts_cannot_be_relabeled_into_a_player() {
        // Regression: empty().with_entity_kind(Player) used to report
        // is_holding_item("minecraft:air") == true with no entity at all,
        // and with_descending(true) made an empty context sneak.
        let empty = CollisionContext::empty(false)
            .with_entity_kind(EntityContextKind::Player)
            .with_descending(true);
        assert_eq!(empty.entity_kind(), EntityContextKind::None);
        assert!(!empty.is_descending());
        assert!(!empty.is_holding_item("minecraft:air"));
        // A real entity's class cannot be relabeled either: kind, living
        // and the player-only holding rule stay consistent.
        let mob = CollisionContext::for_entity(
            CollisionEntity {
                kind: EntityContextKind::Living,
                ..player(65.0, "minecraft:light", 1)
            },
            false,
        )
        .with_entity_kind(EntityContextKind::Player);
        assert_eq!(mob.entity_kind(), EntityContextKind::Living);
        assert!(!mob.is_holding_item("minecraft:light"));
        // A position context may carry a class for declared shapes, but
        // still has no entity and holds nothing.
        let position = CollisionContext::position(65.0).with_entity_kind(EntityContextKind::Player);
        assert_eq!(position.entity_kind(), EntityContextKind::Player);
        assert!(!position.is_holding_item("minecraft:air"));
        assert!(position.living_entity().is_none());
    }

    #[test]
    fn entity_kind_index_matches_the_declared_shape_slots() {
        assert_eq!(EntityContextKind::Item.index(), Some(0));
        assert_eq!(EntityContextKind::Player.index(), Some(1));
        assert_eq!(EntityContextKind::Living.index(), Some(2));
        assert_eq!(EntityContextKind::Other.index(), Some(3));
        assert_eq!(EntityContextKind::None.index(), None);
        assert!(CollisionItem::EMPTY.is_item("minecraft:air"));
        assert!(!CollisionItem::EMPTY.is_item("minecraft:stone"));
    }

    #[test]
    fn holding_gate_survives_placement_transitions_and_never_appears_from_none() {
        // Regression for the precomputed `player` gate: it must be set
        // exactly where the old per-call kind/living derivation answered
        // true, across every constructor and transition, and the extra
        // flag must not grow the context past its 48-byte layout (the
        // held hand is stored as its normalized name, not the stack,
        // and the height is a plain f64 gated by a padding bool, not
        // a 16-byte enum).
        assert!(std::mem::size_of::<CollisionContext<'_>>() <= 48);
        // Placement with a player keeps Horizon's player-only holding
        // answer; placement without one holds nothing, not even air.
        let placed = CollisionContext::placement(Some(player(65.0, "minecraft:light", 1)));
        assert!(placed.is_holding_item("minecraft:light"));
        assert!(!placed.is_holding_item("minecraft:air"));
        assert!(!CollisionContext::placement(None).is_holding_item("minecraft:air"));
        // Entity-less and position-derived placement contexts never gain
        // the gate, even when the position context declared a player
        // class for its shapes before transitioning.
        assert!(!CollisionContext::empty(true)
            .with_position(65.0)
            .is_holding_item("minecraft:air"));
        assert!(!CollisionContext::position(65.0)
            .with_entity_kind(EntityContextKind::Player)
            .with_position(65.0)
            .is_holding_item("minecraft:air"));
        // The uncaptured-class hand fallback survives withPosition; a
        // living mob's gate stays off through it too.
        let unclassified = CollisionContext::for_entity(
            CollisionEntity {
                kind: EntityContextKind::None,
                ..player(10.0, "minecraft:light", 1)
            },
            false,
        )
        .with_position(65.0);
        assert!(unclassified.is_holding_item("minecraft:light"));
        let mob = CollisionContext::for_entity(
            CollisionEntity {
                kind: EntityContextKind::Living,
                ..player(10.0, "minecraft:light", 1)
            },
            false,
        )
        .with_position(65.0);
        assert!(!mob.is_holding_item("minecraft:light"));
        assert!(!mob.is_holding_item("minecraft:air"));
        // The hot path trusts `player => entity.is_some()` instead of
        // re-testing the entity on every call, so pin the invariant
        // exhaustively: no entity-less constructor or transition, for
        // any declared class, ever holds air or light, while a real
        // player entity still does.
        for kind in [
            EntityContextKind::Item,
            EntityContextKind::Player,
            EntityContextKind::Living,
            EntityContextKind::Other,
            EntityContextKind::None,
        ] {
            for context in [
                CollisionContext::empty(false)
                    .with_entity_kind(kind)
                    .with_descending(true),
                CollisionContext::position(65.0)
                    .with_entity_kind(kind)
                    .with_descending(true),
                CollisionContext::position(65.0)
                    .with_entity_kind(kind)
                    .with_descending(true)
                    .with_position(65.0),
                CollisionContext::empty(true).with_position(65.0),
            ] {
                assert_eq!(context.entity(), None);
                assert!(!context.is_holding_item("minecraft:air"));
                assert!(!context.is_holding_item("minecraft:light"));
            }
        }
        assert!(CollisionContext::for_entity(player(65.0, "minecraft:light", 1), false)
            .is_holding_item("minecraft:light"));
    }
}
