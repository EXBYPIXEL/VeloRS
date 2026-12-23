//! What mob code calls on `ServerLevel` and `Level`: the level's data as one
//! borrow ([`MobParts`]) and its services, which the game implements once.
//!
//! Bedrock wiring: `BedrockHorizonLevel` in `src/entities.rs`
//! implements `MobLevel`/`MobParts` over the per-pass shadow
//! level. Production drive is conditional, not every tick
//! step: `tick_mobs_impl` (fed `&mut dim.items` by the
//! server's `tick_mobs_with_items`) runs `mob_loot_pickup`
//! -> `horizon_mob_loot_tick` on a step only when dropped
//! items are present or a live allay/panda/dolphin is (its
//! deliver/cooldown and held-item ticks must not wait for a
//! drop); that pass runs the vendored allay, fox, dolphin,
//! panda, mob-looting, villager-pickup and piglin passes
//! over it, plus the villager-murdered gossip drain on the
//! same level. The 200-tick villager social pass also runs
//! over it, but only under `bedrock_horizon_gameplay` (on
//! by default via `build.rs`; `BH_NO_HORIZON_GAMEPLAY=1`
//! falls back to the Bedrock social pass), with
//! `apply_back` syncing held/armor/pocket/gossip state into the
//! Bedrock slices and emitting the spawn/remove/sound/metadata
//! events the server realises. Every trait method below has a
//! caller in one of those passes (grep-audited over `src/` +
//! `crates/`: the rarest are `player_by_uuid`/
//! `trigger_block_for`/`dimension`/`host_uuid` in `allays`
//! (the `villagers` `host_uuid` reader, `villager_reputation`,
//! is `#[cfg(test)]`-only), `play_mob_sound` in `allays`
//! (throw) + `foxes` (spit), `item_entity_mut` in `foxes`,
//! and the `equip_*`/`on_equip_item` set in `mob_looting`;
//! `rule` is read only through the `mob_griefing` default). Nothing here is
//! vendored-only, so no `pub` surface demotes: `MobLevel` is
//! implemented and `MobParts` (all fields) constructed
//! cross-crate by the production adapter in `src/entities.rs`,
//! which compile-enforces this visibility. The adapter carries no
//! restated overrides: the Bedrock-vanilla defaults in this
//! file are the single authority for them (the duplicates were
//! deleted from `BedrockHorizonLevel`). Supervisor snapshot
//! PASS and EXBY's phone test are still owed; this header is
//! not a PASS claim.
//!
//! Bedrock harmonization in this file: the Java/NeoForge-only
//! hooks carry Bedrock-vanilla defaults here (no host player on
//! a dedicated server, no `entity_mob_griefing` mod hook, no
//! advancement criteria), `play_mob_sound` defaults to the
//! mob's position (`Level.playSound(except, entity, ...)`
//! plays at `entity.getX/Y/Z`), `equip_allows` allows only
//! the five slots Bedrock mobs have a home for (main hand
//! plus the four armour pieces), and `item_entity_mut` /
//! `discard_item` work on `MobParts::dropped` directly, so an
//! adapter only overrides what Bedrock actually drives
//! differently (parts/mobs/dropped/mob_world/dimension,
//! player_by_uuid, rule, spawn_item*, mob_uuid, play_sound,
//! take, on_equip_item, equip_prepare,
//! equip_item_if_possible, stack_facts).
use crate::item_areas::ItemAreas;
use horizon_client::{
    blocks::BlockFacts,
    entities::ItemEntity,
    fast_hash::FxHashSet,
    items::{ItemStack, Items},
    join_seq::JoinList,
    mobs::{
        Mob, MobWorld,
        equip::{Facts, Slot},
    },
    stations::StationData,
    world::World,
};
use horizon_core::geometry::Vec3;

/// The level's data as mob code reads it: borrows only, nothing computed.
pub struct MobParts<'a> {
    pub mobs: &'a mut JoinList<Mob>,
    pub dropped: &'a mut JoinList<ItemEntity>,
    /// The last entity id handed out; the next entity takes this
    /// plus one (`ItemAreas` keys its cache on it). No dropped
    /// row carries a larger id: the adapter seeds it from the
    /// largest mob/item id and every spawn increments it before
    /// pushing its row.
    pub next_entity: u32,
    /// The mobs that ticked this tick.
    pub ticked: &'a FxHashSet<u32>,
    pub items: &'a Items,
    pub stations: &'a StationData,
    pub facts: &'a BlockFacts,
    pub world: &'a mut World,
    /// The level's retained dropped-item cells, between ticks: the item
    /// passes ([`crate::mob_looting`], [`crate::villagers`], [`crate::foxes`])
    /// rebuild them (after [`ItemAreas::invalidate`]) instead of allocating a
    /// fresh grid per pass.
    pub item_areas: &'a mut ItemAreas,
}

