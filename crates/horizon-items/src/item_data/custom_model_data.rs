//! `CustomModelData.CODEC`: ordered lists with empty defaults and ignored unknown fields.
use super::component_bool;
use crate::properties::component_float;
#[cfg(test)]
use horizon_core::color::rgb_color_from_tag;
use horizon_core::nbt::Tag;
use std::borrow::Cow;

#[derive(Clone, Copy)]
struct List<'a>(Option<&'a Tag>);
impl<'a> List<'a> {
    fn len(self) -> usize {
        match self.0 {
            None => 0,
            Some(Tag::List(v)) => v.len(),
            Some(Tag::ByteArray(v)) => v.len(),
            Some(Tag::IntArray(v)) => v.len(),
            Some(Tag::LongArray(v)) => v.len(),
            _ => unreachable!("validated list"),
        }
    }
    fn get(self, index: usize) -> Cow<'a, Tag> {
        match self.0 {
            Some(Tag::List(v)) => Cow::Borrowed(&v[index]),
            Some(Tag::ByteArray(v)) => Cow::Owned(Tag::Byte(v[index] as i8)),
            Some(Tag::IntArray(v)) => Cow::Owned(Tag::Int(v[index])),
            Some(Tag::LongArray(v)) => Cow::Owned(Tag::Long(v[index])),
            _ => unreachable!("nonempty validated list"),
        }
    }
}

#[derive(Clone, Copy)]
enum Kind {
    Float,
    Flag,
    String,
    Color,
}
const FIELDS: [(&str, Kind); 4] = [
    ("floats", Kind::Float),
    ("flags", Kind::Flag),
    ("strings", Kind::String),
    ("colors", Kind::Color),
];
fn float_bits(value: &Tag) -> Option<u32> {
    let value = component_float(value)?;
    // Java Float.equals canonicalizes all NaNs but distinguishes signed zero.
    Some(if value.is_nan() {
        0x7fc00000
    } else {
        value.to_bits()
    })
}
impl Kind {
    fn valid(self, value: &Tag) -> bool {
        match self {
            Self::Float => component_float(value).is_some(),
            Self::Flag => component_bool(value).is_some(),
            Self::String => matches!(value, Tag::String(_)),
            // Vendored-only Java colour codec (test-support-gated
            // in horizon-core); production refuses colour entries.
            #[cfg(test)]
            Self::Color => rgb_color_from_tag(value).is_some(),
            #[cfg(not(test))]
            Self::Color => false,
        }
    }
    fn equal(self, a: &Tag, b: &Tag) -> bool {
        match self {
            Self::Float => float_bits(a).is_some_and(|a| Some(a) == float_bits(b)),
            Self::Flag => component_bool(a).is_some_and(|a| Some(a) == component_bool(b)),
            Self::String => matches!((a, b), (Tag::String(a), Tag::String(b)) if a == b),
            #[cfg(test)]
            Self::Color => rgb_color_from_tag(a).is_some_and(|a| Some(a) == rgb_color_from_tag(b)),
            #[cfg(not(test))]
            Self::Color => false,
        }
    }
    fn canonical(self, value: &Tag) -> Option<Tag> {
        Some(match self {
            Self::Float => Tag::Float(float_bits(value)?),
            Self::Flag => Tag::Byte(i8::from(component_bool(value)?)),
            Self::String if matches!(value, Tag::String(_)) => value.clone(),
            Self::String => return None,
            #[cfg(test)]
            Self::Color => Tag::Int(rgb_color_from_tag(value)?),
            #[cfg(not(test))]
            Self::Color => return None,
        })
    }
}
fn lists(value: &Tag) -> Option<[List<'_>; 4]> {
    if !matches!(value, Tag::Compound(_)) {
        return None;
    }
    let mut lists = [List(None); 4];
    for (index, (name, _)) in FIELDS.iter().enumerate() {
        // `Tag::get` is the single field-lookup owner (reused thread-local
        // UTF-16 key, no allocation); a hand-rolled scan would duplicate it.
        let raw = value.get(name);
        if !matches!(
            raw,
            None | Some(Tag::List(_) | Tag::ByteArray(_) | Tag::IntArray(_) | Tag::LongArray(_))
        ) {
            return None;
        }
        lists[index] = List(raw);
    }
    Some(lists)
}

/// Validate the persistent codec without allocating or changing retained stack storage.
pub fn valid(value: &Tag) -> bool {
    lists(value).is_some_and(|lists| {
        FIELDS
            .iter()
            .zip(lists)
            .all(|((_, kind), list)| (0..list.len()).all(|index| kind.valid(&list.get(index))))
    })
}

