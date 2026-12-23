//! Java Edition NBT with lossless UTF-16 strings and 26.3 mixed-list wrappers,
//! plus the Bedrock little-endian and network little-endian encodings of the
//! same [`Tag`] tree (see `read_bedrock_named` / `read_bedrock_network`).
//!
//! Production surface (external production callers in `src/` / `crates/`):
//! `Tag`/`Compound`/`JavaString`/`CompoundExt`, `NamedTag`, `Limits`
//! (`saved`/`chunks`/`templates`/`tables`/`max_stored_bytes`), `Error`,
//! the Java/Bedrock tree readers and writers, `Cursor`/`Key`,
//! `ListElements` (`len`/`next_element`/`error`; `is_empty` is
//! `pub(crate)`, no external caller)/`read_named_streaming`, `compare_nbt`,
//! `validate_component_value`, `clone_tag`/`discard_tag`,
//! `within_depth`/`within_writer_depth`, the `bedrock_le_*` span
//! walkers, `BedrockNetworkWriter`'s packet-layer methods, and the
//! `diag`/`snbt` re-exports other crates call. Surfaces with no
//! external production caller are compile-enforced below that:
//! `pub(crate)` where only this crate (production or its tests) uses
//! them, and `Limits::network`/`Bounded`/`read_named_bounded` and
//! `Tag::insert`/`Tag::remove` `pub` only under
//! `test`/`test-support` (no production caller; the root
//! dev-dependency and this crate's own self dev-dependency enable
//! it for the tests that call them, as does horizon-world's for
//! its `#[cfg(test)]` retrogen chunk-root writers).
//! `BedrockLeWriter` is `pub(crate)` and test-only: it has no
//! production caller anywhere in the tree, and the item layer's
//! hand-rolled LE entry builder it was written to replace is
//! still live, so it is not wired output and must not be
//! reported as the single owner until that duplicate is deleted
//! and a production caller adopts it.
use std::collections::BTreeMap;

/// Java strings can contain unpaired surrogates, which Rust UTF-8 strings cannot.
#[derive(Clone, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct JavaString(pub Vec<u16>);

/// `value`'s UTF-16 units appended to `units`: an ASCII byte is its own unit, so the ids, keys
/// and names nearly every string is skip the char decoder entirely.
fn push_units(units: &mut Vec<u16>, value: &str) {
    if value.is_ascii() {
        units.extend(value.bytes().map(u16::from));
    } else {
        units.extend(value.encode_utf16());
    }
}

/// Whether `units` is [`key`](str)'s UTF-16: for an ASCII key, compared byte by byte against the
/// units instead of encoding the key first.
fn units_are(units: &[u16], key: &str) -> bool {
    if key.is_ascii() {
        units.len() == key.len()
            && units
                .iter()
                .zip(key.bytes())
                .all(|(&unit, byte)| unit == u16::from(byte))
    } else {
        units.iter().copied().eq(key.encode_utf16())
    }
}

impl From<&str> for JavaString {
    fn from(value: &str) -> Self {
        let mut units = Vec::with_capacity(value.len());
        push_units(&mut units, value);
        Self(units)
    }
}
/// Owned/borrowed `String` spellings, so compound entries built from
/// owned keys (`Tag::compound([(name, tag)])`, `map.insert(name.into(),
/// tag)`) need no `.as_str()` detour: the saved-state record model
/// being deleted keys its compounds by `String`, and its callers hand
/// those keys over owned.
impl From<String> for JavaString {
    fn from(value: String) -> Self {
        Self::from(value.as_str())
    }
}
impl From<&String> for JavaString {
    fn from(value: &String) -> Self {
        Self::from(value.as_str())
    }
}
/// Key comparison against UTF-8 text without allocating a key:
/// iterating a compound's `JavaString` keys compares as the
/// `String`-keyed record model's keys did (`key == "id"`). A key
/// holding an unpaired surrogate equals no `&str`, never a lossy one.
impl PartialEq<&str> for JavaString {
    fn eq(&self, other: &&str) -> bool {
        units_are(&self.0, other)
    }
}
impl PartialEq<str> for JavaString {
    fn eq(&self, other: &str) -> bool {
        units_are(&self.0, other)
    }
}
/// `key` in UTF-16 in a buffer kept per thread, to search a compound
/// without allocating a key every time.
fn with_key<R>(key: &str, f: impl FnOnce(&JavaString) -> R) -> R {
    thread_local! {
        static KEY: std::cell::RefCell<JavaString> = Default::default();
    }
    KEY.with_borrow_mut(|units| {
        units.0.clear();
        push_units(&mut units.0, key);
        f(units)
    })
}

impl JavaString {
    pub fn to_string(&self) -> Result<String, std::string::FromUtf16Error> {
        String::from_utf16(&self.0)
    }
    pub fn to_string_lossy(&self) -> String {
        String::from_utf16_lossy(&self.0)
    }
}
impl Tag {
    /// `String.hashCode` of a string tag (its UTF-16 units); 0 for any other.
    #[cfg_attr(not(test), allow(dead_code))] // no external production caller
    pub(crate) fn string_hash(&self) -> i32 {
        match self {
            Self::String(s) => {
                s.0.iter()
                    .fold(0i32, |h, &c| h.wrapping_mul(31).wrapping_add(i32::from(c)))
            }
            _ => 0,
        }
    }
}

pub type Compound = BTreeMap<JavaString, Tag>;

/// `&str` lookup on a [`Compound`] itself, as [`Tag::get`] offers on the
/// tag: the key is encoded into the thread-local buffer ([`with_key`]),
/// so a lookup allocates no [`JavaString`]. The saved-state layer kept
/// a local copy of this trait that allocated a UTF-16 key on every
/// lookup (and carried a `get_mut_str` no caller used); it lives on the
/// owner now, beside the map type it extends.
pub trait CompoundExt {
    fn get_str(&self, key: &str) -> Option<&Tag>;
    fn contains_str(&self, key: &str) -> bool;
}
impl CompoundExt for Compound {
    fn get_str(&self, key: &str) -> Option<&Tag> {
        with_key(key, |key| self.get(key))
    }
    fn contains_str(&self, key: &str) -> bool {
        with_key(key, |key| self.contains_key(key))
    }
}

/// Float and double variants hold their IEEE bit patterns. Java's disk output
/// canonicalizes NaNs (`DataOutputStream.writeFloat`); its network output
/// keeps their bits (Netty's `ByteBuf.writeFloat`). Loading, like vanilla's
/// valueOf factories, normalizes negative zero to positive zero.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Tag {
    End,
    Byte(i8),
    Short(i16),
    Int(i32),
    Long(i64),
    Float(u32),
    Double(u64),
    ByteArray(Vec<u8>),
    String(JavaString),
    List(Vec<Tag>),
    Compound(Compound),
    IntArray(Vec<i32>),
    LongArray(Vec<i64>),
}

impl Tag {
    pub fn id(&self) -> u8 {
        match self {
            Self::End => 0,
            Self::Byte(_) => 1,
            Self::Short(_) => 2,
            Self::Int(_) => 3,
            Self::Long(_) => 4,
            Self::Float(_) => 5,
            Self::Double(_) => 6,
            Self::ByteArray(_) => 7,
            Self::String(_) => 8,
            Self::List(_) => 9,
            Self::Compound(_) => 10,
            Self::IntArray(_) => 11,
            Self::LongArray(_) => 12,
        }
    }
    pub fn get(&self, key: &str) -> Option<&Tag> {
        match self {
            Self::Compound(map) => with_key(key, |key| map.get(key)),
            _ => None,
        }
    }
    pub fn get_mut(&mut self, key: &str) -> Option<&mut Tag> {
        match self {
            Self::Compound(map) => with_key(key, |key| map.get_mut(key)),
            _ => None,
        }
    }
    pub fn compound(entries: impl IntoIterator<Item = (impl Into<JavaString>, Tag)>) -> Self {
        Self::Compound(entries.into_iter().map(|(k, v)| (k.into(), v)).collect())
    }
    /// Numeric coercion like vanilla `getInt`/`getLong`: any numeric tag
    /// widens/truncates, non-numeric is `None` (never 0, so a corrupt field
    /// cannot silently become a valid value). The saved-state record model
    /// in the Bedrock server relied on exactly this shape; it lives on the
    /// owner tag now so that model can be deleted instead of mirrored.
    pub fn as_i64(&self) -> Option<i64> {
        match self {
            Self::Byte(v) => Some(i64::from(*v)),
            Self::Short(v) => Some(i64::from(*v)),
            Self::Int(v) => Some(i64::from(*v)),
            Self::Long(v) => Some(*v),
            Self::Float(bits) => {
                let v = f32::from_bits(*bits);
                v.is_finite().then_some(v as i64)
            }
            Self::Double(bits) => {
                let v = f64::from_bits(*bits);
                v.is_finite().then_some(v as i64)
            }
            _ => None,
        }
    }
    /// `as_i64`'s float twin; negative zero folds to positive zero, the
    /// load normalization the saved formats rely on.
    pub fn as_f64(&self) -> Option<f64> {
        let v = match self {
            Self::Float(bits) => f64::from(f32::from_bits(*bits)),
            Self::Double(bits) => f64::from_bits(*bits),
            _ => return self.as_i64().map(|v| v as f64),
        };
        Some(if v == 0.0 { 0.0 } else { v })
    }
    pub fn as_bool(&self) -> Option<bool> {
        self.as_i64().map(|v| v != 0)
    }
    pub fn as_list(&self) -> Option<&[Tag]> {
        match self {
            Self::List(v) => Some(v),
            _ => None,
        }
    }
    pub fn as_compound(&self) -> Option<&Compound> {
        match self {
            Self::Compound(v) => Some(v),
            _ => None,
        }
    }
    #[cfg_attr(not(test), allow(dead_code))] // no external production caller
    pub(crate) fn as_compound_mut(&mut self) -> Option<&mut Compound> {
        match self {
            Self::Compound(v) => Some(v),
            _ => None,
        }
    }
    #[cfg_attr(not(test), allow(dead_code))] // no external production caller
    pub(crate) fn as_list_mut(&mut self) -> Option<&mut Vec<Tag>> {
        match self {
            Self::List(v) => Some(v),
            _ => None,
        }
    }
    /// A string tag from UTF-8 text: the Bedrock/record-model spelling of
    /// `Tag::String(value.into())`, so callers need no second tag model
    /// whose strings are `String` while this owner's are [`JavaString`].
    pub fn string(value: &str) -> Self {
        Self::String(value.into())
    }
    /// A float tag from its value, negative zero folded to positive zero
    /// (the load normalization above); NaN bits are kept, as the Bedrock
    /// network writer keeps them.
    pub fn float(value: f32) -> Self {
        Self::Float(if value == 0.0 { 0 } else { value.to_bits() })
    }
    /// [`Tag::float`]'s double twin.
    pub fn double(value: f64) -> Self {
        Self::Double(if value == 0.0 { 0 } else { value.to_bits() })
    }
    /// The UTF-8 text of a string tag; `None` for any other tag and for a
    /// Java string holding an unpaired surrogate, which Bedrock UTF-8
    /// cannot carry (never lossy-decoded).
    pub fn as_string(&self) -> Option<String> {
        match self {
            Self::String(v) => v.to_string().ok(),
            _ => None,
        }
    }
    /// `as_f64`'s `f32` twin, converted straight from the tag's own value:
    /// narrowing through `f64` double-rounds a long just past an `f32`
    /// midpoint back onto it, where vanilla's `(float)` cast rounds up.
    pub fn as_f32(&self) -> Option<f32> {
        let v = match self {
            Self::Byte(v) => f32::from(*v),
            Self::Short(v) => f32::from(*v),
            Self::Int(v) => *v as f32,
            Self::Long(v) => *v as f32,
            Self::Float(bits) => f32::from_bits(*bits),
            Self::Double(bits) => f64::from_bits(*bits) as f32,
            _ => return None,
        };
        Some(if v == 0.0 { 0.0 } else { v })
    }
    /// Insert into a compound tag, returning the replaced value. A
    /// non-compound tag (or an `End` value, which no writer emits as a
    /// named value) is refused by handing `value` back unchanged.
    /// No production caller (the only external caller is
    /// horizon-world's `#[cfg(test)]` retrogen chunk-root writer);
    /// `pub` only for tests/`test-support`, `pub(crate)` otherwise,
    /// compile-enforced.
    #[cfg(any(test, feature = "test-support"))]
    pub fn insert(&mut self, key: &str, value: Tag) -> Option<Tag> {
        self.insert_impl(key, value)
    }
    #[cfg(not(any(test, feature = "test-support")))]
    #[cfg_attr(not(test), allow(dead_code))] // no external production caller
    pub(crate) fn insert(&mut self, key: &str, value: Tag) -> Option<Tag> {
        self.insert_impl(key, value)
    }
    fn insert_impl(&mut self, key: &str, value: Tag) -> Option<Tag> {
        match self {
            Self::Compound(map) if value.id() != 0 => {
                map.insert(key.into(), value)
            }
            _ => Some(value),
        }
    }
    /// `insert`'s removal twin; same test/`test-support`-only
    /// visibility, for the same reason.
    #[cfg(any(test, feature = "test-support"))]
    pub fn remove(&mut self, key: &str) -> Option<Tag> {
        self.remove_impl(key)
    }
    #[cfg(not(any(test, feature = "test-support")))]
    #[cfg_attr(not(test), allow(dead_code))] // no external production caller
    pub(crate) fn remove(&mut self, key: &str) -> Option<Tag> {
        self.remove_impl(key)
    }
    fn remove_impl(&mut self, key: &str) -> Option<Tag> {
        match self {
            Self::Compound(map) => with_key(key, |key| map.remove(key)),
            _ => None,
        }
    }
    #[cfg_attr(not(test), allow(dead_code))] // no external production caller
    pub(crate) fn contains_key(&self, key: &str) -> bool {
        self.get(key).is_some()
    }
}

/// Clone opaque NBT without recursive cloning. The frame stack is
/// bounded by nesting depth, never breadth, as [`discard_tag`]'s is:
/// children are yielded one at a time from the container they arrived
/// in and land straight in the cloned container (a list's output is
/// reserved at its exact length), instead of every child of a broad
/// list/compound first being queued as a work item, every compound
/// key being cloned into a side vector up front, and the finished
/// children then being copied again by `split_off`. The returned
/// tree retains ordinary Tag ownership and drop behavior.
pub fn clone_tag(root: &Tag) -> Tag {
    /// One open container being cloned: its children still to visit,
    /// the clone built so far, and for a compound the key whose
    /// value is being cloned.
    enum Frame<'a> {
        List(std::slice::Iter<'a, Tag>, Vec<Tag>),
        Compound(
            std::collections::btree_map::Iter<'a, JavaString, Tag>,
            Compound,
            Option<JavaString>,
        ),
    }
    /// The [`Frame`] for a non-empty container tag; `None` for a
    /// scalar or empty container, which clones in one step.
    fn frame(tag: &Tag) -> Option<Frame<'_>> {
        match tag {
            Tag::List(values) if !values.is_empty() => Some(Frame::List(
                values.iter(),
                Vec::with_capacity(values.len()),
            )),
            Tag::Compound(values) if !values.is_empty() => Some(Frame::Compound(
                values.iter(),
                Compound::new(),
                None,
            )),
            _ => None,
        }
    }
    let Some(root_frame) = frame(root) else {
        return root.clone();
    };
    let mut stack = vec![root_frame];
    // The most recently finished clone, waiting to land in the
    // frame on top of the stack (or to be returned, once no frame
    // is left).
    let mut done: Option<Tag> = None;
    while let Some(open) = stack.last_mut() {
        if let Some(value) = done.take() {
            match open {
                Frame::List(_, out) => out.push(value),
                Frame::Compound(_, out, key) => {
                    let key = key.take().expect("a value is cloned under its key");
                    out.insert(key, value);
                }
            }
            continue;
        }
        let child = match open {
            Frame::List(values, _) => values.next(),
            Frame::Compound(values, _, key) => match values.next() {
                Some((name, value)) => {
                    *key = Some(name.clone());
                    Some(value)
                }
                None => None,
            },
        };
        match child {
            Some(child) => match frame(child) {
                Some(child_frame) => stack.push(child_frame),
                None => done = Some(child.clone()),
            },
            None => {
                done = Some(match stack.pop().expect("the open frame") {
                    Frame::List(_, out) => Tag::List(out),
                    Frame::Compound(_, out, _) => Tag::Compound(out),
                });
            }
        }
    }
    done.expect("one opaque root")
}

/// Release a boundary-owned tag without recursive list/compound drops.
/// The frame stack is bounded by nesting depth, never breadth: children
/// stay in the container allocation they arrived in and are yielded one
/// at a time, instead of every child of a broad list/compound being
/// copied into a work queue (and that queue reallocating to hold them)
/// before any of them is released.
pub fn discard_tag(root: Tag) {
    enum Frame {
        List(std::vec::IntoIter<Tag>),
        Compound(std::collections::btree_map::IntoValues<JavaString, Tag>),
    }
    let mut stack = Vec::new();
    match root {
        Tag::List(values) => stack.push(Frame::List(values.into_iter())),
        Tag::Compound(values) => stack.push(Frame::Compound(values.into_values())),
        _ => return,
    }
    while let Some(frame) = stack.last_mut() {
        let next = match frame {
            Frame::List(values) => values.next(),
            Frame::Compound(values) => values.next(),
        };
        match next {
            Some(Tag::List(values)) => stack.push(Frame::List(values.into_iter())),
            Some(Tag::Compound(values)) => {
                stack.push(Frame::Compound(values.into_values()))
            }
            Some(_) => {}
            None => {
                stack.pop();
            }
        }
    }
}

/// One open container in a depth walk: its children still to visit.
/// The stack of these is bounded by the nesting depth, never by the
/// tree's breadth — a work list of every child made checking a broad
/// list (a million scalar elements at depth one) allocate a reference
/// per element before answering.
enum DepthFrame<'a> {
    List(std::slice::Iter<'a, Tag>),
    Compound(std::collections::btree_map::Values<'a, JavaString, Tag>),
}

/// Whether the containers under an initial [`DepthFrame`] stack (the
/// root container itself already on it) nest within `limit` levels,
/// the root included.
fn frames_within_depth(mut stack: Vec<DepthFrame<'_>>, limit: usize) -> bool {
    if limit == 0 {
        return false;
    }
    while let Some(frame) = stack.last_mut() {
        let next = match frame {
            DepthFrame::List(values) => values.next(),
            DepthFrame::Compound(values) => values.next(),
        };
        match next {
            Some(Tag::List(values)) => {
                if stack.len() >= limit {
                    return false;
                }
                stack.push(DepthFrame::List(values.iter()));
            }
            Some(Tag::Compound(values)) => {
                if stack.len() >= limit {
                    return false;
                }
                stack.push(DepthFrame::Compound(values.values()));
            }
            Some(_) => {}
            None => {
                stack.pop();
            }
        }
    }
    true
}

/// Whether recursive lists/compounds fit the supplied NBT container bound.
/// Scalars and primitive arrays consume no recursive nesting.
pub fn within_depth(root: &Tag, limit: usize) -> bool {
    match root {
        Tag::List(values) => {
            frames_within_depth(vec![DepthFrame::List(values.iter())], limit)
        }
        Tag::Compound(values) => {
            frames_within_depth(vec![DepthFrame::Compound(values.values())], limit)
        }
        _ => true,
    }
}

/// One open container in [`within_writer_depth`]'s walk: its children
/// still to visit, its writer depth, and for a list the element type
/// it writes as.
enum WriterDepthFrame<'a> {
    List {
        values: std::slice::Iter<'a, Tag>,
        depth: usize,
        id: u8,
    },
    Compound {
        values: std::collections::btree_map::Values<'a, JavaString, Tag>,
        depth: usize,
    },
}

/// The [`WriterDepthFrame`] for a container tag at writer `depth`;
/// `None` for a scalar, which consumes no writer level of its own.
fn writer_depth_frame<'a>(tag: &'a Tag, depth: usize) -> Option<WriterDepthFrame<'a>> {
    match tag {
        Tag::List(values) => {
            let first = values.first().map_or(0, Tag::id);
            let id = if values.iter().any(|v| v.id() != first) {
                10
            } else {
                first
            };
            Some(WriterDepthFrame::List {
                values: values.iter(),
                depth,
                id,
            })
        }
        Tag::Compound(values) => Some(WriterDepthFrame::Compound {
            values: values.values(),
            depth,
        }),
        _ => None,
    }
}

/// Whether [`write_named`] writes `root` inside the supplied NBT container bound: the same walk
/// as [`within_depth`], with the writer's own accounting. A mixed-type list writes every element
/// that is not a compound (and every one-key compound with an empty name) inside a synthetic
/// compound layer, which costs two writer levels where [`within_depth`] counts one, so a tag that
/// fits that bound can still be one the writer refuses. An `End` below the root is likewise one
/// the writer refuses at any depth (it is neither a list element nor a named value), so it
/// answers false here too; a root `End` writes as the lone `0`.
pub fn within_writer_depth(root: &Tag, limit: usize) -> bool {
    // The same iterator-stack walk as [`within_depth`] (bounded by
    // depth, not breadth), each frame carrying the container's writer
    // depth and, for a list, the element type it writes as, which is
    // what decides whether an element gets the synthetic layer.
    let Some(root_frame) = writer_depth_frame(root, 0) else {
        return true;
    };
    if limit == 0 {
        return false;
    }
    let mut stack = vec![root_frame];
    while let Some(open) = stack.last_mut() {
        let (next, depth, list_id) = match open {
            WriterDepthFrame::List { values, depth, id } => {
                (values.next(), *depth, Some(*id))
            }
            WriterDepthFrame::Compound { values, depth } => {
                (values.next(), *depth, None)
            }
        };
        let Some(value) = next else {
            stack.pop();
            continue;
        };
        if matches!(value, Tag::End) {
            return false;
        }
        let child_depth = match list_id {
            Some(10)
                if value.id() != 10
                    || matches!(value, Tag::Compound(c) if c.len() == 1 && c.contains_key(&JavaString::default())) =>
            {
                // The synthetic layer itself, then the value one level below it.
                if depth + 1 >= limit {
                    return false;
                }
                depth + 2
            }
            _ => depth + 1,
        };
        if let Some(child) = writer_depth_frame(value, child_depth) {
            if child_depth >= limit {
                return false;
            }
            stack.push(child);
        }
    }
    true
}