/// The services `Mob` code calls on its level beyond its data.
pub trait MobLevel {
    /// A stack prepared for the parts of its item's `can_equip`, kept from the
    /// first question to the last check before the equip.
    type Equip;
    fn parts(&mut self) -> MobParts<'_>;
    /// The mobs, shared: for reads beside [`MobLevel::mob_world`].
    fn mobs(&self) -> &[Mob];
    /// The item entities, shared: for reads beside [`MobLevel::mob_world`].
    fn dropped(&self) -> &[ItemEntity];
    /// The level as mob rules read it (collisions, line of sight).
    fn mob_world(&self) -> MobWorld<'_>;
    /// `Level.dimension()`.
    fn dimension(&self) -> &'static str;
    /// The UUID of the level's own player, when it has one (a window's world).
    /// A Bedrock dedicated server has no host player, so the default is `None`.
    fn host_uuid(&self) -> Option<[i32; 4]> {
        None
    }
    /// `AllayAi.getLikedPlayer`'s player by UUID (survival or creative only):
    /// the player's feet and eyes.
    fn player_by_uuid(&self, uuid: [i32; 4]) -> Option<(Vec3, [f64; 3])>;
    /// `ServerLevel.getGameRules().get(rule)` for a boolean rule.
    fn rule(&self, name: &str) -> bool;
    /// The `mob_griefing` rule. The default reads it through
    /// [`MobLevel::rule`] under Horizon's Java name
    /// (`mobGriefing`), which is what the Bedrock adapter's
    /// `rule` answers from its carried gamerule.
    fn mob_griefing(&self) -> bool {
        self.rule("mobGriefing")
    }
    /// Whether a mod lets `entity` grief where `rule` says so
    /// (`entity_mob_griefing`, NeoForge's `canEntityGrief`). Bedrock has
    /// no such mod hook, so the default is the rule itself.
    fn entity_grief(&self, _entity: u32, rule: bool) -> bool {
        rule
    }
    /// Whether a mod may answer `entity_mob_griefing` differently from the rule: the
    /// sites that skip their whole work while griefing is off skip it only when no mod
    /// listens. No Bedrock mod listens, so the default is `false`.
    fn grief_hooked(&self) -> bool {
        false
    }
    /// `new ItemEntity(level, x, y, z, stack)` and `addFreshEntity`: the item's
    /// own random draws its motion, returning its entity id when spawned.
    fn spawn_item_own(&mut self, stack: ItemStack, at: [f64; 3], pickup_delay: u32) -> Option<u32>;
    /// `new ItemEntity(level, x, y, z, stack, dx, dy, dz)` and `addFreshEntity`;
    /// `thrower` is `ItemEntity.setThrower`'s UUID (`BehaviorUtils.throwItem`),
    /// which saves as the item's `Thrower` NBT.
    fn spawn_item(
        &mut self,
        stack: ItemStack,
        at: [f64; 3],
        velocity: [f64; 3],
        pickup_delay: u32,
        thrower: Option<[i32; 4]>,
    ) -> Option<u32>;
    /// The dropped item entity `id`, if it is still in the level.
    /// The default finds it in [`MobParts::dropped`] by id,
    /// newest first — Horizon's `Game::dropped_item_mut` is
    /// `dropped.iter_mut().rev().find(...)`, so when a just-spawned
    /// item shares an id with an older dropped row the caller
    /// reaches the row it just spawned, not the stale one. The
    /// Bedrock adapter relies on it (the fox spit pass stamps
    /// the thrower through it).
    /// The scan is shared and only the found row is borrowed
    /// mutably (`get_mut`): `iter_mut().rev().find(...)` marked
    /// the whole list written — stamp bumped, the cell grid
    /// (once built) `all_dirty` — and `touch`ed every row it
    /// scanned, even when the id was absent and nothing could
    /// change, so a failed lookup forced the next box query
    /// over the dropped
    /// items (a blast's drops can number in the tens of
    /// thousands) to rebuild its grid from scratch.
    /// Id 0 is refused before the parts are even borrowed:
    /// it is never handed out (ids are `next_entity` plus
    /// one, as [`MobLevel::discard_item`]'s inert return
    /// relies on), so a lookup for it is a stale/sentinel
    /// reference, not a real item — the old scan walked the
    /// whole dropped list for it and, if an inert id-0 row
    /// had ended up in the list, handed that dead row back
    /// mutably for the caller to stamp as if it were the
    /// item it just spawned.
    /// An id past [`MobParts::next_entity`] is refused the
    /// same way, before the scan: `next_entity` is the last
    /// id handed out, so a larger id was never handed out —
    /// a stale reference from another pass/level, not a real
    /// item. The old scan walked the whole dropped list for
    /// it (the absent-id case is the expensive one: every
    /// row, newest to oldest) and, if a corrupt row carrying
    /// that future id had ended up in the list, handed it
    /// back mutably for the caller to stamp as the item it
    /// just spawned. The fox caller's thrown id is the one
    /// its spawn just handed out, so it is never past
    /// `next_entity` and the boundary id itself still finds
    /// its row.
    /// That just-spawned row is also the last row (the
    /// adapter's spawn pushes it, and nothing pushes another
    /// dropped row before the fox stamps the thrower), so it
    /// is checked first and lent through `last_mut`: the
    /// reverse scan plus `get_mut(index)` paid the iterator
    /// setup and two bounds checks (`get` for the join
    /// number, then `get_mut`) for the one row production
    /// actually asks for. The check is shared, so a miss
    /// touches nothing and stamps nothing; the fallback scan
    /// then covers only the rows before the last, which was
    /// already checked, and a duplicate id still resolves to
    /// the newest row — the last row is the newest, and
    /// `rposition` over the rest finds the newest of those.
    fn item_entity_mut(&mut self, id: u32) -> Option<&mut ItemEntity> {
        if id == 0 {
            return None;
        }
        let parts = self.parts();
        if id > parts.next_entity {
            return None;
        }
        let dropped = parts.dropped;
        if dropped.last().is_some_and(|i| i.id == id) {
            return dropped.last_mut();
        }
        let end = dropped.len().saturating_sub(1);
        let index = dropped[..end].iter().rposition(|i| i.id == id)?;
        dropped.get_mut(index)
    }
    /// `Entity.getUUID` of a mob, made up for a new one.
    fn mob_uuid(&mut self, id: u32) -> [i32; 4];
    /// `Level.playSound` at a position, no player excluded.
    fn play_sound(&mut self, event: &str, at: [f64; 3], volume: f32, pitch: f32);
    /// `Level.playSound(except, mob, ...)` for mob `index`, from `source`; `except_actor`
    /// leaves out the acting player. The default plays at the mob's
    /// position — Horizon's `Level.playSound(except, entity, ...)`
    /// forwards `entity.getX()`, `getY()`, `getZ()` (the feet, not
    /// the bounding-box centre) — through [`MobLevel::play_sound`],
    /// and drops `source` /
    /// `except_actor`, which Bedrock's positional sound packet cannot
    /// express; an adapter that can exclude a player overrides it.
    /// A silent mob (`Entity.isSilent`, carried into Horizon's
    /// `SoundEntity::new(id, pos, mob.silent)`) plays nothing.
    /// Neither does a removed one: removed rows stay in the mob
    /// list (every pass guards `removed` itself), and the
    /// allay/fox callers reach here only after `spawn_item*`
    /// callbacks that may have discarded the mob — the allay
    /// caller even relocates it by id afterwards, which finds
    /// the removed row — so without this the throw/spit sound
    /// broadcasts from an entity no longer in the level.
    /// A dead one is the same: dead rows (`health <= 0`, and
    /// NaN health, which `Mob::alive` also refuses) stay in
    /// the list until swept, the callers gate `alive` only
    /// before those callbacks and relocate by id alone
    /// afterwards, so a callback that kills the mob without
    /// removing it would still broadcast its throw/spit sound
    /// from the corpse. No death sound comes through here —
    /// the only production callers are the allay throw and
    /// the fox spit — so refusing a dead mob silences no
    /// vanilla sound.
    /// An event with no sound name — empty, whitespace, or a
    /// bare `minecraft:` namespace — plays nothing either:
    /// the adapter strips that namespace and would broadcast
    /// an empty PlaySound name to the whole dimension. Nor
    /// does a name that is not a plain sound id once that
    /// exact namespace is stripped: the adapter broadcasts
    /// the rest verbatim, so whitespace anywhere (padded, or
    /// `minecraft: entity...`), a control character, an
    /// uppercase or non-ASCII letter, a second namespace
    /// (`foo:entity...`, `minecraft:minecraft:entity...`,
    /// `MINECRAFT:entity...` — none of which the exact-prefix
    /// strip removes), a path slash, or an empty dot segment
    /// (`.entity...`, `entity..fox`, `entity.fox.`) would
    /// reach the wire as a PlaySound name no client knows —
    /// the same corrupt-id refusal
    /// `villager_level::bedrock_level_outcome` applies to
    /// its sound ids. A real id is dot-separated segments of
    /// lowercase ASCII letters, digits, `_` and `-`, so the
    /// production constants are unaffected. A broadcast name
    /// over 128 bytes plays nothing either: the adapter clones
    /// it into the sound event and the server broadcasts the
    /// packet to the whole dimension, so an unbounded corrupt
    /// name is unbounded packet bytes per player; 128 is the
    /// bound the validated plugin `world.play_sound` already
    /// applies to a sound name, and the production constants'
    /// broadcast names are under 30 bytes. The production
    /// constants are recognised first by a length-gated
    /// comparison and any other name meets the length bound
    /// before the charset scan, so refusing a huge name
    /// does not scan it.
    /// A non-finite position, volume or pitch plays nothing
    /// either, and neither does a non-positive volume or
    /// pitch (inaudible/invalid on the wire), nor a volume
    /// over 100 or a pitch over 10 — the bounds the
    /// validated plugin `world.play_sound` already applies
    /// to the same two wire fields, so a huge-but-finite
    /// corrupt value (which the finite/positive checks alone
    /// let through) does not broadcast as a PlaySound no
    /// vanilla caller produces; the production callers pass
    /// volume 1.0 and a pitch of at most 4.0 (the allay
    /// table; the fox passes 1.0), far inside both:
    /// the Bedrock adapter turns this straight into a
    /// positional sound event the server broadcasts to the
    /// whole dimension, so a corrupt NaN/infinite mob position
    /// (or caller volume/pitch) must not reach the wire as a
    /// NaN PlaySound packet. Finite is not enough for the
    /// position: the wire SoundPos is `pos * 8` as an `i32`
    /// (`packets::play_sound_packet`), so a finite coordinate
    /// whose `pos * 8` reaches `2^31` or `-(2^31) - 1`
    /// (~268M blocks, far outside any Bedrock world)
    /// saturates that cast and broadcasts the sound at a
    /// garbage edge-of-encoding position instead of the
    /// mob's — such a position plays nothing too. The bound
    /// is on the scaled value the wire actually sees, not
    /// `abs(pos) <= i32::MAX / 8` on the `f64` position: the
    /// server casts `at` to `f32` before `play_sound_packet`
    /// (`EntityEvent::Sound` in `src/server.rs`), so a mob at
    /// `268_435_448.0` — inside an `f64` bound — rounds up to
    /// `268_435_456.0` as `f32`, whose scaled value is `2^31`
    /// and saturates the `i32` cast, displacing the sound to
    /// the encoding edge. Checking the `f32` value (as
    /// `villager_level::sound_encodable` already does) refuses
    /// those, while `-268_435_456.0` (exact in `f32`, scaled
    /// exactly `i32::MIN`) and `268_435_440.0` (the last
    /// `f32`-exact coordinate below the edge) still play.
    fn play_mob_sound(
        &mut self,
        index: usize,
        event: &str,
        _source: usize,
        volume: f32,
        pitch: f32,
        _except_actor: bool,
    ) {
        // The only production callers pass one of two
        // constants (the allay throw in `allays`, the fox
        // spit in `foxes`), both plainly valid ids under the
        // 128-byte bound, so recognise them first: that
        // recognition is then the whole name
        // validation, where the old order also paid a
        // `strip_prefix("minecraft:")` comparison and the
        // broadcast-name length check before reaching the
        // same constant match after the mob lookup. This
        // recognises the name only — volume/pitch and the
        // mob gates below still apply to the constants
        // exactly as to any other spelling. Any other
        // spelling carries its broadcast name (`event` minus
        // an exact `minecraft:` namespace) in `name` for the
        // bound and the scan below; the constant comparison
        // is length-gated, so a huge corrupt name is refused
        // by the bound without being scanned, and a
        // missing/silent/dead mob or a bad volume never pays
        // for the scan.
        // Recognition compares 8-byte chunks, not the whole
        // strings: `matches!(event, "..." | "...")` lowered
        // to a length gate plus a `bcmp` call over the
        // matching constant, and the byte-pattern spelling
        // (`matches!(event.as_bytes(), b"..." | b"...")`)
        // unrolled into far more code than either. The
        // chunk compares are plain integer compares the
        // compiler inlines — a standalone `rustc -O`
        // extraction over the two production constants ran
        // about a fifth faster than the `matches!` form at
        // its fastest of repeated runs, and the mixed
        // constant/generic/near-miss extraction agreed.
        // The length arms are the constants' own lengths
        // (34 and 25), so every chunk slice is in range by
        // construction, the tail chunk takes the rest, and
        // equality of all chunks at the constant's length
        // is equality with the constant: a near miss at any
        // chunk boundary or the last byte is not recognised
        // and falls through to the generic scan below,
        // exactly as a `matches!` miss did.
        const ALLAY_THROWN: &[u8] = b"minecraft:entity.allay.item_thrown";
        const FOX_SPIT: &[u8] = b"minecraft:entity.fox.spit";
        let bytes = event.as_bytes();
        let known = match bytes.len() {
            34 => {
                bytes[..8] == ALLAY_THROWN[..8]
                    && bytes[8..16] == ALLAY_THROWN[8..16]
                    && bytes[16..24] == ALLAY_THROWN[16..24]
                    && bytes[24..32] == ALLAY_THROWN[24..32]
                    && bytes[32..] == ALLAY_THROWN[32..]
            }
            25 => {
                bytes[..8] == FOX_SPIT[..8]
                    && bytes[8..16] == FOX_SPIT[8..16]
                    && bytes[16..] == FOX_SPIT[16..]
            }
            _ => false,
        };
        let name = if known {
            None
        } else {
            Some(event.strip_prefix("minecraft:").unwrap_or(event))
        };
        // No separate `is_finite` gates, but the checks are
        // acceptance ranges, negated: NaN satisfies neither
        // `> 0.0` nor `<= bound`, `+inf` fails the upper
        // bound and `-inf` the lower, so exactly the
        // non-finite values refuse too. (The refusal form
        // `v <= 0.0 || v > bound` would wave NaN through:
        // both of its comparisons are false for NaN.)
        if name.is_some_and(|name| name.len() > 128)
            || !(volume > 0.0 && volume <= 100.0)
            || !(pitch > 0.0 && pitch <= 10.0)
        {
            return;
        }
        let at = self
            .mobs()
            .get(index)
            .filter(|m| !m.silent && !m.removed && m.alive())
            .map(|m| [m.position.x, m.position.y, m.position.z])
            .filter(|at| {
                at.iter().all(|c| {
                    // Bound the `f32` the server casts `at` to
                    // before `play_sound_packet`, not the `f64`
                    // mob position (see the doc above), in the
                    // `f32` domain directly: the scaled check
                    // `f32 * 8 < 2^31 && f32 * 8 > -(2^31) - 1`
                    // is exactly `-2^28 <= f32 < 2^28`, because
                    // no `f32` lies in `(-2^28 - 1/8, -2^28)`
                    // (the spacing there is 16), and NaN/`±inf`
                    // fail the range on their own — so no `f64`
                    // widening, multiply, or `is_finite` per
                    // coordinate.
                    (-268_435_456.0..268_435_456.0).contains(&(*c as f32))
                })
            });
        let Some(at) = at else {
            return;
        };
        // A production constant (`name` is `None`, recognised
        // above) skips the scan; any other spelling still
        // takes it in full, so the fast path is not an
        // allowlist.
        if let Some(name) = name {
            // One pass over the broadcast name: `prev_dot`
            // starts set, so a leading dot (and the empty name,
            // which never clears it) refuses, a dot right after
            // a dot refuses (empty segment), and ending on a
            // dot refuses; every other byte must be a segment
            // character, which subsumes the whitespace/control/
            // colon/slash spellings. Exactly the old
            // starts/ends/`contains("..")`/charset conjunction.
            // Segment membership is one load from a const
            // table instead of the range-match branch tree
            // (`a-z`/`0-9`/`_`/`-` per byte): a standalone
            // `rustc -O` extraction of this scan over valid
            // generic ids ran about twice as fast with the
            // table. The production constants never reach
            // here (recognised above), so this only speeds
            // the generic spellings, and the table is built
            // at compile time — no per-call construction.
            const SEGMENT: [bool; 256] = {
                let mut table = [false; 256];
                let mut b = b'a';
                while b <= b'z' {
                    table[b as usize] = true;
                    b += 1;
                }
                let mut b = b'0';
                while b <= b'9' {
                    table[b as usize] = true;
                    b += 1;
                }
                table[b'_' as usize] = true;
                table[b'-' as usize] = true;
                table
            };
            let mut prev_dot = true;
            for b in name.bytes() {
                if b == b'.' {
                    if prev_dot {
                        return;
                    }
                    prev_dot = true;
                } else if SEGMENT[b as usize] {
                    prev_dot = false;
                } else {
                    return;
                }
            }
            if prev_dot {
                return;
            }
        }
        self.play_sound(event, at, volume, pitch);
    }
    /// A block criterion trigger for the player `uuid`, unless a spectator.
    /// Java advancement criteria have no Bedrock counterpart wired here,
    /// so the default does nothing.
    fn trigger_block_for(
        &mut self,
        _uuid: [i32; 4],
        _name: &str,
        _pos: [i32; 3],
        _stack: &ItemStack,
    ) {
    }
    /// `LivingEntity.onItemPickup`: the thrower's advancement trigger.
    /// No Bedrock advancement trigger is wired here, so the default
    /// does nothing.
    fn on_item_pickup(&mut self, _mob: usize, _item: &ItemEntity) {}
    /// `LivingEntity.take`: the pickup animation toward the mob `collector`.
    fn take(&mut self, collector: u32, item: ItemEntity);
    /// `Entity.discard` of item entity `index`: it leaves the level.
    /// The default removes it from [`MobParts::dropped`] at `index`
    /// (order of the survivors kept, as `JoinList::remove` does),
    /// which the Bedrock adapter relies on. An out-of-range index
    /// removes nothing and returns an inert empty item instead of
    /// panicking: the passes discard by an index taken before
    /// `spawn_item*`/`take`/`on_equip_item` callbacks that may
    /// themselves discard dropped items and shrink the list, so a
    /// stale index is a reachable runtime state, not only a caller
    /// bug — the same stale-reference state `item_entity_mut`
    /// answers `None` and `play_mob_sound` answers silence for —
    /// and a panic here would take down the whole server tick for
    /// one already-gone item. The returned item is dead
    /// (`health` 0), carries an empty air stack and id 0 (never
    /// handed out: ids are `next_entity` plus one), so a caller
    /// that equips or animates from the return value equips and
    /// animates nothing, and the list (and its stamp) is untouched.
    /// The inert stack's air id is one shared allocation, cloned
    /// per stale discard: `ItemStack::new("minecraft:air", 0)`
    /// allocated a fresh `Arc<str>` (and freed it with the inert
    /// item) on every stale index, for a name that never changes.
    /// The clone is the whole cost now; the stack a caller gets
    /// is field-for-field the one `new` built (count/damage 0,
    /// no components, no provenance), and mutating it cannot
    /// reach the shared id (`Arc<str>` is immutable, the rest
    /// are copies).
    fn discard_item(&mut self, index: usize) -> ItemEntity {
        let dropped = self.parts().dropped;
        if index >= dropped.len() {
            static AIR: std::sync::OnceLock<std::sync::Arc<str>> = std::sync::OnceLock::new();
            let air = AIR
                .get_or_init(|| std::sync::Arc::from("minecraft:air"))
                .clone();
            return ItemEntity {
                attachment_lifetime: Default::default(),
                fall_distance: 0.0,
                random: horizon_core::random::EntityRandom::own(
                    horizon_core::random::LegacyRandom::new(0),
                ),
                rotation: [0.0, 0.0],
                join: Default::default(),
                section_order: 0,
                health: 0,
                fire_ticks: 0,
                id: 0,
                stack: ItemStack {
                    item: air,
                    count: 0,
                    damage: 0,
                    extra: None,
                    stack_id: horizon_core::provenance::StackId::NONE,
                },
                thrower: None,
                target: None,
                position: Vec3::ZERO,
                previous: Vec3::ZERO,
                velocity: Vec3::ZERO,
                on_ground: true,
                age: 0,
                pickup_delay: 0,
                bob_offset: 0.0,
                ticks: 0,
                needs_sync: false,
                stuck: Vec3::ZERO,
                was_touching_water: false,
                no_gravity: false,
                vertical_collision: false,
                horizontal_collision: false,
            };
        }
        dropped.remove(index)
    }
    /// `LivingEntity.onEquipItem`'s game event for the mob `id`: EQUIP, or UNEQUIP.
    fn on_equip_item(&mut self, id: u32, at: [f64; 3], equip: bool);
    /// The input of `IItemExtension.canEquip` for `stack` and the mob `index`, prepared once.
    fn equip_prepare(&self, index: usize, stack: &ItemStack) -> Self::Equip;
    /// `LivingEntity.isEquippableInSlot` with `IItemExtension.canEquip` for the mob `index`:
    /// `data` is the stack's own `equippable` answer, which the parts of its item may change.
    /// The default is `data` itself (no item part answers differently),
    /// restricted to the five slots a Bedrock `Mob` has a home for
    /// that `apply_back` syncs back: `mainhand` (`held_item`) and
    /// `feet`/`legs`/`chest`/`head` (`armor[0..4]`). Everything else
    /// is refused even when `data` allows it: `offhand` has no
    /// generic Bedrock home (only `PiglinState::offhand`, owned by
    /// piglin pickups, which do not come through here — the sole
    /// caller is `mob_looting::equip_item_if_possible`, whose
    /// six-slot vocabulary is exactly these five plus `offhand`),
    /// and neither do the other real `EquipmentSlot`s (`body`,
    /// `saddle`), the group names (`hand`, `armor`, `any`), or an
    /// unknown/empty/namespaced spelling. The old offhand-only
    /// blacklist let all of those through on `data == true`, so an
    /// equip into one would take the ground stack and lose it on
    /// apply-back; the allowlist keeps such a stack on the ground.
    /// The Bedrock adapter relies on this default.
    /// The allowlist is matched on bytes, not `str`: the five
    /// names are ASCII, so byte equality is string equality (a
    /// non-ASCII or same-length near-miss spelling still
    /// refuses), and the byte-pattern form lowers to inlined
    /// length/integer compares where the `str` form lowered to
    /// `bcmp` calls — a standalone `rustc -O` extraction over
    /// the six production slot names ran faster at its fastest
    /// interleaved rounds (shared-CPU medians did not
    /// separate), with the same answers on every
    /// mutation/short-string case the extraction enumerated.
    /// The mob at `index` must also still be in the level and
    /// alive (the same gate [`MobLevel::play_mob_sound`]
    /// applies): the looting pass checks `alive`/`removed`
    /// once, before its ground-stack loop, and relocates the
    /// mob by id alone inside it, so a hook run by an earlier
    /// equip in the same pass (`spawn_item_own` for the
    /// replaced stack, `on_equip_item`, `take`,
    /// `on_item_pickup`) that kills or removes the mob left
    /// the next stack equipping into the dead/removed row —
    /// taken off the ground and lost on apply-back/sweep,
    /// exactly the loss the slot allowlist exists to prevent.
    /// A missing index refuses the same way instead of
    /// allowing an equip into no mob at all. The mob check
    /// runs only after `data` and the slot already allow, so
    /// a refusal pays no mob lookup.
    fn equip_allows(&self, _prepared: &Self::Equip, index: usize, slot: &str, data: bool) -> bool {
        data && matches!(
            slot.as_bytes(),
            b"mainhand" | b"feet" | b"legs" | b"chest" | b"head"
        ) && self
            .mobs()
            .get(index)
            .is_some_and(|m| !m.removed && m.alive())
    }
    /// Whether the preparation still holds for the mob `id` (nothing it read changed).
    /// The default holds, matching a preparation that read nothing mutable.
    fn equip_can_apply(&self, _prepared: &Self::Equip, _id: u32) -> bool {
        true
    }
    /// `Mob.equipItemIfPossible`: equips `stack` in the slot it takes and returns how many items
    /// that equip took. `Some(taken)` reports a completed equip, with `taken` at most the stack's
    /// count; `None` means nothing was equipped.
    fn equip_item_if_possible(&mut self, index: usize, stack: &ItemStack) -> Option<u32>;
    /// The numbers `Mob.compareArmor` and `compareWeapons` read off `stack` in `slot` for
    /// the mob `m`.
    fn stack_facts(&self, m: &Mob, stack: &ItemStack, slot: Slot) -> Facts;
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A level that overrides nothing with a default: what it does is
    /// exactly the trait defaults, so these tests pin the behaviour
    /// production runs — `BedrockHorizonLevel` restates none of
    /// them, so the defaults are the single authority the vendored
    /// passes (`mob_looting`, `foxes`, `allays`, `piglins`,
    /// `villagers`) actually run.
    #[derive(Default)]
    struct DefaultsOnly {
        griefing: bool,
        sounds: Vec<(String, [f64; 3], f32, f32)>,
        mobs: Vec<Mob>,
    }

