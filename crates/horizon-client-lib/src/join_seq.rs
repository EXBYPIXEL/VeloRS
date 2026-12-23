//! Copied verbatim from Horizon `horizon-client/src/join_seq.rs` (tests omitted).
//! PURPOSE: the join sequence: when each entity joined the level, kept in one
//! counter that rises with every join, whatever the kind.
//! WHY: ids do not say it (primed TNT, falling blocks, projectiles, tridents and
//! rockets take theirs late, in kind-list order), and vanilla ticks entities in
//! the order they were added, so a walk in that order needs a number that does
//! (#6509, tick order slice).
//! REFS: vanilla `EntityLookup` / `EntitySectionStorage` insertion order,
//! `PersistentEntitySectionManager.addEntity`; issue #6509; PR #7808.
//! LOGS: none. READS-BY: `game/entities/entity.rs` (the join-order walk, the save order).
//! ENDS-WHEN: kinds share one stored entity list, which is its own order.

use std::sync::atomic::{AtomicU64, Ordering};
use std::{
    ops::{Deref, Index, IndexMut, RangeBounds},
    slice::SliceIndex,
};

mod grid;
#[path = "join_seq/residency.rs"]
pub mod residency;
#[path = "join_seq/visibility.rs"]
pub mod visibility;

static NEXT: AtomicU64 = AtomicU64::new(1);
static NEXT_LIST: AtomicU64 = AtomicU64::new(1);

/// Identifies a list and its write generation. Equal stamps mean the same list
/// with no intervening mutable access. Clones receive a fresh identity.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ListStamp {
    list: u64,
    writes: u64,
}

impl ListStamp {
    fn new() -> Self {
        Self {
            list: NEXT_LIST.fetch_add(1, Ordering::Relaxed),
            writes: 0,
        }
    }
}

/// When an entity joined: a number above every earlier join's. Zero means it
/// has not joined a list yet. One counter for the process, so entities of
/// different levels compare too; only the order of the numbers means anything.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct JoinSeq(u64);

impl JoinSeq {
    /// Not joined yet.
    pub const UNJOINED: Self = Self(0);
    /// Assign the next number when an entity joins, with one relaxed add.
    pub fn next() -> Self {
        Self(NEXT.fetch_add(1, Ordering::Relaxed))
    }
    /// A number above every join so far, for an entity that goes to the end of
    /// the tick order without joining again (`EntityTickList.add` when it
    /// starts ticking).
    pub fn restart() -> Self {
        Self::next()
    }
    /// The latest sequence assigned anywhere in this process.
    pub fn latest() -> Self {
        Self(NEXT.load(Ordering::Relaxed) - 1)
    }

    /// Above every number a join can get.
    pub const MAX: Self = Self(u64::MAX);
    /// The number the next join will get or a later one: every entity that has
    /// joined so far is below it.
    pub fn upcoming() -> Self {
        Self(NEXT.load(Ordering::Relaxed))
    }
    pub fn is_joined(self) -> bool {
        self.0 != 0
    }
    pub fn get(self) -> u64 {
        self.0
    }
}

/// A kind that stores when it joined.
pub trait Joined {
    fn join_seq(&self) -> JoinSeq;
    fn set_join_seq(&mut self, seq: JoinSeq);
    /// Where a box query of the list's grid finds this entity (its position), or None for a kind that is not
    /// queried by box. Read only while the grid is brought up to date.
    fn grid_point(&self) -> Option<[f64; 3]> {
        None
    }
    /// Called by every list on each `&mut` it hands out for this entity (an index, `get_mut`, an
    /// iterator, an edit callback): the entity may be about to change. A kind that keeps what
    /// it last told its observers sets a flag here; the lists are the only way to a `&mut`, so
    /// no write can go round it.
    fn touch(&mut self) {}
}

/// The existing pass-specific order of survivors and nested spawns.
#[derive(Clone, Copy, Debug)]
pub enum RestoreOrder {
    /// Keep ticked survivors before entities created during the pass.
    SurvivorsFirst,
    /// Keep nested spawns before the ticked survivors.
    SpawnsFirst,
}

/// Implements [`Joined`] for a struct with a `join: JoinSeq` field.
#[macro_export]
macro_rules! impl_joined {
    ($($ty:ty),* $(,)?) => {$(
        impl $crate::join_seq::Joined for $ty {
            fn join_seq(&self) -> $crate::join_seq::JoinSeq {
                self.join
            }
            fn set_join_seq(&mut self, seq: $crate::join_seq::JoinSeq) {
                self.join = seq;
            }
        }
    )*};
}

