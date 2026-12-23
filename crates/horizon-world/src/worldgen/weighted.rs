//! Weighted choices with vanilla draw consumption and ordered entries.
use super::{DecodeError, int_range};
use horizon_core::random::{InvalidBound, RandomSource};
use serde_json::value::RawValue;

/// Cumulative weights: tiny lists (the common worldgen case, and
/// the ones `sample` scans linearly) keep the table inline, so
/// building or decoding one allocates only the entries and
/// sampling reads the table from the list itself instead of
/// chasing a second heap allocation. Larger lists keep the boxed
/// table `sample` binary-searches. Inline slots past the entry
/// count are padding: the scan is bounded to the entry count,
/// and the last entry's cumulative value is the total, above
/// any draw.
#[derive(Clone, Debug)]
enum Cumulative {
    Inline([i32; 8]),
    Heap(Box<[i32]>),
}

/// Borrowed entry slices split out of a weighted list's JSON
/// array during decode: tiny lists (the common worldgen case)
/// keep the slices in a stack array, so splitting the array
/// allocates nothing at all; only a list past eight entries
/// spills to a Vec. Slots past the entry count hold
/// `RawValue::NULL` padding and are never exposed: `as_slice`
/// stops at the entry count. Collection still finishes (or
/// fails) before any entry is decoded, exactly as collecting
/// into a `Vec<&RawValue>` did, so syntax errors and the
/// 8192-entry rejection keep their precedence over per-entry
/// decode errors. Storage is capped at 8193 slices (one past
/// the caller's limit, so the rejection still fires): entries
/// past the cap are consumed and syntax-checked but not
/// stored, so a malformed list with far more than 8192
/// entries cannot grow the Vec without bound before being
/// rejected.
enum RawEntries<'a> {
    Inline {
        entries: [&'a RawValue; 8],
        len: usize,
    },
    Heap(Vec<&'a RawValue>),
}
impl<'a> RawEntries<'a> {
    fn as_slice(&self) -> &[&'a RawValue] {
        match self {
            Self::Inline { entries, len } => &entries[..*len],
            Self::Heap(entries) => entries,
        }
    }
}
impl<'de: 'a, 'a> serde::Deserialize<'de> for RawEntries<'a> {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        struct Visitor<'a>(std::marker::PhantomData<&'a ()>);
        impl<'de: 'a, 'a> serde::de::Visitor<'de> for Visitor<'a> {
            type Value = RawEntries<'a>;

            fn expecting(&self, formatter: &mut std::fmt::Formatter) -> std::fmt::Result {
                formatter.write_str("a sequence")
            }

            fn visit_seq<A>(self, mut seq: A) -> Result<Self::Value, A::Error>
            where
                A: serde::de::SeqAccess<'de>,
            {
                let mut inline = [RawValue::NULL; 8];
                let mut len = 0;
                while len < inline.len() {
                    match seq.next_element()? {
                        Some(entry) => {
                            inline[len] = entry;
                            len += 1;
                        }
                        None => return Ok(RawEntries::Inline { entries: inline, len }),
                    }
                }
                // Exactly eight entries stay inline; only a
                // ninth spills. Capacity is capped because the
                // caller rejects lists past 8192 entries.
                let Some(ninth) = seq.next_element()? else {
                    return Ok(RawEntries::Inline { entries: inline, len });
                };
                let mut heap = Vec::with_capacity(8193.min(
                    seq.size_hint().map_or(16, |hint| hint.saturating_add(len + 1)),
                ));
                heap.extend_from_slice(&inline);
                heap.push(ninth);
                // Store up to 8193 slices; past that the list
                // is already known to be rejected, so the
                // remaining entries are only consumed (their
                // syntax still validated, preserving error
                // precedence) instead of stored. Previously
                // every entry was pushed, so an oversized list
                // grew this Vec without bound before the
                // caller's size check ever ran.
                while heap.len() <= 8192 {
                    match seq.next_element()? {
                        Some(entry) => heap.push(entry),
                        None => return Ok(RawEntries::Heap(heap)),
                    }
                }
                while seq.next_element::<&'a RawValue>()?.is_some() {}
                Ok(RawEntries::Heap(heap))
            }
        }
        deserializer.deserialize_seq(Visitor(std::marker::PhantomData))
    }
}

