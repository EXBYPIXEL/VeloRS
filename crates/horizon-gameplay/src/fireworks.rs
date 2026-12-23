//! Firework rocket state (`FireworkRocketEntity`): the fields, loading from and saving to NBT, the
//! 1.15 horizontal acceleration and 0.04 lift of one move, the item's default flight, and the
//! launch lifetime derived from that flight. The Horizon `Rocket` body below is not wired to a
//! production caller; the live Bedrock slice is [`BedrockRocket`] plus the hand/dispenser launch
//! velocities, driven by `src/server.rs`/`src/entities.rs` (blast cue/damage application there,
//! damage formula here).
//!
//! Bedrock status (live slice, not a PASS claim): [`BedrockRocket`] is the
//! single owner of the Bedrock rocket's life/lifetime/angled/wall state.
//! Both free-rocket Bedrock launch sites (player hand and dispenser in `src/server.rs`)
//! build it from the launched stack's `Flight` NBT via
//! [`BedrockRocket::launched`], `src/entities.rs` `tick_one_projectile`
//! flies it with [`BedrockRocket::next_motion`] instead of the generic
//! gravity/drag projectile path, and on [`BedrockRocket::advance`]
//! reporting expiry the tick emits the blast event before removal, which
//! the server forwards to the `FireworkBlast` cue. The generic
//! age>1200 expiry no longer governs a carried rocket. The launched
//! stack's explosion count rides on [`BedrockRocket`] too, so expiry
//! (and an angled rocket's hit, `FireworkRocketEntity.onHit`) deals
//! the vanilla blast damage via
//! [`BedrockRocket::blast_damage_checked`] before the cue: the
//! Bedrock blast caller clips line-of-sight from the blast centre
//! to each target's feet and mid-height (either clear ray counts,
//! as Horizon `explode` clips) over full-cube solidity, so a wall
//! between rocket and target deals no blast damage. The Horizon
//! attached-boost and attached-target semantics are owned here too
//! ([`BedrockRocket::tick_attached`], `boost_velocity`): the
//! carried `attached` flag is enforced, so a free rocket neither
//! boosts nor deals the attached target's unscaled blast, and
//! the Horizon body's duplicate write-only `attached` bool is
//! deleted (`attached_to` is its single owner).
//! The elytra boost is an attached rocket too: the gliding
//! hand-use branch in `src/server.rs` stores
//! [`BedrockRocket::launched_attached`] per player and
//! `tick_attached_fireworks` ticks it with
//! [`BedrockRocket::tick_attached`] (boost only while
//! fall-flying, life always advancing; a zero look -- the
//! caller's corrupt-rotation sentinel -- boosts nobody
//! instead of halving the velocity toward zero; a corrupt
//! velocity axis recovers to 0 whether boosted or not),
//! blasting on expiry at
//! the player -- attached target full damage, others scaled
//! with the same two-ray line-of-sight clip -- which deleted
//! the instant local `firework_boost` duplicate in
//! `src/items.rs`. Remaining caller gaps, not claimed here:
//! explosion colours/shapes are not carried into projectile
//! metadata, the attached rocket has no visible actor of its
//! own (launch/blast cues only) and is dropped with the
//! session instead of persisting as a chunk entity, and
//! crossbow rockets have no launch site yet. A hand launch
//! leaves straight up via [`hand_launch_velocity`] (the
//! generic look-vector throw velocity no longer governs it;
//! only its spawn position still comes from that throw). A
//! non-angled rocket survives entity/block hits
//! (`FireworkRocketEntity.onHit` explodes only an angled one): the
//! Bedrock tick axis-resolves its move against a solid cell and
//! feeds the shortfall to [`BedrockRocket::advance`], so a wall sets
//! `horizontal_collision` and drops the next tick's thrust. A
//! dispenser launch likewise leaves by
//! [`dispenser_launch_velocity`] (Horizon's firework
//! `ProjectileDispenseBehavior`: power 0.5, uncertainty 1), not
//! by the generic dispenser shot velocity other projectiles
//! share; only its spawn position still comes from that arm.
//! The Horizon `Rocket` body has no production caller yet
//! (grep of `src/` + `crates/` finds no caller outside this
//! file), so it, its members, and the `BedrockRocket` fields
//! only this module reads are private (compile-enforced,
//! tests only), as are the free helpers only this module
//! calls. Audited `pub` surface, each with a production
//! caller outside this file (no unused `pub` to demote):
//! [`hand_launch_velocity`]/[`dispenser_launch_velocity`] and
//! [`BedrockRocket::launched`]/[`BedrockRocket::launched_attached`]/
//! [`BedrockRocket::tick_attached`]/[`BedrockRocket::expired`]/
//! [`BedrockRocket::blast_damage_checked`] in `src/server.rs`;
//! [`BedrockRocket::next_motion`]/[`BedrockRocket::advance`]/
//! [`BedrockRocket::explodes_on_hit`]/
//! [`BedrockRocket::blast_damage_checked`] in `src/entities.rs`;
//! and the read-only-in-practice `explosions` field both read
//! (it stays `pub` only because those callers read the field
//! directly; demoting it needs their edit to an accessor).
use horizon_client::{
    collisions::SceneCollisions, entity_nbt::RocketNbt, items::ItemStack, mobs::Who,
    particles::FireworkExplosion,
};
use horizon_core::geometry::{Aabb, Vec3};
use horizon_core::random::RandomSource;

