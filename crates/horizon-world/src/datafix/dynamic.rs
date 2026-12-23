//! What DataFixerUpper's `Dynamic` over `NbtOps` does with values: number and
//! string views, maps and lists, field edits. Fixes use these to stay close to
//! the Java they port.
//!
//! Bedrock harmonization: the copied core keeps Horizon's shape, with three
//! Java-semantics corrections where the copy diverged from the
//! `Dynamic`/`NbtOps` and `NamespacedSchema` behavior it names (`set` on a
//! non-map, `namespaced` on an unparseable id, `or_empty_map` on a present
//! non-map). The `bedrock_field_*` readers at the end run the same `Number`
//! views over a
//! saved Bedrock record compound, with the saved-state boundary policy the
//! Bedrock server's records rely on (non-finite floats are corrupt, never a
//! value; negative zero folds to positive zero). They are the single owner
//! of that field reading for the player record; the Java datafix path keeps
//! the unfiltered `as_*` semantics above.
use horizon_core::nbt::{Compound, JavaString, Tag};

pub fn key(s: &str) -> JavaString {
    JavaString::from(s)
}
pub fn string(s: &str) -> Tag {
    Tag::String(JavaString::from(s))
}
pub fn empty_map() -> Tag {
    Tag::Compound(Compound::new())
}
pub fn boolean(b: bool) -> Tag {
    Tag::Byte(i8::from(b))
}
pub fn int_list(values: &[i32]) -> Tag {
    Tag::IntArray(values.to_vec())
}

/// A Java `Number` from a numeric tag (`Tag.asNumber`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Number {
    Byte(i8),
    Short(i16),
    Int(i32),
    Long(i64),
    Float(f32),
    Double(f64),
}
impl Number {
    pub fn int_value(self) -> i32 {
        match self {
            Self::Byte(v) => i32::from(v),
            Self::Short(v) => i32::from(v),
            Self::Int(v) => v,
            Self::Long(v) => v as i32,
            Self::Float(v) => v as i32,
            Self::Double(v) => v as i32,
        }
    }
    pub fn long_value(self) -> i64 {
        match self {
            Self::Byte(v) => i64::from(v),
            Self::Short(v) => i64::from(v),
            Self::Int(v) => i64::from(v),
            Self::Long(v) => v,
            Self::Float(v) => v as i64,
            Self::Double(v) => v as i64,
        }
    }
    pub fn double_value(self) -> f64 {
        match self {
            Self::Byte(v) => f64::from(v),
            Self::Short(v) => f64::from(v),
            Self::Int(v) => f64::from(v),
            Self::Long(v) => v as f64,
            Self::Float(v) => f64::from(v),
            Self::Double(v) => v,
        }
    }
    pub fn float_value(self) -> f32 {
        match self {
            Self::Double(v) => v as f32,
            Self::Long(v) => v as f32,
            other => other.double_value() as f32,
        }
    }
    pub fn byte_value(self) -> i8 {
        match self {
            Self::Byte(v) => v,
            Self::Short(v) => v as i8,
            Self::Int(v) => v as i8,
            Self::Long(v) => v as i8,
            Self::Float(v) => (v as i32) as i8,
            Self::Double(v) => (v as i32) as i8,
        }
    }
    /// `Number.toString` of the boxed value.
    pub fn java_string(self) -> String {
        match self {
            Self::Byte(v) => v.to_string(),
            Self::Short(v) => v.to_string(),
            Self::Int(v) => v.to_string(),
            Self::Long(v) => v.to_string(),
            Self::Float(v) => horizon_core::java_number::float_to_string(v),
            Self::Double(v) => horizon_core::java_number::double_to_string(v),
        }
    }
}

