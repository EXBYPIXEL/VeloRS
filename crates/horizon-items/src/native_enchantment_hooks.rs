//! The game's answer to `get_enchantment_level` (NeoForge's
//! `GetEnchantmentLevelEvent`), installed at startup so a stack's gameplay
//! enchantment reads (`ItemStack::all_enchantments`,
//! [`ItemStack::enchantment_level`]) can ask the mods from this crate.
//!
//! Bedrock harmonization: this module is the Horizon copy, dispatch
//! included. The Bedrock executable has no NeoForge mod runtime to
//! answer `GetEnchantmentLevelEvent` (its plugins are the separate
//! JSON/subprocess/native-cdylib system in the root crate, whose
//! `player.enchant` event fires at the enchanting table, not on
//! every gameplay read), so [`install_bedrock`] installs the inert
//! vanilla answer — no mod changes the levels, exactly what a
//! mod-less vanilla server reads — rather than inventing a second
//! plugin dispatch on this hot read path. The dispatch sites stay
//! live: `ItemStack::all_enchantments` and
//! [`ItemStack::enchantment_level`] route through
//! `get_enchantment_level` on every gameplay read (enchant
//! effects in `enchant.rs`, trident loyalty in horizon-gameplay),
//! so a future mod/plugin surface only replaces the installed
//! callback, not the callers. Honest limit: with the Bedrock
//! callback installed the output is the stack's own levels —
//! identity for a component already satisfying the vanilla
//! `ItemEnchantments` invariants, and that component cleaned to
//! them (duplicates merged at the highest level, 0 dropped,
//! levels capped at 255, ids canonicalised) when it does not,
//! since the raw component is not guaranteed clean; no plugin
//! can currently raise or lower a level
//! through this hook, and the root crate's Bedrock enchantment
//! store (`EnchantList` in `src/gameplay.rs`, held per stack in
//! `src/inventory.rs`) is a separate system this hook does not
//! touch: reads through that store never consult this hook.
//! Curse ids canonicalise to the registry spelling
//! (`binding`/`binding_curse` -> `curse_of_binding`, likewise
//! vanishing), matching `primary_items` and the root store, so a
//! Bedrock-spelled component entry and a registry-spelled read
//! name one enchantment instead of missing/double-counting.
//!
//! Visibility (grep of `src/` + `crates/`): [`install_bedrock`]
//! is the only `pub` item — its sole production caller is server
//! start in the root crate, which ignores the result — plus the
//! `pub(crate)` dispatch pair (`get_enchantment_level`,
//! `canonical_enchantment_id`) read only by `item_data.rs`.
//! `GetEnchantmentLevel` is module-private: `install_bedrock`
//! reports refusal as `Err(())`, since the refused callback is
//! this module's own `bedrock` fn and handing it back would
//! force the type public for no caller. The vendored
//! mod-runtime surface with no production caller — `install`,
//! `bedrock`, `installed` — is module-private, so no caller
//! outside this file can reach it; a future mod/plugin surface
//! re-exports `install` deliberately rather than finding it
//! already public.
use crate::item_data::Levels;
use crate::items::ItemStack;
use std::borrow::Cow;
use std::cell::Cell;
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, RwLock};

/// The mods' answer for `stack`: `target` is the enchantment one read asks
/// for, or `None` when every one is read; `levels` is the stack's own
/// `minecraft:enchantments`. `None` when no mod changed them.
type GetEnchantmentLevel = fn(&ItemStack, Option<&str>, &[(Arc<str>, u32)]) -> Option<Levels>;

/// Which callback is installed. The Bedrock callback is the
/// executable's inert placeholder; a custom callback is a real
/// mod/plugin runtime. The distinction is what the old `OnceLock`
/// first-wins install could not express: `install_bedrock` runs on
/// the server start path, so the placeholder always landed first
/// and a mod runtime installing afterwards could never take over
/// at all — the header's "a future surface only replaces the
/// installed callback" was unreachable. Mirrors `Installed` in
/// horizon-world's `native_load_hooks`.
#[derive(Clone, Copy)]
enum Installed {
    Bedrock(GetEnchantmentLevel),
    Custom(GetEnchantmentLevel),
}

impl Installed {
    fn hook(self) -> GetEnchantmentLevel {
        match self {
            Installed::Bedrock(hook) | Installed::Custom(hook) => hook,
        }
    }
}

/// The install transition, pure so the matrix is testable without
/// touching the process-wide slot other tests share:
///
/// - nothing installed: either callback installs;
/// - Bedrock over Bedrock: the new one wins (in-process restart
///   refreshing the placeholder);
/// - Custom over Bedrock: the mod runtime supersedes the
///   placeholder;
/// - anything over Custom: refused, first custom callback wins —
///   a Bedrock reinstall on a later start must not clobber the
///   mod answer, and two mod runtimes must not fight over the slot.
fn transition(
    current: Option<Installed>,
    incoming: Installed,
) -> Result<Installed, GetEnchantmentLevel> {
    match (current, incoming) {
        (None, incoming) | (Some(Installed::Bedrock(_)), incoming) => Ok(incoming),
        (Some(Installed::Custom(_)), incoming) => Err(incoming.hook()),
    }
}

static HOOK: RwLock<Option<Installed>> = RwLock::new(None);

/// Bumped on every successful install, and only then: a refused
/// install leaves the slot (and every thread's cache of it) valid.
/// Dispatch is per gameplay enchantment read (`all_enchantments` /
/// `enchantment_level`, so enchant effects and trident loyalty on
/// the tick path), so taking the `RwLock` read side for each one
/// put an atomic read-modify-write on one shared cache line in
/// front of every tick thread, and a reader-preferring rwlock can
/// starve the install writer under continuous reads. Threads
/// instead cache the copied callback against this generation and
/// only re-read the slot when an install has actually landed
/// since. Mirrors `GENERATION` in horizon-world's
/// `native_load_hooks`, which this module's install matrix already
/// mirrors.
static GENERATION: AtomicU64 = AtomicU64::new(0);

thread_local! {
    static CACHED: Cell<Option<(u64, Option<GetEnchantmentLevel>)>> =
        const { Cell::new(None) };
}

fn install_as(incoming: Installed) -> Result<(), GetEnchantmentLevel> {
    let mut slot = HOOK.write().unwrap_or_else(|e| e.into_inner());
    *slot = Some(transition(*slot, incoming)?);
    // Release, while still holding the write lock: a dispatch that
    // observes the new generation either blocks on the read lock
    // until this install is visible in the slot, or already holds
    // a callback at least as new. A dispatch that loaded the old
    // generation may cache the new callback under it, but its next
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
    cache: &Cell<Option<(u64, Option<GetEnchantmentLevel>)>>,
    generation: u64,
    load: impl FnOnce() -> Option<GetEnchantmentLevel>,
) -> Option<GetEnchantmentLevel> {
    if let Some((cached_generation, hook)) = cache.get() {
        if cached_generation == generation {
            return hook;
        }
    }
    let hook = load();
    cache.set(Some((generation, hook)));
    hook
}