// No production caller yet (see module header): the Horizon body is
// kept for wiring and exercised by tests, so its dead-code warnings
// are scoped off here instead of widening any visibility.
#[allow(dead_code)]
struct Rocket {
    /// Entity-owned registration metadata; content clones are detached.
    attachment_lifetime: horizon_mod_runtime::attachments::AttachmentLifetime,
    /// `Entity.yRot` and `xRot` (`/tp`, `/data get ... Rotation`).
    rotation: [f32; 2],
    /// When it joined its list (`horizon_client::join_seq`); set by the list.
    join: horizon_client::join_seq::JoinSeq,
    /// Its entity id: from the entity counter on the server, the server's on
    /// a client.
    id: u32,
    position: Vec3,
    previous: Vec3,
    velocity: Vec3,
    life: i32,
    lifetime: i32,
    /// On a server, the guest (by connection) who launched it, or whom it
    /// boosts: `owner`'s `Who::Player` then means them, not the host.
    guest: Option<u32>,
    /// `Projectile.getOwner`: the player who launched it, credited with
    /// what its blast hurts.
    owner: Option<Who>,
    /// The saved `Owner` UUID, whoever it names (`RocketNbt::owner_uuid`):
    /// kept alongside `owner`, not only when `owner` can't name it, so a
    /// mob owner (named by id in `Who::Mob`, with no UUID in the `Who`)
    /// and a player owner saved without the caller's `player` UUID both
    /// round-trip instead of dropping `Owner` on save.
    owner_uuid: Option<[i32; 4]>,
    /// `Projectile.leftOwner`: until then it can't hit its owner.
    left_owner: bool,
    /// `DATA_ATTACHED_TO_TARGET`: the server entity the rocket follows;
    /// boosting happens when it is the local player.
    attached_to: Option<u32>,
    /// `DATA_SHOT_AT_ANGLE` (dispensers, crossbows): constant velocity.
    angled: bool,
    /// `DATA_ID_FIREWORKS_ITEM`: the stack it was launched from.
    item: ItemStack,
    /// `Entity.random`: what a mod's `Projectile.deflect` draws from.
    random: horizon_core::random::EntityRandom,
    /// `Entity.onGround`: whether its last move was stopped going down (or
    /// the one it was loaded with, until it moves).
    on_ground: bool,
    /// `Entity.horizontalCollision`: whether the last move was stopped on X
    /// or Z. `FireworkRocketEntity.tick` uses it to drop horizontal thrust.
    horizontal_collision: bool,
    /// `Projectile.hasBeenShot`: its first tick posts `projectile_shoot`.
    has_been_shot: bool,
    /// `Projectile.canBreak`: the decoded adventure-mode break predicate,
    /// kept from its save; a launched rocket takes none from its stack.
    can_break: Option<horizon_core::nbt::Tag>,
    /// `Entity.isSilent`: no launch sound.
    silent: bool,
    /// `Entity.remainingFireTicks`: the saved `Fire`.
    fire_ticks: i32,
    /// `Entity.fallDistance`.
    fall_distance: f64,
    /// `Entity.stuckSpeedMultiplier`: a cobweb or powder snow it went through
    /// slows its next move.
    stuck: Vec3,
    /// `Entity.wasTouchingWater`: entering water splashes.
    was_touching_water: bool,
    /// `Entity.firstTick`: no splash on the tick it appears in water.
    first_tick: bool,
}
#[allow(dead_code)]
impl Rocket {
    /// The shared fresh-rocket defaults behind [`Self::remote`]
    /// and [`Self::launched`]: a corrupt non-finite position or
    /// velocity axis recovers to 0 (see
    /// `finite_position`/`finite_motion`), so its bounds, moves,
    /// and saved motion start finite. Each caller supplies only
    /// what its launch kind owns (stack, lifetime, angled, shot
    /// posting, and the random the lifetime was drawn from), so
    /// a launched rocket no longer builds the remote
    /// constructor's default stack and a second unseeded random
    /// only to overwrite both. The stack is the single owner of
    /// its explosions (see [`Self::explosions`]): no duplicate
    /// copy is cloned out of it at construction.
    #[allow(clippy::too_many_arguments)]
    fn blank(
        id: u32,
        position: Vec3,
        velocity: Vec3,
        item: ItemStack,
        lifetime: i32,
        angled: bool,
        has_been_shot: bool,
        random: horizon_core::random::EntityRandom,
    ) -> Self {
        let position = finite_position(position);
        Self {
            attachment_lifetime: Default::default(),
            rotation: [0.0, 0.0],
            join: Default::default(),
            id,
            position,
            previous: position,
            velocity: finite_motion(velocity),
            life: 0,
            lifetime,
            guest: None,
            owner: None,
            owner_uuid: None,
            left_owner: false,
            attached_to: None,
            angled,
            item,
            random,
            on_ground: false,
            horizontal_collision: false,
            has_been_shot,
            can_break: None,
            silent: false,
            fire_ticks: 0,
            fall_distance: 0.0,
            stuck: Vec3::ZERO,
            was_touching_water: false,
            first_tick: true,
        }
    }
    /// A rocket a server sent (`handleAddEntity`): placed and moved by it,
    /// with the item's default stack and no expiry of its own; the
    /// server posts the shot.
    fn remote(id: u32, position: Vec3, velocity: Vec3) -> Self {
        let item = ItemStack::new("minecraft:firework_rocket", 1);
        Self::blank(
            id,
            position,
            velocity,
            item,
            i32::MAX,
            false,
            true,
            horizon_client::projectiles::unique_random(position),
        )
    }
    /// A rocket launched from `item` (`FireworkRocketEntity`'s launch
    /// constructor: hand, dispenser or crossbow): the stack is kept
    /// (its explosions derive from it, see [`Self::explosions`]), and
    /// `lifetime` is derived once, here, from
    /// that stack's flight via [`lifetime_for_flight`], drawn from the
    /// rocket's own `random` (kept, so later draws continue the same
    /// sequence). This is the single launch entry point: a caller must
    /// not re-derive the lifetime locally or fall back to a generic
    /// projectile age. `angled` is `DATA_SHOT_AT_ANGLE`. Unlike
    /// [`Self::remote`], its first tick still posts `projectile_shoot`
    /// (`has_been_shot` starts false) and it expires by
    /// [`Self::expired`], not `i32::MAX`.
    fn launched(
        id: u32,
        position: Vec3,
        velocity: Vec3,
        item: ItemStack,
        angled: bool,
    ) -> Self {
        let flight = flight_of(&item);
        let mut random = horizon_client::projectiles::unique_random(position);
        let lifetime = lifetime_for_flight(flight, &mut random);
        Self::blank(
            id,
            position,
            velocity,
            item,
            lifetime,
            angled,
            false,
            random,
        )
    }
    /// `FireworkRocketEntity.tick`'s expiry: after `life` is incremented
    /// for the tick, the rocket explodes and is discarded once `life`
    /// passes `lifetime` (strictly greater; `life == lifetime` still
    /// flies that tick). The blast/discard itself stays with the caller.
    fn expired(&self) -> bool {
        life_expired(self.life, self.lifetime)
    }
    /// `Projectile.setOwner`: `who` and its UUID replace the old owner
    /// together (the UUID is kept even when `who` names the owner, as
    /// `Who::Mob` carries no UUID to save; clearing the owner clears it).
    fn set_owner(&mut self, who: Option<Who>, uuid: Option<[i32; 4]>, guest: Option<u32>) {
        (self.owner, self.guest) = (who, guest);
        self.owner_uuid = uuid;
    }
    /// `FireworkRocketEntity.addAdditionalSaveData`; a player owner saves
    /// as `player` when the caller supplies it, else as the retained
    /// `owner_uuid`; any other owner saves as `owner_uuid`.
    #[cfg(any(test, feature = "test-support"))]
    fn to_nbt(
        &self,
        uuid: [i32; 4],
        player: Option<[i32; 4]>,
        raw: Option<&horizon_core::nbt::Tag>,
    ) -> horizon_core::nbt::Tag {
        horizon_client::entity_nbt::firework_rocket_to_nbt(
            &horizon_client::entity_nbt::RocketSave {
                rotation: self.rotation,
                position: self.position,
                motion: self.velocity,
                life: self.life,
                lifetime: self.lifetime,
                item: &self.item,
                angled: self.angled,
                owner: if matches!(self.owner, Some(Who::Player)) {
                    player.or(self.owner_uuid)
                } else {
                    self.owner_uuid
                },
                left_owner: self.left_owner,
                on_ground: self.on_ground,
                has_been_shot: self.has_been_shot,
                can_break: self.can_break.as_ref(),
                fire_ticks: self.fire_ticks,
                fall_distance: self.fall_distance,
            },
            uuid,
            raw,
        )
    }
    /// A rocket loaded from its NBT (`/summon`, a saved chunk). A
    /// corrupt non-finite `Motion` axis recovers to 0 (see
    /// `finite_motion`), as in [`Self::remote`], and a corrupt
    /// non-finite `Rotation` axis likewise (see
    /// `finite_rotation`), as does a corrupt non-finite
    /// `FallDistance` (see `finite_fall_distance`).
    fn from_nbt(r: RocketNbt) -> Self {
        let item = r
            .item
            .unwrap_or_else(|| ItemStack::new("minecraft:firework_rocket", 1));
        let position = finite_position(r.position);
        Self {
            attachment_lifetime: Default::default(),
            rotation: finite_rotation(r.rotation),
            join: Default::default(),
            id: 0,
            position,
            previous: position,
            velocity: finite_motion(r.motion),
            life: r.life,
            lifetime: r.lifetime,
            guest: None,
            owner: r.owner,
            // The saved `Owner`, whoever it names: a decoded player owner
            // keeps its UUID too, so re-saving needs no `player` argument.
            owner_uuid: r.owner_uuid,
            left_owner: r.left_owner,
            attached_to: None,
            angled: r.angled,
            item,
            random: horizon_client::projectiles::unique_random(position),
            on_ground: r.on_ground,
            horizontal_collision: false,
            has_been_shot: r.has_been_shot,
            can_break: r.can_break,
            silent: r.silent,
            fire_ticks: r.fire_ticks,
            fall_distance: finite_fall_distance(r.fall_distance),
            stuck: Vec3::ZERO,
            was_touching_water: false,
            first_tick: true,
        }
    }
    /// `Entity.load` over a live rocket (`/data merge`, `/data modify`): what
    /// [`Self::from_nbt`] reads replaces its own, with the same corrupt-axis
    /// recovery; it keeps its id, what it boosts, and its own `random`.
    /// The fields are assigned directly instead of building a whole
    /// throwaway rocket via `from_nbt` and copying out of it: that
    /// construction also seeded a fresh `unique_random` only to
    /// discard it, burning a seed-uniquifier step (and shifting the
    /// seeds of every entity created afterwards) for a load that in
    /// vanilla creates no random at all.
    fn load_nbt(&mut self, r: RocketNbt) {
        self.rotation = finite_rotation(r.rotation);
        self.has_been_shot = r.has_been_shot;
        self.can_break = r.can_break;
        self.silent = r.silent;
        self.fire_ticks = r.fire_ticks;
        let position = finite_position(r.position);
        self.position = position;
        self.previous = position;
        self.velocity = finite_motion(r.motion);
        self.life = r.life;
        self.lifetime = r.lifetime;
        // The loaded stack replaces the old one whole, so its
        // explosions (derived from it) replace the old ones with
        // no separate copy to keep in step.
        self.item = r
            .item
            .unwrap_or_else(|| ItemStack::new("minecraft:firework_rocket", 1));
        self.angled = r.angled;
        // `Projectile.readAdditionalSaveData`'s Owner replaces the live
        // owner too; a loaded owner names no guest connection, so the
        // stale guest attribution goes with the old owner.
        self.owner = r.owner;
        self.owner_uuid = r.owner_uuid;
        self.guest = None;
        self.left_owner = r.left_owner;
        self.on_ground = r.on_ground;
        self.fall_distance = finite_fall_distance(r.fall_distance);
        // Transient move state is not in the save: a loaded rocket has
        // not moved yet, so a stale wall hit must not drop its next
        // tick's horizontal thrust to 1.0, nor a stale stuck
        // multiplier scale that move.
        self.horizontal_collision = false;
        self.stuck = Vec3::ZERO;
        self.was_touching_water = false;
        self.first_tick = true;
    }
    /// One tick of a server's client: the rocket flies on by itself between
    /// the server's updates (a rocket that follows an entity is placed by the
    /// caller).
    fn remote_step(
        &mut self,
        scene: &mut SceneCollisions,
        context: &horizon_world::native_load_context::LoopContext,
    ) {
        self.previous = self.position;
        if self.attached_to.is_none() {
            let _ = self.free_flight(scene, context);
        }
        self.life = self.life.saturating_add(1);
    }
    /// `FireworkRocketEntity.tick`'s attached branch: while this
    /// rocket is attached to an entity (`attached_to`) and that
    /// entity is fall-flying, its velocity is pulled
    /// toward its look direction by [`boost_velocity`] (the
    /// caller applies the returned velocity to that entity and
    /// places this rocket on it); `life` advances either way and
    /// expiry is [`Self::expired`], whose blast deals the
    /// attached target the full damage (see
    /// [`BedrockRocket::blast_damage_checked`]). A corrupt
    /// non-finite velocity axis recovers to 0 even when no
    /// boost applies (see `finite_velocity`), instead of
    /// being handed back poisoned.
    fn attached_boost(
        &mut self,
        velocity: Vec3,
        look: Vec3,
        fall_flying: bool,
    ) -> Vec3 {
        self.life = self.life.saturating_add(1);
        if self.attached_to.is_none() || !fall_flying {
            let [x, y, z] =
                finite_velocity([velocity.x, velocity.y, velocity.z]);
            return Vec3::new(x, y, z);
        }
        // `boost_velocity` recovers a corrupt axis itself, so
        // the boosted path does not finite-check twice.
        let [x, y, z] = boost_velocity(
            [velocity.x, velocity.y, velocity.z],
            [look.x, look.y, look.z],
        );
        Vec3::new(x, y, z)
    }
    /// The (yaw, pitch) a motion points along, as
    /// `Projectile.shoot`/`updateRotation` derive it:
    /// `atan2(x, z)` and `atan2(y, horizontalDistance)`. A
    /// corrupt non-finite axis recovers to 0, as `next_motion`
    /// has it, instead of a NaN rotation saved back to NBT.
    /// A huge or tiny finite motion is scaled by its largest
    /// axis first (only outside 1e-150..=1e150, so ordinary
    /// motion keeps the vanilla rounding): squaring it for
    /// the horizontal distance -- and inside `Mth.atan2`
    /// itself -- overflowed to infinity and collapsed the
    /// pitch to 0, or underflowed to 0 and snapped the pitch
    /// to +-90, as the dispenser launch's huge-facing guard
    /// already has it.
    fn shot_rotation(velocity: Vec3) -> [f32; 2] {
        let axis = |v: f64| if v.is_finite() { v } else { 0.0 };
        let (mut x, mut y, mut z) =
            (axis(velocity.x), axis(velocity.y), axis(velocity.z));
        let scale = x.abs().max(y.abs()).max(z.abs());
        if scale > 1.0e150 || (scale > 0.0 && scale < 1.0e-150) {
            x /= scale;
            y /= scale;
            z /= scale;
        }
        let horizontal = (x * x + z * z).sqrt();
        let atan2 = horizon_core::geometry::trig::atan2_degrees;
        [atan2(x, z), atan2(y, horizontal)]
    }
    /// The end of `Projectile.shoot`: yaw and pitch are set straight from the
    /// shot's motion (the old rotation follows, as `rotation` is the old one
    /// on the next tick).
    fn turn_to_shot(&mut self) {
        self.rotation = Self::shot_rotation(self.velocity);
    }
    /// `Projectile.updateRotation`: a fifth of the way from `old` (yaw,
    /// pitch) toward its motion's direction, the short way round. A
    /// corrupt non-finite `old` axis (e.g. a loaded `Rotation`) has no
    /// direction to lerp from: it snaps to the target instead of
    /// lerping NaN/infinity into a rotation that stays poisoned every
    /// later tick and is saved back to NBT, the same recovery
    /// [`Self::shot_rotation`] applies to a corrupt motion. The
    /// target is always finite, and a finite `old` axis keeps the
    /// vanilla fifth-of-the-way lerp. A huge finite `old` axis
    /// (a corrupt loaded `Rotation`) is first wrapped by whole
    /// turns into its direction-equivalent angle: `lerp_rotation`
    /// walks `old` toward the target 360 at a time, which at
    /// f32 magnitudes past ~2^32 does not change `old` at all
    /// (the spacing exceeds 360), so the walk never ends and
    /// the tick hangs; wrapping preserves the direction, and
    /// with it the lerp's result, exactly as the walk's own
    /// whole-turn shifts do. The one place the plain wrap
    /// did not: a positive whole-turn antipode (3780, say)
    /// wrapped to -180, but the walk stops at +180 -- its
    /// difference to a 0 target is not past 180 -- so the
    /// lerp toward that target landed at -144 instead of
    /// the walk's +144, flipping the turn's sign on the
    /// common horizontal-motion pitch. A positive antipode
    /// therefore wraps to +180; a negative one already
    /// wraps to the -180 its walk stops at.
    fn update_rotation(&mut self, old: [f32; 2]) {
        let target = Self::shot_rotation(self.velocity);
        let axis = |old: f32, target: f32| {
            if !old.is_finite() {
                target
            } else if old.abs() > 3600.0 {
                let wrapped = (old + 180.0).rem_euclid(360.0) - 180.0;
                let wrapped = if wrapped == -180.0 && old > 0.0 {
                    180.0
                } else {
                    wrapped
                };
                horizon_client::arrows::lerp_rotation(wrapped, target)
            } else {
                horizon_client::arrows::lerp_rotation(old, target)
            }
        };
        self.rotation = [axis(old[0], target[0]), axis(old[1], target[1])];
    }
    /// `FireworkRocketEntity.tick`: horizontal thrust is 1.0 while the
    /// previous move hit a wall, otherwise 1.15.
    fn horizontal_acceleration(&self) -> f64 {
        horizontal_acceleration(self.horizontal_collision)
    }
    /// The move of a rocket attached to no entity: sped up and rising, or an
    /// angled one's own motion.
    fn next_motion(&self) -> Vec3 {
        let [x, y, z] = next_motion(
            [self.velocity.x, self.velocity.y, self.velocity.z],
            self.angled,
            self.horizontal_collision,
        );
        Vec3::new(x, y, z)
    }
    /// `EntityType.FIREWORK_ROCKET`: 0.25 x 0.25.
    fn bounds(&self) -> Aabb {
        Self::bounds_at(self.position)
    }
    /// [`Self::bounds`] at `position`. A corrupt non-finite
    /// axis recovers to 0 (see `finite_position`) instead of
    /// a NaN/infinite box no collision resolve can use.
    fn bounds_at(position: Vec3) -> Aabb {
        let position = finite_position(position);
        let h = 0.125;
        Aabb::new(
            Vec3::new(position.x - h, position.y, position.z - h),
            Vec3::new(position.x + h, position.y + 2.0 * h, position.z + h),
        )
    }
    /// `FireworkRocketEntity.tick` for a rocket attached to no entity: speed
    /// up (an angled one keeps its motion) and rise, then move (`Entity.move`:
    /// a cobweb or powder snow scales this move only). Returns where it moved
    /// from, the move it asked for and the one it made.
    fn free_flight(
        &mut self,
        scene: &mut SceneCollisions,
        context: &horizon_world::native_load_context::LoopContext,
    ) -> Option<(Vec3, Vec3, Vec3)> {
        let bounds = self.bounds();
        let motion = self.next_motion();
        let wanted = self.stuck_move(motion);
        let from = self.position;
        let mut gate = horizon_client::move_gate::armed(
            context,
            self.id,
            "minecraft:firework_rocket",
            horizon_world::entity_move::MoverType::SelfMovement,
            wanted,
        );
        let wanted = gate.delta();
        let Ok(moved) =
            horizon_client::move_gate::scene_resolve(&mut gate, scene, bounds, wanted, 0.0, false)
        else {
            return None;
        };
        self.apply_move(wanted, moved, motion);
        Some((from, wanted, moved))
    }
    /// `Entity.move`'s stuck scaling of one move: a pending
    /// multiplier past the 1e-7 length-squared threshold scales
    /// this move only and is used up (a sub-threshold one stays
    /// pending, as vanilla leaves it). A corrupt non-finite
    /// multiplier is discarded, not applied: an infinite axis
    /// would scale the wanted move to infinity/NaN and poison
    /// the position, and a NaN one's `length_squared` fails the
    /// threshold test, so it would otherwise linger pending
    /// forever (the same guard `boats`/`tnt` apply). A huge
    /// finite multiplier overflowing a component to infinity
    /// falls back to that component unscaled. The velocity is
    /// not zeroed here: `FireworkRocketEntity.tick` restores
    /// the pre-move motion after the move (see
    /// [`Self::apply_move`]), undoing `Entity.move`'s zeroing.
    fn stuck_move(&mut self, motion: Vec3) -> Vec3 {
        if !self.stuck.is_finite() {
            self.stuck = Vec3::ZERO;
            return motion;
        }
        if self.stuck.length_squared() <= 1.0e-7 {
            return motion;
        }
        let wanted = motion.multiply(self.stuck);
        self.stuck = Vec3::ZERO;
        let finite_or = |scaled: f64, unscaled: f64| {
            if scaled.is_finite() { scaled } else { unscaled }
        };
        Vec3::new(
            finite_or(wanted.x, motion.x),
            finite_or(wanted.y, motion.y),
            finite_or(wanted.z, motion.z),
        )
    }
    /// The tail of `free_flight` once `Entity.move` has resolved `wanted`
    /// to `moved`: record the collisions, advance by `moved` only, and
    /// restore the pre-move `motion` as the velocity.
    /// `FireworkRocketEntity.tick` calls `setDeltaMovement(movement2)`
    /// after the move, undoing `Entity.move`'s collision zeroing, so a
    /// wall hit keeps this tick's thrust in the velocity; the wall only
    /// drops *next* tick's horizontal factor to 1.0 via
    /// `horizontal_collision` (see [`Self::horizontal_acceleration`]).
    /// An axis whose advance would not stay finite -- a corrupt
    /// non-finite `moved` axis from the resolver, or a huge finite
    /// move overflowing the position to infinity -- keeps its old
    /// coordinate instead of poisoning the position (and every
    /// later bounds/move) with NaN/infinity, as `stuck_move`'s
    /// overflow fallback has it; healthy axes still advance, and
    /// the collision flags above still record the stopped axis.
    /// The restored velocity likewise recovers a corrupt
    /// non-finite `motion` axis to 0 (`finite_motion`), so the
    /// stored velocity stays finite as construction left it.
    fn apply_move(&mut self, wanted: Vec3, moved: Vec3, motion: Vec3) {
        // Entity.move: on the ground when a move down was
        // stopped, and horizontal collision when a move on X
        // or Z was stopped. Both are the negation of
        // `Mth.equal` on doubles, owned by
        // `entity_move::horizontal_axis_blocked` (shortfall
        // >= 1e-5, or NaN): a smaller shortfall is neither a
        // landing nor a wall hit, so an exact `!=` on Y would
        // ground the rocket on a sub-epsilon shortfall the
        // horizontal axes already ignore.
        self.on_ground = wanted.y < 0.0
            && horizon_world::entity_move::horizontal_axis_blocked(wanted.y, moved.y);
        self.horizontal_collision =
            horizon_world::entity_move::horizontal_axis_blocked(wanted.x, moved.x)
                || horizon_world::entity_move::horizontal_axis_blocked(wanted.z, moved.z);
        let advance = |old: f64, delta: f64| {
            let next = old + delta;
            if next.is_finite() { next } else { old }
        };
        self.position = Vec3::new(
            advance(self.position.x, moved.x),
            advance(self.position.y, moved.y),
            advance(self.position.z, moved.z),
        );
        self.velocity = finite_motion(motion);
    }
    /// Position and motion (the dispenser parity fixture).
    fn motion(&self) -> (Vec3, Vec3) {
        (self.position, self.velocity)
    }
    /// The launched stack's explosions, derived from `item` --
    /// their single owner, as `FireworkRocketEntity.explode`
    /// reads them off the stack -- instead of a duplicate copy
    /// cloned out of the stack at construction and kept in step
    /// by hand on every load. Cloned only when asked for (the
    /// blast), never on the launch/load path.
    fn explosions(&self) -> Vec<FireworkExplosion> {
        fireworks_of(&self.item).1
    }
}
fn fireworks_of(stack: &ItemStack) -> (u8, Vec<FireworkExplosion>) {
    // The item's default component: flight 1, no explosions.
    stack
        .data()
        .and_then(|d| d.fireworks.clone())
        .unwrap_or((1, Vec::new()))
}
/// [`fireworks_of`]'s flight alone, read without cloning the
/// explosions beside it: launch needs only the flight to derive
/// the lifetime, and cloning the whole component there paid a
/// `Vec` allocation per launch for a value it then discarded
/// (or stored as a duplicate of the stack's own).
fn flight_of(stack: &ItemStack) -> u8 {
    stack
        .data()
        .and_then(|d| d.fireworks.as_ref().map(|fireworks| fireworks.0))
        .unwrap_or(1)
}
/// The launch lifetime `FireworkRocketEntity`'s constructor derives from
/// the stack's flight duration: `10 * (flight + 1) + random.nextInt(6) +
/// random.nextInt(7)` ticks, drawn in that order from the rocket's own
/// `Entity.random` (Horizon's `rocket_draws` has the same `1 + flight`:
/// a flight-1 rocket lives 20..=31 ticks, not 10..=21 -- dropping the
/// `+1` flew every rocket, elytra boost included, 10 ticks short).
/// Derived once at launch from the actual stack (via
/// [`flight_of`]); expiry compares `life` against it and never
/// re-reads a stack or falls back to a generic projectile age.
fn lifetime_for_flight(flight: u8, random: &mut horizon_core::random::EntityRandom) -> i32 {
    let roll6 = random.next_int_bound(6).unwrap_or(0);
    let roll7 = random.next_int_bound(7).unwrap_or(0);
    lifetime_from_rolls(flight, roll6, roll7)
}

