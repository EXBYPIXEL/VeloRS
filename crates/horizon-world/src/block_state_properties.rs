//! A block state's properties: a few name/value pairs, sorted by name, read
//! like the `BTreeMap<String, String>` they replace. A registry's states share
//! their strings (35,723 vanilla states hold 158,409 properties made of 237
//! distinct strings): one string for the whole process instead of a B-tree
//! leaf (544 bytes) and two allocations per property. Shared strings are
//! never freed, nor counted: cloning a state copies pointers, so world
//! generation threads cloning the same states don't contend on counters.
//!
//! Honest scope: this sorted-pairs representation is a local storage
//! choice, not a Horizon transplant; what is harmonized is the spelling
//! (Horizon's string form, with Bedrock's typed values read into it, see
//! [`deserialize_property_value`]). Live owner: `chunk::BlockState`'s
//! `properties` (re-exported as `chunk::BlockProperties`), filled by the
//! registry readers (`registry::facts`, `registry::snapshot`,
//! `BlockRegistry::from_states` sharing strings) and read wherever a
//! state's properties decide output. The interning machinery
//! ([`SharedStrings`], [`BlockProperties::share`],
//! [`BlockProperties::from_shared`]) is crate-internal: its only callers
//! are those registry readers, and interning leaks by design, so no
//! outside caller may feed it arbitrary (e.g. player-supplied) strings.
use std::{
    borrow::Borrow,
    cmp::Ordering,
    collections::BTreeMap,
    fmt,
    hash::{Hash, Hasher},
    ops::Deref,
    sync::Mutex,
};

/// A property name or value: owned, or one string a registry shares.
#[derive(Clone)]
enum Text {
    Owned(String),
    Shared(&'static String),
}
impl Deref for Text {
    type Target = String;
    fn deref(&self) -> &String {
        match self {
            Self::Owned(s) => s,
            Self::Shared(s) => s,
        }
    }
}
impl Text {
    fn into_string(self) -> String {
        match self {
            Self::Owned(s) => s,
            Self::Shared(s) => s.clone(),
        }
    }
    fn to_mut(&mut self) -> &mut String {
        if let Self::Shared(s) = self {
            *self = Self::Owned((**s).clone());
        }
        match self {
            Self::Owned(s) => s,
            Self::Shared(_) => unreachable!(),
        }
    }
    /// Equal contents. Two shares of one string (a registry's states
    /// share theirs, see the module docs) are equal by pointer,
    /// without reading every byte of both copies of the same string.
    fn eq_text(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Shared(a), Self::Shared(b)) if std::ptr::eq(*a, *b) => true,
            _ => **self == **other,
        }
    }
    /// Content order, with the same shared-pointer shortcut as
    /// [`Text::eq_text`]: one shared string orders equal to itself.
    fn cmp_text(&self, other: &Self) -> Ordering {
        match (self, other) {
            (Self::Shared(a), Self::Shared(b)) if std::ptr::eq(*a, *b) => Ordering::Equal,
            _ => (**self).cmp(&**other),
        }
    }
}

type Interned = horizon_core::fast_hash::FxHashMap<&'static str, &'static String>;
/// Every string a registry's states share, for the process: registries'
/// names and values only (a few hundred), never a player's.
static INTERNED: Mutex<Option<Interned>> = Mutex::new(None);

/// The strings one registry's states share ([`BlockProperties::share`]):
/// the process's, with the ones already met at hand.
#[derive(Default)]
pub(crate) struct SharedStrings(Interned);
impl SharedStrings {
    pub(crate) fn get(&mut self, text: &str) -> &'static String {
        if let Some(shared) = self.0.get(text) {
            return shared;
        }
        let mut interned = INTERNED.lock().unwrap_or_else(|e| e.into_inner());
        let interned = interned.get_or_insert_with(Interned::default);
        let shared = match interned.get(text) {
            Some(shared) => *shared,
            None => {
                let shared: &'static String = Box::leak(Box::new(text.to_owned()));
                interned.insert(shared.as_str(), shared);
                shared
            }
        };
        self.0.insert(shared.as_str(), shared);
        shared
    }
}

/// A block state's properties by name, in name order.
#[derive(Clone, Default)]
pub struct BlockProperties(Box<[(Text, Text)]>);

