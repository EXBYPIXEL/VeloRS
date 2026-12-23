//! Opt-in test allocator accounting on the invoking thread, not live-byte estimates.
use std::{
    alloc::{GlobalAlloc, Layout, System},
    cell::Cell,
};
#[derive(Clone, Copy, Debug, Default)]
pub struct Counts {
    pub calls: usize,
    pub bytes: usize,
    pub large_calls: usize,
    pub large_bytes: usize,
}
thread_local! { static COUNTS: Cell<Option<Counts>> = const { Cell::new(None) }; }
fn record(size: usize) {
    let _ = COUNTS.try_with(|cell| {
        if let Some(mut counts) = cell.get() {
            counts.calls += 1;
            counts.bytes += size;
            if size >= 1 << 20 {
                counts.large_calls += 1;
                counts.large_bytes += size;
            }
            cell.set(Some(counts));
        }
    });
}
/// Run one synchronous production path while measuring requested allocation bytes.
/// Includes realloc requests; does not claim all allocated bytes were copied.
pub fn measure<R>(run: impl FnOnce() -> R) -> (R, Counts) {
    struct Guard;
    impl Drop for Guard {
        fn drop(&mut self) {
            COUNTS.with(|c| c.set(None));
        }
    }
    COUNTS.with(|c| {
        assert!(c.get().is_none());
        c.set(Some(Counts::default()));
    });
    let _guard = Guard;
    let result = run();
    let counts = COUNTS.with(|c| c.get().unwrap());
    (result, counts)
}
/// Test-only global allocator; accounting is inactive outside `measure`.
pub struct Allocator;
unsafe impl GlobalAlloc for Allocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let ptr = unsafe { System.alloc(layout) };
        // A null return is a failed request, not allocated bytes; a zero-size
        // request may legitimately return null and still counts as a call.
        if !ptr.is_null() || layout.size() == 0 {
            record(layout.size());
        }
        ptr
    }
    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        let ptr = unsafe { System.alloc_zeroed(layout) };
        if !ptr.is_null() || layout.size() == 0 {
            record(layout.size());
        }
        ptr
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        unsafe { System.dealloc(ptr, layout) }
    }
    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        let new_ptr = unsafe { System.realloc(ptr, layout, size) };
        // On failure the original block is untouched and nothing was
        // allocated; reallocating to zero may return null on success.
        if !new_ptr.is_null() || size == 0 {
            record(size);
        }
        new_ptr
    }
}

#[cfg(test)]
mod tests {
    use super::{Allocator, Layout, measure};
    use std::alloc::GlobalAlloc;

    #[test]
    fn failed_allocations_are_not_counted() {
        let huge = Layout::from_size_align(isize::MAX as usize - 15, 1).unwrap();
        let small = Layout::from_size_align(32, 8).unwrap();
        let ((), counts) = measure(|| {
            // SAFETY: `huge` is a valid layout that cannot be satisfied, so
            // both calls must fail with null and allocate nothing.
            unsafe {
                assert!(Allocator.alloc(huge).is_null());
                assert!(Allocator.alloc_zeroed(huge).is_null());
                let block = Allocator.alloc(small);
                assert!(!block.is_null());
                // A failed realloc leaves `block` valid for `dealloc`.
                assert!(Allocator.realloc(block, small, huge.size()).is_null());
                Allocator.dealloc(block, small);
            }
        });
        // Only the one successful 32-byte allocation counts.
        assert_eq!(counts.calls, 1);
        assert_eq!(counts.bytes, 32);
        assert_eq!(counts.large_calls, 0);
        assert_eq!(counts.large_bytes, 0);
    }
}
