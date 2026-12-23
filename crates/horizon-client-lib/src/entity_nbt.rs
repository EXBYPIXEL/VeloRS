//! Vanilla entity NBT for the entities gameplay saves/loads itself
//! (adapted from upstream `horizon-client/src/entity_nbt.rs` +
//! `entity_nbt/trident.rs` + `entity_nbt/boat_load.rs`; see
//! PROVENANCE.md). Encoding starts from the compound the entity was
//! loaded with, when there is one, so fields not modelled here survive a
//! save. Mob/item/orb/arrow compound writers stay upstream; the Bedrock
//! server owns entity storage in `src/`.
use crate::arrows::Pickup;
use crate::save::{doubles, float, floats, number, put, read_doubles, text, uuid_from_tag};
#[cfg(any(test, feature = "test-support"))]
use crate::save::{item_from_nbt, item_to_nbt};
use horizon_client_core::nbt_path::int_value;
use horizon_client_core::who::Who;
use horizon_core::geometry::Vec3;
use horizon_core::nbt::{Compound, Tag};
use horizon_world::registry::{BlockRegistry, BlockStateId};

/// `Projectile.canBreak` as saved: a block predicate compound, or a list
/// of them (upstream `projectiles::can_break_predicate`).
pub fn can_break_predicate(tag: &Tag) -> Option<Tag> {
    match tag {
        Tag::Compound(_) => Some(tag.clone()),
        Tag::List(list)
            if !list.is_empty() && list.iter().all(|p| matches!(p, Tag::Compound(_))) =>
        {
            Some(tag.clone())
        }
        _ => None,
    }
}
pub fn owner_uuid(tag: &Tag) -> Option<[i32; 4]> {
    uuid_from_tag(tag.get("Owner"))
}
/// `Entity.load` for a record with a saved position: `position` clamps the
/// coordinates before the box is rebuilt. Reject invalid positions; motion
/// over 10 resets, and the yaw is `Entity.load`'s ([`loaded_rotation`]:
/// non-finite discarded, otherwise `% 360`), never the raw saved angle.
pub fn boat_from_nbt(tag: &Tag) -> Option<(Vec3, Vec3, f32)> {
    let p = position(tag)?;
    p.is_finite()
        .then(|| (p, loaded_motion(tag), loaded_rotation(tag)[0]))
}

fn string(s: &str) -> Tag {
    Tag::String(s.into())
}

