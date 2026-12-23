//! Reading and writing single NBT values the way vanilla's codecs accept them.
use horizon_core::nbt::Tag;

pub fn string(s: &str) -> Tag {
    Tag::String(s.into())
}
pub fn text(tag: Option<&Tag>) -> Option<String> {
    let Some(Tag::String(s)) = tag else {
        return None;
    };
    // ASCII fast path, mirroring the owner's `push_units`/`units_are` on
    // the way in: the ids and names nearly every string read here is
    // ASCII, and for those the lossy decoder's surrogate handling is pure
    // overhead. `all` stops at the first non-ASCII unit, so a non-ASCII
    // string (an unpaired surrogate included) pays one comparison before
    // keeping the exact lossy decode it had.
    if s.0.iter().all(|&unit| unit < 0x80)
        && let Ok(text) = String::from_utf8(s.0.iter().map(|&unit| unit as u8).collect())
    {
        // Every unit is a valid one-byte UTF-8 sequence, so this cannot
        // fail; the `let Ok` keeps the lossy fallback instead of an unwrap.
        return Some(text);
    }
    Some(s.to_string_lossy())
}
/// Any numeric tag as i64 (vanilla's `getIntOr` etc. accept every number type).
/// Delegates to the owner's [`Tag::as_i64`]: a non-finite float/double is
/// `None`, never a silently valid 0 (NaN) or `i64::MAX`/`MIN` (infinity) —
/// a corrupt `TrackOutput: NaN` must keep its caller's default, and a corrupt
/// `LastExecution: Infinity` must not become a real timestamp.
pub fn number(tag: Option<&Tag>) -> Option<i64> {
    tag?.as_i64()
}
/// Any numeric tag as f64, keeping a float's or double's fraction.
pub fn float(tag: Option<&Tag>) -> Option<f64> {
    tag?.as_f64()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn non_finite_floats_are_not_numbers() {
        for tag in [
            Tag::Float(f32::NAN.to_bits()),
            Tag::Float(f32::INFINITY.to_bits()),
            Tag::Float(f32::NEG_INFINITY.to_bits()),
            Tag::Double(f64::NAN.to_bits()),
            Tag::Double(f64::INFINITY.to_bits()),
            Tag::Double(f64::NEG_INFINITY.to_bits()),
        ] {
            assert_eq!(number(Some(&tag)), None, "{tag:?}");
        }
    }

    #[test]
    fn text_reads_ascii_non_ascii_and_lossy_alike() {
        // The ASCII fast path and the lossy decode must agree exactly:
        // plain ids, empty, non-ASCII, a surrogate pair, and an unpaired
        // surrogate (which only the lossy decode may touch).
        for value in ["minecraft:diamond_sword", "", "سلام دنیا", "a\u{1F600}b"] {
            assert_eq!(text(Some(&string(value))).as_deref(), Some(value), "{value:?}");
        }
        let unpaired = Tag::String(horizon_core::nbt::JavaString(vec![0xD800, u16::from(b'a')]));
        assert_eq!(text(Some(&unpaired)).as_deref(), Some("\u{FFFD}a"));
        assert_eq!(text(Some(&Tag::Int(1))), None);
        assert_eq!(text(None), None);
    }

    #[test]
    fn finite_numbers_still_widen_and_truncate() {
        assert_eq!(number(Some(&Tag::Byte(-3))), Some(-3));
        assert_eq!(number(Some(&Tag::Long(i64::MAX))), Some(i64::MAX));
        assert_eq!(number(Some(&Tag::Float((-1.9_f32).to_bits()))), Some(-1));
        assert_eq!(number(Some(&Tag::Double(2.9_f64.to_bits()))), Some(2));
        assert_eq!(number(Some(&string("2"))), None);
        assert_eq!(number(None), None);
        assert_eq!(float(Some(&Tag::Double(2.5_f64.to_bits()))), Some(2.5));
        assert_eq!(float(Some(&Tag::Int(-7))), Some(-7.0));
        // Negative zero folds to positive zero, as on load.
        let zero = float(Some(&Tag::Double((-0.0_f64).to_bits()))).unwrap();
        assert_eq!(zero.to_bits(), 0.0_f64.to_bits());
    }
}