/// Whether a compound's container nesting fits `limit` levels, itself
/// included, on [`within_depth`]'s iterator-stack walk.
fn compound_within_depth(compound: &Compound, limit: usize) -> bool {
    frames_within_depth(vec![DepthFrame::Compound(compound.values())], limit)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NamedTag {
    pub name: JavaString,
    pub tag: Tag,
}

impl NamedTag {
    pub fn new(name: &str, tag: Tag) -> Self {
        Self {
            name: name.into(),
            tag,
        }
    }
}

/// The most tags a saved file may hold: 4M nodes, four times the default cap that chunks
/// with a few thousand full containers already pass, and a tree of at most roughly 128 MiB
/// of [`Tag`]s. An element can take one byte of the file (an empty compound in a list) and
/// deflate to a thousandth of that, while its [`Tag`] takes 32 bytes: at the old 2^25 cap a
/// crafted chunk asked for about a gigabyte and the process aborted.
pub(crate) const MAX_SAVED_NODES: usize = 1 << 22;
/// The most tags a structure template may hold. Big mod templates (YUNG's monument start,
/// 115x64x126 blocks) legitimately hold millions of tags, past `MAX_SAVED_NODES`; they are
/// installed mod files, read by the streaming template reader, not world chunks.
pub(crate) const MAX_TEMPLATE_NODES: usize = 1 << 25;
/// Most list slots reserved before the elements are read.
const LIST_PREALLOCATION: usize = 1 << 12;

#[derive(Clone, Copy, Debug)]
pub struct Limits {
    pub max_bytes: usize,
    pub max_nodes: usize,
    pub max_depth: usize,
}
impl Default for Limits {
    fn default() -> Self {
        Self {
            max_bytes: 64 * 1024 * 1024,
            max_nodes: 1_000_000,
            max_depth: 512,
        }
    }
}
impl Limits {
    /// Vanilla's bounded network NBT policy (`NbtAccounter.defaultQuota()`), read with
    /// `read_network_accounted` under `NETWORK_NBT_QUOTA`. That quota is vanilla's bound;
    /// neither cap here refuses a tag within it. A tag takes at most 1.5 input bytes per
    /// accounted byte (a modified UTF-8 char takes up to three and is charged two; every other
    /// input byte is charged at least one), and every tag is charged at least 8 bytes.
    #[cfg(any(test, feature = "test-support"))]
    pub const fn network() -> Self {
        Self::network_inner()
    }
    #[cfg(not(any(test, feature = "test-support")))]
    pub(crate) const fn network() -> Self {
        Self::network_inner()
    }
    const fn network_inner() -> Self {
        Self {
            max_bytes: NETWORK_NBT_QUOTA as usize / 2 * 3,
            max_nodes: NETWORK_NBT_QUOTA as usize / 8,
            max_depth: 512,
        }
    }

    /// Vanilla's trusted network NBT policy (`NbtAccounter.unlimitedHeap()`:
    /// quota `Long.MAX_VALUE`, depth 512): no heap, byte or node cap, so a
    /// field is bounded only by the bytes actually received (the connection's
    /// frame limits) and the reader's retained-heap charge. Depth stays 512,
    /// exactly as vanilla keeps it for unlimited accounter.
    #[cfg_attr(not(test), allow(dead_code))] // no external production caller
    pub(crate) const fn network_trusted() -> Self {
        Self {
            max_bytes: usize::MAX,
            max_nodes: usize::MAX,
            max_depth: 512,
        }
    }

    /// The prepared per-state block tables (`cached-collision.nbt`,
    /// `block-properties.nbt`, ...): trusted files with a row per block
    /// state, which content mods' states grow past the default caps
    /// (vanilla's 35,723 states fill about a tenth of these; ATM10's ported
    /// mods, 193,762 states, about half).
    pub fn tables() -> Self {
        Self {
            max_bytes: 1 << 30,
            max_nodes: 128_000_000,
            max_depth: 512,
        }
    }

    /// Chunks, entities, POI and the world's `.dat` files: vanilla reads and
    /// writes them with `NbtAccounter.unlimitedHeap()` (`NbtIo.read`), so a
    /// chunk past the default node cap (a few thousand full containers) still
    /// loads. The byte cap is the launcher's level.dat cap (32 MiB): real
    /// `.dat` files are kilobytes, a full-height chunk's sections are well
    /// under a megabyte decoded, and even an entity- or block-entity-dense
    /// chunk (tens of thousands of entries at tens of tags each) stays far
    /// inside both caps. Past them, `MAX_SAVED_NODES` bounds what the tree
    /// takes in memory, so a crafted chunk that expands ~1000:1 is refused
    /// after a bounded allocation instead of exhausting the process.
    pub fn saved() -> Self {
        Self {
            max_bytes: 32 << 20,
            max_nodes: MAX_SAVED_NODES,
            max_depth: 512,
        }
    }

    /// Chunk records an eager world upgrade reads and writes again: vanilla's `RegionFileStorage` reads
    /// them with `NbtAccounter.unlimitedHeap()`, and a world can hold a chunk well past [`Limits::saved`]'s
    /// 32 MiB (seen: 147 MB unpacked, an oversized `c.X.Z.mcc` record) that opens in vanilla. These are the
    /// server's own world files, not network or mod input: 1 GiB of decoded bytes and 2^27 tags bound what
    /// a damaged or crafted record takes in memory.
    pub fn chunks() -> Self {
        Self {
            max_bytes: 1 << 30,
            max_nodes: 1 << 27,
            max_depth: 512,
        }
    }

    /// Structure templates (`structure/*.nbt`): vanilla reads them with
    /// `NbtAccounter.unlimitedHeap()` (TemplateSource.readStructure), and
    /// mods ship templates past the default node cap (YUNG's Better Ocean
    /// Monuments' start piece, 115x64x126 blocks, holds millions of tags).
    /// `MAX_TEMPLATE_NODES` is far past those and bounds the memory of the tree.
    pub fn templates() -> Self {
        Self {
            max_bytes: 1 << 28,
            max_nodes: MAX_TEMPLATE_NODES,
            max_depth: 512,
        }
    }

    /// The largest stored (still compressed) size a file can have whose
    /// decoded form fits [`Limits::max_bytes`]: gzip expands incompressible
    /// data by one stored-block header (5 bytes) per 65535 bytes plus its
    /// 18-byte header and trailer, so a writer that caps the decoded bytes
    /// can legitimately store a few KiB past the decoded cap. Readers that
    /// bound the file read itself use this, keeping the read bounded while
    /// never refusing a file the matching writer produced; the decoded cap
    /// still applies to the inflated bytes.
    pub fn max_stored_bytes(&self) -> usize {
        // Saturating: the trusted limits carry `usize::MAX` decoded bytes,
        // and their stored bound is that same unbounded cap, not a wrap.
        self.max_bytes
            .saturating_add(self.max_bytes.div_ceil(65535).saturating_mul(5))
            .saturating_add(1024)
    }
}

/// A compound entry that `read_named_bounded` reads under a budget of its own, without
/// changing the limits of the rest of the file: the entry keyed `key` directly inside a
/// compound reached from the root by one of the key paths in `parents`.
/// No production caller; `pub` only for tests/`test-support` (this
/// crate's integration tests), `pub(crate)` otherwise,
/// compile-enforced.
#[cfg(any(test, feature = "test-support"))]
#[derive(Clone, Copy, Debug)]
pub struct Bounded {
    /// The key paths from the root to each compound that holds the entry, at most
    /// `MAX_BOUNDED_PARENTS`. `&["a", "b"]` is the root's `a`, then its `b`.
    pub parents: &'static [&'static [&'static str]],
    /// The entry's key.
    pub key: &'static str,
    /// The most bytes its payload may take.
    pub max_bytes: usize,
    /// The most compound and list levels its payload may hold, itself included.
    pub max_depth: usize,
}

/// Production declaration of `Bounded` (see the `test-support` twin
/// above for the full contract).
#[cfg(not(any(test, feature = "test-support")))]
#[derive(Clone, Copy, Debug)]
pub(crate) struct Bounded {
    pub parents: &'static [&'static [&'static str]],
    pub key: &'static str,
    pub max_bytes: usize,
    pub max_depth: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Error {
    pub offset: usize,
    pub reason: &'static str,
}
impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "NBT at byte {}: {}", self.offset, self.reason)
    }
}
impl std::error::Error for Error {}

/// Hands a streamed list's elements to the caller one at a time (see
/// [`read_named_streaming`]).
type Visit<'s> = &'s mut dyn FnMut(&mut ListElements<'_, '_, '_>) -> Result<(), Error>;

struct Reader<'a, 's> {
    bytes: &'a [u8],
    offset: usize,
    limits: Limits,
    nodes: usize,
    heap: Option<(u64, u64)>,
    /// Lists with this key in the root compound or in a compound directly
    /// under it are streamed to the visitor instead of kept.
    stream: Option<(&'s str, Visit<'s>)>,
    /// Entries read under their own budget (see [`read_named_bounded`]).
    bounded: Option<Bounded>,
    /// Inside a bounded entry, where a repeated key is an error.
    strict: bool,
    /// The [`Bounded::parents`] paths (one bit each) that lead to the compound about to be
    /// read, at its depth.
    entering: u32,
    /// Bounded entries left out.
    rejected: usize,
}
impl<'a> Reader<'a, '_> {
    // Vanilla 26.3 NbtAccounter.accountBytes; disabled for existing disk readers.
    fn charge(&mut self, bytes: u64) -> Result<(), Error> {
        if let Some((used, quota)) = self.heap {
            let next = used
                .checked_add(bytes)
                .filter(|&n| n <= quota)
                .ok_or_else(|| self.error("heap quota exceeded"))?;
            self.heap = Some((next, quota));
        }
        Ok(())
    }
    fn error(&self, reason: &'static str) -> Error {
        Error {
            offset: self.offset,
            reason,
        }
    }
    fn take(&mut self, len: usize) -> Result<&'a [u8], Error> {
        let end = self
            .offset
            .checked_add(len)
            .ok_or_else(|| self.error("length overflow"))?;
        if end > self.limits.max_bytes {
            return Err(self.error("byte limit exceeded"));
        }
        let value = self
            .bytes
            .get(self.offset..end)
            .ok_or_else(|| self.error("truncated input"))?;
        self.offset = end;
        Ok(value)
    }
    fn number<const N: usize>(&mut self) -> Result<[u8; N], Error> {
        Ok(self.take(N)?.try_into().unwrap())
    }
    fn byte(&mut self) -> Result<u8, Error> {
        Ok(self.take(1)?[0])
    }
    fn count(&mut self, element_bytes: usize) -> Result<usize, Error> {
        let count = i32::from_be_bytes(self.number()?);
        if count < 0 {
            return Err(self.error("negative collection length"));
        }
        let count = count as usize;
        let size = count
            .checked_mul(element_bytes)
            .ok_or_else(|| self.error("length overflow"))?;
        if size > self.bytes.len().saturating_sub(self.offset)
            || size > self.limits.max_bytes.saturating_sub(self.offset)
        {
            return Err(self.error("collection exceeds available bytes"));
        }
        Ok(count)
    }
    fn string(&mut self) -> Result<JavaString, Error> {
        let len = u16::from_be_bytes(self.number()?) as usize;
        let bytes = self.take(len)?;
        modified_utf8(bytes).ok_or_else(|| self.error("invalid Java modified UTF-8"))
    }
    /// `StringTag.skipString`: vanilla skips a file root's name unread, so a
    /// name that isn't modified UTF-8 is read as empty rather than refused.
    fn root_name(&mut self) -> Result<JavaString, Error> {
        let len = u16::from_be_bytes(self.number()?) as usize;
        Ok(modified_utf8(self.take(len)?).unwrap_or_default())
    }
    fn entry(&mut self, id: u8, depth: usize) -> Result<(), Error> {
        if self.nodes >= self.limits.max_nodes {
            return Err(self.error("node limit exceeded"));
        }
        self.nodes += 1;
        if matches!(id, 9 | 10) && depth >= self.limits.max_depth {
            return Err(self.error("depth limit exceeded"));
        }
        self.charge(match id {
            0 => 8,
            1 => 9,
            2 => 10,
            3 | 5 => 12,
            4 | 6 => 16,
            7 | 11 | 12 => 24,
            8 | 9 => 36,
            10 => 48,
            _ => 0,
        })?;
        Ok(())
    }
    fn list_header(&mut self) -> Result<(u8, usize), Error> {
        let element_id = self.byte()?;
        let len = self.count(0)?;
        // An element type past LongArray is malformed even when the list is
        // empty; End is only the empty form.
        if element_id > 12 || (len > 0 && element_id == 0) {
            return Err(self.error("invalid list element type"));
        }
        if len > self.limits.max_nodes.saturating_sub(self.nodes) {
            return Err(self.error("node limit exceeded"));
        }
        self.list_fits(element_id, len)?;
        Ok((element_id, len))
    }
    fn payload(&mut self, id: u8, depth: usize) -> Result<Tag, Error> {
        self.entry(id, depth)?;
        match id {
            9 => self.list_payload(depth),
            10 => self.compound_payload(depth),
            _ => self.scalar_payload(id),
        }
    }
    // Scalar temporaries must not occupy every recursive container frame.
    fn scalar_payload(&mut self, id: u8) -> Result<Tag, Error> {
        Ok(match id {
            0 => Tag::End,
            1 => Tag::Byte(self.byte()? as i8),
            2 => Tag::Short(i16::from_be_bytes(self.number()?)),
            3 => Tag::Int(i32::from_be_bytes(self.number()?)),
            4 => Tag::Long(i64::from_be_bytes(self.number()?)),
            5 => {
                let bits = u32::from_be_bytes(self.number()?);
                Tag::Float(if f32::from_bits(bits) == 0.0 { 0 } else { bits })
            }
            6 => {
                let bits = u64::from_be_bytes(self.number()?);
                Tag::Double(if f64::from_bits(bits) == 0.0 { 0 } else { bits })
            }
            7 => {
                let len = self.count(1)?;
                self.charge(len as u64)?;
                Tag::ByteArray(self.take(len)?.to_vec())
            }
            8 => {
                let value = self.string()?;
                self.charge(2 * value.0.len() as u64)?;
                Tag::String(value)
            }

            // `count` already proved the whole fixed-width body fits
            // the input and the byte limit, so it is taken in one
            // slice and decoded by exact chunks instead of a
            // bounds-checked `number` per element (heightmap long
            // arrays are the chunk-load hot case).
            11 => {
                let len = self.count(4)?;
                self.charge(4 * len as u64)?;
                let body = self.take(len * 4)?;
                Tag::IntArray(
                    body.chunks_exact(4)
                        .map(|c| i32::from_be_bytes(c.try_into().unwrap()))
                        .collect(),
                )
            }
            12 => {
                let len = self.count(8)?;
                self.charge(8 * len as u64)?;
                let body = self.take(len * 8)?;
                Tag::LongArray(
                    body.chunks_exact(8)
                        .map(|c| i64::from_be_bytes(c.try_into().unwrap()))
                        .collect(),
                )
            }
            _ => return Err(self.error("unknown tag type")),
        })
    }
    fn list_payload(&mut self, depth: usize) -> Result<Tag, Error> {
        let (element_id, len) = self.list_header()?;
        self.charge(4 * len as u64)?;
        if let Some(values) = self.scalar_list(element_id, len)? {
            return Ok(Tag::List(values));
        }
        // The declared length is only checked against the budget, so nested lists could each
        // reserve all of it before reading an element: reserve a bounded share and let the
        // vector grow with the elements actually read.
        let mut values = Vec::with_capacity(len.min(LIST_PREALLOCATION));
        for _ in 0..len {
            let mut value = self.payload(element_id, depth + 1)?;
            if let Tag::Compound(map) = &mut value
                && map.len() == 1
                && map.contains_key(&JavaString::default())
            {
                value = map.remove(&JavaString::default()).unwrap();
            }
            values.push(value);
        }
        Ok(Tag::List(values))
    }
    /// A fixed-width scalar list (`Byte`..=`Double`) decoded from one
    /// body slice, instead of an `entry`/`payload`/`take` round per
    /// element. `list_header` already proved the node budget holds
    /// every element and `list_fits` that the whole body is present
    /// inside the byte limit, so the output reserves its exact
    /// length and decoding cannot fail part-way; the heap charge is
    /// the per-element charges summed, taken only when the quota
    /// holds them all. `None` — a non-scalar element type, or a
    /// quota that runs out inside the list — leaves the reader
    /// untouched for the per-element loop, so its error offset and
    /// reason stay exactly where that loop reports them.
    fn scalar_list(&mut self, element_id: u8, len: usize) -> Result<Option<Vec<Tag>>, Error> {
        let (width, charge) = match element_id {
            1 => (1, 9),
            2 => (2, 10),
            3 | 5 => (4, 12),
            4 | 6 => (8, 16),
            _ => return Ok(None),
        };
        if let Some((used, quota)) = self.heap
            && used.saturating_add(charge * len as u64) > quota
        {
            return Ok(None);
        }
        self.charge(charge * len as u64)?;
        self.nodes += len;
        let body = self.take(len * width)?;
        Ok(Some(match element_id {
            1 => body.iter().map(|&b| Tag::Byte(b as i8)).collect(),
            2 => body
                .chunks_exact(2)
                .map(|c| Tag::Short(i16::from_be_bytes(c.try_into().unwrap())))
                .collect(),
            3 => body
                .chunks_exact(4)
                .map(|c| Tag::Int(i32::from_be_bytes(c.try_into().unwrap())))
                .collect(),
            4 => body
                .chunks_exact(8)
                .map(|c| Tag::Long(i64::from_be_bytes(c.try_into().unwrap())))
                .collect(),
            5 => body
                .chunks_exact(4)
                .map(|c| {
                    let bits = u32::from_be_bytes(c.try_into().unwrap());
                    Tag::Float(if f32::from_bits(bits) == 0.0 { 0 } else { bits })
                })
                .collect(),
            _ => body
                .chunks_exact(8)
                .map(|c| {
                    let bits = u64::from_be_bytes(c.try_into().unwrap());
                    Tag::Double(if f64::from_bits(bits) == 0.0 { 0 } else { bits })
                })
                .collect(),
        }))
    }
    fn compound_payload(&mut self, depth: usize) -> Result<Tag, Error> {
        let paths = std::mem::take(&mut self.entering);
        let parent = self.holds_bounded(paths, depth);
        let mut map = Compound::new();
        loop {
            let id = self.byte()?;
            if id == 0 {
                break;
            }
            let name = self.string()?;
            self.charge(28 + 2 * name.0.len() as u64)?;
            if self.strict && map.contains_key(&name) {
                return Err(self.error("duplicate key"));
            }
            let value = if id == 9 && depth <= 1 && self.streams(&name) {
                self.stream_list(depth + 1)?
            } else if parent && !self.strict && self.bounds(&name) {
                match self.bounded_payload(id, depth + 1)? {
                    Some(value) => value,
                    None => {
                        // Java keeps the last duplicate, so a rejected
                        // bounded entry is left out even when an earlier
                        // entry with the same key was accepted: that
                        // earlier value must not survive in its place.
                        let _ = map.remove(&name);
                        continue;
                    }
                }
            } else {
                self.entering = if id == 10 && !self.strict {
                    self.descend(paths, depth, &name)
                } else {
                    0
                };
                self.payload(id, depth + 1)?
            };
            // Java maps retain the last duplicate key and charge new entries only.
            if map.insert(name, value).is_none() {
                self.charge(36)?;
            }
        }
        Ok(Tag::Compound(map))
    }
    fn bounds(&self, name: &JavaString) -> bool {
        self.bounded.is_some_and(|b| is_key(name, b.key))
    }
    /// The `paths` that end at the compound at `depth`, so its [`Bounded::key`] is bounded.
    fn holds_bounded(&self, paths: u32, depth: usize) -> bool {
        self.parent_paths(paths)
            .any(|(_, path)| path.len() == depth)
    }
    /// The `paths` that lead on from the compound at `depth` through its child `name`.
    fn descend(&self, paths: u32, depth: usize, name: &JavaString) -> u32 {
        self.parent_paths(paths)
            .filter(|(_, path)| path.get(depth).is_some_and(|key| is_key(name, key)))
            .fold(0, |next, (i, _)| next | 1 << i)
    }
    /// The [`Bounded::parents`] paths whose bits are set in `paths`, with their indices.
    fn parent_paths(&self, paths: u32) -> impl Iterator<Item = (usize, &'static [&'static str])> {
        let parents = self.bounded.map_or(&[][..], |b| b.parents);
        let parents = &parents[..parents.len().min(MAX_BOUNDED_PARENTS)];
        (0..parents.len())
            .filter(move |i| paths & (1 << i) != 0)
            .map(move |i| (i, parents[i]))
    }
    /// Whether `len` elements of type `element_id` can fit in what is left of the input and of
    /// the byte limit, each taking at least its type's smallest payload.
    fn list_fits(&self, element_id: u8, len: usize) -> Result<(), Error> {
        let least = match element_id {
            1 | 10 => 1,
            2 | 8 => 2,
            3 | 5 | 7 | 11 | 12 => 4,
            4 | 6 => 8,
            9 => 5,
            _ => 0,
        };
        let needs = len.saturating_mul(least);
        if needs > self.bytes.len().saturating_sub(self.offset) {
            return Err(self.error("truncated list"));
        }
        if needs > self.limits.max_bytes.saturating_sub(self.offset) {
            return Err(self.error("byte limit exceeded"));
        }
        Ok(())
    }
    /// A bounded entry's payload, or `None` when it passes its budget or repeats a key: it is
    /// then read past without being built, under the file's own limits, so input the plain
    /// reader refuses is still refused.
    fn bounded_payload(&mut self, id: u8, depth: usize) -> Result<Option<Tag>, Error> {
        let bounded = self.bounded.expect("bounds() checked it");
        let (start, nodes, outer) = (self.offset, self.nodes, self.limits);
        self.limits.max_bytes = outer.max_bytes.min(start.saturating_add(bounded.max_bytes));
        self.limits.max_depth = outer.max_depth.min(depth.saturating_add(bounded.max_depth));
        self.strict = true;
        let read = self.payload(id, depth);
        (self.limits, self.strict) = (outer, false);
        if let Ok(tag) = read {
            return Ok(Some(tag));
        }
        (self.offset, self.nodes) = (start, nodes);
        self.skip(id, depth)?;
        self.rejected += 1;
        Ok(None)
    }
    /// Reads past a payload without building it, with the checks [`Self::payload`] makes.
    fn skip(&mut self, id: u8, depth: usize) -> Result<(), Error> {
        if self.nodes >= self.limits.max_nodes {
            return Err(self.error("node limit exceeded"));
        }
        self.nodes += 1;
        if matches!(id, 9 | 10) && depth >= self.limits.max_depth {
            return Err(self.error("depth limit exceeded"));
        }
        match id {
            0 => {}
            1 => drop(self.take(1)?),
            2 => drop(self.take(2)?),
            3 | 5 => drop(self.take(4)?),
            4 | 6 => drop(self.take(8)?),
            7 | 11 | 12 => {
                let width = match id {
                    7 => 1,
                    11 => 4,
                    _ => 8,
                };
                let len = self.count(width)?;
                self.take(len * width)?;
            }
            8 => drop(self.string()?),
            9 => {
                // The plain reader's header, node budget included, so a
                // bounded entry the plain read refused at its header is
                // refused at the same header here, not element by element.
                let (element_id, len) = self.list_header()?;
                for _ in 0..len {
                    self.skip(element_id, depth + 1)?;
                }
            }
            10 => loop {
                let id = self.byte()?;
                if id == 0 {
                    break;
                }
                self.string()?;
                self.skip(id, depth + 1)?;
            },
            _ => return Err(self.error("unknown tag type")),
        }
        Ok(())
    }
    fn streams(&self, name: &JavaString) -> bool {
        self.stream
            .as_ref()
            .is_some_and(|(key, _)| units_are(&name.0, key))
    }
    /// A list's payload handed to the visitor element by element; the tree
    /// keeps it empty. Elements the visitor leaves are read and dropped.
    fn stream_list(&mut self, depth: usize) -> Result<Tag, Error> {
        if self.nodes >= self.limits.max_nodes {
            return Err(self.error("node limit exceeded"));
        }
        self.nodes += 1;
        if depth >= self.limits.max_depth {
            return Err(self.error("depth limit exceeded"));
        }
        // The plain reader's header, so a list whose elements cannot fit
        // the input, the byte limit or the node budget is refused before
        // the visitor runs, exactly as `read_named` refuses it.
        let (element_id, len) = self.list_header()?;
        let (key, visit) = self.stream.take().expect("streams() checked the visitor");
        let mut elements = ListElements {
            reader: self,
            element_id,
            depth: depth + 1,
            len,
            left: len,
            failed: None,
        };
        let rest = visit(&mut elements).and_then(|()| {
            while elements.next_element()?.is_some() {}
            Ok(())
        });
        self.stream = Some((key, visit));
        rest.map(|()| Tag::List(Vec::new()))
    }
}

/// The elements of a list [`read_named_streaming`] streams, read one at a
/// time.
pub struct ListElements<'r, 'a, 's> {
    reader: &'r mut Reader<'a, 's>,
    element_id: u8,
    depth: usize,
    len: usize,
    left: usize,
    /// The first element read that failed, if any: it poisons the
    /// stream (see [`ListElements::next_element`]).
    failed: Option<Error>,
}
impl ListElements<'_, '_, '_> {
    /// The list's length, as its header gives it.
    pub fn len(&self) -> usize {
        self.len
    }
    /// No external production caller (the streaming visitor reads
    /// `len`/`next_element`/`error`); `pub(crate)`, compile-enforced.
    #[cfg_attr(not(test), allow(dead_code))] // no external production caller
    pub(crate) fn is_empty(&self) -> bool {
        self.len == 0
    }
    /// The next element, unwrapped as [`read_named`] unwraps mixed-list
    /// elements; `None` past the last. A failed element poisons the
    /// stream: every later call returns that same error instead of
    /// reinterpreting the failed element's bytes as the next element
    /// (or, past the last element, reporting a clean end), so a
    /// visitor that swallows the error cannot turn a malformed list
    /// into a successful [`read_named_streaming`] when the elements
    /// it left are drained.
    pub fn next_element(&mut self) -> Result<Option<Tag>, Error> {
        if let Some(error) = &self.failed {
            return Err(error.clone());
        }
        if self.left == 0 {
            return Ok(None);
        }
        self.left -= 1;
        let mut value = match self.reader.payload(self.element_id, self.depth) {
            Ok(value) => value,
            Err(error) => {
                self.failed = Some(error.clone());
                return Err(error);
            }
        };
        if let Tag::Compound(map) = &mut value
            && map.len() == 1
            && map.contains_key(&JavaString::default())
        {
            value = map.remove(&JavaString::default()).unwrap();
        }
        Ok(Some(value))
    }
    /// An error at the current position in the input.
    pub fn error(&self, reason: &'static str) -> Error {
        self.reader.error(reason)
    }
}

fn is_key(name: &JavaString, key: &str) -> bool {
    units_are(&name.0, key)
}

/// `DataInput.readUTF`'s decoding, accepting its overlong sequences; `None`
/// for bytes that aren't modified UTF-8.
fn modified_utf8(bytes: &[u8]) -> Option<JavaString> {
    if bytes.is_ascii() {
        return Some(JavaString(bytes.iter().map(|&b| u16::from(b)).collect()));
    }
    let len = bytes.len();
    let mut units = Vec::with_capacity(len);
    let mut i = 0;
    while i < bytes.len() {
        let b = bytes[i];
        let (unit, size) = match b {
            0..=127 => (u16::from(b), 1),
            192..=223 if i + 1 < len && bytes[i + 1] & 0xc0 == 0x80 => {
                ((u16::from(b & 31) << 6) | u16::from(bytes[i + 1] & 63), 2)
            }
            224..=239
                if i + 2 < len && bytes[i + 1] & 0xc0 == 0x80 && bytes[i + 2] & 0xc0 == 0x80 =>
            {
                (
                    (u16::from(b & 15) << 12)
                        | (u16::from(bytes[i + 1] & 63) << 6)
                        | u16::from(bytes[i + 2] & 63),
                    3,
                )
            }
            _ => return None,
        };
        // Match DataInput.readUTF, including accepted overlong sequences.
        units.push(unit);
        i += size;
    }
    Some(JavaString(units))
}

/// Read a file root (type, modified-UTF name, payload), returning bytes consumed.
pub fn read_named(bytes: &[u8], limits: Limits) -> Result<(NamedTag, usize), Error> {
    let mut reader = Reader {
        bytes,
        offset: 0,
        limits,
        nodes: 0,
        heap: None,
        stream: None,
        bounded: None,
        strict: false,
        entering: 0,
        rejected: 0,
    };
    let id = reader.byte()?;
    let name = if id == 0 {
        JavaString::default()
    } else {
        reader.root_name()?
    };
    let tag = reader.payload(id, 0)?;
    Ok((NamedTag { name, tag }, reader.offset))
}

/// [`read_named`], except that the entry keyed `bounded.key` in each of the compounds
/// `bounded.parents` names is read under that budget and may repeat no key inside it. An
/// entry that passes its budget or repeats a key is read past without being built and left
/// out of its compound; the third value counts those. The rest of the file reads as
/// [`read_named`] reads it. No production caller; `pub` only for
/// tests/`test-support`, `pub(crate)` otherwise, compile-enforced.
/// The most `Bounded::parents` paths; later ones are ignored.
pub(crate) const MAX_BOUNDED_PARENTS: usize = 31;

#[cfg(any(test, feature = "test-support"))]
pub fn read_named_bounded(
    bytes: &[u8],
    limits: Limits,
    bounded: Bounded,
) -> Result<(NamedTag, usize, usize), Error> {
    read_named_bounded_impl(bytes, limits, bounded)
}
#[cfg(not(any(test, feature = "test-support")))]
pub(crate) fn read_named_bounded(
    bytes: &[u8],
    limits: Limits,
    bounded: Bounded,
) -> Result<(NamedTag, usize, usize), Error> {
    read_named_bounded_impl(bytes, limits, bounded)
}
fn read_named_bounded_impl(
    bytes: &[u8],
    limits: Limits,
    bounded: Bounded,
) -> Result<(NamedTag, usize, usize), Error> {
    let mut reader = Reader {
        bytes,
        offset: 0,
        limits,
        nodes: 0,
        heap: None,
        stream: None,
        bounded: Some(bounded),
        strict: false,
        entering: (1u32 << bounded.parents.len().min(MAX_BOUNDED_PARENTS)) - 1,
        rejected: 0,
    };
    let id = reader.byte()?;
    let name = if id == 0 {
        JavaString::default()
    } else {
        reader.root_name()?
    };
    if id != 10 {
        // The parent paths are key paths through compounds from the
        // root compound; a non-compound root (say a list of compounds)
        // has no such compound, so its element compounds must not
        // inherit the paths by depth alone.
        reader.entering = 0;
    }
    let tag = reader.payload(id, 0)?;
    Ok((NamedTag { name, tag }, reader.offset, reader.rejected))
}

/// [`read_named`], except that lists keyed `key` in the root compound or in
/// a compound directly under it are not kept: `visit` reads each one's
/// elements as they come, and the tree holds it as an empty list. Per-state
/// tables check hundreds of thousands of state identities this way without
/// holding them as a tree (crate::registry::BlockTableFile).
pub fn read_named_streaming(
    bytes: &[u8],
    limits: Limits,
    key: &str,
    visit: &mut dyn FnMut(&mut ListElements<'_, '_, '_>) -> Result<(), Error>,
) -> Result<(NamedTag, usize), Error> {
    let mut reader = Reader {
        bytes,
        offset: 0,
        limits,
        nodes: 0,
        heap: None,
        stream: Some((key, visit)),
        bounded: None,
        strict: false,
        entering: 0,
        rejected: 0,
    };
    let id = reader.byte()?;
    let name = if id == 0 {
        JavaString::default()
    } else {
        reader.root_name()?
    };
    if id != 10 {
        // Only the root compound and compounds directly under it
        // stream; a compound inside a root list sits at the same
        // depth as the latter but is neither, so it reads plainly.
        reader.stream = None;
    }
    let tag = reader.payload(id, 0)?;
    Ok((NamedTag { name, tag }, reader.offset))
}

/// Read a network root (type and payload, without the file name field).
pub fn read_network(bytes: &[u8], limits: Limits) -> Result<(Tag, usize), Error> {
    read_network_heap(bytes, limits, None)
}

/// [`read_network`] under an `NbtAccounter` heap quota of `quota` accounted bytes (vanilla's
/// `NbtAccounter.accountBytes` charges, not encoded bytes): `FriendlyByteBuf.readNbt` with
/// `new NbtAccounter(quota, ..)`. A tag charged past it is refused.
pub(crate) fn read_network_accounted(
    bytes: &[u8],
    limits: Limits,
    quota: u64,
) -> Result<(Tag, usize), Error> {
    read_network_heap(bytes, limits, Some((0, quota)))
}

/// `NbtIo.readAnyTag`, charging `heap` as its `NbtAccounter` does when it is set.
fn read_network_heap(
    bytes: &[u8],
    limits: Limits,
    heap: Option<(u64, u64)>,
) -> Result<(Tag, usize), Error> {
    let mut reader = Reader {
        bytes,
        offset: 0,
        limits,
        nodes: 0,
        heap,
        stream: None,
        bounded: None,
        strict: false,
        entering: 0,
        rejected: 0,
    };
    read_network_with_reader(&mut reader)
}

fn read_network_with_reader(reader: &mut Reader<'_, '_>) -> Result<(Tag, usize), Error> {
    let id = reader.byte()?;
    // NbtIo.readAnyTag returns End directly without loading its payload,
    // so it takes no heap charge; it is still one node, as the writer,
    // the named reader and the Bedrock readers count it, so
    // `max_nodes: 0` refuses every root, End included.
    let tag = if id == 0 {
        if reader.nodes >= reader.limits.max_nodes {
            return Err(reader.error("node limit exceeded"));
        }
        reader.nodes += 1;
        Tag::End
    } else {
        reader.payload(id, 0)?
    };
    Ok((tag, reader.offset))
}

/// A list's first element type and whether any element differs from
/// it, in one pass: both writers used to scan a list twice before
/// writing it (once for an `End`, once for a differing type) and a
/// third time to write the elements, so a broad homogeneous list —
/// the common chunk/entity shape — paid two full pre-scans. An
/// `End` anywhere is the error, returned the moment it is seen, so
/// it still wins over a type difference earlier in the list exactly
/// as the separate first scan reported it; the caller decides what
/// a differing type means (Java wraps, Bedrock refuses) only after
/// this scan completes, so a later `End` wins there too.
fn scan_list(values: &[Tag]) -> Result<(u8, bool), &'static str> {
    let first = values.first().map_or(0, Tag::id);
    let mut mixed = false;
    for value in values {
        let id = value.id();
        if id == 0 {
            return Err("End cannot be a list element");
        }
        mixed |= id != first;
    }
    Ok((first, mixed))
}

struct Writer<'a> {
    bytes: &'a mut Vec<u8>,
    start: usize,
    max_len: usize,
    max_nodes: usize,
    max_depth: usize,
    nodes: usize,
    /// `NbtIo.StringFallbackDataOutput`, the disk writer's: a string too long
    /// for modified UTF-8 is written empty and the rest of the tree goes on.
    /// shortcut: vanilla also logs "Failed to write NBT String"; this crate has no logger.
    empty_long_strings: bool,
    /// `DataOutputStream.writeFloat`/`writeDouble` (`floatToIntBits`): a NaN
    /// is written as the canonical one. The network writer keeps its bits.
    canonical_nan: bool,
}
impl Writer<'_> {
    fn root(&mut self, name: Option<&JavaString>, tag: &Tag) -> Result<(), Error> {
        let id = tag.id();
        self.put(&[id])?;
        if id != 0
            && let Some(name) = name
        {
            self.string(name)?;
        }
        self.payload(tag, 0)
    }

    fn error(&self, reason: &'static str) -> Error {
        Error {
            offset: self.bytes.len() - self.start,
            reason,
        }
    }
    fn put(&mut self, bytes: &[u8]) -> Result<(), Error> {
        if bytes.len() > self.max_len - self.bytes.len() {
            return Err(self.error("byte limit exceeded"));
        }
        self.bytes.extend_from_slice(bytes);
        Ok(())
    }
    fn count(&mut self, len: usize) -> Result<(), Error> {
        let len = i32::try_from(len).map_err(|_| self.error("collection too long"))?;
        self.put(&len.to_be_bytes())
    }
    /// A fixed-width primitive array body, encoded into the output a
    /// buffer at a time when it fits whole; a body past the byte
    /// limit falls back to the per-element `put` loop, so its
    /// byte-limit error offset stays where that loop reports it.
    fn fixed_array<const N: usize, T>(
        &mut self,
        values: &[T],
        encode: impl Fn(&T) -> [u8; N],
    ) -> Result<(), Error> {
        if values.len().saturating_mul(N) > self.max_len - self.bytes.len() {
            for value in values {
                self.put(&encode(value))?;
            }
            return Ok(());
        }
        let mut buf = [0u8; 256];
        let mut used = 0;
        for value in values {
            if used + N > buf.len() {
                self.bytes.extend_from_slice(&buf[..used]);
                used = 0;
            }
            buf[used..used + N].copy_from_slice(&encode(value));
            used += N;
        }
        self.bytes.extend_from_slice(&buf[..used]);
        Ok(())
    }
    /// A homogeneous fixed-width scalar list body (`Byte`..=`Double`,
    /// already scanned and headed by the caller) encoded a buffer at
    /// a time through [`Self::fixed_array`], instead of a recursive
    /// `payload` call per element. Taken only when the node budget
    /// holds every element, so the per-element node check could
    /// never fire; `fixed_array`'s own fallback keeps the byte-limit
    /// error offset where the per-element loop reports it. `false`
    /// — a non-scalar element type, or a node budget that runs out
    /// inside the list — leaves the writer untouched for that loop,
    /// so its error precedence (node limit ahead of byte limit at
    /// the same element) is unchanged.
    fn scalar_list(&mut self, values: &[Tag], id: u8) -> Result<bool, Error> {
        if !(1..=6).contains(&id) || values.len() > self.max_nodes.saturating_sub(self.nodes) {
            return Ok(false);
        }
        self.nodes += values.len();
        let canonical_nan = self.canonical_nan;
        match id {
            1 => self.fixed_array(values, |v: &Tag| match v {
                Tag::Byte(x) => [*x as u8],
                _ => [0],
            })?,
            2 => self.fixed_array(values, |v: &Tag| match v {
                Tag::Short(x) => x.to_be_bytes(),
                _ => [0; 2],
            })?,
            3 => self.fixed_array(values, |v: &Tag| match v {
                Tag::Int(x) => x.to_be_bytes(),
                _ => [0; 4],
            })?,
            4 => self.fixed_array(values, |v: &Tag| match v {
                Tag::Long(x) => x.to_be_bytes(),
                _ => [0; 8],
            })?,
            5 => self.fixed_array(values, |v: &Tag| match v {
                Tag::Float(x) => {
                    if canonical_nan && f32::from_bits(*x).is_nan() {
                        0x7fc0_0000_u32
                    } else {
                        *x
                    }
                    .to_be_bytes()
                }
                _ => [0; 4],
            })?,
            _ => self.fixed_array(values, |v: &Tag| match v {
                Tag::Double(x) => {
                    if canonical_nan && f64::from_bits(*x).is_nan() {
                        0x7ff8_0000_0000_0000_u64
                    } else {
                        *x
                    }
                    .to_be_bytes()
                }
                _ => [0; 8],
            })?,
        }
        Ok(true)
    }
    fn string(&mut self, string: &JavaString) -> Result<(), Error> {
        // Single-pass ASCII fast path: most strings are one byte per unit, so reserve the
        // length prefix, convert in 64-byte chunks straight into the output, then backpatch
        // the prefix. This skips the separate length pre-sum and the per-unit iterator
        // extend. A non-ASCII unit, a length that cannot fit the prefix, or bytes that
        // cannot fit the remaining limit fall back to the general path below with the
        // output truncated to before the prefix, so lengths, limits and error offsets
        // stay exactly as the general path reports them.
        let units = &string.0;
        if let Ok(len) = u16::try_from(units.len())
            && units.len() + 2 <= self.max_len - self.bytes.len()
        {
            let prefix = self.bytes.len();
            self.bytes.extend_from_slice(&[0, 0]);
            let mut buf = [0u8; 64];
            for chunk in units.chunks(buf.len()) {
                for (slot, &c) in buf.iter_mut().zip(chunk.iter()) {
                    if c == 0 || c > 127 {
                        self.bytes.truncate(prefix);
                        return self.string_general(string);
                    }
                    *slot = c as u8;
                }
                self.bytes.extend_from_slice(&buf[..chunk.len()]);
            }
            self.bytes[prefix..prefix + 2].copy_from_slice(&len.to_be_bytes());
            return Ok(());
        }
        self.string_general(string)
    }
    fn string_general(&mut self, string: &JavaString) -> Result<(), Error> {
        let len: usize = string
            .0
            .iter()
            .map(|&c| match c {
                1..=127 => 1,
                0..=2047 => 2,
                _ => 3,
            })
            .sum();
        let Ok(len) = u16::try_from(len) else {
            if self.empty_long_strings {
                return self.put(&0u16.to_be_bytes());
            }
            return Err(self.error("modified UTF-8 exceeds 65535 bytes"));
        };
        self.put(&len.to_be_bytes())?;
        // A body that fits whole is written in chunks straight into
        // the output: one byte per unit (most strings) at once, and
        // a non-ASCII body encoded a buffer at a time instead of a
        // bounds-checked `put` per unit. A body that does not fit
        // falls through to the per-unit loop below, so the
        // byte-limit error offset stays exactly where that loop
        // reports it.
        if usize::from(len) <= self.max_len - self.bytes.len() {
            if usize::from(len) == string.0.len() {
                self.bytes.extend(string.0.iter().map(|&c| c as u8));
                return Ok(());
            }
            let mut buf = [0u8; 64];
            let mut used = 0;
            for &c in &string.0 {
                let (tmp, width) = match c {
                    1..=127 => ([c as u8, 0, 0], 1),
                    0..=2047 => ([0xc0 | (c >> 6) as u8, 0x80 | (c & 63) as u8, 0], 2),
                    _ => (
                        [
                            0xe0 | (c >> 12) as u8,
                            0x80 | ((c >> 6) & 63) as u8,
                            0x80 | (c & 63) as u8,
                        ],
                        3,
                    ),
                };
                if used + width > buf.len() {
                    self.bytes.extend_from_slice(&buf[..used]);
                    used = 0;
                }
                buf[used..used + width].copy_from_slice(&tmp[..width]);
                used += width;
            }
            self.bytes.extend_from_slice(&buf[..used]);
            return Ok(());
        }
        for &c in &string.0 {
            match c {
                1..=127 => self.put(&[c as u8])?,
                0..=2047 => self.put(&[0xc0 | (c >> 6) as u8, 0x80 | (c & 63) as u8])?,
                _ => self.put(&[
                    0xe0 | (c >> 12) as u8,
                    0x80 | ((c >> 6) & 63) as u8,
                    0x80 | (c & 63) as u8,
                ])?,
            }
        }
        Ok(())
    }
    fn payload(&mut self, tag: &Tag, depth: usize) -> Result<(), Error> {
        if self.nodes >= self.max_nodes {
            return Err(self.error("node limit exceeded"));
        }
        self.nodes += 1;
        if matches!(tag, Tag::List(_) | Tag::Compound(_)) && depth >= self.max_depth {
            return Err(self.error("depth limit exceeded"));
        }
        match tag {
            Tag::End => {}
            Tag::Byte(v) => self.put(&[*v as u8])?,
            Tag::Short(v) => self.put(&v.to_be_bytes())?,
            Tag::Int(v) => self.put(&v.to_be_bytes())?,
            Tag::Long(v) => self.put(&v.to_be_bytes())?,
            Tag::Float(v) => self.put(
                &if self.canonical_nan && f32::from_bits(*v).is_nan() {
                    0x7fc0_0000_u32
                } else {
                    *v
                }
                .to_be_bytes(),
            )?,
            Tag::Double(v) => self.put(
                &if self.canonical_nan && f64::from_bits(*v).is_nan() {
                    0x7ff8_0000_0000_0000_u64
                } else {
                    *v
                }
                .to_be_bytes(),
            )?,
            Tag::ByteArray(v) => {
                self.count(v.len())?;
                self.put(v)?;
            }
            Tag::String(v) => self.string(v)?,
            Tag::List(values) => {
                let (first, mixed) =
                    scan_list(values).map_err(|reason| self.error(reason))?;
                let id = if mixed { 10 } else { first };
                self.put(&[id])?;
                self.count(values.len())?;
                if !mixed && self.scalar_list(values, id)? {
                    return Ok(());
                }
                for value in values {
                    let wrapper = matches!(value, Tag::Compound(c) if c.len() == 1 && c.contains_key(&JavaString::default()));
                    if id == 10 && (value.id() != 10 || wrapper) {
                        // Emit one synthetic compound layer without cloning the tree.
                        if depth + 1 >= self.max_depth {
                            return Err(self.error("depth limit exceeded"));
                        }
                        if self.nodes >= self.max_nodes {
                            return Err(self.error("node limit exceeded"));
                        }
                        self.nodes += 1;
                        self.put(&[value.id()])?;
                        self.string(&JavaString::default())?;
                        self.payload(value, depth + 2)?;
                        self.put(&[0])?;
                    } else {
                        self.payload(value, depth + 1)?;
                    }
                }
            }
            Tag::Compound(values) => {
                for (name, value) in values {
                    if matches!(value, Tag::End) {
                        return Err(self.error("End cannot be a named value"));
                    }
                    self.put(&[value.id()])?;
                    self.string(name)?;
                    self.payload(value, depth + 1)?;
                }
                self.put(&[0])?;
            }
            Tag::IntArray(v) => {
                self.count(v.len())?;
                self.fixed_array(v, |v: &i32| v.to_be_bytes())?;
            }
            Tag::LongArray(v) => {
                self.count(v.len())?;
                self.fixed_array(v, |v: &i64| v.to_be_bytes())?;
            }
        }
        Ok(())
    }
}