/// Entity type ID (`id`).
pub fn kind(tag: &Tag) -> Option<String> {
    horizon_client_core::identifier::normalize_id(&text(tag.get("id"))?)
}
/// The clamp `Entity.load` applies to every saved position: ±3.0000512E7 on x
/// and z, ±2.0E7 on y.
pub fn clamp_loaded_position(p: [f64; 3]) -> [f64; 3] {
    [
        p[0].clamp(-30_000_512.0, 30_000_512.0),
        p[1].clamp(-20_000_000.0, 20_000_000.0),
        p[2].clamp(-30_000_512.0, 30_000_512.0),
    ]
}
/// `Entity.load`'s `Pos`: the saved coordinates, clamped to the world's limits.
pub fn position(tag: &Tag) -> Option<Vec3> {
    read_doubles::<3>(tag.get("Pos")).map(|p| {
        let p = clamp_loaded_position(p);
        Vec3::new(p[0], p[1], p[2])
    })
}
pub fn uuid(tag: &Tag) -> Option<[i32; 4]> {
    uuid_from_tag(tag.get("UUID"))
}
pub fn motion(tag: &Tag) -> Vec3 {
    read_doubles::<3>(tag.get("Motion")).map_or(Vec3::ZERO, |m| Vec3::new(m[0], m[1], m[2]))
}
/// A saved Motion as `Entity.load` takes it: a component faster than 10 blocks
/// a tick loads as 0.
pub fn loaded_motion(tag: &Tag) -> Vec3 {
    let m = motion(tag);
    let clamp = |v: f64| if v.abs() > 10.0 { 0.0 } else { v };
    Vec3::new(clamp(m.x), clamp(m.y), clamp(m.z))
}
pub fn rotation(tag: &Tag) -> [f32; 2] {
    read_doubles::<2>(tag.get("Rotation")).map_or([0.0; 2], |r| [r[0] as f32, r[1] as f32])
}
/// `Entity.baseTick` for a burning entity Horizon keeps as its loaded compound:
/// one tick off a positive `Fire`, which an unset or spent `Fire` leaves alone.
pub fn count_down_fire(tag: &mut Tag) {
    let Tag::Compound(c) = tag else { return };
    if let Some(ticks) = number(c.get(&"Fire".into())).map(|v| v as i16)
        && ticks > 0
    {
        c.insert("Fire".into(), Tag::Short(ticks - 1));
    }
}
/// `Entity.baseTick` of a fire-immune entity (an `AreaEffectCloud`): a positive
/// `Fire` is cleared on its tick, while a loaded 0 or negative value stays.
pub fn clear_positive_fire(tag: &mut Tag) {
    let Tag::Compound(c) = tag else { return };
    if let Some(ticks) = number(c.get(&"Fire".into())).map(|v| v as i16)
        && ticks > 0
    {
        c.insert("Fire".into(), Tag::Short(0));
    }
}
/// `Entity.load`'s angles on a fresh entity: `setYRot` and `setXRot` discard a
/// non-finite angle (0 stays) and clamp `xRot % 360` to +-90, then `setRot`
/// takes both `% 360` again.
pub fn loaded_rotation(tag: &Tag) -> [f32; 2] {
    loaded_rotation_over(tag, [0.0, 0.0])
}
/// [`loaded_rotation`] on an entity that already has `previous` angles
/// (`/data merge` runs `Entity.load` on the live entity): a non-finite angle
/// keeps the previous one.
pub fn loaded_rotation_over(tag: &Tag, previous: [f32; 2]) -> [f32; 2] {
    let [yaw, pitch] = rotation(tag);
    let yaw = if yaw.is_finite() { yaw } else { previous[0] };
    let pitch = if pitch.is_finite() {
        (pitch % 360.0).clamp(-90.0, 90.0)
    } else {
        previous[1]
    };
    [yaw % 360.0, pitch % 360.0]
}
/// `TagValueInput.getBooleanOr`: a numeric tag's byteValue is nonzero, with a false default.
pub fn flag(tag: &Tag, key: &str) -> bool {
    flag_or(tag, key, false)
}
/// `getBooleanOr(key, default)`: any numeric tag's nonzero test, else `default`.
pub fn flag_or(tag: &Tag, key: &str, default: bool) -> bool {
    // NBT floats floor before int narrowing; the final byte keeps the low bits.
    tag.get(key)
        .and_then(int_value)
        .map_or(default, |value| value as i8 != 0)
}

/// `Entity.saveWithoutId`: write the movement flags and the flags retained
/// from `Entity.load` as booleans. Only OnGround and Invulnerable write false.
pub fn write_saved_flags(tag: &mut Tag, on_ground: bool, no_gravity: bool) {
    let invulnerable = flag(tag, "Invulnerable");
    let optional = [
        ("NoGravity", no_gravity),
        ("CustomNameVisible", flag(tag, "CustomNameVisible")),
        ("Silent", flag(tag, "Silent")),
        ("Glowing", flag(tag, "Glowing")),
        ("HasVisualFire", flag(tag, "HasVisualFire")),
    ];
    let Tag::Compound(map) = tag else {
        return;
    };
    map.insert("OnGround".into(), Tag::Byte(i8::from(on_ground)));
    map.insert("Invulnerable".into(), Tag::Byte(i8::from(invulnerable)));
    for (key, value) in optional {
        let key = key.into();
        if value {
            map.insert(key, Tag::Byte(1));
        } else {
            map.remove(&key);
        }
    }
}