/// One entry's borrowed `data`/`weight` slices, split out of
/// the entry object during decode. The `Object` map this
/// replaced (`BTreeMap<String, Box<RawValue>>`) allocated a
/// tree node, an owned `String` per key, and a boxed copy of
/// every value's JSON text -- including a possibly large
/// nested `data` and every unknown field -- for each entry,
/// only for the two fields below to be read back out of it.
/// Here keys are matched in place (escaped keys such as
/// `"dat\u0061"` still match, as the owned-key map matched
/// them) and values stay slices into the entry text, so
/// splitting an entry allocates nothing. Semantics are the
/// map's: unknown fields are ignored, a repeated field's
/// last occurrence wins, and a non-object entry fails with
/// the same "expected a map" type error.
struct RawEntry<'a> {
    data: Option<&'a RawValue>,
    weight: Option<&'a RawValue>,
}
impl<'de: 'a, 'a> serde::Deserialize<'de> for RawEntry<'a> {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        enum Field {
            Data,
            Weight,
            Other,
        }
        impl<'de> serde::Deserialize<'de> for Field {
            fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
            where
                D: serde::Deserializer<'de>,
            {
                struct FieldVisitor;
                impl serde::de::Visitor<'_> for FieldVisitor {
                    type Value = Field;

                    fn expecting(&self, formatter: &mut std::fmt::Formatter) -> std::fmt::Result {
                        formatter.write_str("a field name")
                    }

                    fn visit_str<E>(self, value: &str) -> Result<Field, E>
                    where
                        E: serde::de::Error,
                    {
                        Ok(match value {
                            "data" => Field::Data,
                            "weight" => Field::Weight,
                            _ => Field::Other,
                        })
                    }
                }
                deserializer.deserialize_identifier(FieldVisitor)
            }
        }
        struct Visitor<'a>(std::marker::PhantomData<&'a ()>);
        impl<'de: 'a, 'a> serde::de::Visitor<'de> for Visitor<'a> {
            type Value = RawEntry<'a>;

            fn expecting(&self, formatter: &mut std::fmt::Formatter) -> std::fmt::Result {
                formatter.write_str("a map")
            }

            fn visit_map<A>(self, mut map: A) -> Result<Self::Value, A::Error>
            where
                A: serde::de::MapAccess<'de>,
            {
                let mut data = None;
                let mut weight = None;
                while let Some(field) = map.next_key::<Field>()? {
                    let value: &'a RawValue = map.next_value()?;
                    match field {
                        Field::Data => data = Some(value),
                        Field::Weight => weight = Some(value),
                        Field::Other => {}
                    }
                }
                Ok(RawEntry { data, weight })
            }
        }
        deserializer.deserialize_map(Visitor(std::marker::PhantomData))
    }
}

#[derive(Clone, Debug)]
pub struct WeightedList<T> {
    // Boxed slices, not Vecs: a built list never grows, and the
    // smaller header keeps more lists per cache line.
    entries: Box<[(T, i32)]>,
    cumulative: Cumulative,
    total: i32,
}
impl<T> WeightedList<T> {
    /// Zero weights are retained. A positive total no greater than i32::MAX is
    /// required, and lists are bounded to 8192 entries.
    pub fn new(entries: Vec<(T, i32)>) -> Result<Self, DecodeError> {
        Self::build(entries, false)
    }
    fn build(entries: Vec<(T, i32)>, allow_empty: bool) -> Result<Self, DecodeError> {
        if entries.len() > 8192 {
            return Err(DecodeError::Field("weighted list size"));
        }
        let heap_cumulative = entries.len() > 8;
        let mut inline = [0_i32; 8];
        let mut heap = if heap_cumulative {
            Vec::with_capacity(entries.len())
        } else {
            Vec::new()
        };
        let mut total = 0_i32;
        for (index, (_, weight)) in entries.iter().enumerate() {
            if *weight < 0 {
                return Err(DecodeError::Field("negative weight"));
            }
            total = total.checked_add(*weight).ok_or(DecodeError::Field(
                "total weight exceeds vanilla maximum 2147483647",
            ))?;
            if heap_cumulative {
                heap.push(total);
            } else {
                inline[index] = total;
            }
        }
        if total == 0 && !allow_empty {
            return Err(DecodeError::Field("empty weighted list"));
        }
        Ok(Self {
            entries: entries.into_boxed_slice(),
            cumulative: if heap_cumulative {
                Cumulative::Heap(heap.into_boxed_slice())
            } else {
                Cumulative::Inline(inline)
            },
            total,
        })
    }
    pub fn entries(&self) -> &[(T, i32)] {
        &self.entries
    }
    pub fn sample(&self, random: &mut impl RandomSource) -> Result<&T, InvalidBound> {
        // Even a singleton with total weight one consumes a bounded draw.
        let index = random.next_int_bound(self.total)?;
        // Tiny lists (the common worldgen case) scan their
        // inline table linearly: `partition_point`'s
        // binary-search bookkeeping costs more than the few
        // comparisons it saves at this size, and a skewed first
        // entry wins on the first step. The scan runs over the
        // slice bounded to the entry count (never the padding
        // past the last entry) as an iterator, so it pays no
        // per-step bounds check; it always finds an entry
        // because `index < total` and the last cumulative entry
        // is exactly `total`. Larger lists keep the binary
        // search over the boxed table.
        let entry = match &self.cumulative {
            Cumulative::Inline(cumulative) => cumulative[..self.entries.len()]
                .iter()
                .position(|end| *end > index)
                .unwrap_or(self.entries.len() - 1),
            Cumulative::Heap(cumulative) => cumulative.partition_point(|end| *end <= index),
        };
        Ok(&self.entries[entry].0)
    }
    pub(crate) fn decode(
        raw: &RawValue,
        decode: impl FnMut(&RawValue) -> Result<T, DecodeError>,
    ) -> Result<Self, DecodeError> {
        Self::decode_inner(raw, decode, false)
    }
    fn decode_inner(
        raw: &RawValue,
        mut decode: impl FnMut(&RawValue) -> Result<T, DecodeError>,
        allow_empty: bool,
    ) -> Result<Self, DecodeError> {
        // Borrowed slices of the original text, not owned boxes:
        // `Vec<Box<RawValue>>` heap-allocated and copied every
        // entry's full JSON text (including a possibly large
        // nested `data`) before the per-entry object parse read
        // it again. `&RawValue` points into `raw`, so splitting
        // the array copies no entry text and the object parse
        // below sees byte-identical text; `RawEntries` also
        // keeps the slices themselves on the stack for tiny
        // lists, where the `Vec<&RawValue>` this replaced still
        // heap-allocated once per decode.
        let raw_entries: RawEntries<'_> = serde_json::from_str(raw.get())?;
        let raw_entries = raw_entries.as_slice();
        if raw_entries.len() > 8192 {
            return Err(DecodeError::Field("weighted list size"));
        }
        // Validate the total as entries decode, building the
        // cumulative table in the same pass. Previously `build`
        // ran only after every entry had been decoded, so a list
        // whose first entries already overflowed the vanilla
        // total still paid the recursive decode of all remaining
        // entries (up to 8192) before being rejected, and the
        // decode path then rescanned the entries in `build`.
        // Per-entry order is unchanged: data decodes before its
        // weight is read, exactly as before.
        // Tiny lists fill the inline cumulative table instead
        // of allocating a second Vec beside the entries; the
        // entries Vec is sized exactly, so boxing it below
        // does not reallocate.
        let heap_cumulative = raw_entries.len() > 8;
        let mut entries = Vec::with_capacity(raw_entries.len());
        let mut inline = [0_i32; 8];
        let mut heap = if heap_cumulative {
            Vec::with_capacity(raw_entries.len())
        } else {
            Vec::new()
        };
        let mut total = 0_i32;
        for (index, entry_raw) in raw_entries.iter().enumerate() {
            // Borrowed field slices, not an `Object` map: see
            // `RawEntry`. A missing or null field is the same
            // `Field` error `required` raised, and the order is
            // unchanged -- `data` is checked and decoded before
            // `weight` is checked or read.
            let entry: RawEntry<'_> = serde_json::from_str(entry_raw.get())?;
            let data_raw = entry
                .data
                .filter(|raw| raw.get() != "null")
                .ok_or(DecodeError::Field("data"))?;
            let data = decode(data_raw)?;
            let weight_raw = entry
                .weight
                .filter(|raw| raw.get() != "null")
                .ok_or(DecodeError::Field("weight"))?;
            let weight = int_range(weight_raw, "weight", 0, i32::MAX)?;
            total = total.checked_add(weight).ok_or(DecodeError::Field(
                "total weight exceeds vanilla maximum 2147483647",
            ))?;
            if heap_cumulative {
                heap.push(total);
            } else {
                inline[index] = total;
            }
            entries.push((data, weight));
        }
        if total == 0 && !allow_empty {
            return Err(DecodeError::Field("empty weighted list"));
        }
        Ok(Self {
            entries: entries.into_boxed_slice(),
            cumulative: if heap_cumulative {
                Cumulative::Heap(heap.into_boxed_slice())
            } else {
                Cumulative::Inline(inline)
            },
            total,
        })
    }
}