/// `NbtIo.write`: a file root. A string too long for modified UTF-8 is
/// written empty, as vanilla's disk writer does; [`write_network`] refuses it.
pub fn write_named(root: &NamedTag, limits: Limits) -> Result<Vec<u8>, Error> {
    write_named_parts(&root.name, &root.tag, limits)
}

fn write_named_parts(name: &JavaString, tag: &Tag, limits: Limits) -> Result<Vec<u8>, Error> {
    let mut out = Vec::new();
    write_into(Some(name), tag, limits, &mut out)?;
    Ok(out)
}

pub fn write_network(tag: &Tag, limits: Limits) -> Result<Vec<u8>, Error> {
    let mut out = Vec::new();
    write_network_into(tag, limits, &mut out)?;
    Ok(out)
}

/// Append a file root with the same encoding as [`write_named`].
/// Limits and error offsets are relative to the root; on error, `out`'s contents are unchanged.
pub(crate) fn write_named_into(root: &NamedTag, limits: Limits, out: &mut Vec<u8>) -> Result<(), Error> {
    write_into(Some(&root.name), &root.tag, limits, out)
}

/// Append network NBT with the same encoding as [`write_network`].
/// Limits and error offsets are relative to the tag; on error, `out`'s contents are unchanged.
pub(crate) fn write_network_into(tag: &Tag, limits: Limits, out: &mut Vec<u8>) -> Result<(), Error> {
    write_into(None, tag, limits, out)
}

fn write_into(
    name: Option<&JavaString>,
    tag: &Tag,
    limits: Limits,
    out: &mut Vec<u8>,
) -> Result<(), Error> {
    let start = out.len();
    let result = Writer {
        bytes: out,
        start,
        // This absolute limit is never less than the length of the borrowed buffer.
        max_len: start.saturating_add(limits.max_bytes),
        max_nodes: limits.max_nodes,
        max_depth: limits.max_depth,
        nodes: 0,
        empty_long_strings: name.is_some(),
        canonical_nan: name.is_some(),
    }
    .root(name, tag);
    if result.is_err() {
        out.truncate(start);
    }
    result
}

/// Validate an opaque native component against network limits and a stable disk round trip.
pub fn validate_component_value(value: &Tag) -> Result<(), String> {
    if matches!(value, Tag::End) {
        return Err("a component value cannot be NBT End".into());
    }
    let network = Limits::network();
    let bytes = write_network(
        value,
        Limits {
            max_bytes: network.max_bytes,
            ..Limits::default()
        },
    )
    .map_err(|error| format!("NBT: {error}"))?;
    read_network_accounted(&bytes, network, NETWORK_NBT_QUOTA)
        .map_err(|error| format!("NBT: {error}"))?;
    let limits = Limits {
        max_bytes: network.max_bytes + 2,
        ..Limits::default()
    };
    // Disk NBT canonicalizes NaNs and normalizes negative zero when read,
    // exactly as vanilla's disk writer/loader do, so those forms are the
    // stable save form of the value, not a change to refuse: compare the
    // reload against the value with the same canonicalization applied.
    // Every other difference (a string the disk writer empties, a key
    // collapse) still compares unequal and is refused.
    let saved = write_named_parts(&JavaString::default(), value, limits)
        .map_err(|error| error.to_string())?;
    let (loaded, _) = read_named(&saved, limits).map_err(|error| error.to_string())?;
    let mut canonical = clone_tag(value);
    // The iterator stack is bounded by nesting depth, never breadth,
    // as [`clone_tag`]'s is: a work list of every child made
    // canonicalizing a broad list hold a mutable reference per
    // element (and reallocate to grow it) beside the cloned tree.
    enum Frame<'a> {
        List(std::slice::IterMut<'a, Tag>),
        Compound(std::collections::btree_map::ValuesMut<'a, JavaString, Tag>),
    }
    let mut stack: Vec<Frame<'_>> = Vec::new();
    let mut next = Some(&mut canonical);
    loop {
        let tag = match next.take() {
            Some(tag) => tag,
            None => {
                let mut found = None;
                while let Some(frame) = stack.last_mut() {
                    let child = match frame {
                        Frame::List(values) => values.next(),
                        Frame::Compound(values) => values.next(),
                    };
                    match child {
                        Some(child) => {
                            found = Some(child);
                            break;
                        }
                        None => {
                            stack.pop();
                        }
                    }
                }
                match found {
                    Some(tag) => tag,
                    None => break,
                }
            }
        };
        match tag {
            Tag::Float(bits) => {
                let v = f32::from_bits(*bits);
                if v.is_nan() {
                    *bits = 0x7fc0_0000;
                } else if v == 0.0 {
                    *bits = 0;
                }
            }
            Tag::Double(bits) => {
                let v = f64::from_bits(*bits);
                if v.is_nan() {
                    *bits = 0x7ff8_0000_0000_0000;
                } else if v == 0.0 {
                    *bits = 0;
                }
            }
            Tag::List(values) => stack.push(Frame::List(values.iter_mut())),
            Tag::Compound(values) => {
                stack.push(Frame::Compound(values.values_mut()))
            }
            _ => {}
        }
    }
    if loaded.tag != canonical {
        return Err("component value changes on save and reload".into());
    }
    Ok(())
}

/// `NbtUtils.compareNbt(expected, actual, true)`, evaluated on an explicit
/// work list like [`clone_tag`]/[`discard_tag`]: a pattern or actual tree
/// built in memory can nest far past the readers' depth bound, and the
/// recursive form overflowed the stack on it instead of answering. A list
/// pattern matches element by element against the whole actual list, with
/// no length gate: vanilla rescans the actual list for every expected
/// element, so one actual element satisfies duplicate expected elements
/// (a pattern list longer than the actual list can still match).
/// Leaf equality is vanilla tag equality, not bit equality: `FloatTag`/`DoubleTag`
/// compare with `Float.compare`/`Double.compare`, so every NaN equals every other
/// NaN whatever its sign or payload, while negative zero still differs from
/// positive zero. That matters here because the Java network and Bedrock readers
/// preserve NaN payloads in the actual tree, while a pattern parsed from SNBT or
/// JSON carries the canonical NaN; bit equality made such a pattern never match.
pub fn compare_nbt(expected: &Tag, actual: Option<&Tag>) -> bool {
    enum Task<'a> {
        Eval(&'a Tag, Option<&'a Tag>),
        /// Compound entries still to match; consumes the last child's result.
        AllCompound(
            std::collections::btree_map::Iter<'a, JavaString, Tag>,
            &'a Compound,
        ),
        /// List elements still to match somewhere in the actual list.
        AllList(std::slice::Iter<'a, Tag>, &'a [Tag]),
        /// One expected element against the actual elements from `next` on.
        AnyList(&'a Tag, &'a [Tag], usize),
    }
    let mut work = vec![Task::Eval(expected, actual)];
    let mut result = false;
    while let Some(task) = work.pop() {
        match task {
            Task::Eval(expected, actual) => {
                let Some(actual) = actual else {
                    result = false;
                    continue;
                };
                if std::mem::discriminant(expected) != std::mem::discriminant(actual) {
                    result = false;
                    continue;
                }
                match (expected, actual) {
                    (Tag::Compound(e), Tag::Compound(a)) => {
                        result = a.len() >= e.len();
                        if result {
                            work.push(Task::AllCompound(e.iter(), a));
                        }
                    }
                    (Tag::List(e), Tag::List(a)) => {
                        if e.is_empty() {
                            result = a.is_empty();
                        } else {
                            result = true;
                            work.push(Task::AllList(e.iter(), a));
                        }
                    }
                    (Tag::Float(e), Tag::Float(a)) => {
                        result = e == a
                            || (f32::from_bits(*e).is_nan()
                                && f32::from_bits(*a).is_nan())
                    }
                    (Tag::Double(e), Tag::Double(a)) => {
                        result = e == a
                            || (f64::from_bits(*e).is_nan()
                                && f64::from_bits(*a).is_nan())
                    }
                    _ => result = expected == actual,
                }
            }
            Task::AllCompound(mut entries, actual) => {
                if result {
                    match entries.next() {
                        Some((key, value)) => {
                            work.push(Task::AllCompound(entries, actual));
                            work.push(Task::Eval(value, actual.get(key)));
                        }
                        None => result = true,
                    }
                }
            }
            Task::AllList(mut elements, actual) => {
                if result {
                    match elements.next() {
                        Some(element) => {
                            work.push(Task::AllList(elements, actual));
                            // `AnyList` consumes a child result, so seed it
                            // with the failure it must improve on.
                            result = false;
                            work.push(Task::AnyList(element, actual, 0));
                        }
                        None => result = true,
                    }
                }
            }
            Task::AnyList(element, actual, next) => {
                if !result {
                    match actual.get(next) {
                        Some(candidate) => {
                            work.push(Task::AnyList(element, actual, next + 1));
                            work.push(Task::Eval(element, Some(candidate)));
                        }
                        None => result = false,
                    }
                }
            }
        }
    }
    result
}

#[path = "nbt_diag.rs"]
mod diag;
pub use diag::{
    largest_parts, largest_parts_bedrock, largest_parts_bedrock_network, path_at,
    path_at_bedrock_named, path_at_bedrock_network, path_at_named,
};

#[path = "nbt_snbt.rs"]
mod snbt;
pub use snbt::{
    SnbtError, parse_snbt, parse_snbt_argument, parse_snbt_utf16, snbt_suggestions, snbt_whitespace,
};

/// A tag as its network NBT bytes (`write_network`), the form it crosses to a wasm mod in; a
/// tag past the default limits is refused, with the reason.
impl TryFrom<&Tag> for Vec<u8> {
    type Error = Error;
    fn try_from(tag: &Tag) -> Result<Self, Error> {
        write_network(tag, Limits::default())
    }
}

/// A tag read from its network NBT bytes (`read_network`).
impl TryFrom<Vec<u8>> for Tag {
    type Error = Error;
    fn try_from(bytes: Vec<u8>) -> Result<Self, Error> {
        read_network(&bytes, Limits::default()).map(|(tag, _)| tag)
    }
}

impl From<&Compound> for Tag {
    fn from(compound: &Compound) -> Self {
        // The ordinary map clone recurses through every nested tag, so
        // a compound built in memory past the readers' depth bound
        // overflowed the stack here instead of converting, however
        // [`clone_tag`] handles the same tree. Shallow compounds keep
        // the map clone; deeper ones clone each value on
        // [`clone_tag`]'s explicit work list.
        if compound_within_depth(compound, 128) {
            Tag::Compound(compound.clone())
        } else {
            Tag::Compound(
                compound
                    .iter()
                    .map(|(key, value)| (key.clone(), clone_tag(value)))
                    .collect(),
            )
        }
    }
}

/// The compound a compound tag holds; any other tag is refused as itself.
impl TryFrom<Tag> for Compound {
    type Error = Tag;
    fn try_from(tag: Tag) -> Result<Self, Tag> {
        match tag {
            Tag::Compound(compound) => Ok(compound),
            tag => Err(tag),
        }
    }
}

/// Vanilla 26.3 NbtAccounter.defaultQuota, used by ByteBufCodecs.TAG.
pub(crate) const NETWORK_NBT_QUOTA: u64 = 2_097_152;

impl Tag {
    /// Encode a nameless network root. End (also vanilla's null marker) is `[0]`.
    /// Uses the engine's network writer, preserving NaN bits; refuses depth over
    /// 512 and strings whose modified UTF-8 exceeds 65535 bytes.
    /// Vanilla applies heap quotas when reading, not writing.
    #[cfg_attr(not(test), allow(dead_code))] // no external production caller
    pub(crate) fn to_network_bytes(&self) -> Result<Vec<u8>, Error> {
        write_network(
            self,
            Limits {
                max_bytes: usize::MAX,
                max_nodes: usize::MAX,
                max_depth: 512,
            },
        )
    }

    /// Decode one nameless network root and return its consumed byte count.
    /// Trailing bytes remain unread. `None` uses vanilla's 2 MiB heap quota;
    /// `Some(quota)` supplies a caller quota in NbtAccounter bytes, not encoded
    /// bytes. Container nesting is limited to 512. End represents vanilla null.
    /// Malformed input, quota exhaustion and excessive depth return an Error.
    #[cfg_attr(not(test), allow(dead_code))] // no external production caller
    pub(crate) fn from_network_bytes(bytes: &[u8], quota: Option<u64>) -> Result<(Self, usize), Error> {
        read_network_accounted(
            bytes,
            Limits {
                max_bytes: usize::MAX,
                max_nodes: usize::MAX,
                max_depth: 512,
            },
            quota.unwrap_or(NETWORK_NBT_QUOTA),
        )
    }
}

#[cfg(test)]
#[path = "nbt_network_tests.rs"]
mod network_tests;

/// A read position in a file's bytes for readers that decode a known layout
/// without building a `Tag` tree (structure templates). Each method runs what
/// the tree reader runs for the tags it reads, so a streamed read accepts
/// and rejects the same bytes as [`read_named`]; the caller walks the root
/// compound key by key and reads each value's payload in file order.
pub struct Cursor<'a> {
    reader: Reader<'a, 'static>,
}

/// A compound key read by [`Cursor::next_key`]. ASCII names (every name a
/// template uses) are compared as the file's bytes, so no key allocates;
/// other names go through the decoded string, so an overlong-encoded name
/// matches the keys [`read_named`] would match.
pub struct Key<'a> {
    bytes: &'a [u8],
    decoded: Option<JavaString>,
}
impl Key<'_> {
    pub fn is(&self, name: &str) -> bool {
        match &self.decoded {
            None => self.bytes == name.as_bytes(),
            Some(key) => with_key(name, |wanted| key == wanted),
        }
    }
    pub fn is_empty(&self) -> bool {
        self.bytes.is_empty()
    }
}

impl<'a> Cursor<'a> {
    /// The root of a file; `None` when it is not a compound (its payload is
    /// still read and checked, as [`read_named`] does).
    pub fn file(bytes: &'a [u8], limits: Limits) -> Result<Option<Self>, Error> {
        let mut reader = Reader {
            bytes,
            offset: 0,
            limits,
            nodes: 0,
            stream: None,
            heap: None,
            bounded: None,
            strict: false,
            entering: 0,
            rejected: 0,
        };
        let id = reader.byte()?;
        if id == 0 {
            reader.payload(id, 0)?;
            return Ok(None);
        }
        reader.root_name()?;
        if id != 10 {
            reader.payload(id, 0)?;
            return Ok(None);
        }
        let mut cursor = Self { reader };
        cursor.reader.entry(10, 0)?;
        Ok(Some(cursor))
    }
    /// The next key of the open compound and its value's tag type, `None` at
    /// the compound's end; the payload that follows is the caller's to read.
    pub fn next_key(&mut self) -> Result<Option<(Key<'a>, u8)>, Error> {
        let id = self.reader.byte()?;
        if id == 0 {
            return Ok(None);
        }
        let len = u16::from_be_bytes(self.reader.number()?) as usize;
        let bytes = self.reader.take(len)?;
        let decoded = if bytes.is_ascii() {
            None
        } else {
            Some(
                modified_utf8(bytes)
                    .ok_or_else(|| self.reader.error("invalid Java modified UTF-8"))?,
            )
        };
        Ok(Some((Key { bytes, decoded }, id)))
    }
    /// A whole tag payload, using the tree reader.
    pub fn tag(&mut self, id: u8, depth: usize) -> Result<Tag, Error> {
        self.reader.payload(id, depth)
    }
    /// A list element, unwrapped as `ListTag.addAndUnwrap` unwraps
    /// it: a compound with a single empty-named member is that member.
    pub fn element(&mut self, id: u8, depth: usize) -> Result<Tag, Error> {
        let mut value = self.reader.payload(id, depth)?;
        if let Tag::Compound(map) = &mut value
            && map.len() == 1
            && map.contains_key(&JavaString::default())
        {
            value = map.remove(&JavaString::default()).unwrap();
        }
        Ok(value)
    }
    /// A compound tag's entry checks (the caller saw type 10), then its keys.
    pub fn compound(&mut self, depth: usize) -> Result<(), Error> {
        self.reader.entry(10, depth)
    }
    /// A list tag's entry and header (the caller saw type 9).
    pub fn list(&mut self, depth: usize) -> Result<(u8, usize), Error> {
        self.reader.entry(9, depth)?;
        self.reader.list_header()
    }
}

// ---------------------------------------------------------------------------
// Bedrock encodings of the same tree. The Java codec above is big-endian with
// modified-UTF-8 strings and synthetic wrappers for mixed lists; Bedrock is
// neither, so it gets its own reader/writer instead of flags threaded through
// the Java one. Two variants share everything but integer widths:
//
// * little-endian (world saves): every number little-endian, string lengths
//   `u16` little-endian, collection lengths `i32` little-endian;
// * network little-endian (the Bedrock protocol): `Int`/`Long` and every
//   collection length are zigzag varints, string lengths are unsigned
//   varints, and `Short`/`Float`/`Double` stay fixed little-endian.
//
// Strings are standard UTF-8 in both. A [`JavaString`] holding an unpaired
// surrogate therefore cannot be written and is refused, never lossy-encoded;
// invalid UTF-8 on read is refused likewise. Lists are homogeneous: a mixed
// Java list is refused rather than wrapped. Float/double bit patterns are
// preserved exactly (no NaN canonicalization, no negative-zero folding).
// [`Limits`] bounds bytes, nodes and container depth exactly as the Java
// codec's do. Duplicate compound keys are refused, never last-wins:
// a vanilla writer emits compounds from maps and cannot produce them,
// and last-wins let a second `DataVersion` hide a newer save behind an
// older-looking value in saved-state files.

struct BedrockReader<'a> {
    bytes: &'a [u8],
    offset: usize,
    limits: Limits,
    nodes: usize,
    network: bool,
}
impl<'a> BedrockReader<'a> {
    fn error(&self, reason: &'static str) -> Error {
        Error {
            offset: self.offset,
            reason,
        }
    }
    fn take(&mut self, len: usize) -> Result<&'a [u8], Error> {
        let end = self
            .offset
            .checked_add(len)
            .ok_or_else(|| self.error("length overflow"))?;
        if end > self.limits.max_bytes {
            return Err(self.error("byte limit exceeded"));
        }
        let value = self
            .bytes
            .get(self.offset..end)
            .ok_or_else(|| self.error("truncated input"))?;
        self.offset = end;
        Ok(value)
    }
    fn fixed<const N: usize>(&mut self) -> Result<[u8; N], Error> {
        Ok(self.take(N)?.try_into().unwrap())
    }
    fn byte(&mut self) -> Result<u8, Error> {
        Ok(self.take(1)?[0])
    }
    // Varints scan the input slice at a local position instead of a
    // bounds- and limit-checked `take` per byte: network int/long
    // lists and counts are mostly one to three bytes, so the checks
    // were the decode. The byte-limit check still wins over
    // truncation at the same position, and every error lands at
    // the offset the per-byte form reported (past the overflowing
    // byte, at the missing one).
    fn var_u64(&mut self) -> Result<u64, Error> {
        let mut value: u64 = 0;
        let mut pos = self.offset;
        for shift in (0..64).step_by(7) {
            if pos >= self.limits.max_bytes {
                self.offset = pos;
                return Err(self.error("byte limit exceeded"));
            }
            let Some(&byte) = self.bytes.get(pos) else {
                self.offset = pos;
                return Err(self.error("truncated input"));
            };
            pos += 1;
            let bits = u64::from(byte & 0x7f);
            if shift == 63 && bits > 1 {
                self.offset = pos;
                return Err(self.error("varint overflow"));
            }
            value |= bits << shift;
            if byte & 0x80 == 0 {
                self.offset = pos;
                return Ok(value);
            }
        }
        self.offset = pos;
        Err(self.error("varint overflow"))
    }
    fn var_u32(&mut self) -> Result<u32, Error> {
        let mut value: u32 = 0;
        let mut pos = self.offset;
        for shift in (0..32).step_by(7) {
            if pos >= self.limits.max_bytes {
                self.offset = pos;
                return Err(self.error("byte limit exceeded"));
            }
            let Some(&byte) = self.bytes.get(pos) else {
                self.offset = pos;
                return Err(self.error("truncated input"));
            };
            pos += 1;
            let bits = u32::from(byte & 0x7f);
            if shift == 28 && bits > 0x0f {
                self.offset = pos;
                return Err(self.error("varint overflow"));
            }
            value |= bits << shift;
            if byte & 0x80 == 0 {
                self.offset = pos;
                return Ok(value);
            }
        }
        self.offset = pos;
        Err(self.error("varint overflow"))
    }
    fn int(&mut self) -> Result<i32, Error> {
        if self.network {
            let value = self.var_u32()?;
            Ok(((value >> 1) as i32) ^ -((value & 1) as i32))
        } else {
            Ok(i32::from_le_bytes(self.fixed()?))
        }
    }
    fn long(&mut self) -> Result<i64, Error> {
        if self.network {
            let value = self.var_u64()?;
            Ok(((value >> 1) as i64) ^ -((value & 1) as i64))
        } else {
            Ok(i64::from_le_bytes(self.fixed()?))
        }
    }
    /// A collection length, checked against the smallest payload `width`
    /// bytes per element can take in what is left of the input and the limit.
    fn count(&mut self, width: usize) -> Result<usize, Error> {
        let count = self.int()?;
        if count < 0 {
            return Err(self.error("negative collection length"));
        }
        let count = count as usize;
        let size = count
            .checked_mul(width)
            .ok_or_else(|| self.error("length overflow"))?;
        if size > self.bytes.len().saturating_sub(self.offset)
            || size > self.limits.max_bytes.saturating_sub(self.offset)
        {
            return Err(self.error("collection exceeds available bytes"));
        }
        Ok(count)
    }
    fn string(&mut self) -> Result<JavaString, Error> {
        let len = if self.network {
            self.var_u32()? as usize
        } else {
            u16::from_le_bytes(self.fixed()?) as usize
        };
        let bytes = self.take(len)?;
        // ASCII is its own UTF-16, as in `modified_utf8`: the ids, keys
        // and names nearly every Bedrock string is skip the UTF-8
        // validation and char decoder entirely.
        if bytes.is_ascii() {
            return Ok(JavaString(bytes.iter().map(|&b| u16::from(b)).collect()));
        }
        let text = std::str::from_utf8(bytes)
            .map_err(|_| self.error("invalid UTF-8 in Bedrock NBT string"))?;
        Ok(JavaString(text.encode_utf16().collect()))
    }
    fn entry(&mut self, id: u8, depth: usize) -> Result<(), Error> {
        if self.nodes >= self.limits.max_nodes {
            return Err(self.error("node limit exceeded"));
        }
        self.nodes += 1;
        if matches!(id, 9 | 10) && depth >= self.limits.max_depth {
            return Err(self.error("depth limit exceeded"));
        }
        Ok(())
    }
    /// The smallest payload an element of type `id` can take in this variant.
    fn least(&self, id: u8) -> usize {
        match (self.network, id) {
            (_, 1 | 10) => 1,
            (_, 2) => 2,
            (true, 3 | 4 | 7 | 8 | 11 | 12) => 1,
            (true, 9) => 2,
            (false, 8) => 2,
            (false, 3 | 7 | 11 | 12) => 4,
            (false, 4) => 8,
            (false, 9) => 5,
            (_, 5) => 4,
            (_, 6) => 8,
            _ => 0,
        }
    }
    fn payload(&mut self, id: u8, depth: usize) -> Result<Tag, Error> {
        self.entry(id, depth)?;
        Ok(match id {
            0 => Tag::End,
            1 => Tag::Byte(self.byte()? as i8),
            2 => Tag::Short(i16::from_le_bytes(self.fixed()?)),
            3 => Tag::Int(self.int()?),
            4 => Tag::Long(self.long()?),
            5 => Tag::Float(u32::from_le_bytes(self.fixed()?)),
            6 => Tag::Double(u64::from_le_bytes(self.fixed()?)),
            7 => {
                let len = self.count(1)?;
                Tag::ByteArray(self.take(len)?.to_vec())
            }
            8 => Tag::String(self.string()?),
            9 => {
                let element_id = self.byte()?;
                let len = self.count(self.least(element_id))?;
                // An element type past LongArray is malformed even when the
                // list is empty (the strict Bedrock parsers this reader
                // replaces all refused it); End is only the empty form.
                if element_id > 12 || (len > 0 && element_id == 0) {
                    return Err(self.error("invalid list element type"));
                }
                if len > self.limits.max_nodes.saturating_sub(self.nodes) {
                    return Err(self.error("node limit exceeded"));
                }
                if let Some(values) = self.scalar_list(element_id, len)? {
                    Tag::List(values)
                } else {
                    let mut values = Vec::with_capacity(len.min(LIST_PREALLOCATION));
                    for _ in 0..len {
                        values.push(self.payload(element_id, depth + 1)?);
                    }
                    Tag::List(values)
                }
            }
            10 => {
                let mut map = Compound::new();
                loop {
                    let id = self.byte()?;
                    if id == 0 {
                        break;
                    }
                    let name = self.string()?;
                    // One BTree search per entry, not two: the vacant
                    // slot found here is where the value lands, and a
                    // duplicate still refuses before its payload is
                    // read, at the offset just past its name.
                    let slot = match map.entry(name) {
                        std::collections::btree_map::Entry::Occupied(_) => {
                            return Err(self.error("duplicate compound key"));
                        }
                        std::collections::btree_map::Entry::Vacant(slot) => slot,
                    };
                    let value = self.payload(id, depth + 1)?;
                    slot.insert(value);
                }
                Tag::Compound(map)
            }
            // Fixed-LE bodies are taken in one slice and decoded by
            // exact chunks, as the Java reader does: `count` already
            // proved the whole body fits. Network elements are
            // varints, so they still decode one at a time.
            11 => {
                let width = if self.network { 1 } else { 4 };
                let len = self.count(width)?;
                if self.network {
                    let mut values = Vec::with_capacity(len.min(LIST_PREALLOCATION));
                    for _ in 0..len {
                        values.push(self.int()?);
                    }
                    Tag::IntArray(values)
                } else {
                    let body = self.take(len * 4)?;
                    Tag::IntArray(
                        body.chunks_exact(4)
                            .map(|c| i32::from_le_bytes(c.try_into().unwrap()))
                            .collect(),
                    )
                }
            }
            12 => {
                let width = if self.network { 1 } else { 8 };
                let len = self.count(width)?;
                if self.network {
                    let mut values = Vec::with_capacity(len.min(LIST_PREALLOCATION));
                    for _ in 0..len {
                        values.push(self.long()?);
                    }
                    Tag::LongArray(values)
                } else {
                    let body = self.take(len * 8)?;
                    Tag::LongArray(
                        body.chunks_exact(8)
                            .map(|c| i64::from_le_bytes(c.try_into().unwrap()))
                            .collect(),
                    )
                }
            }
            _ => return Err(self.error("unknown tag type")),
        })
    }
    /// A scalar list (`Byte`..=`Double`) decoded without an
    /// `entry`/`payload` round per element, as the Java reader's
    /// `scalar_list` does: the caller already proved the node
    /// budget holds every element. Fixed-width bodies (everything
    /// but network `Int`/`Long`) were likewise proved present
    /// whole by `count(least)`, whose least width is the fixed
    /// width, so they decode from one slice at exact capacity and
    /// cannot fail part-way. Network varints decode one at a time
    /// at the bounded preallocation, since a malformed varint can
    /// still refuse after the header. `None` is a non-scalar
    /// element type, left to the caller's per-element loop.
    fn scalar_list(&mut self, element_id: u8, len: usize) -> Result<Option<Vec<Tag>>, Error> {
        if !(1..=6).contains(&element_id) {
            return Ok(None);
        }
        self.nodes += len;
        if self.network && matches!(element_id, 3 | 4) {
            let mut values = Vec::with_capacity(len.min(LIST_PREALLOCATION));
            for _ in 0..len {
                values.push(if element_id == 3 {
                    Tag::Int(self.int()?)
                } else {
                    Tag::Long(self.long()?)
                });
            }
            return Ok(Some(values));
        }
        let width = match element_id {
            1 => 1,
            2 => 2,
            3 | 5 => 4,
            _ => 8,
        };
        let body = self.take(len * width)?;
        Ok(Some(match element_id {
            1 => body.iter().map(|&b| Tag::Byte(b as i8)).collect(),
            2 => body
                .chunks_exact(2)
                .map(|c| Tag::Short(i16::from_le_bytes(c.try_into().unwrap())))
                .collect(),
            3 => body
                .chunks_exact(4)
                .map(|c| Tag::Int(i32::from_le_bytes(c.try_into().unwrap())))
                .collect(),
            4 => body
                .chunks_exact(8)
                .map(|c| Tag::Long(i64::from_le_bytes(c.try_into().unwrap())))
                .collect(),
            5 => body
                .chunks_exact(4)
                .map(|c| Tag::Float(u32::from_le_bytes(c.try_into().unwrap())))
                .collect(),
            _ => body
                .chunks_exact(8)
                .map(|c| Tag::Double(u64::from_le_bytes(c.try_into().unwrap())))
                .collect(),
        }))
    }
    fn root(&mut self) -> Result<NamedTag, Error> {
        let id = self.byte()?;
        if id == 0 {
            // The lone End is one node, as the writer counts it and as
            // the Java named reader counts it: `max_nodes: 0` refuses
            // every root, End included, instead of reading one for free.
            self.entry(0, 0)?;
            return Ok(NamedTag {
                name: JavaString::default(),
                tag: Tag::End,
            });
        }
        let name = self.string()?;
        let tag = self.payload(id, 0)?;
        Ok(NamedTag { name, tag })
    }
}

