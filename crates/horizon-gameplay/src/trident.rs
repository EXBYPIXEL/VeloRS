//! `ThrownTrident` (arrow flight with 0.99 water inertia, the reversed bounce off a hit, sticking,
//! Loyalty's return to the owner) and the pure rules around it: the Breeze deflection and the segment test.
//!
//! Bedrock status (live slice, not a PASS claim): [`BedrockTrident`] is the
//! single owner of the Bedrock thrown trident's loyalty / stuck / shake /
//! return / deflection state. `src/entities.rs` `Projectile::new`
//! carries it on every `minecraft:thrown_trident`, `tick_one_projectile`
//! flies it with [`BedrockTrident::flight_velocity`] (0.99 drag, 0.05
//! gravity, move-then-drag as `remote_tick`), sticks it on a block hit
//! ([`BedrockTrident::stick`], no more instant item drop), counts the
//! stuck ticks ([`BedrockTrident::tick_stuck`]; a Bedrock thrown
//! trident never despawns — the 1200-life despawn is Java's
//! `tick_despawn` rule, kept only in the Horizon body below),
//! pulls a Loyalty trident back to its owner
//! ([`BedrockTrident::return_tick`], loyalty level set by the player
//! throw site in `src/server.rs` from the held stack), deflects it off a
//! breeze at half speed ([`BedrockTrident::breeze_deflect_velocity`],
//! once per breeze, owner kept for the Loyalty return), bounces a
//! Loyalty trident off an entity hit
//! ([`BedrockTrident::hit_entity_velocity`]), deals Impaling's
//! Bedrock wet-target bonus on that hit (any mob or player in
//! contact with water or rain; the aquatic-mob list is Java's rule,
//! and Bedrock rounds the bonus down to a whole number)
//! ([`BedrockTrident::hit_damage`], level set by the player throw
//! site from the held stack like Loyalty, wet verdict supplied by
//! the hit caller), strikes Channeling
//! lightning on an entity hit in a thunderstorm under open sky
//! ([`BedrockTrident::channeling_strikes`], level set by the player
//! throw site from the held stack like Loyalty; the caller spawns
//! the `lightning_bolt` + thunder sound), releases a stuck trident
//! whose block was removed ([`BedrockTrident::should_fall`] +
//! [`BedrockTrident::start_falling_velocity`]), and
//! swept-tests entity hits with the `segment_box` slab core.
//! The local duplicates deleted in the same change: the generic
//! 0.03-gravity/age-1200 projectile path for tridents, the instant
//! drop-and-remove block/entity hit, the full-speed breeze reversal for
//! tridents, the 8.0 damage literals in the hit arm (now
//! [`BedrockTrident::THROW_DAMAGE`]), the dead local
//! `impaling_bonus` helper in `src/items.rs` (the water/rain rule is
//! Bedrock's and is owned here; an aquatic-mob list briefly replaced
//! it and was deleted as the wrong edition's rule), and the
//! dead local `channeling_allowed` helper in `src/items.rs` (the
//! thunderstorm/sky rule is owned here). One local duplicate still
//! remains outside this file (integrator-owned, not deleted here):
//! dead `loyalty_return_ticks` in `src/items.rs` (test-only caller;
//! production Loyalty return is `return_tick`/`loyalty_pull` here).
//! No caller outside this file names the Horizon `ThrownTrident`
//! body (grep of `src/` + `crates/`); production reaches only
//! the `segment_box` slab core, through
//! [`BedrockTrident::swept_hit`] —
//! [`BedrockTrident::return_tick`] inlines `loyalty_pull`'s math
//! instead of building a whole `ThrownTrident` (item stack, sound
//! string, random) on every return tick, and the rest of that
//! body is tests-only. It, its members, the free helpers, and the
//! `BedrockTrident` fields/constants only this module reads are
//! therefore private (compile-enforced); every remaining `pub`
//! item (`BedrockTrident` + its five public fields + `StuckOutcome`
//! + `THROW_DAMAGE` + the fifteen methods below) has a verified
//! production caller in `src/entities.rs` or `src/server.rs`, so
//! none is demotable without breaking that caller.
//! Remaining gaps, not claimed: the
//! full `ThrownTrident` entity body (NBT persistence, honey slide,
//! piston release, enchantment-registry loyalty
//! read) has no Bedrock owner; dispenser/drowned tridents carry loyalty,
//! impaling and channeling 0 (dispenser stack enchantments are not read, and a
//! drowned's held stack is not read either); melee Impaling is not
//! routed through here; pickup is approximated
//! by an item spawn at the player; the fall check watches the stuck
//! cell only (no partial-shape / neighbouring-shape test); not
//! phone-proven.
use horizon_client::arrows::{Pickup, back_off};
use horizon_client::{items::ItemStack, projectiles::ProjectileWorld};
use horizon_core::{
    geometry::{Aabb, Vec3},
    random::{EntityRandom, RandomSource},
};

// Tests-only Horizon body beyond `remote`/`loyalty_pull` (see header):
// fields are set by constructors/loaders but most are read only in tests.
#[allow(dead_code)]
struct ThrownTrident {
    /// Entity-owned registration metadata; content clones are detached.
    attachment_lifetime: horizon_mod_runtime::attachments::AttachmentLifetime,
    /// When it joined its list (`horizon_client::join_seq`); set by the list.
    join: horizon_client::join_seq::JoinSeq,
    /// The entity id a server tracks it by (0 until it is tracked).
    id: u32,
    stack: ItemStack,
    position: Vec3,
    previous: Vec3,
    velocity: Vec3,
    needs_sync: bool,
    yaw: f32,
    pitch: f32,
    in_ground: bool,
    /// `AbstractArrow.inGroundTime`: the ticks it has been stuck, from 0 on
    /// load; past 4, Loyalty calls the trident back.
    in_ground_time: i32,
    /// `AbstractArrow.life`, the saved despawn count: kept apart from
    /// `in_ground_time`, as loaded (negative too).
    life: i32,
    /// `AbstractArrow.shakeTime`: seven ticks after sticking, no pickup.
    shake: i32,
    dealt_damage: bool,
    /// `AbstractArrow.isCritArrow`: a summoned critical trident trails crit
    /// particles in flight; sticking in a block clears it.
    critical: bool,
    loyalty: u32,
    no_physics: bool,
    returning: u32,
    pickup: Pickup,
    left_owner: bool,
    has_been_shot: bool,
    /// `Projectile.canBreak`: the decoded adventure-mode break predicate,
    /// taken from the thrown stack's `can_break` component at spawn.
    can_break: Option<horizon_core::nbt::Tag>,
    owner_uuid: Option<[i32; 4]>,
    /// `Entity.isNoGravity`: `AbstractArrow.applyGravity` then skips the pull.
    no_gravity: bool,
    /// `Entity.onGround`: moved by `setPos`, it keeps the one it was loaded with.
    on_ground: bool,
    /// `Entity.remainingFireTicks`; on clients, the synchronized on-fire flag.
    fire_ticks: i32,
    random: EntityRandom,
    /// `Entity.fallDistance`: kept as loaded; water resets it.
    fall_distance: f64,
    /// `AbstractArrow.soundEvent`: the trident's own until it first hits a block.
    sound_event: String,
    /// Water membership from the preceding `baseTick` (not updated while stuck).
    was_touching_water: bool,
    /// `Entity.random`, used for the extinguishing sound and a breeze's turn.
    /// `AbstractArrow.lastState`: the block it stuck in; not saved.
    last_state: Option<horizon_world::registry::BlockStateId>,
    /// `Projectile.lastDeflectedBy`: the breeze that already turned this trident.
    deflected_by: Option<u32>,
    /// `Entity.firstTick`: cleared by `baseTick`, which a stuck trident never reaches.
    first_tick: bool,
    /// A mod canceled its block hit and it stands inside that shape: it flies
    /// on until it has left it.
    canceled_impact_inside: bool,
    /// `Entity.tickCount`: `ProjectileUtil.computeMargin` grows with it.
    age: u32,
    /// The entity id a server sent as its owner (the one Loyalty returns it to).
    owner: u32,
    /// The guest that threw it (`Projectile.getOwner`); `None` for the host.
    guest: Option<u32>,
}
#[allow(dead_code)] // tests-only methods beyond `remote`/`loyalty_pull`; see header
impl ThrownTrident {
    /// A trident loaded from its NBT (`AbstractArrow.readAdditionalSaveData`).
    fn from_nbt(
        n: horizon_client::entity_nbt::TridentNbt,
        tag: &horizon_core::nbt::Tag,
        registry: &horizon_world::registry::BlockRegistry,
    ) -> Self {
        let mut t = Self::remote(0, n.position, n.yaw, n.pitch);
        t.load_nbt(n, tag, registry);
        t
    }
    /// `ThrownTrident.readAdditionalSaveData` on a new or resident entity;
    /// `/data` keeps its runtime identity, random and tick count.
    fn load_nbt(
        &mut self,
        n: horizon_client::entity_nbt::TridentNbt,
        tag: &horizon_core::nbt::Tag,
        registry: &horizon_world::registry::BlockRegistry,
    ) {
        // `inBlockState` (`BlockState.CODEC`) is `lastState`; absent or
        // unreadable reads as null.
        self.last_state = tag
            .get("inBlockState")
            .and_then(|s| horizon_client::entity_nbt::state_from_nbt(registry, s));
        self.position = n.position;
        self.previous = n.position;
        self.yaw = n.yaw;
        self.pitch = n.pitch;
        // Callers with the enchantment registry replace this with
        // `read_loyalty`, as `readAdditionalSaveData` reads it from the item.
        self.loyalty = n.item.enchantment_level("minecraft:loyalty").min(127);
        self.stack = n.item;
        self.velocity = n.motion;
        self.in_ground = n.in_ground;
        self.life = n.life;
        self.in_ground_time = 0;
        self.shake = n.shake;
        self.dealt_damage = n.dealt_damage;
        self.critical = n.critical;
        self.pickup = n.pickup;
        self.left_owner = n.left_owner;
        self.has_been_shot = n.has_been_shot;
        self.can_break = n.can_break;
        self.owner_uuid = n.owner;
        // The loaded `Owner` replaces the live owner, so neither the stale
        // tracked-owner id Loyalty returned to nor its guest attribution
        // may survive a `/data` load naming a different (or no) owner.
        self.owner = 0;
        self.guest = None;
        self.no_gravity = n.no_gravity;
        self.on_ground = n.on_ground;
        self.fire_ticks = n.fire_ticks;
        self.fall_distance = n.fall_distance;
        self.sound_event = n.sound_event;
    }
    /// `AbstractArrow.addAdditionalSaveData` + `DealtDamage`.
    #[cfg(any(test, feature = "test-support"))]
    fn to_nbt(
        &self,
        uuid: [i32; 4],
        registry: &horizon_world::registry::BlockRegistry,
        raw: Option<&horizon_core::nbt::Tag>,
    ) -> horizon_core::nbt::Tag {
        let mut tag = horizon_client::entity_nbt::trident_to_nbt(
            &horizon_client::entity_nbt::TridentSave {
                position: self.position,
                motion: self.velocity,
                yaw: self.yaw,
                pitch: self.pitch,
                in_ground: self.in_ground,
                life: self.life,
                shake: self.shake,
                dealt_damage: self.dealt_damage,
                critical: self.critical,
                pickup: self.pickup,
                left_owner: self.left_owner,
                has_been_shot: self.has_been_shot,
                can_break: self.can_break.as_ref(),
                owner: self.owner_uuid,
                no_gravity: self.no_gravity,
                on_ground: self.on_ground,
                fire_ticks: self.fire_ticks,
                fall_distance: self.fall_distance,
                sound_event: &self.sound_event,
                item: &self.stack,
            },
            uuid,
            raw,
        );
        // `AbstractArrow.addAdditionalSaveData`: `storeNullable("inBlockState")`,
        // never a stale value from the loaded compound.
        if let horizon_core::nbt::Tag::Compound(map) = &mut tag {
            map.remove(&"inBlockState".into());
            if let Some(state) = self.last_state {
                map.insert(
                    "inBlockState".into(),
                    horizon_client::entity_nbt::state_to_nbt(registry, state),
                );
            }
        }
        tag
    }
    /// A trident a server sent (`handleAddEntity`): placed and moved by it.
    fn remote(id: u32, position: Vec3, yaw: f32, pitch: f32) -> Self {
        Self {
            attachment_lifetime: Default::default(),
            join: Default::default(),
            id,
            stack: ItemStack::new("minecraft:trident", 1),
            position,
            previous: position,
            velocity: Vec3::ZERO,
            needs_sync: false,
            yaw,
            pitch,
            in_ground: false,
            in_ground_time: 0,
            life: 0,
            shake: 0,
            dealt_damage: false,
            critical: false,
            loyalty: 0,
            no_physics: false,
            returning: 0,
            pickup: Pickup::Disallowed,
            left_owner: false,
            has_been_shot: false,
            can_break: None,
            owner_uuid: None,
            no_gravity: false,
            on_ground: false,
            fire_ticks: 0,
            fall_distance: 0.0,
            sound_event: horizon_client::entity_nbt::TRIDENT_HIT_GROUND.to_owned(),
            was_touching_water: false,
            age: 0,
            owner: 0,
            guest: None,
            random: horizon_client::projectiles::unique_random(position),
            deflected_by: None,
            first_tick: true,
            canceled_impact_inside: false,
            last_state: None,
        }
    }
    /// The check that opens `AbstractArrow.tick`, with `inside` its answer: a
    /// position inside the block's collision shape stops the trident.
    /// `setInGround(true)` starts the shake (`onSyncedDataUpdated`), except on
    /// the first tick or over a shake still running.
    fn settle_inside_block(&mut self, inside: bool) {
        if inside && !self.canceled_impact_inside {
            self.velocity = Vec3::ZERO;
            if !self.in_ground && !self.first_tick && self.shake <= 0 {
                self.shake = 7;
            }
            self.in_ground = true;
            // `AbstractArrow.onHitBlock`: `setCritArrow(false)`.
            self.critical = false;
        }
        self.canceled_impact_inside &= inside;
    }
    /// `Entity.noPhysics`, with the synced flag a client reads
    /// (`AbstractArrow`'s entity-data flags, bit 1): the tracker sends them
    /// again on the next tick.
    fn set_no_physics(&mut self, no_physics: bool) {
        self.no_physics = no_physics;
        self.needs_sync = true;
    }
    /// `Entity.move(PISTON)`: the position only; `release_after_piston` follows
    /// (`AbstractArrow.move`).
    fn move_by_piston(&mut self, movement: Vec3) {
        self.position = self.position.add_vector(movement);
        self.needs_sync = true;
    }
    fn piston_release_bounds(&self) -> Option<Aabb> {
        if !self.in_ground || self.no_physics {
            return None;
        }
        Some(Aabb::new(self.position, self.position).inflate(Vec3::new(0.06, 0.06, 0.06)))
    }
    fn release_after_piston(&mut self, no_block_collision: bool) {
        if self.in_ground && !self.no_physics && no_block_collision {
            self.start_falling();
        }
    }
    /// A slime block's bounce: the velocity only; the piston's move after it
    /// releases a stuck trident (`AbstractArrow.move`).
    fn piston_slime_bounce(&mut self, movement: horizon_core::geometry::Direction) {
        self.velocity = horizon_world::piston_push::bounce_velocity(movement, self.velocity);
        self.needs_sync = true;
    }
    /// `AbstractArrow.onHitBlock`: plays `getHitGroundSoundEvent()`, then
    /// `setSoundEvent(SoundEvents.ARROW_HIT)` for every later hit and the save.
    fn hit_ground_sound(&mut self) -> String {
        std::mem::replace(
            &mut self.sound_event,
            "minecraft:entity.arrow.hit".to_owned(),
        )
    }
    /// [`Self::hit_ground_sound`] for a caller that discards the played
    /// sound (`remote_tick` has no sound channel): once the sound is
    /// already spent, replacing it would allocate an identical `String`
    /// and drop the old one on every later block hit, so keep the
    /// existing allocation. The stored value ends up the same either way.
    fn spend_hit_ground_sound(&mut self) {
        if self.sound_event != "minecraft:entity.arrow.hit" {
            self.sound_event = "minecraft:entity.arrow.hit".to_owned();
        }
    }
    /// `AbstractArrow.tick` in flight, before it moves: the rotation turns a
    /// fifth of the way (`Projectile.lerpRotation`) toward the movement the
    /// tick starts with, which faces back while it flies without physics.
    fn turn_towards_movement(&mut self) {
        use horizon_core::geometry::trig::atan2_degrees;
        let m = self.velocity;
        let y_rot = if self.no_physics {
            atan2_degrees(-m.x, -m.z)
        } else {
            atan2_degrees(m.x, m.z)
        };
        let x_rot = atan2_degrees(m.y, m.horizontal_distance());
        self.pitch = horizon_client::arrows::lerp_rotation(self.pitch, x_rot);
        self.yaw = horizon_client::arrows::lerp_rotation(self.yaw, y_rot);
    }
    /// `AbstractArrow.shouldFall`: stuck, and nothing solid within 0.06 of it.
    fn should_fall(&self, scene: &horizon_client::arrows::ArrowScene<'_, '_>) -> bool {
        let at = self.position;
        self.in_ground
            && scene.no_block_collision(Aabb::new(at, at).inflate(Vec3::new(0.06, 0.06, 0.06)))
    }
    /// `ThrownTrident.tickDespawn`: a Loyalty trident that can be picked up never
    /// counts; any other adds one to `life` (`AbstractArrow.tickDespawn`) and
    /// is discarded at 1200. True when it is discarded.
    fn tick_despawn(&mut self) -> bool {
        if self.loyalty > 0 && self.pickup == Pickup::Allowed {
            return false;
        }
        self.life = self.life.saturating_add(1);
        self.life >= 1200
    }
    /// `AbstractArrow.startFalling`: unstick, scaling the velocity by three
    /// draws of `nextFloat() * 0.2F` in x, y, z order.
    fn start_falling(&mut self) {
        self.in_ground = false;
        let v = self.velocity;
        let x = f64::from(self.random.next_float() * 0.2);
        let y = f64::from(self.random.next_float() * 0.2);
        let z = f64::from(self.random.next_float() * 0.2);
        self.velocity = Vec3::new(v.x * x, v.y * y, v.z * z);
        // `this.life = 0`; and a LAN client hears of it.
        self.life = 0;
        self.in_ground_time = 0;
        self.needs_sync = true;
    }
    /// `ThrownTrident.getLoyaltyFromItem` of its item, as its constructor and
    /// `readAdditionalSaveData` set the synced loyalty.
    fn read_loyalty(
        &mut self,
        enchantments: &horizon_client::enchant::Enchantments,
        random: &mut horizon_core::random::LegacyRandom,
    ) {
        self.loyalty = loyalty_from_item(
            enchantments,
            &self.stack,
            Some([self.position.x, self.position.y, self.position.z]),
            random,
        );
    }
    /// `ThrownTrident.tick`'s Loyalty return: pulled up and towards the
    /// owner's eye.
    fn loyalty_pull(&mut self, owner_eye: Vec3) {
        let v = Vec3::new(
            owner_eye.x - self.position.x,
            owner_eye.y - self.position.y,
            owner_eye.z - self.position.z,
        );
        self.position.y += v.y * 0.015 * f64::from(self.loyalty);
        let len = (v.x * v.x + v.y * v.y + v.z * v.z).sqrt().max(1e-9);
        let accel = 0.05 * f64::from(self.loyalty);
        self.velocity = Vec3::new(
            self.velocity.x * 0.95 + v.x / len * accel,
            self.velocity.y * 0.95 + v.y / len * accel,
            self.velocity.z * 0.95 + v.z / len * accel,
        );
    }
    /// `applyEffectsFromBlocks`' honey (`HoneyBlock.entityInside`) along a
    /// move: the cells the box at its end (deflated by 1e-5F) swept through.
    /// `isAffectedByBlocks` is false without physics (a Loyalty return).
    fn slide_beside_honey(&mut self, w: &impl ProjectileWorld, from: Vec3, to: Vec3) {
        if self.no_physics {
            return;
        }
        let eps = f64::from(1.0e-5_f32);
        let bounds = Aabb::new(
            Vec3::new(to.x - HALF, to.y, to.z - HALF),
            Vec3::new(to.x + HALF, to.y + 2.0 * HALF, to.z + HALF),
        )
        .deflate(Vec3::new(eps, eps, eps));
        for p in horizon_client::projectiles::swept_cells(from, to, bounds) {
            let cell = [p.x, p.y, p.z];
            if w.honey(cell)
                && let Some(v) = horizon_client::projectiles::honey_slide(
                    self.velocity,
                    to,
                    self.on_ground,
                    2.0 * HALF,
                    cell,
                )
            {
                self.velocity = v;
                // `doSlideMovement` ends with `resetFallDistance`.
                self.fall_distance = 0.0;
            }
        }
    }
    /// `ThrownTrident.tick` on a server's client: it flies on by itself
    /// between the server's updates (`AbstractArrow.tick`: gravity and drag,
    /// a block holds it), and Loyalty pulls it back to its owner; only the
    /// server decides what it hits. True when the return discards it: a
    /// non-player owner's trident goes within `getBbWidth() + 1.0` of the
    /// owner's eye, where a player's is picked up instead.
    fn remote_tick(&mut self, w: &impl ProjectileWorld, owner: Option<ReturnOwner>) -> bool {
        self.previous = self.position;
        // `Entity.tickCount` counts every tick the level ticks it, stuck
        // or flying; `ProjectileUtil.computeMargin` grows with it, so it
        // must not stay at the 0 a fresh or loaded trident starts with.
        self.age = self.age.saturating_add(1);
        if self.in_ground_time > 4 {
            self.dealt_damage = true;
        }
        if self.loyalty > 0
            && (self.dealt_damage || self.no_physics)
            && let Some(owner) = owner
        {
            if let Some(width) = owner.width
                && self.position.distance(owner.eye) < width + 1.0
            {
                return true;
            }
            self.no_physics = true;
            self.in_ground = false;
            self.loyalty_pull(owner.eye);
            // `ThrownTrident.tick` on a client: `yOld = getY()` right after
            // the Loyalty lift, so interpolation does not lag the lift by a
            // tick; x/z keep the tick-start previous position.
            self.previous.y = self.position.y;
        }
        // AbstractArrow.tick opens here, before its `--shakeTime`.
        self.settle_inside_block(!self.no_physics && w.inside_collision(self.position));
        self.shake -= i32::from(self.shake > 0);
        // AbstractArrow.tick releases a changed block only on the server;
        // clients release from the non-SELF move after a piston push.
        if self.in_ground && !self.no_physics {
            self.in_ground_time = self.in_ground_time.saturating_add(1);
            return false;
        }
        self.in_ground_time = 0;
        // A flight reaches `Entity.baseTick`, even one that hits a block below.
        self.first_tick = false;
        // The same turn as the host's tick: a fifth of the way, `Mth.atan2`.
        self.turn_towards_movement();
        let m = self.velocity;
        let to = self.position.add_vector(m);
        let (hit, border) = if self.no_physics {
            (None, false)
        } else {
            w.clip_with_border_flag(self.position, to)
        };
        // `stepMoveAndHit` applies the block effects up to the hit before it.
        let reached = hit.map_or(to, |(at, _, _)| at);
        self.slide_beside_honey(w, self.position, reached);
        match hit {
            // `hitTargetOrDeflectSelf` on the world border: a client's
            // `deflect` turns nothing and `onHit` doesn't run, so it only
            // stops on the border and flies on.
            Some((at, _, _)) if border => self.position = at,
            Some((at, _, _)) => {
                // AbstractArrow.onHitBlock's back-off, as the server's tick does it.
                self.position = back_off(at, self.velocity);
                self.velocity = Vec3::ZERO;
                self.in_ground = true;
                self.shake = 7;
                self.critical = false;
                // `onHitBlock` also replaces the hit-ground sound with
                // `entity.arrow.hit` for every later hit and the save;
                // without this a trident that sticks in `remote_tick`
                // keeps (and re-saves) its own first-hit sound forever.
                // The played sound itself is the caller's channel, which
                // `remote_tick` does not have, so only the state moves.
                self.spend_hit_ground_sound();
                return false;
            }
            None => self.position = to,
        }
        // A trident's water inertia (0.99) equals the air drag, a float in
        // vanilla, as the server's tick has it.
        self.velocity = self.velocity.scale(f64::from(0.99f32));
        if !self.no_physics && !self.no_gravity {
            self.velocity.y -= 0.05;
        }
        false
    }
}
/// The owner Loyalty pulls a client-side trident to: its eye position, and
/// its bounding-box width when it is not a player (`None` for a player,
/// whose return ends in a pickup, not the discard).
#[derive(Clone, Copy, Debug)]
#[allow(dead_code)] // only the tests-only `remote_tick` reads it
struct ReturnOwner {
    eye: Vec3,
    width: Option<f64>,
}
/// `EnchantmentHelper.getTridentReturnToOwnerAcceleration`: the stack's
/// `minecraft:trident_return_acceleration` effects from 0, cut to an int
/// (`MutableFloat.intValue()`, truncating like `as i32`, NaN to 0), at least
/// 0 — with no upper clamp, which is `getLoyaltyFromItem`'s alone.
#[allow(dead_code)] // tests-only Horizon helper; see header
fn trident_return_acceleration(
    enchantments: &horizon_client::enchant::Enchantments,
    stack: &ItemStack,
    origin: Option<[f64; 3]>,
    random: &mut horizon_core::random::LegacyRandom,
) -> i32 {
    // `Enchantment.entityContext(trident, trident.position())`: the trident
    // is `this`, and ORIGIN is its position.
    let ctx = horizon_client::enchant::EffectContext {
        this: Some("minecraft:trident"),
        origin,
        ..Default::default()
    };
    let acceleration = enchantments.modify_value(
        Some(stack),
        "minecraft:trident_return_acceleration",
        &ctx,
        random,
        0.0,
    );
    (acceleration as i32).max(0)
}
/// `ThrownTrident.getLoyaltyFromItem`: the acceleration clamped to the
/// synced byte's 0..=127. On a client level vanilla reads 0; Horizon's
/// loyalty is only ever read on the server side, as its callers stand.
#[allow(dead_code)] // tests-only Horizon helper; see header
fn loyalty_from_item(
    enchantments: &horizon_client::enchant::Enchantments,
    stack: &ItemStack,
    origin: Option<[f64; 3]>,
    random: &mut horizon_core::random::LegacyRandom,
) -> u32 {
    trident_return_acceleration(enchantments, stack, origin, random).clamp(0, 127) as u32
}
const HALF: f64 = 0.25;
/// `Breeze.PROJECTILE_DEFLECTION`: `ProjectileDeflection.REVERSE` at power
/// `(1, 1, 1)`. Each axis is multiplied by `-0.5`, the yaw turns by
/// `170 + nextFloat * 20`, and `needsSync` sends that at once. A trident is
/// no `AbstractHurtingProjectile`, so `onDeflection` has no power to halve.
/// `Projectile.deflect` records the deflector in `lastDeflectedBy`, which
/// is what stops the same breeze turning this trident a second time.
#[allow(dead_code)] // tests-only Horizon helper; see header
fn breeze_deflect(t: &mut ThrownTrident, deflector: u32, jitter: f32) {
    t.velocity = Vec3::new(
        t.velocity.x * -0.5,
        t.velocity.y * -0.5,
        t.velocity.z * -0.5,
    );
    t.yaw += 170.0 + jitter * 20.0;
    t.deflected_by = Some(deflector);
    t.needs_sync = true;
}
/// The world border's branch of `Projectile.hitTargetOrDeflectSelf`
/// (`AbstractArrow.shouldBounceOnWorldBorder`): `deflect(REVERSE, null,
/// owner, false, 0.2)`, one draw from its random, and no `onHit`, so it
/// neither sticks nor sounds. Loyalty still calls it back from the inside.
#[allow(dead_code)] // tests-only Horizon helper; see header
fn border_bounce(t: &mut ThrownTrident) {
    let (velocity, rotation) =
        horizon_client::projectiles::border_bounce(t.velocity, &mut t.random);
    t.velocity = velocity;
    t.yaw += rotation;
    // The deflector is null, so `lastDeflectedBy` clears with it: a breeze
    // that turned this trident before the border may turn it again after.
    t.deflected_by = None;
    t.needs_sync = true;
}
/// The entry distance of a segment into a box, if it crosses it.
/// The production swept entity-hit test
/// (`BedrockTrident::swept_hit`, driven by `tick_one_projectile`)
/// reaches the same slab core through its own endpoint reject;
/// this `Vec3`/`Aabb` form is the tests' entry to it.
#[allow(dead_code)] // tests-only entry; production calls the slab core
fn segment_box(from: Vec3, d: Vec3, b: Aabb) -> Option<f64> {
    let (lo, hi) = (b.min_position(), b.max_position());
    segment_box_arrays(
        [from.x, from.y, from.z],
        [d.x, d.y, d.z],
        [lo.x, lo.y, lo.z],
        [hi.x, hi.y, hi.z],
    )
}

