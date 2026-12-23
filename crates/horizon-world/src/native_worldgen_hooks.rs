//! Callbacks into the executable for hooks fired while a feature generates: on
//! the worldgen workers, and on the server thread when a sapling grows. No game
//! is at hand there, so a hook gets the server's [`WorldgenContext`] instead.
//!
//! Bedrock harmonization: this is Horizon's mod-part surface (NeoForge
//! `IBlockExtension`/`AlterGroundEvent` answers). A Bedrock server has no such
//! parts, so until the plugin integrator installs real answers every query
//! here must fall through to the vanilla rule at its call site — which is
//! exactly the uninstalled behaviour below, and what
//! [`NativeWorldgenHooks::vanilla`] spells out for an installer that only
//! overrides some hooks. Installing the vanilla set alone changes no output;
//! do not install it just to look wired.
use crate::{
    native_load_context::WorldgenContext, registry::BlockStateId, worldgen::structure::Rotation,
};
use std::{
    cell::RefCell,
    panic::{catch_unwind, resume_unwind, AssertUnwindSafe},
    sync::{Arc, OnceLock, PoisonError, RwLock},
};

/// The random of the feature that asks a mod, as the mod draws from it: its
/// draws fall between the feature's own, in call order, so the same seed gives
/// the same world.
pub trait WorldgenRandom {
    /// `nextInt(bound)`; 0 for a bound below 1.
    fn next_int_bound(&mut self, bound: i32) -> i32;
    /// `nextLong`.
    fn next_long(&mut self) -> i64;
    /// `nextFloat`.
    fn next_float(&mut self) -> f32;
    /// `nextDouble`.
    fn next_double(&mut self) -> f64;
    /// `nextBoolean`.
    fn next_boolean(&mut self) -> bool;
}

/// What a mod's ground provider reads while the tree decorator asks it for
/// one ground position: the region being decorated, the decorator's own random
/// (vanilla's `TreeDecorator.Context.random()`, so draws keep vanilla's order)
/// and the decorator's own provider.
pub trait GroundAccess: WorldgenRandom {
    /// The block at `pos` in the region being decorated.
    fn block_state(&mut self, pos: [i32; 3]) -> BlockStateId;
    /// The decorator's own provider at `pos` (`BlockStateProvider.getOptionalState`),
    /// drawing from the same random: None where it places nothing.
    fn decorator_state(&mut self, pos: [i32; 3]) -> Option<BlockStateId>;
}

/// What the `on_tree_grow` parts read while a trunk placer asks them for the
/// block under its trunk: the region the tree grows in and the tree's own random
/// (`TrunkPlacer.placeBelowTrunkBlock`'s).
pub trait TreeGrowAccess: WorldgenRandom {
    /// The block at `pos` in the region the tree grows in; None where it cannot
    /// be read, an error the trunk placer reports once the parts answered.
    fn block_state(&mut self, pos: [i32; 3]) -> Option<BlockStateId>;
}

/// A ground provider a mod put in place of the tree decorator's own, as the
/// executable's adapter hands it over. `Send + Sync` because neighbouring
/// chunks decorate at once on worker threads.
pub trait ModGroundProvider: Send + Sync {
    /// The state to place at `pos`, or None to try the next position down the
    /// column (`AlterGroundEvent.StateProvider.getState`).
    fn state_at(&self, access: &mut dyn GroundAccess, pos: [i32; 3]) -> Option<BlockStateId>;
}

/// The tree whose ground `AlterGroundDecorator.place` alters: the decorator
/// context's lists (`TreeDecorator.Context`), each sorted by Y, and the
/// positions it places around (`TreeFeature.getLowestTrunkOrRootOfTree`).
pub struct AlterGroundTree<'a> {
    pub logs: &'a [[i32; 3]],
    pub leaves: &'a [[i32; 3]],
    pub roots: &'a [[i32; 3]],
    /// Never empty: the decorator fires nothing for a tree without them.
    pub positions: &'a [[i32; 3]],
}