struct BedrockWriter<'a> {
    bytes: &'a mut Vec<u8>,
    start: usize,
    max_len: usize,
    max_nodes: usize,
    max_depth: usize,
    nodes: usize,
    network: bool,
}
impl BedrockWriter<'_> {
    fn error(&self, reason: &'static str) -> Error {
        Error {
            offset: self.bytes.len() - self.start,
            reason,
        }
    }
    fn put(&mut self, bytes: &[u8]) -> Result<(), Error> {
        if bytes.len() > self.max_len - self.bytes.len() {
            return Err(self.error("byte limit exceeded"));
        }
        self.bytes.extend_from_slice(bytes);
        Ok(())
    }
    fn var_u64(&mut self, mut value: u64) -> Result<(), Error> {
        let mut buf = [0u8; 10];
        let mut len = 0;
        loop {
            buf[len] = (value as u8 & 0x7f) | if value > 0x7f { 0x80 } else { 0 };
            len += 1;
            value >>= 7;
            if value == 0 {
                return self.put(&buf[..len]);
            }
        }
    }
    fn int(&mut self, value: i32) -> Result<(), Error> {
        if self.network {
            self.var_u64(u64::from(((value << 1) ^ (value >> 31)) as u32))
        } else {
            self.put(&value.to_le_bytes())
        }
    }
    fn long(&mut self, value: i64) -> Result<(), Error> {
        if self.network {
            self.var_u64(((value << 1) ^ (value >> 63)) as u64)
        } else {
            self.put(&value.to_le_bytes())
        }
    }
    fn count(&mut self, len: usize) -> Result<(), Error> {
        let len = i32::try_from(len).map_err(|_| self.error("collection too long"))?;
        self.int(len)
    }
    /// A fixed-width primitive array body, encoded into the output a
    /// buffer at a time when it fits whole; a body past the byte
    /// limit falls back to the per-element `put` loop, so its
    /// byte-limit error offset stays where that loop reports it.
    /// (The network form's varint elements never come here.)
    fn fixed_array<const N: usize, T>(
        &mut self,
        values: &[T],
        encode: impl Fn(&T) -> [u8; N],
    ) -> Result<(), Error> {
        if values.len().saturating_mul(N) > self.max_len - self.bytes.len() {
            for value in values {
                self.put(&encode(value))?;
            }
            return Ok(());
        }
        let mut buf = [0u8; 256];
        let mut used = 0;
        for value in values {
            if used + N > buf.len() {
                self.bytes.extend_from_slice(&buf[..used]);
                used = 0;
            }
            buf[used..used + N].copy_from_slice(&encode(value));
            used += N;
        }
        self.bytes.extend_from_slice(&buf[..used]);
        Ok(())
    }
    /// A network varint body (a scalar `Int`/`Long` list, an
    /// `IntArray` or a `LongArray`, already headed by the caller)
    /// encoded a buffer at a time when even every element's widest
    /// form fits the remaining byte limit whole, so no flush can
    /// hit it; a tighter limit keeps the per-element `put` (through
    /// [`Self::var_u64`]) and its byte-limit error offset, at the
    /// first element that does not fit whole.
    fn varint_array<T>(
        &mut self,
        values: &[T],
        widest: usize,
        encode: impl Fn(&T) -> u64,
    ) -> Result<(), Error> {
        if values.len().saturating_mul(widest) > self.max_len - self.bytes.len() {
            for value in values {
                self.var_u64(encode(value))?;
            }
            return Ok(());
        }
        let mut buf = [0u8; 256];
        let mut used = 0;
        for value in values {
            let mut rest = encode(value);
            loop {
                if used == buf.len() {
                    self.bytes.extend_from_slice(&buf);
                    used = 0;
                }
                buf[used] = (rest as u8 & 0x7f) | if rest > 0x7f { 0x80 } else { 0 };
                used += 1;
                rest >>= 7;
                if rest == 0 {
                    break;
                }
            }
        }
        self.bytes.extend_from_slice(&buf[..used]);
        Ok(())
    }
    /// A homogeneous scalar list body (`Byte`..=`Double`, already
    /// scanned and headed by the caller) encoded without a
    /// recursive `payload` call per element, as the Java writer's
    /// `scalar_list` does: fixed widths a buffer at a time through
    /// [`Self::fixed_array`], network `Int`/`Long` a buffer at a
    /// time through [`Self::varint_array`]. Taken
    /// only when the node budget holds every element, so that
    /// loop's node check could never fire and its byte-limit error
    /// offset is unchanged. `false` — a non-scalar element type,
    /// or a node budget that runs out inside the list — leaves the
    /// writer untouched for that loop and its error precedence.
    fn scalar_list(&mut self, values: &[Tag], id: u8) -> Result<bool, Error> {
        if !(1..=6).contains(&id) || values.len() > self.max_nodes.saturating_sub(self.nodes) {
            return Ok(false);
        }
        self.nodes += values.len();
        if self.network && matches!(id, 3 | 4) {
            self.varint_array(values, if id == 3 { 5 } else { 10 }, |value| match value {
                Tag::Int(x) => u64::from(((x << 1) ^ (x >> 31)) as u32),
                Tag::Long(x) => ((x << 1) ^ (x >> 63)) as u64,
                _ => unreachable!("scan_list proved one element type"),
            })?;
            return Ok(true);
        }
        match id {
            1 => self.fixed_array(values, |v: &Tag| match v {
                Tag::Byte(x) => [*x as u8],
                _ => [0],
            })?,
            2 => self.fixed_array(values, |v: &Tag| match v {
                Tag::Short(x) => x.to_le_bytes(),
                _ => [0; 2],
            })?,
            3 => self.fixed_array(values, |v: &Tag| match v {
                Tag::Int(x) => x.to_le_bytes(),
                _ => [0; 4],
            })?,
            4 => self.fixed_array(values, |v: &Tag| match v {
                Tag::Long(x) => x.to_le_bytes(),
                _ => [0; 8],
            })?,
            5 => self.fixed_array(values, |v: &Tag| match v {
                Tag::Float(x) => x.to_le_bytes(),
                _ => [0; 4],
            })?,
            _ => self.fixed_array(values, |v: &Tag| match v {
                Tag::Double(x) => x.to_le_bytes(),
                _ => [0; 8],
            })?,
        }
        Ok(true)
    }
    fn string(&mut self, string: &JavaString) -> Result<(), Error> {
        // Single-pass ASCII fast path, as the Java writer's: ASCII
        // units are their own UTF-8 bytes, so the ids, keys and
        // names nearly every Bedrock string is are converted in
        // chunks straight into the output, with no separate
        // `all(ascii)` pre-scan of the units and no `String`
        // allocation. It runs only when the length fits its prefix
        // type and prefix plus one byte per unit fit the remaining
        // limit; a non-ASCII unit then truncates the output back to
        // before the prefix and falls back to the general path, so
        // lengths, limits, refusal precedence (an unpaired
        // surrogate or an over-long body still refuses before the
        // prefix, ahead of the byte limit) and error offsets stay
        // exactly as the general path reports them. Every other
        // case goes straight there, which reports an over-long or
        // over-limit ASCII string with the same reason and offset
        // the pre-scan form did.
        let units = &string.0;
        let prefix_len = if self.network {
            let Ok(len) = u32::try_from(units.len()) else {
                return self.string_general(string);
            };
            // The varuint length of `len` itself.
            ((u32::BITS - len.leading_zeros()).max(1).div_ceil(7)) as usize
        } else {
            if u16::try_from(units.len()).is_err() {
                return self.string_general(string);
            }
            2
        };
        if prefix_len + units.len() > self.max_len - self.bytes.len() {
            return self.string_general(string);
        }
        let start = self.bytes.len();
        if self.network {
            self.var_u64(units.len() as u64)?;
        } else {
            self.put(&(units.len() as u16).to_le_bytes())?;
        }
        let mut buf = [0u8; 64];
        for chunk in units.chunks(buf.len()) {
            for (slot, &c) in buf.iter_mut().zip(chunk.iter()) {
                if c >= 128 {
                    self.bytes.truncate(start);
                    return self.string_general(string);
                }
                *slot = c as u8;
            }
            self.bytes.extend_from_slice(&buf[..chunk.len()]);
        }
        Ok(())
    }
    fn string_general(&mut self, string: &JavaString) -> Result<(), Error> {
        let units = &string.0;
        // Non-ASCII units encode straight to UTF-8 in chunks, with
        // no intermediate `String` allocation and copy. The scan
        // first validates surrogate pairing and measures the body
        // (an unpaired surrogate still refuses before the length
        // prefix, ahead of the too-long refusal, as the allocating
        // path reported both), then the body fit is checked whole
        // after the prefix, before any body byte lands, so the
        // byte-limit error offset is unchanged too.
        let mut len = 0usize;
        let mut i = 0;
        while i < units.len() {
            let width = match units[i] {
                0..=127 => 1,
                128..=2047 => 2,
                0xd800..=0xdbff => {
                    if !matches!(
                        units.get(i + 1),
                        Some(&low) if (0xdc00..=0xdfff).contains(&low)
                    ) {
                        return Err(
                            self.error("string is not valid UTF-8 for Bedrock NBT")
                        );
                    }
                    i += 1;
                    4
                }
                0xdc00..=0xdfff => {
                    return Err(self.error("string is not valid UTF-8 for Bedrock NBT"));
                }
                _ => 3,
            };
            len = len.saturating_add(width);
            i += 1;
        }
        if self.network {
            let len = u32::try_from(len).map_err(|_| self.error("string too long"))?;
            self.var_u64(u64::from(len))?;
        } else {
            let len = u16::try_from(len)
                .map_err(|_| self.error("Bedrock NBT string exceeds 65535 bytes"))?;
            self.put(&len.to_le_bytes())?;
        }
        if len > self.max_len - self.bytes.len() {
            return Err(self.error("byte limit exceeded"));
        }
        let mut buf = [0u8; 64];
        let mut used = 0;
        let mut i = 0;
        while i < units.len() {
            let code = if (0xd800..=0xdbff).contains(&units[i]) {
                let code = 0x10000
                    + ((u32::from(units[i]) - 0xd800) << 10)
                    + (u32::from(units[i + 1]) - 0xdc00);
                i += 1;
                code
            } else {
                u32::from(units[i])
            };
            i += 1;
            let mut tmp = [0u8; 4];
            let encoded = char::from_u32(code)
                .expect("scan validated the units")
                .encode_utf8(&mut tmp);
            let width = encoded.len();
            if used + width > buf.len() {
                self.bytes.extend_from_slice(&buf[..used]);
                used = 0;
            }
            buf[used..used + width].copy_from_slice(&tmp[..width]);
            used += width;
        }
        self.bytes.extend_from_slice(&buf[..used]);
        Ok(())
    }
    fn payload(&mut self, tag: &Tag, depth: usize) -> Result<(), Error> {
        if self.nodes >= self.max_nodes {
            return Err(self.error("node limit exceeded"));
        }
        self.nodes += 1;
        if matches!(tag, Tag::List(_) | Tag::Compound(_)) && depth >= self.max_depth {
            return Err(self.error("depth limit exceeded"));
        }
        match tag {
            Tag::End => {}
            Tag::Byte(v) => self.put(&[*v as u8])?,
            Tag::Short(v) => self.put(&v.to_le_bytes())?,
            Tag::Int(v) => self.int(*v)?,
            Tag::Long(v) => self.long(*v)?,
            Tag::Float(v) => self.put(&v.to_le_bytes())?,
            Tag::Double(v) => self.put(&v.to_le_bytes())?,
            Tag::ByteArray(v) => {
                self.count(v.len())?;
                self.put(v)?;
            }
            Tag::String(v) => self.string(v)?,
            Tag::List(values) => {
                let (id, mixed) =
                    scan_list(values).map_err(|reason| self.error(reason))?;
                if mixed {
                    return Err(
                        self.error("Bedrock NBT list elements must share one type")
                    );
                }
                self.put(&[id])?;
                self.count(values.len())?;
                if self.scalar_list(values, id)? {
                    return Ok(());
                }
                for value in values {
                    self.payload(value, depth + 1)?;
                }
            }
            Tag::Compound(values) => {
                for (name, value) in values {
                    if matches!(value, Tag::End) {
                        return Err(self.error("End cannot be a named value"));
                    }
                    self.put(&[value.id()])?;
                    self.string(name)?;
                    self.payload(value, depth + 1)?;
                }
                self.put(&[0])?;
            }
            Tag::IntArray(v) => {
                self.count(v.len())?;
                if self.network {
                    self.varint_array(v, 5, |x: &i32| {
                        u64::from(((x << 1) ^ (x >> 31)) as u32)
                    })?;
                } else {
                    self.fixed_array(v, |v: &i32| v.to_le_bytes())?;
                }
            }
            Tag::LongArray(v) => {
                self.count(v.len())?;
                if self.network {
                    self.varint_array(v, 10, |x: &i64| ((x << 1) ^ (x >> 63)) as u64)?;
                } else {
                    self.fixed_array(v, |v: &i64| v.to_le_bytes())?;
                }
            }
        }
        Ok(())
    }
    fn root(&mut self, name: &JavaString, tag: &Tag) -> Result<(), Error> {
        let id = tag.id();
        self.put(&[id])?;
        if id != 0 {
            self.string(name)?;
        }
        self.payload(tag, 0)
    }
}

fn read_bedrock(bytes: &[u8], limits: Limits, network: bool) -> Result<(NamedTag, usize), Error> {
    let mut reader = BedrockReader {
        bytes,
        offset: 0,
        limits,
        nodes: 0,
        network,
    };
    let root = reader.root()?;
    Ok((root, reader.offset))
}

fn write_bedrock_into(
    root: &NamedTag,
    limits: Limits,
    network: bool,
    out: &mut Vec<u8>,
) -> Result<(), Error> {
    write_bedrock_tag_into(&root.name, &root.tag, limits, network, out)
}

fn write_bedrock_tag_into(
    name: &JavaString,
    tag: &Tag,
    limits: Limits,
    network: bool,
    out: &mut Vec<u8>,
) -> Result<(), Error> {
    let start = out.len();
    let result = BedrockWriter {
        bytes: out,
        start,
        max_len: start.saturating_add(limits.max_bytes),
        max_nodes: limits.max_nodes,
        max_depth: limits.max_depth,
        nodes: 0,
        network,
    }
    .root(name, tag);
    if result.is_err() {
        out.truncate(start);
    }
    result
}

/// Read a Bedrock little-endian root (type, UTF-8 name, payload), as in world
/// saves, returning bytes consumed. A lone `0` reads as [`Tag::End`].
pub fn read_bedrock_named(bytes: &[u8], limits: Limits) -> Result<(NamedTag, usize), Error> {
    read_bedrock(bytes, limits, false)
}

/// Write a Bedrock little-endian root; see [`read_bedrock_named`].
pub fn write_bedrock_named(root: &NamedTag, limits: Limits) -> Result<Vec<u8>, Error> {
    let mut out = Vec::new();
    write_bedrock_named_into(root, limits, &mut out)?;
    Ok(out)
}

/// Append a Bedrock little-endian root. Limits and error offsets are relative
/// to the root; on error, `out`'s contents are unchanged.
pub(crate) fn write_bedrock_named_into(
    root: &NamedTag,
    limits: Limits,
    out: &mut Vec<u8>,
) -> Result<(), Error> {
    write_bedrock_into(root, limits, false, out)
}

/// Read a Bedrock network little-endian root (type, UTF-8 name — usually
/// empty — payload), as the Bedrock protocol carries NBT, returning bytes
/// consumed. A lone `0` is absent NBT and reads as [`Tag::End`].
pub fn read_bedrock_network(bytes: &[u8], limits: Limits) -> Result<(NamedTag, usize), Error> {
    read_bedrock(bytes, limits, true)
}

/// Write a Bedrock network little-endian root; see [`read_bedrock_network`].
pub fn write_bedrock_network(root: &NamedTag, limits: Limits) -> Result<Vec<u8>, Error> {
    let mut out = Vec::new();
    write_bedrock_network_into(root, limits, &mut out)?;
    Ok(out)
}

/// Append a Bedrock network little-endian root. Limits and error offsets are
/// relative to the root; on error, `out`'s contents are unchanged.
pub(crate) fn write_bedrock_network_into(
    root: &NamedTag,
    limits: Limits,
    out: &mut Vec<u8>,
) -> Result<(), Error> {
    write_bedrock_into(root, limits, true, out)
}

/// [`read_bedrock_named`] for a whole file: trailing bytes past the root
/// are refused, never ignored, so a torn or appended save cannot load as
/// its valid prefix. This is the exact-file spelling the saved-state
/// wrapper duplicated locally; it lives on the codec owner now.
pub fn read_bedrock_named_exact(
    bytes: &[u8],
    limits: Limits,
) -> Result<NamedTag, Error> {
    let (root, used) = read_bedrock_named(bytes, limits)?;
    if used != bytes.len() {
        return Err(Error {
            offset: used,
            reason: "trailing bytes after root tag",
        });
    }
    Ok(root)
}

/// [`read_bedrock_network`] for a whole buffer: trailing bytes past the
/// root are refused, as in [`read_bedrock_named_exact`].
#[cfg_attr(not(test), allow(dead_code))] // no external production caller
pub(crate) fn read_bedrock_network_exact(
    bytes: &[u8],
    limits: Limits,
) -> Result<NamedTag, Error> {
    let (root, used) = read_bedrock_network(bytes, limits)?;
    if used != bytes.len() {
        return Err(Error {
            offset: used,
            reason: "trailing bytes after root tag",
        });
    }
    Ok(root)
}

// ---------------------------------------------------------------------------
// Opaque Bedrock little-endian compound spans. Item extra data carries a
// fixed-LE root compound whose unknown entries (including non-UTF-8
// names, which the tree reader above refuses) must survive a merge
// byte-for-byte and in order, so this walker validates and splices raw
// spans without materialising a [`Tag`] tree. It is the single owner of
// the span logic the packet layer duplicated locally (`le_nbt_*`):
// name/string lengths are unsigned `u16` little-endian, exactly as
// the tree reader/writer above and [`bedrock_le_root_entries`] read
// them (Bedrock's LE string length is a `u16`; the packet walker
// this replaces read it signed and silently dropped item NBT whose
// name/string ran 32768..=65535 bytes, including compounds this
// module's own writer had just produced), collection lengths `i32`
// little-endian, nesting capped at [`BEDROCK_LE_MAX_DEPTH`].

/// Deepest container nesting the opaque span walker accepts, matching
/// the packet layer's item-NBT cap it replaces.
pub const BEDROCK_LE_MAX_DEPTH: u32 = 128;

struct LeSpan<'a> {
    bytes: &'a [u8],
    pos: usize,
}
impl LeSpan<'_> {
    fn error(&self, reason: &'static str) -> Error {
        Error {
            offset: self.pos,
            reason,
        }
    }
    fn take(&mut self, len: usize) -> Result<(), Error> {
        if self.bytes.len().saturating_sub(self.pos) < len {
            return Err(self.error("truncated Bedrock LE NBT"));
        }
        self.pos += len;
        Ok(())
    }
    /// Advance past a `u16`-LE-length name/string, returning the byte
    /// range of the name itself (not validated as UTF-8: unknown keys
    /// must survive a merge byte-for-byte).
    fn name_span(&mut self) -> Result<(usize, usize), Error> {
        self.take(2)?;
        let len = u16::from_le_bytes([
            self.bytes[self.pos - 2],
            self.bytes[self.pos - 1],
        ]);
        let start = self.pos;
        self.take(len as usize)?;
        Ok((start, self.pos))
    }
    fn count(&mut self) -> Result<i32, Error> {
        self.take(4)?;
        Ok(i32::from_le_bytes(
            self.bytes[self.pos - 4..self.pos].try_into().unwrap(),
        ))
    }
    fn payload(&mut self, tag: u8, depth: u32) -> Result<(), Error> {
        if depth > BEDROCK_LE_MAX_DEPTH {
            return Err(self.error("Bedrock LE NBT nested too deep"));
        }
        match tag {
            1 => self.take(1),
            2 => self.take(2),
            3 | 5 => self.take(4),
            4 | 6 => self.take(8),
            7 | 11 | 12 => {
                let len = self.count()?;
                if len < 0 {
                    return Err(
                        self.error("negative Bedrock LE NBT array length")
                    );
                }
                let each = match tag {
                    7 => 1usize,
                    11 => 4,
                    _ => 8,
                };
                let size = (len as usize)
                    .checked_mul(each)
                    .ok_or_else(|| self.error("Bedrock LE NBT array too large"))?;
                self.take(size)
            }
            8 => self.name_span().map(|_| ()),
            9 => {
                self.take(1)?;
                let element = self.bytes[self.pos - 1];
                let len = self.count()?;
                if len < 0 || element > 12 || (len > 0 && element == 0) {
                    return Err(self.error("bad Bedrock LE NBT list header"));
                }
                // Every element costs at least one byte (an empty
                // compound's End tag is that byte), so a count past
                // the remaining bytes is truncated.
                if len as usize > self.bytes.len().saturating_sub(self.pos)
                    && element != 0
                {
                    return Err(self.error("truncated Bedrock LE NBT list"));
                }
                // Fixed-width scalar elements are skipped as one span
                // instead of a recursive `payload` call per element:
                // their contents are never inspected, so a long
                // int/long list otherwise pays a call and a bounds
                // check per element just to validate its length. The
                // refusals stay where the per-element walk reported
                // them: the depth check fires before the body, only
                // when an element exists to check, and a body short
                // of whole elements fails at the first incomplete
                // element, not at the body's start.
                if let Some(width) = match element {
                    1 => Some(1),
                    2 => Some(2),
                    3 | 5 => Some(4),
                    4 | 6 => Some(8),
                    _ => None,
                } {
                    if len > 0 && depth + 1 > BEDROCK_LE_MAX_DEPTH {
                        return Err(
                            self.error("Bedrock LE NBT nested too deep")
                        );
                    }
                    let whole =
                        self.bytes.len().saturating_sub(self.pos) / width;
                    if len as usize > whole {
                        self.pos += whole * width;
                        return Err(self.error("truncated Bedrock LE NBT"));
                    }
                    self.pos += len as usize * width;
                    return Ok(());
                }
                for _ in 0..len {
                    self.payload(element, depth + 1)?;
                }
                Ok(())
            }
            10 => loop {
                self.take(1)?;
                let entry = self.bytes[self.pos - 1];
                if entry == 0 {
                    return Ok(());
                }
                if entry > 12 {
                    return Err(self.error("bad Bedrock LE NBT tag"));
                }
                self.name_span()?;
                self.payload(entry, depth + 1)?;
            },
            _ => Err(self.error("bad Bedrock LE NBT tag")),
        }
    }
}

/// Validate one fixed-LE root compound starting at `pos`, returning the
/// offset just past it. Nothing is materialised; unknown entries and
/// non-UTF-8 names validate as spans, exactly as the packet layer's
/// local walker accepted them before an item stack's NBT is emitted.
pub fn bedrock_le_compound_end(
    bytes: &[u8],
    pos: usize,
) -> Result<usize, Error> {
    if bytes.get(pos) != Some(&10) {
        return Err(Error {
            offset: pos,
            reason: "Bedrock LE NBT root is not a compound",
        });
    }
    let mut span = LeSpan {
        bytes,
        pos: pos + 1,
    };
    span.name_span()?;
    span.payload(10, 0)?;
    Ok(span.pos)
}

/// Whether a validated fixed-LE root compound holds at least one entry
/// (header immediately followed by the End tag = empty, which the
/// Bedrock protocol encodes as no NBT at all). Callers validate with
/// [`bedrock_le_compound_end`] first; anything unparseable here reads
/// as empty so writers fail closed.
pub fn bedrock_le_compound_has_entries(bytes: &[u8]) -> bool {
    // Fail closed on the whole span, not just the header and first
    // tag byte: a truncated first entry (or trailing bytes past the
    // root) is unparseable, never "has entries", even when a caller
    // skipped the [`bedrock_le_compound_end`] validation above.
    if !matches!(bedrock_le_compound_end(bytes, 0), Ok(end) if end == bytes.len()) {
        return false;
    }
    let mut span = LeSpan { bytes, pos: 1 };
    if span.name_span().is_err() {
        return false;
    }
    bytes
        .get(span.pos)
        .is_some_and(|tag| (1..=12).contains(tag))
}

/// Strict fixed-LE root-compound audit walk: the root compound's
/// `(tag, key)` entries in stored order, or `None` for anything that
/// is not exactly one well-formed compound with an empty root name
/// and no trailing bytes. Every tag (1..=12), length and nested
/// compound/list is walked; duplicate keys in any compound,
/// negative lengths, a list element tag of 0 with elements, unknown
/// tags, truncation and nesting past 64 are all malformed. String
/// payloads are length-checked only (their contents are semantics
/// for the caller), but compound keys must be valid UTF-8. This is
/// the structural audit the creative-catalog registry duplicated
/// locally (`le_nbt_root_entries`); it lives on the codec owner now
/// so stored payloads are walked by the same owner that reads them.
pub fn bedrock_le_root_entries(bytes: &[u8]) -> Option<Vec<(u8, &[u8])>> {
    struct Rd<'a> {
        b: &'a [u8],
        p: usize,
    }
    impl<'a> Rd<'a> {
        fn take(&mut self, n: usize) -> Option<&'a [u8]> {
            let out = self.b.get(self.p..self.p.checked_add(n)?)?;
            self.p += n;
            Some(out)
        }
        fn u8(&mut self) -> Option<u8> {
            Some(self.take(1)?[0])
        }
        fn i32le(&mut self) -> Option<i32> {
            Some(i32::from_le_bytes(self.take(4)?.try_into().ok()?))
        }
        fn text_bytes(&mut self) -> Option<&'a [u8]> {
            let n = u16::from_le_bytes(self.take(2)?.try_into().ok()?) as usize;
            self.take(n)
        }
        fn payload(&mut self, tag: u8, depth: usize) -> Option<()> {
            if depth > 64 {
                return None;
            }
            match tag {
                1 => {
                    self.take(1)?;
                }
                2 => {
                    self.take(2)?;
                }
                3 | 5 => {
                    self.take(4)?;
                }
                4 | 6 => {
                    self.take(8)?;
                }
                7 => {
                    let n = usize::try_from(self.i32le()?).ok()?;
                    self.take(n)?;
                }
                8 => {
                    self.text_bytes()?;
                }
                9 => {
                    let elem = self.u8()?;
                    let n = self.i32le()?;
                    if n < 0 || elem > 12 || (n > 0 && elem == 0) {
                        return None;
                    }
                    for _ in 0..n {
                        self.payload(elem, depth + 1)?;
                    }
                }
                10 => {
                    self.compound(depth + 1)?;
                }
                11 => {
                    let n = usize::try_from(self.i32le()?).ok()?;
                    self.take(n.checked_mul(4)?)?;
                }
                12 => {
                    let n = usize::try_from(self.i32le()?).ok()?;
                    self.take(n.checked_mul(8)?)?;
                }
                _ => return None,
            }
            Some(())
        }
        fn compound(&mut self, depth: usize) -> Option<Vec<(u8, &'a [u8])>> {
            let mut entries: Vec<(u8, &[u8])> = Vec::new();
            // Duplicate check: a linear scan is cheapest for the few
            // entries a real compound holds, but a crafted compound
            // with tens of thousands of tiny entries made the audit
            // quadratic in its input (a ~1 MiB payload of 100k
            // entries took billions of key comparisons), so past a
            // small threshold the seen keys move into a set.
            let mut seen: Option<std::collections::HashSet<&'a [u8]>> = None;
            loop {
                let tag = self.u8()?;
                if tag == 0 {
                    return Some(entries);
                }
                if tag > 12 {
                    return None;
                }
                let key = self.text_bytes()?;
                std::str::from_utf8(key).ok()?;
                let duplicate = match &mut seen {
                    Some(seen) => !seen.insert(key),
                    None if entries.len() >= 32 => {
                        let mut set: std::collections::HashSet<&'a [u8]> =
                            entries.iter().map(|(_, k)| *k).collect();
                        let duplicate = !set.insert(key);
                        seen = Some(set);
                        duplicate
                    }
                    None => entries.iter().any(|(_, k)| *k == key),
                };
                if duplicate {
                    return None;
                }
                entries.push((tag, key));
                self.payload(tag, depth)?;
            }
        }
    }
    let mut r = Rd { b: bytes, p: 0 };
    if r.u8()? != 10 || !r.text_bytes()?.is_empty() {
        return None;
    }
    let entries = r.compound(0)?;
    (r.p == bytes.len()).then_some(entries)
}

/// Insert/replace/remove one top-level entry in a fixed-LE root
/// compound without disturbing anything else. Unknown entries —
/// including non-UTF-8 names — are preserved byte-for-byte and in
/// order; a replaced key keeps its original position (later duplicates
/// of it are dropped), a new key is appended, `entry: None` removes
/// the key. `entry` is the complete named entry (tag byte + `u16`-LE
/// name + payload) and must be named `key`. Returns `None` for the
/// canonical no-NBT form (no compound, or a compound left empty).
/// Malformed compound/entry is an error, never a partial compound:
/// callers fail closed and emit no NBT. Error offsets are relative
/// to the compound or entry that is malformed.
pub fn bedrock_le_compound_merge_entry(
    compound: Option<&[u8]>,
    key: &str,
    entry: Option<&[u8]>,
) -> Result<Option<Vec<u8>>, Error> {
    if key.is_empty() {
        return Err(Error {
            offset: 0,
            reason: "empty Bedrock LE NBT merge key",
        });
    }
    if let Some(entry) = entry {
        if entry.is_empty() {
            return Err(Error {
                offset: 0,
                reason: "truncated Bedrock LE NBT merge entry",
            });
        }
        // Validate the entry in place, once, and check it really
        // carries `key`; errors report entry offsets, as compound
        // errors report compound offsets. This used to copy the
        // entry into a synthetic root, walk that, then walk the
        // entry again to find where its one payload ends.
        let tag = entry[0];
        if tag == 0 {
            return Err(Error {
                offset: entry.len(),
                reason: "trailing bytes in Bedrock LE NBT merge entry",
            });
        }
        if tag > 12 {
            return Err(Error {
                offset: 1,
                reason: "bad Bedrock LE NBT tag",
            });
        }
        let mut span = LeSpan {
            bytes: entry,
            pos: 1,
        };
        let (name_start, name_end) = span.name_span()?;
        span.payload(tag, 1)?;
        let entry_end = span.pos;
        // Bytes past the one entry are validated as further compound
        // entries before the name and trailing checks below, so a
        // malformed trailing entry reports its own error exactly as
        // the synthetic root did, while a second well-formed entry
        // is trailing bytes, never spliced in beside `key`. A valid
        // entry has no such bytes, so this loop does not run for it.
        while span.pos < entry.len() {
            span.take(1)?;
            let trailing_tag = entry[span.pos - 1];
            if trailing_tag == 0 {
                return Err(Error {
                    offset: entry.len(),
                    reason: "trailing bytes in Bedrock LE NBT merge entry",
                });
            }
            if trailing_tag > 12 {
                return Err(Error {
                    offset: span.pos,
                    reason: "bad Bedrock LE NBT tag",
                });
            }
            span.name_span()?;
            span.payload(trailing_tag, 1)?;
        }
        if &entry[name_start..name_end] != key.as_bytes() {
            return Err(Error {
                offset: name_start,
                reason: "Bedrock LE NBT merge entry name != key",
            });
        }
        if entry_end != entry.len() {
            return Err(Error {
                offset: entry_end,
                reason: "trailing bytes in Bedrock LE NBT merge entry",
            });
        }
    }
    let Some(compound) = compound else {
        return Ok(entry.map(|entry| {
            let mut out = Vec::with_capacity(entry.len().saturating_add(4));
            out.extend_from_slice(&[10, 0, 0]);
            out.extend_from_slice(entry);
            out.push(0);
            out
        }));
    };
    // Validate and splice in one walk: this used to walk the whole
    // compound with `bedrock_le_compound_end` first, then walk it
    // again entry by entry to build the output. A malformed entry
    // still errors with the same offset and reason, and the partial
    // output is dropped, never returned.
    if compound.first() != Some(&10) {
        return Err(Error {
            offset: 0,
            reason: "Bedrock LE NBT root is not a compound",
        });
    }
    // Root header (tag + name) is preserved verbatim.
    let mut span = LeSpan {
        bytes: compound,
        pos: 1,
    };
    span.name_span()?;
    let mut out = Vec::with_capacity(compound.len().saturating_add(entry.map_or(0, <[u8]>::len)));
    out.extend_from_slice(&compound[..span.pos]);
    let mut placed = false;
    let mut kept = 0usize;
    loop {
        let entry_start = span.pos;
        span.take(1)?;
        let tag = compound[span.pos - 1];
        if tag == 0 {
            if span.pos != compound.len() {
                return Err(Error {
                    offset: compound.len(),
                    reason: "trailing bytes after Bedrock LE NBT root compound",
                });
            }
            break;
        }
        if tag > 12 {
            return Err(Error {
                offset: span.pos,
                reason: "bad Bedrock LE NBT tag",
            });
        }
        let (name_start, name_end) = span.name_span()?;
        span.payload(tag, 1)?;
        if &compound[name_start..name_end] == key.as_bytes() {
            if !placed {
                if let Some(entry) = entry {
                    out.extend_from_slice(entry);
                    kept += 1;
                }
                placed = true;
            }
            // Duplicate keys past the first are dropped.
        } else {
            out.extend_from_slice(&compound[entry_start..span.pos]);
            kept += 1;
        }
    }
    if !placed && let Some(entry) = entry {
        out.extend_from_slice(entry);
        kept += 1;
    }
    if kept == 0 {
        return Ok(None);
    }
    out.push(0);
    Ok(Some(out))
}

impl Tag {
    /// This tag as a Bedrock little-endian named root; see
    /// [`write_bedrock_named`]. The one-call spelling saved-state callers
    /// used on their local record model, on the single codec owner.
    #[cfg_attr(not(test), allow(dead_code))] // no external production caller
    pub(crate) fn to_bedrock_bytes(&self, name: &str, limits: Limits) -> Result<Vec<u8>, Error> {
        let mut out = Vec::new();
        write_bedrock_tag_into(&name.into(), self, limits, false, &mut out)?;
        Ok(out)
    }
    /// This tag as a Bedrock network little-endian named root; see
    /// [`write_bedrock_network`].
    #[cfg_attr(not(test), allow(dead_code))] // no external production caller
    pub(crate) fn to_bedrock_network_bytes(
        &self,
        name: &str,
        limits: Limits,
    ) -> Result<Vec<u8>, Error> {
        let mut out = Vec::new();
        write_bedrock_tag_into(&name.into(), self, limits, true, &mut out)?;
        Ok(out)
    }
    /// A Bedrock little-endian named root read back; see
    /// [`read_bedrock_named`].
    #[cfg_attr(not(test), allow(dead_code))] // no external production caller
    pub(crate) fn from_bedrock_bytes(
        bytes: &[u8],
        limits: Limits,
    ) -> Result<(NamedTag, usize), Error> {
        read_bedrock_named(bytes, limits)
    }
    /// A Bedrock network little-endian named root read back; see
    /// [`read_bedrock_network`].
    #[cfg_attr(not(test), allow(dead_code))] // no external production caller
    pub(crate) fn from_bedrock_network_bytes(
        bytes: &[u8],
        limits: Limits,
    ) -> Result<(NamedTag, usize), Error> {
        read_bedrock_network(bytes, limits)
    }
}

