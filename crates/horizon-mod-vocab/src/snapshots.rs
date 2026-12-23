//! Copied from Horizon `horizon-mod-vocab/src/world/snapshots.rs` (Wire derives removed).
//! Owned placement and loot data; none of these snapshots borrows an engine context.
use crate::{BlockPos, ItemKey};
use horizon_core::geometry::Direction;
use horizon_core::nbt::Tag;

/// Inputs to selecting a block's placement state.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct PlacementContext {
    /// Resolved destination of the block being placed.
    pub pos: BlockPos,
    /// Position of the clicked block.
    pub hit_pos: BlockPos,
    /// Clicked face.
    pub face: Direction,
    /// World-space click location.
    pub hit: [f64; 3],
    /// Whether the click originated inside the block's shape.
    pub inside: bool,
    /// Placer yaw in degrees.
    pub yaw: f32,
    /// Placer pitch in degrees.
    pub pitch: f32,
    /// Whether secondary use is active.
    pub sneaking: bool,
    /// The resolved item in the placing hand; `None` for an empty hand.
    pub item: Option<ItemKey>,
    /// Whether the clicked block itself is replaced.
    pub replace_clicked: bool,
}

impl PlacementContext {
    /// A placement at `pos`, with a click on `face` and an optional held item.
    /// The click starts at the block origin, with zero view angles and no flags set.
    pub fn new(pos: BlockPos, face: Direction, item: Option<ItemKey>) -> Self {
        Self {
            pos,
            hit_pos: pos,
            face,
            hit: [f64::from(pos.x), f64::from(pos.y), f64::from(pos.z)],
            inside: false,
            yaw: 0.0,
            pitch: 0.0,
            sneaking: false,
            item,
            replace_clicked: false,
        }
    }
}

/// A loot function's intermediate item candidate, before inventory materialization.
/// Counts can be non-positive while loot functions run; unlike `ItemStack`, this
/// is a roll's intermediate data and does not represent an occupied inventory slot.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct LootStack {
    /// Resolved candidate item.
    pub item: ItemKey,
    /// Intermediate count; a non-positive result produces no item.
    pub count: i32,
    /// Intermediate damage value.
    pub damage: i32,
    /// Enchantment identifiers and levels in loot-function order.
    pub enchantments: Vec<(String, i32)>,
    /// Potion identifier.
    pub potion: Option<String>,
    /// Whether to create the map ID component after the roll.
    pub map: bool,
    /// A deferred exploration-map search.
    pub exploration: Option<Box<ExplorationMap>>,
    /// Ominous bottle amplifier.
    pub ominous_amplifier: Option<i32>,
    /// Suspicious stew effect identifiers and durations in ticks.
    pub stew_effects: Vec<(String, i32)>,
    /// Custom or item name components, still unresolved styled trees.
    pub names: Vec<(String, crate::text::Text)>,
    /// Ordered component patches; `None` removes a component.
    pub components: Vec<(String, Option<horizon_core::nbt::Tag>)>,
}

/// A deferred exploration-map search requested by a loot function.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct ExplorationMap {
    /// Destination structure tag, without `#`.
    pub destination: String,
    /// Map decoration identifier.
    pub decoration: String,
    /// Map zoom.
    pub zoom: u8,
    /// Search radius in chunks.
    pub search_radius: i32,
    /// Whether to skip previously discovered structures.
    pub skip_existing_chunks: bool,
}

/// An owned view of the parameters supplied to a mod's loot kind.
/// The game fills it only when that kind has subscribed listeners.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct LootContext {
    /// Queried root id, written after all nested rolls, before global modifiers (arismoko/horizon#1270).
    /// The first id wins; nested rolls never write it. Unset is `UNKNOWN_LOOT_TABLE`.
    pub queried_table_id: String,
    /// Stack whose data is queried, unchanged through nested rolls; absent in existing callers.
    pub queried_stack: Option<crate::ItemStack>,
    /// Entity named by the table, if any.
    pub entity: Option<LootEntity>,
    /// Killing damage, if any.
    pub damage: Option<LootDamage>,
    /// Player whose kill produced this roll, if any.
    pub player: Option<LootEntity>,
    /// Tool used for the roll, if any.
    pub tool: Option<LootTool>,
    /// Block identifier for a block-drop roll.
    pub block: Option<String>,
    /// Luck applied to this roll.
    pub luck: f32,
    /// Biome identifier, when available.
    pub biome: Option<String>,
    /// Seed drawn by the engine only when the mod's kind participates.
    pub seed: i64,
    /// Origin, block entity and level facts at the moment of the roll.
    pub place: Option<LootPlace>,
}

