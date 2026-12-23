//! In-process stack sampling of named threads: per-thread rings filled by a signal handler, nothing running while off.

use std::alloc::{Layout, alloc_zeroed, dealloc};
use std::cell::{Cell, RefCell};
use std::collections::HashSet;
use std::io;
use std::sync::atomic::{
    AtomicBool, AtomicI32, AtomicPtr, AtomicU8, AtomicU16, AtomicU32, AtomicU64, AtomicUsize,
};
use std::sync::atomic::{Ordering::*, compiler_fence};
use std::sync::{Arc, Mutex};
use std::time::Instant;

use crate::unwind::{self, MAX_FRAMES, StackBounds};

mod eh;
mod linux;
#[cfg(any(test, feature = "sampling-test-support"))]
pub mod test_support;

pub(crate) use eh::{Loaded, StackUnwinder, loaded_modules};
use linux as os;

pub const DEFAULT_HZ: u32 = 250;
const TIME_EVERY: u32 = 64;

/// What the thread was doing when a sample hit, written with plain stores where the work changes hands.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Context {
    pub tick: u64,
    pub span: u16,
    pub entity_type: u16,
    pub chunk: (i32, i32),
    pub block: u16,
    pub dim: u8,
}

#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Cpu = 0,
    /// End of a tick or frame: `value` is its duration in nanoseconds, `ctx.tick` its number.
    Tick = 1,
    /// A wall-clock sample: `value` is 1 when the thread's CPU clock advanced since its previous wall sample, else 0.
    Wall = 2,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct Record {
    pub kind: Kind,
    pub depth: u8,
    pub ctx: Context,
    pub value: u64,
    pub frames: [usize; MAX_FRAMES],
}

impl Record {
    /// The interrupted pc, then return addresses, innermost first.
    pub fn stack(&self) -> &[usize] {
        &self.frames[..self.depth as usize]
    }
}

struct Cells {
    tick: AtomicU64,
    span: AtomicU16,
    entity: AtomicU16,
    chunk: (AtomicI32, AtomicI32),
    block: AtomicU16,
    dim: AtomicU8,
}

thread_local! {
    static CTX: Cells = const { Cells { tick: AtomicU64::new(0), span: AtomicU16::new(0), entity: AtomicU16::new(0),
        chunk: (AtomicI32::new(0), AtomicI32::new(0)), block: AtomicU16::new(0), dim: AtomicU8::new(0) } };
    static LOCAL: Cell<*const ThreadState> = const { Cell::new(std::ptr::null()) };
    static GUARD: RefCell<Option<Registered>> = const { RefCell::new(None) };
}

macro_rules! setter {
    ($name:ident, $field:ident, $t:ty) => {
        pub fn $name(v: $t) {
            CTX.with(|c| c.$field.store(v, Relaxed))
        }
    };
}
setter!(set_tick, tick, u64);
setter!(set_span, span, u16);
setter!(set_entity_type, entity, u16);
setter!(set_block, block, u16);
setter!(set_dim, dim, u8);

pub fn set_chunk(x: i32, z: i32) {
    CTX.with(|c| (c.chunk.0.store(x, Relaxed), c.chunk.1.store(z, Relaxed)));
}

/// The name the calling thread opted in to sampling under, if it did.
pub(crate) fn sampled_name() -> Option<&'static str> {
    // SAFETY: LOCAL points at the state this thread's GUARD keeps alive, and is cleared before the guard drops.
    unsafe { LOCAL.with(Cell::get).as_ref() }.map(|s| s.name)
}

pub fn span() -> u16 {
    CTX.with(|c| c.span.load(Relaxed))
}

pub fn context() -> Context {
    CTX.with(|c| Context {
        tick: c.tick.load(Relaxed),
        span: c.span.load(Relaxed),
        entity_type: c.entity.load(Relaxed),
        chunk: (c.chunk.0.load(Relaxed), c.chunk.1.load(Relaxed)),
        block: c.block.load(Relaxed),
        dim: c.dim.load(Relaxed),
    })
}