impl BlockProperties {
    pub fn new() -> Self {
        Self::default()
    }
    fn position<Q: Ord + ?Sized>(&self, key: &Q) -> Result<usize, usize>
    where
        String: Borrow<Q>,
    {
        self.0.binary_search_by(|(k, _)| (**k).borrow().cmp(key))
    }
    pub fn get<Q: Ord + ?Sized>(&self, key: &Q) -> Option<&String>
    where
        String: Borrow<Q>,
    {
        self.position(key).ok().map(|i| &*self.0[i].1)
    }
    pub fn get_mut<Q: Ord + ?Sized>(&mut self, key: &Q) -> Option<&mut String>
    where
        String: Borrow<Q>,
    {
        let i = self.position(key).ok()?;
        Some(self.0[i].1.to_mut())
    }
    pub fn contains_key<Q: Ord + ?Sized>(&self, key: &Q) -> bool
    where
        String: Borrow<Q>,
    {
        self.position(key).is_ok()
    }
    /// Sets `key` to `value`; the value it had, if any.
    pub fn insert(&mut self, key: String, value: String) -> Option<String> {
        match self.position(key.as_str()) {
            Ok(i) => Some(std::mem::replace(&mut self.0[i].1, Text::Owned(value)).into_string()),
            Err(i) => {
                let mut pairs = std::mem::take(&mut self.0).into_vec();
                // Exact room for the one new pair: growing by the
                // vector's usual doubling would leave spare capacity
                // the boxed slice then shrinks away, reallocating and
                // copying every pair a second time for one insert.
                pairs.reserve_exact(1);
                pairs.insert(i, (Text::Owned(key), Text::Owned(value)));
                self.0 = pairs.into_boxed_slice();
                None
            }
        }
    }
    pub fn remove<Q: Ord + ?Sized>(&mut self, key: &Q) -> Option<String>
    where
        String: Borrow<Q>,
    {
        let i = self.position(key).ok()?;
        // Rebuild at the exact kept length: removing in place would
        // leave one pair of spare capacity, which the boxed slice
        // then shrinks away, reallocating and copying every kept
        // pair a second time (after the removal's own shift).
        let pairs = std::mem::take(&mut self.0).into_vec();
        let mut kept = Vec::with_capacity(pairs.len() - 1);
        let mut removed = None;
        for (index, pair) in pairs.into_iter().enumerate() {
            if index == i {
                removed = Some(pair.1);
            } else {
                kept.push(pair);
            }
        }
        self.0 = kept.into_boxed_slice();
        Some(removed.expect("position is in bounds").into_string())
    }
    pub fn len(&self) -> usize {
        self.0.len()
    }
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
    pub fn iter(&self) -> Iter<'_> {
        Iter(self.0.iter())
    }
    pub fn keys(&self) -> impl DoubleEndedIterator<Item = &String> + ExactSizeIterator {
        self.0.iter().map(|(k, _)| &**k)
    }
    pub fn values(&self) -> impl DoubleEndedIterator<Item = &String> + ExactSizeIterator {
        self.0.iter().map(|(_, v)| &**v)
    }
    /// These properties over the strings `strings` holds, which other states
    /// share (a registry's states, built once). Strings already shared stay.
    pub(crate) fn share(&mut self, strings: &mut SharedStrings) {
        for text in self.0.iter_mut().flat_map(|(k, v)| [k, v]) {
            if let Text::Owned(owned) = text {
                *text = Text::Shared(strings.get(owned));
            }
        }
    }
    /// Shared names and values, collected as a `BTreeMap` collects them.
    pub(crate) fn from_shared(mut pairs: Vec<(&'static String, &'static String)>) -> Self {
        // A repeated name is usually the one shared string (merged
        // spellings share theirs), so it orders equal to itself by
        // pointer, as in `Text::cmp_text`, without reading its bytes
        // on every sort comparison; an equal string from another
        // allocation still compares by content below.
        pairs.sort_by(|a, b| {
            if std::ptr::eq(a.0, b.0) {
                Ordering::Equal
            } else {
                a.0.cmp(b.0)
            }
        });
        // Dedupe in place first (shared pairs are `Copy`, the last
        // value of a name wins): the kept vector then gets the exact
        // distinct count as its capacity, so a repeated name (the
        // registry readers merge spellings weakest-to-strongest) does
        // not leave spare capacity the boxed slice shrinks away,
        // reallocating and copying every pair a second time.
        let mut kept_len = 0;
        for read in 0..pairs.len() {
            let (k, v) = pairs[read];
            if kept_len > 0
                && (std::ptr::eq(pairs[kept_len - 1].0, k) || *pairs[kept_len - 1].0 == *k)
            {
                pairs[kept_len - 1].1 = v;
            } else {
                pairs[kept_len] = (k, v);
                kept_len += 1;
            }
        }
        pairs.truncate(kept_len);
        let mut kept: Vec<(Text, Text)> = Vec::with_capacity(pairs.len());
        kept.extend(
            pairs
                .into_iter()
                .map(|(k, v)| (Text::Shared(k), Text::Shared(v))),
        );
        Self(kept.into_boxed_slice())
    }
}

pub struct Iter<'a>(std::slice::Iter<'a, (Text, Text)>);
impl<'a> Iterator for Iter<'a> {
    type Item = (&'a String, &'a String);
    fn next(&mut self) -> Option<Self::Item> {
        self.0.next().map(|(k, v)| (&**k, &**v))
    }
    fn size_hint(&self) -> (usize, Option<usize>) {
        self.0.size_hint()
    }
}
impl DoubleEndedIterator for Iter<'_> {
    fn next_back(&mut self) -> Option<Self::Item> {
        self.0.next_back().map(|(k, v)| (&**k, &**v))
    }
}
impl ExactSizeIterator for Iter<'_> {}
impl std::iter::FusedIterator for Iter<'_> {}