/// [`segment_box`] on raw arrays: `lo`/`hi` must be the box's
/// ordered faces (as `Aabb::new`'s sorting would leave them).
/// [`BedrockTrident::swept_hit`] does not come through here: it
/// holds the move's real endpoint, so it rejects on that and
/// calls [`segment_box_slab`] directly — reconstructing the end
/// as `o + d` from a `to - from` step rounds, and an endpoint
/// exactly on a face could rebuild a hair short of it and be
/// rejected as a miss (from -0.82 to 1.0 rebuilds as
/// 0.9999999999999999, short of a face at 1.0).
#[allow(dead_code)] // tests-only entry via `segment_box`; see above
fn segment_box_arrays(o: [f64; 3], d: [f64; 3], lo: [f64; 3], hi: [f64; 3]) -> Option<f64> {
    // Cheap reject first, before the finite checks and the slab
    // divisions: almost all boxes are nowhere near this tick's
    // short move, so they should not pay twelve `is_finite`
    // checks (let alone six divisions) to miss. Touching still
    // counts (strict comparisons keep an endpoint exactly on a
    // face), and an infinite or overflowing step end still bounds
    // the segment correctly on the origin side, so the
    // far-endpoint entries below are kept. Running it ahead of
    // the finite checks changes no verdict: it only ever returns
    // `None`, and every input it can reject with a non-finite
    // component (a NaN/infinite box face the segment sits wholly
    // past) is a miss under those checks too. The comparisons are
    // spelled out instead of `o.max(end) < lo || o.min(end) > hi`:
    // `f64::max`/`min` pay their NaN-propagation fixups on every
    // axis of every far box, where four plain comparisons settle
    // it. A NaN step, origin or face makes the spelled-out
    // comparisons false and falls through to the slab core, which
    // misses it there all the same.
    for a in 0..3 {
        let end = o[a] + d[a];
        if (o[a] < lo[a] && end < lo[a]) || (o[a] > hi[a] && end > hi[a]) {
            return None;
        }
    }
    segment_box_slab(o, d, lo, hi)
}

/// The slab core of [`segment_box_arrays`], for a caller that has
/// already cheap-rejected on the segment's real endpoints
/// ([`BedrockTrident::swept_hit`]): `lo`/`hi` are the box's
/// ordered faces.
fn segment_box_slab(o: [f64; 3], d: [f64; 3], lo: [f64; 3], hi: [f64; 3]) -> Option<f64> {
    // A non-finite origin or box, or a NaN step, crosses nothing; without
    // this the NaN slab bounds below are swallowed by `f64::max`/`min`
    // and a bogus entry at 0 is reported. An infinite step is different:
    // it crosses a finite box ahead of the origin only at `t = 0` (any
    // later `t` is already past every finite face), so its slab interval
    // collapses to that instant instead of imposing no bound at all —
    // unbounded, a box whose other axes are only entered late in the
    // move was reported hit even though the infinite axis had left it
    // behind at the start. `swept_hit` never passes the infinite step
    // its overflowing `to - from` would produce (it halves that
    // axis first), so a real segment between opposite-extreme
    // endpoints keeps its true entry fractions, far-endpoint boxes
    // included. A finite axis whose slab difference overflows (origin
    // and box face at opposite extremes) divides the face and the
    // origin separately, which keeps the quotient correctly signed
    // instead of reporting an infinite entry for a box the segment
    // does reach. The finite checks sit inside the axis loop, not
    // in a scan ahead of it: a box the first axis's slab already
    // misses should not pay for the other axes' checks, and the
    // verdict is the same either way — every path that skips a
    // later axis's check has already returned the `None` that
    // check would have produced.
    let (mut t0, mut t1) = (0.0f64, 1.0f64);
    for a in 0..3 {
        if !o[a].is_finite() || !lo[a].is_finite() || !hi[a].is_finite() || d[a].is_nan() {
            return None;
        }
        // Only an exactly-zero step is parallel: a merely tiny step still
        // enters a box a fraction of that step away, which an epsilon
        // cutoff used to report as a miss.
        if d[a] == 0.0 {
            if o[a] < lo[a] || o[a] > hi[a] {
                return None;
            }
            continue;
        }
        if d[a].is_infinite() {
            if (d[a] > 0.0 && hi[a] < o[a]) || (d[a] < 0.0 && lo[a] > o[a]) {
                return None;
            }
            // The slab interval collapses to `t = 0` (see above): the
            // other axes must already be inside the box at the start.
            t1 = t1.min(0.0);
            if t0 > t1 {
                return None;
            }
            continue;
        }
        let slab = |face: f64| {
            let diff = face - o[a];
            if diff.is_finite() {
                diff / d[a]
            } else {
                face / d[a] - o[a] / d[a]
            }
        };
        // The face the segment enters through and the one it
        // leaves by, by the step's sign. An origin already inside
        // this axis's slab enters at `t <= 0` (the entry face is
        // behind or at the origin along the step, in the
        // overflowing-difference branch too, where both divided
        // terms keep that sign), and `t0` starts at 0 and only
        // grows, so that entry fraction can never raise it: only
        // the exit division is paid for such an axis, which a
        // bbox-overlapping box commonly is on at least one axis.
        // An origin outside the slab pays both divisions and
        // bounds by their min/max, exactly the swapped pair the
        // two face fractions formed before.
        let (entry_face, exit_face) = if d[a] > 0.0 {
            (lo[a], hi[a])
        } else {
            (hi[a], lo[a])
        };
        let exit = slab(exit_face);
        if o[a] < lo[a] || o[a] > hi[a] {
            let entry = slab(entry_face);
            t0 = t0.max(entry.min(exit));
            t1 = t1.min(entry.max(exit));
        } else {
            t1 = t1.min(exit);
        }
        // `t0` only grows and `t1` only shrinks across axes, so once
        // they cross the remaining axes cannot un-miss the segment.
        if t0 > t1 {
            return None;
        }
    }
    (t0 <= t1).then_some(t0)
}

