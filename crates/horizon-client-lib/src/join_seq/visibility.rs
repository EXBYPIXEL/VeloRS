//! Copied from Horizon `horizon-client/src/join_seq/visibility.rs`; locally, [`PassScope`] is
//! thread-affine and safe to drop out of nesting order (see its docs), with tests for that.
//! Snapshot visibility of owners temporarily absent from their resident storage.
//! Independent of residency producers: a sink holds no Game or entity roster.
use std::{
    collections::BTreeMap,
    marker::PhantomData,
    sync::{
        Arc, Mutex, OnceLock,
        atomic::{AtomicU64, AtomicUsize, Ordering},
    },
};

thread_local! {
    /// Unsettled passes opened on this game thread outside every [`PassOwner`]'s scope, including parked levels
    /// and unbound owners. Lending and save admission both start on the owning thread; another game's render or
    /// simulation cannot block it.
    static PASSES: Arc<AtomicUsize> = Arc::default();
}

/// The counter a pass taken on this thread now counts for: the [`PassOwner`] whose scope the thread is in (a
/// region's thread while it ticks its game), or the thread's own.
fn counter_here() -> Arc<AtomicUsize> {
    OWNER
        .with(|o| o.borrow().last().map(|(_, counter)| Arc::clone(counter)))
        .unwrap_or_else(|| PASSES.with(Arc::clone))
}

/// Whether no pass counted here ([`counter_here`]) is outstanding.
pub fn passes_settled() -> bool {
    counter_here().load(Ordering::Acquire) == 0
}

/// The passes one game takes while it runs on a thread of its own (a region's game): counted apart from the
/// thread's, so that each game's save waits for its own passes only. A pass taken while the owner's
/// [`PassOwner::scope`] is entered on that thread counts for it until it is dropped, on whatever thread.
#[derive(Clone, Debug, Default)]
pub struct PassOwner(Arc<AtomicUsize>);
impl PassOwner {
    /// How many of this owner's passes are outstanding.
    pub fn outstanding(&self) -> usize {
        self.0.load(Ordering::Acquire)
    }
    /// The passes this thread takes count for this owner until the guard drops.
    pub fn scope(&self) -> PassScope {
        let id = NEXT_SCOPE.fetch_add(1, Ordering::Relaxed);
        OWNER.with(|o| o.borrow_mut().push((id, Arc::clone(&self.0))));
        PassScope {
            id,
            _thread_affine: PhantomData,
        }
    }
}
static NEXT_SCOPE: AtomicU64 = AtomicU64::new(0);
thread_local! {
    /// Scopes entered on this thread, innermost last. A stack (not one saved previous owner per
    /// guard) so guards dropped out of nesting order remove only themselves: restoring a saved
    /// previous owner would resurrect an already-dropped scope and strand this thread under it.
    static OWNER: std::cell::RefCell<Vec<(u64, Arc<AtomicUsize>)>> =
        const { std::cell::RefCell::new(Vec::new()) };
}
/// [`PassOwner::scope`]: this scope stops counting for its owner when it drops, wherever it sits
/// in the nesting order. The guard is deliberately neither `Send` nor `Sync`: it names state in
/// the entering thread's locals, so dropping it on another thread would clobber that thread's
/// owner and leave the entering thread scoped forever.
#[must_use]
pub struct PassScope {
    id: u64,
    _thread_affine: PhantomData<*mut ()>,
}
impl Drop for PassScope {
    fn drop(&mut self) {
        // `try_with`: a guard dropped while this thread's locals are being destroyed has nothing
        // left to restore, and must not panic inside `Drop` for it.
        let _ = OWNER.try_with(|o| {
            let mut stack = o.borrow_mut();
            if let Some(position) = stack.iter().rposition(|(id, _)| *id == self.id) {
                stack.remove(position);
            }
        });
    }
}