/// The installed callback, copied out from under the lock (fn
/// pointers are `Copy`) so a callback that itself reads
/// enchantments or installs cannot deadlock through the lock; it
/// sees the callback that was current when its dispatch began.
fn current() -> Option<GetEnchantmentLevel> {
    let generation = GENERATION.load(Ordering::Acquire);
    CACHED.with(|cache| {
        resolve_cached(cache, generation, || {
            HOOK.read()
                .unwrap_or_else(|e| e.into_inner())
                .map(Installed::hook)
        })
    })
}

/// Install a mod runtime's callback. Supersedes the Bedrock
/// placeholder; a second custom installation keeps the first.
/// Module-private: no production caller (no mod runtime exists
/// on the Bedrock side); retained vendored parity.
#[allow(dead_code)] // no production caller; retained parity, module-private
fn install(hook: GetEnchantmentLevel) -> Result<(), GetEnchantmentLevel> {
    install_as(Installed::Custom(hook))
}

/// The Bedrock server's callback: inert. No NeoForge mod runtime
/// exists on the Bedrock side to answer `GetEnchantmentLevelEvent`,
/// so the vanilla answer is `None` — the stack's own
/// `minecraft:enchantments` stand, which is what a mod-less
/// vanilla server reads. Mirrors `native_load_hooks::bedrock` in
/// horizon-world, whose mod callbacks are likewise inert while its
/// one vanilla-owned callback does real work; here there is no
/// vanilla-owned callback beyond the identity, and claiming one
/// would be inventing behavior vanilla does not have.
/// Module-private: reached only through [`install_bedrock`].
fn bedrock(
    _stack: &ItemStack,
    _target: Option<&str>,
    _levels: &[(Arc<str>, u32)],
) -> Option<Levels> {
    None
}

/// Install the Bedrock callback (see `bedrock`) before any
/// gameplay enchantment read. Reinstalling refreshes the
/// placeholder (in-process restart); it never clobbers a custom
/// callback a mod runtime already installed — that refusal is
/// the `Err(())`.
pub fn install_bedrock() -> Result<(), ()> {
    install_as(Installed::Bedrock(bedrock)).map_err(|_| ())
}

/// Whether a callback is installed. Before installation every
/// dispatch below is a no-op returning the stack's own levels, so
/// the executable installs at startup, before the first read that
/// could ask. Module-private: no production caller reads it;
/// retained vendored parity.
#[allow(dead_code)] // no production caller; retained parity, module-private
fn installed() -> bool {
    current().is_some()
}

thread_local! {
    /// Set while the hook runs on this thread.
    static IN_HOOK: Cell<bool> = const { Cell::new(false) };
}

/// RAII reset for [`IN_HOOK`], so a panicking hook cannot leave the
/// thread permanently barred from consulting the hook again.
struct HookGuard;

impl Drop for HookGuard {
    fn drop(&mut self) {
        IN_HOOK.with(|in_hook| in_hook.set(false));
    }
}

/// Enter the hook, or `None` when this thread is already inside it: a
/// hook that reads the stack back through `all_enchantments` /
/// `enchantment_level` would otherwise recurse until the stack blows.
/// The nested read falls back to the stack's own levels (`None` here),
/// which is also what the hook was handed.
fn enter_hook() -> Option<HookGuard> {
    IN_HOOK.with(|in_hook| {
        if in_hook.get() {
            None
        } else {
            in_hook.set(true);
            Some(HookGuard)
        }
    })
}

/// The target as the hook must see it: canonicalised like the answer ids
/// in [`normalize`] (default `minecraft` namespace), so a bare
/// `sharpness` read reaches a hook matching `minecraft:sharpness`.
/// Outer `None` = the target is no valid `Identifier`, names no
/// enchantment, and the hook is not consulted at all; inner `None` =
/// every enchantment is being read. Borrowed when the target is
/// already canonical — the common case, since `enchantment_level`
/// canonicalises before dispatching and gameplay callers pass
/// registry ids — so this hot read path allocates only for a
/// spelling that actually needs rewriting (bare, empty-namespace,
/// or a curse alias).
fn hook_target(target: Option<&str>) -> Option<Option<Cow<'_, str>>> {
    match target {
        None => Some(None),
        Some(id) if canonical_id(id) => Some(Some(Cow::Borrowed(id))),
        Some(id) => horizon_client_core::identifier::normalize_id(id)
            .filter(|canonical| !canonical.ends_with(':'))
            .map(|canonical| Some(Cow::Owned(canonical_curse(canonical)))),
    }
}

/// The registry spelling of a canonical id: the curses are the one
/// enchantment family whose Bedrock (`binding`/`vanishing`), Java
/// data (`binding_curse`/`vanishing_curse`) and Bedrock-seeded
/// registry (`curse_of_binding`/`curse_of_vanishing`) spellings
/// differ, and `primary_items`/the root store already resolve all
/// of them to the registry spelling. Without the same step here,
/// `enchantment_level("binding")` missed a component stored as
/// `minecraft:curse_of_binding` (and vice versa), `enchant` stored
/// the alias spelling reads never look up, and a component
/// carrying both spellings passed `levels_clean` and
/// double-counted in `all_enchantments`. Only the `minecraft`
/// namespace aliases; `test:binding` is a mod's own enchantment.
///
/// The registry spelling of a canonical curse-alias id, or `None`
/// when `canonical` is not an alias. The one owner of the alias
/// list: [`canonical_curse`] rewrites through it and
/// [`canonical_id`] refuses through it, so the two cannot drift
/// into disagreeing about which spellings `normalize` rewrites.
fn curse_alias(canonical: &str) -> Option<&'static str> {
    match canonical {
        "minecraft:binding" | "minecraft:binding_curse" => Some("minecraft:curse_of_binding"),
        "minecraft:vanishing" | "minecraft:vanishing_curse" => {
            Some("minecraft:curse_of_vanishing")
        }
        _ => None,
    }
}

fn canonical_curse(canonical: String) -> String {
    match curse_alias(&canonical) {
        Some(registry) => registry.to_string(),
        None => canonical,
    }
}

/// The canonical id a single-enchantment gameplay read must look up,
/// whether the hook answers or the stack's own levels stand: the same
/// canonicalisation [`hook_target`] applies before consulting the
/// hook. Without it a bare `sharpness` read reached the hook as
/// `minecraft:sharpness` but, on the inert Bedrock answer (`None`),
/// fell back to a raw `sharpness` lookup in the component and read 0
/// for a stack that carries `minecraft:sharpness`. `None` when `id`
/// is no valid `Identifier` and names no enchantment (level 0, hook
/// not consulted).
pub(crate) fn canonical_enchantment_id(id: &str) -> Option<String> {
    hook_target(Some(id)).flatten().map(Cow::into_owned)
}