/// Per-entity save keys an older Minecraft wrote and the datafixer renamed or
/// dropped (`datafix::fixes_b`, `fixes_old`, `fixes_a`, `fixes_legacy`), which
/// vanilla 26.3 reads for backward compatibility where it reads them at all
/// and never writes in `addAdditionalSaveData`. The modern name beside each
/// is the only one a 26.3 save carries. Keys another kind does write stay:
/// `Size` is a slime's, `Variant` a horse's or axolotl's, `Facing` an item
/// frame's, `Type` a fox's.
fn legacy_keys(id: &str) -> &'static [&'static str] {
    match id.strip_prefix("minecraft:").unwrap_or(id) {
        "vex" => &["BoundX", "BoundY", "BoundZ", "LifeTicks"],
        "phantom" => &["AX", "AY", "AZ", "Size"],
        "pig" | "strider" => &["Saddle", "saddle"],
        "horse" => &["Saddle", "SaddleItem", "saddle", "ArmorItem"],
        "donkey" | "mule" | "skeleton_horse" | "zombie_horse" => {
            &["Saddle", "SaddleItem", "saddle"]
        }
        "camel" | "camel_husk" => &["SaddleItem", "saddle"],
        "llama" | "trader_llama" => &["SaddleItem", "saddle", "DecorItem"],
        // Added with the `equipment` slots, so no legacy saddle key of their
        // own; a carried one is still one 26.3 never writes.
        "happy_ghast" | "nautilus" | "zombie_nautilus" => &["Saddle", "SaddleItem", "saddle"],
        "frog" => &["Variant"],
        "cat" => &["CatType"],
        "turtle" => &[
            "HasEgg",
            "HomePosX",
            "HomePosY",
            "HomePosZ",
            "TravelPosX",
            "TravelPosY",
            "TravelPosZ",
        ],
        "wolf" | "iron_golem" | "polar_bear" | "enderman" | "zombified_piglin" => {
            &["AngerTime", "AngryAt"]
        }
        "bee" => &["AngerTime", "AngryAt", "HivePos", "FlowerPos"],
        "wandering_trader" => &["WanderTarget"],
        "witch" | "ravager" | "pillager" | "illusioner" | "evoker" | "vindicator" => {
            &["PatrolTarget"]
        }
        "item_frame" | "glow_item_frame" | "leash_knot" => &["TileX", "TileY", "TileZ"],
        "painting" => &["TileX", "TileY", "TileZ", "Motive", "Facing"],
        "tnt" => &["TNTFuse"],
        "armor_stand" => &[
            "HandItems",
            "ArmorItems",
            "HandDropChances",
            "ArmorDropChances",
        ],
        _ => &[],
    }
}

/// Strip the loaded compound's obsolete per-entity keys ([`legacy_keys`]) and
/// the `FallDistance` every entity renamed to `fall_distance`. Encoding
/// overlays onto the loaded compound, so without this the legacy keys linger
/// in fresh saves and `/data get entity` where vanilla's fresh
/// `saveWithoutId` output carries only the current fields. Unowned keys
/// (command tags, `CustomData`, mod data) are not touched.
pub fn strip_legacy_entity_keys(tag: &mut Tag) {
    let Tag::Compound(map) = tag else { return };
    map.remove(&horizon_core::nbt::JavaString::from("FallDistance"));
    let Some(id) = text(map.get(&"id".into())) else {
        return;
    };
    for key in legacy_keys(&id) {
        map.remove(&horizon_core::nbt::JavaString::from(*key));
    }
}