    impl MobLevel for DefaultsOnly {
        type Equip = ();
        fn parts(&mut self) -> MobParts<'_> {
            unimplemented!("the defaults under test never borrow parts")
        }
        fn mobs(&self) -> &[Mob] {
            &self.mobs
        }
        fn dropped(&self) -> &[ItemEntity] {
            &[]
        }
        fn mob_world(&self) -> MobWorld<'_> {
            MobWorld::new(&[])
        }
        fn dimension(&self) -> &'static str {
            "minecraft:overworld"
        }
        fn player_by_uuid(&self, _uuid: [i32; 4]) -> Option<(Vec3, [f64; 3])> {
            None
        }
        fn rule(&self, name: &str) -> bool {
            name == "mobGriefing" && self.griefing
        }
        fn spawn_item_own(
            &mut self,
            _stack: ItemStack,
            _at: [f64; 3],
            _pickup_delay: u32,
        ) -> Option<u32> {
            None
        }
        fn spawn_item(
            &mut self,
            _stack: ItemStack,
            _at: [f64; 3],
            _velocity: [f64; 3],
            _pickup_delay: u32,
            _thrower: Option<[i32; 4]>,
        ) -> Option<u32> {
            None
        }
        fn mob_uuid(&mut self, id: u32) -> [i32; 4] {
            [0, 0, 0, id as i32]
        }
        fn play_sound(&mut self, event: &str, at: [f64; 3], volume: f32, pitch: f32) {
            self.sounds.push((event.to_owned(), at, volume, pitch));
        }
        fn take(&mut self, _collector: u32, _item: ItemEntity) {}
        fn on_equip_item(&mut self, _id: u32, _at: [f64; 3], _equip: bool) {}
        fn equip_prepare(&self, _index: usize, _stack: &ItemStack) -> Self::Equip {}
        fn equip_item_if_possible(&mut self, _index: usize, _stack: &ItemStack) -> Option<u32> {
            None
        }
        fn stack_facts(&self, _m: &Mob, _stack: &ItemStack, _slot: Slot) -> Facts {
            Facts::default()
        }
    }

    #[test]
    fn bedrock_defaults_are_the_production_behaviour() {
        let mut level = DefaultsOnly {
            griefing: true,
            ..Default::default()
        };
        // No host player on a dedicated server.
        assert_eq!(level.host_uuid(), None);
        // `mob_griefing` reads the rule under Horizon's Java name.
        assert!(level.mob_griefing());
        level.griefing = false;
        assert!(!level.mob_griefing());
        // No NeoForge mod hook: the rule itself decides, unhooked.
        assert!(level.entity_grief(7, true));
        assert!(!level.entity_grief(7, false));
        assert!(!level.grief_hooked());
        // A preparation that read nothing mutable still applies.
        assert!(level.equip_can_apply(&(), 7));
        // Java advancement criteria are inert, not panicking.
        level.trigger_block_for(
            [0; 4],
            "minecraft:allay_drop_item_on_block",
            [0; 3],
            &ItemStack::new("minecraft:stone", 1),
        );
        level.on_item_pickup(0, &dropped_item(1));
        assert!(level.sounds.is_empty());
    }

    #[test]
    fn equip_allows_only_the_bedrock_homes() {
        let mut level = DefaultsOnly {
            mobs: vec![Mob::new(1, allay_kind(), Vec3::new(10.0, 64.0, -3.0), 0.0)],
            ..Default::default()
        };
        // The slot names are `equip::Slot::name()`'s, the sole
        // caller's (`mob_looting::equip_item_if_possible`) vocabulary.
        for slot in ["mainhand", "feet", "legs", "chest", "head"] {
            assert!(level.equip_allows(&(), 0, slot, true), "{slot}");
            assert!(!level.equip_allows(&(), 0, slot, false), "{slot}");
        }
        // No Bedrock home: refuse even when the stack's own
        // `equippable` data allows it, so the ground stack is
        // kept instead of lost on apply-back. `offhand` is the
        // one the sole caller can actually pass; `body`/`saddle`
        // are real `EquipmentSlot`s outside its six-slot subset,
        // `hand`/`armor`/`any` are group names, and the rest are
        // spellings no slot owns — the old offhand-only blacklist
        // allowed every one of these on `data == true`. The last
        // group is same-length near misses of the five homes
        // (last byte wrong, upper-case, padded): the allowlist
        // is matched on bytes, so none of them may widen into
        // a length-only or prefix acceptance.
        for slot in [
            "offhand", "body", "saddle", "hand", "armor", "any", "", "minecraft:head",
            "helmet", "main_hand", "mainhane", "feeu", "legx", "heae", "chesu", "MAINHAND",
            "Feet", "mainhand ", " mainhand",
        ] {
            assert!(!level.equip_allows(&(), 0, slot, true), "{slot}");
            assert!(!level.equip_allows(&(), 0, slot, false), "{slot}");
        }
        // The mob itself must still be there and alive: the
        // looting pass gates `alive`/`removed` once before
        // its ground-stack loop and relocates by id alone
        // inside it, so a hook from an earlier equip in the
        // same pass that kills or removes the mob must not
        // leave the next stack equipping into the dead or
        // removed row (taken off the ground, lost on
        // apply-back). NaN health is not alive either
        // (`Mob::alive` is `health > 0.0`), and a missing
        // index equips into no mob at all.
        for slot in ["mainhand", "feet", "legs", "chest", "head"] {
            assert!(!level.equip_allows(&(), 1, slot, true), "{slot}");
            assert!(!level.equip_allows(&(), usize::MAX, slot, true), "{slot}");
        }
        level.mobs[0].removed = true;
        assert!(!level.equip_allows(&(), 0, "mainhand", true));
        level.mobs[0].removed = false;
        level.mobs[0].health = 0.0;
        assert!(!level.equip_allows(&(), 0, "mainhand", true));
        level.mobs[0].health = f32::NAN;
        assert!(!level.equip_allows(&(), 0, "mainhand", true));
        // The same mob alive and in the level allows again.
        level.mobs[0].health = 20.0;
        assert!(level.equip_allows(&(), 0, "mainhand", true));
    }

    /// A level with real parts but no `item_entity_mut` /
    /// `discard_item` override — the same shape as the Bedrock
    /// adapter: the defaults must find and remove dropped items
    /// in `MobParts::dropped`, as the single authority the
    /// vendored passes (`foxes`, `allays`, `mob_looting`, …) run.
    struct PartsLevel {
        mobs: JoinList<Mob>,
        dropped: JoinList<ItemEntity>,
        next_entity: u32,
        ticked: FxHashSet<u32>,
        items: Items,
        stations: StationData,
        facts: BlockFacts,
        world: World,
        item_areas: ItemAreas,
    }

    impl MobLevel for PartsLevel {
        type Equip = ();
        fn parts(&mut self) -> MobParts<'_> {
            MobParts {
                mobs: &mut self.mobs,
                dropped: &mut self.dropped,
                next_entity: self.next_entity,
                ticked: &self.ticked,
                items: &self.items,
                stations: &self.stations,
                facts: &self.facts,
                world: &mut self.world,
                item_areas: &mut self.item_areas,
            }
        }
        fn mobs(&self) -> &[Mob] {
            &self.mobs
        }
        fn dropped(&self) -> &[ItemEntity] {
            &self.dropped
        }
        fn mob_world(&self) -> MobWorld<'_> {
            MobWorld::new(&[])
        }
        fn dimension(&self) -> &'static str {
            "minecraft:overworld"
        }
        fn player_by_uuid(&self, _uuid: [i32; 4]) -> Option<(Vec3, [f64; 3])> {
            None
        }
        fn rule(&self, _name: &str) -> bool {
            false
        }
        fn spawn_item_own(
            &mut self,
            _stack: ItemStack,
            _at: [f64; 3],
            _pickup_delay: u32,
        ) -> Option<u32> {
            None
        }
        fn spawn_item(
            &mut self,
            _stack: ItemStack,
            _at: [f64; 3],
            _velocity: [f64; 3],
            _pickup_delay: u32,
            _thrower: Option<[i32; 4]>,
        ) -> Option<u32> {
            None
        }
        fn mob_uuid(&mut self, id: u32) -> [i32; 4] {
            [0, 0, 0, id as i32]
        }
        fn play_sound(&mut self, _event: &str, _at: [f64; 3], _volume: f32, _pitch: f32) {}
        fn take(&mut self, _collector: u32, _item: ItemEntity) {}
        fn on_equip_item(&mut self, _id: u32, _at: [f64; 3], _equip: bool) {}
        fn equip_prepare(&self, _index: usize, _stack: &ItemStack) -> Self::Equip {}
        fn equip_item_if_possible(&mut self, _index: usize, _stack: &ItemStack) -> Option<u32> {
            None
        }
        fn stack_facts(&self, _m: &Mob, _stack: &ItemStack, _slot: Slot) -> Facts {
            Facts::default()
        }
    }

    fn dropped_item(id: u32) -> ItemEntity {
        ItemEntity {
            attachment_lifetime: Default::default(),
            fall_distance: 0.0,
            random: horizon_core::random::EntityRandom::own(
                horizon_core::random::LegacyRandom::new(i64::from(id)),
            ),
            rotation: [0.0, 0.0],
            join: Default::default(),
            section_order: 0,
            health: 5,
            fire_ticks: 0,
            id,
            stack: ItemStack::new("minecraft:egg", 1),
            thrower: None,
            target: None,
            position: Vec3::ZERO,
            previous: Vec3::ZERO,
            velocity: Vec3::ZERO,
            on_ground: true,
            age: 0,
            pickup_delay: 0,
            bob_offset: 0.0,
            ticks: 0,
            needs_sync: false,
            stuck: Vec3::ZERO,
            was_touching_water: false,
            no_gravity: false,
            vertical_collision: false,
            horizontal_collision: false,
        }
    }

    #[test]
    fn dropped_item_defaults_work_on_parts() {
        use horizon_world::registry::BlockStateId;
        let mut dropped = JoinList::default();
        for id in [10, 20, 30] {
            dropped.push(dropped_item(id));
        }
        let mut level = PartsLevel {
            mobs: JoinList::default(),
            dropped,
            // The last id handed out, as the adapter seeds it:
            // the largest dropped id, so 30 is the boundary.
            next_entity: 30,
            ticked: FxHashSet::default(),
            items: Items::empty(),
            stations: StationData::default(),
            facts: BlockFacts {
                states: Vec::new(),
                air: BlockStateId(0),
                woods: Default::default(),
                sign_texts: Default::default(),
                experience: Default::default(),
            },
            world: World::new(BlockStateId(0), 0),
            item_areas: ItemAreas::default(),
        };
        // Found by id, not by position, and mutable in place (the
        // fox spit pass stamps the thrower through this).
        let found = level.item_entity_mut(20).expect("id 20 is dropped");
        found.pickup_delay = 40;
        assert_eq!(level.dropped()[1].pickup_delay, 40);
        // An id no longer in the level is `None`, not a panic —
        // and the failed lookup is not a write: the list stamp
        // (equal stamps mean no intervening mutable access) is
        // unchanged, where the old `iter_mut().rev().find(...)`
        // bumped it and dirtied the whole cell grid even though
        // nothing was found to change.
        let stamp = level.parts().dropped.stamp();
        assert!(level.item_entity_mut(25).is_none());
        assert_eq!(level.parts().dropped.stamp(), stamp);
        // A duplicate id resolves to the newest row, as
        // Horizon's `dropped_item_mut` (`.rev().find`) does: the
        // fox spit pass stamps the thrower on the item it just
        // spawned, never on an older row sharing the id.
        level.parts().dropped.push(dropped_item(20));
        level.item_entity_mut(20).expect("id 20 is dropped").pickup_delay = 7;
        assert_eq!(level.dropped()[1].pickup_delay, 40);
        assert_eq!(level.dropped()[3].pickup_delay, 7);
        assert_eq!(level.discard_item(3).id, 20);
        // Discard removes by index and keeps the survivors' order,
        // as the passes' index bookkeeping assumes.
        assert_eq!(level.discard_item(0).id, 10);
        let ids: Vec<u32> = level.dropped().iter().map(|i| i.id).collect();
        assert_eq!(ids, [20, 30]);
        // A stale index past the end (a callback discarded
        // dropped items after the pass took its index, shrinking
        // the list) removes nothing and does not panic the tick:
        // it returns the inert empty item (id 0, dead) and leaves
        // the list and its stamp untouched, where the old
        // unconditional `remove(index)` panicked.
        let stamp = level.parts().dropped.stamp();
        for stale in [2, usize::MAX] {
            let gone = level.discard_item(stale);
            assert_eq!(gone.id, 0);
            assert_eq!(gone.health, 0);
        }
        assert_eq!(level.parts().dropped.stamp(), stamp);
        let ids: Vec<u32> = level.dropped().iter().map(|i| i.id).collect();
        assert_eq!(ids, [20, 30]);
        // The inert stack is the empty air stack `ItemStack::new`
        // built, but its id is the one shared allocation: two
        // stale discards held at once carry the same `Arc<str>`
        // (the old per-call `new` allocated a fresh one for
        // each, so their ids were distinct allocations), and
        // writing through one return value leaves the other —
        // and the shared id — untouched.
        let mut gone_a = level.discard_item(usize::MAX);
        let gone_b = level.discard_item(usize::MAX);
        assert_eq!(&*gone_a.stack.item, "minecraft:air");
        assert_eq!(gone_a.stack.count, 0);
        assert_eq!(gone_a.stack.damage, 0);
        assert!(gone_a.stack.extra.is_none());
        assert!(std::sync::Arc::ptr_eq(&gone_a.stack.item, &gone_b.stack.item));
        gone_a.stack.count = 3;
        assert_eq!(gone_b.stack.count, 0);
        assert_eq!(&*gone_b.stack.item, "minecraft:air");
        // A valid index still discards exactly its item after
        // the stale ones.
        assert_eq!(level.discard_item(1).id, 30);
        let ids: Vec<u32> = level.dropped().iter().map(|i| i.id).collect();
        assert_eq!(ids, [20]);
        // Id 0 is never handed out (ids are `next_entity`
        // plus one), so looking it up is a stale/sentinel
        // reference: it answers `None` without scanning or
        // touching the list, even when an inert id-0 row
        // (the shape `discard_item` returns for a stale
        // index) sits in it — the old scan handed that dead
        // row back mutably to be stamped as a real item.
        level.parts().dropped.push(dropped_item(0));
        let stamp = level.parts().dropped.stamp();
        assert!(level.item_entity_mut(0).is_none());
        assert_eq!(level.parts().dropped.stamp(), stamp);
        assert_eq!(level.dropped()[1].pickup_delay, 0);
        // The refusal does not even borrow the parts: a
        // level whose `parts` is unimplemented (the defaults
        // never borrow it for this) still answers `None`.
        assert!(DefaultsOnly::default().item_entity_mut(0).is_none());
        // A real id beside the inert row is still found.
        level.item_entity_mut(20).expect("id 20 is dropped").pickup_delay = 9;
        assert_eq!(level.dropped()[0].pickup_delay, 9);
        // An id past `next_entity` (30, the last handed out)
        // was never handed out: it answers `None` without
        // scanning or touching the list, even when a corrupt
        // row carrying that future id sits in it — the old
        // scan handed that row back mutably to be stamped as
        // a real item, and walked the whole list for a
        // future id with no row at all.
        level.parts().dropped.push(dropped_item(31));
        let stamp = level.parts().dropped.stamp();
        assert!(level.item_entity_mut(31).is_none());
        assert!(level.item_entity_mut(u32::MAX).is_none());
        assert_eq!(level.parts().dropped.stamp(), stamp);
        assert_eq!(level.dropped()[2].pickup_delay, 0);
        // The boundary itself is a handed-out id: a row
        // carrying `next_entity` is still found, as the fox
        // pass's just-spawned thrown item is.
        level.parts().dropped.push(dropped_item(30));
        level.item_entity_mut(30).expect("id 30 is dropped").pickup_delay = 11;
        assert_eq!(level.dropped()[3].pickup_delay, 11);
        // The last row is checked first (the fox's
        // just-spawned thrown item sits there), but the check
        // is only a shortcut: an older row is still found
        // when the last row carries a different id, and the
        // shared check neither lends nor touches that last
        // row — its delay is exactly what the boundary hit
        // above left. The boundary hit itself is the
        // last-row case: 30 sat only in the last row, so a
        // fallback scan that excluded the last row without
        // the fast path would have missed it.
        level.item_entity_mut(20).expect("id 20 is dropped").pickup_delay = 13;
        assert_eq!(level.dropped()[0].pickup_delay, 13);
        assert_eq!(level.dropped()[3].pickup_delay, 11);
        // An absent id with a last row present is still a
        // shared miss: `None`, and the stamp does not move.
        let stamp = level.parts().dropped.stamp();
        assert!(level.item_entity_mut(25).is_none());
        assert_eq!(level.parts().dropped.stamp(), stamp);
        // An empty dropped list has no last row to check and
        // no rows to scan: `None`, stamp untouched, no
        // underflow taking the scan end.
        while !level.dropped().is_empty() {
            level.discard_item(0);
        }
        let stamp = level.parts().dropped.stamp();
        assert!(level.item_entity_mut(20).is_none());
        assert_eq!(level.parts().dropped.stamp(), stamp);
    }

    /// The allay `MobType` the `play_mob_sound` tests stand
    /// a mob of (single owner; the two tests shared a copy).
    fn allay_kind() -> std::sync::Arc<horizon_client::mobs::MobType> {
        use horizon_client::mobs::{Anim, Brain, MobType, Part, Species};
        use std::sync::Arc;
        Arc::new(MobType {
            shadow: None,
            id: "minecraft:allay".into(),
            species: Species::Allay,
            width: 0.35,
            height: 0.6,
            eye_height: 0.35,
            category: "misc".into(),
            max_health: 20.0,
            speed: 0.5,
            flying_speed: 0.4,
            attack_damage: 0.0,
            attack_knockback: 0.0,
            follow_range: 48.0,
            step_height: 0.6,
            armor: 0.0,
            armor_toughness: 0.0,
            knockback_resistance: 0.0,
            jump_strength: 0.42,
            attributes: Arc::default(),
            item_stack_limits: Arc::default(),
            attribute_bounds: Default::default(),
            gravity: 0.08,
            safe_fall_distance: 3.0,
            fall_damage_multiplier: 1.0,
            water_efficiency: 0.0,
            water_slowdown: 0.8,
            air_speed: 0.02,
            baby_scale: 0.5,
            head_rot_speed: 10.0,
            max_head_x_rot: 40.0,
            max_head_y_rot: 75.0,
            ambient_interval: 80,
            flags: Default::default(),
            model: Arc::new(Part {
                name: "root".into(),
                pose: [0.0; 9],
                polygons: Vec::new(),
                children: Vec::new(),
            }),
            layers: Default::default(),
            texture: String::new(),
            brain: Brain::Passive,
            anim: Anim::Humanoid { zombie_arms: false },
            sounds: ["entity.allay.ambient"; 3],
            sound_overrides: Default::default(),
            food: Arc::default(),
            tempt: Arc::default(),
            passenger_attachments: Vec::new(),
        })
    }

    #[test]
    fn play_mob_sound_plays_at_the_mob_position() {
        // The production callers are the allay throw and the fox
        // spit; the adapter does not override `play_mob_sound`,
        // so this default is what reaches `EntityEvent::Sound`
        // in `horizon_mob_loot_tick` -> `allays::tick_allays` /
        // `foxes::tick_foxes`.
        let kind = allay_kind();
        let mut level = DefaultsOnly {
            mobs: vec![Mob::new(1, kind, Vec3::new(10.0, 64.0, -3.0), 0.0)],
            ..Default::default()
        };
        level.play_mob_sound(0, "minecraft:entity.allay.item_thrown", 6, 1.0, 1.5, false);
        assert_eq!(level.sounds.len(), 1);
        let (event, at, volume, pitch) = &level.sounds[0];
        assert_eq!(event, "minecraft:entity.allay.item_thrown");
        // `entity.getX/Y/Z` of the allay standing at y=64:
        // the feet position, not the centre (64.3) of its
        // 0.6-high box, matching `Level.playSound(except,
        // entity, ...)` in Horizon.
        assert_eq!(at, [10.0, 64.0, -3.0]);
        assert_eq!((*volume, *pitch), (1.0, 1.5));
    }

    #[test]
    fn play_mob_sound_of_a_silent_mob_plays_nothing() {
        let kind = allay_kind();
        let mut mob = Mob::new(1, kind, Vec3::new(10.0, 64.0, -3.0), 0.0);
        mob.silent = true;
        let mut level = DefaultsOnly {
            mobs: vec![mob],
            ..Default::default()
        };
        // `Entity.isSilent`: Horizon binds the sound to
        // `SoundEntity::new(id, pos, mob.silent)`, so a silent
        // allay's throw is inaudible.
        level.play_mob_sound(0, "minecraft:entity.allay.item_thrown", 6, 1.0, 1.0, false);
        assert!(level.sounds.is_empty());
    }

    #[test]
    fn play_mob_sound_of_a_removed_mob_plays_nothing() {
        let kind = allay_kind();
        let mut mob = Mob::new(1, kind, Vec3::new(10.0, 64.0, -3.0), 0.0);
        mob.removed = true;
        let mut level = DefaultsOnly {
            mobs: vec![mob],
            ..Default::default()
        };
        // Removed rows stay in the mob list, and the allay
        // caller relocates by id after the spawn callback, so
        // a mob discarded by that callback is found again
        // here; its throw must not broadcast from an entity
        // no longer in the level.
        level.play_mob_sound(0, "minecraft:entity.allay.item_thrown", 6, 1.0, 1.0, false);
        assert!(level.sounds.is_empty());
        // The same mob back in the level sounds as before.
        level.mobs[0].removed = false;
        level.play_mob_sound(0, "minecraft:entity.allay.item_thrown", 6, 1.0, 1.0, false);
        assert_eq!(level.sounds.len(), 1);
    }

    #[test]
    fn play_mob_sound_of_a_dead_mob_plays_nothing() {
        let kind = allay_kind();
        let mut mob = Mob::new(1, kind, Vec3::new(10.0, 64.0, -3.0), 0.0);
        mob.health = 0.0;
        let mut level = DefaultsOnly {
            mobs: vec![mob],
            ..Default::default()
        };
        // Dead rows stay in the mob list until swept, and the
        // allay/fox callers gate `alive` only before the
        // `spawn_item*` callbacks, relocating by id alone
        // afterwards: a callback that kills the mob without
        // removing it must not leave its throw/spit sound
        // broadcasting from the corpse. NaN health is not
        // alive either (`Mob::alive` is `health > 0.0`).
        level.play_mob_sound(0, "minecraft:entity.allay.item_thrown", 6, 1.0, 1.0, false);
        level.mobs[0].health = f32::NAN;
        level.play_mob_sound(0, "minecraft:entity.allay.item_thrown", 6, 1.0, 1.0, false);
        assert!(level.sounds.is_empty());
        // The same mob alive again sounds as before.
        level.mobs[0].health = 20.0;
        level.play_mob_sound(0, "minecraft:entity.allay.item_thrown", 6, 1.0, 1.0, false);
        assert_eq!(level.sounds.len(), 1);
    }

    #[test]
    fn play_mob_sound_without_the_mob_plays_nothing() {
        let mut level = DefaultsOnly::default();
        // An index past the mob list (a mob removed mid-pass) must
        // not panic or emit a sound at a made-up position.
        level.play_mob_sound(0, "minecraft:entity.allay.item_thrown", 6, 1.0, 1.0, false);
        assert!(level.sounds.is_empty());
    }

    #[test]
    fn play_mob_sound_without_a_sound_name_plays_nothing() {
        // The adapter strips a `minecraft:` namespace before
        // broadcasting, so a bare namespace (or an empty /
        // whitespace event) would reach the wire as an empty
        // PlaySound name; the default refuses it here, while
        // the real namespaced and bare spellings still play.
        let mut level = DefaultsOnly {
            mobs: vec![Mob::new(
                1,
                allay_kind(),
                Vec3::new(10.0, 64.0, -3.0),
                0.0,
            )],
            ..Default::default()
        };
        for event in ["", "   ", "minecraft:", "minecraft:  "] {
            level.play_mob_sound(0, event, 6, 1.0, 1.0, false);
        }
        // A padded spelling is not a sound id either: the
        // adapter strips only the exact `minecraft:` prefix
        // and broadcasts the rest verbatim, so each of these
        // would reach the wire with its whitespace still in
        // the PlaySound name (the old emptiness-only trim
        // check let every one through). Internal whitespace
        // is the same corruption.
        for event in [
            " minecraft:entity.allay.item_thrown",
            "minecraft: entity.allay.item_thrown",
            "minecraft:entity.allay.item_thrown ",
            "entity.fox.spit\n",
            "entity fox spit",
        ] {
            level.play_mob_sound(0, event, 6, 1.0, 1.0, false);
        }
        // Whitespace is not the only corruption the verbatim
        // broadcast would carry: a control character, an
        // uppercase/non-ASCII letter, a namespace the exact
        // `minecraft:` strip does not remove (foreign,
        // doubled, or upper-case), a path slash, and an
        // empty dot segment are all names no client knows,
        // and the old whitespace-only check let every one
        // through.
        for event in [
            "entity.fox.spit\u{0}",
            "entity.fox.spit\u{7}",
            "Entity.Fox.Spit",
            "entity.fox.spit\u{e9}",
            "foo:entity.fox.spit",
            "minecraft:minecraft:entity.fox.spit",
            "MINECRAFT:entity.fox.spit",
            "entity/fox/spit",
            ".entity.fox.spit",
            "entity..fox.spit",
            "entity.fox.spit.",
            ".",
            "..",
            "..a",
            "a..",
            "minecraft:.entity.fox.spit",
        ] {
            level.play_mob_sound(0, event, 6, 1.0, 1.0, false);
        }
        // A broadcast name past 128 bytes is not a sound id
        // either: the adapter clones it into the event the
        // server broadcasts to the whole dimension, so an
        // unbounded name is unbounded packet bytes per
        // player (128 is the validated plugin
        // `world.play_sound` bound). The bound is on the
        // name after the namespace strip, as broadcast.
        let overlong = "a".repeat(129);
        level.play_mob_sound(0, &overlong, 6, 1.0, 1.0, false);
        level.play_mob_sound(
            0,
            &format!("minecraft:{overlong}"),
            6,
            1.0,
            1.0,
            false,
        );
        assert!(level.sounds.is_empty());
        level.play_mob_sound(0, "minecraft:entity.allay.item_thrown", 6, 1.0, 1.0, false);
        level.play_mob_sound(0, "entity.fox.spit", 6, 1.0, 1.0, false);
        // Digits, `_` and `-` are real id characters and
        // still play.
        level.play_mob_sound(0, "minecraft:entity.fox.spit_2-x", 6, 1.0, 1.0, false);
        // A digit/`-`/`_` segment between dots is a real
        // segment for the one-pass scan, not an empty one.
        level.play_mob_sound(0, "minecraft:a-b_c.d9", 6, 1.0, 1.0, false);
        // Exactly 128 broadcast bytes still plays, bare and
        // namespaced: the bound refuses only past it.
        let longest = "a".repeat(128);
        level.play_mob_sound(0, &longest, 6, 1.0, 1.0, false);
        level.play_mob_sound(
            0,
            &format!("minecraft:{longest}"),
            6,
            1.0,
            1.0,
            false,
        );
        assert_eq!(level.sounds.len(), 6);
    }

    #[test]
    fn play_mob_sound_with_nonfinite_or_nonpositive_values_plays_nothing() {
        // A corrupt mob position must not reach the Bedrock
        // positional sound broadcast as a NaN PlaySound packet.
        let mut level = DefaultsOnly {
            mobs: vec![Mob::new(
                1,
                allay_kind(),
                Vec3::new(f64::NAN, 64.0, -3.0),
                0.0,
            )],
            ..Default::default()
        };
        level.play_mob_sound(0, "minecraft:entity.allay.item_thrown", 6, 1.0, 1.0, false);
        assert!(level.sounds.is_empty());
        // Nor may a non-finite caller volume/pitch, even at a
        // finite position.
        level.mobs[0].position = Vec3::new(10.0, 64.0, -3.0);
        level.play_mob_sound(
            0,
            "minecraft:entity.allay.item_thrown",
            6,
            f32::INFINITY,
            1.0,
            false,
        );
        level.play_mob_sound(
            0,
            "minecraft:entity.allay.item_thrown",
            6,
            1.0,
            f32::NAN,
            false,
        );
        // The range gates carry no separate `is_finite`
        // check, so pin the other two non-finite spellings
        // they must refuse on comparisons alone: a NaN
        // volume (fails `<= 0.0` and `> 100.0` alike, so a
        // gate written as a refusal of out-of-range values
        // would wave it through) and a `-inf` pitch.
        level.play_mob_sound(
            0,
            "minecraft:entity.allay.item_thrown",
            6,
            f32::NAN,
            1.0,
            false,
        );
        level.play_mob_sound(
            0,
            "minecraft:entity.allay.item_thrown",
            6,
            1.0,
            f32::NEG_INFINITY,
            false,
        );
        // Nor a non-positive volume/pitch: inaudible or
        // invalid in the PlaySound packet, never a caller
        // value production passes (1.0 and a positive table).
        level.play_mob_sound(0, "minecraft:entity.allay.item_thrown", 6, 0.0, 1.0, false);
        level.play_mob_sound(0, "minecraft:entity.allay.item_thrown", 6, -1.0, 1.0, false);
        level.play_mob_sound(0, "minecraft:entity.allay.item_thrown", 6, 1.0, 0.0, false);
        level.play_mob_sound(0, "minecraft:entity.allay.item_thrown", 6, 1.0, -1.0, false);
        // Nor a huge-but-finite volume/pitch past the bounds
        // the validated plugin `world.play_sound` applies to
        // the same wire fields (100 / 10): the finite and
        // positive checks alone let every one of these
        // broadcast. Production passes volume 1.0 and a
        // pitch of at most 4.0, so nothing real is refused.
        level.play_mob_sound(0, "minecraft:entity.allay.item_thrown", 6, 101.0, 1.0, false);
        level.play_mob_sound(0, "minecraft:entity.allay.item_thrown", 6, 1.0e30, 1.0, false);
        level.play_mob_sound(0, "minecraft:entity.allay.item_thrown", 6, 1.0, 10.5, false);
        level.play_mob_sound(0, "minecraft:entity.allay.item_thrown", 6, 1.0, 1.0e30, false);
        assert!(level.sounds.is_empty());
        // Exactly at both bounds still plays: the gate
        // refuses only past them.
        level.play_mob_sound(0, "minecraft:entity.allay.item_thrown", 6, 100.0, 10.0, false);
        assert_eq!(level.sounds.len(), 1);
        assert_eq!((level.sounds[0].2, level.sounds[0].3), (100.0, 10.0));
    }

    #[test]
    fn play_mob_sound_beyond_the_soundpos_range_plays_nothing() {
        // The wire SoundPos is `pos * 8` as an `i32`
        // (`packets::play_sound_packet`), and the server
        // casts the position to `f32` before that packet
        // (`EntityEvent::Sound`), so the guard must bound
        // the `f32` value, not the `f64` mob position.
        // `268_435_440.0` is the last `f32`-exact coordinate
        // below the edge and still plays.
        let mut level = DefaultsOnly {
            mobs: vec![Mob::new(
                1,
                allay_kind(),
                Vec3::new(268_435_440.0, 64.0, -3.0),
                0.0,
            )],
            ..Default::default()
        };
        level.play_mob_sound(0, "minecraft:entity.allay.item_thrown", 6, 1.0, 1.0, false);
        assert_eq!(level.sounds.len(), 1);
        // Exact in `f32` and scaled exactly `i32::MIN`: plays.
        // A hair past it still rounds to that same `f32`, so
        // it encodes as `i32::MIN` too and plays, where the
        // old `f64` bound refused it.
        level.mobs[0].position = Vec3::new(-268_435_456.0, 64.0, -3.0);
        level.play_mob_sound(0, "minecraft:entity.allay.item_thrown", 6, 1.0, 1.0, false);
        level.mobs[0].position = Vec3::new(-268_435_456.2, 64.0, -3.0);
        level.play_mob_sound(0, "minecraft:entity.allay.item_thrown", 6, 1.0, 1.0, false);
        // The `f32`-domain range check's lower edge: the
        // midpoint `-268_435_472.0` between the last two
        // `f32`s below the edge rounds to even, onto
        // `-268_435_456.0` itself, so it encodes as
        // `i32::MIN` and plays — the old scaled-`f64` check
        // agreed, and the range form must not refuse it.
        level.mobs[0].position = Vec3::new(-268_435_472.0, 64.0, -3.0);
        level.play_mob_sound(0, "minecraft:entity.allay.item_thrown", 6, 1.0, 1.0, false);
        assert_eq!(level.sounds.len(), 4);
        // Inside the old `f64` bound, but each rounds up to
        // `268_435_456.0` as `f32`, whose scaled value `2^31`
        // saturates the packet's `i32` cast: nothing plays.
        // (`268_435_455.9` was previously asserted to play on
        // the mistaken premise that the `f64` scaled value
        // truncates to `i32::MAX` on the wire.)
        for x in [268_435_448.0, 268_435_455.0, 268_435_455.9, 268_435_456.0] {
            level.mobs[0].position = Vec3::new(x, 64.0, -3.0);
            level.play_mob_sound(0, "minecraft:entity.allay.item_thrown", 6, 1.0, 1.0, false);
        }
        // Past the negative edge in `f32` too, and far out on
        // another axis: nothing plays.
        level.mobs[0].position = Vec3::new(-268_435_488.0, 64.0, -3.0);
        level.play_mob_sound(0, "minecraft:entity.allay.item_thrown", 6, 1.0, 1.0, false);
        level.mobs[0].position = Vec3::new(10.0, -1.0e9, -3.0);
        level.play_mob_sound(0, "minecraft:entity.allay.item_thrown", 6, 1.0, 1.0, false);
        // A non-finite coordinate on another axis refuses
        // through the range alone (no `is_finite` gate):
        // `+inf` is not below the upper edge.
        level.mobs[0].position = Vec3::new(10.0, f64::INFINITY, -3.0);
        level.play_mob_sound(0, "minecraft:entity.allay.item_thrown", 6, 1.0, 1.0, false);
        assert_eq!(level.sounds.len(), 4);
    }

    #[test]
    fn play_mob_sound_fast_path_is_not_an_allowlist() {
        // Regression for the production-constant fast path:
        // both constants the allay/fox callers pass still
        // play, a near-miss spelling still takes the full
        // scan and is refused, and a generic valid id the
        // fast path does not name still plays.
        let mut level = DefaultsOnly {
            mobs: vec![Mob::new(
                1,
                allay_kind(),
                Vec3::new(10.0, 64.0, -3.0),
                0.0,
            )],
            ..Default::default()
        };
        level.play_mob_sound(0, "minecraft:entity.allay.item_thrown", 6, 1.0, 1.0, false);
        level.play_mob_sound(0, "minecraft:entity.fox.spit", 6, 1.0, 1.0, false);
        assert_eq!(level.sounds.len(), 2);
        for event in [
            "minecraft:entity.fox.spit.",
            "minecraft:entity.fox.spit ",
            "minecraft:entity.allay.item_thrown..",
        ] {
            level.play_mob_sound(0, event, 6, 1.0, 1.0, false);
        }
        assert_eq!(level.sounds.len(), 2);
        // Same-length near misses are not recognised by the
        // chunk comparison either: a wrong byte at the
        // first position, inside a chunk, or at the last
        // byte falls through to the generic scan, which
        // refuses each of these spellings (uppercase,
        // slash, space) — chunk equality must not widen
        // into a prefix or length-only acceptance.
        for event in [
            "Minecraft:entity.fox.spit",
            "minecraft:entity.fox/spit",
            "minecraft:entity.fox.spiT",
            "minecraft:entity.allay/item_thrown",
            "minecraft:entity.allay.item thrown",
            "minecraft:entity.allay.item_throwN",
        ] {
            level.play_mob_sound(0, event, 6, 1.0, 1.0, false);
        }
        assert_eq!(level.sounds.len(), 2);
        // And a same-length near miss that is a valid
        // generic id is not refused for missing the fast
        // path: it plays through the scan, recorded under
        // its own spelling.
        level.play_mob_sound(0, "minecraft:entity.fox.spix", 6, 1.0, 1.0, false);
        level.play_mob_sound(
            0,
            "minecraft:entity.allay.item_throwx",
            6,
            1.0,
            1.0,
            false,
        );
        assert_eq!(level.sounds.len(), 4);
        assert_eq!(level.sounds[2].0, "minecraft:entity.fox.spix");
        assert_eq!(level.sounds[3].0, "minecraft:entity.allay.item_throwx");
        level.play_mob_sound(0, "minecraft:entity.generic.sound", 6, 1.0, 1.0, false);
        assert_eq!(level.sounds.len(), 5);
    }

    #[test]
    fn play_mob_sound_known_constants_do_not_bypass_the_other_gates() {
        // Regression for recognising the production constants
        // before the other gates (the name fast path): it
        // must skip only the name validation, never the
        // volume/pitch, mob-state, or position gates. The
        // fox constant is the arm the older gate tests did
        // not exercise — they all used the allay constant.
        let mut mob = Mob::new(1, allay_kind(), Vec3::new(10.0, 64.0, -3.0), 0.0);
        mob.silent = true;
        let mut level = DefaultsOnly {
            mobs: vec![mob],
            ..Default::default()
        };
        for event in [
            "minecraft:entity.allay.item_thrown",
            "minecraft:entity.fox.spit",
        ] {
            level.play_mob_sound(0, event, 6, 1.0, 1.0, false);
        }
        level.mobs[0].silent = false;
        level.mobs[0].removed = true;
        level.play_mob_sound(0, "minecraft:entity.fox.spit", 6, 1.0, 1.0, false);
        level.mobs[0].removed = false;
        level.mobs[0].health = 0.0;
        level.play_mob_sound(0, "minecraft:entity.fox.spit", 6, 1.0, 1.0, false);
        level.mobs[0].health = 20.0;
        // Bad volume/pitch and a missing mob refuse both
        // constants too.
        level.play_mob_sound(0, "minecraft:entity.fox.spit", 6, f32::NAN, 1.0, false);
        level.play_mob_sound(
            0,
            "minecraft:entity.allay.item_thrown",
            6,
            1.0,
            f32::INFINITY,
            false,
        );
        level.play_mob_sound(1, "minecraft:entity.fox.spit", 6, 1.0, 1.0, false);
        // So does a position past the SoundPos range.
        level.mobs[0].position = Vec3::new(268_435_456.0, 64.0, -3.0);
        level.play_mob_sound(0, "minecraft:entity.fox.spit", 6, 1.0, 1.0, false);
        assert!(level.sounds.is_empty());
        // The same constants at a valid mob still play.
        level.mobs[0].position = Vec3::new(10.0, 64.0, -3.0);
        level.play_mob_sound(0, "minecraft:entity.allay.item_thrown", 6, 1.0, 1.0, false);
        level.play_mob_sound(0, "minecraft:entity.fox.spit", 6, 1.0, 1.0, false);
        assert_eq!(level.sounds.len(), 2);
    }

    #[test]
    fn play_mob_sound_name_scan_classifies_every_ascii_byte() {
        // The generic-name scan reads segment membership
        // from a const table; pin every ASCII byte's class
        // so a table-construction slip (a dropped range
        // end, a stray entry) cannot silently widen or
        // narrow the ids that reach the wire. `a{c}b` plays
        // exactly when `c` is a segment character or the
        // dot between two segments.
        let mut level = DefaultsOnly {
            mobs: vec![Mob::new(
                1,
                allay_kind(),
                Vec3::new(10.0, 64.0, -3.0),
                0.0,
            )],
            ..Default::default()
        };
        for b in 0u8..=127 {
            let event = format!("a{}b", b as char);
            level.play_mob_sound(0, &event, 6, 1.0, 1.0, false);
            let plays = b.is_ascii_lowercase()
                || b.is_ascii_digit()
                || matches!(b, b'_' | b'-' | b'.');
            assert_eq!(level.sounds.len(), usize::from(plays), "byte {b:#04x}");
            level.sounds.clear();
        }
    }
}
