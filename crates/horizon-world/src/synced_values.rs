//! Synchronized typed values with native callback/dirty ordering.
//! Serializer codecs and complete entity schemas are separate.
//!
//! Horizon copy: `SyncedEntityData` item storage — set notifies the
//! observer before dirty flags are marked, an equal set without
//! force is silent, known received values (`assign`) always
//! notify and never touch dirty flags (unknown received ids are
//! skipped), and dirty/non-default extraction is in
//! ascending id order. Bedrock harmonization: actor metadata is a
//! heterogeneous key/type table (key 0/92 flag words are `i64`,
//! key 25 is a byte, keys 7/42 are `i16`, keys 38/54 are `f32`),
//! and the live server keeps plain stored fields rather than a
//! `SyncedValues` per actor, so [`bedrock_dirty_ids`] runs this
//! same storage over a previous/current pair of plain values and
//! reports which metadata keys need a SetActorData resend. It is
//! the single dirty-decision owner for those plain pairs; the
//! heterogeneous wire encoding itself stays in the packet layer.
use crate::compression::invalid;
use std::{borrow::Cow, fmt, io};
#[derive(Clone, Copy, Debug)]
pub struct DataValue<T> {
    pub id: u8,
    pub value: T,
}
#[derive(Clone, Copy, Debug)]
struct Entry<T> {
    id: u8,
    initial: T,
    value: T,
    dirty: bool,
}
#[derive(Clone, Debug)]
pub struct SyncedValues<T> {
    entries: Vec<Entry<T>>,
    dirty: bool,
}
#[derive(Debug)]
pub enum DataError<E> {
    UnknownId(u8),
    Observer(E),
}
impl<E: fmt::Display> fmt::Display for DataError<E> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnknownId(id) => write!(f, "unknown synchronized field ID {id}"),
            Self::Observer(e) => e.fmt(f),
        }
    }
}
impl<E: std::error::Error + 'static> std::error::Error for DataError<E> {}
pub trait Observer<T: SyncedValue = f32> {
    type Error;
    fn updated(&mut self, data: &mut SyncedValues<T>, id: u8) -> Result<(), Self::Error>;
    fn assigned(
        &mut self,
        _data: &mut SyncedValues<T>,
        _values: &[DataValue<T>],
    ) -> Result<(), Self::Error> {
        Ok(())
    }
}
/// Equality used by the corresponding boxed native serializer value.
pub trait SyncedValue: Clone {
    fn native_equal(&self, other: &Self) -> bool;
}
impl SyncedValue for f32 {
    fn native_equal(&self, other: &Self) -> bool {
        self.to_bits() == other.to_bits() || (self.is_nan() && other.is_nan())
    }
}
impl SyncedValue for u8 {
    fn native_equal(&self, other: &Self) -> bool {
        self == other
    }
}
impl SyncedValue for bool {
    fn native_equal(&self, other: &Self) -> bool {
        self == other
    }
}
// Bedrock metadata integer widths: boxed Java integer equality
// is plain value equality. Live caller today is only `i64`
// (flag words, keys 0/92, via `bedrock_dirty_ids`); `i16`
// (air keys 7/42), `i32`, and `bool` above have no production
// caller yet and are schema completeness only, not live.
impl SyncedValue for i16 {
    fn native_equal(&self, other: &Self) -> bool {
        self == other
    }
}
impl SyncedValue for i32 {
    fn native_equal(&self, other: &Self) -> bool {
        self == other
    }
}
impl SyncedValue for i64 {
    fn native_equal(&self, other: &Self) -> bool {
        self == other
    }
}
impl<T: SyncedValue> SyncedValues<T> {
    pub fn new(values: &[DataValue<T>]) -> io::Result<Self> {
        let mut entries = values
            .iter()
            .map(|v| Entry {
                id: v.id,
                initial: v.value.clone(),
                value: v.value.clone(),
                dirty: false,
            })
            .collect::<Vec<_>>();
        entries.sort_unstable_by_key(|e| e.id);
        if entries.iter().any(|e| e.id == 255) || entries.windows(2).any(|e| e[0].id == e[1].id) {
            return Err(invalid("duplicate or reserved synchronized field ID"));
        }
        Ok(Self {
            entries,
            dirty: false,
        })
    }
    fn index(&self, id: u8) -> Result<usize, u8> {
        self.entries
            .binary_search_by_key(&id, |e| e.id)
            .map_err(|_| id)
    }
    pub fn get(&self, id: u8) -> Result<T, u8> {
        Ok(self.entries[self.index(id)?].value.clone())
    }
    pub fn is_dirty(&self) -> bool {
        self.dirty
    }
    pub fn item_dirty(&self, id: u8) -> Result<bool, u8> {
        Ok(self.entries[self.index(id)?].dirty)
    }
    pub fn is_default(&self, id: u8) -> Result<bool, u8> {
        let e = &self.entries[self.index(id)?];
        Ok(e.initial.native_equal(&e.value))
    }
    pub fn set<O: Observer<T>>(
        &mut self,
        id: u8,
        value: T,
        force: bool,
        observer: &mut O,
    ) -> Result<(), DataError<O::Error>> {
        let index = self.index(id).map_err(DataError::UnknownId)?;
        if force || !value.native_equal(&self.entries[index].value) {
            self.entries[index].value = value;
            observer.updated(self, id).map_err(DataError::Observer)?;
            self.entries[index].dirty = true;
            self.dirty = true;
        }
        Ok(())
    }
    /// Received values always notify, even when equal, and do not set/clear dirty
    /// flags. An id this schema does not know (e.g. from a peer
    /// on another version) is skipped, as in Horizon's
    /// `assignValues`: aborting there would drop every later
    /// known value in the batch and the batch callback, leaving
    /// the receiver silently desynced on fields it does know.
    /// Local `set`/`get` of an unknown id stays an error. An
    /// observer failure preserves earlier entries and skips
    /// later/batch callbacks.
    pub fn assign<O: Observer<T>>(
        &mut self,
        values: &[DataValue<T>],
        observer: &mut O,
    ) -> Result<(), DataError<O::Error>> {
        for v in values {
            let Ok(index) = self.index(v.id) else {
                continue;
            };
            self.entries[index].value = v.value.clone();
            observer.updated(self, v.id).map_err(DataError::Observer)?;
        }
        observer.assigned(self, values).map_err(DataError::Observer)
    }
    pub fn take_dirty(&mut self) -> Option<Vec<DataValue<T>>> {
        if !self.dirty {
            return None;
        }
        self.dirty = false;
        let mut values = Vec::new();
        for e in &mut self.entries {
            if e.dirty {
                e.dirty = false;
                values.push(DataValue {
                    id: e.id,
                    value: e.value.clone(),
                });
            }
        }
        Some(values)
    }
    pub fn non_default(&self) -> Option<Vec<DataValue<T>>> {
        let values: Vec<_> = self
            .entries
            .iter()
            .filter(|e| !e.initial.native_equal(&e.value))
            .map(|e| DataValue {
                id: e.id,
                value: e.value.clone(),
            })
            .collect();
        if values.is_empty() {
            None
        } else {
            Some(values)
        }
    }
}

