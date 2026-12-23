//! Bedrock status: this trait IS implemented
//! by the Bedrock server (`BedrockHorizonLevel` in
//! `src/entities.rs`) and runs in production through its three
//! entry defaults, each delegating to the copied `piglins::*`
//! body of the same name: ground pickup via `mob_loot_pickup`
//! -> `horizon_mob_loot_tick` -> `PiglinLevel::piglin_pickups`
//! every tick step with items, hand-over via
//! `PiglinLevel::give_piglin` in `interact_mob`, and admire
//! finish via `PiglinLevel::finish_admiring` in
//! `mob_ai_inner`. Every other method bar two is likewise
//! reached in production, called by those copied bodies on
//! the bridge level (the bridge overrides none of them; it
//! supplies only the four required facts). The exceptions
//! are the id-only queries `item_blocks_attacks` and
//! `piglin_slot`: the copied finish/equip paths ask the
//! actual stack instead (its own components beat the
//! catalog item's), so those two defaults are seam surface
//! mirroring Horizon's `Game` methods, with no production
//! caller — kept, not wired, and not claimed live. So
//! `BH_NO_HORIZON_GAMEPLAY=1`
//! changes none of the three paths, and the old local
//! duplicates (inline hand gate, `mob_hostile` finish/throw
//! cores) are deleted,
//! leaving the copied code the single owner in every build —
//! no fallback core is kept. Output effect is
//! picked-up/admired/bartered stacks synced back through
//! `apply_back` events.
//!
//! Seam/parked limits: this is only the level seam — piglin
//! behaviour beyond the wired pickup/admire/hand-over paths
//! remains local Bedrock code. Parked data limits, owned by
//! the bridge/catalog, not this seam: `world_items` has no
//! data-pack overlay (the impl returns the same single catalog
//! as `res_items`), the barter roll has no loot-context
//! `random_sequence` (Bedrock table, tick-seeded), and
//! `piglin_throw_target` qualification is split across the
//! bridge constructor and impl (see the method docs). Nothing
//! here is phone-proven.
//!
//! Empty stacks: Horizon's `ItemStack.isEmpty` (count 0 /
//! air) is refused before it can act — by the defaults
//! here (see `is_empty_stack`), or, where the copied body
//! already refuses it as its own first test
//! (`piglin_can_replace` / `piglin_equip` /
//! `piglin_stash`), by that body alone, so the owner's id
//! parse is not paid twice — because Bedrock storage keeps
//! such a stack under its old item id. `finish_admiring` is the
//! one exception in shape only: an empty off hand is consumed
//! and cleared here (slot and its enchantments emptied,
//! `hit_stop` preserved — see `empty_finish`) instead of
//! delegating, because the copied baby branch would otherwise
//! displace the main hand
//! and reinstall the empty stack there, and a count-0 shield
//! would trip its blocks-attacks early return and never be
//! cleared at all.
//!
//! Visibility: `PiglinLevel` is this module's sole `pub` item
//! and must stay `pub` — the impl and the three entry-point
//! callers live in the server crate (`src/entities.rs`), and
//! every trait method bar the two id-only queries above is
//! reached either from those callers or from the copied
//! `piglins::*` bodies. There is no unused `pub` here to
//! demote; `is_empty_stack` is already private.
//!
//! Seam ownership: every copied-logic method below now carries a
//! default that delegates (empty stacks refused first, above,
//! by whichever side owns that refusal)
//! to the matching `piglins::*` free
//! function — `item_in_tag` excepted: it asks the catalog owner
//! (`Items::item_in_tag`) directly, because the copied raw
//! tag-set lookup missed the bare/`:path` item spellings
//! Bedrock storage hands over (see the method) — including
//! the three production entry points
//! (`piglin_pickups`/`give_piglin`/`finish_admiring`), which were
//! free-function-only — so the copied code is the seam's own
//! behaviour and an adapter cannot silently diverge from it. Only the four facts
//! only the bridge can supply stay required: the two catalog lends
//! (`res_items`/`world_items`), the Bedrock barter roll
//! (`piglin_barter_items`), and the Bedrock player scan
//! (`piglin_throw_target`). `piglin_currency` had no `piglins::*`
//! free function — its `minecraft:piglin_currency` tag check lived
//! only in the `entities.rs` bridge; the default here is now its
//! owner. The verbatim `entities.rs` overrides of these
//! defaults are deleted, so the defaults are the single owner
//! and no adapter can diverge; no default recurses:
//! each `piglins::*` body calls only other trait methods and
//! `MobLevel` services, never itself through the trait.
//! What piglin code calls on `ServerLevel` beyond [`MobLevel`]: the content tables it
//! reads and the questions only the game can answer.
use crate::mob_level::MobLevel;
use horizon_client::{
    items::{ItemStack, Items},
    mobs::{
        Mob,
        finalize::{HEAD, OFFHAND, set_slot_enchantments},
    },
};
use horizon_core::geometry::Vec3;

/// Horizon `ItemStack.isEmpty`, judged by the equipment owner
/// (`horizon_items::equipment::is_present`, negated): count 0
/// and every air spelling (bare, cave, void) and invalid id
/// are EMPTY, not only `minecraft:air` — a local copy that
/// said so let a positive-count `cave_air` stack through every
/// guard below to be equipped, stashed, thrown, or admired,
/// and kept `finish_admiring` from consuming it in the off
/// hand. Bedrock harmonization: equipment/dropped storage here
/// keeps such a stack verbatim under its old item id (a
/// count-0 gold ingot still names gold), where Horizon's empty
/// stack is air and answers every tag/equip/pickup question as
/// nothing. The seam defaults below therefore refuse an empty
/// stack before delegating wherever the copied body does not
/// already refuse it first (see the module header), so it
/// cannot barter, be admired, be picked up (the pickup pass
/// would split one from zero), or be equipped back into
/// existence at count 1.
fn is_empty_stack(stack: &ItemStack) -> bool {
    !horizon_items::equipment::is_present(stack)
}