/// The interrupted registers; `lr` is the link register on aarch64 and 0 elsewhere.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Regs {
    pub(crate) pc: usize,
    pub(crate) fp: usize,
    pub(crate) sp: usize,
    #[cfg_attr(not(target_arch = "aarch64"), allow(dead_code))]
    pub(crate) lr: usize,
}

const TAG_PAD: u8 = 0;
const TAG_FRAMES: u8 = 1;
const TAG_COPY: u8 = 2;
const TAG_TICK: u8 = 3;
/// Set in a stack entry's `value` for a wall sample; bit 0 is then "was running".
const WALL: u64 = 2;
/// `wall_cpu_ns` before a session's first wall sample: there is no previous reading to
/// compare against, so that sample must not be charged the thread's whole CPU lifetime.
const WALL_CPU_UNSET: u64 = u64::MAX;

/// A wall sample's `value`: running when most of the interval since the previous wall
/// sample went to CPU time. The first sample of a session has no previous reading and
/// is never running.
fn wall_value(previous_cpu_ns: u64, now_cpu_ns: u64, period_ns: u64) -> u64 {
    let running = previous_cpu_ns != WALL_CPU_UNSET
        && now_cpu_ns.saturating_sub(previous_cpu_ns) > period_ns / 2;
    WALL | u64::from(running)
}

/// Starts every ring entry; a pad entry needs only `len` and `tag`. The payload follows: frames or a stack copy.
#[repr(C)]
struct Header {
    len: u32,
    tag: u8,
    payload: u32,
    ctx: Context,
    value: u64,
    regs: Regs,
}

const HDR: usize = std::mem::size_of::<Header>();

const fn align8(n: usize) -> usize {
    (n + 7) & !7
}

struct Slot {
    header: *mut Header,
    total: usize,
    advance: usize,
}

impl Slot {
    fn payload(&self) -> *mut u8 {
        // SAFETY: reserve left `total - HDR` bytes after the header inside the ring.
        unsafe { self.header.cast::<u8>().add(HDR) }
    }

    fn write(&mut self, tag: u8, payload: usize, value: u64, regs: Regs) {
        // Publish only the bytes used: a frame-pointer sample reserves room for
        // MAX_FRAMES before its depth is known, and charging the ring for all
        // of it wastes most of the slot on a shallow stack. The unused tail
        // stays free for the next entry; `drain` already advances by `len`.
        let used = align8(HDR + payload);
        debug_assert!(used <= self.total);
        self.advance -= self.total - used;
        self.total = used;
        let header = Header {
            len: self.total as u32,
            tag,
            payload: payload as u32,
            ctx: context(),
            value,
            regs,
        };
        // SAFETY: reserve gave this slot exclusively and 8-aligned until publish.
        unsafe { self.header.write(header) };
    }
}

/// Single-producer, single-consumer byte ring of variable-length entries; the producer is one thread (handler or marker, never both at once).
struct Ring {
    buf: *mut u8,
    cap: usize,
    head: AtomicUsize,
    tail: AtomicUsize,
    dropped: AtomicU64,
}

// SAFETY: entries are written only by the owning thread before `head` is published and read only below `head`.
unsafe impl Send for Ring {}
// SAFETY: see Send; the indices are atomics.
unsafe impl Sync for Ring {}

impl Ring {
    fn new(bytes: usize) -> io::Result<Self> {
        let cap = align8(bytes.max(2 * HDR));
        let layout = Layout::from_size_align(cap, 8).map_err(io::Error::other)?;
        // SAFETY: the layout is non-zero sized.
        let buf = unsafe { alloc_zeroed(layout) };
        if buf.is_null() {
            return Err(io::ErrorKind::OutOfMemory.into());
        }
        Ok(Self {
            buf,
            cap,
            head: 0.into(),
            tail: 0.into(),
            dropped: 0.into(),
        })
    }

    fn reserve(&self, payload: usize) -> Option<Slot> {
        let total = align8(HDR + payload);
        let (head, tail) = (self.head.load(Relaxed), self.tail.load(Acquire));
        let off = head % self.cap;
        let pad = if off + total > self.cap {
            self.cap - off
        } else {
            0
        };
        if pad + total > self.cap - head.wrapping_sub(tail) {
            self.dropped.fetch_add(1, Relaxed);
            return None;
        }
        // SAFETY: off + pad + total lies within the allocation, and the consumer reads none of it before publish.
        unsafe {
            if pad > 0 {
                let at = self.buf.add(off);
                (at as *mut u32).write(pad as u32);
                at.add(4).write(TAG_PAD);
            }
            Some(Slot {
                header: self.buf.add(if pad > 0 { 0 } else { off }).cast(),
                total,
                advance: pad + total,
            })
        }
    }