impl<'a> IntoIterator for &'a BlockProperties {
    type Item = (&'a String, &'a String);
    type IntoIter = Iter<'a>;
    fn into_iter(self) -> Iter<'a> {
        self.iter()
    }
}
impl IntoIterator for BlockProperties {
    type Item = (String, String);
    type IntoIter = IntoIter;
    fn into_iter(self) -> IntoIter {
        IntoIter(self.0.into_vec().into_iter())
    }
}
pub struct IntoIter(std::vec::IntoIter<(Text, Text)>);
impl Iterator for IntoIter {
    type Item = (String, String);
    fn next(&mut self) -> Option<(String, String)> {
        self.0
            .next()
            .map(|(k, v)| (k.into_string(), v.into_string()))
    }
    fn size_hint(&self) -> (usize, Option<usize>) {
        self.0.size_hint()
    }
}
impl DoubleEndedIterator for IntoIter {
    fn next_back(&mut self) -> Option<(String, String)> {
        self.0
            .next_back()
            .map(|(k, v)| (k.into_string(), v.into_string()))
    }
}
impl ExactSizeIterator for IntoIter {}
impl std::iter::FusedIterator for IntoIter {}
/// As a `BTreeMap` collects: sorted by name, the last value of a name wins.
impl FromIterator<(String, String)> for BlockProperties {
    fn from_iter<I: IntoIterator<Item = (String, String)>>(iter: I) -> Self {
        let mut pairs: Vec<(String, String)> = iter.into_iter().collect();
        // Stable: equal names keep their order, and the last one is kept.
        pairs.sort_by(|a, b| a.0.cmp(&b.0));
        // Dedupe in place first, as `from_shared` does: the kept
        // vector then gets the exact distinct count as its capacity,
        // so a repeated name does not leave spare capacity the boxed
        // slice shrinks away, reallocating and copying every pair a
        // second time.
        let mut kept_len = 0;
        for read in 0..pairs.len() {
            if kept_len > 0 && pairs[kept_len - 1].0 == pairs[read].0 {
                let value = std::mem::take(&mut pairs[read].1);
                pairs[kept_len - 1].1 = value;
            } else {
                if kept_len != read {
                    let pair = (
                        std::mem::take(&mut pairs[read].0),
                        std::mem::take(&mut pairs[read].1),
                    );
                    pairs[kept_len] = pair;
                }
                kept_len += 1;
            }
        }
        pairs.truncate(kept_len);
        let mut kept: Vec<(Text, Text)> = Vec::with_capacity(pairs.len());
        kept.extend(
            pairs
                .into_iter()
                .map(|(k, v)| (Text::Owned(k), Text::Owned(v))),
        );
        Self(kept.into_boxed_slice())
    }
}
impl Extend<(String, String)> for BlockProperties {
    /// One merge, not an `insert` per pair: each insert reallocates
    /// the boxed slice, so extending by k pairs copied every pair k
    /// times. Semantics are insert-by-insert's (and a `BTreeMap`
    /// collect's): sorted by name, an incoming value replaces the
    /// existing one, and the last of a repeated incoming name wins.
    fn extend<I: IntoIterator<Item = (String, String)>>(&mut self, iter: I) {
        let mut incoming: Vec<(String, String)> = iter.into_iter().collect();
        if incoming.is_empty() {
            return;
        }
        // Stable: equal names keep their order, and the last one is kept.
        incoming.sort_by(|a, b| a.0.cmp(&b.0));
        // Dedupe in place, as `from_iter` does: collecting the kept
        // pairs into a second vector would allocate it and copy every
        // incoming pair into it, only for the merge below to copy
        // them again into its own exact-capacity vector.
        let mut kept_len = 0;
        for read in 0..incoming.len() {
            if kept_len > 0 && incoming[kept_len - 1].0 == incoming[read].0 {
                let value = std::mem::take(&mut incoming[read].1);
                incoming[kept_len - 1].1 = value;
            } else {
                if kept_len != read {
                    let pair = (
                        std::mem::take(&mut incoming[read].0),
                        std::mem::take(&mut incoming[read].1),
                    );
                    incoming[kept_len] = pair;
                }
                kept_len += 1;
            }
        }
        incoming.truncate(kept_len);
        let deduped = incoming;
        // Exact capacity (an overwritten name adds no pair), so the
        // boxed slice below does not shrink-reallocate either.
        let overwritten = deduped
            .iter()
            .filter(|(k, _)| self.position(k.as_str()).is_ok())
            .count();
        if overwritten == deduped.len() {
            // No new name: replace the values in place, as `insert`
            // does, instead of merging into a fresh vector that
            // allocates and copies every pair only to box the same
            // names back up. The existing names stay (they may be
            // shared strings); only the values are replaced, so
            // states sharing them are untouched.
            for (key, value) in deduped {
                let i = self
                    .position(key.as_str())
                    .expect("counted as overwritten above");
                self.0[i].1 = Text::Owned(value);
            }
            return;
        }
        let existing = std::mem::take(&mut self.0).into_vec();
        let mut merged = Vec::with_capacity(existing.len() + deduped.len() - overwritten);
        let mut existing = existing.into_iter().peekable();
        let mut deduped = deduped.into_iter().peekable();
        loop {
            match (existing.peek(), deduped.peek()) {
                (Some((name, _)), Some((key, _))) => match (**name).cmp(key) {
                    Ordering::Less => merged.push(existing.next().unwrap()),
                    Ordering::Greater => {
                        let (k, v) = deduped.next().unwrap();
                        merged.push((Text::Owned(k), Text::Owned(v)));
                    }
                    // The existing name stays (it may be a shared
                    // string); only the value is replaced, as in
                    // `insert`, so states sharing it are untouched.
                    Ordering::Equal => {
                        let (name, _) = existing.next().unwrap();
                        let (_, v) = deduped.next().unwrap();
                        merged.push((name, Text::Owned(v)));
                    }
                },
                (Some(_), None) => merged.push(existing.next().unwrap()),
                (None, Some(_)) => {
                    let (k, v) = deduped.next().unwrap();
                    merged.push((Text::Owned(k), Text::Owned(v)));
                }
                (None, None) => break,
            }
        }
        self.0 = merged.into_boxed_slice();
    }
}
impl<const N: usize> From<[(String, String); N]> for BlockProperties {
    fn from(pairs: [(String, String); N]) -> Self {
        pairs.into_iter().collect()
    }
}
impl From<BTreeMap<String, String>> for BlockProperties {
    fn from(map: BTreeMap<String, String>) -> Self {
        Self(
            map.into_iter()
                .map(|(k, v)| (Text::Owned(k), Text::Owned(v)))
                .collect(),
        )
    }
}
impl From<BlockProperties> for BTreeMap<String, String> {
    fn from(properties: BlockProperties) -> Self {
        properties.into_iter().collect()
    }
}

