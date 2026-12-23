//! Pinned living-entity use flags backed by synchronized byte storage.
//!
//! Horizon copy: `DATA_LIVING_ENTITY_FLAGS` (id 8), bit 1 = using item,
//! bit 2 = off hand, bit 4 = spin attack (`isAutoSpinAttack`, the
//! Riptide launch), exactly as `LivingEntity` defines them. Bedrock
//! harmonization below only packs/unpacks that same byte for the live
//! server, which keeps no `SyncedValues` per player: the byte is the
//! single owner of the using/off-hand pair, and packets derive the
//! Bedrock using-item flag (metadata flag 4 / key 25) from it.
use crate::{
    player_equipment::InteractionHand,
    synced_values::{DataError, Observer, SyncedValues},
};
pub const FLAGS_ID: u8 = 8;
/// `LivingEntity` flag bit: an item is actively being used.
pub const USING_MASK: i32 = 1;
/// `LivingEntity` flag bit: the used hand is the off hand.
pub const OFF_HAND_MASK: i32 = 2;
/// `LivingEntity` flag bit: a spin attack (Riptide) is active.
/// `startAutoSpinAttack` sets it and the spin tick clears it via
/// the same `setLivingEntityFlag` path as the using/off-hand
/// pair, so it is a defined bit of this byte, not an unrelated
/// one: filtering it out of [`set_flag`] made a spin attack
/// impossible to start or stop through synchronized storage.
pub const SPIN_ATTACK_MASK: i32 = 4;
// `#[inline]` on these one-line getters and the packed-byte
// helpers below: they are non-generic `pub fn`s, so without it
// downstream crates (the live server's packet/player paths call
// the `bedrock_*` helpers per player) cannot inline them across
// the crate boundary absent LTO, and pay a call for one AND.
#[inline]
pub fn using_item(data: &SyncedValues<u8>) -> Result<bool, u8> {
    Ok(data.get(FLAGS_ID)? & USING_MASK as u8 != 0)
}
#[inline]
pub fn used_hand(data: &SyncedValues<u8>) -> Result<InteractionHand, u8> {
    Ok(if data.get(FLAGS_ID)? & OFF_HAND_MASK as u8 != 0 {
        InteractionHand::Off
    } else {
        InteractionHand::Main
    })
}
/// `LivingEntity::isAutoSpinAttack`: the spin bit alone decides,
/// independent of the using/off-hand pair sharing the byte.
#[inline]
pub fn spin_attack(data: &SyncedValues<u8>) -> Result<bool, u8> {
    Ok(data.get(FLAGS_ID)? & SPIN_ATTACK_MASK as u8 != 0)
}
/// Set/clear defined living-use bits in synchronized storage.
///
/// Only `USING_MASK | OFF_HAND_MASK | SPIN_ATTACK_MASK` are
/// defined for this byte (see module header); bits outside that
/// trio in `mask` are ignored rather than written. Without this,
/// a stray mask such as `-1` (clear) wiped the whole byte --
/// including unrelated bits this module otherwise preserves --
/// and e.g. `0x80` (set) planted an undefined bit that then
/// leaked into the packed Bedrock byte. Combined masks still
/// apply every defined bit they name in one write.
///
/// A write that would not change the byte (bit already in the
/// requested state, or a mask naming no defined bit) returns
/// without calling [`SyncedValues::set`]: that call repeats the
/// binary search `get` just did, and with `force = false` an
/// equal value is a total no-op there -- no observer callback,
/// no dirty flag -- so skipping it is observably identical and
/// saves the second lookup on the (common) repeated-write path.
/// Byte arithmetic is done in `u8` directly: the filtered mask
/// is within `0..=7`, so this preserves every unrelated bit,
/// including the high bit, exactly as the previous
/// sign-extended `i32` round trip did after truncation.
pub fn set_flag<O: Observer<u8>>(
    data: &mut SyncedValues<u8>,
    mask: i32,
    value: bool,
    observer: &mut O,
) -> Result<(), DataError<O::Error>> {
    let mask = (mask & (USING_MASK | OFF_HAND_MASK | SPIN_ATTACK_MASK)) as u8;
    let old = data.get(FLAGS_ID).map_err(DataError::UnknownId)?;
    let next = if value { old | mask } else { old & !mask };
    if next == old {
        return Ok(());
    }
    data.set(FLAGS_ID, next, false, observer)
}