/// Tool facts supplied by the item engine to a loot roll.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct LootTool {
    /// Resolved tool item.
    pub item: ItemKey,
    /// Enchantment identifiers and levels.
    pub enchantments: Vec<(String, i32)>,
}

/// Entity predicate facts captured for a loot roll, not a live entity handle.
#[derive(Debug, Default)]
#[non_exhaustive]
pub struct LootEntity {
    /// Entity type identifier.
    pub kind: String,
    /// Whether the entity is living.
    pub living: bool,
    /// Whether the entity is on fire.
    pub on_fire: bool,
    /// Whether the entity is a baby.
    pub baby: bool,
    /// Its vehicle at the moment of the roll.
    pub vehicle: Option<Box<LootEntity>>,
    /// Cube mob size, if applicable.
    pub cube_size: Option<i32>,
    /// Sheep colour and sheared state, if applicable.
    pub sheep: Option<(String, bool)>,
    /// Raider captain state, if applicable.
    pub captain: Option<bool>,
    /// Frog variant identifier, if applicable.
    pub frog_variant: Option<String>,
    /// Chicken variant identifier, if applicable.
    pub chicken_variant: Option<String>,
    /// Charged creeper state.
    pub powered: bool,
    /// Equipment slot names and their intermediate loot candidates.
    pub equipment: Vec<(String, LootStack)>,
}

// `vehicle` is a singly linked chain a mod can build to any depth through
// the public fields, so the derived `Clone`/`PartialEq` and the implicit
// drop glue each recursed once per vehicle and overflowed the stack on a
// deep chain. Walk the chain explicitly instead, as the engine-to-API
// conversion of this type already does.
impl Clone for LootEntity {
    fn clone(&self) -> Self {
        let mut chain = Vec::new();
        let mut next = Some(self);
        while let Some(entity) = next {
            chain.push(entity);
            next = entity.vehicle.as_deref();
        }
        let mut vehicle = None;
        for entity in chain.into_iter().rev() {
            vehicle = Some(Box::new(Self {
                kind: entity.kind.clone(),
                living: entity.living,
                on_fire: entity.on_fire,
                baby: entity.baby,
                vehicle,
                cube_size: entity.cube_size,
                sheep: entity.sheep.clone(),
                captain: entity.captain,
                frog_variant: entity.frog_variant.clone(),
                chicken_variant: entity.chicken_variant.clone(),
                powered: entity.powered,
                equipment: entity.equipment.clone(),
            }));
        }
        *vehicle.expect("a chain starts with its supplied entity")
    }
}

impl PartialEq for LootEntity {
    fn eq(&self, other: &Self) -> bool {
        let mut left = Some(self);
        let mut right = Some(other);
        while let (Some(a), Some(b)) = (left, right) {
            if a.kind != b.kind
                || a.living != b.living
                || a.on_fire != b.on_fire
                || a.baby != b.baby
                || a.cube_size != b.cube_size
                || a.sheep != b.sheep
                || a.captain != b.captain
                || a.frog_variant != b.frog_variant
                || a.chicken_variant != b.chicken_variant
                || a.powered != b.powered
                || a.equipment != b.equipment
            {
                return false;
            }
            left = a.vehicle.as_deref();
            right = b.vehicle.as_deref();
        }
        left.is_none() && right.is_none()
    }
}

impl Drop for LootEntity {
    fn drop(&mut self) {
        // Detach each vehicle before it drops, so dropping a chain is a
        // loop over shallow nodes rather than one nested drop per vehicle.
        let mut next = self.vehicle.take();
        while let Some(mut vehicle) = next {
            next = vehicle.vehicle.take();
        }
    }
}

/// Damage-source facts captured for a loot roll.
#[derive(Clone, Debug, Default, PartialEq)]
#[non_exhaustive]
pub struct LootDamage {
    /// Damage type identifier.
    pub kind: String,
    /// Attacker, such as a projectile's shooter.
    pub source: Option<LootEntity>,
    /// Direct attacker, such as the projectile itself.
    pub direct: Option<LootEntity>,
}

/// Place facts captured around a loot roll.
#[derive(Clone, Debug, Default, PartialEq)]
#[non_exhaustive]
pub struct LootPlace {
    /// World-space origin.
    pub origin: Option<[f64; 3]>,
    /// Block entity saved before removal, with its full metadata.
    pub block_entity: Option<Tag>,
    /// Level facts, when available.
    pub level: Option<LootLevel>,
}

/// Level facts captured around a loot roll.
#[derive(Clone, Debug, Default, PartialEq)]
#[non_exhaustive]
pub struct LootLevel {
    /// Dimension identifier, including custom dimensions.
    pub dimension: String,
    /// Elapsed game ticks.
    pub game_time: i64,
    /// Day time; the time of day is its remainder modulo 24,000.
    pub day_time: i64,
    /// Whether it is raining.
    pub raining: bool,
    /// Whether it is thundering.
    pub thundering: bool,
}

