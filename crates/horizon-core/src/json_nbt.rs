//! Iterative JSON/NBT conversion, following 26.3 JsonOps and NbtOps.
//!
//! Call at boundaries, not on the tick. NbtAccounter's 512-container limit
//! applies before cloning payloads, with O(depth) traversal memory beyond
//! the output itself (the field projection additionally holds one
//! borrowed reference per projected field while it validates, so a
//! refused field is never cloned first); scalar and typed-array tags
//! do not add nesting. Conversion is intentionally lossy: JSON has no
//! numeric tag widths, typed arrays become lists, and byte booleans
//! become JSON numbers.
//!
//! Bedrock status / visibility audit (grep of `src/` + `crates/`):
//! every `pub` surface below (`JsonNbtError` + variants, `json_to_tag`,
//! `json_to_compound`, `json_fields_to_compound`, `tag_to_json`,
//! `JsonTag::new`/`to_json`) has a non-test caller in another crate,
//! so none is demoted to `pub(crate)`/`cfg(test)`/`test-support`:
//! demotion is compile-enforced impossible from this sole file —
//! it would break those caller crates, which cannot be rewired here.
//! No vendored-only or test-only surface remains. Per surface:
//! - `json_to_tag`/`tag_to_json`: live in `src/` (plugin boundary in
//!   `plugins.rs`, inline loot-table SNBT→JSON in `commands.rs`) and
//!   horizon-world loot `NbtPredicate` / `set_custom_data` / block
//!   component matchers (its local JsonOps copy deleted; top-level
//!   null stays no-tag there, nested null and >512 containers match
//!   nothing), plus horizon-items/-assets/-gameplay/-client-core.
//! - `JsonNbtError`: return type of horizon-items
//!   `parse_consumable`/`parse_death_effects`, matched exhaustively
//!   by horizon-client-lib `api_text`'s error mapping.
//! - `json_to_compound`: horizon-items `ingredient_defaults`
//!   prototype conversion (production, ahead of its test module).
//! - `json_fields_to_compound` and `JsonTag::new`/`to_json`: the
//!   narrowest surfaces — only horizon-client-lib `api_text`
//!   (`metadata`/`Payloads`), reached through horizon-gameplay
//!   `api_values` text boundary (`to_api`/`to_engine`/`captured_text`);
//!   no direct `src/` caller. Demote only together with rewiring or
//!   feature-gating `api_text` in its own crate.
//!
//! Known limits, stated plainly: mixed-type JSON arrays stay mixed
//! lists here (Java `ListTag.add` would silently drop mismatched
//! elements; the Bedrock wire boundary refuses mixed lists instead
//! of losing data at conversion), key order is neither JSON
//! insertion order nor one order in both directions (a `Compound`
//! iterates keys by UTF-16 units, so supplementary-plane keys sort
//! before U+E000..=U+FFFF there, while `tag_to_json`'s
//! `Value::Object` iterates serde_json `Map` order — Unicode
//! scalar/UTF-8 byte order, `preserve_order` is off — where those
//! same keys sort after U+E000..=U+FFFF), and JSON numbers are
//! already rounded by serde_json before this module sees them, so an
//! integral decimal converts by its held f64 value, not its source
//! text.
//! Remaining local converters with deliberately different semantics
//! live in their owning modules, not here: structure-processor
//! `json_to_nbt` (Int/Double widths), scoreboard component
//! conversion (Byte<->Bool), generator-structures `tag_json`
//! (lossy strings), and datafix's literal-preserving `Json`.

use crate::nbt::{Compound, JavaString, Tag};
use serde_json::{Map, Number, Value};

const MAX_DEPTH: usize = 512;

/// A value that cannot cross the shared JSON/NBT representation boundary.
#[derive(Clone, Copy, Debug)]
#[cfg_attr(test, derive(PartialEq, Eq))]
pub enum JsonNbtError {
    /// JsonOps exposes nested JsonNull as Java null and refuses conversion.
    NestedNull,
    /// More than vanilla NBT's 512 nested list/compound containers.
    TooDeep,
    /// Tag→JSON only: JSON Value cannot hold NaN or infinity. Gson's strict
    /// JSON writer also refuses these numbers. Never substitute null or text.
    NonFinite,
    /// Tag→JSON only: a string or compound key contains an unpaired UTF-16
    /// surrogate. JSON Value uses UTF-8; never replace invalid units lossily.
    InvalidString,
}
impl std::fmt::Display for JsonNbtError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::NestedNull => "JSON-to-NBT does not accept nested null",
            Self::TooDeep => "NBT nesting exceeds 512 containers",
            Self::NonFinite => "JSON cannot represent a non-finite NBT number",
            Self::InvalidString => "JSON cannot represent an unpaired UTF-16 surrogate",
        })
    }
}
impl std::error::Error for JsonNbtError {}

/// Convert JSON metadata using JsonOps→NbtOps numeric and nested-null rules.
/// Top-level null becomes End. An integral f64 converts by its exact f64
/// value (Java's doubleValue/longValue pair), never by re-reading
/// serde_json's shortest-roundtrip spelling as an exact decimal: that
/// spelling of 1234567890123456768.0 is "1.2345678901234568e18", whose
/// literal value (...56800) is a different long than the number holds.
/// UTF-8 input preserves valid UTF-16 pairs; lone surrogates cannot reach
/// this function through JSON Value.
pub fn json_to_tag(value: &Value) -> Result<Tag, JsonNbtError> {
    build_tag(JsonInput::Value(value), 0)
}

/// Convert a borrowed object without cloning the JSON tree. The object itself
/// counts toward the same 512-container limit as an object in json_to_tag.
pub fn json_to_compound(values: &Map<String, Value>) -> Result<Compound, JsonNbtError> {
    let Tag::Compound(values) = build_tag(JsonInput::Object(values), 0)? else {
        unreachable!("an object builds a compound")
    };
    Ok(values)
}

/// Convert a projection of borrowed object fields without cloning JSON payloads.
/// `parent_depth` counts surrounding NBT containers in the caller's output
/// schema. It includes synthetic metadata wrappers not present in the input.
/// The depth limit is checked before the projection iterator is consumed,
/// and each field is validated as it is collected, so a refused projection
/// is never fully materialized (let alone cloned) first; the first defect
/// in field order wins, exactly as in whole-tree validation.
pub fn json_fields_to_compound<'a>(
    fields: impl IntoIterator<Item = (&'a str, &'a Value)>,
    parent_depth: usize,
) -> Result<Compound, JsonNbtError> {
    if parent_depth >= MAX_DEPTH {
        return Err(JsonNbtError::TooDeep);
    }
    let mut collected = Vec::new();
    for (key, value) in fields {
        // A field value is nested inside the compound being built, so a
        // null here is the nested null JsonOps refuses, not the top-level
        // null that becomes End; validate_json alone would pass it as a
        // scalar root. The value sits one container below the compound.
        if matches!(value, Value::Null) {
            return Err(JsonNbtError::NestedNull);
        }
        validate_json(JsonInput::Value(value), parent_depth + 1)?;
        collected.push((key, value));
    }
    let fields = collected;
    // Every field was just validated above at exactly the depth it will
    // occupy (parent_depth + 1, nulls included) and parent_depth itself
    // was checked against the limit, so build_tag's whole-tree
    // validate_json pass would only re-walk the same nodes and reach
    // the same verdict; build directly from the validated projection.
    let Tag::Compound(compound) = build_tag_validated(JsonInput::Fields(&fields)) else {
        unreachable!("fields build a compound")
    };
    Ok(compound)
}

