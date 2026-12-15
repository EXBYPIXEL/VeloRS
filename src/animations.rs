//! Vanilla Bedrock (1.21.50 / protocol 766) animation & event catalog
//! plus pure helpers — worker K, 072-animations.
//!
//! Pure by design: no `crate::` imports, declared in `lib.rs`
//! since wave 1 (pose flags + chest lid + bell + CompletedUsingItem
//! wired in server.rs/packets.rs, not yet phone-verified).
//! Remaining call sites are listed in [`INTEGRATOR_WIRING`] and
//! the 072-wave2-C PARALLEL_NOTES section; [`plan_cues`] builds
//! the packets for the one-shot rows so each hook is one loop.
//!
//! Why EXBY sees "many actions lack animations": in Bedrock most
//! animations are *client-driven from synced state*, not one packet
//! per animation. The server must sync three kinds of state, and
//! velors currently syncs only the first reliably:
//!
//! 1. One-shot events — `Animate` (0x2C), `ActorEvent` (0x1B),
//!    `LevelEvent` (0x19), `BlockEvent` (0x1A). Swing, block crack,
//!    mob hurt/death and eating-start already use these.
//! 2. Continuous pose state — entity metadata flags (key 0, plus the
//!    extended word) in `AddPlayer`/`AddActor`/`SetActorData`
//!    (0x27). Bow draw, crossbow charge, shield block, eating pose,
//!    sleeping, swimming and elytra gliding are ALL this: if the
//!    flag is never set, other clients (and often the local client
//!    after prediction ends) see a player standing still holding an
//!    item. `packets::entity_metadata_bytes` currently emits only
//!    sneaking/sprinting/can-fly/invisible, so every use-item /
//!    block / sleep / swim / glide pose is invisible. This is the
//!    single biggest gap.
//! 3. Completion / sound events — `CompletedUsingItem` (0x8E,
//!    wired wave 1) ends the local eat/drink animation;
//!    `LevelSoundEvent` (0x7B, builder here since wave2-C) /
//!    `PlaySound` (0x56) carry eat/drink/bow/shield/chest sounds.
//!
//! Flag numbering below is the PocketMine/BDS numbering, which is
//! what velors already uses (sheared=31, breathing=35,
//! has_collision=48, affected_by_gravity=49). Do NOT use the older
//! wiki.vg table: it is off by one for swimming (56 vs 57),
//! blocking (71 vs 72) and sleeping (75 vs 76).
//!
//! Audience rule of thumb: pose flags and one-shot events go to
//! everyone who can see the actor *including* the actor for flags
//! (the local client needs `CompletedUsingItem` + flag clear to end
//! its own animation), while `Animate` swing is broadcast to
//! *others* only (the swinger already predicted it) — velors'
//! `swing_arm` already does exactly that.

#![allow(dead_code)]

// ---------------------------------------------------------------------------
// Packet ids (protocol 766)
// ---------------------------------------------------------------------------

pub mod packet {
    pub const ADD_PLAYER: u64 = 0x0C;
    pub const ADD_ACTOR: u64 = 0x0D;
    pub const REMOVE_ACTOR: u64 = 0x0E;
    pub const ADD_ITEM_ACTOR: u64 = 0x0F;
    pub const TAKE_ITEM_ACTOR: u64 = 0x11; // item flies to picker-upper
    pub const MOVE_ACTOR_ABSOLUTE: u64 = 0x12;
    pub const MOVE_PLAYER: u64 = 0x13;
    pub const UPDATE_BLOCK: u64 = 0x15; // door/trapdoor/piston state
    pub const LEVEL_EVENT: u64 = 0x19; // particles, crack, fuse sound…
    pub const BLOCK_EVENT: u64 = 0x1A; // chest lid, bell, piston…
    pub const ACTOR_EVENT: u64 = 0x1B; // hurt, death, eat, totem…
    pub const MOB_EFFECT: u64 = 0x1C;
    pub const UPDATE_ATTRIBUTES: u64 = 0x1D; // health sync beside hurt
    pub const MOB_EQUIPMENT: u64 = 0x1F; // held item shown in hand
    pub const MOB_ARMOR_EQUIPMENT: u64 = 0x20;
    pub const PLAYER_ACTION: u64 = 0x24; // client→server break actions
    pub const SET_ACTOR_DATA: u64 = 0x27; // metadata flags (poses)
    pub const SET_ACTOR_MOTION: u64 = 0x28; // knockback / riptide dash
    pub const SET_ACTOR_LINK: u64 = 0x29; // riding pose
    pub const ANIMATE: u64 = 0x2C; // swing / wake / crit / row
    pub const RESPAWN: u64 = 0x2D;
    pub const CONTAINER_OPEN: u64 = 0x2E;
    pub const CONTAINER_CLOSE: u64 = 0x2F;
    pub const BLOCK_ACTOR_DATA: u64 = 0x38; // chest/shulker/bell BE
    pub const PLAY_SOUND: u64 = 0x56; // named sound (sounds.json)
    pub const STOP_SOUND: u64 = 0x57;
    pub const SPAWN_PARTICLE_EFFECT: u64 = 0x76; // named particle
    /// LevelSoundEvent: enum sound at a position. Layout verified
    /// against gophertunnel v1.43.0 (766 pool) in wave2-C;
    /// builder is [`super::level_sound_event_packet`].
    pub const LEVEL_SOUND_EVENT: u64 = 0x7B;
    /// CompletedUsingItem: server→local client, ends eat/drink/use
    /// animation. Layout: lei16 used-item network id + lei32
    /// use-method. In packets.rs since wave 1; builder below.
    pub const COMPLETED_USING_ITEM: u64 = 0x8E;
    pub const PLAYER_AUTH_INPUT: u64 = 0x90; // client pose input flags
    pub const ANIMATE_ENTITY: u64 = 0x9E; // named animation (addons)
    pub const EMOTE: u64 = 0x8A; // player emotes (138)
}

// ---------------------------------------------------------------------------
// Animate (0x2C) actions — PocketMine AnimatePacket constants.
// Note 2 is unused; stop-sleep is 3, crit 4, magic crit 5.
// ---------------------------------------------------------------------------

pub mod animate_action {
    pub const SWING_ARM: i64 = 1;
    pub const STOP_SLEEP: i64 = 3; // wake-up arm/pose reset
    pub const CRITICAL_HIT: i64 = 4;
    pub const MAGIC_CRITICAL_HIT: i64 = 5; // enchanted-weapon crit
    /// Boat rowing: action & 0x80 ⇒ a trailing lef32 rowing-time
    /// follows the runtime id (packets::animate_packet already
    /// implements this; swing must NOT carry the float).
    pub const ROW_RIGHT: i64 = 128;
    pub const ROW_LEFT: i64 = 129;

    pub fn needs_rowing_float(action: i64) -> bool {
        action & 0x80 != 0
    }
}

// ---------------------------------------------------------------------------
// ActorEvent (0x1B) event ids — PocketMine ActorEvent table.
// Wire: varuint runtime id, u8 event, varint data.
// ---------------------------------------------------------------------------

pub mod actor_event {
    pub const JUMP: u8 = 1;
    pub const HURT: u8 = 2; // red flash + hurt sound, data=cause-ish
    pub const DEATH: u8 = 3; // fall-over; remove after ~20t
    pub const ARM_SWING: u8 = 4; // mob melee swing (not Animate!)
    pub const STOP_ATTACK: u8 = 5;
    pub const TAME_FAIL: u8 = 6; // smoke particles
    pub const TAME_SUCCESS: u8 = 7; // heart particles
    pub const SHAKE_WET: u8 = 8; // wolf shake-off-water
    pub const USE_ITEM: u8 = 9;
    pub const EAT_GRASS: u8 = 10; // sheep head-down graze
    pub const FISH_HOOK_BUBBLE: u8 = 11;
    pub const FISH_HOOK_POSITION: u8 = 12;
    pub const FISH_HOOK_HOOK: u8 = 13;
    pub const FISH_HOOK_TEASE: u8 = 14;
    pub const SQUID_INK_CLOUD: u8 = 15;
    pub const ZOMBIE_VILLAGER_CURE: u8 = 16;
    pub const PLAY_AMBIENT_SOUND: u8 = 17;
    pub const RESPAWN: u8 = 18;
    pub const IRON_GOLEM_OFFER_FLOWER: u8 = 19;
    pub const IRON_GOLEM_WITHDRAW_FLOWER: u8 = 20;
    pub const LOVE_PARTICLES: u8 = 21;
    pub const VILLAGER_ANGRY: u8 = 22;
    pub const VILLAGER_HAPPY: u8 = 23;
    pub const WITCH_SPELL_PARTICLES: u8 = 24;
    pub const FIREWORK_PARTICLES: u8 = 25;
    pub const IN_LOVE_PARTICLES: u8 = 26;
    pub const SILVERFISH_SPAWN: u8 = 27;
    pub const GUARDIAN_ATTACK: u8 = 28;
    pub const WITCH_DRINK_POTION: u8 = 29;
    pub const WITCH_THROW_POTION: u8 = 30;
    pub const MINECART_TNT_PRIME_FUSE: u8 = 31;
    pub const CREEPER_PRIME_FUSE: u8 = 32;
    pub const AIR_SUPPLY_EXPIRED: u8 = 33;
    pub const PLAYER_ADD_XP_LEVELS: u8 = 34; // level-up burst
    pub const ELDER_GUARDIAN_CURSE: u8 = 35; // ghost + mining fatigue
    pub const AGENT_ARM_SWING: u8 = 36;
    pub const ENDER_DRAGON_DEATH: u8 = 37;
    pub const DUST_PARTICLES: u8 = 38;
    pub const ARROW_SHAKE: u8 = 39; // arrow stuck in mob wobbles
    // 40..=56 unused in this protocol line.
    pub const EATING_ITEM: u8 = 57; // eat/drink arm + crumbs start
    // 58, 59 unused.
    pub const BABY_ANIMAL_FEED: u8 = 60;
    pub const DEATH_SMOKE_CLOUD: u8 = 61; // poof at corpse removal
    pub const COMPLETE_TRADE: u8 = 62;
    pub const REMOVE_LEASH: u8 = 63;
    pub const CARAVAN_UPDATED: u8 = 64;
    pub const CONSUME_TOTEM: u8 = 65; // totem pop-up + particles
    pub const ENTITY_SPAWN: u8 = 67;
    pub const DRAGON_PUKE: u8 = 68;
    pub const ITEM_ENTITY_MERGE: u8 = 69;
    pub const START_SWIM: u8 = 70;
    pub const BALLOON_POP: u8 = 71;
    pub const CHARGED_ITEM: u8 = 74; // crossbow fully charged click
    pub const FALL: u8 = 75;
    pub const GROW_UP: u8 = 76;
    pub const VIBRATION_DETECTED: u8 = 77;
    pub const DRINK_MILK: u8 = 78;
    pub const SHAKE_WETNESS_STOP: u8 = 79;
    pub const KINETIC_DAMAGE_DEALT: u8 = 80; // elytra wall hit
    pub const HURT_WITHOUT_DAMAGE: u8 = 81; // shield-blocked flash
}

// ---------------------------------------------------------------------------
// LevelEvent (0x19) ids — gophertunnel level_event.go.
// Wire: varint event, vec3 pos, varint data.
// ---------------------------------------------------------------------------

pub mod level_event {
    // Sounds (client picks the exact sample):
    pub const SOUND_CLICK: i64 = 1000;
    pub const SOUND_CLICK_FAIL: i64 = 1001;
    pub const SOUND_LAUNCH: i64 = 1002; // dispenser / projectile
    pub const SOUND_OPEN_DOOR: i64 = 1003;
    pub const SOUND_FIZZ: i64 = 1004; // lava / extinguish
    pub const SOUND_FUSE: i64 = 1005; // TNT / creeper ignite hiss
    pub const SOUND_PLAY_RECORDING: i64 = 1006; // jukebox, data=disc
    pub const SOUND_GHAST_WARNING: i64 = 1007;
    pub const SOUND_GHAST_FIREBALL: i64 = 1008;
    pub const SOUND_BLAZE_FIREBALL: i64 = 1009;
    pub const SOUND_ZOMBIE_WOODEN_DOOR: i64 = 1010;
    pub const SOUND_ZOMBIE_DOOR_CRASH: i64 = 1012;
    pub const SOUND_ENDERMAN_TELEPORT: i64 = 1018;
    pub const SOUND_ANVIL_BROKEN: i64 = 1020;
    pub const SOUND_ANVIL_USED: i64 = 1021;
    pub const SOUND_ANVIL_LAND: i64 = 1022;
    pub const SOUND_TELEPORT_ENDER_PEARL: i64 = 1032;
    pub const SOUND_ADD_ITEM: i64 = 1040; // item-frame / insert
    pub const SOUND_ITEM_FRAME_BREAK: i64 = 1041;
    pub const SOUND_ITEM_FRAME_PLACE: i64 = 1042;
    pub const SOUND_ITEM_FRAME_REMOVE_ITEM: i64 = 1043;
    pub const SOUND_ITEM_FRAME_ROTATE_ITEM: i64 = 1044;
    pub const SOUND_XP_ORB_PICKUP: i64 = 1051;
    pub const SOUND_TOTEM_USED: i64 = 1052;
    pub const SOUND_ARMOR_STAND_BREAK: i64 = 1060;
    pub const SOUND_ARMOR_STAND_HIT: i64 = 1061;
    pub const SOUND_ARMOR_STAND_LAND: i64 = 1062;
    pub const SOUND_ARMOR_STAND_PLACE: i64 = 1063;
    pub const SOUND_DYE_USED: i64 = 1065;
    pub const SOUND_INK_SAC_USED: i64 = 1066;
    // Particles:
    pub const PARTICLES_SHOOT: i64 = 2000; // dispenser smoke
    pub const PARTICLES_DESTROY_BLOCK: i64 = 2001; // data=runtime id
    pub const PARTICLES_POTION_SPLASH: i64 = 2002; // data=potion aux
    pub const PARTICLES_EYE_OF_ENDER_DEATH: i64 = 2003;
    pub const PARTICLES_MOB_BLOCK_SPAWN: i64 = 2004;
    pub const PARTICLE_CROP_GROWTH: i64 = 2005; // bonemeal sparkle
    pub const PARTICLE_GUARDIAN_GHOST: i64 = 2006;
    pub const PARTICLE_DEATH_SMOKE: i64 = 2007;
    pub const PARTICLE_DENY_BLOCK: i64 = 2008;
    pub const PARTICLE_GENERIC_SPAWN: i64 = 2009;
    pub const PARTICLES_DRAGON_EGG: i64 = 2010;
    pub const PARTICLES_CROP_EATEN: i64 = 2011;
    pub const PARTICLES_CRITICAL: i64 = 2012;
    pub const PARTICLES_TELEPORT: i64 = 2013;
    pub const PARTICLES_CRACK_BLOCK: i64 = 2014; // punch chips
    pub const PARTICLES_BUBBLE: i64 = 2015;
    pub const PARTICLES_EVAPORATE: i64 = 2016;
    pub const PARTICLES_DESTROY_ARMOR_STAND: i64 = 2017;
    pub const PARTICLES_BREAKING_EGG: i64 = 2018;
    pub const PARTICLES_DESTROY_BLOCK_NO_SOUND: i64 = 2021;
    pub const PARTICLES_KNOCKBACK_ROAR: i64 = 2022; // ravager
    pub const PARTICLES_TELEPORT_TRAIL: i64 = 2023;
    pub const PARTICLES_EXPLOSION: i64 = 2025;
    pub const PARTICLES_BLOCK_EXPLOSION: i64 = 2026;
    pub const PARTICLES_VIBRATION_SIGNAL: i64 = 2027;
    // World / block:
    pub const START_RAINING: i64 = 3001;
    pub const START_THUNDERSTORM: i64 = 3002;
    pub const STOP_RAINING: i64 = 3003;
    pub const STOP_THUNDERSTORM: i64 = 3004;
    pub const ACTIVATE_BLOCK: i64 = 3500;
    /// Block cracking: data = (65535 * break_speed_per_tick) as i64.
    pub const START_BLOCK_CRACKING: i64 = 3600;
    pub const STOP_BLOCK_CRACKING: i64 = 3601;
    pub const UPDATE_BLOCK_CRACKING: i64 = 3602;
    pub const PARTICLES_CRACK_BLOCK_DOWN: i64 = 3603;
    pub const PARTICLES_CRACK_BLOCK_UP: i64 = 3604;
    pub const PARTICLES_CRACK_BLOCK_NORTH: i64 = 3605;
    pub const PARTICLES_CRACK_BLOCK_SOUTH: i64 = 3606;
    pub const PARTICLES_CRACK_BLOCK_WEST: i64 = 3607;
    pub const PARTICLES_CRACK_BLOCK_EAST: i64 = 3608;
    pub const PARTICLES_SHOOT_WHITE_SMOKE: i64 = 3609;
}