/// Whether an equipment slot holds Horizon's EMPTY: no stack
/// at all, or a stored empty spelling. `slot_stack` reads
/// through `Equipment::get`, which already filters empty
/// stacks to `None`, so testing only `is_some_and(is_empty)`
/// was unsatisfiable — an empty off hand (count-0 gold,
/// `cave_air`) reached `finish_admiring` as `None`, fell
/// through to the copied body, and returned there with the
/// slot's enchantments still attached to whatever the off
/// hand held next.
fn slot_is_empty(stack: Option<&ItemStack>) -> bool {
    stack.is_none_or(is_empty_stack)
}

/// The seam's empty-off-hand finish decision: `Some(hit_stop)`
/// — intercept here, clear the slot and its enchantments, and
/// leave `hit_stop` exactly as it was — or `None` to delegate
/// a present stack to the copied finish. The copied body
/// consumes `hit_stop` only once a call actually finishes an
/// episode (its shield and stored-empty returns finish
/// nothing, precisely so they cannot un-bar a barter a hit
/// already barred; a new episode's `start_admiring` is what
/// clears a stale flag). This seam used to spend the flag on
/// the empty intercept anyway, so an empty finish between a
/// hit-stop and the next admired stack silently un-barred
/// that barter, contradicting the copied owner it delegates
/// every present stack to.
fn empty_finish(slot: Option<&ItemStack>, hit_stop: bool) -> Option<bool> {
    slot_is_empty(slot).then_some(hit_stop)
}

/// The empty-off-hand intercept `finish_admiring` makes
/// before delegating: `Some((index, hit_stop))` for the
/// first mob named `mob` whose off hand is empty, `None`
/// to delegate (unknown id, or that mob holds a present
/// stack). First match wins, exactly as the copied body's
/// own `position` lookup decides, so a duplicate id later
/// in the list is never intercepted in the first mob's
/// place. One lend of the mob list answers both the index
/// and the off hand: the seam used to `position` the id,
/// then lend `mobs()` a second time and re-index it
/// bounds-checked to read the slot it had just walked
/// past. The off hand is read only for the matched mob
/// (`off_hand` runs after the find), so mobs before it
/// cost the id comparison alone, as they did before.
fn empty_finish_index<'a, T>(
    mobs: &'a [T],
    mob: u32,
    id: impl Fn(&'a T) -> u32,
    off_hand: impl Fn(&'a T) -> (Option<&'a ItemStack>, bool),
) -> Option<(usize, bool)> {
    let (i, m) = mobs.iter().enumerate().find(|(_, m)| id(m) == mob)?;
    let (slot, hit_stop) = off_hand(m);
    empty_finish(slot, hit_stop).map(|hit_stop| (i, hit_stop))
}

/// Whether `index` names a mob on this level. The index-taking
/// defaults refuse an unknown index before delegating, the
/// same refusal shape as the empty-stack guards: the copied
/// bodies index `parts().mobs[index]` unchecked, so a stale
/// index (a one-mob bridge level whose piglin was already
/// removed, a caller holding an index across a removal)
/// panicked inside copied code instead of answering the
/// seam's own no-op / `false`. Production callers pass live
/// indices (the pickup loop's own, index 0 of a one-mob
/// level), so no live path changes.
fn index_known<L: PiglinLevel + ?Sized>(level: &L, index: usize) -> bool {
    index < level.mobs().len()
}

/// Whether `slot` names a slot a piglin can equip into: the
/// two hands and the four armour slots (ordinals
/// `MAINHAND..=HEAD`). `piglin_can_replace` refuses any other
/// ordinal before delegating, the same refusal shape as
/// `index_known`: the copied body reads the current stack
/// through `Equipment::get`, so a body/saddle ordinal (6/7,
/// real equipment cells a piglin never wears into) or an
/// out-of-range one found no current stack, took the
/// empty-slot arm, and answered `true` — replaceable into a
/// slot that does not exist for a piglin. Production callers
/// pass `bedrock_equippable_ordinal`, already within
/// `MAINHAND..=HEAD`, so no live path changes.
fn slot_known(slot: usize) -> bool {
    slot <= HEAD
}

/// `nearest` as a distance squared a sensor could actually
/// report: finite and non-negative. `admire_seen_item`
/// sanitises through here before delegating, the same
/// refusal shape as `finite_throw_target`: the copied body
/// starts seen-admiring on `d < 9.0` and keeps it alive on
/// `d < 81.0`, so a negative or `-inf` distance (a corrupt
/// sensor value; a real distance squared is never below
/// zero) started and sustained an admire episode for an
/// item at no place at all, where `None` — no wanted item
/// seen — is the honest answer. `NaN`/`+inf` already failed
/// both comparisons and cleared the memory exactly as
/// `None` does, so mapping them to `None` changes nothing;
/// every finite non-negative distance passes through
/// untouched, so no live sensor reading changes.
fn seen_distance(nearest: Option<f64>) -> Option<f64> {
    nearest.filter(|d| d.is_finite() && *d >= 0.0)
}