pub fn as_number(tag: &Tag) -> Option<Number> {
    Some(match tag {
        Tag::Byte(v) => Number::Byte(*v),
        Tag::Short(v) => Number::Short(*v),
        Tag::Int(v) => Number::Int(*v),
        Tag::Long(v) => Number::Long(*v),
        Tag::Float(v) => Number::Float(f32::from_bits(*v)),
        Tag::Double(v) => Number::Double(f64::from_bits(*v)),
        _ => return None,
    })
}
pub fn as_int(tag: Option<&Tag>, default: i32) -> i32 {
    tag.and_then(as_number).map_or(default, Number::int_value)
}
pub fn as_long(tag: Option<&Tag>, default: i64) -> i64 {
    tag.and_then(as_number).map_or(default, Number::long_value)
}
pub fn as_double(tag: Option<&Tag>, default: f64) -> f64 {
    tag.and_then(as_number)
        .map_or(default, Number::double_value)
}
pub fn as_float(tag: Option<&Tag>, default: f32) -> f32 {
    tag.and_then(as_number).map_or(default, Number::float_value)
}
/// `NbtOps.getBooleanValue`: a number that is not zero.
pub fn as_bool_opt(tag: Option<&Tag>) -> Option<bool> {
    tag.and_then(as_number).map(|n| n.double_value() != 0.0)
}
pub fn as_bool(tag: Option<&Tag>, default: bool) -> bool {
    as_bool_opt(tag).unwrap_or(default)
}
pub fn as_str(tag: Option<&Tag>) -> Option<String> {
    match tag {
        Some(Tag::String(s)) => Some(s.to_string_lossy()),
        _ => None,
    }
}
pub fn as_string(tag: Option<&Tag>, default: &str) -> String {
    as_str(tag).unwrap_or_else(|| default.to_owned())
}

/// `NbtOps.getStream`: the elements of a list or of a number array.
pub fn stream(tag: Option<&Tag>) -> Vec<Tag> {
    match tag {
        Some(Tag::List(v)) => v.clone(),
        Some(Tag::ByteArray(v)) => v.iter().map(|b| Tag::Byte(*b as i8)).collect(),
        Some(Tag::IntArray(v)) => v.iter().map(|i| Tag::Int(*i)).collect(),
        Some(Tag::LongArray(v)) => v.iter().map(|l| Tag::Long(*l)).collect(),
        _ => Vec::new(),
    }
}
pub fn is_list(tag: Option<&Tag>) -> bool {
    matches!(
        tag,
        Some(Tag::List(_) | Tag::ByteArray(_) | Tag::IntArray(_) | Tag::LongArray(_))
    )
}

pub fn get<'a>(tag: &'a Tag, field: &str) -> Option<&'a Tag> {
    tag.get(field)
}
pub fn map(tag: &Tag) -> Option<&Compound> {
    match tag {
        Tag::Compound(c) => Some(c),
        _ => None,
    }
}
/// `Dynamic.set` over `NbtOps`: `NbtOps.set` copies a compound, and for
/// any other input starts from a fresh compound — so setting a field on a
/// corrupt scalar/list value replaces it with a one-field map instead of
/// silently dropping the field (the DFU default-ops behavior, not
/// `NbtOps`'s).
pub fn set(tag: &mut Tag, field: &str, value: Tag) {
    if !matches!(tag, Tag::Compound(_)) {
        *tag = empty_map();
    }
    if let Tag::Compound(c) = tag {
        c.insert(key(field), value);
    }
}
pub fn remove(tag: &mut Tag, field: &str) -> Option<Tag> {
    match tag {
        Tag::Compound(c) => c.remove(&key(field)),
        _ => None,
    }
}
pub fn has(tag: &Tag, field: &str) -> bool {
    tag.get(field).is_some()
}
/// `Dynamic.renameField`.
pub fn rename(tag: &mut Tag, from: &str, to: &str) {
    if let Some(v) = remove(tag, from) {
        set(tag, to, v);
    }
}
/// `Dynamic.update`: apply `f` to a field that is present.
pub fn update(tag: &mut Tag, field: &str, f: impl FnOnce(Tag) -> Tag) {
    if let Some(v) = remove(tag, field) {
        set(tag, field, f(v));
    }
}
/// `Dynamic.renameAndFixField`: the fixed value under the new name, removed when
/// the fix gives nothing.
pub fn rename_and_fix(tag: &mut Tag, from: &str, to: &str, f: impl FnOnce(Tag) -> Option<Tag>) {
    if let Some(v) = remove(tag, from)
        && let Some(v) = f(v)
    {
        set(tag, to, v);
    }
}
/// `Dynamic.copyField`.
pub fn copy_field(from: &Tag, field: &str, to: &mut Tag, to_field: &str) {
    if let Some(v) = from.get(field) {
        set(to, to_field, v.clone());
    }
}
/// `Dynamic.equals(emptyMap())`: the map a record remembers it was read from
/// (see `datafix::mark_read`) is not part of the value.
pub fn is_empty_map(tag: &Tag) -> bool {
    matches!(tag, Tag::Compound(c) if c.keys().all(|k| *k == key(super::LAST_READ)))
}
/// `Dynamic.orElseEmptyMap` of an optional field: only a compound is kept;
/// an absent field and a present non-map (a corrupt scalar/list saved where
/// a map belongs) both become the empty map, so the corrupt value cannot
/// leak downstream as if it were the map (e.g. into `custom_data`).
pub fn or_empty_map(tag: Option<&Tag>) -> Tag {
    match tag {
        Some(tag @ Tag::Compound(_)) => tag.clone(),
        _ => empty_map(),
    }
}
/// `NamespacedSchema.ensureNamespaced`: a purely textual prefix — any id
/// without a colon gains `minecraft:`, parseable or not (an uppercase or
/// otherwise invalid legacy id is prefixed, not left bare to miss every
/// `minecraft:`-keyed match downstream); an id with a colon is untouched.
pub fn namespaced(id: &str) -> String {
    if id.contains(':') {
        id.to_owned()
    } else {
        format!("minecraft:{id}")
    }
}