/// One kind's entity list, with explicit structural operations and immutable slice access.
/// `DIRECT = false` closes mutable element access: state edits are scoped and
/// whole-value replacement must carry the attachment slot through `store_back`.
///
/// ```compile_fail
/// use horizon_client_lib::join_seq::JoinList;
/// let mut list = JoinList::<u32, false>::default();
/// list[0] = 1;
/// ```
/// ```compile_fail
/// use horizon_client_lib::join_seq::JoinList;
/// let mut list = JoinList::<u32, false>::default();
/// let _ = list.get_mut(0);
/// ```
/// ```compile_fail
/// use horizon_client_lib::join_seq::JoinList;
/// let mut list = JoinList::<u32, false>::default();
/// let _ = list.iter_mut();
/// ```
/// ```compile_fail
/// use horizon_client_lib::join_seq::JoinList;
/// let mut list = JoinList::<u32, false>::default();
/// let _ = list.get_disjoint_mut([0, 1]);
/// ```
/// An entity put in without a join number gets the next one; a numbered entity
/// keeps its number when taken out and put back. Mutable element access is for
/// entity state; identity changes and whole-entity replacement remain audited
/// at their owning game boundaries.
///
/// ```compile_fail
/// use horizon_client_lib::join_seq::JoinList;
/// let mut list = JoinList::<u32>::default();
/// let _: &mut Vec<u32> = &mut list;
/// ```
/// ```compile_fail
/// use horizon_client_lib::join_seq::JoinList;
/// let mut list = JoinList::<u32>::default();
/// let _: &mut [u32] = &mut list;
/// ```
/// ```compile_fail
/// use horizon_client_lib::join_seq::JoinList;
/// let mut list = JoinList::<u32>::default();
/// list.iter_mut().as_mut_slice().reverse();
/// ```
/// ```compile_fail
/// use horizon_client_lib::join_seq::JoinList;
/// let mut list = JoinList::<u32>::default();
/// (&mut list).into_iter().as_mut_slice().reverse();
/// ```
/// ```compile_fail
/// use horizon_client_lib::join_seq::JoinList;
/// let _: JoinList<u32> = vec![1].into();
/// ```
/// ```compile_fail
/// use horizon_client_lib::join_seq::JoinList;
/// let list = JoinList::<u32>::default();
/// let _: Vec<u32> = list.into();
/// ```
/// Mutable access (`get_mut`, `IndexMut`, and edit callbacks) is state-only.
/// Whole-value replacement silently changes membership without journal events.
/// Bound owners must prohibit replacement or explicitly retire/install identities;
/// Game bindings must audit and test every such call site before enabling emission.
#[derive(Debug)]
pub struct JoinList<T, const DIRECT: bool = true>(
    Vec<T>,
    Option<residency::Binding<T>>,
    ListStamp,
    Option<visibility::Binding>,
    Option<visibility::PassLease>,
    // The cell grid of a list that is queried by box (`grid_indices`); None until the first query.
    std::sync::Mutex<Option<grid::JoinGrid>>,
);
impl<T: Clone, const DIRECT: bool> Clone for JoinList<T, DIRECT> {
    fn clone(&self) -> Self {
        Self(
            self.0.clone(),
            None,
            ListStamp::new(),
            None,
            None,
            Default::default(),
        )
    }
}
impl<T, const DIRECT: bool> Drop for JoinList<T, DIRECT> {
    fn drop(&mut self) {
        self.clear();
    }
}

/// A singleton resident owner with explicit membership operations.
/// State borrows remain audited: callers must not replace the whole entity or
/// change its identity through [`Self::as_mut`]. No mutable `Option` escapes.
///
/// ```compile_fail
/// use horizon_client_lib::join_seq::ResidentSlot;
/// let mut owner = ResidentSlot::<u32>::default();
/// owner = Some(1);
/// ```
/// ```compile_fail
/// use horizon_client_lib::join_seq::ResidentSlot;
/// let mut owner = ResidentSlot::<u32>::default();
/// let _: &mut Option<u32> = &mut owner;
/// ```
/// ```compile_fail
/// use horizon_client_lib::join_seq::ResidentSlot;
/// let mut owner = ResidentSlot::<u32>::default();
/// owner.take();
/// ```
pub struct ResidentSlot<T>(
    Option<T>,
    Option<residency::Binding<T>>,
    Option<visibility::Visibility>,
);

impl<T> Default for ResidentSlot<T> {
    fn default() -> Self {
        Self(None, None, None)
    }
}
impl<T> Drop for ResidentSlot<T> {
    fn drop(&mut self) {
        self.discard();
    }
}
impl<T> ResidentSlot<T> {
    /// Bind the shared save signal; bare extraction requires a caller-held lease.
    pub fn bind_visibility(&mut self, sink: &visibility::Visibility) {
        self.2 = Some(sink.clone());
    }
    #[track_caller]
    pub fn visibility_lease(&self) -> Option<visibility::Lease> {
        self.2.as_ref().map(|s| s.enter())
    }
    /// Bind the singleton to its owning dimension and journal.
    pub fn bind_residency(
        &mut self,
        journal: &residency::Journal,
        owner: residency::Owner,
        identity: fn(&T) -> (u32, JoinSeq),
    ) {
        self.bind_residency_specialized(
            journal,
            owner,
            identity,
            residency::Source::Ordinary,
            None,
            None,
        );
    }
    /// Bind a real specialized singleton or its fixed semantic children. The
    /// projection is part of every parent structural operation, not a second pass.
    pub fn bind_residency_specialized(
        &mut self,
        journal: &residency::Journal,
        owner: residency::Owner,
        identity: fn(&T) -> (u32, JoinSeq),
        source: residency::Source,
        children: Option<(residency::Kind, u8, fn(&T, u8) -> Option<[i32; 4]>)>,
        known_uuid: Option<fn(&T) -> Option<[i32; 4]>>,
    ) {
        let mut binding = journal.bind(owner, identity);
        binding.source(source);
        binding.known_uuid(known_uuid);
        if let Some((kind, count, uuid)) = children {
            binding.children(kind, count, uuid);
        }
        if self
            .1
            .as_ref()
            .is_some_and(|current| current.same(&binding))
        {
            return;
        }
        self.emit_current(residency::Change::Remove);
        self.1 = Some(binding);
        self.emit_current(residency::Change::Install);
    }
    fn emit_current(&self, change: fn(residency::Identity) -> residency::Change) {
        if let (Some(binding), Some(entity)) = (&self.1, &self.0) {
            binding.entity(entity, change);
        }
    }
    /// Canonical metadata travelling with this actual filled slot. This is not
    /// a source lookup and carries no element position or reference to a Game.
    pub fn resident_location(&self) -> Option<residency::table::Location> {
        self.1.as_ref()?.location(self.0.as_ref()?)
    }
    /// The whole real slot is moving into a caller-held actor frame. Its
    /// payload and binding travel together; only this identity is unavailable.
    pub fn begin_loan(&self) {
        self.emit_current(residency::Change::Extract);
    }
    pub fn finish_loan(&self) {
        self.emit_current(residency::Change::PutBack);
    }
    /// Report the existing allocator's delayed zero-to-live id assignment.
    pub fn id_assigned(&self) {
        self.emit_current(residency::Change::Install);
    }
    /// Finish a consumed extraction after its terminal work has completed.
    pub fn retire_extracted(&self, id: u32, join: JoinSeq) {
        if let Some(binding) = &self.1 {
            binding.identity(id, join, residency::Change::Remove);
        }
    }
    /// Physically discard the owner, if present.
    pub fn discard(&mut self) {
        self.emit_current(residency::Change::Remove);
        self.0 = None;
    }
}

