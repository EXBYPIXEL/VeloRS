//! Minimal wire reader for the shim.
//!
//! Upstream `mod_api::wire` is the generated native/wasm transport codec
//! over the whole vocabulary; the Bedrock shim has no mod transport. The
//! only vendored use is decoding an `ArmPose` discriminant in a gameplay
//! test, so `Reader::take` supports exactly that record's upstream layout
//! (u32 LE discriminant; `Custom` = slot u32 LE + both/offhand bytes) and
//! refuses everything else by type. This is a documented stub, not a codec.

use crate::arm_pose::{ArmPose, CustomArmPose};

/// A refused wire read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum WireError {
    /// The buffer ended before the value did.
    Truncated,
    /// A discriminant this shim does not know.
    UnknownDiscriminant(u32),
}

/// A value the shim's reader can take. Implemented only for `ArmPose`.
pub trait WireRead: Sized {
    fn read(reader: &mut Reader<'_>) -> Result<Self, WireError>;
}

/// Cursor over a wire buffer.
pub struct Reader<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl<'a> Reader<'a> {
    pub fn new(bytes: &'a [u8]) -> Self {
        Self { bytes, at: 0 }
    }
    /// Take one value of type `T`.
    ///
    /// A failed take leaves the cursor where it started: a truncated or
    /// unknown record must not consume its discriminant (or, for `Custom`,
    /// its slot and first flag) and leave the next take misaligned inside
    /// the record that was just refused.
    pub fn take<T: WireRead>(&mut self) -> Result<T, WireError> {
        let start = self.at;
        match T::read(self) {
            Ok(value) => Ok(value),
            Err(error) => {
                self.at = start;
                Err(error)
            }
        }
    }
    fn u32(&mut self) -> Result<u32, WireError> {
        // One bounds check for the whole word: `first_chunk` refuses a
        // short tail directly, so no end-offset arithmetic and no
        // `try_into().expect(..)` panic path on the hot read.
        let raw = self
            .bytes
            .get(self.at..)
            .and_then(|rest| rest.first_chunk::<4>())
            .ok_or(WireError::Truncated)?;
        self.at += 4;
        Ok(u32::from_le_bytes(*raw))
    }
    fn u8(&mut self) -> Result<u8, WireError> {
        let byte = *self.bytes.get(self.at).ok_or(WireError::Truncated)?;
        self.at += 1;
        Ok(byte)
    }
}

impl WireRead for ArmPose {
    fn read(reader: &mut Reader<'_>) -> Result<Self, WireError> {
        Ok(match reader.u32()? {
            0 => Self::Empty,
            1 => Self::Item,
            2 => Self::Block,
            3 => Self::Bow,
            4 => Self::CrossbowHold,
            5 => Self::CrossbowCharge,
            6 => Self::ThrowTrident,
            7 => Self::TootHorn,
            8 => Self::Spyglass,
            9 => Self::Spear,
            10 => Self::Brush,
            11 => Self::Custom(CustomArmPose {
                slot: reader.u32()?,
                both: reader.u8()? != 0,
                offhand: reader.u8()? != 0,
            }),
            other => return Err(WireError::UnknownDiscriminant(other)),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn failed_take_leaves_cursor_at_record_start() {
        // Truncated `Custom`: discriminant + slot + `both` present, the
        // `offhand` byte missing. The refusal must not consume the 9 bytes
        // that were read before the buffer ran out.
        let mut bytes = 11u32.to_le_bytes().to_vec();
        bytes.extend_from_slice(&7u32.to_le_bytes());
        bytes.push(1);
        let mut reader = Reader::new(&bytes);
        assert_eq!(reader.take::<ArmPose>(), Err(WireError::Truncated));
        assert_eq!(reader.at, 0);

        // Unknown discriminant: likewise refused without consuming it, so a
        // retry reports the same discriminant instead of reading past it.
        let bytes = 99u32.to_le_bytes();
        let mut reader = Reader::new(&bytes);
        assert_eq!(
            reader.take::<ArmPose>(),
            Err(WireError::UnknownDiscriminant(99))
        );
        assert_eq!(reader.at, 0);
        assert_eq!(
            reader.take::<ArmPose>(),
            Err(WireError::UnknownDiscriminant(99))
        );

        // Successful takes still advance exactly one record each, so
        // back-to-back values stay aligned.
        let mut bytes = 3u32.to_le_bytes().to_vec();
        bytes.extend_from_slice(&11u32.to_le_bytes());
        bytes.extend_from_slice(&7u32.to_le_bytes());
        bytes.extend_from_slice(&[1, 0]);
        let mut reader = Reader::new(&bytes);
        assert_eq!(reader.take::<ArmPose>(), Ok(ArmPose::Bow));
        assert_eq!(reader.at, 4);
        assert_eq!(
            reader.take::<ArmPose>(),
            Ok(ArmPose::Custom(CustomArmPose {
                slot: 7,
                both: true,
                offhand: false,
            }))
        );
        assert_eq!(reader.at, bytes.len());
    }

    #[test]
    fn truncated_discriminant_is_refused_at_every_short_length() {
        // The discriminant word itself cut at 1..=3 bytes (and empty):
        // refused as Truncated with the cursor unmoved, never a partial
        // read or a panic. A full 4-byte word still decodes exactly.
        for len in 0..4 {
            let bytes = &3u32.to_le_bytes()[..len];
            let mut reader = Reader::new(bytes);
            assert_eq!(reader.take::<ArmPose>(), Err(WireError::Truncated));
            assert_eq!(reader.at, 0);
        }
        let bytes = 3u32.to_le_bytes();
        let mut reader = Reader::new(&bytes);
        assert_eq!(reader.take::<ArmPose>(), Ok(ArmPose::Bow));
        assert_eq!(reader.at, 4);
        // One past the last record is likewise a clean refusal.
        assert_eq!(reader.take::<ArmPose>(), Err(WireError::Truncated));
        assert_eq!(reader.at, 4);
    }
}
