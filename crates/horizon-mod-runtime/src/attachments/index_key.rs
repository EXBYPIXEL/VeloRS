//! Allocation-free UTF-8 lookup of lossless UTF-16 attachment keys.
use super::index::AttachmentKey;
use std::{
    borrow::Borrow,
    hash::{Hash, Hasher},
    sync::Arc,
};

pub(super) enum Units<'a> {
    Saved(std::slice::Iter<'a, u16>),
    Named(std::str::EncodeUtf16<'a>),
}
impl Iterator for Units<'_> {
    type Item = u16;
    #[inline]
    fn next(&mut self) -> Option<u16> {
        match self {
            Self::Saved(it) => it.next().copied(),
            Self::Named(it) => it.next(),
        }
    }
}
impl Units<'_> {
    fn eq(self, other: Self) -> bool {
        match (self, other) {
            (Self::Saved(left), Self::Saved(right)) => left.as_slice() == right.as_slice(),
            (Self::Saved(left), Self::Named(right)) => left.copied().eq(right),
            (Self::Named(left), Self::Saved(right)) => left.eq(right.copied()),
            (Self::Named(left), Self::Named(right)) => left.eq(right),
        }
    }
}
pub(super) trait Lookup {
    fn units(&self) -> (Units<'_>, Units<'_>);
}
impl Lookup for AttachmentKey {
    fn units(&self) -> (Units<'_>, Units<'_>) {
        (Units::Saved(self.0.0.iter()), Units::Saved(self.1.0.iter()))
    }
}
pub(super) struct Named<'a>(pub &'a str, pub &'a str);
impl Lookup for Named<'_> {
    fn units(&self) -> (Units<'_>, Units<'_>) {
        (
            Units::Named(self.0.encode_utf16()),
            Units::Named(self.1.encode_utf16()),
        )
    }
}
impl PartialEq for dyn Lookup + '_ {
    fn eq(&self, other: &Self) -> bool {
        let (namespace, name) = self.units();
        let (other_namespace, other_name) = other.units();
        namespace.eq(other_namespace) && name.eq(other_name)
    }
}
impl Eq for dyn Lookup + '_ {}
impl Hash for dyn Lookup + '_ {
    #[inline]
    fn hash<H: Hasher>(&self, state: &mut H) {
        let (namespace, name) = self.units();
        // Pack four units per hasher call rather than hashing an Option
        // discriminant for each unit. Owned keys and borrowed UTF-8 lookups
        // must use exactly the same stream.
        //
        // Each component's length follows its chunks instead of preceding
        // them: a borrowed lookup then encodes its UTF-8 once, in a single
        // pass, instead of once to count the units and again to pack them.
        // The stream stays unambiguous — the trailing name length fixes how
        // many chunks belong to the name, which fixes where the namespace
        // chunks and length sit, and each length distinguishes trailing
        // zero units from zero padding in a partial final chunk.
        for units in [namespace, name] {
            let mut len = 0usize;
            let mut packed = 0u64;
            let mut shift = 0;
            for unit in units {
                len += 1;
                packed |= u64::from(unit) << shift;
                shift += 16;
                if shift == 64 {
                    state.write_u64(packed);
                    packed = 0;
                    shift = 0;
                }
            }
            if shift != 0 {
                state.write_u64(packed);
            }
            len.hash(state);
        }
    }
}
#[derive(Clone)]
pub(super) struct BucketKey(pub Arc<AttachmentKey>);
impl<'a> Borrow<dyn Lookup + 'a> for BucketKey {
    fn borrow(&self) -> &(dyn Lookup + 'a) {
        self.0.as_ref()
    }
}
impl PartialEq for BucketKey {
    fn eq(&self, other: &Self) -> bool {
        self.0 == other.0
    }
}
impl Eq for BucketKey {}
impl Hash for BucketKey {
    fn hash<H: Hasher>(&self, state: &mut H) {
        (self.0.as_ref() as &dyn Lookup).hash(state);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn lookup_equality_checks_both_components_and_lossless_units() {
        let key: AttachmentKey = ("namespace".into(), "name".into());
        let lookup = &key as &dyn Lookup;
        assert!(lookup == &Named("namespace", "name") as &dyn Lookup);
        assert!(lookup != &Named("namespace", "different") as &dyn Lookup);
        assert!(lookup != &Named("different", "name") as &dyn Lookup);
        let unpaired = (horizon_core::nbt::JavaString(vec![0xd800]), "name".into());
        assert!(&unpaired as &dyn Lookup != &Named("\u{fffd}", "name") as &dyn Lookup);
        let same_units = (horizon_core::nbt::JavaString(vec![0xd800]), "name".into());
        assert!(&unpaired as &dyn Lookup == &same_units as &dyn Lookup);
    }

    /// Records the exact hasher-call stream so stream ambiguity (which a
    /// final hash value could hide) is directly assertable.
    #[derive(Default)]
    struct Recorder(Vec<u64>);
    impl Hasher for Recorder {
        fn finish(&self) -> u64 {
            0
        }
        fn write(&mut self, bytes: &[u8]) {
            self.0.push(u64::from_le_bytes(
                bytes.try_into().expect("only u64/usize writes"),
            ));
        }
        fn write_u64(&mut self, value: u64) {
            self.0.push(value);
        }
        fn write_usize(&mut self, value: usize) {
            self.0.push(value as u64);
        }
    }
    fn stream(key: &dyn Lookup) -> Vec<u64> {
        let mut recorder = Recorder::default();
        key.hash(&mut recorder);
        recorder.0
    }

    #[test]
    fn hash_stream_is_single_pass_shape_and_delimits_components() {
        // Borrowed UTF-8 and owned UTF-16 forms of the same key, including
        // a surrogate pair, must produce the identical stream.
        let saved: AttachmentKey = ("\u{1f600}ns".into(), "name".into());
        assert_eq!(
            stream(&saved as &dyn Lookup),
            stream(&Named("\u{1f600}ns", "name") as &dyn Lookup)
        );
        // Length follows the chunks: "abcd" packs into one u64, then its
        // length, then the empty component's length.
        let abcd = u64::from(b'a')
            | u64::from(b'b') << 16
            | u64::from(b'c') << 32
            | u64::from(b'd') << 48;
        assert_eq!(stream(&Named("abcd", "") as &dyn Lookup), [abcd, 4, 0]);
        assert_eq!(stream(&Named("", "abcd") as &dyn Lookup), [0, abcd, 4]);
        // Moving units across the namespace/name boundary must change the
        // stream even when the concatenated units are identical.
        let split = stream(&Named("abcd", "efgh") as &dyn Lookup);
        assert_ne!(split, stream(&Named("abcdefgh", "") as &dyn Lookup));
        assert_ne!(split, stream(&Named("", "abcdefgh") as &dyn Lookup));
        // A trailing zero unit is not zero padding in a partial chunk.
        assert_ne!(
            stream(&Named("a\0", "") as &dyn Lookup),
            stream(&Named("a", "") as &dyn Lookup)
        );
    }
}
