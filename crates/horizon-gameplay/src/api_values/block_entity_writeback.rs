//! Checked write-back of a listener's block entity snapshot into the engine entity.
//!
//! Bedrock status: NOT live. `mod block_entity_writeback;` is private
//! in `api_values.rs` (line 62) with no re-export, and grep of the
//! live tree (`crates/` + `src/`, excluding docs/snapshots) finds no
//! caller of `finish_block_entity_writeback`,
//! `apply_block_entity_snapshot`, or `BlockEntitySnapshotError`
//! outside this file (the only call is `finish_*` -> `apply_*`
//! below), so nothing here affects Bedrock output today and nothing
//! is phone-proven. The surface is `pub(super)` for the parent
//! `api_values` boundary. Exact blocker, integrator-owned shared
//! caller work outside this file: a production mod-listener dispatch
//! for block entities must capture the `before` `ModRevision`, run
//! the listeners, then call `finish_block_entity_writeback` with the
//! engine `ModBlockEntity`, the returned `mod_api::ModBlockEntity`
//! snapshot, `&Items`, the hook name, and the listener output; if
//! that dispatch lives outside `api_values`, the integrator must
//! also widen/re-export this module in `api_values.rs`. No duplicate
//! write-back logic exists in the live tree: this file is the sole
//! owner of the revision/identity check and rejection handling, and
//! it builds on the `apply_snapshot`/`set_client_update_fields`
//! primitives in `horizon-client-lib/src/containers.rs` rather than
//! duplicating them.
use super::TryIntoEngine;
use horizon_items::items::Items;

// Awaiting integrator wiring (see header); allow until a caller lands.
#[allow(dead_code)]
#[derive(Debug, PartialEq, Eq)]
pub(super) enum BlockEntitySnapshotError {
    InvalidRevision,
    InvalidStack,
}

#[allow(dead_code)] // awaiting integrator wiring, see header
pub(super) fn apply_block_entity_snapshot(
    entity: &mut horizon_client::containers::ModBlockEntity,
    snapshot: &mod_api::ModBlockEntity,
    before: mod_api::item::containers::ModRevision,
    items: &Items,
) -> Result<(), BlockEntitySnapshotError> {
    let current = entity.revision();
    let revision = snapshot.revision();
    // `before` is the revision the snapshot was derived from, so it must
    // still be the engine's revision: comparing only change counts lets a
    // stale-base snapshot that made many edits leapfrog a newer engine
    // state and silently overwrite it (lost update), while a stale
    // no-edit snapshot was already rejected by the count check below.
    if snapshot.id() != entity.id()
        || revision.identity() != current.identity()
        || before != current
        || revision.changes() < current.changes()
    {
        return Err(BlockEntitySnapshotError::InvalidRevision);
    }
    if revision != before {
        let fields = (**snapshot)
            .try_into_engine(items)
            .map_err(|_| BlockEntitySnapshotError::InvalidStack)?;
        entity.apply_snapshot(fields, snapshot.revision().changes());
    }
    if let Some(fields) = snapshot.client_update_fields() {
        entity.set_client_update_fields(fields.clone());
    }
    Ok(())
}

// Validation runs after all listeners return; dispatch does not retain per-mod provenance.
// Bound diagnostics even when mods register many entity types.
#[allow(dead_code)] // awaiting integrator wiring, see header
pub(super) fn finish_block_entity_writeback<T>(
    entity: &mut horizon_client::containers::ModBlockEntity,
    snapshot: &mod_api::ModBlockEntity,
    before: mod_api::item::containers::ModRevision,
    items: &Items,
    hook: &'static str,
    output: Result<T, BlockEntitySnapshotError>,
) -> Result<T, BlockEntitySnapshotError> {
    let result = output.and_then(|output| {
        apply_block_entity_snapshot(entity, snapshot, before, items)?;
        Ok(output)
    });
    if let Err(reason) = &result {
        let changes = entity
            .revision()
            .changes()
            .max(snapshot.revision().changes())
            .saturating_add(1);
        entity.apply_snapshot((**entity).clone(), changes);
        static REPORTED: std::sync::Mutex<Vec<(String, &'static str)>> =
            std::sync::Mutex::new(Vec::new());
        let mut reported = REPORTED.lock().unwrap_or_else(|poison| poison.into_inner());
        if reported.len() < 1024
            && !reported
                .iter()
                .any(|(id, name)| id == entity.id() && *name == hook)
        {
            reported.push((entity.id().to_owned(), hook));
            log::warn!(
                "Rejected block entity writeback: entity type {}, hook {}, reason {:?}",
                entity.id(),
                hook,
                reason
            );
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    fn engine_at(changes: u64, data: i32) -> horizon_client::containers::ModBlockEntity {
        let mut entity = horizon_client::containers::ModBlockEntity::new(
            "test:machine".to_owned(),
            horizon_client::containers::ModBlockEntityFields {
                data: vec![data],
                ..Default::default()
            },
        );
        let fields = (**entity).clone();
        entity.apply_snapshot(fields, changes);
        entity
    }

    fn snapshot(
        identity: u64,
        changes: u64,
        data: i32,
    ) -> mod_api::ModBlockEntity {
        mod_api::ModBlockEntity::from_snapshot(
            "test:machine".to_owned(),
            mod_api::item::containers::ModBlockEntityFields {
                data: vec![data],
                ..Default::default()
            },
            mod_api::item::containers::ModRevision::from_snapshot(identity, changes),
        )
    }

    #[test]
    fn stale_base_snapshot_cannot_leapfrog_newer_engine_state() {
        // Engine advanced to change 5 after the listener captured
        // `before` at change 0; the returned snapshot made 6 edits on
        // that stale base, so its count alone passes the old check.
        let mut entity = engine_at(5, 1);
        let identity = entity.revision().identity();
        let before = mod_api::item::containers::ModRevision::from_snapshot(identity, 0);
        let stale = snapshot(identity, 6, 2);
        assert_eq!(
            apply_block_entity_snapshot(&mut entity, &stale, before, &Items::empty()),
            Err(BlockEntitySnapshotError::InvalidRevision)
        );
        assert_eq!(entity.data, vec![1]);
        assert_eq!(entity.revision().changes(), 5);

        // The same snapshot derived from the current revision applies.
        let current = entity.revision();
        assert_eq!(
            apply_block_entity_snapshot(&mut entity, &stale, current, &Items::empty()),
            Ok(())
        );
        assert_eq!(entity.data, vec![2]);
        assert_eq!(entity.revision().changes(), 6);
    }
}
