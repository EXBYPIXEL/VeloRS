//! Shared status-effect instances. Cloning retains identity; copy_instance
//! implements the native copy constructor, excluding hidden effects and blend.
//!
//! Bedrock harmonization: this file is the verbatim Horizon copy only.
//! The single production owner of the Bedrock merge/remove/clear
//! lifecycle is `active_effects::bedrock_add_effect` /
//! `bedrock_remove_effect` / `bedrock_clear_effects`, which drives
//! these instances through Horizon's `LivingEntity` lifecycle and
//! writes back the Bedrock `name -> (amplifier, ticks)` maps plus
//! the single hidden slot. A former duplicate merge adapter in this
//! file (`bedrock_merge`, rank-mapping durations and re-deriving
//! the outcome) had no production caller once that owner landed
//! and was deleted so the merge decision has exactly one owner.
use std::{
    cell::{Ref, RefCell, RefMut},
    collections::HashSet,
    fmt,
    rc::Rc,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Details {
    pub duration: i32,
    pub amplifier: i32,
    pub ambient: bool,
    pub visible: bool,
    pub show_icon: bool,
}
#[derive(Clone, Copy, Debug, Default)]
pub struct BlendState {
    pub factor: f32,
    pub previous: f32,
}
#[derive(Debug)]
pub struct EffectData<H> {
    pub effect: H,
    pub details: Details,
    pub hidden: Option<EffectInstance<H>>,
    pub blend: BlendState,
}
pub struct EffectInstance<H>(Rc<RefCell<EffectData<H>>>);
/// Marker printed in place of a hidden node that cannot be shown.
struct DebugMarker(&'static str);
impl fmt::Debug for DebugMarker {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.0)
    }
}
/// One hidden node in a `Debug` chain listing; its own hidden node
/// is the next list entry, so it is not repeated here.
struct NodeDebug<'a, H>(&'a EffectData<H>);
impl<H: fmt::Debug> fmt::Debug for NodeDebug<'_, H> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("EffectInstance")
            .field("effect", &self.0.effect)
            .field("details", &self.0.details)
            .field("blend", &self.0.blend)
            .finish()
    }
}
/// The hidden chain as a flat list, walked iteratively.
struct HiddenDebug<'a, H> {
    first: Option<&'a EffectInstance<H>>,
    root: usize,
}
impl<H: fmt::Debug> fmt::Debug for HiddenDebug<'_, H> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Some(first) = self.first else {
            return f.write_str("None");
        };
        // A repeated node means the chain cycles (constructible
        // through `write`, as `PartialEq` notes); stop there
        // instead of listing it forever. `root` is pre-seeded so a
        // chain cycling back to the formatted instance also stops.
        // The first few pointers are tracked on the stack (as in
        // `tick_down`/`PartialEq`) so formatting a short chain
        // allocates no set; only a longer chain spills into a
        // `HashSet`. Previously even a single hidden node paid
        // for that allocation.
        let mut seen = [0usize; 8];
        seen[0] = self.root;
        let mut seen_len = 1;
        let mut overflow: Option<HashSet<usize>> = None;
        let mut current = Some(first.clone());
        let mut list = f.debug_list();
        while let Some(node) = current {
            let ptr = Rc::as_ptr(&node.0) as usize;
            let repeated = if let Some(set) = &mut overflow {
                !set.insert(ptr)
            } else if seen[..seen_len].contains(&ptr) {
                true
            } else if seen_len < seen.len() {
                seen[seen_len] = ptr;
                seen_len += 1;
                false
            } else {
                let mut set: HashSet<usize> = seen.iter().copied().collect();
                let repeated = !set.insert(ptr);
                overflow = Some(set);
                repeated
            };
            if repeated {
                list.entry(&DebugMarker("<cycle>"));
                break;
            }
            let Ok(data) = node.0.try_borrow() else {
                list.entry(&DebugMarker("<borrowed>"));
                break;
            };
            list.entry(&NodeDebug(&data));
            current = data.hidden.clone();
        }
        list.finish()
    }
}
impl<H: fmt::Debug> fmt::Debug for EffectInstance<H> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // The derived `Debug` recursed through `hidden`, so
        // formatting a deep hidden chain overflowed the stack and
        // a cyclic chain never terminated, even though
        // `update`/`tick_down`/`PartialEq`/drop already walk the
        // chain iteratively. List the chain flat instead (see
        // `HiddenDebug`), and report a mutably borrowed instance
        // rather than panicking in `borrow`, as `RefCell`'s own
        // `Debug` does.
        let Ok(data) = self.0.try_borrow() else {
            return f.write_str("EffectInstance(<borrowed>)");
        };
        f.debug_struct("EffectInstance")
            .field("effect", &data.effect)
            .field("details", &data.details)
            .field(
                "hidden",
                &HiddenDebug {
                    first: data.hidden.as_ref(),
                    root: Rc::as_ptr(&self.0) as usize,
                },
            )
            .field("blend", &data.blend)
            .finish()
    }
}
impl<H> Clone for EffectInstance<H> {
    fn clone(&self) -> Self {
        Self(self.0.clone())
    }
}
impl<H> Drop for EffectInstance<H> {
    fn drop(&mut self) {
        // The derived drop recurses through `hidden`, so dropping a
        // deep hidden chain (constructible through the public API
        // and raw, unclamped amplifiers) overflows the stack where
        // Java's GC would not. Unlink the chain iteratively instead,
        // stopping at any node still shared with another alias.
        if Rc::strong_count(&self.0) != 1 {
            return;
        }
        let Ok(mut data) = self.0.try_borrow_mut() else {
            return;
        };
        let mut hidden = data.hidden.take();
        drop(data);
        while let Some(node) = hidden {
            if Rc::strong_count(&node.0) != 1 {
                break;
            }
            let Ok(mut data) = node.0.try_borrow_mut() else {
                break;
            };
            hidden = data.hidden.take();
            drop(data);
            // `node` drops here with `hidden` already taken, so its
            // own drop does not recurse into the rest of the chain.
        }
    }
}
impl<H> EffectInstance<H> {
    pub fn new(effect: H, mut details: Details, hidden: Option<Self>) -> Self {
        details.amplifier = details.amplifier.clamp(0, 255);
        Self(Rc::new(RefCell::new(EffectData {
            effect,
            details,
            hidden,
            blend: BlendState::default(),
        })))
    }
    pub fn read(&self) -> Ref<'_, EffectData<H>> {
        self.0.borrow()
    }
    pub fn write(&self) -> RefMut<'_, EffectData<H>> {
        self.0.borrow_mut()
    }
    pub fn same_reference(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.0, &other.0)
    }
    // Only the tests call this now that `tick_server` reads the
    // duration once for its remaining/infinite checks.
    #[cfg(test)]
    fn infinite(&self) -> bool {
        self.read().details.duration == -1
    }
    fn ends_within(&self, limit: i32) -> bool {
        // One borrow instead of `infinite()` plus a second read;
        // -1 is the only infinite duration, other negatives are
        // already ended and so end within any non-negative limit.
        let duration = self.read().details.duration;
        duration != -1 && duration <= limit
    }
    fn has_remaining(&self) -> bool {
        let duration = self.read().details.duration;
        duration == -1 || duration > 0
    }
    fn shorter_than(&self, other: &Self) -> bool {
        // One borrow per side instead of two. An infinite `self`
        // still short-circuits without touching `other` at all.
        let duration = self.read().details.duration;
        if duration == -1 {
            return false;
        }
        let other_duration = other.read().details.duration;
        other_duration == -1 || duration < other_duration
    }
    // No caller in the live tree (only `scaled` below, itself
    // caller-less); kept crate-private for Horizon parity, not
    // production surface.
    #[allow(dead_code)]
    pub(crate) fn map_duration<T>(
        &self,
        mapper: impl FnOnce(i32) -> Result<i32, T>,
    ) -> Result<i32, T> {
        let duration = self.read().details.duration;
        if duration == -1 || duration == 0 {
            Ok(duration)
        } else {
            mapper(duration)
        }
    }
    pub fn copy_blend_from(&self, other: &Self) {
        let blend = other.read().blend;
        self.write().blend = blend;
    }
}
impl<H: Clone> EffectInstance<H> {
    pub fn copy_instance(&self) -> Self {
        let data = self.read();
        Self(Rc::new(RefCell::new(EffectData {
            effect: data.effect.clone(),
            details: data.details,
            hidden: None,
            blend: BlendState::default(),
        })))
    }
    /// No caller in the live tree; crate-private Horizon parity only.
    #[allow(dead_code)]
    pub(crate) fn scaled(&self, factor: f32) -> Self {
        let result = self.copy_instance();
        let duration = result
            .map_duration::<std::convert::Infallible>(|duration| {
                let v = duration as f32 * factor;
                let floor = f64::from(v).floor() as i32;
                Ok(floor.max(1))
            })
            .unwrap();
        result.write().details.duration = duration;
        result
    }
    /// Updates details and the shared hidden chain. As in vanilla, differing
    /// effect holders do not prevent an update; diagnostic logging is external.
    pub fn update(&self, incoming: &Self) -> bool {
        // Vanilla recurses into the hidden chain for a weaker,
        // longer incoming effect. That recursion overflows the
        // stack on a deep hidden chain (constructible through the
        // public API, as with `tick_down`/drop), so descend
        // iteratively instead. Semantics are unchanged: every
        // descended level still syncs its ambient/visible/show_icon
        // flags from `incoming` deepest-first after the descent,
        // each level's ambient sync keys off that level's own
        // `changed`, and only the root level's `changed` is
        // returned (a hidden-only change is discarded, as vanilla
        // discards the recursive call's result).
        fn sync_flags<H>(
            node: &EffectInstance<H>,
            incoming: &EffectInstance<H>,
            changed: bool,
        ) -> bool {
            let mut changed = changed;
            let incoming = incoming.read().details;
            let mut data = node.write();
            if (!incoming.ambient && data.details.ambient) || changed {
                data.details.ambient = incoming.ambient;
                changed = true;
            }
            if incoming.visible != data.details.visible {
                data.details.visible = incoming.visible;
                changed = true;
            }
            if incoming.show_icon != data.details.show_icon {
                data.details.show_icon = incoming.show_icon;
                changed = true;
            }
            changed
        }
        // Descended ancestors, root first. The first few are kept
        // on the stack (as with the seen buffers in
        // `tick_down`/`PartialEq`) so a short descent allocates
        // nothing; only a longer descent spills into a `Vec`.
        // Previously every descent allocated that `Vec` on its
        // first push, even for a single hidden level.
        let mut path_stack: [Option<EffectInstance<H>>; 8] = Default::default();
        let mut path_len = 0usize;
        let mut path_overflow: Vec<EffectInstance<H>> = Vec::new();
        // A cyclic hidden chain (constructible through `write`, as
        // `PartialEq` notes) would otherwise descend forever,
        // growing the path without bound; stopping at the first
        // repeat leaves the chain untouched and still syncs flags
        // at every distinct level on the way back up. The distinct
        // nodes descended through are exactly the path plus `node`,
        // so a short descent checks repeats against those directly
        // and allocates no set; only a longer descent spills into
        // a `HashSet` (as in `tick_down`) to stay linear.
        let mut seen: Option<HashSet<usize>> = None;
        let mut node = self.clone();
        let mut node_changed = false;
        // One snapshot of the incoming details for the whole
        // descent and one borrow of each descended node's details,
        // instead of re-borrowing both sides for the amplifier
        // comparison, `shorter_than`, and the equal-amplifier
        // check at every level (up to five borrows per level).
        // No user code runs during the descent itself, so the
        // snapshot cannot go stale there; the only user code in
        // the loop is the effect clone inside `copy_instance` on
        // a terminal branch, after which the stronger branch
        // still re-reads the source details below and
        // `sync_flags` still re-reads `incoming` per level, so a
        // clone that mutates the instance is observed exactly
        // where it was before. The shorter-than tests are inlined
        // from the snapshots with `shorter_than`'s exact `-1`
        // semantics: an infinite side is never shorter, and a
        // finite side is always shorter than an infinite one.
        let incoming_details = incoming.read().details;
        loop {
            let node_details = node.read().details;
            if incoming_details.amplifier > node_details.amplifier {
                if incoming_details.duration != -1
                    && (node_details.duration == -1
                        || incoming_details.duration < node_details.duration)
                {
                    let old_hidden = node.read().hidden.clone();
                    let hidden = node.copy_instance();
                    hidden.write().hidden = old_hidden;
                    node.write().hidden = Some(hidden);
                }
                let source = incoming.read().details;
                let mut data = node.write();
                data.details.amplifier = source.amplifier;
                data.details.duration = source.duration;
                node_changed = true;
                break;
            } else if node_details.duration != -1
                && (incoming_details.duration == -1
                    || node_details.duration < incoming_details.duration)
            {
                if incoming_details.amplifier == node_details.amplifier {
                    node.write().details.duration = incoming_details.duration;
                    node_changed = true;
                    break;
                }
                let hidden = node.read().hidden.clone();
                if let Some(hidden) = hidden {
                    let hidden_ptr = Rc::as_ptr(&hidden.0) as usize;
                    let repeated = if let Some(set) = &mut seen {
                        !set.insert(hidden_ptr)
                    } else if path_len + path_overflow.len() < 8 {
                        hidden_ptr == Rc::as_ptr(&node.0) as usize
                            || path_stack[..path_len].iter().flatten().any(|ancestor| {
                                Rc::as_ptr(&ancestor.0) as usize == hidden_ptr
                            })
                    } else {
                        // Sized up front: the flattened stack
                        // iterator gives `collect` no useful lower
                        // bound, so it would grow the table (and
                        // reallocate) several times on a deep
                        // descent.
                        let mut set: HashSet<usize> = HashSet::with_capacity(16);
                        set.extend(
                            path_stack[..path_len]
                                .iter()
                                .flatten()
                                .chain(path_overflow.iter())
                                .map(|ancestor| Rc::as_ptr(&ancestor.0) as usize),
                        );
                        set.insert(Rc::as_ptr(&node.0) as usize);
                        let repeated = !set.insert(hidden_ptr);
                        seen = Some(set);
                        repeated
                    };
                    if repeated {
                        break;
                    }
                    if path_len < path_stack.len() {
                        path_stack[path_len] = Some(node);
                        path_len += 1;
                    } else {
                        // Reserve once on spill so a deep descent
                        // does not realloc-grow from empty.
                        if path_overflow.is_empty() {
                            path_overflow.reserve(8);
                        }
                        path_overflow.push(node);
                    }
                    node = hidden;
                    continue;
                }
                node.write().hidden = Some(incoming.copy_instance());
                break;
            } else {
                break;
            }
        }
        // Deepest level first, as the recursion unwound: overflow
        // ancestors (the deepest) in reverse, then the stack
        // ancestors in reverse. Ancestors never took a mutating
        // branch (they descended), so their own `changed` starts
        // false. The root is the last ancestor synced (or `node`
        // itself when nothing descended), so its result is the
        // one left in `root_changed`.
        let mut root_changed = sync_flags(&node, incoming, node_changed);
        let ancestors = path_overflow.into_iter().rev().chain(
            path_stack[..path_len]
                .iter_mut()
                .rev()
                .map(|slot| slot.take().unwrap()),
        );
        for ancestor in ancestors {
            root_changed = sync_flags(&ancestor, incoming, false);
        }
        root_changed
    }
}
impl<H: PartialEq> PartialEq for EffectInstance<H> {
    fn eq(&self, other: &Self) -> bool {
        // Vanilla `equals` recurses into `hiddenEffect`. That
        // recursion overflows the stack on a deep hidden chain
        // (constructible through the public API, as with
        // `update`/`tick_down`/drop) and never terminates on a
        // cyclic chain built through `write`, so walk the chain
        // iteratively instead. A repeated pair of nodes means the
        // walk has entered a cycle whose pairs have all matched
        // already, so the two chains are equal from there on. The
        // first few pairs are tracked on the stack (as in
        // `tick_down`) so the common short chain allocates nothing;
        // only a longer walk spills into a `HashSet`.
        let mut a = self.clone();
        let mut b = other.clone();
        let mut seen = [(0usize, 0usize); 8];
        let mut seen_len = 0;
        let mut overflow: Option<HashSet<(usize, usize)>> = None;
        loop {
            if Rc::ptr_eq(&a.0, &b.0) {
                return true;
            }
            let pair = (Rc::as_ptr(&a.0) as usize, Rc::as_ptr(&b.0) as usize);
            let repeated = if let Some(set) = &mut overflow {
                !set.insert(pair)
            } else if seen[..seen_len].contains(&pair) {
                true
            } else if seen_len < seen.len() {
                seen[seen_len] = pair;
                seen_len += 1;
                false
            } else {
                let mut set: HashSet<(usize, usize)> = seen.iter().copied().collect();
                let repeated = !set.insert(pair);
                overflow = Some(set);
                repeated
            };
            if repeated {
                return true;
            }
            let (a_hidden, b_hidden) = {
                let a_data = a.read();
                let b_data = b.read();
                if a_data.effect != b_data.effect || a_data.details != b_data.details {
                    return false;
                }
                (a_data.hidden.clone(), b_data.hidden.clone())
            };
            match (a_hidden, b_hidden) {
                (None, None) => return true,
                (Some(next_a), Some(next_b)) => {
                    a = next_a;
                    b = next_b;
                }
                _ => return false,
            }
        }
    }
}
impl<H: Eq> Eq for EffectInstance<H> {}