    fn publish(&self, slot: &Slot) {
        let head = self.head.load(Relaxed);
        self.head.store(head.wrapping_add(slot.advance), Release);
    }

    fn clear(&self) {
        self.tail.store(self.head.load(Acquire), Release);
        self.dropped.store(0, Relaxed);
    }

    fn drain(&self, mut f: impl FnMut(&Header, &[u8])) {
        let (mut at, head) = (self.tail.load(Relaxed), self.head.load(Acquire));
        while at != head {
            // SAFETY: entries below the acquired head were fully written before the producer published them; len and tag sit in every entry, even an 8-byte pad.
            let (entry, len, tag) = unsafe {
                let entry = self.buf.add(at % self.cap);
                (entry, entry.cast::<u32>().read(), entry.add(4).read())
            };
            if tag != TAG_PAD {
                // SAFETY: a non-pad entry holds a whole header, then `payload` bytes.
                let (header, payload) = unsafe {
                    let header = &*entry.cast::<Header>();
                    (
                        header,
                        std::slice::from_raw_parts(entry.add(HDR), header.payload as usize),
                    )
                };
                f(header, payload);
            }
            at = at.wrapping_add(len as usize);
        }
        self.tail.store(head, Release);
    }
}

impl Drop for Ring {
    fn drop(&mut self) {
        // SAFETY: the same layout `new` allocated with.
        unsafe { dealloc(self.buf, Layout::from_size_align(self.cap, 8).unwrap()) }
    }
}

#[derive(Default)]
struct ThreadState {
    name: &'static str,
    target: os::Target,
    bounds: StackBounds,
    /// The ring samples go to: the last of `rings`, null before the first session.
    ring: AtomicPtr<Ring>,
    /// Every ring this thread has had; a replaced one stays allocated, as a late signal's handler may still hold it.
    #[expect(
        clippy::vec_box,
        reason = "`ring` points at a Ring, which must not move"
    )]
    rings: Mutex<Vec<Box<Ring>>>,
    armed: AtomicBool,
    /// Bytes of stack each sample copies; 0 means the handler walks frame pointers instead.
    copy_bytes: AtomicUsize,
    busy: AtomicBool,
    seen: AtomicU32,
    samples: AtomicU64,
    cpu_signals: AtomicU64,
    cpu_first_ns: AtomicU64,
    cpu_last_ns: AtomicU64,
    timed: AtomicU64,
    timed_ns: AtomicU64,
    timer: Mutex<Option<os::Timer>>,
    wall_timer: Mutex<Option<os::Timer>>,
    wall_period_ns: AtomicU64,
    wall_cpu_ns: AtomicU64,
}

impl ThreadState {
    fn ring(&self) -> Option<&Ring> {
        // SAFETY: a non-null pointer is a box in `rings`, which only grows while self lives.
        unsafe { self.ring.load(Acquire).as_ref() }
    }

    /// The ring, made anew when the current one is smaller than `bytes`.
    fn ring_of(&self, bytes: usize) -> io::Result<&Ring> {
        if let Some(ring) = self.ring().filter(|r| r.cap >= align8(bytes.max(2 * HDR))) {
            return Ok(ring);
        }
        let ring = Box::new(Ring::new(bytes)?);
        let at = std::ptr::from_ref(&*ring).cast_mut();
        self.rings.lock().unwrap().push(ring);
        self.ring.store(at, Release);
        Ok(self.ring().unwrap())
    }

    fn disarm(&self) {
        self.armed.store(false, Release);
        for slot in [&self.timer, &self.wall_timer] {
            if let Some(timer) = slot.lock().unwrap().take() {
                os::disarm(timer);
            }
        }
    }
}

static REGISTRY: Mutex<Vec<Arc<ThreadState>>> = Mutex::new(Vec::new());