impl<Q: Ord + ?Sized> std::ops::Index<&Q> for BlockProperties
where
    String: Borrow<Q>,
{
    type Output = String;
    /// Panics when the key is missing, as a `BTreeMap` does.
    fn index(&self, key: &Q) -> &String {
        self.get(key).expect("no entry found for key")
    }
}
impl<Q: Ord + ?Sized> std::ops::IndexMut<&Q> for BlockProperties
where
    String: Borrow<Q>,
{
    /// Panics when the key is missing, as a `BTreeMap` does. A shared
    /// value is copied first (see `get_mut`), so other states sharing
    /// the string keep their value.
    fn index_mut(&mut self, key: &Q) -> &mut String {
        self.get_mut(key).expect("no entry found for key")
    }
}
impl serde::Serialize for BlockProperties {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_map(self.iter())
    }
}
/// Bedrock harmonization: a Bedrock block state's values are typed
/// (`"open_bit": true`, `"facing_direction": 5`) where Horizon's are all
/// strings (`"open": "true"`, `"facing": "east"`). Reading either form
/// yields the Horizon string form, so a Bedrock state object deserializes
/// into the same properties its string spelling would; serializing stays
/// the string map above.
///
/// Read one property value in Horizon's string form, handing that form to
/// `read`: the one owner of the typed-value spellings above, so the
/// registry's shared-string reader (`registry::facts`) and this type's own
/// `Deserialize` cannot drift apart. An integer written as a JSON float
/// (`5.0`, `1e2`, as some Bedrock state dumps spell it) reads as the same
/// integer; a non-integral float is not a block state value and is refused.
/// The accepted integer range is `i64` through `u64` at any delivered
/// width, 128-bit deliveries included.
pub(crate) fn deserialize_property_value<'de, D, T>(
    deserializer: D,
    read: impl FnOnce(&str) -> T,
) -> Result<T, D::Error>
where
    D: serde::Deserializer<'de>,
{
    struct Visitor<F>(Option<F>);
    impl<'de, F, T> serde::de::Visitor<'de> for Visitor<F>
    where
        F: FnOnce(&str) -> T,
    {
        type Value = T;
        fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
            f.write_str("a block property value: string, boolean or integer")
        }
        fn visit_str<E: serde::de::Error>(mut self, v: &str) -> Result<T, E> {
            Ok((self.0.take().unwrap())(v))
        }
        fn visit_string<E: serde::de::Error>(mut self, v: String) -> Result<T, E> {
            Ok((self.0.take().unwrap())(&v))
        }
        fn visit_bool<E: serde::de::Error>(mut self, v: bool) -> Result<T, E> {
            Ok((self.0.take().unwrap())(if v { "true" } else { "false" }))
        }
        fn visit_i64<E: serde::de::Error>(mut self, v: i64) -> Result<T, E> {
            Ok((self.0.take().unwrap())(&v.to_string()))
        }
        fn visit_u64<E: serde::de::Error>(mut self, v: u64) -> Result<T, E> {
            Ok((self.0.take().unwrap())(&v.to_string()))
        }
        // A format may deliver an integer at 128-bit width even when it
        // fits the plain spellings' range (`i64` through `u64`): read it
        // as that integer, and refuse only what that range cannot hold,
        // as the float spelling below does. Without these, serde's
        // default visitor rejects every 128-bit delivery outright.
        fn visit_i128<E: serde::de::Error>(mut self, v: i128) -> Result<T, E> {
            if v < i64::MIN as i128 || v > u64::MAX as i128 {
                return Err(E::custom("block property integer value is out of range"));
            }
            Ok((self.0.take().unwrap())(&v.to_string()))
        }
        fn visit_u128<E: serde::de::Error>(mut self, v: u128) -> Result<T, E> {
            if v > u64::MAX as u128 {
                return Err(E::custom("block property integer value is out of range"));
            }
            Ok((self.0.take().unwrap())(&v.to_string()))
        }
        fn visit_f64<E: serde::de::Error>(mut self, v: f64) -> Result<T, E> {
            // Only an exactly integral float is an integer spelling, in
            // the same range the plain spellings above accept (`i64`
            // through `u64`): `1e19` must read as the integer
            // `10000000000000000000` does, not be refused for exceeding
            // `i64`. Anything else would silently change the value.
            if v.fract() != 0.0
                || v < -9_223_372_036_854_775_808.0
                || v >= 18_446_744_073_709_551_616.0
            {
                return Err(E::custom("block property value is not an integer"));
            }
            let text = if v < 9_223_372_036_854_775_808.0 {
                (v as i64).to_string()
            } else {
                (v as u64).to_string()
            };
            Ok((self.0.take().unwrap())(&text))
        }
    }
    deserializer.deserialize_any(Visitor(Some(read)))
}