/// Optional choices preserve zero-weight entries without weakening the positive
/// total invariant required by integer and height providers.
#[derive(Clone, Debug)]
pub struct OptionalWeightedList<T>(WeightedList<T>);
impl<T> OptionalWeightedList<T> {
    pub fn new(entries: Vec<(T, i32)>) -> Result<Self, DecodeError> {
        WeightedList::build(entries, true).map(Self)
    }
    pub fn entries(&self) -> &[(T, i32)] {
        self.0.entries()
    }
    pub fn sample(&self, random: &mut impl RandomSource) -> Result<Option<&T>, InvalidBound> {
        if self.0.total == 0 {
            Ok(None)
        } else {
            self.0.sample(random).map(Some)
        }
    }
    pub(crate) fn decode(
        raw: &RawValue,
        decode: impl FnMut(&RawValue) -> Result<T, DecodeError>,
    ) -> Result<Self, DecodeError> {
        WeightedList::decode_inner(raw, decode, true).map(Self)
    }
}

/// Keep vanilla's bounded-int draw exactly; oversized extension pools consume
/// one nextLong and reduce its unsigned bits modulo the positive total.
pub(crate) fn draw(total: i64, random: &mut impl RandomSource) -> Option<i64> {
    if total <= 0 {
        None
    } else if total <= i64::from(i32::MAX) {
        random.next_int_bound(total as i32).ok().map(i64::from)
    } else {
        Some(((random.next_long() as u64) % total as u64) as i64)
    }
}

/// Wide weighted choice for extension pools the vanilla
/// `WeightedList` codec rejects (>8192 entries or total above
/// `i32::MAX`): first entry whose cumulative weight exceeds
/// `draw` (zero weights never win, boundary draws select the
/// next entry -- same semantics as `WeightedList::sample`).
/// Negative weights or an out-of-range draw select nothing.
pub fn pick_wide(
    len: usize,
    mut weight: impl FnMut(usize) -> i32,
    draw: i64,
) -> Option<usize> {
    if draw < 0 {
        return None;
    }
    // Before a winner is found, cumulative <= draw <= i64::MAX and
    // each weight <= i32::MAX, so a u64 cumulative is exact and
    // avoids i128 arithmetic per entry. The scan continues past
    // the winner (checking negativity only) because a negative
    // weight anywhere selects nothing, as documented above and
    // as `pick_wide_roll` already behaved. That tail scan is a
    // separate loop: folding it into the winner search paid a
    // `winner.is_none()` branch (and kept the cumulative add in
    // the loop body) for every entry after an early winner,
    // which is the common case for a wide pool. The weight
    // closure is still called exactly once per index, in order,
    // and a negative weight still returns at the point it is
    // seen, before or after the winner.
    let draw = draw as u64;
    let mut cumulative: u64 = 0;
    let mut winner = None;
    let mut i = 0;
    while i < len {
        let w = weight(i);
        if w < 0 {
            return None;
        }
        cumulative += w as u64;
        i += 1;
        if cumulative > draw {
            winner = Some(i - 1);
            break;
        }
    }
    while i < len {
        if weight(i) < 0 {
            return None;
        }
        i += 1;
    }
    winner
}