impl<T: Joined> ResidentSlot<T> {
    /// Find the singleton owner by its stable join number.
    pub fn locate(&self, join: JoinSeq) -> Option<usize> {
        self.0
            .as_ref()
            .filter(|entity| entity.join_seq() == join)
            .map(|_| 0)
    }
    /// Install only into an empty owner, returning a refused entity unchanged.
    pub fn install(&mut self, entity: T) -> Result<(), T> {
        if self.0.is_some() {
            return Err(entity);
        }
        self.replace(entity);
        Ok(())
    }
    /// Explicitly retire any previous owner and install its replacement.
    pub fn replace(&mut self, mut entity: T) {
        entity.touch();
        JoinList::<T>::number(&mut entity);
        self.discard();
        self.0 = Some(entity);
        self.emit_current(residency::Change::Install);
    }
    /// Temporarily move the owner out without retiring its membership.
    pub fn extract(&mut self) -> Option<T> {
        self.emit_current(residency::Change::Extract);
        self.0.take()
    }
    /// Return an extracted owner, replacing any intervening singleton as before.
    pub fn put_back(&mut self, mut entity: T) {
        entity.touch();
        JoinList::<T>::number(&mut entity);
        self.discard();
        self.0 = Some(entity);
        self.emit_current(residency::Change::PutBack);
    }
    /// Borrow entity state; identity and whole-value replacement stay audited.
    pub fn as_mut(&mut self) -> Option<&mut T> {
        let t = self.0.as_mut()?;
        t.touch();
        Some(t)
    }
}