/// Feature-generation hooks, installed before any world opens.
pub struct NativeWorldgenHooks {
    /// `alter_ground`: leaves `provider` None to keep the decorator's own.
    pub alter_ground: fn(&AlterGroundTree<'_>, &mut Option<Arc<dyn ModGroundProvider>>),
    /// `on_tree_grow`: the block the parts place under a growing trunk at `pos`,
    /// `Some(None)` for none, or None to leave it to the tree's own
    /// `below_trunk_provider`.
    #[allow(clippy::option_option)]
    pub on_tree_grow: fn(&mut dyn TreeGrowAccess, [i32; 3]) -> Option<Option<BlockStateId>>,
    /// `rotate`: the state a template places at `pos` for `state`, already mirrored, turned
    /// by `rotation` (never `Rotation::None`, as in vanilla), starting from `table`, the
    /// game's own turned state.
    pub rotate: fn(BlockStateId, [i32; 3], Rotation, BlockStateId) -> BlockStateId,
    /// `can_survive`: the parts' answer for `state` at `pos`, `Some` replacing the block's own
    /// `canSurvive` rule, `None` leaving it to vanilla. Pure: no random, no writes.
    pub can_survive: fn(BlockStateId, [i32; 3], &mut Option<bool>),
    /// `may_place_on`: the parts' answer for the plant `state` standing on `ground` at
    /// `ground_pos`, `Some` replacing the plant's own `mayPlaceOn` rule. Pure, as `can_survive`.
    pub may_place_on: fn(BlockStateId, BlockStateId, [i32; 3], &mut Option<bool>),
    /// `can_sustain_plant`: the parts of the soil `ground` at `ground_pos` answer for the plant
    /// `state` above it, `Some` replacing the plant's own `mayPlaceOn` rule. Asked before
    /// `may_place_on`, as the live game asks it. Pure, as `can_survive`.
    pub can_sustain_plant: fn(BlockStateId, BlockStateId, [i32; 3], &mut Option<bool>),
    /// Runs one feature, whose Part lookups read the tables the server published
    /// when it started: a feature that started before a `/reload` finishes with
    /// the tables it started with.
    pub feature: fn(&mut dyn FnMut()),
}

impl NativeWorldgenHooks {
    /// The vanilla answers: no part replaces anything, rotation keeps the
    /// game's own turned state, and a feature runs as handed over. An
    /// installer overriding only some hooks starts from this
    /// (`NativeWorldgenHooks { can_survive, ..NativeWorldgenHooks::vanilla() }`)
    /// instead of restating the fall-throughs; on its own it is output-equal
    /// to installing nothing.
    pub fn vanilla() -> Self {
        Self {
            alter_ground: |_, _| {},
            on_tree_grow: |_, _| None,
            rotate: |_, _, _, table| table,
            can_survive: |_, _, _| {},
            may_place_on: |_, _, _, _| {},
            can_sustain_plant: |_, _, _, _| {},
            feature: |place| place(),
        }
    }
}

static HOOKS: OnceLock<NativeWorldgenHooks> = OnceLock::new();
static CONTEXT: RwLock<Option<Arc<WorldgenContext>>> = RwLock::new(None);

/// The installed callbacks, or None before installation. The dispatchers
/// below answer None with exactly the fall-through
/// [`NativeWorldgenHooks::vanilla`] spells out, but without routing the
/// per-block survival and rotation queries through a lazy-static deref and
/// an indirect call to a no-op: uninstalled is the Bedrock server's normal
/// state, so that path must cost one atomic load and a branch.
fn installed() -> Option<&'static NativeWorldgenHooks> {
    HOOKS.get()
}

/// Install the process-wide callbacks once; a second installation keeps the first.
pub fn install(hooks: NativeWorldgenHooks) -> Result<(), NativeWorldgenHooks> {
    HOOKS.set(hooks)
}

/// Publish the server's context for the features it generates from now on,
/// replacing the one before. Called where the server starts or reloads its
/// resources. A feature already running on this thread keeps the context it
/// started with (see [`feature`]); the new one applies from the next feature.
pub fn publish_context(context: Arc<WorldgenContext>) {
    publish_into(&CONTEXT, context);
}

/// Publish `value` in `slot`, dropping the value it replaces only after
/// the write lock is released: dropping the replaced context under the
/// lock would hold it for as long as freeing the old tables takes,
/// stalling every worker pinning a feature or reading [`context`]
/// behind the reload — and a destructor that read `context()` would
/// deadlock on the lock its own drop is holding.
fn publish_into<T>(slot: &RwLock<Option<T>>, value: T) {
    let replaced = slot
        .write()
        .unwrap_or_else(PoisonError::into_inner)
        .replace(value);
    drop(replaced);
}