pub(crate) fn get_enchantment_level(
    stack: &ItemStack,
    target: Option<&str>,
    levels: &[(Arc<str>, u32)],
) -> Option<Levels> {
    resolve(current(), stack, target, levels)
}

/// The gameplay levels for one read: the hook's answer when it
/// changes them, else the stack's own — but only once the own
/// levels satisfy the vanilla `ItemEnchantments` invariants
/// [`normalize`] enforces on a hook answer. The component itself
/// is not guaranteed clean: `read_levels` canonicalises each NBT
/// key independently, so `{sharpness: 3, minecraft:sharpness: 5}`
/// decodes to two entries for one enchantment, and
/// `set_crafting_enchantments` stores its caller's list raw.
/// Without this, the inert Bedrock answer (`None`) let a dirty
/// component through borrowed: `enchantment_level` read the
/// first duplicate only while `all_enchantments` consumers
/// iterated both and double-counted, and a 0 or >255 level
/// leaked past every vanilla invariant. A clean component stays
/// borrowed (`None`); only a dirty one pays for [`normalize`].
/// An invalid target names no enchantment and the hook is not
/// consulted, but the cleaning still applies: returning `None`
/// there handed the caller the borrowed raw component, so a
/// dirty entry spelled like the invalid target (or a duplicate,
/// 0, or >255 level beside it) leaked past the invariants
/// above on exactly the read that should have found nothing.
fn resolve(
    hook: Option<GetEnchantmentLevel>,
    stack: &ItemStack,
    target: Option<&str>,
    levels: &[(Arc<str>, u32)],
) -> Option<Levels> {
    let target = match hook_target(target) {
        Some(target) => target,
        None => {
            return (!levels_clean(levels)).then(|| normalize(levels.to_vec()));
        }
    };
    // Clean once, before consulting: the hook is handed the same
    // canonical view the target was canonicalised into, as vanilla
    // hands `GetEnchantmentLevelEvent` the already-clean
    // `ItemEnchantments` map. Handing it the raw component let a
    // hook matching `minecraft:curse_of_binding` miss a stored
    // `binding` entry, see one enchantment twice as duplicates,
    // and decide on 0/>255 levels `normalize` would never let
    // through — then add a second entry beside the one it missed.
    // A clean component is handed over borrowed, so the common
    // read still allocates nothing; a dirty one pays the
    // `normalize` the decline path below already owed, and that
    // one cleaned list serves both the consult and the fallback.
    let mut cleaned = None;
    let own: &[(Arc<str>, u32)] = if levels_clean(levels) {
        levels
    } else {
        cleaned = Some(normalize(levels.to_vec()));
        cleaned.as_deref().expect("just cleaned")
    };
    if let Some(hook) = hook {
        if let Some(answered) = consult(hook, stack, target.as_deref(), own) {
            return Some(answered);
        }
    }
    // No hook, the hook declined (or echoed the cleaned view
    // back, which `consult` reads as no change), or this read is
    // nested inside the hook (the guard in `consult`): the
    // stack's own levels stand — borrowed when already clean,
    // the cleaned list when they were not, so the dirty raw
    // component never leaks to a consumer either way.
    cleaned
}

/// Above this many entries the duplicate/unchanged scans below
/// switch from a plain quadratic pass to a hash index. Ordinary
/// enchantment lists are a handful of entries and stay
/// allocation-free, but nothing caps a component's length:
/// `read_levels` collects every key of a crafted
/// `minecraft:enchantments` compound and
/// `set_crafting_enchantments` stores its caller's list raw, so
/// a clean list of thousands of distinct ids made every gameplay
/// read pay O(n^2) string comparisons in [`levels_clean`] alone
/// before it could take the borrowed path (and a dirty one paid
/// it again in [`normalize`], on every read, since the stored
/// component stays dirty).
const HASH_SCAN_THRESHOLD: usize = 32;

/// Whether `levels` already satisfies every invariant
/// [`normalize`] enforces: levels in `1..=255`, ids already
/// canonical (`ns:path`, vanilla `Identifier` characters, no
/// empty part, no `..` namespace — the forms `normalize_id`
/// would rewrite or refuse), and no duplicate id. Checked
/// without allocating for ordinary lists; see
/// [`HASH_SCAN_THRESHOLD`] for the long-list path.
fn levels_clean(levels: &[(Arc<str>, u32)]) -> bool {
    // The hash index is built only once the first
    // `HASH_SCAN_THRESHOLD + 1` entries have passed linearly and
    // more remain: sizing it to the full list up front made a
    // long list that is dirty near its head (a 0 level, a
    // non-canonical id, an early duplicate) pay a list-sized
    // allocation on every gameplay read just to answer `false`
    // at that head entry, since the stored component stays
    // dirty. A list that passes the prefix builds the same
    // index the up-front version built, seeded with the prefix.
    let mut seen: Option<HashSet<&str>> = None;
    for (i, (id, level)) in levels.iter().enumerate() {
        if !(1..=255).contains(level) || !canonical_id(id) {
            return false;
        }
        match &mut seen {
            Some(seen) => {
                if !seen.insert(&**id) {
                    return false;
                }
            }
            None => {
                if levels[..i].iter().any(|(seen, _)| seen == id) {
                    return false;
                }
                if i == HASH_SCAN_THRESHOLD && i + 1 < levels.len() {
                    let mut set = HashSet::with_capacity(levels.len());
                    set.extend(levels[..=i].iter().map(|(seen, _)| &**seen));
                    seen = Some(set);
                }
            }
        }
    }
    true
}

/// Whether `id` is already the canonical form `normalize_id`
/// returns for it: an explicit non-empty namespace and a
/// non-empty path, exactly as written. The charset/`..` verdict
/// is the identifier owner's (`borrowed_parse_parts`, no
/// allocation) — the local charset copy that lived here is
/// deleted, so this scan cannot drift from `normalize_id`.
/// Anything else (bare path, empty namespace, uppercase, a
/// second `:`) is rewritten or refused there, so it is not
/// clean here.
///
/// Length equality is the explicit-namespace proof, as in the
/// owner's `parse_or_keep`: the parts of an explicit
/// `namespace:path` reconstruct the input exactly, while a
/// defaulted namespace (`sharpness`, `:sharpness`) is returned
/// as `minecraft`, so `namespace + ':' + path` is strictly
/// longer than the input and can never compare equal. This
/// replaces a `split_once` pre-scan plus a tuple equality that
/// re-compared both parts byte for byte — the namespace was
/// scanned three times and the path twice on every entry of
/// every gameplay read (`levels_clean`, `hook_target`,
/// `normalize`); now the owner's one pass is the only scan.
fn canonical_id(id: &str) -> bool {
    // A curse alias spelling is rewritten by `normalize`, so it is
    // not clean even though it is a well-formed canonical id.
    if curse_alias(id).is_some() {
        return false;
    }
    match horizon_core::identifier::Identifier::borrowed_parse_parts(id) {
        Some((namespace, path)) => {
            !namespace.is_empty()
                && !path.is_empty()
                && id.len() == namespace.len() + 1 + path.len()
        }
        None => false,
    }
}