/// Bedrock boundary: pack the using/off-hand pair into the Horizon
/// flags byte, so the live server stores one byte instead of a local
/// boolean duplicate. The bits are independent, exactly as in
/// Horizon: `startUsingItem` writes the hand bit together with the
/// using bit, and `stopUsingItem` clears only the using bit, so an
/// idle recorded off hand still packs to byte 2. This is the same
/// byte `inventory_use::bedrock_use_flags` (the arbitration owner)
/// and the live `sync_state` wire path produce; zeroing the hand
/// bit here would make those owners disagree on the idle state.
#[inline]
pub const fn bedrock_flags(using: bool, hand: InteractionHand) -> u8 {
    // Branchless: `using as u8` is 0/1, scaled by the single-bit
    // mask onto its bit position (a shift/identity after
    // const-folding, never a real multiply for mask 1). `match`,
    // not `==`: derived `PartialEq` is not const, and these pure
    // byte helpers are `const fn` so fixed using/hand pairs pack
    // at compile time.
    using as u8 * USING_MASK as u8
        | match hand {
            InteractionHand::Off => OFF_HAND_MASK as u8,
            InteractionHand::Main => 0,
        }
}
/// Read the using bit back out of a packed flags byte.
#[inline]
pub const fn bedrock_using_item(flags: u8) -> bool {
    flags & USING_MASK as u8 != 0
}
/// Read the used hand back out of a packed flags byte. Like Horizon,
/// the off-hand bit is independent of the using bit.
#[inline]
pub const fn bedrock_used_hand(flags: u8) -> InteractionHand {
    if flags & OFF_HAND_MASK as u8 != 0 {
        InteractionHand::Off
    } else {
        InteractionHand::Main
    }
}
/// Read the spin-attack bit back out of a packed flags byte.
/// [`bedrock_flags`] packs only the using/hand pair, so a live
/// spin bit reaches a packed byte by preservation
/// ([`bedrock_with_using`] / [`set_flag`]) or by
/// [`bedrock_with_spin_attack`], never by being re-derived
/// from the pair.
#[inline]
pub const fn bedrock_spin_attack(flags: u8) -> bool {
    flags & SPIN_ATTACK_MASK as u8 != 0
}
/// Set/clear the using bit on a packed byte. Both directions
/// preserve the hand (and any other bits): Horizon's
/// `stopUsingItem` clears only the using bit, so clearing must
/// not erase a recorded off hand (byte 3 -> 2, not 0).
#[inline]
pub const fn bedrock_with_using(flags: u8, using: bool) -> u8 {
    // Branchless form of set/clear-one-bit: clear the bit, then
    // OR the scaled 0/1 back in. Identical for every byte (the
    // exhaustive test below pins all 256 x both directions);
    // the server overlays this onto the wire byte per player.
    (flags & !(USING_MASK as u8)) | using as u8 * USING_MASK as u8
}
/// Set/clear the hand bit on a packed byte, preserving the
/// using and spin bits (and any other bits). The packed-byte
/// owner (the live server keeps no `SyncedValues`) previously
/// had readers for all three defined bits but an overlay
/// writer only for using: recording a hand change meant
/// re-packing through [`bedrock_flags`], which silently drops
/// a live spin bit, or open-coding the mask outside this
/// owner. Same branchless clear-then-OR form as
/// [`bedrock_with_using`].
#[inline]
pub const fn bedrock_with_hand(flags: u8, hand: InteractionHand) -> u8 {
    (flags & !(OFF_HAND_MASK as u8))
        | match hand {
            InteractionHand::Off => OFF_HAND_MASK as u8,
            InteractionHand::Main => 0,
        }
}
/// Set/clear the spin-attack bit on a packed byte, preserving
/// the using/hand pair (and any other bits): Horizon's
/// `startAutoSpinAttack` and the spin-tick expiry toggle only
/// this bit, so starting/stopping a Riptide spin on the live
/// packed byte must not disturb a recorded use. Without this
/// overlay the spin bit could be read and preserved but never
/// written on a packed byte at all.
#[inline]
pub const fn bedrock_with_spin_attack(flags: u8, spin: bool) -> u8 {
    (flags & !(SPIN_ATTACK_MASK as u8)) | spin as u8 * SPIN_ATTACK_MASK as u8
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::synced_values::DataValue;

    struct Noop;
    impl Observer<u8> for Noop {
        type Error = std::convert::Infallible;
        fn updated(&mut self, _: &mut SyncedValues<u8>, _: u8) -> Result<(), Self::Error> {
            Ok(())
        }
    }

    #[test]
    fn bedrock_byte_round_trips_using_and_hand() {
        for (using, hand, byte) in [
            (false, InteractionHand::Main, 0),
            (false, InteractionHand::Off, 2),
            (true, InteractionHand::Main, 1),
            (true, InteractionHand::Off, 3),
        ] {
            assert_eq!(bedrock_flags(using, hand), byte);
            assert_eq!(bedrock_using_item(byte), using);
            assert_eq!(bedrock_used_hand(byte), hand);
        }
        // Idle off hand (stopUsingItem cleared only the using
        // bit): byte 2, matching inventory_use's arbitration
        // owner and the sync_state wire byte.
        assert_eq!(bedrock_flags(false, InteractionHand::Off), 2);
        assert!(!bedrock_using_item(2));
        assert_eq!(bedrock_used_hand(2), InteractionHand::Off);
        // Overlaying using (spyglass/brush/horn pose) keeps the hand.
        assert_eq!(bedrock_with_using(2, true), 3);
        assert_eq!(bedrock_with_using(3, true), 3);
        // Clearing using preserves the recorded hand
        // (stopUsingItem semantics): 3 -> 2, never 0.
        assert_eq!(bedrock_with_using(3, false), 2);
        assert_eq!(bedrock_with_using(2, false), 2);
        assert_eq!(bedrock_with_using(1, false), 0);
        assert_eq!(bedrock_with_using(0, false), 0);
    }

    #[test]
    fn packed_byte_matches_synchronized_storage() {
        let mut data = SyncedValues::new(&[DataValue { id: FLAGS_ID, value: 0 }]).unwrap();
        let mut observer = Noop;
        set_flag(&mut data, OFF_HAND_MASK, true, &mut observer).unwrap();
        set_flag(&mut data, USING_MASK, true, &mut observer).unwrap();
        assert_eq!(data.get(FLAGS_ID).unwrap(), bedrock_flags(true, InteractionHand::Off));
        assert!(using_item(&data).unwrap());
        assert_eq!(used_hand(&data).unwrap(), InteractionHand::Off);
        set_flag(&mut data, USING_MASK, false, &mut observer).unwrap();
        // Synchronized storage and the packed Bedrock byte
        // agree after the use stops: hand bit survives.
        assert_eq!(data.get(FLAGS_ID).unwrap(), OFF_HAND_MASK as u8);
        assert_eq!(data.get(FLAGS_ID).unwrap(),
                   bedrock_flags(false, InteractionHand::Off));
        assert_eq!(bedrock_with_using(3, false), 2);
        // Unknown storage id stays an error, never a guessed default.
        let empty = SyncedValues::<u8>::new(&[]).unwrap();
        assert_eq!(using_item(&empty), Err(FLAGS_ID));
        assert_eq!(used_hand(&empty), Err(FLAGS_ID));
        // Unrelated bits in the byte survive pack/unpack and
        // the using overlay (server.rs overlays spyglass etc.
        // onto the sync_state byte via bedrock_with_using).
        assert_eq!(bedrock_with_using(0b1010_0010, true), 0b1010_0011);
        assert_eq!(bedrock_with_using(0b1010_0011, false), 0b1010_0010);
    }

    #[test]
    fn set_flag_ignores_undefined_mask_bits() {
        struct Counting(u32);
        impl Observer<u8> for Counting {
            type Error = std::convert::Infallible;
            fn updated(&mut self, _: &mut SyncedValues<u8>, _: u8) -> Result<(), Self::Error> {
                self.0 += 1;
                Ok(())
            }
        }
        // Unrelated bits plus a recorded off hand.
        let mut data =
            SyncedValues::new(&[DataValue { id: FLAGS_ID, value: 0b1010_0010 }]).unwrap();
        let mut observer = Counting(0);
        // Undefined bits alone change nothing and do not notify.
        // (0x04 is not undefined: it is the spin-attack bit,
        // covered by spin_attack_bit_is_defined_and_writable.)
        set_flag(&mut data, 0x88, true, &mut observer).unwrap();
        assert_eq!(data.get(FLAGS_ID).unwrap(), 0b1010_0010);
        assert_eq!(observer.0, 0);
        // A negative mask clears only the defined trio, never
        // the unrelated bits sharing the byte.
        set_flag(&mut data, -1, false, &mut observer).unwrap();
        assert_eq!(data.get(FLAGS_ID).unwrap(), 0b1010_0000);
        assert_eq!(observer.0, 1);
        // Defined bits in a mixed mask still apply, in one write.
        set_flag(&mut data, USING_MASK | OFF_HAND_MASK | 0x40, true, &mut observer).unwrap();
        assert_eq!(data.get(FLAGS_ID).unwrap(), 0b1010_0011);
        assert!(using_item(&data).unwrap());
        assert_eq!(used_hand(&data).unwrap(), InteractionHand::Off);
        assert_eq!(observer.0, 2);
    }

    #[test]
    fn spin_attack_bit_is_defined_and_writable() {
        // Horizon/vanilla LivingEntity defines three bits in
        // this byte: 1 using, 2 off hand, 4 spin attack
        // (isAutoSpinAttack). The spin bit must be settable and
        // clearable through set_flag like the other two; when
        // it was filtered out as "undefined", a Riptide spin
        // could neither start nor stop in synchronized storage.
        assert_eq!(SPIN_ATTACK_MASK, 4);
        let mut data = SyncedValues::new(&[DataValue { id: FLAGS_ID, value: 0 }]).unwrap();
        let mut observer = Noop;
        // startAutoSpinAttack: spin alone, no item use implied.
        set_flag(&mut data, SPIN_ATTACK_MASK, true, &mut observer).unwrap();
        assert_eq!(data.get(FLAGS_ID).unwrap(), 4);
        assert!(spin_attack(&data).unwrap());
        assert!(!using_item(&data).unwrap());
        assert_eq!(used_hand(&data).unwrap(), InteractionHand::Main);
        assert!(bedrock_spin_attack(4));
        assert!(!bedrock_spin_attack(3));
        // Spin coexists with an off-hand use in the same byte,
        // and clearing spin (spin tick expiry) leaves the
        // using/hand pair untouched.
        set_flag(&mut data, USING_MASK | OFF_HAND_MASK, true, &mut observer).unwrap();
        assert_eq!(data.get(FLAGS_ID).unwrap(), 7);
        set_flag(&mut data, SPIN_ATTACK_MASK, false, &mut observer).unwrap();
        assert_eq!(data.get(FLAGS_ID).unwrap(), 3);
        assert!(!spin_attack(&data).unwrap());
        assert!(using_item(&data).unwrap());
        assert_eq!(used_hand(&data).unwrap(), InteractionHand::Off);
        // A mixed mask applies the spin bit but still drops
        // truly undefined bits, and the packed-byte using
        // overlay preserves a live spin bit (7 -> 6 on stop).
        set_flag(&mut data, SPIN_ATTACK_MASK | 0x80, true, &mut observer).unwrap();
        assert_eq!(data.get(FLAGS_ID).unwrap(), 7);
        // Packed-byte overlays: spin start/stop and hand
        // changes preserve the rest of the byte. Re-packing
        // the pair through bedrock_flags would drop the spin
        // bit (bedrock_flags(true, Off) == 3, never 7).
        assert_eq!(bedrock_with_spin_attack(3, true), 7);
        assert_eq!(bedrock_with_spin_attack(7, false), 3);
        assert_eq!(bedrock_with_hand(5, InteractionHand::Off), 7);
        assert_eq!(bedrock_with_hand(7, InteractionHand::Main), 5);
        assert_eq!(bedrock_with_using(7, false), 6);
        assert!(bedrock_spin_attack(bedrock_with_using(7, false)));
        // Unknown storage id stays an error, never a default.
        let empty = SyncedValues::<u8>::new(&[]).unwrap();
        assert_eq!(spin_attack(&empty), Err(FLAGS_ID));
    }

    #[test]
    fn noop_set_flag_skips_write_and_byte_helpers_are_const() {
        // Regression (speed): the pure packed-byte helpers are
        // `const fn`, so a fixed using/hand pair packs and
        // unpacks at compile time; this block did not compile
        // when they were plain `fn`.
        const PACKED: u8 = bedrock_flags(true, InteractionHand::Off);
        const PACKED_USING: bool = bedrock_using_item(PACKED);
        const PACKED_HAND: InteractionHand = bedrock_used_hand(PACKED);
        const CLEARED: u8 = bedrock_with_using(7, false);
        const CLEARED_SPIN: bool = bedrock_spin_attack(CLEARED);
        const SPINNING: u8 = bedrock_with_spin_attack(3, true);
        const OFFHAND_SPIN: u8 = bedrock_with_hand(5, InteractionHand::Off);
        assert_eq!(PACKED, 3);
        assert!(PACKED_USING);
        assert_eq!(PACKED_HAND, InteractionHand::Off);
        assert_eq!(CLEARED, 6);
        assert!(CLEARED_SPIN);
        assert_eq!(SPINNING, 7);
        assert_eq!(OFFHAND_SPIN, 7);

        struct Counting(u32);
        impl Observer<u8> for Counting {
            type Error = std::convert::Infallible;
            fn updated(&mut self, _: &mut SyncedValues<u8>, _: u8) -> Result<(), Self::Error> {
                self.0 += 1;
                Ok(())
            }
        }
        // Using + off hand recorded, plus unrelated high bits.
        let mut data =
            SyncedValues::new(&[DataValue { id: FLAGS_ID, value: 0b1010_0011 }]).unwrap();
        let mut observer = Counting(0);
        // No-op writes -- bit already set, bit already clear,
        // mask naming no defined bit -- skip `SyncedValues::set`
        // entirely: no observer callback, no dirty flag, byte
        // (high bits included) untouched, exactly as the equal
        // `force = false` set behaved before the fast path.
        set_flag(&mut data, USING_MASK, true, &mut observer).unwrap();
        set_flag(&mut data, SPIN_ATTACK_MASK, false, &mut observer).unwrap();
        set_flag(&mut data, 0x88, true, &mut observer).unwrap();
        assert_eq!(observer.0, 0);
        assert!(!data.is_dirty());
        assert!(!data.item_dirty(FLAGS_ID).unwrap());
        assert_eq!(data.get(FLAGS_ID).unwrap(), 0b1010_0011);
        // A real change still goes through `set` exactly once:
        // one callback, dirty marked, unrelated bits preserved
        // by the `u8` arithmetic (no sign-extension detour).
        set_flag(&mut data, USING_MASK, false, &mut observer).unwrap();
        assert_eq!(observer.0, 1);
        assert!(data.is_dirty());
        assert!(data.item_dirty(FLAGS_ID).unwrap());
        assert_eq!(data.get(FLAGS_ID).unwrap(), 0b1010_0010);
    }

    #[test]
    fn packed_helpers_and_set_flag_exhaustive_over_all_bytes() {
        // Pins the branchless packed helpers and `set_flag`'s
        // defined-bits filter for every possible byte, not just
        // the sampled values above: a mask-scaling or
        // bit-preservation slip on any of the 256 bytes (or an
        // undefined mask bit leaking in) fails here.
        struct Counting(u32);
        impl Observer<u8> for Counting {
            type Error = std::convert::Infallible;
            fn updated(&mut self, _: &mut SyncedValues<u8>, _: u8) -> Result<(), Self::Error> {
                self.0 += 1;
                Ok(())
            }
        }
        for byte in 0..=u8::MAX {
            assert_eq!(bedrock_using_item(byte), byte & 1 != 0);
            assert_eq!(
                bedrock_used_hand(byte),
                if byte & 2 != 0 {
                    InteractionHand::Off
                } else {
                    InteractionHand::Main
                }
            );
            assert_eq!(bedrock_spin_attack(byte), byte & 4 != 0);
            for using in [false, true] {
                let next = bedrock_with_using(byte, using);
                // Only bit 0 may move; the other seven bits --
                // hand, spin, and undefined bits alike -- survive.
                assert_eq!(next & !1, byte & !1);
                assert_eq!(bedrock_using_item(next), using);
            }
            // Same one-bit-only guarantee for the hand and
            // spin overlays, over every byte.
            for hand in [InteractionHand::Main, InteractionHand::Off] {
                let next = bedrock_with_hand(byte, hand);
                assert_eq!(next & !2, byte & !2);
                assert_eq!(bedrock_used_hand(next), hand);
            }
            for spin in [false, true] {
                let next = bedrock_with_spin_attack(byte, spin);
                assert_eq!(next & !4, byte & !4);
                assert_eq!(bedrock_spin_attack(next), spin);
            }
            // `set_flag` over hostile masks: only the defined
            // trio (bits 0..=2 named by the mask) may change,
            // and the observer fires iff the byte changed.
            for mask in [i32::MIN, -1, 0, 1, 2, 4, 7, 0x88, i32::MAX] {
                for value in [false, true] {
                    let defined = (mask & 7) as u8;
                    let expected = if value {
                        byte | defined
                    } else {
                        byte & !defined
                    };
                    let mut data =
                        SyncedValues::new(&[DataValue { id: FLAGS_ID, value: byte }]).unwrap();
                    let mut observer = Counting(0);
                    set_flag(&mut data, mask, value, &mut observer).unwrap();
                    assert_eq!(data.get(FLAGS_ID).unwrap(), expected);
                    assert_eq!(observer.0, u32::from(expected != byte));
                    assert_eq!(data.is_dirty(), expected != byte);
                }
            }
        }
    }
}