thread_local! {
    /// The context the outermost feature running on this thread started
    /// with, pinned by [`feature`] so a reload publishing a newer context
    /// mid-feature cannot change the tables under it. The outer `Option`
    /// is the pin itself; the inner one is the pinned context, `None`
    /// where the feature started before any server published one.
    static PINNED_CONTEXT: RefCell<Option<Option<Arc<WorldgenContext>>>> =
        const { RefCell::new(None) };
}

/// The context the server published last; None before a server published one.
/// Inside a running feature this is instead the context that feature started
/// with, however many reloads published a newer one since.
pub fn context() -> Option<Arc<WorldgenContext>> {
    if let Ok(Some(pinned)) = PINNED_CONTEXT.try_with(|pin| pin.borrow().clone()) {
        return pinned;
    }
    CONTEXT
        .read()
        .unwrap_or_else(PoisonError::into_inner)
        .clone()
}

/// The provider mods put in place of the decorator's own for `tree`, or None
/// to keep the decorator's own.
pub(crate) fn alter_ground(tree: &AlterGroundTree<'_>) -> Option<Arc<dyn ModGroundProvider>> {
    alter_ground_with(installed(), tree)
}

fn alter_ground_with(
    hooks: Option<&NativeWorldgenHooks>,
    tree: &AlterGroundTree<'_>,
) -> Option<Arc<dyn ModGroundProvider>> {
    let mut provider = None;
    if let Some(hooks) = hooks {
        (hooks.alter_ground)(tree, &mut provider);
    }
    provider
}

/// The block the parts of the block at `pos` place under a growing trunk:
/// `Some(None)` for none, or None to leave it to the tree's own provider.
#[allow(clippy::option_option)]
pub(crate) fn on_tree_grow(
    access: &mut dyn TreeGrowAccess,
    pos: [i32; 3],
) -> Option<Option<BlockStateId>> {
    on_tree_grow_with(installed(), access, pos)
}

#[allow(clippy::option_option)]
fn on_tree_grow_with(
    hooks: Option<&NativeWorldgenHooks>,
    access: &mut dyn TreeGrowAccess,
    pos: [i32; 3],
) -> Option<Option<BlockStateId>> {
    hooks.and_then(|hooks| (hooks.on_tree_grow)(access, pos))
}

/// The state the parts of `state`'s block place at `pos` for `state` turned by `rotation`,
/// starting from the game's own `table`; `table` before the hooks are installed. An
/// unrotated placement never asks the parts: vanilla template placement only calls
/// `BlockState.rotate` for a rotation other than `Rotation.NONE`, so a part's answer
/// must not alter blocks in an unrotated structure.
pub(crate) fn rotate(
    state: BlockStateId,
    pos: [i32; 3],
    rotation: Rotation,
    table: BlockStateId,
) -> BlockStateId {
    rotate_with(installed(), state, pos, rotation, table)
}

fn rotate_with(
    hooks: Option<&NativeWorldgenHooks>,
    state: BlockStateId,
    pos: [i32; 3],
    rotation: Rotation,
    table: BlockStateId,
) -> BlockStateId {
    match hooks {
        Some(hooks) if rotation != Rotation::None => (hooks.rotate)(state, pos, rotation, table),
        _ => table,
    }
}

/// The parts' `canSurvive` answer for `state` at `pos`: `Some` replaces the block's own rule,
/// `None` leaves it to the table this call reads; nothing before the callbacks are installed.
pub(crate) fn can_survive(state: BlockStateId, pos: [i32; 3]) -> Option<bool> {
    can_survive_with(installed(), state, pos)
}

fn can_survive_with(
    hooks: Option<&NativeWorldgenHooks>,
    state: BlockStateId,
    pos: [i32; 3],
) -> Option<bool> {
    let mut survives = None;
    if let Some(hooks) = hooks {
        (hooks.can_survive)(state, pos, &mut survives);
    }
    survives
}

/// The parts' `mayPlaceOn` answer for the plant `state` on `ground` at `ground_pos`: `Some`
/// replaces the plant's own rule, `None` leaves it to the table this call reads.
pub(crate) fn may_place_on(
    state: BlockStateId,
    ground: BlockStateId,
    ground_pos: [i32; 3],
) -> Option<bool> {
    may_place_on_with(installed(), state, ground, ground_pos)
}