struct NoopObserver;
impl<T: SyncedValue> Observer<T> for NoopObserver {
    type Error = std::convert::Infallible;
    fn updated(&mut self, _data: &mut SyncedValues<T>, _id: u8) -> Result<(), Self::Error> {
        Ok(())
    }
}

/// Collapse repeated keys, last write wins, dropping the
/// reserved id. The common case — already-unique keys with no
/// reserved id, as in the live flag-word pair (keys 0/92) —
/// borrows the input instead of allocating and cloning both
/// sides on every dirty check. A 256-bit seen set keeps the
/// duplicate-heavy path linear instead of scanning the kept
/// keys for every input entry, and caps the owned buffer at
/// the 255 keys that can survive collapsing.
fn collapse_bedrock_values<T: SyncedValue>(values: &[DataValue<T>]) -> Cow<'_, [DataValue<T>]> {
    let mut seen = [0u64; 4];
    let mut needs_collapse = false;
    for value in values {
        if value.id == 255 || (seen[(value.id >> 6) as usize] & (1u64 << (value.id & 63))) != 0 {
            needs_collapse = true;
            break;
        }
        seen[(value.id >> 6) as usize] |= 1u64 << (value.id & 63);
    }
    if !needs_collapse {
        return Cow::Borrowed(values);
    }
    seen = [0; 4];
    let mut collapsed = Vec::with_capacity(values.len().min(255));
    for value in values.iter().rev() {
        if value.id == 255 {
            continue;
        }
        let word = &mut seen[(value.id >> 6) as usize];
        let bit = 1u64 << (value.id & 63);
        if *word & bit == 0 {
            *word |= bit;
            collapsed.push(DataValue {
                id: value.id,
                value: value.value.clone(),
            });
        }
    }
    Cow::Owned(collapsed)
}