struct Registered(Arc<ThreadState>);

impl Drop for Registered {
    fn drop(&mut self) {
        let mut registry = REGISTRY.lock().unwrap();
        registry.retain(|s| !Arc::ptr_eq(s, &self.0));
        self.0.disarm();
        LOCAL.with(|l| l.set(std::ptr::null()));
    }
}

/// Opts the calling thread in to sampling under `name` (idempotent); false when its stack or the platform is unknown.
pub fn sampled_thread(name: &'static str) -> bool {
    GUARD.with(|g| {
        let mut g = g.borrow_mut();
        if g.is_some() {
            return true;
        }
        let (Some(bounds), Some(target)) = (StackBounds::current(), os::Target::current()) else {
            return false;
        };
        let state = Arc::new(ThreadState {
            name,
            target,
            bounds,
            ..Default::default()
        });
        REGISTRY.lock().unwrap().push(state.clone());
        LOCAL.with(|l| l.set(Arc::as_ptr(&state)));
        *g = Some(Registered(state));
        true
    })
}

/// Called from the signal handler on the sampled thread with the interrupted registers; `wall` is the wall-clock timer's signal.
fn on_sample(regs: Regs, wall: bool) {
    // SAFETY: LOCAL points at the state this thread's GUARD keeps alive, and is cleared before the guard drops.
    let Some(state) = (unsafe { LOCAL.with(Cell::get).as_ref() }) else {
        return;
    };
    let Some(ring) = state.ring() else { return };
    if !state.armed.load(Acquire) {
        return;
    }
    let timed = state.seen.fetch_add(1, Relaxed) % TIME_EVERY == 0;
    let started = if timed || !wall {
        os::thread_cpu_ns()
    } else {
        0
    };
    if !wall {
        if state.cpu_signals.load(Relaxed) == 0 {
            state.cpu_first_ns.store(started, Relaxed);
        }
        state.cpu_last_ns.store(started, Relaxed);
        state.cpu_signals.fetch_add(1, Release);
    }
    // Count delivered CPU signals even when their records cannot be kept, not wall signals.
    if state.busy.load(Relaxed) {
        ring.dropped.fetch_add(1, Relaxed);
        return;
    }
    // Running means most of the interval went to CPU time; the handlers' own few microseconds don't count.
    let tag = if wall {
        let now = os::thread_cpu_ns();
        wall_value(
            state.wall_cpu_ns.swap(now, Relaxed),
            now,
            state.wall_period_ns.load(Relaxed),
        )
    } else {
        0
    };
    let (copy, bounds) = (state.copy_bytes.load(Relaxed), state.bounds);
    let on_stack = (bounds.lo..bounds.hi).contains(&regs.sp);
    let copied = if on_stack {
        copy.min(bounds.hi - regs.sp)
    } else {
        0
    };
    if let Some(mut slot) = ring.reserve(if copy == 0 { MAX_FRAMES * 8 } else { copied }) {
        if copy == 0 {
            // SAFETY: the slot's payload holds MAX_FRAMES words, 8-aligned.
            let frames =
                unsafe { std::slice::from_raw_parts_mut(slot.payload().cast(), MAX_FRAMES) };
            // SAFETY: bounds are this thread's stack and the registers are its interrupted ones.
            let depth = unsafe { unwind::walk(regs.pc, regs.fp, regs.sp, bounds, frames) };
            slot.write(TAG_FRAMES, depth * 8, tag, regs);
        } else {
            // SAFETY: [sp, sp + copied) lies inside this thread's mapped stack and the slot's payload holds that many bytes.
            unsafe { std::ptr::copy_nonoverlapping(regs.sp as *const u8, slot.payload(), copied) };
            slot.write(TAG_COPY, copied, tag, regs);
        }
        ring.publish(&slot);
        state.samples.fetch_add(1, Relaxed);
    }
    if timed {
        state
            .timed_ns
            .fetch_add(os::thread_cpu_ns().saturating_sub(started), Relaxed);
        state.timed.fetch_add(1, Relaxed);
    }
}

/// The calling thread's CPU clock in nanoseconds.
pub fn thread_cpu_ns() -> u64 {
    os::thread_cpu_ns()
}