// ---------------------------------------------------------------------------
// Streaming Bedrock network writer. The tree writer above emits compound
// entries in [`Compound`]'s sorted key order; block-entity NBT in the
// packet layer is built field by field in PocketMine order (`id`, `x`,
// `y`, `z`, `isMovable`, `Items`, ...) and its bytes are pinned by wire
// tests, so that layer kept a local streaming `NbtWriter` duplicate.
// This is that writer on the codec owner, byte for byte: tag byte +
// varuint-length name, zigzag-varint `Int`/`Long`/list lengths,
// fixed little-endian `Short`/`Float`/`Double`, varuint-length strings.
// Infallible like the local writer it replaces: names/values are `&str`
// and scalars the caller already holds, so there is no length or UTF-8
// failure to report; collection lengths saturate at `i32::MAX`
// (the widest length the Bedrock reader accepts) instead of
// wrapping past it into a header no reader can take, and array
// bodies truncate to the length their header declares.

/// Streaming writer for one Bedrock network-LE NBT root, in caller
/// (insertion) order. See [`write_bedrock_network`] for the tree form.
#[derive(Clone, Debug, Default)]
pub struct BedrockNetworkWriter {
    bytes: Vec<u8>,
}

impl BedrockNetworkWriter {
    #[cfg_attr(not(test), allow(dead_code))] // no external production caller
    pub(crate) fn new() -> Self {
        Self::default()
    }
    pub fn with_capacity(capacity: usize) -> Self {
        Self {
            bytes: Vec::with_capacity(capacity),
        }
    }
    /// The bytes written so far.
    #[cfg_attr(not(test), allow(dead_code))] // no external production caller
    pub(crate) fn as_bytes(&self) -> &[u8] {
        &self.bytes
    }
    pub fn into_bytes(self) -> Vec<u8> {
        self.bytes
    }
    fn var_u64(&mut self, mut value: u64) {
        // Encode into a stack buffer and append once: a varint is at
        // most ten bytes, and this runs for every name, string, count
        // and int/long the packet layer streams, so the per-byte
        // `push` capacity checks were paid on every one of them.
        let mut buf = [0u8; 10];
        let mut used = 0;
        loop {
            buf[used] = (value as u8 & 0x7f) | if value > 0x7f { 0x80 } else { 0 };
            used += 1;
            value >>= 7;
            if value == 0 {
                break;
            }
        }
        self.bytes.extend_from_slice(&buf[..used]);
    }
    fn zigzag_i64(&mut self, value: i64) {
        self.var_u64(((value << 1) ^ (value >> 63)) as u64);
    }
    /// A collection length header: zigzag, saturated at `i32::MAX`.
    fn count(&mut self, len: usize) {
        self.zigzag_i64(len.min(i32::MAX as usize) as i64);
    }
    /// A varuint-length UTF-8 name/string body (no tag byte).
    #[cfg_attr(not(test), allow(dead_code))] // no external production caller
    pub(crate) fn name(&mut self, name: &str) {
        // Reserve the length prefix and the body together, so a name
        // that outgrows the buffer reallocates once, not once for the
        // prefix and again for the body.
        self.bytes.reserve(name.len().saturating_add(10));
        self.var_u64(name.len() as u64);
        self.bytes.extend_from_slice(name.as_bytes());
    }
    /// A named-entry header: tag byte + name.
    #[cfg_attr(not(test), allow(dead_code))] // no external production caller
    pub(crate) fn tag(&mut self, tag: u8, name: &str) {
        self.bytes.push(tag);
        self.name(name);
    }
    /// The root compound header (tag 10 + root name, usually empty).
    pub fn root_compound(&mut self, name: &str) {
        self.tag(10, name);
    }
    pub fn byte(&mut self, name: &str, value: i8) {
        self.tag(1, name);
        self.bytes.push(value as u8);
    }
    pub fn short(&mut self, name: &str, value: i16) {
        self.tag(2, name);
        self.bytes.extend_from_slice(&value.to_le_bytes());
    }
    pub fn int(&mut self, name: &str, value: i32) {
        self.tag(3, name);
        self.zigzag_i64(i64::from(value));
    }
    #[cfg_attr(not(test), allow(dead_code))] // no external production caller
    pub(crate) fn long(&mut self, name: &str, value: i64) {
        self.tag(4, name);
        self.zigzag_i64(value);
    }
    #[cfg_attr(not(test), allow(dead_code))] // no external production caller
    pub(crate) fn float(&mut self, name: &str, value: f32) {
        self.tag(5, name);
        self.bytes.extend_from_slice(&value.to_le_bytes());
    }
    #[cfg_attr(not(test), allow(dead_code))] // no external production caller
    pub(crate) fn double(&mut self, name: &str, value: f64) {
        self.tag(6, name);
        self.bytes.extend_from_slice(&value.to_le_bytes());
    }
    pub fn string(&mut self, name: &str, value: &str) {
        self.tag(8, name);
        self.name(value);
    }
    /// Open a nested compound entry; close it with [`Self::end`].
    pub fn compound_start(&mut self, name: &str) {
        self.tag(10, name);
    }
    /// Open a list entry: element tag + zigzag length, then that many
    /// element payloads (compound elements are entry bodies closed by
    /// [`Self::end`]).
    pub fn list_start(&mut self, name: &str, element_tag: u8, len: usize) {
        self.tag(9, name);
        self.bytes.push(element_tag);
        self.count(len);
    }
    /// The End byte closing the innermost compound (or root).
    pub fn end(&mut self) {
        self.bytes.push(0);
    }
    /// A named byte-array entry: zigzag length, then the raw bytes,
    /// as the tree writer emits [`Tag::ByteArray`].
    #[cfg_attr(not(test), allow(dead_code))] // no external production caller
    pub(crate) fn byte_array(&mut self, name: &str, value: &[u8]) {
        self.tag(7, name);
        self.count(value.len());
        self.bytes
            .extend_from_slice(&value[..value.len().min(i32::MAX as usize)]);
    }
    /// A named int-array entry: zigzag length, then zigzag elements.
    #[cfg_attr(not(test), allow(dead_code))] // no external production caller
    pub(crate) fn int_array(&mut self, name: &str, value: &[i32]) {
        self.tag(11, name);
        self.count(value.len());
        for item in &value[..value.len().min(i32::MAX as usize)] {
            self.zigzag_i64(i64::from(*item));
        }
    }
    /// A named long-array entry: zigzag length, then zigzag elements.
    #[cfg_attr(not(test), allow(dead_code))] // no external production caller
    pub(crate) fn long_array(&mut self, name: &str, value: &[i64]) {
        self.tag(12, name);
        self.count(value.len());
        for item in &value[..value.len().min(i32::MAX as usize)] {
            self.zigzag_i64(*item);
        }
    }
    // Unnamed list-element payloads, for the elements after
    // [`Self::list_start`] whose type is not compound (compound
    // elements are entry bodies closed by [`Self::end`]). Without
    // these, a caller writing a string/int list (sherds, lore, ...)
    // hand-rolls varints beside the owner again.
    /// One unnamed byte list element.
    #[cfg_attr(not(test), allow(dead_code))] // no external production caller
    pub(crate) fn element_byte(&mut self, value: i8) {
        self.bytes.push(value as u8);
    }
    /// One unnamed short list element (fixed little-endian).
    #[cfg_attr(not(test), allow(dead_code))] // no external production caller
    pub(crate) fn element_short(&mut self, value: i16) {
        self.bytes.extend_from_slice(&value.to_le_bytes());
    }
    /// One unnamed int list element (zigzag varint).
    #[cfg_attr(not(test), allow(dead_code))] // no external production caller
    pub(crate) fn element_int(&mut self, value: i32) {
        self.zigzag_i64(i64::from(value));
    }
    /// One unnamed long list element (zigzag varint).
    #[cfg_attr(not(test), allow(dead_code))] // no external production caller
    pub(crate) fn element_long(&mut self, value: i64) {
        self.zigzag_i64(value);
    }
    /// One unnamed float list element (fixed little-endian).
    #[cfg_attr(not(test), allow(dead_code))] // no external production caller
    pub(crate) fn element_float(&mut self, value: f32) {
        self.bytes.extend_from_slice(&value.to_le_bytes());
    }
    /// One unnamed double list element (fixed little-endian).
    #[cfg_attr(not(test), allow(dead_code))] // no external production caller
    pub(crate) fn element_double(&mut self, value: f64) {
        self.bytes.extend_from_slice(&value.to_le_bytes());
    }
    /// One unnamed string list element (varuint-length UTF-8 body).
    #[cfg_attr(not(test), allow(dead_code))] // no external production caller
    pub(crate) fn element_string(&mut self, value: &str) {
        self.name(value);
    }
    /// One unnamed byte-array list element (zigzag length + raw bytes).
    #[cfg_attr(not(test), allow(dead_code))] // no external production caller
    pub(crate) fn element_byte_array(&mut self, value: &[u8]) {
        self.count(value.len());
        self.bytes
            .extend_from_slice(&value[..value.len().min(i32::MAX as usize)]);
    }
    /// One unnamed int-array list element (zigzag length + elements).
    #[cfg_attr(not(test), allow(dead_code))] // no external production caller
    pub(crate) fn element_int_array(&mut self, value: &[i32]) {
        self.count(value.len());
        for item in &value[..value.len().min(i32::MAX as usize)] {
            self.zigzag_i64(i64::from(*item));
        }
    }
    /// One unnamed long-array list element (zigzag length + elements).
    #[cfg_attr(not(test), allow(dead_code))] // no external production caller
    pub(crate) fn element_long_array(&mut self, value: &[i64]) {
        self.count(value.len());
        for item in &value[..value.len().min(i32::MAX as usize)] {
            self.zigzag_i64(*item);
        }
    }
    /// Open one unnamed nested-list element: element tag + zigzag
    /// length, then that many element payloads, exactly as the tree
    /// writer emits a `Tag::List` inside a `Tag::List`.
    #[cfg_attr(not(test), allow(dead_code))] // no external production caller
    pub(crate) fn element_list_start(&mut self, element_tag: u8, len: usize) {
        self.bytes.push(element_tag);
        self.count(len);
    }
}

// ---------------------------------------------------------------------------
// Streaming Bedrock little-endian writer, [`BedrockNetworkWriter`]'s
// fixed-width twin. Item extra data is a fixed-LE root compound built
// entry by entry in caller order (a `Trim{Material, Pattern}` splice
// entry, an `ench` list, ...), and that layer still hand-rolls the
// entry bytes beside the owner (`bedrock_trim_nbt_entry`'s local
// `named` helper: tag byte + `u16`-LE name + `u16`-LE string);
// no production caller has adopted this writer yet, so the
// duplicate is NOT deleted and this is test-only surface. It
// matches that builder byte for byte: tag byte + `u16`-LE
// name, fixed little-endian scalars, `i32`-LE collection lengths,
// `u16`-LE strings. Infallible like the network writer: a name or
// string past the `u16` length cap is cut at a UTF-8 char boundary
// (the local entry builder's cap), never wrapped modulo 65536, so
// the length prefix always agrees with the body that follows it;
// collection lengths likewise saturate at `i32::MAX` (array bodies
// truncate to the declared length) instead of wrapping negative;
// the tree writer above stays the refusing form.

/// Streaming writer for one Bedrock little-endian NBT root or entry,
/// in caller (insertion) order. See [`write_bedrock_named`] for the
/// tree form.
#[derive(Clone, Debug, Default)]
#[cfg_attr(not(test), allow(dead_code))] // no external production caller
pub(crate) struct BedrockLeWriter {
    bytes: Vec<u8>,
}

#[cfg_attr(not(test), allow(dead_code))] // no external production caller
impl BedrockLeWriter {
    pub(crate) fn new() -> Self {
        Self::default()
    }
    pub(crate) fn with_capacity(capacity: usize) -> Self {
        Self {
            bytes: Vec::with_capacity(capacity),
        }
    }
    /// The bytes written so far.
    pub(crate) fn as_bytes(&self) -> &[u8] {
        &self.bytes
    }
    pub(crate) fn into_bytes(self) -> Vec<u8> {
        self.bytes
    }
    /// A `u16`-LE-length UTF-8 name/string body (no tag byte), cut
    /// at a char boundary past the `u16` cap.
    pub(crate) fn name(&mut self, name: &str) {
        let mut end = name.len().min(u16::MAX as usize);
        while end > 0 && !name.is_char_boundary(end) {
            end -= 1;
        }
        self.bytes
            .extend_from_slice(&(end as u16).to_le_bytes());
        self.bytes.extend_from_slice(&name.as_bytes()[..end]);
    }
    /// A collection length header: `i32`-LE, saturated at `i32::MAX`.
    fn count(&mut self, len: usize) {
        self.bytes
            .extend_from_slice(&(len.min(i32::MAX as usize) as i32).to_le_bytes());
    }
    /// A named-entry header: tag byte + name.
    pub(crate) fn tag(&mut self, tag: u8, name: &str) {
        self.bytes.push(tag);
        self.name(name);
    }
    /// The root compound header (tag 10 + root name, usually empty).
    pub(crate) fn root_compound(&mut self, name: &str) {
        self.tag(10, name);
    }
    pub(crate) fn byte(&mut self, name: &str, value: i8) {
        self.tag(1, name);
        self.bytes.push(value as u8);
    }
    pub(crate) fn short(&mut self, name: &str, value: i16) {
        self.tag(2, name);
        self.bytes.extend_from_slice(&value.to_le_bytes());
    }
    pub(crate) fn int(&mut self, name: &str, value: i32) {
        self.tag(3, name);
        self.bytes.extend_from_slice(&value.to_le_bytes());
    }
    pub(crate) fn long(&mut self, name: &str, value: i64) {
        self.tag(4, name);
        self.bytes.extend_from_slice(&value.to_le_bytes());
    }
    pub(crate) fn float(&mut self, name: &str, value: f32) {
        self.tag(5, name);
        self.bytes.extend_from_slice(&value.to_le_bytes());
    }
    pub(crate) fn double(&mut self, name: &str, value: f64) {
        self.tag(6, name);
        self.bytes.extend_from_slice(&value.to_le_bytes());
    }
    pub(crate) fn string(&mut self, name: &str, value: &str) {
        self.tag(8, name);
        self.name(value);
    }
    /// Open a nested compound entry; close it with [`Self::end`].
    pub(crate) fn compound_start(&mut self, name: &str) {
        self.tag(10, name);
    }
    /// Open a list entry: element tag + `i32`-LE length, then that
    /// many element payloads (compound elements are entry bodies
    /// closed by [`Self::end`]).
    pub(crate) fn list_start(&mut self, name: &str, element_tag: u8, len: usize) {
        self.tag(9, name);
        self.bytes.push(element_tag);
        self.count(len);
    }
    /// The End byte closing the innermost compound (or root).
    pub(crate) fn end(&mut self) {
        self.bytes.push(0);
    }
    /// A named byte-array entry: `i32`-LE length, then the raw
    /// bytes, as the tree writer emits [`Tag::ByteArray`].
    pub(crate) fn byte_array(&mut self, name: &str, value: &[u8]) {
        self.tag(7, name);
        self.count(value.len());
        self.bytes
            .extend_from_slice(&value[..value.len().min(i32::MAX as usize)]);
    }
    /// A named int-array entry: `i32`-LE length, then LE elements.
    pub(crate) fn int_array(&mut self, name: &str, value: &[i32]) {
        self.tag(11, name);
        self.count(value.len());
        for item in &value[..value.len().min(i32::MAX as usize)] {
            self.bytes.extend_from_slice(&item.to_le_bytes());
        }
    }
    /// A named long-array entry: `i32`-LE length, then LE elements.
    pub(crate) fn long_array(&mut self, name: &str, value: &[i64]) {
        self.tag(12, name);
        self.count(value.len());
        for item in &value[..value.len().min(i32::MAX as usize)] {
            self.bytes.extend_from_slice(&item.to_le_bytes());
        }
    }
    // Unnamed list-element payloads, for the elements after
    // [`Self::list_start`] whose type is not compound (compound
    // elements are entry bodies closed by [`Self::end`]).
    /// One unnamed byte list element.
    pub(crate) fn element_byte(&mut self, value: i8) {
        self.bytes.push(value as u8);
    }
    /// One unnamed short list element (fixed little-endian).
    pub(crate) fn element_short(&mut self, value: i16) {
        self.bytes.extend_from_slice(&value.to_le_bytes());
    }
    /// One unnamed int list element (fixed little-endian).
    pub(crate) fn element_int(&mut self, value: i32) {
        self.bytes.extend_from_slice(&value.to_le_bytes());
    }
    /// One unnamed long list element (fixed little-endian).
    pub(crate) fn element_long(&mut self, value: i64) {
        self.bytes.extend_from_slice(&value.to_le_bytes());
    }
    /// One unnamed float list element (fixed little-endian).
    pub(crate) fn element_float(&mut self, value: f32) {
        self.bytes.extend_from_slice(&value.to_le_bytes());
    }
    /// One unnamed double list element (fixed little-endian).
    pub(crate) fn element_double(&mut self, value: f64) {
        self.bytes.extend_from_slice(&value.to_le_bytes());
    }
    /// One unnamed string list element (`u16`-LE-length UTF-8 body).
    pub(crate) fn element_string(&mut self, value: &str) {
        self.name(value);
    }
    /// One unnamed byte-array list element (`i32`-LE length + raw).
    pub(crate) fn element_byte_array(&mut self, value: &[u8]) {
        self.count(value.len());
        self.bytes
            .extend_from_slice(&value[..value.len().min(i32::MAX as usize)]);
    }
    /// One unnamed int-array list element (`i32`-LE length + LE).
    pub(crate) fn element_int_array(&mut self, value: &[i32]) {
        self.count(value.len());
        for item in &value[..value.len().min(i32::MAX as usize)] {
            self.bytes.extend_from_slice(&item.to_le_bytes());
        }
    }
    /// One unnamed long-array list element (`i32`-LE length + LE).
    pub(crate) fn element_long_array(&mut self, value: &[i64]) {
        self.count(value.len());
        for item in &value[..value.len().min(i32::MAX as usize)] {
            self.bytes.extend_from_slice(&item.to_le_bytes());
        }
    }
    /// Open one unnamed nested-list element: element tag + `i32`-LE
    /// length, then that many element payloads, exactly as the tree
    /// writer emits a `Tag::List` inside a `Tag::List`.
    pub(crate) fn element_list_start(&mut self, element_tag: u8, len: usize) {
        self.bytes.push(element_tag);
        self.count(len);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    /// SnbtGrammar: a compound, list or typed array may end with one comma; a
    /// comma alone or two in a row are errors.
    #[test]
    fn snbt_takes_one_trailing_comma() {
        let parse = |s: &str| parse_snbt(s).map(|(t, _)| t);
        assert_eq!(parse("{a:1b,}"), parse("{a:1b}"));
        assert_eq!(parse("[1, 2 ,]"), parse("[1,2]"));
        assert_eq!(parse("[I;1,2,]"), parse("[I;1,2]"));
        assert_eq!(parse("{a:[{},],}"), parse("{a:[{}]}"));
        for bad in ["{,}", "[,]", "[I;,]", "{a:1b,,}", "[1,,2]", "[1,,]"] {
            assert!(parse(bad).is_err(), "{bad}");
        }
    }
    /// `NbtIo.write` (`StringFallbackDataOutput`) writes a string too long for
    /// modified UTF-8 empty and goes on (#5064); the network writer refuses
    /// it. Vanilla 26.3's bytes for `{s: 32768 x U+0000}` (65536 encoded).
    #[test]
    fn the_disk_writer_empties_a_string_too_long_for_modified_utf8() {
        let long = Tag::String(JavaString(vec![0; 32768]));
        let root = NamedTag {
            name: "".into(),
            tag: Tag::compound([("s", long.clone())]),
        };
        assert_eq!(
            write_named(&root, Limits::saved()).unwrap(),
            [0x0a, 0, 0, 0x08, 0, 1, b's', 0, 0, 0]
        );
        assert!(write_network(&root.tag, Limits::saved()).is_err());
        // The rest of the tree is kept.
        let root = NamedTag {
            name: "".into(),
            tag: Tag::compound([
                ("before", Tag::String("kept".into())),
                ("long", long),
                ("after", Tag::Int(7)),
            ]),
        };
        let bytes = write_named(&root, Limits::saved()).unwrap();
        let back = read_named(&bytes, Limits::saved()).unwrap().0.tag;
        assert_eq!(back.get("before"), Some(&Tag::String("kept".into())));
        assert_eq!(back.get("long"), Some(&Tag::String("".into())));
        assert_eq!(back.get("after"), Some(&Tag::Int(7)));
    }
    /// `NbtIo.readUnnamedTag` skips the root's name unread
    /// (`StringTag.skipString`), so a name that isn't modified UTF-8 still
    /// loads (#5064). Vanilla 26.3 reads these bytes the same way.
    #[test]
    fn a_root_name_that_is_not_modified_utf8_is_skipped() {
        let hex = |s: &str| -> Vec<u8> {
            (0..s.len())
                .step_by(2)
                .map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap())
                .collect()
        };
        let (root, used) = read_named(&hex("0a0002ffff00"), Limits::saved()).unwrap();
        assert_eq!((root.tag, used), (Tag::Compound(Compound::new()), 6));
        let (root, _) = read_named(&hex("0a0002ffff030001780000000700"), Limits::saved()).unwrap();
        assert_eq!(root.tag, Tag::compound([("x", Tag::Int(7))]));
        assert_eq!(
            read_named(&hex("0a00047465737400"), Limits::saved())
                .unwrap()
                .0
                .name,
            JavaString::from("test")
        );
        // A name cut short, or a key inside that isn't modified UTF-8, still fails.
        assert!(read_named(&hex("0a0009ff"), Limits::saved()).is_err());
        assert!(read_named(&hex("0a000003000278ff0000000700"), Limits::saved()).is_err());
    }
    #[test]
    fn streamed_lists_reach_the_visitor_and_stay_empty_in_the_tree() {
        let list = |n: i32| Tag::List((0..n).map(Tag::Int).collect());
        let root = NamedTag {
            name: "".into(),
            tag: Tag::compound([
                ("states", list(3)),
                ("inner", Tag::compound([("states", list(2))])),
                (
                    "deep",
                    Tag::compound([("inner", Tag::compound([("states", list(1))]))]),
                ),
                ("other", list(4)),
            ]),
        };
        let bytes = write_named(&root, Limits::default()).unwrap();
        let mut seen = Vec::new();
        let (read, used) = read_named_streaming(&bytes, Limits::default(), "states", &mut |l| {
            let mut values = vec![l.len() as i32];
            // Elements left unread are skipped.
            if let Some(Tag::Int(v)) = l.next_element()? {
                values.push(v);
            }
            seen.push(values);
            Ok(())
        })
        .unwrap();
        assert_eq!(used, bytes.len());
        // Compounds are written in key order: `inner` before `states`.
        assert_eq!(seen, [vec![2, 0], vec![3, 0]]);
        assert_eq!(read.tag.get("states"), Some(&Tag::List(Vec::new())));
        assert_eq!(
            read.tag.get("inner").unwrap().get("states"),
            Some(&Tag::List(Vec::new()))
        );
        // Only the root and its direct children stream.
        assert_eq!(read.tag.get("deep"), root.tag.get("deep"));
        assert_eq!(read.tag.get("other"), root.tag.get("other"));
        // A visitor's error stops the read.
        let failed = read_named_streaming(&bytes, Limits::default(), "states", &mut |l| {
            Err(l.error("refused"))
        });
        assert_eq!(failed.unwrap_err().reason, "refused");
        // A malformed streamed element cannot be swallowed: the sole
        // element is a string claiming five bytes with two left in
        // the file, and a visitor that ignores the error (and asks
        // again, past the last element) still fails the whole read,
        // exactly as the plain reader refuses these bytes.
        let malformed = [10, 0, 0, 9, 0, 1, b'a', 8, 0, 0, 0, 1, 0, 5, b'x', 0];
        assert_eq!(
            read_named(&malformed, Limits::default())
                .unwrap_err()
                .reason,
            "truncated input"
        );
        let swallowed = read_named_streaming(&malformed, Limits::default(), "a", &mut |l| {
            let first = l.next_element().unwrap_err();
            assert_eq!(l.next_element().unwrap_err(), first);
            Ok(())
        });
        assert_eq!(swallowed.unwrap_err().reason, "truncated input");
    }
    #[test]
    fn wire_node_budget_includes_mixed_list_wrappers() {
        let tag = Tag::List(vec![Tag::Int(1), Tag::Byte(2)]);
        let limits = Limits {
            max_nodes: 5,
            ..Limits::default()
        };
        let bytes = write_network(&tag, limits).unwrap();
        assert_eq!(read_network(&bytes, limits).unwrap().0, tag);
        let limits = Limits {
            max_nodes: 4,
            ..limits
        };
        assert!(write_network(&tag, limits).is_err());
        assert!(read_network(&bytes, limits).is_err());
    }
    #[test]
    fn templates_read_past_the_default_node_cap() {
        // A big mod template (YUNG's monument start) holds more tags than the
        // default cap; vanilla reads templates with an unlimited accounter.
        let root = NamedTag {
            name: JavaString::default(),
            tag: Tag::compound([("blocks", Tag::List(vec![Tag::Byte(1); 1_000_001]))]),
        };
        let bytes = write_named(&root, Limits::templates()).unwrap();
        assert!(read_named(&bytes, Limits::default()).is_err());
        assert_eq!(read_named(&bytes, Limits::templates()).unwrap().0, root);
    }
    #[test]
    fn a_saved_list_of_more_tags_than_the_cap_is_refused() {
        // `{a: [{}, {}, ...]}`: each empty compound is one byte of the file.
        let bytes = |count: usize| {
            let mut bytes = vec![10, 0, 0, 9, 0, 1, b'a', 10];
            bytes.extend_from_slice(&(count as u32).to_be_bytes());
            bytes.resize(bytes.len() + count + 1, 0);
            bytes
        };
        let error = read_named(&bytes(MAX_SAVED_NODES), Limits::saved()).unwrap_err();
        assert_eq!(error.reason, "node limit exceeded");
        let error = read_named(&bytes(MAX_TEMPLATE_NODES), Limits::templates()).unwrap_err();
        assert_eq!(error.reason, "node limit exceeded");
        // Chunks past the default node cap still load, on both saved caps.
        assert!(read_named(&bytes(1_000_001), Limits::saved()).is_ok());
        assert!(read_named(&bytes(MAX_SAVED_NODES + 1), Limits::templates()).is_ok());
        // A saved payload past the byte cap is refused even with few nodes.
        let big = Tag::ByteArray(vec![0; Limits::saved().max_bytes + 1]);
        let root = NamedTag {
            name: JavaString::default(),
            tag: Tag::compound([("data", big)]),
        };
        let error = write_named(&root, Limits::saved()).unwrap_err();
        assert_eq!(error.reason, "byte limit exceeded");
    }
    #[test]
    fn depth_boundary_and_every_truncated_prefix() {
        let mut tag = Tag::Int(1);
        for _ in 0..512 {
            tag = Tag::List(vec![tag]);
        }
        let bytes = write_network(&tag, Limits::default()).unwrap();
        assert_eq!(read_network(&bytes, Limits::default()).unwrap().0, tag);
        tag = Tag::List(vec![tag]);
        assert!(write_network(&tag, Limits::default()).is_err());
        let deeper = write_network(
            &tag,
            Limits {
                max_depth: 513,
                ..Limits::default()
            },
        )
        .unwrap();
        assert!(read_network(&deeper, Limits::default()).is_err());
        let short = Tag::compound([(
            "list",
            Tag::List(vec![Tag::Long(42), Tag::ByteArray(vec![1, 2, 3])]),
        )]);
        let bytes = write_network(&short, Limits::default()).unwrap();
        for end in 0..bytes.len() {
            assert!(read_network(&bytes[..end], Limits::default()).is_err());
        }
    }
    #[test]
    fn modified_utf_and_mixed_lists_preserve_java_values() {
        let tag = Tag::List(vec![
            Tag::Int(3),
            Tag::String(JavaString(vec![0, 0xd800, 0xdc00, 0xdfff])),
            Tag::compound([("", Tag::Int(9))]),
            Tag::compound([("x", Tag::Byte(1))]),
        ]);
        let data = write_network(&tag, Limits::default()).unwrap();
        assert_eq!(data[1], 10);
        assert_eq!(
            read_network(&data, Limits::default()).unwrap(),
            (tag, data.len())
        );
    }
    /// Modified UTF-8 one unit at a time, as `DataOutputStream.writeUTF` does.
    fn utf_units(units: &[u16]) -> Vec<u8> {
        let mut out = Vec::new();
        for &c in units {
            match c {
                1..=127 => out.push(c as u8),
                0..=2047 => out.extend([0xc0 | (c >> 6) as u8, 0x80 | (c & 63) as u8]),
                _ => out.extend([
                    0xe0 | (c >> 12) as u8,
                    0x80 | ((c >> 6) & 63) as u8,
                    0x80 | (c & 63) as u8,
                ]),
            }
        }
        out
    }
    /// The one-byte strings read and written whole come out as the others:
    /// ASCII, a zero unit (two bytes), units past ASCII, alone and mixed; and
    /// a string one byte over the byte limit fails where it always failed.
    #[test]
    fn ascii_strings_read_and_write_as_every_other_string() {
        let strings: Vec<Vec<u16>> = vec![
            vec![],
            "minecraft:stone".encode_utf16().collect(),
            vec![0],
            vec![b'a'.into(), 0, b'b'.into()],
            vec![127, 128, 0x7ff, 0x800, 0xffff],
            "caf\u{e9}".encode_utf16().collect(),
            vec![0xd800, b'x'.into()],
            (0..3000).map(|i| 1 + (i % 127) as u16).collect(),
        ];
        for units in strings {
            let string = JavaString(units.clone());
            let encoded = utf_units(&units);
            assert_eq!(modified_utf8(&encoded), Some(string.clone()));
            let mut expected = vec![8, 0, 0];
            expected.extend((encoded.len() as u16).to_be_bytes());
            expected.extend(&encoded);
            let root = NamedTag {
                name: JavaString::default(),
                tag: Tag::String(string),
            };
            assert_eq!(write_named(&root, Limits::default()).unwrap(), expected);
            assert_eq!(read_named(&expected, Limits::default()).unwrap().0, root);
            // One byte short: the error is at the last write, a unit (or the
            // length of an empty string) that no longer fits.
            let last = units.last().map_or(2, |&c| utf_units(&[c]).len());
            let limits = Limits {
                max_bytes: expected.len() - 1,
                ..Limits::default()
            };
            let e = write_named(&root, limits).unwrap_err();
            assert_eq!(e.offset, expected.len() - last, "{units:?}");
        }
    }
    #[test]
    fn writer_depth_counts_the_synthetic_layer_a_mixed_list_adds() {
        // A mixed-type list writes every element that is not a compound inside a
        // synthetic compound layer, one writer level deeper than `within_depth` counts.
        let mixed = |levels: usize| {
            let mut tag = Tag::List(vec![Tag::Int(1), Tag::Int(2)]);
            for _ in 0..levels {
                tag = Tag::List(vec![tag, Tag::Int(0)]);
            }
            tag
        };
        assert!(within_depth(&mixed(1), 2));
        assert!(!within_writer_depth(&mixed(1), 2));
        // Both depth walks are iterator stacks bounded by depth, not
        // work lists as wide as the tree: a broad scalar list answers
        // at limit 1, a broad mixed list needs the synthetic layer's
        // second level for the writer only, and the boundaries (root
        // scalar/empty container at limit 0, an empty container nested
        // at the limit, a deep homogeneous chain) are unchanged.
        assert!(within_depth(&Tag::Int(1), 0));
        assert!(within_depth(&Tag::End, 0));
        assert!(!within_depth(&Tag::List(Vec::new()), 0));
        assert!(within_depth(&Tag::List(Vec::new()), 1));
        assert!(!within_depth(&Tag::Compound(Compound::new()), 0));
        let broad = Tag::List(vec![Tag::Int(1); 100_000]);
        assert!(within_depth(&broad, 1));
        assert!(within_writer_depth(&broad, 1));
        let broad_mixed = Tag::List(
            (0..100_000)
                .map(|i| if i % 2 == 0 { Tag::Int(1) } else { Tag::Byte(1) })
                .collect(),
        );
        assert!(within_depth(&broad_mixed, 1));
        assert!(!within_writer_depth(&broad_mixed, 1));
        assert!(within_writer_depth(&broad_mixed, 2));
        let nested_empty = Tag::compound([("a", Tag::List(Vec::new()))]);
        assert!(!within_depth(&nested_empty, 1));
        assert!(within_depth(&nested_empty, 2));
        assert!(!within_writer_depth(&nested_empty, 1));
        assert!(within_writer_depth(&nested_empty, 2));
        let mut deep = Tag::Int(7);
        for _ in 0..512 {
            deep = Tag::List(vec![deep]);
        }
        assert!(within_depth(&deep, 512));
        assert!(!within_depth(&deep, 511));
        assert!(within_writer_depth(&deep, 512));
        assert!(!within_writer_depth(&deep, 511));
        discard_tag(deep);
        // An End below the root is refused by the writer at any depth, so the
        // predicate answers false for it however generous the bound; a root
        // End writes as the lone 0 and stays inside every bound.
        for tag in [
            Tag::List(vec![Tag::End]),
            Tag::compound([("x", Tag::End)]),
            Tag::List(vec![Tag::compound([("x", Tag::List(vec![Tag::End]))])]),
        ] {
            assert!(!within_writer_depth(&tag, 512), "{tag:?}");
            assert!(write_named(
                &NamedTag {
                    name: JavaString::default(),
                    tag,
                },
                Limits::default()
            )
            .is_err());
        }
        assert!(within_writer_depth(&Tag::End, 0));
        assert_eq!(
            write_named(
                &NamedTag {
                    name: JavaString::default(),
                    tag: Tag::End,
                },
                Limits::default()
            )
            .unwrap(),
            [0]
        );
        for levels in 0..8 {
            let tag = mixed(levels);
            for max_depth in 1..12 {
                let written = write_named(
                    &NamedTag {
                        name: JavaString::default(),
                        tag: tag.clone(),
                    },
                    Limits {
                        max_depth,
                        ..Limits::default()
                    },
                )
                .is_ok();
                assert_eq!(
                    within_writer_depth(&tag, max_depth),
                    written,
                    "levels {levels}, max_depth {max_depth}"
                );
            }
        }
    }
    #[test]
    fn malformed_lengths_truncation_limits_and_utf_are_rejected() {
        for data in [
            &[7, 0xff, 0xff, 0xff, 0xff][..],
            &[9, 0, 0, 0, 0, 1],
            &[8, 0, 1, 0xc0],
            &[13],
            &[4, 0],
        ] {
            assert!(read_network(data, Limits::default()).is_err());
        }
        let tag = Tag::List(vec![Tag::List(vec![Tag::Int(1)])]);
        let bytes = write_network(&tag, Limits::default()).unwrap();
        assert!(
            read_network(
                &bytes,
                Limits {
                    max_depth: 1,
                    ..Limits::default()
                }
            )
            .is_err()
        );
        assert!(
            read_network(
                &bytes,
                Limits {
                    max_nodes: 2,
                    ..Limits::default()
                }
            )
            .is_err()
        );
        assert!(
            read_network(
                &bytes,
                Limits {
                    max_bytes: bytes.len() - 1,
                    ..Limits::default()
                }
            )
            .is_err()
        );
        assert!(
            write_network(&Tag::String(JavaString(vec![0; 32768])), Limits::default()).is_err()
        );
    }
    #[test]
    fn duplicate_keys_last_wins_and_nan_output_is_canonical_on_disk() {
        let bytes = [10, 1, 0, 1, b'x', 1, 1, 0, 1, b'x', 2, 0];
        assert_eq!(
            read_network(&bytes, Limits::default()).unwrap().0.get("x"),
            Some(&Tag::Byte(2))
        );
        // Vanilla 26.3 (#5064): `FriendlyByteBuf.writeNbt` keeps a NaN's bits,
        // `NbtIo.write` writes the canonical NaN.
        let nan = |bits: u32| NamedTag {
            name: "".into(),
            tag: Tag::compound([("v", Tag::Float(bits))]),
        };
        assert_eq!(
            write_network(&Tag::Float(0xff80_0001), Limits::default()).unwrap(),
            [5, 0xff, 0x80, 0, 1]
        );
        assert_eq!(
            write_network(&Tag::Double(0x7ff0_0000_0000_0001), Limits::default()).unwrap(),
            [6, 0x7f, 0xf0, 0, 0, 0, 0, 0, 1]
        );
        assert_eq!(
            write_named(&nan(0x7f80_0001), Limits::default()).unwrap(),
            [10, 0, 0, 5, 0, 1, b'v', 0x7f, 0xc0, 0, 0, 0]
        );
        assert_eq!(
            write_network(&Tag::Double((-0.0_f64).to_bits()), Limits::default()).unwrap()[1],
            0x80
        );
    }