/// `target` with every non-finite component replaced by the
/// matching `fallback` component (one block above the
/// thrower's feet). `piglin_throw`'s target comes from the
/// nearest player's position, which a client can send as
/// NaN/inf; the copied body normalises `target - position`,
/// so a non-finite component made the whole throw velocity
/// NaN (`inf / inf`, `NaN / len`) and spawned the bartered
/// stack as a NaN-velocity item entity instead of dropping
/// it at the piglin. Finite components pass through
/// untouched, so no live throw changes direction. A
/// non-finite `fallback` component (the thrower's own
/// corrupt position) is replaced by `0.0` first, so the
/// returned target is always finite.
///
/// A finite target can still overflow that normalise: a
/// component past ~1e154 squares to `inf`, so the length is
/// `inf` and the velocity collapses to zero (the stack drops
/// straight down instead of toward the player), and a target
/// and thrower at opposite finite extremes subtract to `inf`
/// and the velocity is NaN again. Only the direction of
/// the throw delta matters to the velocity, so a delta whose
/// largest component passes `MAX_THROW_DELTA` (whose square
/// stays finite summed over three axes) is rescaled to that
/// bound, direction preserved; an overflowed `inf` delta
/// component clamps to `f64::MAX` first, so its sign still
/// aims the throw. Ordinary targets are untouched.
///
/// The bound itself grows with the fallback's magnitude
/// (capped where three squared axes still sum finite):
/// past ~1e166 the fallback's own ulp passes
/// `MAX_THROW_DELTA`, so a delta rescaled to that bound
/// was absorbed whole by `fallback + scaled` and the
/// returned target equalled the fallback — the copied
/// delta was exactly zero and the velocity collapsed
/// (or went NaN normalising zero), even for a moderate
/// delta whose square was already finite and needed no
/// rescale at all. A bound a fixed fraction of the
/// fallback registers as many ulps of it, so the delta
/// survives the addition with its direction; past
/// ~1e169 no absolute target can encode a delta that
/// both registers against the fallback and squares
/// finite, and the cap leaves that corrupt extreme as
/// it was.
fn finite_throw_target(target: [f64; 3], fallback: [f64; 3]) -> [f64; 3] {
    const MAX_THROW_DELTA: f64 = 1e150;
    // The fallback is the thrower's own position (one block
    // up), so a corrupt position made it non-finite too and
    // the replacement below handed the copied body the same
    // NaN/inf it was meant to remove. A non-finite fallback
    // component falls back to the origin instead: the target
    // this returns is then always finite. (The copied body
    // still spawns at and measures from the mob position
    // itself, so a corrupt position is not repaired here —
    // only the target stops adding its own non-finite
    // component.) A finite fallback is untouched, so no
    // live throw changes.
    // One pass over the three axes sanitises the fallback,
    // fills any non-finite target component from it, and
    // tracks the largest delta component, instead of a
    // `map`, a fill loop, a delta array, and a fold each
    // walking the axes again — this runs once per thrown
    // stack. The arithmetic and its order are unchanged,
    // so the returned target is bit-identical.
    let mut fallback = fallback;
    let mut out = target;
    let mut delta = [0.0; 3];
    let mut largest = 0.0f64;
    let mut fallback_largest = 0.0f64;
    for axis in 0..3 {
        if !fallback[axis].is_finite() {
            fallback[axis] = 0.0;
        }
        fallback_largest = fallback_largest.max(fallback[axis].abs());
        if !out[axis].is_finite() {
            out[axis] = fallback[axis];
        }
        delta[axis] = out[axis] - fallback[axis];
        largest = largest.max(delta[axis].abs().min(f64::MAX));
    }
    // The rescale bound grows with the fallback (see the
    // doc above): a fixed `MAX_THROW_DELTA` delta added
    // to a fallback past ~1e166 rounds back to the
    // fallback itself. The cap keeps three squared axes
    // finite (`3 * (5e153)^2 < f64::MAX`); an ordinary
    // fallback keeps the original bound exactly.
    let bound = MAX_THROW_DELTA.max((fallback_largest * 1e-12).min(5e153));
    if largest > bound {
        for axis in 0..3 {
            let scaled = delta[axis].clamp(-f64::MAX, f64::MAX) / largest * bound;
            out[axis] = fallback[axis] + scaled;
        }
    }
    out
}

