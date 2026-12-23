//! Synchronized float storage using boxed Java Float equality.
//! The scalar implementation also supports bytes; full entity schemas and
//! heterogeneous serializer storage remain separate.
//!
//! Bedrock harmonization: protocol 766 has no Java entity-data float
//! items. The player floats Horizon synchronizes this way (health,
//! absorption) plus the Bedrock-only vitals (hunger, saturation,
//! exhaustion) ride `UpdateAttributes` as `f32` attribute currents, so
//! [`BedrockVitalsFloats`] binds exactly those named fields to the
//! copied table instead of inventing metadata ids. Dirty tracking is
//! the copied Horizon semantics (boxed equality: NaN equals NaN,
//! `-0.0 != 0.0`; equal sets do not dirty). Live caller:
//! `src/player.rs::tick_survival` snapshots the five fields into a
//! [`BedrockVitalsFloats`] at tick start and
//! [`BedrockVitalsFloats::observe_all`]s them at every exit; any
//! difference raises `SurvivalTick::vitals_changed`, which
//! `src/server.rs` turns into SetHealth + UpdateAttributes. The
//! hand-set flags that remain cover only non-float changes
//! (sprint/pose); float changes the hand flags missed (distance
//! exhaustion charges, invariant clamps, hunger-off exhaustion
//! clearing) now reach the wire through this table.
use crate::synced_values::SyncedValue;
pub use crate::synced_values::{DataError, Observer};
pub type FloatValue = crate::synced_values::DataValue<f32>;
pub type SyncedFloats = crate::synced_values::SyncedValues<f32>;

/// Observer for writes whose native callback the caller runs itself
/// (see [`SyncedFloat::set`]) or that have no Bedrock counterpart.
struct Inert;
impl Observer<f32> for Inert {
    type Error = std::convert::Infallible;
    fn updated(&mut self, _data: &mut SyncedFloats, _id: u8) -> Result<(), Self::Error> {
        Ok(())
    }
}

/// One synchronized Float data item, using Java boxed-float equality.
/// The native callback observes the new value before dirty flags are
/// set. Exceptions leave that value changed without newly marking it
/// dirty. Single owner over the copied [`SyncedFloats`] table (the
/// former hand-rolled copy in `living_health` is deleted; that module
/// re-exports this type).
#[derive(Clone, Debug)]
pub struct SyncedFloat {
    table: SyncedFloats,
    /// Read cache mirroring the table's current value, as in
    /// [`BedrockVitalsFloats`]: `value` and the equality check
    /// in `set` read it directly instead of binary-searching
    /// the one-entry table on every call (health is read and
    /// compared per entity per tick). The table stays the
    /// dirty/default owner; every mutation below updates table
    /// and cache together before any callback runs, equal
    /// non-force sets update neither (a stored NaN payload is
    /// retained in both), and `table` is private with these
    /// methods as its only writers, so the two cannot drift.
    current: f32,
}
impl SyncedFloat {
    const ID: u8 = 0;
    pub fn new(value: f32) -> Self {
        Self {
            table: SyncedFloats::new(&[FloatValue {
                id: Self::ID,
                value,
            }])
            .expect("single non-reserved synchronized float id"),
            current: value,
        }
    }
    pub fn value(&self) -> f32 {
        self.current
    }
    pub fn is_dirty(&self) -> bool {
        self.table.is_dirty()
    }
    pub fn item_dirty(&self) -> bool {
        self.table.item_dirty(Self::ID).expect("single float entry")
    }
    pub fn is_default(&self) -> bool {
        self.table.is_default(Self::ID).expect("single float entry")
    }
    pub fn set<E>(
        &mut self,
        value: f32,
        force: bool,
        updated: impl FnOnce(&mut Self) -> Result<(), E>,
    ) -> Result<(), E> {
        if force || !value.native_equal(&self.current) {
            // Assign without dirty flags so the callback observes the
            // new value before dirty is marked, exactly as Horizon;
            // a callback error leaves the value changed, not dirty.
            // Infallible observer + the single registered id: a
            // failure here would silently desync value from dirty
            // state, so fail loudly like every other invariant
            // in this file instead of swallowing it.
            self.table
                .assign(
                    &[FloatValue {
                        id: Self::ID,
                        value,
                    }],
                    &mut Inert,
                )
                .expect("single float entry");
            self.current = value;
            updated(self)?;
            // Mark dirty on the current value (a callback may have
            // set it again; that value and its dirty state win).
            let current = self.current;
            self.table
                .set(Self::ID, current, true, &mut Inert)
                .expect("single float entry");
        }
        Ok(())
    }
    /// Applies a received value: Horizon `assignValues` for this
    /// single item. The callback always runs — even for an equal
    /// value or NaN over NaN, where [`Self::set`] stays silent —
    /// and observes the new value, while dirty flags are neither
    /// set nor cleared: a clean item stays clean, so a received
    /// value is not echoed back as a local change, and a pending
    /// local update stays pending, now carrying the assigned
    /// value. A callback error leaves the value changed with
    /// dirty state untouched. Before this existed the only route
    /// for a received value was `set(value, true, ..)`, which
    /// wrongly dirtied the item and re-sent the sender's own
    /// value on the next drain.
    pub fn assign<E>(
        &mut self,
        value: f32,
        updated: impl FnOnce(&mut Self) -> Result<(), E>,
    ) -> Result<(), E> {
        self.table
            .assign(
                &[FloatValue {
                    id: Self::ID,
                    value,
                }],
                &mut Inert,
            )
            .expect("single float entry");
        self.current = value;
        updated(self)
    }
    /// Extracts this single item's update. Multi-item synchronized
    /// storage and network serialization are separate concerns.
    pub fn take_dirty(&mut self) -> Option<f32> {
        self.table
            .take_dirty()
            .and_then(|values| values.into_iter().next().map(|v| v.value))
    }
}