impl<T> Deref for ResidentSlot<T> {
    type Target = Option<T>;
    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

/// Off-walk entity storage using the same numbering and boundary as [`JoinList`].
/// No mutable vector, slice, element reference or iterator escapes. State edits
/// are scoped; identity and replacement remain audited by their callers.
///
/// ```compile_fail
/// use horizon_client_lib::join_seq::ResidentList;
/// let mut list = ResidentList::<u32>::default();
/// let _: &mut Vec<u32> = &mut list;
/// ```
/// ```compile_fail
/// use horizon_client_lib::join_seq::ResidentList;
/// let mut list = ResidentList::<u32>::default();
/// list[0] = 1;
/// ```
/// ```compile_fail
/// use horizon_client_lib::join_seq::ResidentList;
/// let mut list = ResidentList::<u32>::default();
/// let _: &mut [u32] = &mut list;
/// ```
/// ```compile_fail
/// use horizon_client_lib::join_seq::ResidentList;
/// let mut list = ResidentList::<u32>::default();
/// list.iter_mut().for_each(|entity| *entity = 1);
/// ```
/// ```compile_fail
/// use horizon_client_lib::join_seq::ResidentList;
/// let mut list = ResidentList::<u32>::default();
/// let escaped = list.update(0, |entity| entity);
/// ```
#[derive(Clone, Debug)]
pub struct ResidentList<T>(JoinList<T, false>);

impl<T> Default for ResidentList<T> {
    fn default() -> Self {
        Self(JoinList::default())
    }
}

impl<T: Joined> ResidentList<T> {
    /// Bind save visibility without activating membership producers.
    pub fn bind_visibility(&mut self, sink: &visibility::Visibility) {
        self.0.bind_visibility(sink);
    }
    /// Lease bare extraction or a caller's held-out copy until its terminal work.
    pub fn visibility_lease(&self) -> Option<visibility::Lease> {
        self.0.visibility_lease()
    }
    /// Bind this family's storage to its owning dimension and journal.
    pub fn bind_residency(
        &mut self,
        journal: &residency::Journal,
        owner: residency::Owner,
        identity: fn(&T) -> (u32, JoinSeq),
    ) {
        self.0.bind_residency(journal, owner, identity);
    }
    pub fn bind_residency_with_subtype(
        &mut self,
        journal: &residency::Journal,
        owner: residency::Owner,
        identity: fn(&T) -> (u32, JoinSeq),
        subtype: fn(&T) -> residency::EntitySubtype,
    ) {
        self.0
            .bind_residency_with_subtype(journal, owner, identity, subtype);
    }
    /// Report the existing allocator's delayed zero-to-live id assignment.
    pub fn id_assigned(&self, index: usize) {
        self.0.id_assigned(index);
    }
    /// Find an owner using the same lookup as the joined entity lists.
    pub fn locate(&self, join: JoinSeq) -> Option<usize> {
        self.0.locate(join)
    }
    /// Install an owner, assigning its stable join number only on first entry.
    pub fn push(&mut self, entity: T) {
        self.0.push(entity);
    }
    /// Append a batch after any owners already in this storage.
    pub fn append(&mut self, other: &mut Self) {
        self.0.append(&mut other.0);
    }
    pub fn remove(&mut self, index: usize) -> T {
        self.0.remove(index)
    }
    pub fn retain(&mut self, keep: impl FnMut(&T) -> bool) {
        self.0.retain(keep);
    }
    pub fn retain_mut(&mut self, keep: impl FnMut(&mut T) -> bool) {
        self.0.retain_where(keep);
    }
    /// The owners `take` selects, removed in list order; the others keep their place and their membership.
    pub fn extract_if(&mut self, take: impl FnMut(&T) -> bool) -> std::vec::IntoIter<T> {
        self.0.extract_if(take)
    }
    pub fn clear(&mut self) {
        self.0.clear();
    }
    pub fn drain(&mut self, range: impl RangeBounds<usize>) -> std::vec::IntoIter<T> {
        self.0.drain(range)
    }
    pub fn update<R>(&mut self, index: usize, edit: impl FnOnce(&mut T) -> R) -> R {
        self.0.written();
        self.0.0[index].touch();
        edit(&mut self.0.0[index])
    }
    pub fn for_each_mut(&mut self, mut edit: impl FnMut(&mut T)) {
        self.0.written();
        self.0.0.iter_mut().for_each(move |t| {
            t.touch();
            edit(t)
        });
    }
    /// Take the owners for a pass, leaving a spawn buffer in their place.
    pub fn lift(&mut self) -> Self {
        Self(self.0.lift())
    }
    /// Restore survivors before entities spawned while the pass was lifted.
    pub fn restore(&mut self, taken: Self, order: RestoreOrder) {
        self.0.restore(taken.0, order);
    }
}

impl<T: Joined> FromIterator<T> for ResidentList<T> {
    fn from_iter<I: IntoIterator<Item = T>>(entities: I) -> Self {
        Self(entities.into_iter().collect())
    }
}

impl<T> Deref for ResidentList<T> {
    type Target = [T];
    fn deref(&self) -> &[T] {
        &self.0
    }
}

impl<'a, T> IntoIterator for &'a ResidentList<T> {
    type Item = &'a T;
    type IntoIter = std::slice::Iter<'a, T>;
    fn into_iter(self) -> Self::IntoIter {
        self.iter()
    }
}

impl<T, const DIRECT: bool> Default for JoinList<T, DIRECT> {
    fn default() -> Self {
        Self(
            Vec::new(),
            None,
            ListStamp::new(),
            None,
            None,
            Default::default(),
        )
    }
}

impl<T, const DIRECT: bool> JoinList<T, DIRECT> {
    /// Bind snapshot visibility independently of the residency journal. Clones
    /// are detached; bindings follow resident storage across level swaps.
    pub fn bind_visibility(&mut self, sink: &visibility::Visibility) {
        assert!(
            self.3.as_ref().is_none_or(|b| b.lease.is_none()),
            "rebinding a lifted pass"
        );
        self.3 = Some(visibility::Binding::resident(sink));
    }
    /// Lease a bare extraction or a held-out local copy. `extract` returns T,
    /// so its caller must hold this across put_back OR permanent retirement.
    #[track_caller]
    pub fn visibility_lease(&self) -> Option<visibility::Lease> {
        self.3.as_ref().map(|b| b.sink.enter())
    }
    /// This list's identity and write generation. Any mutable element access or
    /// structural operation invalidates earlier stamps, even if it is a no-op.
    pub fn stamp(&self) -> ListStamp {
        self.2
    }
    fn written(&mut self) {
        self.2.writes += 1;
        // A write the grid cannot name: it starts over at its next query.
        if let Ok(Some(grid)) = self.5.get_mut() {
            grid.all_dirty = true;
        }
    }
    /// A removal: the stamp moves, the grid needs nothing (it drops a removed join when a query meets it).
    fn written_removal(&mut self) {
        self.2.writes += 1;
    }
    /// A single entity was lent out or pushed: the grid files it again at its next query.
    fn written_at(&mut self, join: JoinSeq) {
        self.2.writes += 1;
        let len = self.0.len();
        if let Ok(Some(grid)) = self.5.get_mut() {
            grid.note(join, len);
        }
    }
    /// Associate storage with its owning dimension; old membership leaves first.
    pub fn bind_residency(
        &mut self,
        journal: &residency::Journal,
        owner: residency::Owner,
        identity: fn(&T) -> (u32, JoinSeq),
    ) {
        self.written();
        self.bind_to(journal.bind(owner, identity));
    }
    /// Bind immutable receiver class from the same actual stored payload.
    pub fn bind_residency_with_subtype(
        &mut self,
        journal: &residency::Journal,
        owner: residency::Owner,
        identity: fn(&T) -> (u32, JoinSeq),
        subtype: fn(&T) -> residency::EntitySubtype,
    ) {
        let mut binding = journal.bind(owner, identity);
        binding.subtype(subtype);
        self.bind_to(binding);
    }
    /// Bind a specialized owner whose fixed semantic children (a dragon's
    /// parts) are projected by every structural operation, as for
    /// [`ResidentSlot::bind_residency_specialized`].
    pub fn bind_residency_specialized(
        &mut self,
        journal: &residency::Journal,
        owner: residency::Owner,
        identity: fn(&T) -> (u32, JoinSeq),
        children: (residency::Kind, u8, fn(&T, u8) -> Option<[i32; 4]>),
    ) {
        let mut binding = journal.bind(owner, identity);
        binding.children(children.0, children.1, children.2);
        if self
            .1
            .as_ref()
            .is_some_and(|current| current.same(&binding))
        {
            return;
        }
        self.bind_to(binding);
    }
    fn bind_to(&mut self, binding: residency::Binding<T>) {
        self.written();
        if let Some(old) = &self.1 {
            old.all(&self.0, residency::Change::Remove);
        }
        binding.all(&self.0, residency::Change::Install);
        self.1 = Some(binding);
    }
    /// Report the existing allocator's delayed zero-to-live id assignment.
    pub fn id_assigned(&self, index: usize) {
        if let Some(binding) = &self.1 {
            binding.entity(&self.0[index], residency::Change::Install);
        }
    }
    /// Finish a consumed extraction after its terminal work has completed.
    pub fn retire_extracted(&self, id: u32, join: JoinSeq) {
        if let Some(binding) = &self.1 {
            binding.identity(id, join, residency::Change::Remove);
        }
    }
    /// Lift a whole pass, leaving an empty spawn buffer behind.
    #[track_caller]
    pub fn lift(&mut self) -> Self {
        self.written();
        let mut taken = std::mem::take(self);
        assert!(taken.4.is_none(), "lifting an already owned pass");
        if taken.3.is_none() {
            taken.4 = Some(visibility::PassLease::enter());
        }
        self.1 = taken.1.clone();
        self.3 = taken
            .3
            .as_ref()
            .map(|b| visibility::Binding::resident(&b.sink));
        if let Some(binding) = &mut taken.3 {
            assert!(binding.lease.is_none(), "lifting an already owned pass");
            binding.lease = Some(binding.sink.enter());
        }
        if let Some(binding) = &self.1 {
            binding.marker(residency::Change::Lifted);
        }
        taken
    }
    /// Move a pass already obtained by `lift`, leaving its temporary holder
    /// empty and unbound. This emits no new marker: consume the moved pass with
    /// `restore` to close its existing lift. Resident storage must use `lift`.
    pub fn take_owned_pass(&mut self) -> Self {
        self.written();
        std::mem::take(self)
    }
    /// Restore a lifted pass using its established spawn-buffer ordering.
    /// An unbound staged batch is admitted without closing another pass.
    pub fn restore(&mut self, mut taken: Self, order: RestoreOrder) {
        self.written();
        let visibility_lease = taken.3.as_mut().and_then(|b| b.lease.take());
        let pass_lease = taken.4.take();
        if let (Some(a), Some(b)) = (&self.3, &taken.3) {
            assert!(
                a.sink.same(&b.sink),
                "restoring a different visibility owner"
            );
        }
        if taken.3.is_none() {
            taken.3 = self
                .3
                .as_ref()
                .map(|b| visibility::Binding::resident(&b.sink));
        }
        if self.3.is_none() {
            self.3 = taken
                .3
                .as_ref()
                .map(|b| visibility::Binding::resident(&b.sink));
        }
        let closes_lift = taken.1.is_some();
        match (&self.1, &taken.1) {
            (Some(a), Some(b)) => assert!(a.same(b), "restoring a different entity owner"),
            (Some(binding), None) => taken.bind_to(binding.clone()),
            (None, Some(binding)) => self.bind_to(binding.clone()),
            (None, None) => {}
        }
        match order {
            RestoreOrder::SurvivorsFirst => {
                taken.append(self);
                *self = taken;
            }
            RestoreOrder::SpawnsFirst if self.is_empty() => *self = taken,
            RestoreOrder::SpawnsFirst => self.append(&mut taken),
        }
        if closes_lift && let Some(binding) = &self.1 {
            binding.marker(residency::Change::Restored);
        }
        drop(visibility_lease);
        drop(pass_lease);
    }
    pub fn with_capacity(capacity: usize) -> Self {
        Self(
            Vec::with_capacity(capacity),
            None,
            ListStamp::new(),
            None,
            None,
            Default::default(),
        )
    }
    /// Move a batch back without changing its join numbers or order.
    pub fn append(&mut self, other: &mut Self) {
        self.written();
        let same = match (&self.1, &other.1) {
            (Some(a), Some(b)) => a.same(b),
            (None, None) => true,
            _ => false,
        };
        if !same {
            if let Some(binding) = &other.1 {
                binding.all(&other.0, residency::Change::Remove);
            }
            if let Some(binding) = &self.1 {
                binding.all(&other.0, residency::Change::Install);
            }
        }
        other.written();
        self.0.append(&mut other.0);
    }
    pub fn remove(&mut self, index: usize) -> T {
        self.written_removal();
        let entity = self.0.remove(index);
        if let Some(binding) = &self.1 {
            binding.entity(&entity, residency::Change::Remove);
        }
        entity
    }
    /// Extract selected owners eagerly in list order, compacting survivors in place.
    /// The predicate cannot replace an entity or change its identity.
    pub fn extract_if(&mut self, mut take: impl FnMut(&T) -> bool) -> std::vec::IntoIter<T> {
        self.extract_where(|entity| take(entity))
            .collect::<Vec<_>>()
            .into_iter()
    }
    fn extract_where(&mut self, mut take: impl FnMut(&mut T) -> bool) -> impl Iterator<Item = T> {
        self.written();
        let binding = &self.1;
        self.0.extract_if(.., move |entity| {
            let before = binding.as_ref().map(|binding| binding.read(entity));
            let removed = take(entity);
            if removed && let (Some(binding), Some((id, join))) = (binding, before) {
                binding.identity(id, join, residency::Change::Remove);
            }
            removed
        })
    }
    pub fn swap_remove(&mut self, index: usize) -> T {
        self.written();
        let entity = self.0.swap_remove(index);
        if let Some(binding) = &self.1 {
            binding.entity(&entity, residency::Change::Remove);
        }
        entity
    }
    pub fn pop(&mut self) -> Option<T> {
        self.written();
        let entity = self.0.pop()?;
        if let Some(binding) = &self.1 {
            binding.entity(&entity, residency::Change::Remove);
        }
        Some(entity)
    }
    pub fn clear(&mut self) {
        self.written();
        self.truncate(0);
    }
    pub fn truncate(&mut self, len: usize) {
        self.written();
        if let Some(binding) = &self.1 {
            binding.all(&self.0[len.min(self.0.len())..], residency::Change::Remove);
        }
        self.0.truncate(len);
    }
    pub fn retain(&mut self, mut keep: impl FnMut(&T) -> bool) {
        self.written();
        self.retain_where(|entity| keep(entity));
    }
    fn retain_where(&mut self, mut keep: impl FnMut(&mut T) -> bool) {
        self.written();
        let binding = &self.1;
        self.0.retain_mut(|entity| {
            let before = binding.as_ref().map(|b| b.read(entity));
            let retained = keep(entity);
            if !retained && let (Some(binding), Some((id, join))) = (binding, before) {
                binding.identity(id, join, residency::Change::Remove);
            }
            retained
        });
    }
    /// Remove the range before returning, even if the owned iterator is forgotten.
    pub fn drain(&mut self, range: impl RangeBounds<usize>) -> std::vec::IntoIter<T> {
        self.written();
        let drained: Vec<_> = self.0.drain(range).collect();
        if let Some(binding) = &self.1 {
            binding.all(drained.as_slice(), residency::Change::Remove);
        }
        drained.into_iter()
    }
    pub fn swap(&mut self, a: usize, b: usize) {
        self.written();
        self.0.swap(a, b);
    }
}

impl<T: Joined> JoinList<T> {
    /// Edit one entity while reading every other entity through disjoint slices.
    /// The slices retain list order and exclude the edited entity.
    pub fn with_one_and_rest<R>(
        &mut self,
        index: usize,
        edit: impl FnOnce(&mut T, &[T], &[T]) -> R,
    ) -> Option<R> {
        if index >= self.0.len() {
            return None;
        }
        self.written();
        let (before, at_and_after) = self.0.split_at_mut(index);
        let (at, after) = at_and_after.split_first_mut()?;
        at.touch();
        Some(edit(at, before, after))
    }