/// Bedrock carried state for a thrown trident (see module header): the
/// pure decision core of `ThrownTrident` the Bedrock projectile tick
/// drives, mirroring `remote_tick` / `tick_despawn` / `loyalty_pull` /
/// `breeze_deflect` above.
#[derive(Clone, Debug, PartialEq)]
pub struct BedrockTrident {
    loyalty: u32,
    /// Impaling level from the thrown stack (Bedrock: +2.5 per level,
    /// rounded down, against a wet target, see [`Self::hit_damage`]).
    impaling: u32,
    /// Channeling level from the thrown stack (lightning on an
    /// entity hit in a thunderstorm under open sky, see
    /// [`Self::channeling_strikes`]).
    channeling: u32,
    pub pickup_allowed: bool,
    in_ground_time: i32,
    pub shake: i32,
    dealt_damage: bool,
    pub returning: bool,
    pub deflected_by: Option<i64>,
    /// Cell of the block it stuck in (set by the caller at the block
    /// hit, whose endpoint is inside that cell while the carried
    /// position stays at the pre-move point); `should_fall` watches it.
    pub stuck_cell: Option<[i32; 3]>,
    sound_spent: bool,
}
/// Outcome of one stuck tick ([`BedrockTrident::tick_stuck`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StuckOutcome {
    Stay,
    /// Never returned: a Bedrock thrown trident does not despawn
    /// (see [`BedrockTrident::tick_stuck`]). Kept so the caller's
    /// match compiles until the integrator removes both together.
    Despawn,
    Return,
}
impl BedrockTrident {
    /// Thrown-trident entity damage.
    pub const THROW_DAMAGE: f64 = 8.0;
    const GRAVITY: f64 = 0.05;
    const SHAKE_TICKS: i32 = 7;
    /// `inGroundTime > 4`: Loyalty calls the trident back.
    const RETURN_AFTER: i32 = 4;

    /// Loyalty level read from the thrown stack, clamped to the synced
    /// byte's 0..=127 (`getLoyaltyFromItem`); the single clamp owner, so
    /// throw sites assign through here instead of clamping locally.
    pub fn set_loyalty(&mut self, level: i32) {
        self.loyalty = level.clamp(0, 127) as u32;
        // A return in progress is Loyalty's pull; at level 0 there is
        // no pull, so leaving `returning` set would fly the trident
        // without gravity (and tick the return branch) forever
        // without ever arriving. It falls as a plain trident instead.
        if self.loyalty == 0 {
            self.returning = false;
        }
    }
    /// Impaling level read from the thrown stack; the single clamp
    /// owner, so throw sites assign through here. No upper clamp
    /// beyond the synced byte's, as with Loyalty: a `/give`d level
    /// above the table max still counts in vanilla's damage function.
    pub fn set_impaling(&mut self, level: i32) {
        self.impaling = level.clamp(0, 127) as u32;
    }
    /// Channeling level read from the thrown stack; the single
    /// clamp owner, so throw sites assign through here.
    pub fn set_channeling(&mut self, level: i32) {
        self.channeling = level.clamp(0, 127) as u32;
    }
    /// `ThrownTrident.onHitEntity`'s Channeling branch: the stack
    /// carries Channeling, the level is thundering, and the struck
    /// entity can see the sky (`level.canSeeSky(entity.blockPosition())`
    /// — the caller supplies the Bedrock sky-exposure test). True
    /// when the caller spawns the lightning bolt at the hit.
    pub fn channeling_strikes(&self, thundering: bool, sky_visible: bool) -> bool {
        self.channeling > 0 && thundering && sky_visible
    }
    /// Entity-hit damage: [`Self::THROW_DAMAGE`] plus Impaling's
    /// bonus when the target is wet. Bedrock Impaling is not Java's
    /// aquatic-mob list: it bonuses any mob or player in contact
    /// with water (underwater or flowing) or exposed to rain, and
    /// the 2.5-per-level bonus is rounded down to a whole number
    /// (I: +2, II: +5, III: +7, IV: +10, V: +12). The caller
    /// supplies the wet verdict from the target's immersion /
    /// rain exposure; a dry aquatic mob on land takes no bonus.
    pub fn hit_damage(&self, target_wet: bool) -> f64 {
        let bonus = if target_wet {
            (2.5 * f64::from(self.impaling)).floor()
        } else {
            0.0
        };
        Self::THROW_DAMAGE + bonus
    }
    pub fn thrown(loyalty: u32, pickup_allowed: bool) -> Self {
        Self {
            loyalty: loyalty.min(127),
            impaling: 0,
            channeling: 0,
            pickup_allowed,
            in_ground_time: 0,
            shake: 0,
            dealt_damage: false,
            returning: false,
            deflected_by: None,
            stuck_cell: None,
            sound_spent: false,
        }
    }
    /// Velocity for the next tick after this tick's move (`remote_tick`
    /// order: move first, then 0.99 drag, then gravity unless the
    /// Loyalty return flies without physics).
    /// A non-finite velocity component reads as 0: a Bedrock trident
    /// never despawns and flight age is not counted, so a
    /// NaN/infinite velocity stored by the caller would fly
    /// (invisibly) forever instead of falling and sticking.
    fn finite_velocity(v: [f64; 3]) -> [f64; 3] {
        v.map(|c| if c.is_finite() { c } else { 0.0 })
    }
    pub fn flight_velocity(&self, v: [f64; 3]) -> [f64; 3] {
        let v = Self::finite_velocity(v);
        let drag = f64::from(0.99f32);
        let mut out = [v[0] * drag, v[1] * drag, v[2] * drag];
        if !(self.returning && self.loyalty > 0) {
            out[1] -= Self::GRAVITY;
        }
        out
    }
    /// Block hit (`onHitBlock`): stick, shake, and the sound to play —
    /// the trident's own first, `entity.arrow.hit` after.
    pub fn stick(&mut self) -> &'static str {
        self.returning = false;
        self.shake = Self::SHAKE_TICKS;
        self.in_ground_time = 0;
        if self.sound_spent {
            "entity.arrow.hit"
        } else {
            self.sound_spent = true;
            "item.trident.hit_ground"
        }
    }
    /// Entity hit: damage is dealt; a Loyalty trident stays in flight,
    /// bounces off reversed (`ThrownTrident.onHitEntity`'s
    /// `setDeltaMovement(getDeltaMovement().multiply(-0.01, -0.1,
    /// -0.01))` — the vertical axis keeps ten times the horizontal
    /// bounce), and returns instead of dropping. `Some(bounce
    /// velocity)` when it keeps flying, `None` when the caller drops
    /// it as an item.
    pub fn hit_entity_velocity(&mut self, v: [f64; 3]) -> Option<[f64; 3]> {
        self.dealt_damage = true;
        // Flight resumes (bounce or drop); the cell it once stuck in
        // no longer watches for removal.
        self.stuck_cell = None;
        self.returning = self.loyalty > 0;
        let v = Self::finite_velocity(v);
        self.returning.then_some([v[0] * -0.01, v[1] * -0.1, v[2] * -0.01])
    }
    /// `AbstractArrow.shouldFall`, Bedrock form: the block cell it
    /// stuck in is no longer solid (vanilla tests the collision shape
    /// within 0.06 of the hit point; the Bedrock carried position is
    /// the pre-move point, so the stuck cell is the honest watch).
    /// No recorded cell never falls.
    pub fn should_fall(&self, mut solid: impl FnMut([i32; 3]) -> bool) -> bool {
        self.stuck_cell.is_some_and(|cell| !solid(cell))
    }
    /// `AbstractArrow.startFalling`: unstick (caller's `in_ground`),
    /// velocity scaled per axis by `nextFloat() * 0.2F` draws in
    /// x, y, z order, and `inGroundTime` restarted. (Java also
    /// restarts `life`; Bedrock never despawns a thrown trident, so
    /// no life count is carried here at all.)
    pub fn start_falling_velocity(&mut self, v: [f64; 3], draws: [f32; 3]) -> [f64; 3] {
        // The caller checks `should_fall` before `tick_stuck`, so a
        // block removed on the very tick the Loyalty return falls
        // due (stuck count already past `RETURN_AFTER`) reaches
        // here with the damage not yet counted dealt. Vanilla runs
        // `ThrownTrident.tick`'s Loyalty branch (which counts it)
        // before `AbstractArrow`'s shouldFall, so promote the count
        // here too, as `tick_stuck` and `remote_tick` do, instead
        // of dropping the due return into another stuck count.
        if self.in_ground_time > Self::RETURN_AFTER {
            self.dealt_damage = true;
        }
        self.in_ground_time = 0;
        // A Loyalty trident whose damage already counted dealt is
        // called back mid-fall (`ThrownTrident.tick`); a fresh stick
        // just falls.
        self.returning = self.loyalty > 0 && self.dealt_damage;
        self.stuck_cell = None;
        // `nextFloat()` draws are in [0, 1); a caller draw outside that
        // (or non-finite) must not amplify or poison the velocity.
        let draw = |d: f32| if d.is_finite() { d.clamp(0.0, 1.0) } else { 0.0 };
        let v = Self::finite_velocity(v);
        [
            v[0] * f64::from(draw(draws[0]) * 0.2),
            v[1] * f64::from(draw(draws[1]) * 0.2),
            v[2] * f64::from(draw(draws[2]) * 0.2),
        ]
    }
    /// One stuck tick: shake counts down, `in_ground_time` up (past 4
    /// the damage counts as dealt), Loyalty returns when the owner is
    /// present, otherwise it stays stuck. A Bedrock thrown trident
    /// never despawns, however long it stays stuck: the 1200-life
    /// despawn (`tick_despawn`, with its Loyalty/pickup exemption) is
    /// Java's rule, not Bedrock's, so no stuck tick here despawns.
    pub fn tick_stuck(&mut self, owner_present: bool) -> StuckOutcome {
        // `ThrownTrident.tick` reads `inGroundTime > 4` before
        // `AbstractArrow.tick` increments it, so the return starts on
        // the stuck tick that begins at 5, not the one reaching 5.
        if self.in_ground_time > Self::RETURN_AFTER {
            self.dealt_damage = true;
        }
        self.shake -= i32::from(self.shake > 0);
        if self.loyalty > 0 && self.dealt_damage && owner_present {
            self.returning = true;
            self.in_ground_time = 0;
            // It leaves the block for the return flight; the stuck
            // cell must not release a later stick that never set one.
            self.stuck_cell = None;
            return StuckOutcome::Return;
        }
        // It stays stuck without bound (owner gone, no Loyalty, or
        // pickup disallowed alike); saturate the count rather than
        // overflow (panic in debug, wrap to a fresh count in
        // release) after enough stuck ticks.
        self.in_ground_time = self.in_ground_time.saturating_add(1);
        StuckOutcome::Stay
    }
    /// One Loyalty-return tick toward the owner's eye (`loyalty_pull`
    /// plus the no-physics move): returns the new position/velocity
    /// and whether it arrived within `arrival_radius` of the eye.
    /// Arrival is swept over this tick's displacement (the Loyalty
    /// lift included), not just its endpoint: a fast return (high
    /// Loyalty's pull reaches several blocks per tick) can jump
    /// clean over the eye, and an endpoint-only test then
    /// oscillates around the owner forever in a branch that never
    /// counts despawn.
    pub fn return_tick(
        &mut self,
        pos: [f64; 3],
        vel: [f64; 3],
        owner_eye: [f64; 3],
        arrival_radius: f64,
    ) -> ([f64; 3], [f64; 3], bool) {
        // The return branch ticks before any despawn count, so a
        // non-finite position/velocity would return forever without
        // arriving. A lost position recovers at the owner's eye (and
        // so arrives); a lost velocity reads as rest; a lost eye
        // component falls back to the trident's own position.
        let pos = [
            if pos[0].is_finite() { pos[0] } else if owner_eye[0].is_finite() { owner_eye[0] } else { 0.0 },
            if pos[1].is_finite() { pos[1] } else if owner_eye[1].is_finite() { owner_eye[1] } else { 0.0 },
            if pos[2].is_finite() { pos[2] } else if owner_eye[2].is_finite() { owner_eye[2] } else { 0.0 },
        ];
        let owner_eye = [
            if owner_eye[0].is_finite() { owner_eye[0] } else { pos[0] },
            if owner_eye[1].is_finite() { owner_eye[1] } else { pos[1] },
            if owner_eye[2].is_finite() { owner_eye[2] } else { pos[2] },
        ];
        let vel = Self::finite_velocity(vel);
        // The caller derives the radius from the owner's width
        // (`width + 1.0` for a mob, 1.6 for a player); a non-finite or
        // non-positive width would make `d < arrival_radius` false
        // forever, and the return branch ticks before any despawn
        // count, so the trident would return immortally. Fall back
        // to the player radius.
        let arrival_radius = if arrival_radius.is_finite() && arrival_radius > 0.0 {
            arrival_radius
        } else {
            1.6
        };
        // A return flagged without Loyalty has no pull
        // (`loyalty_pull` scales by the level): it must neither
        // arrive for pickup at the eye nor stay in the caller's
        // despawn-free return branch. Clearing the flag lets it
        // fall as a plain trident from the next tick, as
        // `set_loyalty(0)` already does for a level change.
        // Conversely, a Loyalty return ticked with the flag
        // cleared (a breeze deflection or a stick cleared it, and
        // the caller still ticks the return) is the no-physics
        // return flight: the flag must be set again, or
        // `flight_velocity` below subtracts gravity from the
        // pulled velocity and the caller drops out of the return
        // branch next tick, stranding the pull after one tick.
        self.returning = self.loyalty > 0;
        // `loyalty_pull`'s math inlined: building a whole
        // `ThrownTrident` here allocated an item stack and a sound
        // string and seeded a random on every return tick, for a
        // pull that reads only position, velocity and level. The
        // arithmetic (lift from the pre-lift delta, 0.95 keep,
        // 0.05-per-level acceleration along the unit delta) is
        // `loyalty_pull`'s, term for term.
        let delta = [
            owner_eye[0] - pos[0],
            owner_eye[1] - pos[1],
            owner_eye[2] - pos[2],
        ];
        let lifted_y = pos[1] + delta[1] * 0.015 * f64::from(self.loyalty);
        let len = (delta[0] * delta[0] + delta[1] * delta[1] + delta[2] * delta[2])
            .sqrt()
            .max(1e-9);
        let accel = 0.05 * f64::from(self.loyalty);
        // A huge but finite distance (a component past ~1e154)
        // overflows the squared length to infinity, and
        // `delta / inf` then zeroes the pull: at rest the trident
        // would sit in the despawn-free return branch forever,
        // never moving toward the owner. Only that overflow
        // branch departs from `loyalty_pull`'s arithmetic: the
        // unit delta is rebuilt from the delta scaled by its
        // largest component, whose squares cannot overflow. A
        // non-finite delta (opposite-extreme coordinates) keeps
        // the NaN direction, which the recovery below turns
        // into an arrival at the eye, as before.
        let unit = if len.is_finite() {
            [delta[0] / len, delta[1] / len, delta[2] / len]
        } else if delta.iter().all(|c| c.is_finite()) {
            let m = delta.iter().fold(0.0f64, |m, c| m.max(c.abs()));
            let s = [delta[0] / m, delta[1] / m, delta[2] / m];
            let n = (s[0] * s[0] + s[1] * s[1] + s[2] * s[2]).sqrt();
            [s[0] / n, s[1] / n, s[2] / n]
        } else {
            [delta[0] / len, delta[1] / len, delta[2] / len]
        };
        let pulled = [
            vel[0] * 0.95 + unit[0] * accel,
            vel[1] * 0.95 + unit[1] * accel,
            vel[2] * 0.95 + unit[2] * accel,
        ];
        // Extreme finite coordinates can overflow the pull's length
        // to infinity and its direction to NaN; a non-finite next
        // component recovers at the owner's eye (and so arrives)
        // instead of sending a NaN position for a tick.
        let recover = |next: f64, eye: f64| if next.is_finite() { next } else { eye };
        let next = [
            recover(pos[0] + pulled[0], owner_eye[0]),
            recover(lifted_y + pulled[1], owner_eye[1]),
            recover(pos[2] + pulled[2], owner_eye[2]),
        ];
        let next_vel = self.flight_velocity(pulled);
        // Axis reject before either arrival test: while both the
        // tick's start and its end sit beyond the arrival radius
        // on one axis, every point of the displacement segment
        // (and the endpoint itself) is farther than the radius
        // from the eye on that axis alone, so neither test below
        // can arrive — the common case for most of a return
        // flight, which then pays neither the hypot scaling nor
        // the swept divisions. The guard keeps the reject
        // conservative at the boundary: `eye ± radius` rounds,
        // and a segment passing a hair inside the radius must
        // still reach the swept test, so the bounds are widened
        // by far more than that rounding (relative 1e-9 against
        // an ulp's 1e-16) before either endpoint is compared.
        // An overflowing guard or bound only disables the
        // reject (comparisons against infinity are false), and
        // a loyalty-0 return never arrives either way.
        for a in 0..3 {
            let guard = (owner_eye[a].abs() + arrival_radius) * 1e-9;
            let lo = owner_eye[a] - arrival_radius - guard;
            let hi = owner_eye[a] + arrival_radius + guard;
            if (pos[a] <= lo && next[a] <= lo) || (pos[a] >= hi && next[a] >= hi) {
                return (next, next_vel, false);
            }
        }
        // Hypot-style endpoint distance, not a plain sum of
        // squares: at a huge finite distance (1e200) the squares
        // overflow to infinity, so `d < arrival_radius` read
        // false even under a huge finite radius (1e308) the
        // endpoint is plainly inside — and the swept test below
        // cannot rescue it, because its scale is then the eye
        // offset itself and the tick's short displacement scaled
        // by it underflows `len2` to 0. Scaling by the largest
        // offset component keeps the quotient finite (and, at
        // the other end, keeps a subnormal distance from
        // squaring to a false 0). An infinite offset (next and
        // eye at opposite extremes) stays infinite, leaving the
        // swept test to decide, as before.
        let offset = [
            next[0] - owner_eye[0],
            next[1] - owner_eye[1],
            next[2] - owner_eye[2],
        ];
        let m = offset.iter().fold(0.0f64, |m, c| m.max(c.abs()));
        let d = if m == 0.0 || !m.is_finite() {
            m
        } else {
            let (x, y, z) = (offset[0] / m, offset[1] / m, offset[2] / m);
            m * (x * x + y * y + z * z).sqrt()
        };
        // Swept arrival: closest point of this tick's displacement
        // segment to the eye, from the pre-lift position: the
        // pull's lift teleports y by `dy * 0.015 * loyalty`, which
        // at a high level (the clamp allows 127, past the table's
        // 3) jumps clean over the eye while the velocity, aimed
        // from before the lift, carries it further — swept from
        // the post-lift position, segment and endpoint both miss
        // and it oscillates over and under the owner forever in
        // the despawn-free return branch. The segment math runs
        // scaled by its largest component: unscaled, a huge finite
        // displacement (a stored velocity near 1e200) overflowed
        // `len2` to infinity, the swept test was skipped, and a
        // segment crossing the eye exactly still missed arrival.
        // A non-finite segment or eye offset (opposite-extreme
        // coordinates) still leaves the endpoint test above to
        // decide, as before.
        let start = pos;
        let seg = [next[0] - start[0], next[1] - start[1], next[2] - start[2]];
        let to_eye = [
            owner_eye[0] - start[0],
            owner_eye[1] - start[1],
            owner_eye[2] - start[2],
        ];
        let scale = seg
            .iter()
            .chain(&to_eye)
            .fold(0.0f64, |m, c| m.max(c.abs()));
        // The swept test only decides what the endpoint test
        // has not: an endpoint already inside the radius (or a
        // loyalty-0 return, which never arrives) skips its
        // divisions entirely.
        let swept = if self.loyalty > 0
            && !(d < arrival_radius)
            && scale.is_finite()
            && scale > 0.0
        {
            let seg = [seg[0] / scale, seg[1] / scale, seg[2] / scale];
            let to_eye = [to_eye[0] / scale, to_eye[1] / scale, to_eye[2] / scale];
            let len2 = seg[0] * seg[0] + seg[1] * seg[1] + seg[2] * seg[2];
            if len2 > 0.0 {
                let f = ((to_eye[0] * seg[0] + to_eye[1] * seg[1] + to_eye[2] * seg[2])
                    / len2)
                    .clamp(0.0, 1.0);
                // Closest point minus the eye, in scaled units:
                // `start + seg * f - eye` is `seg * f - to_eye`.
                let closest = [
                    seg[0] * f - to_eye[0],
                    seg[1] * f - to_eye[1],
                    seg[2] * f - to_eye[2],
                ];
                // Hypot-style, not a plain sum of squares: at a
                // huge scale the scaled closest offset of a segment
                // passing blocks beside the eye is near 1e-200, and
                // squaring it underflows to 0, which would read as
                // an exact crossing.
                let m = closest.iter().fold(0.0f64, |m, c| m.max(c.abs()));
                let dist = if m == 0.0 {
                    0.0
                } else {
                    let (x, y, z) = (closest[0] / m, closest[1] / m, closest[2] / m);
                    m * (x * x + y * y + z * z).sqrt()
                };
                // An exact crossing arrives even when the scaled
                // radius underflows to 0 at an extreme scale.
                dist == 0.0 || dist < arrival_radius / scale
            } else {
                false
            }
        } else {
            false
        };
        (next, next_vel, self.loyalty > 0 && (d < arrival_radius || swept))
    }
    /// Breeze deflection (`breeze_deflect` velocity half): reversed at
    /// half speed, once per breeze. `None` if this breeze already
    /// turned it.
    pub fn breeze_deflect_velocity(
        &mut self,
        v: [f64; 3],
        deflector: i64,
    ) -> Option<[f64; 3]> {
        if self.deflected_by == Some(deflector) {
            return None;
        }
        self.deflected_by = Some(deflector);
        // The deflection is a flight of its own: a return still
        // flagged would override the reversed velocity with the
        // owner's pull next tick, and a stale stuck cell would
        // watch a block it no longer sits in.
        self.returning = false;
        self.stuck_cell = None;
        let v = Self::finite_velocity(v);
        Some([v[0] * -0.5, v[1] * -0.5, v[2] * -0.5])
    }
    /// Swept entity-hit test for one tick's move (the
    /// `segment_box` slab core).
    pub fn swept_hit(from: [f64; 3], to: [f64; 3], min: [f64; 3], max: [f64; 3]) -> bool {
        // The production boxes (player/mob bounds built as
        // centre ± half-width) are already ordered on every axis,
        // and this runs against every one of them on every tick:
        // three comparisons then stand in for `Aabb::new`'s six
        // `java_min`/`java_max` re-sorts and the `Vec3`/`Aabb`
        // construction around them. A finite inverted box sorts
        // per axis into the same box `Aabb::new` would build, so
        // it still hits; a NaN or infinite face misses outright,
        // as the slab core's finite checks would have it. The
        // `(+0.0, -0.0)` pair the sort would swap passes `<=` and
        // reaches the core unsorted, but `-0.0 == +0.0` in every
        // comparison the core makes, so the verdict is the same.
        let (mut lo, mut hi) = if min[0] <= max[0] && min[1] <= max[1] && min[2] <= max[2] {
            (min, max)
        } else if min.iter().chain(&max).all(|c| c.is_finite()) {
            let mut lo = [0.0; 3];
            let mut hi = [0.0; 3];
            for a in 0..3 {
                (lo[a], hi[a]) = if min[a] <= max[a] {
                    (min[a], max[a])
                } else {
                    (max[a], min[a])
                };
            }
            (lo, hi)
        } else {
            return false;
        };
        // Cheap reject on the move's real endpoints, before the
        // step is even computed: almost every box is nowhere near
        // this tick's short move. It must read `to`, not the
        // `from + step` reconstruction `segment_box_arrays`
        // rejects on — that rebuild rounds, and an endpoint
        // exactly on a face could come back a hair short of it
        // and miss a hit it plainly makes (from -0.82 to 1.0
        // rebuilds as 0.9999999999999999, short of a face at 1.0).
        // Touching still counts (strict comparisons), and a NaN
        // endpoint makes them false and falls through to the
        // slab core's checks, which miss it there.
        for a in 0..3 {
            if (from[a] < lo[a] && to[a] < lo[a]) || (from[a] > hi[a] && to[a] > hi[a]) {
                return false;
            }
        }
        // An endpoint inside the box is a hit without the slab
        // divisions (the common point-blank / short-move hit, and
        // a start already inside the target): the segment plainly
        // reaches a point of the box. Only boxes the cheap reject
        // already passed pay the comparisons. The inside endpoint
        // is sandwiched between the faces (`lo <= p <= hi` on
        // every axis), so once the faces are finite it is finite
        // too: only the faces and the other endpoint pay the
        // finite scan (nine checks, not twelve). A non-finite
        // face or other endpoint is the miss the slab core would
        // report for it, returned directly instead of paying the
        // step and the slab divisions to reach the same verdict.
        let inside = |p: [f64; 3]| {
            lo[0] <= p[0] && p[0] <= hi[0]
                && lo[1] <= p[1] && p[1] <= hi[1]
                && lo[2] <= p[2] && p[2] <= hi[2]
        };
        let finite = |p: [f64; 3]| p[0].is_finite() && p[1].is_finite() && p[2].is_finite();
        if inside(to) {
            return finite(lo) && finite(hi) && finite(from);
        }
        if inside(from) {
            return finite(lo) && finite(hi) && finite(to);
        }
        let step = [to[0] - from[0], to[1] - from[1], to[2] - from[2]];
        // Finite endpoints at opposite extremes overflow the step to
        // infinity, which would lose where along the move the segment
        // crosses a box on the other axes (a box entered late on y but
        // passed early on the overflowing x read as a hit). Halving
        // brings the step back finite and keeps the entry fractions;
        // an infinite step from anything else (a non-finite endpoint
        // or box) misses outright below: left unscaled, the slab
        // core's infinite-step branch reports a `t = 0` entry for a box ahead
        // of the origin, so a poisoned infinite endpoint would deal a
        // hit instead of missing. Only the overflowing
        // axes are halved (a slab interval is invariant under scaling
        // its own axis): halving every axis also halved the others'
        // coordinates, which is lossy at the bottom of the range —
        // a box face at the smallest subnormal halved to 0, so a
        // segment running at exactly 0 on that axis read as inside a
        // box it passes under. The overflowing axis's endpoints are
        // huge normals, whose halving is exact.
        let (mut from, mut step) = (from, step);
        if step[0].is_infinite() || step[1].is_infinite() || step[2].is_infinite() {
            if !from
                .iter()
                .chain(&to)
                .chain(&lo)
                .chain(&hi)
                .all(|c| c.is_finite())
            {
                return false;
            }
            for a in 0..3 {
                if step[a].is_infinite() {
                    from[a] *= 0.5;
                    lo[a] *= 0.5;
                    hi[a] *= 0.5;
                    step[a] = to[a] * 0.5 - from[a];
                }
            }
        }
        segment_box_slab(from, step, lo, hi).is_some()
    }
}