// ---------------------------------------------------------------------------
// BlockEvent (0x1A): UBlockPos + varint type + varint data.
// Meaning is defined by the block at the position.
// ---------------------------------------------------------------------------

pub mod block_event {
    /// Chest / trapped / ender chest / shulker box: type 1,
    /// data = viewer count (0 closes the lid, >=1 opens it).
    /// Vanilla resends every ~20t while open and on every
    /// open/close. `packets::chest_lid_event_packet` already builds
    /// type 1 with data 0/1 but is never called from server.rs.
    pub const CONTAINER_VIEWERS: i64 = 1;
    /// Bell: type 1, data = direction rung from
    /// (down 0, up 1, north 2, south 3, west 4, east 5).
    pub const BELL_RING: i64 = 1;
    /// Note block: type 0, data 0 (pitch/particle from BE/state).
    pub const NOTE_BLOCK_PLAY: i64 = 0;
    /// Piston: type 0 extend / 1 retract / 2 cancel extension,
    /// data = facing direction. In Bedrock the moving blocks are
    /// mostly carried by UpdateBlock + piston block-entity data;
    /// send the BlockEvent too so the head animates instead of
    /// teleporting. Verify on phone — piston BE sync is the part
    /// velors redstone currently lacks entirely.
    pub const PISTON_EXTEND: i64 = 0;
    pub const PISTON_RETRACT: i64 = 1;
    pub const PISTON_CANCEL: i64 = 2;
}

// ---------------------------------------------------------------------------
// Entity metadata: keys + flag bits (PocketMine numbering).
// Flags < 64 live in key 0; flags >= 64 live in the extended word
// at bit (flag - 64). velors writes the extended word under key 92
// (player + mob metadata both) — keep that convention.
// ---------------------------------------------------------------------------

pub mod meta_key {
    pub const FLAGS: u64 = 0; // type 7 (varint i64)
    pub const HEALTH: u64 = 1;
    pub const VARIANT: u64 = 2;
    pub const COLOR: u64 = 3;
    pub const NAMETAG: u64 = 4;
    pub const OWNER_EID: u64 = 5;
    pub const TARGET_EID: u64 = 6;
    pub const AIR_SUPPLY: u64 = 7; // i16, 400 full in velors
    pub const HURT_TIME: u64 = 11;
    pub const ROW_TIME_LEFT: u64 = 13;
    pub const ROW_TIME_RIGHT: u64 = 14;
    pub const SWELL: u64 = 19; // creeper swell amount
    pub const OLD_SWELL: u64 = 20;
    pub const SWELL_DIRECTION: u64 = 21;
    pub const CHARGE_AMOUNT: u64 = 22;
    pub const CARRIED_BLOCK: u64 = 23; // enderman
    /// Byte: non-zero while the actor is using the held item
    /// (eat/drink/bow/shield). Pair with flag ACTION(4).
    pub const USING_ITEM: u64 = 25;
    pub const PLAYER_FLAGS: u64 = 26; // byte; bit1 = asleep (legacy)
    pub const BED_POSITION: u64 = 28; // vec3i; sleeping pose anchor
    pub const LEAD_HOLDER_EID: u64 = 37;
    pub const SCALE: u64 = 38; // TNT pulsation rides this
    pub const MAX_AIR_SUPPLY: u64 = 42;
    pub const BOUNDING_BOX_WIDTH: u64 = 53;
    pub const BOUNDING_BOX_HEIGHT: u64 = 54;
    /// Int: primed-TNT fuse remaining — drives the white flash.
    pub const FUSE_LENGTH: u64 = 55;
    pub const SHULKER_PEEK: u64 = 63;
    pub const SHULKER_ATTACH_FACE: u64 = 64;
    pub const TRADE_TARGET_EID: u64 = 67;
    pub const ARMOR_STAND_POSE: u64 = 78;
    pub const EATING_COUNTER: u64 = 90;
    /// Extended flags word as velors writes it (type 7).
    pub const FLAGS_EXTENDED: u64 = 92;
}

pub mod flag {
    pub const ON_FIRE: u32 = 0;
    pub const SNEAKING: u32 = 1;
    pub const RIDING: u32 = 2;
    pub const SPRINTING: u32 = 3;
    /// "Using item" pose: eating, drinking, bow/crossbow draw,
    /// trident charge, spyglass, goat horn. THE missing flag.
    pub const USING_ITEM: u32 = 4;
    pub const INVISIBLE: u32 = 5;
    pub const TEMPTED: u32 = 6;
    pub const IN_LOVE: u32 = 7;
    pub const SADDLED: u32 = 8;
    pub const POWERED: u32 = 9; // charged creeper aura
    pub const IGNITED: u32 = 10; // primed TNT flash driver
    pub const BABY: u32 = 11;
    pub const CONVERTING: u32 = 12; // zombie villager shake
    pub const CRITICAL: u32 = 13;
    pub const CAN_SHOW_NAMETAG: u32 = 14;
    pub const ALWAYS_SHOW_NAMETAG: u32 = 15;
    pub const NO_AI: u32 = 16;
    pub const SILENT: u32 = 17;
    pub const WALL_CLIMBING: u32 = 18;
    pub const CAN_CLIMB: u32 = 19;
    pub const CAN_SWIM: u32 = 20;
    pub const CAN_FLY: u32 = 21;
    pub const WALKER: u32 = 22;
    pub const RESTING: u32 = 23;
    pub const SITTING: u32 = 24;
    pub const ANGRY: u32 = 25;
    pub const INTERESTED: u32 = 26;
    pub const CHARGED: u32 = 27;
    pub const TAMED: u32 = 28;
    pub const ORPHANED: u32 = 29;
    pub const LEASHED: u32 = 30;
    pub const SHEARED: u32 = 31;
    pub const GLIDING: u32 = 32; // elytra pose
    pub const ELDER: u32 = 33;
    pub const MOVING: u32 = 34;
    pub const BREATHING: u32 = 35;
    pub const CHESTED: u32 = 36;
    pub const STACKABLE: u32 = 37;
    pub const SHOW_BASE: u32 = 38;
    pub const REARING: u32 = 39;
    pub const VIBRATING: u32 = 40;
    pub const IDLING: u32 = 41;
    pub const EVOKER_SPELL: u32 = 42;
    pub const CHARGE_ATTACK: u32 = 43;
    pub const WASD_CONTROLLED: u32 = 44;
    pub const CAN_POWER_JUMP: u32 = 45;
    pub const CAN_DASH: u32 = 46;
    pub const LINGER: u32 = 47;
    pub const HAS_COLLISION: u32 = 48;
    pub const AFFECTED_BY_GRAVITY: u32 = 49;
    pub const FIRE_IMMUNE: u32 = 50;
    pub const DANCING: u32 = 51;
    pub const ENCHANTED: u32 = 52;
    pub const SHOW_TRIDENT_ROPE: u32 = 53;
    pub const CONTAINER_PRIVATE: u32 = 54;
    pub const TRANSFORMING: u32 = 55;
    pub const SPIN_ATTACK: u32 = 56; // riptide spin pose
    pub const SWIMMING: u32 = 57; // swim pose (not CAN_SWIM)
    pub const BRIBED: u32 = 58;
    pub const PREGNANT: u32 = 59;
    pub const LAYING_EGG: u32 = 60;
    pub const RIDER_CAN_PICK: u32 = 61;
    pub const TRANSITION_SITTING: u32 = 62;
    pub const EATING: u32 = 63; // panda/fox-style eating pose
    // --- extended word (bit = flag - 64) ---
    pub const LAYING_DOWN: u32 = 64;
    pub const SNEEZING: u32 = 65;
    pub const TRUSTING: u32 = 66;
    pub const ROLLING: u32 = 67;
    pub const SCARED: u32 = 68;
    pub const IN_SCAFFOLDING: u32 = 69;
    pub const OVER_SCAFFOLDING: u32 = 70;
    pub const FALL_THROUGH_SCAFFOLDING: u32 = 71;
    pub const BLOCKING: u32 = 72; // shield raised pose
    pub const TRANSITION_BLOCKING: u32 = 73;
    pub const BLOCKED_USING_SHIELD: u32 = 74;
    pub const BLOCKED_USING_DAMAGED_SHIELD: u32 = 75;
    pub const SLEEPING: u32 = 76;
    pub const WANTS_TO_WAKE: u32 = 77;
    pub const TRADE_INTEREST: u32 = 78;
    pub const DOOR_BREAKER: u32 = 79;
    pub const BREAKING_OBSTRUCTION: u32 = 80;
    pub const DOOR_OPENER: u32 = 81;
    pub const ILLAGER_CAPTAIN: u32 = 82;
    pub const STUNNED: u32 = 83; // ravager / goat ram
    pub const ROARING: u32 = 84;
    pub const DELAYED_ATTACKING: u32 = 85;
    pub const AVOIDING_MOBS: u32 = 86;
    pub const AVOIDING_BLOCK: u32 = 87;
    pub const FACING_TARGET_TO_RANGE_ATTACK: u32 = 88;
    pub const HIDDEN_WHEN_INVISIBLE: u32 = 89;
    pub const IS_IN_UI: u32 = 90;
    pub const STALKING: u32 = 91;
    pub const EMOTING: u32 = 92;
    pub const CELEBRATING: u32 = 93;
    pub const ADMIRING: u32 = 94; // piglin gold admire
    pub const CELEBRATING_SPECIAL: u32 = 95;
    pub const RAM_ATTACK: u32 = 97;
    pub const PLAYING_DEAD: u32 = 98;
    pub const CROAKING: u32 = 101;
    pub const EMERGING: u32 = 104;
    pub const SNIFFING: u32 = 105;
    pub const DIGGING: u32 = 106;
    pub const SONIC_BOOM: u32 = 107; // warden
    pub const CRAWLING: u32 = 114;
}

/// PlayerAuthInput input-flag bits the server reads to know a pose
/// started/stopped (client→server). velors packets.rs already
/// defines sprint/sneak/fly; these are the animation-relevant rest.
pub mod auth_flag {
    pub const START_SPRINTING: u32 = 25;
    pub const STOP_SPRINTING: u32 = 26;
    pub const START_SNEAKING: u32 = 27;
    pub const STOP_SNEAKING: u32 = 28;
    pub const START_SWIMMING: u32 = 29;
    pub const STOP_SWIMMING: u32 = 30;
    pub const START_JUMPING: u32 = 31;
    pub const START_GLIDING: u32 = 32;
    pub const STOP_GLIDING: u32 = 33;
    pub const PERFORM_ITEM_INTERACTION: u32 = 34;
    pub const PERFORM_BLOCK_ACTIONS: u32 = 35;
    pub const START_CRAWLING: u32 = 40;
    pub const STOP_CRAWLING: u32 = 41;
    pub const START_FLYING: u32 = 42;
    pub const STOP_FLYING: u32 = 43;
    pub const START_USING_ITEM: u32 = 53;
}

// ---------------------------------------------------------------------------
// Sound / particle hook names (PlaySound 0x56 / SpawnParticleEffect
// 0x76). Prefer the LevelEvent/ActorEvent form where one exists —
// the client then picks pitch/variant itself and a PlaySound on top
// double-plays. Names are Bedrock sounds.json keys; verify any new
// one against the client's sounds.json before shipping.
// ---------------------------------------------------------------------------