impl<'de> serde::Deserialize<'de> for BlockProperties {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct Value(String);
        impl<'de> serde::Deserialize<'de> for Value {
            fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
                deserialize_property_value(deserializer, |v| Value(v.to_owned()))
            }
        }
        // Straight into the sorted pairs (last value of a name wins, as a
        // map collect does) instead of through a `BTreeMap` first: this
        // type is the one owner of a state's property map.
        struct MapVisitor;
        impl<'de> serde::de::Visitor<'de> for MapVisitor {
            type Value = BlockProperties;
            fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
                f.write_str("a block state's properties")
            }
            fn visit_map<A: serde::de::MapAccess<'de>>(
                self,
                mut map: A,
            ) -> Result<BlockProperties, A::Error> {
                // The hint is the input's word for it: cap the reservation
                // (no block has anywhere near 64 properties) so a crafted
                // length cannot force a huge allocation before any entry.
                let mut pairs = Vec::with_capacity(map.size_hint().unwrap_or(0).min(64));
                while let Some((key, value)) = map.next_entry::<String, Value>()? {
                    pairs.push((key, value.0));
                }
                Ok(pairs.into_iter().collect())
            }
        }
        deserializer.deserialize_map(MapVisitor)
    }
}

// Compared, ordered and hashed as the `BTreeMap` they replace: pair by pair.
impl PartialEq for BlockProperties {
    fn eq(&self, other: &Self) -> bool {
        // Length first: a prefix of a longer state is unequal without
        // reading any pair. Then pair by pair, shared strings by
        // pointer (see `Text::eq_text`).
        self.0.len() == other.0.len()
            && self
                .0
                .iter()
                .zip(other.0.iter())
                .all(|((ak, av), (bk, bv))| ak.eq_text(bk) && av.eq_text(bv))
    }
}
impl Eq for BlockProperties {}
impl PartialEq<BTreeMap<String, String>> for BlockProperties {
    fn eq(&self, other: &BTreeMap<String, String>) -> bool {
        self.iter().eq(other.iter())
    }
}
impl PartialOrd for BlockProperties {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for BlockProperties {
    fn cmp(&self, other: &Self) -> Ordering {
        // Pair by pair as the iterator comparison did, shared strings
        // by pointer (see `Text::cmp_text`); a common prefix orders
        // by length, the shorter first.
        for ((ak, av), (bk, bv)) in self.0.iter().zip(other.0.iter()) {
            match ak.cmp_text(bk).then_with(|| av.cmp_text(bv)) {
                Ordering::Equal => {}
                ordering => return ordering,
            }
        }
        self.0.len().cmp(&other.0.len())
    }
}
impl Hash for BlockProperties {
    fn hash<H: Hasher>(&self, state: &mut H) {
        state.write_usize(self.len());
        for pair in self {
            pair.hash(state);
        }
    }
}
impl fmt::Debug for BlockProperties {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_map().entries(self.iter()).finish()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn map(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
        pairs
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect()
    }

    #[test]
    fn reads_and_writes_as_the_map_it_replaces() {
        let pairs = [
            ("waterlogged", "false"),
            ("facing", "north"),
            ("half", "top"),
        ];
        let mut map = map(&pairs);
        let mut properties: BlockProperties = pairs
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect();
        let same = |p: &BlockProperties, m: &BTreeMap<String, String>| {
            assert!(p.iter().eq(m.iter()));
            assert_eq!(p.len(), m.len());
            assert_eq!(format!("{p:?}"), format!("{m:?}"));
        };
        same(&properties, &map);
        assert_eq!(properties.get("facing"), map.get("facing"));
        assert_eq!(properties.get("shape"), None);
        assert_eq!(
            properties.insert("facing".into(), "east".into()),
            map.insert("facing".into(), "east".into())
        );
        assert_eq!(
            properties.insert("axis".into(), "y".into()),
            map.insert("axis".into(), "y".into())
        );
        *properties.get_mut("half").unwrap() = "bottom".into();
        *map.get_mut("half").unwrap() = "bottom".into();
        assert_eq!(properties.remove("waterlogged"), map.remove("waterlogged"));
        assert_eq!(properties.remove("waterlogged"), None);
        same(&properties, &map);
        assert_eq!(BTreeMap::from(properties), map);
    }

    #[test]
    fn collects_as_a_map_does() {
        let pairs = [("b", "1"), ("a", "2"), ("b", "3")];
        let properties: BlockProperties = pairs
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect();
        assert!(properties.iter().eq(map(&pairs).iter()));
        // Runs of a repeated name (the in-place dedupe): only the
        // last value of each name survives, in name order, however
        // the repeats interleave; all-same and empty collect too.
        let pairs = [
            ("b", "1"),
            ("a", "1"),
            ("b", "2"),
            ("a", "2"),
            ("b", "3"),
            ("c", "1"),
        ];
        let properties: BlockProperties = pairs
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect();
        assert_eq!(properties.len(), 3);
        assert!(properties.iter().eq(map(&pairs).iter()));
        assert_eq!(properties.get("a").map(String::as_str), Some("2"));
        assert_eq!(properties.get("b").map(String::as_str), Some("3"));
        let same: BlockProperties = [("a", "1"), ("a", "2"), ("a", "3")]
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect();
        assert_eq!(same.len(), 1);
        assert_eq!(same.get("a").map(String::as_str), Some("3"));
        let empty: BlockProperties = std::iter::empty::<(String, String)>().collect();
        assert!(empty.is_empty());
    }

    #[test]
    fn remove_keeps_the_rest_as_the_map_does() {
        // Removing the first, a middle and the last name, then the
        // only remaining one (the exact-length rebuild): the rest
        // stay in name order with their values, a missing name
        // removes nothing, and a state sharing the strings is
        // untouched.
        let mut strings = SharedStrings::default();
        let pairs = map(&[("a", "1"), ("b", "2"), ("c", "3"), ("d", "4")]);
        let mut properties = BlockProperties::from(pairs.clone());
        let mut sharing = BlockProperties::from(pairs.clone());
        properties.share(&mut strings);
        sharing.share(&mut strings);
        let mut expected = pairs.clone();
        for key in ["a", "c", "d", "missing", "b"] {
            assert_eq!(properties.remove(key), expected.remove(key), "{key}");
            assert!(properties.iter().eq(expected.iter()), "{key}");
            assert_eq!(properties.len(), expected.len(), "{key}");
        }
        assert!(properties.is_empty());
        assert!(sharing.iter().eq(pairs.iter()));
    }