impl LootStack {
    /// A candidate with signed count, before inventory materialization.
    pub fn new(item: ItemKey, count: i32) -> Self {
        Self {
            item,
            count,
            damage: 0,
            enchantments: Vec::new(),
            potion: None,
            map: false,
            exploration: None,
            ominous_amplifier: None,
            stew_effects: Vec::new(),
            names: Vec::new(),
            components: Vec::new(),
        }
    }
}
impl LootContext {
    /// An empty roll context with its captured random seed.
    pub fn new(seed: i64) -> Self {
        Self {
            queried_table_id: horizon_core::UNKNOWN_LOOT_TABLE.into(),
            queried_stack: None,
            entity: None,
            damage: None,
            player: None,
            tool: None,
            block: None,
            luck: 0.0,
            biome: None,
            seed,
            place: None,
        }
    }
}
impl LootTool {
    /// Tool facts for a resolved item.
    pub fn new(item: ItemKey, enchantments: Vec<(String, i32)>) -> Self {
        Self { item, enchantments }
    }
}
impl ExplorationMap {
    /// A deferred vanilla exploration-map request, without running its search.
    pub fn new(
        destination: String,
        decoration: String,
        zoom: u8,
        search_radius: i32,
        skip_existing_chunks: bool,
    ) -> Self {
        // `destination` is documented (here and on the engine type this
        // converts into verbatim) as a structure tag without `#`, but the
        // vanilla spelling carries one (`#minecraft:on_treasure_maps` is
        // `ExplorationMapFunction`'s own default), so a mod supplying it
        // produced a snapshot violating its own invariant. Drop one `#`,
        // mirroring `canonical_loot_stack`: `##tag` is an invalid
        // destination, kept as supplied rather than guessed into the
        // valid tag by stripping both.
        let destination = match destination.strip_prefix('#') {
            Some(rest) if !rest.starts_with('#') => rest.to_owned(),
            _ => destination,
        };
        Self {
            destination,
            decoration,
            zoom,
            search_radius,
            skip_existing_chunks,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{ExplorationMap, LootEntity, LootStack};

    fn map(destination: &str) -> ExplorationMap {
        ExplorationMap::new(
            destination.to_owned(),
            "minecraft:mansion".to_owned(),
            2,
            50,
            true,
        )
    }

    // Regression: the vanilla destination spelling carries a leading `#`
    // (it is `ExplorationMapFunction`'s default), but `destination` is
    // documented as a tag without one and converts into the engine type
    // verbatim, so `new` must drop that one `#` — and only that one.
    #[test]
    fn exploration_map_destination_drops_one_leading_hash() {
        assert_eq!(
            map("#minecraft:on_treasure_maps").destination,
            "minecraft:on_treasure_maps"
        );
        assert_eq!(
            map("minecraft:on_treasure_maps").destination,
            "minecraft:on_treasure_maps"
        );
        // `##tag` is invalid, not a tag with a spare `#`: kept as supplied.
        assert_eq!(
            map("##minecraft:on_treasure_maps").destination,
            "##minecraft:on_treasure_maps"
        );
    }

    // Regression: `vehicle` chains are built through the public fields to
    // any depth, but derived clone/eq and implicit drop recursed per
    // vehicle, so a deep chain overflowed the stack on clone or drop.
    #[test]
    fn loot_entity_deep_vehicle_chain_clones_compares_and_drops() {
        let mut entity = LootEntity::default();
        entity.kind = "minecraft:boat".to_owned();
        entity.living = true;
        entity.on_fire = true;
        entity.baby = true;
        entity.cube_size = Some(2);
        entity.sheep = Some(("minecraft:white".to_owned(), true));
        entity.captain = Some(true);
        entity.frog_variant = Some("minecraft:temperate".to_owned());
        entity.chicken_variant = Some("minecraft:temperate".to_owned());
        entity.powered = true;
        entity.equipment = vec![(
            "minecraft:mainhand".to_owned(),
            LootStack::new(
                crate::__private::item_key("minecraft:stick").expect("item key"),
                1,
            ),
        )];
        for _ in 0..50_000 {
            let mut parent = LootEntity::default();
            parent.kind = "minecraft:boat".to_owned();
            parent.vehicle = Some(Box::new(entity));
            entity = parent;
        }
        let mut cloned = entity.clone();
        assert!(entity == cloned);
        // A difference at the far end of the chain is still seen.
        let mut tail = &mut cloned;
        while let Some(vehicle) = tail.vehicle.as_deref_mut() {
            tail = vehicle;
        }
        tail.powered = false;
        assert!(entity != cloned);
        drop(cloned);
        drop(entity);
    }
}