pub mod sound {
    pub const EAT: &str = "random.eat";
    pub const DRINK: &str = "random.drink";
    pub const BURP: &str = "random.burp";
    pub const BOW_SHOOT: &str = "random.bow";
    pub const BOW_HIT: &str = "random.bowhit";
    pub const CROSSBOW_SHOOT: &str = "crossbow.shoot";
    pub const CROSSBOW_LOADING_START: &str = "crossbow.loading.start";
    pub const CROSSBOW_LOADING_MIDDLE: &str = "crossbow.loading.middle";
    pub const CROSSBOW_LOADING_END: &str = "crossbow.loading.end";
    pub const SHIELD_BLOCK: &str = "item.shield.block";
    pub const SHIELD_BREAK: &str = "item.shield.break";
    pub const TRIDENT_THROW: &str = "item.trident.throw";
    pub const TRIDENT_RIPTIDE: &str = "item.trident.riptide_1";
    pub const TOTEM: &str = "random.totem";
    pub const CHEST_OPEN: &str = "random.chestopen";
    pub const CHEST_CLOSE: &str = "random.chestclosed";
    pub const ENDER_CHEST_OPEN: &str = "random.enderchestopen";
    pub const ENDER_CHEST_CLOSE: &str = "random.enderchestclosed";
    pub const SHULKER_BOX_OPEN: &str = "random.shulkerboxopen";
    pub const SHULKER_BOX_CLOSE: &str = "random.shulkerboxclosed";
    pub const BARREL_OPEN: &str = "block.barrel.open";
    pub const BARREL_CLOSE: &str = "block.barrel.close";
    pub const BELL_HIT: &str = "block.bell.hit";
    pub const PISTON_EXTEND: &str = "tile.piston.out";
    pub const PISTON_RETRACT: &str = "tile.piston.in";
    pub const DOOR_OPEN: &str = "random.door_open";
    pub const DOOR_CLOSE: &str = "random.door_close";
    pub const FUSE: &str = "random.fuse";
    pub const EXPLODE: &str = "random.explode";
    pub const SPLASH: &str = "random.splash";
    pub const SWIM: &str = "random.swim";
    pub const LEVEL_UP: &str = "random.levelup";
    pub const POP: &str = "random.pop"; // item pickup
    pub const FIZZ: &str = "random.fizz";
    pub const ANVIL_USE: &str = "random.anvil_use";
    pub const ANVIL_BREAK: &str = "random.anvil_break";
    pub const NOTE: &str = "note.harp"; // + instrument by block below
    pub const FIREWORK_LAUNCH: &str = "firework.launch";
    pub const FIREWORK_BLAST: &str = "firework.blast";
    pub const PORTAL: &str = "portal.portal";
    pub const TELEPORT: &str = "mob.endermen.portal";
    pub const GOAT_HORN: &str = "item.goat_horn.sound.0";
    pub const SPYGLASS_USE: &str = "item.spyglass.use";
    pub const SPYGLASS_STOP: &str = "item.spyglass.stop_using";
    pub const BRUSH: &str = "brush.brushing.generic";
    pub const FISHING_CAST: &str = "random.bow"; // vanilla reuses bow-ish
    pub const FISHING_REEL: &str = "random.splash";
}

pub mod particle {
    pub const CRITICAL_HIT: &str = "minecraft:critical_hit_emitter";
    pub const MAGIC_CRITICAL: &str = "minecraft:magic_critical_hit_emitter";
    pub const TOTEM: &str = "minecraft:totem_particle";
    pub const HEART: &str = "minecraft:heart_particle";
    pub const ANGRY_VILLAGER: &str = "minecraft:villager_angry";
    pub const HAPPY_VILLAGER: &str = "minecraft:villager_happy";
    pub const PORTAL: &str = "minecraft:portal_directional";
    pub const TELEPORT: &str = "minecraft:teleport";
    pub const EXPLOSION: &str = "minecraft:large_explosion";
    pub const SMOKE: &str = "minecraft:basic_smoke_particle";
    pub const SPLASH: &str = "minecraft:water_splash_particle";
    pub const BUBBLE: &str = "minecraft:basic_bubble_particle";
    pub const ENCHANT: &str = "minecraft:enchanting_table_particle";
    pub const NOTE: &str = "minecraft:note_particle";
    pub const SONIC_BOOM: &str = "minecraft:sonic_explosion";
}

// ---------------------------------------------------------------------------
// Durations (ticks @ 20 tps) and timing helpers
// ---------------------------------------------------------------------------

pub mod duration {
    pub const EAT: u64 = 32; // most food
    pub const EAT_FAST: u64 = 16; // dried kelp
    pub const DRINK: u64 = 32; // potion / milk
    pub const HONEY_BOTTLE: u64 = 40;
    pub const BOW_FULL_DRAW: u64 = 20;
    pub const BOW_MIN_DRAW: u64 = 3;
    pub const CROSSBOW_CHARGE: u64 = 25; // -5 per Quick Charge level
    pub const SHIELD_RAISE_DELAY: u64 = 5; // before it blocks
    pub const SHIELD_DISABLE: u64 = 100; // axe hit
    pub const TRIDENT_MIN_CHARGE: u64 = 10;
    pub const HURT_FLASH: u64 = 10; // invulnerability window
    pub const DEATH_CORPSE: u64 = 20; // ActorEvent 3 → RemoveActor
    pub const SLEEP_FADE: u64 = 101; // then night may skip
    pub const TNT_FUSE: u64 = 80;
    pub const TNT_CHAIN_FUSE_MIN: u64 = 10;
    pub const TNT_CHAIN_FUSE_MAX: u64 = 29;
    pub const CREEPER_SWELL: u64 = 30;
    pub const CHEST_LID_RESEND: u64 = 20; // viewer-count heartbeat
    pub const BLOCK_PUNCH_FX_EVERY: u64 = 5; // crack chips + swing
    pub const SWING: u64 = 6; // arm swing length, approx
    pub const TOTEM_ANIM: u64 = 40; // pop-up overlay, approx
    pub const BELL_SWING: u64 = 40; // approx, client-side
    pub const PISTON_MOVE: u64 = 2; // approx; BE-driven in Bedrock
    pub const FISH_BITE_WINDOW: u64 = 20; // hook dips ~1s
    pub const ITEM_PICKUP_FLY: u64 = 5; // TakeItemActor flight
    pub const ELYTRA_DEPLOY: u64 = 10; // pose blend, approx
    pub const CROSSBOW_LOADED_HOLD: u64 = 0; // until fired/swapped
}

/// Crossbow charge ticks by Quick Charge level (vanilla:
/// 25 − 5·level, floored by velors items::crossbow_charge_ticks).
pub fn crossbow_charge_ticks(quick_charge: i32) -> u64 {
    (25 - 5 * quick_charge.clamp(0, 3) as i64).max(10) as u64
}

/// Bow draw power 0..=1 from ticks held (vanilla curve).
pub fn bow_power(drawn_ticks: u64) -> f64 {
    let p = (drawn_ticks as f64 / duration::BOW_FULL_DRAW as f64).min(1.0);
    (p * p + p * 2.0) / 3.0
}

/// Held-item model stage while drawing/charging: 0 idle,
/// 1/2/3 = the three pull textures (bow_pull_0/1/2,
/// crossbow_pull_0/1/2 + crossbow_arrow when loaded).
/// Client derives this from USING_ITEM + elapsed time; the server
/// only needs it to know when to play loading sounds / CHARGED_ITEM.
pub fn draw_stage(elapsed: u64, total: u64) -> u8 {
    if total == 0 || elapsed >= total {
        return 3;
    }
    match elapsed * 3 / total {
        0 => 0,
        1 => 1,
        _ => 2,
    }
}

/// Shield actually blocks only after the 5-tick raise delay.
pub fn shield_ready(raised_ticks_ago: u64) -> bool {
    raised_ticks_ago >= duration::SHIELD_RAISE_DELAY
}

/// Block-crack overlay stage 0..=9 from break progress 0..1.
pub fn crack_stage(progress: f64) -> u8 {
    if progress <= 0.0 {
        0
    } else if progress >= 1.0 {
        9
    } else {
        (progress * 10.0) as u8
    }
}

/// LevelEvent 3600/3602 data word for a per-tick break speed.
pub fn crack_speed_data(speed_per_tick: f64) -> i64 {
    (65535.0 * speed_per_tick.max(0.0)) as i64
}

/// LevelEvent 2014 (punch chips) data word: block runtime id in
/// the low 24 bits, face in the top byte, as a signed i32.
/// (Same packing server::tick_block_breaking already uses.)
pub fn punch_block_data(runtime_id: i32, face: i64) -> i64 {
    let mut data = ((runtime_id as i64) & 0xFF_FFFF) | ((face & 0xFF) << 24);
    if data >= 1 << 31 {
        data -= 1 << 32;
    }
    data
}

/// Primed-TNT white-flash phase: vanilla flashes faster as the
/// fuse runs out. The client actually derives this from
/// IGNITED + FUSE_LENGTH metadata, so the server only has to keep
/// those two synced; this helper is for tests / late-join checks.
pub fn tnt_flash_white(fuse_remaining: u64) -> bool {
    if fuse_remaining == 0 {
        return true;
    }
    let period = if fuse_remaining > 40 {
        10
    } else if fuse_remaining > 20 {
        6
    } else {
        4
    };
    (fuse_remaining / (period / 2)) % 2 == 0
}

/// TNT render scale pulsation near detonation (entities.rs has its
/// own tnt_anim_scale; this is the vanilla-shaped reference curve).
pub fn tnt_anim_scale(fuse_remaining: u64) -> f64 {
    if fuse_remaining > 10 {
        1.0
    } else {
        1.0 + (10 - fuse_remaining) as f64 * 0.03
    }
}

/// Eat/drink completion check with the vanilla early-release
/// tolerance velors already applies (finish − 8).
pub fn use_completed(now: u64, finish_tick: u64) -> bool {
    now >= finish_tick.saturating_sub(8)
}

// ---------------------------------------------------------------------------
// Pose flags: the continuous-animation state
// ---------------------------------------------------------------------------

/// Two metadata words: key 0 (flags 0..63) and the extended word
/// (flags 64..127 at bit flag−64).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FlagSet {
    pub main: i64,
    pub extended: i64,
}

impl FlagSet {
    pub fn set(&mut self, flag_bit: u32, on: bool) {
        if flag_bit < 64 {
            if on {
                self.main |= 1i64 << flag_bit;
            } else {
                self.main &= !(1i64 << flag_bit);
            }
        } else if flag_bit < 128 {
            let bit = flag_bit - 64;
            if on {
                self.extended |= 1i64 << bit;
            } else {
                self.extended &= !(1i64 << bit);
            }
        }
    }

    pub fn has(&self, flag_bit: u32) -> bool {
        if flag_bit < 64 {
            self.main & (1i64 << flag_bit) != 0
        } else if flag_bit < 128 {
            self.extended & (1i64 << (flag_bit - 64)) != 0
        } else {
            false
        }
    }

    /// True when a SetActorData resend is needed (pose changed).
    /// Integrator: cache the last-sent FlagSet per player/mob and
    /// only broadcast on change — never per tick.
    pub fn changed_from(&self, previous: &FlagSet) -> bool {
        self != previous
    }
}

/// Everything about an actor that changes how it *looks* while
/// acting. Player fields map 1:1 onto velors `Player` state
/// (eating/bow_draw_tick/blocking/sleeping/gliding + auth-input
/// sneak/sprint/swim); mob fields onto `Mob` state.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PoseState {
    pub on_fire: bool,
    pub sneaking: bool,
    pub riding: bool,
    pub sprinting: bool,
    /// Eating, drinking, bow/crossbow/trident draw, spyglass,
    /// goat horn, brush — anything held-use.
    pub using_item: bool,
    pub invisible: bool,
    pub baby: bool,
    pub can_fly: bool,
    pub sitting: bool,
    pub angry: bool,
    pub tamed: bool,
    pub leashed: bool,
    pub sheared: bool,
    pub gliding: bool,
    pub spin_attack: bool,
    pub swimming: bool,
    pub eating_pose: bool,
    pub blocking: bool,
    pub transition_blocking: bool,
    pub blocked_using_shield: bool,
    pub sleeping: bool,
    pub crawling: bool,
    pub ignited: bool,
    pub charged: bool,
    pub converting: bool,
    pub in_love: bool,
    pub saddled: bool,
    pub chested: bool,
    pub climbing: bool,
    pub can_show_nametag: bool,
    pub always_show_nametag: bool,
    pub breathing: bool,
    pub has_collision: bool,
    pub affected_by_gravity: bool,
    // Mob pose rows (wiki W120, wave2-C): extended-word flags
    // the client animates from (warden/piglin/villager/…).
    pub admiring: bool,
    pub celebrating: bool,
    pub sonic_boom: bool,
    pub emerging: bool,
    pub sniffing: bool,
    pub digging: bool,
    pub roaring: bool,
    pub stunned: bool,
    pub dancing: bool,
    pub laying_down: bool,
    pub sneezing: bool,
    pub rolling: bool,
    pub scared: bool,
    pub ram_attack: bool,
    pub playing_dead: bool,
    pub croaking: bool,
    pub trade_interest: bool,
    pub celebrating_special: bool,
}

impl PoseState {
    /// Baseline every living actor carries in velors today.
    pub fn living() -> Self {
        PoseState {
            can_show_nametag: true,
            breathing: true,
            has_collision: true,
            affected_by_gravity: true,
            ..Default::default()
        }
    }

    pub fn flags(&self) -> FlagSet {
        let mut f = FlagSet::default();
        let pairs: [(u32, bool); 52] = [
            (flag::ON_FIRE, self.on_fire),
            (flag::SNEAKING, self.sneaking),
            (flag::RIDING, self.riding),
            (flag::SPRINTING, self.sprinting),
            (flag::USING_ITEM, self.using_item),
            (flag::INVISIBLE, self.invisible),
            (flag::IN_LOVE, self.in_love),
            (flag::SADDLED, self.saddled),
            (flag::IGNITED, self.ignited),
            (flag::BABY, self.baby),
            (flag::CONVERTING, self.converting),
            (flag::CAN_SHOW_NAMETAG, self.can_show_nametag),
            (flag::ALWAYS_SHOW_NAMETAG, self.always_show_nametag),
            (flag::WALL_CLIMBING, self.climbing),
            (flag::CAN_FLY, self.can_fly),
            (flag::SITTING, self.sitting),
            (flag::ANGRY, self.angry),
            (flag::TAMED, self.tamed),
            (flag::LEASHED, self.leashed),
            (flag::SHEARED, self.sheared),
            (flag::GLIDING, self.gliding),
            (flag::BREATHING, self.breathing),
            (flag::CHESTED, self.chested),
            (flag::HAS_COLLISION, self.has_collision),
            (flag::AFFECTED_BY_GRAVITY, self.affected_by_gravity),
            (flag::CHARGED, self.charged),
            (flag::SPIN_ATTACK, self.spin_attack),
            (flag::SWIMMING, self.swimming),
            (flag::EATING, self.eating_pose),
            (flag::BLOCKING, self.blocking),
            (flag::TRANSITION_BLOCKING, self.transition_blocking),
            (flag::BLOCKED_USING_SHIELD, self.blocked_using_shield),
            (flag::SLEEPING, self.sleeping),
            (flag::CRAWLING, self.crawling),
            (flag::ADMIRING, self.admiring),
            (flag::CELEBRATING, self.celebrating),
            (flag::SONIC_BOOM, self.sonic_boom),
            (flag::EMERGING, self.emerging),
            (flag::SNIFFING, self.sniffing),
            (flag::DIGGING, self.digging),
            (flag::ROARING, self.roaring),
            (flag::STUNNED, self.stunned),
            (flag::DANCING, self.dancing),
            (flag::LAYING_DOWN, self.laying_down),
            (flag::SNEEZING, self.sneezing),
            (flag::ROLLING, self.rolling),
            (flag::SCARED, self.scared),
            (flag::RAM_ATTACK, self.ram_attack),
            (flag::PLAYING_DEAD, self.playing_dead),
            (flag::CROAKING, self.croaking),
            (flag::TRADE_INTEREST, self.trade_interest),
            (flag::CELEBRATING_SPECIAL, self.celebrating_special),
        ];
        for (bit, on) in pairs {
            f.set(bit, on);
        }
        f
    }
}