/// With `HORIZON_TRACE_PASSES` set, every outstanding pass is remembered with the place that took it and the
/// thread it was taken on, for [`pass_report`]: a save that finds a pass lifted can then say whose it is.
fn tracing() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("HORIZON_TRACE_PASSES").is_some())
}
static NEXT_SITE: AtomicU64 = AtomicU64::new(0);
/// Each traced pass: the counter it counts for (its address) and where it was taken.
static SITES: Mutex<BTreeMap<u64, (usize, String)>> = Mutex::new(BTreeMap::new());

fn key(counter: &Arc<AtomicUsize>) -> usize {
    Arc::as_ptr(counter) as usize
}

/// The outstanding passes of `owner` (`None`: this thread's own, outside every owner's scope) and, while
/// `HORIZON_TRACE_PASSES` is set, where each was taken: read together, so a pass is counted only once its place
/// is known. (The count used to go up before the place was worked out, which takes a backtrace: a save that
/// looked meanwhile found passes outstanding and none named.)
pub fn pass_report(owner: Option<&PassOwner>) -> (usize, Vec<String>) {
    let counter = owner.map_or_else(|| PASSES.with(Arc::clone), |o| Arc::clone(&o.0));
    report(&counter)
}

/// [`pass_report`] for the passes counted here ([`counter_here`]).
pub fn pass_report_here() -> (usize, Vec<String>) {
    report(&counter_here())
}

fn report(counter: &Arc<AtomicUsize>) -> (usize, Vec<String>) {
    if !tracing() {
        return (counter.load(Ordering::Acquire), Vec::new());
    }
    let key = key(counter);
    let sites = SITES
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let named = sites
        .values()
        .filter(|(k, _)| *k == key)
        .map(|(_, s)| s.clone())
        .collect();
    (counter.load(Ordering::Acquire), named)
}

/// Lexical obligation for rows held outside their authoritative storage.
#[derive(Debug)]
pub struct PassLease {
    site: Option<u64>,
    /// What it counts for: a region game's [`PassOwner`], or the thread that took it. A pass moved to a helper
    /// still belongs to the thread (or owner) that lent it.
    counter: Arc<AtomicUsize>,
}
impl PassLease {
    #[track_caller]
    pub fn enter() -> Self {
        let counter = counter_here();
        if !tracing() {
            counter.fetch_add(1, Ordering::Relaxed);
            return Self {
                site: None,
                counter,
            };
        }
        // Read here: inside a closure `Location::caller()` is the closure's own place, not the caller's.
        let caller = std::panic::Location::caller();
        let id = NEXT_SITE.fetch_add(1, Ordering::Relaxed);
        // The frames of horizon's own code only, innermost first: who took the pass, a few calls up.
        let trace = std::backtrace::Backtrace::force_capture().to_string();
        let frames: Vec<&str> = trace
            .lines()
            .filter(|l| l.contains("horizon_client") && !l.contains("visibility"))
            .take(6)
            .map(str::trim)
            .collect();
        let site = format!(
            "{caller} on {} via {}",
            std::thread::current().name().unwrap_or("an unnamed thread"),
            frames.join(" < ")
        );
        // Counted with its place under one lock: `pass_report` never sees the one without the other.
        let mut sites = SITES
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        sites.insert(id, (key(&counter), site));
        counter.fetch_add(1, Ordering::Relaxed);
        drop(sites);
        Self {
            site: Some(id),
            counter,
        }
    }
}
impl Drop for PassLease {
    fn drop(&mut self) {
        let sites = self.site.map(|_| {
            SITES
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
        });
        self.counter.fetch_sub(1, Ordering::Release);
        if let (Some(id), Some(mut sites)) = (self.site, sites) {
            sites.remove(&id);
        }
    }
}

#[derive(Debug, Default)]
struct Epoch(AtomicUsize);