pub trait PiglinLevel: MobLevel {
    /// The game's own content tables (`Resources.items`): item tags and item data.
    fn res_items(&self) -> &Items;
    /// The content tables the world plays with (its data packs' over the game's own).
    /// Bedrock harmonization: there is no data-pack overlay, so the
    /// Bedrock impl returns the same single catalog for both — tag
    /// lookups therefore cannot see pack-overridden `piglin_loved` /
    /// `piglin_currency` / food / repellent tags (data limitation,
    /// owned by the catalog/`entities.rs` bridge, not this seam).
    fn world_items(&self) -> &Items;
    // The `Game` methods piglin code calls on itself. Each is the game's own method, so a mod
    // that listens to one still hears the moved code; the free functions of `piglins` are
    // what those methods run, and the defaults below run exactly them (`item_in_tag`
    // excepted, for the catalog-owner reason on the method).
    fn item_in_tag(&self, tag: &str, item: &str) -> bool {
        // Tag membership is the catalog owner's question,
        // answered directly here — there is no `piglins::*`
        // free function for it. Bedrock storage hands over
        // bare / `:path` item ids as often as qualified ones
        // (the same spellings `is_empty_stack`'s presence judge
        // canonicalises), and the raw `contains` missed them —
        // a bare `gold_ingot` stack was present yet neither
        // loved nor barter currency, so hand-over and pickup
        // refused it. `Items::item_in_tag` canonicalises tag
        // and member (exact spelling first, a foreign
        // namespace stays a different item), as `mob_looting`
        // already asks it for the same piglin tags. Tags are
        // the world's tables, not the game's own: a data pack
        // overriding `piglin_loved` / `piglin_currency` /
        // repellent tags must be seen here, and reading
        // `res_items` made any such overlay invisible even
        // once the bridge supplies one (the `world_items`
        // doc's parked limit is only that the Bedrock bridge
        // returns the same catalog for both today, so no
        // live answer changes). Item data prototypes
        // (`item_blocks_attacks` / `piglin_slot`) stay on
        // `res_items` in their copied bodies.
        self.world_items().item_in_tag(tag, item)
    }
    fn piglin_loved(&self, item: &str) -> bool {
        crate::piglins::piglin_loved(self, item)
    }
    /// `PiglinAi.isBarterCurrency`: the stack's item is in the
    /// `minecraft:piglin_currency` tag (gold ingots in vanilla).
    fn piglin_currency(&self, stack: &ItemStack) -> bool {
        !is_empty_stack(stack)
            && self.item_in_tag("minecraft:piglin_currency", &stack.item)
    }
    fn item_blocks_attacks(&self, item: &str) -> bool {
        crate::piglins::item_blocks_attacks(self, item)
    }
    fn piglin_wanted(&self, m: &Mob, item: &str) -> bool {
        crate::piglins::piglin_wanted(self, m, item)
    }
    fn piglin_slot(&self, item: &str) -> usize {
        crate::piglins::piglin_slot(self, item)
    }
    fn piglin_can_replace(&self, m: &Mob, stack: &ItemStack, slot: usize) -> bool {
        // An empty stack replaces nothing, and that refusal
        // is the copied body's own first test
        // (`is_present`, before it reads the current stack
        // or asks wanted): repeating `is_empty_stack` here
        // paid the owner's id parse twice for every gear
        // candidate in the sensor/reach pass, the hot path
        // this query runs on. The seam keeps only the
        // refusal the copied body does not make: a slot
        // outside the hands/armour range replaces nothing
        // either (see `slot_known`).
        slot_known(slot) && crate::piglins::piglin_can_replace(self, m, stack, slot)
    }
    fn piglin_can_add(&self, m: &Mob, stack: &ItemStack) -> bool {
        // Likewise no inventory space is owed to nothing;
        // unguarded, a count-0 stack matched a same-item slot
        // (or the under-eight-slots arm) and answered `true`.
        !is_empty_stack(stack) && crate::piglins::piglin_can_add(self, m, stack)
    }
    fn piglin_max_stack(&self, item: &str) -> u32 {
        crate::piglins::piglin_max_stack(self, item)
    }
    fn piglin_wants(&self, m: &Mob, stack: &ItemStack) -> bool {
        !is_empty_stack(stack) && crate::piglins::piglin_wants(self, m, stack)
    }
    fn piglin_equip(&mut self, index: usize, stack: &ItemStack) -> bool {
        // As `piglin_can_replace` above: the copied body's
        // first test is its own `is_present` refusal
        // (before it indexes the mob list), so the seam
        // keeps only the unknown-index refusal the copied
        // body does not make, and a present stack no longer
        // pays the owner's id parse twice.
        index_known(self, index) && crate::piglins::piglin_equip(self, index, stack)
    }
    fn piglin_stash(&mut self, index: usize, stack: ItemStack) {
        // Likewise the copied stash returns on its own
        // `is_present` refusal before borrowing parts;
        // only the unknown-index refusal is the seam's.
        if index_known(self, index) {
            crate::piglins::piglin_stash(self, index, stack);
        }
    }
    fn piglin_keep(&mut self, index: usize, stack: ItemStack) {
        if index_known(self, index) && !is_empty_stack(&stack) {
            crate::piglins::piglin_keep(self, index, stack);
        }
    }
    fn piglin_throw(&mut self, index: usize, target_pos: [f64; 3], stack: ItemStack) {
        // One `get` answers both seam questions this default
        // asks of the mob list — is `index` known (the
        // `index_known` refusal every index-taking default
        // makes) and where the thrower stands for the
        // fallback below — instead of a length check through
        // `index_known` plus a second, bounds-checked
        // `mobs()[index]` lend of the same slice. This runs
        // once per thrown stack (`piglin_throw_items` loops
        // it over a barter), so the duplicate lend was paid
        // per stack; the refusal shape is unchanged: an
        // unknown index (even `usize::MAX`) or an empty
        // stack still throws nothing and borrows no parts.
        if let Some(m) = self.mobs().get(index) {
            if !is_empty_stack(&stack) {
                // A non-finite target component (see
                // `finite_throw_target`) falls back to above
                // the thrower's feet, so the stack drops at
                // the piglin instead of spawning with NaN
                // velocity.
                let at = m.position;
                let target =
                    finite_throw_target(target_pos, [at.x, at.y + 1.0, at.z]);
                crate::piglins::piglin_throw(self, index, target, stack);
            }
        }
    }
    fn admire_seen_item(&mut self, index: usize, nearest: Option<f64>, loved: bool) {
        if index_known(self, index) {
            // A negative/non-finite distance squared is no
            // sighting at all (see `seen_distance`): without
            // this, `-inf` passed the copied `d < 9.0` start
            // test and began an admire episode.
            crate::piglins::admire_seen_item(self, index, seen_distance(nearest), loved);
        }
    }
    fn start_admiring(&mut self, index: usize, stack: ItemStack) {
        // An empty stack starts no episode and must not drop
        // what the off hand already holds whole.
        if index_known(self, index) && !is_empty_stack(&stack) {
            crate::piglins::start_admiring(self, index, stack);
        }
    }
    fn piglin_throw_items(&mut self, i: usize, items: Vec<ItemStack>) {
        // No real stack, no off-hand swing and no throw; a
        // mixed list still swings once and `piglin_throw`
        // above skips its empty entries.
        if index_known(self, i) && items.iter().any(|s| !is_empty_stack(s)) {
            crate::piglins::piglin_throw_items(self, i, items);
        }
    }
    // The three production entry points, on the seam like every
    // other copied method: `entities.rs` calls these trait
    // defaults (the bridge does not override them), so the
    // copied pickup/hand-over/admire-finish is reached through
    // the trait the bridge implements, not by naming the
    // `piglins::*` free functions directly. None recurses: each
    // body calls only other trait methods.
    /// `PiglinAi` ground pickup/admire pass over every piglin.
    fn piglin_pickups(&mut self) {
        crate::piglins::piglin_pickups(self);
    }
    /// `PiglinAi.mobInteract`: hand piglin `index` the held
    /// `stack`; `true` when it accepted and started admiring.
    fn give_piglin(&mut self, index: usize, stack: &ItemStack) -> bool {
        index_known(self, index)
            && !is_empty_stack(stack)
            && crate::piglins::give_piglin(self, index, stack)
    }
    /// `PiglinAi.stopHoldingOffHandItem` for piglin `mob` (entity
    /// id): barter/equip/keep the admired off-hand stack.
    fn finish_admiring(&mut self, mob: u32) {
        // Consume an empty off hand here rather than
        // delegating (see the module header): the copied
        // adult path is already safe through the currency /
        // keep guards, but its baby path reinstalls the stack
        // in the main hand after displacing what was there,
        // and its shield early return never clears a count-0
        // shield. `hit_stop` is preserved, not spent (see
        // `empty_finish`): this call finishes no episode.
        let empty = empty_finish_index(self.mobs(), mob, |m| m.id, |m| {
            (m.extra.slot_stack(OFFHAND), m.extra.piglin.hit_stop)
        });
        if let Some((i, hit_stop)) = empty {
            let m = &mut self.parts().mobs[i];
            m.extra.piglin.hit_stop = hit_stop;
            m.extra.set_slot_stack(OFFHAND, None);
            set_slot_enchantments(m, OFFHAND, Vec::new());
            return;
        }
        crate::piglins::finish_admiring(self, mob);
    }
    /// The bartering loot table (`PiglinAi.barter`). Horizon rolls it on
    /// its own `random_sequence` (`LootContext.getRandom`); the Bedrock
    /// impl instead rolls the Bedrock barter table on the level random
    /// (seeded by tick in `BedrockHorizonLevel::new`, so it varies per
    /// tick) and returns exactly one stack — no separate loot-context
    /// sequence exists on the Bedrock side.
    fn piglin_barter_items(&mut self) -> Vec<ItemStack>;
    /// Where `PiglinAi.throwItems` throws toward from `at`: one block
    /// above the feet of the nearest player within 16 blocks.
    /// Qualification is split across the bridge: the
    /// `BedrockHorizonLevel::new` constructor keeps only players in
    /// the level's dimension who are spawned and not dead, and the
    /// impl then filters spectator gamemode (3) and the 16-block
    /// range — callers may supply every player (as `mob_ai_inner`
    /// does); no "level's own" player preference exists. `None` when
    /// no player qualifies (the copied `piglins::piglin_throw_items`
    /// then throws toward a random nearby spot).
    fn piglin_throw_target(&self, at: Vec3) -> Option<[f64; 3]>;
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mob_level::MobParts;
    use horizon_client::{
        entities::ItemEntity,
        mobs::{
            MobWorld,
            equip::{Facts, Slot},
        },
    };
    use std::collections::{HashMap, HashSet};