/// `Entity.saveWithoutId` fields every entity has, over the loaded compound.
struct Base<'a> {
    id: &'a str,
    uuid: [i32; 4],
    position: Vec3,
    motion: Vec3,
    rotation: [f32; 2],
    on_ground: bool,
    fall_distance: f64,
}
fn numeric_i64(t: &Tag) -> Option<i64> {
    match t {
        Tag::Byte(v) => Some(i64::from(*v)),
        Tag::Short(v) => Some(i64::from(*v)),
        Tag::Int(v) => Some(i64::from(*v)),
        Tag::Long(v) => Some(*v),
        // `FloatTag`/`DoubleTag` intValue floors before narrowing.
        Tag::Float(v) => Some(i64::from(f32::from_bits(*v).floor() as i32)),
        Tag::Double(v) => Some(i64::from(f64::from_bits(*v).floor() as i32)),
        _ => None,
    }
}
impl Base<'_> {
    fn tag(&self, raw: Option<&Tag>) -> Tag {
        let mut tag = match raw {
            Some(t @ Tag::Compound(_)) => t.clone(),
            _ => Tag::Compound(Compound::new()),
        };
        for (key, value) in [
            ("id", string(self.id)),
            ("UUID", Tag::IntArray(self.uuid.to_vec())),
            (
                "Pos",
                doubles(&[self.position.x, self.position.y, self.position.z]),
            ),
            (
                "Motion",
                doubles(&[self.motion.x, self.motion.y, self.motion.z]),
            ),
            ("Rotation", floats(&self.rotation)),
            ("OnGround", Tag::Byte(i8::from(self.on_ground))),
            ("fall_distance", Tag::Double(self.fall_distance.to_bits())),
        ] {
            put(&mut tag, key, value);
        }
        if let Tag::Compound(map) = &mut tag {
            // Entity.saveWithoutId writes Tags only for a nonempty live set.
            if matches!(map.get(&"Tags".into()), Some(Tag::List(tags)) if tags.is_empty()) {
                map.remove(&"Tags".into());
            }
            for (key, value) in [
                // Entity.remainingFireTicks starts at 0 (-1 was the old default).
                ("Fire", Tag::Short(0)),
                ("Air", Tag::Short(300)),
                ("Invulnerable", Tag::Byte(0)),
                ("PortalCooldown", Tag::Int(0)),
            ] {
                map.entry(key.into()).or_insert(value);
            }
            // Vanilla saves these from typed fields (getShortOr/getIntOr on
            // load): a raw value of another numeric type is rewritten in
            // the field's own type, wrapping on narrowing.
            for key in ["Fire", "Air"] {
                if let Some(v) = map.get_mut(&horizon_core::nbt::JavaString::from(key))
                    && let Some(n) = numeric_i64(v)
                {
                    *v = Tag::Short(n as i16);
                }
            }
            if let Some(v) = map.get_mut(&horizon_core::nbt::JavaString::from("PortalCooldown"))
                && let Some(n) = numeric_i64(v)
            {
                *v = Tag::Int(n as i32);
            }
        }
        let no_gravity = flag(&tag, "NoGravity");
        write_saved_flags(&mut tag, self.on_ground, no_gravity);
        strip_legacy_entity_keys(&mut tag);
        tag
    }
    /// Preserve Entity data without flags owned by Mob's save writer.
    /// Only the dedicated boat, item and armor-stand writers use this path.
    fn non_mob_tag(&self, raw: Option<&Tag>) -> Tag {
        let mut tag = self.tag(raw);
        if let Tag::Compound(map) = &mut tag {
            map.remove(&"NoAI".into());
            map.remove(&"PersistenceRequired".into());
        }
        tag
    }
}

/// `Entity.saveWithoutId`'s common fields for entities Horizon keeps as raw
/// compounds: each one is inserted only when the loaded compound has no value
/// for it, so explicit values survive.
pub fn fill_common_defaults(tag: &mut Tag) {
    let Tag::Compound(map) = tag else {
        return;
    };
    for (key, value) in [
        ("Motion", doubles(&[0.0, 0.0, 0.0])),
        ("OnGround", Tag::Byte(0)),
        ("fall_distance", Tag::Double(0.0f64.to_bits())),
        ("Air", Tag::Short(300)),
        ("Invulnerable", Tag::Byte(0)),
        ("PortalCooldown", Tag::Int(0)),
    ] {
        map.entry(key.into()).or_insert(value);
    }
}