/// Ends the current tick or frame (`context().tick`) with its duration, so a report can keep only slow ones.
pub fn tick_end(duration_ns: u64) {
    // SAFETY: LOCAL points at the state this thread's GUARD keeps alive, and is cleared before the guard drops.
    let Some(state) = (unsafe { LOCAL.with(Cell::get).as_ref() }) else {
        return;
    };
    let Some(ring) = state.ring().filter(|_| state.armed.load(Acquire)) else {
        return;
    };
    // The handler drops its sample, rather than interleave with ours, while busy is set.
    state.busy.store(true, Relaxed);
    compiler_fence(SeqCst);
    if let Some(mut slot) = ring.reserve(0) {
        slot.write(TAG_TICK, 0, duration_ns, Regs::default());
        ring.publish(&slot);
    }
    compiler_fence(SeqCst);
    state.busy.store(false, Relaxed);
}

/// How a sample's stack is captured.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unwind {
    /// Frame pointers when this build keeps them (dev builds), else a stack copy.
    Auto,
    /// The handler walks frame pointers; needs `-C force-frame-pointers=yes` throughout.
    FramePointer,
    /// The handler copies the top of the stack and the draining thread unwinds it with `.eh_frame`.
    StackCopy,
}

#[derive(Clone, Copy, Debug)]
pub struct Config {
    pub hz: u32,
    /// Samples a thread's ring holds at minimum (shallow frame-pointer stacks take less than a full slot); 0 is two seconds' worth. A session that needs more than the thread's ring holds gets a larger one.
    pub ring_samples: usize,
    pub unwind: Unwind,
    /// Stack bytes copied per sample in stack-copy mode, in KiB (clamped to the thread's stack).
    pub stack_copy_kib: usize,
    /// Also arm a wall-clock timer per thread at the same rate, to find waits (`Kind::Wall`).
    pub wall: bool,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            hz: DEFAULT_HZ,
            ring_samples: 0,
            unwind: Unwind::Auto,
            stack_copy_kib: 16,
            wall: false,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Stats {
    pub samples: u64,
    pub dropped: u64,
    /// Achieved CPU signals per CPU second, pooled over each thread's first-to-last signal interval.
    /// Includes signals whose records were dropped; excludes wall signals. None without a full interval.
    pub cpu_hz: Option<f64>,
    /// Mean CPU time the handler took per sample, over the 1 in 64 it timed; excludes the kernel's signal delivery.
    pub handler_ns: Option<f64>,
    /// Mean wall time the draining thread spent unwinding one stack copy, module loading excluded.
    pub unwind_ns: Option<f64>,
}

/// How many sessions run ([`sampling`]).
static SESSIONS: AtomicUsize = AtomicUsize::new(0);

/// Whether a sampling session runs.
#[inline]
pub fn sampling() -> bool {
    SESSIONS.load(Relaxed) > 0
}

/// Threads being sampled; dropping it (or `stop`) cancels their timers.
pub struct Session {
    threads: Vec<Arc<ThreadState>>,
    unwinder: Option<eh::StackUnwinder>,
    unwound: u64,
    unwind_ns: u64,
    /// Whether it counts in [`SESSIONS`]: only a session `start` returned.
    counted: bool,
}

/// Starts sampling every registered thread `select` accepts and that no other session samples.
pub fn start(config: Config, select: impl Fn(&str) -> bool) -> io::Result<Session> {
    os::install_handler()?;
    let copy = match config.unwind {
        Unwind::FramePointer => 0,
        Unwind::Auto if unwind::frame_pointers_present() => 0,
        _ => config.stack_copy_kib.max(1) * 1024,
    };
    let samples = match config.ring_samples {
        0 => 2 * config.hz as usize,
        n => n,
    } * (1 + usize::from(config.wall));
    let ring_bytes = samples.max(2) * align8(HDR + copy.max(MAX_FRAMES * 8));
    let registry = REGISTRY.lock().unwrap();
    let mut session = Session {
        threads: Vec::new(),
        unwinder: None,
        unwound: 0,
        unwind_ns: 0,
        counted: false,
    };
    for state in registry
        .iter()
        .filter(|s| select(s.name) && !s.armed.load(Acquire))
    {
        state.ring_of(ring_bytes)?.clear();
        state.seen.store(0, Relaxed);
        for counter in [
            &state.samples,
            &state.cpu_signals,
            &state.cpu_first_ns,
            &state.cpu_last_ns,
            &state.timed,
            &state.timed_ns,
        ] {
            counter.store(0, Relaxed);
        }
        state.copy_bytes.store(copy, Relaxed);
        state.armed.store(true, Release);
        session.threads.push(state.clone());
        *state.timer.lock().unwrap() = Some(os::arm(&state.target, config.hz)?);
        if config.wall {
            let period = 1_000_000_000 / u64::from(config.hz.max(1));
            state.wall_period_ns.store(period, Relaxed);
            state.wall_cpu_ns.store(WALL_CPU_UNSET, Relaxed);
            *state.wall_timer.lock().unwrap() = Some(os::arm_wall(&state.target, config.hz)?);
        }
    }
    if session.threads.is_empty() {
        return Err(io::Error::new(
            io::ErrorKind::NotFound,
            "no sampled thread matches",
        ));
    }
    SESSIONS.fetch_add(1, Relaxed);
    session.counted = true;
    Ok(session)
}

impl Session {
    /// Hands every record written so far, thread by thread, to `f`; stack copies are unwound here, on the calling thread.
    pub fn drain(&mut self, mut f: impl FnMut(&str, &Record)) {
        let mut refreshed = false;
        for state in &self.threads {
            state.ring().unwrap().drain(|header, payload| {
                let mut record = Record {
                    kind: Kind::Cpu,
                    depth: 0,
                    ctx: header.ctx,
                    value: header.value,
                    frames: [0; MAX_FRAMES],
                };
                if header.tag != TAG_TICK && header.value & WALL != 0 {
                    record.kind = Kind::Wall;
                    record.value = header.value & 1;
                }
                let depth = match header.tag {
                    TAG_TICK => {
                        record.kind = Kind::Tick;
                        0
                    }
                    TAG_FRAMES => {
                        let (words, _) = payload.as_chunks::<8>();
                        for (slot, w) in record.frames.iter_mut().zip(words) {
                            *slot = usize::from_ne_bytes(*w);
                        }
                        payload.len() / 8
                    }
                    _ => {
                        let unwinder = self.unwinder.get_or_insert_with(eh::StackUnwinder::new);
                        if !std::mem::replace(&mut refreshed, true) {
                            unwinder.refresh();
                        }
                        let started = Instant::now();
                        let depth = unwinder.unwind(&header.regs, payload, &mut record.frames);
                        self.unwind_ns += started.elapsed().as_nanos() as u64;
                        self.unwound += 1;
                        depth
                    }
                };
                record.depth = depth as u8;
                f(state.name, &record);
            });
        }
    }