/// `Dynamic.asLongStreamOpt` over `NbtOps`: a long array, or a list or array
/// whose elements are all numbers.
pub fn as_long_stream(tag: Option<&Tag>) -> Option<Vec<i64>> {
    match tag? {
        Tag::LongArray(v) => Some(v.clone()),
        t if is_list(Some(t)) => stream(Some(t))
            .iter()
            .map(|e| as_number(e).map(Number::long_value))
            .collect(),
        _ => None,
    }
}
/// `Dynamic.asIntStreamOpt` over `NbtOps`.
pub fn as_int_stream(tag: Option<&Tag>) -> Option<Vec<i32>> {
    match tag? {
        Tag::IntArray(v) => Some(v.clone()),
        t if is_list(Some(t)) => stream(Some(t))
            .iter()
            .map(|e| as_number(e).map(Number::int_value))
            .collect(),
        _ => None,
    }
}
/// `Dynamic.asByteBufferOpt` over `NbtOps`.
pub fn as_byte_buffer(tag: Option<&Tag>) -> Option<Vec<u8>> {
    match tag? {
        Tag::ByteArray(v) => Some(v.clone()),
        t if is_list(Some(t)) => stream(Some(t))
            .iter()
            .map(|e| as_number(e).map(|n| n.byte_value() as u8))
            .collect(),
        _ => None,
    }
}
/// `ChunkHeightAndBiomeFix.ceillog2` (`Math.ceil(Math.log(n) / Math.log(2))`,
/// which is exact for every palette size).
pub fn ceillog2(n: usize) -> u32 {
    if n <= 1 {
        0
    } else {
        usize::BITS - (n - 1).leading_zeros()
    }
}

/// Bedrock saved-record field read, integer form: any numeric tag
/// widens/truncates through the copied `Number` view, but a non-finite
/// float/double is corrupt saved state and reads as absent (`None`), never
/// as Java's `longValue` zero. Non-numeric and absent fields are `None`.
pub fn bedrock_field_i64(map: &Compound, field: &str) -> Option<i64> {
    match as_number(map.get(&key(field))?)? {
        Number::Float(v) if !v.is_finite() => None,
        Number::Double(v) if !v.is_finite() => None,
        n => Some(n.long_value()),
    }
}

/// Bedrock saved-record field read, float form: any numeric tag widens
/// through the copied `Number` view; absent, non-numeric and non-finite
/// fields take `fallback`, and negative zero folds to positive zero (the
/// load normalization the saved formats rely on).
pub fn bedrock_field_f64(map: &Compound, field: &str, fallback: f64) -> f64 {
    match map.get(&key(field)).and_then(as_number) {
        Some(n) => {
            let v = n.double_value();
            if v.is_finite() {
                if v == 0.0 { 0.0 } else { v }
            } else {
                fallback
            }
        }
        None => fallback,
    }
}

#[cfg(test)]
mod bedrock_field_tests {
    use super::*;

    fn compound(entries: &[(&str, Tag)]) -> Compound {
        entries
            .iter()
            .map(|(k, v)| (key(k), v.clone()))
            .collect()
    }