    /// Edit two distinct entities while reading the rest through disjoint
    /// slices in list order. Arguments `first` and `second` follow the given
    /// indices even when those indices are reversed.
    pub fn with_two_and_rest<R>(
        &mut self,
        first: usize,
        second: usize,
        edit: impl FnOnce(&mut T, &mut T, &[T], &[T], &[T]) -> R,
    ) -> Option<R> {
        if first == second || first >= self.0.len() || second >= self.0.len() {
            return None;
        }
        self.written();
        let (low, high) = (first.min(second), first.max(second));
        let (before, low_and_after) = self.0.split_at_mut(low);
        let (low_item, after_low) = low_and_after.split_first_mut()?;
        let (between, high_and_after) = after_low.split_at_mut(high - low - 1);
        let (high_item, after) = high_and_after.split_first_mut()?;
        low_item.touch();
        high_item.touch();
        Some(if first == low {
            edit(low_item, high_item, before, between, after)
        } else {
            edit(high_item, low_item, before, between, after)
        })
    }

    /// Lazily yield selected owners in list order, compacting survivors in place.
    /// Unlike `extract_if`, dropping this iterator leaves unvisited rows untouched.
    /// A panicking predicate retains its current row and edits, without emitting
    /// its removal. Only yielded rows retire, using their pre-predicate identity.
    /// No journal lock is held while the predicate runs.
    pub fn extract_if_mut(
        &mut self,
        mut take: impl FnMut(&mut T) -> bool,
    ) -> impl Iterator<Item = T> {
        self.extract_where(move |t| {
            t.touch();
            take(t)
        })
    }
    pub fn retain_mut(&mut self, mut keep: impl FnMut(&mut T) -> bool) {
        self.written();
        self.retain_where(move |t| {
            t.touch();
            keep(t)
        });
    }
    /// Run an audited state edit without returning a mutable entity reference.
    /// Whole-entity replacement belongs to the owning residency boundary.
    ///
    /// ```compile_fail
    /// use horizon_client_lib::join_seq::JoinList;
    /// let mut list = JoinList::<u32>::default();
    /// let escaped = list.update(0, |entity| entity);
    /// ```
    pub fn update<R>(&mut self, index: usize, edit: impl FnOnce(&mut T) -> R) -> R {
        let join = self.0[index].join_seq();
        self.written_at(join);
        self.0[index].touch();
        edit(&mut self.0[index])
    }
    /// Edit each entity in list order without lending out mutable iteration.
    pub fn for_each_mut(&mut self, mut edit: impl FnMut(&mut T)) {
        self.written();
        self.0.iter_mut().for_each(move |t| {
            t.touch();
            edit(t)
        });
    }
    /// [`Self::for_each_mut`] that does not [`Joined::touch`]: for the one caller that records
    /// the observers have been told (clearing what `touch` set) and changes nothing else.
    pub fn for_each_quiet(&mut self, edit: impl FnMut(&mut T)) {
        self.written();
        self.0.iter_mut().for_each(edit);
    }
    pub fn iter_mut(&mut self) -> IterMut<'_, T> {
        self.written();
        IterMut(self.0.iter_mut())
    }
    pub fn get_mut(&mut self, index: usize) -> Option<&mut T> {
        let join = self.0.get(index)?.join_seq();
        self.written_at(join);
        let t = self.0.get_mut(index)?;
        t.touch();
        Some(t)
    }
    pub fn last_mut(&mut self) -> Option<&mut T> {
        let join = self.0.last()?.join_seq();
        self.written_at(join);
        let t = self.0.last_mut()?;
        t.touch();
        Some(t)
    }
    /// Borrow distinct entities without lending out a mutable slice.
    pub fn get_disjoint_mut<const N: usize>(
        &mut self,
        indices: [usize; N],
    ) -> Result<[&mut T; N], std::slice::GetDisjointMutError> {
        self.written();
        let mut got = self.0.get_disjoint_mut(indices)?;
        for t in &mut got {
            t.touch();
        }
        Ok(got)
    }
}