/// [`pick_wide`] from a uniform roll in `[0, 1)`: the roll is
/// clamped to `0.999_999` before scaling by the wide total
/// (the Bedrock processor-roll convention), computed in `f64`
/// so near-`i32::MAX` weights keep their ratios. Non-finite
/// rolls and non-positive totals select nothing.
pub fn pick_wide_roll(
    len: usize,
    mut weight: impl FnMut(usize) -> i32,
    roll: f64,
) -> Option<usize> {
    if !roll.is_finite() {
        return None;
    }
    // One pass collects, validates and totals; previously this
    // took three passes over the collected weights. The weights
    // must be stored (the closure is `FnMut`, so a second pass
    // could observe different values), but pools of up to
    // `INLINE` entries -- the common case -- now stay in a stack
    // buffer instead of heap-allocating a Vec on every call.
    // Only a wider pool spills to a Vec, whose capacity is
    // capped: `len` is caller-supplied, and sizing the Vec from
    // it up front panicked with capacity overflow (or tried a
    // huge allocation) before a single weight was validated,
    // even when the first weight already selects nothing.
    // Growth stays amortized for genuinely wide pools.
    // A negative weight returns at once, as in `pick_wide`: the
    // result is `None` wherever the negative sits, so scanning
    // (and storing) the remaining weights cannot change it.
    const INLINE: usize = 32;
    let mut inline = [0_i32; INLINE];
    let mut spilled: Vec<i32> = Vec::new();
    // Every weight is at most i32::MAX, so below this entry
    // count the total provably fits u64 and both passes (and
    // the f64 scaling) can stay in u64 instead of paying i128
    // arithmetic per entry -- the common case by far. The
    // wrapping add is exact in that range; past it the u64
    // total is discarded and the wide total is recomputed
    // from the stored weights, preserving the i128 semantics
    // below for totals above u64::MAX.
    let fits_u64 = (len as u64) <= u64::MAX / i32::MAX as u64;
    let mut total: u64 = 0;
    for i in 0..len {
        let w = weight(i);
        if w < 0 {
            return None;
        }
        total = total.wrapping_add(w as u64);
        if i < INLINE {
            inline[i] = w;
        } else {
            if spilled.is_empty() {
                spilled = Vec::with_capacity(len.min(8192));
                spilled.extend_from_slice(&inline);
            }
            spilled.push(w);
        }
    }
    let weights: &[i32] = if spilled.is_empty() {
        &inline[..len.min(INLINE)]
    } else {
        &spilled
    };
    if fits_u64 {
        if total == 0 {
            return None;
        }
        // Same draw as the i128 path: the clamped product is
        // non-negative and below 2^64, so the f64-to-u64 cast
        // truncates exactly as f64-to-i128 did.
        let draw = ((roll.clamp(0.0, 0.999_999) * total as f64) as u64).min(total - 1);
        let mut cumulative: u64 = 0;
        for (i, w) in weights.iter().enumerate() {
            cumulative += *w as u64;
            if cumulative > draw {
                return Some(i);
            }
        }
        return None;
    }
    let total: i128 = weights.iter().map(|w| i128::from(*w)).sum();
    if total <= 0 {
        return None;
    }
    // Keep the draw in i128: casting `total - 1` to i64 truncated
    // (and could go negative) for totals above i64::MAX, and the
    // f64-to-i64 cast saturated, so such pools selected nothing
    // or the wrong entry instead of scaling by the wide total.
    let draw = ((roll.clamp(0.0, 0.999_999) * total as f64) as i128).min(total - 1);
    let mut cumulative: i128 = 0;
    for (i, w) in weights.iter().enumerate() {
        cumulative += i128::from(*w);
        if cumulative > draw {
            return Some(i);
        }
    }
    None
}

#[cfg(test)]
mod wide_weight_tests {
    use super::*;
    use horizon_core::random::LegacyRandom;

    #[test]
    fn wide_weights_draw_and_preserve_small_rng() {
        for seed in -20..20 {
            for total in [1, 2, 7, 100, i32::MAX] {
                let mut old = LegacyRandom::new(seed);
                let mut new = LegacyRandom::new(seed);
                assert_eq!(
                    draw(i64::from(total), &mut new),
                    Some(i64::from(old.next_int_bound(total).unwrap()))
                );
                assert_eq!(new.next_long(), old.next_long());
            }
            let total = 3 * i64::from(i32::MAX);
            let mut rng = LegacyRandom::new(seed);
            assert!((0..total).contains(&draw(total, &mut rng).unwrap()));
        }
    }

    #[test]
    fn wide_pick_covers_oversized_tables() {
        let big = [i32::MAX, 1, i32::MAX];
        assert_eq!(pick_wide(3, |i| big[i], 0), Some(0));
        assert_eq!(pick_wide(3, |i| big[i], i64::from(i32::MAX)), Some(1));
        assert_eq!(pick_wide(3, |i| big[i], i64::from(i32::MAX) + 1), Some(2));
        assert_eq!(pick_wide(3, |i| big[i], -1), None);
        assert_eq!(pick_wide(9000, |i| i32::from(i == 8999), 0), Some(8999));
        assert_eq!(pick_wide_roll(3, |i| big[i], 0.999_999_5), Some(2));
        assert_eq!(pick_wide_roll(3, |i| big[i], f64::NAN), None);
    }

