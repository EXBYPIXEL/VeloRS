//! Bedrock shim for `horizon_client::spans`: the profiling-span switch
//! vendored gameplay toggles. No span recording in the shim; the switch
//! itself round-trips so callers' enable/disable logic stays truthful.
use std::sync::atomic::{AtomicBool, Ordering};

static ENABLED: AtomicBool = AtomicBool::new(false);

/// Turn span recording on or off.
///
/// The store is `Release` (paired with the `Acquire` load in
/// [`enabled`]): the toggle is flipped from console/profiler threads
/// while tick and mob-loop threads read it, so a thread that observes
/// the new value must also observe everything published before the
/// toggle. A `Relaxed` pair gave no such synchronizes-with edge, so
/// a reader could act on the switch without seeing the sampler state
/// set up before `enable(true)` — and had no guarantee of seeing the
/// toggle itself.
#[inline]
pub fn enable(on: bool) {
    ENABLED.store(on, Ordering::Release);
}

/// Whether span recording is on. Inlined so the mob-loop path pays
/// only the atomic load, not a cross-crate call.
#[inline]
pub fn enabled() -> bool {
    ENABLED.load(Ordering::Acquire)
}

#[cfg(test)]
mod tests {
    use super::{enable, enabled};
    use std::sync::{mpsc, Mutex, MutexGuard};

    /// Serializes tests that toggle the process-global switch, so
    /// parallel tests in this binary cannot flip it under each other.
    static TEST_LOCK: Mutex<()> = Mutex::new(());

    fn lock_tests() -> MutexGuard<'static, ()> {
        TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Restores the switch to its pre-test value even on panic, so
    /// this test cannot leak state into other tests in the binary.
    struct Restore(bool);

    impl Drop for Restore {
        fn drop(&mut self) {
            enable(self.0);
        }
    }

    /// The switch round-trips across threads: a reader thread sees
    /// each toggle the controlling thread publishes, on then off.
    #[test]
    fn toggle_is_seen_by_a_reader_thread() {
        let _lock = lock_tests();
        let _restore = Restore(enabled());
        enable(false);
        assert!(!enabled());

        let (go_tx, go_rx) = mpsc::channel::<()>();
        let (seen_tx, seen_rx) = mpsc::channel::<bool>();
        let reader = std::thread::spawn(move || {
            while go_rx.recv().is_ok() {
                if seen_tx.send(enabled()).is_err() {
                    break;
                }
            }
        });

        enable(true);
        go_tx.send(()).unwrap();
        assert!(seen_rx.recv().unwrap(), "reader sees spans switched on");

        enable(false);
        go_tx.send(()).unwrap();
        assert!(!seen_rx.recv().unwrap(), "reader sees spans switched off");

        drop(go_tx);
        reader.join().unwrap();
    }

    /// Regression: re-enabling the already-current value (the report
    /// and profiler paths can both ask for spans on) must not flip
    /// the switch, in either state.
    #[test]
    fn repeated_enable_with_same_value_is_idempotent() {
        let _lock = lock_tests();
        let _restore = Restore(enabled());

        enable(true);
        enable(true);
        assert!(enabled());

        enable(false);
        enable(false);
        assert!(!enabled());
    }
}
