//! [`EntityWorld`]: the hecs storage plus Bedrock entity-id allocation and
//! spawn/despawn tracking for network sync.
//!
//! hecs gives archetypal component storage (cache-friendly SoA per component
//! set) and fast queries; this wrapper adds the server concerns hecs doesn't:
//! monotonically increasing Bedrock runtime/unique ids, and per-tick spawn and
//! despawn queues the session layer drains to send AddActor/RemoveActor.

use hecs::{Entity, World};

use crate::components::{EntityKind, Health, NetworkId, Position, Rotation, Velocity};
use crate::metadata::EntityMetadata;

/// The server's entity store.
///
/// Thread affinity: owned by the world/tick thread. Snapshots for sending are
/// taken by draining [`EntityWorld::take_spawns`]/[`EntityWorld::take_despawns`].
pub struct EntityWorld {
    ecs: World,
    next_id: i64,
    spawned: Vec<Entity>,
    despawned: Vec<NetworkId>,
}

/// The bundle of components a freshly spawned entity gets.
pub struct SpawnBundle {
    /// Actor identifier (`minecraft:zombie`, `minecraft:item`, ...).
    pub kind: EntityKind,
    /// Spawn position.
    pub position: Position,
    /// Initial rotation.
    pub rotation: Rotation,
    /// Initial health (living entities); use `Health::full(1.0)` for objects.
    pub health: Health,
    /// Initial metadata.
    pub metadata: EntityMetadata,
}

impl EntityWorld {
    /// A new, empty world. Runtime ids start at 2 (1 is reserved for the
    /// local player in single-player-style id spaces; the server's players get
    /// their own ids from the same allocator).
    pub fn new() -> Self {
        Self {
            ecs: World::new(),
            next_id: 2,
            spawned: Vec::new(),
            despawned: Vec::new(),
        }
    }

    /// Allocates the next unique/runtime id pair.
    pub fn allocate_id(&mut self) -> NetworkId {
        let unique = self.next_id;
        self.next_id += 1;
        NetworkId {
            unique,
            runtime: unique.cast_unsigned(),
        }
    }

    /// Spawns an entity, assigning it a network id and queuing it for the next
    /// spawn broadcast. Returns its hecs handle and network id.
    pub fn spawn(&mut self, bundle: SpawnBundle) -> (Entity, NetworkId) {
        let id = self.allocate_id();
        let entity = self.ecs.spawn((
            id,
            bundle.kind,
            bundle.position,
            bundle.rotation,
            Velocity::default(),
            bundle.health,
            bundle.metadata,
        ));
        self.spawned.push(entity);
        (entity, id)
    }

    /// Despawns an entity, queuing its id for the next despawn broadcast.
    /// Returns false if the entity was already gone.
    pub fn despawn(&mut self, entity: Entity) -> bool {
        let id = self.ecs.get::<&NetworkId>(entity).map(|n| *n);
        if self.ecs.despawn(entity).is_ok() {
            if let Ok(id) = id {
                self.despawned.push(id);
                // If it spawned and despawned within the same tick, drop it
                // from the spawn queue so we never send an AddActor for it.
                self.spawned.retain(|&e| e != entity);
            }
            true
        } else {
            false
        }
    }

    /// Number of live entities.
    pub fn count(&self) -> usize {
        self.ecs.len() as usize
    }

    /// Read access to the underlying hecs world (queries, component reads).
    pub fn ecs(&self) -> &World {
        &self.ecs
    }

    /// Mutable access to the underlying hecs world (component writes, systems).
    pub fn ecs_mut(&mut self) -> &mut World {
        &mut self.ecs
    }

    /// Drains entities spawned since the last call (for AddActor broadcast).
    pub fn take_spawns(&mut self) -> Vec<Entity> {
        std::mem::take(&mut self.spawned)
    }

    /// Drains ids despawned since the last call (for RemoveActor broadcast).
    pub fn take_despawns(&mut self) -> Vec<NetworkId> {
        std::mem::take(&mut self.despawned)
    }
}

impl Default for EntityWorld {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn zombie() -> SpawnBundle {
        SpawnBundle {
            kind: EntityKind::new("minecraft:zombie"),
            position: Position::new(0.5, 64.0, 0.5),
            rotation: Rotation::default(),
            health: Health::full(20.0),
            metadata: EntityMetadata::living(0.6, 1.95),
        }
    }

    #[test]
    fn spawn_assigns_increasing_ids_and_queues_broadcast() {
        let mut world = EntityWorld::new();
        let (_, id1) = world.spawn(zombie());
        let (_, id2) = world.spawn(zombie());
        assert!(id2.unique > id1.unique);
        assert_eq!(id1.runtime, id1.unique.cast_unsigned());
        assert_eq!(world.count(), 2);
        assert_eq!(world.take_spawns().len(), 2);
        assert!(world.take_spawns().is_empty(), "queue drained");
    }

    #[test]
    fn despawn_queues_removal_and_frees_the_entity() {
        let mut world = EntityWorld::new();
        let (entity, id) = world.spawn(zombie());
        let _ = world.take_spawns();
        assert!(world.despawn(entity));
        assert_eq!(world.count(), 0);
        assert_eq!(world.take_despawns(), vec![id]);
        assert!(!world.despawn(entity), "already gone");
    }

    #[test]
    fn spawn_then_despawn_same_tick_cancels_the_spawn() {
        let mut world = EntityWorld::new();
        let (entity, _) = world.spawn(zombie());
        assert!(world.despawn(entity));
        assert!(
            world.take_spawns().is_empty(),
            "no AddActor for a canceled spawn"
        );
        assert_eq!(world.take_despawns().len(), 1);
    }

    #[test]
    fn components_are_queryable() {
        let mut world = EntityWorld::new();
        world.spawn(zombie());
        let mut found = 0;
        let mut query = world.ecs().query::<(&EntityKind, &Position)>();
        for (kind, pos) in &mut query {
            assert_eq!(kind.0, "minecraft:zombie");
            assert!((pos.y - 64.0).abs() < 1e-9);
            found += 1;
        }
        assert_eq!(found, 1);
    }
}
