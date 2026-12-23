//! What a thread is working on, for the sampler: context stores on every platform (no-ops where it does not run) and the names behind its ids.

use std::cell::Cell;
use std::collections::BTreeMap;
use std::sync::Mutex;
use std::sync::atomic::{AtomicPtr, AtomicU32, Ordering::*};

#[cfg(target_os = "linux")]
mod cx {
    pub use crate::sampler::{
        sampling, set_block, set_chunk, set_dim, set_entity_type, set_span, set_tick, span,
        tick_end,
    };
}

#[cfg(not(target_os = "linux"))]
mod cx {
    pub fn set_block(_: u16) {}
    pub fn set_chunk(_: i32, _: i32) {}
    pub fn set_dim(_: u8) {}
    pub fn set_entity_type(_: u16) {}
    pub fn set_span(_: u16) {}
    pub fn set_tick(_: u64) {}
    pub fn span() -> u16 {
        0
    }
    pub fn tick_end(_: u64) {}
    pub fn sampling() -> bool {
        false
    }
}

const ON: bool = cfg!(target_os = "linux");

/// What an id names; 0 is always "none".
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Space {
    Span = 0,
    Entity = 1,
}

const MAX_IDS: usize = 4096;
const SLOTS: usize = 1024;

struct Names {
    ptr: [AtomicPtr<u8>; MAX_IDS],
    len: [AtomicU32; MAX_IDS],
    // Keyed by text so a cache miss costs a tree lookup, not a scan of every
    // name interned so far while holding the lock other threads wait on.
    interned: Mutex<BTreeMap<&'static str, u16>>,
}

static NAMES: [Names; 2] = [const { Names::new() }; 2];

impl Names {
    const fn new() -> Self {
        Self {
            ptr: [const { AtomicPtr::new(std::ptr::null_mut()) }; MAX_IDS],
            len: [const { AtomicU32::new(0) }; MAX_IDS],
            interned: Mutex::new(BTreeMap::new()),
        }
    }

    fn name(&self, id: u16) -> Option<&'static str> {
        let ptr = self.ptr.get(id as usize)?.load(Acquire);
        // SAFETY: a published slot holds a leaked, immutable UTF-8 string of that length.
        (!ptr.is_null()).then(|| unsafe {
            std::str::from_utf8_unchecked(std::slice::from_raw_parts(
                ptr,
                self.len[id as usize].load(Relaxed) as usize,
            ))
        })
    }

    fn intern(&self, name: &str) -> u16 {
        let mut interned = self.interned.lock().unwrap();
        if let Some(&id) = interned.get(name) {
            return id;
        }
        let id = interned.len() + 1;
        if id >= MAX_IDS {
            return 0;
        }
        let leaked: &'static str = Box::leak(name.to_owned().into_boxed_str());
        self.len[id].store(leaked.len() as u32, Relaxed);
        self.ptr[id].store(leaked.as_ptr().cast_mut(), Release);
        interned.insert(leaked, id as u16);
        id as u16
    }
}

thread_local! {
    // (address, length, id): length is part of the key, since slices of one
    // string share an address while naming different text.
    static CACHE: [[Cell<(usize, usize, u16)>; SLOTS]; 2] =
        const { [const { [const { Cell::new((0, 0, 0)) }; SLOTS] }; 2] };
    static TICK: Cell<u64> = const { Cell::new(0) };
}

/// The id of `name`, found by the address and length of its bytes; `verify` re-checks the text, for strings that can be freed and reused.
#[inline]
fn id_of(space: Space, name: &str, verify: bool) -> u16 {
    if !ON {
        return 0;
    }
    let (names, key) = (&NAMES[space as usize], name.as_ptr() as usize);
    let slot = (key >> 3).wrapping_mul(0x9E37_79B9_7F4A_7C15) >> (usize::BITS - 10);
    let hit = CACHE.with(|c| c[space as usize][slot].get());
    if hit.0 == key
        && hit.1 == name.len()
        && hit.2 != 0
        && (!verify || names.name(hit.2) == Some(name))
    {
        return hit.2;
    }
    let id = names.intern(name);
    // 0 means the table is full and the hit check above rejects it, so
    // caching it could only evict a useful entry from this slot.
    if id != 0 {
        CACHE.with(|c| c[space as usize][slot].set((key, name.len(), id)));
    }
    id
}