/// What kind of held-use an item starts, for pose + completion.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UseKind {
    Eat,
    Drink,
    BowDraw,
    CrossbowCharge,
    ShieldBlock,
    TridentCharge,
    Spyglass,
    GoatHorn,
    Brush,
    None,
}

impl UseKind {
    /// Default hold duration in ticks (0 = hold until released).
    pub fn duration_ticks(self) -> u64 {
        match self {
            UseKind::Eat => duration::EAT,
            UseKind::Drink => duration::DRINK,
            UseKind::BowDraw => duration::BOW_FULL_DRAW,
            UseKind::CrossbowCharge => duration::CROSSBOW_CHARGE,
            UseKind::TridentCharge => duration::TRIDENT_MIN_CHARGE,
            _ => 0,
        }
    }

    /// ActorEvent sent when the use starts, if any. Eat/drink also
    /// need USING_ITEM flag + CompletedUsingItem at the end; the
    /// event alone (all velors sends today) only plays crumbs.
    pub fn start_actor_event(self) -> Option<u8> {
        match self {
            UseKind::Eat | UseKind::Drink => Some(actor_event::EATING_ITEM),
            _ => None,
        }
    }

    pub fn needs_using_item_flag(self) -> bool {
        !matches!(self, UseKind::None)
    }
}

/// Classify a held item name into its use animation. Food/drink
/// detection stays with items::food_def in the integrator; this
/// covers the non-food held-use items by name.
pub fn use_kind_for_item(name: &str) -> UseKind {
    match name {
        "minecraft:bow" => UseKind::BowDraw,
        "minecraft:crossbow" => UseKind::CrossbowCharge,
        "minecraft:shield" => UseKind::ShieldBlock,
        "minecraft:trident" => UseKind::TridentCharge,
        "minecraft:spyglass" => UseKind::Spyglass,
        "minecraft:goat_horn" => UseKind::GoatHorn,
        "minecraft:brush" => UseKind::Brush,
        "minecraft:potion" | "minecraft:milk_bucket" | "minecraft:honey_bottle" => {
            UseKind::Drink
        }
        _ => UseKind::None,
    }
}

// ---------------------------------------------------------------------------
// Minimal pure packet builders (byte-identical to packets.rs forms;
// CompletedUsingItem is new). Integrator may instead add these to
// packets.rs and delete the duplicates — keep one copy only.
// ---------------------------------------------------------------------------

fn put_varuint(out: &mut Vec<u8>, mut v: u64) {
    loop {
        let b = (v & 0x7F) as u8;
        v >>= 7;
        if v == 0 {
            out.push(b);
            break;
        }
        out.push(b | 0x80);
    }
}

fn put_varint(out: &mut Vec<u8>, v: i64) {
    put_varuint(out, ((v << 1) ^ (v >> 63)) as u64);
}

fn put_vec3(out: &mut Vec<u8>, p: (f32, f32, f32)) {
    out.extend_from_slice(&p.0.to_le_bytes());
    out.extend_from_slice(&p.1.to_le_bytes());
    out.extend_from_slice(&p.2.to_le_bytes());
}

fn put_block_pos(out: &mut Vec<u8>, p: (i32, i32, i32)) {
    // UBlockPos: varint x, varuint y, varint z.
    put_varint(out, p.0 as i64);
    put_varuint(out, p.1 as u64);
    put_varint(out, p.2 as i64);
}

/// Animate 0x2C: varint action, varuint runtime id, lef32 rowing
/// time only when action & 0x80.
pub fn animate_packet(runtime_id: i64, action: i64, rowing_time: f32) -> Vec<u8> {
    let mut w = Vec::new();
    put_varuint(&mut w, packet::ANIMATE);
    put_varint(&mut w, action);
    put_varuint(&mut w, runtime_id as u64);
    if animate_action::needs_rowing_float(action) {
        w.extend_from_slice(&rowing_time.to_le_bytes());
    }
    w
}

/// ActorEvent 0x1B: varuint runtime id, u8 event, varint data.
pub fn actor_event_packet(runtime_id: i64, event: u8, data: i64) -> Vec<u8> {
    let mut w = Vec::new();
    put_varuint(&mut w, packet::ACTOR_EVENT);
    put_varuint(&mut w, runtime_id as u64);
    w.push(event);
    put_varint(&mut w, data);
    w
}

/// BlockEvent 0x1A: UBlockPos, varint type, varint data.
pub fn block_event_packet(pos: (i32, i32, i32), event_type: i64, data: i64) -> Vec<u8> {
    let mut w = Vec::new();
    put_varuint(&mut w, packet::BLOCK_EVENT);
    put_block_pos(&mut w, pos);
    put_varint(&mut w, event_type);
    put_varint(&mut w, data);
    w
}

/// Chest/ender/trapped/shulker lid: BlockEvent type 1,
/// data = viewer count (0 = close).
pub fn container_lid_packet(pos: (i32, i32, i32), viewers: i64) -> Vec<u8> {
    block_event_packet(pos, block_event::CONTAINER_VIEWERS, viewers.max(0))
}

/// Bell ring: BlockEvent type 1, data = direction rung from.
pub fn bell_ring_packet(pos: (i32, i32, i32), direction: i64) -> Vec<u8> {
    block_event_packet(pos, block_event::BELL_RING, direction.clamp(0, 5))
}

/// LevelEvent 0x19: varint event, vec3 pos, varint data.
pub fn level_event_packet(event: i64, pos: (f32, f32, f32), data: i64) -> Vec<u8> {
    let mut w = Vec::new();
    put_varuint(&mut w, packet::LEVEL_EVENT);
    put_varint(&mut w, event);
    put_vec3(&mut w, pos);
    put_varint(&mut w, data);
    w
}

/// CompletedUsingItem 0x8E: lei16 item network id, lei32 use
/// method. Send to the *local* player only when eat/drink/use
/// finishes or is interrupted, together with clearing USING_ITEM.
/// Use-method values are protocol-enum defined; pass the method
/// the integrator verifies for 766 (eat/drink vs equip differ).
pub fn completed_using_item_packet(item_network_id: i16, use_method: i32) -> Vec<u8> {
    let mut w = Vec::new();
    put_varuint(&mut w, packet::COMPLETED_USING_ITEM);
    w.extend_from_slice(&item_network_id.to_le_bytes());
    w.extend_from_slice(&use_method.to_le_bytes());
    w
}

// ---------------------------------------------------------------------------
// 072-wave2-C: LevelSoundEvent (0x7B, wiki W119) + cue planner for
// the remaining Missing/Partial catalog rows. Wire layout verified
// against gophertunnel v1.43.0 packet.LevelSoundEvent Marshal
// (protocol 766 pool): varuint sound-type, vec3 position,
// varint32 extra-data, string entity-type, bool baby-mob,
// bool disable-relative-volume. Sound-type ids below are the
// iota indices of that same table (counted, not guessed).
// ---------------------------------------------------------------------------

pub mod sound_event {
    pub const DEATH: u32 = 14;
    pub const HURT: u32 = 17;
    pub const BOW: u32 = 21;
    pub const SPLASH: u32 = 26;
    pub const SWIM: u32 = 29;
    pub const DRINK: u32 = 30;
    pub const EAT: u32 = 31;
    pub const SHEAR: u32 = 45;
    pub const MILK: u32 = 46;
    pub const EXPLODE: u32 = 48;
    pub const FUSE: u32 = 51;
    pub const LAUNCH: u32 = 56;
    pub const LEVEL_UP: u32 = 62;
    pub const CHEST_OPEN: u32 = 67;
    pub const CHEST_CLOSED: u32 = 68;
    pub const SHULKER_BOX_OPEN: u32 = 69;
    pub const ENDER_CHEST_OPEN: u32 = 71;
    pub const POP: u32 = 79;
    pub const NOTE: u32 = 81;
    pub const PISTON_IN: u32 = 83;
    pub const PISTON_OUT: u32 = 84;
    pub const BURP: u32 = 89;
    pub const BUCKET_FILL_WATER: u32 = 90;
    pub const BUCKET_EMPTY_WATER: u32 = 92;
    pub const GUARDIAN_CURSE: u32 = 115;
    pub const TELEPORT: u32 = 118;
    pub const POTION_BREWED: u32 = 128;
    pub const ANVIL_USE: u32 = 175;
    pub const CROSSBOW_LOADING_START: u32 = 245;
    pub const CROSSBOW_LOADING_MIDDLE: u32 = 246;
    pub const CROSSBOW_LOADING_END: u32 = 247;
    pub const CROSSBOW_SHOOT: u32 = 248;
    pub const SHIELD_BLOCK: u32 = 255;
    pub const GRINDSTONE_USE: u32 = 257;
    pub const BELL: u32 = 258;
    pub const BARREL_OPEN: u32 = 270;
    pub const BARREL_CLOSE: u32 = 271;
    pub const SMITHING_TABLE_USE: u32 = 280;
    pub const FURNACE_USE: u32 = 283;
    pub const USE_SPYGLASS: u32 = 345;
    pub const STOP_USING_SPYGLASS: u32 = 346;
    pub const BLOCK_CLICK: u32 = 363;
    pub const BLOCK_CLICK_FAIL: u32 = 364;
    pub const DRINK_MILK: u32 = 432;
    pub const SONIC_BOOM: u32 = 436;
    pub const RECORD_PLAYING: u32 = 441;
    pub const ENCHANTING_TABLE_USE: u32 = 442;
    pub const PRESSURE_PLATE_CLICK_ON: u32 = 449;
    pub const BUTTON_CLICK_OFF: u32 = 450;
    pub const BUTTON_CLICK_ON: u32 = 451;
    pub const DOOR_OPEN: u32 = 452;
    pub const DOOR_CLOSE: u32 = 453;
    pub const TRAPDOOR_OPEN: u32 = 454;
    pub const FENCE_GATE_OPEN: u32 = 456;
    pub const BRUSH: u32 = 462;
}

/// LevelSoundEvent 0x7B. Prefer this over PlaySound where a
/// sound-event id exists: the client picks pitch/variant and
/// positional volume itself (double-play rule: never send both
/// for the same action).
pub fn level_sound_event_packet(
    sound_type: u32, pos: (f32, f32, f32), extra_data: i32,
    entity_type: &str, baby: bool,
) -> Vec<u8> {
    let mut w = Vec::new();
    put_varuint(&mut w, packet::LEVEL_SOUND_EVENT);
    put_varuint(&mut w, sound_type as u64);
    put_vec3(&mut w, pos);
    put_varint(&mut w, extra_data as i64);
    put_varuint(&mut w, entity_type.len() as u64);
    w.extend_from_slice(entity_type.as_bytes());
    w.push(baby as u8);
    w.push(0); // relative volume on
    w
}

/// One packet the integrator must send, with its audience.
/// `plan_cues` returns these so a call site is:
/// `for cue in animations::plan_cues(trigger, runtime, pos) {
///      broadcast(cue.packet, cue.audience) }`
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AnimCue {
    pub packet: Vec<u8>,
    pub audience: Audience,
    /// Catalog row this cue serves (traceability in logs/tests).
    pub catalog: &'static str,
}

/// One-shot triggers for the catalog rows that were Missing/
/// Partial at wave-2 audit. Pose rows stay PoseState flags —
/// they are state, not cues, and must not be resent per tick.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CueTrigger {
    Crit { magic: bool },
    PlayerHurt,
    PlayerDeath,
    RespawnAppear,
    ArrowShake,
    ShieldBlocked,
    ShieldDisabled,
    WakeUp,
    SwimStart,
    LeverClick { on: bool },
    NoteBlock { pitch: i64, block_below: &'static str },
    Jukebox { disc_data: i64 },
    DispenserFire,
    XpOrbPickup,
    LevelUp,
    Bonemeal,
    ElderGuardianCurse,
    GolemFlower { offer: bool },
    SquidInk,
    SilverfishSpawn,
    DragonDeath,
    WolfShake { stop: bool },
    FishingBubble,
    FishingTease,
    FishingBite,
    DeathSmoke,
    TotemPop,
    CrossbowCharged,
    MilkDrink,
    EatTick,
    DrinkTick,
    Burp,
}