horizon_client::impl_joined!(ThrownTrident);
horizon_mod_runtime::impl_attachment_lifetime!(ThrownTrident);
impl horizon_client::entity_rules::EntityRules for ThrownTrident {}

#[cfg(test)]
mod tests {
    use super::{ThrownTrident, breeze_deflect};
    use horizon_client::{mobs::Who, projectiles::ProjectileWorld};
    use horizon_core::geometry::{Aabb, Vec3};

    /// `EnchantmentHelper.getTridentReturnToOwnerAcceleration` has no upper
    /// clamp (a definition adding 200 reads 200); the 127 cap is
    /// `ThrownTrident.getLoyaltyFromItem`'s alone, and a negative total
    /// floors at 0 in the helper.
    #[test]
    fn loyalty_clamps_only_in_get_loyalty_from_item() {
        use horizon_client::enchant::Enchantments;
        use horizon_client::items::ItemStack;
        let loyalty = |id: &str, base: f64| {
            let definition = serde_json::json!({
                "description": {"translate": "enchantment.minecraft.loyalty"},
                "supported_items": "#minecraft:enchantable/trident",
                "weight": 5,
                "max_level": 3,
                "min_cost": {"base": 12, "per_level_above_first": 7},
                "max_cost": {"base": 50, "per_level_above_first": 0},
                "anvil_cost": 2,
                "slots": ["mainhand"],
                "effects": {"minecraft:trident_return_acceleration": [{
                    "effect": {"type": "minecraft:add", "value": {
                        "type": "minecraft:linear",
                        "base": base,
                        "per_level_above_first": 0.0
                    }}
                }]}
            });
            Enchantments::default()
                .with_entries([(id, &definition)])
                .unwrap()
                .unwrap()
        };
        let mut random = horizon_core::random::LegacyRandom::new(0);
        let mut stack = ItemStack::new("minecraft:trident", 1);
        stack.enchant("test:strong", 1);
        let strong = loyalty("test:strong", 200.0);
        assert_eq!(
            super::trident_return_acceleration(&strong, &stack, None, &mut random),
            200
        );
        assert_eq!(
            super::loyalty_from_item(&strong, &stack, None, &mut random),
            127
        );
        let mut stack = ItemStack::new("minecraft:trident", 1);
        stack.enchant("test:weak", 1);
        let weak = loyalty("test:weak", -3.0);
        assert_eq!(
            super::trident_return_acceleration(&weak, &stack, None, &mut random),
            0
        );
        assert_eq!(
            super::loyalty_from_item(&weak, &stack, None, &mut random),
            0
        );
    }

    struct Air;
    impl ProjectileWorld for Air {
        fn clip(&self, _: Vec3, _: Vec3) -> Option<(Vec3, [i32; 3], [i32; 3])> {
            None
        }
        fn in_water(&self, _: Aabb) -> bool {
            false
        }
        fn targets(&self) -> &[(Who, Aabb)] {
            &[]
        }
    }

    /// A trident summoned at rest still reads pitch 0 after its first tick
    /// and -17.999998 after the second, when it starts falling; one summoned
    /// with Motion [0, 0.5, 0] reads 17.999998 after its first (#13168).
    #[test]
    fn a_flying_trident_turns_a_fifth_of_the_way_each_tick() {
        let mut t = ThrownTrident::remote(1, Vec3::ZERO, 0.0, 0.0);
        t.turn_towards_movement();
        assert_eq!((t.yaw, t.pitch), (0.0, 0.0));
        t.velocity = Vec3::new(0.0, -0.05, 0.0);
        t.turn_towards_movement();
        assert_eq!((t.yaw, t.pitch), (0.0, -17.999998));
        let mut up = ThrownTrident::remote(2, Vec3::ZERO, 0.0, 0.0);
        up.velocity = Vec3::new(0.0, 0.5, 0.0);
        up.turn_towards_movement();
        assert_eq!(up.pitch, 17.999998);
    }

    /// `AbstractArrow.tickDespawn` through `ThrownTrident.tickDespawn`: the tick
    /// that brings `life` to 1200 discards a stuck trident, one loaded past
    /// 1200 goes on its first count, and a Loyalty trident that can be picked
    /// up never counts.
    #[test]
    fn a_stuck_trident_is_discarded_when_life_reaches_1200() {
        use horizon_client::arrows::Pickup;
        let mut t = ThrownTrident::remote(1, Vec3::ZERO, 0.0, 0.0);
        t.life = 1198;
        assert!(!t.tick_despawn());
        assert_eq!(t.life, 1199);
        assert!(t.tick_despawn());
        assert_eq!(t.life, 1200);
        let mut loaded = ThrownTrident::remote(2, Vec3::ZERO, 0.0, 0.0);
        loaded.life = 5000;
        assert!(loaded.tick_despawn());
        // Loyalty only exempts a trident that can be picked up.
        let mut loyal = ThrownTrident::remote(3, Vec3::ZERO, 0.0, 0.0);
        (loyal.loyalty, loyal.pickup, loyal.life) = (3, Pickup::Allowed, 1199);
        assert!(!loyal.tick_despawn());
        assert_eq!(loyal.life, 1199);
        loyal.pickup = Pickup::CreativeOnly;
        assert!(loyal.tick_despawn());
        loyal.pickup = Pickup::Allowed;
        loyal.loyalty = 0;
        assert!(loyal.tick_despawn());
    }

    /// `AbstractArrow.startFalling` sets `life = 0`: a block removed under a
    /// trident that was about to despawn starts the count over.
    #[test]
    fn a_trident_that_starts_falling_restarts_its_life() {
        let mut t = ThrownTrident::remote(1, Vec3::ZERO, 0.0, 0.0);
        (t.in_ground, t.life) = (true, 1199);
        t.start_falling();
        assert_eq!((t.in_ground, t.life), (false, 0));
    }

    /// A block registry with air and stone, for save round trips.
    fn stone_registry() -> horizon_world::registry::BlockRegistry {
        use horizon_core::nbt::Tag;
        use horizon_world::registry::BlockRegistry;
        BlockRegistry::from_nbt(&Tag::compound([
            ("DataVersion", Tag::Int(horizon_world::DATA_VERSION)),
            (
                "states",
                Tag::List(vec![
                    Tag::compound([("id", Tag::String("minecraft:air".into()))]),
                    Tag::compound([("id", Tag::String("minecraft:stone".into()))]),
                ]),
            ),
            (
                "defaults",
                Tag::compound([
                    ("minecraft:air", Tag::Int(0)),
                    ("minecraft:stone", Tag::Int(1)),
                ]),
            ),
        ]))
        .unwrap()
    }

    /// A trident hits its first block with its own sound and every later one
    /// with `entity.arrow.hit`, which is what it saves and keeps across a
    /// reload (#13172).
    #[test]
    fn a_trident_hits_with_its_own_sound_once() {
        use horizon_core::nbt::Tag;
        let registry = stone_registry();
        let saved =
            |t: &ThrownTrident| t.to_nbt([0; 4], &registry, None).get("SoundEvent").cloned();
        let sound = |id: &str| Some(Tag::String(id.into()));
        let mut t = ThrownTrident::remote(1, Vec3::ZERO, 0.0, 0.0);
        assert_eq!(saved(&t), sound("minecraft:item.trident.hit_ground"));
        assert_eq!(t.hit_ground_sound(), "minecraft:item.trident.hit_ground");
        assert_eq!(saved(&t), sound("minecraft:entity.arrow.hit"));
        let tag = t.to_nbt([0; 4], &registry, None);
        let n = horizon_client::entity_nbt::trident_from_nbt(&tag).unwrap();
        let mut back = ThrownTrident::from_nbt(n, &tag, &registry);
        assert_eq!(back.hit_ground_sound(), "minecraft:entity.arrow.hit");
        // readAdditionalSaveData: no SoundEvent, or no identifier, is the default.
        let pos = ("Pos", Tag::List(vec![Tag::Double(0); 3]));
        for tag in [
            Tag::compound([pos.clone()]),
            Tag::compound([pos, ("SoundEvent", Tag::String("Not An Id".into()))]),
        ] {
            let n = horizon_client::entity_nbt::trident_from_nbt(&tag).unwrap();
            assert_eq!(n.sound_event, "minecraft:item.trident.hit_ground");
        }
    }