/// `BlockState.CODEC`: the block's name when the state is that block's
/// default, `{id, properties}` for any other state.
pub fn state_to_nbt(registry: &BlockRegistry, state: BlockStateId) -> Tag {
    match registry.state(state) {
        Some(s) if registry.default_state(&s.name) == Some(state) => string(&s.name),
        Some(s) => s.to_nbt(),
        None => string("minecraft:air"),
    }
}
/// `BlockState.CODEC` read back: a block name or `{id, properties}` (or the
/// legacy `{Name, Properties}` / Bedrock `{name, states, version}`),
/// resolved by the registry owner,
/// [`BlockRegistry::tolerant_state_id_from_nbt`]: missing properties take
/// their defaults, unknown keys are ignored, and an invalid value keeps
/// only its own property's default. A name the registry does not know is
/// `None`.
pub fn state_from_nbt(registry: &BlockRegistry, tag: &Tag) -> Option<BlockStateId> {
    registry.tolerant_state_id_from_nbt(tag)
}
/// `FireworkRocketEntity.readAdditionalSaveData`: Life, LifeTime (0 when
/// absent: a bare `/summon` explodes at once), FireworksItem and
/// ShotAtAngle, with `Projectile`'s Owner and LeftOwner.
pub struct RocketNbt {
    pub position: Vec3,
    pub motion: Vec3,
    pub life: i32,
    pub lifetime: i32,
    pub item: Option<crate::items::ItemStack>,
    pub angled: bool,
    pub owner: Option<Who>,
    /// The saved `Owner`, whoever it names.
    pub owner_uuid: Option<[i32; 4]>,
    pub left_owner: bool,
    pub on_ground: bool,
    /// `Entity.load`'s Rotation.
    pub rotation: [f32; 2],
    /// `Projectile.hasBeenShot`: false until its first tick posts `projectile_shoot`.
    pub has_been_shot: bool,
    /// `Projectile.canBreak`, saved as the top-level `can_break` key.
    pub can_break: Option<Tag>,
    /// `Entity.isSilent`: no launch sound.
    pub silent: bool,
    /// `Entity.load`'s `Fire` (remaining fire ticks).
    pub fire_ticks: i32,
    /// `Entity.load`'s fall_distance.
    pub fall_distance: f64,
}
#[cfg(any(test, feature = "test-support"))]
pub fn firework_rocket_from_nbt(tag: &Tag, player: Option<[i32; 4]>) -> Option<RocketNbt> {
    let owner = uuid_from_tag(tag.get("Owner"));
    Some(RocketNbt {
        position: position(tag)?,
        motion: motion(tag),
        life: number(tag.get("Life")).unwrap_or(0) as i32,
        lifetime: number(tag.get("LifeTime")).unwrap_or(0) as i32,
        item: tag.get("FireworksItem").and_then(item_from_nbt),
        angled: flag(tag, "ShotAtAngle"),
        owner: (player.is_some() && owner == player).then_some(Who::Player),
        owner_uuid: owner,
        left_owner: flag(tag, "LeftOwner"),
        on_ground: flag(tag, "OnGround"),
        rotation: rotation(tag),
        has_been_shot: flag(tag, "HasBeenShot"),
        // `Projectile.readAdditionalSaveData`'s can_break.
        can_break: tag
            .get("can_break")
            .and_then(can_break_predicate),
        silent: flag(tag, "Silent"),
        fire_ticks: number(tag.get("Fire")).unwrap_or(0) as i16 as i32,
        fall_distance: float(tag.get("fall_distance")).unwrap_or(0.0),
    })
}