    fn assert_append_encodings(root: &NamedTag, network: &[u8], named: &[u8]) {
        let limits = Limits::default();
        let prefix = [0xe5, 0x12, 0x36];
        let mut out = prefix.to_vec();
        write_network_into(&root.tag, limits, &mut out).unwrap();
        assert_eq!(out, [prefix.as_slice(), network].concat());
        write_named_into(root, limits, &mut out).unwrap();
        assert_eq!(out, [prefix.as_slice(), network, named].concat());
        assert_eq!(write_network(&root.tag, limits).unwrap(), network);
        assert_eq!(write_named(root, limits).unwrap(), named);
    }

    #[test]
    fn append_writers_keep_network_nan_bits_and_canonicalize_named_nans() {
        let root = NamedTag {
            name: "r".into(),
            tag: Tag::compound([
                ("d", Tag::Double(0x7ff0_0000_0000_0001)),
                ("f", Tag::Float(0xff80_0001)),
            ]),
        };
        assert_append_encodings(
            &root,
            &[
                10, 6, 0, 1, b'd', 0x7f, 0xf0, 0, 0, 0, 0, 0, 1, 5, 0, 1, b'f', 0xff, 0x80, 0, 1, 0,
            ],
            &[
                10, 0, 1, b'r', 6, 0, 1, b'd', 0x7f, 0xf8, 0, 0, 0, 0, 0, 0, 5, 0, 1, b'f', 0x7f,
                0xc0, 0, 0, 0,
            ],
        );
    }

    #[test]
    fn append_writers_keep_the_modified_utf8_boundary() {
        // A NUL costs two bytes and a lone surrogate costs three.
        let mut units = vec![0; 32_766];
        units.push(0xd800);
        let mut network = vec![8, 0xff, 0xff];
        network.extend([0xc0, 0x80].repeat(32_766));
        network.extend([0xed, 0xa0, 0x80]);
        let mut named = vec![8, 0, 1, b's'];
        named.extend_from_slice(&network[1..]);
        assert_append_encodings(
            &NamedTag {
                name: "s".into(),
                tag: Tag::String(JavaString(units.clone())),
            },
            &network,
            &named,
        );

        units.push(u16::from(b'x'));
        let root = NamedTag {
            name: "r".into(),
            tag: Tag::compound([("a", Tag::String(JavaString(units))), ("z", Tag::Byte(7))]),
        };
        let limits = Limits::default();
        let mut out = vec![0xe5];
        let error = Error {
            offset: 5,
            reason: "modified UTF-8 exceeds 65535 bytes",
        };
        assert_eq!(
            write_network_into(&root.tag, limits, &mut out),
            Err(error.clone())
        );
        assert_eq!(out, [0xe5]);
        assert_eq!(write_network(&root.tag, limits), Err(error));

        let named = [10, 0, 1, b'r', 8, 0, 1, b'a', 0, 0, 1, 0, 1, b'z', 7, 0];
        write_named_into(&root, limits, &mut out).unwrap();
        assert_eq!(out, [&[0xe5][..], &named].concat());
        assert_eq!(write_named(&root, limits).unwrap(), named);
    }

    #[test]
    fn append_writers_enforce_fresh_limits_and_roll_back_partial_writes() {
        let root = NamedTag {
            name: "r".into(),
            tag: Tag::List(vec![Tag::compound([("k", Tag::String("hi".into()))])]),
        };
        let check = |write: fn(&NamedTag, Limits, &mut Vec<u8>) -> Result<(), Error>,
                     expected: &[u8],
                     list_header_len| {
            let limits = Limits {
                max_bytes: expected.len(),
                max_nodes: 3,
                max_depth: 2,
            };
            let prefix = [0xe5; 32];
            let mut out = prefix.to_vec();
            for (limited, offset, reason) in [
                (
                    Limits {
                        max_bytes: expected.len() - 2,
                        ..limits
                    },
                    expected.len() - 2,
                    "byte limit exceeded",
                ),
                (
                    Limits {
                        max_nodes: 1,
                        ..limits
                    },
                    list_header_len,
                    "node limit exceeded",
                ),
                (
                    Limits {
                        max_depth: 1,
                        ..limits
                    },
                    list_header_len,
                    "depth limit exceeded",
                ),
            ] {
                assert_eq!(
                    write(&root, limited, &mut out),
                    Err(Error { offset, reason })
                );
                assert_eq!(out, prefix);
            }
            write(&root, limits, &mut out).unwrap();
            write(&root, limits, &mut out).unwrap();
            assert_eq!(out, [prefix.as_slice(), expected, expected].concat());
        };
        check(
            |root, limits, out| write_network_into(&root.tag, limits, out),
            &[9, 10, 0, 0, 0, 1, 8, 0, 1, b'k', 0, 2, b'h', b'i', 0],
            6,
        );
        check(
            write_named_into,
            &[
                9, 0, 1, b'r', 10, 0, 0, 0, 1, 8, 0, 1, b'k', 0, 2, b'h', b'i', 0,
            ],
            9,
        );
    }

    #[test]
    fn snbt_parses_typed_values() {
        let text = "{a:1b,b:[I;1,2],c:'x y',d:[{e:2.5f}],f:true,g:id}";
        let (tag, used) = parse_snbt(&format!("{text}rest")).unwrap();
        assert_eq!(used, text.len());
        assert_eq!(tag.get("a"), Some(&Tag::Byte(1)));
        assert_eq!(tag.get("b"), Some(&Tag::IntArray(vec![1, 2])));
        assert_eq!(tag.get("c"), Some(&Tag::String("x y".into())));
        assert_eq!(tag.get("f"), Some(&Tag::Byte(1)));
        assert_eq!(tag.get("g"), Some(&Tag::String("id".into())));
        let Some(Tag::List(d)) = tag.get("d") else {
            panic!()
        };
        assert_eq!(d[0].get("e"), Some(&Tag::Float(2.5f32.to_bits())));
    }
    #[test]
    fn snbt_nesting_is_bounded() {
        let nest = |n: usize| format!("{}1{}", "[".repeat(n), "]".repeat(n));
        assert!(parse_snbt(&nest(512)).is_ok());
        assert!(parse_snbt(&nest(513)).is_err());
        // Far past any limit it errs instead of overflowing the stack.
        assert!(parse_snbt(&nest(100_000)).is_err());
    }
    #[test]
    fn snbt_bare_words_stay_strings() {
        for word in ["nan", "NaN", "inf", "infd", "NaNf", "Infinityd", "nand"] {
            assert_eq!(
                parse_snbt(word).unwrap().0,
                Tag::String(JavaString::from(word)),
                "{word}"
            );
        }
        assert_eq!(
            parse_snbt("1e5").unwrap().0,
            Tag::Double(100000f64.to_bits())
        );
        assert_eq!(parse_snbt("1.5f").unwrap().0, Tag::Float(1.5f32.to_bits()));
        assert_eq!(parse_snbt("3b").unwrap().0, Tag::Byte(3));
        assert_eq!(parse_snbt("-2L").unwrap().0, Tag::Long(-2));
    }

    /// A bounded entry with a key twice or past its budget is left out unbuilt; the rest of
    /// the file, the same key under another parent or a parent of the same name deeper down,
    /// and the input read plainly are as before.
    #[test]
    fn a_bounded_entry_over_its_budget_or_with_a_repeated_key_is_left_out() {
        let budget = Bounded {
            parents: &[&["p"]],
            key: "b",
            max_bytes: 16,
            max_depth: 1,
        };
        let key = |out: &mut Vec<u8>, id: u8, name: &str| {
            out.push(id);
            out.extend((name.len() as u16).to_be_bytes());
            out.extend(name.as_bytes());
        };
        // {<parent>:{a:1b, b:<b>, c:3b}}
        let file = |parent: &str, b: &dyn Fn(&mut Vec<u8>)| {
            let mut out = vec![10, 0, 0];
            key(&mut out, 10, parent);
            key(&mut out, 1, "a");
            out.push(1);
            b(&mut out);
            key(&mut out, 1, "c");
            out.extend([3, 0, 0]);
            out
        };
        let twice = |out: &mut Vec<u8>| {
            key(out, 10, "b");
            out.extend([1, 0, 1, b'x', 1, 1, 0, 1, b'x', 2, 0]);
        };
        let big = |out: &mut Vec<u8>| {
            key(out, 7, "b");
            out.extend(20i32.to_be_bytes());
            out.extend([0; 20]);
        };
        // A list whose count the whole file could hold, but its budget cannot.
        let long_list = |out: &mut Vec<u8>| {
            key(out, 9, "b");
            out.push(1);
            out.extend(64i32.to_be_bytes());
            out.extend([0; 64]);
        };
        for b in [&twice as &dyn Fn(&mut Vec<u8>), &big, &long_list] {
            let raw = file("p", b);
            let (named, used, rejected) =
                read_named_bounded(&raw, Limits::default(), budget).unwrap();
            assert_eq!((used, rejected), (raw.len(), 1));
            let p = named.tag.get("p").unwrap();
            assert_eq!(p.get("b"), None);
            assert_eq!(
                (p.get("a"), p.get("c")),
                (Some(&Tag::Byte(1)), Some(&Tag::Byte(3)))
            );
            assert!(read_named_bounded(&raw[..raw.len() - 3], Limits::default(), budget).is_err());
        }
        let elsewhere = file("q", &twice);
        let (named, _, rejected) =
            read_named_bounded(&elsewhere, Limits::default(), budget).unwrap();
        let (plain, _) = read_named(&elsewhere, Limits::default()).unwrap();
        assert_eq!(
            (named, rejected),
            (plain.clone(), 0),
            "another parent's `b` reads as before"
        );
        let x = plain
            .tag
            .get("q")
            .and_then(|q| q.get("b"))
            .and_then(|b| b.get("x"));
        assert_eq!(x, Some(&Tag::Byte(2)), "Java keeps the last");
        // {q:{p:{b:{x:1b, x:2b}}}}: a `p` below the root is not the path's `p`.
        let mut nested = vec![10, 0, 0];
        key(&mut nested, 10, "q");
        nested.extend(&file("p", &twice)[3..]);
        nested.push(0);
        let (named, _, rejected) = read_named_bounded(&nested, Limits::default(), budget).unwrap();
        let (plain, _) = read_named(&nested, Limits::default()).unwrap();
        assert_eq!(
            (named, rejected),
            (plain, 0),
            "only the root's `p` is bounded"
        );
    }

    /// A bounded key repeated in its parent follows Java's last-wins
    /// rule in both orders: a rejected last entry leaves the key out
    /// (an earlier accepted duplicate does not survive in its place),
    /// and an accepted last entry replaces a rejected earlier one.
    #[test]
    fn a_rejected_bounded_duplicate_leaves_the_key_out() {
        let budget = Bounded {
            parents: &[&["p"]],
            key: "b",
            max_bytes: 16,
            max_depth: 1,
        };
        // {p:{b:<first>, b:<second>, c:3b}}, where one `b` is the
        // accepted byte and the other a compound repeating `x`,
        // which the bounded read rejects.
        let file = |accepted_first: bool| {
            let accepted: &[u8] = &[1, 0, 1, b'b', 7];
            let rejected: &[u8] = &[
                10, 0, 1, b'b', 1, 0, 1, b'x', 1, 1, 0, 1, b'x', 2, 0,
            ];
            let (first, second) = if accepted_first {
                (accepted, rejected)
            } else {
                (rejected, accepted)
            };
            let mut out = vec![10, 0, 0, 10, 0, 1, b'p'];
            out.extend_from_slice(first);
            out.extend_from_slice(second);
            out.extend_from_slice(&[1, 0, 1, b'c', 3, 0, 0]);
            out
        };
        let raw = file(true);
        let (named, used, rejected) =
            read_named_bounded(&raw, Limits::default(), budget).unwrap();
        assert_eq!((used, rejected), (raw.len(), 1));
        let p = named.tag.get("p").unwrap();
        assert_eq!(p.get("b"), None);
        assert_eq!(p.get("c"), Some(&Tag::Byte(3)));

        let raw = file(false);
        let (named, used, rejected) =
            read_named_bounded(&raw, Limits::default(), budget).unwrap();
        assert_eq!((used, rejected), (raw.len(), 1));
        let p = named.tag.get("p").unwrap();
        assert_eq!(p.get("b"), Some(&Tag::Byte(7)));
        assert_eq!(p.get("c"), Some(&Tag::Byte(3)));
    }
}

#[cfg(test)]
mod ascii_string_tests {
    use super::*;

    /// A non-ASCII id, a modified-UTF NUL and an astral character survive `JavaString` and a
    /// compound key lookup: the ASCII widening is a shortcut for ASCII, not a replacement.
    #[test]
    fn non_ascii_nul_and_astral_strings_round_trip_through_keys() {
        for id in [
            "caf\u{e9}",
            "minecraft:\u{1F600}",
            "\u{4e16}\u{754c}",
            "a\u{0}b",
            "",
        ] {
            let string = JavaString::from(id);
            assert_eq!(string.to_string().unwrap(), id);

            // A compound keyed by the id answers to it, and to nothing else.
            let mut tag = Tag::compound([(string.clone(), Tag::Int(7))]);
            assert_eq!(tag.get(id), Some(&Tag::Int(7)), "{id}");
            assert_eq!(tag.get_mut(id), Some(&mut Tag::Int(7)), "{id}");
            assert_eq!(tag.get("minecraft:stone"), None);
        }
        // The NUL a modified-UTF stream writes as two bytes is one unit, as Java reads it.
        assert_eq!(modified_utf8(&[0xc0, 0x80]), Some(JavaString(vec![0])));
        // An unpaired surrogate is kept as the unit it is.
        let lone = JavaString(vec![0xd800]);
        assert!(lone.to_string().is_err());
        assert_eq!(lone.to_string_lossy(), "\u{fffd}");
    }
}

#[cfg(test)]
mod modified_utf8_ascii_tests {
    use super::*;

    /// The ASCII widening and the modified-UTF decoder agree with Java's `readUTF` on the shapes
    /// that are not plain ASCII: a two-byte NUL, a two-byte Latin-1 unit and a three-byte pair.
    #[test]
    fn non_ascii_modified_utf8_text_decodes_as_java_reads_it() {
        // NUL is written as two bytes, and is one unit.
        assert_eq!(modified_utf8(&[0xc0, 0x80]), Some(JavaString(vec![0])));
        // 'é' (U+00E9) as UTF-8 and as Java's modified UTF-8 are the same two bytes.
        assert_eq!(modified_utf8(&[0xc3, 0xa9]), Some(JavaString(vec![0xe9])));
        // U+1F600 is a surrogate pair, each unit written as three bytes.
        assert_eq!(
            modified_utf8(&[0xed, 0xa0, 0xbd, 0xed, 0xb8, 0x80]),
            Some(JavaString(vec![0xd83d, 0xde00]))
        );
        // Mixed ASCII and wide units keep their order.
        assert_eq!(
            modified_utf8(&[b'a', 0xc3, 0xa9, 0xc0, 0x80]),
            Some(JavaString(vec![0x61, 0xe9, 0]))
        );
        // A truncated sequence is not modified UTF-8, as `readUTF` refuses it.
        assert_eq!(modified_utf8(&[0xc3]), None);
        assert_eq!(modified_utf8(&[0xed, 0xa0]), None);
    }
    /// Bedrock list headers: an element type past LongArray is malformed
    /// even at length zero, in both encodings; End/compound empty lists
    /// (the catalog rocket form) still read. Numeric accessors coerce like
    /// the saved-state record model they replace.
    #[test]
    fn bedrock_empty_list_element_type_and_accessors() {
        // {a: []} with element type 13, little-endian then network.
        let le = [10, 0, 0, 9, 1, 0, b'a', 13, 0, 0, 0, 0, 0];
        assert!(read_bedrock_named(&le, Limits::default()).is_err());
        let net = [10, 0, 9, 1, b'a', 13, 0, 0];
        assert!(read_bedrock_network(&net, Limits::default()).is_err());
        for elem in [0u8, 10] {
            let le = [10, 0, 0, 9, 1, 0, b'a', elem, 0, 0, 0, 0, 0];
            let (root, used) = read_bedrock_named(&le, Limits::default()).unwrap();
            assert_eq!(used, le.len());
            assert_eq!(root.tag.get("a"), Some(&Tag::List(Vec::new())));
        }
        assert_eq!(Tag::Byte(-2).as_i64(), Some(-2));
        assert_eq!(Tag::Float(1.5f32.to_bits()).as_i64(), Some(1));
        assert_eq!(Tag::Float(f32::NAN.to_bits()).as_i64(), None);
        assert_eq!(Tag::String("x".into()).as_i64(), None);
        assert_eq!(Tag::Double((-0.0f64).to_bits()).as_f64(), Some(0.0));
        assert_eq!(Tag::Int(3).as_f64(), Some(3.0));
        assert_eq!(Tag::Byte(0).as_bool(), Some(false));
        assert_eq!(Tag::List(vec![Tag::Int(1)]).as_list().map(<[Tag]>::len), Some(1));
        assert!(Tag::compound([("a", Tag::Int(1))]).as_compound().is_some());
        // Record-model constructors/accessors: -0 folds, NaN bits stay,
        // unpaired surrogates have no UTF-8 form and refuse Bedrock write.
        assert_eq!(Tag::float(-0.0), Tag::Float(0));
        assert_eq!(Tag::double(-0.0), Tag::Double(0));
        assert_eq!(Tag::float(f32::NAN).as_f32().map(f32::is_nan), Some(true));
        assert_eq!(Tag::string("caf\u{e9}").as_string().as_deref(), Some("caf\u{e9}"));
        assert_eq!(Tag::Int(1).as_string(), None);
        let lone = Tag::String(JavaString(vec![0xd800]));
        assert_eq!(lone.as_string(), None);
        assert!(lone.to_bedrock_bytes("", Limits::default()).is_err());
        let mut root = Tag::compound([("a", Tag::Int(1))]);
        assert!(root.contains_key("a"));
        assert_eq!(root.insert("b", Tag::string("x")), None);
        assert_eq!(root.insert("a", Tag::Int(2)), Some(Tag::Int(1)));
        assert_eq!(root.insert("c", Tag::End), Some(Tag::End));
        assert_eq!(root.remove("b"), Some(Tag::string("x")));
        assert_eq!(Tag::Int(1).insert("a", Tag::Int(2)), Some(Tag::Int(2)));
        assert!(root.as_compound_mut().is_some());
        assert!(Tag::List(Vec::new()).as_list_mut().is_some());
        // Owned/borrowed String keys build compounds directly, and a
        // compound's keys compare against UTF-8 text; an unpaired
        // surrogate key equals no &str.
        let owned = Tag::compound([(String::from("caf\u{e9}"), Tag::Int(1))]);
        assert_eq!(owned.get("caf\u{e9}"), Some(&Tag::Int(1)));
        let borrowed = String::from("id");
        assert_eq!(JavaString::from(&borrowed), JavaString::from("id"));
        let keys: Vec<&JavaString> = owned.as_compound().unwrap().keys().collect();
        assert!(keys[0] == "caf\u{e9}" && keys[0] != "cafe");
        assert!(JavaString(vec![0xd800]) != "\u{fffd}");
        // `&str` lookup on the compound map itself (the saved-state
        // layer's former local trait, on the owner): non-ASCII keys
        // answer, absent keys do not.
        let map = owned.as_compound().unwrap();
        assert_eq!(map.get_str("caf\u{e9}"), Some(&Tag::Int(1)));
        assert!(map.contains_str("caf\u{e9}"));
        assert_eq!(map.get_str("cafe"), None);
        assert!(!map.contains_str("cafe"));
        // One-call Bedrock bytes round-trip in both encodings.
        for network in [false, true] {
            let bytes = if network {
                root.to_bedrock_network_bytes("root", Limits::default()).unwrap()
            } else {
                root.to_bedrock_bytes("root", Limits::default()).unwrap()
            };
            let (back, used) = if network {
                Tag::from_bedrock_network_bytes(&bytes, Limits::default()).unwrap()
            } else {
                Tag::from_bedrock_bytes(&bytes, Limits::default()).unwrap()
            };
            assert_eq!(used, bytes.len());
            assert_eq!(back, NamedTag::new("root", root.clone()));
        }
    }
}

#[cfg(test)]
mod java_empty_list_element_type_tests {
    use super::*;

    /// Java list headers: an element type past LongArray is malformed even
    /// at length zero, on the plain, bounded-skip and streaming reads;
    /// End/compound empty lists still read, and a non-empty End list is
    /// still refused.
    #[test]
    fn java_empty_list_past_long_array_is_refused_everywhere() {
        // {"a": []} with the given element type, Java big-endian.
        let named = |elem: u8, len: i32| {
            let mut bytes = vec![10, 0, 0, 9, 0, 1, b'a', elem];
            bytes.extend(len.to_be_bytes());
            bytes.push(0);
            bytes
        };
        for elem in [13u8, 255] {
            let bytes = named(elem, 0);
            assert_eq!(
                read_named(&bytes, Limits::default()).unwrap_err().reason,
                "invalid list element type"
            );
            // The streaming reader refuses it before the visitor runs.
            let streamed =
                read_named_streaming(&bytes, Limits::default(), "a", &mut |_| {
                    panic!("visitor must not run for a malformed header")
                });
            assert_eq!(streamed.unwrap_err().reason, "invalid list element type");
            // A bounded entry holding it is a malformed file, not a
            // rejected entry: the skip re-read refuses it too.
            let mut bounded_bytes = vec![10, 0, 0, 10, 0, 1, b'p', 9, 0, 1, b'b', elem];
            bounded_bytes.extend(0i32.to_be_bytes());
            bounded_bytes.extend([0, 0]);
            let budget = Bounded {
                parents: &[&["p"]],
                key: "b",
                max_bytes: 16,
                max_depth: 1,
            };
            assert_eq!(
                read_named_bounded(&bounded_bytes, Limits::default(), budget)
                    .unwrap_err()
                    .reason,
                "invalid list element type"
            );
        }
        for elem in [0u8, 10, 12] {
            let bytes = named(elem, 0);
            let (root, used) = read_named(&bytes, Limits::default()).unwrap();
            assert_eq!(used, bytes.len());
            assert_eq!(root.tag.get("a"), Some(&Tag::List(Vec::new())));
        }
        assert!(read_named(&named(0, 1), Limits::default()).is_err());
    }
}

#[cfg(test)]
mod header_and_accessor_tests {
    use super::*;

    /// The trusted limits' stored bound saturates instead of overflowing,
    /// a streamed list whose elements cannot fit is refused at its header
    /// before the visitor runs (as the plain reader refuses it), and
    /// `as_f32` converts a long in one rounding, not through `f64`.
    #[test]
    fn stored_bound_stream_header_and_f32_rounding() {
        assert_eq!(Limits::network_trusted().max_stored_bytes(), usize::MAX);
        assert_eq!(
            Limits::default().max_stored_bytes(),
            64 * 1024 * 1024 + (64 * 1024 * 1024usize).div_ceil(65535) * 5 + 1024
        );
        // {"a": [long; 2]} with no element bytes: each long needs eight.
        let mut bytes = vec![10, 0, 0, 9, 0, 1, b'a', 4];
        bytes.extend(2i32.to_be_bytes());
        bytes.push(0);
        assert_eq!(
            read_named(&bytes, Limits::default()).unwrap_err().reason,
            "truncated list"
        );
        let streamed = read_named_streaming(&bytes, Limits::default(), "a", &mut |_| {
            panic!("visitor must not run for a list that cannot fit")
        });
        assert_eq!(streamed.unwrap_err().reason, "truncated list");
        // One past an f32 midpoint above 2^55: direct rounding goes up,
        // through f64 it lands back on the midpoint and ties to even.
        let v = (1i64 << 55) + (1 << 31) + 1;
        assert_eq!(
            Tag::Long(v).as_f32(),
            Some(((1i64 << 55) + (1 << 32)) as f32)
        );
        assert_eq!(Tag::Double((-0.0f64).to_bits()).as_f32(), Some(0.0));
        assert_eq!(Tag::String("x".into()).as_f32(), None);
    }
}

#[cfg(test)]
mod compare_nbt_tests {
    use super::*;

    /// `compareNbt` subset semantics survive the iterative evaluation, and a
    /// tree nested far past the readers' 512 depth bound (built in memory,
    /// as loot/custom-data patterns are) answers instead of overflowing.
    #[test]
    fn compare_nbt_subset_and_deep_trees() {
        let actual = Tag::compound([
            ("a", Tag::Int(1)),
            (
                "b",
                Tag::List(vec![Tag::Int(2), Tag::compound([("c", Tag::Int(3))])]),
            ),
        ]);
        assert!(compare_nbt(
            &Tag::compound([("a", Tag::Int(1))]),
            Some(&actual)
        ));
        assert!(!compare_nbt(
            &Tag::compound([("a", Tag::Int(2))]),
            Some(&actual)
        ));
        assert!(!compare_nbt(
            &Tag::compound([("z", Tag::Int(1))]),
            Some(&actual)
        ));
        assert!(compare_nbt(
            &Tag::compound([("b", Tag::List(vec![Tag::compound([("c", Tag::Int(3))])]))]),
            Some(&actual)
        ));
        assert!(!compare_nbt(
            &Tag::compound([("b", Tag::List(Vec::new()))]),
            Some(&actual)
        ));
        assert!(!compare_nbt(&Tag::Int(1), None));
        assert!(!compare_nbt(&Tag::Int(1), Some(&Tag::Long(1))));
        // Vanilla rescans the actual list per expected element, so a
        // duplicate expected element is satisfied by the same actual
        // element: a pattern list longer than the actual list matches,
        // while an element absent from the actual list still fails.
        assert!(compare_nbt(
            &Tag::List(vec![Tag::Int(2), Tag::Int(2)]),
            Some(&Tag::List(vec![Tag::Int(2)]))
        ));
        assert!(!compare_nbt(
            &Tag::List(vec![Tag::Int(2), Tag::Int(3)]),
            Some(&Tag::List(vec![Tag::Int(2)]))
        ));
        assert!(!compare_nbt(
            &Tag::List(vec![Tag::Int(2)]),
            Some(&Tag::List(Vec::new()))
        ));
        // Vanilla leaf equality (`FloatTag`/`DoubleTag.equals`, via
        // `Float.compare`/`Double.compare`): a canonical-NaN pattern
        // matches an actual NaN of any sign/payload (the payloads the
        // Java-network and Bedrock readers preserve), nested or not,
        // while negative zero still differs from positive zero and a
        // NaN never matches a number.
        assert!(compare_nbt(
            &Tag::Float(0x7fc0_0000),
            Some(&Tag::Float(0x7f80_0001))
        ));
        assert!(compare_nbt(
            &Tag::Double(0x7ff8_0000_0000_0000),
            Some(&Tag::Double(0xfff8_0000_0000_0001))
        ));
        assert!(compare_nbt(
            &Tag::compound([("a", Tag::List(vec![Tag::Float(0x7fc0_0000)]))]),
            Some(&Tag::compound([(
                "a",
                Tag::List(vec![Tag::Float(0xffc0_0001)]),
            )])),
        ));
        assert!(!compare_nbt(&Tag::Float(0), Some(&Tag::Float(0x8000_0000))));
        assert!(!compare_nbt(
            &Tag::Double(0),
            Some(&Tag::Double(0x8000_0000_0000_0000))
        ));
        assert!(!compare_nbt(
            &Tag::Float(0x7fc0_0000),
            Some(&Tag::Float(1.0f32.to_bits()))
        ));

        let deep = |leaf: i32| {
            let mut tag = Tag::Int(leaf);
            for _ in 0..100_000 {
                tag = Tag::compound([("a", tag)]);
            }
            tag
        };
        let (expected, matching, differing) = (deep(7), deep(7), deep(8));
        assert!(compare_nbt(&expected, Some(&matching)));
        assert!(!compare_nbt(&expected, Some(&differing)));
        discard_tag(expected);
        discard_tag(matching);
        discard_tag(differing);
        discard_tag(actual);
    }
}

#[cfg(test)]
mod bedrock_exact_and_span_tests {
    use super::*;

    /// Exact Bedrock reads refuse trailing bytes in both encodings, and
    /// a lone End root counts as one node like the writer counts it.
    #[test]
    fn bedrock_exact_reads_and_end_node() {
        let root = NamedTag::new("", Tag::compound([("a", Tag::Int(1))]));
        for network in [false, true] {
            let bytes = if network {
                write_bedrock_network(&root, Limits::default()).unwrap()
            } else {
                write_bedrock_named(&root, Limits::default()).unwrap()
            };
            let exact = if network {
                read_bedrock_network_exact(&bytes, Limits::default())
            } else {
                read_bedrock_named_exact(&bytes, Limits::default())
            };
            assert_eq!(exact.unwrap(), root);
            let mut trailing = bytes.clone();
            trailing.push(0);
            let refused = if network {
                read_bedrock_network_exact(&trailing, Limits::default())
            } else {
                read_bedrock_named_exact(&trailing, Limits::default())
            };
            assert_eq!(
                refused.unwrap_err().reason,
                "trailing bytes after root tag"
            );
        }
        let no_nodes = Limits {
            max_nodes: 0,
            ..Limits::default()
        };
        assert!(read_bedrock_named(&[0], no_nodes).is_err());
        assert!(read_bedrock_network(&[0], no_nodes).is_err());
        assert_eq!(
            read_bedrock_named(&[0], Limits::default()).unwrap().1,
            1
        );
    }