/// One game's shared visibility signal, including parked dimensions.
/// Snapshot admission and owner lending must be serialized on the Game thread:
/// `settled` followed by saving is NOT atomic against a concurrent `enter`.
#[derive(Clone, Debug, Default)]
pub struct Visibility(Arc<Mutex<Arc<Epoch>>>);
impl Visibility {
    pub(super) fn same(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
    /// Borrow an owner until this lease drops. Nested borrows are independent.
    #[track_caller]
    pub fn enter(&self) -> Lease {
        let epoch = self.0.lock().unwrap();
        epoch.0.fetch_add(1, Ordering::Relaxed);
        Lease {
            epoch: epoch.clone(),
            _pass: PassLease::enter(),
        }
    }
    /// Whether this epoch has no tracked outstanding leases. This describes
    /// visibility only if callers have not expired a still-borrowed owner.
    pub fn settled(&self) -> bool {
        self.0.lock().unwrap().0.load(Ordering::Relaxed) == 0
    }
    /// Expire abandoned markers at a settled tick/epoch boundary. Returns their
    /// count for the caller's existing imbalance reporting; this does not restore
    /// entities. Old leases can subsequently drop without touching the new epoch.
    /// The caller MUST first establish that no real borrowed owner survives the
    /// boundary. Never use expiry as a pre-save imbalance reset: it can report
    /// settled while an old owner still exists outside resident storage.
    pub fn expire(&self) -> usize {
        let mut epoch = self.0.lock().unwrap();
        let count = epoch.0.load(Ordering::Relaxed);
        if count != 0 {
            *epoch = Arc::default();
        }
        count
    }
}

/// Owned visibility obligation. Transfer this value instead of entering twice.
#[derive(Debug)]
pub struct Lease {
    epoch: Arc<Epoch>,
    _pass: PassLease,
}
impl Drop for Lease {
    fn drop(&mut self) {
        self.epoch.0.fetch_sub(1, Ordering::Relaxed);
    }
}

#[derive(Debug)]
pub(super) struct Binding {
    pub sink: Visibility,
    pub lease: Option<Lease>,
}
impl Binding {
    pub fn resident(sink: &Visibility) -> Self {
        Self {
            sink: sink.clone(),
            lease: None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Compile-time proof the scope guard cannot move to another thread to be dropped there:
    // if `PassScope` were `Send`, the second impl would make this call ambiguous.
    trait AmbiguousIfSend<A> {
        fn check() {}
    }
    impl<T: ?Sized> AmbiguousIfSend<()> for T {}
    struct IfSend;
    impl<T: ?Sized + Send> AmbiguousIfSend<IfSend> for T {}

    #[test]
    fn pass_scope_is_not_send() {
        <PassScope as AmbiguousIfSend<_>>::check();
    }

    #[test]
    fn nested_scopes_restore_previous_owner() {
        let outer = PassOwner::default();
        let inner = PassOwner::default();
        let outer_scope = outer.scope();
        let inner_scope = inner.scope();
        let lease = PassLease::enter();
        assert_eq!((outer.outstanding(), inner.outstanding()), (0, 1));
        drop(lease);
        drop(inner_scope);
        let lease = PassLease::enter();
        assert_eq!((outer.outstanding(), inner.outstanding()), (1, 0));
        drop(lease);
        drop(outer_scope);
        assert!(passes_settled());
    }

    #[test]
    fn scopes_dropped_out_of_order_do_not_resurrect_each_other() {
        let outer = PassOwner::default();
        let inner = PassOwner::default();
        let outer_scope = outer.scope();
        let inner_scope = inner.scope();
        // Dropping the outer guard first must leave the inner scope in force...
        drop(outer_scope);
        let lease = PassLease::enter();
        assert_eq!((outer.outstanding(), inner.outstanding()), (0, 1));
        drop(lease);
        // ...and dropping the inner guard after it must leave no scope in force, not restore
        // the already-dropped outer one for every later pass on this thread.
        drop(inner_scope);
        let lease = PassLease::enter();
        assert_eq!((outer.outstanding(), inner.outstanding()), (0, 0));
        assert!(!passes_settled(), "the pass counts for this thread itself");
        drop(lease);
        assert!(passes_settled());
    }
}

