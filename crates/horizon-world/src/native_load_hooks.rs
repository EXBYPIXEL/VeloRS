//! Callbacks into the executable for data-loading native trait mods.
//!
//! Bedrock harmonization: this module is the Horizon copy, dispatch
//! included. The Bedrock executable has no Horizon trait-mod runtime
//! to dispatch the mod callbacks to (its plugins are the separate
//! JSON/subprocess/native-cdylib system in the root crate), so
//! [`NativeLoadHooks::bedrock`] installs the one callback with a
//! vanilla owner — the item-ability default, supplied by the
//! executable from the items layer exactly as Horizon's entry point
//! supplies `vanilla_can_perform` — and leaves the mod callbacks
//! inert rather than inventing a second plugin dispatch here. The
//! dispatch sites route through this module, so a future
//! trait-mod runtime only replaces the
//! installed callbacks, not the callers. Honest limits: the two
//! load-time hooks have no production route yet — the loot-table
//! hook's only route, `LootData::apply_native_table_loads`, and
//! the default-components hook's only route, `ItemData::load`
//! (via `ItemDefaults::apply_native`), are both uncalled outside
//! tests today, so neither callback fires on a data load (their
//! Bedrock answers are inert, so no output differs); wiring them
//! belongs to those loads' owners, not this module. The live
//! dispatches are the item-ability default and loot
//! ability/function/condition, reached from the loot roll path.
use crate::{
    loot::{LootContext, LootStack, LootTags},
    native_load_context::LoadContext,
};
use serde_json::{Map, Value};
use std::cell::Cell;
use std::sync::{
    RwLock,
    atomic::{AtomicU64, Ordering},
};