/// [`lifetime_for_flight`] with the two rolls already drawn
/// (`nextInt(6)` then `nextInt(7)`, each clamped into range so a
/// foreign RNG cannot stretch or shrink the lifetime).
fn lifetime_from_rolls(flight: u8, roll6: i32, roll7: i32) -> i32 {
    10 * (1 + i32::from(flight)) + roll6.clamp(0, 5) + roll7.clamp(0, 6)
}

/// `FireworkRocketEntity.tick`'s expiry comparison: strictly greater;
/// `life == lifetime` still flies that tick. Every tick site advances
/// `life` with `saturating_add`: a rocket loaded with `Life` at
/// `i32::MAX` (NBT/`/data`) must stay expired past any smaller
/// `lifetime`, not panic on overflow (debug) or wrap to `i32::MIN`
/// and fly on (release), as `trident`'s life counter already has it.
fn life_expired(life: i32, lifetime: i32) -> bool {
    life > lifetime
}

/// Horizontal thrust factor: 1.0 while the previous move hit a wall,
/// otherwise 1.15.
fn horizontal_acceleration(horizontal_collision: bool) -> f64 {
    if horizontal_collision { 1.0 } else { 1.15 }
}

/// A corrupt non-finite velocity axis (e.g. a loaded
/// `Motion`) recovers to 0; healthy axes stand. Every
/// velocity this module hands back -- flown, boosted, or
/// returned unboosted -- goes through here, so no branch
/// can pass a NaN/infinite axis on to the caller's move
/// or player velocity.
fn finite_velocity(velocity: [f64; 3]) -> [f64; 3] {
    velocity.map(|axis| if axis.is_finite() { axis } else { 0.0 })
}

/// A corrupt non-finite position axis (e.g. a loaded `Pos`)
/// recovers to 0; healthy axes stand, however huge. Unlike a
/// corrupt velocity, which `next_motion` recovers before the
/// move, a poisoned position could never recover on its own:
/// `Rocket::apply_move` keeps the old coordinate when the
/// advance would not stay finite, so a NaN/infinite axis
/// stored at construction would stay NaN/infinite -- and its
/// bounds and interpolation span with it -- every later tick.
fn finite_position(position: Vec3) -> Vec3 {
    let [x, y, z] = finite_velocity([position.x, position.y, position.z]);
    Vec3::new(x, y, z)
}

/// [`finite_velocity`] for a stored velocity: a corrupt
/// non-finite axis recovers to 0 at construction
/// (`Rocket::remote`/`launched`/`from_nbt`), healthy axes
/// stand, however huge. Recovering only in `next_motion`/
/// `boost_velocity` left the stored axis poisoned until a
/// free-flight tick overwrote it -- and forever on the
/// attached branch, which boosts an external velocity and
/// never rewrites the rocket's own -- so `motion()` and
/// the saved `Motion` handed the NaN/infinite axis back.
fn finite_motion(velocity: Vec3) -> Vec3 {
    let [x, y, z] = finite_velocity([velocity.x, velocity.y, velocity.z]);
    Vec3::new(x, y, z)
}

/// A corrupt non-finite rotation axis (a loaded `Rotation`)
/// recovers to 0; a healthy axis stands, however huge
/// (`update_rotation` wraps whole turns before lerping).
/// `shot_rotation`/`update_rotation` already keep a corrupt
/// motion or old rotation from producing a NaN/infinite
/// rotation, but a loaded one was stored as-is: until a tick
/// happened to overwrite it, `to_nbt` saved the poisoned axis
/// straight back, the same stored-state gap `finite_motion`
/// closed for velocity.
fn finite_rotation(rotation: [f32; 2]) -> [f32; 2] {
    rotation.map(|axis| if axis.is_finite() { axis } else { 0.0 })
}

/// A corrupt non-finite `FallDistance` recovers to 0; a
/// finite value stands, however huge. It was the one stored
/// float with no such guard: position, velocity, and
/// rotation all recover at load, but a NaN/infinite fall
/// distance was stored as-is and saved straight back by
/// `to_nbt`, and no tick recomputes it from scratch, so
/// the poison would outlive every later move.
fn finite_fall_distance(fall_distance: f64) -> f64 {
    if fall_distance.is_finite() {
        fall_distance
    } else {
        0.0
    }
}

/// One tick's motion for a rocket attached to no entity: an angled
/// (dispenser/crossbow) rocket keeps its motion; any other is sped up
/// horizontally and lifted by 0.04. No gravity, no drag. A corrupt
/// non-finite velocity axis (e.g. a loaded `Motion`) recovers to 0
/// in either branch, as the other corrupt-input guards in this
/// file have it: passing it through would move the rocket to a
/// NaN/infinite position that no later tick can recover from, while
/// the healthy axes keep their motion (and a free rocket still
/// lifts). A huge finite axis whose thrust would overflow to
/// infinity likewise keeps its unscaled value instead. The
/// corrupt-axis recovery rides those same checks instead of a
/// separate finite scan of all three axes up front: a thrust
/// that is not finite is either a huge finite axis (kept
/// unscaled) or a corrupt one (recovered to 0), told apart on
/// that rare branch alone, and a lift that is not finite can
/// only come from a corrupt vertical axis -- a finite one,
/// `f64::MAX` included, lifts to a finite value -- so it
/// recovers to the 0.04 a recovered 0 lifts to. The wall-hit
/// factor 1.0 is the exact identity (sign of zero included)
/// on the recovered axes, so that tick skips both horizontal
/// multiplies and their overflow checks instead of
/// multiplying by 1.0.
fn next_motion(velocity: [f64; 3], angled: bool, horizontal_collision: bool) -> [f64; 3] {
    if angled {
        return finite_velocity(velocity);
    }
    let lifted = velocity[1] + 0.04;
    let lifted = if lifted.is_finite() { lifted } else { 0.04 };
    if horizontal_collision {
        let axis = |axis: f64| if axis.is_finite() { axis } else { 0.0 };
        [axis(velocity[0]), lifted, axis(velocity[2])]
    } else {
        let thrust = |axis: f64| {
            let scaled = axis * 1.15;
            if scaled.is_finite() {
                scaled
            } else if axis.is_finite() {
                axis
            } else {
                0.0
            }
        };
        [thrust(velocity[0]), lifted, thrust(velocity[2])]
    }
}

/// `FireworkRocketEntity.tick`'s elytra boost for one tick: the
/// boosted entity's velocity gains `look * 0.1 + (look * 1.5 -
/// velocity) * 0.5` per axis, so repeated ticks converge toward
/// 1.7x the look direction for the rocket's whole lifetime (the
/// flight duration is the boost duration; there is no separate
/// per-flight power). Applied only while fall-flying. A zero or
/// non-finite look is no direction (the Bedrock caller's
/// `look_vector` returns zero for a corrupt rotation): the
/// velocity stands, since the raw formula would otherwise decay
/// it halfway to zero every tick (or poison it with NaN) for a
/// rocket that is boosting toward nothing. A corrupt non-finite
/// velocity axis recovers to 0 before either branch, as
/// `next_motion` has it: passing it through the formula (or
/// returning it untouched on the no-direction branch) would
/// hand the caller a NaN/infinite player velocity no later
/// tick can recover from, while the healthy axes keep their
/// boost. The look's magnitude is likewise not trusted:
/// Horizon's `getLookAngle` (and the Bedrock caller's
/// `look_vector`) is a unit vector or the zero sentinel, so
/// a finite look is normalised to its direction first --
/// identity for every legitimate look, which the unit
/// fast path below now takes literally, skipping the
/// normalisation's divisions and square root when the
/// squared length is already 1 within rounding, as
/// Horizon boosts along its unit look as-is. Trusting the raw
/// magnitude let a corrupt look slip the old squared-length
/// guard both ways: `1e100` squared stayed finite and
/// boosted the player to ~`1e100`, while `1e-100` squared
/// stayed positive and the decay term halved the velocity
/// toward a direction of effectively nothing (and `1e200`
/// squared overflowed to infinity, disabling the boost
/// outright). Scaling by the largest axis before the norm
/// keeps huge and tiny directions exact, as the dispenser
/// launch's aim already has it; a zero or non-finite axis
/// is still no direction at all.
fn boost_velocity(velocity: [f64; 3], look: [f64; 3]) -> [f64; 3] {
    let velocity = finite_velocity(velocity);
    // No separate finite scan of the look: the squared
    // length below is NaN exactly when an axis is NaN, and
    // an infinite axis makes the slow path's scale
    // infinite, so the corrupt-look return rides values
    // already computed instead of three more checks a tick.
    // Fast path for the legitimate look, which is already a
    // unit vector: Horizon boosts along it as-is, so when
    // its squared length is 1 within rounding the six
    // divisions and the square root below would only
    // reproduce it (to within that rounding) every tick.
    // A corrupt magnitude falls outside the window -- huge
    // squares overflow to infinity, tiny ones underflow
    // toward 0, and the zero sentinel is 0 -- and still
    // takes the scaled normalisation below.
    let norm_sq = look[0] * look[0] + look[1] * look[1] + look[2] * look[2];
    let look = if (norm_sq - 1.0).abs() <= 1.0e-12 {
        look
    } else {
        let scale = look[0].abs().max(look[1].abs()).max(look[2].abs());
        if scale == 0.0 || !scale.is_finite() || norm_sq.is_nan() {
            return velocity;
        }
        let scaled = [look[0] / scale, look[1] / scale, look[2] / scale];
        let norm = (scaled[0] * scaled[0]
            + scaled[1] * scaled[1]
            + scaled[2] * scaled[2])
            .sqrt();
        [scaled[0] / norm, scaled[1] / norm, scaled[2] / norm]
    };
    // The gain folds algebraically: `v + look * 0.1 +
    // (look * 1.5 - v) * 0.5 == v * 0.5 + look * 0.85`, so
    // the per-tick boost is two multiplies and an add per
    // axis instead of three multiplies and two add/subtracts
    // (and no indexed loop for the compiler to unroll).
    // The folded form differs from the raw formula by at
    // most a few `EPSILON` absolute at ordinary speeds, and
    // its fixed point is still exactly the 1.7x look the raw
    // form converges to (`v = v * 0.5 + look * 0.85`). A
    // huge finite velocity is halved before the bounded
    // look term (the look is unit-length here) is added, so
    // it stays finite exactly as the raw form left it.
    [
        velocity[0] * 0.5 + look[0] * 0.85,
        velocity[1] * 0.5 + look[1] * 0.85,
        velocity[2] * 0.5 + look[2] * 0.85,
    ]
}

/// A uniform draw clamped into `0.0..=hi`; NaN reads as 0
/// (`f64::clamp` passes NaN through, which would poison the
/// launch velocity built from the draw).
fn clamp_draw(draw: f64, hi: f64) -> f64 {
    if draw.is_nan() { 0.0 } else { draw.clamp(0.0, hi) }
}

/// Hand-launch velocity (`FireworkRocketEntity`'s launch
/// constructor, the one `FireworkRocketItem.useOn` spawns): the
/// rocket leaves straight up at 0.05 with only a triangular
/// horizontal wobble, `random.triangle(0.0, 0.002297)` per axis
/// (`deviation * (nextDouble - nextDouble)`), never along the
/// player's look vector. `draws` are the four uniform draws in
/// x-then-z order, clamped into range (a NaN draw reads as 0,
/// as `f64::clamp` would pass it through) so a foreign RNG
/// cannot throw the rocket sideways or poison its velocity. The angled dispenser/crossbow
/// launch keeps its aimed constant motion instead
/// (`next_motion`).
pub fn hand_launch_velocity(draws: [f64; 4]) -> [f64; 3] {
    let triangle = |a: f64, b: f64| {
        0.002297 * (clamp_draw(a, 1.0) - clamp_draw(b, 1.0))
    };
    [triangle(draws[0], draws[1]), 0.05, triangle(draws[2], draws[3])]
}

/// Dispenser-launch velocity (Horizon's firework
/// `ProjectileDispenseBehavior` over `Projectile.shoot`): the
/// facing step gains +0.1 on Y before normalising, each axis
/// gains `nextGaussian() * 0.0075 * uncertainty` with the
/// firework uncertainty 1, and the whole vector is scaled by
/// the firework power 0.5 -- so an angled rocket leaves at
/// about half a block per tick, never at the generic
/// dispenser shot speed other projectiles share, and then
/// keeps that motion (`next_motion`). `draws` are six
/// uniform draws, one Box-Muller pair per axis in x/y/z
/// order, standing in for the rocket random's three gaussians
/// (the Bedrock caller's stream is uniform); foreign draws
/// clamp into range (a NaN draw reads as 0, as `f64::clamp`
/// would pass it through into a NaN velocity) and a
/// non-finite facing axis reads as 0. The aim is scaled by
/// its largest axis before normalising, so a huge finite
/// facing keeps its direction instead of squaring to
/// infinity and collapsing the normalised aim to zero; an
/// aim shorter than Horizon `Vec3.normalize`'s threshold
/// (~1e-5, e.g. a corrupt facing cancelling the +0.1 lift
/// to a residue) normalises to zero there, leaving only
/// the gaussian spread, instead of being scaled up to a
/// full-power launch along the residue. A horizontal facing
/// (four of the six dispenser directions) leaves the aim's
/// largest axis at exactly 1.0, so that launch skips the
/// three scaling divisions: dividing by 1.0 is the exact
/// identity, sign of zero included, so the velocity is
/// bit-for-bit the scaled path's.
pub fn dispenser_launch_velocity(facing: [f64; 3], draws: [f64; 6]) -> [f64; 3] {
    let step = |axis: f64| if axis.is_finite() { axis } else { 0.0 };
    let mut aim = [step(facing[0]), step(facing[1]) + 0.1, step(facing[2])];
    let scale = aim[0].abs().max(aim[1].abs()).max(aim[2].abs());
    if scale > 0.0 && scale != 1.0 {
        for axis in &mut aim {
            *axis /= scale;
        }
    }
    let norm = (aim[0] * aim[0] + aim[1] * aim[1] + aim[2] * aim[2])
        .sqrt()
        .max(1.0e-9);
    // `scale * norm` is the unscaled aim's length (the
    // scaled aim's norm is in 1..=sqrt(3), or 0 for a zero
    // aim); below `Vec3.normalize`'s threshold the aim is
    // zero, as there. A huge scale overflows the product
    // to infinity, which is not below the threshold.
    if scale * norm < 9.999999747378752e-6 {
        aim = [0.0; 3];
    }
    let gaussian = |radius_draw: f64, angle_draw: f64| {
        let u = clamp_draw(radius_draw, 1.0 - 1.0e-12);
        let radius = (-2.0 * (1.0 - u).ln()).sqrt();
        radius * (std::f64::consts::TAU * clamp_draw(angle_draw, 1.0)).cos()
    };
    let mut velocity = [0.0; 3];
    for axis in 0..3 {
        velocity[axis] = (aim[axis] / norm
            + gaussian(draws[2 * axis], draws[2 * axis + 1]) * 0.0075)
            * 0.5;
    }
    velocity
}