impl<T: horizon_mod_runtime::attachments::HasAttachmentLifetime, const DIRECT: bool>
    JoinList<T, DIRECT>
{
    /// Remove an owner leaving this level, retiring its source registration now.
    /// The retained token records whether arrival must rebind; it owns no live row.
    pub fn remove_for_transfer(&mut self, index: usize) -> T {
        self.written();
        let mut entity = self.remove(index);
        entity.attachment_lifetime().retire();
        entity
    }
}

impl<T: horizon_mod_runtime::attachments::HasAttachmentLifetime + Joined> JoinList<T, false> {
    /// Audited state edit; debug assertions detect a changed bound registration.
    pub fn update<R>(&mut self, index: usize, edit: impl FnOnce(&mut T) -> R) -> R {
        self.written();
        self.0[index].touch();
        checked_edit(&mut self.0[index], edit)
    }
    pub fn for_each_mut(&mut self, mut edit: impl FnMut(&mut T)) {
        self.written();
        for entity in &mut self.0 {
            entity.touch();
            checked_edit(entity, &mut edit);
        }
    }
    /// Store a tick clone without dropping the owner's lifetime slot.
    pub fn store_back(&mut self, index: usize, entity: T) -> bool
    where
        T: Joined,
    {
        self.written();
        let join = entity.join_seq();
        let Some(index) = Some(index)
            .filter(|&i| self.0.get(i).is_some_and(|old| old.join_seq() == join))
            .or_else(|| self.locate(join))
        else {
            return false;
        };
        store_back(&mut self.0[index], entity);
        self.0[index].touch();
        true
    }
}