    /// A block hit inside `remote_tick` is `AbstractArrow.onHitBlock`: it
    /// spends the trident's own hit-ground sound, so the save (and every
    /// later hit) reads `entity.arrow.hit`, not `item.trident.hit_ground`
    /// again. The world border is no `onHit`, so it spends nothing.
    #[test]
    fn a_remote_block_hit_spends_the_tridents_own_sound() {
        let hit = |border: bool| {
            let mut trident = ThrownTrident::remote(1, Vec3::new(6.22, 209.0, 10.5), 0.0, 0.0);
            trident.velocity = Vec3::new(0.0, -0.6, 0.0);
            trident.remote_tick(&HoneyStop(border), None);
            trident
        };
        let mut block = hit(false);
        assert!(block.in_ground);
        assert_eq!(block.sound_event, "minecraft:entity.arrow.hit");
        // Spending an already-spent sound (every later remote block
        // hit) keeps the existing allocation instead of replacing it
        // with an identical `String`; the stored value is unchanged.
        let spent_ptr = block.sound_event.as_ptr();
        block.spend_hit_ground_sound();
        assert_eq!(block.sound_event, "minecraft:entity.arrow.hit");
        assert_eq!(block.sound_event.as_ptr(), spent_ptr);
        assert_eq!(block.hit_ground_sound(), "minecraft:entity.arrow.hit");
        // A loaded custom sound is spent the same way `hit_ground_sound`
        // would replace it, not kept just for differing from the default.
        block.sound_event = "minecraft:custom.hit".to_owned();
        block.spend_hit_ground_sound();
        assert_eq!(block.sound_event, "minecraft:entity.arrow.hit");
        let border = hit(true);
        assert!(!border.in_ground);
        assert_eq!(border.sound_event, "minecraft:item.trident.hit_ground");
    }

    /// `AbstractArrow.readAdditionalSaveData` keeps a negative `life` as it
    /// was saved (it only counts up while the trident is in a block) and reads
    /// `shake` as `& 255`, so `-1b` is 255 ticks and saves as `-1b` again.
    #[test]
    fn a_trident_keeps_a_negative_life_and_shake_across_a_reload() {
        use horizon_core::nbt::Tag;
        let registry = stone_registry();
        let tag = Tag::compound([
            ("Pos", Tag::List(vec![Tag::Double(0); 3])),
            ("life", Tag::Short(-1)),
            ("shake", Tag::Byte(-1)),
        ]);
        let loaded = horizon_client::entity_nbt::trident_from_nbt(&tag).unwrap();
        assert_eq!((loaded.life, loaded.shake), (-1, 255));
        // `Entity.load` reads `Fire` with `getShortOr` as well: 40000 is -25536.
        let burning = Tag::compound([
            ("Pos", Tag::List(vec![Tag::Double(0); 3])),
            ("Fire", Tag::Int(40000)),
        ]);
        let fire = horizon_client::entity_nbt::trident_from_nbt(&burning)
            .unwrap()
            .fire_ticks;
        assert_eq!(fire, -25536);
        let back = ThrownTrident::from_nbt(loaded, &tag, &registry);
        // `inGroundTime` is not saved: Loyalty's count starts at 0 whatever
        // `life` was, so a negative `life` does not hold the trident back.
        assert_eq!((back.life, back.in_ground_time), (-1, 0));
        let saved = back.to_nbt([1; 4], &registry, None);
        assert_eq!(saved.get("life"), Some(&Tag::Short(-1)));
        assert_eq!(saved.get("shake"), Some(&Tag::Byte(-1)));
    }

    /// `AbstractArrow` saves `lastState` as `inBlockState` and reads it back.
    #[test]
    fn a_trident_round_trips_its_in_block_state() {
        use horizon_core::nbt::Tag;
        let registry = stone_registry();
        let mut t = ThrownTrident::remote(1, Vec3::ZERO, 0.0, 0.0);
        assert!(
            t.to_nbt([1; 4], &registry, None)
                .get("inBlockState")
                .is_none()
        );
        t.last_state = registry.default_state("minecraft:stone");
        let tag = t.to_nbt([1; 4], &registry, None);
        assert_eq!(
            tag.get("inBlockState"),
            Some(&Tag::String("minecraft:stone".into()))
        );
        let loaded = horizon_client::entity_nbt::trident_from_nbt(&tag).unwrap();
        let back = ThrownTrident::from_nbt(loaded, &tag, &registry);
        assert_eq!(back.last_state, t.last_state);
    }

    /// `Entity.saveWithoutId` writes the `fall_distance` `Entity.load` read:
    /// a trident keeps the one it was loaded with.
    #[test]
    fn a_trident_keeps_its_fall_distance_across_a_reload() {
        use horizon_core::nbt::Tag;
        let registry = stone_registry();
        let fall = |tag: &Tag| match tag.get("fall_distance") {
            Some(Tag::Double(bits)) => Some(f64::from_bits(*bits)),
            _ => None,
        };
        let fresh = ThrownTrident::remote(1, Vec3::ZERO, 0.0, 0.0);
        assert_eq!(fall(&fresh.to_nbt([1; 4], &registry, None)), Some(0.0));
        let tag = Tag::compound([
            ("Pos", Tag::List(vec![Tag::Double(0); 3])),
            ("fall_distance", Tag::Double(5.0_f64.to_bits())),
        ]);
        let loaded = horizon_client::entity_nbt::trident_from_nbt(&tag).unwrap();
        let back = ThrownTrident::from_nbt(loaded, &tag, &registry);
        assert_eq!(fall(&back.to_nbt([1; 4], &registry, None)), Some(5.0));
    }

    /// `AbstractArrow`: a summoned critical trident (`crit: 1b`) keeps its
    /// flag through a save and reload, and sticking in a block clears it
    /// (`onHitBlock`'s `setCritArrow(false)`).
    #[test]
    fn a_critical_trident_keeps_its_flag_across_a_reload_and_clears_when_it_sticks() {
        use horizon_core::nbt::Tag;
        let registry = stone_registry();
        let tag = Tag::compound([
            ("Pos", Tag::List(vec![Tag::Double(0.0_f64.to_bits()); 3])),
            ("crit", Tag::Byte(1)),
        ]);
        let n = horizon_client::entity_nbt::trident_from_nbt(&tag).unwrap();
        assert!(n.critical);
        let back = ThrownTrident::from_nbt(n, &tag, &registry);
        assert!(back.critical);
        let saved = back.to_nbt([1; 4], &registry, None);
        assert_eq!(saved.get("crit"), Some(&Tag::Byte(1)));
        let n = horizon_client::entity_nbt::trident_from_nbt(&saved).unwrap();
        let mut stuck = ThrownTrident::from_nbt(n, &saved, &registry);
        assert!(stuck.critical);
        stuck.first_tick = false;
        stuck.settle_inside_block(true);
        assert!(stuck.in_ground);
        assert!(!stuck.critical);
        assert_eq!(
            stuck.to_nbt([1; 4], &registry, None).get("crit"),
            Some(&Tag::Byte(0))
        );
    }

    /// `AbstractArrow.startFalling` on `new Random(42)`: its first three
    /// `nextFloat() * 0.2F` draws (computed from Java's LCG) scale x, y, z.
    #[test]
    fn a_falling_trident_scales_its_velocity_by_three_draws() {
        let mut t = ThrownTrident::remote(42, Vec3::ZERO, 0.0, 0.0);
        // The network id does not seed the projectile's independent entity random.
        t.random =
            horizon_core::random::EntityRandom::own(horizon_core::random::LegacyRandom::new(42));
        t.in_ground = true;
        t.velocity = Vec3::new(1.0, 1.0, 1.0);
        t.start_falling();
        assert!(!t.in_ground);
        assert_eq!(
            t.velocity,
            Vec3::new(0.14551274478435516, 0.0109330415725708, 0.13664469122886658)
        );
    }

    /// `ProjectileDeflection.REVERSE` at power 1: half speed, the other way,
    /// a turn of 170 degrees plus a fifth of the random draw, and the turn
    /// sent at once instead of at the trident's next update interval.
    #[test]
    fn a_breeze_turns_a_trident_around_at_half_speed() {
        let mut t = ThrownTrident::remote(42, Vec3::ZERO, 0.0, 0.0);
        t.velocity = Vec3::new(4.0, -2.0, 1.0);
        t.yaw = 10.0;
        assert!(!t.needs_sync);
        breeze_deflect(&mut t, 9, 0.25);
        assert_eq!(t.velocity, Vec3::new(-2.0, 1.0, -0.5));
        assert_eq!(t.yaw, 185.0);
        assert_eq!(t.deflected_by, Some(9), "the breeze is recorded");
        assert!(t.needs_sync, "the turn goes out at once");
        // The border deflects with a null deflector, clearing the record.
        super::border_bounce(&mut t);
        assert_eq!(t.deflected_by, None);
    }

    /// `Entity.tickCount` counts every tick, flying or stuck, so the
    /// margin `ProjectileUtil.computeMargin` derives from it can grow.
    #[test]
    fn a_remote_tridents_age_counts_every_tick() {
        let mut t = ThrownTrident::remote(1, Vec3::new(0.5, 100.0, 0.5), 0.0, 0.0);
        t.velocity = Vec3::new(1.0, 0.0, 0.0);
        t.remote_tick(&Air, None);
        assert_eq!(t.age, 1);
        t.in_ground = true;
        t.remote_tick(&Air, None);
        assert_eq!(t.age, 2, "a stuck trident still ages");
    }

    /// `AbstractArrow.tick` runs on a guest too: before the move the angles
    /// turn a fifth of the way (`lerpRotation`) toward the motion, which faces
    /// back without physics (a Loyalty trident coming home). Along (1, 0, 1)
    /// that is yRot 45 and xRot 0, so from (0, 10) a fifth: (9, 8).
    #[test]
    fn a_remote_trident_turns_a_fifth_of_the_way_toward_its_motion() {
        let mut trident = ThrownTrident::remote(1, Vec3::new(0.5, 100.0, 0.5), 0.0, 10.0);
        trident.velocity = Vec3::new(1.0, 0.0, 1.0);
        trident.remote_tick(&Air, None);
        assert!((trident.yaw - 9.0).abs() < 1e-5, "yaw {}", trident.yaw);
        assert!(
            (trident.pitch - 8.0).abs() < 1e-5,
            "pitch {}",
            trident.pitch
        );
        let mut home = ThrownTrident::remote(2, Vec3::new(0.5, 100.0, 0.5), 0.0, 0.0);
        home.no_physics = true;
        home.velocity = Vec3::new(1.0, 0.0, 1.0);
        home.remote_tick(&Air, None);
        // atan2(-1, -1) = -135: a fifth of the way is -27.
        assert!((home.yaw + 27.0).abs() < 1e-5, "yaw {}", home.yaw);
    }

    /// A column of honey blocks at x 5, z 10, y 200..=209.
    struct Honey;
    impl ProjectileWorld for Honey {
        fn clip(&self, _: Vec3, _: Vec3) -> Option<(Vec3, [i32; 3], [i32; 3])> {
            None
        }
        fn in_water(&self, _: Aabb) -> bool {
            false
        }
        fn targets(&self) -> &[(Who, Aabb)] {
            &[]
        }
        fn honey(&self, p: [i32; 3]) -> bool {
            p[0] == 5 && p[2] == 10 && (200..=209).contains(&p[1])
        }
    }

    /// A client's trident beside honey slides as the server's does
    /// (`AbstractArrow.tick`'s `applyEffectsFromBlocks`, before its drag and
    /// gravity): the values the official 26.3 server gives after one tick
    /// (`projectile honey slide` harness group, 0.72 east of the centre).
    #[test]
    fn a_remote_trident_beside_honey_slides_down_it() {
        let mut trident = ThrownTrident::remote(1, Vec3::new(6.22, 209.0, 10.5), 0.0, 0.0);
        trident.velocity = Vec3::new(0.05, -0.6, 0.0);
        trident.fall_distance = 6.0;
        trident.remote_tick(&Honey, None);
        assert_eq!(
            trident.velocity,
            Vec3::new(0.004650115179577094, -0.1761260036697388, 0.0)
        );
        // `HoneyBlock.doSlideMovement` ends with `resetFallDistance`.
        assert_eq!(trident.fall_distance, 0.0);
        let mut far = ThrownTrident::remote(1, Vec3::new(6.4, 209.0, 10.5), 0.0, 0.0);
        far.velocity = Vec3::new(0.0, -0.6, 0.0);
        far.fall_distance = 6.0;
        far.remote_tick(&Honey, None);
        assert_eq!(
            far.velocity,
            Vec3::new(0.0, -0.6 * f64::from(0.99f32) - 0.05, 0.0)
        );
        assert_eq!(far.fall_distance, 6.0);
        // A returning trident has no physics: `isAffectedByBlocks` skips the
        // honey (review on #14674).
        let mut ghost = ThrownTrident::remote(1, Vec3::new(6.22, 209.0, 10.5), 0.0, 0.0);
        ghost.no_physics = true;
        ghost.velocity = Vec3::new(0.05, -0.6, 0.0);
        ghost.fall_distance = 6.0;
        ghost.remote_tick(&Honey, None);
        assert_eq!(
            ghost.velocity,
            Vec3::new(0.05 * f64::from(0.99f32), -0.6 * f64::from(0.99f32), 0.0)
        );
        assert_eq!(ghost.fall_distance, 6.0);
        // A diagonal move whose enclosing box holds the honey column but whose
        // swept box never touches it (review on #14674): no slide.
        let mut diagonal = ThrownTrident::remote(1, Vec3::new(5.5, 209.5, 6.5), 0.0, 0.0);
        diagonal.velocity = Vec3::new(4.0, -0.5, 4.0);
        diagonal.remote_tick(&Honey, None);
        let drag = f64::from(0.99f32);
        assert_eq!(
            diagonal.velocity,
            Vec3::new(4.0 * drag, -0.5 * drag - 0.05, 4.0 * drag)
        );
    }

    /// The honey column, with every move stopped at y 208.7 by a block
    /// (or, with the flag, by the world border).
    struct HoneyStop(bool);
    impl ProjectileWorld for HoneyStop {
        fn clip(&self, from: Vec3, _: Vec3) -> Option<(Vec3, [i32; 3], [i32; 3])> {
            Some((Vec3::new(from.x, 208.7, from.z), [6, 208, 10], [0, 1, 0]))
        }
        fn clip_with_border_flag(
            &self,
            from: Vec3,
            to: Vec3,
        ) -> (Option<(Vec3, [i32; 3], [i32; 3])>, bool) {
            (self.clip(from, to), self.0)
        }
        fn in_water(&self, _: Aabb) -> bool {
            false
        }
        fn targets(&self) -> &[(Who, Aabb)] {
            &[]
        }
        fn honey(&self, p: [i32; 3]) -> bool {
            Honey.honey(p)
        }
    }

    /// `AbstractArrow.stepMoveAndHit` runs `applyEffectsFromBlocks` up to the
    /// hit before the hit itself: a trident that reaches a block (or the
    /// border) beside honey slides, and its fall resets, first.
    #[test]
    fn a_remote_trident_slides_down_honey_before_its_hit() {
        let hit = |border: bool| {
            let mut trident = ThrownTrident::remote(1, Vec3::new(6.22, 209.0, 10.5), 0.0, 0.0);
            trident.velocity = Vec3::new(0.0, -0.6, 0.0);
            trident.fall_distance = 6.0;
            trident.remote_tick(&HoneyStop(border), None);
            trident
        };
        let block = hit(false);
        assert!(block.in_ground);
        assert_eq!(block.velocity, Vec3::ZERO);
        assert_eq!(block.fall_distance, 0.0);
        let border = hit(true);
        assert!(!border.in_ground);
        assert_eq!(border.velocity, Vec3::new(0.0, -0.1761260036697388, 0.0));
        assert_eq!(border.fall_distance, 0.0);
    }

    /// Solid below y 100.
    struct Solid;
    impl ProjectileWorld for Solid {
        fn clip(&self, _: Vec3, _: Vec3) -> Option<(Vec3, [i32; 3], [i32; 3])> {
            None
        }
        fn in_water(&self, _: Aabb) -> bool {
            false
        }
        fn targets(&self) -> &[(Who, Aabb)] {
            &[]
        }
        fn inside_collision(&self, at: Vec3) -> bool {
            at.y < 100.0
        }
    }

    /// `AbstractArrow.tick` runs on a guest too: a position inside a collision
    /// box stops the trident where it is, unless it flies without physics.
    #[test]
    fn a_remote_trident_inside_a_block_stops() {
        let start = Vec3::new(0.5, 99.5, 0.5);
        let mut trident = ThrownTrident::remote(1, start, 0.0, 0.0);
        trident.velocity = Vec3::new(0.5, 0.0, 0.0);
        trident.remote_tick(&Solid, None);
        assert!(trident.in_ground);
        assert_eq!((trident.position, trident.velocity), (start, Vec3::ZERO));

        let mut ghost = ThrownTrident::remote(2, start, 0.0, 0.0);
        ghost.no_physics = true;
        ghost.velocity = Vec3::new(0.5, 0.0, 0.0);
        ghost.remote_tick(&Solid, None);
        assert!(!ghost.in_ground);
        assert_eq!(ghost.position, Vec3::new(1.0, 99.5, 0.5));
    }