/// The Bedrock-carried rocket state: the slice of `Rocket` the
/// Bedrock projectile tick drives (life/lifetime from the launched
/// stack's flight, the angled flag, and the wall-hit thrust drop).
/// Built once at launch by [`Self::launched`]; the caller must not
/// re-derive the lifetime locally or fall back to a generic
/// projectile age.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BedrockRocket {
    life: i32,
    lifetime: i32,
    angled: bool,
    horizontal_collision: bool,
    /// Explosions on the launched stack: a rocket with none blasts
    /// for no damage, however long it flew.
    pub explosions: u8,
    /// `attachedToEntity` (elytra boost): ticked with
    /// [`Self::tick_attached`] instead of [`Self::next_motion`],
    /// and its blast deals the attached target full damage.
    attached: bool,
}
impl BedrockRocket {
    /// A rocket launched from a stack of `flight` duration (the
    /// stack's raw `Flight` NBT, default 1 -- the caller must not
    /// add 1: the `+1` in `10 * (flight + 1)` is applied inside
    /// [`lifetime_from_rolls`], so a pre-incremented flight would
    /// fly every rocket 10 ticks long): lifetime is derived once,
    /// here, from that flight and the two launch rolls.
    pub fn launched(
        flight: u8,
        angled: bool,
        explosions: u8,
        roll6: i32,
        roll7: i32,
    ) -> Self {
        Self {
            life: 0,
            lifetime: lifetime_from_rolls(flight, roll6, roll7),
            angled,
            horizontal_collision: false,
            explosions,
            attached: false,
        }
    }
    /// A rocket attached to a fall-flying entity (elytra boost,
    /// `FireworkRocketEntity`'s attached constructor): same
    /// flight-derived lifetime as [`Self::launched`], never
    /// angled; each tick boosts via [`Self::tick_attached`] and
    /// expiry blasts the attached target for full damage.
    pub fn launched_attached(
        flight: u8,
        explosions: u8,
        roll6: i32,
        roll7: i32,
    ) -> Self {
        Self {
            attached: true,
            ..Self::launched(flight, false, explosions, roll6, roll7)
        }
    }
    /// One attached tick (`FireworkRocketEntity.tick`'s attached
    /// branch): while this rocket is attached (built by
    /// [`Self::launched_attached`]) and the boosted entity is
    /// fall-flying its velocity becomes `boost_velocity`
    /// (identity for a zero/non-finite look);
    /// otherwise it is unchanged -- a free rocket ticked here
    /// by mistake boosts nobody. Either way a corrupt
    /// non-finite velocity axis recovers to 0 first (see
    /// `finite_velocity`): the unboosted return must not hand
    /// the caller back the NaN/infinite axis `boost_velocity`
    /// would have recovered. `life` advances either way;
    /// returns the
    /// velocity to apply and whether the rocket now explodes
    /// (`life > lifetime`, blast before removal as on expiry).
    pub fn tick_attached(
        &mut self,
        velocity: [f64; 3],
        look: [f64; 3],
        fall_flying: bool,
    ) -> ([f64; 3], bool) {
        self.life = self.life.saturating_add(1);
        // `boost_velocity` recovers a corrupt axis itself, so
        // the boosted path does not finite-check twice; only
        // the unboosted return needs it here.
        let velocity = if self.attached && fall_flying {
            boost_velocity(velocity, look)
        } else {
            finite_velocity(velocity)
        };
        (velocity, self.expired())
    }
    /// `FireworkRocketEntity.explode` in full: this rocket's
    /// attached target (only a [`Self::launched_attached`]
    /// rocket has one; the flag alone grants a free rocket's
    /// target no full damage) takes the unscaled
    /// `5 + 2 * explosions` (it is
    /// excluded from the scaled loop and hurt separately, at any
    /// distance and without a line-of-sight clip); every other
    /// living entity within 5 blocks takes the distance-scaled
    /// damage only with line of sight (Horizon clips to the
    /// entity's feet and mid-height and either clear ray counts,
    /// which the caller collapses into `line_of_sight`), and
    /// nothing without explosions.
    pub fn blast_damage_checked(
        &self,
        distance: f64,
        line_of_sight: bool,
        is_attached_target: bool,
    ) -> f64 {
        if self.explosions == 0 {
            return 0.0;
        }
        let base = 5.0 + 2.0 * f64::from(self.explosions);
        if self.attached && is_attached_target {
            return base;
        }
        if !line_of_sight || !(0.0..=5.0).contains(&distance) {
            return 0.0;
        }
        // `* 0.2` for `/ 5.0`: this runs once per blast target,
        // and the division was a `divsd` feeding the `sqrtsd`
        // where a `mulsd` now stands. The scaled factor differs
        // from the divided form by at most 1 ulp, and both
        // endpoints stay exact (`5.0 * 0.2 == 1.0`, `0.0` at
        // the rim), so centre and rim damage are unchanged.
        base * ((5.0 - distance) * 0.2).sqrt()
    }
    /// This tick's motion (see `next_motion`).
    pub fn next_motion(&self, velocity: [f64; 3]) -> [f64; 3] {
        next_motion(velocity, self.angled, self.horizontal_collision)
    }
    /// Record one flown tick: `wanted` is the move asked for, `moved`
    /// the move actually made (a shortfall on X/Z is the wall hit that
    /// drops next tick's thrust). Increments `life` and reports
    /// whether the rocket now explodes (`life > lifetime`).
    pub fn advance(&mut self, wanted: [f64; 3], moved: [f64; 3]) -> bool {
        // Same `Entity.move` owner as `Rocket::apply_move`: only a
        // shortfall >= 1e-5 on doubles (or NaN) is a wall hit.
        // The shortfall itself is the per-axis gate, one subtract
        // and compare instead of an equality plus a finite check:
        // it is 0 exactly for a finite axis moved as wanted
        // (signed zeros included, and distinct finite axes never
        // subtract to 0 -- close ones subtract exactly, far ones
        // to a large or infinite difference), which the owner
        // never calls blocked, so that axis skips the owner's
        // subtract/abs/NaN checks; a NaN axis or an infinite axis
        // moved exactly as wanted subtracts to NaN, hence still
        // falls through to the owner unchanged, as any real
        // shortfall does. Gating each axis on its own shortfall
        // (instead of one joint no-wall test feeding both owner
        // calls) also skips the owner for the exact axis of a
        // mixed tick -- one axis resolved exactly, the other
        // short by a sub-epsilon amount -- where the joint form
        // still paid both owner calls to learn neither blocked.
        self.horizontal_collision = ((wanted[0] - moved[0]) != 0.0
            && horizon_world::entity_move::horizontal_axis_blocked(wanted[0], moved[0]))
            || ((wanted[2] - moved[2]) != 0.0
                && horizon_world::entity_move::horizontal_axis_blocked(wanted[2], moved[2]));
        self.life = self.life.saturating_add(1);
        self.expired()
    }
    /// Whether `life` has passed `lifetime` (see `life_expired`).
    pub fn expired(&self) -> bool {
        life_expired(self.life, self.lifetime)
    }
    /// `FireworkRocketEntity.onHit`: only an angled
    /// (dispenser/crossbow) rocket explodes and is discarded on an
    /// entity or block hit; a hand-launched one flies on (a wall
    /// only sets `horizontal_collision` via [`Self::advance`]).
    pub fn explodes_on_hit(&self) -> bool {
        self.angled
    }
}
horizon_client::impl_joined!(Rocket);
horizon_mod_runtime::impl_attachment_lifetime!(Rocket);
impl horizon_client::entity_rules::EntityRules for Rocket {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lifetime_is_ten_times_flight_plus_one_plus_the_two_rolls() {
        for flight in [0u8, 1, 2, 3] {
            for seed in 0..64 {
                let mut random = horizon_core::random::EntityRandom::own(
                    horizon_core::random::LegacyRandom::new(seed),
                );
                let lifetime = lifetime_for_flight(flight, &mut random);
                let base = 10 * (1 + i32::from(flight));
                assert!(
                    (base..=base + 11).contains(&lifetime),
                    "flight {flight} seed {seed}: {lifetime}"
                );
            }
            // Exact endpoints: the `+1` is Horizon's, so even a
            // flight-0 rocket lives at least 10 ticks and a
            // flight-1 one 20..=31; foreign rolls still clamp.
            let base = 10 * (1 + i32::from(flight));
            assert_eq!(lifetime_from_rolls(flight, 0, 0), base);
            assert_eq!(lifetime_from_rolls(flight, 5, 6), base + 11);
            assert_eq!(lifetime_from_rolls(flight, 99, -3), base + 5);
        }
    }

    #[test]
    fn launched_derives_lifetime_from_the_stack_and_expires_strictly_after_it() {
        // Default stack: flight 1, so lifetime is 10 * (1 + 1) = 20
        // plus the two rolls (Horizon's `1 + flight`, not flight alone).
        let item = ItemStack::new("minecraft:firework_rocket", 1);
        let mut rocket = Rocket::launched(9, Vec3::ZERO, Vec3::new(0.0, 1.0, 0.0), item, true);
        assert_eq!(rocket.id, 9);
        assert!(rocket.angled);
        assert!(!rocket.has_been_shot);
        assert_eq!(rocket.life, 0);
        assert!((20..=31).contains(&rocket.lifetime), "{}", rocket.lifetime);
        assert!(rocket.explosions().is_empty());
        // life == lifetime still flies; the next tick explodes.
        rocket.life = rocket.lifetime;
        assert!(!rocket.expired());
        rocket.life += 1;
        assert!(rocket.expired());
    }

    #[test]
    fn launched_and_remote_share_the_fresh_defaults() {
        // Both constructors ride `blank`: the launched rocket
        // keeps only what its launch owns (stack, angled flag,
        // flight lifetime, unposted shot) over the same fresh
        // defaults the remote one gets, instead of building
        // the remote defaults and overwriting them. A corrupt
        // position/velocity axis recovers to 0 on both paths.
        let item = ItemStack::new("minecraft:firework_rocket", 1);
        let launched = Rocket::launched(
            9,
            Vec3::new(f64::NAN, 64.0, f64::INFINITY),
            Vec3::new(f64::NEG_INFINITY, 0.5, f64::NAN),
            item,
            true,
        );
        assert_eq!(launched.position, Vec3::new(0.0, 64.0, 0.0));
        assert_eq!(launched.previous, launched.position);
        assert_eq!(launched.velocity, Vec3::new(0.0, 0.5, 0.0));
        assert_eq!(launched.rotation, [0.0, 0.0]);
        assert_eq!(launched.life, 0);
        assert!((20..=31).contains(&launched.lifetime));
        assert!(launched.angled && !launched.has_been_shot);
        assert!(launched.guest.is_none() && launched.owner.is_none());
        assert!(launched.owner_uuid.is_none());
        assert!(!launched.left_owner && launched.attached_to.is_none());
        assert!(!launched.on_ground && !launched.horizontal_collision);
        assert!(launched.can_break.is_none() && !launched.silent);
        assert_eq!(launched.fire_ticks, 0);
        assert_eq!(launched.fall_distance, 0.0);
        assert_eq!(launched.stuck, Vec3::ZERO);
        assert!(!launched.was_touching_water && launched.first_tick);
        // The remote rocket differs only where its kind owns
        // the value: no expiry, never angled, shot posted.
        let remote = Rocket::remote(
            7,
            Vec3::new(f64::INFINITY, 64.0, f64::NAN),
            Vec3::new(0.0, f64::INFINITY, -2.0),
        );
        assert_eq!(remote.position, Vec3::new(0.0, 64.0, 0.0));
        assert_eq!(remote.previous, remote.position);
        assert_eq!(remote.velocity, Vec3::new(0.0, 0.0, -2.0));
        assert_eq!(remote.lifetime, i32::MAX);
        assert!(!remote.angled && remote.has_been_shot);
        assert_eq!(remote.life, 0);
        assert!(remote.first_tick && !remote.was_touching_water);
    }

    #[test]
    fn explosions_derive_from_the_item_without_a_duplicate_copy() {
        // The stack is the explosions' single owner: no
        // construction path clones a duplicate copy out of it,
        // and every path reads the same (here default, empty)
        // explosions back through the accessor. The flight
        // launch derives its lifetime from is likewise read
        // without the clone, and stays the default 1.
        let item = ItemStack::new("minecraft:firework_rocket", 1);
        assert_eq!(flight_of(&item), 1);
        let (flight, explosions) = fireworks_of(&item);
        assert_eq!(flight, 1);
        assert!(explosions.is_empty());
        let launched =
            Rocket::launched(9, Vec3::ZERO, Vec3::ZERO, item, false);
        assert!(launched.explosions().is_empty());
        assert!((20..=31).contains(&launched.lifetime));
        let remote = Rocket::remote(7, Vec3::ZERO, Vec3::ZERO);
        assert!(remote.explosions().is_empty());
        // A load replaces the stack whole, so the explosions
        // follow it with no separate copy to resync: loading
        // the default stack over a live rocket keeps them the
        // loaded stack's own.
        let mut live = Rocket::remote(7, Vec3::ZERO, Vec3::ZERO);
        live.load_nbt(RocketNbt {
            position: Vec3::ZERO,
            motion: Vec3::ZERO,
            life: 4,
            lifetime: 21,
            item: None,
            angled: false,
            owner: None,
            owner_uuid: None,
            left_owner: false,
            on_ground: false,
            rotation: [0.0, 0.0],
            has_been_shot: true,
            can_break: None,
            silent: false,
            fire_ticks: 0,
            fall_distance: 0.0,
        });
        assert!(live.explosions().is_empty());
        assert_eq!(flight_of(&live.item), 1);
    }

    #[test]
    fn wall_hit_keeps_this_ticks_thrust_and_drops_the_next_ticks() {
        let mut rocket = Rocket::remote(7, Vec3::ZERO, Vec3::new(1.0, 0.5, -2.0));
        // This tick thrusts x1.15 and lifts vy by 0.04...
        let motion = rocket.next_motion();
        assert_eq!((motion.x, motion.y, motion.z), (1.15, 0.54, -2.3));
        // ...but the move is stopped on X by a wall.
        rocket.apply_move(motion, Vec3::new(0.25, motion.y, motion.z), motion);
        assert!(rocket.horizontal_collision);
        assert!(!rocket.on_ground);
        // Position advanced by the resolved move only, while the velocity
        // is the full pre-move motion (setDeltaMovement(movement2)), not
        // the pre-thrust velocity.
        assert_eq!(
            (rocket.position.x, rocket.position.y, rocket.position.z),
            (0.25, 0.54, -2.3)
        );
        assert_eq!(
            (rocket.velocity.x, rocket.velocity.y, rocket.velocity.z),
            (1.15, 0.54, -2.3)
        );
        // Next tick: no further horizontal thrust, lift still applies.
        let next = rocket.next_motion();
        assert_eq!((next.x, next.z), (1.15, -2.3));
        assert!((next.y - 0.58).abs() < 1e-12, "{}", next.y);
    }

