//! ECS entity storage for Velors, built on `hecs`.
//!
//! Phase 6 delivers the entity core: components (position, velocity, rotation,
//! health, kind, network ids), the [`EntityMetadata`] map synced to clients,
//! and [`EntityWorld`] — hecs storage plus Bedrock id allocation and
//! spawn/despawn queues for network broadcast. Mob AI (Phase 8) and physics
//! (Phase 7) add systems over this storage; item entities and their pickup
//! are the first concrete users ([`item`]).

#![deny(missing_docs)]

pub mod components;
pub mod item;
pub mod metadata;
pub mod world;

pub use components::{EntityKind, Health, NetworkId, Position, Rotation, Velocity};
pub use hecs::Entity;
pub use metadata::{EntityMetadata, MetaValue};
pub use world::{EntityWorld, SpawnBundle};