    #[test]
    fn wide_pick_negative_anywhere_selects_nothing() {
        // Regression: a negative weight after the would-be winner
        // used to be skipped by the early return in `pick_wide`,
        // contradicting its documented contract (and the roll
        // variant, which already rejected it).
        let after = [5, -1, 5];
        assert_eq!(pick_wide(3, |i| after[i], 0), None);
        assert_eq!(pick_wide_roll(3, |i| after[i], 0.0), None);
        let before = [-1, 5];
        assert_eq!(pick_wide(2, |i| before[i], 0), None);
        // Zero weights still never win, at either roll extreme.
        let zeros = [0, 1, 1, 0];
        assert_eq!(pick_wide(4, |i| zeros[i], 0), Some(1));
        assert_eq!(pick_wide_roll(4, |i| zeros[i], -1.0), Some(1));
        assert_eq!(pick_wide_roll(4, |i| zeros[i], 1.0), Some(2));
        assert_eq!(pick_wide_roll(4, |i| zeros[i], f64::INFINITY), None);
        assert_eq!(pick_wide_roll(2, |_| 0, 0.5), None);
    }

    #[test]
    fn wide_roll_huge_len_negative_first_selects_nothing() {
        // Regression: sizing the weights Vec from the
        // caller-supplied `len` up front panicked with capacity
        // overflow here, before any weight was validated.
        let mut calls = 0;
        assert_eq!(
            pick_wide_roll(
                usize::MAX,
                |_| {
                    calls += 1;
                    -1
                },
                0.5
            ),
            None
        );
        assert_eq!(calls, 1);
        // A negative after positive weights still selects
        // nothing, and wide positive pools still pick by roll.
        let mixed = [3, 4, -1, 5];
        assert_eq!(pick_wide_roll(4, |i| mixed[i], 0.0), None);
        assert_eq!(pick_wide_roll(9000, |i| i32::from(i == 8999), 0.5), Some(8999));
    }

    #[test]
    fn wide_roll_inline_spill_boundary_preserves_pick() {
        // Regression for the stack-buffer storage: pools at and
        // past the inline capacity (32) must pick exactly as the
        // heap-collected version did, including a winner sitting
        // on the first spilled entry, and the weight closure
        // must be called once per index, in order (a stateful
        // closure must not be re-queried for the second pass).
        let mut at_capacity = [0_i32; 32];
        at_capacity[31] = 1;
        assert_eq!(pick_wide_roll(32, |i| at_capacity[i], 0.0), Some(31));

        let mut past = [0_i32; 40];
        past[31] = 1;
        past[32] = 1;
        past[39] = 1;
        let mut seen = Vec::new();
        assert_eq!(
            pick_wide_roll(
                40,
                |i| {
                    seen.push(i);
                    past[i]
                },
                0.5
            ),
            Some(32)
        );
        assert_eq!(seen, (0..40).collect::<Vec<_>>());
        assert_eq!(pick_wide_roll(40, |i| past[i], 0.0), Some(31));
        assert_eq!(pick_wide_roll(40, |i| past[i], 1.0), Some(39));

        // A negative weight past the spill point still selects
        // nothing, and an all-zero spilled pool does too.
        let mut negative = [1_i32; 40];
        negative[33] = -1;
        assert_eq!(pick_wide_roll(40, |i| negative[i], 0.0), None);
        assert_eq!(pick_wide_roll(40, |_| 0, 0.5), None);
        assert_eq!(pick_wide_roll(0, |_| 1, 0.5), None);
    }

    #[test]
    fn wide_roll_u64_fast_path_matches_i128_reference() {
        // Regression for accumulating/scaling in u64 whenever
        // the entry count proves the total fits: picks must be
        // identical to the previous all-i128 computation,
        // including zero and i32::MAX weights, negative
        // weights, spilled pools, and rolls outside [0, 1).
        fn reference(weights: &[i32], roll: f64) -> Option<usize> {
            if !roll.is_finite() || weights.iter().any(|w| *w < 0) {
                return None;
            }
            let total: i128 = weights.iter().map(|w| i128::from(*w)).sum();
            if total <= 0 {
                return None;
            }
            let draw = ((roll.clamp(0.0, 0.999_999) * total as f64) as i128).min(total - 1);
            let mut cumulative: i128 = 0;
            for (i, w) in weights.iter().enumerate() {
                cumulative += i128::from(*w);
                if cumulative > draw {
                    return Some(i);
                }
            }
            None
        }
        let mut state: u64 = 0x1234_5678;
        let mut next = move || {
            state = state.wrapping_mul(6364136223846793005).wrapping_add(1);
            (state >> 33) as u32
        };
        for _ in 0..2000 {
            let len = (next() % 80) as usize;
            let weights: Vec<i32> = (0..len)
                .map(|_| match next() % 5 {
                    0 => 0,
                    1 => i32::MAX,
                    2 => (next() % 1000) as i32,
                    3 => -1,
                    _ => (next() % 7) as i32,
                })
                .collect();
            let roll = f64::from(next() % 2000) / 1000.0 - 0.5;
            assert_eq!(
                pick_wide_roll(len, |i| weights[i], roll),
                reference(&weights, roll),
                "len={len} roll={roll} weights={weights:?}"
            );
        }
        // A spilled pool whose total is far above i32::MAX
        // still scales by the wide total on the u64 path, at
        // both roll extremes.
        let huge = [i32::MAX; 40];
        for roll in [-1.0, 0.0, 0.5, 0.999_999, 1.0, f64::NAN, f64::INFINITY] {
            assert_eq!(
                pick_wide_roll(huge.len(), |i| huge[i], roll),
                reference(&huge, roll)
            );
        }
    }