    #[test]
    fn landing_uses_the_same_mth_equal_epsilon_as_a_wall_hit() {
        // Entity.move grounds only when a downward move was
        // stopped past Mth.equal's double epsilon: a
        // sub-epsilon shortfall is not a landing (an exact
        // `!=` grounded it), at the epsilon it is, a stopped
        // upward move never grounds, and a NaN resolved move
        // counts as stopped, as on the horizontal axes.
        let mut rocket = Rocket::remote(7, Vec3::ZERO, Vec3::ZERO);
        let down = Vec3::new(0.0, -1.0, 0.0);
        rocket.apply_move(down, Vec3::new(0.0, -1.0 + 5.0e-6, 0.0), down);
        assert!(!rocket.on_ground);
        rocket.apply_move(
            down,
            Vec3::new(0.0, -1.0 + f64::from(1.0e-5f32), 0.0),
            down,
        );
        assert!(!rocket.on_ground);
        // At the epsilon itself it grounds (small magnitudes:
        // -1.0 + 1e-5 rounds to a shortfall just under 1e-5).
        let short_down = Vec3::new(0.0, -2.0e-5, 0.0);
        rocket.apply_move(short_down, Vec3::new(0.0, -1.0e-5, 0.0), short_down);
        assert!(rocket.on_ground);
        let up = Vec3::new(0.0, 1.0, 0.0);
        rocket.apply_move(up, Vec3::new(0.0, 0.0, 0.0), up);
        assert!(!rocket.on_ground);
        rocket.apply_move(down, Vec3::new(0.0, f64::NAN, 0.0), down);
        assert!(rocket.on_ground);
    }

    #[test]
    fn corrupt_stuck_multiplier_is_discarded_not_applied() {
        let mut rocket = Rocket::remote(7, Vec3::ZERO, Vec3::ZERO);
        let motion = Vec3::new(1.0, 1.0, -2.0);
        // A real cobweb multiplier scales this move only and
        // is used up.
        rocket.stuck = Vec3::new(0.25, 0.05, 0.25);
        assert_eq!(rocket.stuck_move(motion), Vec3::new(0.25, 0.05, -0.5));
        assert_eq!(rocket.stuck, Vec3::ZERO);
        // An infinite axis must not scale the wanted move to
        // infinity/NaN (0 * inf) and poison the position; a
        // NaN multiplier, whose length_squared fails the
        // threshold test, must not linger pending forever.
        // Both are discarded and the move stands unscaled.
        rocket.stuck = Vec3::new(f64::INFINITY, 0.05, 0.25);
        assert_eq!(rocket.stuck_move(Vec3::new(0.0, 1.0, -2.0)),
                   Vec3::new(0.0, 1.0, -2.0));
        assert_eq!(rocket.stuck, Vec3::ZERO);
        rocket.stuck = Vec3::new(f64::NAN, 0.05, 0.25);
        assert_eq!(rocket.stuck_move(motion), motion);
        assert_eq!(rocket.stuck, Vec3::ZERO);
        // A huge finite multiplier overflowing a component
        // falls back to that component unscaled; a zero
        // component stays zero.
        rocket.stuck = Vec3::new(1.0e308, 1.0e308, 0.25);
        assert_eq!(rocket.stuck_move(Vec3::new(10.0, 0.0, -2.0)),
                   Vec3::new(10.0, 0.0, -0.5));
        assert_eq!(rocket.stuck, Vec3::ZERO);
        // A sub-threshold multiplier (length_squared <= 1e-7)
        // neither scales the move nor is used up: vanilla
        // leaves it pending.
        rocket.stuck = Vec3::new(1.0e-4, 0.0, 0.0);
        assert_eq!(rocket.stuck_move(motion), motion);
        assert_eq!(rocket.stuck, Vec3::new(1.0e-4, 0.0, 0.0));
    }

    #[test]
    fn bedrock_rocket_flies_and_expires_by_its_flight() {
        // Flight 3 with max rolls: lifetime 10 * (1 + 3) + 5 + 6 = 51.
        let mut rocket = BedrockRocket::launched(3, false, 2, 5, 6);
        assert_eq!(rocket.lifetime, 51);
        // The caller passes the stack's raw `Flight`: the `+1`
        // is inside the lifetime, so raw flight 1 with no rolls
        // lives exactly 20 (a caller-side `flight + 1` would
        // give 30), raw flight 0 exactly 10, and the attached
        // constructor takes the same raw value.
        assert_eq!(BedrockRocket::launched(1, false, 0, 0, 0).lifetime, 20);
        assert_eq!(BedrockRocket::launched(0, false, 0, 0, 0).lifetime, 10);
        assert_eq!(BedrockRocket::launched_attached(1, 0, 0, 0).lifetime, 20);
        // Non-angled: horizontal x1.15, vy + 0.04, no gravity/drag.
        assert_eq!(rocket.next_motion([1.0, 0.5, -2.0]), [1.15, 0.54, -2.3]);
        // A wall-shortened move drops next tick's thrust to 1.0.
        assert!(!rocket.advance([1.15, 0.54, -2.3], [0.25, 0.54, -2.3]));
        assert!(rocket.horizontal_collision);
        assert_eq!(rocket.next_motion([1.15, 0.54, -2.3]), [1.15, 0.58, -2.3]);
        // A sub-`Mth.equal` shortfall (< 1e-5) is not a wall hit:
        // thrust stays 1.15; at the threshold it drops, and a NaN
        // resolved move counts as blocked, as `Entity.move` has it.
        assert!(!rocket.advance([1.0, 0.0, 0.0], [1.0 - 5.0e-6, 0.0, 0.0]));
        assert!(!rocket.horizontal_collision);
        assert_eq!(rocket.next_motion([1.0, 0.0, 0.0])[0], 1.15);
        // The double overload's epsilon is the double 1e-5,
        // not the float 1e-5f32 (9.999999747e-6): a shortfall
        // between them is still `Mth.equal` on the Vec3
        // doubles `Entity.move` compares, so thrust stands;
        // at the double epsilon it drops.
        assert!(!rocket.advance(
            [1.0, 0.0, 0.0],
            [1.0 - f64::from(1.0e-5f32), 0.0, 0.0]
        ));
        assert!(!rocket.horizontal_collision);
        // At the epsilon itself it drops (small magnitudes:
        // 1.0 - 1e-5 rounds to a shortfall just under 1e-5).
        assert!(!rocket.advance([2.0e-5, 0.0, 0.0], [1.0e-5, 0.0, 0.0]));
        assert!(rocket.horizontal_collision);
        assert!(!rocket.advance([1.0, 0.0, 0.0], [f64::NAN, 0.0, 0.0]));
        assert!(rocket.horizontal_collision);
        // The no-wall fast path: both horizontal axes moved
        // exactly as wanted (a signed zero included) clears
        // the wall flag and keeps next tick's thrust, without
        // the owner's shortfall checks. An infinite axis moved
        // exactly as wanted is not that case -- its shortfall
        // is NaN, so the owner still calls it blocked, on
        // either horizontal axis.
        assert!(!rocket.advance([1.15, 0.54, -0.0], [1.15, 0.54, 0.0]));
        assert!(!rocket.horizontal_collision);
        assert_eq!(rocket.next_motion([1.0, 0.0, 0.0])[0], 1.15);
        assert!(!rocket.advance(
            [f64::INFINITY, 0.0, 1.0],
            [f64::INFINITY, 0.0, 1.0]
        ));
        assert!(rocket.horizontal_collision);
        assert!(!rocket.advance(
            [1.0, 0.0, f64::NEG_INFINITY],
            [1.0, 0.0, f64::NEG_INFINITY]
        ));
        assert!(rocket.horizontal_collision);
        // life == lifetime still flies; the next tick explodes.
        rocket.life = rocket.lifetime - 1;
        assert!(!rocket.advance([0.0; 3], [0.0; 3]));
        assert!(rocket.advance([0.0; 3], [0.0; 3]));
        // Angled rockets keep constant motion; foreign rolls clamp.
        let angled = BedrockRocket::launched(1, true, 0, 99, -3);
        assert_eq!(angled.lifetime, 25);
        assert_eq!(angled.next_motion([0.0, 0.0, 1.5]), [0.0, 0.0, 1.5]);
        // Blast damage: 2 explosions deal 9 at the centre, scaled by
        // sqrt((5 - d) / 5), nothing past 5 blocks, with no stars, or
        // without line of sight (the wall case the Bedrock caller
        // now clips for).
        assert_eq!(rocket.blast_damage_checked(0.0, true, false), 9.0);
        assert!((rocket.blast_damage_checked(2.5, true, false)
            - 9.0 * 0.5f64.sqrt()).abs() < 1e-12);
        assert_eq!(rocket.blast_damage_checked(5.0, true, false), 0.0);
        assert_eq!(rocket.blast_damage_checked(5.1, true, false), 0.0);
        assert_eq!(rocket.blast_damage_checked(0.0, false, false), 0.0);
        assert_eq!(angled.blast_damage_checked(0.0, true, false), 0.0);
        // onHit: only the angled rocket explodes/discards on a hit.
        assert!(!rocket.explodes_on_hit());
        assert!(angled.explodes_on_hit());
    }

    #[test]
    fn hand_launch_leaves_straight_up_with_triangular_wobble() {
        // Equal draws cancel: pure 0.05 rise, no look direction.
        assert_eq!(hand_launch_velocity([0.5; 4]), [0.0, 0.05, 0.0]);
        // Extreme draws bound the wobble at the 0.002297
        // deviation, x drawn before z.
        assert_eq!(
            hand_launch_velocity([1.0, 0.0, 0.0, 1.0]),
            [0.002297, 0.05, -0.002297]
        );
        // Foreign out-of-range draws clamp instead of throwing
        // the rocket sideways.
        assert_eq!(
            hand_launch_velocity([9.0, -9.0, -9.0, 9.0]),
            [0.002297, 0.05, -0.002297]
        );
        // NaN draws read as 0, never a NaN velocity.
        assert_eq!(
            hand_launch_velocity([f64::NAN; 4]),
            [0.0, 0.05, 0.0]
        );
        assert_eq!(
            hand_launch_velocity([f64::NAN, 0.0, 0.0, f64::NAN]),
            [0.0, 0.05, 0.0]
        );
        // The first flown tick lifts vy by the usual 0.04.
        let v = hand_launch_velocity([0.5; 4]);
        assert_eq!(next_motion(v, false, false), [0.0, 0.09, 0.0]);
    }

    #[test]
    fn dispenser_launch_uses_the_firework_power_not_the_generic_shot() {
        // Zero radius draws are zero gaussians: a horizontal
        // facing normalises (1, 0.1, 0) and scales by the
        // firework power 0.5, not the generic 1.5 shot.
        let east = dispenser_launch_velocity([1.0, 0.0, 0.0], [0.0; 6]);
        let norm = 1.01f64.sqrt();
        assert_eq!(east, [0.5 / norm, 0.05 / norm, 0.0]);
        let speed = (east[0] * east[0] + east[1] * east[1]).sqrt();
        assert!((speed - 0.5).abs() < 1e-12, "{speed}");
        // The other three horizontal facings share east's
        // largest aim axis of exactly 1.0 and so its
        // skip-the-scaling-divisions path: each still
        // normalises (facing, +0.1 lift) and scales by the
        // 0.5 power, bit-for-bit as the scaled path left it,
        // and a facing whose lift cancels to an aim of
        // exactly (1, 0, 0) leaves at exactly the 0.5 power.
        assert_eq!(
            dispenser_launch_velocity([-1.0, 0.0, 0.0], [0.0; 6]),
            [-0.5 / norm, 0.05 / norm, 0.0]
        );
        assert_eq!(
            dispenser_launch_velocity([0.0, 0.0, -1.0], [0.0; 6]),
            [0.0, 0.05 / norm, -0.5 / norm]
        );
        assert_eq!(
            dispenser_launch_velocity([0.0, 0.0, 1.0], [0.0; 6]),
            [0.0, 0.05 / norm, 0.5 / norm]
        );
        assert_eq!(
            dispenser_launch_velocity([1.0, -0.1, 0.0], [0.0; 6]),
            [0.5, 0.0, 0.0]
        );
        // Vertical facings: the +0.1 aim lift normalises away,
        // up and down both leave at exactly the 0.5 power.
        assert_eq!(
            dispenser_launch_velocity([0.0, 1.0, 0.0], [0.0; 6]),
            [0.0, 0.5, 0.0]
        );
        assert_eq!(
            dispenser_launch_velocity([0.0, -1.0, 0.0], [0.0; 6]),
            [0.0, -0.5, 0.0]
        );
        // Uncertainty 1: a +1 gaussian on X and -1 on Y shift
        // each axis by 0.0075 before the 0.5 scale (radius draw
        // 1 - e^-0.5 is radius 1; angle 0 / 0.5 flips the sign).
        let radius_one = 1.0 - (-0.5f64).exp();
        let spread = dispenser_launch_velocity(
            [1.0, 0.0, 0.0],
            [radius_one, 0.0, radius_one, 0.5, 0.0, 0.0],
        );
        assert!((spread[0] - (1.0 / norm + 0.0075) * 0.5).abs() < 1e-12);
        assert!((spread[1] - (0.1 / norm - 0.0075) * 0.5).abs() < 1e-12);
        assert_eq!(spread[2], 0.0);
        // NaN draws are zero gaussians, never a NaN velocity.
        assert_eq!(
            dispenser_launch_velocity([1.0, 0.0, 0.0], [f64::NAN; 6]),
            east
        );
        // A huge finite facing keeps its direction: squaring
        // it for the norm would overflow to infinity and
        // collapse the normalised aim (and so the launch) to
        // the gaussian spread alone. The +0.1 lift is lost
        // against 1e308, so the rocket leaves due east at
        // exactly the 0.5 power; a huge diagonal likewise
        // normalises instead of vanishing.
        let huge = dispenser_launch_velocity([1.0e308, 0.0, 0.0], [0.0; 6]);
        assert_eq!(huge[0], 0.5);
        assert!(huge[1].abs() < 1.0e-300, "{}", huge[1]);
        assert_eq!(huge[2], 0.0);
        let diagonal =
            dispenser_launch_velocity([f64::MAX, 0.0, f64::MAX], [0.0; 6]);
        assert!(diagonal[1].abs() < 1.0e-300, "{}", diagonal[1]);
        assert!((diagonal[0] - 0.5 / 2.0f64.sqrt()).abs() < 1e-12);
        assert_eq!(diagonal[0], diagonal[2]);
        // A corrupt facing cancelling the +0.1 lift to a
        // residue shorter than `Vec3.normalize`'s ~1e-5
        // threshold normalises to zero there: with zero
        // gaussians the rocket does not leave at all,
        // instead of at full 0.5 power along the residue.
        // Just past the threshold the aim stands and the
        // launch is full-power along it, as an ordinary
        // facing's is.
        assert_eq!(
            dispenser_launch_velocity([9.0e-6, -0.1, 0.0], [0.0; 6]),
            [0.0, 0.0, 0.0]
        );
        assert_eq!(
            dispenser_launch_velocity([2.0e-5, -0.1, 0.0], [0.0; 6]),
            [0.5, 0.0, 0.0]
        );
        // The angled rocket then keeps this motion unchanged.
        assert_eq!(next_motion(east, true, false), east);
    }

