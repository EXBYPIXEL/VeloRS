//! Callgrind client requests for the hot-path benchmark (docs/hot-path-trends.md): the benchmark
//! marks its measured regions with them, so a run under `valgrind --tool=callgrind
//! --instr-atstart=no` counts the instructions of each region and nothing of its setup.
//!
//! A client request is a sequence of instructions that does nothing on a real CPU (four rotations
//! of `rdi` that add up to a full turn, then an exchange of a register with itself) and that
//! Valgrind recognizes. Outside Valgrind the requests do nothing, and off x86-64 Linux,
//! where the benchmark's instruction counts are not recorded, they compile to nothing.
use std::ffi::CStr;
#[cfg(any(test, all(target_arch = "x86_64", target_os = "linux")))]
use std::sync::atomic::{AtomicBool, Ordering};

/// Whether a region [`start`] began is still open. [`stop`] only dumps and stops
/// instrumentation for a region that is open: a second `stop`, or one with no
/// matching `start`, would otherwise write an empty dump under its trigger name
/// and switch off instrumentation it did not switch on (Callgrind's own, from
/// `--instr-atstart=yes`, or `callgrind_control`'s).
#[cfg(any(test, all(target_arch = "x86_64", target_os = "linux")))]
static REGION_OPEN: AtomicBool = AtomicBool::new(false);

/// Open a region, or restart the open one: [`start`] zeroes the counters either way.
#[cfg(any(test, all(target_arch = "x86_64", target_os = "linux")))]
fn open_region() {
    REGION_OPEN.store(true, Ordering::SeqCst);
}

/// Close the open region, if there is one: whether [`stop`] has a region to dump.
#[cfg(any(test, all(target_arch = "x86_64", target_os = "linux")))]
fn close_region() -> bool {
    REGION_OPEN.swap(false, Ordering::SeqCst)
}

/// `VG_USERREQ__RUNNING_ON_VALGRIND` (valgrind.h).
#[cfg(all(target_arch = "x86_64", target_os = "linux"))]
const RUNNING_ON_VALGRIND: u64 = 0x1001;
/// `VG_USERREQ_TOOL_BASE('C', 'T')`, the first of Callgrind's requests (callgrind.h).
#[cfg(all(target_arch = "x86_64", target_os = "linux"))]
const CALLGRIND: u64 = (b'C' as u64) << 24 | (b'T' as u64) << 16;

#[cfg(all(target_arch = "x86_64", target_os = "linux"))]
fn request(code: u64, argument: u64) -> u64 {
    let arguments: [u64; 6] = [code, argument, 0, 0, 0, 0];
    let mut result = 0u64;
    // SAFETY: valgrind.h's `VALGRIND_DO_CLIENT_REQUEST_EXPR` for amd64. On a real CPU the
    // rotations leave `rdi` as it was and the exchange changes nothing, so only the flags are
    // written. Under Valgrind the request reads the six words `rax` points to, which outlive
    // the block, and answers in `rdx`.
    unsafe {
        std::arch::asm!(
            "rol rdi, 3",
            "rol rdi, 13",
            "rol rdi, 61",
            "rol rdi, 51",
            "xchg rbx, rbx",
            in("rax") arguments.as_ptr(),
            inout("rdx") result,
            options(nostack),
        );
    }
    result
}

/// Whether this process runs under Valgrind.
pub fn running() -> bool {
    #[cfg(all(target_arch = "x86_64", target_os = "linux"))]
    {
        request(RUNNING_ON_VALGRIND, 0) != 0
    }
    #[cfg(not(all(target_arch = "x86_64", target_os = "linux")))]
    {
        false
    }
}

/// Start counting: `CALLGRIND_START_INSTRUMENTATION`, then `CALLGRIND_ZERO_STATS`.
pub fn start() {
    #[cfg(all(target_arch = "x86_64", target_os = "linux"))]
    {
        open_region();
        request(CALLGRIND + 4, 0);
        request(CALLGRIND + 1, 0);
    }
}

/// Write what was counted since [`start`] as one dump whose trigger line carries `name`, then
/// stop counting: `CALLGRIND_DUMP_STATS_AT`, then `CALLGRIND_STOP_INSTRUMENTATION`. With no
/// region open (no [`start`], or a second `stop` for the same region) it does nothing, rather
/// than dumping an empty profile and stopping instrumentation it did not start.
pub fn stop(name: &CStr) {
    #[cfg(all(target_arch = "x86_64", target_os = "linux"))]
    {
        if !close_region() {
            return;
        }
        request(CALLGRIND + 3, name.as_ptr() as u64);
        request(CALLGRIND + 5, 0);
    }
    #[cfg(not(all(target_arch = "x86_64", target_os = "linux")))]
    let _ = name;
}

#[cfg(test)]
mod tests {
    use super::{close_region, open_region};

    /// A region ends once: closing with none open (a `stop` with no `start`, or a
    /// second `stop` for the same region) reports nothing to dump, so `stop` writes
    /// no empty profile and leaves instrumentation it did not start alone. Starting
    /// again while a region is open restarts that region, still one region to close.
    /// One test, since the open-region flag is process-wide.
    #[test]
    fn a_region_closes_once_and_only_if_it_was_opened() {
        close_region();
        assert!(!close_region(), "no region was opened, so none closes");
        open_region();
        assert!(close_region(), "the opened region closes");
        assert!(!close_region(), "and does not close a second time");
        open_region();
        open_region();
        assert!(close_region(), "a restart is still one region to close");
        assert!(!close_region(), "with nothing left open after it");

        // The public pair follows the same rule where it compiles to requests;
        // outside Valgrind they are no-ops, so this only checks the bookkeeping.
        if !super::running() {
            super::stop(c"unstarted");
            assert!(!close_region(), "stop with no start opens nothing");
            super::start();
            super::stop(c"region");
            assert!(!close_region(), "the paired stop closed the region");
            super::stop(c"region");
            assert!(!close_region(), "a second stop closes nothing either");
        }
    }
}