/// What `id` names, for the report that reads the samples.
pub fn name(space: Space, id: u16) -> Option<&'static str> {
    NAMES[space as usize].name(id)
}

/// Makes `name` the innermost span, returning the one it replaces for [`leave_span`].
#[inline]
pub fn enter_span(name: &'static str) -> u16 {
    let previous = cx::span();
    cx::set_span(id_of(Space::Span, name, false));
    previous
}

#[inline]
pub fn leave_span(previous: u16) {
    cx::set_span(previous);
}

/// Whether a sampling session runs, so a caller can skip setting context nobody reads.
#[inline]
pub fn sampling() -> bool {
    cx::sampling()
}

/// The id [`set_entity`] stores for an entity or block entity type.
#[inline]
pub fn entity_id(name: &str) -> u16 {
    id_of(Space::Entity, name, true)
}

#[inline]
pub fn set_entity(id: u16) {
    cx::set_entity_type(id);
}

#[inline]
pub fn set_chunk(x: i32, z: i32) {
    cx::set_chunk(x, z);
}

#[inline]
pub fn set_block(id: u16) {
    cx::set_block(id);
}

#[inline]
pub fn set_dim(id: u8) {
    cx::set_dim(id);
}

/// The work done with the thread's entity type, chunk and block is over.
#[inline]
pub fn clear_work() {
    cx::set_entity_type(0);
    cx::set_block(0);
    cx::set_chunk(0, 0);
}

/// Starts the next tick or frame of this thread.
#[inline]
pub fn tick_start() {
    let tick = TICK.get() + 1;
    TICK.set(tick);
    cx::set_tick(tick);
}

/// Ends the tick or frame [`tick_start`] began, `duration_ns` long.
#[inline]
pub fn tick_end(duration_ns: u64) {
    cx::tick_end(duration_ns);
}

#[cfg(all(test, target_os = "linux"))]
mod tests;

#[cfg(all(test, target_os = "linux"))]
mod cache_tests {
    use super::*;

    #[test]
    fn slices_sharing_an_address_get_their_own_ids() {
        // Both slices start at the same address; only their lengths differ,
        // so an address-only cache key would hand the second the first's id.
        static FULL: &str = "work-cache-length-probe-abcdef";
        let short = &FULL[..FULL.len() - 3];
        assert_eq!(FULL.as_ptr(), short.as_ptr());

        let full_id = id_of(Space::Span, FULL, false);
        let short_id = id_of(Space::Span, short, false);

        assert_ne!(full_id, 0);
        assert_ne!(short_id, 0);
        assert_ne!(full_id, short_id);
        assert_eq!(name(Space::Span, full_id), Some(FULL));
        assert_eq!(name(Space::Span, short_id), Some(short));
        // Re-asking after the slot was reused still finds the original id.
        assert_eq!(id_of(Space::Span, FULL, false), full_id);
    }

    #[test]
    fn interned_ids_stay_stable_and_a_full_table_still_resolves_known_names() {
        // A fresh table, so filling it cannot starve the shared one.
        let names = Names::new();
        let texts: Vec<String> = (0..MAX_IDS - 1)
            .map(|i| format!("work-intern-probe-{i}"))
            .collect();
        let ids: Vec<u16> = texts.iter().map(|t| names.intern(t)).collect();
        assert!(ids.iter().all(|&id| id != 0));
        let mut distinct = ids.clone();
        distinct.sort_unstable();
        distinct.dedup();
        assert_eq!(distinct.len(), ids.len());

        // Re-interning in reverse order returns the same ids, and each id
        // still names its own text.
        for (text, &id) in texts.iter().zip(&ids).rev() {
            assert_eq!(names.intern(text), id);
            assert_eq!(names.name(id), Some(text.as_str()));
        }

        // The table is now full: a new name gets "none", but known names
        // must keep resolving instead of being turned away with it.
        assert_eq!(names.intern("work-intern-probe-overflow"), 0);
        assert_eq!(names.intern(&texts[0]), ids[0]);
        assert_eq!(names.name(0), None);
    }
}