    /// A level supplying only the four bridge facts; every copied
    /// query must answer through the trait defaults alone.
    struct Stub {
        items: Items,
        world: Items,
    }

    impl MobLevel for Stub {
        type Equip = ();
        fn parts(&mut self) -> MobParts<'_> {
            unreachable!("query defaults never borrow parts")
        }
        fn mobs(&self) -> &[Mob] {
            &[]
        }
        fn dropped(&self) -> &[ItemEntity] {
            &[]
        }
        fn mob_world(&self) -> MobWorld<'_> {
            unreachable!("query defaults never read the mob world")
        }
        fn dimension(&self) -> &'static str {
            "minecraft:the_nether"
        }
        fn player_by_uuid(&self, _uuid: [i32; 4]) -> Option<(Vec3, [f64; 3])> {
            None
        }
        fn rule(&self, _name: &str) -> bool {
            false
        }
        fn spawn_item_own(
            &mut self,
            _stack: ItemStack,
            _at: [f64; 3],
            _pickup_delay: u32,
        ) -> Option<u32> {
            None
        }
        fn spawn_item(
            &mut self,
            _stack: ItemStack,
            _at: [f64; 3],
            _velocity: [f64; 3],
            _pickup_delay: u32,
            _thrower: Option<[i32; 4]>,
        ) -> Option<u32> {
            None
        }
        fn item_entity_mut(&mut self, _id: u32) -> Option<&mut ItemEntity> {
            None
        }
        fn mob_uuid(&mut self, _id: u32) -> [i32; 4] {
            [0; 4]
        }
        fn play_sound(&mut self, _event: &str, _at: [f64; 3], _volume: f32, _pitch: f32) {}
        fn take(&mut self, _collector: u32, _item: ItemEntity) {
            unreachable!("query defaults never take items")
        }
        fn discard_item(&mut self, _index: usize) -> ItemEntity {
            unreachable!("query defaults never discard items")
        }
        fn on_equip_item(&mut self, _id: u32, _at: [f64; 3], _equip: bool) {}
        fn equip_prepare(&self, _index: usize, _stack: &ItemStack) -> Self::Equip {}
        fn equip_item_if_possible(&mut self, _index: usize, _stack: &ItemStack) -> Option<u32> {
            None
        }
        fn stack_facts(&self, _m: &Mob, _stack: &ItemStack, _slot: Slot) -> Facts {
            unreachable!("query defaults never compare stacks")
        }
    }

    impl PiglinLevel for Stub {
        fn res_items(&self) -> &Items {
            &self.items
        }
        fn world_items(&self) -> &Items {
            &self.world
        }
        fn piglin_barter_items(&mut self) -> Vec<ItemStack> {
            Vec::new()
        }
        fn piglin_throw_target(&self, _at: Vec3) -> Option<[f64; 3]> {
            None
        }
    }

    fn stack(item: &str) -> ItemStack {
        ItemStack {
            item: item.into(),
            count: 1,
            damage: 0,
            extra: None,
            stack_id: Default::default(),
        }
    }

    #[test]
    fn defaults_answer_from_the_catalog_tags() {
        let tags = HashMap::from([
            (
                "minecraft:piglin_loved".to_string(),
                HashSet::from([
                    "minecraft:gold_ingot".to_string(),
                    "minecraft:gold_block".to_string(),
                ]),
            ),
            (
                "minecraft:piglin_currency".to_string(),
                HashSet::from(["minecraft:gold_ingot".to_string()]),
            ),
        ]);
        let items = Items::for_tests(tags);
        let stub = Stub {
            world: items.clone(),
            items,
        };
        // Loved is the tag, currency is the narrower tag: a gold
        // block is loved but does not barter, a nugget is neither.
        assert!(stub.piglin_loved("minecraft:gold_ingot"));
        assert!(stub.piglin_loved("minecraft:gold_block"));
        assert!(!stub.piglin_loved("minecraft:stone"));
        assert!(stub.piglin_currency(&stack("minecraft:gold_ingot")));
        // Empty stacks keep their old item id in Bedrock
        // storage but are Horizon's EMPTY: no barter currency.
        let mut empty_gold = stack("minecraft:gold_ingot");
        empty_gold.count = 0;
        assert!(!stub.piglin_currency(&empty_gold));
        assert!(!stub.piglin_currency(&stack("minecraft:air")));
        assert!(!stub.piglin_currency(&stack("minecraft:gold_block")));
        assert!(!stub.piglin_currency(&stack("minecraft:gold_nugget")));
        assert!(stub.item_in_tag("minecraft:piglin_loved", "minecraft:gold_block"));
        assert!(!stub.item_in_tag("minecraft:piglin_loved", "minecraft:stone"));
        // Bare / empty-namespace spellings are the same item
        // (Bedrock storage hands them over; the presence judge
        // canonicalises them too), so loved/currency/tag
        // answers must not depend on the spelling — while a
        // foreign namespace stays a different item.
        assert!(stub.piglin_loved("gold_ingot"));
        assert!(stub.piglin_loved(":gold_block"));
        assert!(stub.piglin_currency(&stack("gold_ingot")));
        assert!(stub.item_in_tag("piglin_loved", "gold_block"));
        assert!(stub.item_in_tag("#minecraft:piglin_loved", "minecraft:gold_block"));
        assert!(!stub.piglin_loved("foo:gold_ingot"));
        assert!(!stub.piglin_currency(&stack("foo:gold_ingot")));
        // Unknown items fall back the copied way: stack of 64, no
        // blocks-attacks component, the main-hand slot.
        assert_eq!(stub.piglin_max_stack("minecraft:stone"), 64);
        assert!(!stub.item_blocks_attacks("minecraft:stone"));
        assert_eq!(
            stub.piglin_slot("minecraft:stone"),
            crate::piglins::piglin_slot(&stub, "minecraft:stone")
        );
    }

    #[test]
    fn entry_point_defaults_dispatch_without_bridge_overrides() {
        // Only the four bridge facts are implemented above, so
        // these run the copied bodies through the trait defaults:
        // griefing off makes the pickup pass return before it
        // borrows parts, and an unknown mob id finishes nothing.
        let mut stub = Stub {
            items: Items::for_tests(HashMap::new()),
            world: Items::for_tests(HashMap::new()),
        };
        stub.piglin_pickups();
        stub.finish_admiring(10);
        // Empty stacks are refused by the seam defaults before
        // any delegation (the stub's parts are unreachable, and
        // index 0 names no mob): no hand-over, equip, stash,
        // keep, throw, admire episode, or barter swing.
        let mut empty_gold = stack("minecraft:gold_ingot");
        empty_gold.count = 0;
        assert!(!stub.give_piglin(0, &empty_gold));
        assert!(!stub.piglin_equip(0, &empty_gold));
        stub.piglin_stash(0, empty_gold.clone());
        stub.piglin_keep(0, empty_gold.clone());
        stub.piglin_throw(0, [0.0; 3], empty_gold.clone());
        stub.start_admiring(0, empty_gold.clone());
        stub.piglin_throw_items(0, vec![empty_gold]);
        // A real stack at an unknown index is refused the
        // same way: the copied bodies index `parts().mobs`
        // unchecked, so delegating here panicked (the stub
        // has no mobs and unreachable parts) instead of
        // answering no hand-over / equip and no-op
        // stash/keep/throw/admire/seen-admire/swing.
        let gold = stack("minecraft:gold_ingot");
        assert!(!stub.give_piglin(0, &gold));
        assert!(!stub.piglin_equip(0, &gold));
        stub.piglin_stash(0, gold.clone());
        stub.piglin_keep(0, gold.clone());
        stub.piglin_throw(0, [0.0; 3], gold.clone());
        stub.start_admiring(0, gold.clone());
        stub.piglin_throw_items(0, vec![gold]);
        stub.admire_seen_item(0, Some(1.0), true);
    }

    #[test]
    fn extreme_index_is_refused_by_every_index_taking_default() {
        // The unknown-index refusal above is exercised at
        // index 0 of an empty level; the extreme stale index
        // must refuse the same way, not overflow a length
        // comparison or panic on a bounds-checked lend —
        // `piglin_throw` in particular now answers the
        // known-index question and reads the thrower's
        // position from one `mobs().get(index)`, so a
        // `usize::MAX` throw (even toward a NaN target,
        // whose fallback is read from that same lend) must
        // still throw nothing. The stub's parts are
        // unreachable, so every call returning at all proves
        // the seam refused before delegating.
        let mut stub = Stub {
            items: Items::for_tests(HashMap::new()),
            world: Items::for_tests(HashMap::new()),
        };
        let gold = stack("minecraft:gold_ingot");
        assert!(!stub.give_piglin(usize::MAX, &gold));
        assert!(!stub.piglin_equip(usize::MAX, &gold));
        stub.piglin_stash(usize::MAX, gold.clone());
        stub.piglin_keep(usize::MAX, gold.clone());
        stub.piglin_throw(usize::MAX, [f64::NAN; 3], gold.clone());
        stub.start_admiring(usize::MAX, gold.clone());
        stub.piglin_throw_items(usize::MAX, vec![gold]);
        stub.admire_seen_item(usize::MAX, Some(1.0), true);
    }

    #[test]
    fn every_empty_spelling_is_refused_by_the_seam() {
        // The equipment owner's EMPTY verdicts, not only
        // `minecraft:air`: bare/cave/void air and an invalid id
        // at a positive count are empty too. The stub's parts
        // are unreachable and index 0 names no mob, so each
        // call returning at all proves the seam refused the
        // stack before delegating (a positive-count cave_air
        // previously passed every guard).
        let mut stub = Stub {
            items: Items::for_tests(HashMap::new()),
            world: Items::for_tests(HashMap::new()),
        };
        for empty in [
            "air",
            "minecraft:cave_air",
            "minecraft:void_air",
            "not an id!",
        ] {
            let mut air = stack(empty);
            air.count = 3;
            assert!(is_empty_stack(&air), "{empty}");
            assert!(!stub.give_piglin(0, &air), "{empty}");
            assert!(!stub.piglin_equip(0, &air), "{empty}");
            assert!(!stub.piglin_currency(&air), "{empty}");
            stub.piglin_stash(0, air.clone());
            stub.piglin_keep(0, air.clone());
            stub.piglin_throw(0, [0.0; 3], air.clone());
            stub.start_admiring(0, air.clone());
            stub.piglin_throw_items(0, vec![air]);
        }
        // A real stack is not empty.
        assert!(!is_empty_stack(&stack("minecraft:gold_ingot")));
    }

    #[test]
    fn only_hand_and_armour_slots_are_replaceable() {
        // Every ordinal a piglin equips into, main hand
        // through head, is known; the body and saddle cells
        // past `HEAD` and any out-of-range ordinal are not,
        // so `piglin_can_replace` refuses them instead of
        // taking the copied body's empty-slot `true`.
        for slot in 0..=HEAD {
            assert!(slot_known(slot), "{slot}");
        }
        assert!(!slot_known(HEAD + 1));
        assert!(!slot_known(HEAD + 2));
        assert!(!slot_known(usize::MAX));
    }

    #[test]
    fn non_finite_throw_target_falls_back_above_the_thrower() {
        // A client-sent NaN/inf player position reaches
        // `piglin_throw` as the target; unguarded, the copied
        // normalise turned it into NaN velocity and the
        // bartered stack spawned as a NaN item entity. Each
        // non-finite component now falls back to above the
        // thrower's feet, finite components are untouched.
        let fallback = [10.0, 65.0, -3.0];
        assert_eq!(
            finite_throw_target([f64::NAN, f64::INFINITY, f64::NEG_INFINITY], fallback),
            fallback
        );
        assert_eq!(
            finite_throw_target([12.0, f64::NAN, -1.0], fallback),
            [12.0, 65.0, -1.0]
        );
        assert_eq!(
            finite_throw_target([12.0, 66.0, -1.0], fallback),
            [12.0, 66.0, -1.0]
        );
    }

    #[test]
    fn non_finite_fallback_still_yields_a_finite_throw_target() {
        // The fallback is the thrower's own position, so a
        // corrupt position made it non-finite too: replacing
        // a NaN/inf target component with the matching
        // fallback component handed the copied body the same
        // NaN/inf, and its normalise spawned the bartered
        // stack with NaN velocity anyway. A non-finite
        // fallback component now falls back to the origin,
        // so the returned target is always finite.
        assert_eq!(
            finite_throw_target(
                [f64::NAN, f64::INFINITY, f64::NEG_INFINITY],
                [f64::NAN, f64::INFINITY, f64::NEG_INFINITY]
            ),
            [0.0, 0.0, 0.0]
        );
        // A finite target component is still untouched even
        // when its fallback component is corrupt, and a
        // non-finite one takes the finite fallback component.
        assert_eq!(
            finite_throw_target([12.0, f64::NAN, -1.0], [f64::NAN, 65.0, -3.0]),
            [12.0, 65.0, -1.0]
        );
        // A huge finite target with a corrupt fallback
        // rescales from the sanitised origin instead of
        // skipping the rescale and overflowing the copied
        // normalise.
        let out = finite_throw_target([1e200, 0.0, 0.0], [f64::NAN, 0.0, 0.0]);
        assert!(out.iter().all(|c| c.is_finite()), "{out:?}");
        let squared: f64 = out.iter().map(|c| c * c).sum();
        assert!(squared.is_finite(), "{out:?}");
    }

    #[test]
    fn huge_finite_throw_target_rescales_without_losing_direction() {
        // A finite target past ~1e154 overflowed the copied
        // normalise: the squared length was `inf`, so the
        // throw velocity collapsed to zero and the bartered
        // stack dropped straight down. The delta from the
        // thrower is now rescaled to a bound whose square
        // stays finite, with the direction (component ratios)
        // preserved.
        let out = finite_throw_target([1e200, 2e200, -1e200], [0.0, 1.0, 0.0]);
        assert!(out.iter().all(|c| c.is_finite()), "{out:?}");
        let squared: f64 = out.iter().map(|c| c * c).sum();
        assert!(squared.is_finite(), "{out:?}");
        assert!((out[1] / out[0] - 2.0).abs() < 1e-12, "{out:?}");
        assert!((out[2] / out[0] + 1.0).abs() < 1e-12, "{out:?}");
        // Target and thrower at opposite finite extremes
        // subtract to `inf`, which made the velocity NaN
        // (`inf / inf`); the result stays finite instead.
        let out = finite_throw_target([-1e308, 65.0, -3.0], [1e308, 65.0, -3.0]);
        assert!(out.iter().all(|c| c.is_finite()), "{out:?}");
        // An ordinary throw target is passed through exactly.
        assert_eq!(
            finite_throw_target([12.0, 66.0, -1.0], [10.0, 65.0, -3.0]),
            [12.0, 66.0, -1.0]
        );
        // The rescale bound itself is not rescaled (the
        // test is strictly past it), and a delta twice the
        // bound rescales to exactly the bound, sign kept —
        // pinning the single-pass largest-component scan
        // to the same boundary the fold computed.
        assert_eq!(
            finite_throw_target([1e150, -1e150, 0.0], [0.0; 3]),
            [1e150, -1e150, 0.0]
        );
        assert_eq!(
            finite_throw_target([2e150, -1e150, 0.0], [0.0; 3]),
            [1e150, -5e149, 0.0]
        );
    }

    #[test]
    fn huge_fallback_throw_target_still_registers_a_delta() {
        // Past ~1e166 the fallback's ulp passes the fixed
        // 1e150 rescale bound, so `fallback + scaled`
        // rounded back to the fallback: the returned
        // target equalled the thrower's own position, the
        // copied delta was exactly zero, and the bartered
        // stack's velocity collapsed instead of aiming at
        // the player. The bound now grows with the
        // fallback, so the delta registers against it,
        // sign kept and square still finite.
        let fallback = [1e168, 0.0, 0.0];
        let out = finite_throw_target([0.0; 3], fallback);
        assert!(out.iter().all(|c| c.is_finite()), "{out:?}");
        let delta = out[0] - fallback[0];
        assert!(delta < -1e153 && delta > -1e154, "{out:?}");
        assert!((delta * delta).is_finite(), "{out:?}");
        // A moderate delta from a huge fallback already
        // squares finite, so it needs no rescale and is
        // passed through exactly; the fixed bound
        // rescaled it to 1e150 and the addition absorbed
        // it to the fallback.
        let target_x = 1e168 - 8e152;
        assert_eq!(
            finite_throw_target([target_x, 0.0, 0.0], fallback),
            [target_x, 0.0, 0.0]
        );
        // Direction survives the coarser ulp grid: a
        // delta twice as large in y as in x still aims
        // twice as far in y once both register.
        let out = finite_throw_target([0.0, 2e168, 0.0], fallback);
        assert!(out.iter().all(|c| c.is_finite()), "{out:?}");
        let ratio = out[1] / (fallback[0] - out[0]);
        assert!((ratio - 2.0).abs() < 0.05, "{out:?}");
    }

    #[test]
    fn absent_slot_is_the_empty_off_hand_finish_admiring_consumes() {
        // `slot_stack` filters empty stacks to `None` (via
        // `Equipment::get`), so the absent slot is how an
        // empty off hand actually arrives at
        // `finish_admiring`; it must take the consume-and-
        // clear branch, not delegate and leave `hit_stop`
        // and the slot enchantments behind.
        assert!(slot_is_empty(None));
        let mut empty_gold = stack("minecraft:gold_ingot");
        empty_gold.count = 0;
        assert!(slot_is_empty(Some(&empty_gold)));
        assert!(slot_is_empty(Some(&stack("minecraft:cave_air"))));
        // A present stack (admired gold, a kept shield)
        // still delegates to the copied finish.
        assert!(!slot_is_empty(Some(&stack("minecraft:gold_ingot"))));
        assert!(!slot_is_empty(Some(&stack("minecraft:shield"))));
    }

    #[test]
    fn empty_finish_preserves_hit_stop_like_the_copied_body() {
        // The copied finish consumes `hit_stop` only when a
        // call actually finishes an episode; its empty and
        // shield returns preserve it so they cannot un-bar a
        // hit-barred barter. The seam's empty intercept used
        // to spend it anyway (`hit_stop = false`), un-barring
        // the next admired stack's barter. Every empty
        // spelling now intercepts with the flag unchanged,
        // set or clear.
        let mut empty_gold = stack("minecraft:gold_ingot");
        empty_gold.count = 0;
        for slot in [None, Some(&empty_gold)] {
            assert_eq!(empty_finish(slot, true), Some(true));
            assert_eq!(empty_finish(slot, false), Some(false));
        }
        assert_eq!(
            empty_finish(Some(&stack("minecraft:cave_air")), true),
            Some(true)
        );
        // A present stack delegates (`None`), whatever the
        // flag: the copied body alone decides whether this
        // call finishes the episode and spends it.
        assert_eq!(
            empty_finish(Some(&stack("minecraft:gold_ingot")), true),
            None
        );
        assert_eq!(empty_finish(Some(&stack("minecraft:shield")), true), None);
    }

    #[test]
    fn empty_finish_index_intercepts_only_the_first_named_mob() {
        // Rows are (id, off hand, hit_stop) standing in for
        // the mob list `finish_admiring` scans. The first
        // mob with the named id decides, as the copied
        // body's own `position` lookup does: a present
        // stack there delegates even when a duplicate id
        // behind it has an empty off hand, and an empty
        // off hand there intercepts with its own index and
        // `hit_stop` even when the duplicate holds gold.
        let gold = stack("minecraft:gold_ingot");
        let mut empty_gold = stack("minecraft:gold_ingot");
        empty_gold.count = 0;
        let present_first: [(u32, Option<&ItemStack>, bool); 2] =
            [(7, Some(&gold), false), (7, None, true)];
        assert_eq!(
            empty_finish_index(&present_first, 7, |m| m.0, |m| (m.1, m.2)),
            None
        );
        let empty_first: [(u32, Option<&ItemStack>, bool); 2] =
            [(7, Some(&empty_gold), true), (7, Some(&gold), false)];
        assert_eq!(
            empty_finish_index(&empty_first, 7, |m| m.0, |m| (m.1, m.2)),
            Some((0, true))
        );
        // A named mob past other ids intercepts at its own
        // index; an unknown id (and an empty list) delegates.
        let rows: [(u32, Option<&ItemStack>, bool); 2] =
            [(3, None, true), (9, None, false)];
        assert_eq!(
            empty_finish_index(&rows, 9, |m| m.0, |m| (m.1, m.2)),
            Some((1, false))
        );
        assert_eq!(
            empty_finish_index(&rows, 42, |m| m.0, |m| (m.1, m.2)),
            None
        );
        let none: [(u32, Option<&ItemStack>, bool); 0] = [];
        assert_eq!(
            empty_finish_index(&none, 7, |m| m.0, |m| (m.1, m.2)),
            None
        );
    }

    #[test]
    fn impossible_seen_distance_is_no_sighting() {
        // The copied start/keep tests are `d < 9.0` /
        // `d < 81.0`, so a negative or `-inf` distance
        // squared passed both: it started seen-admiring and
        // kept the episode alive for an item nowhere. Such
        // a value is no sighting (`None`); `NaN`/`+inf`
        // already behaved as `None` and still do.
        assert_eq!(seen_distance(Some(-1.0)), None);
        assert_eq!(seen_distance(Some(f64::NEG_INFINITY)), None);
        assert_eq!(seen_distance(Some(f64::NAN)), None);
        assert_eq!(seen_distance(Some(f64::INFINITY)), None);
        assert_eq!(seen_distance(None), None);
        // Real sensor readings pass through exactly,
        // including zero (item at the piglin's feet) and
        // the strict 9.0 start boundary itself.
        assert_eq!(seen_distance(Some(0.0)), Some(0.0));
        assert_eq!(seen_distance(Some(8.99)), Some(8.99));
        assert_eq!(seen_distance(Some(9.0)), Some(9.0));
        assert_eq!(seen_distance(Some(1023.0)), Some(1023.0));
    }

    #[test]
    fn tag_lookups_follow_the_world_catalog_not_resources() {
        // Tags are data-pack content: the world catalog
        // overrides `piglin_loved` / `piglin_currency`, so
        // loved/currency answers must follow `world_items`,
        // not the game's own `res_items`. Reading resources
        // here made a pack overlay invisible even when the
        // bridge supplied one (today it returns the same
        // catalog for both, so live answers are unchanged).
        let tag = |name: &str, member: &str| {
            HashMap::from([(
                name.to_string(),
                HashSet::from([member.to_string()]),
            )])
        };
        let mut res_tags = tag("minecraft:piglin_loved", "minecraft:stone");
        res_tags.extend(tag("minecraft:piglin_currency", "minecraft:stone"));
        let mut world_tags = tag("minecraft:piglin_loved", "minecraft:gold_ingot");
        world_tags.extend(tag(
            "minecraft:piglin_currency",
            "minecraft:gold_ingot",
        ));
        let stub = Stub {
            items: Items::for_tests(res_tags),
            world: Items::for_tests(world_tags),
        };
        assert!(stub.piglin_loved("minecraft:gold_ingot"));
        assert!(!stub.piglin_loved("minecraft:stone"));
        assert!(stub.piglin_currency(&stack("minecraft:gold_ingot")));
        assert!(!stub.piglin_currency(&stack("minecraft:stone")));
        assert!(stub.item_in_tag("minecraft:piglin_loved", "gold_ingot"));
    }
}