    #[test]
    fn attached_rocket_boosts_by_the_horizon_formula_and_blasts_full() {
        // Flight 1, no rolls: lifetime 10 * (1 + 1) = 20, attached,
        // 2 explosions.
        let mut rocket = BedrockRocket::launched_attached(1, 2, 0, 0);
        assert!(rocket.attached && !rocket.angled);
        assert_eq!(rocket.lifetime, 20);
        // One fall-flying tick: v += look*0.1 + (look*1.5 - v)*0.5.
        let (velocity, expired) =
            rocket.tick_attached([0.0, 0.0, 2.0], [0.0, 0.0, 1.0], true);
        assert!(!expired);
        assert_eq!(velocity, [0.0, 0.0, 2.0 + 0.1 + (1.5 - 2.0) * 0.5]);
        // Not fall-flying: velocity untouched, life still advances.
        let (velocity, _) =
            rocket.tick_attached(velocity, [0.0, 0.0, 1.0], false);
        assert_eq!(velocity[2], 1.85);
        assert_eq!(rocket.life, 2);
        // A zero look (the caller's corrupt-rotation sentinel)
        // boosts nobody: the raw formula would halve the
        // velocity toward zero every tick. NaN/inf looks are
        // likewise identity, never a poisoned velocity; life
        // still advances through tick_attached.
        assert_eq!(boost_velocity([1.0, -2.0, 3.0], [0.0; 3]),
                   [1.0, -2.0, 3.0]);
        assert_eq!(boost_velocity([1.0, -2.0, 3.0], [f64::NAN, 0.0, 1.0]),
                   [1.0, -2.0, 3.0]);
        assert_eq!(
            boost_velocity([1.0, -2.0, 3.0], [f64::INFINITY, 0.0, 0.0]),
            [1.0, -2.0, 3.0]);
        let mut corrupt = BedrockRocket::launched_attached(1, 0, 0, 0);
        let (velocity, _) =
            corrupt.tick_attached([0.0, 0.0, 2.0], [0.0; 3], true);
        assert_eq!(velocity, [0.0, 0.0, 2.0]);
        assert_eq!(corrupt.life, 1);
        // Repeated boosts converge toward 1.7x look, never past it.
        let mut v = [0.0; 3];
        for _ in 0..64 {
            v = boost_velocity(v, [1.0, 0.0, 0.0]);
        }
        assert!((v[0] - 1.7).abs() < 1e-9, "{}", v[0]);
        // Expiry is the same strict life > lifetime.
        rocket.life = rocket.lifetime;
        assert!(rocket.tick_attached([0.0; 3], [0.0; 3], true).1);
        // Explode: attached target full 5 + 2*2 at any distance /
        // without line of sight; others need line of sight and
        // take the scaled damage; no explosions, no damage.
        assert_eq!(rocket.blast_damage_checked(99.0, false, true), 9.0);
        assert_eq!(rocket.blast_damage_checked(0.0, false, false), 0.0);
        assert_eq!(rocket.blast_damage_checked(0.0, true, false), 9.0);
        assert_eq!(
            BedrockRocket::launched_attached(1, 0, 0, 0)
                .blast_damage_checked(0.0, false, true),
            0.0
        );
        // A free rocket has no attached target and boosts
        // nobody: the flag alone grants neither the unscaled
        // blast (it falls back to the scaled, line-of-sight
        // loop) nor the elytra boost.
        let mut free = BedrockRocket::launched(1, false, 2, 0, 0);
        assert_eq!(free.blast_damage_checked(99.0, false, true), 0.0);
        assert_eq!(free.blast_damage_checked(0.0, true, true), 9.0);
        let (velocity, _) =
            free.tick_attached([0.0, 0.0, 2.0], [0.0, 0.0, 1.0], true);
        assert_eq!(velocity, [0.0, 0.0, 2.0]);
        assert_eq!(free.life, 1);
        // The Horizon body boosts through the same owner formula,
        // but only while attached: a free rocket boosts nobody
        // (its tick is the free-flight branch), life advancing
        // either way.
        let mut body = Rocket::remote(7, Vec3::ZERO, Vec3::ZERO);
        let unboosted =
            body.attached_boost(Vec3::ZERO, Vec3::new(0.0, 0.0, 1.0), true);
        assert_eq!((unboosted.x, unboosted.y, unboosted.z), (0.0, 0.0, 0.0));
        body.attached_to = Some(7);
        let boosted =
            body.attached_boost(Vec3::ZERO, Vec3::new(0.0, 0.0, 1.0), true);
        assert_eq!((boosted.x, boosted.y, boosted.z), (0.0, 0.0, 0.85));
        assert_eq!(body.life, 2);
    }

    #[test]
    fn load_nbt_replaces_the_owner_and_clears_the_guest() {
        let mut rocket = Rocket::remote(7, Vec3::ZERO, Vec3::ZERO);
        rocket.set_owner(Some(Who::Player), None, Some(3));
        // Stale transient move state from before the load.
        rocket.horizontal_collision = true;
        rocket.stuck = Vec3::new(0.25, 0.05, 0.25);
        rocket.was_touching_water = true;
        rocket.first_tick = false;
        rocket.attached_to = Some(9);
        rocket.load_nbt(RocketNbt {
            position: Vec3::new(f64::INFINITY, 64.0, f64::NAN),
            motion: Vec3::new(f64::NAN, 0.5, f64::NEG_INFINITY),
            life: 4,
            lifetime: 21,
            item: None,
            angled: false,
            owner: None,
            owner_uuid: Some([1, 2, 3, 4]),
            left_owner: true,
            on_ground: false,
            rotation: [0.0, 0.0],
            has_been_shot: true,
            can_break: None,
            silent: false,
            fire_ticks: 0,
            fall_distance: 0.0,
        });
        assert_eq!(rocket.id, 7);
        // What it boosts is the live rocket's, not the save's,
        // and corrupt loaded axes recover as `from_nbt`'s do.
        assert_eq!(rocket.attached_to, Some(9));
        assert_eq!(rocket.position, Vec3::new(0.0, 64.0, 0.0));
        assert_eq!(rocket.previous, rocket.position);
        assert_eq!(rocket.velocity, Vec3::new(0.0, 0.5, 0.0));
        assert!(rocket.owner.is_none());
        assert_eq!(rocket.owner_uuid, Some([1, 2, 3, 4]));
        assert_eq!(rocket.guest, None);
        assert_eq!((rocket.life, rocket.lifetime), (4, 21));
        // The loaded rocket has not moved: no stale wall hit dropping
        // its thrust, no stale stuck multiplier scaling its move.
        assert!(!rocket.horizontal_collision);
        assert_eq!(rocket.horizontal_acceleration(), 1.15);
        assert_eq!(rocket.stuck, Vec3::ZERO);
        assert!(!rocket.was_touching_water);
        assert!(rocket.first_tick);
    }

    #[test]
    fn life_counter_saturates_instead_of_overflowing_at_i32_max() {
        // A rocket loaded with `Life` at `i32::MAX` and a smaller
        // `LifeTime` is already past expiry: one more tick must
        // report expiry, not panic on overflow (debug) or wrap
        // `life` to `i32::MIN` and fly on (release). Every tick
        // site that advances the counter is covered except
        // `Rocket::remote_step`, which needs a collision scene.
        let mut free = BedrockRocket::launched(1, false, 1, 0, 0);
        free.life = i32::MAX;
        assert!(free.advance([0.0; 3], [0.0; 3]));
        assert_eq!(free.life, i32::MAX);

        let mut attached = BedrockRocket::launched_attached(1, 1, 0, 0);
        attached.life = i32::MAX;
        let (_, expired) =
            attached.tick_attached([0.0; 3], [0.0, 0.0, 1.0], true);
        assert!(expired);
        assert_eq!(attached.life, i32::MAX);

        let mut body = Rocket::remote(7, Vec3::ZERO, Vec3::ZERO);
        body.life = i32::MAX;
        body.lifetime = 10;
        let _ = body.attached_boost(Vec3::ZERO, Vec3::new(0.0, 0.0, 1.0), true);
        assert_eq!(body.life, i32::MAX);
        assert!(body.expired());
    }

    #[test]
    fn owner_uuid_round_trips_for_mob_and_player_owners() {
        use horizon_core::nbt::Tag;
        let saved_owner = |rocket: &Rocket, player: Option<[i32; 4]>| {
            rocket.to_nbt([0; 4], player, None).get("Owner").cloned()
        };
        // A mob owner is named by id in `Who`, so its UUID must be
        // retained beside it or the save drops `Owner` entirely.
        let mut rocket = Rocket::remote(7, Vec3::ZERO, Vec3::ZERO);
        rocket.set_owner(Some(Who::Mob(42)), Some([5, 6, 7, 8]), None);
        assert_eq!(rocket.owner_uuid, Some([5, 6, 7, 8]));
        assert_eq!(
            saved_owner(&rocket, None),
            Some(Tag::IntArray(vec![5, 6, 7, 8]))
        );
        // A player owner retained from its save re-saves even when the
        // caller supplies no `player` UUID; a supplied one still wins.
        rocket.set_owner(Some(Who::Player), Some([1, 2, 3, 4]), Some(3));
        assert_eq!(
            saved_owner(&rocket, None),
            Some(Tag::IntArray(vec![1, 2, 3, 4]))
        );
        assert_eq!(
            saved_owner(&rocket, Some([9, 9, 9, 9])),
            Some(Tag::IntArray(vec![9, 9, 9, 9]))
        );
        // Clearing the owner clears the retained UUID with it.
        rocket.set_owner(None, None, None);
        assert_eq!(rocket.owner_uuid, None);
        assert_eq!(saved_owner(&rocket, None), None);
    }

    #[test]
    fn corrupt_velocity_recovers_instead_of_poisoning_the_move() {
        // A non-finite axis (a loaded corrupt `Motion`) must not
        // pass through `next_motion` into the caller's move: the
        // rocket would land at a NaN/infinite position no later
        // tick recovers from. It recovers to 0, the healthy axes
        // keep their thrust/lift, and an angled rocket keeps its
        // healthy axes at their constant motion.
        let free = BedrockRocket::launched(1, false, 0, 0, 0);
        assert_eq!(
            free.next_motion([f64::NAN, f64::INFINITY, f64::NEG_INFINITY]),
            [0.0, 0.04, 0.0]
        );
        assert_eq!(
            free.next_motion([1.0, f64::NAN, -2.0]),
            [1.15, 0.04, -2.3]
        );
        let angled = BedrockRocket::launched(1, true, 0, 0, 0);
        assert_eq!(
            angled.next_motion([f64::NAN, 0.5, f64::INFINITY]),
            [0.0, 0.5, 0.0]
        );
        // A huge finite axis whose x1.15 thrust would overflow
        // to infinity keeps its unscaled value, not infinity.
        assert_eq!(
            free.next_motion([1.0e308, 0.0, -1.0e308]),
            [1.0e308, 0.04, -1.0e308]
        );
    }

    #[test]
    fn huge_vertical_velocity_lift_does_not_overflow_to_infinity() {
        // The horizontal thrust already keeps its unscaled
        // value when x1.15 would overflow; the 0.04 lift had
        // no such guard, so a huge finite vy (e.g. a loaded
        // corrupt `Motion` near `f64::MAX`) lifted to infinity
        // and poisoned the move. It now keeps its unlifted
        // value, while an ordinary vy still lifts by 0.04.
        let free = BedrockRocket::launched(1, false, 0, 0, 0);
        assert_eq!(
            free.next_motion([0.0, f64::MAX, 0.0]),
            [0.0, f64::MAX, 0.0]
        );
        assert_eq!(free.next_motion([0.0, 0.5, 0.0]), [0.0, 0.54, 0.0]);
    }

    #[test]
    fn corrupt_velocity_recovers_instead_of_poisoning_the_elytra_boost() {
        // `next_motion` already recovers a corrupt non-finite
        // velocity axis to 0, but the attached boost passed it
        // straight through the formula (and returned it
        // untouched for a zero look), handing the caller a
        // NaN/infinite player velocity. The corrupt axis now
        // recovers to 0 and boosts from there; healthy axes
        // keep the Horizon formula.
        assert_eq!(
            boost_velocity(
                [f64::NAN, f64::INFINITY, f64::NEG_INFINITY],
                [0.0, 0.0, 1.0]
            ),
            [0.0, 0.0, 0.85]
        );
        assert_eq!(
            boost_velocity([0.0, f64::NAN, 2.0], [1.0, 0.0, 0.0]),
            [0.85, 0.0, 1.0]
        );
        // A zero look still boosts nobody, but a corrupt axis
        // recovers instead of standing poisoned.
        assert_eq!(
            boost_velocity([f64::NAN, -2.0, 3.0], [0.0; 3]),
            [0.0, -2.0, 3.0]
        );
        // Through the live attached tick: finite velocity out,
        // life still advancing, no early expiry.
        let mut rocket = BedrockRocket::launched_attached(1, 0, 0, 0);
        let (velocity, expired) =
            rocket.tick_attached([f64::NAN, 0.0, 0.0], [1.0, 0.0, 0.0], true);
        assert_eq!(velocity, [0.85, 0.0, 0.0]);
        assert!(!expired);
        assert_eq!(rocket.life, 1);
        // The unboosted returns recover too: not fall-flying
        // (attached) and a free rocket ticked here by mistake
        // both used to hand the corrupt axis back untouched,
        // even though the boosted branch recovered it. Life
        // still advances and healthy axes stand.
        let mut grounded = BedrockRocket::launched_attached(1, 0, 0, 0);
        let (velocity, expired) = grounded.tick_attached(
            [f64::NAN, -2.0, f64::INFINITY],
            [1.0, 0.0, 0.0],
            false,
        );
        assert_eq!(velocity, [0.0, -2.0, 0.0]);
        assert!(!expired);
        assert_eq!(grounded.life, 1);
        let mut free = BedrockRocket::launched(1, false, 0, 0, 0);
        let (velocity, _) = free.tick_attached(
            [f64::NEG_INFINITY, 0.0, 2.0],
            [0.0, 0.0, 1.0],
            true,
        );
        assert_eq!(velocity, [0.0, 0.0, 2.0]);
        assert_eq!(free.life, 1);
        // The Horizon body likewise: unattached, or attached
        // but not fall-flying, returns the recovered velocity,
        // not the poisoned one.
        let mut body = Rocket::remote(7, Vec3::ZERO, Vec3::ZERO);
        let returned = body.attached_boost(
            Vec3::new(f64::NAN, -2.0, f64::INFINITY),
            Vec3::new(0.0, 0.0, 1.0),
            true,
        );
        assert_eq!((returned.x, returned.y, returned.z), (0.0, -2.0, 0.0));
        body.attached_to = Some(7);
        let returned = body.attached_boost(
            Vec3::new(1.0, f64::NAN, 3.0),
            Vec3::new(0.0, 0.0, 1.0),
            false,
        );
        assert_eq!((returned.x, returned.y, returned.z), (1.0, 0.0, 3.0));
        assert_eq!(body.life, 2);
    }