    #[test]
    fn sample_linear_scan_and_pick_wide_tail_scan_preserve_semantics() {
        // Regression for the small-list linear scan in `sample`
        // (<= 8 entries) and the two-phase scan in `pick_wide`:
        // picks must match the cumulative-table definition on
        // both sides of the scan threshold, zero weights must
        // never win, and `pick_wide` must still query every
        // index exactly once in order (a stateful closure must
        // observe the same call sequence as the single loop).
        for weights in [
            vec![1],
            vec![0, 5, 0, 5, 0],
            vec![3, 0, 1, 4, 1, 5, 9, 2],
            vec![3, 0, 1, 4, 1, 5, 9, 2, 6],
            vec![0; 11].into_iter().chain([7]).collect(),
        ] {
            let total: i32 = weights.iter().sum();
            let list = WeightedList::new(
                weights.iter().enumerate().map(|(i, w)| (i, *w)).collect(),
            )
            .unwrap();
            let mut cumulative = Vec::new();
            let mut running = 0;
            for w in &weights {
                running += w;
                cumulative.push(running);
            }
            for seed in -50..50 {
                // Replicate the single bounded draw `sample`
                // consumes, then derive the expected entry from
                // the cumulative table by definition.
                let mut probe = LegacyRandom::new(seed);
                let index = probe.next_int_bound(total).unwrap();
                let expected = cumulative.partition_point(|end| *end <= index);
                let mut rng = LegacyRandom::new(seed);
                assert_eq!(*list.sample(&mut rng).unwrap(), expected);
                assert_eq!(rng.next_long(), probe.next_long());
            }
        }

        // Winner on the first entry: the tail is still fully
        // queried in order, and a late negative still vetoes.
        let pool = [5, 1, 1, 1];
        let mut seen = Vec::new();
        assert_eq!(
            pick_wide(pool.len(), |i| {
                seen.push(i);
                pool[i]
            }, 0),
            Some(0)
        );
        assert_eq!(seen, vec![0, 1, 2, 3]);
        let vetoed = [5, 1, -1, 1];
        let mut seen = Vec::new();
        assert_eq!(
            pick_wide(vetoed.len(), |i| {
                seen.push(i);
                vetoed[i]
            }, 0),
            None
        );
        assert_eq!(seen, vec![0, 1, 2]);
        // No winner (draw at/above the total): every index is
        // queried and nothing is selected; a negative before
        // any winner returns at the point it is seen.
        let mut seen = Vec::new();
        assert_eq!(
            pick_wide(pool.len(), |i| {
                seen.push(i);
                pool[i]
            }, 8),
            None
        );
        assert_eq!(seen, vec![0, 1, 2, 3]);
        let early_negative = [1, -1, 5];
        let mut seen = Vec::new();
        assert_eq!(
            pick_wide(early_negative.len(), |i| {
                seen.push(i);
                early_negative[i]
            }, 100),
            None
        );
        assert_eq!(seen, vec![0, 1]);
    }

    #[test]
    fn wide_weights_decode_refuses_vanilla_overflow() {
        let raw = RawValue::from_string(format!("[{{\"data\":0,\"weight\":{0}}},{{\"data\":1,\"weight\":{0}}},{{\"data\":2,\"weight\":{0}}}]", i32::MAX)).unwrap();
        let error = WeightedList::decode(&raw, |_| Ok(())).unwrap_err();
        assert!(error.to_string().contains("vanilla maximum"));
    }

    #[test]
    fn decode_overflow_stops_before_decoding_remaining_entries() {
        // Regression: the total was validated in `build` only
        // after all entries decoded, so an overflowing list
        // still recursively decoded every remaining entry
        // before rejection. The second entry already overflows
        // here, so the third must never reach the decoder.
        let raw = RawValue::from_string(format!("[{{\"data\":0,\"weight\":{0}}},{{\"data\":1,\"weight\":{0}}},{{\"data\":2,\"weight\":1}}]", i32::MAX)).unwrap();
        let mut calls = 0;
        let error = WeightedList::decode(&raw, |_| {
            calls += 1;
            Ok(())
        })
        .unwrap_err();
        assert!(error.to_string().contains("vanilla maximum"));
        assert_eq!(calls, 2);

        // The fused pass still builds the same entries and
        // cumulative table: zero weights are retained and
        // never sampled, and an empty optional list decodes.
        let raw = RawValue::from_string(
            "[{\"data\":0,\"weight\":0},{\"data\":1,\"weight\":2},{\"data\":2,\"weight\":1}]"
                .to_owned(),
        )
        .unwrap();
        let list = WeightedList::decode(&raw, |data| {
            data.get().parse::<i32>().map_err(|_| DecodeError::Field("data"))
        })
        .unwrap();
        assert_eq!(list.entries(), &[(0, 0), (1, 2), (2, 1)]);
        let mut rng = LegacyRandom::new(7);
        for _ in 0..64 {
            assert_ne!(list.sample(&mut rng).unwrap(), &0);
        }
        let raw = RawValue::from_string("[]".to_owned()).unwrap();
        let empty = OptionalWeightedList::<i32>::decode(&raw, |_| Ok(0)).unwrap();
        assert!(empty.entries().is_empty());
        assert_eq!(empty.sample(&mut rng).unwrap(), None);
    }