fn checked_edit<T: horizon_mod_runtime::attachments::HasAttachmentLifetime, R>(
    entity: &mut T,
    edit: impl FnOnce(&mut T) -> R,
) -> R {
    #[cfg(debug_assertions)]
    let before = entity.attachment_lifetime().registration();
    let result = edit(entity);
    #[cfg(debug_assertions)]
    debug_assert!(
        before.is_none_or(|old| entity
            .attachment_lifetime()
            .registration()
            .is_some_and(|current| old.same_registration(&current))),
        "entity edit overwrote its registration"
    );
    result
}

/// Carry lifetime authority from a stored owner into its unbound replacement.
/// Return the previous state with an unbound slot, so a decoder replacement
/// can retain runtime-only state without retiring the resident owner.
pub fn store_back<T: horizon_mod_runtime::attachments::HasAttachmentLifetime>(
    old: &mut T,
    mut new: T,
) -> T {
    debug_assert!(!new.attachment_lifetime().is_bound());
    std::mem::swap(old.attachment_lifetime(), new.attachment_lifetime());
    std::mem::replace(old, new)
}

impl<T, const DIRECT: bool> Deref for JoinList<T, DIRECT> {
    type Target = [T];
    fn deref(&self) -> &[T] {
        &self.0
    }
}
impl<T, const DIRECT: bool> AsRef<[T]> for JoinList<T, DIRECT> {
    fn as_ref(&self) -> &[T] {
        self
    }
}
impl<T, I: SliceIndex<[T]>, const DIRECT: bool> Index<I> for JoinList<T, DIRECT> {
    type Output = I::Output;
    fn index(&self, index: I) -> &Self::Output {
        &self.0[index]
    }
}
impl<T: Joined> IndexMut<usize> for JoinList<T> {
    fn index_mut(&mut self, index: usize) -> &mut T {
        let join = self.0[index].join_seq();
        self.written_at(join);
        let t = &mut self.0[index];
        t.touch();
        t
    }
}

impl<T: Joined, const DIRECT: bool> JoinList<T, DIRECT> {
    /// Find a resident by its stable join number, or return `None` while absent.
    /// Usually lists are in join order: search them in logarithmic time. Lists
    /// restored out of order, and missing joins, fall back to a linear walk.
    pub fn locate(&self, join: JoinSeq) -> Option<usize> {
        match self.0.binary_search_by_key(&join, Joined::join_seq) {
            Ok(i) => Some(i),
            Err(_) => self.0.iter().position(|entity| entity.join_seq() == join),
        }
    }

    /// The indices, ascending, of the entities whose grid point is within `reach` of the box `lo..hi`: a
    /// superset of the entities whose own box meets it when `reach` is the most a box reaches out of its grid
    /// point, for the caller to check each against the entity as it stands. None for a kind with no grid point,
    /// and for a box too big for the grid. See `join_seq/grid.rs`.
    pub fn grid_indices(&self, lo: [f64; 3], hi: [f64; 3], reach: f64) -> Option<Vec<usize>> {
        if self.0.first().is_some_and(|e| e.grid_point().is_none()) {
            return None;
        }
        let mut guard = self.5.lock().ok()?;
        let grid = guard.get_or_insert_with(grid::JoinGrid::unbuilt);
        grid.indices(&self.0, |join| self.locate(join), lo, hi, reach)
    }
    /// Temporarily lift one numbered owner without treating it as a retirement.
    pub fn extract(&mut self, join: JoinSeq) -> Option<T> {
        self.written();
        let index = self.locate(join)?;
        let entity = self.0.remove(index);
        if let Some(binding) = &self.1 {
            binding.entity(&entity, residency::Change::Extract);
        }
        Some(entity)
    }

    /// Return an extracted owner at its former position, preserving its number.
    /// If other mutations shortened the list, restore it at the end instead.
    pub fn put_back(&mut self, index: usize, mut entity: T) {
        self.written();
        entity.touch();
        Self::number(&mut entity);
        let index = index.min(self.0.len());
        self.0.insert(index, entity);
        if let Some(binding) = &self.1 {
            binding.entity(&self.0[index], residency::Change::PutBack);
        }
    }