    #[test]
    fn shot_rotation_survives_huge_tiny_and_corrupt_motion() {
        // Ordinary motion keeps the vanilla direction: east
        // is yaw 90, straight up is pitch 90.
        let mut rocket =
            Rocket::remote(7, Vec3::ZERO, Vec3::new(1.0, 0.0, 0.0));
        rocket.turn_to_shot();
        assert_eq!(rocket.rotation, [90.0, 0.0]);
        rocket.velocity = Vec3::new(0.0, 1.0, 0.0);
        rocket.turn_to_shot();
        assert_eq!(rocket.rotation, [0.0, 90.0]);
        // A huge finite motion (a loaded corrupt `Motion`)
        // squared for the horizontal distance -- and inside
        // `Mth.atan2` -- overflowed to infinity, collapsing
        // the pitch to 0; a tiny one underflowed the squares
        // to 0 and snapped the pitch to 90. Both keep the
        // true direction: yaw 45, pitch atan2(1, sqrt(2)).
        for axis in [1.0e308, 1.0e-200] {
            rocket.velocity = Vec3::new(axis, axis, axis);
            rocket.turn_to_shot();
            assert!(
                (rocket.rotation[0] - 45.0).abs() < 1.0e-3,
                "{axis}: {}",
                rocket.rotation[0]
            );
            assert!(
                (rocket.rotation[1] - 35.26439).abs() < 1.0e-3,
                "{axis}: {}",
                rocket.rotation[1]
            );
        }
        // `update_rotation` turns a fifth of the way toward
        // the same guarded target, not a collapsed pitch.
        rocket.velocity = Vec3::new(1.0e308, 1.0e308, 1.0e308);
        rocket.update_rotation([0.0, 0.0]);
        assert!(
            (rocket.rotation[0] - 9.0).abs() < 1.0e-3,
            "{}",
            rocket.rotation[0]
        );
        assert!(
            (rocket.rotation[1] - 35.26439 * 0.2).abs() < 1.0e-3,
            "{}",
            rocket.rotation[1]
        );
        // A corrupt non-finite motion recovers to no
        // direction, as `next_motion` recovers its axes,
        // instead of a NaN rotation saved back to NBT.
        rocket.velocity =
            Vec3::new(f64::NAN, f64::INFINITY, f64::NEG_INFINITY);
        rocket.turn_to_shot();
        assert_eq!(rocket.rotation, [0.0, 0.0]);
    }

    #[test]
    fn update_rotation_recovers_from_a_corrupt_old_rotation() {
        // Eastbound motion: target yaw 90, pitch 0. A finite
        // old rotation still lerps a fifth of the way.
        let mut rocket =
            Rocket::remote(7, Vec3::ZERO, Vec3::new(1.0, 0.0, 0.0));
        rocket.update_rotation([0.0, 0.0]);
        assert_eq!(rocket.rotation, [18.0, 0.0]);
        // A corrupt old axis (a loaded NaN/infinite
        // `Rotation`) used to lerp straight through: NaN
        // stayed NaN every later tick and was saved back to
        // NBT. It now snaps to the finite target, while the
        // healthy axis keeps its fifth-of-the-way lerp.
        rocket.update_rotation([f32::NAN, 10.0]);
        assert_eq!(rocket.rotation, [90.0, 8.0]);
        rocket.update_rotation([f32::INFINITY, f32::NEG_INFINITY]);
        assert_eq!(rocket.rotation, [90.0, 0.0]);
        // Recovery is stable: the next ordinary tick lerps
        // from the recovered rotation, not from poison.
        rocket.update_rotation(rocket.rotation);
        assert_eq!(rocket.rotation, [90.0, 0.0]);
        // A huge finite old axis (a corrupt loaded
        // `Rotation`) used to hang the tick: `lerp_rotation`
        // shifts `old` by 360 toward the target, but past
        // ~2^32 the f32 spacing exceeds 360, so the shift
        // changed nothing and the walk never ended. It now
        // wraps by whole turns first and lands finite, a
        // fifth of the way from its direction-equivalent
        // angle; the next tick lerps on from there.
        rocket.update_rotation([1.0e30, -1.0e30]);
        assert!(
            rocket.rotation.iter().all(|axis| axis.is_finite()
                && axis.abs() <= 360.0),
            "{:?}",
            rocket.rotation
        );
        let recovered = rocket.rotation;
        rocket.update_rotation(recovered);
        assert!(rocket.rotation.iter().all(|axis| axis.is_finite()));
        // Whole turns of accumulated yaw keep the vanilla
        // result: 3960 is direction 0, so the lerp toward
        // east is the same fifth-of-the-way 18 as from 0.
        rocket.update_rotation([3960.0, -3960.0]);
        assert_eq!(rocket.rotation, [18.0, 0.0]);
        // A whole-turn antipode keeps the sign its walk
        // stops at: northbound horizontal motion targets
        // [0, 0], and 3780 walks down to +180 (the
        // difference to 0 is not past 180, so the walk
        // stops there), lerping a fifth of the way to
        // +144; wrapping it to -180 flipped that to -144.
        // The negative antipode walks up to -180 and
        // lerps to -144, as the plain wrap already had it.
        rocket.velocity = Vec3::new(0.0, 0.0, 1.0);
        rocket.update_rotation([3780.0, 3780.0]);
        assert_eq!(rocket.rotation, [144.0, 144.0]);
        rocket.update_rotation([-3780.0, -3780.0]);
        assert_eq!(rocket.rotation, [-144.0, -144.0]);
    }

    #[test]
    fn boost_look_magnitude_neither_poisons_nor_disables_the_boost() {
        // A legitimate look is a unit vector (or the zero
        // sentinel), so normalising is identity there: a
        // scaled look boosts exactly as its direction does.
        assert_eq!(
            boost_velocity([0.0, 0.0, 2.0], [0.0, 0.0, 2.0]),
            boost_velocity([0.0, 0.0, 2.0], [0.0, 0.0, 1.0])
        );
        // A corrupt huge look used to slip the squared-length
        // guard (`1e100` squared is finite) and boost the
        // player to ~`1e100`; `1e200` squared overflowed and
        // disabled the boost outright. Both now boost along
        // their direction at the unit rate.
        for magnitude in [1.0e100, 1.0e200, f64::MAX] {
            assert_eq!(
                boost_velocity([0.0; 3], [magnitude, 0.0, 0.0]),
                [0.85, 0.0, 0.0],
                "{magnitude}"
            );
        }
        // A corrupt tiny look likewise: `1e-100` squared
        // stayed positive, so the decay term halved the
        // velocity toward nothing, while `1e-200` squared
        // underflowed to zero and boosted nobody. Both now
        // boost along their direction.
        for magnitude in [1.0e-100, 1.0e-200, f64::MIN_POSITIVE] {
            assert_eq!(
                boost_velocity([2.0, 0.0, 0.0], [magnitude, 0.0, 0.0]),
                [2.0 + 0.1 + (1.5 - 2.0) * 0.5, 0.0, 0.0],
                "{magnitude}"
            );
        }
        // A diagonal corrupt magnitude keeps its direction:
        // the boost converges toward 1.7x the unit diagonal,
        // never toward the raw magnitude.
        let mut v = [0.0; 3];
        for _ in 0..64 {
            v = boost_velocity(v, [1.0e150, 1.0e150, 0.0]);
        }
        let unit = 1.7 / 2.0f64.sqrt();
        assert!((v[0] - unit).abs() < 1e-9, "{}", v[0]);
        assert_eq!(v[0], v[1]);
        assert_eq!(v[2], 0.0);
        // Zero and non-finite looks are still no direction:
        // identity, never a halved or poisoned velocity.
        assert_eq!(boost_velocity([1.0, -2.0, 3.0], [0.0; 3]),
                   [1.0, -2.0, 3.0]);
        assert_eq!(
            boost_velocity([1.0, -2.0, 3.0], [f64::INFINITY, 1.0, 0.0]),
            [1.0, -2.0, 3.0]
        );
    }

    #[test]
    fn corrupt_or_overflowing_move_does_not_poison_the_position() {
        // A corrupt non-finite resolved move used to be added
        // straight into the position: one NaN/infinite axis
        // poisoned the rocket (and every later bounds/move)
        // for good, even though the velocity guards recover
        // their axes. The stopped axis now keeps its old
        // coordinate, healthy axes still advance, and the
        // collision flags still record the hit.
        let mut rocket =
            Rocket::remote(7, Vec3::new(10.0, 64.0, -5.0), Vec3::ZERO);
        let wanted = Vec3::new(1.0, -1.0, 1.0);
        rocket.apply_move(
            wanted,
            Vec3::new(f64::NAN, -0.5, f64::INFINITY),
            wanted,
        );
        assert_eq!(
            (rocket.position.x, rocket.position.y, rocket.position.z),
            (10.0, 63.5, -5.0)
        );
        assert!(rocket.horizontal_collision);
        assert!(rocket.on_ground);
        assert_eq!(rocket.velocity, wanted);
        // A huge finite move overflowing the position to
        // infinity likewise keeps that axis, while a huge
        // move that stays finite still advances in full.
        rocket.position = Vec3::new(1.0e308, 64.0, -1.0e308);
        let huge = Vec3::new(1.0e308, 0.5, 1.0e308);
        rocket.apply_move(huge, huge, huge);
        assert_eq!(
            (rocket.position.x, rocket.position.y, rocket.position.z),
            (1.0e308, 64.5, 0.0)
        );
        // Recovery is stable: the next ordinary move advances
        // from the kept coordinates, not from poison.
        rocket.position = Vec3::new(10.0, 64.0, -5.0);
        rocket.apply_move(wanted, wanted, wanted);
        assert_eq!(
            (rocket.position.x, rocket.position.y, rocket.position.z),
            (11.0, 63.0, -4.0)
        );
        assert!(!rocket.horizontal_collision);
        assert!(!rocket.on_ground);
    }

    #[test]
    fn corrupt_position_recovers_instead_of_poisoning_bounds_and_move() {
        // A corrupt non-finite position axis (a loaded `Pos`,
        // a server-sent placement) used to be stored as-is:
        // unlike a corrupt velocity, which `next_motion`
        // recovers before the move, a poisoned position could
        // never recover, because `apply_move` keeps the old
        // coordinate when the advance would not stay finite --
        // so the rocket, its interpolation span, and its
        // bounds stayed NaN/infinite every later tick. The
        // corrupt axis now recovers to 0 at construction,
        // healthy axes stand, and the next move advances
        // from the recovered coordinate.
        let mut rocket = Rocket::remote(
            7,
            Vec3::new(f64::NAN, 64.0, f64::INFINITY),
            Vec3::ZERO,
        );
        assert_eq!(rocket.position, Vec3::new(0.0, 64.0, 0.0));
        assert_eq!(rocket.previous, rocket.position);
        let bounds = rocket.bounds();
        assert_eq!(
            bounds.min_position(),
            Vec3::new(-0.125, 64.0, -0.125)
        );
        assert_eq!(bounds.max_position(), Vec3::new(0.125, 64.25, 0.125));
        let wanted = Vec3::new(1.0, -1.0, 1.0);
        rocket.apply_move(wanted, wanted, wanted);
        assert_eq!(rocket.position, Vec3::new(1.0, 63.0, 1.0));
        // Loaded from NBT the same way, and `bounds_at`
        // alone recovers too.
        let loaded = Rocket::from_nbt(RocketNbt {
            position: Vec3::new(f64::INFINITY, f64::NEG_INFINITY, f64::NAN),
            motion: Vec3::ZERO,
            life: 4,
            lifetime: 21,
            item: None,
            angled: false,
            owner: None,
            owner_uuid: None,
            left_owner: false,
            on_ground: false,
            rotation: [0.0, 0.0],
            has_been_shot: true,
            can_break: None,
            silent: false,
            fire_ticks: 0,
            fall_distance: 0.0,
        });
        assert_eq!(loaded.position, Vec3::ZERO);
        assert_eq!(loaded.previous, Vec3::ZERO);
        let bounds = Rocket::bounds_at(Vec3::new(f64::NAN, f64::INFINITY, 2.0));
        assert_eq!(bounds.min_position(), Vec3::new(-0.125, 0.0, 1.875));
        assert_eq!(bounds.max_position(), Vec3::new(0.125, 0.25, 2.125));
        // A huge finite position is healthy and stands
        // exactly, as `apply_move`'s overflow guard has it;
        // only non-finite axes recover.
        let huge = Rocket::remote(7, Vec3::new(1.0e308, 64.0, -1.0e308), Vec3::ZERO);
        assert_eq!(huge.position, Vec3::new(1.0e308, 64.0, -1.0e308));
        assert!(huge.bounds().min_position().is_finite());
        assert!(huge.bounds().max_position().is_finite());
    }

    #[test]
    fn corrupt_stored_velocity_recovers_at_construction() {
        // `next_motion`/`boost_velocity` recovered a corrupt
        // axis for the move they handed back, but the stored
        // velocity itself was kept as sent/loaded: `motion()`
        // and the saved `Motion` handed the NaN/infinite axis
        // back, and on the attached branch -- which boosts an
        // external velocity and never rewrites the rocket's
        // own -- it stayed poisoned for good. It now recovers
        // to 0 at construction, healthy axes standing.
        let remote = Rocket::remote(
            7,
            Vec3::ZERO,
            Vec3::new(f64::NAN, 0.5, f64::INFINITY),
        );
        assert_eq!(remote.velocity, Vec3::new(0.0, 0.5, 0.0));
        assert_eq!(remote.motion().1, Vec3::new(0.0, 0.5, 0.0));
        // `launched` rides the same `blank` defaults, so a
        // corrupt launch velocity recovers the same way and
        // the first flown tick lifts from the recovered axis.
        let item = ItemStack::new("minecraft:firework_rocket", 1);
        let launched = Rocket::launched(
            9,
            Vec3::ZERO,
            Vec3::new(f64::NEG_INFINITY, f64::NAN, -2.0),
            item,
            false,
        );
        assert_eq!(launched.velocity, Vec3::new(0.0, 0.0, -2.0));
        assert_eq!(launched.next_motion(), Vec3::new(0.0, 0.04, -2.3));
        // Loaded over a live rocket the same way,
        // replacing a healthy live velocity.
        let mut loaded = Rocket::remote(7, Vec3::ZERO, Vec3::new(1.0, 1.0, 1.0));
        loaded.load_nbt(RocketNbt {
            position: Vec3::ZERO,
            motion: Vec3::new(f64::INFINITY, -2.0, f64::NAN),
            life: 4,
            lifetime: 21,
            item: None,
            angled: false,
            owner: None,
            owner_uuid: None,
            left_owner: false,
            on_ground: false,
            rotation: [0.0, 0.0],
            has_been_shot: true,
            can_break: None,
            silent: false,
            fire_ticks: 0,
            fall_distance: 0.0,
        });
        assert_eq!(loaded.velocity, Vec3::new(0.0, -2.0, 0.0));
        // `apply_move`'s restored velocity keeps the same
        // invariant instead of re-poisoning the stored axis.
        let wanted = Vec3::new(1.0, -1.0, 1.0);
        loaded.apply_move(
            wanted,
            wanted,
            Vec3::new(f64::NAN, -1.0, f64::INFINITY),
        );
        assert_eq!(loaded.velocity, Vec3::new(0.0, -1.0, 0.0));
        // A huge finite velocity is healthy and stands
        // exactly; only non-finite axes recover.
        let huge = Rocket::remote(
            7,
            Vec3::ZERO,
            Vec3::new(1.0e308, -1.0e308, 0.5),
        );
        assert_eq!(huge.velocity, Vec3::new(1.0e308, -1.0e308, 0.5));
    }