/// What `FireworkRocketEntity.addAdditionalSaveData` writes, over `Projectile`'s
/// Owner and LeftOwner.
pub struct RocketSave<'a> {
    pub rotation: [f32; 2],
    pub position: Vec3,
    pub motion: Vec3,
    pub life: i32,
    pub lifetime: i32,
    pub item: &'a crate::items::ItemStack,
    pub angled: bool,
    pub owner: Option<[i32; 4]>,
    pub left_owner: bool,
    /// `Entity.onGround`, from the rocket's last `Entity.move`.
    pub on_ground: bool,
    pub has_been_shot: bool,
    /// `Projectile.canBreak`: written only when set.
    pub can_break: Option<&'a Tag>,
    /// `Entity.remainingFireTicks`, the saved `Fire`.
    pub fire_ticks: i32,
    /// `Entity.fallDistance`.
    pub fall_distance: f64,
}
#[cfg(any(test, feature = "test-support"))]
pub fn firework_rocket_to_nbt(r: &RocketSave, uuid: [i32; 4], raw: Option<&Tag>) -> Tag {
    let mut tag = Base {
        id: "minecraft:firework_rocket",
        uuid,
        position: r.position,
        motion: r.motion,
        rotation: r.rotation,
        on_ground: r.on_ground,
        fall_distance: r.fall_distance,
    }
    .tag(raw);
    for (key, value) in [
        ("Life", Tag::Int(r.life)),
        ("LifeTime", Tag::Int(r.lifetime)),
        ("FireworksItem", item_to_nbt(r.item)),
        ("ShotAtAngle", Tag::Byte(i8::from(r.angled))),
        ("HasBeenShot", Tag::Byte(i8::from(r.has_been_shot))),
        ("Fire", Tag::Short(r.fire_ticks as i16)),
    ] {
        put(&mut tag, key, value);
    }
    if r.left_owner {
        put(&mut tag, "LeftOwner", Tag::Byte(1));
    }
    // `Projectile.addAdditionalSaveData`: can_break only when set, never a
    // stale key from the loaded compound.
    if let Tag::Compound(map) = &mut tag {
        map.remove(&"can_break".into());
    }
    if let Some(predicate) = r.can_break {
        put(&mut tag, "can_break", predicate.clone());
    }
    if let Some(owner) = r.owner {
        put(&mut tag, "Owner", Tag::IntArray(owner.to_vec()));
    }
    tag
}