/// The hook consult with the hook given and `target` already
/// canonicalised by [`hook_target`] in [`resolve`], so the path
/// is testable without installing into the process-wide
/// [`HOOK`] (which would leak a fake mod answer into every
/// other test in the crate) and the target is canonicalised
/// once per read, not once per layer.
fn consult(
    hook: GetEnchantmentLevel,
    stack: &ItemStack,
    target: Option<&str>,
    levels: &[(Arc<str>, u32)],
) -> Option<Levels> {
    let _guard = enter_hook()?;
    let answered = hook(stack, target, levels)?;
    let normalized = normalize(answered);
    // A mod answer that leaves the stack's own levels untouched is no
    // change: keep the borrowed fast path in `all_enchantments`.
    // `ItemEnchantments` is a map, so order is not part of the
    // answer: the same entries in a different order (a runtime
    // rebuilding the map from a hash map, say) still leave the
    // levels untouched, and slice equality read that as a change
    // and paid the owned path on every read. `normalized` is
    // duplicate-free, so equal length plus every entry present in
    // `levels` is exact set equality — two distinct entries cannot
    // both match the one slot.
    let unchanged = normalized.len() == levels.len()
        && if normalized.len() > HASH_SCAN_THRESHOLD {
            let own: HashSet<(&str, u32)> =
                levels.iter().map(|(id, level)| (&**id, *level)).collect();
            normalized
                .iter()
                .all(|(id, level)| own.contains(&(&**id, *level)))
        } else {
            normalized.iter().all(|entry| levels.contains(entry))
        };
    (!unchanged).then_some(normalized)
}