    /// A duplicate Bedrock compound key refuses before its payload is
    /// read (the entry-slot check), in both encodings: the second
    /// `x` below has no payload bytes at all, so a check moved after
    /// the payload would report truncation instead, at another
    /// offset. Distinct keys still read back whole.
    #[test]
    fn bedrock_duplicate_compound_key_refuses_before_payload() {
        // LE: root "" { x: Int(1), x: <missing payload> }
        let le: &[u8] = &[10, 0, 0, 3, 1, 0, b'x', 1, 0, 0, 0, 3, 1, 0, b'x'];
        let error = read_bedrock_named(le, Limits::default()).unwrap_err();
        assert_eq!(error.reason, "duplicate compound key");
        assert_eq!(error.offset, le.len());
        // Network: root "" { x: Int(1), x: <missing payload> }
        let network: &[u8] = &[10, 0, 3, 1, b'x', 2, 3, 1, b'x'];
        let error = read_bedrock_network(network, Limits::default()).unwrap_err();
        assert_eq!(error.reason, "duplicate compound key");
        assert_eq!(error.offset, network.len());
        let root = NamedTag::new(
            "",
            Tag::compound((0..64).map(|i| (format!("k{i}"), Tag::Int(i)))),
        );
        for network in [false, true] {
            let bytes = if network {
                write_bedrock_network(&root, Limits::default()).unwrap()
            } else {
                write_bedrock_named(&root, Limits::default()).unwrap()
            };
            let back = if network {
                read_bedrock_network(&bytes, Limits::default()).unwrap().0
            } else {
                read_bedrock_named(&bytes, Limits::default()).unwrap().0
            };
            assert_eq!(back, root);
        }
    }

    /// The opaque span merge preserves unknown entries (non-UTF-8 name
    /// included) byte-for-byte and in order, replaces in place, appends
    /// new keys, canonicalises empty results to `None`, and refuses
    /// malformed compound/entry instead of emitting a partial compound:
    /// the packet layer's local `le_nbt_*` semantics, on the owner.
    #[test]
    fn bedrock_le_span_merge_preserves_unknown_entries() {
        fn entry(tag: u8, name: &[u8], payload: &[u8]) -> Vec<u8> {
            let mut out = vec![tag];
            out.extend_from_slice(&(name.len() as u16).to_le_bytes());
            out.extend_from_slice(name);
            out.extend_from_slice(payload);
            out
        }
        let damage = entry(3, b"Damage", &5i32.to_le_bytes());
        let name = entry(8, b"Name", &[2, 0, b'H', b'i']);
        let unknown = entry(1, &[0xFF], &[7]);
        let mut compound = vec![10, 0, 0];
        compound.extend_from_slice(&damage);
        compound.extend_from_slice(&name);
        compound.extend_from_slice(&unknown);
        compound.push(0);
        assert_eq!(
            bedrock_le_compound_end(&compound, 0).unwrap(),
            compound.len()
        );
        assert!(bedrock_le_compound_has_entries(&compound));
        assert!(!bedrock_le_compound_has_entries(&[10, 0, 0, 0]));
        assert!(!bedrock_le_compound_has_entries(&[1, 2, 3]));
        // Unknown first-entry tag: malformed, fails closed.
        assert!(!bedrock_le_compound_has_entries(&[10, 0, 0, 13, 0, 0, 0]));
        // A truncated first entry or trailing bytes past the root
        // are likewise unparseable and read as empty, not as entries.
        assert!(!bedrock_le_compound_has_entries(&[10, 0, 0, 8]));
        assert!(!bedrock_le_compound_has_entries(&[
            10, 0, 0, 3, 1, 0, b'x', 1, 0
        ]));
        assert!(!bedrock_le_compound_has_entries(&[
            10, 0, 0, 1, 1, 0, b'x', 1, 0, 0xAA
        ]));

        let damage9 = entry(3, b"Damage", &9i32.to_le_bytes());
        let mut expected = vec![10, 0, 0];
        expected.extend_from_slice(&damage9);
        expected.extend_from_slice(&name);
        expected.extend_from_slice(&unknown);
        expected.push(0);
        assert_eq!(
            bedrock_le_compound_merge_entry(
                Some(&compound),
                "Damage",
                Some(&damage9)
            )
            .unwrap(),
            Some(expected)
        );
        let ench = entry(9, b"ench", &[10, 0, 0, 0, 0]);
        let merged = bedrock_le_compound_merge_entry(
            Some(&compound),
            "ench",
            Some(&ench),
        )
        .unwrap()
        .unwrap();
        assert!(merged.ends_with(&[ench.as_slice(), &[0]].concat()));
        let removed =
            bedrock_le_compound_merge_entry(Some(&merged), "Name", None)
                .unwrap()
                .unwrap();
        assert!(!removed.windows(4).any(|w| w == b"Name"));
        assert!(removed.windows(6).any(|w| w == b"Damage"));
        assert_eq!(
            bedrock_le_compound_merge_entry(None, "ench", None).unwrap(),
            None
        );
        let only =
            bedrock_le_compound_merge_entry(None, "ench", Some(&ench))
                .unwrap()
                .unwrap();
        assert_eq!(
            bedrock_le_compound_merge_entry(Some(&only), "ench", None)
                .unwrap(),
            None
        );
        for (compound_arg, key, entry_arg) in [
            (
                Some(&compound[..compound.len() - 1]),
                "ench",
                Some(ench.as_slice()),
            ),
            (Some(&compound[..]), "Damage", Some(name.as_slice())),
            (Some(&compound[..]), "", Some(ench.as_slice())),
            (Some(&compound[..]), "ench", Some(&[0u8][..])),
        ] {
            assert!(
                bedrock_le_compound_merge_entry(compound_arg, key, entry_arg)
                    .is_err(),
                "merge {key:?} must error"
            );
        }
        let mut trailing = compound.clone();
        trailing.push(0xAA);
        assert!(
            bedrock_le_compound_merge_entry(
                Some(&trailing),
                "ench",
                Some(&ench)
            )
            .is_err()
        );
        // A second well-formed entry trailing the named one is
        // trailing bytes in the entry, never a second entry spliced
        // in beside `key`.
        let mut two_entries = damage9.clone();
        two_entries.extend_from_slice(&name);
        assert_eq!(
            bedrock_le_compound_merge_entry(None, "Damage", Some(&two_entries))
                .unwrap_err(),
            Error {
                offset: damage9.len(),
                reason: "trailing bytes in Bedrock LE NBT merge entry",
            }
        );
        // A malformed entry reports offsets in the entry itself,
        // not in the synthetic root it is validated inside: an
        // empty entry is truncated at its start, a truncated int
        // payload at the payload, an unknown tag just past it.
        assert_eq!(
            bedrock_le_compound_merge_entry(None, "ench", Some(&[]))
                .unwrap_err(),
            Error {
                offset: 0,
                reason: "truncated Bedrock LE NBT merge entry",
            }
        );
        let truncated = entry(3, b"Damage", &[1, 0]);
        assert_eq!(
            bedrock_le_compound_merge_entry(None, "Damage", Some(&truncated))
                .unwrap_err()
                .offset,
            9
        );
        assert_eq!(
            bedrock_le_compound_merge_entry(
                None,
                "x",
                Some(&[13, 1, 0, b'x', 0])
            )
            .unwrap_err()
            .offset,
            1
        );
        // A u16 name length past the input is truncated, never a
        // negative length: 0xFFFF promises 65535 name bytes.
        assert!(bedrock_le_compound_end(&[10, 0xFF, 0xFF, 0], 0).is_err());
    }

    /// The merge validates entry and compound in the same single
    /// walk that splices them (no synthetic-root copy, no second
    /// validation walk); every malformed form still reports the
    /// offset and reason the two-walk form reported, and a compound
    /// that turns malformed after the replaced entry errors instead
    /// of returning the partial splice.
    #[test]
    fn bedrock_le_span_merge_malformed_errors_unchanged() {
        fn entry(tag: u8, name: &[u8], payload: &[u8]) -> Vec<u8> {
            let mut out = vec![tag];
            out.extend_from_slice(&(name.len() as u16).to_le_bytes());
            out.extend_from_slice(name);
            out.extend_from_slice(payload);
            out
        }
        let damage = entry(3, b"Damage", &5i32.to_le_bytes());
        let name = entry(8, b"Name", &[2, 0, b'H', b'i']);
        // A malformed entry trailing the named one reports its own
        // error, not the trailing-bytes error a well-formed second
        // entry gets.
        let mut malformed_trailing = damage.clone();
        malformed_trailing.extend_from_slice(&[13, 1, 0, b'x', 0]);
        assert_eq!(
            bedrock_le_compound_merge_entry(None, "Damage", Some(&malformed_trailing))
                .unwrap_err(),
            Error {
                offset: damage.len() + 1,
                reason: "bad Bedrock LE NBT tag",
            }
        );
        // A name mismatch behind a malformed payload reports the
        // payload; behind a well-formed trailing entry, the name.
        let truncated_name = entry(3, b"Name", &[1, 0]);
        assert_eq!(
            bedrock_le_compound_merge_entry(None, "Damage", Some(&truncated_name))
                .unwrap_err(),
            Error {
                offset: 7,
                reason: "truncated Bedrock LE NBT",
            }
        );
        let mut mismatched_trailing = name.clone();
        mismatched_trailing.extend_from_slice(&damage);
        assert_eq!(
            bedrock_le_compound_merge_entry(None, "Damage", Some(&mismatched_trailing))
                .unwrap_err(),
            Error {
                offset: 3,
                reason: "Bedrock LE NBT merge entry name != key",
            }
        );
        // An End tag is not an entry, however much follows it.
        for end_entry in [&[0u8][..], &[0, 0][..]] {
            assert_eq!(
                bedrock_le_compound_merge_entry(None, "ench", Some(end_entry))
                    .unwrap_err(),
                Error {
                    offset: end_entry.len(),
                    reason: "trailing bytes in Bedrock LE NBT merge entry",
                }
            );
        }
        // Malformed after the replaced entry: no partial compound.
        let mut compound = vec![10, 0, 0];
        compound.extend_from_slice(&damage);
        compound.extend_from_slice(&[13, 1, 0, b'x', 0, 0]);
        assert_eq!(
            bedrock_le_compound_merge_entry(Some(&compound), "Damage", Some(&damage))
                .unwrap_err(),
            Error {
                offset: 3 + damage.len() + 1,
                reason: "bad Bedrock LE NBT tag",
            }
        );
        // Truncated where the root's End tag belongs.
        let mut truncated = vec![10, 0, 0];
        truncated.extend_from_slice(&damage);
        assert_eq!(
            bedrock_le_compound_merge_entry(Some(&truncated), "Damage", Some(&damage))
                .unwrap_err(),
            Error {
                offset: truncated.len(),
                reason: "truncated Bedrock LE NBT",
            }
        );
        // Trailing bytes past the root, and a root that is not a
        // compound at all.
        let mut trailing = truncated.clone();
        trailing.extend_from_slice(&[0, 0xAA]);
        assert_eq!(
            bedrock_le_compound_merge_entry(Some(&trailing), "Damage", Some(&damage))
                .unwrap_err(),
            Error {
                offset: trailing.len(),
                reason: "trailing bytes after Bedrock LE NBT root compound",
            }
        );
        for not_compound in [&[][..], &[1, 0, 0, 0][..]] {
            assert_eq!(
                bedrock_le_compound_merge_entry(Some(not_compound), "ench", None)
                    .unwrap_err(),
                Error {
                    offset: 0,
                    reason: "Bedrock LE NBT root is not a compound",
                }
            );
        }
    }

    /// Name/string lengths are `u16` in every LE walk on this owner:
    /// a compound the tree writer produced with a 40000-byte string
    /// (past the old signed-`i16` packet walker's cap) validates as
    /// a span, audits through [`bedrock_le_root_entries`], and
    /// survives a merge byte-for-byte instead of being dropped as
    /// malformed item NBT.
    #[test]
    fn bedrock_le_span_accepts_u16_string_lengths() {
        let root = NamedTag::new(
            "",
            Tag::compound([("Name", Tag::string(&"x".repeat(40_000)))]),
        );
        let bytes = write_bedrock_named(&root, Limits::default()).unwrap();
        assert_eq!(
            bedrock_le_compound_end(&bytes, 0).unwrap(),
            bytes.len()
        );
        assert!(bedrock_le_compound_has_entries(&bytes));
        assert_eq!(
            bedrock_le_root_entries(&bytes),
            Some(vec![(8, &b"Name"[..])])
        );
        let ench = [9, 4, 0, b'e', b'n', b'c', b'h', 10, 0, 0, 0, 0];
        let merged =
            bedrock_le_compound_merge_entry(Some(&bytes), "ench", Some(&ench))
                .unwrap()
                .unwrap();
        assert_eq!(
            bedrock_le_compound_end(&merged, 0).unwrap(),
            merged.len()
        );
        assert!(merged.windows(40_000).any(|w| w.iter().all(|&b| b == b'x')));
        // Removing the long entry leaves the appended one intact.
        let removed =
            bedrock_le_compound_merge_entry(Some(&merged), "Name", None)
                .unwrap()
                .unwrap();
        assert_eq!(
            bedrock_le_root_entries(&removed),
            Some(vec![(9, &b"ench"[..])])
        );
    }

    /// Fixed-width scalar lists validate as one span, with the
    /// per-element walk's refusals unchanged: a body truncated
    /// inside its last element fails at that element (a byte list
    /// still fails at the header's count check), an element past
    /// the depth cap is refused before its body while an empty
    /// list there is not, and a long list validates whole.
    #[test]
    fn bedrock_le_span_fixed_width_lists_keep_truncation_offsets() {
        for (element, width) in [(1u8, 1usize), (2, 2), (3, 4), (4, 8), (5, 4), (6, 8)] {
            // {l: [element; 3]} then the root End.
            let mut bytes = vec![10, 0, 0, 9, 1, 0, b'l', element];
            bytes.extend(3i32.to_le_bytes());
            let body = bytes.len();
            bytes.resize(body + width * 3, 0xAB);
            bytes.push(0);
            assert_eq!(
                bedrock_le_compound_end(&bytes, 0),
                Ok(bytes.len()),
                "element {element}"
            );
            let truncated = &bytes[..body + width * 3 - 1];
            let (offset, reason) = if width == 1 {
                (body, "truncated Bedrock LE NBT list")
            } else {
                (body + width * 2, "truncated Bedrock LE NBT")
            };
            assert_eq!(
                bedrock_le_compound_end(truncated, 0).unwrap_err(),
                Error { offset, reason },
                "element {element}"
            );
        }
        // A list at the depth cap: its element would sit one level
        // past it, so a non-empty list is refused at its body and
        // an empty one still validates.
        let at_cap = |len: i32| {
            let mut bytes = vec![10, 0, 0];
            for _ in 0..127 {
                bytes.extend_from_slice(&[10, 1, 0, b'a']);
            }
            bytes.extend_from_slice(&[9, 1, 0, b'l', 3]);
            bytes.extend(len.to_le_bytes());
            let body = bytes.len();
            bytes.resize(body + len as usize * 4, 0);
            bytes.resize(bytes.len() + 128, 0);
            (bytes, body)
        };
        let (bytes, body) = at_cap(1);
        assert_eq!(
            bedrock_le_compound_end(&bytes, 0).unwrap_err(),
            Error {
                offset: body,
                reason: "Bedrock LE NBT nested too deep",
            }
        );
        let (bytes, _) = at_cap(0);
        assert_eq!(bedrock_le_compound_end(&bytes, 0), Ok(bytes.len()));
        // A long int list validates whole, byte for byte.
        let mut bytes = vec![10, 0, 0, 9, 1, 0, b'l', 3];
        bytes.extend(100_000i32.to_le_bytes());
        bytes.resize(bytes.len() + 400_000, 0x5A);
        bytes.push(0);
        assert_eq!(bedrock_le_compound_end(&bytes, 0), Ok(bytes.len()));
        assert!(bedrock_le_compound_has_entries(&bytes));
    }

    /// The strict root audit keeps stored order and refuses every
    /// malformed form the registry's local walker refused: named
    /// root, duplicate keys (nested too), non-UTF-8 keys, negative
    /// or truncated lengths, unknown tags, trailing bytes. String
    /// payload contents are not validated, only their length.
    #[test]
    fn bedrock_le_root_entries_strict_audit() {
        // {Type: 0} and the firework_star root shape, in stored order.
        assert_eq!(
            bedrock_le_root_entries(&[
                10, 0, 0, 3, 4, 0, b'T', b'y', b'p', b'e', 0, 0, 0, 0, 0
            ]),
            Some(vec![(3, &b"Type"[..])])
        );
        assert_eq!(bedrock_le_root_entries(&[10, 0, 0, 0]), Some(vec![]));
        // Nested compound + list walk; non-UTF-8 string payload passes.
        let nested = [
            10, 0, 0, // root
            10, 1, 0, b'a', 8, 1, 0, b's', 1, 0, 0xFF, 0, // a:{s:"\xff"}
            9, 1, 0, b'l', 3, 2, 0, 0, 0, 1, 0, 0, 0, 2, 0, 0, 0, // l:[1,2]
            0,
        ];
        assert_eq!(
            bedrock_le_root_entries(&nested),
            Some(vec![(10, &b"a"[..]), (9, &b"l"[..])])
        );
        for bad in [
            &[][..],
            &[10, 1, 0, b'x', 0][..], // named root
            &[10, 0, 0, 0, 0][..],    // trailing byte
            // duplicate root key
            &[10, 0, 0, 1, 1, 0, b'x', 1, 1, 1, 0, b'x', 2, 0][..],
            // duplicate nested key
            &[
                10, 0, 0, 10, 1, 0, b'a', 1, 1, 0, b'x', 1, 1, 1, 0, b'x', 2, 0, 0,
            ][..],
            &[10, 0, 0, 1, 1, 0, 0xFF, 1, 0][..], // non-UTF-8 key
            &[10, 0, 0, 13, 1, 0, b'x', 0, 0][..], // unknown tag
            // negative list length
            &[10, 0, 0, 9, 1, 0, b'x', 3, 255, 255, 255, 255, 0][..],
            // list element tag 0 with elements / past LongArray
            &[10, 0, 0, 9, 1, 0, b'x', 0, 1, 0, 0, 0, 0][..],
            &[10, 0, 0, 9, 1, 0, b'x', 13, 0, 0, 0, 0, 0][..],
            &[10, 0, 0, 3, 1, 0, b'x', 1, 0][..], // truncated int
            // negative byte-array length
            &[10, 0, 0, 7, 1, 0, b'x', 255, 255, 255, 255, 0][..],
        ] {
            assert_eq!(bedrock_le_root_entries(bad), None, "{bad:?}");
        }
        // Payload nesting past depth 64 is malformed (65 nested compounds
        // reach exactly depth 64; the 66th crosses it).
        let deep = |n: usize| {
            let mut out = vec![10, 0, 0];
            for _ in 0..n {
                out.extend_from_slice(&[10, 1, 0, b'a']);
            }
            out.resize(out.len() + n + 1, 0);
            out
        };
        assert!(bedrock_le_root_entries(&deep(65)).is_some());
        assert_eq!(bedrock_le_root_entries(&deep(66)), None);
    }

    /// A compound with thousands of tiny entries audits in linear
    /// time (the duplicate check moves to a set past 32 entries
    /// instead of rescanning every earlier key), and a duplicate
    /// past that threshold — of an early key or a late one — is
    /// still refused.
    #[test]
    fn bedrock_le_root_entries_many_entries_stay_linear_and_strict() {
        let entry = |bytes: &mut Vec<u8>, key: &str| {
            bytes.push(1);
            bytes.extend_from_slice(&(key.len() as u16).to_le_bytes());
            bytes.extend_from_slice(key.as_bytes());
            bytes.push(7);
        };
        let mut bytes = vec![10, 0, 0];
        for i in 0..5_000 {
            entry(&mut bytes, &format!("k{i}"));
        }
        bytes.push(0);
        let entries = bedrock_le_root_entries(&bytes).unwrap();
        assert_eq!(entries.len(), 5_000);
        assert_eq!(entries.first(), Some(&(1, &b"k0"[..])));
        assert_eq!(entries.last(), Some(&(1, &b"k4999"[..])));
        for duplicate in ["k0", "k4999"] {
            let mut bytes = bytes.clone();
            bytes.pop();
            entry(&mut bytes, duplicate);
            bytes.push(0);
            assert_eq!(bedrock_le_root_entries(&bytes), None, "{duplicate}");
        }
    }
}

#[cfg(test)]
mod bedrock_network_writer_tests {
    use super::*;

    /// The streaming writer emits the packet layer's block-entity field
    /// order byte for byte (insertion order, not the tree writer's
    /// sorted compound order), and the owner reader reads it back as
    /// the same tree. In sorted order it equals the tree writer.
    #[test]
    fn streaming_writer_keeps_insertion_order_and_matches_tree() {
        let mut w = BedrockNetworkWriter::with_capacity(256);
        w.root_compound("");
        w.string("id", "Chest");
        w.int("x", -3);
        w.int("y", 64);
        w.int("z", 300);
        w.byte("isMovable", 1);
        w.list_start("Items", 10, 1);
        w.byte("Slot", 0);
        w.string("Name", "minecraft:stone");
        w.byte("Count", 64);
        w.short("Damage", 0);
        w.end(); // item compound
        w.list_start("sherds", 8, 0);
        w.long("seed", -1);
        w.float("ratio", 1.5);
        w.double("precise", -0.25);
        w.end(); // root
        let bytes = w.into_bytes();

        // Golden prefix: root, then `id` first (sorted order would put
        // `Count`-style capitals / `Items` before `id`).
        assert_eq!(&bytes[..5], &[10, 0, 8, 2, b'i']);
        let root = read_bedrock_network_exact(&bytes, Limits::default()).unwrap();
        assert_eq!(root.name, JavaString::default());
        assert_eq!(root.tag.get("id"), Some(&Tag::string("Chest")));
        assert_eq!(root.tag.get("x"), Some(&Tag::Int(-3)));
        assert_eq!(root.tag.get("z"), Some(&Tag::Int(300)));
        assert_eq!(root.tag.get("seed"), Some(&Tag::Long(-1)));
        assert_eq!(root.tag.get("ratio"), Some(&Tag::float(1.5)));
        assert_eq!(root.tag.get("precise"), Some(&Tag::double(-0.25)));
        assert_eq!(
            root.tag.get("sherds"),
            Some(&Tag::List(Vec::new()))
        );
        let items = root.tag.get("Items").and_then(Tag::as_list).unwrap();
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].get("Name"), Some(&Tag::string("minecraft:stone")));
        assert_eq!(items[0].get("Count"), Some(&Tag::Byte(64)));

        // Same entries in sorted key order == tree writer bytes.
        let tree = NamedTag::new(
            "",
            Tag::compound([
                ("Count", Tag::Byte(64)),
                ("Damage", Tag::Short(0)),
                ("id", Tag::string("Chest")),
            ]),
        );
        let mut sorted = BedrockNetworkWriter::new();
        sorted.root_compound("");
        sorted.byte("Count", 64);
        sorted.short("Damage", 0);
        sorted.string("id", "Chest");
        sorted.end();
        assert_eq!(
            sorted.as_bytes(),
            write_bedrock_network(&tree, Limits::default()).unwrap()
        );
    }

    /// Array entries and unnamed list elements stream byte for byte
    /// as the tree writer emits the same tree (sorted keys), so a
    /// string/int list or an array field needs no hand-rolled varint
    /// beside the owner; the owner reader reads it back whole.
    #[test]
    fn streaming_writer_arrays_and_list_elements_match_tree() {
        let mut w = BedrockNetworkWriter::new();
        w.root_compound("");
        w.byte_array("Bytes", &[1, 2, 255]);
        // Nested lists whose elements are arrays/lists stream too:
        // every element type the tree writer emits has a spelling.
        w.list_start("Chunks", 7, 2);
        w.element_byte_array(&[9]);
        w.element_byte_array(&[]);
        w.list_start("Flags", 1, 2);
        w.element_byte(1);
        w.element_byte(-1);
        w.list_start("Grid", 11, 1);
        w.element_int_array(&[7, -8]);
        w.int_array("Ints", &[-1, 300]);
        w.long_array("Longs", &[-1, 1 << 40]);
        w.list_start("Names", 8, 2);
        w.element_string("a");
        w.element_string("bc");
        w.list_start("Pairs", 9, 2);
        w.element_list_start(12, 1);
        w.element_long_array(&[1 << 40]);
        w.element_list_start(8, 1);
        w.element_string("deep");
        w.list_start("Scores", 3, 2);
        w.element_int(-3);
        w.element_int(300);
        w.end();
        let bytes = w.into_bytes();

        let tree = NamedTag::new(
            "",
            Tag::compound([
                ("Bytes", Tag::ByteArray(vec![1, 2, 255])),
                (
                    "Chunks",
                    Tag::List(vec![
                        Tag::ByteArray(vec![9]),
                        Tag::ByteArray(Vec::new()),
                    ]),
                ),
                (
                    "Flags",
                    Tag::List(vec![Tag::Byte(1), Tag::Byte(-1)]),
                ),
                (
                    "Grid",
                    Tag::List(vec![Tag::IntArray(vec![7, -8])]),
                ),
                ("Ints", Tag::IntArray(vec![-1, 300])),
                ("Longs", Tag::LongArray(vec![-1, 1 << 40])),
                (
                    "Names",
                    Tag::List(vec![Tag::string("a"), Tag::string("bc")]),
                ),
                (
                    "Pairs",
                    Tag::List(vec![
                        Tag::List(vec![Tag::LongArray(vec![1 << 40])]),
                        Tag::List(vec![Tag::string("deep")]),
                    ]),
                ),
                (
                    "Scores",
                    Tag::List(vec![Tag::Int(-3), Tag::Int(300)]),
                ),
            ]),
        );
        assert_eq!(
            bytes,
            write_bedrock_network(&tree, Limits::default()).unwrap()
        );
        assert_eq!(
            read_bedrock_network_exact(&bytes, Limits::default()).unwrap(),
            tree
        );
    }

    /// A list length past `i32::MAX` saturates at the widest length
    /// the reader accepts instead of zigzagging a value its `i32`
    /// length field cannot hold.
    #[test]
    fn streaming_writer_list_length_saturates() {
        let mut w = BedrockNetworkWriter::new();
        w.list_start("x", 1, usize::MAX);
        assert_eq!(
            w.as_bytes(),
            [9, 1, b'x', 1, 0xFE, 0xFF, 0xFF, 0xFF, 0x0F]
        );
        let mut w = BedrockNetworkWriter::new();
        w.element_list_start(1, i32::MAX as usize + 1);
        assert_eq!(w.as_bytes(), [1, 0xFE, 0xFF, 0xFF, 0xFF, 0x0F]);
    }

    /// The widest zigzag varints fill all ten bytes of the encoding
    /// buffer exactly: `i64::MIN` zigzags to `u64::MAX` and
    /// `i64::MAX` to `u64::MAX - 1`, neither spilling nor truncating.
    #[test]
    fn streaming_writer_widest_varints_fill_ten_bytes() {
        let mut w = BedrockNetworkWriter::new();
        w.element_long(i64::MIN);
        assert_eq!(
            w.as_bytes(),
            [0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0x01]
        );
        let mut w = BedrockNetworkWriter::new();
        w.element_long(i64::MAX);
        assert_eq!(
            w.as_bytes(),
            [0xFE, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0x01]
        );
        // A name past 127 bytes takes a two-byte length prefix and
        // still lands whole after it.
        let mut w = BedrockNetworkWriter::new();
        w.string(&"k".repeat(200), "v");
        assert_eq!(&w.as_bytes()[..4], &[8, 0xC8, 0x01, b'k']);
        assert_eq!(&w.as_bytes()[w.as_bytes().len() - 2..], &[1, b'v']);
    }
}

#[cfg(test)]
mod bedrock_ascii_string_tests {
    use super::*;

    /// The Bedrock ASCII string fast paths are byte-identical to the
    /// general UTF-8 path in both encodings, non-ASCII still goes
    /// through it, and every refusal keeps its reason, offset and
    /// rollback: unpaired surrogate, the little-endian `u16` length
    /// cap (network has none), and the byte limit at the body.
    #[test]
    fn bedrock_ascii_strings_match_the_general_path() {
        let root = NamedTag::new("", Tag::compound([("a", Tag::string("hi"))]));
        assert_eq!(
            write_bedrock_named(&root, Limits::default()).unwrap(),
            [10, 0, 0, 8, 1, 0, b'a', 2, 0, b'h', b'i', 0]
        );
        assert_eq!(
            write_bedrock_network(&root, Limits::default()).unwrap(),
            [10, 0, 8, 1, b'a', 2, b'h', b'i', 0]
        );
        // A long ASCII value crosses the writer's chunk buffer whole.
        let long_ascii = "x".repeat(200);
        let root = NamedTag::new(
            "",
            Tag::compound([("caf\u{e9}", Tag::string(&long_ascii))]),
        );
        for network in [false, true] {
            let bytes = if network {
                write_bedrock_network(&root, Limits::default()).unwrap()
            } else {
                write_bedrock_named(&root, Limits::default()).unwrap()
            };
            let back = if network {
                read_bedrock_network_exact(&bytes, Limits::default()).unwrap()
            } else {
                read_bedrock_named_exact(&bytes, Limits::default()).unwrap()
            };
            assert_eq!(back, root);
        }
        // Unpaired surrogate: refused, appended output rolled back.
        let lone = NamedTag::new(
            "",
            Tag::compound([("a", Tag::String(JavaString(vec![0xd800])))]),
        );
        let mut out = vec![0xAA];
        let refused = write_bedrock_named_into(&lone, Limits::default(), &mut out);
        assert_eq!(
            refused.unwrap_err().reason,
            "string is not valid UTF-8 for Bedrock NBT"
        );
        assert_eq!(out, [0xAA]);
        // Past the LE u16 cap an ASCII string refuses before its
        // prefix; the network varuint length carries it whole.
        let huge = NamedTag::new(
            "",
            Tag::compound([("a", Tag::string(&"y".repeat(65_536)))]),
        );
        assert_eq!(
            write_bedrock_named(&huge, Limits::default())
                .unwrap_err()
                .reason,
            "Bedrock NBT string exceeds 65535 bytes"
        );
        let bytes = write_bedrock_network(&huge, Limits::default()).unwrap();
        assert_eq!(
            read_bedrock_network_exact(&bytes, Limits::default()).unwrap(),
            huge
        );
        // Byte limit at the body: error offset is just past the
        // value's length prefix (root 3 + tag 1 + key 3 + prefix 2).
        let root = NamedTag::new("", Tag::compound([("a", Tag::string("hello"))]));
        let tight = Limits {
            max_bytes: 10,
            ..Limits::default()
        };
        let refused = write_bedrock_named(&root, tight).unwrap_err();
        assert_eq!(refused.reason, "byte limit exceeded");
        assert_eq!(refused.offset, 9);
        // Invalid UTF-8 on read is still refused, ASCII or not.
        assert!(read_bedrock_named(
            &[10, 0, 0, 8, 1, 0, b'a', 1, 0, 0xFF, 0],
            Limits::default()
        )
        .is_err());
    }

    /// The single-pass ASCII conversion falls back cleanly when a
    /// non-ASCII unit arrives after whole ASCII chunks have landed,
    /// and refusal precedence under a tight byte limit is the
    /// general path's: an unpaired surrogate refuses before its
    /// prefix (never as a byte limit), a valid body past the limit
    /// refuses just past its prefix, in both encodings.
    #[test]
    fn bedrock_ascii_single_pass_fallback_keeps_errors() {
        // NUL is ASCII here (one UTF-8 byte), unlike modified UTF-8.
        let root = NamedTag::new("", Tag::compound([("a", Tag::string("\0a"))]));
        assert_eq!(
            write_bedrock_named(&root, Limits::default()).unwrap(),
            [10, 0, 0, 8, 1, 0, b'a', 2, 0, 0, b'a', 0]
        );
        // A non-ASCII unit past the 64-byte chunk buffer: the
        // speculative ASCII chunks are rolled back and the whole
        // string re-encodes through the general path.
        let value = format!("{}\u{e9}{}", "x".repeat(200), "y".repeat(10));
        let root = NamedTag::new("", Tag::compound([("a", Tag::string(&value))]));
        let le = write_bedrock_named(&root, Limits::default()).unwrap();
        assert_eq!(
            read_bedrock_named_exact(&le, Limits::default()).unwrap(),
            root
        );
        let net = write_bedrock_network(&root, Limits::default()).unwrap();
        assert_eq!(
            read_bedrock_network_exact(&net, Limits::default()).unwrap(),
            root
        );
        // An unpaired surrogate after 100 ASCII units refuses at
        // the string's start (root + entry header: 7 LE, 5
        // network), with the appended output rolled back.
        let mut units = vec![u16::from(b'x'); 100];
        units.push(0xd800);
        let lone = NamedTag::new(
            "",
            Tag::compound([("a", Tag::String(JavaString(units)))]),
        );
        for (write, offset) in [
            (
                write_bedrock_named as fn(&NamedTag, Limits) -> Result<Vec<u8>, Error>,
                7,
            ),
            (write_bedrock_network, 5),
        ] {
            assert_eq!(
                write(&lone, Limits::default()).unwrap_err(),
                Error {
                    offset,
                    reason: "string is not valid UTF-8 for Bedrock NBT"
                }
            );
        }
        // Under a byte limit too tight for prefix plus body, the
        // unpaired surrogate still wins over the byte limit.
        let tight = Limits {
            max_bytes: 8,
            ..Limits::default()
        };
        assert_eq!(
            write_bedrock_named(&lone, tight).unwrap_err(),
            Error {
                offset: 7,
                reason: "string is not valid UTF-8 for Bedrock NBT"
            }
        );
        // A valid non-ASCII body past the limit refuses just past
        // its prefix (7 + 2 LE, 5 + 1 network), as an ASCII body
        // does in the network form.
        let root = NamedTag::new(
            "",
            Tag::compound([("a", Tag::string(&"\u{e9}".repeat(10)))]),
        );
        for (write, max_bytes, offset) in [
            (
                write_bedrock_named as fn(&NamedTag, Limits) -> Result<Vec<u8>, Error>,
                9,
                9,
            ),
            (write_bedrock_network, 6, 6),
        ] {
            let tight = Limits {
                max_bytes,
                ..Limits::default()
            };
            assert_eq!(
                write(&root, tight).unwrap_err(),
                Error {
                    offset,
                    reason: "byte limit exceeded"
                }
            );
        }
        let root = NamedTag::new("", Tag::compound([("a", Tag::string("hello"))]));
        let tight = Limits {
            max_bytes: 6,
            ..Limits::default()
        };
        assert_eq!(
            write_bedrock_network(&root, tight).unwrap_err(),
            Error {
                offset: 6,
                reason: "byte limit exceeded"
            }
        );
    }
}