    #[test]
    fn extend_merges_as_inserting_each_pair_does() {
        // Overwriting an existing name, a repeated incoming name (the
        // last wins) and a new name sorting in, in one extend: the
        // result is the map's, and a state sharing the overwritten
        // strings keeps its values.
        let mut strings = SharedStrings::default();
        let pairs = map(&[("facing", "north"), ("lit", "true")]);
        let mut a = BlockProperties::from(pairs.clone());
        let mut b = BlockProperties::from(pairs.clone());
        a.share(&mut strings);
        b.share(&mut strings);
        let incoming = [
            ("lit", "false"),
            ("axis", "y"),
            ("lit", "true"),
            ("facing", "east"),
        ];
        let mut expected = pairs;
        expected.extend(
            incoming
                .iter()
                .map(|(k, v)| (k.to_string(), v.to_string())),
        );
        a.extend(
            incoming
                .iter()
                .map(|(k, v)| (k.to_string(), v.to_string())),
        );
        assert!(a.iter().eq(expected.iter()));
        assert_eq!(a.len(), 3);
        assert_eq!(b.get("facing").map(String::as_str), Some("north"));
        assert_eq!(b.get("lit").map(String::as_str), Some("true"));
        // Extending by nothing changes nothing.
        a.extend(std::iter::empty::<(String, String)>());
        assert!(a.iter().eq(expected.iter()));
    }

    #[test]
    fn extend_overwriting_every_name_keeps_the_rest_as_the_map_does() {
        // Regression for the in-place path in `extend`: when every
        // incoming name already exists (a repeated one included, its
        // last value winning), the values are replaced and nothing
        // else moves — the other names keep their values and order,
        // the length is unchanged, and a state sharing the strings
        // keeps its values.
        let mut strings = SharedStrings::default();
        let pairs = map(&[("axis", "y"), ("facing", "north"), ("lit", "true")]);
        let mut a = BlockProperties::from(pairs.clone());
        let mut b = BlockProperties::from(pairs.clone());
        a.share(&mut strings);
        b.share(&mut strings);
        let incoming = [("lit", "false"), ("facing", "east"), ("lit", "true")];
        let mut expected = pairs.clone();
        expected.extend(
            incoming
                .iter()
                .map(|(k, v)| (k.to_string(), v.to_string())),
        );
        a.extend(
            incoming
                .iter()
                .map(|(k, v)| (k.to_string(), v.to_string())),
        );
        assert_eq!(a.len(), pairs.len());
        assert!(a.iter().eq(expected.iter()));
        assert_eq!(a.get("axis").map(String::as_str), Some("y"));
        assert_eq!(a.get("facing").map(String::as_str), Some("east"));
        assert_eq!(a.get("lit").map(String::as_str), Some("true"));
        assert!(b.iter().eq(pairs.iter()));
    }

    #[test]
    fn extend_compacts_repeated_incoming_names_as_the_map_does() {
        // Regression for the in-place dedupe in `extend`: repeated
        // incoming names compact to one pair each with the last value
        // winning, whether the repeats interleave before sorting,
        // are the only incoming name, or overwrite an existing name,
        // and the pairs after a run of repeats shift into place
        // without leaving a stale pair behind.
        let cases: [(&[(&str, &str)], &[(&str, &str)]); 4] = [
            (
                &[],
                &[
                    ("b", "1"),
                    ("a", "1"),
                    ("b", "2"),
                    ("a", "2"),
                    ("c", "1"),
                    ("a", "3"),
                ],
            ),
            (&[("facing", "north")], &[("axis", "x"), ("axis", "y")]),
            (
                &[("axis", "x"), ("facing", "north")],
                &[
                    ("facing", "east"),
                    ("axis", "y"),
                    ("facing", "south"),
                    ("lit", "true"),
                    ("lit", "false"),
                ],
            ),
            (
                &[("b", "0")],
                &[("a", "1"), ("a", "2"), ("b", "1"), ("b", "2"), ("c", "1")],
            ),
        ];
        for (existing, incoming) in cases {
            let mut expected = map(existing);
            expected.extend(
                incoming
                    .iter()
                    .map(|(k, v)| (k.to_string(), v.to_string())),
            );
            let mut properties = BlockProperties::from(map(existing));
            properties.extend(
                incoming
                    .iter()
                    .map(|(k, v)| (k.to_string(), v.to_string())),
            );
            assert_eq!(properties.len(), expected.len(), "{existing:?} {incoming:?}");
            assert!(
                properties.iter().eq(expected.iter()),
                "{existing:?} {incoming:?}"
            );
            for (key, value) in &expected {
                assert_eq!(properties.get(key), Some(value), "{key}");
            }
        }
    }