/// The player float fields Bedrock synchronizes through
/// `UpdateAttributes`, named as on the wire. Ids are table-local
/// (Bedrock has no entity-data ids for these); never serialize them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BedrockFloatField {
    Health,
    Absorption,
    Hunger,
    Saturation,
    Exhaustion,
}
impl BedrockFloatField {
    pub const ALL: [Self; 5] = [
        Self::Health,
        Self::Absorption,
        Self::Hunger,
        Self::Saturation,
        Self::Exhaustion,
    ];
    fn id(self) -> u8 {
        match self {
            Self::Health => 0,
            Self::Absorption => 1,
            Self::Hunger => 2,
            Self::Saturation => 3,
            Self::Exhaustion => 4,
        }
    }
    fn from_id(id: u8) -> Self {
        // Ids only ever come from this table's own entries
        // (0..5); anything else is a broken invariant, named
        // here instead of a bare index panic.
        Self::ALL
            .get(usize::from(id))
            .copied()
            .unwrap_or_else(|| unreachable!("vitals float id {id} outside 0..5"))
    }
    /// `UpdateAttributes` attribute name carrying this field.
    pub fn attribute_name(self) -> &'static str {
        match self {
            Self::Health => "minecraft:health",
            Self::Absorption => "minecraft:absorption",
            Self::Hunger => "minecraft:player.hunger",
            Self::Saturation => "minecraft:player.saturation",
            Self::Exhaustion => "minecraft:player.exhaustion",
        }
    }
}