    fn number(entity: &mut T) {
        if !entity.join_seq().is_joined() {
            entity.set_join_seq(JoinSeq::next());
        }
    }
    pub fn push(&mut self, mut entity: T) {
        entity.touch();
        Self::number(&mut entity);
        self.written_at(entity.join_seq());
        self.0.push(entity);
        if let Some(binding) = &self.1 {
            binding.entity(self.0.last().unwrap(), residency::Change::Install);
        }
    }
    pub fn insert(&mut self, index: usize, mut entity: T) {
        entity.touch();
        Self::number(&mut entity);
        self.written_at(entity.join_seq());
        self.0.insert(index, entity);
        if let Some(binding) = &self.1 {
            binding.entity(&self.0[index], residency::Change::Install);
        }
    }
    pub fn extend(&mut self, entities: impl IntoIterator<Item = T>) {
        self.written();
        for entity in entities {
            self.push(entity);
        }
    }
}

impl<T: Joined, const DIRECT: bool> FromIterator<T> for JoinList<T, DIRECT> {
    fn from_iter<I: IntoIterator<Item = T>>(entities: I) -> Self {
        let entities = entities.into_iter();
        let mut list = Self::with_capacity(entities.size_hint().0);
        list.extend(entities);
        list
    }
}

impl<'a, T, const DIRECT: bool> IntoIterator for &'a JoinList<T, DIRECT> {
    type Item = &'a T;
    type IntoIter = std::slice::Iter<'a, T>;
    fn into_iter(self) -> Self::IntoIter {
        self.0.iter()
    }
}
/// Mutable entity iteration without lending out the backing slice.
/// Unlike `slice::IterMut`, this cannot reorder the remaining list as a slice.
pub struct IterMut<'a, T>(std::slice::IterMut<'a, T>);

impl<'a, T: Joined> Iterator for IterMut<'a, T> {
    type Item = &'a mut T;
    fn next(&mut self) -> Option<Self::Item> {
        let t = self.0.next()?;
        t.touch();
        Some(t)
    }
    fn size_hint(&self) -> (usize, Option<usize>) {
        self.0.size_hint()
    }
    fn nth(&mut self, n: usize) -> Option<Self::Item> {
        let t = self.0.nth(n)?;
        t.touch();
        Some(t)
    }
}
impl<T: Joined> DoubleEndedIterator for IterMut<'_, T> {
    fn next_back(&mut self) -> Option<Self::Item> {
        let t = self.0.next_back()?;
        t.touch();
        Some(t)
    }
    fn nth_back(&mut self, n: usize) -> Option<Self::Item> {
        let t = self.0.nth_back(n)?;
        t.touch();
        Some(t)
    }
}
impl<T: Joined> ExactSizeIterator for IterMut<'_, T> {}
impl<T: Joined> std::iter::FusedIterator for IterMut<'_, T> {}

impl<'a, T: Joined> IntoIterator for &'a mut JoinList<T> {
    type Item = &'a mut T;
    type IntoIter = IterMut<'a, T>;
    fn into_iter(self) -> Self::IntoIter {
        self.iter_mut()
    }
}
impl<T, const DIRECT: bool> IntoIterator for JoinList<T, DIRECT> {
    type Item = T;
    type IntoIter = IntoIter<T>;
    fn into_iter(mut self) -> Self::IntoIter {
        self.written();
        if let Some(binding) = &self.1 {
            binding.all(&self.0, residency::Change::Remove);
        }
        IntoIter {
            rows: std::mem::take(&mut self.0).into_iter(),
            _lease: self.3.as_mut().and_then(|b| b.lease.take()),
            _pass: self.4.take(),
        }
    }
}

/// Consuming a lifted list keeps its visibility obligation through the loop.
/// Bare yielded rows do not carry a lease after the iterator is dropped.
pub struct IntoIter<T> {
    rows: std::vec::IntoIter<T>,
    _lease: Option<visibility::Lease>,
    _pass: Option<visibility::PassLease>,
}
impl<T> Iterator for IntoIter<T> {
    type Item = T;
    fn next(&mut self) -> Option<T> {
        self.rows.next()
    }
    fn size_hint(&self) -> (usize, Option<usize>) {
        self.rows.size_hint()
    }
}
impl<T> DoubleEndedIterator for IntoIter<T> {
    fn next_back(&mut self) -> Option<T> {
        self.rows.next_back()
    }
}
impl<T> ExactSizeIterator for IntoIter<T> {}
impl<T> std::iter::FusedIterator for IntoIter<T> {}

#[cfg(test)]
mod tests {
    use super::*;

    struct Row {
        join: JoinSeq,
    }

    impl Joined for Row {
        fn join_seq(&self) -> JoinSeq {
            self.join
        }
        fn set_join_seq(&mut self, seq: JoinSeq) {
            self.join = seq;
        }
    }

    fn unjoined() -> Row {
        Row {
            join: JoinSeq::UNJOINED,
        }
    }

    #[test]
    fn put_back_numbers_an_unjoined_entity_and_keeps_a_numbered_one() {
        let mut list = JoinList::default();
        list.push(unjoined());
        let first = list[0].join_seq();
        assert!(first.is_joined());

        // An entity that never joined must not enter the list as UNJOINED:
        // zero is the not-joined sentinel, and a second one would duplicate it.
        list.put_back(1, unjoined());
        let second = list[1].join_seq();
        assert!(second.is_joined());
        assert_ne!(second, first);
        assert_eq!(list.locate(second), Some(1));
        assert_eq!(list.locate(JoinSeq::UNJOINED), None);

        // A numbered entity taken out and put back keeps its number.
        let taken = list.extract(second).expect("second row is resident");
        list.put_back(0, taken);
        assert_eq!(list[0].join_seq(), second);
        assert_eq!(list.locate(second), Some(0));

        // The singleton slot follows the same rule.
        let mut slot = ResidentSlot::default();
        slot.put_back(unjoined());
        let only = slot.as_ref().expect("slot is filled").join_seq();
        assert!(only.is_joined());
        assert_eq!(slot.locate(only), Some(0));
        assert_eq!(slot.locate(JoinSeq::UNJOINED), None);
    }
}