    #[test]
    fn orders_and_hashes_as_the_map_does() {
        let sets = [
            vec![],
            vec![("a", "1")],
            vec![("a", "2")],
            vec![("a", "1"), ("b", "1")],
            vec![("b", "0")],
        ];
        let hash = |value: &dyn Fn(&mut std::collections::hash_map::DefaultHasher)| {
            let mut hasher = std::collections::hash_map::DefaultHasher::new();
            value(&mut hasher);
            hasher.finish()
        };
        for a in &sets {
            for b in &sets {
                let (pa, pb) = (BlockProperties::from(map(a)), BlockProperties::from(map(b)));
                assert_eq!(pa.cmp(&pb), map(a).cmp(&map(b)), "{a:?} {b:?}");
                assert_eq!(pa == pb, map(a) == map(b));
            }
            let p = BlockProperties::from(map(a));
            assert_eq!(hash(&|h| p.hash(h)), hash(&|h| map(a).hash(h)));
        }
    }

    #[test]
    fn bedrock_typed_values_read_as_the_string_form() {
        // Bedrock state objects carry typed values; Horizon's are strings.
        let typed: BlockProperties =
            serde_json::from_str(r#"{"open_bit":true,"facing_direction":5,"half":"top"}"#)
                .unwrap();
        let strings: BlockProperties =
            serde_json::from_str(r#"{"open_bit":"true","facing_direction":"5","half":"top"}"#)
                .unwrap();
        assert_eq!(typed, strings);
        assert_eq!(typed.get("open_bit").map(String::as_str), Some("true"));
        // Serializing stays the string map, and round-trips.
        let json = serde_json::to_string(&typed).unwrap();
        assert_eq!(
            serde_json::from_str::<BlockProperties>(&json).unwrap(),
            typed
        );
        // A repeated name keeps its last value, as a map collect does.
        let repeated: BlockProperties =
            serde_json::from_str(r#"{"facing":"north","facing":"east"}"#).unwrap();
        assert_eq!(repeated.get("facing").map(String::as_str), Some("east"));
        assert_eq!(repeated.len(), 1);
        // An integer spelled as a JSON float is the same integer.
        let float: BlockProperties =
            serde_json::from_str(r#"{"facing_direction":5.0,"age":1e2}"#).unwrap();
        assert_eq!(float.get("facing_direction").map(String::as_str), Some("5"));
        assert_eq!(float.get("age").map(String::as_str), Some("100"));
        // The float spelling reads in the same range as the plain one:
        // past `i64::MAX` it is the `u64` the plain spelling reads as.
        let plain: BlockProperties =
            serde_json::from_str(r#"{"age":10000000000000000000}"#).unwrap();
        let float: BlockProperties = serde_json::from_str(r#"{"age":1e19}"#).unwrap();
        assert_eq!(float, plain);
        assert_eq!(
            float.get("age").map(String::as_str),
            Some("10000000000000000000")
        );
        // Past `u64` (2^64 spelled as a float) is still refused.
        assert!(
            serde_json::from_str::<BlockProperties>(r#"{"age":1.8446744073709552e19}"#).is_err()
        );
        // A value that is neither string, boolean nor integer is rejected,
        // a non-integral float included.
        assert!(serde_json::from_str::<BlockProperties>(r#"{"half":["top"]}"#).is_err());
        assert!(serde_json::from_str::<BlockProperties>(r#"{"age":1.5}"#).is_err());
    }

    #[test]
    fn wide_integers_read_in_the_same_range_as_plain_ones() {
        // A format delivering an integer at 128-bit width: the value
        // reads as the plain `i64`/`u64` spelling of it, in the same
        // range, and only past that range is it refused.
        fn read_i128(v: i128) -> Result<String, serde::de::value::Error> {
            deserialize_property_value(serde::de::value::I128Deserializer::new(v), |s| {
                s.to_owned()
            })
        }
        fn read_u128(v: u128) -> Result<String, serde::de::value::Error> {
            deserialize_property_value(serde::de::value::U128Deserializer::new(v), |s| {
                s.to_owned()
            })
        }
        assert_eq!(read_i128(-5).unwrap(), "-5");
        assert_eq!(read_i128(i64::MIN as i128).unwrap(), i64::MIN.to_string());
        assert_eq!(read_i128(u64::MAX as i128).unwrap(), u64::MAX.to_string());
        assert!(read_i128(i64::MIN as i128 - 1).is_err());
        assert!(read_i128(u64::MAX as i128 + 1).is_err());
        assert_eq!(
            read_u128(10_000_000_000_000_000_000).unwrap(),
            "10000000000000000000"
        );
        assert_eq!(read_u128(u64::MAX as u128).unwrap(), u64::MAX.to_string());
        assert!(read_u128(u64::MAX as u128 + 1).is_err());
    }

    #[test]
    fn shared_equality_and_order_match_the_map() {
        // Regression for the shared-pointer shortcut in `eq`/`cmp`
        // (and the length check in `eq`): shared, owned and mixed
        // spellings of the same pairs stay equal and order-equal, a
        // differing value or a strict prefix does not, and every
        // ordering is the map's.
        let mut strings = SharedStrings::default();
        let pairs = map(&[("facing", "north"), ("lit", "true")]);
        let mut a = BlockProperties::from(pairs.clone());
        let mut b = BlockProperties::from(pairs.clone());
        a.share(&mut strings);
        b.share(&mut strings);
        assert_eq!(a, b);
        assert_eq!(a.cmp(&b), Ordering::Equal);
        // Owned strings with the same contents as shared ones.
        let owned = BlockProperties::from(pairs.clone());
        assert_eq!(a, owned);
        assert_eq!(a.cmp(&owned), Ordering::Equal);
        // A differing shared value, and a strict prefix of `a`.
        let differing_pairs = map(&[("facing", "south"), ("lit", "true")]);
        let mut differing = BlockProperties::from(differing_pairs.clone());
        differing.share(&mut strings);
        assert_ne!(a, differing);
        assert_eq!(a.cmp(&differing), pairs.cmp(&differing_pairs));
        let prefix_pairs = map(&[("facing", "north")]);
        let mut prefix = BlockProperties::from(prefix_pairs.clone());
        prefix.share(&mut strings);
        assert_ne!(a, prefix);
        assert_ne!(prefix, a);
        assert_eq!(prefix.cmp(&a), prefix_pairs.cmp(&pairs));
        assert_eq!(a.cmp(&prefix), pairs.cmp(&prefix_pairs));
        // Empty against shared and against empty.
        assert_ne!(BlockProperties::new(), a);
        assert_eq!(BlockProperties::new().cmp(&a), Ordering::Less);
        assert_eq!(BlockProperties::new(), BlockProperties::new());
    }

    #[test]
    fn shared_pairs_and_views_read_as_the_map() {
        // `from_shared` (the registry readers' constructor): sorted by
        // name, the last value of a repeated name wins, as a map collect.
        let mut strings = SharedStrings::default();
        let (facing, lit) = (strings.get("facing"), strings.get("lit"));
        let (north, east, yes) = (strings.get("north"), strings.get("east"), strings.get("true"));
        let properties = BlockProperties::from_shared(vec![
            (lit, yes),
            (facing, north),
            (facing, east),
        ]);
        let expected = map(&[("facing", "east"), ("lit", "true")]);
        assert!(properties.iter().eq(expected.iter()));
        assert!(properties.keys().eq(expected.keys()));
        assert!(properties.values().eq(expected.values()));
        assert!(properties.contains_key("facing"));
        assert!(!properties.contains_key("half"));
        assert!(!properties.is_empty());
        assert!(BlockProperties::new().is_empty());
        // Repeated names compact to one pair each, the last value
        // winning, even when the repeated name is an equal string
        // from another allocation (dedupe is by content, not by
        // shared pointer): merged spellings must not leave a stale
        // pair behind the kept ones.
        let facing_again: &'static String = Box::leak(Box::new("facing".to_string()));
        assert!(!std::ptr::eq(facing, facing_again));
        let (south, no) = (strings.get("south"), strings.get("false"));
        let merged = BlockProperties::from_shared(vec![
            (facing, north),
            (lit, yes),
            (facing_again, east),
            (lit, no),
            (facing, south),
        ]);
        let expected = map(&[("facing", "south"), ("lit", "false")]);
        assert_eq!(merged.len(), 2);
        assert!(merged.iter().eq(expected.iter()));
        assert_eq!(merged.get("facing").map(String::as_str), Some("south"));
        assert_eq!(merged.get("lit").map(String::as_str), Some("false"));
        // A long run of repeats of the one shared name (the
        // pointer-equal sort/dedupe path): they compact to a single
        // pair and the last value wins, however many there are.
        let direction = strings.get("facing_direction");
        let mut repeated = vec![(lit, yes)];
        for value in [north, east, south].into_iter().cycle().take(63) {
            repeated.push((direction, value));
        }
        repeated.push((direction, east));
        let compacted = BlockProperties::from_shared(repeated);
        assert_eq!(compacted.len(), 2);
        assert_eq!(
            compacted.get("facing_direction").map(String::as_str),
            Some("east")
        );
        assert_eq!(compacted.get("lit").map(String::as_str), Some("true"));
        // No pairs, and a single pair, compact to themselves.
        assert!(BlockProperties::from_shared(Vec::new()).is_empty());
        let single = BlockProperties::from_shared(vec![(lit, yes)]);
        assert_eq!(single.len(), 1);
        assert_eq!(single.get("lit").map(String::as_str), Some("true"));
    }

    #[test]
    fn shared_strings_read_and_change_as_owned_ones() {
        let mut strings = SharedStrings::default();
        let pairs = map(&[("facing", "north"), ("lit", "true")]);
        let mut a = BlockProperties::from(pairs.clone());
        let mut b = BlockProperties::from(pairs.clone());
        a.share(&mut strings);
        b.share(&mut strings);
        assert_eq!(a, BlockProperties::from(pairs.clone()));
        // One string for both states' value.
        let (Text::Shared(x), Text::Shared(y)) = (&a.0[0].1, &b.0[0].1) else {
            panic!("not shared");
        };
        assert!(std::ptr::eq(*x, *y));
        // Changing one state's value leaves the other's.
        a.get_mut("facing").unwrap().push_str("_east");
        assert_eq!(a.get("facing").map(String::as_str), Some("north_east"));
        assert_eq!(b.get("facing").map(String::as_str), Some("north"));
        assert_eq!(BTreeMap::from(b), pairs);
    }

    #[test]
    fn index_mut_writes_as_the_map_it_replaces() {
        // Writing through the index, as a `BTreeMap` allows, on a value
        // another state shares: the shared string is copied, not changed
        // under the other state.
        let mut strings = SharedStrings::default();
        let pairs = map(&[("facing", "north"), ("lit", "true")]);
        let mut a = BlockProperties::from(pairs.clone());
        let mut b = BlockProperties::from(pairs);
        a.share(&mut strings);
        b.share(&mut strings);
        a["facing"] = "east".into();
        a["lit"].push_str("_ish");
        assert_eq!(a["facing"], "east");
        assert_eq!(a["lit"], "true_ish");
        assert_eq!(b["facing"], "north");
        assert_eq!(b["lit"], "true");
    }

    #[test]
    #[should_panic(expected = "no entry found for key")]
    fn index_mut_panics_on_a_missing_key_as_the_map_does() {
        let mut properties = BlockProperties::new();
        properties["half"] = "top".into();
    }
}