#[cfg(test)]
mod bedrock_le_writer_tests {
    use super::*;

    /// The streaming fixed-LE writer is byte-identical to the tree
    /// writer for the same compound (keys written in the tree's
    /// sorted order), preserves caller order where the tree cannot
    /// (the `Trim{Material, Pattern}` splice entry), and caps an
    /// over-long string at a char boundary instead of wrapping its
    /// `u16` length.
    #[test]
    fn bedrock_le_writer_matches_tree_and_keeps_caller_order() {
        let mut w = BedrockLeWriter::with_capacity(256);
        w.root_compound("");
        w.byte_array("Bytes", &[1, 2, 255]);
        w.list_start("Flags", 1, 2);
        w.element_byte(1);
        w.element_byte(-1);
        w.int("Id", -300);
        w.int_array("Ints", &[-1, 300]);
        w.list_start("Names", 8, 2);
        w.element_string("a");
        w.element_string("bc");
        w.double("Pos", 1.5);
        w.string("Title", "hi");
        w.end();
        let bytes = w.into_bytes();
        let tree = NamedTag::new(
            "",
            Tag::compound([
                ("Bytes", Tag::ByteArray(vec![1, 2, 255])),
                ("Flags", Tag::List(vec![Tag::Byte(1), Tag::Byte(-1)])),
                ("Id", Tag::Int(-300)),
                ("Ints", Tag::IntArray(vec![-1, 300])),
                (
                    "Names",
                    Tag::List(vec![Tag::string("a"), Tag::string("bc")]),
                ),
                ("Pos", Tag::double(1.5)),
                ("Title", Tag::string("hi")),
            ]),
        );
        assert_eq!(bytes, write_bedrock_named(&tree, Limits::default()).unwrap());
        assert_eq!(
            read_bedrock_named_exact(&bytes, Limits::default()).unwrap(),
            tree
        );
        // Caller order, not sorted order: Material before Pattern,
        // exactly the splice entry the item layer hand-rolled.
        let mut w = BedrockLeWriter::new();
        w.compound_start("Trim");
        w.string("Material", "gold");
        w.string("Pattern", "sentry");
        w.end();
        let entry = w.into_bytes();
        let merged =
            bedrock_le_compound_merge_entry(None, "Trim", Some(&entry)).unwrap();
        let root =
            read_bedrock_named_exact(&merged.unwrap(), Limits::default()).unwrap();
        let trim = root.tag.get("Trim").unwrap();
        assert_eq!(trim.get("Material"), Some(&Tag::string("gold")));
        assert_eq!(trim.get("Pattern"), Some(&Tag::string("sentry")));
        // Over-long value: capped at 65535 on a char boundary, so
        // the compound still validates and reads back.
        let mut w = BedrockLeWriter::new();
        w.root_compound("");
        w.string("a", &"\u{e9}".repeat(40_000));
        w.end();
        let bytes = w.into_bytes();
        assert_eq!(bedrock_le_compound_end(&bytes, 0).unwrap(), bytes.len());
        let root = read_bedrock_named_exact(&bytes, Limits::default()).unwrap();
        assert_eq!(
            root.tag.get("a").unwrap().as_string().unwrap().len(),
            65_534
        );
    }
    /// A list length past `i32::MAX` saturates instead of wrapping
    /// to the negative length every LE reader refuses.
    #[test]
    fn bedrock_le_writer_list_length_saturates() {
        let mut w = BedrockLeWriter::new();
        w.list_start("x", 1, usize::MAX);
        assert_eq!(
            w.as_bytes(),
            [9, 1, 0, b'x', 1, 0xFF, 0xFF, 0xFF, 0x7F]
        );
        let mut w = BedrockLeWriter::new();
        w.element_list_start(1, i32::MAX as usize + 1);
        assert_eq!(w.as_bytes(), [1, 0xFF, 0xFF, 0xFF, 0x7F]);
    }
}

#[cfg(test)]
mod component_and_network_end_tests {
    use super::*;

    /// A lone End network root is one node, as the writer and the
    /// named/Bedrock readers count it: `max_nodes: 0` refuses it,
    /// while the vanilla heap quota still charges it nothing.
    #[test]
    fn network_end_root_counts_as_one_node() {
        let no_nodes = Limits {
            max_nodes: 0,
            ..Limits::default()
        };
        assert_eq!(
            read_network(&[0], no_nodes).unwrap_err().reason,
            "node limit exceeded"
        );
        assert_eq!(
            read_network(&[0], Limits::default()).unwrap(),
            (Tag::End, 1)
        );
        assert_eq!(
            read_network_accounted(&[0], Limits::default(), 0).unwrap(),
            (Tag::End, 1)
        );
        // The writer side of the same bound.
        assert!(write_network(&Tag::End, no_nodes).is_err());
    }

    /// Disk save canonicalizes NaN payloads and folds negative zero
    /// exactly as vanilla does, so a component value carrying those
    /// forms (nested included) validates and saves in canonical form
    /// instead of being refused; a value that cannot cross the wire
    /// at all (a string past the modified-UTF-8 cap) still refuses.
    #[test]
    fn component_validation_accepts_disk_canonical_floats() {
        for value in [
            Tag::Float(0x7f80_0001),
            Tag::Float(0xffc0_0001),
            Tag::Float(0x8000_0000),
            Tag::Double(0xfff8_0000_0000_0001),
            Tag::Double(0x8000_0000_0000_0000),
            Tag::compound([
                ("a", Tag::List(vec![Tag::Float(0x7f80_0001)])),
                ("b", Tag::Double(0x8000_0000_0000_0000)),
            ]),
        ] {
            assert_eq!(validate_component_value(&value), Ok(()), "{value:?}");
        }
        // A broad list of non-canonical floats canonicalizes element
        // by element on the depth-bounded walk, not a work list
        // holding a reference per element.
        let broad = Tag::List(vec![Tag::Float(0x7f80_0001); 100_000]);
        assert_eq!(validate_component_value(&broad), Ok(()));
        let too_long = Tag::string(&"x".repeat(65_536));
        assert!(validate_component_value(&too_long).is_err());
        assert!(validate_component_value(&Tag::End).is_err());
    }
}

#[cfg(test)]
mod non_compound_root_tests {
    use super::*;

    /// A root list's element compound is not the root compound, nor a
    /// compound on a bounded parent path, however its depth lines up:
    /// its entries read exactly as the plain reader reads them, with
    /// no bounded rejection and no streamed list.
    #[test]
    fn a_root_list_of_compounds_neither_bounds_nor_streams() {
        // Root list [{b:{x:1b, x:2b}}]: the duplicate key is Java
        // last-wins plainly, and no parent path reaches this `b`.
        let bounded_bytes: &[u8] = &[
            9, 0, 0, 10, 0, 0, 0, 1, 10, 0, 1, b'b', 1, 0, 1, b'x', 1, 1, 0, 1, b'x', 2, 0,
            0,
        ];
        let budget = Bounded {
            parents: &[&["p"]],
            key: "b",
            max_bytes: 16,
            max_depth: 1,
        };
        let (named, used, rejected) =
            read_named_bounded(bounded_bytes, Limits::default(), budget).unwrap();
        let (plain, _) = read_named(bounded_bytes, Limits::default()).unwrap();
        assert_eq!((used, rejected), (bounded_bytes.len(), 0));
        assert_eq!(named, plain);
        assert_eq!(
            named.tag.as_list().unwrap()[0]
                .get("b")
                .and_then(|b| b.get("x")),
            Some(&Tag::Byte(2))
        );

        // Root list [{states:[7]}]: the visitor never runs and the
        // list stays in the tree.
        let mut streamed_bytes = vec![9, 0, 0, 10, 0, 0, 0, 1, 9, 0, 6];
        streamed_bytes.extend(b"states");
        streamed_bytes.extend([3, 0, 0, 0, 1, 0, 0, 0, 7, 0]);
        let (read, used) = read_named_streaming(
            &streamed_bytes,
            Limits::default(),
            "states",
            &mut |_| panic!("visitor must not run under a root list"),
        )
        .unwrap();
        let (plain, _) = read_named(&streamed_bytes, Limits::default()).unwrap();
        assert_eq!(used, streamed_bytes.len());
        assert_eq!(read, plain);
    }
}

#[cfg(test)]
mod compound_clone_tests {
    use super::*;

    /// Converting a compound to a tag clones it: a shallow compound
    /// converts as before, and a compound nested far past the
    /// readers' 512 depth bound (built in memory, as patterns are)
    /// converts whole instead of overflowing the stack in the
    /// recursive map clone.
    #[test]
    fn compound_conversion_clones_deep_trees_without_recursion() {
        let shallow = Tag::compound([("a", Tag::List(vec![Tag::Int(1), Tag::string("x")]))]);
        let Tag::Compound(map) = &shallow else {
            panic!("compound")
        };
        assert_eq!(Tag::from(map), shallow);

        let nested = |levels: usize| {
            let mut tag = Tag::Int(7);
            for _ in 0..levels {
                tag = Tag::compound([("a", tag)]);
            }
            tag
        };
        // Just past the shallow-clone bound, the deep path still
        // preserves the whole tree.
        let deep = nested(129);
        let Tag::Compound(map) = &deep else {
            panic!("compound")
        };
        let cloned = Tag::from(map);
        assert_eq!(cloned, deep);
        discard_tag(cloned);
        discard_tag(deep);

        let deep = nested(100_000);
        let Tag::Compound(map) = &deep else {
            panic!("compound")
        };
        let cloned = Tag::from(map);
        let mut current = &cloned;
        let mut depth = 0;
        while let Some(next) = current.get("a") {
            depth += 1;
            current = next;
        }
        assert_eq!(depth, 100_000);
        assert_eq!(current, &Tag::Int(7));
        discard_tag(cloned);
        discard_tag(deep);
    }
}

#[cfg(test)]
mod non_ascii_string_writer_tests {
    use super::*;

    /// Non-ASCII strings write chunk-encoded straight from their
    /// UTF-16 units (no intermediate `String` on the Bedrock path,
    /// no per-unit `put` on the Java path) with the same bytes,
    /// refusals and error offsets as before: BMP, astral (surrogate
    /// pair), NUL-bearing and buffer-crossing bodies round-trip in
    /// every encoding; an unpaired surrogate refuses before the
    /// length prefix and ahead of the too-long refusal; and a body
    /// one byte past the byte limit reports the offset the old
    /// paths reported (after the prefix on Bedrock, where the
    /// failing unit starts on Java).
    #[test]
    fn non_ascii_strings_encode_in_chunks_with_unchanged_errors() {
        let value = format!(
            "caf\u{e9} \u{1f600} \u{633}\u{644}\u{627}\u{645} \0\u{e9} {} {}",
            "\u{e9}".repeat(100),
            "\u{1f600}".repeat(40)
        );
        let root = NamedTag::new("", Tag::compound([("k", Tag::string(&value))]));
        let le = write_bedrock_named(&root, Limits::default()).unwrap();
        assert_eq!(
            read_bedrock_named_exact(&le, Limits::default()).unwrap(),
            root
        );
        let net = write_bedrock_network(&root, Limits::default()).unwrap();
        assert_eq!(
            read_bedrock_network_exact(&net, Limits::default()).unwrap(),
            root
        );
        let named = write_named(&root, Limits::default()).unwrap();
        assert_eq!(read_named(&named, Limits::default()).unwrap().0, root);
        // The exact Bedrock bytes of one astral string, both forms.
        let small = NamedTag::new("", Tag::compound([("k", Tag::string("\u{e9}\u{1f600}"))]));
        assert_eq!(
            write_bedrock_named(&small, Limits::default()).unwrap(),
            [10, 0, 0, 8, 1, 0, b'k', 6, 0, 0xc3, 0xa9, 0xf0, 0x9f, 0x98, 0x80, 0]
        );
        assert_eq!(
            write_bedrock_network(&small, Limits::default()).unwrap(),
            [10, 0, 8, 1, b'k', 6, 0xc3, 0xa9, 0xf0, 0x9f, 0x98, 0x80, 0]
        );
        // Java modified UTF-8: NUL and each surrogate half take
        // their three/two-byte forms, never the UTF-8 astral form.
        let java = NamedTag::new("", Tag::string("\0\u{1f600}"));
        let bytes = write_named(&java, Limits::default()).unwrap();
        assert_eq!(
            bytes,
            [8, 0, 0, 0, 8, 0xc0, 0x80, 0xed, 0xa0, 0xbd, 0xed, 0xb8, 0x80]
        );
        assert_eq!(read_named(&bytes, Limits::default()).unwrap().0, java);

        // Unpaired surrogates refuse before the prefix (root id +
        // empty name = 3 bytes in), ahead of the too-long refusal.
        for units in [
            vec![0xd800],
            vec![0xdc00],
            vec![0xd800, 0x61],
            {
                let mut units = vec![0xe9; 40_000];
                units.push(0xd800);
                units
            },
        ] {
            let root = NamedTag::new("", Tag::String(JavaString(units)));
            assert_eq!(
                write_bedrock_named(&root, Limits::default()).unwrap_err(),
                Error {
                    offset: 3,
                    reason: "string is not valid UTF-8 for Bedrock NBT"
                }
            );
        }
        // A valid body past the LE u16 cap refuses at the same spot.
        let root = NamedTag::new("", Tag::string(&"\u{e9}".repeat(40_000)));
        assert_eq!(
            write_bedrock_named(&root, Limits::default()).unwrap_err(),
            Error {
                offset: 3,
                reason: "Bedrock NBT string exceeds 65535 bytes"
            }
        );
        // One byte past the byte limit: Bedrock checks the body
        // whole after its prefix (offset 5 LE, 3 network); Java
        // reports where the failing two-byte unit starts (23).
        let root = NamedTag::new("", Tag::string(&"\u{e9}".repeat(10)));
        let limits = |max_bytes| Limits {
            max_bytes,
            ..Limits::default()
        };
        assert_eq!(
            write_bedrock_named(&root, limits(24)).unwrap_err(),
            Error {
                offset: 5,
                reason: "byte limit exceeded"
            }
        );
        assert!(write_bedrock_named(&root, limits(25)).is_ok());
        assert_eq!(
            write_bedrock_network(&root, limits(22)).unwrap_err(),
            Error {
                offset: 3,
                reason: "byte limit exceeded"
            }
        );
        assert!(write_bedrock_network(&root, limits(23)).is_ok());
        assert_eq!(
            write_named(&root, limits(24)).unwrap_err(),
            Error {
                offset: 23,
                reason: "byte limit exceeded"
            }
        );
        assert!(write_named(&root, limits(25)).is_ok());
    }

    #[test]
    fn primitive_arrays_bulk_transfer_keeps_bytes_and_error_offsets() {
        // Past the writers' 256-byte encode buffer in both widths,
        // with sign/extreme values, in every encoding.
        let ints: Vec<i32> = (0..200).map(|i| i * 1_000_003 - i32::MAX / 2).collect();
        let longs: Vec<i64> = (0..200).map(|i| i * 1_000_000_007 - i64::MAX / 2).collect();
        let root = NamedTag::new(
            "",
            Tag::compound([
                ("ints", Tag::IntArray(ints)),
                ("longs", Tag::LongArray(longs)),
            ]),
        );
        let named = write_named(&root, Limits::default()).unwrap();
        assert_eq!(read_named(&named, Limits::default()).unwrap().0, root);
        let le = write_bedrock_named(&root, Limits::default()).unwrap();
        assert_eq!(
            read_bedrock_named_exact(&le, Limits::default()).unwrap(),
            root
        );
        let net = write_bedrock_network(&root, Limits::default()).unwrap();
        assert_eq!(
            read_bedrock_network_exact(&net, Limits::default()).unwrap(),
            root
        );
        // Exact Java bytes of a small array pin the bulk encoder.
        let small = NamedTag::new("", Tag::IntArray(vec![1, -2]));
        assert_eq!(
            write_named(&small, Limits::default()).unwrap(),
            [11, 0, 0, 0, 0, 0, 2, 0, 0, 0, 1, 0xff, 0xff, 0xff, 0xfe]
        );
        // A body cut by the byte limit still fails at the first
        // element that does not fit whole (network root: id + count
        // = 5 bytes, then 4 bytes per int; limit 5 + 8 + 2 leaves
        // the third int starting at offset 13), and the append
        // writer rolls the partial root back.
        let tag = Tag::IntArray(vec![7; 10]);
        let limits = Limits {
            max_bytes: 15,
            ..Limits::default()
        };
        let mut out = vec![0xaa];
        assert_eq!(
            write_network_into(&tag, limits, &mut out).unwrap_err(),
            Error {
                offset: 13,
                reason: "byte limit exceeded"
            }
        );
        assert_eq!(out, [0xaa]);
        // Same cut in Bedrock LE (root id + empty name + count = 7).
        let root = NamedTag::new("", Tag::LongArray(vec![7; 10]));
        let limits = Limits {
            max_bytes: 7 + 16 + 3,
            ..Limits::default()
        };
        assert_eq!(
            write_bedrock_named(&root, limits).unwrap_err(),
            Error {
                offset: 23,
                reason: "byte limit exceeded"
            }
        );
        // Exact Bedrock network bytes of small arrays pin the
        // buffered varint encoder (zigzag count and elements).
        assert_eq!(
            write_bedrock_network(&small, Limits::default()).unwrap(),
            [11, 0, 4, 2, 3]
        );
        let small_longs = NamedTag::new("", Tag::LongArray(vec![1, -2]));
        assert_eq!(
            write_bedrock_network(&small_longs, Limits::default()).unwrap(),
            [12, 0, 4, 2, 3]
        );
        // Same cut in Bedrock network varints (root id + empty
        // name + count = 3): a widest-form int takes 5 bytes, so a
        // limit leaving 2 past the first fails at the second
        // element's start, and a widest-form long takes 10.
        let root = NamedTag::new("", Tag::IntArray(vec![i32::MAX; 10]));
        let limits = Limits {
            max_bytes: 3 + 5 + 2,
            ..Limits::default()
        };
        assert_eq!(
            write_bedrock_network(&root, limits).unwrap_err(),
            Error {
                offset: 8,
                reason: "byte limit exceeded"
            }
        );
        let root = NamedTag::new("", Tag::LongArray(vec![i64::MAX; 10]));
        let limits = Limits {
            max_bytes: 3 + 10 + 3,
            ..Limits::default()
        };
        assert_eq!(
            write_bedrock_network(&root, limits).unwrap_err(),
            Error {
                offset: 13,
                reason: "byte limit exceeded"
            }
        );
        // A truncated fixed-width body is refused by the length
        // check, not decoded partially.
        let mut truncated = write_named(&small, Limits::default()).unwrap();
        truncated.pop();
        assert_eq!(
            read_named(&truncated, Limits::default())
                .unwrap_err()
                .reason,
            "collection exceeds available bytes"
        );
    }

    #[test]
    fn list_writers_single_scan_keeps_error_precedence_and_bytes() {
        // The writers' one pre-scan (End + differing type) must
        // report exactly what the two separate scans did: an `End`
        // wins over a type difference before it, at the offset
        // before the list header, in every encoding; a differing
        // type alone wraps in Java and refuses in Bedrock.
        let with_end = Tag::List(vec![Tag::Int(1), Tag::Byte(2), Tag::End]);
        assert_eq!(
            write_network(&with_end, Limits::default()).unwrap_err(),
            Error {
                offset: 1,
                reason: "End cannot be a list element"
            }
        );
        let root = NamedTag::new("", with_end);
        // Root id + empty name: 3 bytes fixed-LE, 2 network. The
        // cast coerces both writers to one fn-pointer type: bare fn
        // items each have their own type, so the array does not
        // type-check without it (E0308).
        for (write, offset) in [
            (
                write_bedrock_named as fn(&NamedTag, Limits) -> Result<Vec<u8>, Error>,
                3,
            ),
            (write_bedrock_network, 2),
        ] {
            assert_eq!(
                write(&root, Limits::default()).unwrap_err(),
                Error {
                    offset,
                    reason: "End cannot be a list element"
                }
            );
        }
        let mixed = Tag::List(vec![Tag::Int(1), Tag::string("x")]);
        let bytes = write_network(&mixed, Limits::default()).unwrap();
        assert_eq!(
            bytes,
            [
                9, 10, 0, 0, 0, 2, // list of synthetic compounds
                3, 0, 0, 0, 0, 0, 1, 0, // {"": 1}
                8, 0, 0, 0, 1, b'x', 0, // {"": "x"}
            ]
        );
        assert_eq!(read_network(&bytes, Limits::default()).unwrap().0, mixed);
        let root = NamedTag::new("", mixed);
        // Fn-pointer cast as above, so the two writers share a type.
        for (write, offset) in [
            (
                write_bedrock_named as fn(&NamedTag, Limits) -> Result<Vec<u8>, Error>,
                3,
            ),
            (write_bedrock_network, 2),
        ] {
            assert_eq!(
                write(&root, Limits::default()).unwrap_err(),
                Error {
                    offset,
                    reason: "Bedrock NBT list elements must share one type"
                }
            );
        }
        // Empty and broad homogeneous lists keep their bytes and
        // round-trip in every encoding.
        assert_eq!(
            write_network(&Tag::List(Vec::new()), Limits::default()).unwrap(),
            [9, 0, 0, 0, 0, 0]
        );
        let broad = Tag::List((0..100_000).map(Tag::Int).collect());
        let bytes = write_network(&broad, Limits::default()).unwrap();
        assert_eq!(read_network(&bytes, Limits::default()).unwrap().0, broad);
        let root = NamedTag::new("", broad);
        let le = write_bedrock_named(&root, Limits::default()).unwrap();
        assert_eq!(
            read_bedrock_named_exact(&le, Limits::default()).unwrap(),
            root
        );
        let net = write_bedrock_network(&root, Limits::default()).unwrap();
        assert_eq!(
            read_bedrock_network_exact(&net, Limits::default()).unwrap(),
            root
        );
    }

    /// The scalar-list fast paths (both readers, both writers) keep
    /// the per-element loop's bytes, values and limit errors: every
    /// scalar type round-trips in every encoding past the bounded
    /// preallocation, Java still folds negative zero and
    /// canonicalizes NaNs on disk while Bedrock keeps the bits, and
    /// a node/byte/heap limit that runs out inside a list reports
    /// the same offset and reason (node ahead of byte at the same
    /// element) as the loop they bypass.
    #[test]
    fn scalar_lists_keep_bytes_values_and_limit_errors() {
        let lists = [
            Tag::List((0..5_000).map(|i| Tag::Byte((i % 251) as i8)).collect()),
            Tag::List((0..5_000).map(|i| Tag::Short(i as i16 - 2_500)).collect()),
            Tag::List((0..5_000).map(|i| Tag::Int(i * 37 - 90_000)).collect()),
            Tag::List((0..5_000).map(|i| Tag::Long(i64::from(i) << 40)).collect()),
            Tag::List(vec![
                Tag::Float(0x8000_0000),
                Tag::Float(0x7fc0_0001),
                Tag::Float(1.5f32.to_bits()),
            ]),
            Tag::List(vec![
                Tag::Double(0x8000_0000_0000_0000),
                Tag::Double(0x7ff8_0000_0000_0001),
                Tag::Double((-2.5f64).to_bits()),
            ]),
        ];
        for list in &lists {
            let bytes = write_network(list, Limits::default()).unwrap();
            let back = read_network(&bytes, Limits::default()).unwrap().0;
            let root = NamedTag::new("", list.clone());
            let le = write_bedrock_named(&root, Limits::default()).unwrap();
            assert_eq!(
                read_bedrock_named_exact(&le, Limits::default()).unwrap(),
                root
            );
            let net = write_bedrock_network(&root, Limits::default()).unwrap();
            assert_eq!(
                read_bedrock_network_exact(&net, Limits::default()).unwrap(),
                root
            );
            match list {
                // Java loading folds negative zero; NaN bits survive
                // the network form.
                Tag::List(values) if matches!(values[0], Tag::Float(_)) => {
                    assert_eq!(
                        back,
                        Tag::List(vec![
                            Tag::Float(0),
                            Tag::Float(0x7fc0_0001),
                            Tag::Float(1.5f32.to_bits()),
                        ])
                    );
                    // The disk form canonicalizes the NaN instead.
                    let named = write_named(&root, Limits::default()).unwrap();
                    assert_eq!(
                        read_named(&named, Limits::default()).unwrap().0.tag,
                        Tag::List(vec![
                            Tag::Float(0),
                            Tag::Float(0x7fc0_0000),
                            Tag::Float(1.5f32.to_bits()),
                        ])
                    );
                }
                Tag::List(values) if matches!(values[0], Tag::Double(_)) => {
                    assert_eq!(
                        back,
                        Tag::List(vec![
                            Tag::Double(0),
                            Tag::Double(0x7ff8_0000_0000_0001),
                            Tag::Double((-2.5f64).to_bits()),
                        ])
                    );
                }
                _ => assert_eq!(back, *list),
            }
        }
        // Writer limits inside a Java list: header 6 bytes, two
        // whole ints, then the third element is where both the node
        // budget (root + two elements) and a byte cap two bytes
        // into it run out; node wins when both do.
        let ints = Tag::List(vec![Tag::Int(1), Tag::Int(2), Tag::Int(3)]);
        for (limits, reason) in [
            (
                Limits {
                    max_nodes: 3,
                    ..Limits::default()
                },
                "node limit exceeded",
            ),
            (
                Limits {
                    max_bytes: 16,
                    ..Limits::default()
                },
                "byte limit exceeded",
            ),
            (
                Limits {
                    max_bytes: 16,
                    max_nodes: 3,
                    ..Limits::default()
                },
                "node limit exceeded",
            ),
        ] {
            assert_eq!(
                write_network(&ints, limits),
                Err(Error { offset: 14, reason })
            );
        }
        // The same inside a Bedrock network list: root and list
        // headers 4 bytes (tag, empty name, element tag, zigzag
        // length), one byte per small int.
        let root = NamedTag::new("", ints.clone());
        for (limits, offset, reason) in [
            (
                Limits {
                    max_nodes: 3,
                    ..Limits::default()
                },
                6,
                "node limit exceeded",
            ),
            (
                Limits {
                    max_bytes: 6,
                    ..Limits::default()
                },
                6,
                "byte limit exceeded",
            ),
            (
                Limits {
                    max_bytes: 6,
                    max_nodes: 3,
                    ..Limits::default()
                },
                6,
                "node limit exceeded",
            ),
        ] {
            assert_eq!(
                write_bedrock_network(&root, limits),
                Err(Error { offset, reason })
            );
        }
        // Heap quota inside a Java list: 36 for the list, 4 per
        // element slot, 12 per int entry; one byte short refuses
        // at the third element, exactly the quota reads whole.
        let bytes = write_network(&ints, Limits::default()).unwrap();
        assert_eq!(
            read_network_accounted(&bytes, Limits::default(), 84)
                .unwrap()
                .0,
            ints
        );
        assert_eq!(
            read_network_accounted(&bytes, Limits::default(), 83),
            Err(Error {
                offset: 14,
                reason: "heap quota exceeded"
            })
        );
        // A truncated fixed-width body and a malformed network
        // varint element still refuse.
        assert!(read_network(&bytes[..bytes.len() - 1], Limits::default()).is_err());
        let net = write_bedrock_network(&root, Limits::default()).unwrap();
        assert!(read_bedrock_network(&net[..net.len() - 1], Limits::default()).is_err());
        let bad_varint = [9, 0, 3, 6, 0x80, 0x80, 0x80, 0x80, 0x80, 1];
        assert_eq!(
            read_bedrock_network(&bad_varint, Limits::default()),
            Err(Error {
                offset: 9,
                reason: "varint overflow"
            })
        );
        let bad_long = [9, 0, 4, 2, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 2];
        assert_eq!(
            read_bedrock_network(&bad_long, Limits::default()),
            Err(Error {
                offset: 14,
                reason: "varint overflow"
            })
        );
        // A varint cut by the byte limit reports that limit at the
        // missing byte, ahead of truncation at the same position:
        // one int element in a three-byte varint past the header.
        let wide = [9, 0, 3, 2, 0x80, 0x80, 1];
        assert_eq!(
            read_bedrock_network(
                &wide,
                Limits {
                    max_bytes: 6,
                    ..Limits::default()
                }
            ),
            Err(Error {
                offset: 6,
                reason: "byte limit exceeded"
            })
        );
        assert_eq!(
            read_bedrock_network(&wide[..6], Limits::default()),
            Err(Error {
                offset: 6,
                reason: "truncated input"
            })
        );
    }
}

#[cfg(test)]
mod discard_tag_tests {
    use super::*;

    /// Discarding is breadth-flat and depth-safe: a broad list/compound
    /// releases through iterator frames (no work queue holding every
    /// child), and a tree nested far past the readers' depth bound
    /// releases without recursive drops overflowing the stack.
    #[test]
    fn discard_tag_is_breadth_flat_and_depth_safe() {
        let broad_list = Tag::List(
            (0..100_000)
                .map(|i| Tag::compound([("v", Tag::Int(i))]))
                .collect(),
        );
        discard_tag(broad_list);
        let broad_compound = Tag::compound(
            (0..10_000).map(|i| (format!("k{i:05}"), Tag::List(vec![Tag::Int(i)]))),
        );
        discard_tag(broad_compound);

        let mut deep = Tag::Int(7);
        for i in 0..100_000 {
            deep = if i % 2 == 0 {
                Tag::List(vec![deep])
            } else {
                Tag::compound([("a", deep)])
            };
        }
        discard_tag(deep);
        discard_tag(Tag::End);
        discard_tag(Tag::String("leaf".into()));
    }
}

#[cfg(test)]
mod clone_tag_tests {
    use super::*;

    /// Cloning is breadth-flat and depth-safe, as discarding is: a
    /// broad list/compound clones through iterator frames (no work
    /// queue holding every child, no `split_off` copy of the
    /// finished children) and stays independent of the original,
    /// and a tree nested far past the readers' depth bound clones
    /// whole instead of overflowing the stack. Every scalar form,
    /// empty containers and an empty compound key survive as-is.
    #[test]
    fn clone_tag_is_breadth_flat_depth_safe_and_exact() {
        let mixed = Tag::compound([
            ("", Tag::End),
            ("bytes", Tag::ByteArray(vec![1, 2, 255])),
            ("empty_compound", Tag::Compound(Compound::new())),
            ("empty_list", Tag::List(Vec::new())),
            ("float", Tag::Float(0x7f80_0001)),
            ("ints", Tag::IntArray(vec![1, -2])),
            ("longs", Tag::LongArray(vec![1, -2])),
            (
                "nested",
                Tag::List(vec![
                    Tag::compound([("v", Tag::string("x"))]),
                    Tag::List(Vec::new()),
                ]),
            ),
            ("string", Tag::String(JavaString(vec![0xd800, 0x61]))),
        ]);
        assert_eq!(clone_tag(&mixed), mixed);
        assert_eq!(clone_tag(&Tag::End), Tag::End);
        assert_eq!(clone_tag(&Tag::List(Vec::new())), Tag::List(Vec::new()));

        let broad_list = Tag::List(
            (0..100_000)
                .map(|i| Tag::compound([("v", Tag::Int(i))]))
                .collect(),
        );
        let mut cloned = clone_tag(&broad_list);
        assert_eq!(cloned, broad_list);
        // The clone owns its containers: mutating it leaves the
        // original's first element untouched.
        cloned.as_list_mut().unwrap()[0] = Tag::Int(-1);
        assert_eq!(
            broad_list.as_list().unwrap()[0].get("v"),
            Some(&Tag::Int(0))
        );
        discard_tag(cloned);
        discard_tag(broad_list);

        let broad_compound = Tag::compound(
            (0..10_000).map(|i| (format!("k{i:05}"), Tag::List(vec![Tag::Int(i)]))),
        );
        let cloned = clone_tag(&broad_compound);
        assert_eq!(cloned, broad_compound);
        discard_tag(cloned);
        discard_tag(broad_compound);

        let mut deep = Tag::Int(7);
        for i in 0..100_000 {
            deep = if i % 2 == 0 {
                Tag::List(vec![deep])
            } else {
                Tag::compound([("a", deep)])
            };
        }
        let cloned = clone_tag(&deep);
        // Walk the clone down iteratively: `==` and drop would both
        // recurse over the whole depth.
        let mut current = &cloned;
        let mut depth = 0;
        loop {
            match current {
                Tag::List(values) => current = &values[0],
                Tag::Compound(_) => current = current.get("a").unwrap(),
                leaf => {
                    assert_eq!(leaf, &Tag::Int(7));
                    break;
                }
            }
            depth += 1;
        }
        assert_eq!(depth, 100_000);
        discard_tag(cloned);
        discard_tag(deep);
    }
}