/// Build every packet for one trigger. `runtime_id` is the
/// acting entity (0 for pure block/level cues), `pos` its
/// position (block centre for block cues). Empty only if a
/// trigger needs state the planner cannot know — none today.
pub fn plan_cues(
    trigger: CueTrigger, runtime_id: i64, pos: (f32, f32, f32),
) -> Vec<AnimCue> {
    use Audience::*;
    let cue = |packet: Vec<u8>, audience, catalog| AnimCue {
        packet, audience, catalog,
    };
    let actor = |event: u8, audience, catalog| {
        cue(actor_event_packet(runtime_id, event, 0),
            audience, catalog)
    };
    let level = |event: i64, data: i64, audience, catalog| {
        cue(level_event_packet(event, pos, data), audience, catalog)
    };
    let sound = |id: u32, catalog| {
        cue(level_sound_event_packet(id, pos, 0, "", false),
            Nearby, catalog)
    };
    match trigger {
        CueTrigger::Crit { magic } => vec![cue(
            animate_packet(runtime_id,
                if magic { animate_action::MAGIC_CRITICAL_HIT }
                else { animate_action::CRITICAL_HIT }, 0.0),
            SeersAndSelf,
            if magic { "magic critical hit" }
            else { "critical hit" })],
        CueTrigger::PlayerHurt =>
            vec![actor(actor_event::HURT, SeersAndSelf,
                       "player hurt flash")],
        CueTrigger::PlayerDeath =>
            vec![actor(actor_event::DEATH, SeersAndSelf,
                       "player death")],
        CueTrigger::RespawnAppear =>
            vec![actor(actor_event::RESPAWN, SeersAndSelf,
                       "respawn appear")],
        CueTrigger::ArrowShake =>
            vec![actor(actor_event::ARROW_SHAKE, SeersAndSelf,
                       "arrow shake in mob")],
        CueTrigger::ShieldBlocked => vec![
            actor(actor_event::HURT_WITHOUT_DAMAGE, SeersAndSelf,
                  "shield blocks hit"),
            sound(sound_event::SHIELD_BLOCK, "shield blocks hit"),
        ],
        // Flag clear is PoseState; the cue is the break sound
        // (no LevelSoundEvent id for shield break in 766 table).
        CueTrigger::ShieldDisabled => vec![cue(
            play_sound_packet(sound::SHIELD_BREAK, pos, 1.0, 1.0),
            Nearby, "shield disabled (axe)")],
        CueTrigger::WakeUp => vec![cue(
            animate_packet(runtime_id,
                animate_action::STOP_SLEEP, 0.0),
            SeersAndSelf, "wake up")],
        CueTrigger::SwimStart =>
            vec![actor(actor_event::START_SWIM, SeersAndSelf,
                       "swim pose")],
        CueTrigger::LeverClick { on } => vec![
            level(if on { level_event::SOUND_CLICK }
                  else { level_event::SOUND_CLICK_FAIL },
                  0, Nearby, "lever/button/plate click"),
            sound(sound_event::BLOCK_CLICK,
                  "lever/button/plate click"),
        ],
        CueTrigger::NoteBlock { pitch, block_below } => vec![
            cue(block_event_packet(
                    (pos.0.floor() as i32, pos.1.floor() as i32,
                     pos.2.floor() as i32),
                    block_event::NOTE_BLOCK_PLAY, 0),
                Nearby, "note block"),
            cue(play_sound_packet(
                    note_instrument(block_below), pos, 3.0,
                    note_pitch(pitch)),
                Nearby, "note block"),
        ],
        CueTrigger::Jukebox { disc_data } => vec![level(
            level_event::SOUND_PLAY_RECORDING, disc_data, Nearby,
            "jukebox disc")],
        CueTrigger::DispenserFire => vec![
            level(level_event::SOUND_LAUNCH, 0, Nearby,
                  "dispenser/dropper fire"),
            level(level_event::PARTICLES_SHOOT, 0, Nearby,
                  "dispenser/dropper fire"),
        ],
        CueTrigger::XpOrbPickup => vec![level(
            level_event::SOUND_XP_ORB_PICKUP, 0, SelfOnly,
            "XP orb pickup")],
        CueTrigger::LevelUp => vec![
            actor(actor_event::PLAYER_ADD_XP_LEVELS,
                  SeersAndSelf, "level up"),
            sound(sound_event::LEVEL_UP, "level up"),
        ],
        CueTrigger::Bonemeal => vec![level(
            level_event::PARTICLE_CROP_GROWTH, 0, Nearby,
            "bonemeal sparkle")],
        CueTrigger::ElderGuardianCurse => vec![
            actor(actor_event::ELDER_GUARDIAN_CURSE, SelfOnly,
                  "elder guardian curse ghost"),
            sound(sound_event::GUARDIAN_CURSE,
                  "elder guardian curse ghost"),
        ],
        CueTrigger::GolemFlower { offer } => vec![actor(
            if offer { actor_event::IRON_GOLEM_OFFER_FLOWER }
            else { actor_event::IRON_GOLEM_WITHDRAW_FLOWER },
            SeersAndSelf, "iron golem flower offer")],
        CueTrigger::SquidInk =>
            vec![actor(actor_event::SQUID_INK_CLOUD,
                       SeersAndSelf, "squid ink cloud")],
        CueTrigger::SilverfishSpawn =>
            vec![actor(actor_event::SILVERFISH_SPAWN,
                       SeersAndSelf, "silverfish spawn wiggle")],
        CueTrigger::DragonDeath =>
            vec![actor(actor_event::ENDER_DRAGON_DEATH, Nearby,
                       "ender dragon death sequence")],
        CueTrigger::WolfShake { stop } => vec![actor(
            if stop { actor_event::SHAKE_WETNESS_STOP }
            else { actor_event::SHAKE_WET },
            SeersAndSelf, "wolf shake water")],
        CueTrigger::FishingBubble =>
            vec![actor(actor_event::FISH_HOOK_BUBBLE,
                       SeersAndSelf, "fishing bobber bubbles")],
        CueTrigger::FishingTease =>
            vec![actor(actor_event::FISH_HOOK_TEASE,
                       SeersAndSelf, "fishing bobber bubbles")],
        CueTrigger::FishingBite =>
            vec![actor(actor_event::FISH_HOOK_HOOK,
                       SeersAndSelf, "fishing bobber bubbles")],
        CueTrigger::DeathSmoke =>
            vec![actor(actor_event::DEATH_SMOKE_CLOUD,
                       SeersAndSelf, "mob death fall-over")],
        CueTrigger::TotemPop => vec![
            actor(actor_event::CONSUME_TOTEM, SeersAndSelf,
                  "totem of undying pop"),
            level(level_event::SOUND_TOTEM_USED, 0, Nearby,
                  "totem of undying pop"),
        ],
        CueTrigger::CrossbowCharged => vec![
            actor(actor_event::CHARGED_ITEM, SeersAndSelf,
                  "crossbow charge"),
            sound(sound_event::CROSSBOW_LOADING_END,
                  "crossbow charge"),
        ],
        CueTrigger::MilkDrink => vec![
            actor(actor_event::DRINK_MILK, SeersAndSelf,
                  "drink potion/milk/honey"),
            sound(sound_event::DRINK_MILK,
                  "drink potion/milk/honey"),
        ],
        CueTrigger::EatTick =>
            vec![sound(sound_event::EAT, "eat food")],
        CueTrigger::DrinkTick =>
            vec![sound(sound_event::DRINK,
                       "drink potion/milk/honey")],
        CueTrigger::Burp =>
            vec![sound(sound_event::BURP, "complete using item")],
    }
}

/// Crossbow loading sound for a draw-stage transition
/// (0→1 start, 1→2 middle, 2→3 end+CHARGED_ITEM cue).
/// None when the stage did not change — call every tick with
/// (prev, now) and send only on Some, never per tick.
pub fn crossbow_stage_sound(
    prev_stage: u8, now_stage: u8,
) -> Option<u32> {
    if now_stage <= prev_stage {
        return None;
    }
    Some(match now_stage {
        1 => sound_event::CROSSBOW_LOADING_START,
        2 => sound_event::CROSSBOW_LOADING_MIDDLE,
        _ => sound_event::CROSSBOW_LOADING_END,
    })
}

/// Note-block instrument sound by the block *below* the note
/// block (shared Bedrock/Java table). PlaySound form is used
/// because the LevelSoundEvent NOTE extra-data packing is not
/// verified for 766 — do not invent it.
pub fn note_instrument(block_below: &str) -> &'static str {
    match block_below {
        "minecraft:gold_block" => "note.bell",
        "minecraft:clay" => "note.flute",
        "minecraft:packed_ice" => "note.chime",
        "minecraft:bone_block" => "note.xylophone",
        "minecraft:iron_block" => "note.iron_xylophone",
        "minecraft:soul_sand" => "note.cow_bell",
        "minecraft:pumpkin" => "note.didgeridoo",
        "minecraft:emerald_block" => "note.bit",
        "minecraft:hay_block" => "note.banjo",
        "minecraft:glowstone" => "note.pling",
        b if b.contains("wool") => "note.guitar",
        b if b.ends_with("_log") || b.ends_with("_planks")
            || b.ends_with("_wood") => "note.bassattack",
        b if b.contains("sand") || b.contains("gravel") =>
            "note.snare",
        b if b.contains("glass") => "note.hat",
        b if b.contains("stone") || b.contains("cobble")
            || b.contains("netherrack") || b.contains("obsidian")
            || b.contains("quartz") || b.contains("brick") =>
            "note.bd",
        _ => "note.harp",
    }
}

/// Note pitch 0..=24 (F#3..F#5) to playback pitch multiplier.
pub fn note_pitch(pitch: i64) -> f32 {
    2f32.powf((pitch.clamp(0, 24) - 12) as f32 / 12.0)
}

/// PlaySound 0x56 (byte-identical to packets::play_sound_packet:
/// string name, SoundPos = block-pos of pos*8, lef32 volume,
/// lef32 pitch). Here so cue planning stays self-contained.
pub fn play_sound_packet(
    name: &str, pos: (f32, f32, f32), volume: f32, pitch: f32,
) -> Vec<u8> {
    let mut w = Vec::new();
    put_varuint(&mut w, packet::PLAY_SOUND);
    put_varuint(&mut w, name.len() as u64);
    w.extend_from_slice(name.as_bytes());
    put_block_pos(&mut w, ((pos.0 * 8.0) as i32,
                           (pos.1 * 8.0) as i32,
                           (pos.2 * 8.0) as i32));
    w.extend_from_slice(&volume.to_le_bytes());
    w.extend_from_slice(&pitch.to_le_bytes());
    w
}

/// StopSound 0x57: string name, bool stop-all, bool false
/// (packets::stop_sound_packet shape; plugin world.stop_sound).
pub fn stop_sound_packet(name: &str, stop_all: bool) -> Vec<u8> {
    let mut w = Vec::new();
    put_varuint(&mut w, packet::STOP_SOUND);
    put_varuint(&mut w, name.len() as u64);
    w.extend_from_slice(name.as_bytes());
    w.push(stop_all as u8);
    w.push(0);
    w
}