    #[test]
    fn bedrock_fields_widen_and_refuse_non_finite() {
        let map = compound(&[
            ("byte", Tag::Byte(-3)),
            ("int", Tag::Int(42)),
            ("long", Tag::Long(1 << 40)),
            ("float", Tag::Float(2.75f32.to_bits())),
            ("double", Tag::Double((-0.0f64).to_bits())),
            ("nan", Tag::Double(f64::NAN.to_bits())),
            ("inf", Tag::Float(f32::INFINITY.to_bits())),
            ("text", string("7")),
        ]);
        assert_eq!(bedrock_field_i64(&map, "byte"), Some(-3));
        assert_eq!(bedrock_field_i64(&map, "int"), Some(42));
        assert_eq!(bedrock_field_i64(&map, "long"), Some(1 << 40));
        assert_eq!(bedrock_field_i64(&map, "float"), Some(2));
        assert_eq!(bedrock_field_i64(&map, "double"), Some(0));
        assert_eq!(bedrock_field_i64(&map, "nan"), None);
        assert_eq!(bedrock_field_i64(&map, "inf"), None);
        assert_eq!(bedrock_field_i64(&map, "text"), None);
        assert_eq!(bedrock_field_i64(&map, "absent"), None);

        assert_eq!(bedrock_field_f64(&map, "byte", 9.0), -3.0);
        assert_eq!(bedrock_field_f64(&map, "float", 9.0), 2.75);
        assert_eq!(
            bedrock_field_f64(&map, "double", 9.0).to_bits(),
            0.0f64.to_bits()
        );
        assert_eq!(bedrock_field_f64(&map, "nan", 9.0), 9.0);
        assert_eq!(bedrock_field_f64(&map, "inf", 9.0), 9.0);
        assert_eq!(bedrock_field_f64(&map, "text", 9.0), 9.0);
        assert_eq!(bedrock_field_f64(&map, "absent", 9.0), 9.0);
    }

    #[test]
    fn set_replaces_non_maps_and_namespaced_prefixes_textually() {
        // NbtOps.set on a corrupt scalar/list: fresh one-field compound.
        for mut tag in [Tag::Int(7), Tag::List(vec![Tag::Int(1)]), Tag::End] {
            set(&mut tag, "dimension", string("minecraft:overworld"));
            assert_eq!(
                as_str(tag.get("dimension")).as_deref(),
                Some("minecraft:overworld")
            );
            assert!(matches!(tag, Tag::Compound(_)));
        }
        // A compound keeps its other fields.
        let mut tag = Tag::compound([("keep", Tag::Int(1))]);
        set(&mut tag, "yaw", Tag::Float(0));
        assert_eq!(as_int(tag.get("keep"), 0), 1);
        assert_eq!(as_float(tag.get("yaw"), 9.0), 0.0);

        assert_eq!(namespaced("stone"), "minecraft:stone");
        assert_eq!(namespaced("Stone"), "minecraft:Stone");
        assert_eq!(namespaced(""), "minecraft:");
        assert_eq!(namespaced("custom:stone"), "custom:stone");
        assert_eq!(namespaced("a:b:c"), "a:b:c");
    }

    #[test]
    fn or_empty_map_drops_present_non_maps() {
        // A compound is kept as-is.
        let map = Tag::compound([("keep", Tag::Int(1))]);
        assert_eq!(as_int(or_empty_map(Some(&map)).get("keep"), 0), 1);
        // Absent, and present-but-not-a-map, both become the empty map.
        assert_eq!(or_empty_map(None), empty_map());
        for tag in [
            Tag::Int(7),
            string("corrupt"),
            Tag::List(vec![Tag::Int(1)]),
            Tag::ByteArray(vec![1]),
            Tag::End,
        ] {
            let result = or_empty_map(Some(&tag));
            assert_eq!(result, empty_map(), "non-map {tag:?} must not survive");
            assert!(is_empty_map(&result));
        }
    }

    #[test]
    fn java_views_keep_their_unfiltered_semantics() {
        // The datafix core is not the Bedrock boundary: NaN still narrows
        // the Java way there.
        let nan = Tag::Double(f64::NAN.to_bits());
        assert_eq!(as_long(Some(&nan), 5), 0);
        assert!(as_double(Some(&nan), 5.0).is_nan());
        assert_eq!(ceillog2(1), 0);
        assert_eq!(ceillog2(17), 5);
    }
}