fn may_place_on_with(
    hooks: Option<&NativeWorldgenHooks>,
    state: BlockStateId,
    ground: BlockStateId,
    ground_pos: [i32; 3],
) -> Option<bool> {
    let mut may = None;
    if let Some(hooks) = hooks {
        (hooks.may_place_on)(state, ground, ground_pos, &mut may);
    }
    may
}

/// The parts of the soil `ground`'s answer for the plant `state` above it at `ground_pos`:
/// `Some` replaces the plant's own rule, `None` leaves it to the table this call reads.
pub(crate) fn can_sustain_plant(
    state: BlockStateId,
    ground: BlockStateId,
    ground_pos: [i32; 3],
) -> Option<bool> {
    can_sustain_plant_with(installed(), state, ground, ground_pos)
}

fn can_sustain_plant_with(
    hooks: Option<&NativeWorldgenHooks>,
    state: BlockStateId,
    ground: BlockStateId,
    ground_pos: [i32; 3],
) -> Option<bool> {
    let mut sustains = None;
    if let Some(hooks) = hooks {
        (hooks.can_sustain_plant)(state, ground, ground_pos, &mut sustains);
    }
    sustains
}

/// Run one feature with the Part tables published when it started: the
/// context current now is pinned for this thread until the feature ends,
/// however it ends, so [`context`] inside it never crosses a reload. A
/// feature nested inside another keeps the outer feature's pin — it is part
/// of that feature's placement, not a new one.
pub(crate) fn feature<T>(place: impl FnOnce() -> T) -> T {
    /// Restores the unpinned state on drop, panic included.
    struct Pin(bool);
    impl Drop for Pin {
        fn drop(&mut self) {
            if self.0 {
                // Take the pin out and drop it after the borrow is
                // released, as in `publish_into`: dropping the last
                // reference to the pinned tables under the borrow
                // would panic a destructor that reads `context()`.
                let pinned = PINNED_CONTEXT
                    .try_with(|pin| pin.borrow_mut().take())
                    .ok();
                drop(pinned);
            }
        }
    }
    let outermost = PINNED_CONTEXT
        .try_with(|pin| {
            let mut pin = pin.borrow_mut();
            if pin.is_some() {
                false
            } else {
                *pin = Some(
                    CONTEXT
                        .read()
                        .unwrap_or_else(PoisonError::into_inner)
                        .clone(),
                );
                true
            }
        })
        .unwrap_or(false);
    let _pin = Pin(outermost);
    feature_with(installed(), place)
}

/// Uninstalled, a feature runs as handed over — the vanilla callback's whole
/// body — without [`run_feature`]'s catch-and-resume scaffolding, which only
/// an installed callback that might skip, repeat or swallow the placement
/// needs. A panic in `place` propagates with its original payload either way.
fn feature_with<T>(hooks: Option<&NativeWorldgenHooks>, place: impl FnOnce() -> T) -> T {
    match hooks {
        Some(hooks) => run_feature(hooks.feature, place),
        None => place(),
    }
}

