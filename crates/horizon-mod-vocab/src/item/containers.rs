//! Copied from Horizon `horizon-mod-vocab/src/item/containers.rs`
//! (ModBlockEntity/Fields/Revision/Snapshot; Wire derives and the
//! BlockEntityDataView borrow removed).
use super::item_stack::ItemStack;
use horizon_core::nbt::Compound;

/// A mod's block entity, read and changed through its fields
/// (`ModBlockEntityFields`) as a struct's: `entity.nbt`. Each change goes
/// through `DerefMut` and gives it a new `revision`, so a client tells
/// whether what it kept of it (`BlockEntityDraw::keep`) is still right
/// without comparing the whole entity, and no write can skip that. Its type
/// identity is fixed at construction and is not part of the mutable fields.
/// Returned guest snapshots apply only changed mutable fields through the same revision path.
// exhaustive: its fields are private, so mods cannot build or destructure it
// no wire: transfers a flattened ModBlockEntitySnapshot, including revision counters and queued client fields, rather than internal fields storage.
pub struct ModBlockEntity {
    pub(crate) id: String,
    pub(crate) fields: ModBlockEntityFields,
    pub(crate) revision: ModRevision,
    /// What a callback asked for with `ModBlockEntityView::set_client_update_fields`, on its
    /// way to the runtime's queue. The queue itself never reaches a snapshot.
    pub(crate) client_update_fields: Option<Compound>,
}
/// What a `ModBlockEntity` can change: its saved compound without `id`,
/// `x`, `y`, `z` and `Items`, its item slots
/// (`Items`) when its block has a container (`ModContainer`), and the data
/// slots its menu shows (`ContainerData`: a furnace menu's flame and arrow),
/// which the mod sets and nothing saves.
#[derive(Clone, Debug, Default, PartialEq)]
// exhaustive: the game builds it with a literal; mods only read it
pub struct ModBlockEntityFields {
    pub nbt: Compound,
    pub items: Vec<Option<ItemStack>>,
    pub data: Vec<i32>,
}
/// Which contents a `ModBlockEntity` has had: one per entity made (a clone
/// is another), counted on by each change. Equal revisions, equal contents.
/// Rejected callback writebacks also advance the engine revision to invalidate stale copies;
/// this may cause one extra client redraw even though the fields were retained.
/// Neither saved nor compared.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
// exhaustive: its fields are private, so mods cannot build or destructure it
pub struct ModRevision {
    pub(crate) born: u64,
    pub(crate) changes: u64,
}
// exhaustive: the game builds the snapshot; mods only read it
// hidden: the game's snapshot of a mod block entity, read by generated boundary code
/// An entity's transport form; identity and revision are read-only on writeback.
#[doc(hidden)]
pub struct ModBlockEntitySnapshot {
    pub(crate) id: String,
    pub(crate) fields: ModBlockEntityFields,
    pub(crate) revision: ModRevision,
    pub(crate) client_update_fields: Option<Compound>,
}
impl From<&ModBlockEntity> for ModBlockEntitySnapshot {
    fn from(entity: &ModBlockEntity) -> Self {
        Self {
            id: entity.id.clone(),
            fields: entity.fields.clone(),
            revision: entity.revision,
            client_update_fields: entity.client_update_fields.clone(),
        }
    }
}
impl From<ModBlockEntitySnapshot> for ModBlockEntity {
    fn from(snapshot: ModBlockEntitySnapshot) -> Self {
        Self {
            id: snapshot.id,
            fields: snapshot.fields,
            revision: snapshot.revision,
            client_update_fields: snapshot.client_update_fields,
        }
    }
}
impl ModBlockEntity {
    /// Apply returned mutable state through the native revision path, never its identity.
    #[allow(dead_code)]
    pub(crate) fn apply_snapshot(&mut self, snapshot: ModBlockEntitySnapshot) {
        if self.fields != snapshot.fields {
            *std::ops::DerefMut::deref_mut(self) = snapshot.fields;
        }
        self.client_update_fields = snapshot.client_update_fields;
    }
}

impl ModRevision {
    // hidden: the game verifies callback snapshots still name their engine entity
    #[doc(hidden)]
    pub fn identity(self) -> u64 {
        self.born
    }

    // hidden: game write-back retains the callback's revision, not a new single write
    #[doc(hidden)]
    pub fn changes(self) -> u64 {
        self.changes
    }

    // hidden: copy the engine's revision data at the game boundary
    #[doc(hidden)]
    pub fn from_snapshot(born: u64, changes: u64) -> Self {
        Self { born, changes }
    }
}
impl ModBlockEntity {
    // hidden: game snapshot construction, retaining the engine's revision identity
    #[doc(hidden)]
    pub fn from_snapshot(id: String, fields: ModBlockEntityFields, revision: ModRevision) -> Self {
        Self {
            id,
            fields,
            revision,
            client_update_fields: None,
        }
    }

    // hidden: the game moves what a callback asked for to the runtime's queue
    #[doc(hidden)]
    pub fn client_update_fields(&self) -> Option<&Compound> {
        self.client_update_fields.as_ref()
    }

    pub fn new(id: String, fields: ModBlockEntityFields) -> Self {
        Self {
            id,
            fields,
            revision: ModRevision {
                born: horizon_mod_runtime::block_entities::new_identity(),
                changes: 0,
            },
            client_update_fields: None,
        }
    }
    /// The block entity's immutable type id (`mymod:machine`).
    ///
    ///
    pub fn id(&self) -> &str {
        &self.id
    }
    pub fn revision(&self) -> ModRevision {
        self.revision
    }
    /// A client's copy loads the tag the server sent (`loadWithComponents`
    /// in `ClientPacketListener.handleBlockEntityData`): `tag`'s fields
    /// replace its own of the same names. One it already has as sent is
    /// left alone, so a tag sent again unchanged keeps its revision.
    pub fn merge_update_tag(&mut self, tag: &Compound) {
        for (k, v) in tag {
            if self.nbt.get(k) != Some(v) {
                self.nbt.insert(k.clone(), v.clone());
            }
        }
    }
}
impl Default for ModBlockEntity {
    fn default() -> Self {
        Self::new(String::new(), ModBlockEntityFields::default())
    }
}
impl Clone for ModBlockEntity {
    fn clone(&self) -> Self {
        Self::new(self.id.clone(), self.fields.clone())
    }
}
impl PartialEq for ModBlockEntity {
    fn eq(&self, other: &Self) -> bool {
        self.id == other.id && self.fields == other.fields
    }
}
impl std::fmt::Debug for ModBlockEntity {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ModBlockEntity")
            .field("id", &self.id)
            .field("fields", &self.fields)
            .finish()
    }
}
impl std::ops::Deref for ModBlockEntity {
    type Target = ModBlockEntityFields;
    fn deref(&self) -> &ModBlockEntityFields {
        &self.fields
    }
}
impl std::ops::DerefMut for ModBlockEntity {
    fn deref_mut(&mut self) -> &mut ModBlockEntityFields {
        self.revision.changes += 1;
        &mut self.fields
    }
}
