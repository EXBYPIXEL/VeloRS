//! Shim: only the swing record gameplay names. Upstream
//! `horizon-client/src/first_person.rs` is the Java client's first-person
//! arm renderer; the Bedrock server has no first-person view, so only
//! `SwingAnimation` (copied) is kept. See PROVENANCE.md.

/// A swing's kind and length in ticks.
///
/// `kind` is the `SwingAnimationType` ordinal (`NONE`/`WHACK`/`STAB`
/// below, matching horizon-items' enum order and the `kind == STAB`
/// check in `mobs::swing_hand_modified`); `duration` is a non-negative
/// tick count, as `SwingAnimation.CODEC` requires. The fields stay
/// public for existing callers, so prefer [`SwingAnimation::new`],
/// which rejects values the codec would refuse, over a struct literal.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SwingAnimation {
    pub kind: u8,
    pub duration: i32,
}
impl SwingAnimation {
    /// `SwingAnimationType.NONE` ordinal.
    pub const NONE: u8 = 0;
    /// `SwingAnimationType.WHACK` ordinal.
    pub const WHACK: u8 = 1;
    /// `SwingAnimationType.STAB` ordinal.
    pub const STAB: u8 = 2;

    /// `SwingAnimation.DEFAULT`: WHACK for 6 ticks.
    pub const DEFAULT: SwingAnimation = SwingAnimation {
        kind: Self::WHACK,
        duration: 6,
    };

    /// Checked constructor: `None` for a kind ordinal outside
    /// `NONE..=STAB` or a negative duration, both of which
    /// `SwingAnimation.CODEC` rejects on decode.
    pub const fn new(kind: u8, duration: i32) -> Option<Self> {
        if kind > Self::STAB || duration < 0 {
            None
        } else {
            Some(Self { kind, duration })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new_accepts_codec_valid_and_rejects_invalid() {
        assert_eq!(
            SwingAnimation::new(SwingAnimation::WHACK, 6),
            Some(SwingAnimation::DEFAULT)
        );
        assert_eq!(
            SwingAnimation::new(SwingAnimation::NONE, 0),
            Some(SwingAnimation {
                kind: SwingAnimation::NONE,
                duration: 0,
            })
        );
        assert_eq!(
            SwingAnimation::new(SwingAnimation::STAB, 6).map(|a| a.kind),
            Some(SwingAnimation::STAB)
        );
        // No fourth SwingAnimationType, and the codec rejects a
        // negative duration: neither may be constructed via `new`.
        assert_eq!(SwingAnimation::new(SwingAnimation::STAB + 1, 6), None);
        assert_eq!(SwingAnimation::new(u8::MAX, 6), None);
        assert_eq!(SwingAnimation::new(SwingAnimation::WHACK, -1), None);
    }
}