/// Bedrock player vitals floats over the copied Horizon table.
/// Construction values are the defaults (spawn state) for
/// [`Self::non_default`]; the absorption pool is `f64` in the live
/// server and `f32` on the wire, so callers cast at this boundary.
#[derive(Clone, Debug)]
pub struct BedrockVitalsFloats {
    table: SyncedFloats,
    /// Read cache mirroring the table's current values, indexed
    /// by field id. The table stays the dirty/default owner;
    /// this exists so the per-tick [`Self::observe_all`]
    /// snapshot and [`Self::get`]/[`Self::set`] compare fields
    /// directly instead of binary-searching the table for every
    /// field on every tick, and only changed fields pay a table
    /// set. Every mutation below updates table and cache
    /// together (equal sets, NaN-over-NaN included, update
    /// neither, so a stored NaN payload is retained in both);
    /// `table` is private and these methods are its only
    /// writers, so the two cannot drift.
    current: [f32; 5],
}
impl BedrockVitalsFloats {
    pub fn new(
        health: f32,
        absorption: f32,
        hunger: f32,
        saturation: f32,
        exhaustion: f32,
    ) -> Self {
        let values = [
            (BedrockFloatField::Health, health),
            (BedrockFloatField::Absorption, absorption),
            (BedrockFloatField::Hunger, hunger),
            (BedrockFloatField::Saturation, saturation),
            (BedrockFloatField::Exhaustion, exhaustion),
        ]
        .map(|(field, value)| FloatValue {
            id: field.id(),
            value,
        });
        Self {
            table: SyncedFloats::new(&values).expect("five distinct float ids"),
            current: [health, absorption, hunger, saturation, exhaustion],
        }
    }
    pub fn get(&self, field: BedrockFloatField) -> f32 {
        self.current[usize::from(field.id())]
    }
    /// Sets one field; returns whether the value actually changed
    /// under boxed equality (and so became dirty). Equal sets,
    /// including NaN over NaN, change and dirty nothing.
    pub fn set(&mut self, field: BedrockFloatField, value: f32) -> bool {
        if value.native_equal(&self.current[usize::from(field.id())]) {
            return false;
        }
        self.table
            .set(field.id(), value, false, &mut Inert)
            .expect("vitals float entry");
        self.current[usize::from(field.id())] = value;
        true
    }
    pub fn is_dirty(&self) -> bool {
        self.table.is_dirty()
    }
    /// Observes all five fields at once (the end-of-tick snapshot
    /// against the construction values); returns whether an
    /// `UpdateAttributes` resend is owed: any field differed
    /// under boxed equality, or an earlier [`Self::set`] left
    /// dirty fields still pending in [`Self::take_dirty`].
    /// Reporting only this call's differences would say "nothing
    /// to send" while `take_dirty` still held an unsent update.
    /// Changed fields stay dirty for [`Self::take_dirty`]. Every
    /// field is observed even after an earlier one changed, so
    /// the dirty list is complete, not first-change-only.
    pub fn observe_all(
        &mut self,
        health: f32,
        absorption: f32,
        hunger: f32,
        saturation: f32,
        exhaustion: f32,
    ) -> bool {
        // Compare against the read cache first: an unchanged
        // snapshot (the common per-tick case) touches no table
        // entry at all, and only changed fields pay a table
        // set. A changed field dirties itself and a pending
        // dirty field stays dirty, so `is_dirty` afterwards is
        // exactly "changed now or already owed".
        for (field, value) in [
            (BedrockFloatField::Health, health),
            (BedrockFloatField::Absorption, absorption),
            (BedrockFloatField::Hunger, hunger),
            (BedrockFloatField::Saturation, saturation),
            (BedrockFloatField::Exhaustion, exhaustion),
        ] {
            if !value.native_equal(&self.current[usize::from(field.id())]) {
                self.table
                    .set(field.id(), value, false, &mut Inert)
                    .expect("vitals float entry");
                self.current[usize::from(field.id())] = value;
            }
        }
        self.is_dirty()
    }
    /// Drains dirty fields in field order; `None` when nothing
    /// changed since construction or the last drain. This is the
    /// gate for resending `UpdateAttributes`.
    pub fn take_dirty(&mut self) -> Option<Vec<(BedrockFloatField, f32)>> {
        self.table.take_dirty().map(|values| {
            values
                .into_iter()
                .map(|v| (BedrockFloatField::from_id(v.id), v.value))
                .collect()
        })
    }
    /// Fields differing from their construction defaults, for a
    /// full (non-delta) attributes sync.
    pub fn non_default(&self) -> Option<Vec<(BedrockFloatField, f32)>> {
        self.table.non_default().map(|values| {
            values
                .into_iter()
                .map(|v| (BedrockFloatField::from_id(v.id), v.value))
                .collect()
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn synced_float_dirty_and_boxed_equality() {
        let mut synced = SyncedFloat::new(20.0);
        assert!(synced.is_default());
        assert_eq!(synced.take_dirty(), None);
        // Equal set without force: no callback, no dirty.
        let mut calls = 0;
        synced
            .set(20.0, false, |_| {
                calls += 1;
                Ok::<(), ()>(())
            })
            .unwrap();
        assert_eq!(calls, 0);
        assert_eq!(synced.take_dirty(), None);
        // Callback observes the new value before dirty is marked.
        synced
            .set(18.0, false, |s| {
                assert_eq!(s.value(), 18.0);
                assert!(!s.is_dirty());
                Ok::<(), ()>(())
            })
            .unwrap();
        assert!(synced.is_dirty() && synced.item_dirty());
        assert_eq!(synced.take_dirty(), Some(18.0));
        assert_eq!(synced.take_dirty(), None);
        // Callback error: value changed, not newly dirty.
        assert!(synced.set(10.0, false, |_| Err::<(), _>("boom")).is_err());
        assert_eq!(synced.value(), 10.0);
        assert_eq!(synced.take_dirty(), None);
        // Java boxed-float equality: NaN equals NaN, -0.0 != 0.0.
        let mut nan = SyncedFloat::new(f32::NAN);
        nan.set(f32::NAN, false, |_| Ok::<(), ()>(())).unwrap();
        assert_eq!(nan.take_dirty(), None);
        let mut zero = SyncedFloat::new(0.0);
        zero.set(-0.0, false, |_| Ok::<(), ()>(())).unwrap();
        assert_eq!(zero.take_dirty(), Some(-0.0));
        // Force with an equal value still notifies and dirties.
        let mut forced = SyncedFloat::new(20.0);
        let mut calls = 0;
        forced
            .set(20.0, true, |_| {
                calls += 1;
                Ok::<(), ()>(())
            })
            .unwrap();
        assert_eq!(calls, 1);
        assert_eq!(forced.take_dirty(), Some(20.0));
        // A callback that sets again wins: the outer set marks
        // the callback's value dirty, not its own stale one.
        let mut nested = SyncedFloat::new(20.0);
        nested
            .set(18.0, false, |s| s.set(15.0, false, |_| Ok::<(), ()>(())))
            .unwrap();
        assert_eq!(nested.value(), 15.0);
        assert_eq!(nested.take_dirty(), Some(15.0));
        // Horizon ordering: dirty is marked after the callback,
        // so a callback draining a previously-dirty item does
        // not lose this set's update.
        let mut drained = SyncedFloat::new(20.0);
        drained.set(18.0, false, |_| Ok::<(), ()>(())).unwrap();
        drained
            .set(16.0, false, |s| {
                assert_eq!(s.take_dirty(), Some(16.0));
                Ok::<(), ()>(())
            })
            .unwrap();
        assert_eq!(drained.take_dirty(), Some(16.0));
    }

    #[test]
    fn synced_float_assign_notifies_without_dirtying() {
        // Horizon assignValues: a received value always notifies,
        // even when equal, and never dirties — so it is not
        // echoed back on the next drain (the old force-set route
        // dirtied it and did echo).
        let mut synced = SyncedFloat::new(20.0);
        let mut calls = 0;
        synced
            .assign(20.0, |s| {
                calls += 1;
                assert_eq!(s.value(), 20.0);
                Ok::<(), ()>(())
            })
            .unwrap();
        assert_eq!(calls, 1);
        assert!(!synced.is_dirty());
        assert_eq!(synced.take_dirty(), None);
        // A changed received value updates storage and the
        // default comparison, but still owes no local update.
        synced.assign(18.0, |_| Ok::<(), ()>(())).unwrap();
        assert_eq!(synced.value(), 18.0);
        assert!(!synced.is_default());
        assert_eq!(synced.take_dirty(), None);
        // NaN over NaN notifies under assign, unlike set.
        let mut nan = SyncedFloat::new(f32::NAN);
        let mut calls = 0;
        nan.assign(f32::NAN, |_| {
            calls += 1;
            Ok::<(), ()>(())
        })
        .unwrap();
        assert_eq!(calls, 1);
        assert_eq!(nan.take_dirty(), None);
        // A pending local update is neither cleared nor replaced
        // as the owed update: it stays dirty and now carries the
        // assigned value.
        let mut pending = SyncedFloat::new(20.0);
        pending.set(18.0, false, |_| Ok::<(), ()>(())).unwrap();
        pending.assign(16.0, |_| Ok::<(), ()>(())).unwrap();
        assert!(pending.is_dirty() && pending.item_dirty());
        assert_eq!(pending.take_dirty(), Some(16.0));
        // Callback error: value changed, dirty state untouched —
        // clean stays clean, pending stays pending with the
        // assigned value.
        assert!(synced.assign(10.0, |_| Err::<(), _>("boom")).is_err());
        assert_eq!(synced.value(), 10.0);
        assert_eq!(synced.take_dirty(), None);
        pending.set(12.0, false, |_| Ok::<(), ()>(())).unwrap();
        assert!(pending.assign(11.0, |_| Err::<(), _>("boom")).is_err());
        assert_eq!(pending.value(), 11.0);
        assert_eq!(pending.take_dirty(), Some(11.0));
    }

    #[test]
    fn synced_float_read_cache_matches_table_state() {
        // The cache `value` reads must agree with the table
        // `take_dirty`/`is_default` read after every route:
        // set, assign, callback error, nested set/assign inside
        // a callback, and clone.
        let mut synced = SyncedFloat::new(20.0);
        synced
            .set(18.0, false, |s| {
                assert_eq!(s.value(), 18.0);
                Ok::<(), ()>(())
            })
            .unwrap();
        assert_eq!(synced.value(), 18.0);
        assert_eq!(synced.take_dirty(), Some(18.0));
        synced
            .assign(16.0, |s| {
                assert_eq!(s.value(), 16.0);
                Ok::<(), ()>(())
            })
            .unwrap();
        assert_eq!(synced.value(), 16.0);
        assert!(!synced.is_default());
        assert_eq!(synced.take_dirty(), None);
        // Callback errors leave the new value in cache and
        // table alike, without dirtying.
        assert!(synced.set(10.0, false, |_| Err::<(), _>("boom")).is_err());
        assert_eq!(synced.value(), 10.0);
        assert_eq!(synced.take_dirty(), None);
        assert!(synced.assign(9.0, |_| Err::<(), _>("boom")).is_err());
        assert_eq!(synced.value(), 9.0);
        assert_eq!(synced.take_dirty(), None);
        // Nested writes inside a callback win in both.
        synced
            .set(12.0, false, |s| s.set(11.0, false, |_| Ok::<(), ()>(())))
            .unwrap();
        assert_eq!(synced.value(), 11.0);
        assert_eq!(synced.take_dirty(), Some(11.0));
        synced
            .set(13.0, false, |s| s.assign(14.0, |_| Ok::<(), ()>(())))
            .unwrap();
        assert_eq!(synced.value(), 14.0);
        assert_eq!(synced.take_dirty(), Some(14.0));
        // Equal non-force NaN set retains the stored payload in
        // both; a forced NaN set replaces it in both, and the
        // owed dirty value carries the new payload.
        let nan_a = f32::from_bits(0x7fc0_0001);
        let nan_b = f32::from_bits(0x7fc0_0002);
        synced.set(nan_a, false, |_| Ok::<(), ()>(())).unwrap();
        assert_eq!(synced.take_dirty().unwrap().to_bits(), nan_a.to_bits());
        synced.set(nan_b, false, |_| Ok::<(), ()>(())).unwrap();
        assert_eq!(synced.value().to_bits(), nan_a.to_bits());
        assert_eq!(synced.take_dirty(), None);
        synced.set(nan_b, true, |_| Ok::<(), ()>(())).unwrap();
        assert_eq!(synced.value().to_bits(), nan_b.to_bits());
        assert_eq!(synced.take_dirty().unwrap().to_bits(), nan_b.to_bits());
        // Signed zero through the cache, then a clone diverges
        // independently of the original.
        synced.set(-0.0, false, |_| Ok::<(), ()>(())).unwrap();
        assert_eq!(synced.value().to_bits(), (-0.0f32).to_bits());
        assert_eq!(synced.take_dirty(), Some(-0.0));
        let mut cloned = synced.clone();
        cloned.set(5.0, false, |_| Ok::<(), ()>(())).unwrap();
        assert_eq!(cloned.value(), 5.0);
        assert_eq!(cloned.take_dirty(), Some(5.0));
        assert_eq!(synced.value().to_bits(), (-0.0f32).to_bits());
        assert_eq!(synced.take_dirty(), None);
    }

    #[test]
    fn bedrock_vitals_dirty_only_on_change() {
        let mut vitals = BedrockVitalsFloats::new(20.0, 0.0, 20.0, 5.0, 0.0);
        assert!(!vitals.is_dirty());
        assert_eq!(vitals.take_dirty(), None);
        assert_eq!(vitals.non_default(), None);
        // Equal sets dirty nothing, NaN included.
        assert!(!vitals.set(BedrockFloatField::Health, 20.0));
        assert!(vitals.set(BedrockFloatField::Health, f32::NAN));
        assert!(!vitals.set(BedrockFloatField::Health, f32::NAN));
        assert!(vitals.set(BedrockFloatField::Hunger, 19.0));
        assert!(vitals.set(BedrockFloatField::Exhaustion, -0.0));
        assert_eq!(
            vitals
                .take_dirty()
                .unwrap()
                .iter()
                .map(|(f, _)| *f)
                .collect::<Vec<_>>(),
            vec![
                BedrockFloatField::Health,
                BedrockFloatField::Hunger,
                BedrockFloatField::Exhaustion
            ]
        );
        assert_eq!(vitals.take_dirty(), None);
        // Back to default: dirty again, but no longer non-default.
        assert!(vitals.set(BedrockFloatField::Hunger, 20.0));
        assert_eq!(
            vitals
                .non_default()
                .unwrap()
                .iter()
                .map(|(f, _)| *f)
                .collect::<Vec<_>>(),
            vec![BedrockFloatField::Health, BedrockFloatField::Exhaustion]
        );
        // observe_all: identical snapshot changes nothing; a
        // multi-field move reports once and dirties every field
        // (not just the first), NaN-over-NaN stays silent.
        let mut snap = BedrockVitalsFloats::new(20.0, 0.0, 20.0, 5.0, 0.0);
        assert!(!snap.observe_all(20.0, 0.0, 20.0, 5.0, 0.0));
        assert_eq!(snap.take_dirty(), None);
        assert!(snap.observe_all(19.0, 0.0, 19.0, 5.0, 0.05));
        assert_eq!(
            snap.take_dirty()
                .unwrap()
                .iter()
                .map(|(f, _)| *f)
                .collect::<Vec<_>>(),
            vec![
                BedrockFloatField::Health,
                BedrockFloatField::Hunger,
                BedrockFloatField::Exhaustion
            ]
        );
        assert!(!snap.observe_all(19.0, 0.0, 19.0, 5.0, 0.05));
        // get/is_dirty read the observed state; signed zero is
        // a change under boxed equality, through observe_all too.
        assert_eq!(snap.get(BedrockFloatField::Health), 19.0);
        assert!(!snap.is_dirty());
        assert!(snap.observe_all(19.0, -0.0, 19.0, 5.0, 0.05));
        assert!(snap.is_dirty());
        assert_eq!(
            snap.take_dirty().unwrap(),
            vec![(BedrockFloatField::Absorption, -0.0)]
        );
        assert_eq!(
            BedrockFloatField::ALL.map(|f| f.attribute_name()),
            [
                "minecraft:health",
                "minecraft:absorption",
                "minecraft:player.hunger",
                "minecraft:player.saturation",
                "minecraft:player.exhaustion"
            ]
        );
    }

    #[test]
    fn observe_all_reports_pending_dirty_from_earlier_set() {
        // A field dirtied by `set` but not yet drained is an
        // unsent update: observe_all with identical values must
        // still report a resend owed, not "nothing changed".
        let mut vitals = BedrockVitalsFloats::new(20.0, 0.0, 20.0, 5.0, 0.0);
        assert!(vitals.set(BedrockFloatField::Health, 19.0));
        assert!(vitals.observe_all(19.0, 0.0, 20.0, 5.0, 0.0));
        assert_eq!(
            vitals.take_dirty().unwrap(),
            vec![(BedrockFloatField::Health, 19.0)]
        );
        // Once drained, an identical snapshot is silent again.
        assert!(!vitals.observe_all(19.0, 0.0, 20.0, 5.0, 0.0));
        assert_eq!(vitals.take_dirty(), None);
    }

    #[test]
    fn observe_all_dirties_exactly_the_changed_fields() {
        // Clean snapshot: only fields that actually move become
        // dirty — NaN over NaN stays silent, -0.0 over 0.0 is a
        // change — and the owed list carries the new values.
        let mut vitals = BedrockVitalsFloats::new(f32::NAN, 0.0, 20.0, 5.0, 0.0);
        assert!(vitals.observe_all(f32::NAN, 0.0, 19.0, 5.0, -0.0));
        assert_eq!(
            vitals.take_dirty().unwrap(),
            vec![
                (BedrockFloatField::Hunger, 19.0),
                (BedrockFloatField::Exhaustion, -0.0),
            ]
        );
        assert!(!vitals.observe_all(f32::NAN, 0.0, 19.0, 5.0, -0.0));
        // A pending dirty field survives an observe_all that
        // moves another field, and reverting the pending field
        // to its default still owes the reverted value: the
        // earlier change was never drained.
        assert!(vitals.set(BedrockFloatField::Health, 18.0));
        assert!(vitals.observe_all(18.0, 0.0, 18.0, 5.0, -0.0));
        assert_eq!(
            vitals.take_dirty().unwrap(),
            vec![
                (BedrockFloatField::Health, 18.0),
                (BedrockFloatField::Hunger, 18.0),
            ]
        );
        assert!(vitals.set(BedrockFloatField::Hunger, 17.0));
        assert!(vitals.observe_all(18.0, 0.0, 20.0, 5.0, -0.0));
        assert_eq!(
            vitals.take_dirty().unwrap(),
            vec![(BedrockFloatField::Hunger, 20.0)]
        );
    }

    #[test]
    fn bedrock_vitals_read_cache_matches_table_state() {
        // Unchanged snapshots (the per-tick fast path) stay
        // silent and read back exactly, signed zero included.
        let mut vitals = BedrockVitalsFloats::new(20.0, -0.0, 20.0, 5.0, 0.0);
        for _ in 0..3 {
            assert!(!vitals.observe_all(20.0, -0.0, 20.0, 5.0, 0.0));
        }
        assert_eq!(vitals.take_dirty(), None);
        assert_eq!(vitals.non_default(), None);
        assert_eq!(
            vitals.get(BedrockFloatField::Absorption).to_bits(),
            (-0.0f32).to_bits()
        );
        // Mixed set/observe: `get` (cache) and
        // `take_dirty`/`non_default` (table) agree afterwards.
        assert!(vitals.set(BedrockFloatField::Health, 18.0));
        assert!(vitals.observe_all(18.0, 2.0, 19.0, 5.0, 0.0));
        assert_eq!(vitals.get(BedrockFloatField::Health), 18.0);
        assert_eq!(vitals.get(BedrockFloatField::Absorption), 2.0);
        assert_eq!(vitals.get(BedrockFloatField::Hunger), 19.0);
        assert_eq!(vitals.get(BedrockFloatField::Saturation), 5.0);
        assert_eq!(vitals.get(BedrockFloatField::Exhaustion), 0.0);
        let owed = vec![
            (BedrockFloatField::Health, 18.0),
            (BedrockFloatField::Absorption, 2.0),
            (BedrockFloatField::Hunger, 19.0),
        ];
        assert_eq!(vitals.take_dirty().unwrap(), owed);
        assert_eq!(vitals.non_default().unwrap(), owed);
        // Reverting through observe_all dirties the reverted
        // values and clears non-default, cache included.
        assert!(vitals.observe_all(20.0, -0.0, 20.0, 5.0, 0.0));
        assert_eq!(
            vitals.take_dirty().unwrap(),
            vec![
                (BedrockFloatField::Health, 20.0),
                (BedrockFloatField::Absorption, -0.0),
                (BedrockFloatField::Hunger, 20.0),
            ]
        );
        assert_eq!(vitals.non_default(), None);
        assert_eq!(
            vitals.get(BedrockFloatField::Absorption).to_bits(),
            (-0.0f32).to_bits()
        );
        // Signed zero through `set`: -0.0 over -0.0 is silent,
        // 0.0 over -0.0 is a change in cache and table alike.
        assert!(!vitals.set(BedrockFloatField::Absorption, -0.0));
        assert!(vitals.set(BedrockFloatField::Absorption, 0.0));
        assert_eq!(
            vitals.get(BedrockFloatField::Absorption).to_bits(),
            0.0f32.to_bits()
        );
        assert_eq!(
            vitals.take_dirty().unwrap(),
            vec![(BedrockFloatField::Absorption, 0.0)]
        );
        // A stored NaN payload is retained in both cache and
        // table when an equal NaN is set/observed over it.
        let nan_a = f32::from_bits(0x7fc0_0001);
        let nan_b = f32::from_bits(0x7fc0_0002);
        assert!(vitals.set(BedrockFloatField::Health, nan_a));
        let dirty = vitals.take_dirty().unwrap();
        assert_eq!(dirty.len(), 1);
        assert_eq!(dirty[0].0, BedrockFloatField::Health);
        assert_eq!(dirty[0].1.to_bits(), nan_a.to_bits());
        assert!(!vitals.set(BedrockFloatField::Health, nan_b));
        assert!(!vitals.observe_all(nan_b, 0.0, 20.0, 5.0, 0.0));
        assert_eq!(vitals.take_dirty(), None);
        assert_eq!(
            vitals.get(BedrockFloatField::Health).to_bits(),
            nan_a.to_bits()
        );
        let non_default = vitals.non_default().unwrap();
        assert_eq!(non_default.len(), 2);
        assert_eq!(non_default[0].0, BedrockFloatField::Health);
        assert_eq!(non_default[0].1.to_bits(), nan_a.to_bits());
        assert_eq!(non_default[1], (BedrockFloatField::Absorption, 0.0));
        // A clone carries cache and table together and then
        // diverges independently of the original.
        let mut cloned = vitals.clone();
        assert!(cloned.set(BedrockFloatField::Health, 10.0));
        assert_eq!(cloned.get(BedrockFloatField::Health), 10.0);
        assert_eq!(
            cloned.take_dirty().unwrap(),
            vec![(BedrockFloatField::Health, 10.0)]
        );
        assert_eq!(
            vitals.get(BedrockFloatField::Health).to_bits(),
            nan_a.to_bits()
        );
        assert!(!vitals.is_dirty());
        assert_eq!(vitals.take_dirty(), None);
    }
}