pub trait TickWorld<H> {
    type Error;
    type Level: Copy;
    fn actor_tick_count(&self) -> i32;
    fn should_apply(
        &mut self,
        effect: H,
        time: i32,
        amplifier: i32,
        instance: &EffectInstance<H>,
    ) -> Result<bool, Self::Error>;
    fn apply_tick(
        &mut self,
        effect: H,
        level: Self::Level,
        amplifier: i32,
        instance: &EffectInstance<H>,
    ) -> Result<bool, Self::Error>;
    fn downgraded(&mut self, instance: &EffectInstance<H>) -> Result<(), Self::Error>;
}
pub trait BlendWorld<H> {
    type Error;
    fn advance_ticks(
        &mut self,
        effect: H,
        instance: &EffectInstance<H>,
    ) -> Result<i32, Self::Error>;
    fn duration_ticks(
        &mut self,
        effect: H,
        blending_in: bool,
        instance: &EffectInstance<H>,
    ) -> Result<i32, Self::Error>;
}
fn float_clamp(v: f32, lo: f32, hi: f32) -> f32 {
    if v < lo {
        lo
    } else if v.is_nan() || hi.is_nan() {
        f32::NAN
    } else if v == 0.0 && hi == 0.0 {
        f32::from_bits(v.to_bits() | hi.to_bits())
    } else {
        v.min(hi)
    }
}
impl<H> EffectInstance<H> {
    fn tick_down(&self) {
        // Horizon `tickDownDuration` recurses into the hidden chain
        // and decrements every non-infinite duration, including a
        // hidden effect that reaches 0 while its parent still runs:
        // it crosses to -1 (infinite) and is promoted as such on
        // downgrade. Guarding 0 here diverged from the copy and
        // expired such hidden effects instead. The walk is iterative
        // (each node's decrement is independent, so order is
        // unobservable) because recursion overflows the stack on a
        // deep hidden chain. A cyclic chain (constructible through
        // `write`, as `PartialEq` notes) must also terminate: each
        // distinct node ticks down exactly once and the walk stops
        // at the first repeat. The first few pointers are tracked
        // on the stack so the common short chain allocates nothing.
        let mut node = self.clone();
        let mut seen = [0usize; 8];
        let mut seen_len = 0;
        let mut overflow: Option<HashSet<usize>> = None;
        loop {
            let ptr = Rc::as_ptr(&node.0) as usize;
            let repeated = if let Some(set) = &mut overflow {
                !set.insert(ptr)
            } else if seen[..seen_len].contains(&ptr) {
                true
            } else if seen_len < seen.len() {
                seen[seen_len] = ptr;
                seen_len += 1;
                false
            } else {
                let mut set: HashSet<usize> = seen.iter().copied().collect();
                let repeated = !set.insert(ptr);
                overflow = Some(set);
                repeated
            };
            if repeated {
                break;
            }
            // Clone the hidden link and decrement under the same
            // borrow; the decrement cannot affect the cloned link.
            let hidden = {
                let mut data = node.write();
                if data.details.duration != -1 {
                    data.details.duration = data.details.duration.wrapping_sub(1);
                }
                data.hidden.clone()
            };
            match hidden {
                Some(next) => node = next,
                None => break,
            }
        }
    }
    fn downgrade(&self) -> bool {
        // One borrow to check expiry and clone the hidden link
        // (a non-expired instance still never touches `hidden`),
        // and one borrow of the hidden node for both fields.
        let hidden = {
            let data = self.read();
            if data.details.duration != 0 {
                return false;
            }
            data.hidden.clone()
        };
        if let Some(hidden) = hidden {
            let (details, next) = {
                let hidden_data = hidden.read();
                (hidden_data.details, hidden_data.hidden.clone())
            };
            let mut data = self.write();
            data.details = details;
            data.hidden = next;
            true
        } else {
            false
        }
    }
    /// Entity.isRemoved is a final field-based query. Removal snaps the
    /// previous factor before interpolation, including for non-finite partials.
    pub fn blend_factor(&self, partial: f32, actor_removed: bool) -> f32 {
        let mut data = self.write();
        if actor_removed {
            data.blend.previous = data.blend.factor;
        }
        data.blend.previous + partial * (data.blend.factor - data.blend.previous)
    }
}
impl<H: Clone> EffectInstance<H> {
    pub fn tick_server<W: TickWorld<H>>(
        &self,
        world: &mut W,
        level: W::Level,
    ) -> Result<bool, W::Error> {
        // One borrow for the remaining/infinite/duration reads and
        // one per effect/amplifier pair, instead of a borrow per
        // field on this per-tick path. The borrow points stay on
        // the same sides of the world callbacks as before, so a
        // callback that mutates the instance (through the passed
        // reference or an alias) is still observed exactly where
        // it was: `actor_tick_count` before the first
        // effect/amplifier read, `should_apply` before the second.
        let duration = self.read().details.duration;
        if duration != -1 && duration <= 0 {
            return Ok(false);
        }
        let time = if duration == -1 {
            world.actor_tick_count()
        } else {
            duration
        };
        let (effect, amplifier) = {
            let data = self.read();
            (data.effect.clone(), data.details.amplifier)
        };
        if world.should_apply(effect, time, amplifier, self)? {
            let (effect, amplifier) = {
                let data = self.read();
                (data.effect.clone(), data.details.amplifier)
            };
            if !world.apply_tick(effect, level, amplifier, self)? {
                return Ok(false);
            }
        }
        self.tick_down();
        if self.downgrade() {
            world.downgraded(self)?;
        }
        Ok(self.has_remaining())
    }
    fn blend_has_effect<W: BlendWorld<H>>(&self, world: &mut W) -> Result<bool, W::Error> {
        let effect = self.read().effect.clone();
        let advance = world.advance_ticks(effect, self)?;
        Ok(!self.ends_within(advance))
    }
    /// No caller in the live tree; crate-private Horizon parity only.
    #[allow(dead_code)]
    pub(crate) fn skip_blending<W: BlendWorld<H>>(
        &self,
        world: &mut W,
    ) -> Result<(), W::Error> {
        let target = if self.blend_has_effect(world)? {
            1.0
        } else {
            0.0
        };
        self.write().blend = BlendState {
            factor: target,
            previous: target,
        };
        Ok(())
    }
    pub fn tick_client<W: BlendWorld<H>>(&self, world: &mut W) -> Result<(), W::Error> {
        if self.has_remaining() {
            self.tick_down();
            self.downgrade();
        }
        // One write borrow for the previous-factor snapshot, and
        // one read borrow for the at-target check plus the effect
        // clone (still cloned only when not already at target, and
        // still after `blend_has_effect`'s callback).
        {
            let mut data = self.write();
            data.blend.previous = data.blend.factor;
        }
        let has_effect = self.blend_has_effect(world)?;
        let target = if has_effect { 1.0 } else { 0.0 };
        let effect = {
            let data = self.read();
            if data.blend.factor == target {
                return Ok(());
            }
            data.effect.clone()
        };
        let ticks = world.duration_ticks(effect, has_effect, self)?;
        if ticks <= 0 {
            self.write().blend.factor = target;
        } else {
            let step = 1.0 / ticks as f32;
            let mut data = self.write();
            data.blend.factor += float_clamp(target - data.blend.factor, -step, step);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn details(amplifier: i32, duration: i32) -> Details {
        Details {
            duration,
            amplifier,
            ambient: false,
            visible: true,
            show_icon: true,
        }
    }
    fn inst(amplifier: i32, duration: i32) -> EffectInstance<&'static str> {
        EffectInstance::new("speed", details(amplifier, duration), None)
    }

    #[test]
    fn new_clamps_amplifier_and_clone_shares_identity() {
        let a = inst(300, 100);
        assert_eq!(a.read().details.amplifier, 255);
        assert_eq!(inst(-2, 100).read().details.amplifier, 0);
        let alias = a.clone();
        assert!(a.same_reference(&alias));
        alias.write().details.duration = 42;
        assert_eq!(a.read().details.duration, 42);
    }

    #[test]
    fn duration_helpers_handle_infinite_zero_and_negative_durations() {
        // -1 is the only infinite duration; other negatives have
        // already ended. These pin the single-borrow helpers
        // against the multi-read forms they replaced.
        let infinite = inst(0, -1);
        assert!(infinite.infinite());
        assert!(infinite.has_remaining());
        assert!(!infinite.ends_within(i32::MAX));
        assert!(!infinite.shorter_than(&inst(0, 0)));
        assert!(inst(0, i32::MAX).shorter_than(&infinite));
        // An infinite instance short-circuits without borrowing
        // `other`, so a mutably borrowed `other` does not panic.
        let borrowed = inst(0, 100);
        let guard = borrowed.write();
        assert!(!infinite.shorter_than(&borrowed));
        drop(guard);

        let expired = inst(0, 0);
        assert!(!expired.has_remaining());
        assert!(expired.ends_within(0));
        assert!(!expired.ends_within(-1));

        let negative = inst(0, -2);
        assert!(!negative.infinite());
        assert!(!negative.has_remaining());
        assert!(negative.ends_within(0));
        assert!(negative.shorter_than(&inst(0, 100)));

        assert!(inst(0, 50).shorter_than(&inst(0, 100)));
        assert!(!inst(0, 100).shorter_than(&inst(0, 100)));
        assert!(!inst(0, 100).shorter_than(&inst(0, 50)));
        assert!(inst(0, 50).ends_within(50));
        assert!(!inst(0, 51).ends_within(50));
    }

    #[test]
    fn copy_instance_drops_hidden_and_blend() {
        let hidden = inst(0, 500);
        let a = EffectInstance::new("speed", details(1, 100), Some(hidden));
        a.write().blend = BlendState {
            factor: 0.8,
            previous: 0.5,
        };
        let copy = a.copy_instance();
        assert!(!a.same_reference(&copy));
        assert!(copy.read().hidden.is_none());
        assert_eq!(copy.read().blend.factor, 0.0);
        assert_eq!(copy.read().details, a.read().details);
        // Details match, but the dropped hidden chain makes them unequal.
        assert_ne!(a, copy);
    }

    #[test]
    fn equality_considers_hidden_effect() {
        // Vanilla `MobEffectInstance.equals` compares `hiddenEffect`
        // too: identical visible details with a different (or absent)
        // hidden chain are not equal.
        let plain = inst(1, 100);
        let with_hidden =
            EffectInstance::new("speed", details(1, 100), Some(inst(0, 500)));
        let same_hidden =
            EffectInstance::new("speed", details(1, 100), Some(inst(0, 500)));
        let other_hidden =
            EffectInstance::new("speed", details(1, 100), Some(inst(0, 900)));
        assert_ne!(plain, with_hidden);
        assert_eq!(with_hidden, same_hidden);
        assert_ne!(with_hidden, other_hidden);
    }

    #[test]
    fn equality_walks_deep_and_cyclic_hidden_chains_without_recursion() {
        // Recursive `equals` overflows the stack (aborting the
        // process) at this depth, like the recursive
        // `update`/`tick_down`/drop fixed in this file. Plain
        // `assert!` avoids formatting the chains with the derived
        // recursive `Debug` if a comparison ever fails.
        let innermost_a = inst(0, 100);
        let innermost_b = inst(0, 100);
        let mut chain_a = innermost_a.clone();
        let mut chain_b = innermost_b.clone();
        for _ in 0..100_000 {
            chain_a = EffectInstance::new("speed", details(1, 100), Some(chain_a));
            chain_b = EffectInstance::new("speed", details(1, 100), Some(chain_b));
        }
        assert!(chain_a == chain_b);
        // A difference at the very end of the chain is still seen.
        innermost_b.write().details.duration = 101;
        assert!(chain_a != chain_b);
        drop(chain_a);
        drop(chain_b);

        // A cyclic chain (only constructible through `write`)
        // terminates instead of recursing forever.
        let cycle_a = inst(1, 100);
        cycle_a.write().hidden = Some(cycle_a.clone());
        let cycle_b = inst(1, 100);
        cycle_b.write().hidden = Some(cycle_b.clone());
        assert!(cycle_a == cycle_b);
        cycle_b.write().details.duration = 101;
        assert!(cycle_a != cycle_b);
    }

    #[test]
    fn equality_seen_buffer_boundary_and_long_cycle() {
        // Regression for the stack-buffered seen set in `eq`: chains
        // at and past the buffer size (8 pairs) must still compare
        // every node, and a cycle longer than the buffer must still
        // terminate once the walk spills into the overflow set.
        fn chain(len: usize, innermost_duration: i32) -> EffectInstance<&'static str> {
            let mut node = inst(0, innermost_duration);
            for _ in 1..len {
                node = EffectInstance::new("speed", details(1, 100), Some(node));
            }
            node
        }
        for len in [1, 8, 9, 20] {
            assert!(chain(len, 100) == chain(len, 100), "len {len}");
            assert!(chain(len, 100) != chain(len, 101), "len {len}");
        }

        fn cycle(len: usize) -> Vec<EffectInstance<&'static str>> {
            let nodes: Vec<_> = (0..len).map(|_| inst(1, 100)).collect();
            for index in 0..len {
                nodes[index].write().hidden = Some(nodes[(index + 1) % len].clone());
            }
            nodes
        }
        let cycle_a = cycle(12);
        let cycle_b = cycle(12);
        assert!(cycle_a[0] == cycle_b[0]);
        cycle_b[5].write().details.duration = 101;
        assert!(cycle_a[0] != cycle_b[0]);
    }

    #[test]
    fn update_stronger_shorter_pushes_current_to_hidden() {
        let current = inst(0, 500);
        assert!(current.update(&inst(1, 100)));
        let data = current.read();
        assert_eq!((data.details.amplifier, data.details.duration), (1, 100));
        let hidden = data.hidden.as_ref().expect("hidden pushed");
        assert_eq!(
            (hidden.read().details.amplifier, hidden.read().details.duration),
            (0, 500)
        );
    }

    #[test]
    fn update_equal_amplifier_longer_extends_without_hidden() {
        let current = inst(1, 100);
        assert!(current.update(&inst(1, 300)));
        assert_eq!(current.read().details.duration, 300);
        assert!(current.read().hidden.is_none());
        // Shorter equal-amplifier incoming changes nothing.
        assert!(!current.update(&inst(1, 50)));
        assert_eq!(current.read().details.duration, 300);
    }

    #[test]
    fn update_weaker_longer_goes_to_hidden() {
        let current = inst(2, 100);
        current.update(&inst(0, 900));
        let data = current.read();
        assert_eq!((data.details.amplifier, data.details.duration), (2, 100));
        let hidden = data.hidden.as_ref().expect("hidden stored");
        assert_eq!(
            (hidden.read().details.amplifier, hidden.read().details.duration),
            (0, 900)
        );
    }

    #[test]
    fn update_infinite_and_negative_durations_keep_shorter_semantics() {
        // Regression for inlining the shorter-than tests from
        // detail snapshots in `update`: `-1` is the only infinite
        // duration, so a stronger infinite grant never pushes the
        // current effect to hidden (the existing hidden chain is
        // preserved), a stronger finite grant against an infinite
        // current does push it, and other negative durations
        // compare as ordinary already-ended values.
        let hidden = inst(0, 500);
        let current = EffectInstance::new("speed", details(1, 100), Some(hidden.clone()));
        assert!(current.update(&inst(2, -1)));
        let data = current.read();
        assert_eq!((data.details.amplifier, data.details.duration), (2, -1));
        assert!(data.hidden.as_ref().unwrap().same_reference(&hidden));
        drop(data);

        let current = inst(1, -1);
        assert!(current.update(&inst(2, 100)));
        let data = current.read();
        assert_eq!((data.details.amplifier, data.details.duration), (2, 100));
        let pushed = data.hidden.as_ref().expect("infinite current pushed");
        assert_eq!(
            (pushed.read().details.amplifier, pushed.read().details.duration),
            (1, -1)
        );
        drop(data);

        // Stronger but already ended (-2) is shorter than a finite
        // current, so the current effect is pushed to hidden.
        let current = inst(1, 100);
        assert!(current.update(&inst(2, -2)));
        let data = current.read();
        assert_eq!((data.details.amplifier, data.details.duration), (2, -2));
        assert_eq!(data.hidden.as_ref().unwrap().read().details.duration, 100);
        drop(data);

        // Stronger finite against an already-ended current is not
        // shorter, so nothing is pushed over the existing hidden.
        let hidden = inst(0, 500);
        let current = EffectInstance::new("speed", details(1, -2), Some(hidden.clone()));
        assert!(current.update(&inst(2, 50)));
        let data = current.read();
        assert_eq!((data.details.amplifier, data.details.duration), (2, 50));
        assert!(data.hidden.as_ref().unwrap().same_reference(&hidden));
        drop(data);

        // Equal amplifier: infinite extends finite, finite never
        // shortens infinite, and negatives compare ordinarily.
        let current = inst(1, 100);
        assert!(current.update(&inst(1, -1)));
        assert_eq!(current.read().details.duration, -1);
        assert!(!current.update(&inst(1, 9_999)));
        assert_eq!(current.read().details.duration, -1);
        let current = inst(1, -5);
        assert!(current.update(&inst(1, -2)));
        assert_eq!(current.read().details.duration, -2);
        assert!(!current.update(&inst(1, -5)));
        assert_eq!(current.read().details.duration, -2);

        // Weaker infinite is stored hidden under a finite current,
        // but an infinite current is never shorter, so a weaker
        // grant against it stores nothing.
        let current = inst(2, 100);
        assert!(!current.update(&inst(0, -1)));
        let data = current.read();
        assert_eq!((data.details.amplifier, data.details.duration), (2, 100));
        let stored = data.hidden.as_ref().expect("weaker infinite stored");
        assert_eq!(
            (stored.read().details.amplifier, stored.read().details.duration),
            (0, -1)
        );
        drop(data);
        let current = inst(2, -1);
        assert!(!current.update(&inst(0, 9_999)));
        assert!(current.read().hidden.is_none());
    }

    #[test]
    fn update_path_stack_boundary_syncs_flags_and_returns_root_result() {
        // Regression for stack-buffering the descended ancestors
        // in `update` (8 on the stack, then a `Vec` overflow):
        // descents that fill the buffer exactly and spill past it
        // must still store the grant at the chain's end, sync
        // flags at every level deepest-first, leave every link
        // untouched, and return the root level's `changed`.
        for len in [8, 9, 10, 12] {
            let nodes: Vec<_> = (0..len).map(|_| inst(1, 100)).collect();
            for index in 0..len - 1 {
                nodes[index].write().hidden = Some(nodes[index + 1].clone());
            }
            for node in &nodes {
                node.write().details.visible = false;
            }
            // Root's own flag sync changes it, so the result is
            // true even though the grant itself lands hidden.
            assert!(nodes[0].update(&inst(0, 900)), "len {len}");
            for index in 0..len {
                assert!(nodes[index].read().details.visible, "len {len}");
                if index + 1 < len {
                    assert!(
                        nodes[index]
                            .read()
                            .hidden
                            .as_ref()
                            .unwrap()
                            .same_reference(&nodes[index + 1]),
                        "len {len}"
                    );
                }
            }
            let stored = nodes[len - 1]
                .read()
                .hidden
                .clone()
                .expect("grant stored at chain end");
            assert_eq!(
                (stored.read().details.amplifier, stored.read().details.duration),
                (0, 900),
                "len {len}"
            );
        }

        // Root flags already match: deeper flag changes across
        // the buffer boundary are still discarded, as vanilla
        // discards the recursive call's result.
        for len in [9, 10] {
            let nodes: Vec<_> = (0..len).map(|_| inst(1, 100)).collect();
            for index in 0..len - 1 {
                nodes[index].write().hidden = Some(nodes[index + 1].clone());
            }
            for node in &nodes[1..] {
                node.write().details.visible = false;
            }
            assert!(!nodes[0].update(&inst(0, 900)), "len {len}");
            for node in &nodes {
                assert!(node.read().details.visible, "len {len}");
            }
        }

        // Cycles whose descent fills/spills the buffer still stop
        // at the repeat with links untouched and flags synced at
        // every distinct level.
        for len in [9, 10] {
            let nodes: Vec<_> = (0..len).map(|_| inst(1, 100)).collect();
            for index in 0..len {
                nodes[index].write().hidden = Some(nodes[(index + 1) % len].clone());
                nodes[index].write().details.visible = false;
            }
            assert!(nodes[0].update(&inst(0, 900)), "cycle len {len}");
            for index in 0..len {
                assert!(nodes[index].read().details.visible, "cycle len {len}");
                assert!(
                    nodes[index]
                        .read()
                        .hidden
                        .as_ref()
                        .unwrap()
                        .same_reference(&nodes[(index + 1) % len]),
                    "cycle len {len}"
                );
            }
        }
    }

    #[test]
    fn update_descends_deep_hidden_chain_without_recursion() {
        // A weaker, longer incoming effect descends the whole
        // hidden chain: recursive `update` overflows the stack
        // (aborting the process) at this depth, like the recursive
        // `tick_down`/drop fixed below.
        let innermost = inst(1, 100);
        let mut chain = innermost.clone();
        let mut middle = innermost.clone();
        for depth in 0..100_000 {
            chain = EffectInstance::new("speed", details(1, 100), Some(chain));
            if depth == 50_000 {
                middle = chain.clone();
            }
        }
        middle.write().details.visible = false;
        // Root flags already match the incoming effect, and vanilla
        // discards the hidden levels' result, so this reports no
        // change even though the grant lands at the chain's end.
        assert!(!chain.update(&inst(0, 900)));
        assert_eq!(
            (chain.read().details.amplifier, chain.read().details.duration),
            (1, 100)
        );
        let stored = innermost
            .read()
            .hidden
            .clone()
            .expect("grant stored at chain end");
        assert_eq!(
            (stored.read().details.amplifier, stored.read().details.duration),
            (0, 900)
        );
        // Flag sync still runs at every descended level.
        assert!(middle.read().details.visible);
    }

    #[test]
    fn update_descent_seen_boundary_and_long_cycle() {
        // Regression for the allocation-free repeat check in
        // `update`: descents at and past the spill threshold (8
        // ancestors) must still store a weaker, longer grant at
        // the chain's end, and cycles at and past the threshold
        // must still terminate with the chain untouched.
        for len in [1, 2, 8, 9, 10, 20] {
            let innermost = inst(1, 100);
            let mut chain = innermost.clone();
            for _ in 1..len {
                chain = EffectInstance::new("speed", details(1, 100), Some(chain));
            }
            assert!(!chain.update(&inst(0, 900)), "len {len}");
            let stored = innermost.read().hidden.clone().expect("grant stored");
            assert_eq!(
                (stored.read().details.amplifier, stored.read().details.duration),
                (0, 900),
                "len {len}"
            );
        }

        for len in [8, 9, 12] {
            let nodes: Vec<_> = (0..len).map(|_| inst(1, 100)).collect();
            for index in 0..len {
                nodes[index].write().hidden = Some(nodes[(index + 1) % len].clone());
                nodes[index].write().details.visible = false;
            }
            assert!(nodes[0].update(&inst(0, 900)), "cycle len {len}");
            for index in 0..len {
                assert!(nodes[index].read().details.visible, "cycle len {len}");
                assert!(
                    nodes[index]
                        .read()
                        .hidden
                        .as_ref()
                        .unwrap()
                        .same_reference(&nodes[(index + 1) % len]),
                    "cycle len {len}"
                );
            }
        }
    }

    struct Server {
        applied: Vec<(i32, i32)>,
        downgrades: usize,
        actor_ticks: i32,
        apply_result: bool,
    }
    impl TickWorld<&'static str> for Server {
        type Error = ();
        type Level = ();
        fn actor_tick_count(&self) -> i32 {
            self.actor_ticks
        }
        fn should_apply(
            &mut self,
            _e: &'static str,
            time: i32,
            amplifier: i32,
            _i: &EffectInstance<&'static str>,
        ) -> Result<bool, ()> {
            self.applied.push((time, amplifier));
            Ok(true)
        }
        fn apply_tick(
            &mut self,
            _e: &'static str,
            _l: (),
            _a: i32,
            _i: &EffectInstance<&'static str>,
        ) -> Result<bool, ()> {
            Ok(self.apply_result)
        }
        fn downgraded(&mut self, _i: &EffectInstance<&'static str>) -> Result<(), ()> {
            self.downgrades += 1;
            Ok(())
        }
    }
    fn server() -> Server {
        Server {
            applied: Vec::new(),
            downgrades: 0,
            actor_ticks: 777,
            apply_result: true,
        }
    }

    #[test]
    fn tick_server_decrements_and_downgrades_to_hidden() {
        let hidden = inst(0, 500);
        let a = EffectInstance::new("speed", details(1, 1), Some(hidden));
        let mut world = server();
        assert!(a.tick_server(&mut world, ()).unwrap());
        assert_eq!(world.applied, vec![(1, 1)]);
        assert_eq!(world.downgrades, 1);
        let data = a.read();
        // Hidden ticked down alongside, then promoted on expiry.
        assert_eq!((data.details.amplifier, data.details.duration), (0, 499));
        assert!(data.hidden.is_none());
    }

    #[test]
    fn tick_server_hidden_crossing_zero_becomes_infinite() {
        // Horizon parity: the hidden chain ticks down alongside the
        // parent with no stop at 0, so a hidden effect shorter than
        // the parent's remaining duration crosses 0 to -1 and is
        // promoted as infinite when the parent expires.
        let hidden = inst(0, 1);
        let a = EffectInstance::new("speed", details(2, 3), Some(hidden));
        let mut world = server();
        assert!(a.tick_server(&mut world, ()).unwrap());
        assert_eq!(
            a.read().hidden.as_ref().unwrap().read().details.duration,
            0
        );
        assert!(a.tick_server(&mut world, ()).unwrap());
        assert_eq!(
            a.read().hidden.as_ref().unwrap().read().details.duration,
            -1
        );
        // Parent expires: infinite hidden effect is promoted, so the
        // instance still has remaining duration.
        assert!(a.tick_server(&mut world, ()).unwrap());
        assert_eq!(world.downgrades, 1);
        let data = a.read();
        assert_eq!((data.details.amplifier, data.details.duration), (0, -1));
        assert!(data.hidden.is_none());
    }

    #[test]
    fn tick_server_expired_and_failed_apply_do_not_tick_down() {
        let expired = inst(0, 0);
        let mut world = server();
        assert!(!expired.tick_server(&mut world, ()).unwrap());
        assert!(world.applied.is_empty());

        let a = inst(0, 10);
        world.apply_result = false;
        assert!(!a.tick_server(&mut world, ()).unwrap());
        assert_eq!(a.read().details.duration, 10);
    }

    #[test]
    fn tick_server_infinite_uses_actor_tick_count() {
        let a = inst(3, -1);
        let mut world = server();
        assert!(a.tick_server(&mut world, ()).unwrap());
        assert_eq!(world.applied, vec![(777, 3)]);
        assert_eq!(a.read().details.duration, -1);
    }

    struct Client {
        advance: i32,
        blend_ticks: i32,
    }
    impl BlendWorld<&'static str> for Client {
        type Error = ();
        fn advance_ticks(
            &mut self,
            _e: &'static str,
            _i: &EffectInstance<&'static str>,
        ) -> Result<i32, ()> {
            Ok(self.advance)
        }
        fn duration_ticks(
            &mut self,
            _e: &'static str,
            _in: bool,
            _i: &EffectInstance<&'static str>,
        ) -> Result<i32, ()> {
            Ok(self.blend_ticks)
        }
    }

    #[test]
    fn tick_client_steps_blend_and_negative_ticks_snap() {
        let a = inst(0, 100);
        let mut world = Client {
            advance: 0,
            blend_ticks: 4,
        };
        a.tick_client(&mut world).unwrap();
        assert_eq!(a.read().details.duration, 99);
        assert_eq!(a.read().blend.factor, 0.25);
        assert_eq!(a.read().blend.previous, 0.0);
        // Negative blend duration must snap to target, not overshoot.
        world.blend_ticks = -4;
        a.tick_client(&mut world).unwrap();
        assert_eq!(a.read().blend.factor, 1.0);
        // Previous snapshots the factor from before this tick.
        assert_eq!(a.read().blend.previous, 0.25);
    }

    #[test]
    fn tick_server_rereads_effect_and_amplifier_after_should_apply() {
        // The single-borrow reads in `tick_server` must not become
        // a snapshot taken across the `should_apply` callback: a
        // callback that mutates the instance is observed by
        // `apply_tick` (and by the tick-down), as before.
        struct Mutating {
            seen_apply: Option<(&'static str, i32)>,
        }
        impl TickWorld<&'static str> for Mutating {
            type Error = ();
            type Level = ();
            fn actor_tick_count(&self) -> i32 {
                0
            }
            fn should_apply(
                &mut self,
                effect: &'static str,
                time: i32,
                amplifier: i32,
                instance: &EffectInstance<&'static str>,
            ) -> Result<bool, ()> {
                assert_eq!((effect, time, amplifier), ("speed", 10, 1));
                let mut data = instance.write();
                data.effect = "haste";
                data.details.amplifier = 7;
                data.details.duration = 5;
                Ok(true)
            }
            fn apply_tick(
                &mut self,
                effect: &'static str,
                _l: (),
                amplifier: i32,
                _i: &EffectInstance<&'static str>,
            ) -> Result<bool, ()> {
                self.seen_apply = Some((effect, amplifier));
                Ok(true)
            }
            fn downgraded(&mut self, _i: &EffectInstance<&'static str>) -> Result<(), ()> {
                Ok(())
            }
        }
        let a = inst(1, 10);
        let mut world = Mutating { seen_apply: None };
        assert!(a.tick_server(&mut world, ()).unwrap());
        assert_eq!(world.seen_apply, Some(("haste", 7)));
        // Tick-down applies to the mutated duration.
        assert_eq!(a.read().details.duration, 4);
    }

    #[test]
    fn blend_factor_removed_actor_snaps_previous() {
        let a = inst(0, 100);
        a.write().blend = BlendState {
            factor: 1.0,
            previous: 0.0,
        };
        assert_eq!(a.blend_factor(0.5, false), 0.5);
        assert_eq!(a.blend_factor(0.5, true), 1.0);
        let b = inst(0, 100);
        b.copy_blend_from(&a);
        assert_eq!(b.read().blend.factor, 1.0);
    }

    #[test]
    fn cyclic_hidden_chain_ticks_and_updates_without_hanging() {
        // A cyclic hidden chain (only constructible through
        // `write`) hung `tick_down` forever and made `update`
        // descend without bound, even though `PartialEq` already
        // terminates on such chains.
        let a = inst(1, 2);
        a.write().hidden = Some(a.clone());
        let mut world = server();
        // Each distinct node ticks down exactly once per tick.
        assert!(a.tick_server(&mut world, ()).unwrap());
        assert_eq!(a.read().details.duration, 1);
        assert!(!a.tick_server(&mut world, ()).unwrap());
        assert_eq!(a.read().details.duration, 0);
        assert_eq!(world.downgrades, 1);

        // A weaker, longer grant descending a two-node cycle stops
        // at the repeat: the chain is left untouched (the grant is
        // not stored over a cycle link) and flag sync still runs
        // at every distinct level, root included.
        let mid = inst(1, 100);
        let root = EffectInstance::new("speed", details(2, 100), Some(mid.clone()));
        mid.write().hidden = Some(root.clone());
        root.write().details.visible = false;
        mid.write().details.visible = false;
        assert!(root.update(&inst(0, 900)));
        assert!(root.read().details.visible);
        assert!(mid.read().details.visible);
        assert_eq!(
            (root.read().details.amplifier, root.read().details.duration),
            (2, 100)
        );
        assert!(root.read().hidden.as_ref().unwrap().same_reference(&mid));
        assert!(mid.read().hidden.as_ref().unwrap().same_reference(&root));
    }

    #[test]
    fn debug_walks_deep_and_cyclic_hidden_chains_without_recursion() {
        // Derived `Debug` recursed through `hidden`: formatting a
        // deep chain overflowed the stack (aborting the process)
        // and a cyclic chain never terminated.
        let innermost = inst(0, 777);
        let mut chain = innermost.clone();
        for _ in 0..100_000 {
            chain = EffectInstance::new("speed", details(1, 100), Some(chain));
        }
        let text = format!("{chain:?}");
        assert_eq!(text.matches("\"speed\"").count(), 100_001);
        assert_eq!(text.matches("duration: 777").count(), 1);
        drop(chain);

        // A chain cycling back to the formatted instance lists
        // each distinct node once, then marks the cycle.
        let cycle = inst(1, 100);
        cycle.write().hidden = Some(cycle.clone());
        let text = format!("{cycle:?}");
        assert_eq!(text.matches("\"speed\"").count(), 1);
        assert!(text.contains("<cycle>"), "{text}");
        let mid = inst(0, 500);
        let root = EffectInstance::new("speed", details(2, 100), Some(mid.clone()));
        mid.write().hidden = Some(root.clone());
        let text = format!("{root:?}");
        assert_eq!(text.matches("\"speed\"").count(), 2);
        assert!(text.contains("<cycle>"), "{text}");

        // Formatting while mutably borrowed reports the borrow
        // instead of panicking.
        let borrowed = inst(1, 100);
        let guard = borrowed.write();
        assert_eq!(format!("{borrowed:?}"), "EffectInstance(<borrowed>)");
        drop(guard);
        assert!(format!("{borrowed:?}").contains("hidden: None"));
    }

    #[test]
    fn debug_seen_buffer_boundary_and_borrowed_hidden() {
        // Regression for stack-buffering the seen set in
        // `HiddenDebug` (root plus 7 hidden nodes on the stack,
        // then a `HashSet` overflow): chains at and past the
        // buffer size must list every distinct node, cycles at
        // and past it must still stop with `<cycle>`, and a
        // mutably borrowed hidden node is marked, not panicked on.
        for len in [2, 8, 9, 20] {
            let nodes: Vec<_> = (0..len).map(|_| inst(1, 100)).collect();
            for index in 0..len - 1 {
                nodes[index].write().hidden = Some(nodes[index + 1].clone());
            }
            let text = format!("{:?}", nodes[0]);
            assert_eq!(text.matches("\"speed\"").count(), len, "len {len}");
            assert!(!text.contains("<cycle>"), "len {len}: {text}");
        }
        for len in [8, 9, 12] {
            let nodes: Vec<_> = (0..len).map(|_| inst(1, 100)).collect();
            for index in 0..len {
                nodes[index].write().hidden = Some(nodes[(index + 1) % len].clone());
            }
            let text = format!("{:?}", nodes[0]);
            assert_eq!(text.matches("\"speed\"").count(), len, "cycle len {len}");
            assert!(text.contains("<cycle>"), "cycle len {len}: {text}");
        }

        let hidden = inst(0, 500);
        let root = EffectInstance::new("speed", details(1, 100), Some(hidden.clone()));
        let guard = hidden.write();
        let text = format!("{root:?}");
        assert_eq!(text.matches("\"speed\"").count(), 1);
        assert!(text.contains("<borrowed>"), "{text}");
        drop(guard);
        assert_eq!(format!("{root:?}").matches("\"speed\"").count(), 2);
    }

    #[test]
    fn deep_hidden_chain_ticks_and_drops_without_recursion() {
        // A deep hidden chain must tick down and drop iteratively:
        // recursive `tick_down` / derived drop overflow the stack
        // (aborting the process) at this depth.
        let innermost = inst(0, 100);
        let mut chain = innermost.clone();
        for _ in 0..100_000 {
            chain = EffectInstance::new("speed", details(0, 100), Some(chain));
        }
        let mut world = server();
        assert!(chain.tick_server(&mut world, ()).unwrap());
        assert_eq!(innermost.read().details.duration, 99);
        drop(chain);
        // The shared innermost alias survives the chain drop intact.
        assert_eq!(innermost.read().details.duration, 99);
    }
}