/// Run `place` through one feature callback exactly once: a callback that
/// never runs it leaves it to run here, with the tables at hand, and one
/// that runs it twice still places once. A panic in `place` resumes with
/// its original payload once the callback returns, even if the callback
/// catches panics around the run — it must not surface as a missing result
/// or be swallowed into a half-placed feature. A callback that itself
/// panics, before or after running `place`, likewise neither skips nor
/// repeats the placement: `place` still runs exactly once (here, if the
/// callback never reached it), then a panic resumes — `place`'s own first,
/// as the feature's failure, else the callback's.
fn run_feature<T>(hook: fn(&mut dyn FnMut()), place: impl FnOnce() -> T) -> T {
    let mut place = Some(place);
    let mut placed = None;
    let hook_result = catch_unwind(AssertUnwindSafe(|| {
        hook(&mut || {
            if let Some(place) = place.take() {
                placed = Some(catch_unwind(AssertUnwindSafe(place)));
            }
        });
    }));
    match (placed, place, hook_result) {
        (Some(Ok(placed)), _, Ok(())) => placed,
        (Some(Err(payload)), _, _) => resume_unwind(payload),
        (Some(Ok(_)), _, Err(payload)) => resume_unwind(payload),
        // The callback did not run it: run it here, with the tables at hand.
        (None, Some(place), Ok(())) => place(),
        (None, Some(place), Err(payload)) => match catch_unwind(AssertUnwindSafe(place)) {
            Ok(_) => resume_unwind(payload),
            Err(place_payload) => resume_unwind(place_payload),
        },
        (None, None, _) => unreachable!("a feature that ran has a result or its panic"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A state no registry holds, so another test's installed answers (the
    /// block-survival switches) never match it: these tests must not install
    /// hooks themselves, the process-wide slot is that test's to take first.
    const NOWHERE: BlockStateId = BlockStateId(u32::MAX);

    struct NoAccess;
    impl WorldgenRandom for NoAccess {
        fn next_int_bound(&mut self, _bound: i32) -> i32 {
            0
        }
        fn next_long(&mut self) -> i64 {
            0
        }
        fn next_float(&mut self) -> f32 {
            0.0
        }
        fn next_double(&mut self) -> f64 {
            0.0
        }
        fn next_boolean(&mut self) -> bool {
            false
        }
    }
    impl TreeGrowAccess for NoAccess {
        fn block_state(&mut self, _pos: [i32; 3]) -> Option<BlockStateId> {
            None
        }
    }

    #[test]
    fn uninstalled_queries_fall_through_to_vanilla() {
        // Whether or not another test installed its hooks first, a state no
        // part answers for leaves every rule to the call site's own table.
        assert_eq!(can_survive(NOWHERE, [1, 2, 3]), None);
        assert_eq!(may_place_on(NOWHERE, NOWHERE, [1, 2, 3]), None);
        assert_eq!(can_sustain_plant(NOWHERE, NOWHERE, [1, 2, 3]), None);
        assert_eq!(on_tree_grow(&mut NoAccess, [1, 2, 3]), None);
        let tree = AlterGroundTree {
            logs: &[[0, 0, 0]],
            leaves: &[],
            roots: &[],
            positions: &[[0, -1, 0]],
        };
        assert!(alter_ground(&tree).is_none());
        // Rotation keeps the game's own turned state, not the unturned one.
        assert_eq!(
            rotate(NOWHERE, [1, 2, 3], Rotation::Clockwise90, BlockStateId(7)),
            BlockStateId(7)
        );
        // A feature still runs, exactly once, and its result comes back.
        let mut runs = 0;
        let placed = feature(|| {
            runs += 1;
            42
        });
        assert_eq!((placed, runs), (42, 1));
    }

    #[test]
    fn vanilla_hooks_answer_nothing_and_run_the_feature() {
        let hooks = NativeWorldgenHooks::vanilla();
        let mut provider = None;
        let tree = AlterGroundTree {
            logs: &[],
            leaves: &[],
            roots: &[],
            positions: &[[0, -1, 0]],
        };
        (hooks.alter_ground)(&tree, &mut provider);
        assert!(provider.is_none());
        assert_eq!((hooks.on_tree_grow)(&mut NoAccess, [0, 0, 0]), None);
        assert_eq!(
            (hooks.rotate)(NOWHERE, [0, 0, 0], Rotation::Clockwise180, BlockStateId(9)),
            BlockStateId(9)
        );
        let mut answer = None;
        (hooks.can_survive)(NOWHERE, [0, 0, 0], &mut answer);
        (hooks.may_place_on)(NOWHERE, NOWHERE, [0, 0, 0], &mut answer);
        (hooks.can_sustain_plant)(NOWHERE, NOWHERE, [0, 0, 0], &mut answer);
        assert_eq!(answer, None);
        let mut runs = 0;
        (hooks.feature)(&mut || runs += 1);
        assert_eq!(runs, 1);
    }

    #[test]
    fn unrotated_placement_never_asks_the_rotate_parts() {
        // A part that would replace every state it is asked about: vanilla
        // template placement calls `BlockState.rotate` only for a rotation
        // other than `Rotation.NONE`, so it must not alter an unrotated
        // structure, while a turned placement still gets its answer.
        let hooks = NativeWorldgenHooks {
            rotate: |_, _, _, _| BlockStateId(99),
            ..NativeWorldgenHooks::vanilla()
        };
        assert_eq!(
            rotate_with(
                Some(&hooks),
                NOWHERE,
                [1, 2, 3],
                Rotation::None,
                BlockStateId(7)
            ),
            BlockStateId(7)
        );
        assert_eq!(
            rotate_with(
                Some(&hooks),
                NOWHERE,
                [1, 2, 3],
                Rotation::Clockwise90,
                BlockStateId(7)
            ),
            BlockStateId(99)
        );
    }

    #[test]
    fn uninstalled_dispatch_answers_exactly_like_the_vanilla_set() {
        // The uninstalled fast path must not drift from the vanilla
        // fall-throughs: every query leaves its rule to the call site, a
        // turned placement keeps the game's own state, and a feature runs
        // exactly once with its panic payload intact. Passing None directly
        // keeps this deterministic whichever test wins the process-wide
        // installation slot.
        let tree = AlterGroundTree {
            logs: &[[0, 0, 0]],
            leaves: &[],
            roots: &[],
            positions: &[[0, -1, 0]],
        };
        assert!(alter_ground_with(None, &tree).is_none());
        assert_eq!(on_tree_grow_with(None, &mut NoAccess, [1, 2, 3]), None);
        assert_eq!(
            rotate_with(None, NOWHERE, [1, 2, 3], Rotation::Clockwise90, BlockStateId(7)),
            BlockStateId(7)
        );
        assert_eq!(can_survive_with(None, NOWHERE, [1, 2, 3]), None);
        assert_eq!(may_place_on_with(None, NOWHERE, NOWHERE, [1, 2, 3]), None);
        assert_eq!(
            can_sustain_plant_with(None, NOWHERE, NOWHERE, [1, 2, 3]),
            None
        );
        let mut runs = 0;
        assert_eq!(
            feature_with(None, || {
                runs += 1;
                42
            }),
            42
        );
        assert_eq!(runs, 1);
        let payload = catch_unwind(AssertUnwindSafe(|| {
            feature_with(None, || -> () { panic!("tree placement failed") })
        }))
        .expect_err("the placement panic must propagate");
        assert_eq!(
            payload.downcast_ref::<&str>(),
            Some(&"tree placement failed")
        );
        // And the installed side still asks the parts: a hook answering
        // Some(false) is not flattened into the fall-through.
        let hooks = NativeWorldgenHooks {
            can_survive: |_, _, survives| *survives = Some(false),
            on_tree_grow: |_, _| Some(None),
            ..NativeWorldgenHooks::vanilla()
        };
        assert_eq!(
            can_survive_with(Some(&hooks), NOWHERE, [1, 2, 3]),
            Some(false)
        );
        assert_eq!(
            on_tree_grow_with(Some(&hooks), &mut NoAccess, [1, 2, 3]),
            Some(None)
        );
    }

    #[test]
    fn feature_callback_cannot_swallow_repeat_or_skip_placement() {
        fn swallow(place: &mut dyn FnMut()) {
            let _ = catch_unwind(AssertUnwindSafe(|| place()));
        }
        fn twice(place: &mut dyn FnMut()) {
            place();
            place();
        }
        fn never(_place: &mut dyn FnMut()) {}
        fn panic_before(_place: &mut dyn FnMut()) {
            panic!("hook failed before placement")
        }
        fn panic_after(place: &mut dyn FnMut()) {
            place();
            panic!("hook failed after placement")
        }

        // A callback that catches panics around the run still surfaces the
        // placement's own panic, not a missing-result panic.
        let payload = catch_unwind(AssertUnwindSafe(|| {
            run_feature(swallow, || -> () { panic!("tree placement failed") })
        }))
        .expect_err("the placement panic must resume");
        assert_eq!(
            payload.downcast_ref::<&str>(),
            Some(&"tree placement failed")
        );
        // Running the callback twice places once; never running it still
        // places, here, exactly once.
        let mut runs = 0;
        run_feature(twice, || runs += 1);
        assert_eq!(runs, 1);
        assert_eq!(run_feature(never, || 42), 42);
        // A panicking callback neither skips nor repeats placement, and its
        // panic still surfaces once the feature has placed exactly once.
        let mut runs = 0;
        let payload = catch_unwind(AssertUnwindSafe(|| {
            run_feature(panic_before, || runs += 1)
        }))
        .expect_err("the hook panic must resume");
        assert_eq!(runs, 1);
        assert_eq!(
            payload.downcast_ref::<&str>(),
            Some(&"hook failed before placement")
        );
        let mut runs = 0;
        let payload = catch_unwind(AssertUnwindSafe(|| {
            run_feature(panic_after, || runs += 1)
        }))
        .expect_err("the hook panic must resume");
        assert_eq!(runs, 1);
        assert_eq!(
            payload.downcast_ref::<&str>(),
            Some(&"hook failed after placement")
        );
        // When both panic, the placement's own failure is the one reported.
        let payload = catch_unwind(AssertUnwindSafe(|| {
            run_feature(panic_before, || -> () { panic!("tree placement failed") })
        }))
        .expect_err("the placement panic must resume");
        assert_eq!(
            payload.downcast_ref::<&str>(),
            Some(&"tree placement failed")
        );
    }

    #[test]
    fn feature_keeps_the_context_it_started_with_across_a_reload() {
        use crate::native_load_context::{DataLoadOrigin, LoadContext, LoadInputs};
        use std::{collections::BTreeMap, path::PathBuf};

        fn empty_context() -> Arc<WorldgenContext> {
            let load = LoadContext::new(
                DataLoadOrigin::ServerDataLoad,
                Arc::new(LoadInputs::new(BTreeMap::new(), PathBuf::new())),
                [],
            );
            Arc::new(load.worldgen_context([]))
        }
        fn published_is(expected: &Arc<WorldgenContext>) -> bool {
            context().is_some_and(|seen| Arc::ptr_eq(&seen, expected))
        }

        // No other test publishes a context, and none reads one, so taking
        // the published slot here cannot change another test's answers.
        let started = empty_context();
        publish_context(started.clone());
        let mut reloaded = None;
        feature(|| {
            assert!(published_is(&started));
            // A reload mid-feature publishes for the next feature, not this
            // one — nor for a feature nested inside this one's placement.
            let next = empty_context();
            publish_context(next.clone());
            reloaded = Some(next);
            assert!(published_is(&started));
            feature(|| assert!(published_is(&started)));
            assert!(published_is(&started));
        });
        let reloaded = reloaded.expect("the feature ran");
        assert!(published_is(&reloaded));
        // A feature that panics still unpins: the reload it published
        // before panicking is the context from then on.
        let after_panic = empty_context();
        let payload = catch_unwind(AssertUnwindSafe(|| {
            feature(|| {
                publish_context(after_panic.clone());
                panic!("tree placement failed")
            })
        }))
        .expect_err("the placement panic must resume");
        assert_eq!(
            payload.downcast_ref::<&str>(),
            Some(&"tree placement failed")
        );
        assert!(published_is(&after_panic));
    }

    #[test]
    fn publishing_drops_the_replaced_value_after_releasing_the_lock() {
        use std::sync::{
            atomic::{AtomicBool, Ordering},
            Weak,
        };

        /// Records whether the slot was writable while it was dropped:
        /// under the old publish, the replaced value was freed while
        /// the write lock was still held, so this probe's `try_write`
        /// failed — the same lock a worker pinning a feature waits on.
        struct Probe {
            id: u32,
            slot: Weak<RwLock<Option<Probe>>>,
            dropped_unlocked: Arc<AtomicBool>,
        }
        impl Drop for Probe {
            fn drop(&mut self) {
                if let Some(slot) = self.slot.upgrade() {
                    self.dropped_unlocked
                        .store(slot.try_write().is_ok(), Ordering::SeqCst);
                }
            }
        }

        let dropped_unlocked = Arc::new(AtomicBool::new(false));
        let slot = Arc::new(RwLock::new(None));
        let probe = |id| Probe {
            id,
            slot: Arc::downgrade(&slot),
            dropped_unlocked: dropped_unlocked.clone(),
        };
        publish_into(&slot, probe(1));
        assert!(!dropped_unlocked.load(Ordering::SeqCst));
        publish_into(&slot, probe(2));
        assert!(dropped_unlocked.load(Ordering::SeqCst));
        assert_eq!(
            slot.read()
                .unwrap_or_else(PoisonError::into_inner)
                .as_ref()
                .map(|published| published.id),
            Some(2)
        );
    }
}