// ---------------------------------------------------------------------------
// The catalog
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mechanism {
    /// Animate packet one-shot.
    Animate,
    /// ActorEvent packet one-shot.
    ActorEvent,
    /// LevelEvent packet (particles / sounds / cracking).
    LevelEvent,
    /// BlockEvent packet (lid / bell / piston).
    BlockEvent,
    /// Metadata flag pose, held while state is true.
    PoseFlag,
    /// UpdateBlock state change; client animates the transition.
    BlockState,
    /// Dedicated packet (TakeItemActor, CompletedUsingItem, …).
    DedicatedPacket,
    /// Client derives it from movement/equipment already synced.
    ClientDerived,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Audience {
    /// Everyone who sees the actor, actor included.
    SeersAndSelf,
    /// Everyone who sees the actor except the actor (predicted).
    SeersNotSelf,
    /// Only the acting player (local HUD/animation end).
    SelfOnly,
    /// Everyone in the dimension near the position.
    Nearby,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    /// Already wired in velors (audited 2026-12-15).
    Wired,
    /// Partly wired; the note says what is missing.
    Partial,
    /// Not sent at all today.
    Missing,
    /// No server work needed beyond existing sync.
    ClientDriven,
}

#[derive(Clone, Copy, Debug)]
pub struct AnimSpec {
    pub name: &'static str,
    pub trigger: &'static str,
    pub mechanism: Mechanism,
    pub packet_id: u64,
    /// Event/action/flag id within the packet (see modules above).
    pub event_id: i64,
    pub duration_ticks: u64,
    pub audience: Audience,
    pub sound_hook: &'static str,
    pub particle_hook: &'static str,
    pub status: Status,
    pub note: &'static str,
}

const fn spec(
    name: &'static str,
    trigger: &'static str,
    mechanism: Mechanism,
    packet_id: u64,
    event_id: i64,
    duration_ticks: u64,
    audience: Audience,
    sound_hook: &'static str,
    particle_hook: &'static str,
    status: Status,
    note: &'static str,
) -> AnimSpec {
    AnimSpec {
        name,
        trigger,
        mechanism,
        packet_id,
        event_id,
        duration_ticks,
        audience,
        sound_hook,
        particle_hook,
        status,
        note,
    }
}

use Audience::*;
use Mechanism::*;
use Status::*;

/// Every vanilla Bedrock animation/event a survival server must
/// drive, with its wire mechanism and velors status at audit time.
pub const CATALOG: &[AnimSpec] = &[
    // ---- held-item use (the big missing family) ----
    spec("eat food", "use-item with food held", ActorEvent, packet::ACTOR_EVENT,
        actor_event::EATING_ITEM as i64, duration::EAT, SeersAndSelf,
        sound::EAT, "item crumbs (client)", Partial,
        "57 sent in use_item_air, but USING_ITEM flag, eat sound loop and CompletedUsingItem missing: pose invisible to others, local anim may not end cleanly"),
    spec("drink potion/milk/honey", "use-item with drink held", ActorEvent,
        packet::ACTOR_EVENT, actor_event::EATING_ITEM as i64, duration::DRINK,
        SeersAndSelf, sound::DRINK, "", Partial,
        "same as eat; milk also ActorEvent 78 on completion"),
    spec("using-item pose", "any held-use start/stop", PoseFlag,
        packet::SET_ACTOR_DATA, flag::USING_ITEM as i64, 0, SeersAndSelf,
        "", "", Partial,
        "flag 4 + meta key 25 wired wave1 (packets entity_metadata_bytes + player sync_state + broadcast_pose); spyglass/horn/brush triggers still missing, phone unverified"),
    spec("complete using item", "eat/drink finishes or interrupted",
        DedicatedPacket, packet::COMPLETED_USING_ITEM, 0, 0, SelfOnly,
        sound::BURP, "", Wired,
        "0x8E in packets.rs, sent on eat/drink finish+interrupt wave1; phone unverified"),
    spec("bow draw", "use-item bow, hold", PoseFlag, packet::SET_ACTOR_DATA,
        flag::USING_ITEM as i64, duration::BOW_FULL_DRAW, SeersAndSelf,
        "", "", Partial,
        "USING_ITEM flag wired wave1; draw-stage sounds n/a, phone unverified"),
    spec("bow shoot", "release bow", DedicatedPacket, packet::ADD_ACTOR, 0, 0,
        Nearby, sound::BOW_SHOOT, "", Partial,
        "arrow spawns; bow sound never played"),
    spec("crossbow charge", "use-item crossbow, hold", PoseFlag,
        packet::SET_ACTOR_DATA, flag::USING_ITEM as i64,
        duration::CROSSBOW_CHARGE, SeersAndSelf,
        sound::CROSSBOW_LOADING_START, "", Partial,
        "USING_ITEM wired; loading sounds + CHARGED_ITEM cue ready in plan_cues/crossbow_stage_sound (wave2-C), hook pending"),
    spec("crossbow loaded hold", "charge complete, still holding", PoseFlag,
        packet::SET_ACTOR_DATA, flag::USING_ITEM as i64, 0, SeersAndSelf,
        sound::CROSSBOW_LOADING_END, "", Partial,
        "flag held while bow_draw_tick set; verify loaded-arrow model on phone"),
    spec("shield raise/block", "use-item shield (main or offhand)", PoseFlag,
        packet::SET_ACTOR_DATA, flag::BLOCKING as i64, 0, SeersAndSelf,
        "", "", Partial,
        "BLOCKING 72 + USING_ITEM wired wave1; phone unverified"),
    spec("shield blocks hit", "blocked attack", ActorEvent, packet::ACTOR_EVENT,
        actor_event::HURT_WITHOUT_DAMAGE as i64, 0, SeersAndSelf,
        sound::SHIELD_BLOCK, "", Partial,
        "ActorEvent 81 + item.shield.block wired wave1 (damage path); plan_cues ShieldBlocked adds LevelSoundEvent form"),
    spec("shield disabled (axe)", "axe hit on raised shield", PoseFlag,
        packet::SET_ACTOR_DATA, flag::BLOCKING as i64, duration::SHIELD_DISABLE,
        SeersAndSelf, sound::SHIELD_BREAK, "", Partial,
        "100t disable tracked; flag clear + break sound missing"),
    spec("trident charge/throw", "use-item trident", PoseFlag,
        packet::SET_ACTOR_DATA, flag::USING_ITEM as i64,
        duration::TRIDENT_MIN_CHARGE, SeersAndSelf, sound::TRIDENT_THROW, "",
        Partial, "throw works; charge pose + sound missing"),
    spec("riptide spin", "riptide trident in water/rain", PoseFlag,
        packet::SET_ACTOR_DATA, flag::SPIN_ATTACK as i64, 20, SeersAndSelf,
        sound::TRIDENT_RIPTIDE, particle::SPLASH, Missing,
        "dash motion sent; spin flag 56 in PoseState, server trigger hook pending"),
    spec("spyglass", "use-item spyglass", PoseFlag, packet::SET_ACTOR_DATA,
        flag::USING_ITEM as i64, 0, SeersAndSelf, sound::SPYGLASS_USE, "",
        Missing, "no use handling at all"),
    spec("goat horn", "use-item goat horn", PoseFlag, packet::SET_ACTOR_DATA,
        flag::USING_ITEM as i64, 0, Nearby, sound::GOAT_HORN, "", Partial,
        "currently sends a chat text instead of the horn sound"),
    spec("brush", "use-item brush on block/mob", PoseFlag,
        packet::SET_ACTOR_DATA, flag::USING_ITEM as i64, 0, SeersAndSelf,
        sound::BRUSH, "", Missing, "armadillo brush works, no pose/sound"),
    // ---- combat / arm ----
    spec("swing arm (attack/mine/place/interact)", "left/right click action",
        Animate, packet::ANIMATE, animate_action::SWING_ARM, duration::SWING,
        SeersNotSelf, "", "", Wired,
        "swing_arm broadcasts to others; also remove the bogus ActorEvent 0 emitted by entities::player_attack_mob"),
    spec("critical hit", "falling melee hit", Animate, packet::ANIMATE,
        animate_action::CRITICAL_HIT, 0, SeersAndSelf, "",
        particle::CRITICAL_HIT, Partial,
        "particle emitted by entities; Animate 4 never sent"),
    spec("magic critical hit", "enchanted-weapon crit", Animate,
        packet::ANIMATE, animate_action::MAGIC_CRITICAL_HIT, 0, SeersAndSelf,
        "", particle::MAGIC_CRITICAL, Missing, "Animate 5 never sent"),
    spec("mob melee swing", "mob attacks player/mob", ActorEvent,
        packet::ACTOR_EVENT, actor_event::ARM_SWING as i64, duration::SWING,
        SeersAndSelf, "", "", Partial,
        "verify every mob attack path emits ActorEvent 4; player swing is Animate 1, mob swing is ActorEvent 4 — do not mix"),
    spec("player hurt flash", "player takes damage", ActorEvent,
        packet::ACTOR_EVENT, actor_event::HURT as i64, duration::HURT_FLASH,
        SeersAndSelf, "", "", Missing,
        "damage_player_from syncs health to self only; other players never see the red flash"),
    spec("mob hurt flash", "mob takes damage", ActorEvent, packet::ACTOR_EVENT,
        actor_event::HURT as i64, duration::HURT_FLASH, SeersAndSelf, "", "",
        Wired, "MobHurt -> ActorEvent 2 + attributes, exactly once"),
    spec("mob death fall-over", "mob health reaches 0", ActorEvent,
        packet::ACTOR_EVENT, actor_event::DEATH as i64, duration::DEATH_CORPSE,
        SeersAndSelf, "", "", Wired,
        "ActorEvent 3 + 20t corpse before RemoveActor; add DEATH_SMOKE_CLOUD(61) at removal"),
    spec("player death", "player health reaches 0", DedicatedPacket,
        packet::RESPAWN, 0, 0, SeersAndSelf, "", "", Partial,
        "ActorEvent 3 broadcast wave1; respawn-appear cue pending"),
    spec("arrow shake in mob", "arrow sticks in mob", ActorEvent,
        packet::ACTOR_EVENT, actor_event::ARROW_SHAKE as i64, 0, SeersAndSelf,
        "", "", Missing, "ActorEvent 39 never sent"),
    spec("knockback motion", "hit with knockback", DedicatedPacket,
        packet::SET_ACTOR_MOTION, 0, 0, SeersAndSelf, "", "", Wired,
        "motion packet sent for players and mobs"),
    // ---- block breaking / placing / interacting ----
    spec("block crack overlay", "start/continue mining", LevelEvent,
        packet::LEVEL_EVENT, level_event::START_BLOCK_CRACKING, 0, Nearby,
        "", "", Wired, "3600 start / 3602 speed / 3601 stop all broadcast"),
    spec("block punch chips", "mining, every 5t", LevelEvent,
        packet::LEVEL_EVENT, level_event::PARTICLES_CRACK_BLOCK, 0, Nearby,
        "block hit sound (client)", "", Wired,
        "2014 with runtime|face<<24 packing + swing every 5t"),
    spec("block destroy burst", "block broken", LevelEvent, packet::LEVEL_EVENT,
        level_event::PARTICLES_DESTROY_BLOCK, 0, Nearby,
        "block break sound (client)", "", Wired, "2001 data=runtime id"),
    spec("block place", "place block", BlockState, packet::UPDATE_BLOCK, 0, 0,
        Nearby, "block place sound (client)", "", Partial,
        "UpdateBlock + swing sent; place sound relies on client prediction — verify other players hear it, else PlaySound"),
    spec("door/trapdoor/gate toggle", "use or redstone", BlockState,
        packet::UPDATE_BLOCK, 0, 0, Nearby, sound::DOOR_OPEN, "", Partial,
        "state syncs (priority flag); open/close sound not broadcast"),
    spec("lever/button/plate click", "use/step", LevelEvent, packet::LEVEL_EVENT,
        level_event::SOUND_CLICK, 0, Nearby, "", "", Partial,
        "button random.click PlaySound exists; LevelEvent/LevelSoundEvent cue ready plan_cues LeverClick, lever/plate hook pending"),
    spec("note block", "use or redstone", BlockEvent, packet::BLOCK_EVENT,
        block_event::NOTE_BLOCK_PLAY, 0, Nearby, sound::NOTE,
        particle::NOTE, Partial, "redstone note_click exists; BlockEvent+instrument cue ready plan_cues NoteBlock (wave2-C), hook pending"),
    spec("jukebox disc", "insert disc", LevelEvent, packet::LEVEL_EVENT,
        level_event::SOUND_PLAY_RECORDING, 0, Nearby, "", particle::NOTE,
        Missing, "LevelEvent 1006 data=disc never sent"),
    spec("dispenser/dropper fire", "redstone pulse", LevelEvent,
        packet::LEVEL_EVENT, level_event::SOUND_LAUNCH, 0, Nearby, "",
        "smoke 2000", Partial, "items spawn; launch click + smoke missing"),
    // ---- block entities ----
    spec("chest lid open/close", "open/close chest window", BlockEvent,
        packet::BLOCK_EVENT, block_event::CONTAINER_VIEWERS, 0, Nearby,
        sound::CHEST_OPEN, "", Wired,
        "BlockEvent viewer count + sound + 20t heartbeat + double-chest halves wired wave1; phone unverified"),
    spec("ender chest lid", "open/close ender chest", BlockEvent,
        packet::BLOCK_EVENT, block_event::CONTAINER_VIEWERS, 0, Nearby,
        sound::ENDER_CHEST_OPEN, particle::PORTAL, Wired, "same broadcast_container_lid path wave1; phone unverified"),
    spec("trapped chest lid", "open/close trapped chest", BlockEvent,
        packet::BLOCK_EVENT, block_event::CONTAINER_VIEWERS, 0, Nearby,
        sound::CHEST_OPEN, "", Wired, "same path + redstone viewer signal wave1; phone unverified"),
    spec("shulker box lid", "open/close shulker box", BlockEvent,
        packet::BLOCK_EVENT, block_event::CONTAINER_VIEWERS, 0, Nearby,
        sound::SHULKER_BOX_OPEN, "", Wired, "same BlockEvent type 1 path wave1; phone unverified"),
    spec("barrel open/close", "open/close barrel", DedicatedPacket,
        packet::PLAY_SOUND, 0, 0, Nearby, sound::BARREL_OPEN, "", Missing,
        "barrel lid is block-state driven; at minimum broadcast open/close sound"),
    spec("bell ring swing", "hit/use bell or raid", BlockEvent,
        packet::BLOCK_EVENT, block_event::BELL_RING, duration::BELL_SWING,
        Nearby, sound::BELL_HIT, "", Partial,
        "BlockEvent + block.bell.hit on hand-use wave1; direction always 0, raid ring pending"),
    spec("piston extend/retract", "redstone power change", BlockEvent,
        packet::BLOCK_EVENT, block_event::PISTON_EXTEND, duration::PISTON_MOVE,
        Nearby, sound::PISTON_EXTEND, "", Missing,
        "blocks teleport via UpdateBlock; no piston BE/head animation or sound"),
    spec("furnace/brewing progress", "container open", DedicatedPacket,
        0x33, 0, 0, SelfOnly, "", "", Wired,
        "ContainerSetData progress bars already synced"),
    spec("enchanting table book", "player near table", ClientDerived, 0, 0, 0,
        Nearby, "", particle::ENCHANT, ClientDriven,
        "client animates from block + glyph particles if sent"),
    spec("beacon beam", "beacon active", BlockState, packet::UPDATE_BLOCK, 0, 0,
        Nearby, "", "", ClientDriven, "client renders beam from BE data"),
    spec("conduit activation", "conduit powered", BlockState,
        packet::UPDATE_BLOCK, 0, 0, Nearby, "", particle::BUBBLE, Partial,
        "verify BE/state sync reaches client"),
    // ---- TNT / explosions / fire ----
    spec("TNT prime + flash + pulse", "ignite TNT block", PoseFlag,
        packet::SET_ACTOR_DATA, flag::IGNITED as i64, duration::TNT_FUSE,
        Nearby, sound::FUSE, particle::SMOKE, Partial,
        "primed-TNT actor wired wave1 (prime_tnt_entity + tick_primed_tnt); fuse hiss/chain fuse verify on phone"),
    spec("TNT minecart prime", "ignite TNT minecart", ActorEvent,
        packet::ACTOR_EVENT, actor_event::MINECART_TNT_PRIME_FUSE as i64,
        duration::TNT_FUSE, Nearby, sound::FUSE, "", Missing, ""),
    spec("creeper swell/flash", "creeper fuse", PoseFlag,
        packet::SET_ACTOR_DATA, flag::IGNITED as i64, duration::CREEPER_SWELL,
        Nearby, sound::FUSE, "", Partial,
        "swell metadata keys 19-21 + ActorEvent 32; verify both sync"),
    spec("explosion burst", "TNT/creeper/bed explosion", LevelEvent,
        packet::LEVEL_EVENT, level_event::PARTICLES_EXPLOSION, 0, Nearby,
        sound::EXPLODE, particle::EXPLOSION, Partial,
        "verify explosion path broadcasts particles+sound, not only block updates"),
    spec("on-fire flames", "entity burning", PoseFlag, packet::SET_ACTOR_DATA,
        flag::ON_FIRE as i64, 0, SeersAndSelf, "", "", Partial,
        "player ON_FIRE flag wired wave1; mob flag verify"),
    spec("firework launch/blast", "use firework / dispenser", ActorEvent,
        packet::ACTOR_EVENT, actor_event::FIREWORK_PARTICLES as i64, 0, Nearby,
        sound::FIREWORK_LAUNCH, "", Partial, "rocket entity spawns; blast particles/sound verify"),
    // ---- totem / sleep / swim / glide / movement poses ----
    spec("totem of undying pop", "lethal damage with totem", ActorEvent,
        packet::ACTOR_EVENT, actor_event::CONSUME_TOTEM as i64,
        duration::TOTEM_ANIM, SeersAndSelf, sound::TOTEM, particle::TOTEM,
        Partial,
        "ActorEvent 65 + LevelEvent 1052 wave1; verify seers (not only self) on phone"),
    spec("sleep pose", "enter bed at night", PoseFlag, packet::SET_ACTOR_DATA,
        flag::SLEEPING as i64, duration::SLEEP_FADE, SeersAndSelf, "", "",
        Partial,
        "SLEEPING 76 + BED_POSITION key 28 wired wave1; phone unverified"),
    spec("wake up", "leave bed / damage / morning", Animate, packet::ANIMATE,
        animate_action::STOP_SLEEP, 0, SeersAndSelf, "", "", Missing,
        "Animate 3 cue ready plan_cues WakeUp; wake hook pending"),
    spec("swim pose", "sprint-swim in water", PoseFlag, packet::SET_ACTOR_DATA,
        flag::SWIMMING as i64, 0, SeersAndSelf, sound::SWIM,
        particle::BUBBLE, Partial,
        "SWIMMING 57 metadata wired wave1; ActorEvent 70 sent in auth path; phone unverified"),
    spec("crawl pose", "crawl in 1-block gap", PoseFlag, packet::SET_ACTOR_DATA,
        flag::CRAWLING as i64, 0, SeersAndSelf, "", "", Partial,
        "CRAWLING 114 metadata wired wave1; auth trigger verify on phone"),
    spec("elytra glide pose", "jump airborne with elytra", PoseFlag,
        packet::SET_ACTOR_DATA, flag::GLIDING as i64, 0, SeersAndSelf, "", "",
        Partial,
        "GLIDING 32 metadata wired wave1; phone unverified"),
    spec("sneak pose", "sneak input", PoseFlag, packet::SET_ACTOR_DATA,
        flag::SNEAKING as i64, 0, SeersAndSelf, "", "", Wired,
        "flag 1 synced on auth-input change"),
    spec("sprint pose/FOV", "sprint input", PoseFlag, packet::SET_ACTOR_DATA,
        flag::SPRINTING as i64, 0, SeersAndSelf, "", "", Wired,
        "flag 3 + movement attribute synced"),
    spec("riding pose", "mount boat/horse/minecart", DedicatedPacket,
        packet::SET_ACTOR_LINK, 0, 0, SeersAndSelf, "", "", Partial,
        "link sent; RIDING flag 2 + seat position verify for other viewers"),
    spec("boat rowing", "row boat", Animate, packet::ANIMATE,
        animate_action::ROW_RIGHT, 0, SeersNotSelf, "", "", Partial,
        "animate builder supports 128/129+float; verify auth-input rowing is relayed"),
    spec("jump", "mob/player jumps", ActorEvent, packet::ACTOR_EVENT,
        actor_event::JUMP as i64, 0, SeersAndSelf, "", "", ClientDriven,
        "movement sync covers players; mobs may need ActorEvent 1"),
    // ---- fishing ----
    spec("fishing cast", "use rod (cast)", Animate, packet::ANIMATE,
        animate_action::SWING_ARM, duration::SWING, SeersNotSelf,
        sound::FISHING_CAST, "", Partial,
        "hook spawns; cast swing/sound verify"),
    spec("fishing bobber bubbles", "fish approaches hook", ActorEvent,
        packet::ACTOR_EVENT, actor_event::FISH_HOOK_BUBBLE as i64, 0,
        SeersAndSelf, "", particle::BUBBLE, Missing,
        "ActorEvents 11-14 never sent; bite is invisible until reel"),
    spec("fishing reel/catch", "use rod (reel)", DedicatedPacket,
        packet::REMOVE_ACTOR, 0, 0, Nearby, sound::FISHING_REEL,
        particle::SPLASH, Partial, "loot flies; splash/sound missing"),
    // ---- items / XP / misc one-shots ----
    spec("item pickup fly-to-player", "walk over item", DedicatedPacket,
        packet::TAKE_ITEM_ACTOR, 0, duration::ITEM_PICKUP_FLY, SeersAndSelf,
        sound::POP, "", Partial, "verify TakeItemActor sent before RemoveActor"),
    spec("XP orb pickup", "orb reaches player", LevelEvent, packet::LEVEL_EVENT,
        level_event::SOUND_XP_ORB_PICKUP, 0, SelfOnly, "", "", Missing,
        "LevelEvent 1051"),
    spec("level up", "XP level increases", ActorEvent, packet::ACTOR_EVENT,
        actor_event::PLAYER_ADD_XP_LEVELS as i64, 0, SeersAndSelf,
        sound::LEVEL_UP, "", Missing, "ActorEvent 34"),
    spec("respawn appear", "respawn completes", ActorEvent, packet::ACTOR_EVENT,
        actor_event::RESPAWN as i64, 0, SeersAndSelf, "", "", Missing,
        "ActorEvent 18 to seers"),
    spec("teleport particles", "ender pearl / chorus / enderman", LevelEvent,
        packet::LEVEL_EVENT, level_event::PARTICLES_TELEPORT, 0, Nearby,
        sound::TELEPORT, particle::TELEPORT, Partial,
        "2013 + sound at both ends; verify pearl/chorus paths"),
    spec("potion splash burst", "splash potion lands", LevelEvent,
        packet::LEVEL_EVENT, level_event::PARTICLES_POTION_SPLASH, 0, Nearby,
        "", "", Partial, "2002 data=potion aux; verify"),
    spec("bonemeal sparkle", "bonemeal success", LevelEvent, packet::LEVEL_EVENT,
        level_event::PARTICLE_CROP_GROWTH, 0, Nearby, "", "", Missing,
        "LevelEvent 2005"),
    spec("tame hearts/smoke", "tame attempt", ActorEvent, packet::ACTOR_EVENT,
        actor_event::TAME_SUCCESS as i64, 0, SeersAndSelf, "",
        particle::HEART, Partial, "6 fail / 7 success; verify interact path"),
    spec("breed love hearts", "feed two animals", ActorEvent,
        packet::ACTOR_EVENT, actor_event::IN_LOVE_PARTICLES as i64, 0,
        SeersAndSelf, "", particle::HEART, Partial,
        "IN_LOVE flag 7 in mob metadata; particles verify"),
    spec("sheep graze", "sheep eats grass", ActorEvent, packet::ACTOR_EVENT,
        actor_event::EAT_GRASS as i64, 40, SeersAndSelf, "", "", Partial,
        "ActorEvent 10; verify graze goal emits it"),
    spec("wolf shake water", "wet wolf shakes", ActorEvent, packet::ACTOR_EVENT,
        actor_event::SHAKE_WET as i64, 0, SeersAndSelf, "", particle::SPLASH,
        Missing, "ActorEvent 8 / 79 stop"),
    spec("villager angry/happy/trade", "hit/feed/trade villager", ActorEvent,
        packet::ACTOR_EVENT, actor_event::VILLAGER_ANGRY as i64, 0,
        SeersAndSelf, "", particle::ANGRY_VILLAGER, Partial,
        "22 angry / 23 happy / 62 complete-trade"),
    spec("witch drink/throw potion", "witch AI", ActorEvent,
        packet::ACTOR_EVENT, actor_event::WITCH_DRINK_POTION as i64, 0,
        SeersAndSelf, "", "", Partial, "29 drink / 30 throw"),
    spec("guardian beam/attack", "guardian targets", ActorEvent,
        packet::ACTOR_EVENT, actor_event::GUARDIAN_ATTACK as i64, 0,
        SeersAndSelf, "", "", Partial,
        "28 + TARGET_EID meta key 37 (already in mob metadata)"),
    spec("elder guardian curse ghost", "elder guardian pulse", ActorEvent,
        packet::ACTOR_EVENT, actor_event::ELDER_GUARDIAN_CURSE as i64, 0,
        SelfOnly, "", "", Missing, "ActorEvent 35"),
    spec("iron golem flower offer", "golem near villager", ActorEvent,
        packet::ACTOR_EVENT, actor_event::IRON_GOLEM_OFFER_FLOWER as i64, 0,
        SeersAndSelf, "", "", Missing, "19 offer / 20 withdraw"),
    spec("squid ink cloud", "squid hurt", ActorEvent, packet::ACTOR_EVENT,
        actor_event::SQUID_INK_CLOUD as i64, 0, SeersAndSelf, "", "",
        Missing, "ActorEvent 15"),
    spec("silverfish spawn wiggle", "silverfish exits block", ActorEvent,
        packet::ACTOR_EVENT, actor_event::SILVERFISH_SPAWN as i64, 0,
        SeersAndSelf, "", "", Missing, "ActorEvent 27"),
    spec("ender dragon death sequence", "dragon killed", ActorEvent,
        packet::ACTOR_EVENT, actor_event::ENDER_DRAGON_DEATH as i64, 200,
        Nearby, "", particle::EXPLOSION, Missing,
        "37 + beams/explosions over ~10s"),
    spec("wither spawn charge", "wither summoned", PoseFlag,
        packet::SET_ACTOR_DATA, flag::CHARGED as i64, 220, Nearby, "", "",
        Partial, "invulnerable-ticks meta key 48 + scale growth"),
    spec("warden sonic boom", "warden ranged attack", PoseFlag,
        packet::SET_ACTOR_DATA, flag::SONIC_BOOM as i64, 0, Nearby, "",
        particle::SONIC_BOOM, Missing, "SONIC_BOOM flag in PoseState (wave2-C) + sound_event SONIC_BOOM; warden AI hook pending"),
    spec("piglin admire gold", "piglin picks up gold", PoseFlag,
        packet::SET_ACTOR_DATA, flag::ADMIRING as i64, 0, SeersAndSelf, "",
        "", Missing, "ADMIRING flag in PoseState (wave2-C); piglin AI hook pending"),
    spec("armor equip/swap", "equip armor by use/inventory", DedicatedPacket,
        packet::MOB_ARMOR_EQUIPMENT, 0, 0, SeersAndSelf, "", "", Partial,
        "equipment sync exists; verify seers get it on every change, incl. offhand shield/totem"),
    spec("held item change", "hotbar scroll", DedicatedPacket,
        packet::MOB_EQUIPMENT, 0, 0, SeersNotSelf, "", "", Partial,
        "verify MobEquipment broadcast on slot change or others see stale item in hand"),
    spec("emote", "emote wheel", DedicatedPacket, packet::EMOTE, 0, 0,
        SeersAndSelf, "", "", Missing, "packet 0x8A not handled; low priority"),
];

pub fn catalog_lookup(name: &str) -> Option<&'static AnimSpec> {
    CATALOG.iter().find(|s| s.name == name)
}