    /// `AbstractArrow.onSyncedDataUpdated`: stopping starts a shake of 7, but
    /// not on the first tick, not over a running shake, and not when it was
    /// stuck already.
    #[test]
    fn stopping_inside_a_block_starts_the_shake_once_it_has_flown() {
        let flown = || {
            let mut t = ThrownTrident::remote(1, Vec3::new(0.5, 99.5, 0.5), 0.0, 0.0);
            t.first_tick = false;
            t
        };
        let mut t = flown();
        t.settle_inside_block(true);
        assert_eq!(t.shake, 7);

        let mut first = flown();
        first.first_tick = true;
        first.settle_inside_block(true);
        assert_eq!((first.in_ground, first.shake), (true, 0));

        let mut shaking = flown();
        shaking.shake = 3;
        shaking.settle_inside_block(true);
        assert_eq!(shaking.shake, 3);

        let mut stuck = flown();
        stuck.in_ground = true;
        stuck.settle_inside_block(true);
        assert_eq!(stuck.shake, 0);
    }

    /// A block hit a mod canceled leaves the trident flying while it stays
    /// inside that shape; once out, the next shape stops it again.
    #[test]
    fn a_canceled_hit_flies_on_until_it_leaves_the_shape() {
        let mut t = ThrownTrident::remote(1, Vec3::new(0.5, 99.5, 0.5), 0.0, 0.0);
        t.velocity = Vec3::new(0.5, 0.0, 0.0);
        t.canceled_impact_inside = true;
        t.settle_inside_block(true);
        assert!(!t.in_ground);
        assert_eq!(t.velocity, Vec3::new(0.5, 0.0, 0.0));
        t.settle_inside_block(false);
        assert!(!t.canceled_impact_inside);
        t.settle_inside_block(true);
        assert!(t.in_ground);
    }

    /// `ThrownTrident.tick`: a returning Loyalty trident whose owner is not
    /// a player is discarded within `getBbWidth() + 1.0` of the owner's eye
    /// (a drowned's width is 0.6, so 1.6 blocks); a player's return never
    /// discards here, because the pickup takes it.
    #[test]
    fn a_returning_trident_is_discarded_at_a_mob_owners_eye_not_a_players() {
        use super::ReturnOwner;
        let loyal = |at: Vec3| {
            let mut t = ThrownTrident::remote(1, at, 0.0, 0.0);
            (t.loyalty, t.dealt_damage) = (3, true);
            t
        };
        let mob = ReturnOwner {
            eye: Vec3::ZERO,
            width: Some(0.6),
        };
        let mut near = loyal(Vec3::new(1.5, 0.0, 0.0));
        assert!(near.remote_tick(&Air, Some(mob)), "1.5 < 0.6 + 1.0");
        let mut edge = loyal(Vec3::new(1.6, 0.0, 0.0));
        assert!(!edge.remote_tick(&Air, Some(mob)), "1.6 is not within 1.6");
        assert!(edge.no_physics, "pulled home instead");
        let player = ReturnOwner {
            eye: Vec3::ZERO,
            width: None,
        };
        let mut home = loyal(Vec3::new(0.5, 0.0, 0.0));
        assert!(!home.remote_tick(&Air, Some(player)));
        assert!(home.no_physics);
    }

    /// `ThrownTrident.tick`'s client Loyalty lift sets `yOld = getY()`
    /// after raising the trident: the previous position's y follows the
    /// lift (10 * 0.015 * loyalty 3 = 0.45), while x/z stay at tick start.
    #[test]
    fn a_returning_tridents_previous_y_follows_the_loyalty_lift() {
        use super::ReturnOwner;
        let mut t = ThrownTrident::remote(1, Vec3::new(2.0, 0.0, 3.0), 0.0, 0.0);
        (t.loyalty, t.dealt_damage) = (3, true);
        let player = ReturnOwner {
            eye: Vec3::new(2.0, 10.0, 3.0),
            width: None,
        };
        assert!(!t.remote_tick(&Air, Some(player)));
        assert_eq!(t.previous, Vec3::new(2.0, 10.0 * 0.015 * 3.0, 3.0));
    }

    #[test]
    fn remote_trident_waits_for_a_non_self_move_to_leave_its_block() {
        let mut trident = ThrownTrident::remote(1, Vec3::new(0.5, 100.0, 0.5), 0.0, 0.0);
        trident.in_ground = true;
        trident.velocity = Vec3::new(1.0, -2.0, 3.0);
        trident.remote_tick(&Air, None);
        assert!(trident.in_ground);
        assert_eq!(trident.velocity, Vec3::new(1.0, -2.0, 3.0));
    }

    #[test]
    fn piston_move_releases_a_stuck_trident_with_start_falling_velocity() {
        let mut trident = ThrownTrident::remote(1, Vec3::new(0.5, 100.0, 0.5), 0.0, 0.0);
        trident.in_ground = true;
        trident.velocity = Vec3::new(1.0, -2.0, 3.0);
        let mut random = trident.random.clone();
        let expected =
            horizon_client::projectiles::start_falling_velocity(trident.velocity, &mut random);

        trident.move_by_piston(Vec3::new(0.5, 0.0, 0.0));
        assert!(trident.piston_release_bounds().is_some());
        trident.release_after_piston(false);
        assert!(trident.in_ground);
        assert_eq!(trident.velocity, Vec3::new(1.0, -2.0, 3.0));

        trident.release_after_piston(true);
        assert!(!trident.in_ground);
        assert_eq!(trident.velocity, expected);
        assert!(trident.needs_sync);
        assert!(trident.piston_release_bounds().is_none());
    }

    /// A `/data` load naming a new `Owner` replaces the live owner: the
    /// tracked id Loyalty returned to and the guest attribution of the old
    /// owner must not survive it.
    #[test]
    fn a_load_naming_a_new_owner_clears_the_stale_tracked_owner() {
        use horizon_core::nbt::Tag;
        let registry = stone_registry();
        let mut t = ThrownTrident::remote(1, Vec3::ZERO, 0.0, 0.0);
        (t.owner, t.guest, t.owner_uuid) = (42, Some(7), Some([9; 4]));
        let tag = Tag::compound([
            ("Pos", Tag::List(vec![Tag::Double(0); 3])),
            ("Owner", Tag::IntArray(vec![1, 2, 3, 4])),
        ]);
        let n = horizon_client::entity_nbt::trident_from_nbt(&tag).unwrap();
        t.load_nbt(n, &tag, &registry);
        assert_eq!(t.owner_uuid, Some([1, 2, 3, 4]));
        assert_eq!((t.owner, t.guest), (0, None));
    }

    /// `segment_box` (production: `BedrockTrident::swept_hit`): the entry fraction
    /// of a crossing segment, 0 from inside, and no entry for a parallel
    /// miss, a box past the segment's end or behind it, or a non-finite
    /// step; a tiny but nonzero step still enters a box within it.
    #[test]
    fn segment_box_reports_only_real_entries() {
        let unit = Aabb::new(Vec3::ZERO, Vec3::new(1.0, 1.0, 1.0));
        let at = |x: f64| Vec3::new(x, 0.5, 0.5);
        assert_eq!(super::segment_box(at(-1.0), Vec3::new(4.0, 0.0, 0.0), unit), Some(0.25));
        assert_eq!(super::segment_box(at(0.5), Vec3::new(4.0, 0.0, 0.0), unit), Some(0.0));
        // Parallel, beside the box.
        assert_eq!(
            super::segment_box(Vec3::new(-1.0, 2.0, 0.5), Vec3::new(4.0, 0.0, 0.0), unit),
            None
        );
        // The box starts past the segment's end, and behind its start.
        assert_eq!(super::segment_box(at(-2.0), Vec3::new(1.0, 0.0, 0.0), unit), None);
        assert_eq!(super::segment_box(at(2.0), Vec3::new(1.0, 0.0, 0.0), unit), None);
        // A step below the old 1e-12 epsilon still crosses into the box.
        assert_eq!(
            super::segment_box(at(-5.0e-14), Vec3::new(1.0e-13, 0.0, 0.0), unit),
            Some(0.5)
        );
        assert_eq!(
            super::segment_box(at(-1.0), Vec3::new(f64::NAN, 0.0, 0.0), unit),
            None
        );
    }

    /// The cheap axis reject in `segment_box` (and its early slab
    /// exit) must not change any verdict: a far box still misses, an
    /// endpoint exactly on a face and a start exactly on the far
    /// face still count as entries, a corner graze (`t0 == t1`)
    /// still enters, and a diagonal whose x-slab interval ends
    /// before its y-slab interval begins still misses.
    #[test]
    fn segment_box_cheap_reject_keeps_boundary_entries() {
        let unit = Aabb::new(Vec3::ZERO, Vec3::new(1.0, 1.0, 1.0));
        let at = |x: f64| Vec3::new(x, 0.5, 0.5);
        // Nowhere near the move: rejected without the slab math.
        assert_eq!(super::segment_box(at(-100.0), Vec3::new(1.0, 0.0, 0.0), unit), None);
        assert_eq!(
            super::segment_box(Vec3::new(0.5, 100.0, 0.5), Vec3::new(0.0, 1.0, 0.0), unit),
            None
        );
        // Endpoint exactly on the near face: entry at t = 1.
        assert_eq!(super::segment_box(at(-1.0), Vec3::new(1.0, 0.0, 0.0), unit), Some(1.0));
        // Start exactly on the far face, moving away: entry at t = 0,
        // also with the infinite step the overflow case produces.
        assert_eq!(super::segment_box(at(1.0), Vec3::new(1.0, 0.0, 0.0), unit), Some(0.0));
        assert_eq!(
            super::segment_box(at(1.0), Vec3::new(f64::INFINITY, 0.0, 0.0), unit),
            Some(0.0)
        );
        // Corner graze through (0, 1): the x and y intervals touch
        // at t = 0.5, which is an entry, not a miss.
        assert_eq!(
            super::segment_box(Vec3::new(-1.0, 2.0, 0.5), Vec3::new(2.0, -2.0, 0.0), unit),
            Some(0.5)
        );
        // Diagonal passing over the box: x interval [0.25, 0.5]
        // ends before the y interval [1, 2] begins.
        assert_eq!(
            super::segment_box(Vec3::new(-1.0, 2.0, 0.5), Vec3::new(4.0, -1.0, 0.0), unit),
            None
        );
    }

    /// An origin already inside one axis's slab skips that axis's
    /// entry division (the entry fraction is at most 0 and `t0`
    /// never drops below 0), so the axis's exit bound alone must
    /// keep deciding: a crossing whose other axis enters before
    /// the exit still hits at that entry, one entering only after
    /// the exit still misses, an origin on the exit face leaves
    /// at once, and an exit whose slab difference overflows still
    /// bounds nothing it should not.
    #[test]
    fn segment_box_origin_inside_an_axis_keeps_the_exit_bound() {
        let unit = Aabb::new(Vec3::ZERO, Vec3::new(1.0, 1.0, 1.0));
        // Inside x/z, entering through y from below and above.
        assert_eq!(
            super::segment_box(Vec3::new(0.5, -1.0, 0.5), Vec3::new(0.0, 4.0, 0.0), unit),
            Some(0.25)
        );
        assert_eq!(
            super::segment_box(Vec3::new(0.5, 2.0, 0.5), Vec3::new(0.0, -4.0, 0.0), unit),
            Some(0.25)
        );
        // Inside x but leaving it (either direction) before y is
        // entered: the exit bound still misses the box.
        assert_eq!(
            super::segment_box(Vec3::new(0.9, -1.0, 0.5), Vec3::new(1.0, 4.0, 0.0), unit),
            None
        );
        assert_eq!(
            super::segment_box(Vec3::new(0.1, -1.0, 0.5), Vec3::new(-1.0, 4.0, 0.0), unit),
            None
        );
        // Leaving x only after y is entered: entry is y's 0.25.
        assert_eq!(
            super::segment_box(Vec3::new(0.5, -1.0, 0.5), Vec3::new(1.0, 4.0, 0.0), unit),
            Some(0.25)
        );
        // On the exit face itself: gone at t = 0, so a later y
        // entry misses, while already inside y it is an entry.
        assert_eq!(
            super::segment_box(Vec3::new(1.0, -1.0, 0.5), Vec3::new(1.0, 4.0, 0.0), unit),
            None
        );
        assert_eq!(
            super::segment_box(Vec3::new(1.0, 0.5, 0.5), Vec3::new(1.0, 0.0, 0.0), unit),
            Some(0.0)
        );
        // Inside a huge x slab whose exit difference overflows:
        // the divided-separately exit (2.7) bounds nothing, and
        // y's entry still decides.
        let huge = Aabb::new(
            Vec3::new(-1.7e308, 0.0, 0.0),
            Vec3::new(1.7e308, 1.0, 1.0),
        );
        assert_eq!(
            super::segment_box(
                Vec3::new(-1.0e308, -1.0, 0.5),
                Vec3::new(1.0e308, 4.0, 0.0),
                huge
            ),
            Some(0.25)
        );
        // The same verdicts through the production entry.
        assert!(super::BedrockTrident::swept_hit(
            [0.5, -1.0, 0.5],
            [0.5, 3.0, 0.5],
            [0.0, 0.0, 0.0],
            [1.0, 1.0, 1.0]
        ));
        assert!(!super::BedrockTrident::swept_hit(
            [0.9, -1.0, 0.5],
            [1.9, 3.0, 0.5],
            [0.0, 0.0, 0.0],
            [1.0, 1.0, 1.0]
        ));
    }

    /// The cheap reject runs ahead of the finite scan (the hot
    /// path: every mob/player box, every tick), so it must not
    /// change a verdict for non-finite inputs: a NaN step misses
    /// from before the near face, past the far face, and inside
    /// the box (the spelled-out reject comparisons defer all
    /// three to the finite scan), a NaN origin and a NaN/infinite
    /// box face miss, and a finite crossing still enters at its
    /// fraction.
    #[test]
    fn segment_box_reject_first_keeps_non_finite_misses() {
        let unit = Aabb::new(Vec3::ZERO, Vec3::new(1.0, 1.0, 1.0));
        let at = |x: f64| Vec3::new(x, 0.5, 0.5);
        assert_eq!(
            super::segment_box(at(-1.0), Vec3::new(f64::NAN, 0.0, 0.0), unit),
            None
        );
        assert_eq!(
            super::segment_box(at(2.0), Vec3::new(f64::NAN, 0.0, 0.0), unit),
            None
        );
        // The same NaN step through the production entry: a NaN
        // endpoint misses toward the box and past it alike.
        assert!(!super::BedrockTrident::swept_hit(
            [-1.0, 0.5, 0.5],
            [f64::NAN, 0.5, 0.5],
            [0.0, 0.0, 0.0],
            [1.0, 1.0, 1.0]
        ));
        assert!(!super::BedrockTrident::swept_hit(
            [2.0, 0.5, 0.5],
            [f64::NAN, 0.5, 0.5],
            [0.0, 0.0, 0.0],
            [1.0, 1.0, 1.0]
        ));
        assert_eq!(
            super::segment_box(at(0.5), Vec3::new(f64::NAN, 0.0, 0.0), unit),
            None
        );
        assert_eq!(
            super::segment_box(at(f64::NAN), Vec3::new(4.0, 0.0, 0.0), unit),
            None
        );
        let nan_face = Aabb::new(Vec3::new(f64::NAN, 0.0, 0.0), Vec3::new(1.0, 1.0, 1.0));
        assert_eq!(
            super::segment_box(at(-1.0), Vec3::new(4.0, 0.0, 0.0), nan_face),
            None
        );
        let inf_face =
            Aabb::new(Vec3::ZERO, Vec3::new(f64::INFINITY, 1.0, 1.0));
        assert_eq!(
            super::segment_box(at(-1.0), Vec3::new(4.0, 0.0, 0.0), inf_face),
            None
        );
        assert_eq!(
            super::segment_box(at(-1.0), Vec3::new(4.0, 0.0, 0.0), unit),
            Some(0.25)
        );
    }

    /// Finite endpoints at opposite extremes overflow the swept step
    /// to infinity; the segment still crosses the box between them
    /// (it used to miss outright), while an infinite step away from
    /// the box, and a NaN endpoint, still miss.
    #[test]
    fn swept_hit_survives_an_overflowing_step() {
        use super::BedrockTrident;
        assert!(BedrockTrident::swept_hit(
            [-1.0e308, 0.5, 0.5], [1.0e308, 0.5, 0.5],
            [0.0, 0.0, 0.0], [1.0, 1.0, 1.0]));
        assert!(BedrockTrident::swept_hit(
            [1.0e308, 0.5, 0.5], [-1.0e308, 0.5, 0.5],
            [0.0, 0.0, 0.0], [1.0, 1.0, 1.0]));
        // A box near the far endpoint is crossed too: against a step
        // clamped to `f64::MAX` its entry fraction exceeds 1 (and the
        // slab difference overflows), so it used to miss in both
        // directions even though the segment ends past it.
        assert!(BedrockTrident::swept_hit(
            [-1.0e308, 0.5, 0.5], [1.0e308, 0.5, 0.5],
            [9.0e307, 0.0, 0.0], [1.0e308, 1.0, 1.0]));
        assert!(BedrockTrident::swept_hit(
            [1.0e308, 0.5, 0.5], [-1.0e308, 0.5, 0.5],
            [-1.0e308, 0.0, 0.0], [-9.0e307, 1.0, 1.0]));
        // Beside the box on a parallel axis: still a miss.
        assert!(!BedrockTrident::swept_hit(
            [-1.0e308, 2.5, 0.5], [1.0e308, 2.5, 0.5],
            [0.0, 0.0, 0.0], [1.0, 1.0, 1.0]));
        let unit = Aabb::new(Vec3::ZERO, Vec3::new(1.0, 1.0, 1.0));
        // An infinite step pointing away from the box misses it.
        assert_eq!(
            super::segment_box(
                Vec3::new(2.0, 0.5, 0.5),
                Vec3::new(f64::INFINITY, 0.0, 0.0),
                unit),
            None
        );
        assert!(!BedrockTrident::swept_hit(
            [f64::NAN, 0.5, 0.5], [3.0, 0.5, 0.5],
            [0.0, 0.0, 0.0], [1.0, 1.0, 1.0]));
        // A directly infinite endpoint is not the finite-overflow
        // case: it misses toward, against, and from inside the box,
        // instead of `segment_box`'s infinite-step `t = 0` entry.
        assert!(!BedrockTrident::swept_hit(
            [-1.0, 0.5, 0.5], [f64::INFINITY, 0.5, 0.5],
            [0.0, 0.0, 0.0], [1.0, 1.0, 1.0]));
        assert!(!BedrockTrident::swept_hit(
            [2.0, 0.5, 0.5], [f64::NEG_INFINITY, 0.5, 0.5],
            [0.0, 0.0, 0.0], [1.0, 1.0, 1.0]));
        assert!(!BedrockTrident::swept_hit(
            [0.5, 0.5, 0.5], [f64::INFINITY, 0.5, 0.5],
            [0.0, 0.0, 0.0], [1.0, 1.0, 1.0]));
    }

