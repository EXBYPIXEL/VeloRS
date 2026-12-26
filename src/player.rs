//! Per-session player state (Python `Session` game fields) plus the
//! server-side movement physics (`physics_step`).
//!
//! BH checklist §8 (BH130-BH139) + BH196 abilities: eat/
//! exhaustion/sprint/vitals/air run gameplay's plans (see
//! `tick_survival`), fall/shield on vendored velors-world,
//! vehicle rider rules on velors-gameplay boats/minecarts, and
//! abilities + collision/step physics on velors-core
//! (`game_mode::GameMode`, `geometry::resolve_step_movement`).
//! Bedrock boundary kept where values differ (regen cadence, fall
//! ceil, partial-block collision shapes). Live server physics
//! uses the props-carrying seam below (`BlockStateProps` +
//! `StateAwareBlockAccess` + `*_with_props` /
//! `*_state_aware` entry points): `World` implements the trait
//! in server.rs by decoding runtime ids, and the server calls
//! `physics_step_state_aware` / `on_ground_at_state_aware` /
//! `aabb_collides_at_state_aware`. The name-only entry points
//! remain for callers without decoded state; their defaults
//! are guesses, not verified state. Tier-A fence/wall/
//! bars-pane connection predicates + wall state now feed
//! neighbour-aware arm boxes on the in-file collision callers
//! (`physics_step_impl` shape collection and
//! `aabb_collides_query`); arm/post numbers are still Tier-B
//! unverified (`cached-collision.nbt` missing, phone test
//! owed) -- and the UpdateAbilities layer shape). Wave 5
//! hardened the state-aware seam (namespaced/case-variant
//! prop keys, strict integer state, pose-height probes,
//! non-finite/oversized query + physics guards) and wrote
//! the cached-collision Phase 2 acceptance contract down
//! as code (`cached_collision_phase2`); the gate itself
//! remains NOT satisfied and no Tier-B number moved.
//! Survival audit (cont.): air/suffocation/contact probes
//! are pose-aware (`pose_eye_height` + AABB body cells, not
//! standing eye / feet+1), powder-snow freeze caps at the
//! vanilla 140 fully-frozen threshold, and non-finite
//! positions / over-range effect amplifiers can no longer
//! poison fall, exhaustion or instant-effect state. Queued
//! landing damage (`last_fall_damage`) is now dropped on
//! every path that invalidates it (gamemode switch, dead /
//! unspawned / creative / non-finite survival tick, mount /
//! glide / slow-fall sample) instead of landing stale after
//! respawn or a return to survival; the turtle-helmet grant
//! and head-in-water tracking run in creative/spectator too,
//! and the strict skin pre-check rejects unnamed humanoid
//! geometry suffixes. Survival audit (cont. 2): hidden effects
//! tick down and expire like Velors's `status_effect`
//! `tick_down` (they used to promote at full duration), -1 is
//! an infinite duration in the merge, periodic effect cadence
//! keys off remaining duration (Velors `tick_server`), body
//! contact probes sample every AABB column (not just the feet
//! column), any leather armor piece / being on fire stops
//! powder-snow freezing (as mob environmental tick already
//! did), and turtle-helmet / wither-rose grants go through
//! the effect merge instead of overwriting a stronger effect.
//! Survival audit (cont. 3): non-damaging effects (regeneration,
//! saturation, levitation, hunger) tick in creative like vanilla
//! instead of being cut with the damaging ones (poison/wither/
//! fatal-poison stay damage-gated, levitation never fights
//! spectator noclip), fall-reset contact samples every AABB
//! column like contact damage already did, dead/spectator/riding
//! gates cover shield raise, bed entry and critical hits, a
//! hidden-only effect can be removed, and corrupt amplifier /
//! efficiency / hurt-frame / knockback values can no longer
//! overflow or propagate NaN into survival state. Survival
//! audit (cont. 4): finite positions outside the 30M world
//! bound physics/aabb already enforce no longer saturate
//! survival cell casts (void damage still fires below the
//! world), restored air/sleep/insomnia/env-cooldown counters
//! cannot overflow their tick arithmetic, sleeping gates
//! eating/shield/critical/sprint like the other use gates,
//! and a hidden-only Absorption removal drops its hearts.
//! Survival audit (cont. 5): a bubble column at the eye
//! refills air instead of draining it, heal never lowers
//! over-max health or returns a negative amount, an expired
//! (0 / corrupt < -1) restored effect no longer counts as
//! active for gates / ignite / wire sync and cannot block a
//! fresh application behind its stronger amplifier, entering
//! bed drops glide/swim/crawl poses, a successful shield
//! raise ends eating/bow-draw (one use at a time, both
//! directions), a gamemode switch across the hunger-drain
//! boundary drops the exhaustion distance anchor, and a
//! non-finite elytra crash speed is corrupt, not lethal.
//! Survival audit (cont. 6): sleeping is an exclusive pose
//! for its whole duration, not only at bed entry -- auth
//! pose flags / direct item-use writes during sleep no
//! longer broadcast swim/glide/crawl/eat/bow/shield beside
//! the sleeping flag, complete under the covers, or
//! resurrect on waking (wire mask in `sync_state`, state
//! cleared by the sleeping tick and by `wake_up`).
//! Survival audit (cont. 7): the remaining sleeping leaks
//! around that pose -- the live eat-start gate
//! (`can_eat_difficulty`, which server.rs checks before a
//! direct `eating = Some(..)` write that bypasses
//! `start_eating`) and eat completion (`apply_eat_plan` /
//! `take_eating_if_due`) now refuse in bed, the attack /
//! interact / use-item gates refuse a sleeper like the
//! shield/eat/sprint/crit gates already did, entering or
//! re-setting state in bed drops any block-break in
//! progress and the sneak flag (mining kept progressing
//! from under the covers), `sync_state` no longer
//! broadcasts sprint/sneak beside the sleeping flag, and
//! named exhaustion charges do not accrue in bed.
//! Survival audit (cont. 8): the air model and the Bedrock
//! AIR/MAX_AIR metadata share one 300-tick scale
//! (`air_metadata`); the 400 hardcode in packets.rs full
//! metadata was the mismatch, not the model -- packets lane
//! still owes encoding key 7/42 from that seam (and on
//! `air_changed`, not only `full`), so bubbles are not
//! wire-fixed by this file alone. Survival audit (cont. 9):
//! a gamemode switch that stays on the damage-taking side
//! (survival <-> adventure, or re-applying the same mode)
//! no longer eats a fall in progress or its queued landing
//! damage, leaving spectator drops the spectate target, a
//! 0-duration instant effect no longer heals/damages through
//! the removal contract, sea/jack-o'-lantern full cubes
//! suffocate (the `lantern` substring exempted them), an
//! unspawned tick drops the exhaustion anchor and
//! head-in-water flag with the queued fall, and the freeze
//! counter clamps before incrementing like its thaw arm
//! (a restored `i32::MAX` overflowed). Survival audit
//! (cont. 10): combat exhaustion caller surface --
//! `note_attack_landed_amount` / `note_damage_taken_amount`
//! gate the 0.1 charges on finite dealt > 0 (shield-block /
//! i-frame / cancelled hits charge neither side), spawned
//! and attack/damage-eligible state, and report whether
//! exhaustion rose; damage taken charges a sleeper (the hit
//! wakes them) while exertion charges still refuse in bed.
//! Server call sites are still owed: only `note_block_broken`
//! has a production caller today. Survival audit (cont. 11):
//! a sleeper neither falls nor swims -- authoritative-position
//! samples in bed drop fall tracking and any queued landing
//! (entering bed drops both too, so a pre-bed peak cannot
//! queue damage on waking), the swim-distance exhaustion arm
//! refuses in bed like the named exertion charges (the sprint
//! arm already did via `can_sprint`), a stale sleeping flag
//! on a spectator (direct gamemode/sleeping write bypassing
//! `begin_sleep` / `apply_gamemode`) wakes on the tick instead
//! of emitting `SleepReady`, and amount-driven exhaustion
//! does not accrue on a corpse (the Hunger effect itself
//! stays ungated in bed, as cont. 10 left it). Survival
//! audit (cont. 12): the remaining ineligible-state caller
//! surfaces -- jump / block-broken exhaustion, ignite, bed
//! entry and the hurt i-frame filter refuse an unspawned
//! player (combat exhaustion already did), the filter also
//! refuses a corpse and a mode that cannot take the cause
//! without opening a window a later gamemode switch would
//! inherit (void/kill bypass in creative is unchanged, a
//! sleeping victim still filters: the hit wakes them), and
//! flight is a sleep-exclusive pose like swim/glide/crawl:
//! entering bed drops it and a sleeper cannot toggle it on
//! (spectator forced flight is unchanged). Survival audit
//! (cont. 13): worn-enchant magnitudes have exactly one
//! owner per site -- `worn_enchant_factors` in
//! `mining_modifiers` (Aqua Affinity), gameplay's
//! `air_tick_plan` in `tick_survival` (Respiration drain,
//! the same 300/capacity fraction the factors struct
//! exposes) and `worn_movement_speed_plan` in
//! `physics_step_impl` (Swift Sneak / Depth Strider, the
//! same factor helpers); calling the factors struct at
//! the tick/physics sites too would double-count, so it
//! is deliberately not adopted there. The physics site
//! did leak input, though: auth flags / move_vec are
//! written ungated in server.rs, so a corpse, a sleeper
//! or an unspawned player still integrated input
//! direction (sneak pace included) in the prediction
//! step; input is now masked for those states (gravity /
//! friction / existing velocity still integrate, and a
//! stale sleeping spectator keeps descend/sprint-fly
//! input like `sync_state` already allowed). Survival
//! audit (cont. 14): the last raw `inv.armor` reads now
//! go through the same worn-piece guard inventory's
//! `worn_piece` applies everywhere else (present,
//! count > 0, equips into exactly that slot) -- the
//! `view()` snapshot reported a ghost / wrong-slot
//! carved pumpkin, mob head or golden piece as worn to
//! mob AI (enderman/creaking/piglin/visibility), a
//! ghost / wrong-slot / non-armor netherite stack in an
//! armor cell granted knockback resistance, and a ghost
//! / wrong-slot leather piece stopped powder-snow
//! freezing. `entity_ref`'s armor clone stays raw: it
//! is an inventory transfer for commands, not a worn
//! claim. Survival audit (cont. 15): the recorded-hand
//! shield lookup was the same raw-cell leak one hand
//! over -- `shield_slot` compared the main/offhand cell
//! name to `minecraft:shield` with no count guard, so a
//! ghost (count <= 0) shield the inventory lane already
//! treats as an empty hand still read ready in `view()`
//! and blocked attacks, while a bare `shield` stack the
//! inventory lookup resolves was refused here. Both
//! hands now apply inventory's guard (present,
//! count > 0, short name `shield`). Survival audit
//! (cont. 16): an unspawned player is not in the world
//! yet, but the action gates still passed one --
//! attack / interact / use-item / pickup (and through
//! `can_use_item`, eating start and shield raise/ready),
//! the eat gate/completion the live server checks before
//! a direct `eating = Some(..)` write, critical hits,
//! sprint, cart boarding, amount-driven exhaustion and
//! authoritative fall samples all ran pre-spawn, so a
//! packet racing the spawn burst could eat, block, crit
//! or queue landing damage the spawn state never earned.
//! All refuse unspawned now (fall samples also drop any
//! queued landing, like the dead/sleeping arm); heal /
//! effect application stay ungated for restore/command
//! paths that legitimately run before spawn. Survival
//! audit (cont. 17): the vitals surfaces cont. 16 missed
//! -- `can_take_damage`, `heal`, the `eat_food` funnel,
//! instant health/damage and starting flight all refuse
//! unspawned (and dead where they did not), while timed
//! effect grants still store pre-spawn for join restore
//! and sleeping heal / Saturation-effect food keep
//! applying in bed. Survival audit (cont. 18): the
//! vehicle rider/push cluster -- cart boarding, cart
//! push, minecart seat and boat rider-yaw clamp share
//! one spawned/alive/awake/non-spectator gate (a sleeper
//! boarded and shoved carts; seat sync teleported a
//! corpse/sleeper to the cart), corrupt cart/seat/yaw
//! values fail closed instead of returning a NaN push,
//! seat or yaw, and non-finite vehicle-hit damage no
//! longer counts as past-40 (creative/TNT-ignite arms
//! unchanged). The deliberate sleeping exceptions above
//! are preserved; boat boarding still has no player.rs
//! gate for server.rs `mount_vehicle` to adopt. Survival
//! audit (cont. 19): the snapshot/look cluster cont. 14/15
//! left raw -- `view()` reported the raw sprint flag (a
//! corpse/sleeper/unspawned player read sprinting to mob
//! detection and melee crit), a corrupt gamemode id
//! unnormalized (99 read neither spectator nor survival
//! to the `== 0 || == 2` / `!= 3` mob gates, though every
//! other surface clamps it to spectator), and NaN health /
//! velocity / yaw / pitch; `entity_ref()` likewise handed
//! command selectors the raw gamemode, health, hunger, xp,
//! hotbar slot, a negative riding id cast to a huge u64,
//! and non-finite attribute overrides. Both snapshots now
//! report the normalized/sanitized values, a non-finite
//! look is the zero vector instead of NaN velocity through
//! the riptide/elytra callers (the shield arc still fails
//! closed on a corrupt yaw, and `view().shield_ready`
//! masks it so the ravager-bite verdict keeps agreeing),
//! and pitch clamps to the vanilla +-90 every write site
//! already enforces. Position stays raw in both
//! snapshots: a NaN position already fails every distance
//! comparison closed, while sanitizing it to the origin
//! would let mobs/selectors target a phantom there;
//! held item and the raw inventory/armor clone stay
//! factual, as cont. 14 left them. Survival audit
//! (cont. 20): suffocation now agrees with this file's
//! own collision-shape table -- `is_suffocating_block`
//! claimed full opaque cubes only, but its suffix list
//! missed every partial/no-collision family the shape
//! table already models (anvil, hopper, cauldron,
//! composter, enchanting table, campfire, lectern,
//! grindstone, bell, conduit, heads/skulls, candles,
//! flower pots, chests, soul sand/mud/path, portals,
//! plants, ...), and the tick's `is_solid` AND-gate did
//! not save them (the registry marks those solid), so
//! an eye inside one drained air and took suffocation
//! hits. A name the shape table gives partial or empty
//! boxes no longer suffocates; the converse also held:
//! a double slab is the full cube the shape table
//! returns `None` for, but the `_slab` suffix exempted
//! it. Full transparent cubes (glass/ice/leaves) and
//! the full-cube lanterns cont. 9 pinned stay as they
//! were, ahead of the shape derivation (the shape
//! table's `_lantern` arm would otherwise shrink
//! sea/jack-o'-lantern to a hanging lantern). Survival
//! audit (cont. 21): the water-carrier plants join the
//! water set as one cluster -- kelp / kelp_plant /
//! seagrass / tall_seagrass carry source water (the
//! vendored Velors fluid table, see live48
//! `fluid_predicate`), but `is_water_block` knew only
//! water/flowing/bubble-column, so an eye inside kelp
//! or seagrass refilled air instead of draining it
//! (cont. 20 had just stopped those cells suffocating,
//! which made the refill the whole story), the turtle-
//! helmet head-in-water probe and the physics swim
//! medium missed them, and `is_fall_reset_block`'s
//! hand-copied fluid list let a fall into kelp land
//! for full damage. `is_fall_reset_block` now derives
//! its fluid arm from `is_water_block` /
//! `is_lava_block` instead of copying the list, and
//! `short_block` strips embedded `[prop=value]` state
//! the way cont. 20's suffocation base already did, so
//! every identity probe here (fluid, fall landing,
//! contact, climbable, ground factor) reads the block
//! name, not its state text. Waterlogged cells stay
//! invisible to these name-only probes, as live48
//! noted; dry neighbours (sugar cane, lily pad, sea
//! pickle, dried kelp block) are not water, and a
//! bubble column still refills air at the eye
//! (cont. 5) while kelp/seagrass drain it. Survival
//! audit (cont. 22): stateful contact blocks read
//! their embedded state, not only their identity --
//! cont. 21's `short_block` stripping made a doused
//! campfire (`extinguished=1`, the Bedrock state
//! block_tick's light table and containers' lit-only
//! campfire tick already key off; `lit=false` in the
//! Java spelling registry maps onto it) burn and
//! ignite like a lit one, soul campfire included,
//! and a just-planted sweet berry bush
//! (`growth=0` Bedrock / `age=0` Java; vanilla only
//! hurts from age 1 up, once the bush has thorns)
//! hurt like a mature one. Bare names keep the old
//! lit/mature defaults (name-only callers carry no
//! state to contradict them), malformed state does
//! not invent a doused/immature block, and the
//! Bedrock key wins when both spellings ride along.
//! Survival audit (cont. 24): a bubble column now
//! drags the player in `physics_step` -- the medium
//! shaping treated it as plain water, so the idle /
//! prediction step never rose on soul sand or sank
//! on magma (only the client's own movement did),
//! and `bubble_column_vy` had no production caller.
//! Direction reads the decoded `drag_down` state
//! (props, then embedded name state), falling back
//! to the block under the column for name-only
//! callers; the vanilla per-tick step (+0.06/+0.1
//! up, -0.03 down) runs toward the helper's cap,
//! with the surface boost when the cell above the
//! topmost bubble cell is not fluid. Passengers are
//! exempt (boat bubble handling is server.rs's).
//! Survival audit (cont. 25): a closed door's panel is
//! flush to its facing side all four ways -- east- and
//! south-facing doors reused the west/north strip, so
//! they blocked the wrong cell edge and left the real
//! panel edge passable (open-door hinge side stays the
//! documented default); and a corrupt snow
//! `height=i64::MAX` no longer overflows the layers+1
//! before clamping. Survival audit (cont. 26, speed):
//! the survival tick's body/below contact scan folds
//! its fluid/fire/campfire/magma/berry/wither-rose/
//! powder-snow facts in one pass instead of
//! materialising two name vectors and rescanning them
//! per arm every tick; same cells, same arm order.
//! Survival audit (cont. 27): the jump / mined statistics
//! no longer count for a corpse or sleeper -- the stat
//! increment sat before `charge_exhaustion`, whose
//! dead/sleeping exertion gate refused the charge and
//! returned false, so the stat recorded a jump / block
//! break that never happened while the charge said no.
//! Creative and at-cap jumps/mines still count: the stat
//! is gated on eligibility, not on the charge result.
//!
//! A `Player` lives on the dedicated tick thread; its RakNet
//! `Connection` lives in a per-session tokio task. The two talk over
//! bounded flume queues: game packets in, [`Outbound`] batches out.

use crate::commands::EntityRef;
use crate::entities::{BlockAccess, PlayerView};
use crate::inventory::gameplay as gm;
use crate::inventory::{damage_profile, equip_slot, Inventory, SlotRef};
use crate::packets::*;
use std::collections::{HashMap, HashSet, VecDeque};
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Per-session outbound queue byte cap for *bulk* traffic
/// (chunk-stream batches). Gameplay packets are never
/// dropped by this cap; chunk enqueue pauses while the
/// session already holds this many unsent bytes, so a slow
/// client cannot accumulate minutes of stale chunks ahead
/// of chat/movement (the 2026-12-23 lag: chat RTT grew
/// linearly to 57s behind an unbounded queue). Desktop
/// hosts can afford a deeper queue than a phone hosting
/// its own client.
pub const OUTBOUND_BULK_CAP_BYTES: usize =
    if cfg!(target_os = "android") {
        512 * 1024
    } else {
        2 * 1024 * 1024
    };

/// One encoded game packet, shared by reference: a
/// broadcast or a cached LevelChunk handed to N players
/// is one allocation, cloned by refcount only.
pub type SharedPacket = Arc<[u8]>;

/// Messages from the tick thread to a session task.
#[derive(Debug)]
pub enum Outbound {
    /// One Bedrock batch (list of game packets, ids included).
    Batch(Vec<SharedPacket>),
    /// Turn batch compression on/off (after NetworkSettings is sent).
    SetCompression(bool),
    /// Flush everything queued before this, then close the session.
    Close,
}

impl Outbound {
    /// Wire bytes this entry will occupy (batch payload;
    /// control entries are free). Used for the per-session
    /// queued-bytes accounting that backpressures chunk
    /// enqueue: incremented by the producer in
    /// `Player::send_batch`, decremented by the session
    /// task when the batch is actually taken to send.
    pub fn queued_bytes(&self) -> usize {
        match self {
            Outbound::Batch(packets) => {
                packets.iter().map(|p| p.len()).sum()
            }
            _ => 0,
        }
    }
}

/// Login/spawn lifecycle (Python `session.state`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlayerStateKind {
    Raknet,
    Login,
    Packs,
    Spawn,
    Play,
}

pub struct Player {
    pub addr: SocketAddr,
    pub outbound: flume::Sender<Outbound>,
    /// Unsent outbound bytes for this session (producer
    /// increments, session task decrements on actual send).
    /// Shared with the session task; chunk streaming reads
    /// it for backpressure. See OUTBOUND_BULK_CAP_BYTES.
    pub outbound_queued_bytes:
        std::sync::Arc<std::sync::atomic::AtomicUsize>,
    /// Packet-builder view (username/uuid/position/vitals/...).
    pub state: PlayerState,
    /// Authoritative inventory (mirrored into `state` on demand).
    pub inv: Inventory,
    pub phase: PlayerStateKind,
    /// Multi-version session adapter, created lazily at
    /// RequestNetworkSettings once the client protocol is
    /// known (None before that, and for a session that never
    /// gets that far). Native 766 is a unit variant; other
    /// supported versions carry their shared substitute table
    /// (built on that version's first join only). See
    /// `crate::multiprotocol` for what a translated session
    /// does and does not get.
    pub adapter: Option<crate::multiprotocol::SessionAdapter>,
    /// Translated session only: PlayerSpawn has been sent (the
    /// session stays unspawned/uninitialized in world terms, so
    /// no native gameplay packets are broadcast to it).
    pub translated_spawn_sent: bool,
    pub dimension: i32,
    /// Multiworld: name of the world this player is in
    /// (main world's level-name by default; set on join
    /// and by cross-world teleport in server.rs). Chunk
    /// streaming and block read/write route by it.
    pub world: String,
    pub dimension_positions: HashMap<i32, Vec3>,
    pub portal_ticks: i32,
    pub portal_cooldown: i32,
    pub loading_screen_id: u32,
    pub dimension_change_pending: bool,
    pub fall_distance: f32,
    pub last_fall_damage: i32,
    /// Highest feet-Y since leaving the ground (peak-Y fall
    /// tracking; landing damage = peak - landing Y). This is the
    /// authoritative tracker: it is fed by `physics_step`, by
    /// `observe_authoritative_position` (accepted client position)
    /// and by `tick_survival`, so no single packet path can eat a
    /// fall the way the old silent `fall_distance = 0.0` resets did.
    pub fall_peak_y: Option<f32>,
    /// True while airborne for fall purposes (peak is live).
    pub fall_airborne: bool,
    /// Velors ground record (`velors_world::ground_support`):
    /// on-ground / velorstal-collision / onGroundNoBlocks and
    /// the supporting block, updated by every physics step via
    /// `GroundState::set_with_movement`. `state.on_ground`
    /// mirrors it for the Bedrock wire; ground factors and the
    /// fall-landing surface read `supporting_block` back instead
    /// of re-deriving the centre column below the feet.
    pub ground: velors_world::ground_support::GroundState,
    /// Air supply in ticks, 300 max (15 s). Drowning damage at
    /// -20 (2 HP, reset to 0), refill +4/tick while breathing.
    /// The Bedrock AIR (key 7) / MAX_AIR (key 42) metadata is
    /// this same 300 scale, never 400: encode it through
    /// [`Player::air_metadata`], do not rescale or hardcode.
    pub air_ticks: i32,
    /// Fractional air debt so Respiration drains deterministically
    /// at 1/(level+1) per tick instead of a random roll.
    pub air_debt: f32,
    pub head_was_in_water: bool,
    /// Powder-snow freeze ticks (damage from 140, thaw -2/tick).
    pub freeze_ticks: i32,
    /// Hurt i-frames: ticks left + raw amount of the hit that
    /// opened the window (only the excess of a bigger hit lands).
    pub hurt_invuln_ticks: i32,
    pub last_hurt_amount: f64,
    /// Per-cause environment damage cooldowns (lava/cactus/...).
    pub env_cooldowns: HashMap<&'static str, i32>,
    /// Per-player item use cooldowns (ender pearl, chorus fruit,
    /// goat horn, wind charge, shield): the one cooldown owner,
    /// Velors's tracker keyed by Velors group id via
    /// `velors_adapter::BedrockCooldowns`. Ticked once per
    /// `tick_survival`; durations from
    /// `inventory::items::use_cooldown_ticks`.
    pub item_cooldowns: crate::velors_adapter::BedrockCooldowns,
    /// Starvation timer, separate from `regen_timer` (sharing one
    /// timer let a full-health timer carry into an instant starve).
    pub starve_timer: i32,
    pub peaceful_timer: i32,
    // No saturation fast-regen timer: that is the Java model;
    // Bedrock regen is the 80-tick hunger>=18 timer above
    // (`regen_timer`, owned by gameplay's `vitals_timer_plan`).
    // The dead `saturation_regen_timer` field was deleted in
    // the survival adoption audit -- it was written by nobody.
    /// Last position charged for sprint/swim exhaustion distance.
    pub last_exhaustion_pos: Option<Vec3>,
    /// BH managed lane: Soul Speed boots durability distance
    /// accumulator (`SoulSpeedDurabilityTracker`); fed by the
    /// server hook documented on that type, reset by
    /// `note_teleport`.
    pub soul_speed_durability: SoulSpeedDurabilityTracker,
    /// Velors movement-emission distance accumulators
    /// (`velors_world::movement_emission`, sole owner of
    /// step/swim/flap dispatch); fed by server.rs on every
    /// accepted auth-input movement.
    pub movement_emission: velors_world::movement_emission::BedrockMovementTracker,
    /// Weaker-but-longer effects hidden behind a stronger active
    /// one (vanilla merge); promoted when the active one expires.
    pub hidden_effects: HashMap<String, (i32, i64)>,
    /// When the shield was raised (5-tick / 250 ms raise delay).
    pub blocking_since: Option<Instant>,
    /// Which hand holds the raised shield.
    pub blocking_hand: Option<ShieldHand>,
    /// Sleeping state (bed rules in `tick_survival`/helpers).
    pub sleeping: bool,
    pub sleep_ticks: i32,
    pub bed_position: Option<BlockPos>,
    /// Velors player statistics (`velors_gameplay::stats::Stats`),
    /// the sole owner of the custom tick counters -- including
    /// `minecraft:time_since_rest` (phantom insomnia; phantoms may
    /// spawn from 72000 = 3 in-game days), which replaces the old
    /// local `time_since_rest_ticks` duplicate. Fed by
    /// `tick_survival` / death / sleep / jump / block break and
    /// persisted in the player record (server.rs).
    pub stats: velors_gameplay::stats::Stats,
    /// Survival ticks run (effect cadence phase).
    pub vitals_tick: u64,
    pub last_auth_tick: u64,
    pub last_auth_time: Option<Instant>,
    pub force_move_sync: bool,
    pub initialized: bool,
    pub spawned: bool,
    pub chunks_sent: bool,
    pub chunk_queue: VecDeque<(i32, i32)>,
    pub sent_chunks: HashSet<(i32, i32)>,
    pub chunk_radius: i32,
    pub last_chunk_centre: Option<(i32, i32)>,
    pub gamemode_set: bool,
    pub dead: bool,
    pub spawnpoint: Option<Vec3>,
    pub spawnpoint_dimension: i32,
    /// 0 = command/none, 1 = bed, 2 = respawn anchor.
    pub spawnpoint_kind: i32,
    /// effect name -> (amplifier, ticks left)
    pub effects: HashMap<String, (i32, i64)>,
    pub tags: HashSet<String>,
    pub team: Option<String>,
    pub advancements: HashSet<String>,
    pub recipes: HashSet<String>,
    pub attr_modifiers: HashMap<String, String>,
    pub trigger_enabled: HashSet<String>,
    pub last_activity: Instant,
    pub spectating: Option<String>,
    pub riding: Option<i64>,
    /// Boat vehicle (bounds + submerged) the player is riding,
    /// refreshed by server.rs each survival tick; `tick_survival`
    /// trims the fluid interaction box against it via Velors
    /// `fluid_box`. `None` when not riding a boat.
    pub riding_boat: Option<velors_world::fluid_box::BoatVehicle>,
    /// Remaining burn ticks (Fire Aspect / lava / fire block).
    /// Vanilla: 1 damage per 20 ticks while > 0, extinguished by
    /// water, rain, or fire resistance. Ticked in server.rs
    /// `tick_player_fire`; the on-fire metadata flag (bit 0) is
    /// broadcast on transitions.
    pub fire_ticks: i64,
    /// Last vehicle steering input from PlayerAuthInput:
    /// (forward -1..1, strafe -1..1). Boat/minecart physics in
    /// server.rs reads this while `riding` is set.
    pub vehicle_input: (f32, f32),
    /// Enchanting-table seed (vanilla rerolls after each enchant
    /// and when the input item changes); drives the deterministic
    /// option generation in server.rs.
    pub enchant_seed: i64,
    pub display_name: Option<String>,
    // inventory window handshake
    pub current_window_id: Option<u8>,
    pub current_window_type: i32,
    pub pending_close_window_id: Option<u8>,
    pub pending_close_since: u64,
    pub pending_open_inventory: bool,
    pub next_window_id: u8,
    // block breaking
    pub break_target: Option<BlockPos>,
    pub break_face: i64,
    pub break_progress: f64,
    pub break_speed: f64,
    pub break_fx_ticks: i32,
    pub break_block_name: Option<String>,
    pub break_block_runtime: Option<i32>,
    pub last_attacked_block: Option<BlockPos>,
    pub last_use_item: Option<((i64, BlockPos, (i64, i64, i64)), Instant)>,
    // functional items
    pub eating: Option<(String, u64)>,
    /// Shield raised (use-item with shield held/offhand).
    pub blocking: bool,
    pub bow_draw_tick: Option<u64>,
    pub fishing: Option<i64>,
    pub regen_timer: i32,
    // broadcast bookkeeping
    pub last_broadcast_pos: Option<Vec3>,
    pub last_broadcast_rot: Option<(f32, f32)>,
    /// Mob runtime ids this client currently sees (AddActor sent).
    pub seen_mobs: HashSet<i64>,
    /// Position at the last mob-visibility sync; the
    /// per-tick sync is staggered, but a player who moved
    /// far since then syncs immediately.
    pub last_vis_pos: Option<[f64; 3]>,
    /// Absorption hearts pool (golden apple / totem / effect);
    /// damage eats this before health (velors_world::living_damage).
    pub absorption: f64,
    /// Stored entity dimensions (width, height), refreshed only by
    /// Velors's scale-attribute update (`on_attribute_updated`);
    /// pose heights/width derive from this, never the raw override.
    pub dimensions: (f64, f64),
    /// Waypoint transmit tracking state (Velors waypoint manager;
    /// Bedrock 1.21.50 has no locator-bar packet, state only).
    pub waypoint_tracked: bool,
    /// Staggered heavy join packets (black-screen fix, testE):
    /// step 0..4 = AvailableCommands, CreativeContent, PlayerList,
    /// CraftingData; None = all sent / not spawned yet.
    pub join_step: Option<u8>,
    pub join_next_at: Option<Instant>,
    /// 072 dimension-change stagger plan (packets::
    /// DimensionChangeStep): next step, its earliest time, the
    /// ChangeDimension instant (heavy-step spacing anchor) and
    /// the (dimension, position, respawn) target.
    pub dim_step: Option<crate::packets::DimensionChangeStep>,
    pub dim_next_at: Option<Instant>,
    pub dim_started_at: Option<Instant>,
    pub dim_target: Option<(i32, Vec3, bool)>,
    /// Elytra gliding (chest elytra + jump while airborne).
    pub gliding: bool,
    pub swimming: bool,
    pub crawling: bool,
    /// 072-wave2-A: sculk-shrieker warning level (W29), per player.
    pub shrieker_warning: crate::redstone::ShriekerWarning,
    /// 072-wave2-A: recipe-unlock set (W92). `recipes` above stays
    /// for command/selector compat; integrator mirrors unlocks
    /// into it (see PARALLEL_NOTES 072-wave2-A).
    pub recipe_unlocks: crate::crafting::RecipeUnlocks,
    /// Set when the tick thread should drop this session.
    pub drop_reason: Option<String>,
}

/// What `Player::apply_gamemode` cleaned up, so server.rs can send
/// the matching packets (dismount link, container close, metadata).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct GamemodeTransition {
    pub from: i32,
    pub to: i32,
    pub was_riding: bool,
    pub was_sleeping: bool,
    pub was_blocking: bool,
    pub was_eating: bool,
    pub was_burning: bool,
    pub had_break_target: bool,
}

/// Bedrock UpdateAbilities bool layer + speeds for this player
/// (BH139 gamemodes / BH196 HUD abilities), derived live from
/// Velors's `velors_core::game_mode::GameMode` (normalized
/// Bedrock id) plus the Bedrock gamemode rules. This is the one
/// derivation `physics_step` / `tick_survival` / fall tracking
/// gate on; `packets::update_abilities_packet` derives the same
/// owner layer (`GameMode::bedrock_abilities`) for its
/// `PlayerState` wrapper, so the two cannot drift in meaning.
/// `flying` is the
/// *effective* flight state (spectator forced on, creative only
/// when toggled), matching `gameplay::flight_allowed`. Dead is
/// not an ability: callers keep gating on `Player::dead` (the
/// `can_*` guards do).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PlayerAbilities {
    pub mode: velors_core::game_mode::GameMode,
    pub build: bool,
    pub mine: bool,
    pub doors: bool,
    pub containers: bool,
    pub attack_players: bool,
    pub attack_mobs: bool,
    pub operator: bool,
    pub teleport: bool,
    pub invulnerable: bool,
    pub flying: bool,
    pub allow_flight: bool,
    pub infinite_resources: bool,
    pub lightning: bool,
    pub muted: bool,
    pub world_builder: bool,
    pub no_clip: bool,
    pub privileged_builder: bool,
    pub fly_speed: f32,
    pub walk_speed: f32,
}

/// Result of one flight-toggle request, for the server lane:
/// fire `player.flight_toggle` only when `changed`, resend
/// UpdateAbilities when `needs_abilities_resync`, and never
/// write `state.flying` raw. `effective` is the post-gate
/// `abilities().flying` (spectator forced on, survival forced
/// off, dead creative cannot start).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FlightChange {
    pub requested: bool,
    pub was: bool,
    pub effective: bool,
    pub changed: bool,
    pub needs_abilities_resync: bool,
}

/// Typed view of the `Player::eating` tuple, ready for the
/// server/packets refactor: the wire field stays
/// `Option<(String, u64)>` (name, finish tick; drinkable
/// potions encoded `potion#<aux>`) so server.rs keeps
/// compiling, but every new caller should go through
/// `eating_state` / `start_eating` / `cancel_eating` /
/// `take_eating_if_due` and read item/meta/kind from here
/// instead of re-parsing the `potion#` prefix (three open-coded
/// copies in server.rs today). `item_name` is always the real
/// item id (`minecraft:potion`, never the encoded form), so
/// CompletedUsingItem / metadata code can use it directly.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EatingState {
    /// Raw stored name, exactly as in `Player::eating`.
    pub stored_name: String,
    /// Real item id for packets/metadata.
    pub item_name: String,
    /// Bedrock potion aux for drinks, `None` for food.
    pub potion_aux: Option<u32>,
    pub finish_tick: u64,
}

impl EatingState {
    pub fn parse(stored_name: &str, finish_tick: u64) -> Self {
        match stored_name.strip_prefix("potion#")
            .and_then(|a| a.parse::<u32>().ok())
        {
            Some(aux) => EatingState {
                stored_name: stored_name.to_string(),
                item_name: "minecraft:potion".to_string(),
                potion_aux: Some(aux),
                finish_tick,
            },
            None => EatingState {
                stored_name: stored_name.to_string(),
                item_name: stored_name.to_string(),
                potion_aux: None,
                finish_tick,
            },
        }
    }
    pub fn is_drink(&self) -> bool {
        self.potion_aux.is_some()
    }
    /// Ticks until completion at `now` (0 = due).
    pub fn remaining_ticks(&self, now: u64) -> u64 {
        self.finish_tick.saturating_sub(now)
    }
    pub fn due(&self, now: u64) -> bool {
        now >= self.finish_tick
    }
    /// Release-early completion window the server already
    /// honours (release within 8 ticks of finish completes).
    pub fn due_with_release_grace(&self, now: u64) -> bool {
        now >= self.finish_tick.saturating_sub(8)
    }
}

/// Item-use metadata flags for `sync_state` / packets,
/// derived by `Player::use_item_meta` through Velors
/// `ArmPose::bedrock_flags` (the single pose-to-flag
/// owner): eating, bow-draw and shield all raise the
/// Bedrock using-item flag; only the shield raises
/// blocking. Packets lane should read this instead of
/// re-deriving from the three fields.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct UseItemMeta {
    pub using_item: bool,
    pub blocking: bool,
    pub eating: bool,
    pub drawing_bow: bool,
}

impl Player {
    pub fn new(
        addr: SocketAddr,
        runtime_id: i64,
        spawn: Vec3,
        gamemode: i32,
        op: bool,
        view_distance: i32,
        outbound: flume::Sender<Outbound>,
    ) -> Self {
        let mut state = PlayerState::default();
        state.runtime_id = runtime_id;
        state.position = spawn;
        state.gamemode = gamemode;
        state.op = op;
        // Spectator flight is forced on from birth, not only after
        // apply_gamemode: abilities().flying derives it live, but
        // packets::update_abilities_packet encodes state.flying,
        // so a fresh spectator otherwise spawned with the layer
        // saying flying=false while physics noclips.
        state.flying = gm::normalize_gamemode(gamemode) == 3;
        let inv = Inventory::new(gamemode);
        Player {
            addr,
            outbound,
            outbound_queued_bytes: std::sync::Arc::new(
                std::sync::atomic::AtomicUsize::new(0)),
            state,
            inv,
            phase: PlayerStateKind::Raknet,
            adapter: None,
            translated_spawn_sent: false,
            dimension: 0,
            world: String::new(),
            dimension_positions: HashMap::new(),
            portal_ticks: 0,
            portal_cooldown: 0,
            loading_screen_id: 0,
            dimension_change_pending: false,
            fall_distance: 0.0,
            last_fall_damage: 0,
            fall_peak_y: None,
            fall_airborne: false,
            ground: velors_world::ground_support::GroundState::default(),
            air_ticks: MAX_AIR_TICKS,
            air_debt: 0.0,
            head_was_in_water: false,
            freeze_ticks: 0,
            hurt_invuln_ticks: 0,
            last_hurt_amount: 0.0,
            env_cooldowns: HashMap::new(),
            item_cooldowns: crate::velors_adapter::BedrockCooldowns::new(),
            starve_timer: 0,
            peaceful_timer: 0,
            last_exhaustion_pos: None,
            soul_speed_durability: SoulSpeedDurabilityTracker::new(),
            movement_emission: velors_world::movement_emission::BedrockMovementTracker::new(),
            hidden_effects: HashMap::new(),
            blocking_since: None,
            blocking_hand: None,
            sleeping: false,
            sleep_ticks: 0,
            bed_position: None,
            stats: velors_gameplay::stats::Stats::default(),
            vitals_tick: 0,
            last_auth_tick: 0,
            last_auth_time: None,
            force_move_sync: false,
            initialized: false,
            spawned: false,
            chunks_sent: false,
            chunk_queue: VecDeque::new(),
            sent_chunks: HashSet::new(),
            chunk_radius: view_distance,
            last_chunk_centre: None,
            gamemode_set: false,
            dead: false,
            spawnpoint: None,
            spawnpoint_dimension: 0,
            spawnpoint_kind: 0,
            effects: HashMap::new(),
            tags: HashSet::new(),
            team: None,
            advancements: HashSet::new(),
            recipes: HashSet::new(),
            attr_modifiers: HashMap::new(),
            trigger_enabled: HashSet::new(),
            last_activity: Instant::now(),
            spectating: None,
            riding: None,
            riding_boat: None,
            fire_ticks: 0,
            vehicle_input: (0.0, 0.0),
            enchant_seed: 0,
            display_name: None,
            current_window_id: None,
            current_window_type: WINDOW_TYPE_INVENTORY,
            pending_close_window_id: None,
            pending_close_since: 0,
            pending_open_inventory: false,
            next_window_id: 0,
            break_target: None,
            break_face: 1,
            break_progress: 0.0,
            break_speed: 0.0,
            break_fx_ticks: 0,
            break_block_name: None,
            break_block_runtime: None,
            last_attacked_block: None,
            last_use_item: None,
            eating: None,
            blocking: false,
            bow_draw_tick: None,
            fishing: None,
            regen_timer: 0,
            last_broadcast_pos: None,
            last_broadcast_rot: None,
            seen_mobs: HashSet::new(),
            last_vis_pos: None,
            absorption: 0.0,
            dimensions: (0.6, 1.8),
            waypoint_tracked: false,
            join_step: None,
            join_next_at: None,
            dim_step: None,
            dim_next_at: None,
            dim_started_at: None,
            dim_target: None,
            gliding: false,
            swimming: false,
            crawling: false,
            shrieker_warning: crate::redstone::ShriekerWarning::new(),
            recipe_unlocks: crate::crafting::RecipeUnlocks::new(),
            drop_reason: None,
        }
    }

    pub fn runtime_id(&self) -> i64 {
        self.state.runtime_id
    }
    pub fn username(&self) -> &str {
        &self.state.username
    }
    pub fn position(&self) -> Vec3 {
        self.state.position
    }
    pub fn gamemode(&self) -> i32 {
        self.state.gamemode
    }

    // -- 072 gamemode guards (gameplay::gamemode_rules is truth) --
    pub fn rules(&self) -> gm::GamemodeRules {
        gm::gamemode_rules(self.state.gamemode)
    }
    /// Strict Velors game mode: out-of-range Bedrock ids are
    /// `None` (direct `velors_core::game_mode::GameMode::from_id`).
    pub fn velors_game_mode(
        &self,
    ) -> Option<velors_core::game_mode::GameMode> {
        velors_core::game_mode::GameMode::from_id(self.state.gamemode)
    }
    /// Normalized Velors game mode (Bedrock clamp semantics the
    /// existing callers rely on: <0 survival, >3 spectator),
    /// resolved through Velors's `GameMode::from_id_clamped`.
    pub fn normalized_game_mode(
        &self,
    ) -> velors_core::game_mode::GameMode {
        velors_core::game_mode::GameMode::from_id_clamped(
            self.state.gamemode)
    }
    pub fn is_spectator(&self) -> bool {
        self.normalized_game_mode().is_spectator()
    }
    pub fn is_creative(&self) -> bool {
        self.normalized_game_mode().is_creative()
    }
    /// Live Bedrock abilities for this player (see
    /// [`PlayerAbilities`]); the physics/survival gates below
    /// read flight / no-clip / invulnerability from here.
    pub fn abilities(&self) -> PlayerAbilities {
        let mode = self.normalized_game_mode();
        // Bedrock UpdateAbilities bool layer (velors-core
        // owner): GameType.updatePlayerAbilities matrix plus
        // the rules gates, not a local copy. Spectator flight
        // is forced on there, creative keeps the stored
        // toggle, survival/adventure clear it.
        let bedrock =
            mode.bedrock_abilities(self.state.flying, self.state.op);
        PlayerAbilities {
            mode,
            build: bedrock.build,
            mine: bedrock.mine,
            doors: bedrock.doors,
            containers: bedrock.containers,
            attack_players: bedrock.attack_players,
            attack_mobs: bedrock.attack_mobs,
            operator: bedrock.operator,
            teleport: bedrock.teleport,
            invulnerable: bedrock.invulnerable,
            flying: bedrock.flying,
            allow_flight: bedrock.allow_flight,
            infinite_resources: bedrock.infinite_resources,
            lightning: false,
            muted: false,
            world_builder: false,
            no_clip: bedrock.no_clip,
            privileged_builder: false,
            fly_speed: FLIGHT_SPEED_MULTIPLIER,
            walk_speed: MOVEMENT_ATTRIBUTE,
        }
    }
    /// Set the flight toggle through the abilities gate (the
    /// server double-tap-jump / client abilities path should call
    /// this instead of writing `state.flying` raw): spectator is
    /// forced on, creative toggles, survival/adventure forced
    /// off. Returns the effective `abilities().flying`.
    /// Server callers that must fire `player.flight_toggle`,
    /// resend UpdateAbilities or skip no-op writes should use
    /// [`Self::set_flying_change`] and read its
    /// [`FlightChange`] instead of diffing `state.flying`
    /// themselves (the old server.rs open-coded gate).
    pub fn set_flying(&mut self, flying: bool) -> bool {
        self.set_flying_change(flying).effective
    }
    /// [`Self::set_flying`] with the full transition report the
    /// server lane needs: what was requested, what the abilities
    /// gate allowed, and whether anything actually changed.
    /// Only a real on->off transition re-arms fall tracking from
    /// the current height (so the drop that follows counts);
    /// a repeated `set_flying(false)` from a client abilities
    /// resync must NOT reset it -- the old code reset on every
    /// call, so a survival player spamming RequestAbility
    /// mid-fall ate the whole fall. A dead player cannot start
    /// flying (respawn re-derives from gamemode); spectator
    /// flight stays forced even then so the abilities layer
    /// never disagrees with noclip physics. A sleeper cannot
    /// start flying either (flight is sleep-exclusive like
    /// swim/glide/crawl; entering bed drops it), so an
    /// abilities packet in bed cannot resurrect flight on
    /// waking -- the resync flag below sends the correction.
    /// An unspawned player cannot START flying either
    /// (cont. 17, the flight arm cont. 16's action gates
    /// missed): an abilities packet racing the spawn burst
    /// left a creative player spawning already airborne.
    /// A restored flying toggle is preserved, not started:
    /// re-asserting it pre-spawn (client abilities resync)
    /// keeps it, and turning it off still works.
    pub fn set_flying_change(&mut self, flying: bool) -> FlightChange {
        let a = self.abilities();
        let was = a.flying;
        let effective = if a.no_clip {
            true
        } else if a.allow_flight && !self.dead && !self.sleeping
            && (self.spawned || !flying || self.state.flying)
        {
            flying
        } else {
            false
        };
        self.state.flying = effective;
        let changed = was != effective;
        if changed && !effective {
            self.reset_fall_tracking();
        }
        FlightChange {
            requested: flying,
            was,
            effective,
            changed,
            // The client asked for something the gate denied
            // (or a no-op repeat): server should resend
            // UpdateAbilities so its HUD toggle cannot stick.
            needs_abilities_resync: changed || flying != effective,
        }
    }
    /// Double-tap-jump flight toggle: creative only (spectator
    /// cannot toggle off, survival/adventure cannot toggle on).
    pub fn toggle_flight(&mut self) -> bool {
        self.toggle_flight_change().effective
    }
    /// [`Self::toggle_flight`] with the [`FlightChange`] report.
    pub fn toggle_flight_change(&mut self) -> FlightChange {
        let a = self.abilities();
        if a.allow_flight && !a.no_clip {
            self.set_flying_change(!self.state.flying)
        } else {
            self.set_flying_change(self.state.flying)
        }
    }
    /// Melee a mob / vehicle / frame (the EXBY spectator bug).
    /// A sleeper does none of these either: the eat/shield/
    /// sprint/crit gates already refused in bed, but these
    /// gamemode/death-only gates still passed a sleeping
    /// player, so any caller adopting them (as start_eating
    /// and set_blocking adopt `can_use_item`) let a sleeper
    /// attack, interact and use items from under the covers.
    /// An unspawned player does none of them either (cont.
    /// 16): not in the world yet, so a packet racing the
    /// spawn burst must not attack/interact/use through
    /// these gates. Pickup stays sleep-ungated (not an
    /// input action) but is spawn-gated like the rest: a
    /// pre-spawn player cannot collect world items.
    pub fn can_attack_mob(&self) -> bool {
        self.spawned && !self.sleeping
            && gm::can_attack_mob(self.state.gamemode, self.dead)
    }
    pub fn can_interact_block(&self) -> bool {
        self.spawned && !self.sleeping
            && gm::can_interact_block(self.state.gamemode, self.dead)
    }
    pub fn can_interact_entity(&self) -> bool {
        self.spawned && !self.sleeping
            && gm::can_interact_entity(self.state.gamemode, self.dead)
    }
    pub fn can_use_item(&self) -> bool {
        self.spawned && !self.sleeping
            && gm::can_use_item(self.state.gamemode, self.dead)
    }
    pub fn can_pickup_item(&self) -> bool {
        self.spawned
            && gm::can_pickup_item(self.state.gamemode, self.dead)
    }
    pub fn can_take_damage(&self, cause: &str) -> bool {
        // Spawn gate too (cont. 17): hurt_frame_filter and
        // ignite already refused pre-spawn, but this gate
        // itself passed, so the server damage path woke a
        // (direct-written) sleeper and ran its shield /
        // plugin pre-checks for a player not in the world
        // yet before the i-frame filter returned 0. Void /
        // kill are no exception pre-spawn: there is no
        // world position to fall out of yet.
        self.spawned && !self.dead
            && gm::can_take_damage_cause(self.state.gamemode, cause)
    }

    /// Central gamemode switch (server::set_gamemode hook).
    /// Vanilla transition cleanup the old inline switch missed:
    /// spectator/creative extinguish + refill air, spectator wakes,
    /// stops eating/blocking/bow-draw, drops any block-break in
    /// progress and cannot stay riding (server sends the dismount
    /// link + closes any open container when `was_riding` /
    /// mode==3); survival/adventure lose flight; spectator flight
    /// is forced on; creative keeps its current flight toggle.
    /// Health/hunger/inventory are untouched (vanilla).
    pub fn apply_gamemode(&mut self, mode: i32) -> GamemodeTransition {
        let to = gm::normalize_gamemode(mode);
        let mut t = GamemodeTransition {
            from: self.state.gamemode,
            to,
            was_riding: self.riding.is_some(),
            was_sleeping: self.sleeping,
            was_blocking: self.blocking,
            was_eating: self.eating.is_some(),
            was_burning: self.fire_ticks > 0,
            had_break_target: self.break_target.is_some(),
        };
        let old_hunger_drains = self.rules().hunger_drains;
        let old_takes_damage = self.rules().takes_damage;
        self.state.gamemode = to;
        self.inv.gamemode = to;
        self.gamemode_set = true;
        let rules = self.rules();
        if !old_hunger_drains || !rules.hunger_drains {
            // Distance travelled on the hunger-exempt side of
            // the switch is not exertion: without this, moving
            // in creative and switching back before a creative
            // tick cleared the anchor charged the creative
            // segment as sprint/swim exhaustion. Survival <->
            // adventure keeps the anchor (both drain).
            self.last_exhaustion_pos = None;
        }
        // Flight toggle from the live abilities derivation:
        // spectator forced on, creative keeps its toggle,
        // survival/adventure lose flight.
        let abilities = self.abilities();
        self.state.flying = abilities.flying;
        if old_takes_damage != rules.takes_damage {
            // Crossing the damage boundary only: a landing
            // queued before the switch belongs to the old
            // side, so creative/spectator -> survival must not
            // land the stale hit on the first survival tick,
            // and survival -> creative/spectator owes no fall.
            // Survival <-> adventure (and re-applying the same
            // mode) keeps the peak and the queued landing, as
            // vanilla fall distance survives that switch: the
            // unconditional reset let a mid-fall
            // `/gamemode adventure` (or survival re-apply) eat
            // the whole fall.
            self.reset_fall_tracking();
            self.last_fall_damage = 0;
        }
        if to != 3 {
            // A spectate target is spectator-only state (death
            // and respawn already clear it): leaving spectator
            // kept it, so a survival player still carried a
            // stale target for any caller reading it.
            self.spectating = None;
        }
        if !rules.takes_damage {
            self.extinguish();
            self.air_ticks = MAX_AIR_TICKS;
            self.air_debt = 0.0;
            self.freeze_ticks = 0;
        }
        if !rules.interact_block {
            // Spectator: no half-finished interactions survive.
            self.wake_up();
            self.clear_blocking();
            self.eating = None;
            self.bow_draw_tick = None;
            self.fishing = None;
            self.break_target = None;
            self.break_progress = 0.0;
            self.break_speed = 0.0;
            self.break_block_name = None;
            self.break_block_runtime = None;
            self.gliding = false;
            // Swim/crawl poses likewise cannot survive into
            // spectator: only gliding was cleared, so a player
            // who switched mid-swim kept broadcasting the
            // swimming/crawling metadata flags (sync_state)
            // and resurrected the pose on return to survival.
            self.swimming = false;
            self.crawling = false;
            if t.was_riding {
                self.riding = None;
                self.vehicle_input = (0.0, 0.0);
            }
        }
        if gm::normalize_gamemode(t.from) == 3 && to != 3 {
            // Leaving spectator: auth-input pose flags have no
            // gamemode gate in server.rs, so swim/glide/crawl
            // set while spectating are stale, not live poses;
            // drop them instead of resurrecting them in
            // survival. Sprint/sneak are input state and stay.
            self.swimming = false;
            self.crawling = false;
            self.gliding = false;
        }
        if !rules.break_block {
            // Adventure/spectator: cancel survival mining progress
            // (name/runtime too: a stale pair outlived the target
            // and could re-arm break fx on return to survival).
            self.break_target = None;
            self.break_progress = 0.0;
            self.break_speed = 0.0;
            self.break_block_name = None;
            self.break_block_runtime = None;
        }
        t.was_burning = t.was_burning && self.fire_ticks == 0;
        t
    }

    /// Mirror the authoritative inventory + effects into the
    /// packet-builder state. Call before building packets from `state`.
    pub fn sync_state(&mut self) {
        // 072-animations pose sync into PlayerState metadata.
        // Action poses are output only for a living,
        // non-spectator player: auth-input pose flags and
        // direct field writes have no dead/spectator gate in
        // server.rs, so without this mask a corpse (or
        // spectator) kept broadcasting eat/bow/shield/sleep/
        // swim/glide/crawl metadata until respawn. The
        // underlying fields stay untouched here (death and
        // respawn clear them); only the wire state is masked.
        // Sprint/sneak are input state in `state` itself: a
        // dead player's are cleared outright (respawn clears
        // them too), a spectator's stay (descend/sprint-fly).
        let pose_live = !self.dead && !self.is_spectator();
        if self.dead || (self.sleeping && !self.is_spectator()) {
            // Sprint/sneak beside the sleeping flag is the
            // same leak as the action poses below: auth-input
            // writes have no sleeping gate, and the sleeping
            // tick clear runs after this broadcast. A stale
            // sleeping spectator keeps descend/sprint-fly
            // input, exactly as a live spectator does.
            self.state.sprinting = false;
            self.state.sneaking = false;
        }
        // Sleeping is exclusive for its whole duration, not
        // only at bed entry: auth-input pose flags and direct
        // item-use writes have no sleeping gate in server.rs,
        // so a sleeper re-set swimming/gliding/crawling (or
        // eating/bow/shield) broadcast both poses at once.
        // The sleeping tick / wake_up clear the underlying
        // state; this masks the wire until they run. Riding
        // is masked too (begin_sleep refuses a rider), but
        // the mount itself stays server-owned state.
        let action_live = pose_live && !self.sleeping;
        self.state.dimensions = self.dimensions;
        let use_meta = self.use_item_meta();
        self.state.use_flags = velors_world::living_use_flags::bedrock_flags(
            action_live && use_meta.using_item,
            if self.blocking_hand == Some(ShieldHand::Offhand) {
                velors_world::player_equipment::InteractionHand::Off
            } else {
                velors_world::player_equipment::InteractionHand::Main
            },
        );
        self.state.blocking = action_live && use_meta.blocking;
        self.state.sleeping = pose_live && self.sleeping;
        self.state.bed_position = if pose_live && self.sleeping {
            self.bed_position
        } else {
            None
        };
        self.state.gliding = action_live && self.gliding;
        self.state.swimming = action_live && self.swimming;
        self.state.crawling = action_live && self.crawling;
        self.state.on_fire = !self.dead && self.fire_ticks > 0;
        self.state.riding = action_live && self.riding.is_some();
        self.inv.gamemode = self.state.gamemode;
        self.inv.apply_to_player(&mut self.state);
        // Wire copy is duration-aware and amplifier-clamped
        // like `effect_level`: a restored expired effect must
        // not reappear as a client icon, and a corrupt
        // amplifier must not reach the packet encoder raw.
        self.state.effects.clear();
        self.state.effects.extend(
            self.effects
                .iter()
                .filter(|(_, (_, ticks))| {
                    *ticks == -1 || *ticks > 0
                })
                .map(|(k, (amp, _))| {
                    (k.clone(), (*amp).clamp(0, 255))
                }));
    }

    /// Queue one batch to the session task. Bounded queue: if the
    /// client is not draining (stalled), the batch is dropped rather
    /// than blocking the tick thread (Python blocked on the socket).
    pub fn send_batch(&self, packets: Vec<Vec<u8>>) {
        self.send_batch_shared(
            packets.into_iter().map(Arc::from).collect());
    }

    /// `send_batch` for already-shared packets (broadcasts,
    /// cached chunk packets): no per-player byte copy.
    pub fn send_batch_shared(&self, packets: Vec<SharedPacket>) {
        // Multi-version: every outbound packet is rewritten
        // into this session's protocol shape (or dropped when
        // unverified) at this single choke point. Native
        // sessions still get substitute hashing for
        // newer-than-native blocks in chunks/updates.
        let packets: Vec<SharedPacket> =
            match &self.adapter {
                Some(adapter) => packets
                    .iter()
                    .filter_map(|packet| {
                        crate::multiprotocol::translate_outbound(
                            adapter, packet,
                        )
                        .map(|bytes| match bytes {
                            // Unchanged: keep the shared
                            // allocation, no per-player copy
                            // (native fast path / lag fix).
                            std::borrow::Cow::Borrowed(_) => {
                                packet.clone()
                            }
                            std::borrow::Cow::Owned(bytes) => {
                                SharedPacket::from(
                                    bytes.into_boxed_slice(),
                                )
                            }
                        })
                    })
                    .collect(),
                None => packets,
            };
        if packets.is_empty() {
            return;
        }
        let bytes: usize =
            packets.iter().map(|p| p.len()).sum();
        // Count BEFORE handing to the session task: it may
        // take and send the batch (decrementing) before a
        // post-send increment lands, leaking the count
        // permanently (observed: exactly one StartGame
        // batch stuck in the queue accounting).
        self.outbound_queued_bytes.fetch_add(
            bytes,
            std::sync::atomic::Ordering::Relaxed,
        );
        if self
            .outbound
            .try_send(Outbound::Batch(packets))
            .is_err()
        {
            self.outbound_queued_bytes.fetch_sub(
                bytes,
                std::sync::atomic::Ordering::Relaxed,
            );
            // A full session queue drops the batch; that
            // must never be silent (a dropped control /
            // inventory / spawn batch corrupts gameplay
            // invisibly). Count every drop and log
            // throttled so overload is measurable.
            static DROPPED_BATCHES:
                std::sync::atomic::AtomicU64 =
                std::sync::atomic::AtomicU64::new(0);
            let dropped = DROPPED_BATCHES.fetch_add(
                1, std::sync::atomic::Ordering::Relaxed) + 1;
            if dropped == 1 || dropped % 1000 == 0 {
                eprintln!(
                    "[net] outbound queue full: dropped \
                     batch #{dropped} ({bytes} bytes, \
                     session {})",
                    self.addr);
            }
        }
    }

    /// Unsent outbound bytes currently queued for this
    /// session (see `outbound_queued_bytes`).
    pub fn queued_outbound_bytes(&self) -> usize {
        self.outbound_queued_bytes
            .load(std::sync::atomic::Ordering::Relaxed)
    }

    /// May another bulk (chunk-stream) batch be enqueued
    /// for this session? False while the unsent queue is
    /// at/over the bulk cap: the chunk stays in the
    /// player's chunk queue (not marked sent) and streams
    /// once the session drains, instead of piling stale
    /// chunks ahead of gameplay packets.
    pub fn bulk_enqueue_allowed(&self) -> bool {
        self.queued_outbound_bytes()
            < OUTBOUND_BULK_CAP_BYTES
    }
    pub fn send_packet(&self, packet: Vec<u8>) {
        self.send_batch(vec![packet]);
    }

    pub fn send_packet_shared(&self, packet: SharedPacket) {
        self.send_batch_shared(vec![packet]);
    }

    pub fn held_name(&self) -> Option<String> {
        self.inv.held_item().map(|s| s.name.clone())
    }

    /// Name of the piece actually WORN in armor slot
    /// `slot` (0 helmet .. 3 boots), `None` otherwise:
    /// the same guard inventory's private `worn_piece`
    /// applies to points/toughness/EPF/enchants (present,
    /// count > 0, equips into exactly this slot). The raw
    /// `inv.armor[slot]` cell is not a worn claim: a ghost
    /// (count <= 0) or wrong-slot stack restored / written
    /// directly into a cell granted pumpkin/head/gold
    /// mob-AI treatment, netherite knockback resistance
    /// and leather freeze immunity below.
    fn worn_armor_name(&self, slot: usize) -> Option<&str> {
        self.inv.armor.get(slot).and_then(|s| s.as_ref())
            .filter(|s| s.count > 0
                && equip_slot(&s.name) == Some(slot))
            .map(|s| s.name.as_str())
    }

    /// Set the player on fire for at least `ticks` (vanilla
    /// `setOnFire` never shortens an existing burn). Returns true
    /// when this ignited a previously unburning player, so the
    /// caller can broadcast the on-fire metadata flag.
    pub fn ignite(&mut self, ticks: i64) -> bool {
        // Unspawned included: a pre-spawn ignite (fire-aspect /
        // lava caller racing the spawn burst) left the player
        // spawning already burning, with the fire tick gated
        // on spawned so nothing extinguished it meanwhile.
        if ticks <= 0 || !self.spawned
            || !self.can_take_damage("in_fire")
            || self.has_effect("fire_resistance")
        {
            return false;
        }
        let was_burning = self.fire_ticks > 0;
        self.fire_ticks = self.fire_ticks.max(ticks);
        !was_burning
    }

    /// Extinguish (water / rain / fire resistance). Returns true
    /// when the player was burning, for the metadata broadcast.
    pub fn extinguish(&mut self) -> bool {
        let was_burning = self.fire_ticks > 0;
        self.fire_ticks = 0;
        was_burning
    }

    /// Health as the snapshots report it: finite, inside
    /// [0, max_health]. A corrupt NaN/negative/over-max
    /// restore read raw to mob AI and command selectors,
    /// while every live writer (heal, respawn, effect
    /// expiry clamp) keeps health inside that range.
    fn snapshot_health(&self) -> f32 {
        velors_world::player_health::bedrock_snapshot_health(
            self.state.health, self.max_health())
    }
    /// Yaw/pitch as the snapshots report them: finite
    /// (non-finite reads as the spawn facing 0), pitch
    /// inside the vanilla +-90 every write site clamps to.
    fn snapshot_yaw_pitch(&self) -> (f32, f32) {
        let yaw = if self.state.yaw.is_finite() {
            self.state.yaw
        } else {
            0.0
        };
        let pitch = if self.state.pitch.is_finite() {
            self.state.pitch.clamp(-90.0, 90.0)
        } else {
            0.0
        };
        (yaw, pitch)
    }

    /// Snapshot for mob AI / entity ticking.
    pub fn view(&self) -> PlayerView {
        let mut v = PlayerView::new(
            self.runtime_id(),
            [
                self.state.position.0 as f64,
                self.state.position.1 as f64,
                self.state.position.2 as f64,
            ],
        );
        v.username = self.state.username.clone();
        // Finite-or-zero per component: a NaN velocity
        // component poisoned every consumer that scaled or
        // compared it (melee crit, knockback seeding).
        let finite = |x: f32| {
            if x.is_finite() { x as f64 } else { 0.0 }
        };
        v.velocity = [
            finite(self.state.velocity.0),
            finite(self.state.velocity.1),
            finite(self.state.velocity.2),
        ];
        v.dimension = self.dimension;
        // Normalized, like every other gamemode surface:
        // mob gates test `== 0 || == 2` / `!= 3`, so a
        // corrupt 99 (spectator everywhere else) was
        // targetable-but-not-attackable here.
        v.gamemode = gm::normalize_gamemode(self.state.gamemode);
        v.health = self.snapshot_health() as f64;
        v.dead = self.dead;
        v.spawned = self.spawned;
        v.held_item = self.held_name();
        v.held_enchants = self.inv.held_enchantments();
        // Velors AttackRange: the held stack's component out of
        // its Bedrock NBT root (None = no/invalid component, the
        // melee gate then uses the Bedrock fallback reach).
        v.held_attack_range = self.inv.held_item().and_then(|stack| {
            velors_items::properties::attack_range::AttackRange::from_stack_nbt(
                stack.nbt.as_deref())
        });
        for i in 0..4 {
            // Worn-guarded snapshot: mob AI reads this as
            // worn gear (carved pumpkin vs enderman/
            // creaking, mob head visibility, golden piece
            // vs piglin), so a ghost / wrong-slot cell
            // must report empty, not its raw name.
            v.armor[i] = self.worn_armor_name(i)
                .map(|name| name.to_string());
        }
        let (yaw, pitch) = self.snapshot_yaw_pitch();
        v.yaw = yaw as f64;
        v.pitch = pitch as f64;
        v.on_ground = self.state.on_ground;
        // Effective sprint, not the raw auth flag: a corpse,
        // sleeper or unspawned player with the flag stuck on
        // read sprinting to warden vibration detection and
        // the melee crit gate. `effective_sprinting` covers
        // spawned/sleeping/hunger/blind/blocking; dead is
        // masked here because `can_sprint` deliberately
        // leaves it ungated for the tick force-stop.
        v.sprinting = !self.dead && self.effective_sprinting();
        // Through effect_level's clamp: a restored amplifier of
        // i32::MAX overflowed `a + 1` here (panic in debug).
        v.strength = self.effect_level("strength");
        v.weakness = self.effect_level("weakness");
        // A corrupt yaw masks shield-ready here so the
        // ravager-bite arc (computed from the sanitized yaw
        // above) keeps agreeing with `shield_blocks_attack`,
        // which fails closed on a non-finite yaw instead of
        // blocking from the spawn facing.
        v.shield_ready = self.state.yaw.is_finite()
            && self.shield_ready();
        v
    }

    /// Snapshot for the command executor.
    pub fn entity_ref(&self) -> EntityRef {
        let mut e = EntityRef::new_player(
            self.runtime_id() as u64,
            self.state.username.clone(),
            self.state.position,
        );
        let (yaw, pitch) = self.snapshot_yaw_pitch();
        e.yaw = yaw;
        e.pitch = pitch;
        e.dimension = self.dimension;
        // Same normalized/sanitized snapshot rule as
        // `view()`: selectors must not see a gamemode,
        // health, hunger or xp no live writer produces, a
        // hotbar slot outside 0..9 (held/shield lookups
        // already fold it `% 9`), or a negative riding id
        // cast to a huge u64 phantom entity.
        e.gamemode = gm::normalize_gamemode(self.state.gamemode);
        e.op = self.state.op;
        e.health = self.snapshot_health();
        e.hunger = if self.state.hunger.is_finite() {
            self.state.hunger.clamp(0.0, 20.0)
        } else {
            0.0
        };
        e.xp_total = self.state.xp_total.max(0);
        e.selected_slot = self.inv.selected_slot % 9;
        e.inventory = self.inv.inventory.clone();
        e.armor = self.inv.armor.clone();
        e.offhand = self.inv.offhand.clone();
        // Same expired/clamp rule as sync_state: the command
        // snapshot must not report an expired effect as live
        // or hand selectors a corrupt amplifier.
        e.effects = self
            .effects
            .iter()
            .filter(|(_, (_, t))| *t == -1 || *t > 0)
            .map(|(n, (a, t))| (n.clone(), (*a).clamp(0, 255), *t))
            .collect();
        e.tags = self.tags.iter().cloned().collect();
        e.team = self.team.clone();
        e.custom_name = self.display_name.clone();
        // Non-finite overrides dropped, like max_health /
        // knockback_resistance already treat them as none:
        // a NaN attribute value handed to selectors poisoned
        // every comparison against it.
        e.attributes = self
            .state
            .attr_overrides
            .iter()
            .filter(|(_, v)| v.is_finite())
            .map(|(k, v)| (k.clone(), *v))
            .collect();
        e.attr_modifiers = self.attr_modifiers.values().cloned().collect();
        e.advancements = self.advancements.iter().cloned().collect();
        e.recipes = self.recipes.iter().cloned().collect();
        e.trigger_enabled = self.trigger_enabled.iter().cloned().collect();
        e.riding = self.riding.filter(|r| *r > 0).map(|r| r as u64);
        e.ip = Some(self.addr.ip().to_string());
        e
    }

    pub fn look_vector(&self) -> (f64, f64, f64) {
        // A non-finite yaw/pitch (auth input and restore
        // both write these through `rem_euclid`/`clamp`,
        // which pass NaN through) is no direction, not a
        // NaN one: the riptide/elytra callers scale this
        // straight into velocity and poisoned the session.
        // Zero fails every raycast/dash closed; the shield
        // arc keeps its own explicit corrupt-yaw refusal
        // in `shield_blocks_attack`, since a zero look
        // would read as the side-on boundary there.
        // Velors `view_direction` owner (Bedrock yaw 0 = +Z,
        // pitch positive looking down -- same convention);
        // corrupt rotation is no direction, pitch clamps to
        // the vanilla +-90 inside the owner.
        match velors_world::view_direction::bedrock_view_vector(
            self.state.pitch, self.state.yaw)
        {
            Some(v) => (v.x, v.y, v.z),
            None => (0.0, 0.0, 0.0),
        }
    }

    /// Collision height for the player's current pose
    /// (standing/sneaking/swimming/crawling/gliding/sleeping).
    /// Every probe below uses this, not the standing height:
    /// a sneaking player under a top slab was previously
    /// probed 1.8 tall and falsely grounded/rejected.
    pub fn collision_height(&self) -> f64 {
        pose_height(self.state.sneaking, self.swimming,
                    self.crawling, self.gliding, self.sleeping)
            * (self.dimensions.1 / 1.8)
    }

    /// Collision width from the refreshed dimensions (scale
    /// attribute); 0.6 at vanilla scale 1.
    pub fn collision_width(&self) -> f64 {
        self.dimensions.0
    }

    /// Eye height for the current pose (see `pose_eye_height`).
    /// Survival air/suffocation probes must use this, not the
    /// standing `EYE_HEIGHT`: a crawling/swimming player under
    /// a slab was previously probed at 1.62 and falsely
    /// suffocated/drowned by the block above their body.
    pub fn eye_height(&self) -> f64 {
        pose_eye_height(self.state.sneaking, self.swimming,
                        self.crawling, self.gliding, self.sleeping)
            * (self.dimensions.1 / 1.8)
    }

    pub fn on_ground_at(&self, world: &dyn BlockAccess, pos: Vec3) -> bool {
        if self.is_spectator() || !pos_finite(pos) {
            return false; // noclip / invalid pos: never grounded
        }
        // Python on_ground_at: AABB shifted down 0.01 collides.
        aabb_collides(world, self.dimension, pos.0 as f64,
                      pos.1 as f64 - 0.01, pos.2 as f64,
                      self.collision_height(),
                      self.collision_width())
    }

    pub fn aabb_collides_at(&self, world: &dyn BlockAccess, pos: Vec3) -> bool {
        if self.is_spectator() {
            // 072: spectator passes through blocks; without this the
            // auth-input path rejected every noclip client position
            // and snapped the spectator back to the predicted spot.
            return false;
        }
        if !pos_finite(pos) {
            // Fail closed for movement acceptance: a NaN/inf
            // client position is never "free space".
            return true;
        }
        aabb_collides(world, self.dimension, pos.0 as f64, pos.1 as f64,
                      pos.2 as f64, self.collision_height(),
                      self.collision_width())
    }

    /// State-aware `on_ground_at`: same probe, but block
    /// shapes come from caller-carried props (see
    /// `StateAwareBlockAccess`). Live caller: server.rs
    /// auth-input / respawn grounded checks over `World`.
    pub fn on_ground_at_state_aware<W: StateAwareBlockAccess>(
        &self, world: &W, pos: Vec3) -> bool {
        if self.is_spectator() || !pos_finite(pos) {
            return false;
        }
        aabb_collides_state_aware(
            world, self.dimension, pos.0 as f64,
            pos.1 as f64 - 0.01, pos.2 as f64,
            self.collision_height(),
            self.collision_width())
    }

    /// State-aware `aabb_collides_at` (see above; non-finite
    /// positions fail closed, spectator still noclips).
    pub fn aabb_collides_at_state_aware<W: StateAwareBlockAccess>(
        &self, world: &W, pos: Vec3) -> bool {
        if self.is_spectator() {
            return false;
        }
        if !pos_finite(pos) {
            return true;
        }
        aabb_collides_state_aware(
            world, self.dimension, pos.0 as f64, pos.1 as f64,
            pos.2 as f64, self.collision_height(),
            self.collision_width())
    }

}

// ---------------------------------------------------------------------------
// Player survival (0.7.0): fall peak-Y, air/drowning, suffocation,
// void, contact damage, hurt i-frames, exhaustion, hunger/starve,
// effects, shield, sleep. Pure state + events: `tick_survival`
// mutates vitals and returns damage/effect events for server.rs to
// route through `damage_player` (armor/EPF/totem/death stay there).
// ---------------------------------------------------------------------------

/// Full air supply: 300 ticks = 15 s (PocketMine
/// `Living::DEFAULT_BREATH_TICKS`, gameplay `air_tick_plan`
/// cap, Respiration base -- one number everywhere). The
/// 400/400 AIR/MAX_AIR hardcode in packets.rs full metadata
/// was the bubble mismatch: raising this model to 400 to
/// match it would give 20 s of breath and fight the
/// gameplay cap, so the metadata comes down to the model.
pub const MAX_AIR_TICKS: i32 = 300;
/// MAX_AIR metadata value (key 42), same scale as the model.
pub const AIR_METADATA_MAX_TICKS: i16 = MAX_AIR_TICKS as i16;

/// AIR metadata value (key 7) for a model air supply: the
/// model value itself, clamped to its live range
/// [-20, 300] so a corrupt/restored supply cannot reach the
/// wire raw. The negative drown cadence is preserved (empty
/// bubbles while drowning), not clamped away to 0.
pub fn air_metadata_ticks(air_ticks: i32) -> i16 {
    air_ticks.clamp(-20, MAX_AIR_TICKS) as i16
}

impl Player {
    /// (AIR, MAX_AIR) metadata pair for this player, ready
    /// for packets.rs `entity_metadata_bytes` (keys 7/42,
    /// type 1 short): full is (300, 300), never (400, 400).
    /// Packets/server lanes owe encoding this in full
    /// metadata and re-sending key 7 on `air_changed`; until
    /// then the wire still carries the stale 400 hardcode.
    pub fn air_metadata(&self) -> (i16, i16) {
        (air_metadata_ticks(self.air_ticks),
         AIR_METADATA_MAX_TICKS)
    }
}

pub const FREEZE_DAMAGE_TICKS: i32 = 140;
pub const HURT_INVULN_TICKS: i32 = 10;
pub const SHIELD_RAISE_TICKS: u64 = 5;
pub const SLEEP_SKIP_TICKS: i32 = 101;
pub const INSOMNIA_TICKS: u64 = 72_000;
pub const EXHAUSTION_SPRINT_PER_M: f32 = 0.1;
pub const EXHAUSTION_SWIM_PER_M: f32 = 0.01;
pub const EXHAUSTION_JUMP: f32 = 0.05;
pub const EXHAUSTION_SPRINT_JUMP: f32 = 0.2;
pub const EXHAUSTION_ATTACK: f32 = 0.1;
pub const EXHAUSTION_BREAK_BLOCK: f32 = 0.005;
pub const EXHAUSTION_TAKE_DAMAGE: f32 = 0.1;
pub const EXHAUSTION_HEAL: f32 = 6.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShieldHand {
    Main,
    Offhand,
}

/// Gamerule/config gates server.rs passes into `tick_survival`.
#[derive(Clone, Copy, Debug)]
pub struct SurvivalRules {
    pub natural_regeneration: bool,
    pub hunger_enabled: bool,
    pub fall_damage: bool,
    pub drowning_damage: bool,
    pub freeze_damage: bool,
    pub fire_damage: bool,
    pub do_insomnia: bool,
}

impl Default for SurvivalRules {
    fn default() -> Self {
        Self {
            natural_regeneration: true,
            hunger_enabled: true,
            fall_damage: true,
            drowning_damage: true,
            freeze_damage: true,
            fire_damage: true,
            do_insomnia: true,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum SurvivalEvent {
    /// Route through `damage_player(amount, cause)`; ignite first
    /// when `ignite_ticks > 0` (lava/fire/campfire).
    Damage { amount: f64, cause: &'static str, ignite_ticks: i64 },
    /// An effect was granted internally (turtle helmet, wither
    /// rose): send the MobEffect packet.
    EffectGranted { name: &'static str, amplifier: i32, ticks: i64 },
    /// Effect expired; `promoted` is a hidden weaker effect that
    /// took its place (send remove + add packets accordingly).
    EffectExpired {
        name: String,
        promoted: Option<(i32, i64)>,
    },
    /// Sleeping >= 101 ticks: server checks the sleeping
    /// percentage and skips the night when it is met.
    SleepReady,
}

#[derive(Clone, Debug, Default)]
pub struct SurvivalTick {
    pub events: Vec<SurvivalEvent>,
    /// Health/hunger/saturation/exhaustion/sprinting changed:
    /// send SetHealth + UpdateAttributes.
    pub vitals_changed: bool,
    /// Air supply changed (bubbles): send SetActorData AIR
    /// (key 7) from `Player::air_metadata` -- there is no air
    /// attribute; SetHealth/UpdateAttributes alone never move
    /// the bubble bar (server/packets wiring still owed).
    pub air_changed: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum EffectOutcome {
    Applied,
    Extended,
    ReplacedStronger,
    StoredHidden,
    KeptExisting,
    Removed,
    /// Instant Health healed this much (already applied).
    InstantHeal(f32),
    /// Instant Damage: server routes this through damage_player
    /// with cause "magic".
    InstantDamage(f64),
}

fn short_block(name: &str) -> &str {
    // Embedded `[prop=value]` is state, not part of the
    // name (cont. 20 stripped it for suffocation only):
    // identity probes must read `kelp[age=25]` as kelp,
    // `hay_block[axis=y]` as hay, and so on.
    // Single byte pass (hot in physics/survival cell
    // probes): the result is the text after the last `:`
    // before the first `[` -- exactly the old
    // `split('[').next()` + `rsplit(':').next()`, without
    // scanning the name twice. Both delimiters are ASCII,
    // so the slice bounds are always char boundaries.
    let bytes = name.as_bytes();
    let mut start = 0;
    let mut end = bytes.len();
    for (i, &b) in bytes.iter().enumerate() {
        match b {
            b'[' => {
                end = i;
                break;
            }
            b':' => start = i + 1,
            _ => {}
        }
    }
    &name[start..end]
}

/// Climbable tag cells: single owner is Velors's
/// `velors_world::climbing` (Bedrock-harmonized names, both
/// vine spellings); this seam only delegates so fall-reset,
/// collision and physics cannot drift apart again.
pub fn is_climbable_block(name: &str) -> bool {
    velors_world::climbing::bedrock_is_climbable_block(name)
}

/// Embedded `[prop=value]` state carried in a block
/// name, through the same spelling-tolerant lookup the
/// collision props seam uses (`embedded_prop`).
fn embedded_state_prop<'a>(name: &'a str, key: &str)
    -> Option<&'a str>
{
    let (_, rest) = name.split_once('[')?;
    embedded_prop(rest.trim_end_matches(']'), key)
}

/// Strict boolean state: `Some(true/false)` only for
/// the spellings `prop_value_true` accepts and their
/// negations; malformed (`yes`, `2`, empty) is `None`
/// (unknown), never a guessed doused/lit verdict.
fn embedded_state_bool(name: &str, key: &str) -> Option<bool> {
    let value = embedded_state_prop(name, key);
    if prop_value_true(value) {
        Some(true)
    } else if prop_value_eq(value, "false")
        || prop_value_eq(value, "0")
    {
        Some(false)
    } else {
        None
    }
}

/// Contact damage of a campfire cell, or `None` when
/// it is not a campfire or is doused. Bedrock carries
/// `extinguished` (block_tick's light table emits 0
/// for it, containers tick cooking lit-only);
/// `lit=false` is the Java spelling registry maps
/// onto the same state. The Bedrock key wins when
/// both ride along; a bare name is lit, as before.
fn campfire_contact_amount(name: &str) -> Option<f64> {
    let amount = match short_block(name) {
        "campfire" => 1.0,
        "soul_campfire" => 2.0,
        _ => return None,
    };
    let lit = match embedded_state_bool(name, "extinguished") {
        Some(extinguished) => !extinguished,
        None => embedded_state_bool(name, "lit")
            .unwrap_or(true),
    };
    lit.then_some(amount)
}

/// Whether a sweet berry bush cell can hurt: vanilla
/// thorns start at age 1, so a just-planted bush
/// (`growth=0` Bedrock, `age=0` Java) is harmless to
/// move through. The Bedrock key wins when both ride
/// along; a bare name / malformed or negative state
/// keeps the old mature default.
fn berry_bush_hurts(name: &str) -> bool {
    if short_block(name) != "sweet_berry_bush" {
        return false;
    }
    let growth = prop_value_int(
        embedded_state_prop(name, "growth"))
        .or_else(|| prop_value_int(
            embedded_state_prop(name, "age")));
    !matches!(growth, Some(0))
}

/// Blocks that reset fall distance on contact (no fall damage):
/// single owner is Velors's `registry_fall_ray` (fall-damage-
/// resetting tag + climbable tag + fluid family + slime landing),
/// Bedrock-harmonized to name-only cells; this seam only delegates
/// so fall tracking and the landing amount cannot drift apart.
pub fn is_fall_reset_block(name: &str) -> bool {
    velors_world::registry_fall_ray::bedrock_is_fall_reset_block(name)
}

/// Raw fall damage before armor/EPF: `ceil(dist - 3 - jump_boost)`,
/// hay/honey keep 20%, bed halves the distance, slow falling and
/// fall-reset landings negate. Sneaking on slime still negates
/// (it only cancels the bounce).
///
/// BH lane10: the core arithmetic is Velors's
/// `living_fall::calculate_fall_damage` (direct call, live landing
/// path via `observe_authoritative_position`). Velors/Java floors
/// `dist + 1e-6 - safe`; Bedrock ceils, so the distance handed to
/// Velors is shifted by `1/multiplier - 1e-4/multiplier`, making
/// its floor land exactly on Bedrock's `ceil(raw - 1e-4)` (the
/// 1e-4 keeps an exact 4.0-block fall at 1, not 2 from float dust
/// on the peak/landing Y values).
pub fn fall_damage_amount(
    fall_distance: f32,
    landing_block: Option<&str>,
    jump_boost_level: i32,
    slow_falling: bool,
    _sneaking: bool,
) -> i32 {
    let landing = landing_block.map(short_block).unwrap_or("");
    velors_world::living_fall::bedrock_fall_damage(
        fall_distance as f64,
        landing,
        jump_boost_level.max(0) as f64,
        slow_falling,
        is_fall_reset_block(landing),
    )
}

/// Health floor starvation stops at, by difficulty
/// (0 peaceful, 1 easy, 2 normal, 3 hard). Direct Velors
/// difficulty mapping via `gameplay::starvation_floor`.
pub fn starvation_floor(difficulty: i32) -> f32 {
    gm::starvation_floor(difficulty)
}

/// Y below which void damage ticks (64 below the dimension floor:
/// overworld floor -64, nether/end floor 0).
pub fn dimension_void_y(dimension: i32) -> f32 {
    if dimension == 0 { -128.0 } else { -64.0 }
}

/// Full opaque cubes suffocate (plus slime); partial/transparent
/// blocks do not. Classification owner is Velors's
/// `velors_world::suffocation` (Bedrock-harmonized names); this
/// seam only supplies the shape fact from this file's
/// collision-shape table (`block_collision_boxes`): a name with
/// partial or empty boxes there is not a full cube. The shape
/// table stays the single owner of partial-ness.
pub fn is_suffocating_block(name: &str) -> bool {
    velors_world::suffocation::bedrock_is_suffocating(
        name,
        block_collision_boxes(name).is_some(),
    )
}

/// Sleep window: night (12541..=23458) or thunder at any time.
pub fn can_sleep_at_time(time_of_day: i32, thunder: bool) -> bool {
    thunder || (12541..=23458).contains(&time_of_day.rem_euclid(24000))
}

/// Sleepers needed to skip the night under
/// `playersSleepingPercentage` (0..=100, default 100): the
/// percentage of eligible (overworld, non-spectator) players,
/// rounded up, never fewer than one.
pub fn required_sleepers(eligible: usize, percentage: i32) -> usize {
    if eligible == 0 {
        return 0;
    }
    let pct = percentage.clamp(0, 100) as usize;
    (eligible.saturating_mul(pct).div_ceil(100))
        .max(1)
        .min(eligible)
}

/// Monsters block sleep within 8 blocks velorstally and 5
/// vertically of the bed.
pub fn monster_blocks_sleep(bed: BlockPos, mob: [f64; 3]) -> bool {
    let dx = (mob[0] - (bed.0 as f64 + 0.5)).abs();
    let dz = (mob[2] - (bed.2 as f64 + 0.5)).abs();
    let dy = (mob[1] - bed.1 as f64).abs();
    dx <= 8.0 && dz <= 8.0 && dy <= 5.0
}

/// Phantom insomnia: after 3 days (72000 ticks) without rest,
/// vanilla spawn attempts succeed with probability
/// `(time_since_rest - 72000) / time_since_rest`. 0 before that.
pub fn phantom_spawn_chance(time_since_rest: u64) -> f64 {
    if time_since_rest < INSOMNIA_TICKS {
        return 0.0;
    }
    let t = time_since_rest as f64;
    ((t - INSOMNIA_TICKS as f64) / t).clamp(0.0, 1.0)
}

/// XP dropped on death: `level * 7`, capped at 100, unless
/// keepInventory.
pub fn death_xp_drop(level: i32, keep_inventory: bool) -> i32 {
    if keep_inventory || level <= 0 {
        0
    } else {
        level.saturating_mul(7).min(100)
    }
}

/// Candidate wake positions around a bed (feet cell), vanilla
/// preference order: sides, diagonals, then on top of the bed.
/// Coordinator picks the first unobstructed (feet+head clear,
/// floor solid or the bed itself).
fn sleep_wake_candidate_array(bed: BlockPos) -> [BlockPos; 9] {
    let (x, y, z) = bed;
    // Saturating: a corrupt/restored bed at an i32 extreme
    // overflowed `x + 1` (panic in debug, wrap to the
    // opposite world edge in release).
    [
        (x.saturating_add(1), y, z), (x.saturating_sub(1), y, z),
        (x, y, z.saturating_add(1)), (x, y, z.saturating_sub(1)),
        (x.saturating_add(1), y, z.saturating_add(1)),
        (x.saturating_add(1), y, z.saturating_sub(1)),
        (x.saturating_sub(1), y, z.saturating_add(1)),
        (x.saturating_sub(1), y, z.saturating_sub(1)),
        (x, y.saturating_add(1), z),
    ]
}

pub fn sleep_wake_candidates(bed: BlockPos) -> Vec<BlockPos> {
    sleep_wake_candidate_array(bed).into()
}

/// First unobstructed wake candidate, or `None` when every side
/// is blocked (coordinator then wakes on the bed, as vanilla).
/// Scans the stack array directly: routing through
/// `sleep_wake_candidates` heap-allocated a 9-cell Vec on every
/// wake just to discard it after the first free cell.
pub fn sleep_wake_position(
    bed: BlockPos,
    blocked: &dyn Fn(BlockPos) -> bool,
) -> Option<BlockPos> {
    sleep_wake_candidate_array(bed)
        .into_iter()
        .find(|p| !blocked(*p))
}

impl Player {
    pub fn effect_level(&self, name: &str) -> i32 {
        // Restored state can bypass apply_effect's clamp, and
        // an expired entry (0 / corrupt < -1, only reachable
        // via restore or a direct write -- apply_effect's
        // 0-duration arm removes) is not an active effect:
        // counting it kept slow-falling / blindness /
        // water-breathing / fire-resistance gates closed
        // until the next tick happened to expire it.
        self.effects.get(name)
            .filter(|(_, ticks)| *ticks == -1 || *ticks > 0)
            .map(|(a, _)| (*a).clamp(0, 255) + 1)
            .unwrap_or(0)
    }
    pub fn has_effect(&self, name: &str) -> bool {
        self.effect_level(name) > 0
    }
    pub fn max_health(&self) -> f32 {
        // Velors player-health owner: corrupt override falls back
        // to the vanilla base, health boost adds 4/level, and the
        // result clamps to the attribute range.
        velors_world::player_health::bedrock_max_health(
            self.state.attr_overrides.get("max_health").copied(),
            self.effect_level("health_boost"))
    }

    /// Velors `LivingEntity.onAttributeUpdated` consequences for an
    /// already-stored attribute change, owned by
    /// `velors_world::attribute_updates`: lowered max_health /
    /// max_absorption clamp health / the absorption pool, scale
    /// refreshes `dimensions`, waypoint_transmit_range toggles
    /// tracking. Callers: the server's SetAttribute arm and the
    /// health-boost removal paths (max_health drops there too).
    pub fn on_attribute_updated(&mut self, name: &str) {
        // Value queries and the pending-queue refresh are owned by
        // `velors_world::live_attribute_updates` (Velors
        // `getAttributeValue` / `refreshAttributes` over the stored
        // Bedrock override map); this caller only supplies fields.
        use velors_world::live_attribute_updates::bedrock_value;
        let max_health = self.max_health() as f64;
        let max_absorption = bedrock_value(
            &self.state.attr_overrides, "max_absorption", 0.0)
            .max(0.0);
        let scale =
            bedrock_value(&self.state.attr_overrides, "scale", 1.0);
        let waypoint_range = bedrock_value(
            &self.state.attr_overrides, "waypoint_transmit_range", 0.0);
        let mut world =
            velors_world::attribute_updates::BedrockAttributeUpdate {
                health: &mut self.state.health,
                absorption: &mut self.absorption,
                max_health,
                max_absorption,
                scale,
                waypoint_range,
                dimensions: &mut self.dimensions,
                waypoint_tracked: &mut self.waypoint_tracked,
            };
        // Drain the live map's pending update queue (the write that
        // stored this base queued it); a consequence with no stored
        // write behind it (health-boost removal) dispatches by name.
        let mut pending = self.state.attr_overrides.take_updates();
        if pending.is_empty() {
            pending.push(name.to_string());
        }
        velors_world::live_attribute_updates::bedrock_refresh(
            &mut pending, &mut world);
    }
    /// Heal up to max health; returns the amount actually healed.
    pub fn heal(&mut self, amount: f32) -> f32 {
        // Velors `player_health` owns the guards + heal dispatch
        // (finite positive amount, dead/unspawned refusal, corrupt
        // health from 0, cap never lowers health); see
        // `bedrock_heal`. Respawn sets health directly.
        let max = self.max_health();
        velors_world::player_health::bedrock_heal(
            &mut self.state.health, &mut self.absorption, max,
            self.dead, self.spawned, amount)
    }
    /// Vanilla effect merge: stronger replaces (weaker-but-longer
    /// goes hidden), equal amplifier extends, weaker-but-longer is
    /// stored hidden and promoted on expiry. Instant health/damage
    /// apply immediately instead of being stored. Duration -1 is
    /// infinite (Velors `status_effect::infinite`); 0 (or a
    /// corrupt < -1) removes, matching `/effect ... 0` clearing.
    /// The single hidden slot cannot hold Velors's hidden
    /// chain: a weaker-but-longer effect behind an existing
    /// hidden one is dropped instead of evicting the stronger
    /// hidden effect (the old duration-only replace did evict).
    pub fn apply_effect(
        &mut self,
        name: &str,
        amplifier: i32,
        ticks: i64,
    ) -> EffectOutcome {
        // Bedrock amplifier range is 0..=255; an unclamped
        // command/restored value overflowed `amplifier + 1`
        // in the instant-effect arms below (panic in debug,
        // wrap to negative heal/damage in release).
        let amplifier = amplifier.clamp(0, 255);
        // The 0 / corrupt < -1 removal contract runs first:
        // the instant arms used to bypass it, so a
        // 0-duration grant (the `/effect ... 0` clear form)
        // healed / damaged instead of removing nothing.
        if ticks == 0 || ticks < -1 {
            return if self.remove_effect(name).is_some() {
                EffectOutcome::Removed
            } else {
                EffectOutcome::KeptExisting
            };
        }
        match name {
            "instant_health" => {
                return EffectOutcome::InstantHeal(
                    self.heal(4.0 * (amplifier + 1) as f32));
            }
            "instant_damage" => {
                // No instant hit on a corpse / pre-spawn
                // (cont. 17): the amount is routed through
                // damage_player, whose can_take_damage gate
                // now refuses both, so reporting the full
                // amount claimed damage that never lands.
                // Instant health needs no twin gate here:
                // heal() itself refuses both and reports 0.
                // Timed effects stay ungated (join restore /
                // command grants are stored, then tick).
                let amount = if self.dead || !self.spawned {
                    0.0
                } else {
                    6.0 * (amplifier + 1) as f64
                };
                return EffectOutcome::InstantDamage(amount);
            }
            _ => {}
        }
        // The merge itself is Velors's `LivingEntity.addEffect`
        // lifecycle, via the Bedrock adapter in
        // `velors_world::active_effects::bedrock_add_effect`
        // (single hidden slot, i64 durations, raw stored
        // amplifiers, expired-entry cleanup). This caller only
        // grants the absorption pool when the application lands
        // active; the instant arms above stay here because they
        // need player fields.
        use velors_world::active_effects::BedrockEffectOutcome as M;
        let add = velors_world::active_effects::bedrock_add_effect(
            &mut self.effects,
            &mut self.hidden_effects,
            name,
            amplifier,
            ticks,
        );
        if add.refresh_absorption && name == "absorption" {
            self.absorption = crate::inventory::items::grant_absorption(
                self.absorption, add.active_amplifier);
        }
        match add.outcome {
            M::Applied => EffectOutcome::Applied,
            M::ReplacedStronger => EffectOutcome::ReplacedStronger,
            M::Extended => EffectOutcome::Extended,
            M::StoredHidden => EffectOutcome::StoredHidden,
            M::KeptExisting => EffectOutcome::KeptExisting,
        }
    }

    /// Remove an effect, promoting any hidden weaker one.
    /// Returns (removed, promoted). The removal/promotion itself
    /// is Velors's `LivingEntity.removeEffect` lifecycle via
    /// `velors_world::active_effects::bedrock_remove_effect`;
    /// this caller only performs the absorption / max-health
    /// side effects.
    pub fn remove_effect(
        &mut self,
        name: &str,
    ) -> Option<((i32, i64), Option<(i32, i64)>)> {
        let (removed, promoted) =
            velors_world::active_effects::bedrock_remove_effect(
                &mut self.effects,
                &mut self.hidden_effects,
                name,
            )?;
        if name == "absorption" {
            self.absorption = match promoted {
                Some((amp, _)) => crate::inventory::items::grant_absorption(
                    self.absorption, amp),
                // No active effect backs the hearts either: they
                // outlived the clear that dropped the effect.
                None => 0.0,
            };
        }
        if name == "health_boost" {
            self.on_attribute_updated("max_health");
        }
        Some((removed, promoted))
    }

    /// Clear every effect (milk). Returns the names that were
    /// active, so the server can send MobEffect-remove packets.
    /// Velors's `removeAllEffects` via
    /// `velors_world::active_effects::bedrock_clear_effects`
    /// owns the clearing (hidden state included); this caller
    /// only resets the absorption pool / max-health.
    pub fn clear_effects(&mut self) -> Vec<String> {
        let names = velors_world::active_effects::bedrock_clear_effects(
            &mut self.effects,
            &mut self.hidden_effects,
        );
        self.absorption = 0.0;
        self.on_attribute_updated("max_health");
        names
    }

    /// Add an arbitrary exhaustion amount (survival/adventure
    /// only; capped at 40: uncapped exhaustion would drain many
    /// hunger points in one tick after e.g. a long sprint-swim).
    /// Gameplay owns the Velors call (`exhaustion_after`); the
    /// stored value is invariant-clamped first, exactly as
    /// `exhaustion_charge_plan` does, so a corrupt restore
    /// cannot poison the drain. Named actions should prefer
    /// the `note_*` charges below (the charge plan); this stays
    /// for amount-driven callers (Hunger effect).
    pub fn add_exhaustion(&mut self, amount: f32) {
        // A corpse accrues no exhaustion (the Hunger effect
        // tick is already dead-gated; a direct caller was
        // not), and neither does an unspawned player (cont.
        // 16, like the named charges). Sleeping stays
        // ungated: the Hunger effect ticks in bed.
        if amount > 0.0 && !self.dead && self.spawned {
            let current = if self.state.exhaustion.is_finite() {
                self.state.exhaustion.clamp(0.0, 40.0)
            } else {
                0.0
            };
            self.state.exhaustion = gm::exhaustion_after(
                current, amount, !self.rules().hunger_drains);
        }
    }

    /// One named exhaustion charge through gameplay's
    /// `exhaustion_charge_plan` (amounts are this file's
    /// `EXHAUSTION_*` constants, read by the plan). Difficulty /
    /// riding only gate the distance charges, which pass their
    /// real values at the `tick_survival` site; the fixed
    /// charges here are difficulty/riding-independent, as live.
    /// Returns whether exhaustion actually rose (false at the
    /// 40 cap and in hunger-drain-exempt modes), so combat
    /// callers can tell a charged hit from a gated one.
    fn charge_exhaustion(
        &mut self, charge: gm::ExhaustionCharge,
    ) -> bool {
        // Exertion charges (jump/attack/break) accrue neither
        // in bed nor on a corpse (a direct dead=true write
        // bypassing on_death still charged them). Damage
        // taken is not the sleeper's exertion -- the hit wakes
        // them -- so it charges in bed too; only the corpse
        // gate applies (callers note the hit before death
        // handling sets `dead`, see `note_damage_taken_amount`).
        // The Hunger effect's amount-driven `add_exhaustion`
        // is not exertion and stays ungated.
        if self.dead
            || (self.sleeping
                && charge != gm::ExhaustionCharge::DamageTaken)
        {
            return false;
        }
        // Same invariant clamp the plan applies, so a corrupt
        // stored value does not mask a real charge.
        let before = if self.state.exhaustion.is_finite() {
            self.state.exhaustion.clamp(0.0, 40.0)
        } else {
            0.0
        };
        self.state.exhaustion = gm::exhaustion_charge_plan(
            self.state.exhaustion, self.state.gamemode, 1, false,
            charge);
        self.state.exhaustion > before
    }

    /// Typed eating state (see [`EatingState`]); `None` when
    /// not eating/drinking.
    pub fn eating_state(&self) -> Option<EatingState> {
        self.eating.as_ref()
            .map(|(name, finish)| EatingState::parse(name, *finish))
    }
    pub fn is_eating(&self) -> bool {
        self.eating.is_some()
    }
    /// Start eating `item_name` finishing at `finish_tick`.
    /// One use at a time (vanilla): refuses when already
    /// eating or when the gamemode/death gate forbids item
    /// use, and starting clears shield/bow-draw so the
    /// using-item metadata can never show two uses at once.
    /// Food-hunger gating stays with the caller
    /// (`can_eat_difficulty`). Returns the started state.
    pub fn start_eating(
        &mut self, item_name: &str, finish_tick: u64,
    ) -> Option<EatingState> {
        // Sleeping is not item use either (begin_sleep now
        // clears an in-progress eat; starting one in bed
        // re-created it and completed under the covers).
        if self.eating.is_some() || self.sleeping
            || !self.can_use_item()
        {
            return None;
        }
        self.clear_blocking();
        self.bow_draw_tick = None;
        self.eating = Some((item_name.to_string(), finish_tick));
        self.eating_state()
    }
    /// Start drinking a potion by Bedrock aux (the
    /// `potion#<aux>` storage encoding, owned here now).
    pub fn start_drinking_potion(
        &mut self, aux: u32, finish_tick: u64,
    ) -> Option<EatingState> {
        self.start_eating(&format!("potion#{aux}"), finish_tick)
    }
    /// Cancel eating/drinking (release early, interrupt):
    /// returns what was cancelled so the server can send
    /// CompletedUsingItem for `item_name` BEFORE broadcasting
    /// the cleared pose. `None` = was not eating.
    pub fn cancel_eating(&mut self) -> Option<EatingState> {
        self.eating.take()
            .map(|(name, finish)| EatingState::parse(&name, finish))
    }
    /// Take the eating state iff it is due at `now`
    /// (completion path); not-yet-due state is left running.
    pub fn take_eating_if_due(
        &mut self, now: u64,
    ) -> Option<EatingState> {
        if self.sleeping || !self.spawned {
            // A direct `eating = Some(..)` write in bed (the
            // live server eat-start bypasses `start_eating`)
            // must not complete under the covers before the
            // sleeping tick clears it; drop it here so it
            // cannot resurrect on waking either. Same for a
            // pre-spawn write (cont. 16): it must not
            // complete into the spawn state.
            self.eating = None;
            return None;
        }
        if self.eating_state().map(|e| e.due(now)) == Some(true) {
            self.cancel_eating()
        } else {
            None
        }
    }
    /// Item-use metadata flags (see [`UseItemMeta`]); the one
    /// derivation `sync_state` writes into `PlayerState`.
    pub fn use_item_meta(&self) -> UseItemMeta {
        // Pose the three states as Velors does (shield
        // Block, bow Bow, eating Item) and read the wire
        // flags from the pose — `ArmPose::bedrock_flags`
        // is the single owner, shared with
        // `animations::PoseState::apply_use`; the former
        // local eating|bow|blocking derivation is deleted.
        // Eating is bedrock_flags' eat/drink input (Item
        // pose alone raises no flag).
        use velors_core::arm_pose::ArmPose;
        use velors_world::inventory_use::BedrockActiveUse;
        let eating = self.eating.is_some();
        let drawing_bow = self.bow_draw_tick.is_some();
        // One active use, arbitrated by Velors inventory_use
        // (blocking > bow > eating, off-hand bit for shield);
        // the former local priority chain is deleted.
        let use_flags = velors_world::inventory_use::bedrock_use_flags(
            eating,
            drawing_bow,
            self.blocking,
            self.blocking_hand == Some(ShieldHand::Offhand),
        );
        let pose = match use_flags.active {
            BedrockActiveUse::Blocking => ArmPose::Block,
            BedrockActiveUse::DrawingBow => ArmPose::Bow,
            BedrockActiveUse::Eating => ArmPose::Item,
            BedrockActiveUse::None => ArmPose::Empty,
        };
        let (using_item, blocking) = pose.bedrock_flags(eating);
        UseItemMeta { using_item, blocking, eating, drawing_bow }
    }

    /// Eat gate through gameplay's `eat_plan` (gate half, zero
    /// nutrition): invulnerable (creative) or always-edible food
    /// (golden apple, chorus fruit, ...) bypasses the hunger<20
    /// requirement; dead/spectator never eat. Difficulty 1 =
    /// the non-peaceful gate; see `can_eat_difficulty`.
    pub fn can_eat(&self, always_edible: bool) -> bool {
        self.can_eat_difficulty(always_edible, 1)
    }

    /// Eat gate with difficulty, via `eat_plan`: Bedrock
    /// peaceful lets any food be eaten at any hunger (wiki
    /// Food), like creative; unknown difficulty (> 3) keeps
    /// the non-peaceful gate. Server eating should call this
    /// (or `apply_eat_plan` at completion) with the world
    /// difficulty.
    pub fn can_eat_difficulty(
        &self, always_edible: bool, difficulty: i32,
    ) -> bool {
        // Sleeping gate here, not only in `start_eating`:
        // the live server eat-start checks this gate and
        // then writes `eating = Some(..)` directly, so a
        // sleeper passed it and ate in bed. Spawn gate too
        // (cont. 16): the same direct write pre-spawn ate
        // before the player was in the world.
        self.spawned && !self.sleeping && gm::eat_plan(
            self.state.gamemode, self.dead, difficulty,
            self.state.hunger, self.state.saturation,
            always_edible, 0, 0.0)
            .is_some()
    }

    /// Gated eat completion through gameplay's `eat_plan`:
    /// re-checks the gate at completion and applies
    /// hunger/saturation in one plan. `None` = refused (the
    /// caller must not consume the item or grant its effects);
    /// state is untouched then.
    pub fn apply_eat_plan(
        &mut self, always_edible: bool, difficulty: i32,
        nutrition: i32, saturation: f32,
    ) -> Option<(f32, f32)> {
        if self.sleeping || !self.spawned {
            // Completion re-check includes bed: an eat that
            // somehow started (or was written directly)
            // before/during sleep grants no nutrition there;
            // pre-spawn likewise (cont. 16).
            return None;
        }
        let plan = gm::eat_plan(
            self.state.gamemode, self.dead, difficulty,
            self.state.hunger, self.state.saturation,
            always_edible, nutrition, saturation)?;
        self.state.hunger = plan.hunger;
        self.state.saturation = plan.saturation;
        Some((plan.hunger, plan.saturation))
    }

    /// Apply eaten food to hunger/saturation unconditionally
    /// (hunger capped 20, saturation capped at the new hunger
    /// level, via gameplay `food_after_eat` -- the same Velors
    /// `eat_properties` call `eat_plan` funnels through).
    /// Returns the new (hunger, saturation). For already-gated
    /// or gate-exempt callers only (server eat completion after
    /// `can_eat_difficulty`, Saturation effect, peaceful
    /// refill); new gated callers use `apply_eat_plan`.
    /// Dead / unspawned still refuse here (cont. 17): the
    /// server eat completion takes `eating` directly with no
    /// completion re-check, so a player who died (or had not
    /// spawned) mid-eat refilled hunger on the corpse /
    /// spawn state. Sleeping is deliberately NOT gated:
    /// the Saturation effect ticks in bed through this same
    /// funnel and must keep applying there, so the in-bed
    /// eat-completion re-check stays a server-lane hook
    /// (adopt `take_eating_if_due` / `apply_eat_plan`).
    pub fn eat_food(
        &mut self, nutrition: i32, saturation: f32,
    ) -> (f32, f32) {
        if self.dead || !self.spawned {
            return (self.state.hunger, self.state.saturation);
        }
        let (hunger, saturation) = gm::food_after_eat(
            self.state.hunger, self.state.saturation,
            nutrition, saturation);
        self.state.hunger = hunger;
        self.state.saturation = saturation;
        (hunger, saturation)
    }

    /// Sprint/swim manoeuvre gate via gameplay
    /// `enough_food_for_manoeuvres`: hunger > 6 (integer
    /// points), or flight ability. The mayfly *ability*
    /// (creative / spectator), not currently-flying: a creative
    /// player on the ground at hunger <= 6 still passes, as
    /// vanilla sprint does.
    pub fn enough_food_for_manoeuvres(&self) -> bool {
        let rules = self.rules();
        gm::enough_food_for_manoeuvres(
            self.state.hunger, rules.can_fly || rules.forced_fly)
    }
    /// Jump exhaustion (0.05, sprint-jump 0.2): the physics
    /// jump arm is the live caller. Spawned-gated like the
    /// combat charges (cont. 10): a pre-spawn jump sample
    /// charged hunger the spawn state never spent. Returns
    /// whether exhaustion rose.
    pub fn note_jump(&mut self, sprinting: bool) -> bool {
        // Dead/sleeping gate beside the spawned one, before
        // the stat: `charge_exhaustion` already refused the
        // exertion charge for a corpse/sleeper and returned
        // false, but the stat increment ahead of it still
        // counted a jump that never happened. Creative /
        // at-cap jumps still count -- the stat is gated on
        // eligibility, not on the charge result (false in
        // both of those live cases too).
        if !self.spawned || self.dead || self.sleeping {
            return false;
        }
        self.stats.custom("jump", 1);
        self.charge_exhaustion(if sprinting {
            gm::ExhaustionCharge::SprintJump
        } else {
            gm::ExhaustionCharge::Jump
        })
    }
    /// Combat exhaustion caller surface (server.rs owns the
    /// call sites; none are wired yet -- only
    /// `note_block_broken` has a production caller today).
    /// A landed melee hit costs the attacker 0.1 exhaustion,
    /// once per connecting swing, not per sweep target and
    /// not on a miss. This unconditional form is for callers
    /// that already know the hit dealt damage; callers
    /// holding the dealt amount use
    /// `note_attack_landed_amount`, which also refuses the
    /// zero-damage outcomes (shield block, hurt i-frames,
    /// cancelled hit) a bare swing check cannot tell apart.
    pub fn note_attack_landed(&mut self) {
        self.note_attack_landed_amount(1.0);
    }
    /// `note_attack_landed` gated on the damage the swing
    /// actually dealt (post i-frame/shield, as returned by
    /// the damage path): non-finite or <= 0 deals charge
    /// nothing, as do unspawned / dead / sleeping /
    /// spectator attackers; creative passes the attack gate
    /// but the charge plan drains no hunger there. Returns
    /// whether exhaustion rose.
    pub fn note_attack_landed_amount(
        &mut self, dealt: f64,
    ) -> bool {
        if !self.spawned
            || !dealt.is_finite()
            || dealt <= 0.0
            || !self.can_attack_mob()
        {
            return false;
        }
        self.charge_exhaustion(gm::ExhaustionCharge::AttackLanded)
    }
    /// Block-broken exhaustion (0.005), the one named charge
    /// with a production caller today. Spawned-gated like
    /// `note_jump`; returns whether exhaustion rose.
    pub fn note_block_broken(&mut self, block: &str) -> bool {
        // Same dead/sleeping gate as `note_jump`, before
        // the mined stat: the charge refused a corpse /
        // sleeper, the stat counted the break anyway.
        if !self.spawned || self.dead || self.sleeping {
            return false;
        }
        self.stats.add("mined", block, 1);
        self.charge_exhaustion(gm::ExhaustionCharge::BlockBroken)
    }
    /// Taking armor-reducible damage costs 0.1 exhaustion.
    /// Unconditional form for callers that already know
    /// damage got through; see `note_damage_taken_amount`.
    pub fn note_damage_taken(&mut self, cause: &str) {
        self.note_damage_taken_amount(cause, 1.0);
    }
    /// `note_damage_taken` gated on the damage that got
    /// through armor / shield / hurt i-frames (`dealt` is
    /// pre-absorption: a hit absorption fully eats still
    /// costs exhaustion, a shield-blocked or i-frame-filtered
    /// one deals 0 and costs none). Only causes whose
    /// `damage_profile` sets `exhaustion_applies`
    /// (armor-reducible: melee, projectile, explosion, fire,
    /// contact, ...; not fall/drown/magic/void/starve) charge.
    /// Call at the dealt point, before death handling sets
    /// `dead`: a lethal hit still charges, a corpse does not.
    /// A sleeping victim charges too (the hit wakes them);
    /// unspawned and modes that cannot take the cause
    /// (creative/spectator) do not. Returns whether
    /// exhaustion rose.
    pub fn note_damage_taken_amount(
        &mut self, cause: &str, dealt: f64,
    ) -> bool {
        if !self.spawned
            || !dealt.is_finite()
            || dealt <= 0.0
            || !self.can_take_damage(cause)
            || !damage_profile(cause).exhaustion_applies
        {
            return false;
        }
        self.charge_exhaustion(gm::ExhaustionCharge::DamageTaken)
    }

    /// Vanilla sprint gate via gameplay `can_sprint_plan`:
    /// hunger-drain-exempt modes always pass; otherwise enough
    /// food, not blind, not blocking. No dead check, as live
    /// (the tick force-stop runs only for a living player).
    pub fn can_sprint(&self) -> bool {
        // A sleeper never sprints (the tick also force-stops
        // the flag; this keeps external reads honest between
        // ticks), and neither does an unspawned player
        // (cont. 16). Dead stays ungated, as documented.
        self.spawned && !self.sleeping
            && gm::can_sprint_plan(
                self.state.gamemode, self.state.hunger,
                self.has_effect("blindness"), self.blocking)
    }
    pub fn effective_sprinting(&self) -> bool {
        self.state.sprinting && self.can_sprint()
    }

    /// Raise/lower the shield, recording hand + raise time.
    pub fn set_blocking(&mut self, hand: ShieldHand) {
        // Dead/spectator/sleeping cannot raise a shield
        // (same use-item gate as start_eating;
        // creative/adventure still can).
        if self.sleeping || !self.can_use_item() {
            self.clear_blocking();
            return;
        }
        // Axe-disabled shield (item_cooldowns, the one owner)
        // cannot be raised in either hand until it expires.
        if self.item_cooldowns.is_on_cooldown("minecraft:shield") {
            self.clear_blocking();
            return;
        }
        if !self.blocking || self.blocking_hand != Some(hand) {
            self.blocking_since = Some(Instant::now());
        }
        // One use at a time, both directions: start_eating
        // already clears blocking, but a shield raise during
        // eating/bow-draw left both uses live and synced the
        // eating + blocking metadata together. Only a
        // successful raise ends the other use -- the gated
        // returns above must not cancel an eat.
        self.eating = None;
        self.bow_draw_tick = None;
        self.blocking = true;
        self.blocking_hand = Some(hand);
    }
    pub fn clear_blocking(&mut self) {
        self.blocking = false;
        self.blocking_since = None;
        self.blocking_hand = None;
    }
    /// Shield is up, the 5-tick raise delay passed, and the shield
    /// is still in the recorded hand. Direct `blocking = true`
    /// assignment (old server code) counts as already raised.
    pub fn shield_ready(&self) -> bool {
        if !self.blocking
            || self.sleeping
            || !self.can_use_item()
            || self.item_cooldowns.is_on_cooldown("minecraft:shield")
        {
            // Not raised, or axe-disabled mid-block: the disable
            // lives only in item_cooldowns (no separate timer).
            return false;
        }
        // Raise delay from Velors's shield BlockingRules
        // (0.25s = 5 ticks), not a local constant; eligibility
        // itself is Velors's item_use blocking query, fed the
        // elapsed ticks since the raise (a direct
        // `blocking = true` assignment with no raise time counts
        // as already raised, i.e. elapsed == delay).
        let delay_ticks = crate::velors_adapter::shield_rules()
            .delay_ticks()
            .max(0);
        let elapsed_ticks = match self.blocking_since {
            Some(since) => i32::try_from(since.elapsed().as_millis() / 50)
                .unwrap_or(i32::MAX),
            None => delay_ticks,
        };
        let Some(slot) = self.shield_slot() else {
            return false;
        };
        velors_world::item_use::bedrock_blocking_item(
            true,
            slot,
            Some(delay_ticks),
            elapsed_ticks,
        )
        .is_some()
    }
    pub fn shield_slot(&self) -> Option<SlotRef> {
        // Same guard as inventory's `shield_slot` (the
        // `None` arm below): present, count > 0, short
        // name `shield`. The recorded-hand arms read the
        // raw cell name only, so a ghost (count <= 0)
        // shield restored / written directly into the
        // hand still blocked attacks and read ready to
        // mob AI, while a bare `shield` stack was refused
        // here even though inventory resolves it.
        let is_shield = |s: Option<&ItemStack>| {
            s.filter(|s| s.count > 0)
                .map(|s| s.name.rsplit(':').next())
                == Some(Some("shield"))
        };
        match self.blocking_hand {
            Some(ShieldHand::Main) => {
                let slot = SlotRef::Inventory(self.selected_slot());
                is_shield(self.inv.get_ref(slot)).then_some(slot)
            }
            Some(ShieldHand::Offhand) => {
                is_shield(self.inv.offhand.first()
                    .and_then(|s| s.as_ref()))
                .then_some(SlotRef::Offhand)
            }
            None => self.inv.shield_slot(),
        }
    }
    fn selected_slot(&self) -> usize {
        self.inv.selected_slot % 9
    }
    /// Some(shield slot) when this attack is blocked: blockable
    /// cause, shield ready, attacker in the frontal 180-degree arc
    /// (unknown attacker position counts as frontal, e.g. an
    /// explosion centre the caller did not pass), not piercing.
    /// Verdict only; `apply_shield_block` is the mutating form the
    /// server damage path uses.
    pub fn shield_blocks_attack(
        &self,
        cause: &str,
        attacker_pos: Option<[f64; 3]>,
        piercing: bool,
    ) -> Option<SlotRef> {
        let (slot, bypass, source, position, yaw) =
            self.shield_block_inputs(cause, attacker_pos, piercing)?;
        Self::shield_block_dispatch(
            slot, bypass, piercing, source, position, yaw, 1.0,
            |_, _| {},
        )
        .map(|_| slot)
    }

    /// Apply one hit to a raised shield through Velors's
    /// item-blocking dispatch (`velors_world::item_blocking`):
    /// bypass/piercing gates, blocking angle from head yaw,
    /// `BlockingRules` resolve, then the shield takes the blocked
    /// amount as durability wear. Returns the blocked amount, or
    /// `None` when nothing blocks. The damage path carries no
    /// attacker identity, so the dispatch's `blockUsingItem`
    /// callback has no Bedrock surface here (axe-disable lives in
    /// the player-attack path, the ShieldBlocked cue server-side).
    pub fn apply_shield_block(
        &mut self,
        cause: &str,
        attacker_pos: Option<[f64; 3]>,
        piercing: bool,
        amount: f64,
    ) -> Option<f64> {
        let (slot, bypass, source, position, yaw) =
            self.shield_block_inputs(cause, attacker_pos, piercing)?;
        let inv = &mut self.inv;
        let stats = &mut self.stats;
        Self::shield_block_dispatch(
            slot, bypass, piercing, source, position, yaw, amount,
            |item, blocked| {
                // Velors `hurtBlockingItem` awards ITEM_USED
                // before the wear (a too-weak or shield-breaking
                // hit still counts); `Player::stats` is the sole
                // owner, so the inventory adapter's no-op award
                // is enacted here, only for a real shield stack.
                if let Some(stack) = inv.get_ref(item)
                    .filter(|st| st.count > 0
                        && st.name.rsplit(':').next() == Some("shield"))
                {
                    let name = stack.name.clone();
                    stats.award_item_used(&name);
                }
                inv.damage_shield_at(item, f64::from(blocked));
            },
        )
    }

    /// Bedrock gates the Velors dispatch reads off the living
    /// entity: alive, damage-taking mode, shield present and
    /// ready (raise delay, axe-disable cooldown). Also the
    /// fail-closed corrupt-input checks: a non-finite attacker
    /// position, own position, yaw, or pitch is not the
    /// unknown-position frontal case. With no attacker position
    /// the hit counts as frontal whatever the stored yaw says,
    /// so a neutral position/yaw pair feeds the dispatch.
    fn shield_block_inputs(
        &self,
        cause: &str,
        attacker_pos: Option<[f64; 3]>,
        piercing: bool,
    ) -> Option<(
        SlotRef,
        bool,
        Option<[f64; 3]>,
        (f32, f32, f32),
        f32,
    )> {
        if self.dead || !self.rules().takes_damage {
            return None;
        }
        let slot = self.shield_slot()?;
        if !self.shield_ready() {
            return None;
        }
        let bypass =
            piercing || !damage_profile(cause).shield_blockable;
        match attacker_pos {
            Some(from) => {
                if !from.iter().all(|v| v.is_finite())
                    || !pos_finite(self.state.position)
                    || !self.state.yaw.is_finite()
                    || !self.state.pitch.is_finite()
                {
                    return None;
                }
                Some((
                    slot,
                    bypass,
                    Some(from),
                    self.state.position,
                    self.state.yaw,
                ))
            }
            None => Some((slot, bypass, None, (0.0, 0.0, 0.0), 0.0)),
        }
    }

    fn shield_block_dispatch<H: FnMut(SlotRef, f32)>(
        slot: SlotRef,
        bypass: bool,
        piercing: bool,
        source: Option<[f64; 3]>,
        position: (f32, f32, f32),
        yaw: f32,
        amount: f64,
        hurt: H,
    ) -> Option<f64> {
        if !amount.is_finite() || amount <= 0.0 {
            return None;
        }
        use velors_core::geometry::Vec3 as HVec3;
        let mut world =
            velors_world::item_blocking::BedrockShieldBlock {
                item: Some(slot),
                rules: crate::velors_adapter::shield_rules(),
                bypass,
                piercing_arrow: piercing,
                direct_attacker: source.is_some(),
                source: source
                    .map(|from| HVec3::new(from[0], from[1], from[2])),
                head_yaw: yaw,
                position: HVec3::new(
                    f64::from(position.0),
                    f64::from(position.1),
                    f64::from(position.2),
                ),
                projectile: piercing,
                living_attacker: source.is_some(),
                hurt,
                block_using: |_, _| {},
            };
        // A finite hit past f32::MAX still blocks (and breaks
        // the shield) instead of casting to infinity.
        let blocked = world.apply(amount.min(f64::from(f32::MAX)) as f32);
        (blocked > 0.0).then(|| f64::from(blocked).min(amount))
    }

    /// Hurt i-frames: within 10 ticks of a hit, only the excess of
    /// a strictly bigger raw hit lands. Returns the raw amount to
    /// feed into armor reduction (0 = fully absorbed by i-frames).
    /// Void/starve bypass and do not open a window. An
    /// unspawned / dead player, or a mode that cannot take
    /// the cause (creative/spectator, void/kill excepted),
    /// filters to 0 and opens no window: the server damage
    /// path already returns before calling this, but a direct
    /// caller opened a 10-tick window on a creative player
    /// that a switch to survival then inherited, eating the
    /// first real hit. A sleeping victim still filters (the
    /// hit wakes them; the server wakes before this call).
    pub fn hurt_frame_filter(&mut self, amount: f64, cause: &str) -> f64 {
        if !amount.is_finite() || amount <= 0.0
            || !self.spawned
            || !self.can_take_damage(cause)
        {
            return 0.0;
        }
        if !damage_profile(cause).hurt_frames_apply {
            return amount;
        }
        // The cooldown decision is Velors's hurtServer slice
        // (living_hurt::bedrock_hurt_frame drives the copied
        // select_equipment_hurt); an excess hit no longer
        // refreshes the window, as in vanilla.
        let frame = velors_world::living_hurt::bedrock_hurt_frame(
            self.hurt_invuln_ticks,
            self.last_hurt_amount as f32,
            amount as f32,
        );
        self.hurt_invuln_ticks = frame.cooldown_ticks;
        self.last_hurt_amount = frame.last_hurt as f64;
        frame.dealt as f64
    }

    pub fn reset_fall_tracking(&mut self) {
        self.fall_peak_y = None;
        self.fall_airborne = false;
        self.fall_distance = 0.0;
    }
    /// Teleport/dimension change/respawn: no fall, no exhaustion
    /// distance charge across the jump, shield and sleep cleared.
    pub fn note_teleport(&mut self) {
        self.reset_fall_tracking();
        // Queued landing damage belongs to the old position:
        // it must not land after a teleport/respawn/dimension
        // change (reset_fall_tracking alone left it queued).
        self.last_fall_damage = 0;
        // Support belongs to the old position/dimension.
        self.ground = velors_world::ground_support::GroundState::default();
        self.last_exhaustion_pos = None;
        self.soul_speed_durability.reset();
        self.clear_blocking();
        self.wake_up();
    }

    /// Feed one authoritative position sample (accepted client
    /// position, legacy MovePlayer, idle physics, or the survival
    /// tick). Tracks peak-Y while airborne; on the grounded
    /// transition queues landing damage into `last_fall_damage`
    /// and returns the amount queued by this sample.
    pub fn observe_authoritative_position(
        &mut self,
        world: &dyn BlockAccess,
        pos: Vec3,
        on_ground: bool,
    ) -> i32 {
        self.observe_position(world, pos, on_ground, true)
    }

    /// `track_peak` is false for physics-predicted samples
    /// while auth input is driving: prediction can rise above
    /// every position the client actually occupied (velocity
    /// derived from a teleport resync jump), inventing fall
    /// height and +1 damage on exact-height falls. Predicted
    /// samples may still queue the landing; the peak comes
    /// only from accepted client / idle-simulated positions.
    pub fn observe_position(
        &mut self,
        world: &dyn BlockAccess,
        pos: Vec3,
        on_ground: bool,
        track_peak: bool,
    ) -> i32 {
        if self.dead
            || self.sleeping
            || !self.spawned
            || !pos_in_world(pos)
            || self.abilities().invulnerable
            || self.state.flying
            || self.gliding
            || self.riding.is_some()
            || self.has_effect("slow_falling")
            || self.has_effect("levitation")
        {
            // Non-finite / out-of-world sample included: a
            // NaN peak would
            // otherwise stick in fall_peak_y and silently eat
            // (or invent) every later landing. Queued landing
            // damage is dropped too: mounting / gliding / slow
            // falling / dying between the landing and the
            // survival tick must not let the stale hit land
            // after dismount or respawn. Sleeping likewise: a
            // sleeper is in bed, so an airborne/landing sample
            // in bed (auth movement has no sleeping gate)
            // queued fall damage the survival tick then
            // drained under the covers. Unspawned likewise
            // (cont. 16): a movement sample racing the spawn
            // burst tracked a peak / queued a landing the
            // spawn state never fell.
            self.reset_fall_tracking();
            self.last_fall_damage = 0;
            return 0;
        }
        if on_ground && !self.fall_airborne {
            // Steady grounded sample (the dominant tick /
            // movement case): both paths below converge on
            // exactly this state -- the fall-reset arm sets
            // peak = pos.y, airborne = !on_ground = false,
            // distance 0 and returns 0, and the grounded arm
            // queues nothing when no fall was in progress
            // and sets the same three fields. Scanning the
            // body columns (a `block_name` query plus a
            // fall-reset probe per overlapped cell) only to
            // discard the answer taxed every grounded
            // sample; `last_fall_damage` is deliberately
            // untouched, as both old arms left it.
            self.fall_peak_y = Some(pos.1);
            self.fall_airborne = false;
            self.fall_distance = 0.0;
            return 0;
        }
        let feet = (
            pos.0.floor() as i32,
            pos.1.floor() as i32,
            pos.2.floor() as i32,
        );
        let feet_block = world.block_name(feet.0, feet.1, feet.2, self.dimension);
        // Fall-reset contact only in cells the pose AABB spans:
        // a ladder/vine in the cell above a crawling player is
        // not being climbed and must not eat the fall. Every
        // overlapped column counts (the 0.6-wide AABB straddling
        // a cell edge half in water / cobweb is in it, exactly
        // as contact damage already samples); the landing
        // surface below stays the centre column, as vanilla.
        let body_top_y = (pos.1 + self.collision_height() as f32
            - 0.001)
            .floor() as i32;
        let half = self.collision_width() as f32 / 2.0;
        let min_x = (pos.0 - half).floor() as i32;
        let max_x = (pos.0 + half - 0.001).floor() as i32;
        let min_z = (pos.2 - half).floor() as i32;
        let max_z = (pos.2 + half - 0.001).floor() as i32;
        let in_fall_reset = (min_x..=max_x).any(|x| {
            (min_z..=max_z).any(|z| {
                (feet.1..=body_top_y.max(feet.1)).any(|y| {
                    is_fall_reset_block(
                        &world.block_name(x, y, z, self.dimension))
                })
            })
        });
        if in_fall_reset {
            // Water/cobweb/ladder/...: fall distance resets here.
            self.fall_peak_y = Some(pos.1);
            self.fall_airborne = !on_ground;
            self.fall_distance = 0.0;
            return 0;
        }
        if on_ground {
            let mut queued = 0;
            if self.fall_airborne {
                if let Some(peak) = self.fall_peak_y {
                    // A predicted landing sample can sit below
                    // the surface it landed on (penetration
                    // before the grounded probe fires); vanilla
                    // fall distance ends at the surface, so a
                    // feet cell that is a full solid cube means
                    // the surface is its top, not pos.y inside
                    // it. Partial shapes (slab/bed/hay) keep
                    // their fractional landing height.
                    let landing_y = if pos.1.fract() != 0.0
                        && block_collision_boxes(&feet_block)
                            .is_none()
                        && world.is_solid(
                            feet.0, feet.1, feet.2, self.dimension)
                    {
                        feet.1 as f32 + 1.0
                    } else {
                        pos.1
                    };
                    // Eye-height conversion leaves a ~0.001
                    // epsilon on accepted client positions
                    // (peak 14.001 for an exact 10-block fall,
                    // reproduced live); ceil() must not turn
                    // that into +1 damage. Snap a distance
                    // within 0.01 above an integer down to it.
                    let raw_dist = peak - landing_y;
                    let dist = if raw_dist > 0.0
                        && raw_dist.fract() < 0.01
                    {
                        raw_dist.floor()
                    } else {
                        raw_dist
                    };
                    // Landing surface is Velors's supporting
                    // block (ground_support::GroundState, set by
                    // the physics step that landed), proximity-
                    // checked so a stale support from before a
                    // fall cannot name the landing block; the
                    // centre column below the feet is only the
                    // fallback for samples that never ran
                    // physics. The feet cell itself still wins
                    // for beds/hay slabs the player ends up
                    // standing in.
                    let below = match self.ground.supporting_block {
                        Some(support)
                            if support_near(support, feet) =>
                        {
                            world.block_name(
                                support.x, support.y, support.z,
                                self.dimension)
                        }
                        _ => world.block_name(
                            feet.0, feet.1 - 1, feet.2, self.dimension),
                    };
                    let landing = if matches!(
                        short_block(&below),
                        "hay_block" | "honey_block" | "bed" | "slime_block"
                        | "pointed_dripstone"
                    ) {
                        below.as_ref()
                    } else if matches!(
                        short_block(&feet_block),
                        "hay_block" | "honey_block" | "bed" | "slime_block"
                        | "pointed_dripstone"
                    ) {
                        feet_block.as_ref()
                    } else {
                        below.as_ref()
                    };
                    queued = fall_damage_amount(
                        dist,
                        Some(landing),
                        self.effect_level("jump_boost"),
                        false,
                        self.state.sneaking,
                    );
                    if queued > 0 {
                        // Saturating: a corrupt queued value
                        // at i32::MAX overflowed on the next
                        // landing (panic in debug).
                        self.last_fall_damage = self
                            .last_fall_damage
                            .saturating_add(queued);
                    }
                }
            }
            self.fall_peak_y = Some(pos.1);
            self.fall_airborne = false;
            self.fall_distance = 0.0;
            queued
        } else {
            let peak = if track_peak {
                self.fall_peak_y.unwrap_or(pos.1).max(pos.1)
            } else {
                // Predicted sample: never raise the peak above
                // authoritative positions (see observe_position).
                self.fall_peak_y.unwrap_or(pos.1)
            };
            self.fall_peak_y = Some(peak);
            self.fall_airborne = true;
            self.fall_distance = (peak - pos.1).max(0.0);
            0
        }
    }

    /// Enter a bed: sleeping state + insomnia reset. Spawnpoint
    /// setting stays with the server (bed validation there).
    pub fn begin_sleep(&mut self, bed: BlockPos) {
        if !self.rules().can_sleep || self.dead || !self.spawned
            || self.riding.is_some()
        {
            // Spectator cannot use a bed (072); neither can a
            // corpse, a rider or an unspawned player (vanilla
            // bed entry requires a living, unmounted player;
            // a pre-spawn entry left the spawn burst carrying
            // the sleeping flag and a stale bed position).
            return;
        }
        if self.sleeping {
            // Already in bed: re-entry must not restart the
            // 101-tick skip timer.
            return;
        }
        self.sleeping = true;
        self.sleep_ticks = 0;
        self.bed_position = Some(bed);
        self.stats.reset("custom", "minecraft:time_since_rest");
        // Entering bed ends any fall in progress: a pre-bed
        // peak / queued landing otherwise survived the night
        // and queued damage on the first awake sample.
        self.reset_fall_tracking();
        self.last_fall_damage = 0;
        self.clear_sleep_exclusive_state();
    }
    /// Action poses / item use that cannot coexist with
    /// sleeping: shield, eating, bow-draw, fishing, sprint,
    /// sneak, glide/swim/crawl, flight and any block-break
    /// in progress. Entering bed ends them (like the spectator
    /// transition: eating/bow-draw/fishing otherwise
    /// completed from inside the bed, mining kept
    /// progressing on the server break tick, and a mid-swim
    /// entry kept broadcasting the swimming flag from under
    /// the covers), and the same clear runs on the sleeping
    /// tick and on waking, because auth-input pose flags
    /// and direct item-use / break-target writes in
    /// server.rs have no sleeping gate and re-set them
    /// mid-sleep. Returns whether anything was cleared.
    fn clear_sleep_exclusive_state(&mut self) -> bool {
        // Flight too (creative entering bed mid-flight kept
        // the toggle through the night and woke flying);
        // spectator forced flight is abilities-derived, not
        // a pose, and stays.
        let drop_flight =
            self.state.flying && !self.is_spectator();
        let had = self.blocking
            || self.eating.is_some()
            || self.bow_draw_tick.is_some()
            || self.fishing.is_some()
            || self.state.sprinting
            || self.state.sneaking
            || self.gliding
            || self.swimming
            || self.crawling
            || drop_flight
            || self.break_target.is_some();
        self.clear_blocking();
        self.eating = None;
        self.bow_draw_tick = None;
        self.fishing = None;
        self.state.sprinting = false;
        self.state.sneaking = false;
        self.gliding = false;
        self.swimming = false;
        self.crawling = false;
        if drop_flight {
            self.state.flying = false;
        }
        // Whole break pair, as death/spectator clear it: a
        // stale name/runtime outliving the target could
        // re-arm break fx on waking.
        self.break_target = None;
        self.break_progress = 0.0;
        self.break_speed = 0.0;
        self.break_block_name = None;
        self.break_block_runtime = None;
        had
    }
    /// Leave the bed (damage, morning, teleport, death).
    /// Returns true when the player was sleeping. Poses/use
    /// re-set during sleep are dropped here too, so they
    /// cannot resurrect on waking between sleeping ticks;
    /// a non-sleeping call (note_teleport) clears nothing.
    pub fn wake_up(&mut self) -> bool {
        let was = self.sleeping;
        self.sleeping = false;
        self.sleep_ticks = 0;
        self.bed_position = None;
        if was {
            self.clear_sleep_exclusive_state();
        }
        was
    }

    /// This player's mining modifiers for the block-break path:
    /// `efficiency` is the held tool's Efficiency level (0 = none;
    /// vanilla bonus level^2+1, applied by Velors only above tool
    /// speed 1). Builds Velors's modifier struct directly
    /// (amplifier clamped at 0). Conduit Power counts as Haste at its own
    /// amplifier; whether the two stack in vanilla is unverified,
    /// so the stronger amplifier wins (max, never sum/product).
    /// The Bedrock fatigue cap (level 4) is kept at this edge by
    /// capping the amplifier at 3; Aqua Affinity (helmet) cancels
    /// the submerged penalty.
    pub fn mining_modifiers(
        &self,
        efficiency: u32,
        head_in_water: bool,
        on_ground: bool,
    ) -> velors_items::mining::DestroySpeedModifiers {
        // Clamped and duration-aware like effect_level: a
        // restored i32::MAX amplifier overflowed `amp + 1`
        // in the haste arm, and an expired haste/fatigue
        // entry kept modifying destroy speed until ticked.
        let amplifier = |name: &str| {
            self.effects.get(name)
                .filter(|(_, ticks)| *ticks == -1 || *ticks > 0)
                .map(|(amp, _)| (*amp).clamp(0, 255))
        };
        let haste = match (amplifier("haste"),
                           amplifier("conduit_power")) {
            (Some(h), Some(c)) => Some(h.max(c)),
            (h, c) => h.or(c),
        };
        // Haste is the max of Haste/Conduit amplifiers above,
        // never stacked; field formulas are Velors's builder.
        let fatigue = amplifier("mining_fatigue").map(|amp| amp.min(3));
        // Aqua Affinity magnitude single-owned by gameplay's
        // `worn_enchant_factors` (the inline `aqua == 0 ->
        // Some(0.2)` copy that lived here is deleted). Levels
        // come from `worn_enchantments` (worn-guarded: ghost /
        // wrong-slot pieces yield empty lists, exactly as the
        // old `armor_enchant_level(0, ..)` read did), never the
        // raw armor cells. Only `underwater_dig_factor` is
        // consumed at this site: Respiration stays owned by
        // `air_tick_plan` in `tick_survival` and Swift Sneak /
        // Depth Strider by `worn_movement_speed_plan` in
        // `physics_step_impl` -- applying those fields here or
        // there on top would double-count them. With Aqua the
        // factor is 1.0, so `Some(1.0)` replaces the old
        // `None`; Velors's `destroy_speed` only multiplies by
        // the `Some` value, so the speed is identical.
        let worn_factors = gm::worn_enchant_factors(
            gm::WornEnchantLevels::from_armor(
                &self.inv.worn_enchantments(0),
                &self.inv.worn_enchantments(2),
                &self.inv.worn_enchantments(3),
            ),
            head_in_water,
        );
        // The one builder in velors-items mining; this wrapper
        // keeps only the Bedrock edge rules above (amplifier
        // clamps, haste/conduit max, fatigue cap, Aqua factor).
        velors_items::mining::DestroySpeedModifiers::from_effects(
            efficiency,
            haste,
            fatigue,
            head_in_water
                .then_some(worn_factors.underwater_dig_factor as f32),
            on_ground,
        )
    }

    /// Mining-speed multiplier from haste/conduit/fatigue/aqua
    /// affinity for the block-break path (base tool speed and
    /// Efficiency are the caller's): Velors's `destroy_speed`
    /// at tool speed 1 over [`Self::mining_modifiers`].
    pub fn mining_speed_multiplier(
        &self,
        head_in_water: bool,
        on_ground: bool,
    ) -> f64 {
        let modifiers = self.mining_modifiers(0, head_in_water, on_ground);
        f64::from(velors_items::mining::destroy_speed(1.0, &modifiers))
    }

    /// Critical-hit conditions beyond falling: not sprinting,
    /// blind, slow-falling, levitating, swimming or climbing
    /// (caller reports the medium).
    pub fn can_critical_hit(&self, in_water_or_climbing: bool) -> bool {
        // Vanilla crit needs a real fall: flying/gliding descent
        // (fall distance stays 0) and a corpse/spectator never
        // crit, however the velocity flag reads.
        self.spawned
            && !self.dead
            && !self.sleeping
            && !self.is_spectator()
            && !self.state.flying
            && !self.gliding
            && !self.state.on_ground
            && self.state.velocity.1.is_finite()
            && self.state.velocity.1 < 0.0
            && !self.state.sprinting
            && !in_water_or_climbing
            && !self.has_effect("blindness")
            && !self.has_effect("slow_falling")
            && !self.has_effect("levitation")
            && self.riding.is_none()
    }

    /// Knockback resistance: netherite pieces 0.1 each plus any
    /// attribute override, clamped 0..1.
    pub fn knockback_resistance(&self) -> f64 {
        // Worn netherite armor pieces only: the raw-cell
        // `contains("netherite_")` count also granted 0.1
        // each for a ghost piece, a piece in the wrong
        // slot, and non-armor netherite stacks (sword,
        // ingot, horse armor) sitting in armor cells.
        let pieces = (0..4)
            .filter(|&slot| matches!(
                self.worn_armor_name(slot).map(short_block),
                Some("netherite_helmet" | "netherite_chestplate"
                    | "netherite_leggings" | "netherite_boots")))
            .count() as f64;
        // Non-finite override counts as none: clamp(NaN) is
        // NaN and poisoned every knockback impulse.
        let attr = self.state.attr_overrides
            .get("knockback_resistance").copied()
            .filter(|v| v.is_finite()).unwrap_or(0.0) as f64;
        (pieces * 0.1 + attr).clamp(0.0, 1.0)
    }

    /// Transient state that must not survive death or respawn:
    /// interaction leftovers (break fx / attack / use dedup),
    /// vitals timers, portal charge, and any dimension-change
    /// stagger plan from before the death. The stagger cancel
    /// matters: `tick_dimension_packets` (server.rs) has no
    /// dead check, so a plan armed before dying mid-dimension-
    /// change kept firing spawn/skin/actor steps at the corpse
    /// and, after a same-dimension respawn, at the stale target.
    /// Cancelling here is safe for cross-dimension respawn:
    /// `handle_respawn` calls `reset_survival_on_respawn`
    /// before `change_dimension`, which arms a fresh plan.
    /// `dimension_change_pending` is deliberately untouched:
    /// it is the client's loading-screen ack state, cleared by
    /// the ack packets in server.rs, not by death.
    fn clear_death_transients(&mut self) {
        self.break_fx_ticks = 0;
        self.last_attacked_block = None;
        self.last_use_item = None;
        self.absorption = 0.0;
        self.air_ticks = MAX_AIR_TICKS;
        self.air_debt = 0.0;
        self.freeze_ticks = 0;
        self.head_was_in_water = false;
        self.portal_ticks = 0;
        self.regen_timer = 0;
        self.starve_timer = 0;
        self.peaceful_timer = 0;
        self.env_cooldowns.clear();
        self.state.sneaking = false;
        self.dim_step = None;
        self.dim_next_at = None;
        self.dim_started_at = None;
        self.dim_target = None;
    }

    /// Death cleanup that does not depend on drops/respawn:
    /// wake, unblock, stop burning/falling, reset insomnia.
    /// Effects are deliberately NOT cleared here: respawn
    /// returns their names from `reset_survival_on_respawn`
    /// so the server can send MobEffect-remove packets;
    /// clearing at death would strand the client's icons.
    pub fn on_death(&mut self) {
        self.clear_death_transients();
        self.wake_up();
        self.clear_blocking();
        self.reset_fall_tracking();
        self.fire_ticks = 0;
        self.stats.custom("deaths", 1);
        self.stats.reset_death_timers();
        self.hurt_invuln_ticks = 0;
        self.last_hurt_amount = 0.0;
        // BH-lane17: a corpse must not keep eating/drawing/
        // fishing/mining or a swim/glide/crawl pose — these
        // leaked through respawn and re-synced as stuck poses.
        self.eating = None;
        self.bow_draw_tick = None;
        self.fishing = None;
        self.break_target = None;
        self.break_progress = 0.0;
        self.break_speed = 0.0;
        self.break_block_name = None;
        self.break_block_runtime = None;
        self.gliding = false;
        self.swimming = false;
        self.crawling = false;
        self.state.sprinting = false;
        self.state.sneaking = false;
        // Death ends flight (creative too; spectator flight
        // is forced by abilities() regardless): keeping the
        // toggle made the respawned player fly server-side
        // while the client had reset to walking.
        self.state.flying = false;
        self.state.velocity = (0.0, 0.0, 0.0);
        // A landing queued before death must not damage the
        // respawned player; death also dismounts (vanilla) and
        // ends any spectator target.
        self.last_fall_damage = 0;
        self.riding = None;
        self.vehicle_input = (0.0, 0.0);
        self.spectating = None;
        self.sync_state();
    }

    /// Full survival reset for respawn. Returns cleared effect
    /// names for MobEffect-remove packets. XP/inventory handling
    /// (keepInventory, death drops) stays with the server.
    pub fn reset_survival_on_respawn(&mut self) -> Vec<String> {
        // Same transient cancel as death (idempotent): a stale
        // dimension stagger plan or use-dedup signature armed
        // before death must not fire/eat input after respawn.
        // Cross-dimension respawn re-arms a fresh plan in
        // `change_dimension`, which the server calls after this.
        self.clear_death_transients();
        // Force the next movement broadcast + auth sync: the
        // respawn teleport must reach other clients even when
        // spawn happens to equal the last broadcast position
        // (death at spawn), which the delta check would eat.
        self.last_broadcast_pos = None;
        self.last_broadcast_rot = None;
        self.force_move_sync = true;
        let cleared = self.clear_effects();
        self.state.health = self.max_health();
        // Velors FoodData::default (hunger 20, saturation 5).
        let food = velors_world::food::FoodData::default();
        self.state.hunger = food.food as f32;
        self.state.saturation = food.saturation;
        self.state.exhaustion = food.exhaustion;
        self.state.velocity = (0.0, 0.0, 0.0);
        self.absorption = 0.0;
        self.air_ticks = MAX_AIR_TICKS;
        self.air_debt = 0.0;
        self.freeze_ticks = 0;
        self.fire_ticks = 0;
        self.regen_timer = 0;
        self.starve_timer = 0;
        self.peaceful_timer = 0;
        self.hurt_invuln_ticks = 0;
        self.last_hurt_amount = 0.0;
        self.env_cooldowns.clear();
        self.dead = false;
        // BH-lane17: timers/poses/portal state that survived
        // respawn before (stuck swim/glide pose, instant
        // peaceful heal, portal re-trigger at spawn).
        self.head_was_in_water = false;
        self.stats.reset("custom", "minecraft:time_since_rest");
        self.portal_ticks = 0;
        self.portal_cooldown = 0;
        self.eating = None;
        self.bow_draw_tick = None;
        self.fishing = None;
        self.break_target = None;
        self.break_progress = 0.0;
        self.break_speed = 0.0;
        self.break_block_name = None;
        self.break_block_runtime = None;
        self.gliding = false;
        self.swimming = false;
        self.crawling = false;
        self.state.sprinting = false;
        self.state.sneaking = false;
        self.state.on_ground = true;
        self.riding = None;
        self.vehicle_input = (0.0, 0.0);
        self.spectating = None;
        // Flight resets on respawn (spectator forced on by
        // no_clip, everyone else walking) so a stale flying
        // flag cannot exempt the respawned player from fall
        // tracking or desync client/server movement.
        let abilities = self.abilities();
        self.state.flying = if abilities.no_clip {
            true
        } else if abilities.allow_flight {
            self.state.flying
        } else {
            false
        };
        self.note_teleport();
        self.sync_state();
        cleared
    }

    fn env_ready(&mut self, cause: &'static str, interval: i32) -> bool {
        if self.env_cooldowns.get(cause).copied().unwrap_or(0) > 0 {
            return false;
        }
        self.env_cooldowns.insert(cause, interval);
        true
    }

    fn tick_effects_survival(&mut self, tick: &mut SurvivalTick) {
        // Velors `active_effect_tick` (LivingEntity.tickEffects) is
        // the sole owner of countdown, hidden tick-down/downgrade,
        // cadence, expiry and the 600-tick resync; the duplicate
        // local loop is deleted. This caller executes only the
        // Bedrock output effects, on the cadence ticks Velors picks.
        // Vanilla effects tick in creative too: only the damaging
        // arms (poison / fatal poison / wither) are gamemode-gated;
        // levitation never fights spectator noclip; a corpse's
        // effects still count down/expire but never apply.
        let mut effects = std::mem::take(&mut self.effects);
        let mut hidden = std::mem::take(&mut self.hidden_effects);
        // `heal` caps at max_health, which reads the health_boost
        // level: keep that one entry visible during the apply pass.
        if let Some(&boost) = effects.get("health_boost") {
            self.effects.insert("health_boost".to_string(), boost);
        }
        let actor_tick = self.vitals_tick as i32;
        let outcome = velors_world::active_effect_tick::tick_bedrock_effects(
            &mut effects,
            &mut hidden,
            actor_tick,
            &mut |name, amplifier| {
                if self.dead {
                    return;
                }
                let takes_damage = self.rules().takes_damage;
                // Restored/direct-written amplifier bypasses
                // apply_effect's clamp (effect_level and the
                // wire sync already clamp it): i32::MAX + 1
                // overflowed here, and a negative amplifier
                // made levitation push down / saturation
                // drain instead of reading as level I.
                let level = amplifier.clamp(0, 255) + 1;
                match name {
                    "regeneration" => {
                        if self.state.health > 0.0 && self.heal(1.0) > 0.0 {
                            tick.vitals_changed = true;
                        }
                    }
                    "poison" => {
                        if takes_damage && self.state.health > 1.0 {
                            self.state.health =
                                (self.state.health - 1.0).max(1.0);
                            tick.vitals_changed = true;
                        }
                    }
                    "fatal_poison" => {
                        if takes_damage {
                            tick.events.push(SurvivalEvent::Damage {
                                amount: 1.0,
                                cause: "fatal_poison",
                                ignite_ticks: 0,
                            });
                        }
                    }
                    "wither" => {
                        if takes_damage {
                            tick.events.push(SurvivalEvent::Damage {
                                amount: 1.0,
                                cause: "wither",
                                ignite_ticks: 0,
                            });
                        }
                    }
                    "hunger" => {
                        // Exhaustion via gameplay (cap 40); creative's
                        // exempt add changes nothing and stays unflagged.
                        let before = self.state.exhaustion;
                        self.add_exhaustion(0.005 * level as f32);
                        if self.state.exhaustion != before {
                            tick.vitals_changed = true;
                        }
                    }
                    "saturation" => {
                        // Every tick (+level hunger, +2*level
                        // saturation); flag only on actual change so
                        // full hunger does not resend vitals each tick.
                        let before =
                            (self.state.hunger, self.state.saturation);
                        self.eat_food(level, 2.0 * level as f32);
                        if (self.state.hunger, self.state.saturation)
                            != before
                        {
                            tick.vitals_changed = true;
                        }
                    }
                    "levitation" => {
                        if !self.is_spectator() {
                            self.state.velocity.1 = 0.05 * level as f32;
                            self.reset_fall_tracking();
                        }
                    }
                    _ => {}
                }
            },
        );
        self.effects = effects;
        self.hidden_effects = hidden;
        if !outcome.resync.is_empty() {
            tick.vitals_changed = true;
        }
        for expiry in outcome.expired {
            // Absorption/health-boost side effects of expiry or
            // promotion (formerly `remove_effect`'s), against the
            // already-installed final state.
            match expiry.promoted {
                Some((amp, _)) if expiry.name == "absorption" => {
                    self.absorption =
                        crate::inventory::items::grant_absorption(
                            self.absorption, amp);
                }
                None if expiry.name == "absorption" => {
                    self.absorption = 0.0;
                }
                _ => {}
            }
            if expiry.name == "health_boost" {
                self.on_attribute_updated("max_health");
            }
            tick.events.push(SurvivalEvent::EffectExpired {
                name: expiry.name,
                promoted: expiry.promoted,
            });
            tick.vitals_changed = true;
        }
    }

    /// Turtle helmet: 10 s Water Breathing on entering water,
    /// through the effect merge (vanilla grants unconditionally
    /// on entry; the merge decides whether it takes the active
    /// slot, extends it, or goes hidden behind a stronger but
    /// shorter effect and ticks down there).
    /// The grant event fires only when the active effect
    /// actually changed, so the client icon is never overwritten
    /// with a weaker/shorter duration.
    fn turtle_helmet_grant(&mut self, tick: &mut SurvivalTick) {
        if !self.inv.wearing_turtle_helmet() {
            return;
        }
        match self.apply_effect("water_breathing", 0, 200) {
            EffectOutcome::Applied
            | EffectOutcome::Extended
            | EffectOutcome::ReplacedStronger => {
                tick.events.push(SurvivalEvent::EffectGranted {
                    name: "water_breathing",
                    amplifier: 0,
                    ticks: 200,
                });
            }
            _ => {}
        }
    }

    /// End-of-tick vitals gate: Velors `synced_floats` boxed
    /// equality over the five UpdateAttributes floats, diffed
    /// against the tick-start snapshot. Catches float changes
    /// the hand-set flags missed (distance exhaustion charges,
    /// invariant clamps, hunger-off exhaustion clearing); the
    /// remaining hand flags cover sprint/pose only.
    fn finish_survival_tick(
        &self,
        mut tick: SurvivalTick,
        before: &mut velors_world::synced_floats::BedrockVitalsFloats,
    ) -> SurvivalTick {
        if before.observe_all(
            self.state.health,
            self.absorption as f32,
            self.state.hunger,
            self.state.saturation,
            self.state.exhaustion,
        ) {
            tick.vitals_changed = true;
        }
        tick
    }

    /// One survival tick. Call once per server tick per spawned
    /// player, replacing `tick_vitals` + `tick_effects`; contact /
    /// drowning / suffocation / void / freeze / fall damage come
    /// back as events for `damage_player`. Fire burn ticks stay in
    /// the server fire path (ignite events feed it).
    pub fn tick_survival(
        &mut self,
        world: &dyn BlockAccess,
        difficulty: i32,
        rules: SurvivalRules,
    ) -> SurvivalTick {
        let mut tick = SurvivalTick::default();
        let mut vitals_before =
            velors_world::synced_floats::BedrockVitalsFloats::new(
                self.state.health,
                self.absorption as f32,
                self.state.hunger,
                self.state.saturation,
                self.state.exhaustion,
            );
        self.vitals_tick = self.vitals_tick.saturating_add(1);
        if self.hurt_invuln_ticks > 0 {
            self.hurt_invuln_ticks -= 1;
            if self.hurt_invuln_ticks == 0 {
                self.last_hurt_amount = 0.0;
            }
        }
        for cd in self.env_cooldowns.values_mut() {
            // Saturating: a restored i32::MIN cooldown
            // overflowed the decrement.
            *cd = cd.saturating_sub(1).max(0);
        }
        // Item use cooldowns tick every player tick, spawned or
        // not, so a cooldown can never freeze across a respawn /
        // dimension change. Ended groups need no packet here;
        // callers poll `is_on_cooldown` / `percent`.
        let _ = self.item_cooldowns.tick();
        if !self.spawned {
            // No landing can be owed before spawn; a queued
            // fall from a previous life/session state must not
            // land on the first spawned tick. The exhaustion
            // anchor and head-in-water flag are the same
            // previous-session state: a stale anchor charged
            // the spawn jump as sprint/swim distance (and
            // counted as berry-bush movement), and a stale
            // head-in-water suppressed the turtle-helmet
            // grant when spawning underwater.
            self.last_fall_damage = 0;
            self.last_exhaustion_pos = None;
            self.head_was_in_water = false;
            return self.finish_survival_tick(tick, &mut vitals_before);
        }
        // Sleep / insomnia bookkeeping runs in every gamemode,
        // but never for a corpse (death wakes; a stale sleeping
        // flag must not emit SleepReady from the death screen).
        if self.dead {
            // fall through to effect expiry + dead return below
        } else if self.sleeping && !self.rules().can_sleep {
            // Stale sleeping flag on a spectator (direct
            // gamemode/sleeping write bypassing begin_sleep's
            // gate and apply_gamemode's wake): wake instead of
            // counting sleep ticks / emitting SleepReady for a
            // mode that cannot sleep. Creative can sleep and
            // never reaches this arm.
            self.wake_up();
            tick.vitals_changed = true;
        } else if self.sleeping {
            // Saturating: restored sleep_ticks at i32::MAX
            // overflowed; SleepReady still fires from it.
            self.sleep_ticks = self.sleep_ticks.saturating_add(1);
            self.stats.reset("custom", "minecraft:time_since_rest");
            if self.clear_sleep_exclusive_state() {
                // Direct sleeping=true write bypassing
                // begin_sleep, or auth pose flags / direct
                // item-use writes re-set mid-sleep: no
                // sprint/swim/glide/crawl/eat/bow/shield in
                // bed, and no eat completing under the covers.
                tick.vitals_changed = true;
            }
            if self.sleep_ticks >= SLEEP_SKIP_TICKS {
                tick.events.push(SurvivalEvent::SleepReady);
            }
        }
        // Velors statistics tick (ServerPlayer.tick): play/total/
        // death always, sneak while sneaking, rest while awake
        // under doInsomnia (sleeping reset it above; a corpse's
        // rest timer stays reset from death). Counters saturate
        // at i32::MAX in Stats. Events have no scoreboard consumer
        // yet, so clear them here instead of growing unbounded.
        self.stats.events.clear();
        let mut mask: u8 = 0b0_0111;
        if self.state.sneaking && !self.dead && !self.sleeping {
            mask |= 0b0_1000;
        }
        if !self.dead && !self.sleeping && rules.do_insomnia {
            mask |= 0b1_0000;
        }
        self.stats.add_tick_mask(mask, false);
        self.tick_effects_survival(&mut tick);
        if self.dead {
            // on_death clears these, but a direct dead=true
            // write (server death path) bypasses it: the corpse
            // must not carry a queued fall / exhaustion anchor
            // into respawn.
            self.last_fall_damage = 0;
            self.last_exhaustion_pos = None;
            return self.finish_survival_tick(tick, &mut vitals_before);
        }
        if !self.rules().takes_damage {
            // Creative/spectator: no hunger/fall/fire/drown, air
            // stays full — but the void still kills (vanilla).
            // The old early return here meant creative/spectator
            // could fall forever below the world.
            if self.air_ticks != MAX_AIR_TICKS {
                self.air_ticks = MAX_AIR_TICKS;
                tick.air_changed = true;
            }
            self.air_debt = 0.0;
            self.freeze_ticks = 0;
            self.reset_fall_tracking();
            self.last_fall_damage = 0;
            // Creative flight/swim distance is not exertion:
            // drop the anchor so returning to survival does
            // not charge the creative segment.
            self.last_exhaustion_pos = None;
            // Turtle helmet grants in every gamemode (vanilla
            // player tick has no gamemode gate); the old early
            // return also left head_was_in_water stale, so
            // entering water in creative and switching to
            // survival underwater granted it late, as if newly
            // entering. Probe the pose eye cell like survival.
            let pos = self.state.position;
            // Out-of-world finite pos: eye-cell casts would
            // saturate to i32 extremes for the block probe;
            // the void check below still runs on raw Y.
            if pos_in_world(pos) {
                let eye_y = pos.1 + self.eye_height() as f32;
                let eye_block = world.block_name(
                    pos.0.floor() as i32, eye_y.floor() as i32,
                    pos.2.floor() as i32, self.dimension);
                let head_in_water = crate::live48::fluid_predicate::bedrock_is_water_block(&eye_block);
                if head_in_water && !self.head_was_in_water {
                    self.turtle_helmet_grant(&mut tick);
                }
                self.head_was_in_water = head_in_water;
            }
            if self.state.position.1 < dimension_void_y(self.dimension)
                && self.env_ready("void", 10)
            {
                tick.events.push(SurvivalEvent::Damage {
                    amount: 4.0,
                    cause: "void",
                    ignite_ticks: 0,
                });
            }
            return self.finish_survival_tick(tick, &mut vitals_before);
        }

        let pos = self.state.position;
        if !pos_in_world(pos) {
            // Corrupt/restored position: feet-cell casts would
            // saturate to i32 extremes and NaN distances would
            // poison exhaustion/fall state for the session.
            // Finite-but-huge is the same hazard (physics and
            // aabb_collides already bound at the 30M world
            // limit; survival did not, so e.g. y=-1e30
            // overflowed `feet.1 - 1`). Effects/sleep above
            // already ticked; contact, air and
            // hunger-from-distance wait for an in-world
            // authoritative position (movement lane rejects
            // it). Queued fall dropped with the peak: it
            // belonged to the pre-corruption position. Void
            // damage still fires on raw Y, so a player below
            // the world dies instead of falling forever.
            self.reset_fall_tracking();
            self.last_fall_damage = 0;
            self.last_exhaustion_pos = None;
            if pos.1.is_finite()
                && pos.1 < dimension_void_y(self.dimension)
                && self.env_ready("void", 10)
            {
                tick.events.push(SurvivalEvent::Damage {
                    amount: 4.0,
                    cause: "void",
                    ignite_ticks: 0,
                });
            }
            return self.finish_survival_tick(tick, &mut vitals_before);
        }
        if !collision_box_sane(
            self.collision_height(), self.collision_width())
        {
            // Corrupt dimensions (see `collision_box_sane`):
            // the body/below scan below would iterate the
            // absurd box cell by cell. Same handling as a
            // corrupt position above -- effects/sleep already
            // ticked, queued fall and exhaustion anchor
            // dropped, void damage still fires on raw Y.
            self.reset_fall_tracking();
            self.last_fall_damage = 0;
            self.last_exhaustion_pos = None;
            if pos.1 < dimension_void_y(self.dimension)
                && self.env_ready("void", 10)
            {
                tick.events.push(SurvivalEvent::Damage {
                    amount: 4.0,
                    cause: "void",
                    ignite_ticks: 0,
                });
            }
            return self.finish_survival_tick(tick, &mut vitals_before);
        }
        let feet = (
            pos.0.floor() as i32,
            pos.1.floor() as i32,
            pos.2.floor() as i32,
        );
        let dim = self.dimension;
        let block = |x: i32, y: i32, z: i32| world.block_name(x, y, z, dim);
        // Every cell the pose AABB actually spans, not just
        // feet/feet+1: crawling (0.6) must not take contact
        // damage from the cell above its body, and standing at
        // a fractional Y spans a third cell the old pair missed.
        // Velorstally too: the 0.6-wide AABB straddling a cell
        // edge overlaps the neighbouring column, so lava/fire/
        // berry/wither-rose/powder-snow contact and the blocks
        // stood on (campfire/magma below) sample every overlapped
        // column, not only the feet column -- standing half in
        // lava at a pool edge used to take no damage at all.
        // Eye probes below stay point samples, as vanilla.
        let body_top_y = (pos.1 + self.collision_height() as f32
            - 0.001)
            .floor() as i32;
        let half = self.collision_width() as f32 / 2.0;
        let min_x = (pos.0 - half).floor() as i32;
        let max_x = (pos.0 + half - 0.001).floor() as i32;
        let min_z = (pos.2 - half).floor() as i32;
        let max_z = (pos.2 + half - 0.001).floor() as i32;
        // One pass over the same x-outer/z-inner columns,
        // folding every fact the contact/fluid arms below
        // read into flags: materialising body/below name
        // vectors cost two heap allocations plus a rescan
        // per arm on every survival tick. Fire-arm facts
        // are only folded when that arm can run, and the
        // fluid facts only for non-passengers (a boat
        // passenger's fluid box is probed separately
        // below), exactly the cells the old scans read.
        let fire_resistant = self.has_effect("fire_resistance");
        let contact_fire = rules.fire_damage && !fire_resistant;
        let boat_passenger =
            self.riding_boat.is_some() && self.riding.is_some();
        let (mut scan_in_water, mut scan_in_lava) = (false, false);
        let mut body_in_fire = false;
        let mut campfire_contact: Option<f64> = None;
        let mut below_magma = false;
        let mut in_berry = false;
        let mut in_wither_rose = false;
        let mut in_powder_snow = false;
        for x in min_x..=max_x {
            for z in min_z..=max_z {
                for y in feet.1..=body_top_y.max(feet.1) {
                    let name = block(x, y, z);
                    if !boat_passenger {
                        if !scan_in_water {
                            scan_in_water = crate::live48::fluid_predicate::bedrock_is_water_block(&name);
                        }
                        if !scan_in_lava {
                            scan_in_lava = crate::live48::fluid_predicate::bedrock_is_lava_block(&name);
                        }
                    }
                    match short_block(&name) {
                        "fire" | "soul_fire" if contact_fire => {
                            body_in_fire = true;
                        }
                        "campfire" | "soul_campfire"
                            if contact_fire =>
                        {
                            if let Some(amount) =
                                campfire_contact_amount(&name)
                            {
                                campfire_contact = Some(
                                    campfire_contact.map_or(
                                        amount,
                                        |v: f64| v.max(amount),
                                    ),
                                );
                            }
                        }
                        "sweet_berry_bush" if !in_berry => {
                            in_berry = berry_bush_hurts(&name);
                        }
                        "wither_rose" => in_wither_rose = true,
                        "powder_snow" => in_powder_snow = true,
                        _ => {}
                    }
                }
                if contact_fire {
                    let name = block(x, feet.1 - 1, z);
                    match short_block(&name) {
                        "magma_block" => below_magma = true,
                        "campfire" | "soul_campfire" => {
                            if let Some(amount) =
                                campfire_contact_amount(&name)
                            {
                                campfire_contact = Some(
                                    campfire_contact.map_or(
                                        amount,
                                        |v: f64| v.max(amount),
                                    ),
                                );
                            }
                        }
                        _ => {}
                    }
                }
            }
        }
        let eye_y = pos.1 + self.eye_height() as f32;
        let eye_cell = (feet.0, eye_y.floor() as i32, feet.2);
        let eye_block = block(eye_cell.0, eye_cell.1, eye_cell.2);
        let head_in_water = crate::live48::fluid_predicate::bedrock_is_water_block(&eye_block);
        let head_in_lava = crate::live48::fluid_predicate::bedrock_is_lava_block(&eye_block);
        // Velors fluid_box single owner: a boat passenger's fluid
        // interaction box is trimmed to above the floating boat's
        // top (absent when the top reaches the passenger's top), so
        // fluid under the hull is not body fluid. Non-passengers
        // keep the body-block scan above unchanged.
        let (body_in_water, body_in_lava) = match self.riding_boat {
            Some(boat) if self.riding.is_some() => {
                use velors_core::geometry::{Aabb, Vec3 as HVec3};
                let bounds = Aabb::new(
                    HVec3::new(pos.0 as f64 - half as f64, pos.1 as f64,
                               pos.2 as f64 - half as f64),
                    HVec3::new(pos.0 as f64 + half as f64,
                               pos.1 as f64 + self.collision_height(),
                               pos.2 as f64 + half as f64),
                );
                match velors_world::fluid_box::passenger_interaction_box(
                    bounds, Some(boat)) {
                    None => (false, false),
                    Some(b) => {
                        let (lo, hi) = (b.min_position(), b.max_position());
                        let (mut water, mut lava) = (false, false);
                        for x in lo.x.floor() as i32
                            ..=(hi.x.ceil() as i32 - 1) {
                            for y in lo.y.floor() as i32
                                ..=(hi.y.ceil() as i32 - 1) {
                                for z in lo.z.floor() as i32
                                    ..=(hi.z.ceil() as i32 - 1) {
                                    let name = block(x, y, z);
                                    water |= crate::live48::fluid_predicate::bedrock_is_water_block(&name);
                                    lava |= crate::live48::fluid_predicate::bedrock_is_lava_block(&name);
                                }
                            }
                        }
                        (water, lava)
                    }
                }
            }
            _ => (scan_in_water, scan_in_lava),
        };

        // Fall: authoritative-position sample (catches idle and
        // client-landing paths physics_step missed). Queued fall
        // damage from physics_step is drained here too, so the
        // idle path can no longer drop it.
        // state.position may be a simulated position here;
        // it must not raise the fall peak (see physics_step).
        self.observe_position(
            world, pos, self.state.on_ground, false);
        let fall = std::mem::take(&mut self.last_fall_damage);
        if fall > 0 && rules.fall_damage {
            tick.events.push(SurvivalEvent::Damage {
                amount: fall as f64,
                cause: "fall",
                ignite_ticks: 0,
            });
        }

        // Turtle helmet: 10 s Water Breathing on entering
        // water, merged (see `turtle_helmet_grant`).
        if head_in_water && !self.head_was_in_water {
            self.turtle_helmet_grant(&mut tick);
        }
        self.head_was_in_water = head_in_water;

        // Air / drowning / suffocation. Bedrock: Water Breathing
        // also prevents suffocation; the oxygen bar drains in
        // water, lava and suffocating blocks alike.
        let suffocating = is_suffocating_block(&eye_block)
            && world.is_solid(eye_cell.0, eye_cell.1, eye_cell.2, dim);
        let can_breathe = self.has_effect("water_breathing")
            || self.has_effect("conduit_power");
        // Air model single-owned by gameplay's `air_tick_plan`
        // (the inline drain/refill/drown copy that lived here is
        // deleted): refill +4/tick to the 300 cap when breathing,
        // Respiration drain 1/(level+1) through `air_debt` (the
        // plan routes the fraction through Velors's oxygen-bonus
        // capacity view, cap itself stays 300), drown 2.0 at
        // air -20 in water/lava, air clamped at 0 when the
        // drowning rule is off. Suffocation timing stays here:
        // the plan only reports it, the 10-tick `env_ready`
        // cadence owns the 1.0 hit, pushed before the drown hit
        // exactly as the inline loop ordered them. The Java
        // `respiration_drown_due` roll is deliberately NOT
        // stacked on this cadence (double-counts Respiration).
        // Restored air outside [-20, 300] is corrupt: above
        // the cap the plan's refill `air + 4` overflowed at
        // i32::MAX; below -20 it would drown-reset anyway.
        // Clamping preserves every live value exactly.
        self.air_ticks = self.air_ticks.clamp(-20, MAX_AIR_TICKS);
        let air_before = self.air_ticks;
        // A bubble column at the eye replenishes air in
        // vanilla (soul-sand and magma columns alike) even
        // though `is_water_block` counts it as water for the
        // turtle-helmet / swim probes: passing it as
        // head-in-water drained the bar and eventually
        // drowned a player standing in the column.
        let eye_in_bubble_column =
            short_block(&eye_block) == "bubble_column";
        let air = gm::air_tick_plan(
            self.air_ticks,
            self.air_debt,
            self.inv.respiration_level(),
            can_breathe,
            (head_in_water && !eye_in_bubble_column)
                || head_in_lava,
            suffocating,
            rules.drowning_damage,
        );
        self.air_ticks = air.air_ticks;
        self.air_debt = air.air_debt;
        if air.suffocating && self.env_ready("suffocation", 10) {
            tick.events.push(SurvivalEvent::Damage {
                amount: 1.0,
                cause: "suffocation",
                ignite_ticks: 0,
            });
        }
        if air.drown_damage > 0.0 {
            tick.events.push(SurvivalEvent::Damage {
                amount: air.drown_damage,
                cause: "drown",
                ignite_ticks: 0,
            });
        }
        tick.air_changed = self.air_ticks != air_before;

        // Void.
        if pos.1 < dimension_void_y(dim) && self.env_ready("void", 10) {
            tick.events.push(SurvivalEvent::Damage {
                amount: 4.0,
                cause: "void",
                ignite_ticks: 0,
            });
        }

        // Contact damage (10-tick cadence each; hurt i-frames in
        // damage_player keep overlaps vanilla).
        if rules.fire_damage && !fire_resistant {
            if body_in_lava && self.env_ready("lava", 10) {
                tick.events.push(SurvivalEvent::Damage {
                    amount: 4.0,
                    cause: "lava",
                    ignite_ticks: 300,
                });
            } else if body_in_fire {
                if self.env_ready("fire", 10) {
                    tick.events.push(SurvivalEvent::Damage {
                        amount: 1.0,
                        cause: "in_fire",
                        ignite_ticks: 160,
                    });
                }
            }
            // In or on a lit campfire in any overlapped
            // column (a doused one neither burns nor
            // ignites, cont. 22); straddling both kinds
            // takes the soul amount.
            if let Some(amount) = campfire_contact
                .filter(|_| self.inv.armor_enchant_level(
                    3, "frost_walker") == 0)
            {
                let cause = if amount > 1.0 { "soul_campfire" } else { "campfire" };
                if self.env_ready(cause, 10) {
                    tick.events.push(SurvivalEvent::Damage {
                        amount,
                        cause,
                        // Bedrock campfires keep burning after exit.
                        ignite_ticks: 160,
                    });
                }
            }
            if below_magma
                && self.state.on_ground
                && !self.state.sneaking
                && self.inv.armor_enchant_level(3, "frost_walker") == 0
                && self.env_ready("magma", 10)
            {
                tick.events.push(SurvivalEvent::Damage {
                    amount: 1.0,
                    cause: "magma",
                    ignite_ticks: 0,
                });
            }
        }
        // Cactus: AABB overlap with the inset cactus box, over
        // every body cell (standing at a fractional Y the head
        // spans a third cell the old feet/feet+1 pair missed).
        let mut cactus_touch = false;
        'cactus: for cy in feet.1..=body_top_y.max(feet.1) {
            for dx in -1..=1 {
                for dz in -1..=1 {
                    let (cx, cz) = (feet.0 + dx, feet.2 + dz);
                    if short_block(&block(cx, cy, cz)) != "cactus" {
                        continue;
                    }
                    let inset = 0.0625f32;
                    let half = self.collision_width() as f32 / 2.0;
                    if pos.0 + half > cx as f32 + inset
                        && pos.0 - half < cx as f32 + 1.0 - inset
                        && pos.2 + half > cz as f32 + inset
                        && pos.2 - half < cz as f32 + 1.0 - inset
                        && pos.1 + self.collision_height() as f32
                            > cy as f32
                        && pos.1 < cy as f32 + 1.0
                    {
                        cactus_touch = true;
                        break 'cactus;
                    }
                }
            }
        }
        if cactus_touch && self.env_ready("cactus", 10) {
            tick.events.push(SurvivalEvent::Damage {
                amount: 1.0,
                cause: "cactus",
                ignite_ticks: 0,
            });
        }
        // Sweet berry bush hurts while moving through it; wither
        // rose inflicts Wither I (2 s, refreshed on the cadence).
        // Movement in any direction counts: falling or jumping
        // through the bush hurts too, not only walking.
        let moved = self.last_exhaustion_pos
            .map(|p| {
                let dx = pos.0 - p.0;
                let dy = pos.1 - p.1;
                let dz = pos.2 - p.2;
                (dx * dx + dy * dy + dz * dz).sqrt()
            })
            .unwrap_or(0.0);
        // Thorns from age 1 up: a just-planted bush
        // (growth/age 0) does not hurt (cont. 22; folded
        // into `in_berry` by the body scan above).
        if in_berry && moved > 0.001 && self.env_ready("sweet_berry_bush", 10)
        {
            tick.events.push(SurvivalEvent::Damage {
                amount: 1.0,
                cause: "sweet_berry_bush",
                ignite_ticks: 0,
            });
        }
        if in_wither_rose && self.env_ready("wither_rose", 10) {
            // Through the merge: a stronger Wither already
            // active keeps its slot/icon; the rose grant only
            // reports when it actually took effect.
            match self.apply_effect("wither", 0, 40) {
                EffectOutcome::Applied
                | EffectOutcome::Extended
                | EffectOutcome::ReplacedStronger => {
                    tick.events.push(SurvivalEvent::EffectGranted {
                        name: "wither",
                        amplifier: 0,
                        ticks: 40,
                    });
                }
                _ => {}
            }
        }

        // Powder-snow freeze: any leather armor piece prevents
        // it (not only boots -- boots additionally stop the
        // sink), and being on fire thaws instead of freezing;
        // mob environmental tick already had both gates.
        // Worn leather only: a ghost (count <= 0) piece or
        // one sitting in the wrong slot stopped freezing
        // exactly like a worn piece (every other worn
        // reader is guarded; this raw scan was not).
        let leather_armor = (0..4).any(|slot| {
            matches!(
                self.worn_armor_name(slot).map(short_block),
                Some("leather_helmet" | "leather_chestplate"
                    | "leather_leggings" | "leather_boots")
            )
        });
        if in_powder_snow && !leather_armor && self.fire_ticks <= 0 {
            // Vanilla freeze caps AT the damage threshold
            // (140 = fully frozen); the old 300 cap made thaw
            // (-2/tick) take twice as long as vanilla and a
            // restored over-cap value lingered for seconds.
            // Clamp before incrementing, like the thaw arm:
            // a restored i32::MAX overflowed `+ 1` (panic in
            // debug), and a corrupt negative lingered below
            // zero for its whole magnitude before freezing
            // could start.
            self.freeze_ticks = (self.freeze_ticks
                .clamp(0, FREEZE_DAMAGE_TICKS) + 1)
                .min(FREEZE_DAMAGE_TICKS);
            if self.freeze_ticks >= FREEZE_DAMAGE_TICKS
                && rules.freeze_damage
                && self.env_ready("freeze", 40)
            {
                tick.events.push(SurvivalEvent::Damage {
                    amount: 1.0,
                    cause: "freeze",
                    ignite_ticks: 0,
                });
            }
        } else {
            self.freeze_ticks = (self.freeze_ticks
                .clamp(0, FREEZE_DAMAGE_TICKS) - 2)
                .max(0);
        }

        // Movement statistics + distance exhaustion through
        // Velors's `movement_statistics::check` (single owner;
        // the local sprint/swim distance copy is deleted):
        // branch order swim > eyes-in-water > in-water > climb >
        // ground (sprint/crouch/walk) > aviate > fly, centimetre
        // rounding as vanilla, sprint 0.1/m and water 0.01/m.
        // Caller-owned guards, as live before: no exertion or
        // stat while riding or in bed (passenger), exhaustion
        // only at difficulty > 0 for a segment of at most 2 m
        // (teleport-sized jumps are not exertion; the stat
        // still records). The anchor updates regardless, so an
        // in-bed segment is not charged on waking.
        if let Some(prev) = self.last_exhaustion_pos {
            let delta = velors_core::geometry::Vec3::new(
                (pos.0 - prev.0) as f64,
                (pos.1 - prev.1) as f64,
                (pos.2 - prev.2) as f64,
            );
            let segment = if body_in_water {
                (delta.x * delta.x + delta.y * delta.y
                    + delta.z * delta.z).sqrt()
            } else {
                (delta.x * delta.x + delta.z * delta.z).sqrt()
            };
            let outcome =
                velors_world::movement_statistics::check_bedrock(
                    velors_world::movement_statistics::BedrockMovement {
                        passenger: self.riding.is_some()
                            || self.sleeping,
                        swimming: self.swimming,
                        eyes_in_water: head_in_water,
                        in_water: body_in_water,
                        on_climbable:
                            velors_world::climbing::bedrock_on_climbable(
                                &block(feet.0, feet.1, feet.2),
                                &block(feet.0, feet.1 - 1, feet.2),
                                false,
                            ),
                        on_ground: self.state.on_ground,
                        sprinting: self.effective_sprinting(),
                        crouching: self.state.sneaking,
                        fall_flying: self.gliding,
                        exhaustion_enabled: difficulty > 0
                            && segment <= 2.0,
                    },
                    delta,
                );
            if let Some((stat, amount)) = outcome.award {
                self.stats.add("custom", stat.name(), amount);
            }
            if outcome.exhaustion > 0.0 {
                self.state.exhaustion = gm::exhaustion_after(
                    self.state.exhaustion, outcome.exhaustion,
                    false);
            }
        }
        self.last_exhaustion_pos = Some(pos);

        // Hunger / regeneration / starvation, through gameplay's
        // plans (single owner; the direct clamp + drain loop +
        // timer copies that lived here are deleted). Adventure
        // drains like survival; peaceful refills and heals
        // instead. Order preserved from the live loop: drain
        // first (`exhaustion_drain_plan`: invariants clamp,
        // Velors FoodData drain at exhaustion >= 4, all points
        // in one tick, peaceful drains nothing), then the
        // timers read the drained hunger (`vitals_timer_plan`:
        // peaceful 10-tick refill/heal, 80-tick regen at
        // hunger >= 18 with the Heal exhaustion charge, 80-tick
        // starvation at the difficulty floor; hunger rule off
        // clears exhaustion + timers so switching it back on
        // cannot mass-drain or instant-starve). Creative /
        // spectator never reach here (early return above), and
        // the plan itself returns them untouched.
        if rules.hunger_enabled && self.rules().hunger_drains {
            let drain = gm::exhaustion_drain_plan(
                self.state.hunger, self.state.saturation,
                self.state.exhaustion, difficulty,
                self.state.health, self.max_health());
            self.state.hunger = drain.hunger;
            self.state.saturation = drain.saturation;
            self.state.exhaustion = drain.exhaustion;
        }
        let vitals = gm::vitals_timer_plan(gm::VitalsTimerInput {
            mode: self.state.gamemode,
            hunger_enabled: rules.hunger_enabled,
            natural_regeneration: rules.natural_regeneration,
            difficulty,
            hunger: self.state.hunger,
            saturation: self.state.saturation,
            exhaustion: self.state.exhaustion,
            health: self.state.health,
            max_health: self.max_health(),
            regen_timer: self.regen_timer,
            starve_timer: self.starve_timer,
            peaceful_timer: self.peaceful_timer,
        });
        self.state.hunger = vitals.hunger;
        self.state.saturation = vitals.saturation;
        self.state.exhaustion = vitals.exhaustion;
        self.regen_timer = vitals.regen_timer;
        self.starve_timer = vitals.starve_timer;
        self.peaceful_timer = vitals.peaceful_timer;
        if vitals.heal_amount > 0.0 {
            // Already capped at max health by the plan; heal()
            // re-caps and keeps the dead/non-finite guards.
            self.heal(vitals.heal_amount);
        }
        if let Some(amount) = vitals.starve_damage {
            tick.events.push(SurvivalEvent::Damage {
                amount,
                cause: "starve",
                ignite_ticks: 0,
            });
        }
        // Sprint gate: force-stop at hunger <= 6 / blindness.
        // Hunger-off keeps the live exemption (no force-stop).
        if rules.hunger_enabled && self.rules().hunger_drains
            && self.state.sprinting && !self.can_sprint()
        {
            self.state.sprinting = false;
            tick.vitals_changed = true;
        }
        self.finish_survival_tick(tick, &mut vitals_before)
    }
}

// ---------------------------------------------------------------------------
// Movement physics (Python physics_step, 8321-8429)
// ---------------------------------------------------------------------------

pub const WALK_SPEED: f64 = 4.317;
pub const SPRINT_SPEED: f64 = WALK_SPEED * 1.3;
// No fixed SNEAK_SPEED: sneak/block pace is gameplay's
// `worn_movement_speed_plan` (Swift Sneak on leggings),
// adopted in `physics_step_impl` below.
// Ability fly speed (and its sprint doubling) is owned by
// velors-world `player_travel::bedrock_ability_flying_speed`.
pub const SNEAK_HEIGHT: f64 = 1.5;
pub const MAX_MOVE_PER_PACKET: f64 = 15.0;

/// BH managed lane (soul speed): ground speed factor for the
/// block below the feet. Soul sand slows to 0.4x only without
/// Soul Speed boots; soul soil never slows (it was missing from
/// the old match, so the enchantment could not trigger on it at
/// all -- see `soul_speed_attribute_value`), and honey slows
/// regardless of the enchantment.
pub fn ground_speed_factor(
    below_short: &str,
    soul_speed_level: i32,
) -> f64 {
    // Single owner: velors-world `movement_support` (Velors
    // `getBlockSpeedFactor` + Bedrock name table). The duplicate
    // soul-sand/honey/powder-snow table that lived here is deleted.
    velors_world::movement_support::bedrock_ground_speed_factor(
        below_short,
        soul_speed_level,
    )
}

/// BH managed lane (soul speed): vanilla Soul Speed is a
/// movement-speed ATTRIBUTE addition
/// (`gm::soul_speed_bonus`: +0.03 + 0.01/level, i.e. 0.04/0.05/
/// 0.06 at I/II/III on a 0.10 base), NOT a speed multiplier.
/// `attribute_value` is the already-multiplied attribute
/// (`movement_attribute_value`: base x sprint x speed/slowness
/// effects) and `base_attribute` the unmultiplied base, so the
/// addition is scaled by their ratio -- exactly the sprint/
/// effect multipliers vanilla applies on top of an ADD_VALUE
/// modifier. Only on the ground over soul sand / soul soil.
pub fn soul_speed_attribute_value(
    attribute_value: f64,
    base_attribute: f64,
    below_short: &str,
    soul_speed_level: i32,
    on_ground: bool,
) -> f64 {
    if !on_ground
        || soul_speed_level <= 0
        || !matches!(below_short, "soul_sand" | "soul_soil")
    {
        return attribute_value;
    }
    // Corrupt attribute pair: the physics caller reads the
    // `movement_speed` override unfiltered (unlike gravity /
    // jump_strength beside it), so a NaN / negative / zero
    // base fell into the old `else 1.0` ratio and still
    // granted the full bonus, and a subnormal base made
    // the ratio overflow to inf -- an infinite speed the
    // integrator then scaled straight into velocity. No
    // trustworthy ratio, no bonus; the attribute itself is
    // returned untouched for its own owner to sanitize.
    if !attribute_value.is_finite()
        || attribute_value < 0.0
        || !base_attribute.is_finite()
        || base_attribute <= 0.0
    {
        return attribute_value;
    }
    let multiplier_ratio = attribute_value / base_attribute;
    if !multiplier_ratio.is_finite() {
        return attribute_value;
    }
    attribute_value
        + gm::soul_speed_bonus(soul_speed_level) * multiplier_ratio
}

/// BH managed lane (soul speed durability): longest single
/// sample segment charged, in blocks. Matches the exhaustion
/// distance guard in `tick_survival` (`dist <= 2.0`): the hook
/// feeds one sample per server tick, where even Soul Speed III
/// sprinting moves well under 1 block/tick, so anything longer
/// is a teleport/respawn/dimension jump that must not be
/// charged as travelled soul surface.
pub const SOUL_SPEED_MAX_SEGMENT: f64 = 2.0;

/// BH managed lane (soul speed durability): pure distance
/// tracker for the vanilla rule already encoded in
/// `gm::soul_speed_durability` -- Soul Speed boots have a 4%
/// chance to lose 1 durability per whole block travelled on
/// soul sand / soul soil. This type only turns position
/// samples into whole-block counts to roll for; it never
/// touches inventory, RNG, or packets.
///
/// Semantics:
/// - Velorstal (x/z) distance only; y is not sampled, so
///   stepping up/down a soul block neither gains nor loses.
/// - A segment is charged only while eligible for the whole
///   sample: `on_ground`, boots level > 0, and the block below
///   the feet is `soul_sand` or `soul_soil` (the same trigger
///   surfaces as `soul_speed_attribute_value`).
/// - The anchor always follows the latest finite sample, even
///   while ineligible, so distance travelled airborne / off
///   soul surface / without the enchantment is never charged
///   retroactively on re-entry.
/// - The fractional remainder (`carry_blocks`, always in
///   [0, 1)) is preserved across ineligible gaps: 0.9 block on
///   soul soil, a hop off, then 0.1 more on it completes one
///   block and emits one roll. It is cleared only by `reset`
///   (teleport/dimension/respawn via `Player::note_teleport`).
/// - Segments longer than `SOUL_SPEED_MAX_SEGMENT` and
///   non-finite samples charge nothing (anchor still updates
///   for a finite jump; a non-finite sample is ignored whole
///   so it cannot poison the anchor).
///
/// SERVER HOOK (exact, not live here): player.rs cannot roll
/// server RNG, damage armor, or sync inventory, so the server
/// lane must add `self.tick_soul_speed_durability(*addr);` in
/// `tick_world`'s per-player loop immediately beside
/// `self.tick_frost_walker(*addr);` and implement it in
/// server.rs as: skip unless `player.spawned && !player.dead`
/// and gamemode is survival/adventure (0/2 -- creative and
/// spectator must not accumulate; `damage_ref` alone would
/// only suppress the damage, not the tracking); level =
/// `player.inv.armor_enchant_level(3, "soul_speed")`;
/// below = short name of the block at floored feet - 1 in
/// `player.dimension` (same cell `physics_step` samples;
/// `short_block` is private here, so bind the `block_name`
/// String first and pass `name.strip_prefix("minecraft:")
/// .unwrap_or(&name)`);
/// blocks = `player.soul_speed_durability.advance(
/// (pos.0 as f64, pos.2 as f64), below, level,
/// player.state.on_ground)`; then for each of the `blocks`
/// whole blocks roll `gm::soul_speed_durability(level,
/// self.rng.f64())` (or `soul_speed_durability_hits` with a
/// roll closure) and on each success call
/// `player.inv.damage_ref(SlotRef::Armor(3), 1)` -- that path
/// already applies Unbreaking and creative exemption -- and
/// `self.sync_inventory(addr)` once if any point was applied
/// (mirroring `tick_glide`'s elytra wear). Feed it every tick
/// even while ineligible (level 0 / off soul surface): the
/// anchor must keep following the player, per above. If the
/// boots break mid-loop, stop: re-check the level (or the
/// armor slot) before applying further points.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SoulSpeedDurabilityTracker {
    /// Fractional block travelled on soul surface, in [0, 1).
    carry_blocks: f64,
    /// Last sampled velorstal position (x, z), if any.
    last_pos: Option<(f64, f64)>,
}

impl SoulSpeedDurabilityTracker {
    pub fn new() -> Self {
        Self::default()
    }

    /// Fractional block currently carried toward the next roll.
    pub fn carry_blocks(&self) -> f64 {
        self.carry_blocks
    }

    /// Teleport / dimension change / respawn: forget both the
    /// anchor and the fractional carry.
    pub fn reset(&mut self) {
        *self = Self::default();
    }

    /// Feed one position sample; returns the number of whole
    /// soul-surface blocks completed by this sample, i.e. how
    /// many independent 4% durability rolls the caller owes.
    pub fn advance(
        &mut self,
        pos: (f64, f64),
        below_short: &str,
        soul_speed_level: i32,
        on_ground: bool,
    ) -> u32 {
        if !pos.0.is_finite() || !pos.1.is_finite() {
            return 0;
        }
        let prev = self.last_pos.replace(pos);
        let Some(prev) = prev else {
            return 0; // first sample only anchors
        };
        if !on_ground
            || soul_speed_level <= 0
            || !matches!(below_short, "soul_sand" | "soul_soil")
        {
            return 0;
        }
        let dx = pos.0 - prev.0;
        let dz = pos.1 - prev.1;
        let dist = (dx * dx + dz * dz).sqrt();
        if !dist.is_finite() || dist > SOUL_SPEED_MAX_SEGMENT {
            return 0;
        }
        let total = self.carry_blocks + dist;
        let whole = total.floor();
        self.carry_blocks = total - whole;
        whole as u32
    }
}

/// BH managed lane (soul speed durability): resolve `blocks`
/// whole-block rolls (from `SoulSpeedDurabilityTracker::
/// advance`) into durability points to apply to the boots,
/// one independent `gm::soul_speed_durability` roll (4%,
/// level > 0) per block. `roll` must yield values in [0, 1).
/// Pure: the caller owns the RNG and the actual armor damage.
pub fn soul_speed_durability_hits(
    blocks: u32,
    soul_speed_level: i32,
    mut roll: impl FnMut() -> f64,
) -> u32 {
    // Unenchanted boots owe no rolls at all: the old filter
    // evaluated `roll()` before `gm` rejected level <= 0, so
    // it consumed one server RNG draw per block (desyncing
    // every later roll) and spun the whole `blocks` loop for
    // a result that was always 0.
    if soul_speed_level <= 0 {
        return 0;
    }
    (0..blocks)
        .filter(|_| gm::soul_speed_durability(soul_speed_level, roll()))
        .count() as u32
}

/// BH managed lane (frost walker): candidate cells for one
/// Frost Walker step -- a disc of `gm::frost_walker_radius`
/// (2 + level) in the block layer under the feet (the water
/// surface block), empty while sneaking (vanilla suppresses
/// formation), airborne, or without the enchantment. Pure
/// geometry only; the caller probes each cell.
///
/// SERVER HOOK (exact, not live here): `tick_glide` lives in
/// server.rs, not player.rs, and player.rs only ever sees a
/// read-only `&dyn BlockAccess`, so it cannot set/broadcast
/// blocks. The server lane must add, in `tick_world`'s
/// per-player loop immediately beside `self.tick_glide(*addr);`:
/// `self.tick_frost_walker(*addr);` and implement
/// `fn tick_frost_walker(&mut self, addr: SocketAddr)` in
/// server.rs as: level =
/// `player.inv.armor_enchant_level(3, "frost_walker")`, feet =
/// floored `player.state.position`, cells =
/// `frost_walker_cells(level, feet, player.state.sneaking,
/// player.state.on_ground)` (also skip dead/spectator there);
/// per cell require `world.block_name(..) == "minecraft:water"`
/// (source only, not `flowing_water`), air above the cell, and
/// a biome-can-freeze probe (no such helper exists yet -- the
/// server lane must supply it, not pass `true` in warm biomes),
/// gate on `gm::frost_walker_can_form(level, water_source,
/// air_above, biome_can_freeze)`, then
/// `self.set_block_named(cell, dim, "minecraft:frosted_ice")`
/// (broadcasts + notifies; melting is already in block_tick).
pub fn frost_walker_cells(
    level: i32,
    feet: BlockPos,
    sneaking: bool,
    on_ground: bool,
) -> Vec<BlockPos> {
    if level <= 0 || sneaking || !on_ground {
        return Vec::new();
    }
    // Cap the radius at 16:
    // the registry radius grows +1/level with no bound, so a
    // command-granted or restored level of e.g. 100_000 made
    // this live per-tick caller scan and allocate ~(2r+1)^2
    // cells (a hang/OOM) every tick. 16 is far past the
    // vanilla maximum level II (radius 4).
    // Levels <= 14 (radius <= 16) are unchanged.
    let radius = gm::frost_walker_radius(level).min(16);
    if radius < 0 {
        return Vec::new();
    }
    let side = (2 * radius + 1) as usize;
    // Disc area is ~pi/4 of the bounding square; reserve
    // close to it instead of growing from empty each tick.
    let mut cells = Vec::with_capacity(side * side * 3 / 4 + 1);
    let r2 = i64::from(radius) * i64::from(radius);
    for dx in -radius..=radius {
        // Only the dz span inside the disc for this dx
        // (same cells, same dx-then-dz order as the full
        // square scan; corners are never visited).
        let rem = r2 - i64::from(dx) * i64::from(dx);
        let mut dz_max = (rem as f64).sqrt() as i64;
        while (dz_max + 1) * (dz_max + 1) <= rem {
            dz_max += 1;
        }
        while dz_max * dz_max > rem {
            dz_max -= 1;
        }
        let dz_max = dz_max as i32;
        for dz in -dz_max..=dz_max {
            // Saturating coords, like sleep_wake_candidates:
            // a corrupt feet position at an i32 extreme must
            // not wrap to the opposite world edge.
            cells.push((
                feet.0.saturating_add(dx),
                feet.1.saturating_sub(1),
                feet.2.saturating_add(dz),
            ));
        }
    }
    cells
}

impl Player {
    /// One 20-TPS server physics tick from client input (`None` = idle
    /// gravity/friction step). Mutates position/velocity/on_ground/
    /// fall_distance; returns the new feet position.
    ///
    /// Name-only entry point (tests / callers without decoded
    /// state): collision shapes use the name-only defaults in
    /// `block_collision_boxes`. Live server physics uses
    /// `physics_step_state_aware` below.
    pub fn physics_step(
        &mut self,
        world: &dyn BlockAccess,
        inp: Option<&PlayerAuthInput>,
    ) -> Vec3 {
        self.physics_step_impl(
            world, inp, &|_, _, _, _| BlockStateProps::unknown())
    }

    /// State-aware physics tick: identical step, but every
    /// collision shape is queried with the props the world
    /// carries for that cell (`StateAwareBlockAccess`).
    /// This is the live server entry point (server.rs
    /// auth-input prediction and idle tick over `World`,
    /// which decodes runtime ids into props).
    pub fn physics_step_state_aware<W: StateAwareBlockAccess>(
        &mut self,
        world: &W,
        inp: Option<&PlayerAuthInput>,
    ) -> Vec3 {
        self.physics_step_impl(
            world, inp,
            &|x, y, z, dim| world.block_state_props(x, y, z, dim))
    }

    fn physics_step_impl(
        &mut self,
        world: &dyn BlockAccess,
        inp: Option<&PlayerAuthInput>,
        state_props: &dyn Fn(i32, i32, i32, i32) -> BlockStateProps,
    ) -> Vec3 {
        // Wave-5 guards: a non-finite or absurd position must
        // never reach the shape-collection scan (floor() as
        // i32 saturates, turning the bounds loop into a hang).
        // Refuse the step, zero velocity, keep the position
        // for the caller to reject/resync; do not integrate.
        if !pos_finite(self.state.position)
            || self.state.position.0.abs() > 30_000_000.0
            || self.state.position.1.abs() > 30_000_000.0
            || self.state.position.2.abs() > 30_000_000.0
        {
            self.state.velocity = (0.0, 0.0, 0.0);
            self.state.on_ground = false;
            self.ground =
                velors_world::ground_support::GroundState::default();
            return self.state.position;
        }
        // Input liveness (cont. 13): auth flags / move_vec
        // reach here ungated (server.rs writes sneak/sprint
        // with no dead/sleeping/spawned check), so without
        // this mask a corpse, a sleeper or an unspawned
        // player integrated input direction -- at Swift
        // Sneak pace, if the leggings said so -- in the
        // prediction step, and could jump / climb / swim
        // up from under the covers. Masking the flags and
        // move_vec (not the whole step) keeps gravity,
        // friction and existing velocity integrating: a
        // knocked-back corpse still slides and falls, it
        // just cannot steer. A stale sleeping spectator
        // keeps its input, mirroring `sync_state`.
        let input_live = self.spawned
            && !self.dead
            && !(self.sleeping && !self.is_spectator());
        let flags = if input_live {
            inp.map(|i| i.flags).unwrap_or(0)
        } else {
            0
        };
        let yaw = if self.state.yaw.is_finite() {
            self.state.yaw as f64
        } else {
            0.0
        };
        let yaw_rad = yaw.to_radians();
        let forward = (-yaw_rad.sin(), yaw_rad.cos()); // yaw 0 = +Z
        let right = (-yaw_rad.cos(), -yaw_rad.sin());
        let f = |bit: u32| auth_flag(flags, bit) as i32 as f64;
        let mut fwd_in = (f(FLAG_UP).max(f(FLAG_UP_LEFT)).max(f(FLAG_UP_RIGHT)))
            - (f(FLAG_DOWN).max(f(FLAG_DOWN_LEFT)).max(f(FLAG_DOWN_RIGHT)));
        let mut strafe_in = (f(FLAG_RIGHT)
            .max(f(FLAG_UP_RIGHT))
            .max(f(FLAG_DOWN_RIGHT)))
            - (f(FLAG_LEFT).max(f(FLAG_UP_LEFT)).max(f(FLAG_DOWN_LEFT)));
        if let Some(inp) = inp {
            if input_live && fwd_in == 0.0 && strafe_in == 0.0 {
                // Client move_vec is untrusted: non-finite
                // components read as 0, magnitude clamps to
                // the unit disc via `mag` below.
                let clean = |v: f32| if v.is_finite() {
                    (v as f64).clamp(-1.0, 1.0)
                } else {
                    0.0
                };
                let (mvx, mvz) = inp.move_vec;
                fwd_in = clean(mvz);
                strafe_in = -clean(mvx);
            }
        }
        let mag = (fwd_in * fwd_in + strafe_in * strafe_in).sqrt();
        if mag > 1.0 {
            fwd_in /= mag;
            strafe_in /= mag;
        }
        let dir_x = forward.0 * fwd_in + right.0 * strafe_in;
        let dir_z = forward.1 * fwd_in + right.1 * strafe_in;

        // Stored velocity is sanitised the same way: a NaN
        // component zeroes instead of poisoning the scan
        // bounds, and no component exceeds the per-packet
        // movement cap in one tick.
        let clean_v = |v: f32| if v.is_finite() {
            (v as f64).clamp(-MAX_MOVE_PER_PACKET,
                             MAX_MOVE_PER_PACKET)
        } else {
            0.0
        };
        let (mut vx, mut vy, mut vz) = (
            clean_v(self.state.velocity.0),
            clean_v(self.state.velocity.1),
            clean_v(self.state.velocity.2),
        );
        // 072: honour flight only where the gamemode allows it
        // (a stale flying=true must not let survival/adventure fly).
        let flying = self.abilities().flying;
        // BH-lane17 medium sampling: physics_step previously had
        // NO water/lava buoyancy, ladder climb, cobweb stick or
        // ice/soul-sand ground factors — server prediction fought
        // the client in every fluid/climb (fall tracking already
        // reset there via is_fall_reset_block).
        let feet_cell = (
            self.state.position.0.floor() as i32,
            self.state.position.1.floor() as i32,
            self.state.position.2.floor() as i32,
        );
        let feet_name = world.block_name(
            feet_cell.0, feet_cell.1, feet_cell.2, self.dimension);
        let head_name = world.block_name(
            feet_cell.0, feet_cell.1 + 1, feet_cell.2, self.dimension);
        let below_name = world.block_name(
            feet_cell.0, feet_cell.1 - 1, feet_cell.2, self.dimension);
        // Velors ground support (ground_support::GroundState,
        // updated at the end of the previous physics step): the
        // block actually supporting the player drives ground
        // factors, not the centre column below the feet -- a
        // player straddling an edge on ice/soul sand was factored
        // by whichever block sat under the centre. Proximity-
        // checked against teleports that bypass note_teleport;
        // centre column only before the first grounded step.
        let support_name = match self.ground.supporting_block {
            Some(support)
                if support_near(support, feet_cell) =>
            {
                world.block_name(
                    support.x, support.y, support.z, self.dimension)
            }
            _ => below_name.clone(),
        };
        let feet_in_water =
            crate::live48::fluid_predicate::bedrock_is_water_block(&feet_name);
        let head_in_water =
            crate::live48::fluid_predicate::bedrock_is_water_block(&head_name);
        let in_water = feet_in_water || head_in_water;
        let in_lava = crate::live48::fluid_predicate::bedrock_is_lava_block(&feet_name)
            || crate::live48::fluid_predicate::bedrock_is_lava_block(&head_name);
        // Velors onClimbable per sampled cell (feet, head):
        // tag arm plus open trapdoor over a same-facing ladder
        // (below feet / below head=feet), spectator never.
        let spectator = self.is_spectator();
        let climbable = velors_world::climbing::bedrock_on_climbable(
                &feet_name, &below_name, spectator)
            || velors_world::climbing::bedrock_on_climbable(
                &head_name, &feet_name, spectator);
        let in_cobweb = short_block(&feet_name) == "cobweb"
            || short_block(&head_name) == "cobweb";
        let medium = velors_world::player_travel::bedrock_affected_by_fluids(flying)
            && (in_water || in_lava || climbable || in_cobweb);
        // Swim pose via velors-world `swimming` (Velors
        // `Player.updateSwimming`): sprint-swimming only, plain
        // wading keeps the standing pose, a passenger never
        // swims and the flying ability clears a stale pose.
        // Dead / sleeping / unspawned never take the pose here
        // either (`can_sprint` has no dead check, so the sprint
        // fact carries `input_live`).
        self.swimming = velors_world::swimming::bedrock_update_player(
            velors_world::swimming::BedrockSwimmingState {
                swimming: self.swimming,
                sprinting: input_live && self.effective_sprinting(),
                feet_in_water,
                head_in_water,
                passenger: self.riding.is_some(),
                flying,
                block_position: velors_core::position::BlockPos::new(
                    feet_cell.0, feet_cell.1, feet_cell.2,
                ),
            },
        );
        if flying {
            // Velors `player_travel::flying_speed`: ability
            // speed, doubled while sprinting (Bedrock bps).
            let speed = velors_world::player_travel::bedrock_ability_flying_speed(
                self.state.sprinting,
            ) / 20.0;
            vx += (dir_x * speed - vx) * 0.5;
            vz += (dir_z * speed - vz) * 0.5;
            let want_up = auth_flag(flags, FLAG_WANT_UP)
                || auth_flag(flags, FLAG_ASCEND)
                || auth_flag(flags, FLAG_JUMP_DOWN);
            let want_down = auth_flag(flags, FLAG_WANT_DOWN)
                || auth_flag(flags, FLAG_DESCEND)
                || auth_flag(flags, FLAG_SNEAK_DOWN);
            let vertical_speed =
                velors_world::player_travel::bedrock_ability_flying_speed(false)
                    / 20.0;
            let target_vy = if want_up {
                vertical_speed
            } else if want_down {
                -vertical_speed
            } else {
                0.0
            };
            vy += (target_vy - vy) * 0.5;
            self.reset_fall_tracking();
        } else {
            let sprinting = input_live && self.effective_sprinting();
            // Swift Sneak (leggings) + Depth Strider (boots)
            // via gameplay's one-call plan: it encodes the
            // sneaking/blocking split (blocking alone keeps
            // the plain 0.3 pace) and the water-only Depth
            // Strider multiplier on the existing swim targets.
            // Worn pieces only, via inventory's
            // `worn_enchantments` accessor (present, count
            // > 0, equipping into exactly this slot) -- so a
            // ghost/wrong-slot piece grants neither enchant.
            // This replaces the local closure that copied
            // that guard; one owner for the worn rule now.
            let speed_plan = gm::worn_movement_speed_plan(
                &self.inv.worn_enchantments(2),
                &self.inv.worn_enchantments(3),
                gm::WornMovementSpeedInput {
                    walk_speed: WALK_SPEED,
                    sprint_speed: SPRINT_SPEED,
                    sneaking: input_live && self.state.sneaking,
                    blocking: input_live && self.blocking,
                    sprinting,
                    in_water,
                    in_lava,
                    wade_swim_target: 1.4,
                    sprint_swim_target: 2.2,
                    lava_swim_target: 0.9,
                },
            );
            let mut speed = speed_plan.ground_speed / 20.0;
            // /effect speed|slowness + /attribute movement_speed scale
            self.sync_state();
            // BH managed lane: Soul Speed boots add to the
            // movement attribute (not a multiplier) on soul
            // sand AND soul soil, and cancel soul sand's 0.4x
            // ground factor (ground_speed_factor below).
            let soul_speed_level = if self.state.on_ground {
                self.inv.armor_enchant_level(3, "soul_speed")
            } else {
                0
            };
            let base_attribute = self.state.attr_overrides
                .get("movement_speed")
                .copied()
                .unwrap_or(MOVEMENT_ATTRIBUTE) as f64;
            let attribute = soul_speed_attribute_value(
                movement_attribute_value(&self.state) as f64,
                base_attribute,
                short_block(&support_name),
                soul_speed_level,
                self.state.on_ground,
            );
            speed *= attribute
                / (MOVEMENT_ATTRIBUTE as f64
                    * if self.state.sprinting {
                        SPRINT_MULTIPLIER as f64
                    } else {
                        1.0
                    });
            // BH-lane17 ground factors: soul sand / honey slow
            // to 0.4x, powder snow 0.9x; ice family is slippery
            // (retention 0.98, slime 0.8) vs default 0.6.
            if self.state.on_ground {
                speed *= ground_speed_factor(
                    short_block(&support_name),
                    soul_speed_level,
                );
            }
            // Friction coefficients are owned by
            // velors_world::movement_properties (blue ice 0.989,
            // other ice 0.98, slime/honey 0.8, default 0.6).
            let slipperiness = f64::from(
                velors_world::movement_properties::bedrock_coefficients(short_block(
                    &support_name,
                ))
                .friction,
            );
            let friction = velors_world::living_motion::bedrock_air_drag(
                false, 1.0,
            ) * if self.state.on_ground {
                slipperiness
            } else {
                1.0
            };
            let accel = speed * (1.0 - friction);
            vx += dir_x * accel;
            vz += dir_z * accel;
            if auth_flag(flags, FLAG_START_JUMPING) && self.state.on_ground {
                // Velors `jumpFromGround` via velors-world
                // `living_motion`: jump strength (attribute
                // override or vanilla 0.42) scaled by the block
                // jump factor (honey halves it), Jump Boost added
                // after, sprint impulse along yaw. `None` is
                // Velors's power gate: no jump at all.
                let jump_strength = self
                    .state
                    .attr_overrides
                    .get("jump_strength")
                    .copied()
                    .map(f64::from)
                    .filter(|v| v.is_finite())
                    .unwrap_or(crate::entities::JUMP_VELOCITY);
                if let Some(jumped) =
                    velors_world::living_motion::bedrock_jump_from_ground(
                        velors_core::geometry::Vec3::new(vx, vy, vz),
                        jump_strength,
                        velors_world::movement_support::bedrock_ground_jump_factor(
                            &feet_name,
                            &support_name,
                        ) as f32,
                        self.effects.get("jump_boost").map(|(a, _)| *a),
                        sprinting,
                        yaw as f32,
                    )
                {
                    vx = jumped.x;
                    vy = jumped.y;
                    vz = jumped.z;
                    self.note_jump(sprinting);
                    self.state.on_ground = false;
                }
            }
            // BH-lane17 medium velocity shaping (vanilla values;
            // swim look adjustment via velors-world
            // `player_travel`, below).
            if in_water || in_lava {
                // Velors living_fluid owns the travel numbers
                // (vertical drag, falling adjustment, lava extra
                // gravity; head in lava = deep-lava defaults).
                // Depth Strider is already applied to the plan's
                // swim target (water only; lava untouched).
                let shaped = velors_world::living_fluid::bedrock_fluid_velocity(
                    velors_world::living_fluid::BedrockFluidTravel {
                        velocity: velors_core::geometry::Vec3::new(vx, vy, vz),
                        direction_x: dir_x,
                        direction_z: dir_z,
                        swim_target: speed_plan.swim_target / 20.0,
                        in_lava,
                        lava_deep: crate::live48::fluid_predicate::bedrock_is_lava_block(
                            &head_name),
                        sprinting,
                        gravity: crate::entities::GRAVITY,
                    },
                );
                vx = shaped.x;
                vy = shaped.y;
                vz = shaped.z;
                if auth_flag(flags, FLAG_JUMP_DOWN)
                    || auth_flag(flags, FLAG_WANT_UP)
                    || auth_flag(flags, FLAG_ASCEND)
                {
                    vy = velors_world::living_motion::bedrock_swim_vertical(
                        vy, true,
                    )
                    .min(0.2);
                }
                if self.swimming {
                    // Sprint-swim look adjustment, owned by
                    // velors-world `player_travel` (Velors
                    // gate/scale; probe cell at y + 0.9).
                    let pitch = if self.state.pitch.is_finite() {
                        self.state.pitch as f64
                    } else {
                        0.0
                    };
                    let look_y = -pitch.to_radians().sin();
                    let probe_name = world.block_name(
                        self.state.position.0.floor() as i32,
                        (self.state.position.1 as f64 + 0.9).floor() as i32,
                        self.state.position.2.floor() as i32,
                        self.dimension,
                    );
                    let fluid_at_probe =
                        crate::live48::fluid_predicate::bedrock_is_water_block(&probe_name)
                            || crate::live48::fluid_predicate::bedrock_is_lava_block(&probe_name);
                    vy = velors_world::player_travel::bedrock_swim_velocity_y(
                        vy,
                        look_y,
                        self.riding.is_some(),
                        auth_flag(flags, FLAG_JUMP_DOWN)
                            || auth_flag(flags, FLAG_WANT_UP)
                            || auth_flag(flags, FLAG_ASCEND),
                        fluid_at_probe,
                    );
                }
                // Bubble column drag (cont. 24): the column
                // is water to every probe above, so without
                // this the step shaped plain swim velocity
                // and an idle player neither rose on soul
                // sand nor sank on magma server-side.
                // Direction: decoded `drag_down` props,
                // then embedded name state, then the block
                // under the column (name-only callers);
                // an orphan column over neither soul sand
                // nor magma drags nothing. Surface boost
                // when the cell above the topmost bubble
                // cell the body spans is not fluid.
                // Passengers exempt: boat bubble launch /
                // drag is server.rs vehicle physics.
                if self.riding.is_none() {
                    let bubble_top = if short_block(&head_name)
                        == "bubble_column"
                    {
                        Some(feet_cell.1 + 1)
                    } else if short_block(&feet_name)
                        == "bubble_column"
                    {
                        Some(feet_cell.1)
                    } else {
                        None
                    };
                    if let Some(top_y) = bubble_top {
                        let top_name = if top_y == feet_cell.1 {
                            &feet_name
                        } else {
                            &head_name
                        };
                        let props = state_props(
                            feet_cell.0, top_y, feet_cell.2,
                            self.dimension);
                        let drag_down = match props.get("drag_down")
                        {
                            Some(value)
                                if prop_value_true(Some(value)) =>
                            {
                                Some(true)
                            }
                            Some(value)
                                if prop_value_eq(
                                    Some(value), "false")
                                    || prop_value_eq(
                                        Some(value), "0") =>
                            {
                                Some(false)
                            }
                            _ => embedded_state_bool(
                                top_name, "drag_down"),
                        };
                        let base: String = match drag_down {
                            Some(true) => "magma_block".to_string(),
                            Some(false) => "soul_sand".to_string(),
                            None => {
                                // Bounded scan to the column
                                // base (world height is well
                                // under the bound; a taller
                                // corrupt column fails closed
                                // with no drag).
                                let mut base = String::new();
                                let mut y = top_y;
                                for _ in 0..512 {
                                    y -= 1;
                                    let name = world.block_name(
                                        feet_cell.0, y,
                                        feet_cell.2,
                                        self.dimension);
                                    if short_block(&name)
                                        != "bubble_column"
                                    {
                                        base = name.into_owned();
                                        break;
                                    }
                                }
                                base
                            }
                        };
                        let above = world.block_name(
                            feet_cell.0, top_y + 1, feet_cell.2,
                            self.dimension);
                        let at_surface = !crate::live48::fluid_predicate::bedrock_is_water_block(&above);
                        if let Some(dragged) =
                            bubble_column_drag_vy(
                                vy, &base, at_surface)
                        {
                            vy = dragged;
                        }
                    }
                }
                self.reset_fall_tracking();
            } else if climbable {
                // Velors `handle_on_climbable` clamp slice via
                // velors-world `living_air` (Bedrock-shaped):
                // velorstal clamp 0.15, fall clamp -0.15,
                // sneak holds, jump climbs 0.2.
                let climbed =
                    velors_world::living_air::bedrock_climb_velocity(
                        velors_core::geometry::Vec3::new(vx, vy, vz),
                        input_live && self.state.sneaking,
                        auth_flag(flags, FLAG_JUMP_DOWN)
                            || auth_flag(flags, FLAG_START_JUMPING),
                    );
                vx = climbed.x;
                vy = climbed.y;
                vz = climbed.z;
                self.reset_fall_tracking();
            } else if in_cobweb {
                // Vanilla stuck multiplier (0.25, 0.05, 0.25).
                vx *= 0.25;
                vy *= 0.05;
                vz *= 0.25;
                self.reset_fall_tracking();
            }
        }

        let height = self.collision_height();
        let pos = self.state.position;
        if self.abilities().no_clip {
            // 072 noclip: integrate velocity with NO block collision
            // (creative flight still collides, below). Previously
            // spectator physics collided like survival, so the
            // server prediction fought the noclip client.
            let new_pos = (
                pos.0 + vx as f32,
                pos.1 + vy as f32,
                pos.2 + vz as f32,
            );
            self.state.position = new_pos;
            self.state.on_ground = false;
            self.ground =
                velors_world::ground_support::GroundState::default();
            self.state.velocity = (vx as f32, vy as f32, vz as f32);
            self.reset_fall_tracking();
            return self.state.position;
        }
        if !collision_box_sane(height, self.collision_width()) {
            // Corrupt dimensions (see `collision_box_sane`):
            // the shape-collection scan below would iterate
            // the absurd box cell by cell (only its reserve
            // was capped). Refuse the step like a corrupt
            // position; noclip above already returned, so a
            // spectator is never frozen by this.
            self.state.velocity = (0.0, 0.0, 0.0);
            self.state.on_ground = false;
            self.ground =
                velors_world::ground_support::GroundState::default();
            return self.state.position;
        }
        // BH133: collision + step-up is Velors's
        // `world_movement::resolve_bedrock_movement`
        // (vanilla Entity.collide collection order / step
        // decision over the block scan), fed per-cell
        // `VoxelShape`s for the swept bounds:
        // `block_collision_boxes` gives partial shapes
        // (slab/stairs/fence/carpet/bed/chest/door/...) by
        // block name, full cubes fall back to `is_solid`.
        // Bounds come from Velors's `entity_collision_bounds`,
        // inflated by one block so step candidates above the
        // swept box (and tall fences below it) are
        // collected too.
        use velors_core::geometry::{
            entity_collision_bounds, Aabb, Vec3 as HVec3,
            VoxelShape,
        };
        let half = self.collision_width() / 2.0;
        let aabb = Aabb::new(
            HVec3::new(pos.0 as f64 - half, pos.1 as f64,
                       pos.2 as f64 - half),
            HVec3::new(pos.0 as f64 + half, pos.1 as f64 + height,
                       pos.2 as f64 + half),
        );
        let movement = HVec3::new(vx, vy, vz);
        let bounds = entity_collision_bounds(
            movement, aabb,
            crate::entities::STEP_HEIGHT as f32)
            .inflate(HVec3::new(1.0, 1.0, 1.0));
        let (bmin, bmax) = (bounds.min_position(), bounds.max_position());
        let (x0, x1) = (bmin.x.floor() as i32,
                        bmax.x.floor() as i32);
        let (y0, y1) = (bmin.y.floor() as i32,
                        bmax.y.floor() as i32);
        let (z0, z1) = (bmin.z.floor() as i32,
                        bmax.z.floor() as i32);
        // Reserve for the scanned volume (capped: a corrupt
        // velocity must not turn the reserve itself into the
        // allocation blow-up) instead of regrowing per cell.
        let scan_cells = ((x1 as i64 - x0 as i64 + 1).clamp(0, 64)
            as usize)
            .saturating_mul(
                (y1 as i64 - y0 as i64 + 1).clamp(0, 64) as usize)
            .saturating_mul(
                (z1 as i64 - z0 as i64 + 1).clamp(0, 64) as usize)
            .min(1024);
        let mut shapes: Vec<VoxelShape> =
            Vec::with_capacity(scan_cells);
        let mut cells: Vec<
            velors_world::world_movement::BedrockCollisionCell,
        > = Vec::with_capacity(scan_cells);
        for bx in x0..=x1 {
            for by in y0..=y1 {
                for bz in z0..=z1 {
                    let name = world.block_name(
                        bx, by, bz, self.dimension);
                    // Common cells skip the props decode and
                    // the shape table entirely; a full cube
                    // lands in the same `is_solid` arm the
                    // table's `None` used to reach.
                    match common_cell(short_block(&name)) {
                        Some(CommonCell::Empty) => continue,
                        Some(CommonCell::FullCube) => {
                            if world.is_solid(
                                bx, by, bz, self.dimension)
                            {
                                shapes.push(
                                    VoxelShape::block().moved(
                                        HVec3::new(bx as f64,
                                                   by as f64,
                                                   bz as f64)));
                                cells.push(
                                    velors_world::world_movement::BedrockCollisionCell::new(
                                        [bx, by, bz],
                                        vec![VoxelShape::block()]));
                            }
                            continue;
                        }
                        None => {}
                    }
                    // Props are caller-carried: `unknown`
                    // on the name-only path (defaults), real
                    // decoded state via
                    // `physics_step_state_aware` (live).
                    // Neighbour-aware boxes: fence/wall/
                    // pane/bars arms are resolved against
                    // the four velorstal neighbours here
                    // (Tier-B-unverified arm numbers).
                    let props = state_props(
                        bx, by, bz, self.dimension);
                    // Powder snow collision is contextual
                    // (Velors `PowderSnowBlock`): the name-only
                    // table answers empty, so the live subject
                    // decision comes from velors-world
                    // `powder_snow_collision` — leather boots
                    // hold the player up unless sneaking, a
                    // fall over 2.5 lands on the 0.9 shape.
                    if short_block(&name) == "powder_snow" {
                        let mut local: Vec<VoxelShape> = Vec::new();
                        for b in velors_world::powder_snow_collision::bedrock_powder_snow_boxes(
                            velors_world::powder_snow_collision::BedrockPowderSnowSubject {
                                fall_distance: self.fall_distance as f64,
                                falling_block: false,
                                walkable_type: false,
                                leather_boots: self
                                    .worn_armor_name(3)
                                    .map(short_block)
                                    == Some("leather_boots"),
                                living: true,
                                descending: input_live
                                    && self.state.sneaking,
                            },
                            pos.1 as f64,
                            by,
                        ) {
                            let shape = VoxelShape::from_box(
                                Aabb::new(
                                    HVec3::new(b[0], b[1], b[2]),
                                    HVec3::new(b[3], b[4], b[5]),
                                ))
                            .unwrap_or_else(|_|
                                VoxelShape::empty());
                            shapes.push(shape.clone().moved(HVec3::new(
                                bx as f64, by as f64,
                                bz as f64)));
                            local.push(shape);
                        }
                        if !local.is_empty() {
                            cells.push(
                                velors_world::world_movement::BedrockCollisionCell::new(
                                    [bx, by, bz], local));
                        }
                        continue;
                    }
                    match connected_collision_boxes(
                        world, self.dimension, bx, by, bz,
                        &name, &props, state_props) {
                        Some(boxes) => {
                            let mut local: Vec<VoxelShape> =
                                Vec::with_capacity(boxes.len());
                            for b in boxes {
                                let shape = VoxelShape::from_box(
                                    Aabb::new(
                                        HVec3::new(b[0], b[1], b[2]),
                                        HVec3::new(b[3], b[4], b[5]),
                                    ))
                                .unwrap_or_else(|_|
                                    VoxelShape::empty());
                                shapes.push(shape.clone().moved(
                                    HVec3::new(
                                        bx as f64, by as f64,
                                        bz as f64)));
                                local.push(shape);
                            }
                            if !local.is_empty() {
                                let mut cell =
                                    velors_world::world_movement::BedrockCollisionCell::new(
                                        [bx, by, bz], local);
                                cell.moving_piston = matches!(
                                    short_block(&name),
                                    "moving_block" | "moving_piston");
                                cells.push(cell);
                            }
                        }
                        None if world.is_solid(
                            bx, by, bz, self.dimension) =>
                        {
                            shapes.push(VoxelShape::block().moved(
                                HVec3::new(bx as f64, by as f64,
                                           bz as f64)));
                            cells.push(
                                velors_world::world_movement::BedrockCollisionCell::new(
                                    [bx, by, bz],
                                    vec![VoxelShape::block()]));
                        }
                        None => {}
                    }
                }
            }
        }
        // Velors `Player.maybeBackOffFromEdge` via velors-world
        // `edge_backoff` (verbatim Velors copy): a sneaking
        // (Bedrock shift-key) player backs off in 0.05 steps
        // instead of walking off an edge. Probes run against
        // the same collected collision shapes as the resolve
        // below; no local duplicate edge logic remains.
        struct EdgeWorld<'a> {
            shapes: &'a [VoxelShape],
            sneaking: bool,
            on_ground: bool,
        }
        impl velors_world::edge_backoff::EdgeBackoffWorld
            for EdgeWorld<'_>
        {
            type Error = std::convert::Infallible;
            fn max_up_step(&mut self) -> Result<f32, Self::Error> {
                Ok(crate::entities::STEP_HEIGHT as f32)
            }
            fn staying_on_ground_surface(
                &mut self,
            ) -> Result<bool, Self::Error> {
                Ok(self.sneaking)
            }
            fn on_ground(&mut self) -> Result<bool, Self::Error> {
                Ok(self.on_ground)
            }
            fn no_collision(
                &mut self,
                bounds: Aabb,
            ) -> Result<bool, Self::Error> {
                Ok(self.shapes.iter().all(|shape| {
                    shape
                        .boxes()
                        .iter()
                        .all(|b| !b.intersects(bounds))
                }))
            }
        }
        let movement = velors_world::edge_backoff::back_off_from_edge(
            &mut EdgeWorld {
                shapes: &shapes,
                sneaking: input_live && self.state.sneaking,
                on_ground: self.state.on_ground,
            },
            velors_world::edge_backoff::EdgeBackoffInput {
                movement,
                bounds: aabb,
                flying,
                self_or_player: true,
                fall_distance: self.fall_distance as f64,
                query_budget: 1_000_000,
            },
        )
        .unwrap_or(movement);
        // Velors move gate (arismoko/velors#2414): this physical
        // Entity.move is armed once and the collision resolve below
        // runs with the gate's decision, not the raw movement. The
        // Bedrock server has no mod listener, so the decision is the
        // requested movement unchanged (Velors's no-listener answer);
        // a future listener cancel/replacement lands here only.
        let mut move_gate = velors_world::move_gate::MoveGate::new();
        move_gate.arm(
            velors_world::entity_move::MoverType::SelfMovement,
            movement,
        );
        let movement = move_gate.delta();
        vx = movement.x;
        vz = movement.z;
        // The copied Entity.collide collection (entity shapes,
        // border, then the vanilla block scan) owns the resolve;
        // the flat shape list above now only feeds edge-backoff
        // probes and ground support. No entity/border shapes are
        // selected on this path yet, as before.
        let resolved =
            velors_world::world_movement::resolve_bedrock_movement(
                &cells,
                &[],
                None,
                velors_world::collision_context::CollisionContext::position(
                    pos.1 as f64)
                .with_descending(input_live && self.state.sneaking)
                .with_entity_kind(
                    velors_world::collision_context::EntityContextKind::Player),
                aabb,
                movement,
                crate::entities::STEP_HEIGHT as f32,
                self.state.on_ground,
            )
            .unwrap_or(HVec3::ZERO);
        let new_pos = (
            (pos.0 as f64 + resolved.x) as f32,
            (pos.1 as f64 + resolved.y) as f32,
            (pos.2 as f64 + resolved.z) as f32,
        );
        self.state.position = new_pos;
        if resolved.x != vx {
            vx = 0.0;
        }
        if resolved.z != vz {
            vz = 0.0;
        }
        let hit_up = vy > 0.0 && resolved.y != vy;
        let hit_down = vy < 0.0 && resolved.y != vy;
        // Peak-Y fall tracking on every landing path. The old
        // else-branch silently zeroed fall_distance when the step
        // ended within 0.01 of the surface, eating the fall.
        // Grounded probe must use the same props source as
        // the shape collection above: the old call here was
        // `self.on_ground_at(world, ..)` (name-only), so on
        // the live state-aware path snow layers / gate open /
        // door facing silently reverted to defaults for the
        // grounded decision even though movement collision
        // had used real props. Spectator guard kept from
        // `on_ground_at` (noclip never grounds).
        // Pose height, not standing height: the movement
        // AABB above used `height`, so the grounded probe
        // must too (sneak/swim under a slab ceiling).
        let grounded = hit_down
            || (!hit_up && vy <= 0.0 && !self.is_spectator()
                && pos_finite(new_pos)
                && aabb_collides_query(
                    world, self.dimension,
                    new_pos.0 as f64, new_pos.1 as f64 - 0.01,
                    new_pos.2 as f64,
                    height,
                    self.collision_width(),
                    state_props));
        // Velors Entity.setOnGroundWithMovement
        // (velors_world::ground_support): GroundState is the
        // ground record -- on_ground, velorstal collision,
        // onGroundNoBlocks retry at the pre-movement footprint
        // and the supporting block -- selected from the same
        // collected shapes the resolve used, foot-box filtered
        // exactly as findSupportingBlock filters block
        // collisions. state.on_ground mirrors it for the Bedrock
        // wire; support_name and the fall-landing surface read
        // supporting_block back, so no centre-column duplicate
        // decides ground behaviour any more.
        let new_aabb = Aabb::new(
            HVec3::new(new_pos.0 as f64 - half, new_pos.1 as f64,
                       new_pos.2 as f64 - half),
            HVec3::new(new_pos.0 as f64 + half,
                       new_pos.1 as f64 + height,
                       new_pos.2 as f64 + half),
        );
        let _ = self.ground.set_with_movement(
            grounded,
            velors_world::entity_move::velorstal_axis_blocked(
                movement.x, resolved.x)
                || velors_world::entity_move::velorstal_axis_blocked(
                    movement.z, resolved.z),
            new_aabb,
            Some(resolved),
            |foot| {
                Ok::<_, std::convert::Infallible>(
                    velors_world::ground_support::select_supporting_block(
                        HVec3::new(new_pos.0 as f64, new_pos.1 as f64,
                                   new_pos.2 as f64),
                        shapes.iter()
                            .filter(|shape| shape.boxes().iter()
                                .any(|b| b.intersects(foot)))
                            .filter_map(|shape| {
                                velors_world::ground_support::supporting_candidate(shape)
                            }),
                    ))
            },
        );
        self.state.on_ground = self.ground.on_ground;
        if grounded || hit_up {
            vy = 0.0;
        }
        if !flying && (in_water || in_lava) {
            // Velors jumpOutOfFluid via living_fluid, gated by
            // Velors Entity.isFree via free_space: a swimmer
            // blocked velorstally whose stepped-up probe box is
            // free gets vy = 0.3 to climb onto the bank. Free is
            // vanilla's pair -- no collision AND no liquid in the
            // moved box; the old closure answered collision only,
            // so a probe box still holding water/lava (or a
            // waterlogged cell) wrongly launched the swimmer.
            struct FreeWorld<'a> {
                world: &'a dyn BlockAccess,
                dimension: i32,
                state_props:
                    &'a dyn Fn(i32, i32, i32, i32) -> BlockStateProps,
            }
            impl velors_world::free_space::FreeSpaceWorld
                for FreeWorld<'_>
            {
                type Error = std::convert::Infallible;
                fn no_collision(
                    &mut self, bounds: Aabb,
                ) -> Result<bool, Self::Error> {
                    let (min, max) = (
                        bounds.min_position(), bounds.max_position());
                    Ok(!aabb_collides_query(
                        self.world, self.dimension,
                        (min.x + max.x) / 2.0, min.y,
                        (min.z + max.z) / 2.0,
                        max.y - min.y, max.x - min.x,
                        self.state_props))
                }
                fn contains_any_liquid(
                    &mut self, bounds: Aabb,
                ) -> Result<bool, Self::Error> {
                    // Velors LevelReader.containsAnyLiquid, owned by
                    // velors-world fluid_occupancy (Bedrock cell
                    // entry): floored inclusive box, section order,
                    // getFluidState predicate incl. waterlogged /
                    // waterlogged_bit / kelp. Errors (nonfinite
                    // bounds, budget, undecodable liquid state) fail
                    // closed: the probe box counts as holding liquid,
                    // so isFree never launches on unknown state.
                    let (minimum_y, maximum_y) = match self.dimension {
                        0 => (-64, 319),
                        1 => (0, 127),
                        _ => (0, 255),
                    };
                    let world = self.world;
                    let dimension = self.dimension;
                    let state_props = self.state_props;
                    Ok(velors_world::fluid_occupancy::bedrock_contains_any_liquid_cells(
                        bounds,
                        4096,
                        minimum_y,
                        maximum_y,
                        |pos| {
                            Ok::<_, std::convert::Infallible>(
                                velors_world::chunk::BlockState {
                                    name: world
                                        .block_name(pos.x, pos.y, pos.z, dimension)
                                        .into_owned(),
                                    properties: state_props(
                                        pos.x, pos.y, pos.z, dimension)
                                        .pairs()
                                        .iter()
                                        .cloned()
                                        .collect(),
                                })
                        },
                    )
                    .unwrap_or(true))
                }
            }
            let velorstal_collision =
                velors_world::entity_move::velorstal_axis_blocked(
                    movement.x, resolved.x)
                    || velors_world::entity_move::velorstal_axis_blocked(
                        movement.z, resolved.z);
            let jumped = velors_world::living_fluid::bedrock_jump_out_of_fluid(
                velors_core::geometry::Vec3::new(movement.x, vy, movement.z),
                velorstal_collision,
                new_pos.1 as f64,
                pos.1 as f64,
                |probe| {
                    velors_world::free_space::offset_is_free(
                        &mut FreeWorld {
                            world,
                            dimension: self.dimension,
                            state_props,
                        },
                        new_aabb,
                        probe,
                    )
                    .unwrap_or(false)
                },
            );
            vy = jumped.y;
        }
        // Simulated sample (predicted or idle): landing may
        // queue here, but the fall peak must come only from
        // accepted client positions / teleport seed /
        // knockback apex. Simulation velocity can be a
        // teleport-resync jump artefact; letting it raise
        // the peak invented fall height (+1 damage on exact
        // falls, reproduced live after the auth-only fix
        // because idle physics + survival tick still fed
        // simulated positions as authoritative).
        self.observe_position(world, new_pos, grounded, false);
        if !flying && !medium {
            // Velors `travel_in_air` gravity/drag slice via
            // velors-world `living_air` (Bedrock numbers:
            // 0.98 drag retention, gravity before vertical
            // drag, terminal / slow-falling caps).
            // Post-move ground friction is the supporting
            // block's own coefficient (movement_properties:
            // ice 0.98, blue ice 0.989, slime/honey 0.8,
            // default 0.6), read from the post-move support
            // record -- the old unconditional 0.6 damped stored
            // velocity on ice/slime like plain ground, fighting
            // the slippery acceleration above.
            let ground_friction = f64::from(
                velors_world::movement_properties::bedrock_coefficients(
                    short_block(&match self.ground.supporting_block {
                        Some(support) => world.block_name(
                            support.x,
                            support.y,
                            support.z,
                            self.dimension,
                        ),
                        None => support_name.clone(),
                    }),
                )
                .friction,
            );
            let decayed =
                velors_world::living_air::bedrock_post_move_velocity(
                    velors_core::geometry::Vec3::new(vx, vy, vz),
                    self.state.on_ground,
                    ground_friction,
                    // Velors effective gravity via `living_motion`:
                    // attribute override or vanilla 0.08, capped
                    // at 0.01 while falling with Slow Falling
                    // (the -0.125 terminal cap below still applies).
                    velors_world::living_motion::bedrock_effective_gravity(
                        vy,
                        self.state
                            .attr_overrides
                            .get("gravity")
                            .copied()
                            .map(f64::from)
                            .filter(|v| v.is_finite())
                            .unwrap_or(crate::entities::GRAVITY),
                        self.has_effect("slow_falling"),
                        false,
                    ),
                    velors_world::living_motion::bedrock_air_drag(false, 1.0),
                    crate::entities::TERMINAL_VELOCITY,
                    self.has_effect("slow_falling"),
                );
            vx = decayed.x;
            vy = decayed.y;
            vz = decayed.z;
        }
        self.state.velocity = (vx as f32, vy as f32, vz as f32);
        self.state.position
    }
}

/// Tier-B collision constants: the SINGLE named place for every
/// fence/wall/pane/bars/gate box number below (collision phase
/// gate review, docs/COLLISION_PHASE_GATE_REVIEW.md §3).
///
/// All values here are UNVERIFIED Java-derived candidates. The
/// Phase 2 gate is NOT SATISFIED: `cached-collision.nbt` is
/// missing from the repo, so no oracle dump backs these numbers
/// and EXBY's phone tests have not decided them yet. They must
/// not be described as verified Bedrock geometry anywhere.
/// The bare `block_collision_boxes*` API (no neighbours in
/// scope) still returns post-only shapes at the CURRENT_*
/// values. The neighbour-aware caller
/// (`connected_collision_boxes`, wired into `physics_step_impl`
/// and `aabb_collides_query`) models post + arms at the
/// CANDIDATE_* numbers below. That wiring does NOT satisfy
/// the Phase 2 gate: the numbers remain unverified candidates
/// until an oracle dump or EXBY's phone verdict (incl. the
/// four-fence fall-through test for the narrowed fence post)
/// corrects/confirms them in one edit here.
pub mod tier_b_unverified {
    /// Current fence AND wall post inset (8/16-wide post).
    pub const CURRENT_FENCE_WALL_POST_INSET: f64 = 0.25;
    /// Current pane/bars post inset (2/16-wide post).
    pub const CURRENT_PANE_BARS_POST_INSET: f64 = 0.4375;
    /// Current fence/wall/closed-gate collision height.
    pub const CURRENT_POST_HEIGHT: f64 = 1.5;
    /// Current closed-gate panel inset (panel across centre).
    pub const CURRENT_GATE_PANEL_INSET: f64 = 0.375;
    /// Candidate fence post width (6/16); applied only on
    /// the neighbour-aware path, unverified.
    pub const CANDIDATE_FENCE_POST_WIDTH: f64 = 0.375;
    /// Candidate fence arm width (6/16); neighbour-aware
    /// path only, unverified.
    pub const CANDIDATE_FENCE_ARM_WIDTH: f64 = 0.375;
    /// Candidate wall post width (8/16).
    pub const CANDIDATE_WALL_POST_WIDTH: f64 = 0.5;
    /// Candidate wall arm width (6/16), low and tall alike.
    pub const CANDIDATE_WALL_ARM_WIDTH: f64 = 0.375;
    /// Candidate pane/bars arm width (2/16); neighbour-
    /// aware path only, unverified.
    pub const CANDIDATE_PANE_BARS_ARM_WIDTH: f64 = 0.125;
    /// Candidate arm collision height, incl. low=tall wall arms.
    pub const CANDIDATE_ARM_HEIGHT: f64 = 1.5;
    /// Candidate: no separate post column when the derived
    /// wall post is clear (straight wall); applied on the
    /// neighbour-aware path, unverified.
    pub const CANDIDATE_WALL_NO_POST_COLUMN_WHEN_POST_BIT_CLEAR:
        bool = true;
}

/// Cached-collision Phase 2 contract, as code so the gate
/// cannot be talked past: Tier-B numbers in
/// `tier_b_unverified` become verified Bedrock geometry
/// ONLY when every evidence item below is present. Today
/// none is: `cached-collision.nbt` is missing from the
/// repo and EXBY's phone verdict on the arm/post shapes
/// is still owed, so `GATE_SATISFIED` is `false` and must
/// stay `false` until the evidence lands in the same edit
/// that flips it (with the corrected numbers, if any).
///
/// What the oracle dump must contain, per probe in
/// `REQUIRED_PROBES`: block runtime id + decoded props,
/// the four velorstal neighbours (name + props) and the
/// block above, and the collision boxes in block-local
/// `[min_x, min_y, min_z, max_x, max_y, max_z]` form --
/// the exact shape `block_collision_boxes_with_props` /
/// `connected_collision_boxes` return, so the comparison
/// is mechanical. Boxes arriving from the dump must pass
/// `validate_candidate_boxes` before any constant is
/// edited from them; a malformed dump changes nothing.
pub mod cached_collision_phase2 {
    /// Oracle file the gate is waiting on (absent today).
    pub const ORACLE_FILE: &str = "cached-collision.nbt";
    /// The gate, honestly: NOT satisfied. Flipping this
    /// without the evidence below is a false claim.
    pub const GATE_SATISFIED: bool = false;
    /// Probes the dump + phone test must cover before any
    /// Tier-B number is called verified. Gate/door hinge
    /// and `in_wall` geometry are listed because Phase 1
    /// deliberately does not model them (no guessed offset).
    pub const REQUIRED_PROBES: &[&str] = &[
        "fence isolated post",
        "fence line north-south and east-west arms",
        "fence corner and T junction arms",
        "four fences meeting: fall-through gap",
        "fence beside sturdy full cube",
        "fence beside glass (non-sturdy face)",
        "fence beside aligned and misaligned gate",
        "wall isolated post",
        "wall straight low: post column present or not",
        "wall straight tall (covered sides)",
        "wall corner and T junction post",
        "wall beside pane/bars and beside fence",
        "pane/bars isolated post",
        "pane/bars arm and corner",
        "fence gate closed each facing",
        "fence gate open each facing",
        "fence gate in_wall each facing",
        "door closed/open each facing and hinge",
        "trapdoor closed bottom/top, open each facing",
        "slab bottom/top/double, stairs each facing/half",
        "snow layers 1..8 (height 0..7)",
    ];
    /// Evidence checklist for the gate. All four are
    /// required; partial evidence keeps Tier-B honest.
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct Phase2Evidence {
        /// `cached-collision.nbt` present in the repo.
        pub oracle_dump_present: bool,
        /// Every `REQUIRED_PROBES` case present in it.
        pub all_required_probes_covered: bool,
        /// Constants re-derived from the dump (one edit
        /// in `tier_b_unverified`), not merely eyeballed.
        pub constants_rederived_from_dump: bool,
        /// EXBY phone verdict on the resulting shapes
        /// (diagonal fence slip, four-fence fall-through,
        /// straight-wall thickness, pane arm).
        pub phone_verdict_recorded: bool,
    }
    impl Phase2Evidence {
        /// True only with complete evidence. The default
        /// (today's state) and every partial state are
        /// `false`; there is no shortcut constructor.
        pub fn gate_satisfied(&self) -> bool {
            self.oracle_dump_present
                && self.all_required_probes_covered
                && self.constants_rederived_from_dump
                && self.phone_verdict_recorded
        }
    }
    /// Mechanical sanity for boxes read from a future
    /// oracle dump (or any candidate shape): every box
    /// finite, non-inverted, x/z inside the block cell,
    /// y within `[0, 1.5]` (the tallest Tier-B shape).
    /// Empty is valid (open gate / no collision). This
    /// validates form only -- it cannot verify that a
    /// well-formed box is the true Bedrock geometry.
    pub fn validate_candidate_boxes(
        boxes: &[[f64; 6]],
    ) -> Result<(), &'static str> {
        for b in boxes {
            if b.iter().any(|v| !v.is_finite()) {
                return Err("non-finite collision box");
            }
            if b[0] >= b[3] || b[1] >= b[4] || b[2] >= b[5] {
                return Err("inverted or empty collision box");
            }
            if b[0] < 0.0 || b[3] > 1.0
                || b[2] < 0.0 || b[5] > 1.0
            {
                return Err("collision box escapes block cell");
            }
            if b[1] < 0.0 || b[4] > 1.5 {
                return Err("collision box height out of range");
            }
        }
        Ok(())
    }
}

/// Caller-carried block-state props for the collision API:
/// the seam that unblocks live state plumbing without
/// touching `BlockAccess` (which is still name-only).
///
/// Two honest cases, never conflated:
///
/// * `unknown()` (also `Default`): the caller could NOT
///   decode state (today's live `BlockAccess` path). Shapes
///   fall back to the name-only defaults, honouring any
///   legacy `[prop=value]` embedded in the name. A default
///   taken this way is a guess, not a verified state.
/// * `known(pairs)`: the caller DID decode state and carries
///   it explicitly. Supplied keys are authoritative and any
///   `[prop=value]` embedded in the name is ignored, so a
///   bare name + known props is the intended plumbing form.
///   Keys the caller did not supply still take the same
///   defaults -- `known` may be partial, and a missing key
///   is not proof the default is the real value. Known with
///   zero pairs means "decoded, no props", which is
///   deliberately distinct from `unknown`.
///
/// Keys/values use the spellings `block_collision_boxes`
/// already honours (Bedrock `direction=`, `open_bit=`,
/// `height=`, `top_slot_bit=`, `upside_down_bit=`,
/// `weirdo_direction=`, or text `facing=`/`open=`/`layers=`/
/// `half=`/`type=`/...). Duplicate keys: first wins, as in
/// the legacy embedded parsing. Owned pairs so a query can
/// return props decoded from a runtime id; the plumbing
/// lane may cache, but must return `unknown()` -- never
/// known-empty -- when decoding fails.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BlockStateProps {
    pairs: Vec<(String, String)>,
    known: bool,
}

impl BlockStateProps {
    /// State not decoded: name-only defaults apply.
    pub fn unknown() -> Self {
        Self::default()
    }

    /// State decoded by the caller and carried explicitly.
    pub fn known<I, K, V>(pairs: I) -> Self
    where
        I: IntoIterator<Item = (K, V)>,
        K: Into<String>,
        V: Into<String>,
    {
        Self {
            pairs: pairs.into_iter()
                .map(|(k, v)| (k.into(), v.into()))
                .collect(),
            known: true,
        }
    }

    /// Known props from borrowed string pairs (tests,
    /// stack arrays, registry `String` pairs by reference
    /// are NOT this -- use `known` with owned pairs there).
    pub fn from_str_pairs(pairs: &[(&str, &str)]) -> Self {
        Self::known(pairs.iter().copied())
    }

    /// True only when the caller actually decoded state.
    pub fn is_known(&self) -> bool {
        self.known
    }

    /// Carried pairs, in caller order (empty when unknown).
    pub fn pairs(&self) -> &[(String, String)] {
        &self.pairs
    }

    /// First carried value for `key`; `None` when unknown
    /// or the key was not supplied (default then applies,
    /// which is not proof of the real value). Key matching
    /// is spelling-tolerant (wave 5): surrounding space, a
    /// `minecraft:` namespace prefix on either side, and
    /// ASCII case do not matter, because decoded Bedrock
    /// state arrives in all three spellings
    /// (`vertical_half`, `minecraft:vertical_half`, ...).
    /// Values are returned trimmed but otherwise verbatim;
    /// callers compare text values case-insensitively via
    /// `prop_value_eq` / `prop_value_true` below.
    pub fn get(&self, key: &str) -> Option<&str> {
        if !self.known {
            return None;
        }
        self.pairs.iter()
            .find(|(k, _)| prop_key_eq(k, key))
            .map(|(_, v)| v.trim())
    }

    /// Unified prop lookup: known props are authoritative
    /// (embedded name props ignored); unknown falls back to
    /// the legacy `[prop=value]` text in `embedded`.
    fn prop_or_embedded<'a>(
        &'a self, embedded: &'a str, key: &str,
    ) -> Option<&'a str> {
        if self.known {
            self.get(key)
        } else {
            embedded_prop(embedded, key)
        }
    }
}

/// Legacy `[prop=value]` lookup inside a block name.
/// Same key spelling tolerance as `BlockStateProps::get`.
fn embedded_prop<'a>(props: &'a str, key: &str) -> Option<&'a str> {
    props.split(',').filter_map(|kv| kv.split_once('='))
        .find(|(k, _)| prop_key_eq(k, key))
        .map(|(_, v)| v.trim())
}

/// Prop key equality: trim, strip one `minecraft:`
/// namespace prefix, ASCII case-insensitive.
fn prop_key_eq(carried: &str, wanted: &str) -> bool {
    fn norm(k: &str) -> &str {
        let k = k.trim();
        match k.get(..10) {
            Some(prefix)
                if prefix.eq_ignore_ascii_case("minecraft:") =>
            {
                k[10..].trim()
            }
            _ => k,
        }
    }
    norm(carried).eq_ignore_ascii_case(norm(wanted))
}

/// Text prop value equality (trimmed, ASCII
/// case-insensitive): `Top`, `TOP` and `top` are the
/// same decoded state, not three different defaults.
fn prop_value_eq(value: Option<&str>, expected: &str) -> bool {
    value.map(|v| v.trim().eq_ignore_ascii_case(expected))
        .unwrap_or(false)
}

/// Boolean prop value: Bedrock bits arrive as `1`/`0`,
/// text state as `true`/`false` in either case. Anything
/// else (`yes`, `2`, empty) is NOT true -- malformed
/// state takes the closed/bottom default, never opens.
fn prop_value_true(value: Option<&str>) -> bool {
    prop_value_eq(value, "true") || prop_value_eq(value, "1")
}

/// Strict integer prop value: optional sign + digits
/// only. `3.0`, `NaN`, `inf`, `1e2` and empty are
/// malformed state (`None`, default applies), not
/// numbers to coerce -- the old f64 parse let snow
/// `layers=NaN` produce a NaN-height box.
fn prop_value_int(value: Option<&str>) -> Option<i64> {
    value.and_then(|v| v.trim().parse::<i64>().ok())
}

/// Finite-position check shared by the collision probes.
fn pos_finite(pos: Vec3) -> bool {
    pos.0.is_finite() && pos.1.is_finite() && pos.2.is_finite()
}

/// Finite AND inside the 30M world bound `physics_step_impl`
/// and `aabb_collides` already enforce: survival cell casts
/// (`floor() as i32`, neighbour +/-1) are only overflow-free
/// inside it.
fn pos_in_world(pos: Vec3) -> bool {
    pos_finite(pos)
        && pos.0.abs() <= 30_000_000.0
        && pos.1.abs() <= 30_000_000.0
        && pos.2.abs() <= 30_000_000.0
}

/// Is Velors's recorded supporting block close enough to
/// the feet cell to name the ground/landing surface? The
/// support record is a public field, so a direct/restored
/// write can carry an i32-extreme coordinate the bounded
/// feet cell never would: the old `support.x - feet.0`
/// overflowed there (panic in debug; in release
/// `i32::MAX - -1` wrapped to `i32::MIN`, whose `abs()`
/// stays negative and passed `<= 1`, so a support at the
/// opposite world edge named the landing block). Widen
/// to i64 before subtracting, like the physics shape scan.
fn support_near(
    support: velors_core::position::BlockPos,
    feet: (i32, i32, i32),
) -> bool {
    (i64::from(support.x) - i64::from(feet.0)).abs() <= 1
        && (i64::from(support.z) - i64::from(feet.2)).abs() <= 1
        && support.y <= feet.1
        && i64::from(support.y) >= i64::from(feet.1) - 2
}

/// Collision box a scan may iterate over: finite, positive,
/// and within the caps `aabb_collides_query` already fails
/// closed past (scale clamps to 16, so the tallest/widest
/// legitimate box is 9.6 x 28.8). `dimensions` is a public
/// field refreshed only by the scale-attribute update, so a
/// direct/restored write can carry NaN or 1e9 past that
/// refresh; the survival body scan and the physics shape
/// scan derived their loop bounds straight from it (only
/// their reserves were capped), turning one corrupt player
/// into a billions-of-cells hang on the tick thread.
fn collision_box_sane(height: f64, width: f64) -> bool {
    height.is_finite() && width.is_finite()
        && height > 0.0 && width > 0.0
        && height <= 32.0 && width <= 16.0
}

/// State-aware block query seam on top of the name-only
/// `BlockAccess`. Implemented for the world in server.rs:
/// the stored runtime id is decoded into
/// `BlockStateProps::known(...)`, returning `unknown()`
/// only when decoding genuinely fails or the runtime/name
/// disagree; live server call sites use the
/// `*_state_aware` entry points. There is deliberately NO
/// blanket impl for every `BlockAccess`: that would dress
/// name-only defaults up as state-aware. The default
/// method here is `unknown` for the same reason -- an impl
/// that overrides nothing gets honest defaults, not
/// known-empty state.
pub trait StateAwareBlockAccess: BlockAccess {
    /// Decoded state props for one cell, caller-carried.
    fn block_state_props(
        &self, _x: i32, _y: i32, _z: i32, _dimension: i32,
    ) -> BlockStateProps {
        BlockStateProps::unknown()
    }
}

/// Velorstal direction from a connecting block toward its
/// neighbour, for the Tier-A connection predicates below.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConnDir {
    North,
    East,
    South,
    West,
}

/// Short block id with any `[prop=value]` suffix stripped.
/// `short_block` already cuts at the first `[`, so no
/// pre-split here (that scanned for `[` a second time).
fn conn_short(name: &str) -> &str {
    short_block(name)
}

/// Copper bars family (newer than the vendored Velors
/// bars/pane table, which lists only `iron_bars` + panes):
/// exact vanilla membership, bare or `minecraft:`-namespaced
/// like Velors's `bedrock_short`, so an invented
/// `foo_copper_bars` / foreign-namespace look-alike is not
/// claimed. Without this the whole family fell through the
/// shape table to `None` and collided (and suffocated) as a
/// full cube wherever the registry flags it solid, and a
/// wall / pane / neighbouring bars cell grew no arm toward
/// it. Same post/arm geometry as `iron_bars` (Tier-B numbers
/// unchanged); the Velors predicate catching up would make
/// this helper redundant, not wrong.
fn is_copper_bars(name: &str) -> bool {
    let base = name.split('[').next().unwrap_or(name);
    let short = match base.split_once(':') {
        None => base,
        Some(("minecraft", short)) => short,
        Some(_) => return false,
    };
    matches!(short,
        "copper_bars" | "exposed_copper_bars"
        | "weathered_copper_bars" | "oxidized_copper_bars"
        | "waxed_copper_bars" | "waxed_exposed_copper_bars"
        | "waxed_weathered_copper_bars"
        | "waxed_oxidized_copper_bars")
}

/// Tier-A connection exceptions (vendored
/// `is_exception_for_connection`): these never connect via the
/// sturdy-face route, even when their face is sturdy.
pub fn is_connection_exception(name: &str) -> bool {
    velors_world::level::bedrock_is_connection_exception(name)
}

fn conn_direction(dir: ConnDir) -> velors_core::geometry::Direction {
    use velors_core::geometry::Direction;
    match dir {
        ConnDir::North => Direction::North,
        ConnDir::East => Direction::East,
        ConnDir::South => Direction::South,
        ConnDir::West => Direction::West,
    }
}

/// Facing of a fence gate from `[prop=value]` state: text
/// `facing=` / `cardinal_direction=`, or Bedrock `direction=`
/// (0 south, 1 west, 2 north, 3 east). `None` = no state.
pub fn fence_gate_facing(name: &str) -> Option<ConnDir> {
    fence_gate_facing_with_props(name, &BlockStateProps::unknown())
}

/// Props-carrying `fence_gate_facing`: known caller props
/// are authoritative (embedded name props ignored);
/// unknown keeps the legacy embedded parsing. Text facing
/// keys win over Bedrock `direction=` when both are carried
/// (contradictory duplicates are malformed state anyway).
/// `None` = no facing state supplied; callers then take
/// the north default, which is a guess when unknown.
pub fn fence_gate_facing_with_props(
    name: &str, props: &BlockStateProps,
) -> Option<ConnDir> {
    let embedded = match name.split_once('[') {
        Some((_, rest)) => rest.trim_end_matches(']'),
        None => "",
    };
    let text = props.prop_or_embedded(embedded, "facing")
        .or_else(|| props.prop_or_embedded(
            embedded, "cardinal_direction"));
    for (word, dir) in [("north", ConnDir::North),
                        ("east", ConnDir::East),
                        ("south", ConnDir::South),
                        ("west", ConnDir::West)] {
        if prop_value_eq(text, word) {
            return Some(dir);
        }
    }
    // Strict integer: `direction=3.0`/`NaN` is malformed
    // state, not east.
    match prop_value_int(
        props.prop_or_embedded(embedded, "direction")) {
        Some(0) => Some(ConnDir::South),
        Some(1) => Some(ConnDir::West),
        Some(2) => Some(ConnDir::North),
        Some(3) => Some(ConnDir::East),
        _ => None,
    }
}

/// Text facing from a prop lookup (`facing=` or the
/// self-describing Bedrock `cardinal_direction=`),
/// normalised to a lowercase word. Numeric Bedrock
/// `direction=` is deliberately NOT read here: its
/// mapping is only established in this file for fence
/// gates, and guessing it for doors/trapdoors would be
/// exactly the unverified-state claim Tier-B forbids
/// (listed in the Phase 2 probes instead).
fn text_facing<'a>(
    prop: &dyn Fn(&str) -> Option<&'a str>,
) -> Option<&'static str> {
    let text = prop("facing")
        .or_else(|| prop("cardinal_direction"));
    ["north", "east", "south", "west"].into_iter()
        .find(|word| prop_value_eq(text, *word))
}

/// Tier-A fence predicate (vendored `fence_connects_to`):
/// same wooden-ness fence, aligned gate, or a non-exception
/// neighbour with a sturdy face toward the fence. The caller
/// supplies `face_sturdy` (the cached sturdy-face answer; it
/// is not derived from the neighbour's shape here). Glass's
/// face IS sturdy for connection, so glass connects when the
/// caller passes `face_sturdy = true`. Cross-pair outcomes
/// that need a neighbour face to be non-sturdy (fence vs wall
/// or pane/bars) are derived candidates, phone-verify owed.
pub fn fence_connects_to(fence: &str, neighbour: &str,
                         dir: ConnDir, face_sturdy: bool) -> bool {
    fence_connects_to_with_props(
        fence, neighbour, &BlockStateProps::unknown(),
        dir, face_sturdy)
}

/// Props-carrying Tier-A fence predicate: only the gate
/// neighbour's facing is state-dependent; the rest of the
/// predicate is name/class logic, unchanged. Unknown
/// neighbour props keep the north-facing gate default
/// (a guess, as before).
pub fn fence_connects_to_with_props(
    fence: &str, neighbour: &str,
    neighbour_props: &BlockStateProps,
    dir: ConnDir, face_sturdy: bool,
) -> bool {
    velors_world::level::bedrock_fence_connects_to(
        fence, neighbour, conn_direction(dir),
        fence_gate_facing_with_props(neighbour, neighbour_props)
            .map(conn_direction),
        face_sturdy)
}

/// Tier-A wall predicate (vendored `wall_connects_to`): any
/// wall, bars/pane, aligned gate, or a non-exception sturdy
/// face. Walls do not list fences.
pub fn wall_connects_to(neighbour: &str, dir: ConnDir,
                        face_sturdy: bool) -> bool {
    wall_connects_to_with_props(
        neighbour, &BlockStateProps::unknown(), dir, face_sturdy)
}

/// Props-carrying Tier-A wall predicate (gate facing from
/// caller-carried neighbour props when known; see
/// `fence_connects_to_with_props`).
pub fn wall_connects_to_with_props(
    neighbour: &str, neighbour_props: &BlockStateProps,
    dir: ConnDir, face_sturdy: bool,
) -> bool {
    // Copper bars are the bars class the Velors table
    // predates (see `is_copper_bars`): a wall connects to
    // them exactly as to `iron_bars`, sturdy face or not.
    is_copper_bars(neighbour)
        || velors_world::level::bedrock_wall_connects_to(
            neighbour, conn_direction(dir),
            fence_gate_facing_with_props(
                neighbour, neighbour_props)
                .map(conn_direction),
            face_sturdy)
}

/// Tier-A bars/pane predicate (vendored `bars_attach_to`):
/// bars/pane (same class, so pane connects to iron bars), any
/// wall, or a non-exception sturdy face. No gate route.
/// State-independent, so it deliberately has no
/// `*_with_props` twin: props cannot change its answer.
pub fn bars_pane_attaches_to(neighbour: &str,
                             face_sturdy: bool) -> bool {
    // Same-class copper bars attach like `iron_bars`
    // (see `is_copper_bars`).
    is_copper_bars(neighbour)
        || velors_world::level::bedrock_bars_attach_to(
            neighbour, face_sturdy)
}

/// One wall side's derived state: Velors's `WallBlock` side, owned by
/// `velors_world::level::shapes` (Bedrock stored
/// `wall_connection_type_*` short ~= low).
pub type WallConn = velors_world::level::BedrockWallSide;

/// Derived wall state: sides in north/east/south/west order plus whether
/// the post is raised. Consumed by `connected_collision_boxes`.
pub type WallShapeState = velors_world::level::BedrockWallShape;

/// Tier-A wall state derivation, delegated to the single Velors owner.
pub fn wall_shape_state(connected: [bool; 4], cover: [bool; 4],
                        top_is_wall_with_post: bool,
                        top_wall_post_override: bool,
                        cover_centre: bool) -> WallShapeState {
    velors_world::level::bedrock_wall_shape(
        connected, cover, top_is_wall_with_post,
        top_wall_post_override, cover_centre)
}

/// Tier-A gate `in_wall` derivation: a wall on either side
/// along the gate panel's span (perpendicular to facing).
/// `neighbours` is north/east/south/west. Derivation only:
/// Phase 1 models NO `in_wall` collision offset/height (stated
/// limitation, phone test owed; never guess an offset).
pub fn fence_gate_in_wall(gate: &str,
                          neighbours: [&str; 4]) -> bool {
    fence_gate_in_wall_with_props(
        gate, &BlockStateProps::unknown(), neighbours)
}

/// Props-carrying gate `in_wall` derivation: gate facing
/// from caller-carried props when known. Still derivation
/// only -- no `in_wall` collision offset is modelled in
/// Phase 1, with or without props (limitation, phone test
/// owed; never guess an offset).
pub fn fence_gate_in_wall_with_props(
    gate: &str, gate_props: &BlockStateProps,
    neighbours: [&str; 4],
) -> bool {
    let facing = fence_gate_facing_with_props(gate, gate_props)
        .unwrap_or(ConnDir::North);
    let (a, b) = match facing {
        // Panel spans X: walls west/east (indices 3/1).
        ConnDir::North | ConnDir::South => (3, 1),
        // Panel spans Z: walls north/south (indices 0/2).
        ConnDir::East | ConnDir::West => (0, 2),
    };
    velors_world::level::bedrock_is_wall(neighbours[a])
        || velors_world::level::bedrock_is_wall(neighbours[b])
}

/// Partial-block collision boxes in block-local
/// coordinates `[min_x, min_y, min_z, max_x, max_y, max_z]`
/// (y may exceed 1.0: fences/walls/gates use the current
/// Tier-B-unverified height above).
///
/// `Some(boxes)` = this name has a known shape (empty = known
/// no-collision, overriding a solid registry flag, e.g. signs);
/// `None` = full cube / unknown, caller falls back to
/// `BlockAccess::is_solid`.
///
/// Honest limit: `BlockAccess` exposes only the block *name*,
/// no Bedrock state, so on this name-only entry point
/// orientation/open/layer variants use name-only defaults
/// (bottom slab, bottom stairs facing north, closed
/// door/gate/trapdoor with the panel on the north side,
/// 1 snow layer = no collision, whole cake, single chest).
/// Exact Bedrock ids with no suffix family (rail, torch,
/// dandelion, snow, trapdoor, ...) and wall-mounted decor
/// are explicit no-collision/partial shapes, never
/// registry-solid full cubes. If a name ever carries
/// `[prop=value]` state it is honoured for slab
/// type/vertical_half/top_slot_bit, stairs half/facing/
/// weirdo_direction/upside_down_bit, door/gate/trapdoor
/// open/open_bit + facing, trapdoor half/upside_down_bit and
/// snow layers (Java-style `layers=1..8` or Bedrock
/// `height=0..7`, layers = height + 1) and gate facing
/// (text or Bedrock `direction=`). Callers that have
/// decoded state should use `block_collision_boxes_with_props`
/// instead of encoding it into the name. This bare API has
/// no neighbours in scope, so fence/wall/pane/bars return
/// only the post here; post + arms are modelled by
/// `connected_collision_boxes` (the in-file live callers),
/// at the Tier-B-unverified numbers in `tier_b_unverified`
/// (Phase 2 gate NOT satisfied, `cached-collision.nbt`
/// missing). Gate `in_wall` gets no collision offset.
/// The cells a moving player actually scans are overwhelmingly
/// air/fluid and plain full cubes (terrain, logs, planks,
/// leaves). Classifying those up front keeps the per-cell hot
/// path out of the climbable probe, the ~80-name no-collision
/// match, every suffix family and the fence/wall/pane
/// predicates below. Membership is exactly names whose result
/// through the full table is `Some(empty)` / `None` (full cube
/// via the caller's `is_solid` fallback); partials that look
/// similar (`soul_sand`, `mud`, `dirt_path`, `snow_layer`,
/// slabs, stairs, ...) are deliberately absent. The short name
/// is namespace-stripped by the caller, matching how the full
/// table already treated foreign namespaces for these names.
#[derive(Clone, Copy, PartialEq, Eq)]
enum CommonCell {
    Empty,
    FullCube,
}

fn common_cell(s: &str) -> Option<CommonCell> {
    Some(match s {
        "air" | "cave_air" | "void_air" | "water"
        | "flowing_water" | "lava" | "flowing_lava" => {
            CommonCell::Empty
        }
        "stone" | "dirt" | "coarse_dirt" | "rooted_dirt"
        | "grass_block" | "podzol" | "mycelium" | "sand"
        | "red_sand" | "gravel" | "clay" | "bedrock"
        | "obsidian" | "crying_obsidian" | "netherrack"
        | "end_stone" | "deepslate" | "cobbled_deepslate"
        | "tuff" | "calcite" | "dripstone_block" | "granite"
        | "diorite" | "andesite" | "sandstone"
        | "red_sandstone" | "smooth_stone" | "cobblestone"
        | "mossy_cobblestone" | "stone_bricks"
        | "mossy_stone_bricks" | "bricks" | "nether_bricks"
        | "red_nether_bricks" | "blackstone" | "basalt"
        | "smooth_basalt" | "magma_block" | "glowstone"
        | "soul_soil" | "ice" | "packed_ice" | "blue_ice"
        | "snow_block" | "glass" | "tinted_glass"
        | "terracotta" | "oak_planks" | "spruce_planks"
        | "birch_planks" | "jungle_planks" | "acacia_planks"
        | "dark_oak_planks" | "mangrove_planks"
        | "cherry_planks" | "bamboo_planks" | "crimson_planks"
        | "warped_planks" | "oak_log" | "spruce_log"
        | "birch_log" | "jungle_log" | "acacia_log"
        | "dark_oak_log" | "mangrove_log" | "cherry_log"
        | "crimson_stem" | "warped_stem" | "oak_leaves"
        | "spruce_leaves" | "birch_leaves" | "jungle_leaves"
        | "acacia_leaves" | "dark_oak_leaves"
        | "mangrove_leaves" | "cherry_leaves" | "azalea_leaves"
        | "flowering_azalea_leaves" | "iron_block"
        | "gold_block" | "diamond_block" | "emerald_block"
        | "lapis_block" | "redstone_block" | "coal_block"
        | "copper_block" | "netherite_block" | "quartz_block"
        | "purpur_block" | "prismarine" | "dark_prismarine"
        | "sea_lantern" | "shroomlight" | "bone_block"
        | "hay_block" | "dried_kelp_block" | "melon_block"
        | "pumpkin" | "carved_pumpkin" | "jack_o_lantern"
        | "bookshelf" | "crafting_table" | "furnace"
        | "blast_furnace" | "smoker" | "target" => {
            CommonCell::FullCube
        }
        _ => return None,
    })
}

pub fn block_collision_boxes(name: &str) -> Option<Vec<[f64; 6]>> {
    block_collision_boxes_with_props(
        name, &BlockStateProps::unknown())
}

/// Props-carrying `block_collision_boxes`: the state-aware
/// query seam. Known caller props are authoritative and
/// embedded `[prop=value]` in the name is ignored; unknown
/// props reproduce the name-only behaviour exactly,
/// defaults included (a default under `unknown` is a
/// guess, not verified state -- see `BlockStateProps`).
/// Supplied keys drive slab/stairs/door/gate/trapdoor/snow
/// variants exactly as embedded props did; unsupplied keys
/// still default. Tier-B fence/wall/pane/gate numbers stay
/// single-named in `tier_b_unverified`, unverified. Arms
/// need neighbours, so they live in
/// `connected_collision_boxes`, not here (Phase 2 gate NOT
/// satisfied regardless of props).
pub fn block_collision_boxes_with_props(
    name: &str, props: &BlockStateProps,
) -> Option<Vec<[f64; 6]>> {
    let (base, embedded) = match name.split_once('[') {
        Some((b, rest)) => (b, rest.trim_end_matches(']')),
        None => (name, ""),
    };
    let s = short_block(base);
    match common_cell(s) {
        Some(CommonCell::Empty) => return Some(Vec::new()),
        Some(CommonCell::FullCube) => return None,
        None => {}
    }
    let prop = |key: &str| props.prop_or_embedded(embedded, key);
    // Lazy: only gate/trapdoor/door read `open`; probing both
    // spellings up front taxed every other cell two prop scans.
    let open = || prop_value_true(prop("open"))
        || prop_value_true(prop("open_bit"));
    let b = |x0: f64, y0: f64, z0: f64, x1: f64, y1: f64, z1: f64|
        vec![[x0, y0, z0, x1, y1, z1]];
    let slab = |top: bool| if top {
        b(0.0, 0.5, 0.0, 1.0, 1.0, 1.0)
    } else {
        b(0.0, 0.0, 0.0, 1.0, 0.5, 1.0)
    };
    // Known no-collision names first (several are registry-solid).
    // Climbables derive from `is_climbable_block` (cont. 23):
    // the hand copy here missed the Bedrock berry cave-vine
    // names, boxing them as full cubes.
    if is_climbable_block(s)
        || matches!(s,
        "air" | "cave_air" | "void_air" | "water" | "flowing_water"
        | "lava" | "flowing_lava" | "fire" | "soul_fire"
        | "bubble_column" | "powder_snow" | "cobweb"
        | "glow_lichen"
        | "sculk_vein" | "hanging_roots" | "spore_blossom"
        | "redstone_wire" | "tripwire" | "tripwire_hook" | "lever"
        | "nether_portal" | "end_portal" | "end_gateway"
        | "light_block" | "structure_void" | "kelp" | "kelp_plant"
        | "seagrass" | "tall_seagrass" | "sugar_cane" | "frogspawn"
        | "short_grass" | "tall_grass" | "fern" | "large_fern"
        | "dead_bush" | "crimson_roots" | "warped_roots"
        | "nether_sprouts" | "brown_mushroom" | "red_mushroom"
        | "wheat" | "carrots" | "potatoes" | "beetroots"
        | "nether_wart" | "torchflower_crop" | "pitcher_crop"
        | "resin_clump" | "pale_hanging_moss" | "leaf_litter"
        | "wildflowers" | "firefly_bush" | "bush" | "cactus_flower"
        | "open_eyeblossom" | "closed_eyeblossom" | "small_dripleaf"
        // Name-only defaults: exact Bedrock ids whose suffix
        // families below would miss them (plain rail/torch/…)
        // and plants that do not end in `_flower`. Without
        // these, a registry-solid flag made them full cubes.
        | "rail" | "torch" | "sign" | "button" | "pressure_plate"
        | "sapling" | "grass" | "double_plant" | "dandelion"
        | "poppy" | "blue_orchid" | "allium" | "azure_bluet"
        | "red_tulip" | "orange_tulip" | "white_tulip"
        | "pink_tulip" | "oxeye_daisy" | "cornflower"
        | "lily_of_the_valley" | "wither_rose" | "sunflower"
        | "lilac" | "rose_bush" | "peony" | "pink_petals"
        | "flower_bed" | "pitcher_plant" | "torchflower"
        | "hanging_moss" | "item_frame" | "glow_item_frame"
        | "painting" | "big_dripleaf_stem")
        || s.ends_with("_torch") || s.ends_with("_sign")
        || s.ends_with("_banner") || s.ends_with("_button")
        || s.ends_with("_pressure_plate")
        || s.ends_with("_rail") || s.ends_with("_sapling")
        || s.ends_with("_coral_fan") || s.ends_with("_wall_fan")
        || (s.ends_with("_coral") && !s.ends_with("_coral_block"))
        || (s.ends_with("_flower") && s != "chorus_flower")
        // Wall-mounted decor has no collision; without this,
        // `*_wall_head` fell into the head box below and
        // `*_wall_torch/sign/banner` relied on suffix luck.
        || s.contains("_wall_") || s.starts_with("wall_")
    {
        return Some(Vec::new());
    }
    // Suffix families (order matters: gate/trapdoor before
    // fence/door, double slab before slab, wall decor handled
    // by the no-collision set above).
    if s.ends_with("_double_slab") || s == "double_slab" {
        return None; // full cube
    }
    if s.ends_with("_slab") || s == "slab" {
        if prop_value_eq(prop("type"), "double") {
            return None; // full cube
        }
        // Bedrock: vertical_half=top (either key spelling),
        // legacy top_slot_bit=1; text type=top likewise.
        let top = prop_value_eq(prop("type"), "top")
            || prop_value_eq(prop("vertical_half"), "top")
            || prop_value_true(prop("top_slot_bit"));
        return Some(slab(top));
    }
    if s.ends_with("_stairs") || s == "stairs" {
        // Bottom half + upper quarter on the facing side
        // (default facing north = -Z, half bottom).
        let top = prop_value_eq(prop("half"), "top")
            || prop_value_true(prop("upside_down_bit"));
        // Bedrock weirdo_direction: 0 east, 1 west, 2 south,
        // 3 north (name-only default north, as before);
        // strict integer, text facing/cardinal_direction
        // wins when carried.
        let facing = text_facing(&prop).or(
            match prop_value_int(prop("weirdo_direction")) {
                Some(0) => Some("east"),
                Some(1) => Some("west"),
                Some(2) => Some("south"),
                Some(3) => Some("north"),
                _ => None,
            });
        let upper: [f64; 6] = match facing {
            Some("south") => [0.0, 0.5, 0.5, 1.0, 1.0, 1.0],
            Some("west") => [0.0, 0.5, 0.0, 0.5, 1.0, 1.0],
            Some("east") => [0.5, 0.5, 0.0, 1.0, 1.0, 1.0],
            _ => [0.0, 0.5, 0.0, 1.0, 1.0, 0.5],
        };
        return Some(if top {
            // Top stairs: full top slab + hanging quarter
            // mirrored from the bottom-stairs upper box.
            vec![[0.0, 0.5, 0.0, 1.0, 1.0, 1.0],
                 [upper[0], 0.0, upper[2], upper[3], 0.5, upper[5]]]
        } else {
            vec![[0.0, 0.0, 0.0, 1.0, 0.5, 1.0], upper]
        });
    }
    // Suffix prefilter: every name those predicates accept
    // ends this way, so other cells skip the membership scans;
    // a foreign namespace still reaches the predicate and is
    // rejected there exactly as before.
    if s.ends_with("fence_gate")
        && velors_world::level::bedrock_is_fence_gate(name) {
        // Closed panel across the facing axis (default
        // north/south gate spans X; east/west facing, text or
        // Bedrock direction=1|3, spans Z); open: no collision.
        // `in_wall`/`in_wall_bit` deliberately change nothing
        // here: no Phase 1 offset is modelled (limitation,
        // phone test owed).
        let h = tier_b_unverified::CURRENT_POST_HEIGHT;
        let i = tier_b_unverified::CURRENT_GATE_PANEL_INSET;
        return Some(if open() {
            Vec::new()
        } else if matches!(
            fence_gate_facing_with_props(name, props),
            Some(ConnDir::East | ConnDir::West)) {
            b(i, 0.0, 0.0, 1.0 - i, h, 1.0)
        } else {
            b(0.0, 0.0, i, 1.0, h, 1.0 - i)
        });
    }
    if (s.ends_with("_fence")
            && velors_world::level::bedrock_is_fence(name))
        || (s.ends_with("_wall")
            && velors_world::level::bedrock_is_wall(name)) {
        // Post only in this neighbour-less API; arms +
        // narrowed fence post are in
        // `connected_collision_boxes` at Tier-B-unverified
        // candidate numbers (gate not satisfied).
        let i = tier_b_unverified::CURRENT_FENCE_WALL_POST_INSET;
        let h = tier_b_unverified::CURRENT_POST_HEIGHT;
        return Some(b(i, 0.0, i, 1.0 - i, h, 1.0 - i));
    }
    if s.ends_with("_trapdoor") || s == "trapdoor" {
        // Open: vertical panel on the hinge side (default
        // north). Closed: 3/16 slab, top half when
        // half=top / Bedrock upside_down_bit=1.
        return Some(if open() {
            match text_facing(&prop) {
                Some("south") => b(0.0, 0.0, 0.8125, 1.0, 1.0, 1.0),
                Some("west") => b(0.0, 0.0, 0.0, 0.1875, 1.0, 1.0),
                Some("east") => b(0.8125, 0.0, 0.0, 1.0, 1.0, 1.0),
                _ => b(0.0, 0.0, 0.0, 1.0, 1.0, 0.1875),
            }
        } else if prop_value_eq(prop("half"), "top")
            || prop_value_true(prop("upside_down_bit"))
        {
            b(0.0, 0.8125, 0.0, 1.0, 1.0, 1.0)
        } else {
            b(0.0, 0.0, 0.0, 1.0, 0.1875, 1.0)
        });
    }
    if s.ends_with("_door") || s == "door" || s == "iron_door" {
        // Closed: 3/16 panel on the facing side (default
        // north); open: panel swung 90 degrees to the hinge
        // side (default west). Facing east/west doors panel
        // along Z instead of X. Text facing /
        // cardinal_direction only: numeric `direction=` and
        // `door_hinge_bit` mappings are NOT guessed here
        // (Phase 2 probes; hinge side stays the default).
        let facing = text_facing(&prop);
        let east_west = matches!(facing,
                                 Some("east" | "west"));
        return Some(if open() {
            if east_west {
                b(0.0, 0.0, 0.0, 1.0, 1.0, 0.1875)
            } else {
                b(0.0, 0.0, 0.0, 0.1875, 1.0, 1.0)
            }
        } else {
            // Closed panel flush to the facing side, all
            // four ways (cont. 25): east/west and north/
            // south were lumped onto the west/north strip,
            // so an east- or south-facing closed door
            // blocked the wrong edge of its cell and left
            // its real panel edge passable -- the same
            // facing-side rule the trapdoor/stairs arms
            // above already apply per direction.
            match facing {
                Some("south") =>
                    b(0.0, 0.0, 0.8125, 1.0, 1.0, 1.0),
                Some("west") =>
                    b(0.0, 0.0, 0.0, 0.1875, 1.0, 1.0),
                Some("east") =>
                    b(0.8125, 0.0, 0.0, 1.0, 1.0, 1.0),
                _ => b(0.0, 0.0, 0.0, 1.0, 1.0, 0.1875),
            }
        });
    }
    if s.ends_with("_carpet") || s == "carpet" {
        return Some(b(0.0, 0.0, 0.0, 1.0, 0.0625, 1.0));
    }
    if ((s.ends_with("_pane") || s == "iron_bars")
            && velors_world::level::bedrock_is_bars_pane(name))
        || is_copper_bars(name) {
        // Post only in this neighbour-less API; arms in
        // `connected_collision_boxes` (Tier-B, unverified).
        let i = tier_b_unverified::CURRENT_PANE_BARS_POST_INSET;
        return Some(b(i, 0.0, i, 1.0 - i, 1.0, 1.0 - i));
    }
    if s.ends_with("_bed") || s == "bed" {
        return Some(b(0.0, 0.0, 0.0, 1.0, 0.5625, 1.0));
    }
    if s.ends_with("_head") || s.ends_with("_skull") {
        return Some(b(0.25, 0.0, 0.25, 0.75, 0.5, 0.75));
    }
    if s.ends_with("_candle_cake") {
        // Coloured candle cakes: cake box, not the candle box
        // (and not a full cube via the registry fallback).
        return Some(b(0.0625, 0.0, 0.0625, 0.9375, 0.5, 0.9375));
    }
    if s.ends_with("_candle") || s == "candle" {
        return Some(b(0.4375, 0.0, 0.4375, 0.5625, 0.375, 0.5625));
    }
    if s.starts_with("potted_") || s == "flower_pot" {
        return Some(b(0.3125, 0.0, 0.3125, 0.6875, 0.375, 0.6875));
    }
    if s.ends_with("_chest") {
        // Copper/trapped/ender chests share the chest box;
        // exact-name matching made copper chests full cubes.
        return Some(b(0.0625, 0.0, 0.0625, 0.9375, 0.875, 0.9375));
    }
    if s.ends_with("_chain") {
        return Some(b(0.375, 0.0, 0.375, 0.625, 1.0, 0.625));
    }
    if s.ends_with("_lantern") {
        return Some(b(0.3125, 0.0, 0.3125, 0.6875, 0.625, 0.6875));
    }
    Some(match s {
        "chest" =>
            b(0.0625, 0.0, 0.0625, 0.9375, 0.875, 0.9375),
        "cake" => b(0.0625, 0.0, 0.0625, 0.9375, 0.5, 0.9375),
        "candle_cake" =>
            b(0.0625, 0.0, 0.0625, 0.9375, 0.5, 0.9375),
        "cactus" => b(0.0625, 0.0, 0.0625, 0.9375, 0.9375, 0.9375),
        // Mud and soul sand both sit 2/16 below full height;
        // honey block is inset 1/16 on the sides, full height.
        "soul_sand" | "mud" => b(0.0, 0.0, 0.0, 1.0, 0.875, 1.0),
        "honey_block" =>
            b(0.0625, 0.0, 0.0625, 0.9375, 1.0, 0.9375),
        "farmland" | "grass_path" | "dirt_path" =>
            b(0.0, 0.0, 0.0, 1.0, 0.9375, 1.0),
        // Bedrock snow layer id is snow_layer; Java-style
        // plain `snow` is the same layer block (snow_block
        // stays a full cube via the fallback).
        "snow_layer" | "snow" => {
            // Layer plumbing: Java-style layers=1..8, or the
            // Bedrock height=0..7 state (layers = height + 1).
            // Formula: 1 layer no collision, each extra +1/8,
            // 8 layers = 0.875 (not a full cube). No state at
            // all still defaults to 1 layer. Live server
            // physics carries real layers via
            // `BlockStateProps::known` (runtime decode in
            // server.rs); legacy embedded `[prop=value]`
            // also works. Under `unknown` (decode failure /
            // name-only caller) the 1-layer default is a
            // guess, not verified.
            // Strict integer state (wave 5): `layers=2.5`,
            // `layers=NaN`/`inf` are malformed, not heights
            // -- they fall through to `height=`, then to
            // the 1-layer default. Out-of-range integers
            // clamp to the real 1..=8 layer range.
            let layers: i64 = prop_value_int(prop("layers"))
                .or_else(|| prop_value_int(prop("height"))
                    // Saturating: a corrupt `height=i64::MAX`
                    // overflowed the +1 (panic in debug, wrap
                    // to the 1-layer empty box in release)
                    // before the clamp below could bound it.
                    .map(|height| height.saturating_add(1)))
                .unwrap_or(1)
                .clamp(1, 8);
            let h = (layers - 1) as f64 * 0.125;
            if h <= 0.0 { Vec::new() }
            else { b(0.0, 0.0, 0.0, 1.0, h, 1.0) }
        }
        "enchanting_table" => b(0.0, 0.0, 0.0, 1.0, 0.75, 1.0),
        "end_portal_frame" => b(0.0, 0.0, 0.0, 1.0, 0.8125, 1.0),
        "daylight_detector" | "inverted_daylight_detector" =>
            b(0.0, 0.0, 0.0, 1.0, 0.375, 1.0),
        "repeater" | "powered_repeater" | "unpowered_repeater"
        | "comparator" | "powered_comparator"
        | "unpowered_comparator" =>
            b(0.0, 0.0, 0.0, 1.0, 0.125, 1.0),
        "stonecutter" => b(0.0, 0.0, 0.0, 1.0, 0.5625, 1.0),
        "campfire" | "soul_campfire" =>
            b(0.0, 0.0, 0.0, 1.0, 0.4375, 1.0),
        "sculk_sensor" | "calibrated_sculk_sensor"
        | "sculk_shrieker" => b(0.0, 0.0, 0.0, 1.0, 0.5, 1.0),
        "lily_pad" => b(0.0, 0.0, 0.0, 1.0, 0.09375, 1.0),
        "anvil" | "chipped_anvil" | "damaged_anvil" => vec![
            [0.125, 0.0, 0.125, 0.875, 0.25, 0.875],
            [0.1875, 0.25, 0.1875, 0.8125, 0.625, 0.8125],
            [0.0, 0.625, 0.125, 1.0, 1.0, 0.875],
        ],
        "brewing_stand" => vec![
            [0.0, 0.0, 0.0, 1.0, 0.125, 1.0],
            [0.4375, 0.125, 0.4375, 0.5625, 0.875, 0.5625],
        ],
        "hopper" => vec![
            [0.0, 0.625, 0.0, 1.0, 1.0, 1.0],
            [0.25, 0.0, 0.25, 0.75, 0.625, 0.75],
        ],
        "cauldron" | "water_cauldron" | "lava_cauldron"
        | "powder_snow_cauldron" | "composter" => vec![
            [0.0, 0.0, 0.0, 1.0, 0.3125, 1.0],
            [0.0, 0.3125, 0.0, 0.125, 1.0, 1.0],
            [0.875, 0.3125, 0.0, 1.0, 1.0, 1.0],
            [0.125, 0.3125, 0.0, 0.875, 1.0, 0.125],
            [0.125, 0.3125, 0.875, 0.875, 1.0, 1.0],
        ],
        "lectern" => vec![
            [0.0, 0.0, 0.0, 1.0, 0.125, 1.0],
            [0.25, 0.125, 0.25, 0.75, 0.875, 0.75],
            [0.0, 0.875, 0.0, 1.0, 1.0, 1.0],
        ],
        "grindstone" => vec![
            [0.0, 0.0, 0.125, 1.0, 0.375, 0.875],
            [0.125, 0.375, 0.25, 0.875, 0.75, 0.75],
        ],
        "bell" => b(0.3125, 0.0, 0.3125, 0.6875, 0.8125, 0.6875),
        "chain" => b(0.375, 0.0, 0.375, 0.625, 1.0, 0.625),
        "lantern" | "soul_lantern" =>
            b(0.3125, 0.0, 0.3125, 0.6875, 0.625, 0.6875),
        // Oxidised / waxed lightning rods (Copper Age)
        // share the plain rod's thin post; exact-name
        // matching left every variant to the full-cube
        // fallback (and suffocation) wherever the
        // registry flags it solid.
        "end_rod" | "lightning_rod"
        | "exposed_lightning_rod"
        | "weathered_lightning_rod"
        | "oxidized_lightning_rod" | "waxed_lightning_rod"
        | "waxed_exposed_lightning_rod"
        | "waxed_weathered_lightning_rod"
        | "waxed_oxidized_lightning_rod" =>
            b(0.4375, 0.0, 0.4375, 0.5625, 1.0, 0.5625),
        "pointed_dripstone" =>
            b(0.375, 0.0, 0.375, 0.625, 1.0, 0.625),
        "amethyst_cluster" =>
            b(0.3125, 0.0, 0.3125, 0.6875, 0.4375, 0.6875),
        "large_amethyst_bud" =>
            b(0.375, 0.0, 0.375, 0.625, 0.3125, 0.625),
        "medium_amethyst_bud" =>
            b(0.4375, 0.0, 0.4375, 0.5625, 0.25, 0.5625),
        "small_amethyst_bud" =>
            b(0.4375, 0.0, 0.4375, 0.5625, 0.1875, 0.5625),
        "turtle_egg" =>
            b(0.1875, 0.0, 0.1875, 0.8125, 0.4375, 0.8125),
        "sniffer_egg" =>
            b(0.0625, 0.0, 0.0625, 0.9375, 0.875, 0.9375),
        "conduit" =>
            b(0.1875, 0.1875, 0.1875, 0.8125, 0.8125, 0.8125),
        "dragon_egg" =>
            b(0.0625, 0.0, 0.0625, 0.9375, 1.0, 0.9375),
        "decorated_pot" =>
            b(0.125, 0.0, 0.125, 0.875, 1.0, 0.875),
        "heavy_core" =>
            b(0.125, 0.0, 0.125, 0.875, 0.875, 0.875),
        "chorus_plant" | "chorus_flower" =>
            b(0.1875, 0.0, 0.1875, 0.8125, 1.0, 0.8125),
        "mangrove_roots" | "muddy_mangrove_roots" =>
            b(0.0625, 0.0, 0.0625, 0.9375, 1.0, 0.9375),
        "sea_pickle" =>
            b(0.375, 0.0, 0.375, 0.625, 0.375, 0.625),
        "azalea" | "flowering_azalea" =>
            b(0.0625, 0.0, 0.0625, 0.9375, 1.0, 0.9375),
        "sweet_berry_bush" =>
            b(0.0625, 0.0, 0.0625, 0.9375, 1.0, 0.9375),
        "cocoa" => b(0.25, 0.0, 0.25, 0.75, 0.5, 0.75),
        "bamboo" => b(0.375, 0.0, 0.375, 0.625, 1.0, 0.625),
        "dried_ghast" =>
            b(0.0625, 0.0, 0.0625, 0.9375, 0.5, 0.9375),
        _ => return None,
    })
}

/// Neighbour-aware collision boxes: the real in-file caller
/// for the Tier-A connection predicates + wall state.
/// Fence / wall / pane / bars get post + one arm box per
/// connected velorstal side (n/e/s/w), resolved from the
/// four neighbours' names + caller-carried props; every
/// other family delegates to `block_collision_boxes_with_props`
/// unchanged and pays no neighbour lookups.
///
/// Callers (both in this file, both live): `physics_step_impl`
/// shape collection and `aabb_collides_query` (which backs
/// `aabb_collides`, `aabb_collides_state_aware`, the
/// `on_ground_at*` probes and the physics grounded probe).
/// On the live state-aware path neighbour props are the
/// decoded runtime state (e.g. an aligned gate's facing);
/// on the name-only path they are `unknown` and gate facing
/// takes the north default guess, as before.
///
/// Honest limits, not vanilla claims:
/// * Arm/post numbers are the Tier-B CANDIDATE_* values in
///   `tier_b_unverified`. `cached-collision.nbt` is still
///   missing from the repo, so the Phase 2 gate is NOT
///   satisfied; EXBY's phone test (diagonal slip past a
///   fence line, four-fence fall-through, straight-wall
///   thickness, pane arm) is owed before calling any of
///   this verified Bedrock geometry.
/// * `face_sturdy` is approximated as "solid full cube"
///   (shape table says `None` + `is_solid`), minus glass
///   (research: glass block face is not sturdy for
///   connection). Slab/stair side faces, piston heads and
///   other partial sturdy faces are NOT modelled, so a
///   fence beside e.g. a top slab gets no arm yet.
/// * Wall cover is approximated from the block above the
///   centre cell only: a solid full cube above covers all
///   sides + centre (sides derive `Tall`); a wall above
///   with `wall_post_bit=1`/`up=true` raises the post.
///   The `wall_post_override` tag list is not modelled
///   (passed `false`), and stored Bedrock
///   `wall_connection_type_*` is deliberately not read --
///   connections are computed, per the collision spec.
///   Low vs tall arms share the candidate collision
///   height, so cover approximation only moves the
///   straight-wall post decision.
/// * Fence-gate panel keeps its existing box; gate
///   `in_wall` still gets no collision offset (derivation
///   `fence_gate_in_wall_with_props` remains unmodelled
///   geometry, phone test owed -- never guess an offset).
fn connected_collision_boxes(
    world: &dyn BlockAccess, dim: i32,
    bx: i32, by: i32, bz: i32,
    name: &str, props: &BlockStateProps,
    state_props: &dyn Fn(i32, i32, i32, i32) -> BlockStateProps,
) -> Option<Vec<[f64; 6]>> {
    // Same suffix prefilter as the shape table: fence/wall/
    // pane/bars members all end `_fence`/`_wall`/`_pane` (or
    // are `iron_bars`); every other cell delegates without
    // paying four membership scans.
    let short = short_block(name);
    if !short.ends_with("_fence") && !short.ends_with("_wall")
        && !short.ends_with("_pane") && short != "iron_bars"
        && !is_copper_bars(name)
    {
        return block_collision_boxes_with_props(name, props);
    }
    let is_fence = velors_world::level::bedrock_is_fence(name)
        && !velors_world::level::bedrock_is_fence_gate(name);
    let is_wall = velors_world::level::bedrock_is_wall(name);
    let is_pane_bars = velors_world::level::bedrock_is_bars_pane(name)
        || is_copper_bars(name);
    if !is_fence && !is_wall && !is_pane_bars {
        return block_collision_boxes_with_props(name, props);
    }
    // Neighbours in north/east/south/west order, matching
    // `WallShapeState::sides` and the predicate dirs.
    let dirs = [ConnDir::North, ConnDir::East,
                ConnDir::South, ConnDir::West];
    let offsets = [(0, -1), (1, 0), (0, 1), (-1, 0)];
    let mut connected = [false; 4];
    for i in 0..4 {
        // Saturating: a cell at the i32 edge must not wrap
        // to the opposite side of the world (callers cap
        // coordinates, this is defence in depth).
        let (nx, nz) = (bx.saturating_add(offsets[i].0),
                        bz.saturating_add(offsets[i].1));
        let nname = world.block_name(nx, by, nz, dim);
        let nprops = state_props(nx, by, nz, dim);
        let nshort = conn_short(&nname);
        // Sturdy-face approximation (see doc): solid full
        // cube, glass excluded; connection exceptions are
        // rejected inside the predicates themselves.
        let face_sturdy = world.is_solid(nx, by, nz, dim)
            && nshort != "glass" && !nshort.ends_with("_glass")
            && block_collision_boxes_with_props(&nname, &nprops)
                .is_none();
        connected[i] = if is_fence {
            fence_connects_to_with_props(
                name, &nname, &nprops, dirs[i], face_sturdy)
        } else if is_wall {
            wall_connects_to_with_props(
                &nname, &nprops, dirs[i], face_sturdy)
        } else {
            bars_pane_attaches_to(&nname, face_sturdy)
        };
    }
    // Arm box for one side: candidate width centred on the
    // cell, from the block edge to the centre (union with
    // the post / opposite arm makes the inner end moot).
    let arm = |i: usize, width: f64, h: f64| -> [f64; 6] {
        let inset = (1.0 - width) / 2.0;
        match i {
            0 => [inset, 0.0, 0.0, 1.0 - inset, h, 0.5],
            1 => [0.5, 0.0, inset, 1.0, h, 1.0 - inset],
            2 => [inset, 0.0, 0.5, 1.0 - inset, h, 1.0],
            _ => [0.0, 0.0, inset, 0.5, h, 1.0 - inset],
        }
    };
    let post = |width: f64, h: f64| -> [f64; 6] {
        let inset = (1.0 - width) / 2.0;
        [inset, 0.0, inset, 1.0 - inset, h, 1.0 - inset]
    };
    use tier_b_unverified as tb;
    let mut boxes = Vec::new();
    if is_fence {
        let h = tb::CANDIDATE_ARM_HEIGHT;
        boxes.push(post(tb::CANDIDATE_FENCE_POST_WIDTH, h));
        for i in 0..4 {
            if connected[i] {
                boxes.push(arm(i, tb::CANDIDATE_FENCE_ARM_WIDTH, h));
            }
        }
    } else if is_wall {
        // Cover/post inputs from the block above the centre
        // cell (approximation documented above).
        let above_y = by.saturating_add(1);
        let above = world.block_name(bx, above_y, bz, dim);
        let above_props = state_props(bx, above_y, bz, dim);
        let above_full = world.is_solid(bx, above_y, bz, dim)
            && block_collision_boxes_with_props(
                &above, &above_props).is_none();
        let above_embedded = match above.split_once('[') {
            Some((_, rest)) => rest.trim_end_matches(']'),
            None => "",
        };
        let top_wall_with_post = velors_world::level::bedrock_is_wall(&above)
            && (prop_value_true(above_props.prop_or_embedded(
                    above_embedded, "wall_post_bit"))
                || prop_value_true(above_props.prop_or_embedded(
                    above_embedded, "up")));
        let state = wall_shape_state(
            connected, [above_full; 4], top_wall_with_post,
            false, above_full);
        let h = tb::CANDIDATE_ARM_HEIGHT;
        if state.post {
            boxes.push(post(tb::CANDIDATE_WALL_POST_WIDTH,
                            tb::CURRENT_POST_HEIGHT));
        }
        for i in 0..4 {
            if state.sides[i] != WallConn::None {
                boxes.push(arm(i, tb::CANDIDATE_WALL_ARM_WIDTH, h));
            }
        }
        if boxes.is_empty() {
            // Defensive: derived state should always raise
            // the post when no side connects; never return
            // an empty (pass-through) wall shape.
            boxes.push(post(tb::CANDIDATE_WALL_POST_WIDTH,
                            tb::CURRENT_POST_HEIGHT));
        }
    } else {
        // Pane / iron bars: post keeps today's inset/height,
        // arms at the candidate width, height 1.
        let inset = tb::CURRENT_PANE_BARS_POST_INSET;
        boxes.push([inset, 0.0, inset,
                    1.0 - inset, 1.0, 1.0 - inset]);
        for i in 0..4 {
            if connected[i] {
                boxes.push(arm(
                    i, tb::CANDIDATE_PANE_BARS_ARM_WIDTH, 1.0));
            }
        }
    }
    Some(boxes)
}

/// Python `_aabb_collides` (feet at x,y,z), resolved through
/// Velors's `geometry::Aabb::intersects` (velors-core): the
/// player box is deflated by the same 0.001 epsilon the old
/// open-coded comparisons used, so touching faces do not count
/// as colliding. Partial shapes come from
/// `block_collision_boxes`; the scan reaches one block below
/// the feet so tall fences/walls underfoot still ground
/// and block the player. Name-only entry point: shapes use
/// name-only defaults, but fence/wall/pane/bars arms still
/// resolve from neighbour names. Live server checks use
/// `aabb_collides_state_aware`. Invalid queries
/// (non-finite, non-positive, >32-block height or
/// >16-block width, coordinates past 30M) fail closed
/// as `true` without
/// scanning; grounded probes pre-check finiteness so
/// they still return `false` for invalid positions.
pub fn aabb_collides(world: &dyn BlockAccess, dim: i32, x: f64, y: f64,
                     z: f64, height: f64, width: f64) -> bool {
    aabb_collides_query(
        world, dim, x, y, z, height, width,
        &|_, _, _, _| BlockStateProps::unknown())
}

/// State-aware `aabb_collides`: identical scan, but each
/// cell's shape is queried with the props the world carries
/// for it (`StateAwareBlockAccess`). Live via
/// `Player::aabb_collides_at_state_aware` /
/// `on_ground_at_state_aware` in server.rs, and the
/// `physics_step_impl` grounded probe shares this query
/// path through `aabb_collides_query`.
pub fn aabb_collides_state_aware<W: StateAwareBlockAccess>(
    world: &W, dim: i32, x: f64, y: f64, z: f64,
    height: f64, width: f64,
) -> bool {
    aabb_collides_query(
        world, dim, x, y, z, height, width,
        &|bx, by, bz, d| world.block_state_props(bx, by, bz, d))
}

fn aabb_collides_query(
    world: &dyn BlockAccess, dim: i32, x: f64, y: f64,
    z: f64, height: f64, width: f64,
    state_props: &dyn Fn(i32, i32, i32, i32) -> BlockStateProps,
) -> bool {
    // Wave-5 query guard: non-finite coordinates/dimensions
    // or an absurd box fail CLOSED (counts as colliding)
    // without scanning. Before this, `floor() as i32`
    // saturated on NaN/inf/huge widths and the triple loop
    // could run effectively forever on client-supplied
    // positions. Grounded probes guard finiteness before
    // calling, so fail-closed here never grounds anyone
    // on a bad position -- but the caps must still cover
    // every legitimate box: the scale attribute clamps
    // to 16 (`attribute_updates::refresh_dimensions`),
    // so a max-scale standing player is 9.6 wide x 28.8
    // tall. The old 16-block height cap made every
    // scale >~8.9 player collide everywhere (movement
    // rejected in open air) and read grounded while
    // airborne, since `on_ground_at` only pre-checks
    // position finiteness, not the box.
    if ![x, y, z, height, width].iter().all(|v| v.is_finite())
        || height <= 0.0 || width <= 0.0
        || height > 32.0 || width > 16.0
        || x.abs() > 30_000_000.0
        || y.abs() > 30_000_000.0
        || z.abs() > 30_000_000.0
    {
        return true;
    }
    use velors_core::geometry::{Aabb, Vec3 as HVec3};
    let half = width / 2.0;
    let player = Aabb::new(
        HVec3::new(x - half, y, z - half),
        HVec3::new(x + half, y + height, z + half),
    )
    .deflate(HVec3::new(0.001, 0.001, 0.001));
    // Scan only cells that can intersect the deflated
    // box: every collision box lies inside its cell on
    // x/z and within y in [0, 1.5] (fence/wall/gate post
    // height; `validate_candidate_boxes` states the same
    // bound), and `intersects` is strict, so a cell whose
    // far face merely touches the deflated box, the row
    // under a feet level at/above a fence top
    // (frac(y) >= 0.4995), and the row above an exact
    // head level can never hit. The old bounds paid a
    // `block_name` query for each of those dead cells on
    // every probe; the hit set is unchanged.
    let bx_lo = (x - half - 0.9995).floor() as i32 + 1;
    let bx_hi = (x + half - 0.0005).ceil() as i32 - 1;
    let by_lo = (y - 1.4995).floor() as i32 + 1;
    let by_hi = (y + height - 0.0005).ceil() as i32 - 1;
    let bz_lo = (z - half - 0.9995).floor() as i32 + 1;
    let bz_hi = (z + half - 0.0005).ceil() as i32 - 1;
    for bx in bx_lo..=bx_hi {
        for by in by_lo..=by_hi {
            for bz in bz_lo..=bz_hi {
                let name = world.block_name(bx, by, bz, dim);
                // Common cells need no props decode and no
                // shape-table walk: empty never hits, a full
                // cube is the same `is_solid` + block-box test
                // the `None` arm below runs.
                match common_cell(short_block(&name)) {
                    Some(CommonCell::Empty) => continue,
                    Some(CommonCell::FullCube) => {
                        // Geometry first: the scan range
                        // includes edge cells the deflated
                        // player box only touches (e.g.
                        // x + half exactly on a cell border),
                        // and those must not pay the world
                        // `is_solid` query at all.
                        if player.intersects(Aabb::block(
                                velors_core::position::BlockPos::new(
                                    bx, by, bz)))
                            && world.is_solid(bx, by, bz, dim)
                        {
                            return true;
                        }
                        continue;
                    }
                    None => {}
                }
                let props = state_props(bx, by, bz, dim);
                let hit = match connected_collision_boxes(
                    world, dim, bx, by, bz, &name, &props,
                    state_props) {
                    Some(boxes) => boxes.iter().any(|b| {
                        player.intersects(Aabb::new(
                            HVec3::new(bx as f64 + b[0],
                                       by as f64 + b[1],
                                       bz as f64 + b[2]),
                            HVec3::new(bx as f64 + b[3],
                                       by as f64 + b[4],
                                       bz as f64 + b[5]),
                        ))
                    }),
                    // Same geometry-first order as the
                    // full-cube arm above.
                    None => player.intersects(Aabb::block(
                            velors_core::position::BlockPos::new(
                                bx, by, bz)))
                        && world.is_solid(bx, by, bz, dim),
                };
                if hit {
                    return true;
                }
            }
        }
    }
    false
}


// ---------------------------------------------------------------------------
// Lane J (2026-12-15) + BH lane10: player-side vehicle rider rules
// + velors-world direct helpers.
//
// BH lane10 added the no-adapter rider methods below
// (`clamp_boat_rider_yaw_velors` etc.), which route through
// `gameplay::{boat_rider_yaw_clamp,cart_seat,cart_push_from,
// vehicle_hit_destroys,...}`: direct `velors_gameplay::{boats,
// minecarts}` calls (root deps present, incl. `can_ride_cart`
// via `velors_client_lib::mobs::Species` in gameplay).
// The adapter-generic methods remain for the entities
// boundary. Survival/food above (tick_survival hunger branch,
// eat, exhaustion charges, sprint gate) runs gameplay's plans
// (eat_plan / exhaustion_charge_plan / exhaustion_drain_plan /
// vitals_timer_plan / can_sprint_plan) -- the direct
// velors-world food copies that lived in this file are deleted;
// fall_damage_amount / shield arc still call vendored
// velors-world directly, with Bedrock gates kept where Bedrock
// and Java values differ (documented at each site).
// ---------------------------------------------------------------------------

use crate::entities::VelorsGameplayAdapter;

/// Vehicle family a Bedrock entity short name belongs to, for the
/// rider rules below. `None` = not a boat/minecart (mounts and
/// other rideables keep their existing server.rs handling).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VehicleKind {
    Boat { chest: bool },
    Minecart { tnt: bool },
}

/// Classify a vehicle entity short name (`boat`, `chest_boat`,
/// `minecart`, `tnt_minecart`, ...). Wood/type detail stays with
/// `VelorsGameplayAdapter::boat_wood`.
pub fn vehicle_kind(short: &str) -> Option<VehicleKind> {
    let name = short.strip_prefix("minecraft:").unwrap_or(short);
    match name {
        "boat" => Some(VehicleKind::Boat { chest: false }),
        "chest_boat" => Some(VehicleKind::Boat { chest: true }),
        "minecart" | "chest_minecart" | "hopper_minecart"
        | "command_block_minecart" | "furnace_minecart" => {
            Some(VehicleKind::Minecart { tnt: false })
        }
        "tnt_minecart" => Some(VehicleKind::Minecart { tnt: true }),
        _ if name.ends_with("_boat") || name.ends_with("_raft") => {
            Some(VehicleKind::Boat {
                chest: name.contains("_chest_"),
            })
        }
        _ => None,
    }
}

impl Player {
    /// Survival audit (cont. 18): the vehicle rider/push
    /// surfaces were the remaining action cluster with no
    /// ineligible-state or corrupt-input gate. Boarding
    /// (`can_ride_cart_velors`, the live cart arm of
    /// server.rs `mount_vehicle`) refused unspawned / dead /
    /// spectator but passed a sleeper, so a direct
    /// `sleeping = true` write (or a bed beside a cart)
    /// boarded from under the covers; the cart-push filter
    /// in server.rs likewise never excluded a sleeper, and
    /// its proximity comparisons are all false for NaN, so a
    /// corrupt player/cart position reached
    /// `cart_push_from` and returned a NaN push the server
    /// added to both velocities. Seat sync assigns the
    /// returned seat to `state.position` raw, so a corrupt
    /// cart/offset teleported the rider to NaN, and a NaN
    /// boat yaw poisoned the rider yaw through the clamp.
    /// One live gate for the whole cluster: spawned, alive,
    /// awake, non-spectator (creative/adventure riders and
    /// pushers are unchanged). This is not one of the
    /// deliberate sleeping exceptions (heal / `eat_food` /
    /// Hunger-effect exhaustion / hurt i-frames / pickup,
    /// which keep applying in bed): riding and shoving a
    /// cart are actions, like the cont. 7/16 gates. The
    /// boat arm of `mount_vehicle` has no player.rs gate to
    /// adopt yet and stays a server-lane hook.
    fn vehicle_live(&self) -> bool {
        self.spawned && !self.dead && !self.sleeping
            && !self.is_spectator()
    }
    /// Cart coordinates a vehicle surface may act on: finite
    /// and inside the same 30M world bound `pos_in_world`
    /// enforces for the player position.
    fn vehicle_cart_ok(cart: [f64; 3]) -> bool {
        cart.iter().all(|v| v.is_finite()
            && v.abs() <= 30_000_000.0)
    }
    /// Seat a refused/corrupt seat query falls back to: the
    /// rider's own current position, so the server seat
    /// sync that assigns the result raw leaves a corpse /
    /// sleeper / unspawned rider where they are instead of
    /// teleporting them to a corrupt cart seat.
    fn vehicle_seat_fallback(&self) -> [f64; 3] {
        let pos = self.state.position;
        [pos.0 as f64, pos.1 as f64, pos.2 as f64]
    }
    fn vehicle_seat_ok(
        &self, cart: [f64; 3], seat_offset: f64,
    ) -> bool {
        self.vehicle_live() && Self::vehicle_cart_ok(cart)
            && seat_offset.is_finite()
            && (cart[1] + seat_offset).abs() <= 30_000_000.0
    }

    /// Clamp this rider's yaw to the boat's heading
    /// (`velors_gameplay::boats::clamp_rider_yaw` behind the
    /// adapter; Bedrock fallback today). No-op unless riding.
    /// Returns the yaw delta vanilla applies to the previous yaw.
    pub fn clamp_boat_rider_yaw<A: VelorsGameplayAdapter>(
        &mut self, adapter: &A, boat_yaw: f32) -> f32
    {
        if self.riding.is_none() || !self.vehicle_live()
            || !boat_yaw.is_finite()
            || !self.state.yaw.is_finite()
        {
            return 0.0;
        }
        adapter.clamp_boat_rider_yaw(&mut self.state.yaw, boat_yaw)
    }

    /// Rider seat position on a minecart
    /// (`velors_gameplay::minecarts::cart_seat` behind the
    /// adapter). `cart` is the cart feet position (Bedrock
    /// `DVec3`); `seat_offset` is the cart's passenger attachment
    /// height. Pure position math: packet/link sending stays in
    /// server.rs.
    pub fn minecart_seat_position<A: VelorsGameplayAdapter>(
        &self, adapter: &A, cart: [f64; 3], seat_offset: f64)
        -> [f64; 3]
    {
        if !self.vehicle_seat_ok(cart, seat_offset) {
            return self.vehicle_seat_fallback();
        }
        adapter.cart_seat(cart, seat_offset)
    }

    /// Push this player exerts on / takes from a minecart at
    /// `cart` (`velors_gameplay::minecarts::cart_push_from`
    /// behind the adapter; the player gets a quarter back).
    pub fn minecart_push<A: VelorsGameplayAdapter>(
        &self, adapter: &A, cart: [f64; 3]) -> Option<(f64, f64)>
    {
        let pos = self.state.position;
        if !self.vehicle_live() || !pos_in_world(pos)
            || !Self::vehicle_cart_ok(cart)
        {
            return None;
        }
        adapter.cart_push_from(
            [pos.0 as f64, pos.1 as f64, pos.2 as f64], cart)
    }

    /// Would this player's hit destroy a vehicle
    /// (`velors_gameplay::minecarts::cart_is_destroyed` behind
    /// the adapter: creative, damage past 40, or igniting a TNT
    /// cart)? Spectators never attack (existing gamemode rule).
    pub fn vehicle_hit_destroys<A: VelorsGameplayAdapter>(
        &self, adapter: &A, damage: f32, ignites_tnt: bool) -> bool
    {
        // Non-finite damage is corrupt, not past-40: an inf
        // from a plugin/command caller destroyed the cart
        // for a survival hit that never dealt it. The
        // creative / TNT-ignite arms are damage-independent
        // and keep firing on a sanitized 0.
        let damage = if damage.is_finite() { damage } else { 0.0 };
        self.can_attack_mob()
            && adapter.cart_is_destroyed(
                self.is_creative(), damage, ignites_tnt)
    }

    // --- BH lane10 no-adapter vehicle path (server call sites) ---
    // Direct velors_gameplay calls (no gameplay-helper hop); see
    // section header. These are the methods server.rs vehicle
    // ticking should call.

    /// Clamp this rider's yaw to the boat's heading
    /// (`boats::clamp_rider_yaw`). No-op unless riding.
    pub fn clamp_boat_rider_yaw_velors(&mut self, boat_yaw: f32) -> f32 {
        if self.riding.is_none() || !self.vehicle_live()
            || !boat_yaw.is_finite()
            || !self.state.yaw.is_finite()
        {
            return 0.0;
        }
        // Direct `velors_gameplay::boats::clamp_rider_yaw`.
        velors_gameplay::boats::clamp_rider_yaw(
            &mut self.state.yaw, boat_yaw)
    }

    /// Rider seat position on a minecart (`minecarts::cart_seat`).
    pub fn minecart_seat_position_velors(
        &self, cart: [f64; 3], seat_offset: f64,
    ) -> [f64; 3] {
        if !self.vehicle_seat_ok(cart, seat_offset) {
            return self.vehicle_seat_fallback();
        }
        // Direct `velors_gameplay::minecarts::cart_seat`.
        let seat = velors_gameplay::minecarts::cart_seat(
            velors_core::geometry::Vec3::new(cart[0], cart[1], cart[2]),
            seat_offset);
        [seat.x, seat.y, seat.z]
    }

    /// Push this player exerts on a minecart at `cart`
    /// (`minecarts::cart_push_from`; player gets a quarter back).
    pub fn minecart_push_velors(
        &self, cart: [f64; 3],
    ) -> Option<(f64, f64)> {
        let pos = self.state.position;
        if !self.vehicle_live() || !pos_in_world(pos)
            || !Self::vehicle_cart_ok(cart)
        {
            return None;
        }
        // Direct `velors_gameplay::minecarts::cart_push_from`.
        velors_gameplay::minecarts::cart_push_from(
            velors_core::geometry::Vec3::new(
                pos.0 as f64, pos.1 as f64, pos.2 as f64),
            velors_core::geometry::Vec3::new(cart[0], cart[1], cart[2]))
    }

    /// Would this player's hit destroy a vehicle
    /// (`minecarts::cart_is_destroyed`)? Spectators never attack.
    pub fn vehicle_hit_destroys_velors(
        &self, damage: f32, ignites_tnt: bool,
    ) -> bool {
        // Corrupt non-finite damage sanitized like the
        // adapter arm above; creative/ignite still fire.
        let damage = if damage.is_finite() { damage } else { 0.0 };
        self.can_attack_mob()
            // Direct `velors_gameplay::minecarts::cart_is_destroyed`.
            && velors_gameplay::minecarts::cart_is_destroyed(
                self.is_creative(), damage, ignites_tnt)
    }

    /// May this player board a cart now (`minecarts::
    /// can_ride_cart`)? Spectator/dead/unspawned/sleeping
    /// never board (cont. 18: the sleeper was the missing
    /// arm; a negative boarding cooldown is ready, as
    /// Velors's `<= 0` test already read it).
    pub fn can_ride_cart_velors(&self, boarding_cooldown: i32) -> bool {
        self.vehicle_live()
            // Direct `velors_gameplay::minecarts::can_ride_cart`;
            // a player is a generic rideable species (not the
            // warden/wither exclusions).
            && velors_gameplay::minecarts::can_ride_cart(
                velors_client_lib::mobs::Species::Zombie,
                boarding_cooldown)
    }
}

// --- velors-world / velors-core direct calls (live today) ---

/// Velors game mode for this player's Bedrock gamemode id, direct
/// `velors_core::game_mode::GameMode::from_id` (via
/// `Player::velors_game_mode`). Strict: out-of-range ids are
/// `None`, never clamped into a privileged mode.
pub fn velors_game_mode_of(player: &Player)
    -> Option<velors_core::game_mode::GameMode>
{
    player.velors_game_mode()
}

/// Feed one movement step into a Velors fall-distance tracker
/// (direct `velors_world::fall_damage::check_fall_damage` via
/// `velors_adapter::FallTracker`). Returns the accumulated fall
/// distance on the landing tick. Landing damage itself is
/// [`fall_damage_amount`] (Velors `calculate_fall_damage` with the
/// Bedrock ceil shift); this tracker only replaces distance
/// bookkeeping when the coordinator wires it into the movement
/// path — the existing peak-Y tracker in `Player` is untouched.
pub fn velors_fall_step(
    tracker: &mut crate::velors_adapter::FallTracker,
    dy: f64, on_ground: bool, in_water: bool) -> Option<f64>
{
    tracker.in_water = in_water;
    tracker.step(dy, on_ground)
}

/// Damage a raised shield blocks for a hit at `angle_degrees` from
/// facing, direct Velors `BlockingRules` via `velors_adapter`
/// (5-tick raise delay and piercing bypass stay caller checks,
/// matching the existing shield state in `Player`).
pub fn velors_shield_blocked_damage(damage: f64,
                                     angle_degrees: f64) -> f64
{
    crate::velors_adapter::shield_blocked_damage(
        damage, angle_degrees)
}

#[cfg(all(test, feature = "core-tests"))]
mod lane_j_player_tests {
    use super::*;
    use crate::entities::BedrockGameplayAdapter;

    #[test]
    fn lane_j_vehicle_kind_classification() {
        assert_eq!(vehicle_kind("boat"),
                   Some(VehicleKind::Boat { chest: false }));
        assert_eq!(vehicle_kind("minecraft:chest_boat"),
                   Some(VehicleKind::Boat { chest: true }));
        assert_eq!(vehicle_kind("oak_boat"),
                   Some(VehicleKind::Boat { chest: false }));
        assert_eq!(vehicle_kind("minecart"),
                   Some(VehicleKind::Minecart { tnt: false }));
        assert_eq!(vehicle_kind("tnt_minecart"),
                   Some(VehicleKind::Minecart { tnt: true }));
        assert_eq!(vehicle_kind("horse"), None);
        assert_eq!(vehicle_kind("villager"), None);
    }

    #[test]
    fn lane_j_velors_world_direct_helpers() {
        // Shield: head-on blocks (nearly) all, from behind none.
        assert!(velors_shield_blocked_damage(10.0, 0.0) > 9.0);
        assert_eq!(velors_shield_blocked_damage(10.0, 180.0), 0.0);
        // Fall tracker: accumulate while falling, report on land.
        let mut tracker =
            crate::velors_adapter::FallTracker::default();
        assert_eq!(velors_fall_step(&mut tracker, -1.0, false,
                                     false), None);
        assert_eq!(velors_fall_step(&mut tracker, -2.0, false,
                                     false), None);
        let landed = velors_fall_step(&mut tracker, -0.5, true,
                                       false);
        assert!(landed.is_some_and(|d| d >= 3.0),
                "landed {landed:?}");
        // Adapter boundary is reachable from player code with the
        // Bedrock fallback (direct Velors is cfg-gated off).
        let adapter = BedrockGameplayAdapter;
        assert!(!adapter.is_direct_velors());
    }

    #[test]
    fn bh10_eat_plan_and_vehicle_velors_path() {
        let (tx, _rx) = flume::bounded(4);
        let mut p = Player::new(
            "127.0.0.1:19132".parse().unwrap(), 1,
            (0.5, 64.0, 0.5), 0, false, 8, tx);
        p.spawned = true;
        // Eat plan: gate + apply in one gameplay plan
        // (eat_properties caps: hunger 20, saturation 8).
        p.state.hunger = 18.0;
        p.state.saturation = 2.0;
        p.state.exhaustion = 1.5;
        assert_eq!(p.apply_eat_plan(false, 2, 4, 6.0),
                   Some((20.0, 8.0)));
        // Full hunger refuses and leaves state untouched.
        assert_eq!(p.apply_eat_plan(false, 2, 4, 6.0), None);
        assert_eq!((p.state.hunger, p.state.saturation),
                   (20.0, 8.0));
        assert!(!p.can_eat(false));
        assert!(p.can_eat(true));
        // Spectator/dead never eat (matches gameplay::can_eat);
        // creative mayfly ability passes the manoeuvre gate even
        // grounded at hunger 0.
        p.state.gamemode = 3;
        assert!(!p.can_eat(true));
        p.state.gamemode = 0;
        p.dead = true;
        assert!(!p.can_eat(true));
        p.dead = false;
        p.state.gamemode = 1;
        p.state.hunger = 0.0;
        p.state.flying = false;
        assert!(p.enough_food_for_manoeuvres());
        p.state.gamemode = 0;
        p.state.hunger = 20.0;
        // Vehicle no-adapter path.
        p.riding = Some(7);
        p.state.yaw = 120.0;
        assert_eq!(p.clamp_boat_rider_yaw_velors(0.0), -15.0);
        assert_eq!(p.state.yaw, 105.0);
        assert_eq!(
            p.minecart_seat_position_velors([1.0, 64.0, 2.0], 0.5),
            [1.0, 64.5, 2.0]);
        assert!(p.vehicle_hit_destroys_velors(41.0, false));
        assert!(!p.vehicle_hit_destroys_velors(40.0, false));
        assert!(p.can_ride_cart_velors(0));
        assert!(!p.can_ride_cart_velors(5));
        // Fall: Bedrock ceil kept through Velors calculate.
        assert_eq!(
            fall_damage_amount(4.5, Some("minecraft:stone"), 0, false, false),
            2);
        assert_eq!(
            fall_damage_amount(4.0, Some("minecraft:stone"), 0, false, false),
            1);
    }
}


#[cfg(all(test, feature = "core-tests"))]
mod survival_tests {
    use super::*;
    use std::borrow::Cow;

    #[derive(Default)]
    struct FakeWorld {
        blocks: HashMap<(i32, i32, i32), String>,
    }
    impl FakeWorld {
        fn set(&mut self, x: i32, y: i32, z: i32, name: &str) {
            self.blocks.insert((x, y, z), name.to_string());
        }
        fn column(&mut self, name: &str) {
            for y in 60..=70 {
                self.set(0, y, 0, name);
            }
        }
    }
    impl BlockAccess for FakeWorld {
        fn block_name(&self, x: i32, y: i32, z: i32, _dim: i32) -> Cow<'_, str> {
            Cow::Owned(
                self.blocks.get(&(x, y, z)).cloned()
                    .unwrap_or_else(|| "minecraft:air".into()),
            )
        }
        fn surface_height(&self, _x: i32, _z: i32, _dim: i32) -> i32 {
            64
        }
    }

    fn player() -> Player {
        let (tx, _rx) = flume::bounded(16);
        let mut p = Player::new(
            "127.0.0.1:19132".parse().unwrap(),
            1,
            (0.5, 64.0, 0.5),
            0,
            false,
            8,
            tx,
        );
        p.spawned = true;
        p.state.on_ground = true;
        p
    }
    fn damages(tick: &SurvivalTick) -> Vec<(f64, &'static str)> {
        tick.events.iter().filter_map(|e| match e {
            SurvivalEvent::Damage { amount, cause, .. } => {
                Some((*amount, *cause))
            }
            _ => None,
        }).collect()
    }

    #[test]
    fn item_cooldowns_tick_with_player() {
        let world = FakeWorld::default();
        let mut p = player();
        p.item_cooldowns.add("minecraft:ender_pearl", 2);
        p.item_cooldowns.add("minecraft:chorus_fruit", 0);
        assert!(p.item_cooldowns.is_on_cooldown("ender_pearl"));
        assert!(!p.item_cooldowns.is_on_cooldown("chorus_fruit"));
        p.tick_survival(&world, 2, SurvivalRules::default());
        assert!(p.item_cooldowns.is_on_cooldown("ender_pearl"));
        p.tick_survival(&world, 2, SurvivalRules::default());
        assert!(!p.item_cooldowns.is_on_cooldown("ender_pearl"));
        // Mining multiplier via the shared builder: haste I x1.2,
        // airborne /5, fatigue capped at level 4.
        assert_eq!(p.mining_speed_multiplier(false, true), 1.0);
        p.apply_effect("haste", 0, 200);
        assert!((p.mining_speed_multiplier(false, true) - 1.2).abs() < 1e-6);
        assert!((p.mining_speed_multiplier(false, false) - 0.24).abs() < 1e-6);
    }

    #[test]
    fn survival_contact_scan_folds_neighbour_columns() {
        // Cont. 26 regression: every contact fact comes
        // from a neighbour column the AABB straddles, none
        // from the feet column, so the one-pass fold must
        // still see all of them in arm order.
        let mut world = FakeWorld::default();
        world.set(1, 63, 1, "minecraft:soul_campfire");
        world.set(1, 63, 0, "minecraft:magma_block");
        world.set(1, 64, 1, "minecraft:sweet_berry_bush");
        world.set(1, 64, 0, "minecraft:powder_snow");
        world.set(0, 65, 1, "minecraft:wither_rose");
        let mut p = player();
        p.state.position = (0.95, 64.0, 0.95);
        p.last_exhaustion_pos = Some((0.5, 64.0, 0.5));
        let tick = p.tick_survival(
            &world, 2, SurvivalRules::default());
        assert_eq!(damages(&tick), vec![
            (2.0, "soul_campfire"),
            (1.0, "magma"),
            (1.0, "sweet_berry_bush"),
        ]);
        assert!(tick.events.iter().any(|e| matches!(
            e,
            SurvivalEvent::EffectGranted {
                name: "wither", ..
            })));
        assert_eq!(p.freeze_ticks, 1);
    }

    #[test]
    fn mining_modifiers_conduit_is_haste_max_not_stack() {
        // Efficiency V: level^2+1; no effects, dry, grounded.
        let p = player();
        let m = p.mining_modifiers(5, false, true);
        assert_eq!(m.mining_efficiency, 26.0);
        assert_eq!(m.haste, 1.0);
        assert_eq!(m.mining_fatigue, 1.0);
        assert_eq!(m.submerged_mining_speed, None);
        assert!(m.on_ground);
        assert_eq!(p.mining_modifiers(0, false, true).mining_efficiency, 0.0);
        // Head in water without Aqua Affinity: submerged x0.2.
        assert_eq!(p.mining_modifiers(0, true, true)
            .submerged_mining_speed, Some(0.2));
        // Conduit Power I alone counts as Haste I (x1.2), and the
        // multiplier delegates to the same modifiers.
        let mut p = player();
        p.apply_effect("conduit_power", 0, 200);
        assert!((p.mining_modifiers(0, false, true).haste - 1.2).abs() < 1e-6);
        assert!((p.mining_speed_multiplier(false, true) - 1.2).abs() < 1e-6);
        // Haste I + Conduit I: max, not stacked (still x1.2).
        p.apply_effect("haste", 0, 200);
        assert!((p.mining_modifiers(0, false, true).haste - 1.2).abs() < 1e-6);
        // Haste II + Conduit I: the stronger amplifier wins (x1.4).
        let mut p = player();
        p.apply_effect("conduit_power", 0, 200);
        p.apply_effect("haste", 1, 200);
        assert!((p.mining_modifiers(0, false, true).haste - 1.4).abs() < 1e-6);
        // Conduit II + Haste I: conduit is the max (x1.4).
        let mut p = player();
        p.apply_effect("haste", 0, 200);
        p.apply_effect("conduit_power", 1, 200);
        assert!((p.mining_modifiers(0, false, true).haste - 1.4).abs() < 1e-6);
        // Fatigue amplifier capped at 3: vanilla switch 0.00081.
        let mut p = player();
        p.apply_effect("mining_fatigue", 10, 200);
        let m = p.mining_modifiers(0, false, false);
        assert_eq!(m.mining_fatigue, 0.00081);
        assert!(!m.on_ground);
    }

    #[test]
    fn worn_enchant_sites_and_physics_input_gate() {
        // Cont. 13: one owner per worn magnitude -- Aqua via
        // `worn_enchant_factors` (mining), Respiration via
        // `air_tick_plan` (tick, covered by
        // drowning_air_and_respiration), Swift Sneak / Depth
        // Strider via `worn_movement_speed_plan` (physics).
        // Worn pieces only at every site.
        let wear = |p: &mut Player, slot: usize, name: &str,
                    count: i32, ench: &str, level: i32| {
            let piece = ItemStack::new(name, count, 0);
            p.inv.enchantments.insert(
                piece.stack_id, vec![(ench.into(), level)]);
            p.inv.armor[slot] = Some(piece);
        };
        // Aqua Affinity on the worn helmet cancels the
        // submerged penalty; a ghost (count 0) helmet or the
        // same helmet in the boots slot grants nothing.
        let mut p = player();
        wear(&mut p, 0, "minecraft:diamond_helmet", 1,
             "aqua_affinity", 1);
        assert_eq!(p.mining_modifiers(0, true, true)
            .submerged_mining_speed, Some(1.0));
        let mut p = player();
        wear(&mut p, 0, "minecraft:diamond_helmet", 0,
             "aqua_affinity", 1);
        assert_eq!(p.mining_modifiers(0, true, true)
            .submerged_mining_speed, Some(0.2));
        let mut p = player();
        wear(&mut p, 3, "minecraft:diamond_helmet", 1,
             "aqua_affinity", 1);
        assert_eq!(p.mining_modifiers(0, true, true)
            .submerged_mining_speed, Some(0.2));

        let input = |flags: u64| PlayerAuthInput {
            pitch: 0.0, yaw: 0.0, head_yaw: 0.0,
            position: (0.5, 65.62, 0.5), move_vec: (0.0, 1.0),
            flags, input_mode: 0, play_mode: 0,
            interaction_mode: 0, interact_rotation: (0.0, 0.0),
            tick: 0, delta: (0.0, 0.0, 0.0),
            item_interaction: None, item_stack_request: None,
            craft_actions: Vec::new(), block_actions: Vec::new(),
            tail_error: None,
        };
        // Swift Sneak III leggings sneak faster than plain
        // sneak over one physics step on stone (yaw 0 = +Z).
        let mut ground = FakeWorld::default();
        for x in -2..=2 {
            for z in -2..=2 {
                ground.set(x, 63, z, "minecraft:stone");
            }
        }
        let sneak_step = |swift: bool| {
            let mut p = player();
            p.state.sneaking = true;
            if swift {
                wear(&mut p, 2, "minecraft:diamond_leggings", 1,
                     "swift_sneak", 3);
            }
            p.physics_step(&ground, Some(&input(1u64 << FLAG_UP)));
            p.state.position.2 - 0.5
        };
        let plain = sneak_step(false);
        let swift = sneak_step(true);
        assert!(plain > 0.0, "plain sneak moved: {plain}");
        assert!(swift > plain,
            "swift sneak {swift} must beat plain {plain}");
        // Depth Strider III boots shape swim velocity higher
        // than unenchanted boots in a water column.
        let mut water = FakeWorld::default();
        water.column("minecraft:water");
        let swim_step = |depth: bool| {
            let mut p = player();
            p.state.on_ground = false;
            if depth {
                wear(&mut p, 3, "minecraft:diamond_boots", 1,
                     "depth_strider", 3);
            }
            p.physics_step(&water, Some(&input(1u64 << FLAG_UP)));
            p.state.velocity.2
        };
        assert!(swim_step(true) > swim_step(false),
            "depth strider must raise swim velocity");
        // Input gate: dead / sleeping / unspawned integrate
        // no input direction (move_vec included), however
        // the sneak/sprint flags read; gravity still runs.
        for state in ["dead", "sleeping", "unspawned"] {
            let mut p = player();
            p.state.sneaking = true;
            p.state.sprinting = true;
            wear(&mut p, 2, "minecraft:diamond_leggings", 1,
                 "swift_sneak", 3);
            match state {
                "dead" => p.dead = true,
                "sleeping" => p.sleeping = true,
                _ => p.spawned = false,
            }
            let pos = p.physics_step(
                &ground,
                Some(&input((1u64 << FLAG_UP)
                    | (1u64 << FLAG_START_JUMPING))),
            );
            assert_eq!((pos.0, pos.2), (0.5, 0.5),
                "{state} must not steer: {pos:?}");
            assert_eq!(
                (p.state.velocity.0, p.state.velocity.2),
                (0.0, 0.0), "{state} velorstal velocity");
        }
    }

    #[test]
    fn survival_audit_cont14_worn_armor_guard() {
        // Snapshot: only a piece actually worn in its slot
        // reports as worn gear to mob AI.
        let mut p = player();
        p.inv.armor[0] = Some(ItemStack::new(
            "minecraft:carved_pumpkin", 0, 0));
        assert_eq!(p.view().armor[0], None, "ghost pumpkin");
        let mut p = player();
        p.inv.armor[0] = Some(ItemStack::new(
            "minecraft:golden_boots", 1, 0));
        assert_eq!(p.view().armor[0], None, "boots on head");
        p.inv.armor[3] = Some(ItemStack::new(
            "minecraft:golden_boots", 1, 0));
        assert_eq!(p.view().armor[3].as_deref(),
            Some("minecraft:golden_boots"));
        let mut p = player();
        p.inv.armor[0] = Some(ItemStack::new(
            "minecraft:skeleton_skull", 1, 0));
        assert_eq!(p.view().armor[0].as_deref(),
            Some("minecraft:skeleton_skull"));

        // Knockback: ghost / wrong-slot / non-armor
        // netherite in armor cells grants nothing; the
        // worn set grants 0.1 a piece.
        let mut p = player();
        p.inv.armor[0] = Some(ItemStack::new(
            "minecraft:netherite_helmet", 0, 0));
        p.inv.armor[1] = Some(ItemStack::new(
            "minecraft:netherite_sword", 1, 0));
        p.inv.armor[2] = Some(ItemStack::new(
            "minecraft:netherite_boots", 1, 0));
        p.inv.armor[3] = Some(ItemStack::new(
            "minecraft:netherite_ingot", 1, 0));
        assert_eq!(p.knockback_resistance(), 0.0);
        let mut p = player();
        for (slot, name) in [
            "minecraft:netherite_helmet",
            "minecraft:netherite_chestplate",
            "minecraft:netherite_leggings",
            "minecraft:netherite_boots",
        ].iter().enumerate() {
            p.inv.armor[slot] =
                Some(ItemStack::new(*name, 1, 0));
        }
        assert!((p.knockback_resistance() - 0.4).abs() < 1e-9,
            "worn set: {}", p.knockback_resistance());

        // Freeze: ghost / wrong-slot leather does not stop
        // powder-snow freezing; worn leather does.
        let mut world = FakeWorld::default();
        world.column("minecraft:powder_snow");
        for (slot, name, count, immune) in [
            (3, "minecraft:leather_boots", 0, false),
            (3, "minecraft:leather_helmet", 1, false),
            (0, "minecraft:leather_helmet", 1, true),
            (3, "minecraft:leather_boots", 1, true),
        ] {
            let mut p = player();
            p.inv.armor[slot] =
                Some(ItemStack::new(name, count, 0));
            for _ in 0..10 {
                p.tick_survival(
                    &world, 2, SurvivalRules::default());
            }
            assert_eq!(p.freeze_ticks == 0, immune,
                "{name} x{count} in slot {slot}: freeze {}",
                p.freeze_ticks);
        }
    }

    #[test]
    fn survival_audit_cont15_ghost_and_bare_shield() {
        // Ghost shield in the recorded hand: inventory
        // already treats count <= 0 as an empty hand, but
        // the recorded-hand lookup read the raw cell name,
        // so it still read ready to mob AI and blocked.
        for (hand, count) in [
            (ShieldHand::Main, 0),
            (ShieldHand::Offhand, -2),
        ] {
            let mut p = player();
            match hand {
                ShieldHand::Main => {
                    p.inv.inventory[0] = Some(ItemStack::new(
                        "minecraft:shield", count, 0));
                }
                ShieldHand::Offhand => {
                    p.inv.offhand[0] = Some(ItemStack::new(
                        "minecraft:shield", count, 0));
                }
            }
            p.set_blocking(hand);
            p.blocking_since =
                Some(Instant::now() - Duration::from_millis(300));
            assert_eq!(p.shield_slot(), None,
                "ghost shield {hand:?} x{count}");
            assert!(!p.shield_ready(),
                "ghost shield {hand:?} x{count}");
            assert!(!p.view().shield_ready,
                "ghost shield {hand:?} x{count}");
            assert!(p.shield_blocks_attack(
                "zombie", Some([0.5, 64.0, 2.5]), false)
                .is_none(),
                "ghost shield {hand:?} x{count}");
        }
        // Bare `shield` resolves in both recorded hands,
        // exactly as inventory's lookup resolves it; a
        // shield-like name does not.
        for (hand, want) in [
            (ShieldHand::Main, SlotRef::Inventory(0)),
            (ShieldHand::Offhand, SlotRef::Offhand),
        ] {
            let mut p = player();
            match hand {
                ShieldHand::Main => {
                    p.inv.inventory[0] = Some(
                        ItemStack::new("shield", 1, 0));
                }
                ShieldHand::Offhand => {
                    p.inv.offhand[0] = Some(
                        ItemStack::new("shield", 1, 0));
                }
            }
            p.set_blocking(hand);
            p.blocking_since =
                Some(Instant::now() - Duration::from_millis(300));
            assert_eq!(p.shield_slot(), Some(want),
                "bare shield {hand:?}");
            assert!(p.shield_ready(), "bare shield {hand:?}");
            assert_eq!(p.shield_blocks_attack(
                "zombie", Some([0.5, 64.0, 2.5]), false),
                Some(want), "bare shield {hand:?}");
        }
        let mut p = player();
        p.inv.offhand[0] = Some(ItemStack::new(
            "minecraft:shield_block", 1, 0));
        p.set_blocking(ShieldHand::Offhand);
        p.blocking_since =
            Some(Instant::now() - Duration::from_millis(300));
        assert_eq!(p.shield_slot(), None);
        assert!(!p.shield_ready());
    }

    #[test]
    fn survival_audit_cont16_unspawned_action_gates() {
        // Not in the world yet: every action gate refuses,
        // however live the rest of the state reads.
        let mut p = player();
        p.spawned = false;
        p.state.hunger = 10.0;
        p.state.saturation = 0.0;
        p.state.on_ground = false;
        p.state.velocity.1 = -0.5;
        p.state.sprinting = false;
        assert!(!p.can_attack_mob() && !p.can_interact_block());
        assert!(!p.can_interact_entity() && !p.can_use_item());
        assert!(!p.can_pickup_item());
        assert!(!p.can_eat_difficulty(false, 2));
        assert!(!p.can_eat(true));
        assert_eq!(p.apply_eat_plan(false, 2, 5, 6.0), None);
        assert_eq!(p.state.hunger, 10.0);
        assert!(p.start_eating("minecraft:bread", 999).is_none());
        assert!(p.eating.is_none());
        // Direct eating write pre-spawn never completes
        // and is dropped, like the in-bed write.
        p.eating = Some(("minecraft:bread".into(), 10));
        assert_eq!(p.take_eating_if_due(10), None);
        assert!(p.eating.is_none());
        assert!(!p.can_critical_hit(false));
        p.state.sprinting = true;
        assert!(!p.can_sprint() && !p.effective_sprinting());
        p.state.sprinting = false;
        assert!(!p.can_ride_cart_velors(0));
        p.state.exhaustion = 0.0;
        p.add_exhaustion(1.0);
        assert_eq!(p.state.exhaustion, 0.0);
        // Shield: raise refuses, and a direct blocking
        // write neither reads ready nor blocks.
        p.inv.offhand[0] = Some(ItemStack::new(
            "minecraft:shield", 1, 0));
        p.set_blocking(ShieldHand::Offhand);
        assert!(!p.blocking);
        p.blocking = true;
        p.blocking_hand = Some(ShieldHand::Offhand);
        p.blocking_since =
            Some(Instant::now() - Duration::from_millis(300));
        assert!(!p.shield_ready() && !p.view().shield_ready);
        assert!(p.shield_blocks_attack(
            "zombie", Some([0.5, 64.0, 2.5]), false).is_none());
        // Fall sample pre-spawn queues nothing and drops
        // any peak/landing armed before it.
        let world = FakeWorld::default();
        p.fall_airborne = true;
        p.fall_peak_y = Some(80.0);
        p.last_fall_damage = 5;
        assert_eq!(p.observe_authoritative_position(
            &world, (0.5, 64.0, 0.5), true), 0);
        assert_eq!(p.last_fall_damage, 0);
        assert!(p.fall_peak_y.is_none() && !p.fall_airborne);

        // Spawned control: the same state passes.
        p.spawned = true;
        p.blocking = false;
        p.blocking_hand = None;
        assert!(p.can_attack_mob() && p.can_interact_block());
        assert!(p.can_interact_entity() && p.can_use_item());
        assert!(p.can_pickup_item());
        assert!(p.can_eat_difficulty(false, 2));
        assert!(p.can_critical_hit(false));
        p.state.sprinting = true;
        assert!(p.can_sprint() && p.effective_sprinting());
        assert!(p.can_ride_cart_velors(0));
        p.add_exhaustion(1.0);
        assert!(p.state.exhaustion > 0.0);
        assert!(p.start_eating("minecraft:bread", 999).is_some());
    }

    #[test]
    fn survival_audit_cont17_unspawned_vitals_and_flight() {
        // Vitals surfaces cont. 16's action gates missed:
        // damage gate, heal, food funnel, instant effects.
        let mut p = player();
        p.spawned = false;
        p.state.health = 10.0;
        p.state.hunger = 10.0;
        p.state.saturation = 0.0;
        for cause in ["player", "fall", "void", "kill", "starve"] {
            assert!(!p.can_take_damage(cause),
                "unspawned can_take_damage {cause}");
        }
        assert_eq!(p.heal(4.0), 0.0);
        assert_eq!(p.state.health, 10.0);
        assert_eq!(p.apply_effect("instant_health", 0, 1),
            EffectOutcome::InstantHeal(0.0));
        assert_eq!(p.apply_effect("instant_damage", 1, 1),
            EffectOutcome::InstantDamage(0.0));
        assert_eq!(p.eat_food(5, 6.0), (10.0, 0.0));
        assert_eq!((p.state.hunger, p.state.saturation),
            (10.0, 0.0));
        // Timed grants still store pre-spawn (join restore).
        assert_eq!(p.apply_effect("speed", 0, 100),
            EffectOutcome::Applied);
        // Corpse: same refusals spawned (eat_food / instant
        // damage were the ungated pair; heal already was).
        p.spawned = true;
        p.dead = true;
        assert!(!p.can_take_damage("void"));
        assert_eq!(p.eat_food(5, 6.0), (10.0, 0.0));
        assert_eq!(p.apply_effect("instant_damage", 0, 1),
            EffectOutcome::InstantDamage(0.0));
        // Sleeping control: Saturation-effect funnel and
        // heal keep applying in bed (effects tick there).
        p.dead = false;
        p.sleeping = true;
        assert_eq!(p.heal(2.0), 2.0);
        assert_eq!(p.eat_food(1, 2.0), (11.0, 2.0));
        p.sleeping = false;
        // Spawned living control: everything passes again.
        assert!(p.can_take_damage("player"));
        assert_eq!(p.apply_effect("instant_damage", 1, 1),
            EffectOutcome::InstantDamage(12.0));

        // Flight: creative cannot START pre-spawn, a
        // restored toggle re-asserts and can turn off,
        // spectator forced flight is untouched.
        let mut p = player();
        p.state.gamemode = 1;
        p.spawned = false;
        let c = p.set_flying_change(true);
        assert!(!c.effective && !p.state.flying);
        assert!(c.needs_abilities_resync);
        assert!(!p.toggle_flight() && !p.state.flying);
        p.state.flying = true; // restored toggle
        assert!(p.set_flying(true) && p.state.flying);
        assert!(!p.set_flying(false) && !p.state.flying);
        p.spawned = true;
        assert!(p.set_flying(true) && p.state.flying);
        let mut p = player();
        p.state.gamemode = 3;
        p.spawned = false;
        assert!(p.set_flying(false));
    }

    #[test]
    fn survival_audit_cont18_vehicle_rider_push_gates() {
        // Vehicle cluster cont. 17's vitals gates missed:
        // boarding / push / seat / rider-yaw / hit-destroy.
        // Dead, sleeping, unspawned and spectator refuse
        // every arm (the sleeper boarded and shoved carts;
        // seat sync teleported the corpse/sleeper).
        for state in ["dead", "sleeping", "unspawned",
                      "spectator"] {
            let mut p = player();
            p.riding = Some(7);
            p.state.yaw = 120.0;
            match state {
                "dead" => p.dead = true,
                "sleeping" => p.sleeping = true,
                "unspawned" => p.spawned = false,
                _ => p.state.gamemode = 3,
            }
            assert!(!p.can_ride_cart_velors(0),
                "{state} board");
            assert_eq!(
                p.minecart_push_velors([0.0, 64.0, 0.5]),
                None, "{state} push");
            assert_eq!(
                p.minecart_seat_position_velors(
                    [1.0, 64.0, 2.0], 0.5),
                [0.5, 64.0, 0.5], "{state} seat fallback");
            assert_eq!(p.clamp_boat_rider_yaw_velors(0.0),
                0.0, "{state} yaw clamp");
            assert_eq!(p.state.yaw, 120.0, "{state} yaw kept");
            assert!(!p.vehicle_hit_destroys_velors(41.0, false),
                "{state} hit");
        }
        // Spawned living control: every arm passes again,
        // creative/adventure riders included, and a
        // negative boarding cooldown reads ready.
        let mut p = player();
        p.riding = Some(7);
        p.state.yaw = 120.0;
        assert!(p.can_ride_cart_velors(0));
        assert!(p.can_ride_cart_velors(-5));
        assert!(!p.can_ride_cart_velors(5));
        let push = p.minecart_push_velors([0.0, 64.0, 0.5])
            .expect("living push");
        assert!((push.0 - 0.05).abs() < 1e-9 && push.1 == 0.0,
            "push {push:?}");
        assert_eq!(
            p.minecart_seat_position_velors([1.0, 64.0, 2.0], 0.5),
            [1.0, 64.5, 2.0]);
        assert_eq!(p.clamp_boat_rider_yaw_velors(0.0), -15.0);
        assert_eq!(p.state.yaw, 105.0);
        assert!(p.vehicle_hit_destroys_velors(41.0, false));
        assert!(!p.vehicle_hit_destroys_velors(40.0, false));
        for mode in [1, 2] {
            p.state.gamemode = mode;
            assert!(p.can_ride_cart_velors(0), "mode {mode} board");
            assert!(p.minecart_push_velors([0.0, 64.0, 0.5])
                .is_some(), "mode {mode} push");
        }
        // Corrupt inputs fail closed, never NaN out: push
        // and seat refuse non-finite / out-of-world cart
        // values (the server proximity filter's NaN
        // comparisons all read false and let them through),
        // yaw clamp refuses a corrupt boat/rider yaw, and
        // non-finite hit damage is not past-40 -- while the
        // damage-independent creative / TNT-ignite arms
        // still fire.
        let mut p = player();
        p.riding = Some(7);
        p.state.yaw = 120.0;
        for cart in [[f64::NAN, 64.0, 0.5],
                     [0.0, f64::INFINITY, 0.5],
                     [31_000_000.0, 64.0, 0.5]] {
            assert_eq!(p.minecart_push_velors(cart), None,
                "corrupt cart push {cart:?}");
            assert_eq!(
                p.minecart_seat_position_velors(cart, 0.5),
                [0.5, 64.0, 0.5], "corrupt cart seat {cart:?}");
        }
        for offset in [f64::NAN, f64::INFINITY, -f64::INFINITY] {
            assert_eq!(
                p.minecart_seat_position_velors(
                    [1.0, 64.0, 2.0], offset),
                [0.5, 64.0, 0.5], "corrupt offset {offset}");
        }
        assert_eq!(
            p.minecart_seat_position_velors(
                [1.0, 30_000_000.0, 2.0], 1.0),
            [0.5, 64.0, 0.5], "seat past world bound");
        p.state.position = (f32::NAN, 64.0, 0.5);
        assert_eq!(p.minecart_push_velors([0.0, 64.0, 0.5]),
            None, "corrupt player pos push");
        p.state.position = (0.5, 64.0, 0.5);
        for boat_yaw in [f32::NAN, f32::INFINITY] {
            assert_eq!(p.clamp_boat_rider_yaw_velors(boat_yaw),
                0.0, "corrupt boat yaw {boat_yaw}");
            assert_eq!(p.state.yaw, 120.0);
        }
        p.state.yaw = f32::NAN;
        assert_eq!(p.clamp_boat_rider_yaw_velors(0.0), 0.0);
        assert!(p.state.yaw.is_nan(),
            "corrupt rider yaw left, not spread");
        p.state.yaw = 120.0;
        for damage in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            assert!(!p.vehicle_hit_destroys_velors(damage, false),
                "corrupt damage {damage}");
        }
        assert!(p.vehicle_hit_destroys_velors(f32::INFINITY, true),
            "TNT ignite arm is damage-independent");
        p.state.gamemode = 1;
        assert!(p.vehicle_hit_destroys_velors(f32::NAN, false),
            "creative arm is damage-independent");
        p.state.gamemode = 0;
        // Adapter arms share the same gates (no ungated
        // twin surface): sleeper/corrupt refuse, living
        // control passes.
        let adapter = crate::entities::BedrockGameplayAdapter;
        p.sleeping = true;
        assert_eq!(p.minecart_push(&adapter, [0.0, 64.0, 0.5]),
            None, "adapter sleeper push");
        assert_eq!(
            p.minecart_seat_position(&adapter, [1.0, 64.0, 2.0], 0.5),
            [0.5, 64.0, 0.5], "adapter sleeper seat");
        assert_eq!(p.clamp_boat_rider_yaw(&adapter, 0.0), 0.0);
        assert_eq!(p.state.yaw, 120.0);
        assert!(!p.vehicle_hit_destroys(&adapter, 41.0, false));
        p.sleeping = false;
        assert!(p.minecart_push(&adapter, [0.0, 64.0, 0.5])
            .is_some(), "adapter living push");
        assert_eq!(
            p.minecart_seat_position(&adapter, [1.0, 64.0, 2.0], 0.5),
            [1.0, 64.5, 2.0], "adapter living seat");
        assert!(!p.vehicle_hit_destroys(
            &adapter, f32::INFINITY, false),
            "adapter corrupt damage");
        // Deliberate sleeping exceptions preserved: heal,
        // the Saturation-effect food funnel, pickup and
        // hurt i-frames still apply in bed.
        p.sleeping = true;
        p.state.health = 10.0;
        p.state.hunger = 10.0;
        p.state.saturation = 0.0;
        assert_eq!(p.heal(2.0), 2.0, "sleeping heal kept");
        assert_eq!(p.eat_food(1, 2.0), (11.0, 2.0),
            "sleeping eat_food kept");
        assert!(p.can_pickup_item(), "sleeping pickup kept");
        assert_eq!(p.hurt_frame_filter(5.0, "player"), 5.0,
            "sleeping hurt filter kept");
    }

    #[test]
    fn survival_audit_cont19_snapshot_and_look() {
        // Sprint snapshot is effective, not raw: corpse /
        // sleeper / unspawned / starved / blind / blocking
        // never read sprinting to mob detection or crit.
        let mut p = player();
        p.state.sprinting = true;
        assert!(p.view().sprinting, "living sprinter");
        for state in ["dead", "sleeping", "unspawned",
                      "starved", "blind", "blocking"] {
            let mut p = player();
            p.state.sprinting = true;
            match state {
                "dead" => p.dead = true,
                "sleeping" => p.sleeping = true,
                "unspawned" => p.spawned = false,
                "starved" => p.state.hunger = 6.0,
                "blind" => {
                    p.apply_effect("blindness", 0, 200);
                }
                _ => p.blocking = true,
            }
            assert!(!p.view().sprinting, "{state} sprint");
            assert!(p.state.sprinting,
                "{state} raw flag untouched");
        }
        // Gamemode normalized in both snapshots, as every
        // other surface clamps it.
        for (raw, want) in [(99, 3), (-5, 0), (2, 2)] {
            let mut p = player();
            p.state.gamemode = raw;
            assert_eq!(p.view().gamemode, want, "view {raw}");
            assert_eq!(p.entity_ref().gamemode, want,
                "entity_ref {raw}");
        }
        // Health finite inside [0, max]; a health-boost
        // cap above 20 is honoured, not flattened.
        for (raw, want) in [(f32::NAN, 0.0), (-5.0, 0.0),
                            (999.0, 20.0), (13.5, 13.5)] {
            let mut p = player();
            p.state.health = raw;
            assert_eq!(p.view().health, want as f64,
                "view health {raw}");
            assert_eq!(p.entity_ref().health, want,
                "entity_ref health {raw}");
        }
        let mut p = player();
        p.apply_effect("health_boost", 0, 200);
        p.state.health = 22.0;
        assert_eq!(p.view().health, 22.0, "boosted cap kept");
        // Velocity finite-or-zero per component.
        let mut p = player();
        p.state.velocity = (f32::NAN, -0.5, f32::INFINITY);
        assert_eq!(p.view().velocity, [0.0, -0.5, 0.0]);
        // Yaw/pitch sanitized in both snapshots; look is
        // the zero vector on a corrupt facing and pitch
        // clamps instead of flipping the facing.
        let mut p = player();
        p.state.yaw = f32::NAN;
        p.state.pitch = 180.0;
        assert_eq!((p.view().yaw, p.view().pitch), (0.0, 90.0));
        assert_eq!((p.entity_ref().yaw, p.entity_ref().pitch),
                   (0.0, 90.0));
        assert_eq!(p.look_vector(), (0.0, 0.0, 0.0));
        p.state.yaw = 0.0;
        let look = p.look_vector();
        assert!((look.1 + 1.0).abs() < 0.01,
            "pitch 180 clamps to looking down: {look:?}");
        p.state.pitch = f32::INFINITY;
        assert_eq!(p.look_vector(), (0.0, 0.0, 0.0));
        // Shield arc still fails closed on a corrupt yaw,
        // and the snapshot masks shield-ready so the
        // ravager-bite verdict keeps agreeing.
        let mut p = player();
        p.inv.offhand[0] = Some(ItemStack::new(
            "minecraft:shield", 1, 0));
        p.set_blocking(ShieldHand::Offhand);
        p.blocking_since =
            Some(Instant::now() - Duration::from_millis(300));
        assert!(p.shield_blocks_attack(
            "zombie", Some([0.5, 64.0, 2.5]), false).is_some(),
            "living frontal block");
        assert!(p.view().shield_ready);
        p.state.yaw = f32::NAN;
        assert!(p.shield_ready(), "raise itself still ready");
        assert!(!p.view().shield_ready,
            "snapshot masks corrupt-yaw shield");
        assert!(p.shield_blocks_attack(
            "zombie", Some([0.5, 64.0, 2.5]), false).is_none(),
            "corrupt yaw never blocks");
        // Command snapshot remainder: hunger/xp/slot/
        // riding/attributes no live writer produces.
        let mut p = player();
        p.state.hunger = f32::NAN;
        p.state.xp_total = -5;
        p.inv.selected_slot = 11;
        p.riding = Some(-7);
        p.state.attr_overrides
            .insert("max_health".into(), f32::NAN);
        p.state.attr_overrides
            .insert("movement_speed".into(), 0.2);
        let e = p.entity_ref();
        assert_eq!(e.hunger, 0.0);
        assert_eq!(e.xp_total, 0);
        assert_eq!(e.selected_slot, 2);
        assert_eq!(e.riding, None);
        assert_eq!(e.attributes.len(), 1);
        assert_eq!(e.attributes[0].0, "movement_speed");
        p.state.hunger = 99.0;
        p.riding = Some(7);
        let e = p.entity_ref();
        assert_eq!(e.hunger, 20.0);
        assert_eq!(e.riding, Some(7));
        // Deliberate raw/factual arms preserved: position
        // stays raw (NaN fails distance checks closed;
        // origin would be a phantom target) and a corpse
        // still factually holds its item.
        let mut p = player();
        p.state.position = (f32::NAN, 64.0, 0.5);
        assert!(p.view().position[0].is_nan());
        assert!(p.entity_ref().position.0.is_nan());
        p.dead = true;
        p.inv.inventory[0] = Some(ItemStack::new(
            "minecraft:bread", 1, 0));
        assert_eq!(p.view().held_item.as_deref(),
            Some("minecraft:bread"));
    }

    #[test]
    fn survival_audit_cont20_suffocation_partial_shapes() {
        // Partial / no-collision shapes from this file's
        // own collision table never suffocate, however
        // solid the registry marks them: the old suffix
        // list missed all of these families.
        for name in [
            "minecraft:anvil", "minecraft:chipped_anvil",
            "minecraft:damaged_anvil", "minecraft:hopper",
            "minecraft:cauldron", "minecraft:water_cauldron",
            "minecraft:composter",
            "minecraft:enchanting_table",
            "minecraft:brewing_stand", "minecraft:grindstone",
            "minecraft:stonecutter", "minecraft:lectern",
            "minecraft:bell", "minecraft:conduit",
            "minecraft:campfire", "minecraft:soul_campfire",
            "minecraft:daylight_detector",
            "minecraft:inverted_daylight_detector",
            "minecraft:powered_repeater",
            "minecraft:unpowered_comparator",
            "minecraft:end_portal_frame",
            "minecraft:sculk_sensor",
            "minecraft:sculk_shrieker", "minecraft:lily_pad",
            "minecraft:player_head", "minecraft:zombie_head",
            "minecraft:wither_skeleton_skull",
            "minecraft:candle", "minecraft:red_candle",
            "minecraft:candle_cake", "minecraft:flower_pot",
            "minecraft:potted_oak_sapling",
            "minecraft:chest", "minecraft:trapped_chest",
            "minecraft:ender_chest", "minecraft:soul_sand",
            "minecraft:mud", "minecraft:farmland",
            "minecraft:grass_path", "minecraft:snow_layer",
            "minecraft:red_carpet", "minecraft:moss_carpet",
            "minecraft:oak_slab", "minecraft:oak_stairs",
            "minecraft:dragon_egg", "minecraft:decorated_pot",
            "minecraft:heavy_core", "minecraft:chorus_flower",
            "minecraft:azalea", "minecraft:bamboo",
            "minecraft:cocoa", "minecraft:sea_pickle",
            "minecraft:end_rod", "minecraft:lightning_rod",
            "minecraft:pointed_dripstone",
            "minecraft:amethyst_cluster", "minecraft:turtle_egg",
            "minecraft:nether_portal", "minecraft:end_portal",
            "minecraft:end_gateway", "minecraft:structure_void",
            "minecraft:short_grass", "minecraft:wheat",
            "minecraft:redstone_wire", "minecraft:item_frame",
            "minecraft:lantern", "minecraft:soul_lantern",
            "minecraft:glass", "minecraft:tinted_glass",
            "minecraft:white_stained_glass",
            "minecraft:oak_leaves", "minecraft:ice",
            "minecraft:barrier", "minecraft:light_block",
            "minecraft:honey_block", "minecraft:cactus",
            "minecraft:cake", "minecraft:bed", "",
            "minecraft:",
        ] {
            assert!(!is_suffocating_block(name),
                "{name} must not suffocate");
        }
        // Full opaque cubes still suffocate, including
        // the converse the old suffix list exempted: a
        // double slab, by name or embedded state, and
        // the full-cube lanterns cont. 9 pinned (the
        // shape table's `_lantern` arm must not shrink
        // them through the derivation).
        for name in [
            "minecraft:stone", "minecraft:bedrock",
            "minecraft:obsidian", "minecraft:glowstone",
            "minecraft:magma_block", "minecraft:slime_block",
            "minecraft:slime", "minecraft:sea_lantern",
            "minecraft:jack_o_lantern",
            "minecraft:lit_pumpkin",
            "minecraft:carved_pumpkin",
            "minecraft:oak_double_slab",
            "minecraft:double_slab",
            "minecraft:oak_slab[type=double]",
            "minecraft:sea_lantern[hanging=false]",
            "minecraft:stone[foo=bar]",
        ] {
            assert!(is_suffocating_block(name),
                "{name} must suffocate");
        }
        assert!(!is_suffocating_block(
            "minecraft:oak_slab[type=bottom]"));
        // Live tick: an eye inside a registry-solid
        // partial block neither takes the suffocation
        // hit nor drains air; an eye inside a double
        // slab (also registry-solid) does both, exactly
        // like stone. FakeWorld's `is_solid` is the
        // registry default, so this is the live AND-gate.
        for name in ["minecraft:anvil", "minecraft:hopper",
                     "minecraft:cauldron",
                     "minecraft:enchanting_table",
                     "minecraft:composter"] {
            let mut world = FakeWorld::default();
            world.set(0, 65, 0, name);
            let mut p = player();
            p.air_ticks = 100;
            let tick = p.tick_survival(
                &world, 2, SurvivalRules::default());
            assert!(!damages(&tick).iter()
                        .any(|(_, c)| *c == "suffocation"),
                "{name} eye suffocated");
            assert_eq!(p.air_ticks, 104,
                "{name} eye drained air instead of refilling");
        }
        for name in ["minecraft:oak_double_slab",
                     "minecraft:sea_lantern",
                     "minecraft:stone"] {
            let mut world = FakeWorld::default();
            world.set(0, 65, 0, name);
            let mut p = player();
            p.air_ticks = 100;
            let tick = p.tick_survival(
                &world, 2, SurvivalRules::default());
            assert!(damages(&tick).contains(
                        &(1.0, "suffocation")),
                "{name} eye must suffocate");
            assert!(p.air_ticks < 100,
                "{name} eye must drain air, got {}",
                p.air_ticks);
        }
    }

    #[test]
    fn survival_audit_cont21_water_carrier_plants() {
        // Kelp / seagrass family carry source water
        // (vendored Velors fluid table): immersion,
        // fall-reset and the landing amount all read
        // them as water, embedded state included.
        for name in [
            "minecraft:water", "minecraft:flowing_water",
            "minecraft:bubble_column", "minecraft:kelp",
            "minecraft:kelp_plant", "minecraft:seagrass",
            "minecraft:tall_seagrass", "kelp", "seagrass",
            "minecraft:kelp[age=25]",
            "minecraft:seagrass[sea_grass_type=double]",
            "minecraft:water[liquid_depth=0]",
        ] {
            assert!(crate::live48::fluid_predicate::bedrock_is_water_block(name),
                "{name} must read as water");
            assert!(is_fall_reset_block(name),
                "{name} must reset a fall");
            assert_eq!(
                fall_damage_amount(10.0, Some(name), 0, false, false),
                0, "fall into {name} must not damage");
            assert!(!crate::live48::fluid_predicate::bedrock_is_lava_block(name));
        }
        // Dry neighbours are not water and do not reset
        // a fall; lava stays its own fluid.
        for name in [
            "minecraft:sugar_cane", "minecraft:lily_pad",
            "minecraft:sea_pickle", "minecraft:dried_kelp_block",
            "minecraft:kelp2", "minecraft:stone", "",
            "minecraft:",
        ] {
            assert!(!crate::live48::fluid_predicate::bedrock_is_water_block(name),
                "{name} must not read as water");
            assert!(!is_fall_reset_block(name),
                "{name} must not reset a fall");
        }
        assert!(crate::live48::fluid_predicate::bedrock_is_lava_block("minecraft:lava[liquid_depth=0]"));
        assert!(is_fall_reset_block("minecraft:flowing_lava"));
        assert_eq!(
            fall_damage_amount(
                10.0, Some("minecraft:stone"), 0, false, false),
            7);
        // Embedded state is not part of the landing
        // identity either: hay keeps its 20% arm.
        assert_eq!(
            fall_damage_amount(
                23.0, Some("minecraft:hay_block[axis=y]"),
                0, false, false),
            4);

        // Live tick: an eye inside kelp/seagrass drains
        // air exactly like plain water (it used to
        // refill, and cont. 20 had just stopped those
        // cells suffocating), registers head-in-water
        // for the turtle-helmet probe, and takes no
        // suffocation hit. A bubble column at the eye
        // still refills (cont. 5 distinction kept).
        for name in ["minecraft:kelp", "minecraft:kelp_plant",
                     "minecraft:seagrass",
                     "minecraft:tall_seagrass"] {
            let mut world = FakeWorld::default();
            world.column(name);
            let mut p = player();
            p.air_ticks = 100;
            let tick = p.tick_survival(
                &world, 2, SurvivalRules::default());
            assert_eq!(p.air_ticks, 99,
                "{name} eye must drain air like water");
            assert!(p.head_was_in_water,
                "{name} eye must register head-in-water");
            assert!(!damages(&tick).iter()
                        .any(|(_, c)| *c == "suffocation"),
                "{name} eye must not suffocate");
        }
        let mut world = FakeWorld::default();
        world.column("minecraft:bubble_column");
        let mut p = player();
        p.air_ticks = 100;
        p.tick_survival(&world, 2, SurvivalRules::default());
        assert_eq!(p.air_ticks, 104,
            "bubble column eye must still refill air");
    }

    #[test]
    fn survival_audit_cont22_stateful_contact_blocks() {
        // NOT RUN by this lane (no cargo); supervisor
        // build + EXBY phone test owed.
        // Doused campfires do not burn, in either
        // spelling; lit / bare / malformed-state ones
        // keep the old amounts, soul included. The
        // Bedrock `extinguished` key wins a conflict.
        for (name, want) in [
            ("minecraft:campfire", Some(1.0)),
            ("minecraft:soul_campfire", Some(2.0)),
            ("minecraft:campfire[extinguished=0]", Some(1.0)),
            ("minecraft:campfire[extinguished=false]",
             Some(1.0)),
            ("minecraft:campfire[lit=true]", Some(1.0)),
            ("minecraft:campfire[extinguished=1]", None),
            ("minecraft:campfire[extinguished=true]", None),
            ("minecraft:soul_campfire[extinguished=1]",
             None),
            ("minecraft:campfire[lit=false]", None),
            ("minecraft:soul_campfire[lit=0]", None),
            ("minecraft:campfire[extinguished=yes]",
             Some(1.0)),
            ("minecraft:campfire[extinguished=1,lit=true]",
             None),
            ("minecraft:campfire[extinguished=0,lit=false]",
             Some(1.0)),
            ("minecraft:campfire2", None),
            ("minecraft:stone", None),
        ] {
            assert_eq!(campfire_contact_amount(name), want,
                       "{name}");
        }
        // Berry thorns from age 1: growth/age 0 is
        // harmless, bare/malformed/negative keeps the
        // mature default, Bedrock `growth` wins.
        for (name, want) in [
            ("minecraft:sweet_berry_bush", true),
            ("minecraft:sweet_berry_bush[growth=0]", false),
            ("minecraft:sweet_berry_bush[age=0]", false),
            ("minecraft:sweet_berry_bush[growth=1]", true),
            ("minecraft:sweet_berry_bush[growth=3]", true),
            ("minecraft:sweet_berry_bush[age=2]", true),
            ("minecraft:sweet_berry_bush[growth=NaN]", true),
            ("minecraft:sweet_berry_bush[growth=-1]", true),
            ("minecraft:sweet_berry_bush[growth=0,age=3]",
             false),
            ("minecraft:sweet_berry_bush[growth=2,age=0]",
             true),
            ("minecraft:sweet_berries", false),
            ("minecraft:stone", false),
        ] {
            assert_eq!(berry_bush_hurts(name), want,
                       "{name}");
        }
        // Live tick, standing on the campfire cell:
        // doused neither damages nor ignites; lit
        // soul still does both at the soul amount.
        for name in ["minecraft:campfire[extinguished=1]",
                     "minecraft:soul_campfire[lit=false]"] {
            let mut world = FakeWorld::default();
            world.set(0, 63, 0, name);
            let mut p = player();
            let tick = p.tick_survival(
                &world, 2, SurvivalRules::default());
            assert!(!damages(&tick).iter().any(
                        |(_, c)| c.contains("campfire")),
                    "{name} must not burn: {:?}", damages(&tick));
        }
        let mut world = FakeWorld::default();
        world.set(0, 63, 0,
                  "minecraft:soul_campfire[extinguished=0]");
        let mut p = player();
        let tick = p.tick_survival(
            &world, 2, SurvivalRules::default());
        assert!(tick.events.iter().any(|e| matches!(e,
            SurvivalEvent::Damage {
                amount: 2.0, cause: "soul_campfire",
                ignite_ticks: 160 })));
        // Live tick, moving through the bush: age 0
        // harmless, age 1 hurts exactly as before.
        for (name, hurts) in [
            ("minecraft:sweet_berry_bush[growth=0]", false),
            ("minecraft:sweet_berry_bush[growth=1]", true),
            ("minecraft:sweet_berry_bush", true),
        ] {
            let mut world = FakeWorld::default();
            world.set(0, 64, 0, name);
            let mut p = player();
            p.last_exhaustion_pos = Some((0.5, 65.0, 0.5));
            let tick = p.tick_survival(
                &world, 2, SurvivalRules::default());
            assert_eq!(damages(&tick).contains(
                           &(1.0, "sweet_berry_bush")),
                       hurts, "{name}");
        }
    }

    #[test]
    fn survival_audit_cont23_climbable_spellings() {
        // NOT RUN by this lane (no cargo); supervisor
        // build + EXBY phone test owed.
        // One climbable set, both spellings: Bedrock
        // berry cave vines and Java/Velors *_plant
        // vines climb, reset falls, pass through and
        // never suffocate -- the three hand copies each
        // knew only one spelling family.
        for name in [
            "minecraft:ladder", "minecraft:vine",
            "minecraft:scaffolding", "minecraft:cave_vines",
            "minecraft:cave_vines_plant",
            "minecraft:cave_vines_body_with_berries",
            "minecraft:cave_vines_head_with_berries",
            "minecraft:twisting_vines",
            "minecraft:twisting_vines_plant",
            "minecraft:weeping_vines",
            "minecraft:weeping_vines_plant",
            "cave_vines_body_with_berries",
            "minecraft:twisting_vines_plant[age=5]",
        ] {
            assert!(is_climbable_block(name),
                "{name} must climb");
            assert!(is_fall_reset_block(name),
                "{name} must reset a fall");
            assert_eq!(
                fall_damage_amount(10.0, Some(name), 0, false, false),
                0, "fall into {name} must not damage");
            assert_eq!(block_collision_boxes(name),
                       Some(Vec::new()),
                       "{name} must have no collision");
            assert!(!is_suffocating_block(name),
                "{name} must not suffocate");
        }
        // Near neighbours stay non-climbable; the other
        // fall-reset arms survive the derivation.
        for name in [
            "minecraft:glow_lichen", "minecraft:hanging_roots",
            "minecraft:sculk_vein", "minecraft:vine2",
            "minecraft:cave_vines_body", "minecraft:stone",
            "", "minecraft:",
        ] {
            assert!(!is_climbable_block(name),
                "{name} must not climb");
        }
        for name in ["minecraft:cobweb", "minecraft:powder_snow",
                     "minecraft:sweet_berry_bush",
                     "minecraft:slime_block"] {
            assert!(is_fall_reset_block(name),
                "{name} fall-reset arm kept");
            assert!(!is_climbable_block(name),
                "{name} is not climbable");
        }
        // Live fall tracking: entering a *_plant cell
        // mid-fall resets the peak exactly like water.
        for name in ["minecraft:twisting_vines_plant",
                     "minecraft:weeping_vines_plant",
                     "minecraft:cave_vines_plant"] {
            let mut world = FakeWorld::default();
            world.column(name);
            let mut p = player();
            p.observe_authoritative_position(
                &world, (0.5, 74.0, 0.5), false);
            p.observe_authoritative_position(
                &world, (0.5, 64.0, 0.5), false);
            assert_eq!(
                p.observe_authoritative_position(
                    &world, (0.5, 63.0, 0.5), true),
                0, "fall into {name} must reset");
        }
        // Live physics: sneaking in berry cave vines
        // holds like a ladder (bh17 ladder pattern);
        // before cont. 23 this free-fell through a
        // full-cube cell.
        for name in ["minecraft:cave_vines_body_with_berries",
                     "minecraft:cave_vines_head_with_berries"] {
            let mut world = FakeWorld::default();
            world.column(name);
            let mut p = player();
            p.state.sneaking = true;
            p.state.velocity = (0.0, -2.0, 0.0);
            p.physics_step(&world, None);
            assert!(p.state.velocity.1 >= 0.0,
                "{name} sneak hold, got {}",
                p.state.velocity.1);
        }
    }

    #[test]
    fn survival_audit_cont24_bubble_column_drag() {
        // NOT RUN by this lane (no cargo); supervisor
        // build + EXBY phone test owed.
        // Pure drag step toward the cap, both
        // directions, surface and in-column, with
        // past-cap clamping and orphan columns inert.
        let drag = |vy, below, surface| {
            bubble_column_drag_vy(vy, below, surface)
        };
        assert_eq!(drag(0.0, "minecraft:soul_sand", false),
                   Some(0.06));
        assert_eq!(drag(0.0, "minecraft:soul_sand", true),
                   Some(0.1));
        assert_eq!(drag(0.69, "minecraft:soul_sand", false),
                   Some(0.7));
        assert_eq!(drag(2.5, "minecraft:soul_sand", true),
                   Some(1.8));
        assert_eq!(drag(0.0, "minecraft:magma_block", false),
                   Some(-0.03));
        assert_eq!(drag(0.0, "minecraft:magma_block", true),
                   Some(-0.03));
        assert_eq!(drag(-0.69, "minecraft:magma_block", false),
                   Some(-0.7));
        assert_eq!(drag(-2.5, "minecraft:magma_block", true),
                   Some(-0.9));
        assert_eq!(drag(0.0, "minecraft:stone", false), None);
        assert_eq!(drag(0.0, "minecraft:water", true), None);
        // Live physics, idle step from rest at y=64:
        // plain water is the baseline; a soul-sand
        // column rises faster, a magma column sinks,
        // the surface exit boosts harder than
        // in-column, and embedded drag_down state
        // wins over the soul-sand base under it.
        let idle_vy = |world: &FakeWorld| {
            let mut p = player();
            p.state.on_ground = false;
            p.state.velocity = (0.0, 0.0, 0.0);
            p.physics_step(world, None);
            p.state.velocity.1
        };
        let mut water = FakeWorld::default();
        for y in 60..=66 {
            water.set(0, y, 0, "minecraft:water");
        }
        let baseline = idle_vy(&water);
        let column = |top: i32, base: &str, cell: &str| {
            let mut world = FakeWorld::default();
            world.set(0, 59, 0, base);
            for y in 60..=top {
                world.set(0, y, 0, cell);
            }
            world
        };
        let soul = idle_vy(&column(
            66, "minecraft:soul_sand", "minecraft:bubble_column"));
        assert!(soul > baseline + 0.03,
            "soul column must rise: {soul} vs water {baseline}");
        let magma = idle_vy(&column(
            66, "minecraft:magma_block",
            "minecraft:bubble_column"));
        assert!(magma < baseline - 0.01,
            "magma column must sink: {magma} vs water {baseline}");
        // Topmost bubble cell is the head cell (65)
        // with air above: surface step, not in-column.
        let surface = idle_vy(&column(
            65, "minecraft:soul_sand", "minecraft:bubble_column"));
        assert!(surface > soul + 0.03,
            "surface boost: {surface} vs in-column {soul}");
        let state_down = idle_vy(&column(
            66, "minecraft:soul_sand",
            "minecraft:bubble_column[drag_down=1]"));
        assert!(state_down < baseline - 0.01,
            "drag_down state wins over base: {state_down} \
             vs water {baseline}");
        // Orphan column over stone: plain water.
        let orphan = idle_vy(&column(
            66, "minecraft:stone", "minecraft:bubble_column"));
        assert!((orphan - baseline).abs() < 1e-6,
            "orphan column inert: {orphan} vs water {baseline}");
    }

    #[test]
    fn fall_peak_y_damage() {
        let world = FakeWorld::default();
        for (fall, want) in [(3.0, 0), (4.0, 1), (10.0, 7), (23.0, 20)] {
            let mut p = player();
            p.observe_authoritative_position(&world, (0.5, 64.0, 0.5), true);
            p.observe_authoritative_position(&world, (0.5, 64.0, 0.5), false);
            p.observe_authoritative_position(
                &world, (0.5, 64.0 - fall / 2.0, 0.5), false);
            let queued = p.observe_authoritative_position(
                &world, (0.5, 64.0 - fall, 0.5), true);
            assert_eq!(queued, want, "fall {fall}");
            assert_eq!(p.last_fall_damage, want);
            assert!(!p.fall_airborne);
        }
        // Predicted samples (track_peak=false) must not invent
        // fall height: a teleport-resync velocity jump made
        // prediction rise 0.42 above the teleport destination
        // and exact 10/4/3-block falls dealt +1 damage.
        for (fall, want) in [(3.0, 0), (4.0, 1), (10.0, 7)] {
            let mut p = player();
            p.observe_authoritative_position(
                &world, (0.5, 64.0, 0.5), false);
            p.observe_position(
                &world, (0.5, 64.42, 0.5), false, false);
            let queued = p.observe_authoritative_position(
                &world, (0.5, 64.0 - fall, 0.5), true);
            assert_eq!(queued, want, "predicted-peak fall {fall}");
        }
        // Landing modifiers.
        assert_eq!(fall_damage_amount(23.0, Some("minecraft:hay_block"), 0, false, false), 4);
        assert_eq!(fall_damage_amount(23.0, Some("minecraft:water"), 0, false, false), 0);
        assert_eq!(fall_damage_amount(23.0, Some("minecraft:slime_block"), 0, false, true), 0);
        assert_eq!(fall_damage_amount(10.0, Some("minecraft:stone"), 2, false, false), 5);
        assert_eq!(fall_damage_amount(50.0, Some("minecraft:stone"), 0, true, false), 0);
        // Water contact resets the peak mid-fall.
        let mut world = FakeWorld::default();
        world.column("minecraft:water");
        let mut p = player();
        p.observe_authoritative_position(&world, (0.5, 74.0, 0.5), false);
        // Entering water at y=64 resets the 10-block fall so far.
        p.observe_authoritative_position(&world, (0.5, 64.0, 0.5), false);
        assert_eq!(
            p.observe_authoritative_position(&world, (0.5, 63.0, 0.5), true),
            0);
    }

    #[test]
    fn corrupt_support_extreme_cannot_name_landing_block() {
        // Regression: the support proximity check subtracted
        // i32 coordinates, so a direct/restored supporting
        // block at i32::MAX overflowed against feet x = -1
        // (panic in debug; in release the wrap made abs()
        // negative and the far-edge hay block named the
        // landing surface, cutting a stone landing's damage).
        use velors_core::position::BlockPos as HBlockPos;
        assert!(!support_near(
            HBlockPos::new(i32::MAX, 63, 0), (-1, 64, 0)));
        assert!(!support_near(
            HBlockPos::new(i32::MIN, 63, 0), (1, 64, 0)));
        assert!(support_near(
            HBlockPos::new(0, 62, 0), (-1, 64, 0)));
        assert!(!support_near(
            HBlockPos::new(0, 61, 0), (-1, 64, 0)));
        assert!(!support_near(
            HBlockPos::new(0, 65, 0), (-1, 64, 0)));

        let mut world = FakeWorld::default();
        world.set(-1, 63, 0, "minecraft:stone");
        world.set(i32::MAX, 63, 0, "minecraft:hay_block");
        let mut p = player();
        p.ground.supporting_block =
            Some(HBlockPos::new(i32::MAX, 63, 0));
        p.observe_authoritative_position(
            &world, (-0.5, 74.0, 0.5), false);
        // 10-block fall onto the stone under the feet: 7,
        // not the hay-reduced amount from the world edge.
        assert_eq!(p.observe_authoritative_position(
            &world, (-0.5, 64.0, 0.5), true), 7);

        // Positive control: a genuinely adjacent support
        // still names the landing surface (hay reduction).
        let mut world = FakeWorld::default();
        world.set(-1, 63, 0, "minecraft:stone");
        world.set(0, 63, 0, "minecraft:hay_block");
        let mut p = player();
        p.ground.supporting_block =
            Some(HBlockPos::new(0, 63, 0));
        p.observe_authoritative_position(
            &world, (-0.5, 74.0, 0.5), false);
        let hay = fall_damage_amount(
            10.0, Some("minecraft:hay_block"), 0, false, false);
        assert!(hay < 7, "hay {hay}");
        assert_eq!(p.observe_authoritative_position(
            &world, (-0.5, 64.0, 0.5), true), hay);
    }

    #[test]
    fn physics_step_idle_fall_queues_damage() {
        // Regression: idle physics (no auth input) landing must
        // queue fall damage, and the near-surface landing step
        // must not silently reset it.
        let mut world = FakeWorld::default();
        for x in -2..=2 {
            for z in -2..=2 {
                world.set(x, 63, z, "minecraft:stone");
            }
        }
        let mut p = player();
        p.state.position = (0.5, 74.0, 0.5);
        p.state.on_ground = false;
        p.observe_authoritative_position(&world, (0.5, 74.0, 0.5), false);
        for _ in 0..100 {
            p.physics_step(&world, None);
            if p.state.on_ground {
                break;
            }
        }
        assert!(p.state.on_ground, "landed at {:?}", p.state.position);
        // 10-block fall onto stone at y=64: 7 damage.
        assert_eq!(p.last_fall_damage, 7);
        // tick_survival drains the queue as a fall event.
        let tick = p.tick_survival(&world, 2, SurvivalRules::default());
        assert!(damages(&tick).contains(&(7.0, "fall")));
        assert_eq!(p.last_fall_damage, 0);
    }

    #[test]
    fn drowning_air_and_respiration() {
        let mut world = FakeWorld::default();
        world.column("minecraft:water");
        let mut p = player();
        p.state.position = (0.5, 63.5, 0.5);
        p.state.on_ground = false;
        p.air_ticks = -19;
        let tick = p.tick_survival(&world, 2, SurvivalRules::default());
        assert!(damages(&tick).contains(&(2.0, "drown")));
        assert_eq!(p.air_ticks, 0);
        // Refill +4/tick out of water.
        let air = FakeWorld::default();
        p.state.position = (0.5, 64.0, 0.5);
        p.state.on_ground = true;
        p.tick_survival(&air, 2, SurvivalRules::default());
        assert_eq!(p.air_ticks, 4);
        // Respiration III drains at 1/4 rate.
        let helmet = ItemStack::new("minecraft:diamond_helmet", 1, 0);
        p.inv.enchantments.insert(
            helmet.stack_id, vec![("respiration".into(), 3)]);
        p.inv.armor[0] = Some(helmet);
        p.state.position = (0.5, 63.5, 0.5);
        p.state.on_ground = false;
        p.air_ticks = MAX_AIR_TICKS;
        for _ in 0..4 {
            p.tick_survival(&world, 2, SurvivalRules::default());
        }
        assert_eq!(p.air_ticks, MAX_AIR_TICKS - 1);
        // Water Breathing refills instead of draining.
        p.apply_effect("water_breathing", 0, 200);
        p.air_ticks = 100;
        p.tick_survival(&world, 2, SurvivalRules::default());
        assert_eq!(p.air_ticks, 104);
    }

    #[test]
    fn air_metadata_matches_model_not_400() {
        // Bubble mismatch regression: model, gameplay cap and
        // AIR/MAX_AIR metadata are one 300-tick (15 s) scale.
        // The packets.rs 400/400 hardcode must come down to
        // this pair, never the model up to 400.
        assert_eq!(MAX_AIR_TICKS, 300);
        assert_eq!(AIR_METADATA_MAX_TICKS, 300);
        let mut p = player();
        assert_eq!(p.air_metadata(), (300, 300));
        p.air_ticks = 150;
        assert_eq!(p.air_metadata(), (150, 300));
        p.air_ticks = 0;
        assert_eq!(p.air_metadata(), (0, 300));
        // Drown cadence stays negative on the wire (empty
        // bubbles while drowning), corrupt values clamp to
        // the live model range instead of reaching it raw.
        assert_eq!(air_metadata_ticks(-20), -20);
        assert_eq!(air_metadata_ticks(i32::MAX), 300);
        assert_eq!(air_metadata_ticks(i32::MIN), -20);
    }

    #[test]
    fn air_tick_plan_adoption_edges() {
        // Survival adoption audit: `tick_survival` air branch is
        // gameplay's `air_tick_plan`, inline copy deleted. These
        // are the edges the drowning test above does not cover.
        let mut world = FakeWorld::default();
        world.column("minecraft:water");
        // Drowning rule off: air clamps at 0, never negative,
        // and no drown event even past the -20 cadence point.
        let rules = SurvivalRules {
            drowning_damage: false,
            ..SurvivalRules::default()
        };
        let mut p = player();
        p.state.position = (0.5, 63.5, 0.5);
        p.state.on_ground = false;
        p.air_ticks = -19;
        let tick = p.tick_survival(&world, 2, rules);
        assert!(!damages(&tick).iter().any(|(_, c)| *c == "drown"));
        assert_eq!(p.air_ticks, 0);
        p.air_ticks = 0;
        let tick = p.tick_survival(&world, 2, rules);
        assert!(!damages(&tick).iter().any(|(_, c)| *c == "drown"));
        assert_eq!(p.air_ticks, 0);
        // Corrupt non-finite debt restarts the drain instead of
        // freezing air forever (old inline loop: NaN >= 1.0 was
        // false, so air never drained again).
        let mut p = player();
        p.state.position = (0.5, 63.5, 0.5);
        p.state.on_ground = false;
        p.air_ticks = MAX_AIR_TICKS;
        p.air_debt = f32::NAN;
        p.tick_survival(&world, 2, SurvivalRules::default());
        assert_eq!(p.air_ticks, MAX_AIR_TICKS - 1);
        assert!(p.air_debt.is_finite());
        // Suffocating head at the drown cadence point: the
        // suffocation hit lands, air resets to 0, but no drown
        // event (drown is water/lava only) -- plan reports
        // suffocating, caller cadence owns the hit.
        let mut world = FakeWorld::default();
        world.set(0, 65, 0, "minecraft:stone");
        let mut p = player();
        p.air_ticks = -19;
        let tick = p.tick_survival(&world, 2, SurvivalRules::default());
        assert!(damages(&tick).contains(&(1.0, "suffocation")));
        assert!(!damages(&tick).iter().any(|(_, c)| *c == "drown"));
        assert_eq!(p.air_ticks, 0);
    }

    #[test]
    fn suffocation_void_and_contact() {
        // Head inside stone: 1 damage on the 10-tick cadence.
        let mut world = FakeWorld::default();
        world.set(0, 65, 0, "minecraft:stone");
        let mut p = player();
        let tick = p.tick_survival(&world, 2, SurvivalRules::default());
        assert!(damages(&tick).contains(&(1.0, "suffocation")));
        let tick = p.tick_survival(&world, 2, SurvivalRules::default());
        assert!(!damages(&tick).iter().any(|(_, c)| *c == "suffocation"));
        // Water Breathing prevents suffocation in Bedrock.
        let mut p = player();
        p.apply_effect("water_breathing", 0, 200);
        let tick = p.tick_survival(&world, 2, SurvivalRules::default());
        assert!(!damages(&tick).iter().any(|(_, c)| *c == "suffocation"));

        // Void below the end floor.
        let mut p = player();
        p.dimension = 2;
        p.state.position = (0.5, -65.0, 0.5);
        p.state.on_ground = false;
        let tick = p.tick_survival(
            &FakeWorld::default(), 2, SurvivalRules::default());
        assert!(damages(&tick).contains(&(4.0, "void")));

        // Lava 4 + ignite 300; magma 1 unless sneaking; campfire
        // 1 / soul 2; cactus 1.
        let mut world = FakeWorld::default();
        world.column("minecraft:lava");
        let mut p = player();
        let tick = p.tick_survival(&world, 2, SurvivalRules::default());
        assert!(tick.events.iter().any(|e| matches!(e,
            SurvivalEvent::Damage { amount: 4.0, cause: "lava",
                ignite_ticks: 300 })));

        let mut world = FakeWorld::default();
        world.set(0, 63, 0, "minecraft:magma_block");
        let mut p = player();
        let tick = p.tick_survival(&world, 2, SurvivalRules::default());
        assert!(damages(&tick).contains(&(1.0, "magma")));
        let mut p = player();
        p.state.sneaking = true;
        let tick = p.tick_survival(&world, 2, SurvivalRules::default());
        assert!(!damages(&tick).iter().any(|(_, c)| *c == "magma"));

        let mut world = FakeWorld::default();
        world.set(0, 63, 0, "minecraft:soul_campfire");
        let mut p = player();
        let tick = p.tick_survival(&world, 2, SurvivalRules::default());
        assert!(damages(&tick).contains(&(2.0, "soul_campfire")));

        let mut world = FakeWorld::default();
        world.set(1, 64, 0, "minecraft:cactus");
        let mut p = player();
        p.state.position = (0.85, 64.0, 0.5);
        let tick = p.tick_survival(&world, 2, SurvivalRules::default());
        assert!(damages(&tick).contains(&(1.0, "cactus")));
    }

    #[test]
    fn freeze_after_140_ticks_leather_boots_immune() {
        let mut world = FakeWorld::default();
        world.column("minecraft:powder_snow");
        let mut p = player();
        let mut froze = false;
        for _ in 0..145 {
            let tick = p.tick_survival(&world, 2, SurvivalRules::default());
            froze |= damages(&tick).contains(&(1.0, "freeze"));
        }
        assert!(froze);
        let mut p = player();
        p.inv.armor[3] =
            Some(ItemStack::new("minecraft:leather_boots", 1, 0));
        for _ in 0..145 {
            p.tick_survival(&world, 2, SurvivalRules::default());
        }
        assert_eq!(p.freeze_ticks, 0);
    }

    #[test]
    fn survival_pose_eye_body_freeze_cap_and_corrupt_state() {
        // Crawling under stone: eye/body are 0.4/0.6, so the
        // cell above the body neither suffocates nor drains
        // air (standing 1.62 eye probe falsely did both).
        let mut world = FakeWorld::default();
        world.set(0, 65, 0, "minecraft:stone");
        let mut p = player();
        p.crawling = true;
        p.air_ticks = 100;
        let tick = p.tick_survival(&world, 2, SurvivalRules::default());
        assert!(!damages(&tick).iter().any(|(_, c)| *c == "suffocation"));
        assert_eq!(p.air_ticks, 104);
        // Standing in the same spot still suffocates.
        let mut p = player();
        let tick = p.tick_survival(&world, 2, SurvivalRules::default());
        assert!(damages(&tick).contains(&(1.0, "suffocation")));
        // Fire in the cell above a crawling body is not contact.
        let mut world = FakeWorld::default();
        world.set(0, 65, 0, "minecraft:fire");
        let mut p = player();
        p.crawling = true;
        let tick = p.tick_survival(&world, 2, SurvivalRules::default());
        assert!(!damages(&tick).iter().any(|(_, c)| *c == "in_fire"));
        // Freeze caps at the 140 fully-frozen threshold, and a
        // restored over-cap value thaws from the cap, not 300.
        let mut world = FakeWorld::default();
        world.column("minecraft:powder_snow");
        let mut p = player();
        for _ in 0..300 {
            p.tick_survival(&world, 2, SurvivalRules::default());
        }
        assert_eq!(p.freeze_ticks, FREEZE_DAMAGE_TICKS);
        p.freeze_ticks = 300;
        p.tick_survival(&FakeWorld::default(), 2,
                        SurvivalRules::default());
        assert_eq!(p.freeze_ticks, FREEZE_DAMAGE_TICKS - 2);
        // Non-finite position: no contact/hunger poisoning,
        // fall tracking reset instead of a sticky NaN peak.
        let mut p = player();
        p.state.position = (f32::NAN, 64.0, 0.5);
        p.fall_peak_y = Some(100.0);
        p.fall_airborne = true;
        let tick = p.tick_survival(&world, 2, SurvivalRules::default());
        assert!(tick.events.is_empty());
        assert_eq!(p.fall_peak_y, None);
        assert!(p.state.exhaustion.is_finite());
        assert_eq!(
            p.observe_authoritative_position(
                &world, (0.5, f32::INFINITY, 0.5), false),
            0);
        assert_eq!(p.fall_peak_y, None);
        // Amplifier clamp: no overflow in instant arms or
        // effect_level, even from restored state.
        let mut p = player();
        p.state.health = 1.0;
        assert!(matches!(
            p.apply_effect("instant_health", i32::MAX, 1),
            EffectOutcome::InstantHeal(_)));
        assert_eq!(p.state.health, p.max_health());
        p.effects.insert("speed".into(), (i32::MAX, 100));
        assert_eq!(p.effect_level("speed"), 256);
        assert_eq!(death_xp_drop(i32::MAX, false), 100);
    }

    #[test]
    fn hurt_frames_excess_only() {
        let mut p = player();
        assert_eq!(p.hurt_frame_filter(5.0, "zombie"), 5.0);
        assert_eq!(p.hurt_frame_filter(3.0, "zombie"), 0.0);
        assert_eq!(p.hurt_frame_filter(8.0, "player"), 3.0);
        // Void/starve bypass and do not open a window.
        assert_eq!(p.hurt_frame_filter(4.0, "void"), 4.0);
        assert_eq!(p.hurt_frame_filter(1.0, "starve"), 1.0);
        for _ in 0..HURT_INVULN_TICKS {
            p.tick_survival(
                &FakeWorld::default(), 2, SurvivalRules::default());
        }
        assert_eq!(p.hurt_frame_filter(2.0, "zombie"), 2.0);
    }

    #[test]
    fn exhaustion_rates_and_starve_difficulty() {
        let world = FakeWorld::default();
        let mut p = player();
        p.state.sprinting = true;
        p.state.hunger = 20.0;
        p.state.saturation = 5.0;
        p.state.exhaustion = 0.0;
        // Sprint 10 m in 1 m steps: 0.1/m = 1.0 exhaustion.
        for i in 0..=10 {
            p.state.position = (0.5 + i as f32, 64.0, 0.5);
            p.tick_survival(&world, 2, SurvivalRules::default());
        }
        assert!((p.state.exhaustion - 1.0).abs() < 1e-4,
            "exhaustion {}", p.state.exhaustion);
        // Jump costs.
        let mut p = player();
        p.note_jump(false);
        p.note_jump(true);
        p.note_attack_landed();
        p.note_block_broken("minecraft:stone");
        assert!((p.state.exhaustion - 0.355).abs() < 1e-4);
        // Sprint gate at hunger 6.
        p.state.hunger = 6.0;
        p.state.sprinting = true;
        assert!(!p.can_sprint());
        p.tick_survival(&world, 2, SurvivalRules::default());
        assert!(!p.state.sprinting);

        // Starvation floors: easy 10, normal 1, hard kills.
        for (difficulty, health, want) in
            [(1, 11.0, true), (1, 10.0, false), (2, 2.0, true),
             (2, 1.0, false), (3, 1.0, true)]
        {
            let mut p = player();
            p.state.hunger = 0.0;
            p.state.saturation = 0.0;
            p.state.health = health;
            let mut starved = false;
            for _ in 0..80 {
                let tick = p.tick_survival(
                    &world, difficulty, SurvivalRules::default());
                starved |= damages(&tick).contains(&(1.0, "starve"));
            }
            assert_eq!(starved, want, "difficulty {difficulty} hp {health}");
        }
        // Adventure drains like survival; peaceful refills.
        let mut p = player();
        p.state.gamemode = 2;
        p.state.exhaustion = 4.0;
        p.state.saturation = 0.0;
        p.state.hunger = 10.0;
        p.tick_survival(&world, 2, SurvivalRules::default());
        assert_eq!(p.state.hunger, 9.0);
        let mut p = player();
        p.state.hunger = 5.0;
        p.state.health = 10.0;
        for _ in 0..10 {
            p.tick_survival(&world, 0, SurvivalRules::default());
        }
        assert_eq!(p.state.hunger, 6.0);
        assert_eq!(p.state.health, 11.0);
    }

    #[test]
    fn combat_exhaustion_caller_surface() {
        // Attacker side: only a finite dealt > 0 charges 0.1;
        // miss / shield-block / i-frame outcomes deal 0.
        let mut p = player();
        p.state.exhaustion = 0.0;
        for dealt in [0.0, -1.0, f64::NAN, f64::INFINITY] {
            assert!(!p.note_attack_landed_amount(dealt));
        }
        assert_eq!(p.state.exhaustion, 0.0);
        assert!(p.note_attack_landed_amount(3.0));
        assert!((p.state.exhaustion - EXHAUSTION_ATTACK).abs()
            < 1e-6);
        // Unconditional form still charges a known landed hit.
        p.note_attack_landed();
        assert!((p.state.exhaustion
            - 2.0 * EXHAUSTION_ATTACK).abs() < 1e-6);
        // Spectator / dead / unspawned attackers charge none;
        // creative attacks but drains no hunger.
        for mode in [3, 1] {
            let mut p = player();
            p.state.gamemode = mode;
            p.state.exhaustion = 0.0;
            assert!(!p.note_attack_landed_amount(3.0));
            assert_eq!(p.state.exhaustion, 0.0);
        }
        let mut p = player();
        p.state.exhaustion = 0.0;
        p.dead = true;
        assert!(!p.note_attack_landed_amount(3.0));
        p.dead = false;
        p.spawned = false;
        assert!(!p.note_attack_landed_amount(3.0));
        assert_eq!(p.state.exhaustion, 0.0);
        // At the 40 cap the charge applies but does not rise.
        let mut p = player();
        p.state.exhaustion = 40.0;
        assert!(!p.note_attack_landed_amount(3.0));
        assert_eq!(p.state.exhaustion, 40.0);

        // Victim side: armor-reducible causes charge 0.1 on
        // dealt > 0 (pre-absorption); bypass causes and
        // zero-dealt outcomes charge none.
        let mut p = player();
        p.state.exhaustion = 0.0;
        assert!(p.note_damage_taken_amount("zombie", 2.0));
        assert!((p.state.exhaustion - EXHAUSTION_TAKE_DAMAGE)
            .abs() < 1e-6);
        for cause in ["fall", "drown", "magic", "void", "starve"] {
            assert!(!p.note_damage_taken_amount(cause, 2.0),
                "{cause}");
        }
        for dealt in [0.0, -1.0, f64::NAN, f64::INFINITY] {
            assert!(!p.note_damage_taken_amount("zombie", dealt));
        }
        assert!((p.state.exhaustion - EXHAUSTION_TAKE_DAMAGE)
            .abs() < 1e-6);
        p.note_damage_taken("player");
        assert!((p.state.exhaustion
            - 2.0 * EXHAUSTION_TAKE_DAMAGE).abs() < 1e-6);
        // Creative cannot take the cause; corpse and
        // unspawned victims charge none.
        let mut p = player();
        p.state.gamemode = 1;
        p.state.exhaustion = 0.0;
        assert!(!p.note_damage_taken_amount("zombie", 2.0));
        p.state.gamemode = 0;
        p.dead = true;
        assert!(!p.note_damage_taken_amount("zombie", 2.0));
        p.dead = false;
        p.spawned = false;
        assert!(!p.note_damage_taken_amount("zombie", 2.0));
        assert_eq!(p.state.exhaustion, 0.0);

        // Sleeping: the hit wakes the victim, so damage
        // charges in bed; attacking from bed still refuses.
        let mut p = player();
        p.begin_sleep((0, 64, 0));
        p.state.exhaustion = 0.0;
        assert!(!p.note_attack_landed_amount(3.0));
        assert!(p.note_damage_taken_amount("zombie", 2.0));
        assert!((p.state.exhaustion - EXHAUSTION_TAKE_DAMAGE)
            .abs() < 1e-6);
    }

    #[test]
    fn hunger_saturation_exhaustion_vanilla_gaps() {
        let world = FakeWorld::default();
        // Saturation effect applies every tick (+1 hunger,
        // +2 saturation at level I), not every 20 ticks.
        let mut p = player();
        p.state.hunger = 10.0;
        p.state.saturation = 0.0;
        p.apply_effect("saturation", 0, 100);
        for _ in 0..3 {
            p.tick_survival(&world, 2, SurvivalRules::default());
        }
        assert_eq!(p.state.hunger, 13.0);
        assert_eq!(p.state.saturation, 6.0);
        // Bedrock peaceful: any food at full hunger.
        p.state.hunger = 20.0;
        assert!(!p.can_eat_difficulty(false, 2));
        assert!(p.can_eat_difficulty(false, 0));
        // Invariants: saturation never above hunger, hunger
        // capped at 20, however state was set.
        let mut p = player();
        p.state.hunger = 25.0;
        p.state.saturation = 30.0;
        p.state.exhaustion = 0.0;
        p.tick_survival(&world, 2, SurvivalRules::default());
        assert_eq!(p.state.hunger, 20.0);
        assert_eq!(p.state.saturation, 20.0);
        p.state.hunger = 10.0;
        p.state.saturation = 15.0;
        p.tick_survival(&world, 2, SurvivalRules::default());
        assert_eq!(p.state.saturation, 10.0);
        p.state.saturation = 2.0;
        assert_eq!(p.eat_food(-5, -3.0), (5.0, 0.0));
        // Hunger disabled: pending exhaustion is cleared, so
        // re-enabling does not mass-drain 10 points at once.
        let mut p = player();
        p.state.hunger = 10.0;
        p.state.saturation = 0.0;
        p.state.exhaustion = 40.0;
        let off = SurvivalRules {
            hunger_enabled: false,
            ..SurvivalRules::default()
        };
        p.tick_survival(&world, 2, off);
        assert_eq!(p.state.hunger, 10.0);
        assert_eq!(p.state.exhaustion, 0.0);
        p.tick_survival(&world, 2, SurvivalRules::default());
        assert_eq!(p.state.hunger, 10.0);
        // Swimming straight up costs 0.01/m (3D distance);
        // riding through water costs nothing.
        let mut water = FakeWorld::default();
        water.column("minecraft:water");
        let mut p = player();
        p.state.hunger = 20.0;
        p.state.saturation = 5.0;
        p.state.exhaustion = 0.0;
        p.state.position = (0.5, 64.0, 0.5);
        p.tick_survival(&water, 2, SurvivalRules::default());
        p.state.position = (0.5, 65.0, 0.5);
        p.tick_survival(&water, 2, SurvivalRules::default());
        assert!((p.state.exhaustion - 0.01).abs() < 1e-5,
            "vertical swim exhaustion {}", p.state.exhaustion);
        p.riding = Some(7);
        p.state.position = (0.5, 66.0, 0.5);
        p.tick_survival(&water, 2, SurvivalRules::default());
        assert!((p.state.exhaustion - 0.01).abs() < 1e-5,
            "riding exhaustion {}", p.state.exhaustion);
    }

    #[test]
    fn effects_merge_hidden_and_clear() {
        let mut p = player();
        assert_eq!(p.apply_effect("speed", 1, 100), EffectOutcome::Applied);
        // Weaker but longer goes hidden, stronger kept.
        assert_eq!(
            p.apply_effect("speed", 0, 500), EffectOutcome::StoredHidden);
        assert_eq!(p.effect_level("speed"), 2);
        // Expiry promotes the hidden effect.
        p.effects.insert("speed".into(), (1, 1));
        let tick = p.tick_survival(
            &FakeWorld::default(), 2, SurvivalRules::default());
        assert!(tick.events.iter().any(|e| matches!(e,
            SurvivalEvent::EffectExpired { name, promoted: Some((0, _)) }
                if name == "speed")));
        assert_eq!(p.effect_level("speed"), 1);
        // Equal amplifier extends only when longer.
        assert_eq!(p.apply_effect("speed", 0, 10),
            EffectOutcome::KeptExisting);
        assert_eq!(p.apply_effect("speed", 0, 999),
            EffectOutcome::Extended);
        // Instant health/damage, health-boost clamp on clear.
        p.state.health = 10.0;
        assert_eq!(p.apply_effect("instant_health", 0, 1),
            EffectOutcome::InstantHeal(4.0));
        assert_eq!(p.apply_effect("instant_damage", 1, 1),
            EffectOutcome::InstantDamage(12.0));
        p.apply_effect("health_boost", 0, 200);
        p.state.health = 24.0;
        let cleared = p.clear_effects();
        assert!(cleared.contains(&"health_boost".to_string()));
        assert_eq!(p.state.health, 20.0);
        assert_eq!(p.absorption, 0.0);
    }

    #[test]
    fn hidden_effects_tick_down_and_infinite_duration() {
        let world = FakeWorld::default();
        // Hidden duration decays with the active effect and
        // promotes with what is left, not the full grant.
        let mut p = player();
        p.apply_effect("speed", 1, 100);
        p.apply_effect("speed", 0, 500);
        for _ in 0..10 {
            p.tick_survival(&world, 2, SurvivalRules::default());
        }
        assert_eq!(p.effects.get("speed"), Some(&(1, 90)));
        assert_eq!(p.hidden_effects.get("speed"), Some(&(0, 490)));
        p.effects.insert("speed".into(), (1, 1));
        let tick = p.tick_survival(&world, 2, SurvivalRules::default());
        assert!(tick.events.iter().any(|e| matches!(e,
            SurvivalEvent::EffectExpired {
                promoted: Some((0, 489)), .. })));
        assert_eq!(p.effects.get("speed"), Some(&(0, 489)));
        // A hidden effect that runs out behind a longer active
        // one is dropped, never promoted (direct insert: the
        // merge only stores weaker-but-longer, so this state
        // arrives via restore or an active extension).
        let mut p = player();
        p.effects.insert("speed".into(), (1, 100));
        p.hidden_effects.insert("speed".into(), (0, 5));
        for _ in 0..10 {
            p.tick_survival(&world, 2, SurvivalRules::default());
        }
        assert!(!p.hidden_effects.contains_key("speed"));
        // Infinite (-1): applies, never expires, finite equal
        // amplifier cannot shorten it, a stronger finite effect
        // hides it and it promotes back still infinite.
        let mut p = player();
        assert_eq!(p.apply_effect("speed", 0, -1),
            EffectOutcome::Applied);
        assert_eq!(p.apply_effect("speed", 0, 100),
            EffectOutcome::KeptExisting);
        p.tick_survival(&world, 2, SurvivalRules::default());
        assert_eq!(p.effects.get("speed"), Some(&(0, -1)));
        assert_eq!(p.apply_effect("speed", 1, 50),
            EffectOutcome::ReplacedStronger);
        assert_eq!(p.hidden_effects.get("speed"), Some(&(0, -1)));
        p.effects.insert("speed".into(), (1, 1));
        p.tick_survival(&world, 2, SurvivalRules::default());
        assert_eq!(p.effects.get("speed"), Some(&(0, -1)));
        assert_eq!(p.apply_effect("speed", 0, 0),
            EffectOutcome::Removed);
        assert!(!p.has_effect("speed"));
        // Stronger-but-longer replacement keeps the hidden
        // effect; weaker-but-longer cannot evict a stronger
        // hidden effect.
        let mut p = player();
        p.apply_effect("speed", 1, 100);
        p.apply_effect("speed", 0, 500);
        p.apply_effect("speed", 2, 200);
        assert_eq!(p.hidden_effects.get("speed"), Some(&(0, 500)));
        let mut p = player();
        p.apply_effect("speed", 2, 100);
        p.apply_effect("speed", 1, 500);
        assert_eq!(p.apply_effect("speed", 0, 600),
            EffectOutcome::KeptExisting);
        assert_eq!(p.hidden_effects.get("speed"), Some(&(1, 500)));
        // Restored duration 0 expires (promoting hidden) instead
        // of applying forever.
        let mut p = player();
        p.effects.insert("speed".into(), (1, 0));
        p.hidden_effects.insert("speed".into(), (0, 50));
        let tick = p.tick_survival(&world, 2, SurvivalRules::default());
        assert!(tick.events.iter().any(|e| matches!(e,
            SurvivalEvent::EffectExpired {
                promoted: Some((0, 49)), .. })));
    }

    #[test]
    fn periodic_effect_cadence_keys_off_duration() {
        let world = FakeWorld::default();
        // Regeneration I, 100t: heals when remaining duration
        // hits the 50t interval multiples (100, then 50), not
        // on a global tick phase.
        let mut p = player();
        p.state.health = 10.0;
        p.state.hunger = 0.0;
        p.state.saturation = 0.0;
        p.apply_effect("regeneration", 0, 100);
        p.tick_survival(&world, 2, SurvivalRules::default());
        assert_eq!(p.state.health, 11.0);
        p.tick_survival(&world, 2, SurvivalRules::default());
        assert_eq!(p.state.health, 11.0);
        // Poison I, 25t: one hit on the first tick, none after.
        let mut p = player();
        p.apply_effect("poison", 0, 25);
        p.tick_survival(&world, 2, SurvivalRules::default());
        assert_eq!(p.state.health, 19.0);
        p.tick_survival(&world, 2, SurvivalRules::default());
        assert_eq!(p.state.health, 19.0);
    }

    #[test]
    fn contact_aabb_columns_freeze_gates_and_grant_merge() {
        // Half in lava at a pool edge: feet column is air, the
        // overlapped neighbour column is lava.
        let mut world = FakeWorld::default();
        world.set(1, 64, 0, "minecraft:lava");
        let mut p = player();
        p.state.position = (0.85, 64.0, 0.5);
        let tick = p.tick_survival(&world, 2, SurvivalRules::default());
        assert!(damages(&tick).contains(&(4.0, "lava")));
        // Straddling a soul campfire / magma below the edge.
        let mut world = FakeWorld::default();
        world.set(1, 63, 0, "minecraft:soul_campfire");
        let mut p = player();
        p.state.position = (0.85, 64.0, 0.5);
        let tick = p.tick_survival(&world, 2, SurvivalRules::default());
        assert!(damages(&tick).contains(&(2.0, "soul_campfire")));
        let mut world = FakeWorld::default();
        world.set(1, 63, 0, "minecraft:magma_block");
        let mut p = player();
        p.state.position = (0.85, 64.0, 0.5);
        let tick = p.tick_survival(&world, 2, SurvivalRules::default());
        assert!(damages(&tick).contains(&(1.0, "magma")));
        // Cactus in the head cell at a fractional Y.
        let mut world = FakeWorld::default();
        world.set(1, 66, 0, "minecraft:cactus");
        let mut p = player();
        p.state.position = (0.85, 64.9, 0.5);
        let tick = p.tick_survival(&world, 2, SurvivalRules::default());
        assert!(damages(&tick).contains(&(1.0, "cactus")));
        // Falling vertically through a berry bush hurts.
        let mut world = FakeWorld::default();
        world.set(0, 64, 0, "minecraft:sweet_berry_bush");
        let mut p = player();
        p.last_exhaustion_pos = Some((0.5, 65.0, 0.5));
        let tick = p.tick_survival(&world, 2, SurvivalRules::default());
        assert!(damages(&tick)
            .contains(&(1.0, "sweet_berry_bush")));
        // Freeze: any leather piece prevents it; being on fire
        // thaws instead of accumulating.
        let mut world = FakeWorld::default();
        world.column("minecraft:powder_snow");
        let mut p = player();
        p.inv.armor[1] =
            Some(ItemStack::new("minecraft:leather_chestplate", 1, 0));
        p.freeze_ticks = 100;
        p.tick_survival(&world, 2, SurvivalRules::default());
        assert_eq!(p.freeze_ticks, 98);
        let mut p = player();
        p.fire_ticks = 100;
        p.freeze_ticks = 100;
        p.tick_survival(&world, 2, SurvivalRules::default());
        assert_eq!(p.freeze_ticks, 98);
        // Turtle helmet behind a stronger but shorter effect:
        // grant goes hidden, no grant event overwrites it.
        let mut world = FakeWorld::default();
        world.column("minecraft:water");
        let mut p = player();
        p.inv.armor[0] = Some(
            ItemStack::new("minecraft:turtle_helmet", 1, 0));
        p.apply_effect("water_breathing", 1, 100);
        p.state.position = (0.5, 63.5, 0.5);
        p.state.on_ground = false;
        let tick = p.tick_survival(&world, 2, SurvivalRules::default());
        assert!(!tick.events.iter().any(|e| matches!(e,
            SurvivalEvent::EffectGranted { .. })));
        assert_eq!(p.hidden_effects.get("water_breathing"),
            Some(&(0, 200)));
        // Wither rose behind a stronger Wither: no grant event,
        // stronger effect untouched.
        let mut world = FakeWorld::default();
        world.set(0, 64, 0, "minecraft:wither_rose");
        let mut p = player();
        p.apply_effect("wither", 1, 1000);
        let tick = p.tick_survival(&world, 2, SurvivalRules::default());
        assert!(!tick.events.iter().any(|e| matches!(e,
            SurvivalEvent::EffectGranted { .. })));
        assert_eq!(p.effect_level("wither"), 2);
    }

    #[test]
    fn shield_arc_raise_and_mob_melee() {
        let mut p = player();
        p.inv.offhand[0] =
            Some(ItemStack::new("minecraft:shield", 1, 0));
        p.state.yaw = 0.0; // facing +Z
        p.set_blocking(ShieldHand::Offhand);
        // Raise delay: not ready immediately.
        assert!(p.shield_blocks_attack(
            "zombie", Some([0.5, 64.0, 2.5]), false).is_none());
        p.blocking_since =
            Some(Instant::now() - Duration::from_millis(300));
        // Mob melee cause (short name) blocks from the front...
        assert_eq!(
            p.shield_blocks_attack("zombie", Some([0.5, 64.0, 2.5]), false),
            Some(SlotRef::Offhand));
        assert!(p.shield_blocks_attack(
            "explosion", Some([0.5, 64.0, 2.5]), false).is_some());
        // ...but not from behind, not piercing, not fall/fire.
        assert!(p.shield_blocks_attack(
            "zombie", Some([0.5, 64.0, -2.5]), false).is_none());
        assert!(p.shield_blocks_attack(
            "arrow", Some([0.5, 64.0, 2.5]), true).is_none());
        assert!(p.shield_blocks_attack(
            "fall", Some([0.5, 64.0, 2.5]), false).is_none());
        assert!(p.shield_blocks_attack(
            "lava", Some([0.5, 64.0, 2.5]), false).is_none());
    }

    #[test]
    fn shield_disable_lives_only_in_item_cooldowns() {
        // Axe disable = shield entry in item_cooldowns (the one
        // owner): it blocks raising and drops a raised shield's
        // readiness, then expiry restores both. No second timer.
        let world = FakeWorld::default();
        let mut p = player();
        p.inv.offhand[0] =
            Some(ItemStack::new("minecraft:shield", 1, 0));
        p.set_blocking(ShieldHand::Offhand);
        p.blocking_since =
            Some(Instant::now() - Duration::from_millis(300));
        assert!(p.shield_ready());
        p.item_cooldowns.add("minecraft:shield", 2);
        assert!(!p.shield_ready());
        assert!(p.shield_blocks_attack(
            "zombie", Some([0.5, 64.0, 2.5]), false).is_none());
        p.set_blocking(ShieldHand::Offhand);
        assert!(!p.blocking, "disabled shield cannot re-raise");
        p.tick_survival(&world, 2, SurvivalRules::default());
        p.tick_survival(&world, 2, SurvivalRules::default());
        assert!(!p.item_cooldowns.is_on_cooldown("minecraft:shield"));
        p.set_blocking(ShieldHand::Offhand);
        p.blocking_since =
            Some(Instant::now() - Duration::from_millis(300));
        assert!(p.shield_ready());
    }

    #[test]
    fn sleep_rules() {
        assert!(can_sleep_at_time(13000, false));
        assert!(!can_sleep_at_time(6000, false));
        assert!(can_sleep_at_time(6000, true));
        assert_eq!(required_sleepers(4, 100), 4);
        assert_eq!(required_sleepers(4, 50), 2);
        assert_eq!(required_sleepers(4, 0), 1);
        assert_eq!(required_sleepers(3, 50), 2);
        assert!(monster_blocks_sleep((0, 64, 0), [8.0, 64.0, 0.5]));
        assert!(!monster_blocks_sleep((0, 64, 0), [20.0, 64.0, 0.5]));
        let mut p = player();
        p.stats.set_received(
            "custom".into(), "time_since_rest".into(), 9999);
        p.begin_sleep((0, 64, 0));
        assert_eq!(
            p.stats.get("custom", "minecraft:time_since_rest"), 0);
        let mut ready = false;
        for _ in 0..SLEEP_SKIP_TICKS {
            let tick = p.tick_survival(
                &FakeWorld::default(), 2, SurvivalRules::default());
            ready |= tick.events.contains(&SurvivalEvent::SleepReady);
        }
        assert!(ready);
        assert!(p.wake_up());
        assert!(!p.sleeping);
    }

    #[test]
    fn velors_stats_tick_death_jump_and_mined_are_live() {
        let mut p = player();
        p.state.sneaking = true;
        p.tick_survival(
            &FakeWorld::default(), 2, SurvivalRules::default());
        p.tick_survival(
            &FakeWorld::default(), 2, SurvivalRules::default());
        assert_eq!(p.stats.get("custom", "play_time"), 2);
        assert_eq!(p.stats.get("custom", "total_world_time"), 2);
        assert_eq!(p.stats.get("custom", "time_since_death"), 2);
        assert_eq!(p.stats.get("custom", "sneak_time"), 2);
        assert_eq!(p.stats.get("custom", "time_since_rest"), 2);
        assert!(p.stats.events.is_empty());
        p.note_jump(false);
        p.note_block_broken("minecraft:stone");
        assert_eq!(p.stats.get("custom", "jump"), 1);
        assert_eq!(p.stats.get("mined", "minecraft:stone"), 1);
        p.on_death();
        assert_eq!(p.stats.get("custom", "deaths"), 1);
        assert_eq!(p.stats.get("custom", "time_since_death"), 0);
        assert_eq!(p.stats.get("custom", "time_since_rest"), 0);
        // Persisted shape carries the counters (player record).
        let json = p.stats.to_json();
        assert_eq!(
            json["stats"]["minecraft:mined"]["minecraft:stone"], 1);
        assert_eq!(
            json["stats"]["minecraft:custom"]["minecraft:deaths"], 1);
    }

    #[test]
    fn survival_audit_cont3_creative_effects_and_gates() {
        let world = FakeWorld::default();
        // Creative: regeneration heals and levitation lifts
        // (vanilla effect tick has no invulnerable gate)...
        let mut p = player();
        p.apply_gamemode(1);
        p.state.health = 10.0;
        p.apply_effect("regeneration", 0, 50);
        p.apply_effect("levitation", 0, 100);
        p.state.velocity.1 = 0.0;
        p.tick_survival(&world, 2, SurvivalRules::default());
        assert_eq!(p.state.health, 11.0);
        assert!((p.state.velocity.1 - 0.05).abs() < 1e-6);
        // ...but poison/wither still cannot damage creative.
        let mut p = player();
        p.apply_gamemode(1);
        p.state.health = 10.0;
        p.apply_effect("poison", 0, 25);
        p.apply_effect("wither", 0, 40);
        let tick = p.tick_survival(
            &world, 2, SurvivalRules::default());
        assert_eq!(p.state.health, 10.0);
        assert!(damages(&tick).is_empty());
        // Spectator levitation never fights noclip flight.
        let mut p = player();
        p.apply_gamemode(3);
        p.apply_effect("levitation", 0, 100);
        p.state.velocity.1 = 0.0;
        p.tick_survival(&world, 2, SurvivalRules::default());
        assert_eq!(p.state.velocity.1, 0.0);

        // Hidden-only effect removal (clear / 0-duration).
        let mut p = player();
        p.hidden_effects.insert("speed".into(), (0, 100));
        assert_eq!(p.remove_effect("speed"),
                   Some(((0, 100), None)));
        assert!(p.hidden_effects.is_empty());
        p.hidden_effects.insert("speed".into(), (0, 100));
        assert_eq!(p.apply_effect("speed", 0, 0),
                   EffectOutcome::Removed);
        assert!(p.hidden_effects.is_empty());

        // Corrupt hurt-frame record cannot NaN/block the hit.
        let mut p = player();
        p.hurt_invuln_ticks = 5;
        p.last_hurt_amount = f64::NAN;
        assert_eq!(p.hurt_frame_filter(3.0, "zombie"), 3.0);
        p.hurt_invuln_ticks = 5;
        p.last_hurt_amount = f64::INFINITY;
        assert_eq!(p.hurt_frame_filter(2.0, "zombie"), 2.0);

        // Fall-reset contact in an overlapped AABB column
        // (centre column is air, cobweb is half under the body).
        let mut world = FakeWorld::default();
        world.set(1, 70, 0, "minecraft:cobweb");
        let mut p = player();
        p.state.position = (0.95, 70.0, 0.5);
        p.fall_airborne = true;
        p.fall_peak_y = Some(80.0);
        p.observe_authoritative_position(
            &world, p.state.position, false);
        assert_eq!(p.fall_distance, 0.0);
        assert_eq!(p.fall_peak_y, Some(70.0));

        // Shield raise/readiness gates: dead and spectator
        // cannot, creative still can; non-finite attacker
        // position fails closed instead of counting frontal.
        let mut p = player();
        p.inv.offhand[0] =
            Some(ItemStack::new("minecraft:shield", 1, 0));
        p.set_blocking(ShieldHand::Offhand);
        p.blocking_since =
            Some(Instant::now() - Duration::from_millis(300));
        assert!(p.shield_ready());
        assert!(p.shield_blocks_attack(
            "zombie", Some([f64::NAN, 64.0, 2.5]), false)
            .is_none());
        p.dead = true;
        assert!(!p.shield_ready());
        p.set_blocking(ShieldHand::Offhand);
        assert!(!p.blocking);
        p.dead = false;
        p.apply_gamemode(3);
        p.set_blocking(ShieldHand::Offhand);
        assert!(!p.blocking);
        p.apply_gamemode(1);
        p.set_blocking(ShieldHand::Offhand);
        assert!(p.blocking);

        // Bed entry gates + no skip-timer restart on re-entry.
        let mut p = player();
        p.begin_sleep((0, 64, 0));
        p.sleep_ticks = 50;
        p.begin_sleep((0, 64, 0));
        assert_eq!(p.sleep_ticks, 50);
        p.wake_up();
        p.dead = true;
        p.begin_sleep((0, 64, 0));
        assert!(!p.sleeping);
        p.dead = false;
        p.riding = Some(7);
        p.begin_sleep((0, 64, 0));
        assert!(!p.sleeping);

        // Critical hit needs a real fall, not flight/glide.
        let mut p = player();
        p.state.on_ground = false;
        p.state.velocity.1 = -1.0;
        assert!(p.can_critical_hit(false));
        p.gliding = true;
        assert!(!p.can_critical_hit(false));
        p.gliding = false;
        p.state.flying = true;
        assert!(!p.can_critical_hit(false));
        p.state.flying = false;
        p.dead = true;
        assert!(!p.can_critical_hit(false));

        // Corrupt amplifier/efficiency/knockback cannot
        // overflow or propagate NaN.
        let mut p = player();
        p.effects.insert("haste".into(), (i32::MAX, 100));
        p.effects.insert("strength".into(), (i32::MAX, 100));
        let m = p.mining_modifiers(u32::MAX, false, true);
        assert!(m.mining_efficiency.is_finite());
        assert!((m.haste - 52.2).abs() < 1e-4);
        assert_eq!(p.view().strength, 256);
        p.state.attr_overrides.insert(
            "knockback_resistance".into(), f32::NAN);
        assert_eq!(p.knockback_resistance(), 0.0);
    }

    #[test]
    fn tick_effects_clamp_corrupt_amplifier_like_effect_level() {
        // Direct/restored levitation bypassing apply_effect:
        // i32::MAX must clamp to amplifier 255 (level 256,
        // velocity 0.05 * 256), not overflow `amplifier + 1`;
        // a negative amplifier reads as level I, not a
        // downward push.
        let world = FakeWorld::default();
        let mut p = player();
        p.effects.insert("levitation".into(), (i32::MAX, 100));
        p.state.velocity.1 = 0.0;
        p.tick_survival(&world, 2, SurvivalRules::default());
        assert!((p.state.velocity.1 - 12.8).abs() < 1e-6);
        let mut p = player();
        p.effects.insert("levitation".into(), (-5, 100));
        p.state.velocity.1 = 0.0;
        p.tick_survival(&world, 2, SurvivalRules::default());
        assert!((p.state.velocity.1 - 0.05).abs() < 1e-6);
        // Ordinary amplifier unchanged: level II lifts 0.1.
        let mut p = player();
        p.apply_effect("levitation", 1, 100);
        p.state.velocity.1 = 0.0;
        p.tick_survival(&world, 2, SurvivalRules::default());
        assert!((p.state.velocity.1 - 0.1).abs() < 1e-6);
    }

    #[test]
    fn survival_audit_cont4_world_bound_sleep_and_counters() {
        let world = FakeWorld::default();
        // Finite but out-of-world: no saturated cell casts,
        // queued fall/anchor dropped, void still kills.
        let mut p = player();
        p.state.position = (0.5, -1.0e30, 0.5);
        p.last_fall_damage = 9;
        p.last_exhaustion_pos = Some((0.5, 64.0, 0.5));
        let tick = p.tick_survival(
            &world, 2, SurvivalRules::default());
        assert_eq!(damages(&tick), vec![(4.0, "void")]);
        assert_eq!(p.last_fall_damage, 0);
        assert!(p.last_exhaustion_pos.is_none());
        // Huge X at normal Y: inert tick, no contact probe.
        let mut p = player();
        p.state.position = (1.0e30, 64.0, 0.5);
        let tick = p.tick_survival(
            &world, 2, SurvivalRules::default());
        assert!(damages(&tick).is_empty());
        // Creative below the world still takes void damage.
        let mut p = player();
        p.apply_gamemode(1);
        p.state.position = (0.5, -1.0e30, 0.5);
        let tick = p.tick_survival(
            &world, 2, SurvivalRules::default());
        assert_eq!(damages(&tick), vec![(4.0, "void")]);
        // Out-of-world fall sample drops tracking + queue.
        let mut p = player();
        p.fall_airborne = true;
        p.fall_peak_y = Some(80.0);
        p.last_fall_damage = 5;
        assert_eq!(p.observe_authoritative_position(
            &world, (0.5, 1.0e30, 0.5), false), 0);
        assert_eq!(p.last_fall_damage, 0);
        assert!(p.fall_peak_y.is_none());
        // Non-finite fall distance is corrupt, not lethal;
        // the vanilla boundary is unchanged.
        assert_eq!(fall_damage_amount(
            f32::INFINITY, Some("minecraft:stone"), 0, false, false), 0);
        assert_eq!(fall_damage_amount(
            f32::NAN, Some("minecraft:stone"), 0, false, false), 0);
        assert_eq!(fall_damage_amount(
            4.0, Some("minecraft:stone"), 0, false, false), 1);
        // Queued landing damage saturates instead of wrapping.
        let mut p = player();
        p.fall_airborne = true;
        p.fall_peak_y = Some(80.0);
        p.last_fall_damage = i32::MAX;
        p.observe_authoritative_position(
            &world, (0.5, 64.0, 0.5), true);
        assert_eq!(p.last_fall_damage, i32::MAX);
        // Wake candidates saturate at the i32 edge.
        let cands = sleep_wake_candidates((i32::MAX, 64, i32::MAX));
        assert!(cands.iter().all(|c| c.0 > 0 && c.2 > 0));

        // Restored counters cannot overflow tick arithmetic.
        let mut p = player();
        p.air_ticks = i32::MAX;
        p.env_cooldowns.insert("lava", i32::MIN);
        p.stats.set_received(
            "custom".into(), "time_since_rest".into(), i32::MAX);
        p.tick_survival(&world, 2, SurvivalRules::default());
        assert_eq!(p.air_ticks, MAX_AIR_TICKS);
        assert_eq!(p.env_cooldowns["lava"], 0);
        // Velors i32 counter saturates instead of wrapping.
        assert_eq!(
            p.stats.get("custom", "minecraft:time_since_rest"),
            i32::MAX);
        let mut p = player();
        p.begin_sleep((0, 64, 0));
        p.sleep_ticks = i32::MAX;
        p.state.sprinting = true;
        let tick = p.tick_survival(
            &world, 2, SurvivalRules::default());
        assert_eq!(p.sleep_ticks, i32::MAX);
        assert!(!p.state.sprinting);
        assert!(tick.events.iter().any(|e| matches!(
            e, SurvivalEvent::SleepReady)));

        // Sleeping gates item use / shield / sprint / crit,
        // and entering bed ends in-progress use.
        let mut p = player();
        assert!(p.start_eating("minecraft:bread", 100).is_some());
        p.bow_draw_tick = Some(1);
        p.fishing = Some(7);
        p.state.sprinting = true;
        p.begin_sleep((0, 64, 0));
        assert!(p.sleeping);
        assert!(p.eating.is_none());
        assert!(p.bow_draw_tick.is_none());
        assert!(p.fishing.is_none());
        assert!(!p.state.sprinting);
        assert!(p.start_eating("minecraft:bread", 100).is_none());
        p.inv.offhand[0] =
            Some(ItemStack::new("minecraft:shield", 1, 0));
        p.set_blocking(ShieldHand::Offhand);
        assert!(!p.blocking);
        assert!(!p.can_sprint());
        p.state.on_ground = false;
        p.state.velocity.1 = -1.0;
        assert!(!p.can_critical_hit(false));
        p.wake_up();
        assert!(p.can_sprint());
        assert!(p.can_critical_hit(false));

        // Hidden-only Absorption removal drops its hearts.
        let mut p = player();
        p.absorption = 8.0;
        p.hidden_effects.insert("absorption".into(), (0, 100));
        assert_eq!(p.remove_effect("absorption"),
                   Some(((0, 100), None)));
        assert_eq!(p.absorption, 0.0);
    }

    #[test]
    fn survival_audit_cont5_bubble_expired_and_use_gates() {
        // Bubble column at the eye refills air; plain water
        // at the eye still drains it.
        let mut world = FakeWorld::default();
        world.set(0, 64, 0, "minecraft:bubble_column");
        world.set(0, 65, 0, "minecraft:bubble_column");
        let mut p = player();
        p.air_ticks = 100;
        let tick = p.tick_survival(
            &world, 2, SurvivalRules::default());
        assert_eq!(p.air_ticks, 104);
        assert!(damages(&tick).is_empty());
        let mut world = FakeWorld::default();
        world.column("minecraft:water");
        let mut p = player();
        p.air_ticks = 100;
        p.tick_survival(&world, 2, SurvivalRules::default());
        assert_eq!(p.air_ticks, 99);

        // Heal never lowers over-max health or returns a
        // negative amount; the normal cap still applies.
        let mut p = player();
        p.state.health = 30.0;
        assert_eq!(p.heal(1.0), 0.0);
        assert_eq!(p.state.health, 30.0);
        p.state.health = 19.5;
        assert_eq!(p.heal(1.0), 0.5);
        assert_eq!(p.state.health, 20.0);

        // Expired restored effects are not active and cannot
        // block a fresh application behind a stronger
        // amplifier; an expired hidden entry frees its slot.
        let mut p = player();
        p.effects.insert("speed".into(), (2, 0));
        assert!(!p.has_effect("speed"));
        assert_eq!(p.effect_level("speed"), 0);
        assert_eq!(p.apply_effect("speed", 0, 100),
                   EffectOutcome::Applied);
        assert_eq!(p.effects["speed"], (0, 100));
        let mut p = player();
        p.effects.insert("speed".into(), (1, 50));
        p.hidden_effects.insert("speed".into(), (0, 0));
        assert_eq!(p.apply_effect("speed", 0, 100),
                   EffectOutcome::StoredHidden);
        assert_eq!(p.hidden_effects["speed"], (0, 100));
        // Expired fire resistance does not block ignite, and
        // wire sync drops expired / clamps corrupt amplifiers.
        let mut p = player();
        p.effects.insert("fire_resistance".into(), (0, 0));
        assert!(p.ignite(100));
        assert_eq!(p.fire_ticks, 100);
        p.effects.insert("strength".into(), (i32::MAX, 100));
        p.sync_state();
        assert_eq!(p.state.effects.get("strength"), Some(&255));
        assert!(!p.state.effects.contains_key("fire_resistance"));

        // Entering bed drops glide/swim/crawl poses.
        let mut p = player();
        p.gliding = true;
        p.swimming = true;
        p.crawling = true;
        p.begin_sleep((0, 64, 0));
        assert!(p.sleeping);
        assert!(!p.gliding && !p.swimming && !p.crawling);

        // A successful shield raise ends eating/bow-draw; a
        // cooldown-blocked raise leaves the eat running.
        let mut p = player();
        p.inv.offhand[0] =
            Some(ItemStack::new("minecraft:shield", 1, 0));
        assert!(p.start_eating("minecraft:bread", 100).is_some());
        p.bow_draw_tick = Some(1);
        p.set_blocking(ShieldHand::Offhand);
        assert!(p.blocking);
        assert!(p.eating.is_none());
        assert!(p.bow_draw_tick.is_none());
        let mut p = player();
        p.inv.offhand[0] =
            Some(ItemStack::new("minecraft:shield", 1, 0));
        p.item_cooldowns.add("minecraft:shield", 100);
        assert!(p.start_eating("minecraft:bread", 100).is_some());
        p.set_blocking(ShieldHand::Offhand);
        assert!(!p.blocking);
        assert!(p.eating.is_some());

        // Gamemode switch across the hunger-drain boundary
        // drops the exhaustion anchor; survival <-> adventure
        // (both drain) keeps it.
        let mut p = player();
        p.last_exhaustion_pos = Some((0.5, 64.0, 0.5));
        p.apply_gamemode(1);
        assert!(p.last_exhaustion_pos.is_none());
        p.last_exhaustion_pos = Some((0.5, 64.0, 0.5));
        p.apply_gamemode(0);
        assert!(p.last_exhaustion_pos.is_none());
        p.last_exhaustion_pos = Some((0.5, 64.0, 0.5));
        p.apply_gamemode(2);
        assert!(p.last_exhaustion_pos.is_some());

        // Non-finite elytra crash speed is corrupt, not
        // lethal; the vanilla amount is unchanged.
        assert_eq!(elytra_crash_damage(f64::INFINITY), 0);
        assert_eq!(elytra_crash_damage(f64::NAN), 0);
        assert_eq!(elytra_crash_damage(1.0), 7);
    }

    #[test]
    fn survival_audit_cont6_sleep_exclusive_poses() {
        // Poses/use re-set during sleep (auth-input flags and
        // direct item-use writes have no sleeping gate in
        // server.rs) must not broadcast beside the sleeping
        // flag: sync_state masks them, riding included.
        let mut p = player();
        p.begin_sleep((0, 64, 0));
        assert!(p.sleeping);
        p.swimming = true;
        p.gliding = true;
        p.crawling = true;
        p.eating = Some(("minecraft:bread".into(), 999));
        p.bow_draw_tick = Some(1);
        p.blocking = true;
        p.fishing = Some(7);
        p.riding = Some(9);
        p.sync_state();
        assert!(p.state.sleeping);
        assert_eq!(p.state.bed_position, Some((0, 64, 0)));
        assert!(!p.state.swimming && !p.state.gliding);
        assert!(!p.state.crawling && !p.state.riding);
        assert!(!velors_world::living_use_flags::bedrock_using_item(p.state.use_flags) && !p.state.blocking);

        // The sleeping tick clears the underlying state, so
        // the eat cannot complete under the covers and no
        // pose resurrects on waking. The mount itself is
        // server-owned and is not dropped here.
        let world = FakeWorld::default();
        p.state.sprinting = true;
        p.tick_survival(&world, 2, SurvivalRules::default());
        assert!(p.sleeping);
        assert!(!p.swimming && !p.gliding && !p.crawling);
        assert!(p.eating.is_none() && p.bow_draw_tick.is_none());
        assert!(!p.blocking && p.fishing.is_none());
        assert!(!p.state.sprinting);
        assert_eq!(p.riding, Some(9));

        // Waking between ticks drops mid-sleep poses/use too.
        let mut p = player();
        p.begin_sleep((0, 64, 0));
        p.swimming = true;
        p.eating = Some(("minecraft:bread".into(), 999));
        assert!(p.wake_up());
        assert!(!p.sleeping && !p.swimming);
        assert!(p.eating.is_none());
        assert_eq!(p.bed_position, None);

        // A non-sleeping wake_up (note_teleport calls it
        // unconditionally) clears nothing.
        let mut p = player();
        p.swimming = true;
        p.eating = Some(("minecraft:bread".into(), 999));
        assert!(!p.wake_up());
        assert!(p.swimming && p.eating.is_some());
    }

    #[test]
    fn survival_audit_cont7_sleeping_gates_and_mining() {
        // Eat gates refuse in bed: can_eat_difficulty is the
        // live server eat-start gate (direct eating write
        // after it), apply_eat_plan / take_eating_if_due are
        // completion. Awake control first, same values.
        let mut p = player();
        p.state.hunger = 10.0;
        p.state.saturation = 0.0;
        assert!(p.can_eat_difficulty(false, 2));
        assert!(p.can_attack_mob() && p.can_interact_block());
        assert!(p.can_interact_entity() && p.can_use_item());
        p.begin_sleep((0, 64, 0));
        assert!(p.sleeping);
        assert!(!p.can_eat_difficulty(false, 2));
        assert!(!p.can_eat(true));
        assert_eq!(p.apply_eat_plan(false, 2, 5, 6.0), None);
        assert_eq!(p.state.hunger, 10.0);
        assert!(!p.can_attack_mob() && !p.can_interact_block());
        assert!(!p.can_interact_entity() && !p.can_use_item());
        // Direct eating write in bed never completes, and is
        // dropped rather than left to resurrect on waking.
        p.eating = Some(("minecraft:bread".into(), 10));
        assert_eq!(p.take_eating_if_due(10), None);
        assert!(p.eating.is_none());
        // Named exhaustion charges do not accrue in bed.
        p.state.exhaustion = 0.0;
        p.note_jump(true);
        p.note_attack_landed();
        p.note_block_broken("minecraft:stone");
        assert_eq!(p.state.exhaustion, 0.0);

        // Block-break in progress and sneak/sprint do not
        // survive bed entry, a mid-sleep re-set, or waking.
        let mut p = player();
        p.break_target = Some((1, 64, 0));
        p.break_progress = 0.5;
        p.break_speed = 0.25;
        p.break_block_name = Some("minecraft:stone".into());
        p.break_block_runtime = Some(1);
        p.state.sneaking = true;
        p.state.sprinting = true;
        p.begin_sleep((0, 64, 0));
        assert!(p.break_target.is_none());
        assert_eq!(p.break_progress, 0.0);
        assert!(p.break_block_name.is_none());
        assert!(p.break_block_runtime.is_none());
        assert!(!p.state.sneaking && !p.state.sprinting);
        // Mid-sleep auth/direct re-set: wire masks sprint/
        // sneak beside the sleeping flag, tick drops mining.
        p.state.sneaking = true;
        p.state.sprinting = true;
        p.break_target = Some((1, 64, 0));
        p.sync_state();
        assert!(p.state.sleeping);
        assert!(!p.state.sneaking && !p.state.sprinting);
        let world = FakeWorld::default();
        p.tick_survival(&world, 2, SurvivalRules::default());
        assert!(p.sleeping && p.break_target.is_none());
        p.break_target = Some((1, 64, 0));
        p.state.sneaking = true;
        assert!(p.wake_up());
        assert!(p.break_target.is_none() && !p.state.sneaking);
        // Awake again: gates pass with the same state.
        p.state.hunger = 10.0;
        assert!(p.can_eat_difficulty(false, 2));
        assert!(p.can_attack_mob() && p.can_use_item());
    }

    #[test]
    fn survival_audit_cont9_fall_gamemode_and_corrupt_counters() {
        let world = FakeWorld::default();
        // Survival <-> adventure and same-mode re-apply keep
        // the fall peak + queued landing (vanilla fall
        // distance survives that switch); crossing to/from
        // creative still drops both.
        let mut p = player();
        p.fall_airborne = true;
        p.fall_peak_y = Some(80.0);
        p.last_fall_damage = 5;
        p.apply_gamemode(2);
        assert_eq!(p.fall_peak_y, Some(80.0));
        assert!(p.fall_airborne);
        assert_eq!(p.last_fall_damage, 5);
        p.apply_gamemode(2);
        assert_eq!(p.last_fall_damage, 5);
        p.apply_gamemode(0);
        assert_eq!(p.fall_peak_y, Some(80.0));
        assert_eq!(p.last_fall_damage, 5);
        p.apply_gamemode(1);
        assert!(p.fall_peak_y.is_none());
        assert_eq!(p.last_fall_damage, 0);
        p.fall_peak_y = Some(80.0);
        p.last_fall_damage = 5;
        p.apply_gamemode(0);
        assert!(p.fall_peak_y.is_none());
        assert_eq!(p.last_fall_damage, 0);
        // Leaving spectator drops the spectate target;
        // entering spectator keeps a target set for it.
        let mut p = player();
        p.spectating = Some("target".into());
        p.apply_gamemode(3);
        assert_eq!(p.spectating.as_deref(), Some("target"));
        p.apply_gamemode(0);
        assert!(p.spectating.is_none());

        // 0 / corrupt-duration instant effects follow the
        // removal contract instead of healing/damaging;
        // positive duration still applies instantly.
        let mut p = player();
        p.state.health = 10.0;
        assert_eq!(p.apply_effect("instant_health", 0, 0),
            EffectOutcome::KeptExisting);
        assert_eq!(p.state.health, 10.0);
        assert_eq!(p.apply_effect("instant_damage", 1, 0),
            EffectOutcome::KeptExisting);
        assert_eq!(p.apply_effect("instant_health", 0, -2),
            EffectOutcome::KeptExisting);
        assert_eq!(p.state.health, 10.0);
        assert_eq!(p.apply_effect("instant_health", 0, 1),
            EffectOutcome::InstantHeal(4.0));
        assert_eq!(p.state.health, 14.0);
        assert_eq!(p.apply_effect("instant_damage", 0, 1),
            EffectOutcome::InstantDamage(6.0));

        // Full-cube lanterns suffocate; hanging lanterns and
        // an empty/corrupt name do not.
        assert!(is_suffocating_block("minecraft:sea_lantern"));
        assert!(is_suffocating_block("minecraft:jack_o_lantern"));
        assert!(!is_suffocating_block("minecraft:lantern"));
        assert!(!is_suffocating_block("minecraft:soul_lantern"));
        assert!(!is_suffocating_block(""));
        assert!(!is_suffocating_block("minecraft:"));
        assert!(is_suffocating_block("minecraft:stone"));
        assert!(!is_suffocating_block("minecraft:glass"));

        // Unspawned tick drops the exhaustion anchor and
        // head-in-water flag with the queued fall: spawning
        // in a berry bush is not movement through it, and
        // spawning underwater still grants the turtle helmet.
        let mut bush = FakeWorld::default();
        bush.set(0, 64, 0, "minecraft:sweet_berry_bush");
        let mut p = player();
        p.spawned = false;
        p.last_fall_damage = 9;
        p.last_exhaustion_pos = Some((100.5, 64.0, 0.5));
        p.head_was_in_water = true;
        p.tick_survival(&world, 2, SurvivalRules::default());
        assert_eq!(p.last_fall_damage, 0);
        assert!(p.last_exhaustion_pos.is_none());
        assert!(!p.head_was_in_water);
        p.spawned = true;
        let tick = p.tick_survival(
            &bush, 2, SurvivalRules::default());
        assert!(!damages(&tick)
            .iter().any(|(_, c)| *c == "sweet_berry_bush"));
        let mut water = FakeWorld::default();
        water.column("minecraft:water");
        let mut p = player();
        p.inv.armor[0] = Some(
            ItemStack::new("minecraft:turtle_helmet", 1, 0));
        p.spawned = false;
        p.head_was_in_water = true;
        p.tick_survival(&water, 2, SurvivalRules::default());
        p.spawned = true;
        let tick = p.tick_survival(
            &water, 2, SurvivalRules::default());
        assert!(tick.events.iter().any(|e| matches!(e,
            SurvivalEvent::EffectGranted {
                name: "water_breathing", .. })));

        // Freeze counter clamps before incrementing: restored
        // i32::MAX caps at 140 instead of overflowing, and a
        // corrupt negative starts freezing from 0.
        let mut snow = FakeWorld::default();
        snow.column("minecraft:powder_snow");
        let mut p = player();
        p.freeze_ticks = i32::MAX;
        let tick = p.tick_survival(
            &snow, 2, SurvivalRules::default());
        assert_eq!(p.freeze_ticks, FREEZE_DAMAGE_TICKS);
        assert!(damages(&tick).contains(&(1.0, "freeze")));
        let mut p = player();
        p.freeze_ticks = -100;
        p.tick_survival(&snow, 2, SurvivalRules::default());
        assert_eq!(p.freeze_ticks, 1);

        // Named exhaustion charges do not accrue on a corpse;
        // the same charge alive still lands.
        let mut p = player();
        p.state.exhaustion = 0.0;
        p.dead = true;
        p.note_jump(true);
        p.note_attack_landed();
        p.note_block_broken("minecraft:stone");
        p.note_damage_taken("zombie");
        assert_eq!(p.state.exhaustion, 0.0);
        // Cont. 27: the refused charges also left no jump /
        // mined stat behind (the increments sat ahead of
        // the dead/sleeping exertion gate).
        assert_eq!(p.stats.get("custom", "jump"), 0);
        assert_eq!(p.stats.get("mined", "minecraft:stone"), 0);
        p.dead = false;
        p.note_jump(true);
        assert!(p.state.exhaustion > 0.0);
        assert_eq!(p.stats.get("custom", "jump"), 1);
        // Sleeper twin: no charge, no stat.
        let mut p = player();
        p.begin_sleep((0, 64, 0));
        assert!(p.sleeping);
        assert!(!p.note_jump(true));
        assert!(!p.note_block_broken("minecraft:stone"));
        assert_eq!(p.stats.get("custom", "jump"), 0);
        assert_eq!(p.stats.get("mined", "minecraft:stone"), 0);

        // Frost Walker cells saturate at the i32 edge instead
        // of wrapping to the opposite world edge.
        let cells = frost_walker_cells(
            1, (i32::MAX, 64, i32::MAX), false, true);
        assert_eq!(cells.len(), 29);
        assert!(cells.iter().all(|c| c.0 > 0 && c.2 > 0
            && c.1 == 63));
        let cells = frost_walker_cells(
            1, (0, i32::MIN, 0), false, true);
        assert!(cells.iter().all(|c| c.1 == i32::MIN));
        // A negative conduit distance is corrupt, not inside.
        assert!(!conduit_power_applies(-1.0, 32, true));
        assert!(conduit_power_applies(0.0, 32, true));
        assert!(!conduit_power_applies(f64::NAN, 32, true));

        // Saturation at full hunger/saturation moves nothing
        // and does not flag vitals; below full it does.
        // Hunger effect flags the exhaustion it adds, and
        // creative's exempt add flags nothing.
        let mut p = player();
        p.state.hunger = 20.0;
        p.state.saturation = 20.0;
        p.apply_effect("saturation", 0, 100);
        let tick = p.tick_survival(
            &world, 2, SurvivalRules::default());
        assert!(!tick.vitals_changed);
        let mut p = player();
        p.state.hunger = 10.0;
        p.state.saturation = 0.0;
        p.apply_effect("saturation", 0, 100);
        let tick = p.tick_survival(
            &world, 2, SurvivalRules::default());
        assert!(tick.vitals_changed);
        assert_eq!(p.state.hunger, 11.0);
        let mut p = player();
        p.state.exhaustion = 0.0;
        p.apply_effect("hunger", 0, 100);
        let tick = p.tick_survival(
            &world, 2, SurvivalRules::default());
        assert!(tick.vitals_changed);
        assert!(p.state.exhaustion > 0.0);
        let mut p = player();
        p.apply_gamemode(1);
        p.state.exhaustion = 0.0;
        p.apply_effect("hunger", 0, 100);
        let tick = p.tick_survival(
            &world, 2, SurvivalRules::default());
        assert!(!tick.vitals_changed);
        assert_eq!(p.state.exhaustion, 0.0);
    }

    #[test]
    fn survival_audit_cont11_sleeping_fall_swim_and_stale() {
        let world = FakeWorld::default();
        // Awake control: the same airborne -> landing samples
        // queue fall damage.
        let mut p = player();
        p.observe_authoritative_position(
            &world, (0.5, 74.0, 0.5), false);
        let queued = p.observe_authoritative_position(
            &world, (0.5, 64.0, 0.5), true);
        assert!(queued > 0);
        assert_eq!(p.last_fall_damage, queued);

        // Entering bed drops the fall peak and the queued
        // landing; samples in bed queue nothing and clear a
        // directly-written queue, so the sleeping tick drains
        // no fall damage under the covers.
        let mut p = player();
        p.fall_airborne = true;
        p.fall_peak_y = Some(74.0);
        p.last_fall_damage = 5;
        p.begin_sleep((0, 64, 0));
        assert!(p.sleeping);
        assert!(p.fall_peak_y.is_none() && !p.fall_airborne);
        assert_eq!(p.last_fall_damage, 0);
        p.fall_airborne = true;
        p.fall_peak_y = Some(74.0);
        p.last_fall_damage = 5;
        assert_eq!(p.observe_authoritative_position(
            &world, (0.5, 64.0, 0.5), true), 0);
        assert!(p.fall_peak_y.is_none());
        assert_eq!(p.last_fall_damage, 0);
        p.last_fall_damage = 5;
        let tick = p.tick_survival(
            &world, 2, SurvivalRules::default());
        assert!(p.sleeping);
        assert!(!damages(&tick).iter().any(|(_, c)| *c == "fall"));
        assert_eq!(p.last_fall_damage, 0);
        // Awake again: fall tracking works with the same
        // samples.
        assert!(p.wake_up());
        p.observe_authoritative_position(
            &world, (0.5, 74.0, 0.5), false);
        assert!(p.observe_authoritative_position(
            &world, (0.5, 64.0, 0.5), true) > 0);

        // Swim-distance exhaustion refuses in bed (the sprint
        // arm already did via can_sprint); the same in-water
        // segment awake charges, and the anchor still moves
        // in bed so waking does not charge it late.
        let mut water = FakeWorld::default();
        water.column("minecraft:water");
        let mut p = player();
        p.state.exhaustion = 0.0;
        p.last_exhaustion_pos = Some((0.5, 63.0, 0.5));
        p.tick_survival(&water, 2, SurvivalRules::default());
        assert!(p.state.exhaustion > 0.0);
        let mut p = player();
        p.begin_sleep((0, 64, 0));
        p.state.exhaustion = 0.0;
        p.last_exhaustion_pos = Some((0.5, 63.0, 0.5));
        p.tick_survival(&water, 2, SurvivalRules::default());
        assert!(p.sleeping);
        assert_eq!(p.state.exhaustion, 0.0);
        assert_eq!(p.last_exhaustion_pos,
                   Some(p.state.position));

        // A stale sleeping spectator wakes on the tick and
        // emits no SleepReady; a creative sleeper (can sleep)
        // still counts and readies.
        let mut p = player();
        p.state.gamemode = 3;
        p.sleeping = true;
        p.bed_position = Some((0, 64, 0));
        p.sleep_ticks = SLEEP_SKIP_TICKS + 100;
        let tick = p.tick_survival(
            &world, 2, SurvivalRules::default());
        assert!(!p.sleeping);
        assert_eq!(p.bed_position, None);
        assert!(!tick.events.iter().any(|e| matches!(
            e, SurvivalEvent::SleepReady)));
        let mut p = player();
        p.apply_gamemode(1);
        p.begin_sleep((0, 64, 0));
        assert!(p.sleeping);
        p.sleep_ticks = SLEEP_SKIP_TICKS;
        let tick = p.tick_survival(
            &world, 2, SurvivalRules::default());
        assert!(p.sleeping);
        assert!(tick.events.iter().any(|e| matches!(
            e, SurvivalEvent::SleepReady)));

        // Amount-driven exhaustion does not accrue on a
        // corpse; alive it does, including in bed (the Hunger
        // effect ticks there, cont. 10).
        let mut p = player();
        p.state.exhaustion = 0.0;
        p.dead = true;
        p.add_exhaustion(1.0);
        assert_eq!(p.state.exhaustion, 0.0);
        p.dead = false;
        p.begin_sleep((0, 64, 0));
        p.add_exhaustion(1.0);
        assert!(p.state.exhaustion > 0.0);
    }

    #[test]
    fn survival_audit_cont12_ineligible_caller_surfaces() {
        // Unspawned: jump / block-broken exhaustion, ignite,
        // bed entry and the hurt filter all refuse and leave
        // no state behind; spawned controls still land.
        let mut p = player();
        p.spawned = false;
        p.state.exhaustion = 0.0;
        assert!(!p.note_jump(false));
        assert!(!p.note_jump(true));
        assert!(!p.note_block_broken("minecraft:stone"));
        assert_eq!(p.state.exhaustion, 0.0);
        assert!(!p.ignite(100));
        assert_eq!(p.fire_ticks, 0);
        p.begin_sleep((0, 64, 0));
        assert!(!p.sleeping);
        assert_eq!(p.bed_position, None);
        assert_eq!(p.hurt_frame_filter(5.0, "zombie"), 0.0);
        assert_eq!(p.hurt_invuln_ticks, 0);
        p.spawned = true;
        assert!(p.note_jump(false));
        assert!(p.note_block_broken("minecraft:stone"));
        assert!((p.state.exhaustion
            - (EXHAUSTION_JUMP + EXHAUSTION_BREAK_BLOCK)).abs()
            < 1e-6);
        assert!(p.ignite(100));
        assert_eq!(p.hurt_frame_filter(5.0, "zombie"), 5.0);
        assert_eq!(p.hurt_invuln_ticks, HURT_INVULN_TICKS);

        // Corpse / creative / spectator hits open no hurt
        // window for a later survival switch to inherit;
        // void bypass in creative is unchanged and windowless.
        for mode in [1, 3] {
            let mut p = player();
            p.state.gamemode = mode;
            assert_eq!(p.hurt_frame_filter(5.0, "zombie"), 0.0);
            assert_eq!(p.hurt_frame_filter(1.0, "starve"), 0.0);
            assert_eq!(p.hurt_invuln_ticks, 0);
            assert_eq!(p.last_hurt_amount, 0.0);
            p.apply_gamemode(0);
            assert_eq!(p.hurt_frame_filter(5.0, "zombie"), 5.0);
        }
        let mut p = player();
        p.state.gamemode = 1;
        assert_eq!(p.hurt_frame_filter(4.0, "void"), 4.0);
        assert_eq!(p.hurt_invuln_ticks, 0);
        let mut p = player();
        p.dead = true;
        assert_eq!(p.hurt_frame_filter(5.0, "zombie"), 0.0);
        assert_eq!(p.hurt_invuln_ticks, 0);
        // A sleeping victim still filters: the hit wakes
        // them, it is not an ineligible state.
        let mut p = player();
        p.begin_sleep((0, 64, 0));
        assert_eq!(p.hurt_frame_filter(5.0, "zombie"), 5.0);
        assert_eq!(p.hurt_invuln_ticks, HURT_INVULN_TICKS);

        // Flight is sleep-exclusive: entering bed drops a
        // creative flight toggle, a sleeper cannot toggle it
        // back on (resync owed), waking re-enables it.
        let mut p = player();
        p.apply_gamemode(1);
        assert!(p.set_flying(true));
        p.begin_sleep((0, 64, 0));
        assert!(p.sleeping);
        assert!(!p.state.flying);
        assert!(!p.abilities().flying);
        let change = p.set_flying_change(true);
        assert!(!change.effective);
        assert!(change.needs_abilities_resync);
        assert!(!p.toggle_flight());
        assert!(!p.state.flying);
        assert!(p.wake_up());
        assert!(p.set_flying(true));
        // Stale sleeping spectator keeps forced flight.
        let mut p = player();
        p.state.gamemode = 3;
        p.sleeping = true;
        assert!(p.set_flying(false));
        assert!(p.abilities().flying);
    }

    #[test]
    fn systems_072_player() {
        // Pointed dripstone: double damage, no safe fall.
        assert_eq!(fall_damage_amount(4.0, Some("minecraft:pointed_dripstone"), 0, false, false), 8);
        assert_eq!(fall_damage_amount(4.0, Some("minecraft:stone"), 0, false, false), 1);
        assert_eq!(fall_damage_amount(2.0, Some("minecraft:pointed_dripstone"), 0, false, false), 4);
        // Phantom insomnia + death XP + wake position helpers.
        assert_eq!(phantom_spawn_chance(INSOMNIA_TICKS - 1), 0.0);
        assert!(phantom_spawn_chance(INSOMNIA_TICKS * 2) > 0.49);
        assert_eq!(death_xp_drop(10, false), 70);
        assert_eq!(death_xp_drop(30, false), 100);
        assert_eq!(death_xp_drop(30, true), 0);
        let bed = (10, 64, 10);
        assert_eq!(sleep_wake_position(bed, &|_| false), Some((11, 64, 10)));
        assert_eq!(sleep_wake_position(bed, &|p| p != (10, 65, 10)),
                   Some((10, 65, 10)));
        assert_eq!(sleep_wake_position(bed, &|_| true), None);

        // Bedrock regen (072-wiki): no Java saturation fast
        // regen; slow 80-tick regen at hunger >= 18 heals 1.
        let world = FakeWorld::default();
        let mut p = player();
        p.state.health = 10.0;
        p.state.hunger = 20.0;
        p.state.saturation = 6.0;
        for _ in 0..10 {
            p.tick_survival(&world, 2, SurvivalRules::default());
        }
        assert_eq!(p.state.health, 10.0,
            "no fast regen in 10 ticks, health {}", p.state.health);
        for _ in 0..70 {
            p.tick_survival(&world, 2, SurvivalRules::default());
        }
        assert!(p.state.health > 10.9, "health {}", p.state.health);
        assert!(p.state.exhaustion > 0.0);

        // Starvation never drops health below the easy floor.
        let mut p = player();
        p.state.health = 10.5;
        p.state.hunger = 0.0;
        p.state.saturation = 0.0;
        let mut amounts = Vec::new();
        for _ in 0..80 {
            let tick = p.tick_survival(&world, 1, SurvivalRules::default());
            for (amount, cause) in damages(&tick) {
                if cause == "starve" { amounts.push(amount); }
            }
        }
        assert_eq!(amounts, vec![0.5]);
    }


    #[test]
    fn respawn_resets_survival() {
        let mut p = player();
        p.state.health = 0.0;
        p.state.hunger = 3.0;
        p.state.saturation = 0.0;
        p.state.exhaustion = 3.0;
        p.absorption = 8.0;
        p.air_ticks = 10;
        p.freeze_ticks = 100;
        p.apply_effect("poison", 0, 200);
        p.dead = true;
        let cleared = p.reset_survival_on_respawn();
        assert!(cleared.contains(&"poison".to_string()));
        assert_eq!(p.state.health, 20.0);
        assert_eq!(p.state.hunger, 20.0);
        assert_eq!(p.air_ticks, MAX_AIR_TICKS);
        assert_eq!(p.absorption, 0.0);
        assert!(!p.dead);
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_072_gamemode {
    use super::*;
    use std::borrow::Cow;

    struct SolidWorld;
    impl BlockAccess for SolidWorld {
        fn block_name(&self, _x: i32, _y: i32, _z: i32, _dim: i32)
            -> Cow<'_, str>
        {
            Cow::Owned("minecraft:stone".into())
        }
        fn surface_height(&self, _x: i32, _z: i32, _dim: i32) -> i32 {
            64
        }
        fn is_solid(&self, _x: i32, _y: i32, _z: i32, _dim: i32) -> bool {
            true
        }
    }
    struct AirWorld;
    impl BlockAccess for AirWorld {
        fn block_name(&self, _x: i32, _y: i32, _z: i32, _dim: i32)
            -> Cow<'_, str>
        {
            Cow::Owned("minecraft:air".into())
        }
        fn surface_height(&self, _x: i32, _z: i32, _dim: i32) -> i32 {
            64
        }
    }

    fn player(mode: i32) -> Player {
        let (tx, _rx) = flume::bounded(16);
        let mut p = Player::new(
            "127.0.0.1:19132".parse().unwrap(), 1, (0.5, 64.0, 0.5),
            mode, false, 8, tx);
        p.spawned = true;
        p
    }

    #[test]
    fn spectator_guards_and_noclip_physics() {
        let world = SolidWorld;
        let mut p = player(3);
        assert!(p.is_spectator());
        assert!(!p.can_attack_mob());
        assert!(!p.can_interact_block());
        assert!(!p.can_interact_entity());
        assert!(!p.can_use_item());
        assert!(!p.can_pickup_item());
        assert!(!p.can_take_damage("player"));
        assert!(p.can_take_damage("void"));
        assert_eq!(p.ignite(100), false);
        // Noclip: no collision/ground even inside solid stone, and
        // physics integrates through it instead of snapping back.
        assert!(!p.aabb_collides_at(&world, (0.5, 64.0, 0.5)));
        assert!(!p.on_ground_at(&world, (0.5, 64.0, 0.5)));
        p.state.velocity = (0.5, 0.0, 0.0);
        let pos = p.physics_step(&world, None);
        assert!(pos.0 > 0.5, "spectator moved through stone: {:?}", pos);
        assert!(!p.state.on_ground);
        // Survival in the same stone does collide.
        let s = player(0);
        assert!(s.aabb_collides_at(&world, (0.5, 64.0, 0.5)));
        assert!(s.can_attack_mob() && s.can_pickup_item());
    }

    #[test]
    fn apply_gamemode_cleanup() {
        let mut p = player(0);
        p.fire_ticks = 100;
        p.eating = Some(("minecraft:apple".into(), 999));
        p.sleeping = true;
        p.riding = Some(42);
        p.break_target = Some((1, 64, 1));
        p.swimming = true;
        p.crawling = true;
        p.gliding = true;
        let t = p.apply_gamemode(3);
        assert_eq!((t.from, t.to), (0, 3));
        assert!(t.was_riding && t.was_sleeping && t.was_eating);
        assert!(t.was_burning && t.had_break_target);
        assert!(p.state.flying && p.inv.gamemode == 3);
        assert_eq!(p.fire_ticks, 0);
        assert!(p.eating.is_none() && !p.sleeping && p.riding.is_none());
        assert!(p.break_target.is_none());
        // Swim/crawl/glide poses do not survive into spectator,
        // and stale poses set while spectating (auth flags are
        // ungated) do not resurrect on return to survival.
        assert!(!p.swimming && !p.crawling && !p.gliding);
        p.swimming = true;
        p.crawling = true;
        p.gliding = true;
        p.apply_gamemode(0);
        assert!(!p.swimming && !p.crawling && !p.gliding);
        p.apply_gamemode(3);
        // Back to survival: flight off. Adventure: flight off,
        // mining cancelled. Creative keeps its toggle.
        p.apply_gamemode(0);
        assert!(!p.state.flying);
        p.state.flying = true;
        p.break_target = Some((1, 64, 1));
        p.apply_gamemode(2);
        assert!(!p.state.flying && p.break_target.is_none());
        p.apply_gamemode(1);
        p.state.flying = true;
        p.apply_gamemode(1);
        assert!(p.state.flying);
        // Out-of-range clamps to spectator, never a new mode.
        assert_eq!(p.apply_gamemode(99).to, 3);
    }

    #[test]
    fn sync_state_masks_dead_and_spectator_action_poses() {
        // Living survival: poses pass through to wire state.
        let mut p = player(0);
        p.eating = Some(("minecraft:apple".into(), 999));
        p.swimming = true;
        p.state.sprinting = true;
        p.sync_state();
        assert!(velors_world::living_use_flags::bedrock_using_item(p.state.use_flags) && p.state.swimming);
        assert!(p.state.sprinting);
        // Dead (auth flags re-set after on_death): no action
        // pose, sprint or sneak reaches the metadata state.
        p.dead = true;
        p.blocking = true;
        p.sleeping = true;
        p.bed_position = Some((1, 64, 1));
        p.gliding = true;
        p.crawling = true;
        p.riding = Some(7);
        p.fire_ticks = 100;
        p.state.sneaking = true;
        p.sync_state();
        assert!(!velors_world::living_use_flags::bedrock_using_item(p.state.use_flags) && !p.state.blocking);
        assert!(!p.state.sleeping && p.state.bed_position.is_none());
        assert!(!p.state.gliding && !p.state.swimming);
        assert!(!p.state.crawling && !p.state.riding);
        assert!(!p.state.on_fire);
        assert!(!p.state.sprinting && !p.state.sneaking);
        // Spectator: poses masked, sprint/sneak input kept.
        let mut s = player(3);
        s.swimming = true;
        s.eating = Some(("minecraft:apple".into(), 999));
        s.state.sprinting = true;
        s.state.sneaking = true;
        s.sync_state();
        assert!(!s.state.swimming && !velors_world::living_use_flags::bedrock_using_item(s.state.use_flags));
        assert!(s.state.sprinting && s.state.sneaking);
    }

    #[test]
    fn void_damages_creative_and_spectator_only() {
        let world = AirWorld;
        for mode in [1, 3] {
            let mut p = player(mode);
            p.state.position = (0.5, -200.0, 0.5);
            let tick = p.tick_survival(
                &world, 2, SurvivalRules::default());
            assert!(tick.events.iter().any(|e| matches!(
                e, SurvivalEvent::Damage { cause: "void", .. })),
                "mode {} must take void damage", mode);
            // ...but no hunger drain up in the air.
            let mut p = player(mode);
            p.state.exhaustion = 8.0;
            p.state.hunger = 10.0;
            p.tick_survival(&world, 2, SurvivalRules::default());
            assert_eq!(p.state.hunger, 10.0);
        }
        // Adventure hunger drains (already covered) + sprint gate.
        let mut p = player(2);
        p.state.hunger = 6.0;
        assert!(!p.can_sprint());
        p.state.hunger = 7.0;
        assert!(p.can_sprint());
        // Spectator cannot start sleeping.
        let mut p = player(3);
        p.begin_sleep((0, 64, 0));
        assert!(!p.sleeping);
    }
}

// ---------------------------------------------------------------------------
// 072-wave2-A: bubble columns, pose heights, elytra crash, conduit
// breathing (wiki W37/W80, checklist #80/#155). Pure helpers;
// server movement wiring in PARALLEL_NOTES "072-wave2-A".
// ---------------------------------------------------------------------------

/// Bubble-column vertical velocity target: soul sand pushes up,
/// magma block pulls down. Vanilla caps around +-0.7 blocks/tick
/// at the surface exit boost; in-column drag target is lower.
/// Returns the vy the integrator should lerp toward, or None when
/// the block below the column is neither.
pub fn bubble_column_vy(block_below: &str, at_surface: bool) -> Option<f64> {
    match short_block(block_below) {
        "soul_sand" => Some(if at_surface { 1.8 } else { 0.7 }),
        "magma_block" => Some(if at_surface { -0.9 } else { -0.3 }),
        _ => None,
    }
}

/// One tick of bubble-column drag on `vy` (cont. 24):
/// vanilla `BubbleColumnBlock` steps the velocity
/// toward the [`bubble_column_vy`] cap -- +0.06/tick
/// up in-column, +0.1 at the surface exit, -0.03/tick
/// down -- clamping a velocity already past the cap
/// back to it. `None` when the block below the column
/// is neither soul sand nor magma (orphan column).
pub fn bubble_column_drag_vy(
    vy: f64,
    block_below: &str,
    at_surface: bool,
) -> Option<f64> {
    let cap = bubble_column_vy(block_below, at_surface)?;
    // Non-finite vy is corrupt state, sanitised to rest
    // like physics' `clean_v`: NaN snapped straight to
    // the cap (`f64::min`/`max` drop the NaN operand),
    // and an opposite-sign infinity survived the step
    // (`-inf + 0.06` / `inf - 0.03`) and poisoned the
    // caller's velocity integration.
    let vy = if vy.is_finite() { vy } else { 0.0 };
    Some(if cap > 0.0 {
        (vy + if at_surface { 0.1 } else { 0.06 }).min(cap)
    } else {
        (vy - 0.03).max(cap)
    })
}

/// Eye height by pose (Bedrock): standing 1.62, sneaking
/// 1.27, swimming/crawling/gliding 0.4, sleeping 0.2. The
/// survival air/suffocation probe reads this via
/// `Player::eye_height`; packets' standing `EYE_HEIGHT`
/// remains the spawn/metadata value.
pub fn pose_eye_height(
    sneaking: bool,
    swimming: bool,
    crawling: bool,
    gliding: bool,
    sleeping: bool,
) -> f64 {
    if sleeping {
        0.2
    } else if swimming || crawling || gliding {
        0.4
    } else if sneaking {
        1.27
    } else {
        1.62
    }
}

/// Player collision height by pose (Bedrock): standing 1.8,
/// sneaking 1.5, swimming/crawling/gliding 0.6, sleeping 0.2.
pub fn pose_height(
    sneaking: bool,
    swimming: bool,
    crawling: bool,
    gliding: bool,
    sleeping: bool,
) -> f64 {
    if sleeping {
        0.2
    } else if swimming || crawling || gliding {
        0.6
    } else if sneaking {
        1.5
    } else {
        1.8
    }
}

/// Elytra crash damage: flying into a wall deals
/// `ceil(speed_blocks_per_tick * 10 - 3)`-style kinetic damage in
/// vanilla terms (damage = velocity magnitude scaled, only above
/// a safe threshold). Returns 0 below the threshold.
pub fn elytra_crash_damage(speed_blocks_per_tick: f64) -> i32 {
    // Non-finite speed is corrupt state, not a lethal crash:
    // inf saturated the cast to i32::MAX damage.
    if !speed_blocks_per_tick.is_finite() {
        return 0;
    }
    let dmg = speed_blocks_per_tick * 10.0 - 3.0;
    if dmg <= 0.0 {
        0
    } else {
        dmg.ceil() as i32
    }
}

/// Conduit Power breathing: same air rule as Water Breathing
/// (already honoured in tick_survival via `conduit_power`), plus
/// the effect only applies in water or rain within radius.
pub fn conduit_power_applies(
    distance: f64,
    radius: i32,
    in_water_or_rain: bool,
) -> bool {
    // A negative distance is corrupt, not "inside the
    // radius" (NaN already fails the <= comparison).
    radius > 0 && in_water_or_rain
        && distance >= 0.0 && distance <= radius as f64
}

// ---------------------------------------------------------------------------
// BH-lane17: skin validation / Steve fallback decision (pure).
// EXBY: skin did not load, wants Steve/default fallback like very
// old versions.
//
// PRODUCTION PATH (audited, do not re-gate): server.rs login
// stores the JWT claims in `state.skin`; packets.rs
// `skin_is_usable` decides, and `skin_bytes` encodes either the
// relayed skin (with dimension inference + resource-patch
// repair) or the procedural Steve fallback
// (`default_steve_skin_data`, geometry.humanoid.custom, wide
// arms, no cape/persona/premium). Delivery is PlayerList
// TYPE_ADD in the pre-spawn burst plus the HeavyGate-paced
// PlayerSkin refresh after spawn / dimension change; a
// same-dimension respawn also sends that refresh now
// (server.rs `handle_respawn`, HeavyGate-paced, since the
// death screen can drop the own-skin entry), while a
// cross-dimension respawn gets it from the dimension
// OwnPlayerList step instead -- no duplicate on either path.
//
// `skin_decision_for_claims` below is the decision wired to
// that production predicate, for logging/diagnostics. The raw
// `skin_decision` further down is a STRICTER pure pre-check
// (exact declared dimensions, known geometry id): it has no
// production caller and must not gate encoding — gating on it
// would regress skins packets.rs deliberately repairs
// (missing/wrong declared dimensions with valid pixels, bad
// resource patch replaced with the built-in humanoid).
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SkinDecision {
    /// Claim is usable as-is.
    Valid,
    /// Replace with default Steve (geometry.humanoid.custom,
    /// full procedural 64x64 texture from packets.rs — never
    /// empty/transparent data) — reason for the server log.
    SteveFallback(&'static str),
}

/// Classic (4px arms) vs slim (3px arms) geometry ids.
pub const SKIN_GEOMETRY_CLASSIC: &str = "geometry.humanoid.custom";
pub const SKIN_GEOMETRY_SLIM: &str = "geometry.humanoid.customSlim";

pub fn skin_decision(
    width: i32,
    height: i32,
    rgba_len: usize,
    geometry_id: &str,
    fully_transparent: bool,
) -> SkinDecision {
    // Bedrock skin sizes: 64x64 / 64x32 classic, 128x128 /
    // 128x64 HD. Anything else is a corrupt claim.
    if !matches!((width, height), (64, 64) | (64, 32) | (128, 128)
        | (128, 64))
    {
        return SkinDecision::SteveFallback("bad skin dimensions");
    }
    if rgba_len != (width * height * 4) as usize {
        return SkinDecision::SteveFallback("skin data length mismatch");
    }
    if fully_transparent {
        return SkinDecision::SteveFallback("skin fully transparent");
    }
    // Empty geometry id is fine (client defaults to classic);
    // a non-empty unknown id must be a humanoid geometry or
    // the client rejects the whole skin. The humanoid suffix
    // must be a real name: bare "geometry.humanoid." (or a
    // suffix with spaces/punctuation from a corrupt claim)
    // passed the old prefix check and reached the client.
    let humanoid_named = geometry_id
        .strip_prefix("geometry.humanoid.")
        .map(|suffix| {
            !suffix.is_empty()
                && suffix.chars().all(|c| {
                    c.is_ascii_alphanumeric() || c == '_' || c == '.'
                })
                && !suffix.starts_with('.')
                && !suffix.ends_with('.')
        })
        .unwrap_or(false);
    if !geometry_id.is_empty()
        && geometry_id != SKIN_GEOMETRY_CLASSIC
        && geometry_id != SKIN_GEOMETRY_SLIM
        && !humanoid_named
    {
        return SkinDecision::SteveFallback("unknown skin geometry");
    }
    SkinDecision::Valid
}

/// Slim-arm detection from the geometry id (metadata/cape
/// alignment); unknown/empty = classic Steve arms.
pub fn skin_is_slim(geometry_id: &str) -> bool {
    geometry_id == SKIN_GEOMETRY_SLIM
}

/// The skin decision production actually makes for these login
/// claims: delegates to packets.rs `skin_is_usable`, the exact
/// predicate `skin_bytes` branches on, so a diagnostic/log line
/// built from this can never disagree with the wire. `Valid`
/// = relayed as-is (after packets.rs repairs); `SteveFallback`
/// = procedural Steve encoded instead. Never use the stricter
/// raw [`skin_decision`] to override this.
pub fn skin_decision_for_claims(skin: &SkinClaims) -> SkinDecision {
    if skin_is_usable(skin) {
        SkinDecision::Valid
    } else {
        SkinDecision::SteveFallback(
            "login skin missing or unusable")
    }
}

/// Slim arms as production encodes them: only a usable skin
/// with `arm_size == "slim"`; the Steve fallback is always
/// wide, whatever the claims asked for.
pub fn skin_claims_is_slim(skin: &SkinClaims) -> bool {
    skin_is_usable(skin) && skin.arm_size == "slim"
}

impl Player {
    /// This player's own skin decision under the production
    /// predicate (see [`skin_decision_for_claims`]).
    pub fn own_skin_decision(&self) -> SkinDecision {
        skin_decision_for_claims(&self.state.skin)
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_072_wave2_player {
    use super::*;

    #[test]
    fn bubble_pose_crash_conduit() {
        assert_eq!(
            bubble_column_vy("minecraft:soul_sand", false),
            Some(0.7)
        );
        assert_eq!(
            bubble_column_vy("minecraft:soul_sand", true),
            Some(1.8)
        );
        assert_eq!(
            bubble_column_vy("minecraft:magma_block", false),
            Some(-0.7)
        );
        assert_eq!(bubble_column_vy("minecraft:stone", false), None);
        assert_eq!(pose_height(false, false, false, false, false), 1.8);
        assert_eq!(pose_height(true, false, false, false, false), 1.5);
        assert_eq!(pose_height(false, true, false, false, false), 0.6);
        assert_eq!(pose_height(false, false, true, false, false), 0.6);
        assert_eq!(pose_height(false, false, false, false, true), 0.2);
        assert_eq!(elytra_crash_damage(0.2), 0);
        assert_eq!(elytra_crash_damage(1.0), 7);
        assert!(conduit_power_applies(30.0, 32, true));
        assert!(!conduit_power_applies(30.0, 32, false));
        assert!(!conduit_power_applies(40.0, 32, true));
        // New per-player state starts clean.
        let w = crate::redstone::ShriekerWarning::new();
        assert_eq!(w.level, 0);
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_lane17 {
    use super::*;
    use std::borrow::Cow;

    #[derive(Default)]
    struct W(HashMap<(i32, i32, i32), String>);
    impl BlockAccess for W {
        fn block_name(&self, x: i32, y: i32, z: i32, _d: i32)
            -> Cow<'_, str>
        {
            Cow::Owned(self.0.get(&(x, y, z)).cloned()
                .unwrap_or_else(|| "minecraft:air".into()))
        }
        fn surface_height(&self, _x: i32, _z: i32, _d: i32) -> i32 { 64 }
    }
    fn player() -> Player {
        let (tx, _rx) = flume::bounded(16);
        let mut p = Player::new(
            "127.0.0.1:19132".parse().unwrap(), 1,
            (0.5, 64.0, 0.5), 0, false, 8, tx);
        p.spawned = true;
        p
    }
    #[test]
    fn attribute_updates_clamp_refresh_and_track() {
        let mut p = player();
        p.state.health = 20.0;
        p.absorption = 8.0;
        p.state.attr_overrides.insert("max_health".into(), 10.0);
        p.on_attribute_updated("max_health");
        assert_eq!(p.state.health, 10.0);
        p.state.attr_overrides
            .insert("max_absorption".into(), 2.0);
        p.on_attribute_updated("max_absorption");
        assert_eq!(p.absorption, 2.0);
        p.state.attr_overrides.insert("scale".into(), 2.0);
        p.on_attribute_updated("scale");
        assert_eq!(p.dimensions, (1.2, 3.6));
        assert_eq!(p.collision_height(), 3.6);
        assert_eq!(p.collision_width(), 1.2);
        p.state.attr_overrides
            .insert("waypoint_transmit_range".into(), 32.0);
        p.on_attribute_updated("waypoint_transmit_range");
        assert!(p.waypoint_tracked);
    }

    fn input(flags: u64) -> PlayerAuthInput {
        PlayerAuthInput {
            pitch: 0.0, yaw: 0.0, head_yaw: 0.0,
            position: (0.5, 65.62, 0.5), move_vec: (0.0, 0.0),
            flags, input_mode: 0, play_mode: 0,
            interaction_mode: 0, interact_rotation: (0.0, 0.0),
            tick: 0, delta: (0.0, 0.0, 0.0),
            item_interaction: None, item_stack_request: None,
            craft_actions: Vec::new(), block_actions: Vec::new(),
            tail_error: None,
        }
    }

    #[test]
    fn bh17_eat_gate_and_exhaustion_cap() {
        let mut p = player();
        p.state.hunger = 20.0;
        assert!(!p.can_eat(false));
        assert!(p.can_eat(true)); // golden apple bypass
        p.state.hunger = 19.0;
        assert!(p.can_eat(false));
        assert!(p.enough_food_for_manoeuvres());
        p.state.hunger = 6.0;
        assert!(!p.enough_food_for_manoeuvres());
        p.add_exhaustion(100.0);
        assert_eq!(p.state.exhaustion, 40.0);
    }

    #[test]
    fn bh17_respawn_clears_poses_and_timers() {
        let mut p = player();
        p.swimming = true;
        p.gliding = true;
        p.crawling = true;
        p.eating = Some(("minecraft:apple".into(), 0));
        p.bow_draw_tick = Some(3);
        p.portal_ticks = 50;
        p.peaceful_timer = 9;
        p.state.sprinting = true;
        p.dead = true;
        p.reset_survival_on_respawn();
        assert!(!p.swimming && !p.gliding && !p.crawling);
        assert!(p.eating.is_none() && p.bow_draw_tick.is_none());
        assert_eq!(p.portal_ticks, 0);
        assert_eq!(p.peaceful_timer, 0);
        assert!(!p.state.sprinting && !p.dead);
        assert!(!p.state.swimming && !velors_world::living_use_flags::bedrock_using_item(p.state.use_flags));
        assert_eq!(p.state.health, p.max_health());
        assert_eq!(p.state.hunger, 20.0);
    }

    #[test]
    fn bh17_water_buoyancy_and_ladder_climb() {
        // Water column: idle step must not free-fall.
        let mut w = W::default();
        for y in 60..=66 {
            w.0.insert((0, y, 0), "minecraft:water".into());
        }
        let mut p = player();
        p.state.velocity = (0.0, -1.0, 0.0);
        p.physics_step(&w, None);
        assert!(p.state.velocity.1 > -0.85,
            "water drag/buoyancy, got {}", p.state.velocity.1);
        // Ladder: jump climbs, sneak holds, idle clamps fall.
        let mut w = W::default();
        for y in 60..=66 {
            w.0.insert((0, y, 0), "minecraft:ladder".into());
        }
        let mut p = player();
        p.state.velocity = (0.0, -2.0, 0.0);
        p.physics_step(&w, Some(&input(1u64 << FLAG_JUMP_DOWN)));
        assert!(p.state.velocity.1 > 0.0,
            "ladder climb up, got {}", p.state.velocity.1);
        let mut p = player();
        p.state.sneaking = true;
        p.state.velocity = (0.0, -2.0, 0.0);
        p.physics_step(&w, None);
        assert!(p.state.velocity.1 >= 0.0,
            "ladder sneak hold, got {}", p.state.velocity.1);
        // Cobweb: hard damping.
        let mut w = W::default();
        w.0.insert((0, 64, 0), "minecraft:cobweb".into());
        w.0.insert((0, 65, 0), "minecraft:cobweb".into());
        let mut p = player();
        p.state.velocity = (1.0, -1.0, 0.0);
        p.physics_step(&w, None);
        assert!(p.state.velocity.0.abs() < 0.3);
        assert!(p.state.velocity.1.abs() < 0.1);
    }

    #[test]
    fn bh17_skin_steve_fallback() {
        assert_eq!(skin_decision(64, 64, 64 * 64 * 4,
            SKIN_GEOMETRY_CLASSIC, false), SkinDecision::Valid);
        assert_eq!(skin_decision(64, 32, 64 * 32 * 4, "", false),
            SkinDecision::Valid);
        assert!(matches!(skin_decision(0, 0, 0, "", false),
            SkinDecision::SteveFallback(_)));
        assert!(matches!(skin_decision(64, 64, 100, "", false),
            SkinDecision::SteveFallback(_)));
        assert!(matches!(skin_decision(64, 64, 64 * 64 * 4, "", true),
            SkinDecision::SteveFallback(_)));
        assert!(matches!(skin_decision(64, 64, 64 * 64 * 4,
            "geometry.spider", false), SkinDecision::SteveFallback(_)));
        assert!(skin_is_slim(SKIN_GEOMETRY_SLIM));
        assert!(!skin_is_slim(SKIN_GEOMETRY_CLASSIC));
        // Prefix lookalikes are not humanoid geometries.
        assert!(matches!(skin_decision(64, 64, 64 * 64 * 4,
            "geometry.humanoidEvil", false),
            SkinDecision::SteveFallback(_)));
        assert_eq!(skin_decision(128, 128, 128 * 128 * 4,
            SKIN_GEOMETRY_SLIM, false), SkinDecision::Valid);
    }

    #[test]
    fn bh17_respawn_death_teleport_drop_queued_fall_and_riding() {
        // Queued landing damage must not survive death/respawn/
        // teleport, and death/respawn dismount + unspectate.
        let mut p = player();
        p.last_fall_damage = 7;
        p.riding = Some(42);
        p.vehicle_input = (1.0, 1.0);
        p.spectating = Some("target".into());
        p.state.flying = true; // survival: stale flag
        p.dead = true;
        p.reset_survival_on_respawn();
        assert_eq!(p.last_fall_damage, 0);
        assert!(p.riding.is_none() && p.spectating.is_none());
        assert_eq!(p.vehicle_input, (0.0, 0.0));
        assert!(!p.state.flying);
        p.last_fall_damage = 5;
        p.riding = Some(7);
        p.on_death();
        assert_eq!(p.last_fall_damage, 0);
        assert!(p.riding.is_none());
        p.last_fall_damage = 3;
        p.note_teleport();
        assert_eq!(p.last_fall_damage, 0);
    }

    #[test]
    fn bh17_death_respawn_cancel_stale_dimension_plan() {
        // Dying mid-dimension-change must cancel the stagger
        // plan: tick_dimension_packets has no dead check, so a
        // surviving plan fires spawn/skin steps at the corpse
        // and at the stale target after same-dim respawn.
        let mut p = player();
        p.dim_step = Some(
            crate::packets::DimensionChangeStep::OwnPlayerList);
        p.dim_next_at = Some(Instant::now());
        p.dim_started_at = Some(Instant::now());
        p.dim_target = Some((-1, (0.5, 64.0, 0.5), false));
        p.dimension_change_pending = true;
        p.break_fx_ticks = 7;
        p.last_attacked_block = Some((1, 2, 3));
        p.absorption = 4.0;
        p.state.sneaking = true;
        p.portal_ticks = 40;
        p.on_death();
        assert!(p.dim_step.is_none() && p.dim_target.is_none());
        assert!(p.dim_next_at.is_none()
            && p.dim_started_at.is_none());
        // Client ack state is not death's to clear.
        assert!(p.dimension_change_pending);
        assert_eq!(p.break_fx_ticks, 0);
        assert!(p.last_attacked_block.is_none());
        assert_eq!(p.absorption, 0.0);
        assert!(!p.state.sneaking);
        assert_eq!(p.portal_ticks, 0);
        // Respawn also cancels a plan armed after death and
        // forces movement re-broadcast (death at spawn).
        p.dim_step = Some(
            crate::packets::DimensionChangeStep::FirstChunks);
        p.dim_target = Some((1, (0.5, 64.0, 0.5), true));
        p.last_broadcast_pos = Some((0.5, 64.0, 0.5));
        p.last_broadcast_rot = Some((0.0, 0.0));
        p.force_move_sync = false;
        p.dead = true;
        p.reset_survival_on_respawn();
        assert!(p.dim_step.is_none() && p.dim_target.is_none());
        assert!(p.last_broadcast_pos.is_none());
        assert!(p.last_broadcast_rot.is_none());
        assert!(p.force_move_sync);
    }

    #[test]
    fn bh17_skin_decision_matches_production_predicate() {
        // Empty claims: Steve fallback, never wide-slim.
        let empty = SkinClaims::default();
        assert!(matches!(skin_decision_for_claims(&empty),
            SkinDecision::SteveFallback(_)));
        assert!(!skin_claims_is_slim(&empty));
        // Valid opaque 64x64 pixels (0xFF bytes as base64url
        // '_'): relayed even with declared dimensions missing
        // — packets.rs infers them, and the claims decision
        // must agree instead of the stricter raw pre-check.
        let mut claims = SkinClaims::default();
        claims.skin_data_b64 = "_".repeat(21846);
        assert_eq!(skin_decision_for_claims(&claims),
            SkinDecision::Valid);
        assert!(!skin_claims_is_slim(&claims));
        claims.arm_size = "slim".into();
        assert!(skin_claims_is_slim(&claims));
        // Player's own decision reads state.skin.
        let mut p = player();
        assert!(matches!(p.own_skin_decision(),
            SkinDecision::SteveFallback(_)));
        p.state.skin = claims;
        assert_eq!(p.own_skin_decision(), SkinDecision::Valid);
    }

    #[test]
    fn bh17_survival_nonfinite_and_negative_amplifier_guards() {
        let w = W::default();
        let mut p = player();
        p.state.health = 10.0;
        assert_eq!(p.heal(f32::NAN), 0.0);
        assert_eq!(p.state.health, 10.0);
        assert_eq!(p.hurt_frame_filter(f64::NAN, "mob"), 0.0);
        assert_eq!(p.hurt_invuln_ticks, 0);
        p.state.attr_overrides
            .insert("max_health".into(), f32::NAN);
        assert_eq!(p.max_health(), 20.0);
        p.state.attr_overrides
            .insert("max_health".into(), -5.0);
        assert_eq!(p.max_health(), 1.0);
        p.state.attr_overrides.remove("max_health");
        // Negative amplifier (corrupt restore) must not panic
        // the cadence shift in tick_effects_survival.
        p.effects.insert("regeneration".into(), (-3, 100));
        p.state.health = 10.0;
        let _ = p.tick_survival(&w, 2, SurvivalRules::default());
        // Dead + stale sleeping flag: no SleepReady event.
        let mut p = player();
        p.dead = true;
        p.sleeping = true;
        p.sleep_ticks = SLEEP_SKIP_TICKS;
        let tick = p.tick_survival(&w, 2, SurvivalRules::default());
        assert!(!tick.events.iter().any(|e| matches!(
            e, SurvivalEvent::SleepReady)));
    }

    #[test]
    fn bh17_stale_queued_fall_never_lands() {
        let w = W::default();
        // Gamemode switch drops the queued landing.
        let mut p = player();
        p.last_fall_damage = 7;
        p.apply_gamemode(1);
        assert_eq!(p.last_fall_damage, 0);
        // Creative tick drops it (and the exhaustion anchor),
        // so returning to survival cannot land/charge it.
        p.last_fall_damage = 7;
        p.last_exhaustion_pos = Some((0.5, 64.0, 0.5));
        let tick = p.tick_survival(&w, 2, SurvivalRules::default());
        assert!(tick.events.is_empty());
        assert_eq!(p.last_fall_damage, 0);
        assert!(p.last_exhaustion_pos.is_none());
        p.apply_gamemode(0);
        let tick = p.tick_survival(&w, 2, SurvivalRules::default());
        assert!(!tick.events.iter().any(|e| matches!(
            e, SurvivalEvent::Damage { cause: "fall", .. })));
        // Dead / unspawned / non-finite ticks drop it too.
        let mut p = player();
        p.dead = true;
        p.last_fall_damage = 5;
        p.tick_survival(&w, 2, SurvivalRules::default());
        assert_eq!(p.last_fall_damage, 0);
        let mut p = player();
        p.spawned = false;
        p.last_fall_damage = 5;
        p.tick_survival(&w, 2, SurvivalRules::default());
        assert_eq!(p.last_fall_damage, 0);
        let mut p = player();
        p.state.position = (f32::NAN, 64.0, 0.5);
        p.last_fall_damage = 5;
        p.tick_survival(&w, 2, SurvivalRules::default());
        assert_eq!(p.last_fall_damage, 0);
        // Mounting between landing and tick drops it.
        let mut p = player();
        p.last_fall_damage = 5;
        p.riding = Some(9);
        assert_eq!(p.observe_authoritative_position(
            &w, (0.5, 64.0, 0.5), true), 0);
        assert_eq!(p.last_fall_damage, 0);
    }

    #[test]
    fn bh17_creative_turtle_helmet_and_head_state() {
        // Water column around the eye; creative entry grants
        // Water Breathing and records head state, so switching
        // to survival underwater does not re-grant as "new".
        let mut w = W::default();
        for y in 60..=66 {
            w.0.insert((0, y, 0), "minecraft:water".into());
        }
        let mut p = player();
        p.inv.armor[0] = Some(
            ItemStack::new("minecraft:turtle_helmet", 1, 0));
        p.apply_gamemode(1);
        let tick = p.tick_survival(&w, 2, SurvivalRules::default());
        assert!(tick.events.iter().any(|e| matches!(
            e, SurvivalEvent::EffectGranted {
                name: "water_breathing", .. })));
        assert!(p.head_was_in_water);
        assert!(p.has_effect("water_breathing"));
        // No helmet: head state still tracked in creative.
        let mut p = player();
        p.apply_gamemode(1);
        p.tick_survival(&w, 2, SurvivalRules::default());
        assert!(p.head_was_in_water);
    }

    #[test]
    fn bh17_spectator_switch_clears_fishing_and_break_pair() {
        let mut p = player();
        p.fishing = Some(3);
        p.break_target = Some((1, 64, 1));
        p.break_block_name = Some("minecraft:stone".into());
        p.break_block_runtime = Some(1);
        p.apply_gamemode(3);
        assert!(p.fishing.is_none());
        assert!(p.break_target.is_none());
        assert!(p.break_block_name.is_none());
        assert!(p.break_block_runtime.is_none());
        // Adventure cancels the break pair too.
        let mut p = player();
        p.break_target = Some((1, 64, 1));
        p.break_block_name = Some("minecraft:stone".into());
        p.break_block_runtime = Some(1);
        p.apply_gamemode(2);
        assert!(p.break_block_name.is_none());
        assert!(p.break_block_runtime.is_none());
    }

    #[test]
    fn bh17_skin_geometry_suffix_must_be_named() {
        for bad in ["geometry.humanoid.", "geometry.humanoid..x",
                    "geometry.humanoid.custom slim",
                    "geometry.humanoid.custom!"] {
            assert!(matches!(
                skin_decision(64, 64, 64 * 64 * 4, bad, false),
                SkinDecision::SteveFallback(_)), "{bad}");
        }
        assert_eq!(skin_decision(64, 64, 64 * 64 * 4,
            "geometry.humanoid.persona", false), SkinDecision::Valid);
    }

    #[test]
    fn bh17_heal_from_corrupt_negative_and_hidden_amp_clamp() {
        let mut p = player();
        p.state.health = -5.0;
        assert_eq!(p.heal(3.0), 3.0);
        assert_eq!(p.state.health, 3.0);
        // Hidden weaker effect restored with a negative
        // amplifier promotes clamped, never negative.
        p.effects.insert("speed".into(), (1, 100));
        p.hidden_effects.insert("speed".into(), (-4, 500));
        let (_, promoted) = p.remove_effect("speed").unwrap();
        assert_eq!(promoted, Some((0, 500)));
        assert_eq!(p.effect_level("speed"), 1);
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_soul_frost {
    use super::*;

    #[test]
    fn bh_soul_speed_ground_factor() {
        // No enchantment: soul sand slows, soul soil does not.
        assert_eq!(ground_speed_factor("soul_sand", 0), 0.4);
        assert_eq!(ground_speed_factor("soul_soil", 0), 1.0);
        // Enchanted: soul sand's slow is cancelled, soil stays 1.
        for level in 1..=3 {
            assert_eq!(ground_speed_factor("soul_sand", level), 1.0);
            assert_eq!(ground_speed_factor("soul_soil", level), 1.0);
        }
        // Honey/powder snow unaffected by Soul Speed.
        assert_eq!(ground_speed_factor("honey_block", 3), 0.4);
        assert_eq!(ground_speed_factor("powder_snow", 3), 0.9);
        assert_eq!(ground_speed_factor("stone", 3), 1.0);
    }

    #[test]
    fn bh_soul_speed_is_attribute_add_not_multiplier() {
        // Walking, base 0.10: I/II/III add 0.04/0.05/0.06.
        for (level, want) in [(1, 0.14), (2, 0.15), (3, 0.16)] {
            for below in ["soul_sand", "soul_soil"] {
                let got = soul_speed_attribute_value(
                    0.10, 0.10, below, level, true);
                assert!((got - want).abs() < 1e-9,
                    "{below} L{level}: {got} != {want}");
            }
        }
        // Sprinting: attribute already x1.3, addition scales by
        // the same ratio: 0.13 + 0.06*1.3 = 0.208 at III (a flat
        // multiplier on speed would give a different value).
        let got = soul_speed_attribute_value(
            0.13, 0.10, "soul_soil", 3, true);
        assert!((got - 0.208).abs() < 1e-9, "{got}");
        // No trigger: airborne, unenchanted, or other ground.
        assert_eq!(soul_speed_attribute_value(
            0.10, 0.10, "soul_sand", 3, false), 0.10);
        assert_eq!(soul_speed_attribute_value(
            0.10, 0.10, "soul_soil", 0, true), 0.10);
        assert_eq!(soul_speed_attribute_value(
            0.10, 0.10, "honey_block", 3, true), 0.10);
        assert_eq!(soul_speed_attribute_value(
            0.10, 0.10, "stone", 3, true), 0.10);
    }

    #[test]
    fn bh_soul_speed_corrupt_attribute_pair_grants_no_bonus() {
        // NaN / negative / zero base: the old `else 1.0`
        // ratio granted the full III bonus (0.10 -> 0.16)
        // on a corrupt movement_speed override; an
        // infinite base passes through too. Now none of
        // them earns a bonus.
        for base in [f64::NAN, -0.10, 0.0, f64::INFINITY] {
            assert_eq!(soul_speed_attribute_value(
                0.10, base, "soul_soil", 3, true), 0.10,
                "base {base}");
        }
        // Subnormal base: the ratio overflowed to inf and
        // the bonus made the whole attribute infinite.
        let got = soul_speed_attribute_value(
            0.10, f64::from_bits(1), "soul_sand", 3, true);
        assert_eq!(got, 0.10);
        // Negative / non-finite attribute: no bonus either
        // (a negative ratio used to subtract it).
        assert_eq!(soul_speed_attribute_value(
            -0.10, 0.10, "soul_soil", 3, true), -0.10);
        assert!(soul_speed_attribute_value(
            f64::NAN, 0.10, "soul_soil", 3, true).is_nan());
        // Positive control: a consistent tiny pair still
        // earns its scaled bonus (ratio 1.3, as sprinting).
        let got = soul_speed_attribute_value(
            1.3e-9, 1.0e-9, "soul_soil", 3, true);
        assert!((got - (1.3e-9 + 0.06 * 1.3)).abs() < 1e-12,
            "{got}");
    }

    #[test]
    fn bh_frost_walker_cells_disc_and_suppression() {
        // Level I radius 3, II radius 4; disc under the feet.
        let cells = frost_walker_cells(1, (10, 64, -5), false, true);
        assert!(cells.contains(&(10, 63, -5)));
        assert!(cells.contains(&(13, 63, -5)));
        assert!(!cells.contains(&(13, 63, -2))); // corner cut
        assert!(cells.iter().all(|c| c.1 == 63));
        // Disc cell counts: r=3 -> 29, r=4 -> 49.
        assert_eq!(cells.len(), 29);
        assert_eq!(
            frost_walker_cells(2, (0, 64, 0), false, true).len(),
            49);
        // Sneaking / airborne / unenchanted suppress formation.
        assert!(frost_walker_cells(2, (0, 64, 0), true, true)
            .is_empty());
        assert!(frost_walker_cells(2, (0, 64, 0), false, false)
            .is_empty());
        assert!(frost_walker_cells(0, (0, 64, 0), false, true)
            .is_empty());
    }

    #[test]
    fn bh_frost_walker_huge_level_radius_capped_at_16() {
        // Level 14 is the last uncapped level (radius 16);
        // anything above -- command-granted or restored --
        // must produce exactly that disc (same cells, same
        // order), not a ~(2r+1)^2 scan/allocation per tick.
        let capped = frost_walker_cells(14, (0, 64, 0), false, true);
        assert!(capped.contains(&(16, 63, 0)));
        assert!(capped.contains(&(-16, 63, 0)));
        assert!(!capped.contains(&(17, 63, 0)));
        assert!(capped.iter().all(|c| c.1 == 63));
        for level in [15, 100, 100_000, i32::MAX] {
            assert_eq!(
                frost_walker_cells(level, (0, 64, 0), false, true),
                capped,
                "level {level} must cap at radius 16");
        }
        // Suppression still wins over a huge level.
        assert!(frost_walker_cells(
            i32::MAX, (0, 64, 0), true, true).is_empty());
        assert!(frost_walker_cells(
            i32::MAX, (0, 64, 0), false, false).is_empty());
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_soul_durability {
    use super::*;

    fn adv(
        t: &mut SoulSpeedDurabilityTracker,
        x: f64,
        z: f64,
        below: &str,
        level: i32,
        on_ground: bool,
    ) -> u32 {
        t.advance((x, z), below, level, on_ground)
    }

    #[test]
    fn bh_soul_durability_whole_blocks_and_carry() {
        let mut t = SoulSpeedDurabilityTracker::new();
        // First sample only anchors, even on soul soil.
        assert_eq!(adv(&mut t, 0.0, 0.0, "soul_soil", 3, true), 0);
        // 0.6 + 0.6 crosses one whole block, carries 0.2.
        assert_eq!(adv(&mut t, 0.6, 0.0, "soul_soil", 3, true), 0);
        assert_eq!(adv(&mut t, 1.2, 0.0, "soul_sand", 3, true), 1);
        assert!((t.carry_blocks() - 0.2).abs() < 1e-9);
        // Diagonal counts velorstal distance: 0.2 + sqrt(0.8^2
        // + 0.6^2) = 1.2 -> one more block, carry 0.2 again.
        assert_eq!(adv(&mut t, 2.0, 0.6, "soul_soil", 1, true), 1);
        assert!((t.carry_blocks() - 0.2).abs() < 1e-9);
        // Standing still charges nothing.
        assert_eq!(adv(&mut t, 2.0, 0.6, "soul_soil", 1, true), 0);
        // One long (but sub-guard) segment can complete two
        // blocks: 0.2 + 1.9 = 2.1.
        assert_eq!(adv(&mut t, 3.9, 0.6, "soul_soil", 2, true), 2);
        assert!((t.carry_blocks() - 0.1).abs() < 1e-9);
    }

    #[test]
    fn bh_soul_durability_ineligible_never_charged() {
        let mut t = SoulSpeedDurabilityTracker::new();
        assert_eq!(adv(&mut t, 0.0, 0.0, "soul_soil", 3, true), 0);
        // Build 0.9 of carry, then leave eligibility three ways;
        // none of that travel is charged, carry survives.
        assert_eq!(adv(&mut t, 0.9, 0.0, "soul_soil", 3, true), 0);
        assert_eq!(adv(&mut t, 1.9, 0.0, "stone", 3, true), 0);
        assert_eq!(adv(&mut t, 2.9, 0.0, "soul_soil", 3, false), 0);
        assert_eq!(adv(&mut t, 3.9, 0.0, "soul_soil", 0, true), 0);
        assert!((t.carry_blocks() - 0.9).abs() < 1e-9);
        // Re-entry charges only new travel: 0.9 + 0.1 = 1 block
        // (the 3 blocks travelled ineligible are not owed).
        assert_eq!(adv(&mut t, 4.0, 0.0, "soul_sand", 3, true), 1);
        assert!(t.carry_blocks().abs() < 1e-9);
        // Honey/powder snow are not Soul Speed surfaces.
        assert_eq!(adv(&mut t, 5.0, 0.0, "honey_block", 3, true), 0);
        assert_eq!(adv(&mut t, 6.0, 0.0, "powder_snow", 3, true), 0);
    }

    #[test]
    fn bh_soul_durability_teleport_guard_and_reset() {
        let mut t = SoulSpeedDurabilityTracker::new();
        assert_eq!(adv(&mut t, 0.0, 0.0, "soul_soil", 3, true), 0);
        assert_eq!(adv(&mut t, 0.5, 0.0, "soul_soil", 3, true), 0);
        // Teleport-sized jump: no charge, anchor follows, so
        // the next 0.5 completes the carried block.
        assert_eq!(adv(&mut t, 100.0, 0.0, "soul_soil", 3, true), 0);
        assert_eq!(adv(&mut t, 100.5, 0.0, "soul_soil", 3, true), 1);
        // Non-finite sample ignored whole: anchor unpoisoned.
        assert_eq!(adv(&mut t, f64::NAN, 0.0, "soul_soil", 3, true), 0);
        assert_eq!(adv(&mut t, 101.5, 0.0, "soul_soil", 3, true), 1);
        // Reset (note_teleport) clears anchor and carry: the
        // next sample only re-anchors.
        assert_eq!(adv(&mut t, 101.9, 0.0, "soul_soil", 3, true), 0);
        t.reset();
        assert_eq!(t.carry_blocks(), 0.0);
        assert_eq!(adv(&mut t, 200.0, 0.0, "soul_soil", 3, true), 0);
        assert_eq!(adv(&mut t, 200.9, 0.0, "soul_soil", 3, true), 0);
    }

    #[test]
    fn bh_soul_durability_hits_four_percent_per_block() {
        // One independent roll per block: 0.01 and 0.039 hit,
        // 0.04 (boundary) and 0.5 miss.
        let rolls = [0.01, 0.5, 0.039, 0.04];
        let mut i = 0;
        let hits = soul_speed_durability_hits(4, 3, || {
            let r = rolls[i];
            i += 1;
            r
        });
        assert_eq!(hits, 2);
        assert_eq!(i, 4); // every block rolled exactly once
        // No blocks -> no rolls consumed.
        assert_eq!(soul_speed_durability_hits(0, 3, || {
            panic!("must not roll")
        }), 0);
        // Unenchanted boots never take Soul Speed wear --
        // and owe no rolls: consuming server RNG draws for
        // a guaranteed 0 desynced every later roll, and a
        // huge restored `blocks` spun the loop for nothing.
        assert_eq!(soul_speed_durability_hits(3, 0, || {
            panic!("must not roll")
        }), 0);
        assert_eq!(soul_speed_durability_hits(u32::MAX, -1, || {
            panic!("must not roll")
        }), 0);
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_bh_abilities_physics {
    use super::*;
    use std::borrow::Cow;

    #[derive(Default)]
    struct W(HashMap<(i32, i32, i32), String>);
    impl BlockAccess for W {
        fn block_name(&self, x: i32, y: i32, z: i32, _d: i32)
            -> Cow<'_, str>
        {
            Cow::Owned(self.0.get(&(x, y, z)).cloned()
                .unwrap_or_else(|| "minecraft:air".into()))
        }
        fn surface_height(&self, _x: i32, _z: i32, _d: i32) -> i32 { 64 }
    }
    fn player(mode: i32) -> Player {
        let (tx, _rx) = flume::bounded(16);
        let mut p = Player::new(
            "127.0.0.1:19132".parse().unwrap(), 1, (0.5, 64.0, 0.5),
            mode, false, 8, tx);
        p.spawned = true;
        p.state.on_ground = true;
        p
    }

    #[test]
    fn bh_abilities_matrix_from_velors_game_mode() {
        use velors_core::game_mode::GameMode;
        // Survival: build/mine/interact, no flight/invuln/noclip.
        let a = player(0).abilities();
        assert_eq!(a.mode, GameMode::Survival);
        assert!(a.build && a.mine && a.doors && a.attack_mobs);
        assert!(!a.invulnerable && !a.allow_flight && !a.flying
            && !a.no_clip && !a.infinite_resources);
        // Adventure: no build/mine (Bedrock layer), still interacts.
        let a = player(2).abilities();
        assert_eq!(a.mode, GameMode::Adventure);
        assert!(!a.build && !a.mine && a.doors && a.containers);
        assert!(!a.invulnerable && !a.allow_flight);
        // Creative: flight allowed, flying only when toggled.
        let mut p = player(1);
        let a = p.abilities();
        assert!(a.invulnerable && a.allow_flight && !a.flying
            && a.infinite_resources && !a.no_clip);
        p.state.flying = true;
        assert!(p.abilities().flying);
        // Spectator: forced flight + no-clip + no interact.
        let a = player(3).abilities();
        assert!(a.invulnerable && a.allow_flight && a.flying
            && a.no_clip && !a.doors && !a.attack_mobs && !a.build);
        // Operator gates teleport/operator only.
        let mut p = player(0);
        assert!(!p.abilities().operator && !p.abilities().teleport);
        p.state.op = true;
        assert!(p.abilities().operator && p.abilities().teleport);
        // Clamp semantics preserved; strict mode stays strict.
        assert_eq!(player(99).normalized_game_mode(),
                   GameMode::Spectator);
        assert_eq!(player(-1).normalized_game_mode(),
                   GameMode::Survival);
        assert_eq!(player(99).velors_game_mode(), None);
        assert_eq!(velors_game_mode_of(&player(1)),
                   Some(GameMode::Creative));
        assert!(player(99).is_spectator() && player(1).is_creative());
    }

    #[test]
    fn bh_look_vector_velors_direction() {
        let mut p = player(0);
        p.state.yaw = 0.0;
        p.state.pitch = 0.0;
        let v = p.look_vector();
        assert!(v.0.abs() < 0.01 && v.1.abs() < 0.01
            && (v.2 - 1.0).abs() < 0.01, "{v:?}");
        p.state.yaw = 90.0;
        let v = p.look_vector();
        assert!((v.0 + 1.0).abs() < 0.01 && v.2.abs() < 0.01, "{v:?}");
        p.state.yaw = 0.0;
        p.state.pitch = 90.0; // looking straight down
        let v = p.look_vector();
        assert!((v.1 + 1.0).abs() < 0.01, "{v:?}");
    }

    #[test]
    fn bh_physics_velors_collision_wall_and_ceiling() {
        // Wall at x=1: idle step with +x velocity stops at the
        // face (feet x <= 1 - half width) and zeroes vx.
        let mut w = W::default();
        for y in 63..=66 {
            w.0.insert((1, y, 0), "minecraft:stone".into());
            w.0.insert((0, 63, 0), "minecraft:stone".into());
        }
        let mut p = player(0);
        p.state.velocity = (0.5, 0.0, 0.0);
        p.physics_step(&w, None);
        assert!(p.state.position.0 > 0.5
            && p.state.position.0 <= 0.71,
            "wall stop {:?}", p.state.position);
        assert_eq!(p.state.velocity.0, 0.0);
        // Ceiling at y=66: upward velocity stops head at 66.
        let mut w = W::default();
        w.0.insert((0, 66, 0), "minecraft:stone".into());
        let mut p = player(0);
        p.state.on_ground = false;
        p.state.velocity = (0.0, 0.5, 0.0);
        p.physics_step(&w, None);
        assert!(p.state.position.1 <= 64.21
            && p.state.position.1 > 64.0,
            "ceiling stop {:?}", p.state.position);
        // Free fall in air still integrates (no phantom shapes).
        let w = W::default();
        let mut p = player(0);
        p.state.on_ground = false;
        p.state.velocity = (0.0, -0.5, 0.0);
        p.physics_step(&w, None);
        assert!(p.state.position.1 < 63.6,
            "free fall {:?}", p.state.position);
    }

    #[test]
    fn bh_partial_collision_shapes() {
        // Slab: collide inside its half, free above it (the old
        // full-cube shape blocked the upper half too).
        let mut w = W::default();
        w.0.insert((0, 64, 0), "minecraft:oak_slab".into());
        let p = player(0);
        assert!(p.aabb_collides_at(&w, (0.5, 64.4, 0.5)));
        assert!(!p.aabb_collides_at(&w, (0.5, 64.6, 0.5)));
        assert!(p.on_ground_at(&w, (0.5, 64.5, 0.5)));
        // Top slab via state prop flips the half.
        assert_eq!(block_collision_boxes(
            "minecraft:oak_slab[type=top]").unwrap()[0][1], 0.5);
        assert!(block_collision_boxes(
            "minecraft:oak_slab[type=double]").is_none());
        assert!(block_collision_boxes(
            "minecraft:oak_double_slab").is_none());
        assert!(block_collision_boxes("minecraft:stone").is_none());
        // Stairs default north: upper quarter at -Z only.
        // Player half-width is 0.3, so centre z=0.75 still
        // overlaps the upper quarter (box z 0.45..1.05 vs
        // quarter z<=0.5); centre z=0.85 (box z>=0.55) is
        // the first clearly-free probe on the low side.
        let mut w = W::default();
        w.0.insert((0, 64, 0), "minecraft:oak_stairs".into());
        assert!(p.aabb_collides_at(&w, (0.5, 64.6, 0.25)));
        assert!(p.aabb_collides_at(&w, (0.5, 64.6, 0.75)));
        assert!(!p.aabb_collides_at(&w, (0.5, 64.6, 0.85)));
        // Carpet grounds at +1/16, touching is not colliding.
        let mut w = W::default();
        w.0.insert((0, 64, 0), "minecraft:white_carpet".into());
        assert!(p.on_ground_at(&w, (0.5, 64.0625, 0.5)));
        assert!(!p.aabb_collides_at(&w, (0.5, 64.0625, 0.5)));
        assert!(p.aabb_collides_at(&w, (0.5, 64.0, 0.5)));
        // Fence post is tall: grounds from the block below
        // and blocks a player whose feet are above its base.
        let mut w = W::default();
        w.0.insert((0, 63, 0), "minecraft:oak_fence".into());
        assert!(p.on_ground_at(&w, (0.5, 64.5, 0.5)));
        assert!(p.aabb_collides_at(&w, (0.5, 64.2, 0.5)));
        assert!(!p.aabb_collides_at(&w, (0.5, 64.6, 0.5)));
        // Chest inset 1/16: grazing the cell edge is free.
        let mut w = W::default();
        w.0.insert((1, 64, 0), "minecraft:chest".into());
        assert!(!p.aabb_collides_at(&w, (0.75, 64.0, 0.5)));
        assert!(p.aabb_collides_at(&w, (0.85, 64.0, 0.5)));
        assert!(!p.aabb_collides_at(&w, (1.5, 64.9, 0.5)));
        // Door panel thin; sign has no collision at all.
        let mut w = W::default();
        w.0.insert((0, 64, 0), "minecraft:oak_door".into());
        assert!(p.aabb_collides_at(&w, (0.5, 64.0, 0.1)));
        assert!(!p.aabb_collides_at(&w, (0.5, 64.0, 0.6)));
        let mut w = W::default();
        w.0.insert((0, 64, 0), "minecraft:oak_sign".into());
        assert!(!p.aabb_collides_at(&w, (0.5, 64.0, 0.5)));
        // Bed top at 9/16.
        let mut w = W::default();
        w.0.insert((0, 64, 0), "minecraft:red_bed".into());
        assert!(p.on_ground_at(&w, (0.5, 64.5625, 0.5)));
        assert!(!p.aabb_collides_at(&w, (0.5, 64.6, 0.5)));
    }

    #[test]
    fn bh_physics_step_up_slab_not_fence() {
        // Walking into a bottom slab steps up 0.5 (<= 0.6 step).
        let mut w = W::default();
        w.0.insert((0, 63, 0), "minecraft:stone".into());
        w.0.insert((1, 64, 0), "minecraft:oak_slab".into());
        let mut p = player(0);
        p.state.velocity = (0.5, 0.0, 0.0);
        p.physics_step(&w, None);
        assert!(p.state.position.1 > 64.4,
            "slab step-up {:?}", p.state.position);
        // Walking into a fence does not step or pass. The
        // neighbour-aware post is 6/16 wide, so its west face
        // is x=1.3125 and a 0.6-wide player stops with centre
        // x=1.0125; a 0.5 move from x=0.5 never reaches it
        // (destination box max x=1.3 is still free), so drive
        // a full block and require the stop at the post face.
        let mut w = W::default();
        w.0.insert((0, 63, 0), "minecraft:stone".into());
        w.0.insert((1, 64, 0), "minecraft:oak_fence".into());
        let mut p = player(0);
        p.state.velocity = (1.0, 0.0, 0.0);
        p.physics_step(&w, None);
        assert!(p.state.position.0 > 0.95
            && p.state.position.0 <= 1.02
            && p.state.position.1 < 64.1,
            "fence stop {:?}", p.state.position);
    }

    #[test]
    fn bh_set_flying_abilities_gate() {
        // Fresh spectator already flies (packet layer agrees).
        assert!(player(3).state.flying);
        assert!(player(3).abilities().flying);
        // Survival/adventure cannot be forced into flight.
        for mode in [0, 2] {
            let mut p = player(mode);
            assert!(!p.set_flying(true));
            assert!(!p.state.flying && !p.toggle_flight());
        }
        // Creative toggles both ways; spectator stays on.
        let mut p = player(1);
        assert!(p.toggle_flight() && p.state.flying);
        assert!(!p.toggle_flight() && !p.state.flying);
        let mut p = player(3);
        assert!(p.set_flying(false) && p.state.flying);
        assert!(p.toggle_flight() && p.state.flying);
    }

    #[test]
    fn bh_flight_change_report_and_fall_not_eaten() {
        // Repeated set_flying(false) is a no-op that must not
        // reset fall tracking (abilities-resync spam mid-fall).
        let mut p = player(0);
        p.fall_peak_y = Some(80.0);
        p.fall_airborne = true;
        let c = p.set_flying_change(false);
        assert!(!c.changed && !c.effective && !c.needs_abilities_resync);
        assert_eq!(p.fall_peak_y, Some(80.0));
        // Denied request: unchanged but client needs a resync.
        let c = p.set_flying_change(true);
        assert!(!c.changed && !c.effective && c.needs_abilities_resync);
        // Real creative on->off transition re-arms fall tracking.
        let mut p = player(1);
        assert!(p.set_flying_change(true).changed);
        p.fall_peak_y = Some(80.0);
        let c = p.set_flying_change(false);
        assert!(c.changed && c.was && !c.effective);
        assert_eq!(p.fall_peak_y, None);
        // Dead creative cannot start flying; spectator forced.
        p.dead = true;
        assert!(!p.set_flying_change(true).effective);
        let mut p = player(3);
        p.dead = true;
        assert!(p.set_flying_change(false).effective);
    }

    #[test]
    fn bh_eating_state_meta_refactor() {
        let mut p = player(0);
        p.blocking = true;
        p.bow_draw_tick = Some(3);
        let e = p.start_eating("minecraft:apple", 100).unwrap();
        assert_eq!(e.item_name, "minecraft:apple");
        assert!(!e.is_drink() && e.remaining_ticks(90) == 10);
        // Starting a use clears shield/bow; second start refused.
        assert!(!p.blocking && p.bow_draw_tick.is_none());
        assert!(p.start_eating("minecraft:bread", 200).is_none());
        assert!(p.use_item_meta().using_item);
        assert!(p.use_item_meta().eating);
        // Not due yet: take leaves it running; due: takes it.
        assert!(p.take_eating_if_due(99).is_none() && p.is_eating());
        assert!(p.take_eating_if_due(100).is_some() && !p.is_eating());
        // Potion drink: meta parsed once, item id is real.
        let e = p.start_drinking_potion(5, 50).unwrap();
        assert!(e.is_drink() && e.potion_aux == Some(5));
        assert_eq!(e.item_name, "minecraft:potion");
        assert_eq!(p.eating.as_ref().unwrap().0, "potion#5");
        assert!(e.due_with_release_grace(42) && !e.due(42));
        let cancelled = p.cancel_eating().unwrap();
        assert_eq!(cancelled.item_name, "minecraft:potion");
        assert!(p.cancel_eating().is_none());
        // Spectator/dead never start eating through here.
        let mut p = player(3);
        assert!(p.start_eating("minecraft:apple", 1).is_none());
        let mut p = player(0);
        p.dead = true;
        assert!(p.start_eating("minecraft:apple", 1).is_none());
    }

    #[test]
    fn bh_collision_name_only_defaults_fix() {
        // Wall decor / exact ids / flowers: no collision,
        // never a registry-solid full cube or head box.
        for name in [
            "minecraft:zombie_wall_head", "minecraft:wall_torch",
            "minecraft:oak_wall_sign", "minecraft:rail",
            "minecraft:torch", "minecraft:dandelion",
            "minecraft:poppy", "minecraft:pink_petals",
            "minecraft:brain_coral_wall_fan", "minecraft:snow",
        ] {
            assert_eq!(block_collision_boxes(name), Some(Vec::new()),
                "{name}");
        }
        assert!(block_collision_boxes("minecraft:snow_block").is_none());
        // Suffix families that used to fall through to full cube.
        assert_eq!(block_collision_boxes(
            "minecraft:copper_chest").unwrap()[0][4], 0.875);
        assert_eq!(block_collision_boxes(
            "minecraft:white_candle_cake").unwrap()[0][4], 0.5);
        assert_eq!(block_collision_boxes(
            "minecraft:copper_chain").unwrap()[0][3], 0.625);
        assert_eq!(block_collision_boxes(
            "minecraft:copper_lantern").unwrap()[0][4], 0.625);
        assert_eq!(block_collision_boxes(
            "minecraft:mud").unwrap()[0][4], 0.875);
        assert_eq!(block_collision_boxes(
            "minecraft:honey_block").unwrap()[0][0], 0.0625);
        // Bedrock props: top slab, east stairs, top trapdoor.
        assert_eq!(block_collision_boxes(
            "minecraft:oak_slab[top_slot_bit=1]").unwrap()[0][1], 0.5);
        assert_eq!(block_collision_boxes(
            "minecraft:oak_stairs[weirdo_direction=0]")
            .unwrap()[1][0], 0.5);
        assert_eq!(block_collision_boxes(
            "minecraft:oak_trapdoor[upside_down_bit=1]")
            .unwrap()[0][1], 0.8125);
        // Name-only defaults unchanged: bottom slab, closed
        // north door panel, closed bottom trapdoor.
        assert_eq!(block_collision_boxes(
            "minecraft:oak_slab").unwrap()[0][4], 0.5);
        assert_eq!(block_collision_boxes(
            "minecraft:oak_door").unwrap()[0][5], 0.1875);
        assert_eq!(block_collision_boxes(
            "minecraft:trapdoor").unwrap()[0][4], 0.1875);
    }

    #[test]
    fn bh_collision_phase1_state_shapes() {
        let boxes = |n: &str| block_collision_boxes(n).unwrap();
        // Slab: bottom / top / double (full-cube fallback).
        assert_eq!(boxes("minecraft:oak_slab")[0],
            [0.0, 0.0, 0.0, 1.0, 0.5, 1.0]);
        assert_eq!(boxes("minecraft:oak_slab[type=top]")[0],
            [0.0, 0.5, 0.0, 1.0, 1.0, 1.0]);
        assert!(block_collision_boxes(
            "minecraft:oak_slab[type=double]").is_none());
        // Stairs: upper quarter follows facing, top half flips.
        assert_eq!(boxes("minecraft:oak_stairs[facing=north]")[1],
            [0.0, 0.5, 0.0, 1.0, 1.0, 0.5]);
        assert_eq!(boxes("minecraft:oak_stairs[facing=south]")[1],
            [0.0, 0.5, 0.5, 1.0, 1.0, 1.0]);
        assert_eq!(boxes("minecraft:oak_stairs[facing=east]")[1],
            [0.5, 0.5, 0.0, 1.0, 1.0, 1.0]);
        assert_eq!(boxes("minecraft:oak_stairs[facing=west]")[1],
            [0.0, 0.5, 0.0, 0.5, 1.0, 1.0]);
        assert_eq!(boxes(
            "minecraft:oak_stairs[half=top,facing=east]")[0],
            [0.0, 0.5, 0.0, 1.0, 1.0, 1.0]);
        // Door: closed panel, open swung panel, east facing.
        assert_eq!(boxes("minecraft:oak_door")[0],
            [0.0, 0.0, 0.0, 1.0, 1.0, 0.1875]);
        assert_eq!(boxes("minecraft:oak_door[open=true]")[0],
            [0.0, 0.0, 0.0, 0.1875, 1.0, 1.0]);
        // Closed panel flush to the facing side, all four
        // ways (cont. 25): east/south used to reuse the
        // west/north strip.
        assert_eq!(boxes("minecraft:oak_door[facing=east]")[0],
            [0.8125, 0.0, 0.0, 1.0, 1.0, 1.0]);
        assert_eq!(boxes("minecraft:oak_door[facing=west]")[0],
            [0.0, 0.0, 0.0, 0.1875, 1.0, 1.0]);
        assert_eq!(boxes("minecraft:oak_door[facing=south]")[0],
            [0.0, 0.0, 0.8125, 1.0, 1.0, 1.0]);
        assert_eq!(boxes("minecraft:oak_door[facing=north]")[0],
            [0.0, 0.0, 0.0, 1.0, 1.0, 0.1875]);
        assert_eq!(boxes(
            "minecraft:oak_door[open_bit=1,facing=east]")[0],
            [0.0, 0.0, 0.0, 1.0, 1.0, 0.1875]);
        // Gate: facing rotates the closed panel (text and
        // Bedrock direction=), open is passable, in_wall is
        // deliberately unmodelled (same box; no offset
        // is guessed, phone test owed).
        let gate_ns = boxes("minecraft:oak_fence_gate");
        assert_eq!(gate_ns[0][0], 0.0);
        assert_eq!(gate_ns[0][2],
            tier_b_unverified::CURRENT_GATE_PANEL_INSET);
        let gate_ew = boxes(
            "minecraft:oak_fence_gate[direction=3]");
        assert_eq!(gate_ew[0][0],
            tier_b_unverified::CURRENT_GATE_PANEL_INSET);
        assert_eq!(gate_ew[0][2], 0.0);
        assert_eq!(boxes(
            "minecraft:oak_fence_gate[facing=west]"), gate_ew);
        assert!(boxes(
            "minecraft:oak_fence_gate[open_bit=1]").is_empty());
        assert_eq!(boxes(
            "minecraft:oak_fence_gate[in_wall_bit=1]"), gate_ns);
        // Trapdoor: closed bottom/top slab, open side panel.
        assert_eq!(boxes("minecraft:oak_trapdoor")[0][4], 0.1875);
        assert_eq!(boxes(
            "minecraft:oak_trapdoor[half=top]")[0][1], 0.8125);
        assert_eq!(boxes(
            "minecraft:oak_trapdoor[open=true,facing=east]")[0],
            [0.8125, 0.0, 0.0, 1.0, 1.0, 1.0]);
        assert_eq!(boxes(
            "minecraft:oak_trapdoor[open_bit=1]")[0][5], 0.1875);
        // Snow: formula + layer plumbing, both state spellings.
        assert!(boxes("minecraft:snow_layer[layers=1]").is_empty());
        assert!(boxes("minecraft:snow_layer[height=0]").is_empty());
        assert_eq!(boxes("minecraft:snow_layer[layers=2]")[0][4],
            0.125);
        assert_eq!(boxes("minecraft:snow_layer[layers=8]")[0][4],
            0.875);
        assert_eq!(boxes("minecraft:snow_layer[height=7]")[0][4],
            0.875);
        assert_eq!(boxes("minecraft:snow[height=3]")[0][4], 0.375);
    }

    #[test]
    fn bh_collision_tier_a_connection_predicates() {
        use ConnDir::*;
        // Fence: same wooden-ness, sturdy face (glass connects
        // when sturdy), aligned gate; exceptions never do.
        assert!(fence_connects_to("minecraft:oak_fence",
            "minecraft:spruce_fence", East, false));
        assert!(fence_connects_to("minecraft:oak_fence",
            "minecraft:bamboo_fence", East, false));
        assert!(!fence_connects_to("minecraft:oak_fence",
            "minecraft:nether_brick_fence", East, false));
        assert!(fence_connects_to(
            "minecraft:nether_brick_fence",
            "minecraft:nether_brick_fence", East, false));
        assert!(fence_connects_to("minecraft:oak_fence",
            "minecraft:glass", East, true));
        assert!(fence_connects_to("minecraft:oak_fence",
            "minecraft:stone", East, true));
        for exc in ["minecraft:oak_leaves", "minecraft:barrier",
                    "minecraft:carved_pumpkin",
                    "minecraft:jack_o_lantern",
                    "minecraft:melon_block", "minecraft:pumpkin",
                    "minecraft:red_shulker_box"] {
            assert!(is_connection_exception(exc), "{exc}");
            assert!(!fence_connects_to("minecraft:oak_fence",
                exc, East, true), "{exc}");
            assert!(!wall_connects_to(exc, East, true), "{exc}");
            assert!(!bars_pane_attaches_to(exc, true), "{exc}");
        }
        // Aligned gate: facing north beside an east neighbour;
        // misaligned (facing east there) does not connect.
        assert!(fence_connects_to("minecraft:oak_fence",
            "minecraft:oak_fence_gate[facing=north]",
            East, false));
        assert!(!fence_connects_to("minecraft:oak_fence",
            "minecraft:oak_fence_gate[facing=east]",
            East, false));
        assert!(wall_connects_to(
            "minecraft:oak_fence_gate[direction=2]",
            East, false));
        // Wall: walls, pane/bars, sturdy face; not fences
        // (derived candidate: fence face assumed non-sturdy).
        assert!(wall_connects_to(
            "minecraft:cobblestone_wall", North, false));
        assert!(wall_connects_to(
            "minecraft:glass_pane", North, false));
        assert!(wall_connects_to(
            "minecraft:iron_bars", North, false));
        assert!(!wall_connects_to(
            "minecraft:oak_fence", North, false));
        assert!(!wall_connects_to(
            "minecraft:oak_wall_sign", North, false));
        // Bars/pane: pane<->bars and walls connect; gate does
        // not (derived candidate, gate face non-sturdy).
        assert!(bars_pane_attaches_to(
            "minecraft:iron_bars", false));
        assert!(bars_pane_attaches_to(
            "minecraft:white_stained_glass_pane", false));
        assert!(bars_pane_attaches_to(
            "minecraft:cobblestone_wall", false));
        assert!(!bars_pane_attaches_to(
            "minecraft:oak_fence_gate[facing=north]", false));
        assert!(bars_pane_attaches_to("minecraft:glass", true));
    }

    #[test]
    fn bh_collision_wall_state_and_gate_in_wall() {
        use velors_world::level::BedrockWallSide::*;
        // Isolated wall: post raised, no sides.
        let s = wall_shape_state([false; 4], [false; 4],
            false, false, false);
        assert_eq!(s.sides, [None; 4]);
        assert!(s.post);
        // Straight low wall (n+s), nothing covering centre:
        // no post. Centre cover or override raises it.
        let straight = [true, false, true, false];
        let s = wall_shape_state(straight, [false; 4],
            false, false, false);
        assert_eq!(s.sides, [Low, None, Low, None]);
        assert!(!s.post);
        assert!(wall_shape_state(straight, [false; 4],
            false, false, true).post);
        assert!(wall_shape_state(straight, [false; 4],
            false, true, false).post);
        // Straight tall wall: no post even with centre cover.
        let s = wall_shape_state(straight,
            [true, false, true, false], false, false, true);
        assert_eq!(s.sides, [Tall, None, Tall, None]);
        assert!(!s.post);
        // Corner / asymmetric sides raise the post; a wall
        // above with a post always does.
        assert!(wall_shape_state(
            [true, true, false, false], [false; 4],
            false, false, false).post);
        assert!(wall_shape_state(straight, [false; 4],
            true, false, false).post);
        // Gate in_wall: wall along the panel span only.
        let air = "minecraft:air";
        let wall = "minecraft:cobblestone_wall";
        assert!(fence_gate_in_wall(
            "minecraft:oak_fence_gate[facing=north]",
            [air, wall, air, air]));
        assert!(!fence_gate_in_wall(
            "minecraft:oak_fence_gate[facing=north]",
            [wall, air, air, air]));
        assert!(fence_gate_in_wall(
            "minecraft:oak_fence_gate[direction=3]",
            [air, air, wall, air]));
        assert!(!fence_gate_in_wall(
            "minecraft:oak_fence_gate[direction=3]",
            [air, wall, air, air]));
    }

    #[test]
    fn bh_collision_common_cell_fast_path() {
        // Fast path must agree with the full table: air/fluid
        // empty, plain terrain full cube (`None`), including
        // the foreign-namespace spelling the table already
        // namespace-stripped for these names.
        for name in ["minecraft:air", "minecraft:water",
                     "minecraft:lava", "custom:air"] {
            assert_eq!(block_collision_boxes(name),
                       Some(Vec::new()), "{name}");
        }
        for name in ["minecraft:stone", "minecraft:dirt",
                     "minecraft:grass_block",
                     "minecraft:oak_log",
                     "minecraft:oak_leaves", "custom:stone"] {
            assert_eq!(block_collision_boxes(name), None,
                       "{name}");
        }
        // Look-alike partials are NOT fast-pathed.
        for name in ["soul_sand", "mud", "dirt_path",
                     "snow_layer", "oak_slab", "oak_stairs"] {
            assert_eq!(common_cell(name), None, "{name}");
            assert!(block_collision_boxes(name).is_some(),
                    "{name}");
        }
        // Suffix prefilter still rejects a foreign fence gate
        // and still admits the real gate/fence/wall/pane.
        assert_eq!(
            block_collision_boxes("custom:oak_fence_gate"),
            None);
        for name in ["minecraft:oak_fence_gate",
                     "minecraft:oak_fence",
                     "minecraft:cobblestone_wall",
                     "minecraft:glass_pane",
                     "minecraft:iron_bars"] {
            assert!(block_collision_boxes(name).is_some(),
                    "{name}");
        }
    }

    #[test]
    fn bh_collision_tier_b_unverified_post_only() {
        // Bare neighbour-less API stays post-only at current
        // numbers; arms + narrowed fence post live only on
        // the neighbour-aware path (next test), at Tier-B
        // candidate numbers (Phase 2 gate not satisfied,
        // cached-collision.nbt missing).
        let fence = block_collision_boxes(
            "minecraft:oak_fence").unwrap();
        assert_eq!(fence.len(), 1);
        assert_eq!(fence[0][0],
            tier_b_unverified::CURRENT_FENCE_WALL_POST_INSET);
        assert_eq!(fence[0][4],
            tier_b_unverified::CURRENT_POST_HEIGHT);
        assert!(tier_b_unverified::CANDIDATE_FENCE_POST_WIDTH
            < 1.0 - 2.0
                * tier_b_unverified::CURRENT_FENCE_WALL_POST_INSET);
        for name in ["minecraft:cobblestone_wall",
                     "minecraft:glass_pane",
                     "minecraft:iron_bars"] {
            assert_eq!(block_collision_boxes(name).unwrap().len(),
                1, "{name}");
        }
    }

    #[test]
    fn bh_collision_props_carrying_api() {
        // NOT RUN by the lane that added this (no cargo);
        // supervisor build + EXBY phone test still owed.
        // Unknown vs known-empty are distinct, honestly:
        // unknown = not decoded (defaults are guesses),
        // known-empty = decoded, no props.
        let unknown = BlockStateProps::unknown();
        assert!(!unknown.is_known());
        assert_eq!(unknown, BlockStateProps::default());
        assert_eq!(unknown.get("height"), None);
        let known_empty = BlockStateProps::known(
            Vec::<(String, String)>::new());
        assert!(known_empty.is_known());
        assert!(known_empty.pairs().is_empty());
        assert_ne!(unknown, known_empty);
        // Duplicate keys: first wins, as embedded parsing.
        let dup = BlockStateProps::from_str_pairs(
            &[("height", "7"), ("height", "0")]);
        assert_eq!(dup.get("height"), Some("7"));
        assert_eq!(dup.get("open_bit"), None);
        // Snow: bare name + carried height=7 is 8 layers;
        // unknown / known-empty keep the 1-layer default
        // (empty shape), for different stated reasons.
        let snow8 = BlockStateProps::from_str_pairs(
            &[("height", "7")]);
        assert_eq!(block_collision_boxes_with_props(
            "minecraft:snow_layer", &snow8).unwrap()[0][4],
            0.875);
        assert!(block_collision_boxes_with_props(
            "minecraft:snow_layer", &unknown)
            .unwrap().is_empty());
        assert!(block_collision_boxes_with_props(
            "minecraft:snow_layer", &known_empty)
            .unwrap().is_empty());
        // Known props are authoritative over embedded name
        // props; unknown preserves embedded parsing exactly.
        assert_eq!(block_collision_boxes_with_props(
            "minecraft:snow_layer[height=0]", &snow8)
            .unwrap()[0][4], 0.875);
        assert!(block_collision_boxes_with_props(
            "minecraft:snow_layer[height=7]", &known_empty)
            .unwrap().is_empty());
        assert_eq!(block_collision_boxes_with_props(
            "minecraft:snow_layer[height=7]", &unknown),
            block_collision_boxes(
                "minecraft:snow_layer[height=7]"));
        // Gate: carried direction=3 rotates the closed
        // panel (Tier-B-unverified inset), open_bit=1 is
        // passable, in_wall_bit still changes nothing.
        let gate_ew = block_collision_boxes_with_props(
            "minecraft:oak_fence_gate",
            &BlockStateProps::from_str_pairs(
                &[("direction", "3")])).unwrap();
        assert_eq!(gate_ew[0][0],
            tier_b_unverified::CURRENT_GATE_PANEL_INSET);
        assert_eq!(gate_ew[0][2], 0.0);
        assert!(block_collision_boxes_with_props(
            "minecraft:oak_fence_gate",
            &BlockStateProps::from_str_pairs(
                &[("open_bit", "1")])).unwrap().is_empty());
        assert_eq!(block_collision_boxes_with_props(
            "minecraft:oak_fence_gate",
            &BlockStateProps::from_str_pairs(
                &[("in_wall_bit", "1")])),
            block_collision_boxes("minecraft:oak_fence_gate"));
        // Slab / stairs / door / trapdoor carried props.
        assert_eq!(block_collision_boxes_with_props(
            "minecraft:oak_slab",
            &BlockStateProps::from_str_pairs(
                &[("top_slot_bit", "1")])).unwrap()[0][1],
            0.5);
        assert_eq!(block_collision_boxes_with_props(
            "minecraft:oak_stairs",
            &BlockStateProps::from_str_pairs(
                &[("weirdo_direction", "0")])).unwrap()[1][0],
            0.5);
        assert_eq!(block_collision_boxes_with_props(
            "minecraft:oak_door",
            &BlockStateProps::from_str_pairs(
                &[("open_bit", "1"), ("facing", "east")]))
            .unwrap()[0], [0.0, 0.0, 0.0, 1.0, 1.0, 0.1875]);
        assert_eq!(block_collision_boxes_with_props(
            "minecraft:oak_trapdoor",
            &BlockStateProps::from_str_pairs(
                &[("upside_down_bit", "1")])).unwrap()[0][1],
            0.8125);
        // Props alone never invent Tier-B arms in this bare
        // API: fence stays the single post box at the
        // unverified current inset (arms need neighbours,
        // see `connected_collision_boxes`).
        let fence = block_collision_boxes_with_props(
            "minecraft:oak_fence",
            &BlockStateProps::from_str_pairs(
                &[("east", "true"), ("west", "true")]))
            .unwrap();
        assert_eq!(fence.len(), 1);
        assert_eq!(fence[0][0],
            tier_b_unverified::CURRENT_FENCE_WALL_POST_INSET);
    }

    #[test]
    fn bh_collision_props_tier_a_predicates() {
        use ConnDir::*;
        // Gate facing from carried props on a bare name.
        let north = BlockStateProps::from_str_pairs(
            &[("direction", "2")]);
        let east = BlockStateProps::from_str_pairs(
            &[("facing", "east")]);
        assert_eq!(fence_gate_facing_with_props(
            "minecraft:oak_fence_gate", &north),
            Some(North));
        assert_eq!(fence_gate_facing_with_props(
            "minecraft:oak_fence_gate", &east), Some(East));
        assert_eq!(fence_gate_facing_with_props(
            "minecraft:oak_fence_gate",
            &BlockStateProps::unknown()), None);
        // Aligned gate via props: north-facing gate beside
        // an east neighbour connects; east-facing does not.
        // Tier-A predicates otherwise unchanged.
        assert!(fence_connects_to_with_props(
            "minecraft:oak_fence", "minecraft:oak_fence_gate",
            &north, East, false));
        assert!(!fence_connects_to_with_props(
            "minecraft:oak_fence", "minecraft:oak_fence_gate",
            &east, East, false));
        assert!(wall_connects_to_with_props(
            "minecraft:oak_fence_gate", &north, East, false));
        assert!(!wall_connects_to_with_props(
            "minecraft:oak_fence_gate", &east, East, false));
        assert!(fence_connects_to(
            "minecraft:oak_fence", "minecraft:glass",
            East, true));
        assert!(bars_pane_attaches_to(
            "minecraft:cobblestone_wall", false));
        // in_wall derivation from carried gate facing:
        // east-facing panel spans Z, wall north counts.
        let air = "minecraft:air";
        let wall = "minecraft:cobblestone_wall";
        assert!(fence_gate_in_wall_with_props(
            "minecraft:oak_fence_gate", &east,
            [wall, air, air, air]));
        assert!(!fence_gate_in_wall_with_props(
            "minecraft:oak_fence_gate", &east,
            [air, wall, air, air]));
    }

    #[test]
    fn bh_collision_connected_arms_live_caller() {
        // NOT RUN by this lane (no cargo); supervisor build +
        // EXBY phone test owed. Arms are Tier-B candidates.
        let p = player(0);
        // Fence line along +X: east/west arms block a player
        // beside the arm where neither post reaches; an
        // isolated fence at the same spot does not. Posts are
        // 6/16 wide (x 0.3125..0.6875 and 1.3125..1.6875), so
        // the discriminating centre is x=1.0: player box
        // x 0.7..1.3 touches neither post, only the arms
        // (centre x=0.95 would graze the first post itself).
        let mut w = W::default();
        w.0.insert((0, 64, 0), "minecraft:oak_fence".into());
        w.0.insert((1, 64, 0), "minecraft:oak_fence".into());
        assert!(p.aabb_collides_at(&w, (1.0, 64.0, 0.5)));
        let mut w = W::default();
        w.0.insert((0, 64, 0), "minecraft:oak_fence".into());
        assert!(!p.aabb_collides_at(&w, (1.0, 64.0, 0.5)));
        // Sturdy stone neighbour earns an arm; glass does
        // not (glass face is not sturdy for connection).
        // Narrow probe box touches neither neighbour cube.
        let mut w = W::default();
        w.0.insert((0, 64, 0), "minecraft:oak_fence".into());
        w.0.insert((1, 64, 0), "minecraft:stone".into());
        assert!(aabb_collides(&w, 0, 0.9, 64.0, 0.5, 1.8, 0.2));
        let mut w = W::default();
        w.0.insert((0, 64, 0), "minecraft:oak_fence".into());
        w.0.insert((1, 64, 0), "minecraft:glass".into());
        assert!(!aabb_collides(&w, 0, 0.9, 64.0, 0.5, 1.8, 0.2));
        // Straight wall (n+s): no post column, so a player
        // grazing x=0.7.. misses the 6/16 arms; isolated
        // wall post (8/16) reaches that spot.
        let mut w = W::default();
        for z in -1..=1 {
            w.0.insert((0, 64, z),
                       "minecraft:cobblestone_wall".into());
        }
        assert!(!p.aabb_collides_at(&w, (1.0, 64.0, 0.5)));
        assert!(p.aabb_collides_at(&w, (0.5, 64.0, 0.5)));
        let mut w = W::default();
        w.0.insert((0, 64, 0),
                   "minecraft:cobblestone_wall".into());
        assert!(p.aabb_collides_at(&w, (1.0, 64.0, 0.5)));
        // Pane arm blocks where the centre post cannot.
        let mut w = W::default();
        w.0.insert((0, 64, 0), "minecraft:glass_pane".into());
        w.0.insert((1, 64, 0), "minecraft:glass_pane".into());
        assert!(p.aabb_collides_at(&w, (0.95, 64.0, 0.5)));
        let mut w = W::default();
        w.0.insert((0, 64, 0), "minecraft:glass_pane".into());
        assert!(!p.aabb_collides_at(&w, (0.95, 64.0, 0.5)));
    }

    #[test]
    fn bh_physics_grounded_probe_state_aware() {
        // Regression: the grounded probe inside
        // `physics_step_impl` was name-only, so state-aware
        // movement landed on 8-layer snow but grounded
        // reverted to the 1-layer default. NOT RUN by this
        // lane (no cargo).
        use std::borrow::Cow;
        struct SnowPropsWorld;
        impl BlockAccess for SnowPropsWorld {
            fn block_name(&self, x: i32, y: i32, z: i32,
                          _dim: i32) -> Cow<'_, str> {
                if (x, y, z) == (0, 64, 0) {
                    Cow::Borrowed("minecraft:snow_layer")
                } else {
                    Cow::Borrowed("minecraft:air")
                }
            }
            fn surface_height(&self, _x: i32, _z: i32,
                              _dim: i32) -> i32 {
                64
            }
        }
        impl StateAwareBlockAccess for SnowPropsWorld {
            fn block_state_props(
                &self, x: i32, y: i32, z: i32, _dim: i32,
            ) -> BlockStateProps {
                if (x, y, z) == (0, 64, 0) {
                    BlockStateProps::from_str_pairs(
                        &[("height", "7")])
                } else {
                    BlockStateProps::known(
                        Vec::<(String, String)>::new())
                }
            }
        }
        let world = SnowPropsWorld;
        let mut p = player(0);
        p.state.position = (0.5, 64.875, 0.5);
        p.state.velocity = (0.0, 0.0, 0.0);
        p.state.on_ground = true;
        p.physics_step_state_aware(&world, None);
        assert!(p.state.on_ground,
                "8-layer snow must ground via props: {:?}",
                p.state.position);
        // Name-only path keeps the 1-layer default guess.
        let mut p = player(0);
        p.state.position = (0.5, 64.875, 0.5);
        p.state.velocity = (0.0, 0.0, 0.0);
        p.state.on_ground = true;
        p.physics_step(&world, None);
        assert!(!p.state.on_ground,
                "name-only snow default must not ground");
    }

    #[test]
    fn bh_collision_state_aware_query_seam() {
        use std::borrow::Cow;
        // One snow cell at the origin; the world carries
        // height=7 props for it. Name-only scan sees the
        // 1-layer default (no collision); the state-aware
        // scan sees 8 layers and collides.
        struct SnowWorld;
        impl BlockAccess for SnowWorld {
            fn block_name(&self, x: i32, y: i32, z: i32,
                          _dim: i32) -> Cow<'_, str> {
                if (x, y, z) == (0, 0, 0) {
                    Cow::Borrowed("minecraft:snow_layer")
                } else {
                    Cow::Borrowed("minecraft:air")
                }
            }
            fn surface_height(&self, _x: i32, _z: i32,
                              _dim: i32) -> i32 {
                0
            }
        }
        impl StateAwareBlockAccess for SnowWorld {
            fn block_state_props(
                &self, x: i32, y: i32, z: i32, _dim: i32,
            ) -> BlockStateProps {
                if (x, y, z) == (0, 0, 0) {
                    BlockStateProps::from_str_pairs(
                        &[("height", "7")])
                } else {
                    BlockStateProps::known(
                        Vec::<(String, String)>::new())
                }
            }
        }
        // An impl that overrides nothing stays unknown:
        // honest defaults, never known-empty.
        struct NameOnlyWorld;
        impl BlockAccess for NameOnlyWorld {
            fn block_name(&self, _x: i32, _y: i32, _z: i32,
                          _dim: i32) -> Cow<'_, str> {
                Cow::Borrowed("minecraft:snow_layer")
            }
            fn surface_height(&self, _x: i32, _z: i32,
                              _dim: i32) -> i32 {
                0
            }
        }
        impl StateAwareBlockAccess for NameOnlyWorld {}
        assert!(!NameOnlyWorld
            .block_state_props(0, 0, 0, 0).is_known());
        let world = SnowWorld;
        assert!(!aabb_collides(
            &world, 0, 0.5, 0.5, 0.5, 1.8, 0.6));
        assert!(aabb_collides_state_aware(
            &world, 0, 0.5, 0.5, 0.5, 1.8, 0.6));
        assert!(!aabb_collides_state_aware(
            &NameOnlyWorld, 0, 0.5, 0.5, 0.5, 1.8, 0.6));
    }

    #[test]
    fn bh_wave5_props_spelling_and_strict_state() {
        // NOT RUN by this lane (no cargo); supervisor build
        // + EXBY phone test owed. Namespaced / case-variant
        // keys and values are the same decoded state.
        let top_slab = BlockStateProps::from_str_pairs(
            &[("minecraft:vertical_half", "Top")]);
        assert_eq!(block_collision_boxes_with_props(
            "minecraft:oak_slab", &top_slab).unwrap()[0][1],
            0.5);
        assert_eq!(top_slab.get("VERTICAL_HALF"), Some("Top"));
        assert_eq!(block_collision_boxes(
            "minecraft:oak_slab[ Minecraft:Vertical_Half = TOP ]")
            .unwrap()[0][1], 0.5);
        // Boolean spellings open; malformed values do not.
        for v in ["1", "true", "True", "TRUE"] {
            assert!(block_collision_boxes_with_props(
                "minecraft:oak_fence_gate",
                &BlockStateProps::from_str_pairs(
                    &[("open_bit", v)])).unwrap().is_empty(),
                "open_bit={v}");
        }
        for v in ["0", "false", "yes", "2", ""] {
            assert!(!block_collision_boxes_with_props(
                "minecraft:oak_fence_gate",
                &BlockStateProps::from_str_pairs(
                    &[("open_bit", v)])).unwrap().is_empty(),
                "open_bit={v}");
        }
        // Strict integers: float/NaN/inf state is malformed
        // and defaults, never a NaN-height snow box.
        for bad in ["NaN", "inf", "2.5", "1e2", ""] {
            let boxes = block_collision_boxes(&format!(
                "minecraft:snow_layer[layers={bad}]")).unwrap();
            assert!(boxes.is_empty(), "layers={bad}: {boxes:?}");
        }
        // Malformed layers falls through to valid height.
        assert_eq!(block_collision_boxes(
            "minecraft:snow_layer[layers=NaN,height=7]")
            .unwrap()[0][4], 0.875);
        // Out-of-range integers clamp to real layer range.
        assert_eq!(block_collision_boxes(
            "minecraft:snow_layer[height=99]").unwrap()[0][4],
            0.875);
        assert!(block_collision_boxes(
            "minecraft:snow_layer[height=-3]").unwrap().is_empty());
        // Corrupt i64 extremes clamp, never overflow the
        // height+1 (cont. 25).
        assert_eq!(block_collision_boxes(
            "minecraft:snow_layer[height=9223372036854775807]")
            .unwrap()[0][4], 0.875);
        assert!(block_collision_boxes(
            "minecraft:snow_layer[height=-9223372036854775808]")
            .unwrap().is_empty());
        // Gate direction is strict too; case-variant text
        // facing still rotates the panel.
        assert_eq!(fence_gate_facing(
            "minecraft:oak_fence_gate[direction=3.0]"), None);
        assert_eq!(fence_gate_facing(
            "minecraft:oak_fence_gate[facing=EAST]"),
            Some(ConnDir::East));
        // cardinal_direction drives door/trapdoor/stairs
        // text facing; numeric door direction is not
        // guessed (default north panel stays).
        assert_eq!(block_collision_boxes(
            "minecraft:oak_door[cardinal_direction=east]")
            .unwrap()[0], [0.8125, 0.0, 0.0, 1.0, 1.0, 1.0]);
        assert_eq!(block_collision_boxes(
            "minecraft:oak_door[direction=3]").unwrap()[0],
            [0.0, 0.0, 0.0, 1.0, 1.0, 0.1875]);
        assert_eq!(block_collision_boxes(
            "minecraft:oak_trapdoor[open_bit=1,\
             minecraft:cardinal_direction=south]")
            .unwrap()[0][2], 0.8125);
        assert_eq!(block_collision_boxes(
            "minecraft:oak_stairs[cardinal_direction=west]")
            .unwrap()[1], [0.0, 0.5, 0.0, 0.5, 1.0, 1.0]);
    }

    #[test]
    fn bh_wave5_pose_height_and_invalid_queries() {
        // Sneaking (1.5) under a top slab at 65.5..66 is
        // free; standing (1.8) collides. Probes previously
        // always used standing height.
        let mut w = W::default();
        w.0.insert((0, 65, 0),
                   "minecraft:oak_slab[type=top]".into());
        let mut p = player(0);
        assert_eq!(p.collision_height(), 1.8);
        assert!(p.aabb_collides_at(&w, (0.5, 64.0, 0.5)));
        p.state.sneaking = true;
        assert_eq!(p.collision_height(), 1.5);
        assert!(!p.aabb_collides_at(&w, (0.5, 64.0, 0.5)));
        p.swimming = true;
        assert_eq!(p.collision_height(), 0.6);
        // Invalid positions: collides fail-closed, grounded
        // never, spectator still noclips.
        let p = player(0);
        for pos in [(f32::NAN, 64.0, 0.5),
                    (0.5, f32::INFINITY, 0.5),
                    (0.5, 64.0, f32::NEG_INFINITY)] {
            assert!(p.aabb_collides_at(&w, pos), "{pos:?}");
            assert!(!p.on_ground_at(&w, pos), "{pos:?}");
        }
        let spec = player(3);
        assert!(!spec.aabb_collides_at(
            &w, (f32::NAN, 64.0, 0.5)));
        // Free-function query guard: absurd dimensions /
        // coordinates fail closed without scanning.
        assert!(aabb_collides(&w, 0, f64::NAN, 64.0, 0.5,
                              1.8, 0.6));
        assert!(aabb_collides(&w, 0, 0.5, 64.0, 0.5,
                              1.8, 1.0e9));
        assert!(aabb_collides(&w, 0, 0.5, 64.0, 0.5,
                              -1.0, 0.6));
        assert!(aabb_collides(&w, 0, 1.0e12, 64.0, 0.5,
                              1.8, 0.6));
    }

    #[test]
    fn bh_wave5_physics_nonfinite_guards() {
        let w = W::default();
        // Non-finite velocity zeroes instead of poisoning
        // the shape scan; position stays finite.
        let mut p = player(0);
        p.state.on_ground = false;
        p.state.velocity = (f32::NAN, f32::INFINITY, 0.0);
        let pos = p.physics_step(&w, None);
        assert!(pos.0.is_finite() && pos.1.is_finite()
            && pos.2.is_finite(), "{pos:?}");
        // Absurd stored velocity is capped per tick.
        let mut p = player(0);
        p.state.on_ground = false;
        p.state.velocity = (1.0e30, 0.0, 0.0);
        let pos = p.physics_step(&w, None);
        assert!(pos.0 <= 0.5 + MAX_MOVE_PER_PACKET as f32 + 0.1,
                "{pos:?}");
        // Non-finite position: step refused, velocity
        // zeroed, never grounded, no scan hang.
        let mut p = player(0);
        p.state.position = (f32::NAN, 64.0, 0.5);
        p.state.velocity = (1.0, 1.0, 1.0);
        let pos = p.physics_step(&w, None);
        assert!(pos.0.is_nan());
        assert_eq!(p.state.velocity, (0.0, 0.0, 0.0));
        assert!(!p.state.on_ground);
    }

    #[test]
    fn bh_wave5_cached_collision_phase2_contract() {
        use cached_collision_phase2::*;
        // Honest today-state: gate not satisfied, default
        // and every partial evidence state stay false.
        assert!(!GATE_SATISFIED);
        assert_eq!(ORACLE_FILE, "cached-collision.nbt");
        assert!(!Phase2Evidence::default().gate_satisfied());
        for partial in [
            Phase2Evidence { oracle_dump_present: true,
                             ..Default::default() },
            Phase2Evidence { oracle_dump_present: true,
                             all_required_probes_covered: true,
                             constants_rederived_from_dump: true,
                             phone_verdict_recorded: false },
            Phase2Evidence { oracle_dump_present: true,
                             all_required_probes_covered: true,
                             constants_rederived_from_dump: false,
                             phone_verdict_recorded: true },
        ] {
            assert!(!partial.gate_satisfied(), "{partial:?}");
        }
        assert!(Phase2Evidence {
            oracle_dump_present: true,
            all_required_probes_covered: true,
            constants_rederived_from_dump: true,
            phone_verdict_recorded: true,
        }.gate_satisfied());
        // Required probes name the unmodelled geometry too.
        assert!(REQUIRED_PROBES.iter()
            .any(|p| p.contains("four fences")));
        assert!(REQUIRED_PROBES.iter()
            .any(|p| p.contains("in_wall")));
        assert!(REQUIRED_PROBES.iter()
            .any(|p| p.contains("hinge")));
        // Candidate-box form validation (not truth): the
        // current Tier-B shapes pass, malformed dumps fail.
        assert!(validate_candidate_boxes(&[]).is_ok());
        assert!(validate_candidate_boxes(
            &block_collision_boxes("minecraft:oak_fence")
                .unwrap()).is_ok());
        for bad in [
            vec![[0.0, 0.0, 0.0, f64::NAN, 1.0, 1.0]],
            vec![[0.5, 0.0, 0.0, 0.5, 1.0, 1.0]],
            vec![[-0.1, 0.0, 0.0, 0.5, 1.0, 1.0]],
            vec![[0.0, 0.0, 0.0, 1.0, 1.6, 1.0]],
            vec![[0.0, 1.0, 0.0, 1.0, 0.5, 1.0]],
        ] {
            assert!(validate_candidate_boxes(&bad).is_err(),
                    "{bad:?}");
        }
        // Tier-B numbers did not move in wave 5.
        assert_eq!(tier_b_unverified::CURRENT_POST_HEIGHT, 1.5);
        assert_eq!(
            tier_b_unverified::CANDIDATE_FENCE_POST_WIDTH,
            0.375);
    }

    #[test]
    fn f22_max_scale_player_aabb_not_fail_closed() {
        // Scale clamps to 16, so the tallest legitimate
        // standing box is 9.6 x 28.8: it must scan, not
        // hit the absurd-box fail-closed arm (which also
        // grounded the player in open air).
        let mut p = player(0);
        p.state.attr_overrides.insert("scale".into(), 16.0);
        p.on_attribute_updated("scale");
        assert_eq!(p.dimensions, (9.6, 28.8));
        assert!((p.collision_height() - 28.8).abs() < 1e-9);
        let empty = W::default();
        assert!(!p.aabb_collides_at(&empty, (0.5, 64.0, 0.5)));
        assert!(!p.on_ground_at(&empty, (0.5, 64.0, 0.5)));
        // A block inside the tall box still collides.
        let mut w = W::default();
        w.0.insert((0, 90, 0), "minecraft:stone".into());
        assert!(p.aabb_collides_at(&w, (0.5, 64.0, 0.5)));
        // Past the legitimate maxima the guard still
        // fails closed without scanning.
        assert!(aabb_collides(&empty, 0, 0.5, 64.0, 0.5,
                              33.0, 0.6));
        assert!(aabb_collides(&empty, 0, 0.5, 64.0, 0.5,
                              1.8, 17.0));
    }

    #[test]
    fn corrupt_dimensions_do_not_scan_absurd_box() {
        // `dimensions` is public and only refreshed by the
        // scale update: a direct/restored absurd write used
        // to size the physics shape scan and the survival
        // body scan directly (reserves capped, loops not),
        // hanging the tick on billions of cells. Both paths
        // must refuse instead, like a corrupt position.
        let w = W::default();
        for dims in [(1.0e9, 1.0e9), (f64::NAN, 1.8),
                     (0.6, f64::INFINITY), (-0.6, 1.8),
                     (0.6, 0.0)] {
            let mut p = player(0);
            p.dimensions = dims;
            p.state.velocity = (1.0, 0.0, 0.0);
            let pos = p.physics_step(&w, None);
            assert_eq!(pos, (0.5, 64.0, 0.5), "{dims:?}");
            assert_eq!(p.state.velocity, (0.0, 0.0, 0.0),
                       "{dims:?}");
            assert!(!p.state.on_ground, "{dims:?}");
            // Survival tick returns (no scan) and drops the
            // queued fall / exhaustion anchor.
            p.last_fall_damage = 7;
            p.last_exhaustion_pos = Some((0.5, 64.0, 0.5));
            let _ = p.tick_survival(
                &w, 2, SurvivalRules::default());
            assert_eq!(p.last_fall_damage, 0, "{dims:?}");
            assert!(p.last_exhaustion_pos.is_none(), "{dims:?}");
        }
        // Void damage still fires under corrupt dimensions.
        let mut p = player(0);
        p.dimensions = (1.0e9, 1.0e9);
        p.state.position = (0.5, -200.0, 0.5);
        let tick = p.tick_survival(
            &w, 2, SurvivalRules::default());
        assert!(tick.events.iter().any(|e| matches!(
            e, SurvivalEvent::Damage { cause: "void", .. })));
        // Spectator noclip is not frozen by the guard.
        let mut spec = player(3);
        spec.dimensions = (1.0e9, 1.0e9);
        spec.state.velocity = (0.5, 0.0, 0.0);
        assert!(spec.physics_step(&w, None).0 > 0.5);
    }

    #[test]
    fn copper_bars_collide_as_bars_not_full_cube() {
        // Regression: the copper bars family is newer than
        // the vendored Velors bars/pane table (iron_bars +
        // panes only), so every variant fell through the
        // shape table to `None` -- a full cube wherever the
        // registry flags it solid, suffocating like stone,
        // with no connection arm from a wall / pane /
        // neighbouring bars cell.
        let iron = block_collision_boxes("minecraft:iron_bars");
        assert!(iron.is_some());
        for name in [
            "copper_bars", "exposed_copper_bars",
            "weathered_copper_bars", "oxidized_copper_bars",
            "waxed_copper_bars", "waxed_exposed_copper_bars",
            "waxed_weathered_copper_bars",
            "minecraft:waxed_oxidized_copper_bars",
        ] {
            assert_eq!(block_collision_boxes(name), iron,
                       "{name}");
            assert!(!is_suffocating_block(name), "{name}");
            assert!(bars_pane_attaches_to(name, false),
                    "{name}");
            assert!(wall_connects_to(
                name, ConnDir::North, false), "{name}");
        }
        // Exact membership: invented / foreign look-alikes
        // stay unclaimed, like the fence table.
        for name in ["foo_copper_bars", "custom:copper_bars",
                     "minecraft:copper_bars_extra"] {
            assert_eq!(block_collision_boxes(name), None,
                       "{name}");
            assert!(!bars_pane_attaches_to(name, false),
                    "{name}");
        }
        // Live scan: a lone copper bars cell blocks only
        // its post -- a player beside the post (inside the
        // cell, clear of the post box) does not collide,
        // where the old full-cube fallback did. A second
        // bars cell to the east grows the connecting arm
        // into that same spot.
        let mut lone = W::default();
        lone.0.insert((0, 64, 0),
                      "minecraft:copper_bars".into());
        assert!(aabb_collides(&lone, 0, 0.5, 64.0, 0.5,
                              1.8, 0.6));
        assert!(!aabb_collides(&lone, 0, 0.9, 64.0, 0.5,
                               1.8, 0.6));
        let mut pair = W::default();
        pair.0.insert((0, 64, 0),
                      "minecraft:copper_bars".into());
        pair.0.insert((1, 64, 0),
                      "minecraft:exposed_copper_bars".into());
        assert!(aabb_collides(&pair, 0, 0.9, 64.0, 0.5,
                              1.8, 0.6));
    }

    #[test]
    fn oxidised_lightning_rods_collide_as_rods_not_full_cubes() {
        // Regression: only the plain `lightning_rod` was
        // in the shape table, so the Copper Age oxidised /
        // waxed variants fell through to `None` -- a full
        // cube wherever the registry flags them solid,
        // suffocating like stone instead of the plain
        // rod's thin post.
        let plain = block_collision_boxes(
            "minecraft:lightning_rod");
        assert!(plain.is_some());
        for name in [
            "exposed_lightning_rod",
            "weathered_lightning_rod",
            "oxidized_lightning_rod",
            "waxed_lightning_rod",
            "waxed_exposed_lightning_rod",
            "waxed_weathered_lightning_rod",
            "minecraft:waxed_oxidized_lightning_rod",
        ] {
            assert_eq!(block_collision_boxes(name), plain,
                       "{name}");
            assert!(!is_suffocating_block(name), "{name}");
        }
        // Exact membership: invented look-alikes stay
        // unclaimed, like the plain rod before them.
        for name in ["foo_lightning_rod",
                     "minecraft:lightning_rod_extra"] {
            assert_eq!(block_collision_boxes(name), None,
                       "{name}");
        }
        // Live scan: a lone oxidised rod blocks only its
        // post -- a player beside the post (inside the
        // cell, clear of the post box) does not collide,
        // where the old full-cube fallback did.
        let mut w = W::default();
        w.0.insert((0, 64, 0),
                   "minecraft:oxidized_lightning_rod".into());
        assert!(aabb_collides(&w, 0, 0.5, 64.0, 0.5,
                              1.8, 0.6));
        assert!(!aabb_collides(&w, 0, 0.9, 64.0, 0.5,
                               1.8, 0.6));
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod tests_filler_player_pure {
    use super::*;

    fn close(actual: Option<f64>, expected: f64) {
        let v = actual.expect("expected Some velocity");
        assert!((v - expected).abs() < 1e-12,
                "{v} != {expected}");
    }

    #[test]
    fn filler_bubble_column_drag_steps_and_clamps() {
        // In-column soul sand steps up 0.06/tick toward 0.7.
        close(bubble_column_drag_vy(0.0, "minecraft:soul_sand", false), 0.06);
        close(bubble_column_drag_vy(0.69, "soul_sand", false), 0.7);
        // Already past the cap clamps back down to it.
        close(bubble_column_drag_vy(2.0, "soul_sand", false), 0.7);
        // Surface exit steps 0.1/tick toward the 1.8 boost cap.
        close(bubble_column_drag_vy(0.0, "soul_sand", true), 0.1);
        close(bubble_column_drag_vy(1.75, "soul_sand", true), 1.8);
        // Magma steps down 0.03/tick toward -0.7 (surface -0.9).
        close(bubble_column_drag_vy(0.0, "minecraft:magma_block", false), -0.03);
        close(bubble_column_drag_vy(-0.29, "magma_block", false), -0.3);
        close(bubble_column_drag_vy(-2.0, "magma_block", false), -0.3);
        close(bubble_column_drag_vy(-0.88, "magma_block", true), -0.9);
        // Embedded state is not part of the block identity.
        close(bubble_column_drag_vy(0.0, "minecraft:soul_sand[x=1]", false), 0.06);
        // Non-finite vy is corrupt state, sanitised to
        // rest before the step: NaN must not snap to the
        // cap and an opposite-sign infinity must not
        // survive into the caller's velocity.
        close(bubble_column_drag_vy(f64::NAN, "soul_sand", false), 0.06);
        close(bubble_column_drag_vy(f64::NEG_INFINITY, "soul_sand", false), 0.06);
        close(bubble_column_drag_vy(f64::INFINITY, "soul_sand", true), 0.1);
        close(bubble_column_drag_vy(f64::NAN, "magma_block", false), -0.03);
        close(bubble_column_drag_vy(f64::INFINITY, "magma_block", false), -0.03);
        close(bubble_column_drag_vy(f64::NEG_INFINITY, "magma_block", true), -0.03);
        // Orphan column: neither block below means no drag.
        assert_eq!(bubble_column_drag_vy(0.0, "minecraft:stone", false), None);
        assert_eq!(bubble_column_drag_vy(0.0, "minecraft:air", true), None);
    }

    #[test]
    fn filler_pose_priority_sleeping_then_low_then_sneak() {
        // Sleeping wins over every other pose flag.
        assert_eq!(pose_eye_height(true, true, true, true, true), 0.2);
        assert_eq!(pose_height(true, true, true, true, true), 0.2);
        // Low poses win over sneaking.
        assert_eq!(pose_eye_height(true, true, false, false, false), 0.4);
        assert_eq!(pose_eye_height(true, false, true, false, false), 0.4);
        assert_eq!(pose_eye_height(true, false, false, true, false), 0.4);
        assert_eq!(pose_height(false, false, false, true, false), 0.6);
        // Sneak alone, then plain standing.
        assert_eq!(pose_eye_height(true, false, false, false, false), 1.27);
        assert_eq!(pose_eye_height(false, false, false, false, false), 1.62);
    }

    #[test]
    fn filler_sleep_window_and_required_sleepers_bounds() {
        assert!(!can_sleep_at_time(12540, false));
        assert!(can_sleep_at_time(12541, false));
        assert!(can_sleep_at_time(23458, false));
        assert!(!can_sleep_at_time(23459, false));
        // Time wraps modulo a day, negatives included.
        assert!(can_sleep_at_time(24000 + 13000, false));
        assert!(can_sleep_at_time(-11000, false));
        assert!(!can_sleep_at_time(-18000, false));
        // Thunder opens the window at any hour.
        assert!(can_sleep_at_time(0, true));

        assert_eq!(required_sleepers(0, 100), 0);
        assert_eq!(required_sleepers(1, 1), 1);
        assert_eq!(required_sleepers(7, 15), 2);
        assert_eq!(required_sleepers(10, 101), 10);
        assert_eq!(required_sleepers(10, -5), 1);
    }

    #[test]
    fn filler_monster_blocks_sleep_exact_radius() {
        let bed = (0, 64, 0);
        // Bed centre is (0.5, 64, 0.5): exactly 8 / 5 still blocks.
        assert!(monster_blocks_sleep(bed, [8.5, 69.0, 8.5]));
        assert!(monster_blocks_sleep(bed, [-7.5, 59.0, -7.5]));
        // Just past any axis no longer blocks.
        assert!(!monster_blocks_sleep(bed, [8.51, 64.0, 0.5]));
        assert!(!monster_blocks_sleep(bed, [0.5, 64.0, 8.51]));
        assert!(!monster_blocks_sleep(bed, [0.5, 69.01, 0.5]));
        assert!(!monster_blocks_sleep(bed, [0.5, 58.99, 0.5]));
    }

    #[test]
    fn filler_phantom_chance_and_death_xp_edges() {
        assert_eq!(phantom_spawn_chance(0), 0.0);
        assert_eq!(phantom_spawn_chance(INSOMNIA_TICKS), 0.0);
        assert_eq!(phantom_spawn_chance(INSOMNIA_TICKS * 2), 0.5);
        let late = phantom_spawn_chance(INSOMNIA_TICKS * 100);
        assert!(late > 0.98 && late < 1.0, "{late}");

        assert_eq!(death_xp_drop(0, false), 0);
        assert_eq!(death_xp_drop(-3, false), 0);
        assert_eq!(death_xp_drop(14, false), 98);
        assert_eq!(death_xp_drop(15, false), 100);
        assert_eq!(death_xp_drop(1, true), 0);
    }

    #[test]
    fn filler_void_y_and_air_metadata_clamp() {
        assert_eq!(dimension_void_y(0), -128.0);
        assert_eq!(dimension_void_y(1), -64.0);
        assert_eq!(dimension_void_y(2), -64.0);
        assert_eq!(dimension_void_y(-1), -64.0);

        assert_eq!(air_metadata_ticks(-100), -20);
        assert_eq!(air_metadata_ticks(-20), -20);
        assert_eq!(air_metadata_ticks(0), 0);
        assert_eq!(air_metadata_ticks(300), 300);
        assert_eq!(air_metadata_ticks(10_000), 300);
    }

    #[test]
    fn short_block_single_pass_matches_split_semantics() {
        // Namespaced, bare, and embedded-state spellings.
        assert_eq!(short_block("minecraft:stone"), "stone");
        assert_eq!(short_block("stone"), "stone");
        assert_eq!(short_block("minecraft:kelp[age=25]"), "kelp");
        assert_eq!(short_block("hay_block[axis=y]"), "hay_block");
        // A `:` inside the state is not a namespace cut,
        // and the last `:` before `[` wins, as before.
        assert_eq!(short_block("a:b[c:d]"), "b");
        assert_eq!(short_block("a:b:c"), "c");
        // Degenerate restored/corrupt names stay degenerate.
        assert_eq!(short_block(""), "");
        assert_eq!(short_block(":"), "");
        assert_eq!(short_block("[age=1]"), "");
        assert_eq!(short_block("minecraft:"), "");
        assert_eq!(short_block("minecraft:stone["), "stone");
        // conn_short is the same cut, no double `[` scan.
        assert_eq!(conn_short("minecraft:oak_fence[x=1]"),
                   "oak_fence");
        assert_eq!(conn_short("oak_fence"), "oak_fence");
    }

    #[test]
    fn filler_elytra_and_conduit_corrupt_inputs() {
        assert_eq!(elytra_crash_damage(f64::NAN), 0);
        assert_eq!(elytra_crash_damage(f64::INFINITY), 0);
        assert_eq!(elytra_crash_damage(0.3), 0);
        assert_eq!(elytra_crash_damage(0.31), 1);
        assert_eq!(elytra_crash_damage(-5.0), 0);

        assert!(conduit_power_applies(0.0, 32, true));
        assert!(conduit_power_applies(32.0, 32, true));
        assert!(!conduit_power_applies(32.01, 32, true));
        assert!(!conduit_power_applies(-1.0, 32, true));
        assert!(!conduit_power_applies(f64::NAN, 32, true));
        assert!(!conduit_power_applies(0.0, 0, true));
        assert!(!conduit_power_applies(0.0, -4, true));
    }

    #[test]
    fn filler_aabb_edge_cell_skips_is_solid_query() {
        use std::borrow::Cow;
        use std::cell::Cell;

        // One stone cell east of the player; counts every
        // `is_solid` query the scan pays for.
        struct CountingWorld {
            solid_queries: Cell<usize>,
        }
        impl BlockAccess for CountingWorld {
            fn block_name(&self, x: i32, y: i32, z: i32, _dim: i32)
                -> Cow<'_, str>
            {
                if (x, y, z) == (1, 64, 0) {
                    Cow::Borrowed("minecraft:stone")
                } else {
                    Cow::Borrowed("minecraft:air")
                }
            }
            fn surface_height(&self, _x: i32, _z: i32, _dim: i32)
                -> i32
            {
                64
            }
            fn is_solid(&self, x: i32, y: i32, z: i32, _dim: i32)
                -> bool
            {
                self.solid_queries
                    .set(self.solid_queries.get() + 1);
                (x, y, z) == (1, 64, 0)
            }
        }

        let world = CountingWorld { solid_queries: Cell::new(0) };
        // x + half = 1.0 exactly: the stone column is in
        // the scan range, but the deflated box (max x
        // 0.999) never intersects it, so no collision and
        // no `is_solid` query may be spent on it.
        assert!(!aabb_collides(
            &world, 0, 0.7, 64.0, 0.5, 1.8, 0.6));
        assert_eq!(world.solid_queries.get(), 0);
        // Positive control: 0.01 further east the box
        // really overlaps the stone and still collides.
        assert!(aabb_collides(
            &world, 0, 0.71, 64.0, 0.5, 1.8, 0.6));
        assert!(world.solid_queries.get() >= 1);
    }

    #[test]
    fn filler_aabb_scan_skips_dead_edge_cells() {
        use std::borrow::Cow;
        use std::cell::Cell;

        // Air everywhere except a fence underfoot and a
        // stone east; counts every `block_name` query.
        struct CountingWorld {
            name_queries: Cell<usize>,
        }
        impl BlockAccess for CountingWorld {
            fn block_name(&self, x: i32, y: i32, z: i32, _dim: i32)
                -> Cow<'_, str>
            {
                self.name_queries
                    .set(self.name_queries.get() + 1);
                match (x, y, z) {
                    (0, 63, 0) => Cow::Borrowed("minecraft:oak_fence"),
                    (1, 64, 0) => Cow::Borrowed("minecraft:stone"),
                    _ => Cow::Borrowed("minecraft:air"),
                }
            }
            fn surface_height(&self, _x: i32, _z: i32, _dim: i32)
                -> i32
            {
                64
            }
            fn is_solid(&self, x: i32, y: i32, z: i32, _dim: i32)
                -> bool
            {
                (x, y, z) == (1, 64, 0)
            }
        }

        let world = CountingWorld { name_queries: Cell::new(0) };
        // Feet on the fence top (y=64.5, fence box ends
        // there), east face exactly on the stone column
        // (x+half=1.0): neither dead cell may be queried.
        // Live cells: bx=0, by=64..=66, bz=0 -- 3 queries,
        // where the old bounds paid 2*4*1=8.
        assert!(!aabb_collides(
            &world, 0, 0.7, 64.5, 0.5, 1.8, 0.6));
        assert_eq!(world.name_queries.get(), 3);
        // Positive controls: sinking 0.1 into the fence
        // post still collides, and stepping east into
        // the stone still collides.
        assert!(aabb_collides(
            &world, 0, 0.5, 64.4, 0.5, 1.8, 0.6));
        assert!(aabb_collides(
            &world, 0, 0.71, 64.5, 0.5, 1.8, 0.6));
    }

    #[test]
    fn filler_grounded_steady_sample_skips_fall_scan() {
        use std::borrow::Cow;
        use std::cell::Cell;

        // Stone floor at y=63, air elsewhere; counts every
        // `block_name` query the fall scan pays for.
        struct CountingWorld {
            name_queries: Cell<usize>,
        }
        impl BlockAccess for CountingWorld {
            fn block_name(&self, _x: i32, y: i32, _z: i32,
                          _dim: i32) -> Cow<'_, str>
            {
                self.name_queries
                    .set(self.name_queries.get() + 1);
                if y == 63 {
                    Cow::Borrowed("minecraft:stone")
                } else {
                    Cow::Borrowed("minecraft:air")
                }
            }
            fn surface_height(&self, _x: i32, _z: i32,
                              _dim: i32) -> i32
            {
                64
            }
        }

        let world = CountingWorld { name_queries: Cell::new(0) };
        let (tx, _rx) = flume::bounded(16);
        let mut p = Player::new(
            "127.0.0.1:19132".parse().unwrap(), 1,
            (0.5, 64.0, 0.5), 0, false, 8, tx);
        p.spawned = true;
        // Steady grounded sample: no fall in progress, so
        // the body-column scan cannot change the outcome
        // and must not run at all; state still converges
        // (peak follows, stale distance cleared).
        p.fall_distance = 5.0;
        assert_eq!(p.observe_authoritative_position(
            &world, (0.5, 64.0, 0.5), true), 0);
        assert_eq!(world.name_queries.get(), 0);
        assert_eq!(p.fall_peak_y, Some(64.0));
        assert!(!p.fall_airborne);
        assert_eq!(p.fall_distance, 0.0);
        // Positive controls: an airborne sample and the
        // landing sample still scan and still queue the
        // 10-block fall's 7 damage.
        p.observe_authoritative_position(
            &world, (0.5, 74.0, 0.5), false);
        assert!(world.name_queries.get() > 0);
        assert!(p.fall_airborne);
        world.name_queries.set(0);
        assert_eq!(p.observe_authoritative_position(
            &world, (0.5, 64.0, 0.5), true), 7);
        assert!(world.name_queries.get() > 0);
        assert_eq!(p.last_fall_damage, 7);
        // Grounded again: scan skipped, and the queued
        // damage is left for the survival tick to drain.
        world.name_queries.set(0);
        assert_eq!(p.observe_authoritative_position(
            &world, (0.5, 64.0, 0.5), true), 0);
        assert_eq!(world.name_queries.get(), 0);
        assert_eq!(p.last_fall_damage, 7);
    }

    #[test]
    fn filler_sleep_wake_position_matches_candidates() {
        use std::cell::Cell;

        // The alloc-free scan must stay element-for-element
        // identical to the Vec API: same order, same
        // saturating duplicates at the i32 edges, and the
        // blocked probe still short-circuits at the first
        // free cell (never probed past it).
        for bed in [(10, 64, 10), (i32::MAX, i32::MAX, i32::MAX),
                    (i32::MIN, i32::MIN, i32::MIN), (0, -64, 0)] {
            let cands = sleep_wake_candidates(bed);
            assert_eq!(cands.len(), 9);
            assert_eq!(sleep_wake_position(bed, &|_| false),
                       cands.first().copied());
            assert_eq!(sleep_wake_position(bed, &|_| true), None);
            // Free only the last candidate: every earlier
            // cell (duplicates included) is probed first.
            let last = *cands.last().unwrap();
            assert_eq!(
                sleep_wake_position(bed, &|p| p != last),
                cands.iter().copied().find(|p| *p == last));
        }
        let bed = (10, 64, 10);
        let probes = Cell::new(0);
        assert_eq!(sleep_wake_position(bed, &|_| {
            probes.set(probes.get() + 1);
            false
        }), Some((11, 64, 10)));
        assert_eq!(probes.get(), 1);
        probes.set(0);
        assert_eq!(sleep_wake_position(bed, &|_| {
            probes.set(probes.get() + 1);
            true
        }), None);
        assert_eq!(probes.get(), 9);
        // Exact preference order around a normal bed.
        assert_eq!(sleep_wake_candidates(bed), vec![
            (11, 64, 10), (9, 64, 10), (10, 64, 11),
            (10, 64, 9), (11, 64, 11), (11, 64, 9),
            (9, 64, 11), (9, 64, 9), (10, 65, 10),
        ]);
    }
}