/// Vanilla `ItemEnchantments` is a map of id to a level in `1..=255`
/// (`Mutable.upgrade` caps at 255 and ignores 0), but a hook answer is a
/// plain list. Without this, a duplicated id would be read first-only by
/// `enchantment_level` yet iterated twice by `all_enchantments` consumers
/// (double-counting in `enchant.rs`), and a 0 or >255 level would leak
/// past every vanilla invariant. Keep the highest level per id, matching
/// `upgrade`, preserving first-seen order.
///
/// Ids are `Identifier`s, so they are canonicalized first (default
/// `minecraft` namespace, as `read_levels` does for the component): a
/// bare `sharpness` answer would otherwise never match an
/// `enchantment_level("minecraft:sharpness")` read, and beside the
/// namespaced form it would double-count as a second enchantment. An id
/// `Identifier.CODEC` would reject (bad characters, empty path) names no
/// enchantment and is dropped, like a 0 level.
///
/// An already-canonical id ([`canonical_id`]: explicit namespace,
/// owner-validated, no curse alias) is its own canonicalisation, so
/// its `Arc` is reused as-is: a dirty component stays dirty in
/// storage, so every gameplay read re-normalises it, and rebuilding
/// an `Identifier` plus a `String` per clean entry of that list was
/// pure allocation on the read path. Only a spelling that actually
/// needs rewriting (bare, empty-namespace, curse alias) pays for
/// `normalize_id`, exactly as [`hook_target`] borrows its target.
fn normalize(answered: Levels) -> Levels {
    let input_len = answered.len();
    // The output Vec is likewise not sized to the input up front:
    // a long list that is almost entirely dropped (0 levels,
    // invalid ids) paid an input-sized allocation (24 bytes per
    // entry) on every gameplay read — a dirty component is
    // re-normalised per read — to hold a handful of survivors.
    // Ordinary lists keep their exact capacity; a longer merge
    // grows the Vec only as survivors actually land, amortised
    // exactly like the deferred hash index below.
    let mut out: Levels = Vec::with_capacity(input_len.min(HASH_SCAN_THRESHOLD + 1));
    // Long lists merge through a hash index (id -> slot in `out`,
    // so first-seen order is preserved exactly as the linear scan
    // preserves it); ordinary lists keep the allocation-free scan.
    // The index is built only once more than `HASH_SCAN_THRESHOLD`
    // entries have actually reached the merge and input remains:
    // sizing it to the input up front made a long list that is
    // almost entirely dropped (0 levels, invalid ids) pay a
    // list-sized hash allocation on every gameplay read — a dirty
    // component is re-normalised per read — to merge a handful of
    // survivors the linear scan handles. Past the threshold the
    // same index is built, seeded from `out`, so a genuinely long
    // merge keeps the hash path and its first-seen order.
    let mut index: Option<HashMap<Arc<str>, usize>> = None;
    let mut merges = 0usize;
    for (position, (id, level)) in answered.into_iter().enumerate() {
        let level = level.min(255);
        if level == 0 {
            continue;
        }
        let id = if canonical_id(&id) {
            id
        } else {
            let Some(canonical) = horizon_client_core::identifier::normalize_id(&id)
                .map(canonical_curse)
            else {
                continue;
            };
            // Belt and braces: the identifier owner already refuses an empty
            // path (`""`, `"minecraft:"`), as the codec does; keep the guard
            // so a future owner change cannot leak `minecraft:` downstream.
            if canonical.ends_with(':') {
                continue;
            }
            if canonical == &*id {
                id
            } else {
                Arc::from(canonical)
            }
        };
        merges += 1;
        if index.is_none() && merges > HASH_SCAN_THRESHOLD && position + 1 < input_len {
            let mut built = HashMap::with_capacity(input_len);
            built.extend(
                out.iter()
                    .enumerate()
                    .map(|(slot, (seen, _))| (seen.clone(), slot)),
            );
            index = Some(built);
        }
        match &mut index {
            Some(index) => match index.get(&*id) {
                Some(&slot) => out[slot].1 = out[slot].1.max(level),
                None => {
                    index.insert(id.clone(), out.len());
                    out.push((id, level));
                }
            },
            None => match out.iter_mut().find(|(seen, _)| *seen == id) {
                Some((_, kept)) => *kept = (*kept).max(level),
                None => out.push((id, level)),
            },
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::{
        bedrock, canonical_enchantment_id, canonical_id, consult, curse_alias, enter_hook,
        hook_target, levels_clean, normalize, resolve, resolve_cached, transition,
        GetEnchantmentLevel, Installed, HASH_SCAN_THRESHOLD,
    };
    use crate::item_data::Levels;
    use crate::items::ItemStack;
    use std::sync::Arc;

    #[test]
    fn install_transition_lets_a_mod_runtime_supersede_the_placeholder() {
        fn custom(_: &ItemStack, _: Option<&str>, _: &[(Arc<str>, u32)]) -> Option<Levels> {
            Some(Vec::new())
        }
        fn other(_: &ItemStack, _: Option<&str>, _: &[(Arc<str>, u32)]) -> Option<Levels> {
            None
        }
        let hook_of = |installed: Installed| installed.hook() as usize;
        // Empty slot: either installs.
        assert_eq!(
            hook_of(transition(None, Installed::Bedrock(bedrock)).unwrap()),
            bedrock as GetEnchantmentLevel as usize
        );
        assert_eq!(
            hook_of(transition(None, Installed::Custom(custom)).unwrap()),
            custom as GetEnchantmentLevel as usize
        );
        // The start path installs the Bedrock placeholder first; a
        // mod runtime after it must still take over (the old
        // OnceLock refused it for the life of the process), and a
        // Bedrock reinstall refreshes the placeholder.
        let placeholder = transition(None, Installed::Bedrock(bedrock)).unwrap();
        assert_eq!(
            hook_of(transition(Some(placeholder), Installed::Custom(custom)).unwrap()),
            custom as GetEnchantmentLevel as usize
        );
        assert!(transition(Some(placeholder), Installed::Bedrock(bedrock)).is_ok());
        // Nothing clobbers an installed custom callback: neither a
        // Bedrock reinstall on a later start nor a second runtime,
        // and the refused callback is handed back.
        let installed_custom = transition(Some(placeholder), Installed::Custom(custom)).unwrap();
        assert_eq!(
            transition(Some(installed_custom), Installed::Bedrock(bedrock))
                .err()
                .map(|hook| hook as usize),
            Some(bedrock as GetEnchantmentLevel as usize)
        );
        assert_eq!(
            transition(Some(installed_custom), Installed::Custom(other))
                .err()
                .map(|hook| hook as usize),
            Some(other as GetEnchantmentLevel as usize)
        );
    }

    #[test]
    fn dispatch_cache_reloads_only_when_generation_moves() {
        // The per-thread dispatch cache: a matching generation
        // answers without re-reading the slot — including a cached
        // "nothing installed" — and the generation bump of a landed
        // install is what makes the next read pick the new callback
        // up instead of dispatching to the stale one (or to nothing)
        // for the rest of the thread's life. Before this cache every
        // gameplay read took the `RwLock` read side.
        fn custom(_: &ItemStack, _: Option<&str>, _: &[(Arc<str>, u32)]) -> Option<Levels> {
            Some(Vec::new())
        }
        let cache = std::cell::Cell::new(None);
        let loads = std::cell::Cell::new(0u32);
        let load = |hook: Option<GetEnchantmentLevel>| {
            loads.set(loads.get() + 1);
            hook
        };
        let identity = |hook: Option<GetEnchantmentLevel>| hook.map(|hook| hook as usize);

        // Before any install the empty slot caches too.
        assert_eq!(identity(resolve_cached(&cache, 0, || load(None))), None);
        assert_eq!(
            identity(resolve_cached(&cache, 0, || {
                panic!("same generation must not re-read the slot")
            })),
            None
        );
        // A landed install bumps the generation: the new callback
        // answers, then caches under the new generation.
        assert_eq!(
            identity(resolve_cached(&cache, 1, || load(Some(bedrock)))),
            Some(bedrock as GetEnchantmentLevel as usize)
        );
        assert_eq!(
            identity(resolve_cached(&cache, 1, || {
                panic!("same generation must not re-read the slot")
            })),
            Some(bedrock as GetEnchantmentLevel as usize)
        );
        // A superseding install moves it again, and the new
        // callback — not the cached placeholder — answers.
        assert_eq!(
            identity(resolve_cached(&cache, 2, || load(Some(custom)))),
            Some(custom as GetEnchantmentLevel as usize)
        );
        assert_eq!(loads.get(), 3);
    }

    #[test]
    fn hook_guard_refuses_nesting_and_resets_on_drop_and_panic() {
        let outer = enter_hook().expect("first entry");
        assert!(enter_hook().is_none(), "nested entry must fall back");
        drop(outer);
        assert!(enter_hook().is_some(), "entry after drop");

        let panicked = std::panic::catch_unwind(|| {
            let _guard = enter_hook().expect("entry before panic");
            panic!("hook blew up");
        });
        assert!(panicked.is_err());
        assert!(enter_hook().is_some(), "guard resets while unwinding");
    }

    #[test]
    fn hook_target_canonicalizes_and_refuses_invalid_ids() {
        assert_eq!(hook_target(None), Some(None));
        assert_eq!(
            hook_target(Some("sharpness")).flatten().as_deref(),
            Some("minecraft:sharpness")
        );
        assert_eq!(
            hook_target(Some("example:custom")).flatten().as_deref(),
            Some("example:custom")
        );
        // Already-canonical targets borrow (no allocation on the hot
        // read path); spellings needing a rewrite own.
        assert!(matches!(
            hook_target(Some("minecraft:sharpness")),
            Some(Some(std::borrow::Cow::Borrowed("minecraft:sharpness")))
        ));
        assert!(matches!(
            hook_target(Some("sharpness")),
            Some(Some(std::borrow::Cow::Owned(_)))
        ));
        assert!(matches!(
            hook_target(Some("minecraft:binding")),
            Some(Some(std::borrow::Cow::Owned(ref id))) if id == "minecraft:curse_of_binding"
        ));
        // No such Identifier: the hook is not consulted.
        assert_eq!(hook_target(Some("")), None);
        assert_eq!(hook_target(Some("minecraft:")), None);
        assert_eq!(hook_target(Some("Sharpness")), None);
    }

    #[test]
    fn canonical_enchantment_id_matches_the_hook_target() {
        // The caller's fallback lookup and the hook must agree on the
        // id, or a bare read misses the component on the inert
        // Bedrock answer.
        assert_eq!(
            canonical_enchantment_id("sharpness").as_deref(),
            Some("minecraft:sharpness")
        );
        assert_eq!(
            canonical_enchantment_id("minecraft:sharpness").as_deref(),
            Some("minecraft:sharpness")
        );
        assert_eq!(
            canonical_enchantment_id("example:custom").as_deref(),
            Some("example:custom")
        );
        // Curse spellings resolve to the registry id, as in
        // `primary_items` and the root store.
        for alias in ["binding", "binding_curse", "minecraft:binding"] {
            assert_eq!(
                canonical_enchantment_id(alias).as_deref(),
                Some("minecraft:curse_of_binding"),
                "{alias}"
            );
        }
        assert_eq!(
            canonical_enchantment_id("vanishing").as_deref(),
            Some("minecraft:curse_of_vanishing")
        );
        // A foreign namespace is a mod's own enchantment.
        assert_eq!(
            canonical_enchantment_id("test:binding").as_deref(),
            Some("test:binding")
        );
        assert_eq!(canonical_enchantment_id(""), None);
        assert_eq!(canonical_enchantment_id("minecraft:"), None);
        assert_eq!(canonical_enchantment_id("Sharpness"), None);
    }

    #[test]
    fn canonical_id_is_exactly_the_normalize_id_fixed_point_minus_curse_aliases() {
        // `canonical_id` decides the borrowed fast paths
        // (`levels_clean`, `hook_target`, `normalize`'s Arc
        // reuse), so it must accept exactly the ids
        // `normalize_id` returns unchanged — no more (a dirty
        // spelling would leak borrowed), no fewer (a clean entry
        // would pay a rewrite per read) — except the curse
        // aliases `normalize` rewrites past `normalize_id` to
        // the registry spelling. The length-equality
        // explicit-namespace proof is pinned against that
        // reference over every short spelling of an alphabet
        // covering the separator, the namespace-only `/`
        // refusal, dots (the lone `..` namespace), an invalid
        // uppercase byte and the remaining path bytes, plus
        // namespace x path combinations the short spellings
        // cannot reach (`minecraft` itself, the curse family).
        let reference = |id: &str| {
            curse_alias(id).is_none()
                && horizon_client_core::identifier::normalize_id(id).as_deref() == Some(id)
        };
        const ALPHABET: &[u8] = b"a:/.A_-0";
        for len in 0..=4usize {
            for mut code in 0..ALPHABET.len().pow(len as u32) {
                let mut id = String::with_capacity(len);
                for _ in 0..len {
                    id.push(ALPHABET[code % ALPHABET.len()] as char);
                    code /= ALPHABET.len();
                }
                assert_eq!(canonical_id(&id), reference(&id), "{id:?}");
            }
        }
        for namespace in ["", "minecraft", "example", "..", "a/b", "A", "minecraftx", "."] {
            for path in [
                "",
                "sharpness",
                "binding",
                "binding_curse",
                "curse_of_binding",
                "vanishing",
                "curse_of_vanishing",
                "a/b",
                "..",
                "Sharpness",
                "a:b",
                "minecraft",
            ] {
                for id in [format!("{namespace}:{path}"), path.to_string(), format!(":{path}")] {
                    assert_eq!(canonical_id(&id), reference(&id), "{id:?}");
                }
            }
        }
        // The verdicts the fast paths rely on, spelled out.
        assert!(canonical_id("minecraft:sharpness"));
        assert!(canonical_id("example:custom/path-1"));
        assert!(canonical_id("minecraft:curse_of_binding"));
        assert!(!canonical_id("sharpness"));
        assert!(!canonical_id(":sharpness"));
        assert!(!canonical_id("minecraft:binding"));
        assert!(!canonical_id("minecraft"));
        assert!(!canonical_id(""));
    }

    fn levels(pairs: &[(&str, u32)]) -> Vec<(Arc<str>, u32)> {
        pairs.iter().map(|(id, l)| (Arc::from(*id), *l)).collect()
    }

    #[test]
    fn normalize_dedupes_caps_and_drops_zero() {
        let out = normalize(levels(&[
            ("minecraft:sharpness", 3),
            ("minecraft:unbreaking", 0),
            ("minecraft:sharpness", 5),
            ("minecraft:fortune", 300),
            ("minecraft:sharpness", 2),
        ]));
        assert_eq!(
            out,
            levels(&[("minecraft:sharpness", 5), ("minecraft:fortune", 255)])
        );
    }

    #[test]
    fn normalize_canonicalizes_ids_and_drops_invalid_ones() {
        // Bare and empty-namespace forms are the same enchantment as the
        // namespaced one: one entry at the highest level, not three.
        let out = normalize(levels(&[
            ("sharpness", 3),
            ("minecraft:sharpness", 5),
            (":sharpness", 2),
            ("example:custom", 1),
            // No such Identifier: dropped, not leaked to consumers.
            ("", 4),
            ("minecraft:", 4),
            ("Sharpness", 4),
            ("minecraft:sharp ness", 4),
            ("a:b:c", 4),
        ]));
        assert_eq!(
            out,
            levels(&[("minecraft:sharpness", 5), ("example:custom", 1)])
        );
    }

    #[test]
    fn normalize_keeps_a_clean_answer_unchanged() {
        let clean = levels(&[("minecraft:sharpness", 3)]);
        assert_eq!(normalize(clean.clone()), clean);
        assert!(normalize(Vec::new()).is_empty());
    }

    #[test]
    fn normalize_reuses_canonical_ids_and_rewrites_only_aliases() {
        // A dirty list is re-normalised on every gameplay read (the
        // component in storage stays dirty), so its clean entries
        // must keep their `Arc` instead of paying an `Identifier`
        // rebuild plus a fresh allocation each read; only spellings
        // needing a rewrite get a new id.
        let sharpness: Arc<str> = Arc::from("minecraft:sharpness");
        let custom: Arc<str> = Arc::from("example:custom/path-1");
        let out = normalize(vec![
            (sharpness.clone(), 3),
            (Arc::from("binding"), 1),
            (custom.clone(), 255),
            (sharpness.clone(), 5),
        ]);
        assert_eq!(
            out,
            levels(&[
                ("minecraft:sharpness", 5),
                ("minecraft:curse_of_binding", 1),
                ("example:custom/path-1", 255),
            ])
        );
        assert!(Arc::ptr_eq(&out[0].0, &sharpness), "canonical id reused");
        assert!(Arc::ptr_eq(&out[2].0, &custom), "canonical id reused");
    }

    #[test]
    fn consult_recovers_after_a_panicking_hook() {
        fn explode(_: &ItemStack, _: Option<&str>, _: &[(Arc<str>, u32)]) -> Option<Levels> {
            panic!("mod hook blew up")
        }
        fn raise(_: &ItemStack, _: Option<&str>, _: &[(Arc<str>, u32)]) -> Option<Levels> {
            Some(levels(&[("minecraft:sharpness", 5)]))
        }
        let own = levels(&[("minecraft:sharpness", 3)]);
        let panicked = std::panic::catch_unwind(|| consult(explode, &sword(), None, &own));
        assert!(panicked.is_err());
        // The guard reset while unwinding through the real dispatch:
        // this thread is not permanently barred from the hook, and a
        // later read still gets the mod answer.
        assert_eq!(
            consult(raise, &sword(), None, &own),
            Some(levels(&[("minecraft:sharpness", 5)]))
        );
    }

    fn sword() -> ItemStack {
        ItemStack::new("minecraft:diamond_sword", 1)
    }

    #[test]
    fn consult_returns_the_normalized_mod_answer() {
        fn raise(_: &ItemStack, target: Option<&str>, _: &[(Arc<str>, u32)]) -> Option<Levels> {
            // A bare read reaches the hook canonicalised.
            assert_eq!(target, Some("minecraft:sharpness"));
            Some(levels(&[("sharpness", 5), ("minecraft:sharpness", 3)]))
        }
        let own = levels(&[("minecraft:sharpness", 3)]);
        assert_eq!(
            resolve(Some(raise), &sword(), Some("sharpness"), &own),
            Some(levels(&[("minecraft:sharpness", 5)]))
        );
    }

    #[test]
    fn consult_is_none_when_the_mod_declines_or_changes_nothing() {
        fn decline(_: &ItemStack, _: Option<&str>, _: &[(Arc<str>, u32)]) -> Option<Levels> {
            None
        }
        fn echo(_: &ItemStack, _: Option<&str>, own: &[(Arc<str>, u32)]) -> Option<Levels> {
            Some(own.to_vec())
        }
        fn echo_reversed(
            _: &ItemStack,
            _: Option<&str>,
            own: &[(Arc<str>, u32)],
        ) -> Option<Levels> {
            Some(own.iter().rev().cloned().collect())
        }
        let own = levels(&[
            ("minecraft:sharpness", 3),
            ("minecraft:unbreaking", 2),
            ("minecraft:fortune", 1),
        ]);
        assert_eq!(consult(decline, &sword(), None, &own), None);
        // Unchanged answer: `None`, so `all_enchantments` stays borrowed.
        assert_eq!(consult(echo, &sword(), None, &own), None);
        // The same map in a different order is still unchanged:
        // order is not part of an `ItemEnchantments` answer.
        assert_eq!(consult(echo_reversed, &sword(), None, &own), None);
        // ...but a reordered answer that also changes a level is a
        // change, not swallowed by the order-insensitive check.
        fn reversed_and_raised(
            _: &ItemStack,
            _: Option<&str>,
            own: &[(Arc<str>, u32)],
        ) -> Option<Levels> {
            let mut answered: Levels = own.iter().rev().cloned().collect();
            answered[0].1 += 1;
            Some(answered)
        }
        assert_eq!(
            consult(reversed_and_raised, &sword(), None, &own),
            Some(levels(&[
                ("minecraft:fortune", 2),
                ("minecraft:unbreaking", 2),
                ("minecraft:sharpness", 3),
            ]))
        );
    }

    #[test]
    fn bedrock_callback_is_the_inert_vanilla_answer() {
        // No mod runtime on the Bedrock side: the installed
        // callback never changes the stack's own levels, for a
        // single-target read or an all-enchantments read, so
        // `all_enchantments` stays on its borrowed fast path and
        // `enchantment_level` reads the component itself.
        let own = levels(&[("minecraft:sharpness", 3)]);
        assert_eq!(bedrock(&sword(), Some("minecraft:sharpness"), &own), None);
        assert_eq!(bedrock(&sword(), None, &own), None);
        assert_eq!(resolve(Some(bedrock), &sword(), Some("sharpness"), &own), None);
        assert_eq!(consult(bedrock, &sword(), None, &own), None);
        assert_eq!(consult(bedrock, &sword(), None, &[]), None);
    }

    #[test]
    fn resolve_never_calls_the_hook_for_an_invalid_target() {
        fn unreachable_hook(
            _: &ItemStack,
            _: Option<&str>,
            _: &[(Arc<str>, u32)],
        ) -> Option<Levels> {
            panic!("hook consulted for a target that names no enchantment")
        }
        let hook: GetEnchantmentLevel = unreachable_hook;
        assert_eq!(resolve(Some(hook), &sword(), Some("Sharpness"), &[]), None);
        assert_eq!(resolve(Some(hook), &sword(), Some(""), &[]), None);
        // The invalid-target refusal must not bypass the dirty
        // cleaning either: `None` means the caller falls back to
        // the borrowed component, so a raw entry spelled like the
        // invalid target (and a >255 duplicate beside it) leaked
        // to that fallback. A clean component stays borrowed.
        let dirty = levels(&[("Sharpness", 4), ("sharpness", 300)]);
        assert_eq!(
            resolve(Some(hook), &sword(), Some("Sharpness"), &dirty),
            Some(levels(&[("minecraft:sharpness", 255)]))
        );
        let clean = levels(&[("minecraft:sharpness", 3)]);
        assert_eq!(resolve(Some(hook), &sword(), Some("Sharpness"), &clean), None);
    }

    #[test]
    fn consult_refuses_a_hook_that_reads_back_through_the_hook() {
        fn reenter(
            stack: &ItemStack,
            _: Option<&str>,
            own: &[(Arc<str>, u32)],
        ) -> Option<Levels> {
            // The nested consult falls back instead of recursing.
            assert_eq!(consult(reenter, stack, None, own), None);
            Some(levels(&[("minecraft:sharpness", 5)]))
        }
        let own = levels(&[("minecraft:sharpness", 3)]);
        assert_eq!(
            consult(reenter, &sword(), None, &own),
            Some(levels(&[("minecraft:sharpness", 5)]))
        );
        // The guard reset: a later consult on this thread still runs.
        assert_eq!(
            consult(reenter, &sword(), None, &own),
            Some(levels(&[("minecraft:sharpness", 5)]))
        );
    }

    #[test]
    fn resolve_cleans_a_dirty_component_when_the_hook_declines() {
        // `read_levels` canonicalises each NBT key on its own, so
        // `{sharpness: 3, minecraft:sharpness: 5}` decodes to a
        // duplicate; with the inert Bedrock answer the duplicate
        // used to reach gameplay borrowed and double-count.
        let dirty = levels(&[
            ("minecraft:sharpness", 3),
            ("minecraft:sharpness", 5),
            ("minecraft:unbreaking", 0),
            ("minecraft:fortune", 300),
            ("Sharpness", 4),
        ]);
        let cleaned = levels(&[
            ("minecraft:sharpness", 5),
            ("minecraft:fortune", 255),
        ]);
        assert_eq!(
            resolve(Some(bedrock), &sword(), None, &dirty),
            Some(cleaned.clone())
        );
        // No hook installed yet: same cleaning, same answer.
        assert_eq!(resolve(None, &sword(), None, &dirty), Some(cleaned));
        // A bare-id component entry is canonicalised, not dropped,
        // so a namespaced read finds it.
        assert_eq!(
            resolve(Some(bedrock), &sword(), Some("sharpness"), &levels(&[("sharpness", 3)])),
            Some(levels(&[("minecraft:sharpness", 3)]))
        );
    }

    #[test]
    fn resolve_hands_the_hook_the_cleaned_levels() {
        // The target reaches the hook canonicalised, so the levels
        // must too: a hook matching the registry curse id used to
        // be handed the raw `binding` alias (and its duplicate,
        // a >255 level, and a 0), miss the entry it was asked
        // about, and decide on levels `normalize` never allows.
        fn inspect(
            _: &ItemStack,
            target: Option<&str>,
            own: &[(Arc<str>, u32)],
        ) -> Option<Levels> {
            assert_eq!(target, Some("minecraft:curse_of_binding"));
            assert_eq!(
                own,
                levels(&[
                    ("minecraft:curse_of_binding", 1),
                    ("minecraft:sharpness", 255),
                ])
                .as_slice()
            );
            None
        }
        fn echo(_: &ItemStack, _: Option<&str>, own: &[(Arc<str>, u32)]) -> Option<Levels> {
            Some(own.to_vec())
        }
        let dirty = levels(&[
            ("binding", 1),
            ("minecraft:curse_of_binding", 1),
            ("sharpness", 300),
            ("minecraft:unbreaking", 0),
        ]);
        let cleaned = levels(&[
            ("minecraft:curse_of_binding", 1),
            ("minecraft:sharpness", 255),
        ]);
        // Declining leaves the cleaned list standing, not the raw
        // dirty component.
        assert_eq!(
            resolve(Some(inspect), &sword(), Some("binding"), &dirty),
            Some(cleaned.clone())
        );
        // Echoing the cleaned view is no change beyond the
        // cleaning itself: still `Some(cleaned)`, never the
        // borrowed dirty component.
        assert_eq!(
            resolve(Some(echo), &sword(), None, &dirty),
            Some(cleaned)
        );
    }

    #[test]
    fn resolve_keeps_a_clean_component_borrowed() {
        let clean = levels(&[
            ("minecraft:sharpness", 3),
            ("example:custom/path-1", 255),
        ]);
        assert!(levels_clean(&clean));
        assert_eq!(resolve(Some(bedrock), &sword(), None, &clean), None);
        assert_eq!(resolve(None, &sword(), None, &clean), None);
        assert_eq!(resolve(None, &sword(), None, &[]), None);
        // The cheap scan must refuse everything `normalize` would
        // rewrite or drop, or the borrowed path leaks it.
        for dirty in [
            levels(&[("sharpness", 3)]),
            levels(&[(":sharpness", 3)]),
            levels(&[("minecraft:", 3)]),
            levels(&[("..:sharpness", 3)]),
            levels(&[("a:b:c", 3)]),
            levels(&[("minecraft:sharp ness", 3)]),
            levels(&[("minecraft:sharpness", 0)]),
            levels(&[("minecraft:sharpness", 256)]),
            levels(&[("minecraft:sharpness", 3), ("minecraft:sharpness", 3)]),
            // Curse alias spellings: rewritten to the registry id,
            // and both spellings of one curse merge to one entry.
            levels(&[("minecraft:binding", 1)]),
            levels(&[
                ("minecraft:binding", 1),
                ("minecraft:curse_of_binding", 1),
            ]),
        ] {
            assert!(!levels_clean(&dirty), "{dirty:?} must not read clean");
            assert_eq!(
                resolve(None, &sword(), None, &dirty),
                Some(normalize(dirty.clone())),
                "{dirty:?} must resolve to its normalization"
            );
        }
    }

    #[test]
    fn long_lists_take_the_hash_scan_without_changing_the_answer() {
        // Past HASH_SCAN_THRESHOLD the duplicate/merge/unchanged
        // scans switch to a hash index so a crafted component
        // with thousands of entries cannot make every gameplay
        // read quadratic; the answers must be exactly the ones
        // the linear scans give.
        let clean: Levels = (0..64)
            .map(|i| (Arc::from(format!("minecraft:e{i}")), 1 + i % 5))
            .collect();
        assert!(levels_clean(&clean));
        assert_eq!(resolve(Some(bedrock), &sword(), None, &clean), None);
        // A duplicate hiding at the end of a long list is still
        // dirty, and merging keeps the highest level at the
        // first-seen slot.
        let mut dirty = clean.clone();
        dirty.push((Arc::from("minecraft:e0"), 255));
        dirty.push((Arc::from("binding"), 1));
        assert!(!levels_clean(&dirty));
        let merged = normalize(dirty);
        assert_eq!(merged.len(), 65);
        assert_eq!(merged[0], (Arc::from("minecraft:e0"), 255));
        assert_eq!(
            merged[64],
            (Arc::from("minecraft:curse_of_binding"), 1)
        );
        // The unchanged check on a long answer: an echo in any
        // order is no change, one raised level is.
        fn echo_reversed(
            _: &ItemStack,
            _: Option<&str>,
            own: &[(Arc<str>, u32)],
        ) -> Option<Levels> {
            Some(own.iter().rev().cloned().collect())
        }
        assert_eq!(consult(echo_reversed, &sword(), None, &clean), None);
        fn reversed_and_raised(
            _: &ItemStack,
            _: Option<&str>,
            own: &[(Arc<str>, u32)],
        ) -> Option<Levels> {
            let mut answered: Levels = own.iter().rev().cloned().collect();
            answered[0].1 += 1;
            Some(answered)
        }
        let raised = consult(reversed_and_raised, &sword(), None, &clean)
            .expect("one raised level is a change");
        assert_eq!(raised.len(), clean.len());
        assert_eq!(raised[0].1, clean[clean.len() - 1].1 + 1);
    }

    #[test]
    fn long_mostly_dropped_lists_merge_without_the_hash_index() {
        // The hash index is deferred until enough entries reach
        // the merge, so a long list that is almost entirely
        // dropped (0 levels, invalid ids) merges its handful of
        // survivors through the linear scan; the answer — highest
        // level per id, first-seen order, aliases canonicalised —
        // must be exactly the one the indexed merge gives. The
        // same deferral in `levels_clean` answers a long list
        // that is dirty near its head without the index, while a
        // duplicate past the threshold is still caught by it.
        let mut answered: Levels = (0..128)
            .map(|i| (Arc::from(format!("minecraft:e{i}")), 0))
            .collect();
        answered.push((Arc::from("Sharpness"), 4));
        answered.push((Arc::from("sharpness"), 3));
        answered.push((Arc::from("binding"), 1));
        answered.push((Arc::from("minecraft:sharpness"), 5));
        let merged = normalize(answered);
        assert_eq!(
            merged,
            levels(&[
                ("minecraft:sharpness", 5),
                ("minecraft:curse_of_binding", 1),
            ])
        );
        // The output Vec must not be sized to the 132-entry input
        // either: two survivors in an input-sized allocation was
        // paid on every read of a dirty component. It starts at
        // the scan threshold and grows only with survivors.
        assert!(
            merged.capacity() <= HASH_SCAN_THRESHOLD + 1,
            "capacity {} sized to the dropped input",
            merged.capacity()
        );

        let mut dirty_head: Levels = (0..64)
            .map(|i| (Arc::from(format!("minecraft:e{i}")), 1))
            .collect();
        dirty_head[2].1 = 0;
        assert!(!levels_clean(&dirty_head));
        let mut duplicate_tail: Levels = (0..64)
            .map(|i| (Arc::from(format!("minecraft:e{i}")), 1))
            .collect();
        duplicate_tail.push((Arc::from("minecraft:e40"), 1));
        assert!(!levels_clean(&duplicate_tail));
    }
}