    /// An overflowing step must not lose where along the move the
    /// other axes enter the box: from (-1e308, 0) to (1e308, 1) the
    /// segment is at y ~0.5 when it passes x 100..101, so a box there
    /// at y 0.9..1 is missed (the infinite x step used to impose no
    /// bound and report a hit), while the same y range near the far
    /// endpoint, where y really is 0.95..1, is hit. A directly
    /// infinite step likewise only crosses at `t = 0`: a late y entry
    /// misses, an already-inside y hits at the start.
    #[test]
    fn swept_hit_overflowing_step_keeps_other_axes_timing() {
        use super::BedrockTrident;
        assert!(!BedrockTrident::swept_hit(
            [-1.0e308, 0.0, 0.5], [1.0e308, 1.0, 0.5],
            [100.0, 0.9, 0.0], [101.0, 1.0, 1.0]));
        assert!(BedrockTrident::swept_hit(
            [-1.0e308, 0.0, 0.5], [1.0e308, 1.0, 0.5],
            [9.0e307, 0.9, 0.0], [1.0e308, 1.0, 1.0]));
        // Mirrored: the far-endpoint box in the negative direction.
        assert!(!BedrockTrident::swept_hit(
            [1.0e308, 0.0, 0.5], [-1.0e308, 1.0, 0.5],
            [-101.0, 0.9, 0.0], [-100.0, 1.0, 1.0]));
        assert!(BedrockTrident::swept_hit(
            [1.0e308, 0.0, 0.5], [-1.0e308, 1.0, 0.5],
            [-1.0e308, 0.9, 0.0], [-9.0e307, 1.0, 1.0]));
        let unit = Aabb::new(Vec3::ZERO, Vec3::new(1.0, 1.0, 1.0));
        assert_eq!(
            super::segment_box(
                Vec3::new(-1.0, -0.9, 0.5),
                Vec3::new(f64::INFINITY, 1.0, 0.0),
                unit),
            None
        );
        assert_eq!(
            super::segment_box(
                Vec3::new(-1.0, 0.5, 0.5),
                Vec3::new(f64::INFINITY, 1.0, 0.0),
                unit),
            Some(0.0)
        );
    }

    /// The overflowing-step rescale halves only the overflowing
    /// axis: halving every axis rounded a subnormal box face on a
    /// quiet axis to 0, so a segment at exactly 0 there read as
    /// inside a box whose near face is the smallest subnormal,
    /// which it passes under. On the face itself it still hits,
    /// and the overflowing axis still crosses its box.
    #[test]
    fn swept_hit_overflowing_step_keeps_subnormal_faces_on_quiet_axes() {
        use super::BedrockTrident;
        let tiny = f64::from_bits(1);
        let tiny2 = f64::from_bits(2);
        assert!(!BedrockTrident::swept_hit(
            [-1.0e308, 0.0, 0.5], [1.0e308, 0.0, 0.5],
            [0.0, tiny, 0.0], [1.0, tiny2, 1.0]));
        assert!(BedrockTrident::swept_hit(
            [-1.0e308, tiny, 0.5], [1.0e308, tiny, 0.5],
            [0.0, tiny, 0.0], [1.0, tiny2, 1.0]));
        // Mirrored direction, subnormal face on z instead of y.
        assert!(!BedrockTrident::swept_hit(
            [1.0e308, 0.5, 0.0], [-1.0e308, 0.5, 0.0],
            [0.0, 0.0, tiny], [1.0, 1.0, tiny2]));
    }

    /// `swept_hit`'s ordered-box fast path (raw arrays, no
    /// `Aabb::new` re-sort) must keep every verdict of the sorting
    /// path: an ordered box hit and missed, a zero-size box on the
    /// segment, an inverted box still normalized into a hit, and
    /// NaN faces/endpoints still missing.
    #[test]
    fn swept_hit_ordered_fast_path_keeps_inverted_and_nan_verdicts() {
        use super::BedrockTrident;
        let (from, to) = ([-1.0, 0.5, 0.5], [2.0, 0.5, 0.5]);
        // Ordered box: crossed, and passed beside.
        assert!(BedrockTrident::swept_hit(
            from, to, [0.0, 0.0, 0.0], [1.0, 1.0, 1.0]));
        assert!(!BedrockTrident::swept_hit(
            from, to, [0.0, 2.0, 0.0], [1.0, 3.0, 1.0]));
        // Zero-size box exactly on the segment, and the
        // `(+0.0, -0.0)` face pair the sort would swap.
        assert!(BedrockTrident::swept_hit(
            from, to, [0.5, 0.5, 0.5], [0.5, 0.5, 0.5]));
        assert!(BedrockTrident::swept_hit(
            [-1.0, 0.0, 0.5], [2.0, 0.0, 0.5],
            [0.0, 0.0, 0.0], [1.0, -0.0, 1.0]));
        // Inverted on every axis: sorted per axis into the same
        // unit box, so it still hits; inverted and beside still
        // misses.
        assert!(BedrockTrident::swept_hit(
            from, to, [1.0, 1.0, 1.0], [0.0, 0.0, 0.0]));
        assert!(!BedrockTrident::swept_hit(
            from, to, [1.0, 3.0, 1.0], [0.0, 2.0, 0.0]));
        // NaN face or endpoint misses, ordered or not.
        assert!(!BedrockTrident::swept_hit(
            from, to, [f64::NAN, 0.0, 0.0], [1.0, 1.0, 1.0]));
        assert!(!BedrockTrident::swept_hit(
            from, to, [0.0, 0.0, 0.0], [1.0, f64::NAN, 1.0]));
        assert!(!BedrockTrident::swept_hit(
            [f64::NAN, 0.5, 0.5], to, [0.0, 0.0, 0.0], [1.0, 1.0, 1.0]));
    }

    /// An endpoint exactly on a face is a hit even when the
    /// `from + (to - from)` reconstruction rounds short of the
    /// face: from -0.82 to 1.0 rebuilds as 0.9999999999999999,
    /// and the cheap reject that read the reconstruction missed
    /// the box whose near face the endpoint plainly touches.
    /// The reject now reads the real endpoint, in both
    /// directions and for an inverted box; an endpoint a hair
    /// short of the face still misses.
    #[test]
    fn swept_hit_endpoint_on_a_face_survives_step_rounding() {
        use super::BedrockTrident;
        assert!(BedrockTrident::swept_hit(
            [-0.82, 0.5, 0.5], [1.0, 0.5, 0.5],
            [1.0, 0.0, 0.0], [2.0, 1.0, 1.0]));
        assert!(BedrockTrident::swept_hit(
            [0.82, 0.5, 0.5], [-1.0, 0.5, 0.5],
            [-2.0, 0.0, 0.0], [-1.0, 1.0, 1.0]));
        // Inverted faces sort into the same box and still hit.
        assert!(BedrockTrident::swept_hit(
            [-0.82, 0.5, 0.5], [1.0, 0.5, 0.5],
            [2.0, 1.0, 1.0], [1.0, 0.0, 0.0]));
        // A hair short of the face is still a miss.
        assert!(!BedrockTrident::swept_hit(
            [-0.82, 0.5, 0.5], [0.9999999999999999, 0.5, 0.5],
            [1.0, 0.0, 0.0], [2.0, 1.0, 1.0]));
    }

    /// The endpoint-inside fast path in `swept_hit` (no slab
    /// divisions when the move starts or ends inside the box)
    /// keeps every verdict: an endpoint inside hits head-on,
    /// diagonally into a corner, from a start already inside,
    /// and in an inverted box, while a NaN/infinite other
    /// endpoint (either end inside) and an infinite box face
    /// (either face, either end inside) still miss, and a
    /// bbox-overlapping diagonal that passes the corner still
    /// misses.
    #[test]
    fn swept_hit_endpoint_inside_fast_path_keeps_verdicts() {
        use super::BedrockTrident;
        let (lo, hi) = ([0.0, 0.0, 0.0], [1.0, 1.0, 1.0]);
        // Ends inside, head-on and diagonally into the corner.
        assert!(BedrockTrident::swept_hit(
            [-1.0, 0.5, 0.5], [0.5, 0.5, 0.5], lo, hi));
        assert!(BedrockTrident::swept_hit(
            [-1.0, -1.0, 0.5], [0.25, 0.25, 0.5], lo, hi));
        // Starts inside, leaves in any direction.
        assert!(BedrockTrident::swept_hit(
            [0.5, 0.5, 0.5], [3.0, 0.5, 0.5], lo, hi));
        assert!(BedrockTrident::swept_hit(
            [0.5, 0.5, 0.5], [0.5, 0.5, 0.5], lo, hi));
        // An endpoint inside an inverted box still hits: the
        // faces sort before the inside test reads them.
        assert!(BedrockTrident::swept_hit(
            [-1.0, 0.5, 0.5], [0.5, 0.5, 0.5], hi, lo));
        // Non-finite verdicts still miss, whichever end is
        // inside: the inside endpoint's own finiteness follows
        // from the faces, so these pin the faces and the other
        // endpoint as the checks that must not be skipped.
        assert!(!BedrockTrident::swept_hit(
            [f64::NAN, 0.5, 0.5], [0.5, 0.5, 0.5], lo, hi));
        assert!(!BedrockTrident::swept_hit(
            [f64::INFINITY, 0.5, 0.5], [0.5, 0.5, 0.5], lo, hi));
        assert!(!BedrockTrident::swept_hit(
            [0.5, 0.5, 0.5], [f64::INFINITY, 0.5, 0.5], lo, hi));
        assert!(!BedrockTrident::swept_hit(
            [0.5, 0.5, 0.5], [f64::NAN, 0.5, 0.5], lo, hi));
        assert!(!BedrockTrident::swept_hit(
            [-1.0, 0.5, 0.5], [0.5, 0.5, 0.5],
            lo, [f64::INFINITY, 1.0, 1.0]));
        assert!(!BedrockTrident::swept_hit(
            [-1.0, 0.5, 0.5], [0.5, 0.5, 0.5],
            [f64::NEG_INFINITY, 0.0, 0.0], hi));
        assert!(!BedrockTrident::swept_hit(
            [0.5, 0.5, 0.5], [3.0, 0.5, 0.5],
            lo, [f64::INFINITY, 1.0, 1.0]));
        assert!(!BedrockTrident::swept_hit(
            [0.5, 0.5, 0.5], [3.0, 0.5, 0.5],
            [f64::NEG_INFINITY, 0.0, 0.0], hi));
        // Bbox overlaps but the diagonal passes the corner.
        assert!(!BedrockTrident::swept_hit(
            [-1.0, 2.0, 0.5], [3.0, 1.0, 0.5], lo, hi));
    }

    #[test]
    fn bedrock_trident_sticks_returns_and_never_despawns() {
        use super::{BedrockTrident, StuckOutcome};
        let mut loyal = BedrockTrident::thrown(3, true);
        assert_eq!(loyal.stick(), "item.trident.hit_ground");
        assert_eq!(loyal.stick(), "entity.arrow.hit");
        for _ in 0..5 {
            assert_eq!(loyal.tick_stuck(true), StuckOutcome::Stay);
        }
        assert_eq!(loyal.tick_stuck(true), StuckOutcome::Return);
        assert!(loyal.returning);
        // Flight: drag then gravity; returning flies without gravity.
        let v = BedrockTrident::thrown(0, true).flight_velocity([1.0, 1.0, 0.0]);
        assert!((v[1] - (f64::from(0.99f32) - 0.05)).abs() < 1e-12);
        let rv = loyal.flight_velocity([1.0, 1.0, 0.0]);
        assert!((rv[1] - f64::from(0.99f32)).abs() < 1e-12);
        // A Bedrock thrown trident never despawns: the 1200-life
        // despawn is Java's rule. A plain stuck trident past it, and
        // a pickup-disallowed (mob-thrown) one stuck far longer,
        // both stay for pickup / Loyalty instead of vanishing.
        let mut plain = BedrockTrident::thrown(0, true);
        for _ in 0..1200 {
            assert_eq!(plain.tick_stuck(false), StuckOutcome::Stay);
        }
        let mut mob_thrown = BedrockTrident::thrown(0, false);
        for _ in 0..5000 {
            assert_eq!(mob_thrown.tick_stuck(false), StuckOutcome::Stay);
        }
        // Entity hit: loyalty bounces off reversed at
        // (-0.01, -0.1, -0.01) and keeps flying, plain drops.
        assert_eq!(
            BedrockTrident::thrown(1, true).hit_entity_velocity([2.0, -1.0, 0.5]),
            Some([-0.02, 0.1, -0.005]));
        assert_eq!(
            BedrockTrident::thrown(0, true).hit_entity_velocity([2.0, -1.0, 0.5]),
            None);
        // Loyalty clamp is the single owner's, both ends.
        let mut clamped = BedrockTrident::thrown(0, true);
        clamped.set_loyalty(200);
        assert_eq!(clamped.loyalty, 127);
        clamped.set_loyalty(-3);
        assert_eq!(clamped.loyalty, 0);
        // Impaling (Bedrock wet rule, not Java's aquatic list):
        // +2.5/level rounded down vs any wet mob or player; a dry
        // target (even an aquatic mob on land) takes the plain 8.0,
        // and the level clamp is the single owner's, both ends.
        let mut imp = BedrockTrident::thrown(0, true);
        assert_eq!(imp.hit_damage(true), 8.0);
        imp.set_impaling(1);
        assert_eq!(imp.hit_damage(true), 10.0);
        imp.set_impaling(3);
        assert_eq!(imp.hit_damage(true), 15.0);
        imp.set_impaling(5);
        assert_eq!(imp.hit_damage(true), 20.0);
        assert_eq!(imp.hit_damage(false), 8.0);
        imp.set_impaling(-2);
        assert_eq!(imp.hit_damage(true), 8.0);
        imp.set_impaling(200);
        assert_eq!(imp.impaling, 127);
        // Channeling: lightning only on a thundering, sky-visible
        // entity hit; the level clamp is the single owner's.
        let mut chan = BedrockTrident::thrown(0, true);
        assert!(!chan.channeling_strikes(true, true));
        chan.set_channeling(1);
        assert!(chan.channeling_strikes(true, true));
        assert!(!chan.channeling_strikes(false, true));
        assert!(!chan.channeling_strikes(true, false));
        chan.set_channeling(-1);
        assert_eq!(chan.channeling, 0);
        chan.set_channeling(200);
        assert_eq!(chan.channeling, 127);
        // Stuck fall: the stuck cell holding solid keeps it, removal
        // releases it with scaled velocity and restarted stuck
        // count; no
        // recorded cell never falls.
        let mut stuck = BedrockTrident::thrown(0, true);
        stuck.in_ground_time = 1199;
        assert!(!stuck.should_fall(|_| false));
        stuck.stuck_cell = Some([0, 63, 0]);
        assert!(!stuck.should_fall(|c| c == [0, 63, 0]));
        assert!(stuck.should_fall(|_| false));
        assert_eq!(
            stuck.start_falling_velocity([1.0, 1.0, 1.0], [0.5, 0.25, 1.0]),
            [f64::from(0.5f32 * 0.2), f64::from(0.25f32 * 0.2), f64::from(0.2f32)]);
        assert_eq!(stuck.in_ground_time, 0);
        assert!(!stuck.returning);
        let mut loyal_fall = BedrockTrident::thrown(2, true);
        loyal_fall.dealt_damage = true;
        loyal_fall.start_falling_velocity([0.0; 3], [0.5; 3]);
        assert!(loyal_fall.returning, "loyalty calls it back mid-fall");
        // Block removed on the very tick Loyalty's return falls due
        // (stuck count already past 4, damage not yet counted dealt
        // because the caller checks should_fall before tick_stuck):
        // the return is due that tick, so the trident is called
        // back instead of dropping as a fresh stick and waiting out
        // another stuck count. One tick earlier (count 4) the
        // return is not due and it still just falls.
        let mut due = BedrockTrident::thrown(2, true);
        due.in_ground_time = 5;
        due.start_falling_velocity([0.0; 3], [0.5; 3]);
        assert!(due.returning, "due Loyalty return survives block removal");
        assert!(due.dealt_damage);
        let mut early = BedrockTrident::thrown(2, true);
        early.in_ground_time = 4;
        early.start_falling_velocity([0.0; 3], [0.5; 3]);
        assert!(!early.returning, "count 4 is not due yet");
        assert!(!early.dealt_damage);
        // Breeze deflects once per breeze, at half speed reversed.
        let mut d = BedrockTrident::thrown(0, true);
        assert_eq!(d.breeze_deflect_velocity([2.0, -1.0, 0.5], 7),
                   Some([-1.0, 0.5, -0.25]));
        assert_eq!(d.breeze_deflect_velocity([2.0, -1.0, 0.5], 7), None);
        // Swept hit crosses a box the endpoints both miss.
        assert!(BedrockTrident::swept_hit(
            [0.0, 0.5, 0.5], [3.0, 0.5, 0.5],
            [1.0, 0.0, 0.0], [2.0, 1.0, 1.0]));
        assert!(!BedrockTrident::swept_hit(
            [0.0, 2.5, 0.5], [3.0, 2.5, 0.5],
            [1.0, 0.0, 0.0], [2.0, 1.0, 1.0]));
        // Return tick moves toward the owner and arrives close in.
        let mut r = BedrockTrident::thrown(3, true);
        r.returning = true;
        let (pos, _, arrived) =
            r.return_tick([0.5, 0.0, 0.0], [0.0; 3], [0.0, 1.62, 0.0], 1.6);
        assert!(arrived && pos[0] < 0.5);
        // Non-finite flight state must not make an immortal trident:
        // velocity components read as rest (gravity still applies),
        // start-falling draws clamp to the nextFloat range, and a
        // lost return position recovers at the owner's eye.
        let rest = BedrockTrident::thrown(0, true)
            .flight_velocity([f64::NAN, f64::INFINITY, 1.0]);
        assert_eq!(rest[0], 0.0);
        assert_eq!(rest[1], -0.05);
        assert!(rest.iter().all(|c| c.is_finite()));
        let mut falling = BedrockTrident::thrown(0, true);
        assert_eq!(
            falling.start_falling_velocity([1.0, 1.0, 1.0], [f32::NAN, 2.0, -1.0]),
            [0.0, f64::from(0.2f32), 0.0]
        );
        let mut lost = BedrockTrident::thrown(3, true);
        lost.returning = true;
        let (pos, vel, arrived) = lost.return_tick(
            [f64::NAN, 64.0, 0.0], [f64::INFINITY; 3], [10.0, 64.0, 0.0], 1.6);
        assert!(arrived, "recovered at the eye: {pos:?}");
        assert!(pos.iter().chain(&vel).all(|c| c.is_finite()));
        // A non-finite / non-positive arrival radius (a mob width
        // gone wrong at the caller) must not make the return
        // immortal: it falls back to the player radius, so a
        // trident already at the eye still arrives.
        for bad_radius in [f64::NAN, f64::INFINITY, 0.0, -1.0] {
            let mut near = BedrockTrident::thrown(3, true);
            near.returning = true;
            let (_, _, arrived) = near.return_tick(
                [0.5, 0.0, 0.0], [0.0; 3], [0.0, 1.62, 0.0], bad_radius);
            assert!(arrived, "radius {bad_radius} still arrives");
        }
    }