/// Data-loading hooks, installed before any data loads. Earlier loads see no mods.
#[derive(Clone, Copy, Debug)]
pub struct NativeLoadHooks {
    pub item_ability_default: fn(&str, &str, &dyn LootTags) -> bool,
    pub loot_ability: fn(&crate::loot::LootStack, &str, &mut bool),
    pub loot_table_load: fn(&LoadContext, &str, &mut Value),
    pub modify_default_components: fn(&LoadContext, &str, &mut Map<String, Value>),
    pub loot_function: fn(&str, &Value, &LootContext<'_>, &mut LootStack, &dyn LootTags),
    pub loot_condition: fn(&str, &Value, &LootContext<'_>, &mut bool, &dyn LootTags),
}

impl NativeLoadHooks {
    /// The Bedrock server's callbacks: the executable's vanilla
    /// item-ability default (the items layer's table, passed in
    /// because this crate cannot depend on it) and inert native-mod
    /// callbacks — no trait-mod runtime exists on the Bedrock side
    /// to claim a loot kind, override an ability, or edit a table
    /// or default components at load, so those hooks must not
    /// change the value they are handed. The one exception is
    /// `loot_condition`: that hook is authoritative for its kind
    /// (Horizon's dispatch sets `holds` either way, so a caller
    /// may preset it), and with no mod to claim the kind the
    /// vanilla answer is failure — an unclaimed mod condition
    /// fails exactly as an unknown `minecraft:` kind does in
    /// both evaluators, instead of passing on a preset `true`
    /// the inert callback happened to leave behind. By contrast
    /// `loot_ability` is handed the vanilla default's verdict in
    /// `holds` and must preserve it, preset either way.
    pub fn bedrock(
        item_ability_default: fn(&str, &str, &dyn LootTags) -> bool,
    ) -> Self {
        Self {
            item_ability_default,
            loot_ability: |_, _, _| {},
            loot_table_load: |_, _, _| {},
            modify_default_components: |_, _, _| {},
            loot_function: |_, _, _, _, _| {},
            loot_condition: |_, _, _, holds, _| *holds = false,
        }
    }
}

/// Which set is installed. The Bedrock set is the executable's
/// placeholder (vanilla ability default, inert mod callbacks); a
/// custom set is a real trait-mod runtime. The distinction is what
/// the old `OnceLock` first-wins install could not express: an
/// earlier Bedrock install (an embedder, a warm-up path, a previous
/// in-process server run on Android) permanently shadowed the
/// `install_bedrock` at the real start path, so its stale ability
/// default — not the items layer's table the start path handed in —
/// answered every `neoforge:can_item_perform_ability` roll for the
/// life of the process, and a trait-mod runtime installing after
/// the placeholder could never take over at all.
#[derive(Clone, Copy, Debug)]
enum Installed {
    Bedrock(NativeLoadHooks),
    Custom(NativeLoadHooks),
}

impl Installed {
    fn hooks(self) -> NativeLoadHooks {
        match self {
            Installed::Bedrock(hooks) | Installed::Custom(hooks) => hooks,
        }
    }
}

/// The install transition, pure so the matrix is testable without
/// touching the process-wide slot other tests share:
///
/// - nothing installed: either set installs;
/// - Bedrock over Bedrock: the new set wins (restart/refresh of the
///   executable's ability default);
/// - Custom over Bedrock: the mod runtime supersedes the
///   placeholder;
/// - anything over Custom: refused, first custom set wins — a
///   Bedrock reinstall on a later start must not clobber the mod
///   callbacks, and two mod runtimes must not fight over the slot.
fn transition(
    current: Option<Installed>,
    incoming: Installed,
) -> Result<Installed, NativeLoadHooks> {
    match (current, incoming) {
        (None, incoming) | (Some(Installed::Bedrock(_)), incoming) => Ok(incoming),
        (Some(Installed::Custom(_)), incoming) => Err(incoming.hooks()),
    }
}

static HOOKS: RwLock<Option<Installed>> = RwLock::new(None);

/// Bumped on every successful install, and only then: a refused
/// install leaves the slot (and every thread's cache of it) valid.
/// Dispatches are per loot function/condition/ability on the roll
/// path, so taking the `RwLock` read side for each one put an
/// atomic read-modify-write on one shared cache line in front of
/// every roll thread, and a reader-preferring rwlock can starve
/// the install writer under continuous rolls. Threads instead
/// cache the copied set against this generation and only re-read
/// the slot when an install has actually landed since.
///
/// The dispatch-side load of this counter is `Relaxed`, not
/// `Acquire`: the generation is only an invalidation hint, never
/// the synchronization for the set itself. On a cache miss the
/// slot is read under the `RwLock`, and the install bump happens
/// while the writer still holds that lock, so a dispatch that
/// observes a new generation cannot acquire the read side until
/// the install that bumped it has released the write side — the
/// lock, not the counter, makes the new set visible. On a cache
/// hit no shared data is read at all (the fn pointers were copied
/// out under the lock when cached). The one case `Relaxed` must
/// not break is a dispatch that starts after an install has
/// completed and been handed to this thread (same-thread program
/// order, or any synchronized handoff): atomic coherence then
/// forbids the load from returning the pre-install generation,
/// so it mismatches the cache and reloads. A dispatch merely
/// concurrent with an install may still observe the old
/// generation and answer from the old set, exactly as the
/// `Acquire` load could when it raced the bump — that dispatch
/// linearizes before the install. Dropping the acquire keeps an
/// ordering load (`ldar` on the aarch64 Android target) out of
/// every loot function/condition/ability dispatch; the install
/// side keeps its `Release` bump, as installs are cold.
static GENERATION: AtomicU64 = AtomicU64::new(0);

thread_local! {
    static CACHED: Cell<Option<(u64, Option<NativeLoadHooks>)>> =
        const { Cell::new(None) };
}

fn install_as(incoming: Installed) -> Result<(), NativeLoadHooks> {
    let mut slot = HOOKS.write().unwrap_or_else(|e| e.into_inner());
    *slot = Some(transition(*slot, incoming)?);
    // Release, while still holding the write lock: a dispatch that
    // observes the new generation either blocks on the read lock
    // until this install is visible in the slot, or already holds
    // a set at least as new. A dispatch that loaded the old
    // generation may cache the new set under it, but its next
    // dispatch sees the generation mismatch and re-reads.
    GENERATION.fetch_add(1, Ordering::Release);
    Ok(())
}

/// The cache decision, pure over the caller's cache cell so the
/// invalidation matrix is testable without touching the
/// process-wide slot other tests share: a matching generation
/// answers from cache (including a cached "nothing installed"),
/// any other generation reloads and re-caches.
fn resolve_cached(
    cache: &Cell<Option<(u64, Option<NativeLoadHooks>)>>,
    generation: u64,
    load: impl FnOnce() -> Option<NativeLoadHooks>,
) -> Option<NativeLoadHooks> {
    if let Some((cached_generation, hooks)) = cache.get() {
        if cached_generation == generation {
            return hooks;
        }
    }
    reload_cached(cache, generation, load)
}

/// The cache-miss reload, split out and marked cold: it runs at
/// most once per thread per landed install, but inlined into
/// `resolve_cached` its slot read (the `RwLock` read side and
/// poison recovery in the caller's `load`) was carried in the
/// body of every dispatch site `current` inlines into, on the
/// loot roll path. As a separate cold function the hot dispatch
/// keeps only the generation compare and the cached set; the
/// reload body exists once and stays out of the hot text. The
/// cache entry is written only after `load` returns, so a
/// panicking load leaves the previous entry in place and the
/// next dispatch retries the reload instead of serving a
/// half-updated entry under the new generation.
#[cold]
fn reload_cached(
    cache: &Cell<Option<(u64, Option<NativeLoadHooks>)>>,
    generation: u64,
    load: impl FnOnce() -> Option<NativeLoadHooks>,
) -> Option<NativeLoadHooks> {
    let hooks = load();
    cache.set(Some((generation, hooks)));
    hooks
}

/// The installed callbacks, copied out from under the lock (fn
/// pointers are `Copy`) so a callback that itself rolls loot,
/// loads data, or installs cannot deadlock or recurse through the
/// lock; it sees the set that was current when its dispatch began.
fn current() -> Option<NativeLoadHooks> {
    // `Relaxed` is sound here: see the `GENERATION` doc — the
    // `RwLock` synchronizes the set on a cache miss, a cache hit
    // reads no shared data, and coherence keeps a post-install
    // dispatch from observing the pre-install generation.
    let generation = GENERATION.load(Ordering::Relaxed);
    CACHED.with(|cache| {
        resolve_cached(cache, generation, || {
            HOOKS
                .read()
                .unwrap_or_else(|e| e.into_inner())
                .map(Installed::hooks)
        })
    })
}

/// Install a trait-mod runtime's callbacks. Supersedes the Bedrock
/// placeholder set; a second custom installation keeps the first.
pub fn install(hooks: NativeLoadHooks) -> Result<(), NativeLoadHooks> {
    install_as(Installed::Custom(hooks))
}

/// Install the Bedrock callbacks (see [`NativeLoadHooks::bedrock`])
/// before any data load or loot roll. Reinstalling refreshes the
/// executable's ability default (in-process restart); it never
/// clobbers a custom set a mod runtime already installed.
pub fn install_bedrock(
    item_ability_default: fn(&str, &str, &dyn LootTags) -> bool,
) -> Result<(), NativeLoadHooks> {
    install_as(Installed::Bedrock(NativeLoadHooks::bedrock(
        item_ability_default,
    )))
}

/// Whether callbacks are installed. Before installation every
/// dispatch below is a no-op except `loot_condition`, which
/// still answers failure (see there), and the item-ability
/// default is `false`, so the executable installs at startup,
/// before the first load or roll that could ask.
pub fn installed() -> bool {
    current().is_some()
}

pub(crate) fn loot_table_load(context: &LoadContext, id: &str, table: &mut Value) {
    if let Some(hooks) = current() {
        (hooks.loot_table_load)(context, id, table);
    }
}

pub(crate) fn modify_default_components(
    context: &LoadContext,
    item: &str,
    components: &mut Map<String, Value>,
) {
    if let Some(hooks) = current() {
        (hooks.modify_default_components)(context, item, components);
    }
}

pub(crate) fn loot_function(
    kind: &str,
    data: &Value,
    ctx: &LootContext<'_>,
    stack: &mut LootStack,
    tags: &dyn LootTags,
) {
    if let Some(hooks) = current() {
        (hooks.loot_function)(kind, data, ctx, stack, tags);
    }
}

/// The condition dispatch, pure over the resolved set so the
/// uninstalled case is testable without touching the
/// process-wide slot other tests share. This hook is
/// authoritative for its kind (see [`NativeLoadHooks::bedrock`]):
/// with no set installed at all, no mod has claimed the kind
/// either, so it must fail exactly as the Bedrock placeholder
/// fails it. Leaving `holds` untouched here leaked a caller's
/// preset `true` through as a passed mod condition in the
/// window before `install_bedrock` — the very leak the
/// placeholder's `*holds = false` exists to close, one install
/// earlier. Contrast `loot_ability`, whose preset is the
/// vanilla verdict and stands with or without a set.
fn dispatch_loot_condition(
    hooks: Option<NativeLoadHooks>,
    kind: &str,
    data: &Value,
    ctx: &LootContext<'_>,
    holds: &mut bool,
    tags: &dyn LootTags,
) {
    match hooks {
        Some(hooks) => (hooks.loot_condition)(kind, data, ctx, holds, tags),
        None => *holds = false,
    }
}

pub(crate) fn loot_condition(
    kind: &str,
    data: &Value,
    ctx: &LootContext<'_>,
    holds: &mut bool,
    tags: &dyn LootTags,
) {
    dispatch_loot_condition(current(), kind, data, ctx, holds, tags);
}

pub(crate) fn loot_ability(tool: &crate::loot::LootStack, ability: &str, holds: &mut bool) {
    if let Some(hooks) = current() {
        (hooks.loot_ability)(tool, ability, holds);
    }
}

/// Item-layer defaults supplied by the executable, without a dependency from world to items.
pub fn item_ability_default(item: &str, ability: &str, tags: &dyn LootTags) -> bool {
    current().is_some_and(|hooks| (hooks.item_ability_default)(item, ability, tags))
}

#[cfg(test)]
mod bedrock_tests {
    use super::*;
    use crate::native_load_context::{DataLoadOrigin, LoadInputs};
    use std::collections::BTreeMap;
    use std::path::PathBuf;
    use std::sync::Arc;

    struct NoTags;
    impl LootTags for NoTags {
        fn members(&self, _: &str, _: &str) -> Vec<String> {
            Vec::new()
        }
    }

    fn shears_only(item: &str, ability: &str, _: &dyn LootTags) -> bool {
        item == "minecraft:shears" && ability == "shears_dig"
    }

    fn never(_: &str, _: &str, _: &dyn LootTags) -> bool {
        false
    }

    /// The install matrix: a Bedrock reinstall refreshes the
    /// ability default instead of being shadowed by the first
    /// placeholder, a custom set supersedes the placeholder, and
    /// nothing clobbers an installed custom set.
    #[test]
    fn install_transition_refreshes_bedrock_but_never_clobbers_custom() {
        let answers = |installed: Installed| {
            (installed.hooks().item_ability_default)(
                "minecraft:shears",
                "shears_dig",
                &NoTags,
            )
        };
        let bedrock_never = || Installed::Bedrock(NativeLoadHooks::bedrock(never));
        let bedrock_shears = || Installed::Bedrock(NativeLoadHooks::bedrock(shears_only));
        let custom_shears = || Installed::Custom(NativeLoadHooks::bedrock(shears_only));
        let custom_never = || Installed::Custom(NativeLoadHooks::bedrock(never));

        let must = |t: Result<Installed, NativeLoadHooks>| {
            t.ok().expect("install accepted")
        };
        assert!(!answers(must(transition(None, bedrock_never()))));
        // Restart: the refreshed default answers, not the stale one.
        assert!(answers(must(transition(
            Some(bedrock_never()),
            bedrock_shears()
        ))));
        // A mod runtime supersedes the placeholder.
        assert!(answers(must(transition(
            Some(bedrock_never()),
            custom_shears()
        ))));
        // Neither a Bedrock reinstall nor a second custom set
        // clobbers the installed custom set; the refused set is
        // handed back.
        assert!(transition(Some(custom_shears()), bedrock_never()).is_err());
        let refused = transition(Some(custom_shears()), custom_never())
            .err()
            .expect("second custom set refused");
        assert!(!(refused.item_ability_default)(
            "minecraft:shears",
            "shears_dig",
            &NoTags
        ));
    }

    /// `install`/`install_bedrock` hand the refused set back as
    /// the `Err`; it must stay `Debug` so callers can
    /// `expect`/`unwrap_err` instead of discarding it blind.
    #[test]
    fn refused_hooks_are_debug() {
        let refused = transition(
            Some(Installed::Custom(NativeLoadHooks::bedrock(shears_only))),
            Installed::Bedrock(NativeLoadHooks::bedrock(never)),
        )
        .unwrap_err();
        assert!(format!("{refused:?}").contains("NativeLoadHooks"));
    }

    /// The per-thread dispatch cache: a matching generation
    /// answers without re-reading the slot — including a cached
    /// "nothing installed" — and the generation bump of a landed
    /// install is what makes the next dispatch pick the new set
    /// up instead of dispatching to the stale one (or to nothing)
    /// for the rest of the thread's life.
    #[test]
    fn dispatch_cache_reloads_only_when_generation_moves() {
        let cache = Cell::new(None);
        let loads = Cell::new(0u32);
        let load = |hooks: Option<NativeLoadHooks>| {
            loads.set(loads.get() + 1);
            hooks
        };
        let answers = |hooks: Option<NativeLoadHooks>| {
            hooks.is_some_and(|hooks| {
                (hooks.item_ability_default)("minecraft:shears", "shears_dig", &NoTags)
            })
        };

        // Before any install the empty set caches too.
        assert!(!answers(resolve_cached(&cache, 0, || load(None))));
        assert!(!answers(resolve_cached(&cache, 0, || {
            panic!("same generation must not re-read the slot")
        })));
        // A landed install bumps the generation: the new set
        // answers, then caches under the new generation.
        assert!(answers(resolve_cached(&cache, 1, || {
            load(Some(NativeLoadHooks::bedrock(shears_only)))
        })));
        assert!(answers(resolve_cached(&cache, 1, || {
            panic!("same generation must not re-read the slot")
        })));
        // A refresh (Bedrock over Bedrock) moves it again, and
        // the refreshed default — not the cached one — answers.
        assert!(!answers(resolve_cached(&cache, 2, || {
            load(Some(NativeLoadHooks::bedrock(never)))
        })));
        assert_eq!(loads.get(), 3);
    }

    /// The invalidation property the `Relaxed` generation load
    /// relies on: the cache answers only on an exact generation
    /// match, so any other observed value — newer, or a stale
    /// one a racing dispatch loaded before an install landed —
    /// reloads instead of serving the set cached under a
    /// different generation. In particular a dispatch that
    /// loaded the old generation but read the slot after the
    /// install landed caches the new set under the stale
    /// generation; the next dispatch, observing the bumped
    /// generation, must reload rather than keep serving that
    /// entry (or a later refresh it predates) from cache.
    #[test]
    fn dispatch_cache_reloads_on_any_generation_mismatch() {
        let cache = Cell::new(None);
        let loads = Cell::new(0u32);
        let load = |hooks: Option<NativeLoadHooks>| {
            loads.set(loads.get() + 1);
            hooks
        };
        let answers = |hooks: Option<NativeLoadHooks>| {
            hooks.is_some_and(|hooks| {
                (hooks.item_ability_default)("minecraft:shears", "shears_dig", &NoTags)
            })
        };

        // Racing dispatch: generation 0 was loaded, but the slot
        // already held the landed install's set, so that set is
        // cached under the stale generation 0.
        assert!(answers(resolve_cached(&cache, 0, || {
            load(Some(NativeLoadHooks::bedrock(shears_only)))
        })));
        // The next dispatch observes the bumped generation: it
        // reloads (here a refresh has since replaced the set)
        // instead of serving the stale-keyed entry.
        assert!(!answers(resolve_cached(&cache, 1, || {
            load(Some(NativeLoadHooks::bedrock(never)))
        })));
        assert!(resolve_cached(&cache, 1, || {
            panic!("exact generation match must answer from cache")
        })
        .is_some());
        // A mismatch in either direction reloads: observing an
        // older generation than the cached key must not serve
        // the cached set either.
        assert!(answers(resolve_cached(&cache, 0, || {
            load(Some(NativeLoadHooks::bedrock(shears_only)))
        })));
        assert_eq!(loads.get(), 3);
    }

    /// Regression for the cold reload split: the reload writes
    /// the cache entry only after `load` returns, so a load
    /// that panics (the slot read in production) must leave the
    /// previous entry untouched — not a half-updated entry
    /// keyed to the new generation — and the next dispatch at
    /// that generation must retry the reload and then cache
    /// the landed set as usual.
    #[test]
    fn dispatch_cache_reload_failure_keeps_previous_entry_and_retries() {
        let cache = Cell::new(None);
        // Prime the cache with the pre-install empty set.
        assert!(resolve_cached(&cache, 0, || None).is_none());
        let failed = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            resolve_cached(&cache, 1, || panic!("slot read failed"))
        }));
        assert!(failed.is_err());
        assert!(
            matches!(cache.get(), Some((0, None))),
            "failed reload must not rekey or replace the cached entry"
        );
        // The retry at the same generation reloads, answers
        // from the landed set, and caches it.
        let landed = resolve_cached(&cache, 1, || {
            Some(NativeLoadHooks::bedrock(shears_only))
        })
        .expect("landed set");
        assert!((landed.item_ability_default)(
            "minecraft:shears",
            "shears_dig",
            &NoTags
        ));
        assert!(resolve_cached(&cache, 1, || {
            panic!("retried reload must have cached the landed set")
        })
        .is_some());
    }

    fn stack(item: &str) -> LootStack {
        LootStack {
            item: item.to_owned(),
            count: 1,
            damage: 0,
            enchantments: Vec::new(),
            potion: None,
            map: false,
            exploration: None,
            ominous_amplifier: None,
            stew_effects: Vec::new(),
            names: Vec::new(),
            components: Vec::new(),
        }
    }

    /// The Bedrock set keeps the executable's ability default as
    /// the sole owner and leaves every native-mod callback inert:
    /// no override flips an ability verdict, an unclaimed mod
    /// condition fails however `holds` was preset, no loot kind
    /// rewrites the stack, and the load hooks hand the table and
    /// components back untouched.
    #[test]
    fn bedrock_hooks_keep_the_ability_default_and_stay_inert() {
        let hooks = NativeLoadHooks::bedrock(shears_only);
        assert!((hooks.item_ability_default)(
            "minecraft:shears",
            "shears_dig",
            &NoTags
        ));
        assert!(!(hooks.item_ability_default)(
            "minecraft:stick",
            "shears_dig",
            &NoTags
        ));

        let tool = stack("minecraft:shears");
        for start in [false, true] {
            let mut holds = start;
            (hooks.loot_ability)(&tool, "shears_dig", &mut holds);
            assert_eq!(holds, start);
        }

        let ctx = LootContext {
            queried_table_id: None,
            queried_stack: None,
            entity: None,
            damage: None,
            player: None,
            tool: None,
            block: None,
            luck: 0.0,
            biome: None,
            seed: 0,
            place: None,
        };
        // The condition hook is authoritative for its kind, so
        // the placeholder must answer failure itself: a preset
        // `true` (which Horizon's dispatch would overwrite
        // either way) must not leak through as a passed mod
        // condition no mod claimed. Contrast `loot_ability`
        // above, whose preset is the vanilla verdict and stands.
        for start in [false, true] {
            let mut holds = start;
            (hooks.loot_condition)("example:kind", &Value::Null, &ctx, &mut holds, &NoTags);
            assert!(!holds, "unclaimed condition preset {start} must fail");
        }
        let mut rolled = stack("minecraft:stick");
        (hooks.loot_function)(
            "example:kind",
            &Value::Null,
            &ctx,
            &mut rolled,
            &NoTags,
        );
        assert_eq!(rolled, stack("minecraft:stick"));

        let context = LoadContext::new(
            DataLoadOrigin::ServerDataLoad,
            Arc::new(LoadInputs::new(BTreeMap::new(), PathBuf::new())),
            [],
        );
        let mut table = serde_json::json!({"pools": []});
        (hooks.loot_table_load)(&context, "minecraft:blocks/stone", &mut table);
        assert_eq!(table, serde_json::json!({"pools": []}));
        let mut components = Map::new();
        components.insert("minecraft:max_stack_size".into(), 64.into());
        (hooks.modify_default_components)(&context, "minecraft:stone", &mut components);
        assert_eq!(components["minecraft:max_stack_size"], 64);
    }

    fn claim_condition(
        _: &str,
        _: &Value,
        _: &LootContext<'_>,
        holds: &mut bool,
        _: &dyn LootTags,
    ) {
        *holds = true;
    }

    /// Regression: the condition hook is authoritative, so the
    /// uninstalled window must fail an unclaimed kind too. The
    /// dispatch used to be a plain `if let Some(hooks)`, so
    /// before `install_bedrock` a preset `true` leaked through
    /// as a passed mod condition no mod had claimed — the leak
    /// the Bedrock placeholder's `*holds = false` closes only
    /// once a set is installed. A set that does claim the kind
    /// still answers either way.
    #[test]
    fn uninstalled_loot_condition_fails_instead_of_leaking_preset() {
        let ctx = LootContext {
            queried_table_id: None,
            queried_stack: None,
            entity: None,
            damage: None,
            player: None,
            tool: None,
            block: None,
            luck: 0.0,
            biome: None,
            seed: 0,
            place: None,
        };
        for start in [false, true] {
            let mut holds = start;
            dispatch_loot_condition(
                None,
                "example:kind",
                &Value::Null,
                &ctx,
                &mut holds,
                &NoTags,
            );
            assert!(!holds, "uninstalled condition preset {start} must fail");
        }
        // An installed set that claims the kind is untouched by
        // the uninstalled answer: it may still pass it.
        let claiming = NativeLoadHooks {
            loot_condition: claim_condition,
            ..NativeLoadHooks::bedrock(never)
        };
        let mut holds = false;
        dispatch_loot_condition(
            Some(claiming),
            "example:kind",
            &Value::Null,
            &ctx,
            &mut holds,
            &NoTags,
        );
        assert!(holds);
    }
}

#[cfg(test)]
#[path = "native_load_hook_fixtures.rs"]
pub(crate) mod testing;