    #[test]
    fn decode_borrowed_entries_preserve_semantics() {
        // Guard for splitting the entry array into borrowed
        // `&RawValue` slices instead of owned boxes: the object
        // parse must see identical text, so nested data, unknown
        // fields and duplicate keys (last wins, as the map parse
        // behaved) decode exactly as before.
        let raw = RawValue::from_string(
            "[{\"data\":{\"nested\":[1,2,3]},\"weight\":2,\"extra\":true},\
             {\"data\":7,\"weight\":1,\"weight\":3}]"
                .to_owned(),
        )
        .unwrap();
        let list = WeightedList::decode(&raw, |data| Ok(data.get().to_owned())).unwrap();
        assert_eq!(
            list.entries(),
            &[
                ("{\"nested\":[1,2,3]}".to_owned(), 2),
                ("7".to_owned(), 3)
            ]
        );
        // Null data/weight are still rejected as missing fields,
        // and a non-object entry is still a decode error.
        for (json, field) in [
            ("[{\"data\":null,\"weight\":1}]", "data"),
            ("[{\"data\":1,\"weight\":null}]", "weight"),
        ] {
            let raw = RawValue::from_string(json.to_owned()).unwrap();
            let error = WeightedList::<i32>::decode(&raw, |_| Ok(0)).unwrap_err();
            assert!(error.to_string().contains(field), "{error}");
        }
        let raw = RawValue::from_string("[5]".to_owned()).unwrap();
        assert!(WeightedList::<i32>::decode(&raw, |_| Ok(0)).is_err());
    }

    #[test]
    fn decode_borrowed_entry_fields_preserve_semantics() {
        // Regression for splitting each entry into borrowed
        // `data`/`weight` slices instead of an `Object` map
        // (`BTreeMap<String, Box<RawValue>>`): the map's
        // semantics must survive without its allocations --
        // escaped keys match, a repeated field's last
        // occurrence wins (including a trailing null, which
        // is then missing), unknown fields are ignored, and
        // `data` is decoded before `weight` is checked.
        let raw = RawValue::from_string(
            "[{\"dat\\u0061\":9,\"weight\":4},\
             {\"data\":1,\"data\":2,\"weight\":1,\"weight\":5},\
             {\"data\":{\"nested\":[1,2]},\"weight\":2,\"extra\":{\"deep\":[true,null]}}]"
                .to_owned(),
        )
        .unwrap();
        let list = WeightedList::decode(&raw, |data| Ok(data.get().to_owned())).unwrap();
        assert_eq!(
            list.entries(),
            &[
                ("9".to_owned(), 4),
                ("2".to_owned(), 5),
                ("{\"nested\":[1,2]}".to_owned(), 2)
            ]
        );
        // Missing/null `data` (even after a valid earlier
        // occurrence) errors before the decoder runs;
        // missing/null `weight` errors only after it has.
        for (json, field, calls) in [
            ("[{\"weight\":1}]", "data", 0),
            ("[{\"data\":1,\"weight\":2,\"data\":null}]", "data", 0),
            ("[{\"data\":1}]", "weight", 1),
            ("[{\"data\":1,\"weight\":null}]", "weight", 1),
        ] {
            let raw = RawValue::from_string(json.to_owned()).unwrap();
            let mut seen = 0;
            let error = WeightedList::decode(&raw, |_| {
                seen += 1;
                Ok(())
            })
            .unwrap_err();
            assert!(error.to_string().contains(field), "{json}: {error}");
            assert_eq!(seen, calls, "{json}");
        }
        // Non-object entries still fail as a map type error,
        // and the weight token still reaches `int_range`
        // verbatim (decimal form truncates as before).
        for json in ["[5]", "[[]]", "[\"x\"]", "[null]", "[true]"] {
            let raw = RawValue::from_string(json.to_owned()).unwrap();
            let error = WeightedList::<i32>::decode(&raw, |_| Ok(0)).unwrap_err();
            assert!(error.to_string().contains("expected a map"), "{json}: {error}");
        }
        let raw = RawValue::from_string("[{\"data\":0,\"weight\":2.9}]".to_owned()).unwrap();
        let list = WeightedList::decode(&raw, |_| Ok(0)).unwrap();
        assert_eq!(list.entries(), &[(0, 2)]);
    }

    #[test]
    fn tiny_lists_keep_cumulative_inline_large_lists_box_it() {
        // Regression for inline cumulative storage: lists of up
        // to eight entries must not allocate a cumulative table
        // (and the padding slots past the entry count must
        // never be scanned), while larger lists keep the boxed
        // table the binary search reads. Both the build and
        // decode paths, on both sides of the boundary.
        let tiny = WeightedList::new(vec![(0, 0), (1, 0), (2, 5)]).unwrap();
        assert!(matches!(tiny.cumulative, Cumulative::Inline(_)));
        let mut rng = LegacyRandom::new(3);
        for _ in 0..64 {
            assert_eq!(tiny.sample(&mut rng).unwrap(), &2);
        }
        let eight = WeightedList::new((0..8).map(|i| (i, 1)).collect()).unwrap();
        assert!(matches!(eight.cumulative, Cumulative::Inline(_)));
        let nine = WeightedList::new((0..9).map(|i| (i, 1)).collect()).unwrap();
        assert!(matches!(
            nine.cumulative,
            Cumulative::Heap(ref cumulative) if cumulative.len() == 9
        ));
        let raw = RawValue::from_string(
            "[{\"data\":0,\"weight\":1},{\"data\":1,\"weight\":1}]".to_owned(),
        )
        .unwrap();
        let decoded = WeightedList::decode(&raw, |data| {
            data.get().parse::<i32>().map_err(|_| DecodeError::Field("data"))
        })
        .unwrap();
        assert!(matches!(decoded.cumulative, Cumulative::Inline(_)));
        assert_eq!(decoded.entries(), &[(0, 1), (1, 1)]);
        // An empty optional list is inline too and samples
        // None without consuming a draw.
        let empty = OptionalWeightedList::<i32>::new(Vec::new()).unwrap();
        assert!(matches!(empty.0.cumulative, Cumulative::Inline(_)));
        let mut rng = LegacyRandom::new(11);
        assert_eq!(empty.sample(&mut rng).unwrap(), None);
        assert_eq!(rng.next_long(), LegacyRandom::new(11).next_long());
    }

