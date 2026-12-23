/// At the reporter's measured ceiling of about 1.8 KB per frame, 128 MiB
/// covers about 70k plain frames, including Java's deepest reported 59k case.
pub const GUEST_STACK_BYTES: usize = 128 * 1024 * 1024;
/// Room for Rust host frames below the guest and synchronous host imports above it.
pub const HOST_HEADROOM: usize = 8 * 1024 * 1024;

// The sizing above is a contract the rest of the crate relies on, so enforce
// it here instead of letting an edit break it silently at runtime:
// - the guest stack still covers the documented deepest case (59k frames at
//   the 1.8 KiB-per-frame ceiling, rounded up to whole bytes);
// - both sizes stay 64 KiB-aligned, covering 64 KiB-page platforms
//   (aarch64/ppc64 Linux) and Windows' 64 KiB allocation granularity, so
//   thread stack reservations are not rounded differently per platform
//   while `check_current` judges the exact sum;
// - guest plus headroom, and that total plus one more headroom (the amount
//   `run_main` and Linux `prepare` actually reserve), cannot overflow.
const _: () = {
    assert!(HOST_HEADROOM > 0, "host headroom must not be zero");
    assert!(
        GUEST_STACK_BYTES >= 59_000 * 1844,
        "guest stack must cover 59k frames at 1.8 KiB per frame"
    );
    assert!(
        GUEST_STACK_BYTES % (64 * 1024) == 0,
        "guest stack size must be 64 KiB-aligned"
    );
    assert!(
        HOST_HEADROOM % (64 * 1024) == 0,
        "host headroom must be 64 KiB-aligned"
    );
    assert!(
        GUEST_STACK_BYTES.checked_add(HOST_HEADROOM).is_some(),
        "guest stack plus host headroom must not overflow"
    );
    assert!(
        (GUEST_STACK_BYTES + HOST_HEADROOM)
            .checked_add(HOST_HEADROOM)
            .is_some(),
        "guest stack plus twice the host headroom must not overflow"
    );
};

#[cfg(test)]
mod tests {
    use super::{GUEST_STACK_BYTES, HOST_HEADROOM};

    #[test]
    fn documented_guest_depth_and_alignment_hold() {
        // Deepest reported case: 59k plain frames at the measured ceiling of
        // about 1.8 KiB per frame (1844 bytes, rounded up).
        let frames_covered = GUEST_STACK_BYTES / 1844;
        assert!(
            frames_covered >= 59_000,
            "guest stack covers only {frames_covered} frames at 1.8 KiB each"
        );
        assert_eq!(GUEST_STACK_BYTES % (16 * 1024), 0);
        assert_eq!(HOST_HEADROOM % (16 * 1024), 0);
        assert!(HOST_HEADROOM > 0);
        // The largest reservation made from these constants is the guest
        // stack plus twice the headroom; it must be representable.
        let total = GUEST_STACK_BYTES
            .checked_add(HOST_HEADROOM)
            .and_then(|required| required.checked_add(HOST_HEADROOM));
        assert_eq!(total, Some(GUEST_STACK_BYTES + 2 * HOST_HEADROOM));
    }

    #[test]
    fn sizes_are_64kib_aligned_for_large_page_platforms() {
        // Regression: 16 KiB alignment alone let a size such as
        // GUEST_STACK_BYTES + 16 KiB pass the const guard, while a
        // 64 KiB-page platform (or Windows' 64 KiB allocation granularity)
        // would round the reservation, so `check_current` would judge a
        // different sum than the one actually reserved.
        assert_eq!(GUEST_STACK_BYTES % (64 * 1024), 0);
        assert_eq!(HOST_HEADROOM % (64 * 1024), 0);
        assert_eq!((GUEST_STACK_BYTES + HOST_HEADROOM) % (64 * 1024), 0);
        assert_eq!((GUEST_STACK_BYTES + 2 * HOST_HEADROOM) % (64 * 1024), 0);
    }
}