    pub fn stats(&self) -> Stats {
        let sum =
            |field: fn(&ThreadState) -> u64| self.threads.iter().map(|s| field(s)).sum::<u64>();
        let timed = sum(|s| s.timed.load(Relaxed));
        let (intervals, cpu_ns) = self.threads.iter().fold((0, 0), |(intervals, ns), s| {
            let signals = s.cpu_signals.load(Acquire);
            if signals < 2 {
                return (intervals, ns);
            }
            (
                intervals + signals - 1,
                ns + s
                    .cpu_last_ns
                    .load(Relaxed)
                    .saturating_sub(s.cpu_first_ns.load(Relaxed)),
            )
        });
        Stats {
            samples: sum(|s| s.samples.load(Relaxed)),
            dropped: sum(|s| s.ring().map_or(0, |r| r.dropped.load(Relaxed))),
            cpu_hz: (cpu_ns > 0).then(|| intervals as f64 * 1e9 / cpu_ns as f64),
            handler_ns: (timed > 0)
                .then(|| sum(|s| s.timed_ns.load(Relaxed)) as f64 / timed as f64),
            unwind_ns: (self.unwound > 0).then(|| self.unwind_ns as f64 / self.unwound as f64),
        }
    }

    /// Cancels the timers, then drains what is left.
    pub fn stop(mut self, f: impl FnMut(&str, &Record)) -> Stats {
        self.threads.iter().for_each(|s| s.disarm());
        self.drain(f);
        self.stats()
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        self.threads.iter().for_each(|s| s.disarm());
        if self.counted {
            SESSIONS.fetch_sub(1, Relaxed);
        }
    }
}

/// The CPU samples of ticks that lasted at least `over_ns` (one thread's records, in order).
pub fn slow_tick_samples(records: &[Record], over_ns: u64) -> impl Iterator<Item = &Record> {
    let slow: HashSet<u64> = records
        .iter()
        .filter(|r| r.kind == Kind::Tick && r.value >= over_ns)
        .map(|r| r.ctx.tick)
        .collect();
    records
        .iter()
        .filter(move |r| r.kind == Kind::Cpu && slow.contains(&r.ctx.tick))
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod wall_value_tests {
    use super::*;

    #[test]
    fn first_wall_sample_is_not_charged_the_threads_whole_cpu_lifetime() {
        // A thread that burned 10 s of CPU before the session, then slept: with the
        // old 0 reset its first wall sample read as running.
        assert_eq!(wall_value(WALL_CPU_UNSET, 10_000_000_000, 4_000_000), WALL);
        // Later samples compare against the previous reading: over half the period
        // running, exactly half (or a backwards clock) not.
        assert_eq!(wall_value(1_000_000, 3_000_001, 4_000_000), WALL | 1);
        assert_eq!(wall_value(1_000_000, 3_000_000, 4_000_000), WALL);
        assert_eq!(wall_value(3_000_000, 1_000_000, 4_000_000), WALL);
    }
}

#[cfg(test)]
mod ring_tests {
    use super::*;

    /// Reserves room for a full stack, writes a one-frame sample into it.
    fn shallow(ring: &Ring, value: u64) -> bool {
        let Some(mut slot) = ring.reserve(MAX_FRAMES * 8) else {
            return false;
        };
        // SAFETY: the payload holds MAX_FRAMES words; only the first is used.
        unsafe { slot.payload().write(value as u8) };
        slot.write(TAG_FRAMES, 8, value, Regs::default());
        ring.publish(&slot);
        true
    }

    fn drained(ring: &Ring) -> Vec<(u64, usize, u8)> {
        let mut out = Vec::new();
        ring.drain(|header, payload| out.push((header.value, payload.len(), payload[0])));
        out
    }

    #[test]
    fn a_shallow_sample_charges_the_ring_only_for_its_own_frames() {
        // Room for exactly two full-depth slots. Charging each shallow sample
        // for MAX_FRAMES (the old stride) left no room for a third; charging
        // for the one frame written leaves plenty.
        let ring = Ring::new(2 * align8(HDR + MAX_FRAMES * 8)).unwrap();
        assert!(shallow(&ring, 11));
        assert!(shallow(&ring, 22));
        assert!(shallow(&ring, 33), "third shallow sample was dropped");
        assert_eq!(ring.dropped.load(Relaxed), 0);
        assert_eq!(drained(&ring), [(11, 8, 11), (22, 8, 22), (33, 8, 33)]);
    }

    #[test]
    fn a_shrunk_entry_after_a_wrap_pad_drains_in_order() {
        // A full-depth entry then a shallow one leave less than a full slot
        // before the end, so the next reservation wraps behind a pad; its
        // shrunk length must not corrupt the drain or the entry after it.
        let ring = Ring::new(2 * align8(HDR + MAX_FRAMES * 8)).unwrap();
        let mut slot = ring.reserve(MAX_FRAMES * 8).unwrap();
        // SAFETY: the payload holds MAX_FRAMES words.
        unsafe { slot.payload().write(11) };
        slot.write(TAG_FRAMES, MAX_FRAMES * 8, 11, Regs::default());
        ring.publish(&slot);
        assert_eq!(drained(&ring), [(11, MAX_FRAMES * 8, 11)]);
        assert!(shallow(&ring, 22));
        assert_eq!(drained(&ring), [(22, 8, 22)]);
        assert!(shallow(&ring, 33));
        assert!(shallow(&ring, 44));
        assert_eq!(drained(&ring), [(33, 8, 33), (44, 8, 44)]);
    }
}