    #[test]
    fn decode_raw_entries_inline_spill_boundary_preserves_semantics() {
        // Regression for collecting borrowed entry slices into
        // a stack array (<= 8 entries) instead of a
        // `Vec<&RawValue>`: both sides of the boundary, and
        // exactly on it, must decode the same entries in the
        // same order, with the padding slots never exposed.
        for count in [0, 1, 7, 8, 9, 40] {
            let json = format!(
                "[{}]",
                (0..count)
                    .map(|i| format!("{{\"data\":{i},\"weight\":1}}"))
                    .collect::<Vec<_>>()
                    .join(",")
            );
            let raw = RawValue::from_string(json).unwrap();
            let collected: RawEntries<'_> = serde_json::from_str(raw.get()).unwrap();
            assert_eq!(
                matches!(collected, RawEntries::Inline { .. }),
                count <= 8,
                "count={count}"
            );
            assert_eq!(collected.as_slice().len(), count, "count={count}");
            let list = OptionalWeightedList::decode(&raw, |data| {
                data.get().parse::<i32>().map_err(|_| DecodeError::Field("data"))
            })
            .unwrap();
            assert_eq!(
                list.entries(),
                (0..count as i32).map(|i| (i, 1)).collect::<Vec<_>>(),
                "count={count}"
            );
        }
        // Collection still completes before any entry decodes:
        // the 8192-entry rejection fires without the decoder
        // ever running, as it did with the Vec collection.
        let mut calls = 0;
        let json = format!(
            "[{}]",
            vec!["{\"data\":0,\"weight\":1}"; 8193].join(",")
        );
        let raw = RawValue::from_string(json).unwrap();
        let error = WeightedList::decode(&raw, |_| {
            calls += 1;
            Ok(())
        })
        .unwrap_err();
        assert!(error.to_string().contains("weighted list size"), "{error}");
        assert_eq!(calls, 0);
        // A non-array still fails as a sequence type error
        // before any entry decodes.
        let raw = RawValue::from_string("{\"data\":0,\"weight\":1}".to_owned()).unwrap();
        let error = WeightedList::<i32>::decode(&raw, |_| Ok(0)).unwrap_err();
        assert!(error.to_string().contains("a sequence"), "{error}");
    }

    #[test]
    fn decode_collection_caps_storage_but_still_validates_syntax() {
        // Regression: collection pushed every entry slice into
        // the heap Vec before the 8192-entry check ran, so a
        // far-oversized list grew it without bound before
        // rejection. Storage now caps at 8193 slices (enough
        // for the rejection to fire, decoder never runs), the
        // rest is consumed only for syntax validation, and a
        // syntax error past the cap still wins over the size
        // rejection, as it did when everything was stored.
        let entry = "{\"data\":0,\"weight\":1}";
        let json = format!("[{}]", vec![entry; 20_000].join(","));
        let raw = RawValue::from_string(json).unwrap();
        let collected: RawEntries<'_> = serde_json::from_str(raw.get()).unwrap();
        assert_eq!(collected.as_slice().len(), 8193);
        let mut calls = 0;
        let error = WeightedList::decode(&raw, |_| {
            calls += 1;
            Ok(())
        })
        .unwrap_err();
        assert!(error.to_string().contains("weighted list size"), "{error}");
        assert_eq!(calls, 0);

        let json = format!("[{},]", vec![entry; 8193].join(","));
        let raw = RawValue::from_string(json).unwrap();
        let mut calls = 0;
        let error = WeightedList::decode(&raw, |_| {
            calls += 1;
            Ok(())
        })
        .unwrap_err();
        assert!(
            !error.to_string().contains("weighted list size"),
            "syntax error past the cap must win: {error}"
        );
        assert_eq!(calls, 0);

        // Exactly at the limit still decodes in full.
        let json = format!("[{}]", vec![entry; 8192].join(","));
        let raw = RawValue::from_string(json).unwrap();
        let list = WeightedList::decode(&raw, |_| Ok(0)).unwrap();
        assert_eq!(list.entries().len(), 8192);
    }

    #[test]
    fn sample_inline_scan_never_reads_padding() {
        // Regression for scanning the inline cumulative table
        // as a slice bounded to the entry count: a lone
        // positive weight at either end of a tiny list (zero
        // weights elsewhere, padding past the end) is always
        // the pick, for every inline length.
        for len in 1..=8_usize {
            for winner in [0, len - 1] {
                let list = WeightedList::new(
                    (0..len)
                        .map(|i| (i, i32::from(i == winner)))
                        .collect::<Vec<_>>(),
                )
                .unwrap();
                let mut rng = LegacyRandom::new(5);
                for _ in 0..32 {
                    assert_eq!(list.sample(&mut rng).unwrap(), &winner);
                }
            }
        }
    }
}