/// Decode once at ingredient load into the canonical record/list representation.
/// Each field is `optionalFieldOf(name, List.of())`, so Horizon's encode omits
/// a list equal to the empty default; the canonical form does the same instead
/// of retaining four empty lists (matching the JSON canonicalizer, which
/// removes empty `floats`/`flags`/`strings`/`colors` arrays).
pub fn decode(value: &Tag) -> Option<Tag> {
    let lists = lists(value)?;
    let mut fields = horizon_core::nbt::Compound::new();
    for ((name, kind), list) in FIELDS.iter().zip(lists) {
        if list.len() == 0 {
            continue;
        }
        let values = (0..list.len())
            .map(|index| kind.canonical(&list.get(index)))
            .collect::<Option<Vec<_>>>()?;
        fields.insert((*name).into(), Tag::List(values));
    }
    Some(Tag::Compound(fields))
}

/// Compare borrowed live records in Java list order, including exact UTF-16 strings.
#[allow(dead_code)] // only caller is cfg(test) component_equal
pub(crate) fn equal(a: &Tag, b: &Tag) -> bool {
    let (Some(a), Some(b)) = (lists(a), lists(b)) else {
        return false;
    };
    FIELDS.iter().zip(a).zip(b).all(|(((_, kind), a), b)| {
        a.len() == b.len() && (0..a.len()).all(|index| kind.equal(&a.get(index), &b.get(index)))
    })
}

#[cfg(test)]
mod tests {
    use super::{decode, equal, valid};
    use horizon_core::nbt::Tag;

    fn floats(values: &[f32]) -> Tag {
        Tag::List(values.iter().map(|v| Tag::Float(v.to_bits())).collect())
    }

    #[test]
    fn empty_and_unknown_fields_decode_to_empty_record() {
        // optionalFieldOf defaults: missing/empty lists are omitted on encode,
        // unknown fields are ignored by the record codec.
        let value = Tag::compound([
            ("floats", Tag::List(vec![])),
            ("unknown", Tag::Int(7)),
        ]);
        assert!(valid(&value));
        assert_eq!(decode(&value), Some(Tag::compound([] as [(&str, Tag); 0])));
        assert!(equal(&value, &Tag::compound([] as [(&str, Tag); 0])));
    }

    #[test]
    fn decode_canonicalizes_each_list_and_omits_empty_ones() {
        let value = Tag::compound([
            ("floats", Tag::List(vec![Tag::Int(2), Tag::Double(0.5f64.to_bits())])),
            ("flags", Tag::ByteArray(vec![1, 0])),
            ("strings", Tag::List(vec![Tag::String("a".into())])),
            ("colors", Tag::List(vec![Tag::List(vec![
                Tag::Float(1.0f32.to_bits()),
                Tag::Float(0.0f32.to_bits()),
                Tag::Float(0.0f32.to_bits()),
            ])])),
        ]);
        assert_eq!(
            decode(&value),
            Some(Tag::compound([
                ("colors", Tag::List(vec![Tag::Int(-65536)])),
                ("flags", Tag::List(vec![Tag::Byte(1), Tag::Byte(0)])),
                ("floats", floats(&[2.0, 0.5])),
                ("strings", Tag::List(vec![Tag::String("a".into())])),
            ]))
        );
    }

    #[test]
    fn malformed_records_are_rejected() {
        for value in [
            Tag::Int(1),
            Tag::compound([("floats", Tag::Int(1))]),
            Tag::compound([("floats", Tag::List(vec![Tag::String("x".into())]))]),
            Tag::compound([("strings", Tag::List(vec![Tag::Int(1)]))]),
            Tag::compound([("colors", Tag::List(vec![Tag::List(vec![Tag::Int(1)])]))]),
        ] {
            assert!(!valid(&value), "{value:?}");
            assert_eq!(decode(&value), None);
            assert!(!equal(&value, &value));
        }
    }

    #[test]
    fn equality_is_java_list_equality() {
        // Float.equals: all NaNs equal, signed zeroes distinct.
        let nan = Tag::compound([("floats", Tag::List(vec![Tag::Float(0x7fc0_0001)]))]);
        let nan2 = Tag::compound([("floats", floats(&[f32::NAN]))]);
        assert!(equal(&nan, &nan2));
        let pos = Tag::compound([("floats", floats(&[0.0]))]);
        let neg = Tag::compound([("floats", floats(&[-0.0]))]);
        assert!(!equal(&pos, &neg));
        // Boxed-number conversions compare by decoded value, order matters.
        let flags = Tag::compound([("flags", Tag::ByteArray(vec![1, 0]))]);
        let flags2 = Tag::compound([("flags", Tag::List(vec![Tag::Int(3), Tag::Int(0)]))]);
        assert!(equal(&flags, &flags2));
    }
}