pub fn count_by_status(status: Status) -> usize {
    CATALOG.iter().filter(|s| s.status == status).count()
}

pub fn missing() -> impl Iterator<Item = &'static AnimSpec> {
    CATALOG.iter().filter(|s| s.status == Status::Missing)
}

// ---------------------------------------------------------------------------
// Exact integrator wiring list (server.rs / packets.rs / player.rs /
// entities.rs call sites, audited 2026-12-15). Order = priority.
// ---------------------------------------------------------------------------

pub const INTEGRATOR_WIRING: &[&str] = &[
    "0. lib.rs: add `pub mod animations;` (only lib change). packets.rs: add PK_LEVEL_SOUND_EVENT=0x7B and PK_COMPLETED_USING_ITEM=0x8E + completed_using_item_packet (move builder from here, keep one copy); verify LevelSoundEvent 766 layout in gophertunnel before building it — PlaySound names in animations::sound are the safe interim.",
    "1. POSE FLAGS (biggest win): packets::entity_metadata_bytes must take the player's PoseState (using_item = eating.is_some()||bow_draw_tick.is_some()||blocking||spyglass/horn; blocking; sleeping; gliding; swimming; on_fire=fire_ticks>0; riding) and emit flag::USING_ITEM(4), GLIDING(32), SWIMMING(57), ON_FIRE(0), RIDING(2) in key 0 and BLOCKING(72)/SLEEPING(76)/CRAWLING(114) in the extended word (key 92, bit flag-64), plus meta key 25 USING_ITEM byte and key 28 BED_POSITION while sleeping. Cache last-sent FlagSet per player; broadcast SetActorData to seers+self ONLY on change (FlagSet::changed_from). Same in AddPlayer so late joiners see the pose.",
    "2. EAT/DRINK: server::use_item_air food+potion arms — after setting player.eating, broadcast ActorEvent 57 (already) AND pose-flag update (step 1); play random.eat/random.drink loop or LevelSoundEvent eat/drink while eating. server::complete_eating + release_item interrupt path: clear flag, send CompletedUsingItem(held item network id, use-method) to self, random.burp on finish, ActorEvent 78 for milk.",
    "3. BOW/CROSSBOW: use_item_air bow/crossbow arm sets bow_draw_tick — also pose-flag update; crossbow loading sounds at draw_stage transitions, ActorEvent 74 CHARGED_ITEM + crossbow.loading.end at full charge; release_item: clear flag, random.bow / crossbow.shoot sound at shooter. Loaded crossbow keeps USING_ITEM until fired or slot changed.",
    "4. SHIELD: player::set_blocking/clear_blocking must trigger pose-flag broadcast (BLOCKING 72 + USING_ITEM); damage_player_from blocked branch: item.shield.block sound + ActorEvent 81 to seers; axe-disable branch in player_attack_mob: clear flag + item.shield.break.",
    "5. PLAYER HURT/DEATH: damage_player_from dealt>0 branch: broadcast ActorEvent 2 (hurt) to seers+self with health attributes; kill_player: ActorEvent 3 to seers before respawn flow; handle_respawn: ActorEvent 18 to seers. Totem branch: broadcast ActorEvent 65 to seers (today self only) + LevelEvent 1052.",
    "6. CRIT: player_attack_mob (PvP) and entities::player_attack_mob crit branch: Animate 4 (or 5 if weapon enchanted) on the attacker to seers+self; delete the bogus ActorEvent{event:0} in entities::player_attack_mob (server::swing_arm already covers swing).",
    "7. CONTAINER LIDS: do_open_container / forget_open_container / close_current_window: BlockEvent type 1 data=viewer-count at container pos (both halves of a double chest) for chest/trapped/ender/shulker kinds + open/close sound; resend every 20t while viewers>0 (tick loop over open_containers). packets::chest_lid_event_packet exists but is never called — extend it to viewer count (container_lid_packet here).",
    "8. TNT: server::prime_tnt must spawn a primed-TNT actor (entities tick_primed_tnt already ticks fuse/flash/scale/smoke) instead of only pending_explosions; broadcast LevelEvent 1005 fuse hiss at ignite; keep IGNITED flag + FUSE_LENGTH(55) + SCALE(38) metadata synced (MobMetadataDirty cadence already in tick_primed_tnt). Chain-primed fuse 10..=29.",
    "9. SLEEP/SWIM/GLIDE/CRAWL: begin_sleep/wake_up + damage wake: SLEEPING flag + BED_POSITION, Animate 3 on wake. Auth-input handler: read START/STOP_SWIMMING(29/30), START/STOP_GLIDING(32/33), START/STOP_CRAWLING(40/41) into player state and pose-broadcast on change; ActorEvent 70 on swim start. Elytra jump path sets gliding — pose-broadcast there and on landing.",
    "10. BELL/PISTON/NOTE/JUKEBOX/LEVER: try_hand_block bell arm (add if absent): BlockEvent type1 data=hit direction + block.bell.hit. Redstone piston move: BlockEvent 0/1 data=facing + tile.piston.out/in + piston BE data so head animates. Note block: BlockEvent 0/0 + note sound by instrument/pitch + note particle. Jukebox insert: LevelEvent 1006 data=disc. Lever/button/plate: LevelEvent 1000 click (1001 fail). Door/trapdoor/gate toggles: broadcast door open/close sound with the UpdateBlock.",
    "11. FISHING: cast: swing + sound; hook tick: ActorEvent 11 bubble / 14 tease as fish approaches, 13 on bite; reel: splash particle + sound. Hook entity needs the approach/bite timing state if absent.",
    "12. MOB ONE-SHOTS: audit entities attack paths emit ActorEvent 4 arm-swing on melee; death removal emits 61 death-smoke; tame 6/7, love 26, graze 10, villager 22/23/62, witch 29/30, guardian 28, elder curse 35, golem flower 19/20, squid ink 15, silverfish 27, dragon death 37, arrow shake 39, creeper prime 32 + swell keys 19-21. Server apply_entity_event already forwards ActorEvent generically — most are entities.rs emit-site additions only.",
    "13. ITEM/XP: pickup path sends TakeItemActor(0x11) before RemoveActor + random.pop; XP orb collect LevelEvent 1051; level-up ActorEvent 34 + random.levelup. Hotbar/equip changes broadcast MobEquipment/MobArmorEquipment to seers (verify offhand).",
    "14. BLOCK PLACE SOUND: verify non-placing players hear placement; if not, PlaySound block-place sound at pos to nearby (excluding placer who predicted it). Same check for break sound beyond 2001 particles.",
    "15. Do NOT double-play: where ActorEvent/LevelEvent already makes the client play the sound (hurt, death, fuse 1005, totem 1052, crack chips), do not add PlaySound on top. Pose flags are state, not events — resend on change only, never per tick (except TNT fuse metadata cadence and chest-lid 20t heartbeat).",
    "16. Phone test checklist for EXBY (two clients if possible, else mob/container checks): eat+drink pose & burp, bow draw stages, crossbow charge+loaded, shield raise/block/disable, sleep pose+wake, swim/glide poses, chest/shulker lid + sound, bell swing, piston head, TNT flash+pulse+hiss, totem pop seen by other, player hurt flash seen by other, crit stars, fishing bubbles.",
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn animate_actions_match_pmmp() {
        assert_eq!(animate_action::SWING_ARM, 1);
        assert_eq!(animate_action::STOP_SLEEP, 3);
        assert_eq!(animate_action::CRITICAL_HIT, 4);
        assert_eq!(animate_action::MAGIC_CRITICAL_HIT, 5);
        assert_eq!(animate_action::ROW_RIGHT, 128);
        assert_eq!(animate_action::ROW_LEFT, 129);
        assert!(!animate_action::needs_rowing_float(1));
        assert!(animate_action::needs_rowing_float(128));
    }

    #[test]
    fn actor_event_ids_match_pmmp() {
        assert_eq!(actor_event::HURT, 2);
        assert_eq!(actor_event::DEATH, 3);
        assert_eq!(actor_event::ARM_SWING, 4);
        assert_eq!(actor_event::EAT_GRASS, 10);
        assert_eq!(actor_event::EATING_ITEM, 57);
        assert_eq!(actor_event::CONSUME_TOTEM, 65);
        assert_eq!(actor_event::START_SWIM, 70);
        assert_eq!(actor_event::CHARGED_ITEM, 74);
        assert_eq!(actor_event::DRINK_MILK, 78);
    }

    #[test]
    fn flag_numbering_is_pmmp_not_old_wiki() {
        assert_eq!(flag::USING_ITEM, 4);
        assert_eq!(flag::GLIDING, 32);
        assert_eq!(flag::SWIMMING, 57); // old wiki says 56
        assert_eq!(flag::BLOCKING, 72); // old wiki says 71
        assert_eq!(flag::SLEEPING, 76); // old wiki says 75
        assert_eq!(flag::SHEARED, 31);
        assert_eq!(flag::BREATHING, 35);
        assert_eq!(flag::HAS_COLLISION, 48);
        assert_eq!(flag::AFFECTED_BY_GRAVITY, 49);
    }

    #[test]
    fn flagset_extended_word() {
        let mut f = FlagSet::default();
        f.set(flag::USING_ITEM, true);
        f.set(flag::BLOCKING, true);
        f.set(flag::SLEEPING, true);
        assert!(f.has(flag::USING_ITEM));
        assert!(f.has(flag::BLOCKING));
        assert!(f.has(flag::SLEEPING));
        assert_eq!(f.main, 1 << 4);
        assert_eq!(f.extended, (1 << 8) | (1 << 12)); // 72-64, 76-64
        f.set(flag::BLOCKING, false);
        assert!(!f.has(flag::BLOCKING));
        assert!(f.changed_from(&FlagSet::default()));
    }

    #[test]
    fn pose_state_eating_blocking_sleeping() {
        let mut p = PoseState::living();
        p.using_item = true;
        p.blocking = true;
        let f = p.flags();
        assert!(f.has(flag::USING_ITEM));
        assert!(f.has(flag::BLOCKING));
        assert!(f.has(flag::CAN_SHOW_NAMETAG));
        assert!(f.has(flag::BREATHING));
        assert!(!f.has(flag::SLEEPING));
        p.sleeping = true;
        p.gliding = true;
        p.swimming = true;
        let f = p.flags();
        assert!(f.has(flag::SLEEPING));
        assert!(f.has(flag::GLIDING));
        assert!(f.has(flag::SWIMMING));
    }

    #[test]
    fn timing_helpers() {
        assert_eq!(crossbow_charge_ticks(0), 25);
        assert_eq!(crossbow_charge_ticks(3), 10);
        assert!(bow_power(0) == 0.0);
        assert!((bow_power(20) - 1.0).abs() < 1e-9);
        assert!(bow_power(10) > 0.4 && bow_power(10) < 0.6);
        assert_eq!(draw_stage(0, 25), 0);
        assert_eq!(draw_stage(25, 25), 3);
        assert!(!shield_ready(4));
        assert!(shield_ready(5));
        assert_eq!(crack_stage(0.0), 0);
        assert_eq!(crack_stage(0.55), 5);
        assert_eq!(crack_stage(1.0), 9);
        assert_eq!(crack_speed_data(0.0), 0);
        assert!(use_completed(100, 108));
        assert!(!use_completed(99, 108));
    }

    #[test]
    fn punch_data_packing() {
        assert_eq!(punch_block_data(123, 1), 123 | (1 << 24));
        // Top-byte face with high bit set wraps to negative i32.
        assert!(punch_block_data(0, 0x80) < 0);
    }

    #[test]
    fn tnt_flash_and_scale() {
        assert!(tnt_flash_white(0));
        assert_eq!(tnt_anim_scale(80), 1.0);
        assert!(tnt_anim_scale(0) > 1.2);
        // Flash phase flips over the fuse.
        let phases: Vec<bool> = (0..80).map(tnt_flash_white).collect();
        assert!(phases.iter().any(|&b| b));
        assert!(phases.iter().any(|&b| !b));
    }

    #[test]
    fn packet_builders_wire_shape() {
        // Swing: id 0x2C, varint 1 -> zigzag 2, runtime 42, no float.
        assert_eq!(animate_packet(42, 1, 0.0), vec![0x2C, 2, 42]);
        // Rowing carries the float.
        let row = animate_packet(42, 128, 0.5);
        assert_eq!(row.len(), 8); // id + action varint(2B) + runtime + float
        assert_eq!(&row[row.len() - 4..], &0.5f32.to_le_bytes());
        // ActorEvent hurt: id 0x1B, runtime, event 2, data 0.
        assert_eq!(actor_event_packet(7, 2, 0), vec![0x1B, 7, 2, 0]);
        // Chest lid open: id 0x1A, pos (1,64,-2), type 1, viewers 1.
        assert_eq!(
            container_lid_packet((1, 64, -2), 1),
            vec![0x1A, 2, 64, 3, 2, 2]
        );
        assert_eq!(
            container_lid_packet((1, 64, -2), 0),
            vec![0x1A, 2, 64, 3, 2, 0]
        );
        // CompletedUsingItem: 0x8E as varuint (142 -> 0x8E 0x01),
        // lei16 id, lei32 method.
        let c = completed_using_item_packet(0x1234, 1);
        assert_eq!(c, vec![0x8E, 0x01, 0x34, 0x12, 1, 0, 0, 0]);
        // LevelEvent crack start at origin.
        let l = level_event_packet(level_event::START_BLOCK_CRACKING, (0.0, 0.0, 0.0), 0);
        assert_eq!(l[0], 0x19);
        assert_eq!(l.len(), 1 + 2 + 12 + 1);
    }

    #[test]
    fn use_kind_classification() {
        assert_eq!(use_kind_for_item("minecraft:bow"), UseKind::BowDraw);
        assert_eq!(use_kind_for_item("minecraft:shield"), UseKind::ShieldBlock);
        assert_eq!(use_kind_for_item("minecraft:potion"), UseKind::Drink);
        assert_eq!(use_kind_for_item("minecraft:stone"), UseKind::None);
        assert_eq!(UseKind::Eat.start_actor_event(), Some(57));
        assert_eq!(UseKind::BowDraw.start_actor_event(), None);
        assert!(UseKind::ShieldBlock.needs_using_item_flag());
    }

    #[test]
    fn catalog_is_complete_and_consistent() {
        assert!(CATALOG.len() >= 70, "catalog too small: {}", CATALOG.len());
        for name in [
            "eat food", "bow draw", "crossbow charge", "shield raise/block",
            "swing arm (attack/mine/place/interact)", "block crack overlay",
            "mob hurt flash", "mob death fall-over", "chest lid open/close",
            "shulker box lid", "bell ring swing", "piston extend/retract",
            "TNT prime + flash + pulse", "totem of undying pop",
            "sleep pose", "swim pose", "elytra glide pose",
            "fishing bobber bubbles",
        ] {
            assert!(catalog_lookup(name).is_some(), "missing catalog entry {name}");
        }
        // No duplicate names.
        let mut names: Vec<&str> = CATALOG.iter().map(|s| s.name).collect();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), CATALOG.len());
        // The audit must show real gaps, not everything wired.
        assert!(count_by_status(Status::Missing) >= 20);
        assert!(count_by_status(Status::Wired) >= 5);
        assert_eq!(missing().count(), count_by_status(Status::Missing));
        assert!(INTEGRATOR_WIRING.len() >= 12);
    }
    #[test]
    fn wave2_level_sound_event_wire_shape() {
        // 0x7B varuint, sound EAT=31, vec3, extra 0,
        // entity-type "" (len 0), baby 0, relative-volume 0.
        let pkt = level_sound_event_packet(
            sound_event::EAT, (1.0, 64.0, -2.0), 0, "", false);
        assert_eq!(pkt[0], 0x7B);
        assert_eq!(pkt[1], 31);
        assert_eq!(pkt.len(), 1 + 1 + 12 + 1 + 1 + 1 + 1);
        assert_eq!(&pkt[pkt.len() - 3..], &[0, 0, 0]);
        // Ids counted from gophertunnel iota table.
        assert_eq!(sound_event::DRINK, 30);
        assert_eq!(sound_event::CHEST_OPEN, 67);
        assert_eq!(sound_event::SHIELD_BLOCK, 255);
        assert_eq!(sound_event::BELL, 258);
        assert_eq!(sound_event::DOOR_OPEN, 452);
        // PlaySound/StopSound shapes match packets.rs.
        let s = play_sound_packet("note.harp", (0.0, 64.0, 0.0),
                                  3.0, 1.0);
        assert_eq!(s[0], 0x56);
        assert_eq!(stop_sound_packet("", true),
                   vec![0x57, 0, 1, 0]);
    }

    #[test]
    fn wave2_cue_planner_covers_missing_rows() {
        // Every cue names a real catalog row; audiences sane.
        for trigger in [
            CueTrigger::Crit { magic: false },
            CueTrigger::Crit { magic: true },
            CueTrigger::PlayerHurt, CueTrigger::PlayerDeath,
            CueTrigger::RespawnAppear, CueTrigger::ArrowShake,
            CueTrigger::ShieldBlocked,
            CueTrigger::ShieldDisabled, CueTrigger::WakeUp,
            CueTrigger::SwimStart,
            CueTrigger::LeverClick { on: true },
            CueTrigger::NoteBlock { pitch: 12,
                block_below: "minecraft:gold_block" },
            CueTrigger::Jukebox { disc_data: 1 },
            CueTrigger::DispenserFire, CueTrigger::XpOrbPickup,
            CueTrigger::LevelUp, CueTrigger::Bonemeal,
            CueTrigger::ElderGuardianCurse,
            CueTrigger::GolemFlower { offer: true },
            CueTrigger::SquidInk, CueTrigger::SilverfishSpawn,
            CueTrigger::DragonDeath,
            CueTrigger::WolfShake { stop: false },
            CueTrigger::FishingBubble, CueTrigger::FishingTease,
            CueTrigger::FishingBite, CueTrigger::DeathSmoke,
            CueTrigger::TotemPop, CueTrigger::CrossbowCharged,
            CueTrigger::MilkDrink, CueTrigger::EatTick,
            CueTrigger::DrinkTick, CueTrigger::Burp,
        ] {
            let cues = plan_cues(trigger, 42, (0.5, 64.0, 0.5));
            assert!(!cues.is_empty(), "{:?}", trigger);
            for cue in &cues {
                assert!(catalog_lookup(cue.catalog).is_some(),
                    "{:?} -> unknown row {}", trigger,
                    cue.catalog);
                assert!(!cue.packet.is_empty());
            }
        }
        // XP pickup is self-only; crit goes to seers+self.
        assert_eq!(plan_cues(CueTrigger::XpOrbPickup, 1,
                             (0.0, 0.0, 0.0))[0].audience,
                   Audience::SelfOnly);
        // Crossbow stage sounds fire on transition only.
        assert_eq!(crossbow_stage_sound(0, 0), None);
        assert_eq!(crossbow_stage_sound(2, 1), None);
        assert_eq!(crossbow_stage_sound(0, 1),
                   Some(sound_event::CROSSBOW_LOADING_START));
        assert_eq!(crossbow_stage_sound(2, 3),
                   Some(sound_event::CROSSBOW_LOADING_END));
        // Note instrument + pitch curve.
        assert_eq!(note_instrument("minecraft:gold_block"),
                   "note.bell");
        assert_eq!(note_instrument("minecraft:oak_log"),
                   "note.bassattack");
        assert_eq!(note_instrument("minecraft:air"), "note.harp");
        assert!((note_pitch(12) - 1.0).abs() < 1e-6);
        assert!((note_pitch(24) - 2.0).abs() < 1e-6);
        assert!((note_pitch(0) - 0.5).abs() < 1e-6);
    }

    #[test]
    fn wave2_mob_pose_flags_extended_word() {
        let mut p = PoseState::living();
        p.admiring = true;
        p.sonic_boom = true;
        p.celebrating = true;
        let f = p.flags();
        assert!(f.has(flag::ADMIRING));
        assert!(f.has(flag::SONIC_BOOM));
        assert!(f.has(flag::CELEBRATING));
        assert_eq!(f.extended,
                   (1 << (94 - 64)) | (1 << (107 - 64))
                   | (1 << (93 - 64)));
    }

}