#[derive(Clone, Copy)]
enum JsonInput<'a> {
    Value(&'a Value),
    Object(&'a Map<String, Value>),
    Fields(&'a [(&'a str, &'a Value)]),
}
fn validate_json(root: JsonInput<'_>, parent_depth: usize) -> Result<(), JsonNbtError> {
    // Iterator frames keep validation memory O(depth), not O(breadth):
    // a flat array/object with millions of scalar children must not queue
    // one pending entry per child before conversion even starts. Children
    // are still visited in iteration order (arrays in document order,
    // objects in the serde_json `Map`'s sorted-key order, which is not
    // the source document's order), so which error wins when a subtree
    // contains both a nested null and an over-deep container is the
    // first defect in that iteration order. Each frame drains its
    // scalar run in an inner loop and stops only at the first null or
    // container child, which is then judged before the run resumes:
    // routing every scalar through the outer loop paid a fresh
    // `frames.last_mut()`, a frame-kind match, and a copied depth for
    // each of the millions of scalars a flat container is mostly made
    // of, in a pass whose whole job is to be cheaper than the build.
    // Depth needs no per-frame storage either: the top frame sits at
    // `parent_depth + frames.len() - 1`, so a container child of it
    // crosses the limit exactly when `parent_depth + frames.len()`
    // reaches it.
    enum Frame<'a> {
        Array(std::slice::Iter<'a, Value>),
        Object(serde_json::map::Values<'a>),
        Fields(std::slice::Iter<'a, (&'a str, &'a Value)>),
    }
    if parent_depth >= MAX_DEPTH {
        // Only containers are depth-limited; a scalar root (including the
        // top-level null that becomes End) crosses at any parent depth.
        match root {
            JsonInput::Value(Value::Array(_) | Value::Object(_))
            | JsonInput::Object(_)
            | JsonInput::Fields(_) => return Err(JsonNbtError::TooDeep),
            JsonInput::Value(_) => return Ok(()),
        }
    }
    let mut frames: Vec<Frame<'_>> = Vec::new();
    match root {
        JsonInput::Value(Value::Array(values)) => {
            frames.push(Frame::Array(values.iter()));
        }
        JsonInput::Value(Value::Object(values)) | JsonInput::Object(values) => {
            frames.push(Frame::Object(values.values()));
        }
        JsonInput::Fields(fields) => {
            frames.push(Frame::Fields(fields.iter()));
        }
        JsonInput::Value(_) => return Ok(()),
    }
    loop {
        let mut stop = None;
        let mut exhausted = false;
        match frames.last_mut() {
            None => break,
            Some(Frame::Array(values)) => loop {
                match values.next() {
                    Some(child @ (Value::Null | Value::Array(_) | Value::Object(_))) => {
                        stop = Some(child);
                        break;
                    }
                    Some(_) => {}
                    None => {
                        exhausted = true;
                        break;
                    }
                }
            },
            Some(Frame::Object(values)) => loop {
                match values.next() {
                    Some(child @ (Value::Null | Value::Array(_) | Value::Object(_))) => {
                        stop = Some(child);
                        break;
                    }
                    Some(_) => {}
                    None => {
                        exhausted = true;
                        break;
                    }
                }
            },
            Some(Frame::Fields(fields)) => loop {
                match fields.next() {
                    Some((_, child @ (Value::Null | Value::Array(_) | Value::Object(_)))) => {
                        stop = Some(child);
                        break;
                    }
                    Some(_) => {}
                    None => {
                        exhausted = true;
                        break;
                    }
                }
            },
        }
        if exhausted {
            frames.pop();
            continue;
        }
        match stop.expect("drain stops at a null or container child") {
            Value::Null => return Err(JsonNbtError::NestedNull),
            Value::Array(values) => {
                if parent_depth + frames.len() >= MAX_DEPTH {
                    return Err(JsonNbtError::TooDeep);
                }
                frames.push(Frame::Array(values.iter()));
            }
            Value::Object(values) => {
                if parent_depth + frames.len() >= MAX_DEPTH {
                    return Err(JsonNbtError::TooDeep);
                }
                frames.push(Frame::Object(values.values()));
            }
            _ => unreachable!("drain stops only at nulls and containers"),
        }
    }
    Ok(())
}
fn build_tag(root: JsonInput<'_>, parent_depth: usize) -> Result<Tag, JsonNbtError> {
    validate_json(root, parent_depth)?;
    Ok(build_tag_validated(root))
}

/// Build a tree `validate_json` has already accepted at its final depth
/// (whole-tree in `build_tag`, per-field in `json_fields_to_compound`).
/// Callers must not skip that preflight: it is what keeps an over-deep
/// or nested-null input from being cloned into a partial output first.
fn build_tag_validated(root: JsonInput<'_>) -> Tag {
    // Iterator frames, as in validate_json: a flat container with millions
    // of scalar children queues no per-child work entry, and a compound
    // frame inserts each finished child directly into the output map
    // under the key `next_child` stashed for it. No intermediate
    // `Vec<Tag>` of a wide compound's values sits beside that map (the
    // old finish-time zip/collect held both), so traversal memory stays
    // O(depth) beyond the output being built. A scalar child is also
    // converted and pushed in the iteration that yields it: routing it
    // through `pending` first cost a second loop iteration, an
    // `Option<JsonInput>` write/read, and a fresh `frames.last_mut()`
    // lookup for every scalar in a wide flat list or compound, which is
    // most children in practice. Only container children take the
    // pending round-trip, to open their frame on the next iteration;
    // child order and the stashed key are unchanged either way. The
    // top frame additionally drains its scalar run in an inner loop,
    // as the validators do, so a wide flat container does not pay the
    // outer loop's `pending` check and `frames.last_mut()` lookup per
    // scalar either; it stops only at the first container child (its
    // key already stashed by `next_child`) or at exhaustion.
    enum Frame<'a> {
        List(std::slice::Iter<'a, Value>, Vec<Tag>),
        Object(serde_json::map::Iter<'a>, Option<JavaString>, Compound),
        Fields(
            std::slice::Iter<'a, (&'a str, &'a Value)>,
            Option<JavaString>,
            Compound,
        ),
    }
    impl<'a> Frame<'a> {
        fn next_child(&mut self) -> Option<&'a Value> {
            match self {
                Self::List(values, _) => values.next(),
                Self::Object(entries, key, _) => entries.next().map(|(k, value)| {
                    *key = Some(JavaString::from(k.as_str()));
                    value
                }),
                Self::Fields(fields, key, _) => fields.next().map(|(k, value)| {
                    *key = Some(JavaString::from(*k));
                    *value
                }),
            }
        }
        fn push(&mut self, tag: Tag) {
            match self {
                Self::List(_, out) => out.push(tag),
                Self::Object(_, key, out) | Self::Fields(_, key, out) => {
                    // A repeated projected field overwrites, as
                    // CompoundTag.put does; object keys are unique.
                    // The replaced tag can itself be 511 containers
                    // deep, so release it iteratively: dropping the
                    // insert result here would recurse through every
                    // level, defeating this builder's small-stack
                    // iterative traversal.
                    if let Some(replaced) =
                        out.insert(key.take().expect("child key stashed by next_child"), tag)
                    {
                        crate::nbt::discard_tag(replaced);
                    }
                }
            }
        }
        fn finish(self) -> Tag {
            match self {
                Self::List(_, values) => Tag::List(values),
                Self::Object(_, _, compound) | Self::Fields(_, _, compound) => {
                    Tag::Compound(compound)
                }
            }
        }
    }
    fn scalar_tag(value: &Value) -> Option<Tag> {
        match value {
            Value::Null => Some(Tag::End),
            Value::Bool(v) => Some(Tag::Byte(i8::from(*v))),
            Value::String(v) => Some(Tag::String(v.as_str().into())),
            Value::Number(v) => Some(number(v)),
            Value::Array(_) | Value::Object(_) => None,
        }
    }
    let mut frames: Vec<Frame<'_>> = Vec::new();
    let mut pending = Some(root);
    let mut result = None;
    while pending.is_some() || !frames.is_empty() {
        if let Some(input) = pending.take() {
            let scalar = match input {
                JsonInput::Value(value) => match scalar_tag(value) {
                    Some(tag) => Some(tag),
                    None => {
                        match value {
                            Value::Array(values) => frames.push(Frame::List(
                                values.iter(),
                                Vec::with_capacity(values.len()),
                            )),
                            Value::Object(values) => {
                                frames.push(Frame::Object(values.iter(), None, Compound::new()))
                            }
                            _ => unreachable!("scalar_tag refused only containers"),
                        }
                        None
                    }
                },
                JsonInput::Object(values) => {
                    frames.push(Frame::Object(values.iter(), None, Compound::new()));
                    None
                }
                JsonInput::Fields(fields) => {
                    frames.push(Frame::Fields(fields.iter(), None, Compound::new()));
                    None
                }
            };
            if let Some(tag) = scalar {
                match frames.last_mut() {
                    Some(frame) => frame.push(tag),
                    None => result = Some(tag),
                }
            }
            continue;
        }
        let mut stop = None;
        let mut exhausted = false;
        match frames.last_mut() {
            None => break,
            Some(frame) => loop {
                match frame.next_child() {
                    Some(child) => match scalar_tag(child) {
                        Some(tag) => frame.push(tag),
                        None => {
                            stop = Some(child);
                            break;
                        }
                    },
                    None => {
                        exhausted = true;
                        break;
                    }
                }
            },
        }
        if exhausted {
            let tag = frames.pop().expect("loop condition holds a frame").finish();
            match frames.last_mut() {
                Some(frame) => frame.push(tag),
                None => result = Some(tag),
            }
            continue;
        }
        pending = Some(JsonInput::Value(
            stop.expect("drain stops at a container child"),
        ));
    }
    result.expect("one root was built")
}

fn validate_tag(root: &Tag) -> Result<(), JsonNbtError> {
    let valid_string = |s: &JavaString| {
        // Decode only from the first surrogate unit: the prefix before
        // it is surrogate-free BMP, so decoding the whole string again
        // (the old second full scan) only re-proved what the search
        // just proved, doubling validation cost for a long string or
        // key that merely contains one supplementary character near
        // its end. A pair cannot straddle that first unit: if it is a
        // low surrogate its predecessor is not a high surrogate, so it
        // is unpaired exactly as a whole-string decode would report.
        let Some(first) = s.0.iter().position(|&u| (0xd800..=0xdfff).contains(&u)) else {
            return Ok(());
        };
        if char::decode_utf16(s.0[first..].iter().copied()).any(|c| c.is_err()) {
            Err(JsonNbtError::InvalidString)
        } else {
            Ok(())
        }
    };
    // Iterator frames, as in validate_json: O(depth) memory regardless of
    // breadth, children visited in order, each frame draining its scalar
    // run in an inner loop and stopping only at the first container
    // child. A compound entry's key is checked when that entry is
    // reached — before its own value, but after every earlier entry's
    // subtree — so the first defect in compound iteration order wins, as
    // in the JSON direction; the drain keeps that order entry by entry,
    // key then scalar check, and a container entry's key is still judged
    // before the container's depth. Pre-scanning all of a compound's
    // keys before any value let a late unpaired-surrogate key mask an
    // earlier entry's non-finite number. Depth is `frames.len()` as in
    // validate_json: a container child of the top frame is the
    // `frames.len() + 1`-th container, crossing the limit exactly when
    // `frames.len()` reaches it.
    enum Frame<'a> {
        List(std::slice::Iter<'a, Tag>),
        Compound(std::collections::btree_map::Iter<'a, JavaString, Tag>),
    }
    fn check_scalar(
        tag: &Tag,
        valid_string: &impl Fn(&JavaString) -> Result<(), JsonNbtError>,
    ) -> Result<(), JsonNbtError> {
        match tag {
            Tag::Float(bits) if !f32::from_bits(*bits).is_finite() => {
                Err(JsonNbtError::NonFinite)
            }
            Tag::Double(bits) if !f64::from_bits(*bits).is_finite() => {
                Err(JsonNbtError::NonFinite)
            }
            Tag::String(s) => valid_string(s),
            _ => Ok(()),
        }
    }
    check_scalar(root, &valid_string)?;
    let mut frames: Vec<Frame<'_>> = Vec::new();
    match root {
        Tag::List(values) => frames.push(Frame::List(values.iter())),
        Tag::Compound(values) => frames.push(Frame::Compound(values.iter())),
        _ => return Ok(()),
    }
    loop {
        let mut stop = None;
        let mut exhausted = false;
        match frames.last_mut() {
            None => break,
            Some(Frame::List(values)) => loop {
                match values.next() {
                    Some(child @ (Tag::List(_) | Tag::Compound(_))) => {
                        stop = Some(child);
                        break;
                    }
                    Some(child) => check_scalar(child, &valid_string)?,
                    None => {
                        exhausted = true;
                        break;
                    }
                }
            },
            Some(Frame::Compound(entries)) => loop {
                match entries.next() {
                    Some((key, value)) => {
                        valid_string(key)?;
                        match value {
                            Tag::List(_) | Tag::Compound(_) => {
                                stop = Some(value);
                                break;
                            }
                            _ => check_scalar(value, &valid_string)?,
                        }
                    }
                    None => {
                        exhausted = true;
                        break;
                    }
                }
            },
        }
        if exhausted {
            frames.pop();
            continue;
        }
        match stop.expect("drain stops at a container child") {
            Tag::List(values) => {
                if frames.len() >= MAX_DEPTH {
                    return Err(JsonNbtError::TooDeep);
                }
                frames.push(Frame::List(values.iter()));
            }
            Tag::Compound(values) => {
                if frames.len() >= MAX_DEPTH {
                    return Err(JsonNbtError::TooDeep);
                }
                frames.push(Frame::Compound(values.iter()));
            }
            _ => unreachable!("drain stops only at containers"),
        }
    }
    Ok(())
}

/// Convert using NbtOps→JsonOps, preserving its intended loss of numeric widths,
/// boolean identity and typed-array identity. Float numbers use Java's decimal
/// spelling, not the expanded f64 value of a promoted f32.
///
/// NonFinite and InvalidString are explicit representation refusals: serde_json
/// cannot hold those numbers or UTF-16 strings, and Gson's strict writer also
/// refuses non-finite numbers. No replacement with null, strings or U+FFFD.
pub fn tag_to_json(root: &Tag) -> Result<Value, JsonNbtError> {
    JsonTag::new(root).map(JsonTag::to_json)
}

/// Borrowed proof that a tag fits the JSON representation and nesting bound.
/// Construct all proofs before building a larger output to avoid partial JSON
/// temporaries when a later payload is refused.
#[derive(Clone, Copy)]
pub struct JsonTag<'a> {
    root: &'a Tag,
}
#[cfg(test)]
impl std::fmt::Debug for JsonTag<'_> {
    // Never derive this: Tag's Debug recurses, so formatting a proof of a
    // 512-container tag could overflow the small stacks this module's
    // iterative conversion is built to survive, and would dump the whole
    // payload into a log line. The proof is opaque; convert to inspect.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("JsonTag(..)")
    }
}
impl<'a> JsonTag<'a> {
    /// Check without cloning payloads or constructing JSON.
    pub fn new(root: &'a Tag) -> Result<Self, JsonNbtError> {
        validate_tag(root)?;
        Ok(Self { root })
    }
    /// Construct JSON from the validated, immutably borrowed tag.
    /// Production keeps the proof keyed by tag identity beside the
    /// payload, so no accessor back to the root is exposed.
    pub fn to_json(self) -> Value {
        // Iterator frames, as in build_tag: O(depth) traversal memory beyond
        // the output, however wide a flat list/compound is. A compound
        // frame inserts each finished child directly into the output
        // object under the key `next_child` stashed for it, instead of
        // holding an intermediate `Vec<Value>` beside that object. As
        // there, a scalar child (typed arrays included: they have no
        // frame of their own) is converted and pushed in the iteration
        // that yields it, not routed through `pending` for a second
        // iteration and a fresh `frames.last_mut()` lookup; only list
        // and compound children take that round-trip to open a frame.
        // The top frame likewise drains its scalar run in an inner
        // loop, stopping only at the first list/compound child (its
        // key already stashed) or at exhaustion, so a wide flat
        // container pays no outer-loop iteration per scalar.
        enum Frame<'a> {
            List(std::slice::Iter<'a, Tag>, Vec<Value>),
            Object(
                std::collections::btree_map::Iter<'a, JavaString, Tag>,
                Option<String>,
                Map<String, Value>,
            ),
        }
        impl<'a> Frame<'a> {
            fn next_child(&mut self) -> Option<&'a Tag> {
                match self {
                    Self::List(values, _) => values.next(),
                    Self::Object(entries, key, _) => entries.next().map(|(k, value)| {
                        *key = Some(validated_java_string(k));
                        value
                    }),
                }
            }
            fn push(&mut self, value: Value) {
                match self {
                    Self::List(_, out) => out.push(value),
                    Self::Object(_, key, out) => {
                        out.insert(key.take().expect("child key stashed by next_child"), value);
                    }
                }
            }
            fn finish(self) -> Value {
                match self {
                    Self::List(_, values) => Value::Array(values),
                    Self::Object(_, _, object) => Value::Object(object),
                }
            }
        }
        fn scalar_value(tag: &Tag) -> Option<Value> {
            match tag {
                Tag::End => Some(Value::Null),
                Tag::Byte(v) => Some(Value::from(*v)),
                Tag::Short(v) => Some(Value::from(*v)),
                Tag::Int(v) => Some(Value::from(*v)),
                Tag::Long(v) => Some(Value::from(*v)),
                Tag::Float(bits) => {
                    let value = f32::from_bits(*bits);
                    // An integral float within 2^24 needs no Java
                    // spelling: every such integer is a distinct
                    // float (spacing at most 1 up to the bound), so
                    // Float.toString's shortest round-trip decimal
                    // denotes that exact integer, and parsing it as
                    // f64 yields exactly f64::from(value) — sign of
                    // zero included. Taking it directly skips the
                    // heap String and reparse every integral float
                    // (0.0/1.0 scales and the like) used to pay.
                    // Above the bound the shortest spelling can
                    // denote a neighbouring integer (123456792.0f
                    // spells 1.2345679E8), so those and all
                    // non-integral floats keep the spelling path.
                    let number = if value.fract() == 0.0 && value.abs() <= 16_777_216.0 {
                        Number::from_f64(f64::from(value))
                    } else {
                        Number::from_f64(
                            crate::java_number::float_to_string(value)
                                .parse::<f64>()
                                .expect("validated finite float"),
                        )
                    };
                    Some(Value::Number(number.expect("validated finite float")))
                }
                // Do not reparse through serde_json: its optional parser
                // features must not affect an already typed double's bits.
                Tag::Double(bits) => Some(Value::Number(
                    Number::from_f64(f64::from_bits(*bits)).expect("validated finite double"),
                )),
                Tag::String(s) => Some(Value::String(validated_java_string(s))),
                Tag::ByteArray(values) => Some(Value::Array(
                    values.iter().map(|v| Value::from(*v as i8)).collect(),
                )),
                Tag::IntArray(values) => Some(Value::Array(
                    values.iter().copied().map(Value::from).collect(),
                )),
                Tag::LongArray(values) => Some(Value::Array(
                    values.iter().copied().map(Value::from).collect(),
                )),
                Tag::List(_) | Tag::Compound(_) => None,
            }
        }
        let mut frames: Vec<Frame<'_>> = Vec::new();
        let mut pending = Some(self.root);
        let mut result = None;
        while pending.is_some() || !frames.is_empty() {
            if let Some(tag) = pending.take() {
                let scalar = match scalar_value(tag) {
                    Some(value) => Some(value),
                    None => {
                        match tag {
                            Tag::List(values) => frames.push(Frame::List(
                                values.iter(),
                                Vec::with_capacity(values.len()),
                            )),
                            Tag::Compound(values) => {
                                frames.push(Frame::Object(values.iter(), None, Map::new()))
                            }
                            _ => unreachable!("scalar_value refused only containers"),
                        }
                        None
                    }
                };
                if let Some(value) = scalar {
                    match frames.last_mut() {
                        Some(frame) => frame.push(value),
                        None => result = Some(value),
                    }
                }
                continue;
            }
            let mut stop = None;
            let mut exhausted = false;
            match frames.last_mut() {
                None => break,
                Some(frame) => loop {
                    match frame.next_child() {
                        Some(child) => match scalar_value(child) {
                            Some(value) => frame.push(value),
                            None => {
                                stop = Some(child);
                                break;
                            }
                        },
                        None => {
                            exhausted = true;
                            break;
                        }
                    }
                },
            }
            if exhausted {
                let value = frames.pop().expect("loop condition holds a frame").finish();
                match frames.last_mut() {
                    Some(frame) => frame.push(value),
                    None => result = Some(value),
                }
                continue;
            }
            pending = Some(stop.expect("drain stops at a container child"));
        }
        result.expect("one root was built")
    }
}

/// Decode a string `validate_tag` has already accepted. The JSON→NBT
/// direction encodes ASCII through a byte fast path (`JavaString`'s
/// `push_units`), but this direction used `String::from_utf16` for
/// every key and string value: a per-unit surrogate-branching decode
/// with a capacity-checked `push` per character, even for the long
/// pure-ASCII strings (ids, lore, stored text JSON) where each unit
/// is its own byte. Convert an ASCII prefix by narrowing units
/// to bytes instead — the `position` scan stops at the first
/// non-ASCII unit, so a string that starts non-ASCII pays one
/// comparison before the old decode, and a long ASCII prefix before
/// a supplementary character is narrowed rather than decoded unit
/// by unit (an all-ASCII check would scan that prefix, fail, and
/// then decode it the slow way anyway). The suffix starts at that
/// first non-ASCII unit, so a surrogate pair is never split: its
/// high surrogate is itself non-ASCII. An all-ASCII string narrows
/// at any length: ordinary short keys are ASCII ids, and for them
/// the scan plus narrowing plus UTF-8 validation still beats the
/// per-unit decode the old length threshold sent every short string
/// through, scan or no scan. Only a mixed string whose ASCII prefix
/// falls short of the threshold keeps the single-allocation decode
/// (below it the prefix path's extra allocation for the suffix
/// costs more than the decode it saves), and its wasted scan is
/// bounded by the threshold: the scan stops at the first non-ASCII
/// unit, at most 32 units in. A mixed string decodes its suffix
/// first so the output buffer is allocated once
/// at its exact final size: building the prefix `String` first and
/// `push_str`-ing the suffix onto it reallocated and recopied the
/// whole long prefix a second time.
fn validated_java_string(value: &JavaString) -> String {
    let units = &value.0;
    let ascii_len = units
        .iter()
        .position(|&unit| unit >= 0x80)
        .unwrap_or(units.len());
    if ascii_len == units.len() {
        return String::from_utf8(units.iter().map(|&unit| unit as u8).collect())
            .expect("ASCII string is valid UTF-8");
    }
    if ascii_len < 32 {
        return value.to_string().expect("validated UTF-16");
    }
    let suffix = String::from_utf16(&units[ascii_len..]).expect("validated UTF-16");
    let mut bytes = Vec::with_capacity(ascii_len + suffix.len());
    bytes.extend(units[..ascii_len].iter().map(|&unit| unit as u8));
    bytes.extend_from_slice(suffix.as_bytes());
    String::from_utf8(bytes).expect("ASCII prefix and decoded suffix are valid UTF-8")
}

fn integer_tag(value: i64) -> Tag {
    if let Ok(value) = i8::try_from(value) {
        return Tag::Byte(value);
    }
    if let Ok(value) = i16::try_from(value) {
        return Tag::Short(value);
    }
    if let Ok(value) = i32::try_from(value) {
        return Tag::Int(value);
    }
    Tag::Long(value)
}

fn number(number: &Number) -> Tag {
    // Fast path for exact signed integers already stored by serde_json::Number
    // without allocating a decimal string.
    if let Some(value) = number.as_i64() {
        return integer_tag(value);
    }
    // Cache the f64 view once: under arbitrary_precision, as_f64()
    // re-parses the number's spelling on every call, and the narrowing
    // below consulted it up to three times (integral shortcut,
    // exact_long gate, final Float/Double), tripling parse cost for
    // every decimal reaching here. Without that feature it is a field
    // read either way, so the cached value is identical in both.
    let as_f64 = number.as_f64();
    // Gate the exact-integer block on the cached f64 view before probing
    // is_u64. Under arbitrary_precision that probe re-parses the spelling
    // as u64, and a non-integral decimal (1.5, 0.1) can neither take the
    // integral shortcut nor be an exact long, so probing it was a third
    // parse (after as_i64 and as_f64) for a verdict already known. An
    // integral value inside i64 range likewise needs no probe: a u64
    // above i64::MAX rounds to at least 2^63, outside that range, and a
    // u64 inside it already returned through as_i64 above. Only
    // integral-out-of-range, non-finite, or unrepresentable values still
    // probe, keeping u64 spellings above i64::MAX out of exact_long.
    // Without arbitrary_precision every probe is an enum match, so this
    // only reorders cheap checks there and changes no verdict anywhere:
    // both returns in the block already required maybe_integral.
    let maybe_integral = as_f64.is_none_or(|f| !f.is_finite() || f.fract() == 0.0);
    let in_i64_range =
        as_f64.is_some_and(|f| f >= i64::MIN as f64 && f < 9_223_372_036_854_775_808.0);
    // Past 2^63 in either direction exact_long cannot succeed either:
    // a literal at most i64::MAX rounds to at most 2^63 (the next f64
    // up is 2^63 + 1024), and a literal at least i64::MIN rounds to at
    // least -2^63, so a held f64 beyond those bounds (1e39, -1e39,
    // u64::MAX) proves the literal is out of i64 range before the
    // is_u64 probe, the spelling format, and the exact_long scan all
    // run just to refuse it. The bounds themselves stay in: 2^63 is
    // where an i64::MAX literal under arbitrary_precision lands, and
    // non-finite or unrepresentable views keep the zero-mantissa path.
    let exact_long_possible = as_f64.is_none_or(|f| {
        !f.is_finite() || (i64::MIN as f64..=9_223_372_036_854_775_808.0).contains(&f)
    });
    if maybe_integral && exact_long_possible && (in_i64_range || !number.is_u64()) {
        // An integral f64 inside i64 range is its own exact long: cast
        // the value, do not exact_long its shortest-roundtrip spelling.
        // That spelling is only guaranteed to round-trip through f64, so
        // reading it literally invents a neighbouring long
        // (1.2345678901234568e18 -> ...56800 for the held ...56768), and
        // for -2^63 the literal spelling overflows exact_long entirely,
        // demoting a Long to a Float. The upper bound is exclusive:
        // i64::MAX as f64 is already 2^63, which no i64 holds.
        if let Some(value) = as_f64
            && value.is_finite()
            && value.fract() == 0.0
            && value >= i64::MIN as f64
            && value < 9_223_372_036_854_775_808.0
            // A nonzero spelling that underflowed f64 to zero (kept
            // verbatim under arbitrary_precision, e.g. -1e-330) is not
            // the exact zero this shortcut may collapse to Byte(0):
            // exact_long refuses it below and it stays a signed-zero
            // Float, as the narrowing comment at the end of this
            // function promises. Only the zero case pays for the
            // spelling; exact-zero spellings (-0.0, 0e999) still take
            // the shortcut. Without arbitrary_precision serde_json has
            // already rounded -1e-330 to -0.0, so nothing here can
            // tell it apart from an exact zero.
            && !(value == 0.0 && with_number_spelling(number, mantissa_has_nonzero_digit))
        {
            return integer_tag(value as i64);
        }
        // Non-finite f64 must also reach exact_long: a zero mantissa with an
        // extreme exponent (0e999...) may surface as NaN/infinity through
        // f64, yet is exactly zero. Nonzero non-finite spellings return
        // None there and stay Double below. An integral spelling whose
        // f64 rounded out of i64 range (9223372036854775807.0 under
        // arbitrary_precision) likewise still resolves through its
        // literal text here. The block gate above already established
        // maybe_integral, so exact_long needs no second fract check.
        if let Some(value) = with_number_spelling(number, exact_long) {
            return integer_tag(value);
        }
    }
    // A valid JSON number always parses as f64 (overflow to infinity,
    // underflow to zero); the fallback only keeps a future serde_json
    // Number representation from panicking at the plugin boundary.
    // It lands in Double below and tag_to_json refuses it as
    // NonFinite rather than inventing a finite value.
    let value = as_f64.unwrap_or_else(|| {
        // `Number`'s spelling is the only sign source left here; a
        // leading '-' is exactly the negative-infinity case.
        if with_number_spelling(number, |spelling| spelling.starts_with('-')) {
            f64::NEG_INFINITY
        } else {
            f64::INFINITY
        }
    });
    let float = value as f32;
    // Narrow only finite values: a non-finite double (reachable only if a
    // Number spelling such as 1e999 survives parsing, e.g. under serde_json's
    // arbitrary_precision feature unified in by another crate) is a Java
    // Double, so NbtOps keeps it a DoubleTag — never a FloatTag, even though
    // f64::from(f32::INFINITY) == f64::INFINITY.
    // Never normalize a zero's sign here: an exactly-zero spelling already
    // became Byte(0) via the fast path or exact_long, so a zero reaching
    // this point is a nonzero number that underflowed f64 (its spelling
    // survives under arbitrary_precision, e.g. -1e-330). Java's
    // doubleValue keeps that sign as -0.0, and tag_to_json preserves
    // Float(-0.0) as "-0.0"; zeroing the bits would flip it to "+0.0".
    if value.is_finite() && f64::from(float) == value {
        Tag::Float(float.to_bits())
    } else {
        Tag::Double(value.to_bits())
    }
}

/// Run `f` over a Number's spelling without allocating for it. The three
/// spelling readers in `number` (the zero-mantissa guard, `exact_long`,
/// and the sign fallback) each used to pay a heap `to_string()` — the
/// guard on every decimal zero such as 0.0, `exact_long` on every
/// integral value outside i64 range such as 1e39. A Number held as
/// i64/u64/f64 spells in at most ~24 bytes, so it fits the stack buffer;
/// under arbitrary_precision the preserved source text can be longer
/// (0e999... with a huge exponent), and only then does this fall back
/// to the owned spelling, byte-for-byte the text `f` saw before.
fn with_number_spelling<R>(number: &Number, f: impl FnOnce(&str) -> R) -> R {
    struct StackSpelling {
        bytes: [u8; 64],
        len: usize,
        overflow: bool,
    }
    impl std::fmt::Write for StackSpelling {
        fn write_str(&mut self, text: &str) -> std::fmt::Result {
            match self.bytes.get_mut(self.len..self.len + text.len()) {
                Some(slot) if !self.overflow => {
                    slot.copy_from_slice(text.as_bytes());
                    self.len += text.len();
                }
                _ => self.overflow = true,
            }
            Ok(())
        }
    }
    use std::fmt::Write as _;
    let mut spelling = StackSpelling {
        bytes: [0; 64],
        len: 0,
        overflow: false,
    };
    let _ = write!(spelling, "{number}");
    if spelling.overflow {
        f(&number.to_string())
    } else {
        f(std::str::from_utf8(&spelling.bytes[..spelling.len])
            .expect("Number spelling is ASCII"))
    }
}

/// Whether a Number spelling's mantissa contains a nonzero digit, i.e.
/// the spelled value is not exactly zero however extreme its exponent.
/// Exponent digits do not count: 0e999 is zero, 1e-330 is not.
fn mantissa_has_nonzero_digit(decimal: &str) -> bool {
    let mantissa = decimal.split(['e', 'E']).next().unwrap_or(decimal);
    mantissa.bytes().any(|b| (b'1'..=b'9').contains(&b))
}

/// Decimal integer extraction without rounding. The input is Number's valid
/// decimal spelling; this is not a second JSON parser.
fn exact_long(decimal: &str) -> Option<i64> {
    // No panics on any spelling: under arbitrary_precision (which
    // feature unification could enable workspace-wide) the original text
    // survives, so the exponent may not fit i32. For a nonzero mantissa an
    // unrepresentable exponent is not an exact long; caller falls back to f64.
    // A mantissa that is not digits with at most one dot is rejected here
    // rather than underflowing `digit - b'0'` below (panic in debug,
    // garbage value in release) if a future caller feeds non-Number text.
    let (mantissa, exponent_text) = match decimal.split_once(['e', 'E']) {
        Some((m, e)) => (m, Some(e)),
        None => (decimal, None),
    };
    let unsigned_mantissa = mantissa.strip_prefix('-').unwrap_or(mantissa);
    // One pass over the mantissa collects every fact the checks below
    // need — digit/dot validity, all-zero, the dot's byte position,
    // fraction length, and the first/last nonzero digit-sequence
    // indices. This used to be a scan per fact (any-digit, dot count,
    // all-valid, any-zero, all-zero, split_once, first/last-nonzero),
    // so a long arbitrary_precision spelling (10,000 leading zeros
    // compensated by the exponent) was walked about seven times
    // before the scale arithmetic even started. Verdicts are
    // unchanged: a mantissa that is not digits with at most one dot
    // is rejected here rather than underflowing `digit - b'0'` below
    // (panic in debug, garbage value in release) if a future caller
    // feeds non-Number text, and an invalid byte is `None` whatever
    // else the spelling contains, so it can return on sight.
    let mut has_digit = false;
    let mut all_zero = true;
    let mut dot_pos = None;
    let mut fraction_len = 0usize;
    let mut digit_index = 0usize;
    let mut first_nonzero = None;
    let mut last_nonzero = 0usize;
    for (pos, byte) in unsigned_mantissa.bytes().enumerate() {
        match byte {
            b'.' => {
                if dot_pos.replace(pos).is_some() {
                    return None;
                }
            }
            b'0'..=b'9' => {
                has_digit = true;
                if dot_pos.is_some() {
                    fraction_len += 1;
                }
                if byte != b'0' {
                    all_zero = false;
                    first_nonzero.get_or_insert(digit_index);
                    last_nonzero = digit_index;
                }
                digit_index += 1;
            }
            _ => return None,
        }
    }
    if !has_digit {
        return None;
    }
    // A zero mantissa is exactly zero at any exponent, however extreme:
    // decide it before parsing the exponent into i32 or computing the
    // scale, both of which overflow for spellings like 0e99999999999999
    // or 0.0e-2147483648. The exponent's spelling is still validated
    // (optional sign, then digits) so malformed text stays rejected.
    if all_zero {
        if let Some(exponent) = exponent_text {
            let exponent = exponent.strip_prefix(['-', '+']).unwrap_or(exponent);
            if exponent.is_empty() || !exponent.bytes().all(|b| b.is_ascii_digit()) {
                return None;
            }
        }
        return Some(0);
    }
    let exponent = match exponent_text {
        Some(e) => e.parse::<i32>().ok()?,
        None => 0,
    };
    let negative = mantissa.starts_with('-');
    // The digit sequence is integer part ++ fraction part, scanned in
    // place above instead of collected into a heap Vec with leading
    // zeros drained out of it. Leading zeros carry no magnitude: a
    // fractional spelling such as 0.0009223372036854775807e22 (exact
    // i64::MAX, preserved verbatim under arbitrary_precision) must not
    // overflow the accumulator below purely on digit count and demote
    // to Float/Double, so accumulation starts at the first nonzero
    // digit. The dot position from the same pass slices the two parts
    // without a second search for it.
    let (integer, fraction) = match dot_pos {
        Some(pos) => (&unsigned_mantissa[..pos], &unsigned_mantissa[pos + 1..]),
        None => (unsigned_mantissa, ""),
    };
    let total_digits = digit_index;
    debug_assert_eq!(total_digits, integer.len() + fraction.len());
    debug_assert_eq!(fraction_len, fraction.len());
    // A zero mantissa already returned above; this only keeps the
    // function total if that early return ever changes.
    let first_nonzero = first_nonzero?;
    let mut scale = i64::from(exponent) - fraction.len() as i64;
    let mut effective_end = total_digits;
    if scale < 0 {
        // A negative scale is exact only if trailing zeros absorb it:
        // 1200e-2 is 12, but 101e-1 and 100e-3 are not integers.
        // Extra trailing zeros beyond the scale stay as digits
        // (1000e-2 accumulates "10", not "1").
        let trailing_zeros = total_digits - 1 - last_nonzero;
        if (trailing_zeros as i64) < -scale {
            return None;
        }
        effective_end -= (-scale) as usize;
        scale = 0;
    }
    if scale > 18 {
        return None;
    }
    let scale = scale as usize;
    let significant = effective_end - first_nonzero;
    // More than 19 significant digits (counting the scale's zeros)
    // is at least 10^19, beyond both i64 bounds; reject without
    // walking a long digit string into the accumulator.
    if significant + scale > 19 {
        return None;
    }
    // Accumulate negative so i64::MIN is representable as well. Slice
    // the significant digit range (at most 19 digits, bounded above)
    // directly out of the two parts instead of `skip(first_nonzero)`
    // walking every leading zero a second time: the range starts in
    // the integer part, in the fraction part, or spans the dot.
    let significant_end = first_nonzero + significant;
    let (head, tail) = if first_nonzero < integer.len() {
        (
            &integer[first_nonzero..significant_end.min(integer.len())],
            if significant_end > integer.len() {
                &fraction[..significant_end - integer.len()]
            } else {
                ""
            },
        )
    } else {
        (
            &fraction[first_nonzero - integer.len()..significant_end - integer.len()],
            "",
        )
    };
    let mut value = 0i64;
    for digit in head.bytes().chain(tail.bytes()) {
        value = value
            .checked_mul(10)?
            .checked_sub(i64::from(digit - b'0'))?;
    }
    for _ in 0..scale {
        value = value.checked_mul(10)?;
    }
    if negative {
        Some(value)
    } else {
        value.checked_neg()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::nbt::discard_tag;
    use serde_json::json;
    fn tag(value: &Value) -> Tag {
        json_to_tag(value).unwrap()
    }

    #[test]
    fn refuses_nested_null_without_inventing_end_payloads() {
        assert_eq!(json_to_tag(&Value::Null), Ok(Tag::End));
        for value in [json!([null]), json!({"x": null}), json!({"x": [1, null]})] {
            assert_eq!(json_to_tag(&value), Err(JsonNbtError::NestedNull));
        }
    }

    #[test]
    fn numeric_boundaries_do_not_round_through_double() {
        for (source, expected) in [
            ("-128", Tag::Byte(-128)),
            ("127", Tag::Byte(127)),
            ("128", Tag::Short(128)),
            ("-129", Tag::Short(-129)),
            ("32767", Tag::Short(32767)),
            ("32768", Tag::Int(32768)),
            ("-32769", Tag::Int(-32769)),
            ("2147483647", Tag::Int(i32::MAX)),
            ("2147483648", Tag::Long(2147483648)),
            ("-9223372036854775808", Tag::Long(i64::MIN)),
            ("9223372036854775807", Tag::Long(i64::MAX)),
            (
                "9223372036854775808",
                Tag::Float((9223372036854775808.0f32).to_bits()),
            ),
            ("1.0", Tag::Byte(1)),
            ("1e3", Tag::Short(1000)),
            ("1.5", Tag::Float(1.5f32.to_bits())),
            ("0.1", Tag::Double(0.1f64.to_bits())),
            ("-0.0", Tag::Byte(0)),
            // Integral decimals convert by the held f64 value, never by
            // re-reading serde_json's shortest-roundtrip spelling as an
            // exact decimal: "1.2345678901234568e18" read literally is
            // ...56800, a long the number never held, and -2^63's
            // spelling overflows a literal parse, which used to demote
            // it to Float. 2^60 pins the same trap at a power of two.
            ("1234567890123456789.0", Tag::Long(1234567890123456768)),
            ("1152921504606846976.0", Tag::Long(1152921504606846976)),
            ("9007199254740993.0", Tag::Long(9007199254740992)),
            ("-9223372036854775808.0", Tag::Long(i64::MIN)),
            ("-9223372036854775809", Tag::Long(i64::MIN)),
            // Zero mantissa is Byte(0) at any exponent, however extreme.
            ("0e999999999999999999", Tag::Byte(0)),
            ("-0.00e-999999999999999999", Tag::Byte(0)),
        ] {
            assert_eq!(
                tag(&serde_json::from_str::<Value>(source).unwrap()),
                expected,
                "{source}"
            );
        }
    }

    #[test]
    fn exact_long_zero_mantissa_ignores_extreme_exponent() {
        // Exponent beyond i32, and scale subtraction that would underflow:
        // both used to reject a mantissa that is exactly zero.
        for source in [
            "0e2147483648",
            "0e-2147483649",
            "0.0e-2147483648",
            "-0.00e999999999999999999999",
            "0E+99999999999999999999",
            "-0",
        ] {
            assert_eq!(exact_long(source), Some(0), "{source}");
        }
        // Nonzero mantissas and malformed exponents stay rejected.
        // A nonzero number that underflows f64 (1e-330) is not an exact
        // long either; number() keeps it a signed-zero Float instead of
        // collapsing it to Byte(0) like an exactly-zero spelling.
        for source in [
            "1e2147483648",
            "1e-2147483649",
            "1e-330",
            "-1e-330",
            "0.01e999999999999999999",
            "0e",
            "0e+",
            "0ex",
        ] {
            assert_eq!(exact_long(source), None, "{source}");
        }
        // Leading fractional zeros are not magnitude: exact longs
        // spelled with many of them (arbitrary_precision preserves the
        // text; f64 rounds i64::MAX up to 2^63, so number() reaches
        // exact_long) still resolve instead of overflowing on count.
        assert_eq!(exact_long("0.0009223372036854775807e22"), Some(i64::MAX));
        assert_eq!(exact_long("-0.0009223372036854775808e22"), Some(i64::MIN));
        assert_eq!(exact_long("0.00000000000000000001e20"), Some(1));
        assert_eq!(exact_long("0.0009223372036854775808e22"), None);
        // Malformed mantissas are rejected, never panic or wrap:
        // a leading '+' or a letter used to underflow `digit - b'0'`.
        for source in ["+5", "5a", "1.2.3", "-", ".", "", "--1", "1e2e3"] {
            assert_eq!(exact_long(source), None, "{source}");
        }
    }

    #[test]
    fn underflowed_nonzero_zero_is_not_the_exact_zero_shortcut() {
        // The integral-f64 shortcut in number() used to swallow a
        // nonzero spelling that underflowed f64 to -0.0 (preserved
        // verbatim under arbitrary_precision) and collapse it to
        // Byte(0), before exact_long could refuse it and the signed
        // zero could stay Float(-0.0) as documented. The guard keys
        // off the mantissa alone: exponent digits are not magnitude.
        for source in ["-1e-330", "1e-330", "0.0001e-999", "-5E-324"] {
            assert!(mantissa_has_nonzero_digit(source), "{source}");
            assert_eq!(exact_long(source), None, "{source}");
        }
        for source in ["-0.0", "0", "0e999999999999999999", "-0.00E+9"] {
            assert!(!mantissa_has_nonzero_digit(source), "{source}");
        }
        // Exact-zero spellings still collapse to Byte(0) through the
        // public path; without arbitrary_precision a parsed -1e-330
        // has already become -0.0 in serde_json and is
        // indistinguishable from them, so it is not asserted here.
        for source in ["-0.0", "0.0", "0e999"] {
            assert_eq!(
                tag(&serde_json::from_str::<Value>(source).unwrap()),
                Tag::Byte(0),
                "{source}"
            );
        }
    }

    #[test]
    fn json_arrays_are_never_nbt_arrays_or_compound_wrappers() {
        assert_eq!(tag(&json!([])), Tag::List(vec![]));
        assert_eq!(
            tag(&json!([1, 2])),
            Tag::List(vec![Tag::Byte(1), Tag::Byte(2)])
        );
        assert_eq!(
            tag(&json!([32768, 2147483648i64])),
            Tag::List(vec![Tag::Int(32768), Tag::Long(2147483648)])
        );
        assert_eq!(
            tag(&json!([true, "x", {}])),
            Tag::List(vec![
                Tag::Byte(1),
                Tag::String("x".into()),
                Tag::compound([] as [(&str, Tag); 0])
            ])
        );
    }

    #[test]
    fn metadata_preserves_boolean_strings_and_nested_list() {
        let tag =
            tag(&json!({"custom": {"enabled": false, "note": "present"}, "lore": ["a", "b"]}));
        assert_eq!(
            tag.get("custom").unwrap().get("enabled"),
            Some(&Tag::Byte(0))
        );
        assert_eq!(
            tag.get("custom").unwrap().get("note"),
            Some(&Tag::String("present".into()))
        );
        assert_eq!(
            tag.get("lore"),
            Some(&Tag::List(vec![
                Tag::String("a".into()),
                Tag::String("b".into())
            ]))
        );
    }
    #[test]
    fn reverse_follows_vanilla_types_and_java_decimal_spelling() {
        for (source, expected) in [
            (Tag::End, "null"),
            (Tag::Byte(1), "1"),
            (Tag::Short(-129), "-129"),
            (Tag::Int(i32::MAX), "2147483647"),
            (Tag::Long(i64::MAX), "9223372036854775807"),
            (Tag::Float(0.1f32.to_bits()), "0.1"),
            (Tag::Float(1), "1.4e-45"),
            (Tag::Double(0.1f64.to_bits()), "0.1"),
            (Tag::Double(1), "4.9e-324"),
            (Tag::ByteArray(vec![0, 127, 128, 255]), "[0,127,-128,-1]"),
            (Tag::IntArray(vec![i32::MIN, 4]), "[-2147483648,4]"),
            (
                Tag::LongArray(vec![i64::MIN, i64::MAX]),
                "[-9223372036854775808,9223372036854775807]",
            ),
        ] {
            assert_eq!(
                tag_to_json(&source).unwrap(),
                serde_json::from_str::<Value>(expected).unwrap()
            );
        }
        assert_eq!(
            tag_to_json(&Tag::Float((-0.0f32).to_bits()))
                .unwrap()
                .to_string(),
            "-0.0"
        );
        let source = Tag::compound([
            (
                "first",
                Tag::List(vec![Tag::Byte(3), Tag::String("s".into())]),
            ),
            ("second", Tag::Compound(Compound::new())),
        ]);
        assert_eq!(
            tag_to_json(&source).unwrap(),
            json!({"first": [3, "s"], "second": {}})
        );
        // NbtOps→JsonOps is not an NBT identity codec.
        for (source, normalized) in [
            (Tag::Long(1), Tag::Byte(1)),
            (Tag::Float(0.1f32.to_bits()), Tag::Double(0.1f64.to_bits())),
            (Tag::ByteArray(vec![255]), Tag::List(vec![Tag::Byte(-1)])),
        ] {
            assert_eq!(
                json_to_tag(&tag_to_json(&source).unwrap()).unwrap(),
                normalized
            );
        }
        assert_eq!(
            tag_to_json(&json_to_tag(&json!(true)).unwrap()).unwrap(),
            json!(1)
        );
    }

    #[test]
    fn integral_floats_within_2_pow_24_skip_the_java_spelling() {
        // tag_to_json now takes integral floats up to 2^24 straight
        // through f64::from instead of allocating Float.toString's
        // spelling and reparsing it. Pin that the result is bit-equal
        // to the spelling path across the bound's interior, both
        // signs, signed zero, and Java's plain/scientific threshold
        // at 1e7 (9999999.0 vs 1.0E7, both exact integers).
        for value in [
            0.0f32,
            -0.0,
            1.0,
            -1.0,
            1_234_567.0,
            9_999_999.0,
            10_000_000.0,
            16_777_216.0,
            -16_777_216.0,
        ] {
            let json = tag_to_json(&Tag::Float(value.to_bits())).unwrap();
            assert_eq!(
                json.as_f64().unwrap().to_bits(),
                f64::from(value).to_bits(),
                "{value}"
            );
        }
        assert_eq!(
            tag_to_json(&Tag::Float((-0.0f32).to_bits()))
                .unwrap()
                .to_string(),
            "-0.0"
        );
        // Just above the bound the spelling path still runs, and it
        // must: 123456792.0f's shortest Java spelling is 1.2345679E8,
        // whose f64 value is the neighbouring integer 123456790, not
        // the float's exact widened value. Widening the fast path to
        // every integral float would silently change this result.
        let large = 123_456_792.0f32;
        let json = tag_to_json(&Tag::Float(large.to_bits())).unwrap();
        assert_eq!(json.as_f64().unwrap().to_bits(), 123_456_790.0f64.to_bits());
        assert_ne!(json.as_f64().unwrap().to_bits(), f64::from(large).to_bits());
    }

    #[test]
    fn reverse_numbers_do_not_depend_on_json_parser_features() {
        for value in [
            123456789012345.67,
            f64::MIN_POSITIVE,
            f64::MAX,
            f64::from_bits(1),
            -0.0,
        ] {
            let json = tag_to_json(&Tag::Double(value.to_bits())).unwrap();
            assert_eq!(json.as_f64().unwrap().to_bits(), value.to_bits());
        }
        for (value, expected) in [
            (0.1f32, 0.1f64),
            (f32::from_bits(1), 1.4e-45f64),
            (f32::MAX, 3.4028235e38f64),
        ] {
            let json = tag_to_json(&Tag::Float(value.to_bits())).unwrap();
            assert_eq!(json.as_f64().unwrap().to_bits(), expected.to_bits());
        }
    }

    #[test]
    fn reverse_refuses_nonfinite_and_unpaired_utf16_without_replacement() {
        for source in [
            Tag::Float(f32::NAN.to_bits()),
            Tag::Double(f64::INFINITY.to_bits()),
            Tag::Float(f32::NEG_INFINITY.to_bits()),
            Tag::Double(0x7ff0000000000001),
            Tag::List(vec![Tag::Double(f64::NEG_INFINITY.to_bits())]),
        ] {
            assert_eq!(tag_to_json(&source), Err(JsonNbtError::NonFinite));
        }
        for source in [
            Tag::String(JavaString(vec![0xd800])),
            Tag::String(JavaString(vec![0xdc00])),
            Tag::Compound([(JavaString(vec![0xdbff]), Tag::Byte(1))].into()),
        ] {
            assert_eq!(tag_to_json(&source), Err(JsonNbtError::InvalidString));
        }
        let pair = JavaString(vec![0xd83d, 0xde00]);
        assert_eq!(
            tag_to_json(&Tag::String(pair.clone())).unwrap(),
            json!("😀")
        );
        assert_eq!(
            tag_to_json(&Tag::Compound([(pair.clone(), Tag::Byte(7))].into())).unwrap(),
            json!({"😀": 7})
        );
        assert_eq!(json_to_tag(&json!("😀")).unwrap(), Tag::String(pair));
    }

    fn discard_json(root: Value) {
        let mut work = vec![root];
        while let Some(value) = work.pop() {
            match value {
                Value::Array(v) => work.extend(v),
                Value::Object(v) => work.extend(v.into_iter().map(|(_, v)| v)),
                _ => {}
            }
        }
    }
    fn nested_json(depth: usize) -> Value {
        (0..depth).fold(json!(1), |value, n| {
            if n % 2 == 0 {
                Value::Array(vec![value])
            } else {
                Value::Object([("child".into(), value)].into_iter().collect())
            }
        })
    }
    fn nested_tag(depth: usize, leaf: Tag) -> Tag {
        (0..depth).fold(leaf, |value, n| {
            if n % 2 == 0 {
                Tag::List(vec![value])
            } else {
                Tag::compound([("child", value)])
            }
        })
    }

    #[test]
    fn conversion_accepts_512_containers_and_preflights_513_on_256_kib() {
        std::thread::Builder::new()
            .stack_size(256 * 1024)
            .spawn(|| {
                let source = nested_json(512);
                let converted = json_to_tag(&source).unwrap();
                let restored = tag_to_json(&converted).unwrap();
                let mut leaf = &restored;
                for _ in 0..512 {
                    leaf = match leaf {
                        Value::Array(v) => &v[0],
                        Value::Object(v) => &v["child"],
                        _ => panic!("missing container"),
                    };
                }
                assert_eq!(leaf, &json!(1));
                discard_json(source);
                discard_tag(converted);
                discard_json(restored);
                for depth in [513, 4096] {
                    let json = nested_json(depth);
                    assert!(matches!(json_to_tag(&json), Err(JsonNbtError::TooDeep)));
                    discard_json(json);
                    let tag = nested_tag(depth, Tag::Byte(1));
                    assert!(matches!(tag_to_json(&tag), Err(JsonNbtError::TooDeep)));
                    discard_tag(tag);
                }
                // json_to_compound must count its already borrowed root object.
                for (children, accepted) in [(511, true), (512, false)] {
                    let map = [("child".into(), nested_json(children))]
                        .into_iter()
                        .collect();
                    let result = json_to_compound(&map);
                    if accepted {
                        discard_tag(Tag::Compound(result.unwrap()));
                    } else {
                        assert!(matches!(result, Err(JsonNbtError::TooDeep)));
                    }
                    discard_json(Value::Object(map));
                }
                // Primitive arrays have no recursive NBT containers of their own.
                let tag = nested_tag(512, Tag::ByteArray(vec![255]));
                let json = tag_to_json(&tag).unwrap();
                discard_tag(tag);
                discard_json(json);
            })
            .unwrap()
            .join()
            .unwrap();
    }
    #[test]
    fn borrowed_projection_counts_wrappers_and_skips_unselected_data() {
        let map: Map<_, _> = [
            ("selected".into(), nested_json(511)),
            ("ignored".into(), nested_json(4096)),
        ]
        .into_iter()
        .collect();
        let selected = || {
            map.iter()
                .filter(|(k, _)| k.as_str() == "selected")
                .map(|(k, v)| (k.as_str(), v))
        };
        let compound = json_fields_to_compound(selected(), 0).unwrap();
        discard_tag(Tag::Compound(compound));
        assert!(matches!(
            json_fields_to_compound(selected(), 1),
            Err(JsonNbtError::TooDeep)
        ));
        discard_json(Value::Object(map));
    }
    #[test]
    fn validation_is_breadth_flat_and_keeps_document_order_errors() {
        // Wide flat containers validate through iterator frames; the
        // converted output is the only O(breadth) allocation.
        let wide = Value::Array((0..100_000).map(|_| json!(1)).collect());
        assert!(matches!(json_to_tag(&wide), Ok(Tag::List(values)) if values.len() == 100_000));
        discard_json(wide);
        let wide_tag = Tag::List(vec![Tag::Byte(1); 100_000]);
        assert!(
            matches!(tag_to_json(&wide_tag), Ok(Value::Array(values)) if values.len() == 100_000)
        );
        discard_tag(wide_tag);
        // Wide compounds convert through the direct-insertion frames in
        // both directions: every entry lands under its own key, with no
        // intermediate value vector to misalign keys against values.
        let wide_object = Value::Object(
            (0..10_000)
                .map(|i| (format!("k{i:05}"), json!(i)))
                .collect(),
        );
        let converted = json_to_tag(&wide_object).unwrap();
        assert!(matches!(
            &converted,
            Tag::Compound(c) if c.len() == 10_000
                && c.get(&JavaString::from("k09999")) == Some(&Tag::Short(9999))
        ));
        let restored = tag_to_json(&converted).unwrap();
        assert!(matches!(
            &restored,
            Value::Object(o) if o.len() == 10_000
                && o.get("k09999").and_then(Value::as_i64) == Some(9999)
        ));
        discard_json(wide_object);
        discard_tag(converted);
        discard_json(restored);
        // First defect in iteration order wins, in both directions
        // (array document order here; object Map sorted-key order is
        // pinned by compound_key_order_differs_between_directions).
        let null_first = Value::Array(vec![Value::Null, nested_json(600)]);
        assert_eq!(json_to_tag(&null_first), Err(JsonNbtError::NestedNull));
        discard_json(null_first);
        let deep_first = Value::Array(vec![nested_json(600), Value::Null]);
        assert_eq!(json_to_tag(&deep_first), Err(JsonNbtError::TooDeep));
        discard_json(deep_first);
        let nonfinite_first = Tag::List(vec![
            Tag::Double(f64::INFINITY.to_bits()),
            nested_tag(600, Tag::Byte(1)),
        ]);
        assert_eq!(tag_to_json(&nonfinite_first), Err(JsonNbtError::NonFinite));
        discard_tag(nonfinite_first);
        let deep_tag_first = Tag::List(vec![
            nested_tag(600, Tag::Byte(1)),
            Tag::Double(f64::INFINITY.to_bits()),
        ]);
        assert_eq!(tag_to_json(&deep_tag_first), Err(JsonNbtError::TooDeep));
        discard_tag(deep_tag_first);
        // Compound entries are visited in iteration order, key before its
        // own value: an earlier entry's non-finite number beats a later
        // entry's unpaired-surrogate key (a key pre-scan used to invert
        // this), while a bad key still beats its own value and an earlier
        // subtree beats a later sibling.
        let unpaired = JavaString(vec![0xd800]);
        let value_first = Tag::Compound(
            [
                (
                    JavaString::from("a"),
                    Tag::Double(f64::INFINITY.to_bits()),
                ),
                (unpaired.clone(), Tag::Byte(1)),
            ]
            .into(),
        );
        assert_eq!(tag_to_json(&value_first), Err(JsonNbtError::NonFinite));
        let key_first = Tag::Compound(
            [
                (unpaired.clone(), Tag::Double(f64::INFINITY.to_bits())),
                (JavaString::from("z"), Tag::Byte(1)),
            ]
            .into(),
        );
        assert_eq!(tag_to_json(&key_first), Err(JsonNbtError::InvalidString));
        let subtree_first = Tag::compound([
            (
                "a",
                Tag::Compound([(unpaired, Tag::Byte(1))].into()),
            ),
            ("b", Tag::Double(f64::INFINITY.to_bits())),
        ]);
        assert_eq!(
            tag_to_json(&subtree_first),
            Err(JsonNbtError::InvalidString)
        );
    }
    #[test]
    fn duplicate_projected_fields_last_wins_like_compound_put() {
        // JsonOps createMap collects into CompoundTag.put: a repeated
        // key overwrites, it does not duplicate or keep the first.
        let first = json!(1);
        let second = json!("later");
        let compound =
            json_fields_to_compound([("k", &first), ("k", &second)], 0).unwrap();
        assert_eq!(compound.len(), 1);
        assert_eq!(
            compound.get(&JavaString::from("k")),
            Some(&Tag::String("later".into()))
        );
    }
    #[test]
    fn duplicate_projected_field_discards_replaced_deep_tag_iteratively() {
        // The overwritten first value may be 511 containers deep (the
        // fields compound is the 512th). Releasing it must stay
        // iterative like the rest of the conversion, not recurse
        // through every level on a small stack.
        std::thread::Builder::new()
            .stack_size(256 * 1024)
            .spawn(|| {
                let deep = nested_json(511);
                let scalar = json!(1);
                let compound =
                    json_fields_to_compound([("k", &deep), ("k", &scalar)], 0).unwrap();
                assert_eq!(compound.len(), 1);
                assert_eq!(
                    compound.get(&JavaString::from("k")),
                    Some(&Tag::Byte(1))
                );
                discard_tag(Tag::Compound(compound));
                discard_json(deep);
            })
            .unwrap()
            .join()
            .unwrap();
    }
    #[test]
    fn field_projection_refuses_before_materializing_the_iterator() {
        // The 512-container limit applies before the projection is
        // collected: at the limit the iterator is not consumed at all,
        // and a defective early field stops collection instead of
        // draining (and allocating for) the rest of the projection.
        let untouched = std::iter::from_fn(|| -> Option<(&str, &Value)> {
            panic!("iterator consumed past the depth limit")
        });
        assert_eq!(
            json_fields_to_compound(untouched, 512),
            Err(JsonNbtError::TooDeep)
        );
        let null = Value::Null;
        let mut calls = 0;
        let stops_at_defect = std::iter::from_fn(|| {
            calls += 1;
            match calls {
                1 => Some(("bad", &null)),
                _ => panic!("iterator drained past the first defect"),
            }
        });
        assert_eq!(
            json_fields_to_compound(stops_at_defect, 0),
            Err(JsonNbtError::NestedNull)
        );
        // Boundary unchanged: with 511 surrounding containers the fields
        // compound is the 512th, so scalar fields cross and a container
        // field (the 513th) is refused.
        let scalar = json!(1);
        let compound = json_fields_to_compound([("k", &scalar)], 511).unwrap();
        assert_eq!(compound.get(&JavaString::from("k")), Some(&Tag::Byte(1)));
        let container = json!([1]);
        assert_eq!(
            json_fields_to_compound([("k", &container)], 511),
            Err(JsonNbtError::TooDeep)
        );
        // One wrapper fewer and that same container field is the 512th
        // container: accepted through the per-field-validated build
        // path, which no longer re-validates the whole projection.
        let compound = json_fields_to_compound([("k", &container)], 510).unwrap();
        assert_eq!(
            compound.get(&JavaString::from("k")),
            Some(&Tag::List(vec![Tag::Byte(1)]))
        );
    }
    #[test]
    fn json_tag_proof_converts_the_validated_tag() {
        let tag = Tag::String("stone".into());
        let proof = JsonTag::new(&tag).unwrap();
        assert_eq!(proof.to_json(), Value::String("stone".into()));
    }
    #[test]
    fn reverse_preserves_signed_zero_and_end_positions() {
        // Double -0.0 keeps its sign through serde_json::Number, as
        // Gson's Double.toString spelling "-0.0" does; +0.0 stays "0.0".
        assert_eq!(
            tag_to_json(&Tag::Double((-0.0f64).to_bits()))
                .unwrap()
                .to_string(),
            "-0.0"
        );
        assert_eq!(
            tag_to_json(&Tag::Double(0.0f64.to_bits()))
                .unwrap()
                .to_string(),
            "0.0"
        );
        // End is JsonNull wherever it sits (NbtOps empty == JsonOps
        // empty), including inside containers a Bedrock wire writer
        // would later refuse; conversion itself invents no payload.
        assert_eq!(
            tag_to_json(&Tag::List(vec![Tag::End, Tag::Byte(1)])).unwrap(),
            json!([null, 1])
        );
        assert_eq!(
            tag_to_json(&Tag::compound([("empty", Tag::End)])).unwrap(),
            json!({"empty": null})
        );
        // Empty containers cross as empty containers, never null/End.
        assert_eq!(tag(&json!({})), Tag::compound([] as [(&str, Tag); 0]));
        assert_eq!(json_to_compound(&Map::new()).unwrap(), Compound::new());
    }
    #[test]
    fn json_tag_debug_is_opaque_and_never_recurses_into_the_tag() {
        // A derived Debug would walk all 512 containers recursively (and
        // dump the payload); the proof formats in O(1) on any stack.
        let tag = nested_tag(512, Tag::Byte(1));
        let proof = JsonTag::new(&tag).unwrap();
        assert_eq!(format!("{proof:?}"), "JsonTag(..)");
        discard_tag(tag);
    }
    #[test]
    fn compound_key_order_differs_between_directions() {
        // Compound iterates by UTF-16 units: U+1F600's lead surrogate
        // (0xD83D) sorts before U+E000. serde_json's Map (no
        // preserve_order) iterates by Unicode scalar/UTF-8 bytes:
        // U+E000 sorts before U+1F600. The header used to claim
        // UTF-16 order for the JSON output too; pin both real orders
        // so neither direction is misreported as the other.
        let source = Tag::compound([("\u{e000}", Tag::Byte(1)), ("😀", Tag::Byte(2))]);
        let Tag::Compound(compound) = &source else {
            unreachable!("compound source")
        };
        let compound_keys: Vec<String> =
            compound.keys().map(|k| k.to_string().unwrap()).collect();
        assert_eq!(compound_keys, ["😀", "\u{e000}"]);
        let json = tag_to_json(&source).unwrap();
        let json_keys: Vec<&str> = json
            .as_object()
            .unwrap()
            .keys()
            .map(String::as_str)
            .collect();
        assert_eq!(json_keys, ["\u{e000}", "😀"]);
        // Converting back restores the Compound's UTF-16 order; the
        // round trip is value-equal but not key-order-stable.
        assert_eq!(json_to_tag(&json).unwrap(), source);
        // Object error precedence follows that same Map iteration
        // order, not source document order: "a" is visited before
        // "z" however the object was written, so the over-deep "a"
        // subtree beats the nested null under "z".
        let object = Value::Object(
            [
                ("z".to_string(), Value::Null),
                ("a".to_string(), nested_json(600)),
            ]
            .into_iter()
            .collect(),
        );
        assert_eq!(json_to_tag(&object), Err(JsonNbtError::TooDeep));
        discard_json(object);
    }
    #[test]
    fn surrogate_validation_decodes_only_from_first_surrogate() {
        // Validation now searches for the first surrogate unit and
        // decodes only the suffix from there instead of re-scanning a
        // long surrogate-free prefix. Pin the equivalence: a valid
        // pair after a long BMP prefix converts, while an unpaired
        // high or low surrogate there (or after a valid pair) is
        // still refused, in string values and compound keys alike.
        let prefix = vec![b'a' as u16; 10_000];
        let mut paired = prefix.clone();
        paired.extend([0xd83d, 0xde00]);
        assert_eq!(
            tag_to_json(&Tag::String(JavaString(paired.clone()))).unwrap(),
            Value::String(format!("{}😀", "a".repeat(10_000)))
        );
        assert_eq!(
            tag_to_json(&Tag::Compound([(JavaString(paired), Tag::Byte(7))].into())).unwrap(),
            json!({ (format!("{}😀", "a".repeat(10_000))): 7 })
        );
        for tail in [&[0xd800][..], &[0xdc00][..], &[0xd83d, 0xde00, 0xdbff][..]] {
            let mut units = prefix.clone();
            units.extend_from_slice(tail);
            assert_eq!(
                tag_to_json(&Tag::String(JavaString(units))),
                Err(JsonNbtError::InvalidString),
                "{tail:04x?}"
            );
        }
    }
    #[test]
    fn long_ascii_prefix_decodes_by_bytes_without_splitting_pairs() {
        // tag_to_json now narrows a long ASCII prefix of a validated
        // JavaString to bytes instead of running String::from_utf16's
        // per-unit decode over it, for string values and compound
        // keys alike. Pin exact output on both sides of the prefix
        // threshold, at the ASCII boundary, and where the suffix
        // decode takes over: a supplementary pair right after the
        // prefix must stay whole, and a lone surrogate there must
        // still be refused by validation, never reach the decoder.
        for len in [0, 1, 31, 32, 33, 1_000] {
            let text = "a".repeat(len);
            assert_eq!(
                tag_to_json(&Tag::String(JavaString::from(text.as_str()))).unwrap(),
                Value::String(text.clone()),
                "len {len}"
            );
            assert_eq!(
                tag_to_json(&Tag::compound([(text.as_str(), Tag::Byte(7))])).unwrap(),
                json!({ (text): 7 }),
                "key len {len}"
            );
        }
        // DEL is the last ASCII unit; U+0080 is the first suffix unit.
        let boundary = format!("{}\u{7f}\u{80}z", "b".repeat(64));
        assert_eq!(
            tag_to_json(&Tag::String(JavaString::from(boundary.as_str()))).unwrap(),
            Value::String(boundary)
        );
        // Long ASCII prefix, then a pair and non-ASCII BMP text: the
        // suffix decode starts at the high surrogate, pair intact.
        let mixed = format!("{}😀سلام", "c".repeat(100));
        assert_eq!(
            tag_to_json(&Tag::String(JavaString::from(mixed.as_str()))).unwrap(),
            Value::String(mixed.clone())
        );
        assert_eq!(
            tag_to_json(&Tag::compound([(mixed.as_str(), Tag::Byte(1))])).unwrap(),
            json!({ (mixed): 1 })
        );
        // Short non-ASCII and short mixed strings keep the plain
        // decode and stay exact.
        for text in ["سلام", "aé😀", ""] {
            assert_eq!(
                tag_to_json(&Tag::String(JavaString::from(text))).unwrap(),
                Value::String(text.to_string()),
                "{text:?}"
            );
        }
        // Validation still runs first: a lone surrogate after a long
        // ASCII prefix is refused, in a value and in a key.
        let mut units = vec![b'd' as u16; 100];
        units.push(0xd800);
        assert_eq!(
            tag_to_json(&Tag::String(JavaString(units.clone()))),
            Err(JsonNbtError::InvalidString)
        );
        assert_eq!(
            tag_to_json(&Tag::Compound([(JavaString(units), Tag::Byte(1))].into())),
            Err(JsonNbtError::InvalidString)
        );
    }

    #[test]
    fn long_ascii_prefix_with_suffix_assembles_exactly_once() {
        // A mixed string now decodes its suffix first and assembles
        // prefix + suffix into one exact-size buffer, instead of
        // building the prefix String and push_str-ing the suffix
        // onto it (realloc + recopy of the whole long prefix). The
        // allocation count is not observable here, so pin exact
        // output for the shapes the reordered assembly can break:
        // suffix at the 32-unit threshold, a very long prefix with
        // a pair + BMP + trailing ASCII suffix, and a suffix longer
        // than the prefix, as values and as compound keys.
        for text in [
            format!("{}😀", "a".repeat(32)),
            format!("{}😀سلامz", "b".repeat(10_000)),
            format!("{}{}", "c".repeat(32), "سلام😀".repeat(1_000)),
            format!("{}\u{80}", "d".repeat(64)),
        ] {
            assert_eq!(
                tag_to_json(&Tag::String(JavaString::from(text.as_str()))).unwrap(),
                Value::String(text.clone()),
                "value len {}",
                text.len()
            );
            assert_eq!(
                tag_to_json(&Tag::compound([(text.as_str(), Tag::Byte(7))])).unwrap(),
                json!({ (text): 7 }),
                "key"
            );
        }
    }

    #[test]
    fn cached_f64_view_keeps_every_narrowing_branch() {
        // number() now reads as_f64() once and reuses it for the
        // integral shortcut, the exact_long gate and the final
        // Float/Double choice (under arbitrary_precision each read
        // re-parsed the spelling). Pin one value per branch so the
        // cached view cannot drift from the repeated-read behavior:
        // shortcut hit, non-integral Float, non-integral Double,
        // u64-above-i64 skip, and integral-but-out-of-range Double.
        for (source, expected) in [
            ("1000.0", Tag::Short(1000)),
            ("1.5", Tag::Float(1.5f32.to_bits())),
            ("-1.5", Tag::Float((-1.5f32).to_bits())),
            ("0.1", Tag::Double(0.1f64.to_bits())),
            (
                "9223372036854775808",
                Tag::Float((9223372036854775808.0f32).to_bits()),
            ),
            ("1e39", Tag::Double(1e39f64.to_bits())),
        ] {
            assert_eq!(
                tag(&serde_json::from_str::<Value>(source).unwrap()),
                expected,
                "{source}"
            );
        }
    }
    #[test]
    fn exact_integer_gate_skips_u64_probe_for_decimals() {
        // number() now gates its exact-integer block on the cached f64
        // view before probing is_u64, which under arbitrary_precision
        // re-parses the spelling: non-integral decimals never probe,
        // and neither do integral values inside i64 range (a u64 above
        // i64::MAX rounds to >= 2^63). Only out-of-range values probe,
        // keeping u64 spellings out of exact_long. The parse count is
        // not observable here, so pin one verdict per gate branch: a
        // gate that wrongly admitted a u64 would demote it through
        // exact_long, and one that wrongly excluded an in-range
        // integral decimal would leave it a Float.
        for (source, expected) in [
            // Non-integral decimals: gate closed, narrowing decides.
            ("2.5", Tag::Float(2.5f32.to_bits())),
            (
                "0.30000000000000004",
                Tag::Double(0.30000000000000004f64.to_bits()),
            ),
            // Integral decimals inside i64 range: shortcut, no probe.
            ("1000.0", Tag::Short(1000)),
            ("9223372036854774784.0", Tag::Long(9223372036854774784)),
            // Integral but out of range: probe runs, exact_long refuses.
            (
                "9223372036854775808.0",
                Tag::Float((9223372036854775808.0f32).to_bits()),
            ),
            ("1e39", Tag::Double(1e39f64.to_bits())),
            // Zero mantissa at an extreme exponent still reaches
            // exact_long through the non-finite/unrepresentable branch.
            ("0e999999999999999999", Tag::Byte(0)),
        ] {
            assert_eq!(
                tag(&serde_json::from_str::<Value>(source).unwrap()),
                expected,
                "{source}"
            );
        }
        // Constructed u64 values above i64::MAX still probe and stay
        // Float, never Long; the largest in-range u64 still returns
        // through the as_i64 fast path before the gate.
        assert_eq!(
            tag(&Value::from(9223372036854775807u64)),
            Tag::Long(i64::MAX)
        );
        for value in [9223372036854775808u64, 9223372036854775809, u64::MAX] {
            assert_eq!(
                tag(&Value::from(value)),
                Tag::Float((value as f32).to_bits()),
                "{value}"
            );
        }
    }

    #[test]
    fn exact_long_gate_skips_values_past_2_pow_63() {
        // number() now skips the is_u64 probe, the spelling format and
        // the exact_long scan when the held f64 is past 2^63 in either
        // direction, where exact_long cannot succeed: a literal within
        // i64 range rounds to at most 2^63 / at least -2^63. Pin both
        // sides of each bound so the gate cannot drift inward (which
        // would lose the i64::MAX literal that lands exactly on 2^63
        // under arbitrary_precision, and the zero-mantissa path) or
        // change the Float/Double narrowing of the values it skips.
        for (source, expected) in [
            // Past the bound: narrowing alone decides, as before.
            ("1e39", Tag::Double(1e39f64.to_bits())),
            ("-1e39", Tag::Double((-1e39f64).to_bits())),
            ("1e100", Tag::Double(1e100f64.to_bits())),
            ("-1e100", Tag::Double((-1e100f64).to_bits())),
            // One f64 step past each bound (spacing there is 1024, so
            // 2^63 + 2048 is the second representable value out): the
            // f32 narrowing rounds back to 2^63, which is not the held
            // value, so these stay Double, never Float or Long.
            (
                "9223372036854777856.0",
                Tag::Double(9223372036854777856.0f64.to_bits()),
            ),
            (
                "-9223372036854777856.0",
                Tag::Double((-9223372036854777856.0f64).to_bits()),
            ),
            // Exactly on the bound the block still runs: the shortest
            // spelling of 2^63 is refused by exact_long and narrows to
            // Float, while -2^63 is i64::MIN through the shortcut.
            (
                "9223372036854775808.0",
                Tag::Float((9223372036854775808.0f32).to_bits()),
            ),
            ("-9223372036854775808.0", Tag::Long(i64::MIN)),
            // Non-finite view: zero mantissa still reaches exact_long.
            ("0e999999999999999999", Tag::Byte(0)),
            ("-0.00e-999999999999999999", Tag::Byte(0)),
        ] {
            assert_eq!(
                tag(&serde_json::from_str::<Value>(source).unwrap()),
                expected,
                "{source}"
            );
        }
        // A constructed u64::MAX is past the bound, so its is_u64
        // probe is skipped too; the verdict is the same Float.
        assert_eq!(
            tag(&Value::from(u64::MAX)),
            Tag::Float((u64::MAX as f32).to_bits())
        );
    }

    #[test]
    fn stack_number_spelling_matches_owned_spelling() {
        // The zero-mantissa guard, exact_long and the sign fallback now
        // read the Number's spelling from a stack buffer instead of a
        // heap to_string() per decimal zero / out-of-i64 integral.
        // Pin that the buffered text is byte-for-byte the owned text
        // for every held representation those readers can meet, and
        // that the public conversions through them are unchanged.
        for source in [
            "0.0",
            "-0.0",
            "0e999",
            "1e39",
            "-1e39",
            "9223372036854775808",
            "18446744073709551615",
            "5e-324",
            "-1.7976931348623157e308",
            "0.1",
        ] {
            let value = serde_json::from_str::<Value>(source).unwrap();
            let number = value.as_number().unwrap();
            assert_eq!(
                with_number_spelling(number, str::to_owned),
                number.to_string(),
                "{source}"
            );
        }
        for (source, expected) in [
            ("0.0", Tag::Byte(0)),
            ("-0.0", Tag::Byte(0)),
            ("1e39", Tag::Double(1e39f64.to_bits())),
            ("-1e39", Tag::Double((-1e39f64).to_bits())),
        ] {
            assert_eq!(
                tag(&serde_json::from_str::<Value>(source).unwrap()),
                expected,
                "{source}"
            );
        }
    }
    #[test]
    fn exact_long_scans_digits_in_place_without_collecting_them() {
        // exact_long used to collect the mantissa digits into a heap
        // Vec and drain leading zeros out of it on every call. The
        // in-place scan must keep every verdict the Vec version gave:
        // trailing zeros absorb a negative scale (extra ones stay as
        // digits), insufficient trailing zeros stay non-integral,
        // and the 19-significant-digit bound still admits exactly
        // i64::MAX/MIN spelled with a removable trailing zero.
        for (source, expected) in [
            ("1000.00e-2", Some(10)),
            ("1200e-2", Some(12)),
            ("1000e-2", Some(10)),
            ("1.2300e2", Some(123)),
            ("101e-1", None),
            ("100e-3", None),
            ("92233720368547758070e-1", Some(i64::MAX)),
            ("-92233720368547758080e-1", Some(i64::MIN)),
            ("92233720368547758071e-1", None),
            ("1e18", Some(1_000_000_000_000_000_000)),
            ("9e18", Some(9_000_000_000_000_000_000)),
            ("10e18", None),
            ("1e19", None),
        ] {
            assert_eq!(exact_long(source), expected, "{source}");
        }
        // Long zero runs on either side (preserved verbatim under
        // arbitrary_precision) resolve by index arithmetic alone:
        // 10,000 leading fractional zeros compensated by the
        // exponent, and 10,000 trailing zeros absorbed by it.
        let leading = format!("0.{}9223372036854775807e10019", "0".repeat(10_000));
        assert_eq!(exact_long(&leading), Some(i64::MAX));
        let trailing = format!("9223372036854775807{}e-10000", "0".repeat(10_000));
        assert_eq!(exact_long(&trailing), Some(i64::MAX));
    }

    #[test]
    fn exact_long_single_pass_keeps_every_verdict() {
        // exact_long now collects validity, all-zero, dot position,
        // fraction length and first/last-nonzero in one mantissa pass
        // (it used to scan a long spelling about seven times) and
        // slices the significant digits directly instead of skipping
        // leading zeros a second time. Pin one verdict per branch the
        // fused pass and the three slice shapes (range in the integer
        // part, in the fraction part, spanning the dot) can take.
        for (source, expected) in [
            // Significant range wholly in the integer part.
            ("0009223372036854775807", Some(i64::MAX)),
            ("-0009223372036854775808", Some(i64::MIN)),
            ("0001.000e3", Some(1000)),
            // Wholly in the fraction part.
            ("0.9223372036854775807e19", Some(i64::MAX)),
            ("-0.9223372036854775808e19", Some(i64::MIN)),
            ("0.0001e4", Some(1)),
            // Spanning the dot.
            ("922337203685477580.7e1", Some(i64::MAX)),
            ("-922337203685477580.8e1", Some(i64::MIN)),
            ("12.34e2", Some(1234)),
            ("12.340e2", Some(1234)),
            // Dot at either end, as the multi-scan version allowed.
            ("5.", Some(5)),
            (".5e1", Some(5)),
            ("-.0e999999999999999999", Some(0)),
            (".", None),
            ("-.", None),
            // A second dot or an invalid byte anywhere — including
            // after a long zero run the zero shortcut must not win
            // over — stays rejected.
            ("1.2.3", None),
            ("0.0.0", None),
            ("+5", None),
            ("5a", None),
        ] {
            assert_eq!(exact_long(source), expected, "{source}");
        }
        let zeros = "0".repeat(10_000);
        assert_eq!(exact_long(&format!("{zeros}.0e999999999999999999")), Some(0));
        assert_eq!(exact_long(&format!("{zeros}a")), None);
        assert_eq!(exact_long(&format!("{zeros}.0.0")), None);
        assert_eq!(exact_long(&format!("{zeros}e")), None);
        assert_eq!(
            exact_long(&format!("0.{zeros}9223372036854775807e10019")),
            Some(i64::MAX)
        );
    }

    #[test]
    fn scalar_children_push_directly_without_reordering_containers() {
        // Both builders now convert a scalar child in the iteration
        // that yields it instead of routing it through `pending`;
        // only container children open a frame on the next iteration.
        // The saved iteration is not observable, so pin the shapes a
        // direct push can break: scalars interleaved with containers
        // keep their order and keys in both directions, a typed array
        // between scalars stays a scalar child, End between scalars
        // stays null, and a projected field overwritten
        // scalar -> container -> scalar still ends with the last one.
        let source = json!([1, [2], 3, {"a": 4}, "x", [true], 5]);
        let converted = tag(&source);
        assert_eq!(
            converted,
            Tag::List(vec![
                Tag::Byte(1),
                Tag::List(vec![Tag::Byte(2)]),
                Tag::Byte(3),
                Tag::compound([("a", Tag::Byte(4))]),
                Tag::String("x".into()),
                Tag::List(vec![Tag::Byte(1)]),
                Tag::Byte(5),
            ])
        );
        assert_eq!(tag_to_json(&converted).unwrap(), json!([1, [2], 3, {"a": 4}, "x", [1], 5]));
        assert_eq!(
            tag(&json!({"a": 1, "b": [2], "c": 3})),
            Tag::compound([
                ("a", Tag::Byte(1)),
                ("b", Tag::List(vec![Tag::Byte(2)])),
                ("c", Tag::Byte(3)),
            ])
        );
        let mixed = Tag::List(vec![
            Tag::Byte(1),
            Tag::ByteArray(vec![255]),
            Tag::End,
            Tag::compound([("a", Tag::Byte(4))]),
            Tag::String("x".into()),
        ]);
        assert_eq!(
            tag_to_json(&mixed).unwrap(),
            json!([1, [-1], null, {"a": 4}, "x"])
        );
        let one = json!(1);
        let container = json!([2]);
        let three = json!(3);
        let compound =
            json_fields_to_compound([("k", &one), ("k", &container), ("k", &three)], 0).unwrap();
        assert_eq!(compound.len(), 1);
        assert_eq!(compound.get(&JavaString::from("k")), Some(&Tag::Byte(3)));
    }

    #[test]
    fn short_all_ascii_strings_narrow_below_the_threshold() {
        // validated_java_string now narrows an all-ASCII string to
        // bytes at any length instead of sending every string
        // shorter than 32 units through the per-unit from_utf16
        // decode: ordinary short keys are ASCII ids, and scan +
        // narrowing + UTF-8 validation beats that decode for them.
        // Only a mixed string with an ASCII prefix under the
        // threshold still decodes whole. The chosen path is not
        // observable, so pin exact output on both sides of the
        // threshold, as values and as compound keys: empty and
        // short all-ASCII strings (including DEL, the last ASCII
        // unit) narrow, a short mixed string decodes whole wherever
        // its first non-ASCII unit sits, 32 units with a 31-unit
        // ASCII prefix still decode whole, and a supplementary pair
        // in a short string is never split by the scan.
        for text in [
            String::new(),
            "a".to_string(),
            "minecraft:stone".to_string(),
            "a".repeat(31),
            "a".repeat(32),
            format!("{}\u{7f}", "b".repeat(14)),
            format!("{}é", "a".repeat(30)),
            format!("{}é", "a".repeat(31)),
            format!("é{}", "b".repeat(30)),
            "é".to_string(),
            "😀abc".to_string(),
            format!("{}😀", "c".repeat(29)),
        ] {
            assert_eq!(
                tag_to_json(&Tag::String(JavaString::from(text.as_str()))).unwrap(),
                Value::String(text.clone()),
                "value units {}",
                text.encode_utf16().count()
            );
            assert_eq!(
                tag_to_json(&Tag::compound([(text.as_str(), Tag::Byte(7))])).unwrap(),
                json!({ (text): 7 }),
                "key"
            );
        }
    }

    #[test]
    fn scalar_run_drain_keeps_first_defect_and_depth() {
        // Both validators now drain a frame's scalar run in an inner
        // loop, stopping only at the first null/container (JSON) or
        // container (tag), and derive depth from `frames.len()`
        // instead of a per-frame copy. The saved outer-loop iterations
        // are not observable, so pin what a drain can break: the first
        // defect after a long scalar run still wins in both
        // directions, a compound key after a scalar run is still
        // judged before its own value and after earlier entries, and
        // the depth arithmetic still lands exactly on the limit when
        // the crossing container hides behind scalar siblings and
        // synthetic projection wrappers.
        let scalars: Vec<Value> = (0..1_000).map(|_| json!(1)).collect();
        let mut null_after_run = scalars.clone();
        null_after_run.push(Value::Null);
        null_after_run.push(nested_json(600));
        let null_after_run = Value::Array(null_after_run);
        assert_eq!(json_to_tag(&null_after_run), Err(JsonNbtError::NestedNull));
        discard_json(null_after_run);
        let mut deep_after_run = scalars;
        deep_after_run.push(nested_json(600));
        deep_after_run.push(Value::Null);
        let deep_after_run = Value::Array(deep_after_run);
        assert_eq!(json_to_tag(&deep_after_run), Err(JsonNbtError::TooDeep));
        discard_json(deep_after_run);
        // Object entries drain in Map order the same way.
        let object = Value::Object(
            [
                ("a".to_string(), json!(1)),
                ("b".to_string(), json!(2)),
                ("c".to_string(), Value::Null),
                ("d".to_string(), nested_json(600)),
            ]
            .into_iter()
            .collect(),
        );
        assert_eq!(json_to_tag(&object), Err(JsonNbtError::NestedNull));
        discard_json(object);
        // Projection wrappers plus a container field whose own child
        // is the crossing container: 509 wrappers + fields compound +
        // outer + inner array is exactly 512, one wrapper more is 513.
        let nested_field = json!([[1]]);
        let compound = json_fields_to_compound([("k", &nested_field)], 509).unwrap();
        assert_eq!(
            compound.get(&JavaString::from("k")),
            Some(&Tag::List(vec![Tag::List(vec![Tag::Byte(1)])]))
        );
        assert_eq!(
            json_fields_to_compound([("k", &nested_field)], 510),
            Err(JsonNbtError::TooDeep)
        );
        // Tag direction: scalar run, then the defect, in a list and
        // across compound entries.
        let mut tag_run = vec![Tag::Byte(1); 1_000];
        tag_run.push(Tag::Double(f64::INFINITY.to_bits()));
        tag_run.push(nested_tag(600, Tag::Byte(1)));
        let tag_run = Tag::List(tag_run);
        assert_eq!(tag_to_json(&tag_run), Err(JsonNbtError::NonFinite));
        discard_tag(tag_run);
        let mut tag_run = vec![Tag::Byte(1); 1_000];
        tag_run.push(nested_tag(600, Tag::Byte(1)));
        tag_run.push(Tag::Double(f64::INFINITY.to_bits()));
        let tag_run = Tag::List(tag_run);
        assert_eq!(tag_to_json(&tag_run), Err(JsonNbtError::TooDeep));
        discard_tag(tag_run);
        let unpaired = JavaString(vec![0xd800]);
        let key_after_run = Tag::Compound(
            [
                (JavaString::from("a"), Tag::Byte(1)),
                (JavaString::from("b"), Tag::Byte(2)),
                (
                    unpaired.clone(),
                    Tag::Double(f64::INFINITY.to_bits()),
                ),
            ]
            .into(),
        );
        assert_eq!(tag_to_json(&key_after_run), Err(JsonNbtError::InvalidString));
        let value_after_run = Tag::Compound(
            [
                (JavaString::from("a"), Tag::Byte(1)),
                (
                    JavaString::from("b"),
                    Tag::Double(f64::INFINITY.to_bits()),
                ),
                (unpaired, Tag::Byte(1)),
            ]
            .into(),
        );
        assert_eq!(tag_to_json(&value_after_run), Err(JsonNbtError::NonFinite));
        // A scalar run at the bottom of exactly 512 containers still
        // crosses; the same run one container deeper is refused.
        let at_limit = nested_tag(511, Tag::List(vec![Tag::Byte(1); 100]));
        let json = tag_to_json(&at_limit).unwrap();
        discard_json(json);
        discard_tag(at_limit);
        let past_limit = nested_tag(512, Tag::List(vec![Tag::Byte(1); 100]));
        assert_eq!(tag_to_json(&past_limit), Err(JsonNbtError::TooDeep));
        discard_tag(past_limit);
    }

    #[test]
    fn builder_scalar_run_drain_keeps_order_keys_and_last_wins() {
        // Both builders now drain the top frame's scalar run in an
        // inner loop, stopping only at a container child, instead of
        // paying an outer-loop iteration per scalar. The saved
        // iterations are not observable, so pin what a drain can
        // break: order around a container buried in a long scalar
        // run, compound keys on both sides of it, and a projected
        // field overwritten across drained runs (scalar, then
        // container, then scalar still ends with the last one).
        let mut source: Vec<Value> = (0..1_000).map(|_| json!(1)).collect();
        source.push(json!([2]));
        source.extend((0..10).map(|_| json!(3)));
        let converted = tag(&Value::Array(source));
        let mut expected = vec![Tag::Byte(1); 1_000];
        expected.push(Tag::List(vec![Tag::Byte(2)]));
        expected.extend(vec![Tag::Byte(3); 10]);
        assert_eq!(converted, Tag::List(expected));
        let restored = tag_to_json(&converted).unwrap();
        let Value::Array(restored) = restored else {
            unreachable!("list converts to an array")
        };
        assert_eq!(restored.len(), 1_011);
        assert_eq!(restored[999], json!(1));
        assert_eq!(restored[1_000], json!([2]));
        assert_eq!(restored[1_010], json!(3));
        // Compound direction: the container entry sits mid-run in
        // Map order, so its stashed key must survive the drain stop
        // and the scalar entries after it must land under their own.
        let object = Value::Object(
            (0..1_000)
                .map(|i| {
                    let value = if i == 500 { json!([2]) } else { json!(1) };
                    (format!("k{i:04}"), value)
                })
                .collect(),
        );
        let converted = tag(&object);
        assert!(matches!(
            &converted,
            Tag::Compound(c) if c.len() == 1_000
                && c.get(&JavaString::from("k0499")) == Some(&Tag::Byte(1))
                && c.get(&JavaString::from("k0500"))
                    == Some(&Tag::List(vec![Tag::Byte(2)]))
                && c.get(&JavaString::from("k0999")) == Some(&Tag::Byte(1))
        ));
        let restored = tag_to_json(&converted).unwrap();
        assert!(matches!(
            &restored,
            Value::Object(o) if o.len() == 1_000
                && o.get("k0499") == Some(&json!(1))
                && o.get("k0500") == Some(&json!([2]))
                && o.get("k0999") == Some(&json!(1))
        ));
        // Projection: drained scalar runs on both sides of the
        // container overwrite, last write still wins.
        let keys: Vec<String> = (0..1_010).map(|i| format!("a{i:04}")).collect();
        let values: Vec<Value> = (0..1_010).map(|_| json!(1)).collect();
        let one = json!(1);
        let container = json!([2]);
        let three = json!(3);
        let mut fields: Vec<(&str, &Value)> = vec![("k", &one)];
        fields.extend(
            keys[..1_000]
                .iter()
                .map(String::as_str)
                .zip(values[..1_000].iter()),
        );
        fields.push(("k", &container));
        fields.extend(
            keys[1_000..]
                .iter()
                .map(String::as_str)
                .zip(values[1_000..].iter()),
        );
        fields.push(("k", &three));
        let compound = json_fields_to_compound(fields, 0).unwrap();
        assert_eq!(compound.len(), 1_011);
        assert_eq!(compound.get(&JavaString::from("k")), Some(&Tag::Byte(3)));
        assert_eq!(
            compound.get(&JavaString::from("a0999")),
            Some(&Tag::Byte(1))
        );
        assert_eq!(
            compound.get(&JavaString::from("a1009")),
            Some(&Tag::Byte(1))
        );
    }
}
