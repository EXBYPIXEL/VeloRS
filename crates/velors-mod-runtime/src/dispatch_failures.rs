//! Thread-owned synchronous guest-dispatch failure fence shared by engine and loader.
thread_local! {
    static DISPATCH_FAILURE_GENERATION: std::rc::Rc<std::cell::Cell<u64>> =
        std::rc::Rc::new(std::cell::Cell::new(0));
}

/// Reserved value returned by [`DispatchFailures::get`] once this thread's
/// counter has been destroyed during teardown. `record_dispatch_failure`
/// skips it, so a live counter never holds it and it can never equal a
/// baseline captured from a live counter: a fence checked during teardown
/// therefore fails closed instead of panicking (which aborts the process
/// when it happens inside a thread-local destructor).
const DESTROYED_SENTINEL: u64 = u64::MAX;

/// Capture once when constructing the engine's thread-owned state. A changed
/// value means a guest call or response decode failed on this thread; preceding
/// host effects must not be interpreted as an accepted guest response.
#[doc(hidden)]
pub fn dispatch_failure_counter() -> std::rc::Rc<std::cell::Cell<u64>> {
    // Never panic, for the same teardown reason as `record_dispatch_failure`:
    // constructing engine state from cleanup during thread teardown must not
    // abort the process. The detached fallback starts at 0, which differs
    // from the sentinel `DispatchFailures::get` then returns, so a fence
    // comparing the two fails closed on the exiting thread.
    DISPATCH_FAILURE_GENERATION
        .try_with(std::rc::Rc::clone)
        .unwrap_or_else(|_| std::rc::Rc::new(std::cell::Cell::new(0)))
}

/// Handle for state that can move between threads. Reads follow the thread
/// running the guest call, so failures on other threads do not affect it.
#[doc(hidden)]
pub struct DispatchFailures;

impl DispatchFailures {
    pub fn get(&self) -> u64 {
        // Never panic: a fence check from cleanup during thread teardown
        // runs after this thread-local may already have been destroyed, and
        // `with` would panic there (aborting inside a destructor and masking
        // the original failure). The sentinel differs from every baseline a
        // live counter can produce, so the fence fails closed instead.
        DISPATCH_FAILURE_GENERATION
            .try_with(|generation| generation.get())
            .unwrap_or(DESTROYED_SENTINEL)
    }
}

/// Mark the failed synchronous dispatch on the same thread as its host effects.
///
/// Recording must never panic: it runs on error paths, including cleanup
/// during thread teardown, where this thread-local may already have been
/// destroyed and `with` would panic (aborting if already unwinding, and
/// masking the original failure). If the counter is gone the thread is
/// exiting and any fence check still running on it reads the destroyed
/// sentinel instead of a live baseline, so dropping the increment is safe.
#[doc(hidden)]
pub fn record_dispatch_failure() {
    let _ = DISPATCH_FAILURE_GENERATION.try_with(|generation| {
        let next = generation.get().wrapping_add(1);
        // Keep DESTROYED_SENTINEL reserved for the destroyed-counter case.
        generation.set(if next == DESTROYED_SENTINEL { 0 } else { next });
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recorded_failure_is_visible_to_captured_counter() {
        let captured = dispatch_failure_counter();
        let baseline = captured.get();
        record_dispatch_failure();
        assert_eq!(captured.get(), baseline.wrapping_add(1));
        assert_eq!(DispatchFailures.get(), baseline.wrapping_add(1));
    }

    #[test]
    fn recording_failure_during_thread_teardown_does_not_panic() {
        struct RecordOnDrop;
        impl Drop for RecordOnDrop {
            fn drop(&mut self) {
                record_dispatch_failure();
            }
        }
        thread_local! {
            static RECORDER: RecordOnDrop = RecordOnDrop;
        }
        let handle = std::thread::spawn(|| {
            // Initialize RECORDER before the failure counter so that, under
            // LIFO thread-local teardown, the counter is destroyed first and
            // RecordOnDrop::drop records after it is gone.
            RECORDER.with(|_| {});
            let _ = DispatchFailures.get();
        });
        handle
            .join()
            .expect("recording a failure during teardown must not panic");
    }

    #[test]
    fn live_counter_never_holds_destroyed_sentinel() {
        let captured = dispatch_failure_counter();
        // Jump to the boundary instead of recording u64::MAX - 1 failures.
        captured.set(DESTROYED_SENTINEL - 1);
        record_dispatch_failure();
        assert_eq!(captured.get(), 0, "sentinel value must be skipped");
        assert_ne!(DispatchFailures.get(), DESTROYED_SENTINEL);
        record_dispatch_failure();
        assert_eq!(captured.get(), 1);
    }

    #[test]
    fn fence_reads_during_thread_teardown_fail_closed_without_panicking() {
        use std::sync::{Arc, Mutex};

        struct Probe(Arc<Mutex<Option<(u64, u64)>>>);
        impl Drop for Probe {
            fn drop(&mut self) {
                let observed = (
                    DispatchFailures.get(),
                    dispatch_failure_counter().get(),
                );
                *self.0.lock().expect("probe lock") = Some(observed);
            }
        }
        thread_local! {
            static PROBE: std::cell::RefCell<Option<Probe>> =
                const { std::cell::RefCell::new(None) };
        }
        let observed = Arc::new(Mutex::new(None));
        let probe_sink = Arc::clone(&observed);
        let handle = std::thread::spawn(move || {
            // Initialize PROBE before the failure counter so that, under
            // LIFO thread-local teardown (as in the test above), the counter
            // is destroyed first and Probe::drop reads after it is gone.
            // Before the fix this panicked inside the destructor and aborted
            // the whole process.
            PROBE.with(|probe| *probe.borrow_mut() = Some(Probe(probe_sink)));
            let _ = DispatchFailures.get();
        });
        handle
            .join()
            .expect("fence reads during teardown must not panic");
        assert_eq!(
            *observed.lock().expect("probe lock"),
            Some((DESTROYED_SENTINEL, 0)),
            "destroyed counter must fail closed, not equal a live baseline"
        );
    }
}