/// A thrown trident as `AbstractArrow` + `ThrownTrident` save it.
pub struct TridentSave<'a> {
    pub position: Vec3,
    pub motion: Vec3,
    pub yaw: f32,
    pub pitch: f32,
    pub in_ground: bool,
    pub life: i32,
    pub shake: i32,
    pub dealt_damage: bool,
    /// `AbstractArrow.isCritArrow`, saved as `crit`.
    pub critical: bool,
    pub pickup: Pickup,
    pub left_owner: bool,
    pub has_been_shot: bool,
    /// `Projectile.canBreak`: written only when set.
    pub can_break: Option<&'a Tag>,
    pub owner: Option<[i32; 4]>,
    pub no_gravity: bool,
    /// `Entity.onGround`: a trident moves by `setPos`, so it keeps the loaded one.
    pub on_ground: bool,
    pub fire_ticks: i32,
    /// `Entity.fallDistance`.
    pub fall_distance: f64,
    /// `AbstractArrow.soundEvent`: the sound of its next block hit.
    pub sound_event: &'a str,
    pub item: &'a crate::items::ItemStack,
}
/// `ThrownTrident.getDefaultHitGroundSoundEvent`, a new or loaded trident's
/// `soundEvent` until its first block hit.
pub const TRIDENT_HIT_GROUND: &str = "minecraft:item.trident.hit_ground";
/// `ThrownTrident.addAdditionalSaveData`, including its arrow/projectile state.
#[cfg(any(test, feature = "test-support"))]
pub fn trident_to_nbt(t: &TridentSave, uuid: [i32; 4], raw: Option<&Tag>) -> Tag {
    let mut tag = Base {
        id: "minecraft:trident",
        uuid,
        position: t.position,
        motion: t.motion,
        rotation: [t.yaw, t.pitch],
        on_ground: t.on_ground,
        fall_distance: t.fall_distance,
    }
    .tag(raw);
    // Projectile.addAdditionalSaveData omits LeftOwner until it is true,
    // including when raw NBT explicitly supplied false.
    if let Tag::Compound(map) = &mut tag {
        map.remove(&"LeftOwner".into());
        map.remove(&"Owner".into());
        // `Projectile.addAdditionalSaveData`: can_break only when set.
        map.remove(&"can_break".into());
    }
    if let Some(predicate) = t.can_break {
        put(&mut tag, "can_break", predicate.clone());
    }
    if t.left_owner {
        put(&mut tag, "LeftOwner", Tag::Byte(1));
    }
    if let Some(owner) = t.owner {
        put(&mut tag, "Owner", Tag::IntArray(owner.to_vec()));
    }
    for (key, value) in [
        ("life", Tag::Short(t.life as i16)),
        ("shake", Tag::Byte(t.shake as i8)),
        ("inGround", Tag::Byte(i8::from(t.in_ground))),
        // AbstractArrow.Pickup: 0 disallowed, 1 allowed, 2 creative only.
        ("pickup", Tag::Byte(t.pickup.byte())),
        ("damage", Tag::Double(2.0_f64.to_bits())),
        ("HasBeenShot", Tag::Byte(i8::from(t.has_been_shot))),
        ("crit", Tag::Byte(i8::from(t.critical))),
        ("PierceLevel", Tag::Byte(0)),
        ("SoundEvent", string(t.sound_event)),
        ("item", item_to_nbt(t.item)),
        ("DealtDamage", Tag::Byte(i8::from(t.dealt_damage))),
        ("Fire", Tag::Short(t.fire_ticks as i16)),
    ] {
        put(&mut tag, key, value);
    }
    // Entity.saveWithoutId writes NoGravity only when set.
    if t.no_gravity {
        put(&mut tag, "NoGravity", Tag::Byte(1));
    } else if let Tag::Compound(map) = &mut tag {
        map.remove(&"NoGravity".into());
    }
    tag
}
/// `AbstractArrow` and `Projectile.readAdditionalSaveData` for a trident.
pub struct TridentNbt {
    pub position: Vec3,
    pub motion: Vec3,
    pub yaw: f32,
    pub pitch: f32,
    pub in_ground: bool,
    pub life: i32,
    pub shake: i32,
    pub dealt_damage: bool,
    /// `crit`, or false when absent (`getBooleanOr("crit", false)`).
    pub critical: bool,
    pub pickup: Pickup,
    pub left_owner: bool,
    pub has_been_shot: bool,
    /// `Projectile.canBreak`, saved as the top-level `can_break` key.
    pub can_break: Option<Tag>,
    pub owner: Option<[i32; 4]>,
    pub no_gravity: bool,
    pub on_ground: bool,
    pub fire_ticks: i32,
    /// `Entity.load`: `getDoubleOr("fall_distance", 0.0)`.
    pub fall_distance: f64,
    /// `SoundEvent`, or the trident's default when missing or no identifier.
    pub sound_event: String,
    pub item: crate::items::ItemStack,
}
/// `ThrownTrident.readAdditionalSaveData`, including its arrow/projectile defaults.
#[cfg(any(test, feature = "test-support"))]
pub fn trident_from_nbt(tag: &Tag) -> Option<TridentNbt> {
    let [yaw, pitch] = rotation(tag);
    Some(TridentNbt {
        position: position(tag)?,
        motion: motion(tag),
        yaw,
        pitch,
        in_ground: flag(tag, "inGround"),
        // AbstractArrow.readAdditionalSaveData: `life` is the short as saved,
        // negative too, and `shakeTime` is `getByteOr("shake", 0) & 255`.
        life: number(tag.get("life")).unwrap_or(0) as i16 as i32,
        shake: (number(tag.get("shake")).unwrap_or(0) as i8 as u8).into(),
        dealt_damage: flag(tag, "DealtDamage"),
        critical: flag(tag, "crit"),
        pickup: Pickup::from_byte(number(tag.get("pickup")).unwrap_or(0)),
        left_owner: flag(tag, "LeftOwner"),
        has_been_shot: flag(tag, "HasBeenShot"),
        // `Projectile.readAdditionalSaveData`'s can_break.
        can_break: tag
            .get("can_break")
            .and_then(can_break_predicate),
        owner: owner_uuid(tag),
        no_gravity: flag(tag, "NoGravity"),
        on_ground: flag(tag, "OnGround"),
        fire_ticks: number(tag.get("Fire")).unwrap_or(0) as i16 as i32,
        fall_distance: float(tag.get("fall_distance")).unwrap_or(0.0),
        sound_event: text(tag.get("SoundEvent"))
            .and_then(|s| horizon_client_core::identifier::normalize_id(&s))
            .unwrap_or_else(|| TRIDENT_HIT_GROUND.to_owned()),
        item: tag
            .get("item")
            .and_then(item_from_nbt)
            .unwrap_or_else(|| crate::items::ItemStack::new("minecraft:trident", 1)),
    })
}
/// `AbstractBoat.addAdditionalSaveData` / `ContainerEntity.addChestVehicleSaveData`:
/// only chest boats own container fields; a pending table replaces `Items`.
/// Ordinary slots use `ContainerHelper.saveAllItems` through the existing item encoder.
/// `ground` is the live `OnGround` and `fall_distance` (`Entity.saveWithoutId`).
/// Test/test-support only: the sole caller is the demoted
/// `Boat::to_nbt` body, and the `Items` write goes through
/// the gated `save::encode_items`.
#[cfg(any(test, feature = "test-support"))]
#[allow(clippy::too_many_arguments)]
pub fn boat_to_nbt(
    id: &str,
    position: Vec3,
    motion: Vec3,
    rotation: [f32; 2],
    ground: (bool, f64),
    uuid: [i32; 4],
    raw: Option<&Tag>,
    items: Option<&[Option<crate::items::ItemStack>]>,
) -> Tag {
    let mut tag = Base {
        id,
        uuid,
        position,
        motion,
        rotation,
        on_ground: ground.0,
        fall_distance: ground.1,
    }
    .non_mob_tag(raw);
    if let Tag::Compound(map) = &mut tag {
        map.remove(&"Items".into());
        if let Some(items) = items {
            let table = text(map.get(&"LootTable".into()))
                .and_then(|id| horizon_client_core::identifier::normalize_id(&id));
            if let Some(table) = table {
                map.insert("LootTable".into(), Tag::String(table.as_str().into()));
            } else {
                map.remove(&"LootTable".into());
                map.remove(&"LootTableSeed".into());
                map.insert("Items".into(), crate::save::encode_items(items));
            }
        } else {
            map.remove(&"LootTable".into());
            map.remove(&"LootTableSeed".into());
        }
    }
    tag
}
/// A vehicle's base entity tag (minecarts, the dragon and end crystals), with
/// the live `OnGround` and `fall_distance` in `ground`.
pub fn vehicle_to_nbt(
    id: &str,
    position: Vec3,
    motion: Vec3,
    rotation: [f32; 2],
    ground: (bool, f64),
    uuid: [i32; 4],
    raw: Option<&Tag>,
) -> Tag {
    Base {
        id,
        uuid,
        position,
        motion,
        rotation,
        on_ground: ground.0,
        fall_distance: ground.1,
    }
    .tag(raw)
}
/// `Entity.load`'s `OnGround` (`getBooleanOr`: `byteValue() != 0`) and
/// `fall_distance` (`getDoubleOr`: any number's `doubleValue`), defaulting to
/// false and 0.
pub fn ground_from_nbt(tag: &Tag) -> (bool, f64) {
    (
        flag(tag, "OnGround"),
        float(tag.get("fall_distance")).unwrap_or(0.0),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn boat_tag(yaw: f32) -> Tag {
        let mut map = Compound::new();
        map.insert("Pos".into(), doubles(&[1.0, 2.0, 3.0]));
        map.insert("Rotation".into(), floats(&[yaw, 0.0]));
        Tag::Compound(map)
    }

    #[test]
    fn boat_yaw_is_the_loaded_rotation_not_the_raw_saved_angle() {
        // `Entity.load` takes the yaw `% 360` and discards a non-finite one
        // (a fresh entity keeps 0), so neither may reach the caller raw.
        assert_eq!(boat_from_nbt(&boat_tag(450.0)).unwrap().2, 90.0);
        assert_eq!(boat_from_nbt(&boat_tag(-450.0)).unwrap().2, -90.0);
        assert_eq!(boat_from_nbt(&boat_tag(f32::NAN)).unwrap().2, 0.0);
        assert_eq!(boat_from_nbt(&boat_tag(f32::INFINITY)).unwrap().2, 0.0);
        assert_eq!(boat_from_nbt(&boat_tag(45.0)).unwrap().2, 45.0);
    }
}