    #[test]
    fn bedrock_trident_state_edges_do_not_wedge() {
        use super::{BedrockTrident, StuckOutcome};
        // Loyalty removed mid-return: the return ends and gravity
        // applies again, instead of a pull-less immortal return.
        let mut r = BedrockTrident::thrown(3, true);
        r.returning = true;
        r.set_loyalty(0);
        assert!(!r.returning);
        assert_eq!(r.flight_velocity([0.0; 3])[1], -0.05);
        // Extreme finite coordinates overflow the pull direction to
        // NaN; the next position recovers finite at the eye.
        let mut far = BedrockTrident::thrown(3, true);
        far.returning = true;
        let (pos, vel, arrived) = far.return_tick(
            [1.0e308, 0.0, 0.0], [0.0; 3], [-1.0e308, 0.0, 0.0], 1.6);
        assert!(pos.iter().chain(&vel).all(|c| c.is_finite()), "{pos:?}");
        assert!(arrived);
        // Leaving the block (return, entity hit, breeze) drops the
        // stuck cell; a deflection also ends any flagged return so
        // the reversed velocity is the one that flies.
        let mut stuck = BedrockTrident::thrown(3, true);
        stuck.stuck_cell = Some([0, 63, 0]);
        stuck.dealt_damage = true;
        assert_eq!(stuck.tick_stuck(true), StuckOutcome::Return);
        assert_eq!(stuck.stuck_cell, None);
        let mut hit = BedrockTrident::thrown(1, true);
        hit.stuck_cell = Some([0, 63, 0]);
        assert!(hit.hit_entity_velocity([1.0, 0.0, 0.0]).is_some());
        assert_eq!(hit.stuck_cell, None);
        let mut blown = BedrockTrident::thrown(3, true);
        blown.returning = true;
        blown.stuck_cell = Some([0, 63, 0]);
        assert_eq!(blown.breeze_deflect_velocity([2.0, 0.0, 0.0], 7),
                   Some([-1.0, 0.0, 0.0]));
        assert!(!blown.returning);
        assert_eq!(blown.stuck_cell, None);
        // A fast return jumps clean over the owner's eye in one
        // tick: both endpoints are outside the arrival radius, but
        // the move segment passes through the eye, so it arrives
        // instead of oscillating in the despawn-free return branch.
        // A segment passing beside the eye still does not arrive.
        let mut fast = BedrockTrident::thrown(3, true);
        fast.returning = true;
        let (pos, _, arrived) =
            fast.return_tick([10.0, 0.0, 0.0], [-20.0, 0.0, 0.0], [0.0; 3], 1.6);
        assert!(pos[0] < -1.6, "endpoint overshot the eye: {pos:?}");
        assert!(arrived, "segment through the eye arrives");
        let mut beside = BedrockTrident::thrown(3, true);
        beside.returning = true;
        let (_, _, arrived) =
            beside.return_tick([10.0, 5.0, 0.0], [-20.0, 0.0, 0.0], [0.0; 3], 1.6);
        assert!(!arrived, "segment beside the eye does not arrive");
        // A pickup-allowed Loyalty trident stuck with its owner gone
        // counts saturating, never wrapping back to a fresh count.
        let mut waiting = BedrockTrident::thrown(3, true);
        waiting.in_ground_time = i32::MAX;
        assert_eq!(waiting.tick_stuck(false), StuckOutcome::Stay);
        assert_eq!(waiting.in_ground_time, i32::MAX);
        // A return flagged without Loyalty (the flag is public, so
        // a caller can set it without the level) has no pull: at
        // the owner's eye it still does not arrive for pickup, and
        // the flag clears so it falls instead of staying in the
        // despawn-free return branch.
        let mut plain = BedrockTrident::thrown(0, true);
        plain.returning = true;
        let (pos, vel, arrived) =
            plain.return_tick([0.0, 1.62, 0.0], [0.0; 3], [0.0, 1.62, 0.0], 1.6);
        assert!(!arrived, "no Loyalty, no return arrival");
        assert!(!plain.returning, "flag cleared to fall as plain");
        assert_eq!(pos, [0.0, 1.62, 0.0]);
        assert_eq!(vel, [0.0, -0.05, 0.0], "gravity applies again");
        // High Loyalty (the clamp allows 127, far past the table's
        // 3): the pull's lift alone (`dy * 0.015 * level`) teleports
        // the trident clean over the eye, and the velocity, still
        // aimed at the eye from before the lift, carries it
        // further. Swept from the post-lift position both the
        // segment and the endpoint missed, so it oscillated over
        // and under the owner forever in the despawn-free return
        // branch; the swept segment starts before the lift.
        let mut lifted = BedrockTrident::thrown(127, true);
        lifted.returning = true;
        let (pos, _, arrived) =
            lifted.return_tick([0.0, -10.0, 0.0], [0.0; 3], [0.0; 3], 1.6);
        assert!(pos[1] > 1.6, "lift overshot the eye: {pos:?}");
        assert!(arrived, "lift crossing the eye arrives");
    }

    /// A huge finite return displacement (stored velocity near
    /// 1e200) overflowed the swept test's unscaled `len2` to
    /// infinity, so the swept arrival was skipped and a segment
    /// crossing the owner's eye exactly still missed, leaving the
    /// trident oscillating in the despawn-free return branch. The
    /// scaled segment math arrives; a huge segment passing beside
    /// the eye still does not.
    #[test]
    fn return_tick_swept_arrival_survives_a_huge_crossing_segment() {
        use super::BedrockTrident;
        let mut huge = BedrockTrident::thrown(3, true);
        huge.returning = true;
        let (pos, _, arrived) =
            huge.return_tick([-1.0e200, 0.0, 0.0], [2.0e200, 0.0, 0.0], [0.0; 3], 1.6);
        assert!(pos[0] > 1.6, "endpoint overshot the eye: {pos:?}");
        assert!(arrived, "huge segment through the eye arrives");
        let mut beside = BedrockTrident::thrown(3, true);
        beside.returning = true;
        let (pos, _, arrived) =
            beside.return_tick([-1.0e200, 5.0, 0.0], [2.0e200, 0.0, 0.0], [0.0; 3], 1.6);
        assert!(pos[0] > 1.6, "endpoint overshot the eye: {pos:?}");
        assert!(!arrived, "huge segment beside the eye does not arrive");
    }

    /// A huge but finite return distance overflowed the pull's
    /// squared length to infinity, so `delta / len` zeroed the
    /// acceleration: a trident at rest 1e200 blocks from its owner
    /// never moved and never arrived, wedged in the despawn-free
    /// return branch. The scaled unit delta pulls at the full
    /// `0.05 * loyalty` again (head-on, and split evenly on a
    /// diagonal), without arriving from that far.
    #[test]
    fn return_tick_pull_survives_a_huge_finite_distance() {
        use super::BedrockTrident;
        let drag = f64::from(0.99f32);
        let mut head_on = BedrockTrident::thrown(3, true);
        head_on.returning = true;
        let (_, vel, arrived) =
            head_on.return_tick([-1.0e200, 0.0, 0.0], [0.0; 3], [0.0; 3], 1.6);
        assert!(!arrived, "still 1e200 blocks out");
        assert!((vel[0] - 0.15 * drag).abs() < 1e-12, "{vel:?}");
        assert_eq!((vel[1], vel[2]), (0.0, 0.0));
        let mut diagonal = BedrockTrident::thrown(3, true);
        diagonal.returning = true;
        let (_, vel, arrived) = diagonal.return_tick(
            [-1.0e200, -1.0e200, 0.0], [0.0; 3], [0.0; 3], 1.6);
        assert!(!arrived);
        let each = 0.15 / (2.0f64).sqrt() * drag;
        assert!((vel[0] - each).abs() < 1e-12, "{vel:?}");
        assert!((vel[1] - each).abs() < 1e-12, "{vel:?}");
        assert_eq!(vel[2], 0.0);
    }

    #[test]
    fn return_tick_pull_math_is_loyalty_pulls_term_for_term() {
        use super::BedrockTrident;
        // The inlined pull (no per-tick `ThrownTrident` build) must
        // keep `loyalty_pull`'s exact arithmetic: lift
        // `dy * 0.015 * level` from the pre-lift delta, velocity
        // kept at 0.95 plus `0.05 * level` along the unit delta,
        // then the returning flight drag with no gravity.
        // Diagonal: delta (3, 4, 0), level 2 -> lift 0.12, pulled
        // velocity (0.06, 0.08, 0), next (0.06, 0.20, 0).
        let mut diag = BedrockTrident::thrown(2, true);
        diag.returning = true;
        let (pos, vel, arrived) =
            diag.return_tick([0.0; 3], [0.0; 3], [3.0, 4.0, 0.0], 1.6);
        assert!(!arrived);
        assert!((pos[0] - 0.06).abs() < 1e-12, "{pos:?}");
        assert!((pos[1] - 0.20).abs() < 1e-12, "{pos:?}");
        assert_eq!(pos[2], 0.0);
        let drag = f64::from(0.99f32);
        assert!((vel[0] - 0.06 * drag).abs() < 1e-12, "{vel:?}");
        assert!((vel[1] - 0.08 * drag).abs() < 1e-12, "{vel:?}");
        assert_eq!(vel[2], 0.0);
        // Head-on with incoming velocity: delta (10, 0, 0), level
        // 3, velocity (1, 0, 0) -> pulled 0.95 + 0.15 = 1.1.
        let mut head_on = BedrockTrident::thrown(3, true);
        head_on.returning = true;
        let (pos, vel, arrived) = head_on.return_tick(
            [0.0; 3], [1.0, 0.0, 0.0], [10.0, 0.0, 0.0], 1.6);
        assert!(!arrived);
        assert!((pos[0] - 1.1).abs() < 1e-12, "{pos:?}");
        assert!((vel[0] - 1.1 * drag).abs() < 1e-12, "{vel:?}");
    }

    /// The endpoint arrival distance squared its offset plainly:
    /// at a huge finite distance the squares overflowed to
    /// infinity, so an endpoint plainly inside a huge finite
    /// arrival radius still read as not arrived — and the swept
    /// test could not rescue it, its scale being the eye offset
    /// itself, by which the tick's short displacement underflows
    /// `len2` to 0. The hypot-scaled distance arrives; the same
    /// distance under the player radius still does not.
    #[test]
    fn return_tick_endpoint_arrival_survives_a_huge_distance_and_radius() {
        use super::BedrockTrident;
        let mut inside = BedrockTrident::thrown(3, true);
        inside.returning = true;
        let (_, _, arrived) =
            inside.return_tick([-1.0e200, 0.0, 0.0], [0.0; 3], [0.0; 3], 1.0e308);
        assert!(arrived, "1e200 is inside a 1e308 arrival radius");
        let mut outside = BedrockTrident::thrown(3, true);
        outside.returning = true;
        let (_, _, arrived) =
            outside.return_tick([-1.0e200, 0.0, 0.0], [0.0; 3], [0.0; 3], 1.6);
        assert!(!arrived, "1e200 is outside the player radius");
    }

    /// The axis reject ahead of the arrival tests skips both
    /// only while the whole displacement is beyond the radius
    /// on one axis; its verdicts match the tests it skips: far
    /// returns (head-on, overhead, a huge finite eye) do not
    /// arrive and keep the pull's exact next position, a fast
    /// segment passing inside the radius still arrives, and
    /// one passing just outside it still does not.
    #[test]
    fn return_tick_axis_reject_keeps_arrival_verdicts() {
        use super::BedrockTrident;
        let mut far = BedrockTrident::thrown(3, true);
        far.returning = true;
        let (pos, _, arrived) =
            far.return_tick([-20.0, 0.0, 0.0], [0.0; 3], [0.0; 3], 1.6);
        assert!(!arrived, "still 20 blocks out on x");
        assert!((pos[0] - -19.85).abs() < 1e-12, "{pos:?}");
        let mut overhead = BedrockTrident::thrown(3, true);
        overhead.returning = true;
        let (pos, _, arrived) =
            overhead.return_tick([0.0, 20.0, 0.0], [0.0; 3], [0.0; 3], 1.6);
        assert!(!arrived, "still overhead on y");
        // Lift -20 * 0.015 * 3 = -0.9, pulled velocity -0.15.
        assert!((pos[1] - 18.95).abs() < 1e-12, "{pos:?}");
        let mut huge_eye = BedrockTrident::thrown(3, true);
        huge_eye.returning = true;
        let (pos, _, arrived) =
            huge_eye.return_tick([0.0; 3], [0.0; 3], [1.0e308, 0.0, 0.0], 1.6);
        assert!(!arrived, "eye 1e308 blocks out");
        assert!(pos.iter().all(|c| c.is_finite()), "{pos:?}");
        // Crossing inside the radius on the quiet axis arrives;
        // crossing just outside it does not, even though the
        // endpoints overshoot the eye on x either way.
        let mut inside = BedrockTrident::thrown(3, true);
        inside.returning = true;
        let (pos, _, arrived) = inside.return_tick(
            [10.0, 1.5, 0.0], [-20.0, 0.0, 0.0], [0.0; 3], 1.6);
        assert!(pos[0] < -1.6, "endpoint overshot the eye: {pos:?}");
        assert!(arrived, "segment inside the radius arrives");
        let mut outside = BedrockTrident::thrown(3, true);
        outside.returning = true;
        let (pos, _, arrived) = outside.return_tick(
            [10.0, 2.0, 0.0], [-20.0, 0.0, 0.0], [0.0; 3], 1.6);
        assert!(pos[0] < -1.6, "endpoint overshot the eye: {pos:?}");
        assert!(!arrived, "segment outside the radius does not arrive");
    }

    /// A Loyalty return ticked with the `returning` flag cleared
    /// (a breeze deflection or a stick cleared it) still flies
    /// the no-physics return: the flag is set again, so the
    /// pulled velocity takes drag with no gravity subtracted
    /// and the caller stays in the return branch. Before, only
    /// the loyalty-0 flag was cleared, so this tick pulled once
    /// with gravity on the next velocity and then stranded.
    /// Head-on from rest: delta (0, 1.62, 0), level 3, pulled
    /// velocity (0, 0.15, 0), next velocity 0.15 * drag.
    #[test]
    fn return_tick_reflags_a_cleared_loyalty_return() {
        use super::BedrockTrident;
        let drag = f64::from(0.99f32);
        let mut cleared = BedrockTrident::thrown(3, true);
        assert!(!cleared.returning);
        let (_, vel, arrived) =
            cleared.return_tick([0.0; 3], [0.0; 3], [0.0, 1.62, 0.0], 1.6);
        assert!(arrived);
        assert!(cleared.returning, "return tick re-flags the return");
        assert!((vel[1] - 0.15 * drag).abs() < 1e-12, "{vel:?}");
        assert_eq!((vel[0], vel[2]), (0.0, 0.0));
    }
}