    #[test]
    fn corrupt_loaded_rotation_recovers_instead_of_saving_back() {
        // `shot_rotation`/`update_rotation` never produce a
        // NaN/infinite rotation, but a loaded `Rotation` was
        // stored as-is, so `to_nbt` saved the poisoned axis
        // straight back until a tick overwrote it. The
        // corrupt axis now recovers to 0 at load, the healthy
        // axis stands, and `load_nbt` replaces a live
        // rotation the same way.
        let nbt = |rotation: [f32; 2]| RocketNbt {
            position: Vec3::ZERO,
            motion: Vec3::ZERO,
            life: 4,
            lifetime: 21,
            item: None,
            angled: false,
            owner: None,
            owner_uuid: None,
            left_owner: false,
            on_ground: false,
            rotation,
            has_been_shot: true,
            can_break: None,
            silent: false,
            fire_ticks: 0,
            fall_distance: 0.0,
        };
        let loaded = Rocket::from_nbt(nbt([f32::NAN, f32::INFINITY]));
        assert_eq!(loaded.rotation, [0.0, 0.0]);
        let loaded = Rocket::from_nbt(nbt([90.0, f32::NEG_INFINITY]));
        assert_eq!(loaded.rotation, [90.0, 0.0]);
        let mut live = Rocket::remote(7, Vec3::ZERO, Vec3::ZERO);
        live.rotation = [f32::INFINITY, f32::NAN];
        live.load_nbt(nbt([-45.0, f32::NAN]));
        assert_eq!(live.rotation, [-45.0, 0.0]);
        // A huge finite axis is healthy and stands exactly
        // (`update_rotation` wraps whole turns before
        // lerping); only non-finite axes recover.
        let huge = Rocket::from_nbt(nbt([1.0e30, -45.0]));
        assert_eq!(huge.rotation, [1.0e30, -45.0]);
    }

    #[test]
    fn corrupt_loaded_fall_distance_recovers_instead_of_saving_back() {
        // Position, velocity, and rotation all recover a
        // corrupt non-finite value at load, but
        // `FallDistance` was stored as-is: a NaN/infinite
        // value was saved straight back by `to_nbt`, and no
        // tick recomputes it, so it stayed poisoned. It now
        // recovers to 0 at load, and `load_nbt` replaces a
        // live value the same way.
        let nbt = |fall_distance: f64| RocketNbt {
            position: Vec3::ZERO,
            motion: Vec3::ZERO,
            life: 4,
            lifetime: 21,
            item: None,
            angled: false,
            owner: None,
            owner_uuid: None,
            left_owner: false,
            on_ground: false,
            rotation: [0.0, 0.0],
            has_been_shot: true,
            can_break: None,
            silent: false,
            fire_ticks: 0,
            fall_distance,
        };
        for corrupt in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
            assert_eq!(Rocket::from_nbt(nbt(corrupt)).fall_distance, 0.0);
        }
        let mut live = Rocket::remote(7, Vec3::ZERO, Vec3::ZERO);
        live.fall_distance = 12.5;
        live.load_nbt(nbt(f64::NAN));
        assert_eq!(live.fall_distance, 0.0);
        // A finite value is healthy and stands exactly,
        // however huge; only non-finite values recover.
        assert_eq!(Rocket::from_nbt(nbt(12.5)).fall_distance, 12.5);
        assert_eq!(Rocket::from_nbt(nbt(1.0e30)).fall_distance, 1.0e30);
    }

    #[test]
    fn blast_scale_multiplies_by_a_fifth_without_moving_the_damage() {
        // The per-target scale is `(5 - d) * 0.2` under the
        // root instead of `(5 - d) / 5.0`, dropping the
        // division from the blast loop. It must not move the
        // damage: both endpoints exact (full base at the
        // centre, nothing at the rim), every sampled distance
        // within 1 ulp of the divided form, strictly falling
        // with distance, and the guards around it unchanged
        // (no line of sight, out of range, or a corrupt
        // distance still deal nothing; the attached target
        // still takes the unscaled base).
        let rocket = BedrockRocket::launched(1, false, 2, 0, 0);
        assert_eq!(rocket.blast_damage_checked(0.0, true, false), 9.0);
        assert_eq!(rocket.blast_damage_checked(5.0, true, false), 0.0);
        let mut previous = f64::INFINITY;
        for distance in [0.0, 0.5, 1.0, 1.7, 2.5, 3.3, 4.9, 5.0] {
            let damage = rocket.blast_damage_checked(distance, true, false);
            let divided = 9.0 * ((5.0 - distance) / 5.0).sqrt();
            assert!(
                (damage - divided).abs() <= 9.0 * f64::EPSILON,
                "{distance}: {damage} vs {divided}"
            );
            assert!(damage < previous, "{distance}: {damage}");
            previous = damage;
        }
        assert_eq!(rocket.blast_damage_checked(1.0, false, false), 0.0);
        assert_eq!(rocket.blast_damage_checked(-1.0, true, false), 0.0);
        assert_eq!(rocket.blast_damage_checked(5.1, true, false), 0.0);
        assert_eq!(rocket.blast_damage_checked(f64::NAN, true, false), 0.0);
        let attached = BedrockRocket::launched_attached(1, 2, 0, 0);
        assert_eq!(attached.blast_damage_checked(99.0, false, true), 9.0);
    }

    #[test]
    fn unit_look_boosts_as_is_and_corrupt_magnitude_still_normalises() {
        // A look whose squared length is 1 within rounding
        // takes the fast path and boosts along itself as-is,
        // as Horizon does, instead of paying six divisions
        // and a square root per tick to reproduce it: this
        // near-unit axis look boosts on its own component,
        // not by the renormalised 0.85. The gain is the
        // folded `v * 0.5 + look * 0.85` (see
        // `boost_velocity`), within an `EPSILON` of the raw
        // `v + look * 0.1 + (look * 1.5 - v) * 0.5` here and
        // at every sampled ordinary speed below, with the
        // same exact endpoints (0.85 from rest along a unit
        // axis, 1.85 from 2.0) and a huge finite velocity
        // halved, never overflowed.
        let near_unit = 1.0 + 2.5e-13;
        let raw = 0.0 + near_unit * 0.1 + (near_unit * 1.5 - 0.0) * 0.5;
        assert_ne!(raw, 0.85);
        let boosted = boost_velocity([0.0; 3], [near_unit, 0.0, 0.0]);
        assert_eq!(boosted, [near_unit * 0.85, 0.0, 0.0]);
        assert!((boosted[0] - raw).abs() <= f64::EPSILON);
        for velocity in [
            [0.0, 0.0, 0.0],
            [2.0, -1.0, 0.5],
            [-2.7, 1.3, -0.1],
            [0.85, 0.85, 0.85],
        ] {
            for look in [[1.0, 0.0, 0.0], [0.6, 0.8, 0.0], [0.0, -1.0, 0.0]] {
                let folded = boost_velocity(velocity, look);
                for axis in 0..3 {
                    let raw = velocity[axis]
                        + look[axis] * 0.1
                        + (look[axis] * 1.5 - velocity[axis]) * 0.5;
                    assert!(
                        (folded[axis] - raw).abs() <= 4.0 * f64::EPSILON,
                        "{velocity:?} {look:?} axis {axis}: {} vs {raw}",
                        folded[axis]
                    );
                }
            }
        }
        assert_eq!(
            boost_velocity([f64::MAX, -f64::MAX, 0.0], [1.0, 0.0, 0.0]),
            [f64::MAX * 0.5 + 0.85, -f64::MAX * 0.5, 0.0]
        );
        // Just outside the window the scaled normalisation
        // still stands, as it does for the huge, tiny, and
        // zero looks above: a corrupt magnitude boosts along
        // its direction at the unit rate, never its own.
        assert_eq!(
            boost_velocity([0.0; 3], [1.0 + 1.0e-9, 0.0, 0.0]),
            [0.85, 0.0, 0.0]
        );
        assert_eq!(boost_velocity([1.0, -2.0, 3.0], [0.0; 3]),
                   [1.0, -2.0, 3.0]);
        // The boosted tick paths no longer finite-check
        // before calling `boost_velocity`, which recovers a
        // corrupt axis itself: a NaN velocity still boosts
        // from 0 through both the Bedrock tick and the
        // Horizon body, and the unboosted returns still
        // recover it here.
        let mut rocket = BedrockRocket::launched_attached(1, 0, 0, 0);
        let (velocity, expired) =
            rocket.tick_attached([f64::NAN, 0.0, 0.0], [1.0, 0.0, 0.0], true);
        assert_eq!(velocity, [0.85, 0.0, 0.0]);
        assert!(!expired);
        let (velocity, _) = rocket.tick_attached(
            [f64::INFINITY, 0.0, 0.0],
            [1.0, 0.0, 0.0],
            false,
        );
        assert_eq!(velocity, [0.0, 0.0, 0.0]);
        let mut body = Rocket::remote(7, Vec3::ZERO, Vec3::ZERO);
        body.attached_to = Some(7);
        let boosted = body.attached_boost(
            Vec3::new(f64::NAN, 0.0, 0.0),
            Vec3::new(1.0, 0.0, 0.0),
            true,
        );
        assert_eq!((boosted.x, boosted.y, boosted.z), (0.85, 0.0, 0.0));
        let returned = body.attached_boost(
            Vec3::new(f64::INFINITY, 0.0, 0.0),
            Vec3::new(1.0, 0.0, 0.0),
            false,
        );
        assert_eq!((returned.x, returned.y, returned.z), (0.0, 0.0, 0.0));
    }

    #[test]
    fn live_tick_fast_paths_keep_the_corrupt_input_guards() {
        // `boost_velocity` no longer finite-scans the look
        // up front: the corrupt return rides the squared
        // length (NaN exactly when an axis is NaN, even
        // beside a huge finite axis whose scale alone
        // would pass) and the slow path's scale (infinite
        // exactly when an axis is). Every corrupt look is
        // still identity, and legitimate huge, tiny, and
        // subnormal directions still boost at the unit
        // rate.
        for look in [
            [f64::NAN, 1.0e200, 0.0],
            [f64::INFINITY, f64::NAN, 0.0],
            [f64::NAN; 3],
            [0.0, f64::NEG_INFINITY, 1.0],
        ] {
            assert_eq!(
                boost_velocity([1.0, -2.0, 3.0], look),
                [1.0, -2.0, 3.0],
                "{look:?}"
            );
        }
        for look in [
            [1.0, 0.0, 0.0],
            [1.0e200, 0.0, 0.0],
            [f64::from_bits(1), 0.0, 0.0],
        ] {
            assert_eq!(
                boost_velocity([0.0; 3], look),
                [0.85, 0.0, 0.0],
                "{look:?}"
            );
        }
        // The wall-hit tick's factor 1.0 is now the exact
        // identity instead of a multiply: a huge finite
        // axis and a negative zero stand bit-for-bit, the
        // lift still applies, and the ordinary tick still
        // thrusts x1.15 with its overflow fallback.
        let wall = next_motion([f64::MAX, 0.5, -0.0], false, true);
        assert_eq!(wall, [f64::MAX, 0.54, -0.0]);
        assert_eq!(wall[2].to_bits(), (-0.0f64).to_bits());
        assert_eq!(
            next_motion([1.0, 0.5, -2.0], false, false),
            [1.15, 0.54, -2.3]
        );
        assert_eq!(
            next_motion([1.0e308, 0.0, -1.0e308], false, false),
            [1.0e308, 0.04, -1.0e308]
        );
        // `next_motion` no longer finite-scans the velocity
        // up front: the corrupt recovery rides the thrust
        // and lift checks. A corrupt axis still recovers to
        // 0 (the vertical one lifting to 0.04 from there) on
        // both the thrust and wall-hit ticks, a huge finite
        // vertical axis still lifts to itself, and a
        // negative zero still thrusts to a negative zero.
        assert_eq!(
            next_motion([f64::NAN, f64::INFINITY, f64::NEG_INFINITY], false, false),
            [0.0, 0.04, 0.0]
        );
        assert_eq!(
            next_motion([f64::NEG_INFINITY, f64::NAN, f64::NAN], false, true),
            [0.0, 0.04, 0.0]
        );
        assert_eq!(
            next_motion([0.0, f64::MAX, 0.0], false, false),
            [0.0, f64::MAX, 0.0]
        );
        let thrust_zero = next_motion([-0.0, 0.5, -0.0], false, false);
        assert_eq!(thrust_zero[0].to_bits(), (-0.0f64).to_bits());
        assert_eq!(thrust_zero[2].to_bits(), (-0.0f64).to_bits());
        // `advance`'s no-wall fast path now tests the
        // shortfall itself (`wanted - moved == 0`) instead of
        // equality plus a finite check per axis: a huge finite
        // axis moved exactly as wanted still clears the wall
        // flag, a subnormal shortfall (distinct axes whose
        // difference is the smallest subnormal, never 0) still
        // falls through to the owner and is no wall hit under
        // its 1e-5 epsilon, and opposite huge axes (whose
        // difference overflows to infinity, never 0) still
        // count as blocked. The NaN/infinite/signed-zero cases
        // above and in `bedrock_rocket_flies_and_expires_by_its_flight`
        // pin the rest of the equivalence.
        let mut rocket = BedrockRocket::launched(3, false, 0, 5, 6);
        assert!(!rocket.advance(
            [1.0e308, 0.0, -1.0e308],
            [1.0e308, 0.0, -1.0e308]
        ));
        assert!(!rocket.horizontal_collision);
        let subnormal = f64::from_bits(1);
        assert!(!rocket.advance([subnormal, 0.0, -subnormal], [0.0; 3]));
        assert!(!rocket.horizontal_collision);
        assert!(!rocket.advance([1.0e308, 0.0, 0.0], [-1.0e308, 0.0, 0.0]));
        assert!(rocket.horizontal_collision);
        // The per-axis shortfall gate: a mixed tick -- one axis
        // resolved exactly (signed zero included), the other
        // short by a sub-epsilon amount -- is no wall hit on
        // either axis order, while the exact axis beside a NaN
        // or infinite-exact other axis still counts as blocked
        // through the owner, exactly as the joint form had it.
        assert!(!rocket.advance(
            [1.15, 0.54, -2.3],
            [1.15, 0.54, -2.3 + 5.0e-6]
        ));
        assert!(!rocket.horizontal_collision);
        assert!(!rocket.advance(
            [-0.0, 0.0, 1.0],
            [0.0, 0.0, 1.0 - 5.0e-6]
        ));
        assert!(!rocket.horizontal_collision);
        assert!(!rocket.advance([1.0, 0.0, 1.0], [1.0, 0.0, f64::NAN]));
        assert!(rocket.horizontal_collision);
        assert!(!rocket.advance(
            [1.0, 0.0, f64::INFINITY],
            [1.0, 0.0, f64::INFINITY]
        ));
        assert!(rocket.horizontal_collision);
        assert!(!rocket.advance([1.0, 0.0, 1.0], [1.0, 0.0, 1.0]));
        assert!(!rocket.horizontal_collision);
    }
}