/// Bedrock boundary: which metadata keys changed between a stored
/// previous pair set and the current plain values, decided by the
/// copied Horizon storage above (equal values are not dirty, ids
/// come back in ascending order, `None` = nothing to resend).
/// Keys present only in `previous` are a partial update and stay
/// silent; a current key absent from `previous` is itself
/// dirty (it has no stored value to compare against, and
/// silently dropping it could lose a change), but it does not
/// drag unchanged known keys into the resend — Horizon's
/// `packDirty` likewise returns only the dirty items, never
/// every defined item. A key
/// repeated on either side is one plain field written twice, so
/// only its last value is judged — an intermediate value that
/// the final one reverts must not force a resend. The reserved
/// id 255 is ignored on both sides: it is not a metadata key a
/// resend could carry, and it must not poison the fail-open
/// path into resending unchanged real keys.
pub fn bedrock_dirty_ids<T: SyncedValue>(
    previous: &[DataValue<T>],
    current: &[DataValue<T>],
) -> Option<Vec<u8>> {
    // Collapse repeated keys on both sides, last write wins,
    // dropping the reserved id.
    let previous = collapse_bedrock_values(previous);
    let current = collapse_bedrock_values(current);
    // Fast path for the common unchanged check: identical
    // id/value pairs in the same order need no storage
    // construction (allocation, sort, binary searches) at
    // all. Both sides are already collapsed to unique
    // non-reserved ids, so pairwise equality means every
    // current key is known and equal; any reordering or
    // difference falls through to the storage decision below.
    if previous.len() == current.len()
        && previous
            .iter()
            .zip(current.iter())
            .all(|(p, c)| p.id == c.id && p.value.native_equal(&c.value))
    {
        return None;
    }
    let fail_open = |current: &[DataValue<T>]| {
        let mut ids: Vec<u8> = current
            .iter()
            .map(|v| v.id)
            .filter(|&id| id != 255)
            .collect();
        ids.sort_unstable();
        ids.dedup();
        (!ids.is_empty()).then_some(ids)
    };
    // Collapsed previous has unique non-reserved ids, so this
    // cannot fail; keep the fail-open arm for safety.
    let Ok(mut data) = SyncedValues::new(&previous) else {
        return fail_open(&current);
    };
    let mut observer = NoopObserver;
    let mut ids: Vec<u8> = Vec::new();
    for value in current.iter() {
        if data
            .set(value.id, value.value.clone(), false, &mut observer)
            .is_err()
        {
            // Absent from `previous`: this key alone is dirty.
            // Known keys are still judged on their own values,
            // so an unchanged known key stays out of the resend.
            ids.push(value.id);
        }
    }
    if let Some(values) = data.take_dirty() {
        ids.reserve(values.len());
        ids.extend(values.into_iter().map(|v| v.id));
    }
    // No dedup pass: `current` was collapsed to unique ids, and
    // each such id lands in exactly one of the two groups above
    // (absent from `previous`, or known and marked dirty), so
    // `ids` cannot contain a repeat. The common resend is
    // already ascending (`take_dirty` extracts in id order and
    // no unknown key was pushed), so only pay for the sort when
    // an unknown key actually interleaved out of order.
    if ids.windows(2).any(|pair| pair[0] > pair[1]) {
        ids.sort_unstable();
    }
    (!ids.is_empty()).then_some(ids)
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Recording {
        seen: Vec<(u8, bool)>,
        assigned: usize,
        fail_on: Option<u8>,
    }
    impl Recording {
        fn new() -> Self {
            Self {
                seen: Vec::new(),
                assigned: 0,
                fail_on: None,
            }
        }
    }
    impl Observer<f32> for Recording {
        type Error = &'static str;
        fn updated(&mut self, data: &mut SyncedValues<f32>, id: u8) -> Result<(), Self::Error> {
            // The callback observes the new value before the item
            // is marked dirty (Horizon ordering).
            self.seen.push((id, data.item_dirty(id).unwrap()));
            if self.fail_on == Some(id) {
                return Err("observer failed");
            }
            Ok(())
        }
        fn assigned(
            &mut self,
            _data: &mut SyncedValues<f32>,
            _values: &[DataValue<f32>],
        ) -> Result<(), Self::Error> {
            self.assigned += 1;
            Ok(())
        }
    }

    fn floats() -> SyncedValues<f32> {
        SyncedValues::new(&[
            DataValue { id: 9, value: 20.0 },
            DataValue { id: 2, value: 0.0 },
        ])
        .unwrap()
    }

    #[test]
    fn set_dirty_extraction_and_boxed_float_equality() {
        let mut data = floats();
        let mut observer = Recording::new();
        // Equal set without force: no callback, no dirty.
        data.set(9, 20.0, false, &mut observer).unwrap();
        assert!(observer.seen.is_empty());
        // `is_none`, not `assert_eq!(.., None)`: `DataValue`
        // deliberately has no `PartialEq` (synced equality is
        // `native_equal`, where NaN equals NaN and -0.0 != 0.0),
        // so the `assert_eq!` form does not compile.
        assert!(data.take_dirty().is_none());
        // Changed set: callback first (not yet dirty), then dirty.
        data.set(9, 18.0, false, &mut observer).unwrap();
        data.set(2, -0.0, false, &mut observer).unwrap();
        assert_eq!(observer.seen, [(9, false), (2, false)]);
        assert!(data.is_dirty() && data.item_dirty(9).unwrap());
        // Extraction is ascending id order and clears the flags;
        // -0.0 != 0.0 under boxed-float equality.
        let dirty = data.take_dirty().unwrap();
        assert_eq!(
            dirty.iter().map(|v| v.id).collect::<Vec<_>>(),
            [2, 9]
        );
        assert_eq!(dirty[0].value.to_bits(), (-0.0f32).to_bits());
        assert!(data.take_dirty().is_none());
        // Non-default is against the initial values, dirty or not.
        let non_default = data.non_default().unwrap();
        assert_eq!(
            non_default.iter().map(|v| v.id).collect::<Vec<_>>(),
            [2, 9]
        );
        assert!(!data.is_default(9).unwrap());
        // NaN equals NaN: no dirty, and it is the default.
        let mut nan = SyncedValues::new(&[DataValue {
            id: 9,
            value: f32::NAN,
        }])
        .unwrap();
        nan.set(9, f32::NAN, false, &mut observer).unwrap();
        assert!(nan.take_dirty().is_none());
        assert!(nan.is_default(9).unwrap());
        assert!(nan.non_default().is_none());
        // Force marks dirty even when equal.
        data.set(9, 18.0, true, &mut observer).unwrap();
        assert_eq!(data.take_dirty().unwrap()[0].id, 9);
    }

    #[test]
    fn observer_failure_and_assign_semantics() {
        let mut data = floats();
        let mut observer = Recording::new();
        observer.fail_on = Some(9);
        // A failing observer leaves the new value in place without
        // newly marking it dirty.
        assert!(matches!(
            data.set(9, 18.0, false, &mut observer),
            Err(DataError::Observer("observer failed"))
        ));
        assert_eq!(data.get(9).unwrap(), 18.0);
        assert!(!data.is_dirty());
        // Unknown ids are errors, never guessed defaults.
        assert!(matches!(
            data.set(7, 1.0, false, &mut observer),
            Err(DataError::UnknownId(7))
        ));
        assert_eq!(data.get(7), Err(7));
        // Received values always notify, even when equal, and do
        // not set dirty flags; the batch callback runs once.
        observer.fail_on = None;
        observer.seen.clear();
        data.assign(
            &[
                DataValue { id: 9, value: 18.0 },
                DataValue { id: 2, value: 1.0 },
            ],
            &mut observer,
        )
        .unwrap();
        assert_eq!(observer.seen, [(9, false), (2, false)]);
        assert_eq!(observer.assigned, 1);
        assert!(!data.is_dirty());
        // A failure mid-assign keeps earlier entries (and the
        // failing entry's stored value, set before its callback)
        // and skips the rest plus the batch callback.
        observer.fail_on = Some(2);
        assert!(data
            .assign(
                &[
                    DataValue { id: 9, value: 10.0 },
                    DataValue { id: 2, value: 2.0 },
                ],
                &mut observer,
            )
            .is_err());
        assert_eq!(data.get(9).unwrap(), 10.0);
        assert_eq!(data.get(2).unwrap(), 2.0);
        assert_eq!(observer.assigned, 1);
    }

    #[test]
    fn assign_skips_unknown_ids_and_still_notifies_batch() {
        let mut data = floats();
        let mut observer = Recording::new();
        // An unknown (or reserved) received id between known
        // ones must not abort the batch: the later known value
        // is still applied and notified, and the batch callback
        // still runs once.
        data.assign(
            &[
                DataValue { id: 9, value: 18.0 },
                DataValue { id: 7, value: 1.0 },
                DataValue { id: 255, value: 1.0 },
                DataValue { id: 2, value: 1.0 },
            ],
            &mut observer,
        )
        .unwrap();
        assert_eq!(data.get(9).unwrap(), 18.0);
        assert_eq!(data.get(2).unwrap(), 1.0);
        assert_eq!(observer.seen, [(9, false), (2, false)]);
        assert_eq!(observer.assigned, 1);
        assert!(!data.is_dirty());
        // A batch of only unknown ids is a no-op apart from the
        // batch callback, never an error.
        observer.seen.clear();
        data.assign(&[DataValue { id: 7, value: 2.0 }], &mut observer)
            .unwrap();
        assert!(observer.seen.is_empty());
        assert_eq!(observer.assigned, 2);
    }

    #[test]
    fn duplicate_and_reserved_ids_are_rejected() {
        assert!(SyncedValues::<u8>::new(&[
            DataValue { id: 8, value: 0 },
            DataValue { id: 8, value: 1 },
        ])
        .is_err());
        assert!(SyncedValues::<u8>::new(&[DataValue { id: 255, value: 0 }]).is_err());
    }

    #[test]
    fn bedrock_dirty_ids_decides_flag_word_resends() {
        // Bedrock actor flag words: key 0 (main) and key 92
        // (extended), both i64.
        let previous = [
            DataValue { id: 0, value: 1i64 << 14 },
            DataValue { id: 92, value: 0 },
        ];
        assert_eq!(bedrock_dirty_ids(&previous, &previous), None);
        let using = [
            DataValue {
                id: 0,
                value: (1i64 << 14) | (1 << 4),
            },
            DataValue { id: 92, value: 0 },
        ];
        assert_eq!(bedrock_dirty_ids(&previous, &using), Some(vec![0]));
        let blocking = [
            DataValue {
                id: 0,
                value: (1i64 << 14) | (1 << 4),
            },
            DataValue {
                id: 92,
                value: 1i64 << (72 - 64),
            },
        ];
        assert_eq!(
            bedrock_dirty_ids(&previous, &blocking),
            Some(vec![0, 92])
        );
        // Partial update: only the supplied key is judged.
        assert_eq!(
            bedrock_dirty_ids(&previous, &[DataValue { id: 92, value: 0 }]),
            None
        );
        // Schema mismatch fails open (resend), never silent.
        assert_eq!(
            bedrock_dirty_ids(&previous, &[DataValue { id: 25, value: 1 }]),
            Some(vec![25])
        );
        // The unknown key is dirty on its own; it must not drag
        // an unchanged known key into the resend, while a changed
        // known key beside it is still reported (ascending).
        assert_eq!(
            bedrock_dirty_ids(
                &previous,
                &[
                    DataValue {
                        id: 0,
                        value: 1i64 << 14,
                    },
                    DataValue { id: 25, value: 1 },
                ],
            ),
            Some(vec![25])
        );
        assert_eq!(
            bedrock_dirty_ids(
                &previous,
                &[
                    DataValue {
                        id: 0,
                        value: 1i64 << 14,
                    },
                    DataValue { id: 92, value: 1 },
                    DataValue { id: 25, value: 1 },
                ],
            ),
            Some(vec![25, 92])
        );
        // Short entries (air keys 7/42) use the same owner.
        let air = [
            DataValue { id: 7, value: 300i16 },
            DataValue { id: 42, value: 300 },
        ];
        assert_eq!(
            bedrock_dirty_ids(
                &air,
                &[
                    DataValue { id: 7, value: 299 },
                    DataValue { id: 42, value: 300 },
                ],
            ),
            Some(vec![7])
        );
        // A repeated current key is judged by its last value:
        // reverting to the previous value needs no resend, and
        // a final change is dirty exactly once.
        assert_eq!(
            bedrock_dirty_ids(
                &previous,
                &[
                    DataValue { id: 0, value: 7 },
                    DataValue {
                        id: 0,
                        value: 1i64 << 14,
                    },
                ],
            ),
            None
        );
        assert_eq!(
            bedrock_dirty_ids(
                &previous,
                &[
                    DataValue {
                        id: 0,
                        value: 1i64 << 14,
                    },
                    DataValue { id: 0, value: 7 },
                ],
            ),
            Some(vec![0])
        );
        // The reserved id is never a dirty metadata key, alone
        // or beside a real change in the fail-open path.
        assert_eq!(
            bedrock_dirty_ids(&previous, &[DataValue { id: 255, value: 1 }]),
            None
        );
        assert_eq!(
            bedrock_dirty_ids(
                &previous,
                &[
                    DataValue { id: 255, value: 1 },
                    DataValue { id: 0, value: 7 },
                ],
            ),
            Some(vec![0])
        );
        // Reserved id beside an unchanged key must not poison
        // the fail-open path into a spurious resend.
        assert_eq!(
            bedrock_dirty_ids(
                &previous,
                &[
                    DataValue { id: 255, value: 1 },
                    DataValue {
                        id: 0,
                        value: 1i64 << 14,
                    },
                ],
            ),
            None
        );
        // Repeated previous key: last write is the stored
        // value; a reserved entry in previous is ignored.
        assert_eq!(
            bedrock_dirty_ids(
                &[
                    DataValue { id: 0, value: 7 },
                    DataValue { id: 255, value: 1 },
                    DataValue {
                        id: 0,
                        value: 1i64 << 14,
                    },
                ],
                &[DataValue {
                    id: 0,
                    value: 1i64 << 14,
                }],
            ),
            None
        );
    }

    #[test]
    fn bedrock_dirty_ids_collapse_across_seen_word_boundaries() {
        // Ids on both sides of every 64-id word boundary of
        // the collapse seen set, plus the largest real key.
        let ids = [63u8, 64, 127, 128, 191, 192, 254];
        let previous: Vec<DataValue<i64>> = ids
            .iter()
            .map(|&id| DataValue {
                id,
                value: i64::from(id),
            })
            .collect();
        // Already-unique input (borrowed collapse path):
        // unchanged is silent, changes come back ascending.
        assert_eq!(bedrock_dirty_ids(&previous, &previous), None);
        let mut changed = previous.clone();
        changed[3].value = -1; // id 128
        changed[6].value = -1; // id 254
        assert_eq!(bedrock_dirty_ids(&previous, &changed), Some(vec![128, 254]));
        // Duplicate-heavy input (owned collapse path): every
        // key is written many times with a wrong value, then
        // the last write reverts all but id 192; the reserved
        // id rides along and stays ignored.
        let mut repeated = Vec::new();
        for _ in 0..50 {
            for &id in &ids {
                repeated.push(DataValue { id, value: 999i64 });
            }
        }
        for &id in &ids {
            repeated.push(DataValue {
                id,
                value: if id == 192 { 777 } else { i64::from(id) },
            });
        }
        repeated.push(DataValue { id: 255, value: 1 });
        assert_eq!(bedrock_dirty_ids(&previous, &repeated), Some(vec![192]));
        // Same last-write-wins judging on the previous side:
        // only id 192's stored 777 differs from the clean set.
        assert_eq!(bedrock_dirty_ids(&repeated, &previous), Some(vec![192]));
    }

    #[test]
    fn bedrock_dirty_ids_merges_unknown_and_changed_keys_once_ascending() {
        // Unknown keys (absent from `previous`) interleaved in
        // descending order with changed known keys, plus a
        // repeated unknown key: the result is each dirty id
        // exactly once, ascending — the merge must not rely on
        // a dedup pass or on the input order.
        let previous = [
            DataValue { id: 0, value: 1i64 },
            DataValue { id: 92, value: 2 },
        ];
        assert_eq!(
            bedrock_dirty_ids(
                &previous,
                &[
                    DataValue { id: 92, value: 3 },
                    DataValue { id: 25, value: 1 },
                    DataValue { id: 0, value: 9 },
                    DataValue { id: 10, value: 1 },
                    DataValue { id: 25, value: 2 },
                ],
            ),
            Some(vec![0, 10, 25, 92])
        );
        // Already-ascending changed keys with no unknown key
        // keep their order and stay unique.
        assert_eq!(
            bedrock_dirty_ids(
                &previous,
                &[
                    DataValue { id: 0, value: 9 },
                    DataValue { id: 92, value: 3 },
                ],
            ),
            Some(vec![0, 92])
        );
    }

    #[test]
    fn bedrock_dirty_ids_identical_pairs_fast_path_keeps_semantics() {
        let previous = [
            DataValue { id: 0, value: 1i64 },
            DataValue { id: 92, value: 2 },
        ];
        // Same-order identical pairs: silent.
        assert_eq!(bedrock_dirty_ids(&previous, &previous), None);
        // Same length and order but one value changed: the
        // fast path must not swallow the change.
        assert_eq!(
            bedrock_dirty_ids(
                &previous,
                &[
                    DataValue { id: 0, value: 1 },
                    DataValue { id: 92, value: 3 },
                ],
            ),
            Some(vec![92])
        );
        // Same length but a different id in the same slot:
        // that key is unknown and dirty, the unchanged known
        // key beside it stays out.
        assert_eq!(
            bedrock_dirty_ids(
                &previous,
                &[
                    DataValue { id: 0, value: 1 },
                    DataValue { id: 25, value: 2 },
                ],
            ),
            Some(vec![25])
        );
        // Reordered identical pairs are still silent via the
        // storage decision the fast path falls through to.
        assert_eq!(
            bedrock_dirty_ids(
                &previous,
                &[
                    DataValue { id: 92, value: 2 },
                    DataValue { id: 0, value: 1 },
                ],
            ),
            None
        );
        // Pairwise equality is the native one: NaN equals
        // NaN (silent), -0.0 differs from 0.0 (dirty).
        assert_eq!(
            bedrock_dirty_ids(
                &[DataValue {
                    id: 9,
                    value: f32::NAN,
                }],
                &[DataValue {
                    id: 9,
                    value: f32::NAN,
                }],
            ),
            None
        );
        assert_eq!(
            bedrock_dirty_ids(
                &[DataValue { id: 9, value: 0.0f32 }],
                &[DataValue {
                    id: 9,
                    value: -0.0,
                }],
            ),
            Some(vec![9])
        );
        // Empty on both sides: nothing to resend.
        assert_eq!(bedrock_dirty_ids::<i64>(&[], &[]), None);
    }
}
