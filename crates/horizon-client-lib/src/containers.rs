//! Engine block-entity records gameplay reads (shim; see PROVENANCE.md).
//! Upstream `horizon-client-render/src/containers.rs` holds every container
//! block entity of the Java client; the Bedrock server owns block entities
//! in `src/`, so here only the mod block entity (mirroring the `mod_api`
//! record with engine stacks), the `BlockEntity` kind enum gameplay matches
//! on, and `is_shulker_block` are kept.
use horizon_core::nbt::Compound;
use horizon_items::items::ItemStack as EngineStack;
use std::ops::{Deref, DerefMut};

pub use mod_api::item::containers::ModRevision;

/// The fields of a mod block entity, engine-side.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ModBlockEntityFields {
    pub nbt: Compound,
    pub items: Vec<Option<EngineStack>>,
    pub data: Vec<i32>,
}

/// A mod block entity: identity, revision and fields.
#[derive(Debug)]
pub struct ModBlockEntity {
    id: String,
    revision: ModRevision,
    fields: ModBlockEntityFields,
    client_update_fields: Option<Compound>,
}
impl ModBlockEntity {
    pub fn new(id: String, fields: ModBlockEntityFields) -> Self {
        Self {
            id,
            revision: Self::fresh_revision(),
            fields,
            client_update_fields: None,
        }
    }
    fn fresh_revision() -> ModRevision {
        static NEXT: std::sync::atomic::AtomicU64 =
            std::sync::atomic::AtomicU64::new(1);
        ModRevision::from_snapshot(
            NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed),
            0,
        )
    }
    pub fn id(&self) -> &str {
        &self.id
    }
    pub fn revision(&self) -> ModRevision {
        self.revision
    }
    pub fn identity(&self) -> ModRevision {
        self.revision
    }
    pub fn changes(&self) -> u64 {
        self.revision.changes()
    }
    pub fn apply_snapshot(&mut self, fields: ModBlockEntityFields, changes: u64) {
        self.fields = fields;
        self.revision = ModRevision::from_snapshot(self.revision.identity(), changes);
    }
    pub fn set_client_update_fields(&mut self, fields: Compound) {
        self.client_update_fields = Some(fields);
    }
    pub fn client_update_fields(&self) -> Option<&Compound> {
        self.client_update_fields.as_ref()
    }
}
/// A clone is another entity (as in the `mod_api` record this mirrors):
/// it keeps the id and fields but gets a fresh revision identity, so two
/// live entities never share an identity (equal revisions must mean equal
/// contents of the same entity), and the original's queued client-update
/// fields are not duplicated onto it.
impl Clone for ModBlockEntity {
    fn clone(&self) -> Self {
        Self {
            id: self.id.clone(),
            revision: Self::fresh_revision(),
            fields: self.fields.clone(),
            client_update_fields: None,
        }
    }
}
impl Deref for ModBlockEntity {
    type Target = ModBlockEntityFields;
    fn deref(&self) -> &Self::Target {
        &self.fields
    }
}
impl DerefMut for ModBlockEntity {
    fn deref_mut(&mut self) -> &mut Self::Target {
        let r = self.revision;
        self.revision = ModRevision::from_snapshot(r.identity(), r.changes() + 1);
        &mut self.fields
    }
}

/// The block entity kinds gameplay names. Payloads are the Java client's
/// container records upstream; here they are opaque (the Bedrock server
/// owns block entities), only the kind matters to vendored logic.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub enum BlockEntity {
    Chest(()),
    Crafter(()),
    Jukebox(()),
    Beacon(()),
    CreakingHeart(()),
    Spawner(()),
    TrialSpawner(()),
    Vault(()),
    Beehive(()),
    Furnace(()),
    Brewing(()),
    DaylightDetector,
    Campfire(()),
    Mod(Box<ModBlockEntity>),
    PotentSulfur(()),
}

/// Whether `name` is a shulker box block (upstream reads the stock
/// container table; the name rule is the same set).
pub fn is_shulker_block(name: &str) -> bool {
    name == "minecraft:shulker_box" || name.ends_with("_shulker_box")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clone_is_another_entity_with_a_fresh_identity() {
        let mut entity = ModBlockEntity::new(
            "mymod:machine".to_string(),
            ModBlockEntityFields {
                data: vec![7],
                ..Default::default()
            },
        );
        entity.data.push(8); // one change through DerefMut
        entity.set_client_update_fields(Compound::new());
        assert_eq!(entity.changes(), 1);

        let mut cloned = entity.clone();
        assert_eq!(cloned.id(), entity.id());
        assert_eq!(cloned.data, vec![7, 8]);
        // Fresh identity and change count, no duplicated queued update.
        assert_ne!(cloned.revision().identity(), entity.revision().identity());
        assert_eq!(cloned.changes(), 0);
        assert!(cloned.client_update_fields().is_none());

        // Mutating the clone leaves the original's fields/revision alone.
        cloned.data.push(9);
        assert_eq!(cloned.changes(), 1);
        assert_eq!(entity.data, vec![7, 8]);
        assert_eq!(entity.changes(), 1);
    }
}
