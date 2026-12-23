//! What villager code calls on its level beyond [`MobLevel`]: the shared tables, the
//! few services of the game that stay behind, and the spawns and events a villager causes.
//!
//! Bedrock status (honest demotion, not a live claim): the trait is wired
//! as an interface — `BedrockHorizonLevel` implements it and the default
//! gameplay cfg drives some Horizon villager passes through it — but the
//! bridge is only partial. Services that are pure Horizon logic over the
//! other trait services (`villager_picks_up`, `villager_index`,
//! `item_max_stack`, `villager_make_bread`, `villager_throw`,
//! `villager_golem_check`, `try_spawn_iron_golem`,
//! `compost_items`) carry their one canonical implementation as
//! trait defaults below, pinned by the in-file tests (a stub
//! implementing only the required services). The Bedrock
//! adapter's delegating copies of those eight were deleted from
//! `src/entities.rs` (under the shared-callers flock), so those
//! defaults are now the production path. Six further defaults
//! have no production caller and are demoted to `#[cfg(test)]`
//! below, so they are not compiled into production at all and
//! must not be counted live: `villager_reputation_of` (its
//! `villagers::villager_reputation*` callers are test-only),
//! `wake_villager` (sole caller `kick_villager_out_of_bed` is
//! test-only; no production bed-kick drives it),
//! `spawn_mob_raw` (sole caller `villagers::villager_birth` is
//! test-only) and the pending-trade trio `lan_acting` /
//! `pending_trade_player` / `record_pending_trade_player`
//! (sole consumer `villagers::villager_trade_pending` is
//! test-only; the Bedrock adapter overrides none of them).
//! [`bedrock_level_outcome`] is NOT in that set: the adapter's
//! `level_event` realises it in production (see below).
//! `mob_joined` is NOT in that set: production
//! `villagers::try_spawn_iron_golem` calls it, but its default
//! is a no-op mod hook with no Bedrock output effect, so it is
//! a live call to a stub, not a live service.
//! `composter_set_level` has no default at all: its former
//! no-op default was a stub an implementor could inherit
//! silently while `compost_items` minted bone meal and fired
//! the fill event, so the layer write is a required service
//! now (the Bedrock adapter and the in-file test stub both
//! implement it). An implementor with no block-state write
//! path must write that refusal in its own body, where a
//! reader sees it, not inherit silence from here.
//! The remaining services are still
//! stubs or approximations in the shared adapter (`src/entities.rs`:
//! `biome_facts` real for seeded villager columns
//! (`BlockAccess::biome_at` mapped to `BiomeFacts`; unseeded
//! columns still plains); `bonemeal_grow` /
//! `bonemeal_pick` are real over the social pass's seeded
//! 3x3x3 crop snapshot (state-carrying `SetBlock` write,
//! reservoir pick) — only crops in that snapshot are
//! reachable, and the pass cadence is the 200-tick social
//! pass, not Horizon's per-tick brain) or in the defaults
//! themselves (`compost_items` inventory-side 7:1 over the
//! wiki excess only — at most 20 seeds a session, 10 of
//! each type retained, slots spent in reverse — capped at
//! the composter's remaining layer capacity, with a ready
//! level-8 composter emptied first in the wiki work-session
//! order (`extractProduce`: bone-meal drop at the composter,
//! level-0 write, `block.composter.empty`) before the same
//! session composts into it, and level 7 left maturing, now
//! with the composter layer write and level event 1500
//! through `composter_set_level` — the fill level it gates on is
//! real, read from the workstation cell's Bedrock state by
//! the adapter's `composter_level`, and the adapter queues a
//! state-carrying `SetBlock` for the rise, and the 1500
//! fill particle/sound is realised through
//! [`bedrock_level_effect`] — as is the 1505 bone-meal
//! particle, the only other level-event id villager code
//! emits; any other id/variant has no villager caller and
//! is dropped by the adapter, not claimed. Likewise
//! `mob_event_particles` harmonizes Java entity events
//! 12/13 to Bedrock ActorEvents 23/22 through
//! [`bedrock_actor_event`] (raw 12/13 would be fish-hook
//! events on Bedrock) and drops unknown events,
//! `spawn_mob_raw` without generic `finalizeSpawn` rolls
//! (the bred-child caller stamps variant/bed/baby itself;
//! `villager_birth` stays test-only because Bedrock
//! breeding in `mob_ai` is the live path and running both
//! would double-breed — un-`cfg(test)`ing `villager_birth` /
//! `spawn_mob_raw` without disabling/replacing that Bedrock
//! breeding owner in the same integrator change is therefore
//! forbidden, not a wiring shortcut), and pending-trade
//! recording is demoted,
//! not live: `lan_acting`'s default `None` is the truth for the
//! tick passes that build the Bedrock level (a dedicated server
//! has no LAN host/guest and no guest is acting during them), its
//! sole consumer `villagers::villager_trade_pending` is
//! `#[cfg(test)]` with no production caller, and the
//! `ext.last_traded_player` it would stamp has no reader and no
//! sync to `VillagerState` (which has no such field). Live
//! Bedrock trading already records the player where it has
//! effect — `trading_with` on trade open and Trading gossip (+2)
//! in `entities::execute_trade` — so returning a player from
//! `lan_acting` today would be a dead value, not a live path.
//! The canonical pending-trade slice in this file is closed
//! but test-only (`#[cfg(test)]` below):
//! `pending_trade_player` is the fail-closed resolution (no
//! acting guest, a corrupt `Some(0)` — runtime ids start
//! at 1 — or a nil `[0, 0, 0, 0]` UUID back from
//! `player_uuid_of` records nobody, never a phantom/host
//! UUID), `record_pending_trade_player` is the one gated
//! stamp of it (adult awake villager with an extension
//! only, and never a corrupt villager id 0; creates no
//! extension, adds no gossip/xp), and
//! [`bedrock_level_outcome`] resolves a whole
//! `level_event` (Sound plus 1500/1505; corrupt sound
//! parameters and every other variant/id drop).
//! Integrator slice 2026-12-18: the test-only consumer
//! (`villagers::villager_trade_pending`) now delegates to
//! `record_pending_trade_player` and the Bedrock adapter
//! (`src/entities.rs::level_event`) realises
//! [`bedrock_level_outcome`] instead of restating the match.
//! Pending-trade recording is still not live. Integrator
//! note (exact, one change, shared files only plus the
//! un-`cfg(test)` here): un-`cfg(test)` the trio here and
//! `villagers::villager_trade_pending`; give the Bedrock
//! adapter (`BedrockHorizonLevel` in `src/entities.rs`,
//! which today overrides none of the trio) a `lan_acting`
//! override ONLY on a level constructed for one player's
//! trade — the tick-pass levels must keep the `None`
//! default, or every social pass would stamp a trader who
//! is not trading; call `villager_trade_pending` from that
//! trade path; and add the reader/sync for
//! `ext.last_traded_player` (`VillagerState` has no such
//! field today) with ONE recording owner — it must not
//! double the Trading gossip (+2) `entities::execute_trade`
//! already adds, nor run beside the parallel
//! `src/villager.rs` stamps (`trade_pending` and its
//! `execute_trade`'s `v.last_traded_player = Some(player)`)
//! as a second authority: delete or delegate those in the
//! same change. Until all of that lands together, do not
//! un-`cfg(test)` any part of it alone.
//! The adult-awake gate the defaults re-gate on
//! (`compost_items`, `record_pending_trade_player`) is now
//! one canonical [`adult_awake_villager`] in this file
//! instead of two restatements of the same predicate;
//! `villagers.rs` still carries its own private copy for
//! its passes, and deleting that copy in favour of this
//! one is that file's/integrator's step — not done here,
//! not claimed. And local Bedrock villager logic
//! (`src/villager.rs`) remains in parallel. The level/xp/trade-unlock
//! arithmetic below (`LEVEL_XP`, `level_for_xp`, `can_level_up`,
//! `min_xp`, `max_xp`, `trade_unlocked`, `apply_trade_xp`) is the one
//! canonical owner: the duplicate tables in `src/entities.rs`
//! (`villager_level_for_xp`) and `src/villager.rs` were deleted under
//! the shared-callers flock, and the production callers are
//! `entities::execute_trade` (xp gain, level-up, offer refresh/unlock
//! and the execute-time unlock guard), `VillagerState::refresh_offers`
//! (unlock filter) and `villager::TraderState` (level derivation,
//! execute/visible unlock gates). Within that arithmetic,
//! `can_level_up`/`min_xp`/`max_xp` have no production caller
//! today (only the `src/villager.rs` re-export and the in-file
//! tests; `LEVEL_XP` itself is read by `level_for_xp` here),
//! so they are pinned table accessors, not live services, and
//! stay `pub` only because that re-export names them.
//! Wiki slice 2026-12-18 (Minecraft Wiki, Trading — five
//! levels Novice..Master at 0/10/70/150/250 total villager xp,
//! stone/iron/gold/emerald/diamond badges, Bedrock unlocking
//! up to three trade slots per level, player rewarded 3-6 xp
//! per trade plus 5 on level-up, level-up granting 10 seconds
//! of Regeneration I): the thresholds above already matched
//! the wiki exactly, so this slice adds only the missing
//! canonical arithmetic around them — [`level_name`] /
//! [`level_badge`], [`xp_to_next_level`] / [`level_progress`]
//! (the trading-menu experience bar), [`player_trade_xp`] /
//! `TradeXpGain::player_xp`, and the level-up regeneration
//! constants. Integrator slice since landed (shared files,
//! read back at this edit): `entities::execute_trade` queues
//! the willing-aware orb below as the player orb (entities
//! offers carry no `reward_exp` flag; every Bedrock villager
//! trade rewards the player) and Regeneration I for
//! [`LEVEL_UP_REGEN_TICKS`] when `gain.leveled_up()`, both
//! drained once by `tick_one_mob` (`SpawnXp` at the villager,
//! effect-store apply), offer refresh keys on
//! `needs_offer_refresh`, and the parallel `src/villager.rs`
//! orb is the same willing-aware spelling over
//! `offer.reward_exp` (its old deterministic `3 + (xp % 4)`
//! formula, which lacked the +5 bonus, is deleted). `level_name` / `level_badge` /
//! `xp_to_next_level` / `level_progress` still have no
//! production caller and must not count live. Integrator
//! note: there is no Bedrock wire slot to wire them into —
//! `src/server.rs::update_trade_packet` sends only the
//! 0-based tier (`level - 1`) and the
//! `entity.villager.<profession>` display name, and the
//! client renders the career name/badge/experience bar
//! itself — so do not invent an UpdateTrade field for
//! them. They become live only through a real server-side
//! consumer (plugin API, log, admin UI) fed from
//! `TradeUiData`'s `level`/`xp`, with a corrupt level's
//! `None` falling back explicitly, never clamped into a
//! displayed Master. `TradeXpGain::leveled_up` is the
//! genuine threshold crossing (the bonus/regen key):
//! normalising a corrupt stored level (0 to novice, 9 to
//! master) is not a level-up and pays neither, while offer
//! refresh keys on `needs_offer_refresh`, which also covers
//! that normalisation. The three decisions a trade caller
//! makes from one gain — orb, regeneration, offer refresh —
//! are now also resolved whole by [`TradeReward`] /
//! `TradeXpGain::reward`, so a caller realises one verdict
//! instead of re-deriving three keys that can drift (in
//! particular regeneration is NOT gated by `reward_exp`:
//! only the orb is, and gating regen on `orb_xp > 0` would
//! silently drop it for a no-reward offer that levels the
//! villager; and the level-up's green plus-shaped particles
//! — Bedrock ActorEvent 23 `VILLAGER_HAPPY`, the same event
//! [`bedrock_actor_event`] maps Java 12 to — ride the regen
//! verdict, where the current caller emits no level-up
//! particles at all). `TradeReward` itself has no production
//! caller yet — not done here (shared files), not claimed.
//! Integrator note (exact): in `entities::execute_trade`'s
//! non-wandering branch only, replace the three separate
//! keyings (`gain.player_xp_willing(roll_for(gain.xp), true,
//! willing)`, the `leveled_up` regen queue, and
//! `needs_offer_refresh`) with one
//! `gain.reward_willing(roll_for(gain.xp), true, willing)`
//! — behaviour-preserving for orb/regen/refresh, pinned by
//! the in-file equivalence test — and queue
//! `reward.regen`'s `actor_event` (23) beside
//! `pending_level_up_regen` for `tick_one_mob` to drain
//! once as `EntityEvent::ActorEvent { id: runtime_id,
//! event: 23, data: 0 }`; without that queue the adoption
//! is cosmetic and the level-up particles stay missing.
//! The wandering-trader branch must NOT adopt it (its
//! `wandering_trader::trader_trade_xp` verdict is a
//! different rule: no career levels, no regen). The
//! parallel `src/villager.rs::execute_gain` adopts it only
//! if `TradeExecution` carries the whole `TradeReward` and
//! its actor caller applies regen + actor event; an
//! orb-only swap there changes nothing visible.
//! Wiki account also (Minecraft Wiki, Villager — a
//! successful trade while willing to breed drops 8-11
//! player xp, not 3-6): that +5 was missing here, so a
//! willing villager that did not level up underpaid the
//! orb. [`player_trade_xp_willing`] /
//! `TradeXpGain::player_xp_willing` / `reward_willing`
//! now resolve it whole: the willing and level-up
//! bonuses are the same +5, not stacked — the wiki
//! willing range is 8-11 total, so a willing level-up
//! trade also pays 8-11, never 13-16. Integrator slice
//! since landed (shared files, read back at this edit):
//! `entities::execute_trade` passes
//! [`villager_willing_to_breed`] over the real `food_level`
//! pool (wandering traders excluded) into
//! `gain.player_xp_willing(roll, true, willing)`, and the
//! parallel `src/villager.rs` actor path passes its
//! `willing_to_breed` over its food pool into the same
//! spelling — so the willing 8-11 orb is live on both
//! trade paths, still not phone-proven. `TradeReward` /
//! `reward_willing` themselves still have no production
//! caller (both paths key orb and regeneration
//! separately, as above).
//! Bedrock's up-to-three trade slots per level (7-10 total,
//! fixed per profession/level) are offer-table data, not
//! level arithmetic: this file owns only the unlock gate
//! ([`trade_unlocked`]) over whatever slots the table holds.
//! This
//! module must not count
//! as completely fully live until every service has a real production
//! Bedrock implementation and output effect, with the duplicate local
//! authority removed.
use crate::mob_level::MobLevel;
use horizon_client::{
    items::{ItemStack, Items, TagRegistry},
    mobs::{Mob, MobType, MobWorld, Seen, Species, Who, spawning::BiomeFacts, villager},
    stations::StationData,
};
use horizon_core::{geometry::Vec3, position::BlockPos};
use horizon_world::level::LevelEvent;
use std::{collections::HashSet, sync::Arc};

/// Bedrock ActorEvent for a Java `broadcastEntityEvent` id a
/// villager causes: 12 (happy/heart particles, bred child) is
/// Bedrock 23 villager-happy and 13 (angry particles, no bed /
/// hurt gossip) is Bedrock 22 villager-angry. The raw ids must
/// never reach the wire — Bedrock 12/13 are fish-hook events —
/// and any other Java event has no villager caller, so it maps
/// to `None` (dropped) rather than a guessed Bedrock event.
pub fn bedrock_actor_event(java_event: i8) -> Option<u8> {
    match java_event {
        12 => Some(23),
        13 => Some(22),
        _ => None,
    }
}

/// The Bedrock particle (and optional sound) a villager
/// level event draws at its block centre.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BedrockLevelEffect {
    pub particle: &'static str,
    pub sound: Option<&'static str>,
}

/// The one Bedrock particle both villager level events draw.
const VILLAGER_HAPPY_PARTICLE: &str = "minecraft:villager_happy";

/// Bedrock effect for a Java `Level.levelEvent` id villager
/// code emits: 1500 (`spawnComposterFillEffects`: happy
/// particles, `fill_success` when a layer was added
/// (`data == 1`), plain `fill` when it was not (`data == 0`))
/// and 1505 (bone-meal growth particles, no sound; `data` is
/// the particle count vanilla loops over, 15 from every real
/// caller). Corrupt data invents nothing: a 1500 `data`
/// outside 0/1 keeps the particles vanilla still draws but
/// plays neither sound (the client matches 0 and 1 exactly,
/// so a stray nonzero value must not claim a layer was
/// added), and a 1505 `data <= 0` draws no particles at all,
/// so it maps to `None` rather than one phantom sparkle.
/// Any other id has no villager caller and maps to `None`
/// (dropped by the adapter, not claimed) instead of an
/// invented effect. The count itself is not carried: the
/// adapter spawns the one particle event this returns, not
/// vanilla's `data` particles — an approximation, not a
/// claim of the full burst.
pub fn bedrock_level_effect(id: i32, data: i32) -> Option<BedrockLevelEffect> {
    match id {
        1500 => Some(BedrockLevelEffect {
            particle: VILLAGER_HAPPY_PARTICLE,
            sound: match data {
                0 => Some("block.composter.fill"),
                1 => Some("block.composter.fill_success"),
                _ => None,
            },
        }),
        1505 if data > 0 => Some(BedrockLevelEffect {
            particle: VILLAGER_HAPPY_PARTICLE,
            sound: None,
        }),
        _ => None,
    }
}

/// What a villager `level_event` call does on Bedrock, resolved
/// whole: the adapter only realises this, it does not re-decide
/// which variants/ids/parameters are real.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum BedrockLevelOutcome<'a> {
    /// `Level.playSound` at the block centre.
    Sound {
        at: [f64; 3],
        sound: &'a str,
        volume: f32,
        pitch: f32,
    },
    /// A 1500/1505 particle (and optional sound) at the centre.
    Effect {
        at: [f64; 3],
        effect: BedrockLevelEffect,
    },
}

/// Resolve one villager [`LevelEvent`] to its Bedrock outcome.
/// Villager code emits only `Sound` and level-event ids
/// 1500/1505; every other variant/id has no villager caller and
/// drops (`None`) rather than inventing a Bedrock effect.
/// 1500/1505 exclude nobody from the broadcast (Horizon
/// `lan::level_event_except`), so a named `source` changes
/// nothing here. A corrupt sound plays nothing: the same
/// gate `MobLevel::play_mob_sound` applies, which this
/// resolution previously only half restated (trim/empty and
/// finite-positive volume/pitch, so a second namespace, a
/// whitespace/control/uppercase/slash spelling, an empty dot
/// segment, a broadcast name over 128 bytes, or a
/// huge-but-finite volume/pitch all reached the wire — the
/// adapter strips an exact `minecraft:` prefix and
/// broadcasts the rest verbatim). The broadcast name must be
/// dot-separated segments of lowercase ASCII letters, digits,
/// `_` and `-`, at most 128 bytes; volume must be in
/// `(0, 100]` and pitch in `(0, 10]` (the bounds the
/// validated plugin `world.play_sound` applies to the same
/// wire fields; NaN and the infinities fail those acceptance
/// ranges on their own). A centre outside the Bedrock
/// sound encoding (see `sound_encodable` below) likewise plays
/// no sound: a `Sound` drops whole, while a 1500 effect keeps
/// the particles vanilla still draws and loses only its sound.
pub fn bedrock_level_outcome(event: &LevelEvent) -> Option<BedrockLevelOutcome<'_>> {
    fn centre(pos: BlockPos) -> [f64; 3] {
        [
            f64::from(pos.x) + 0.5,
            f64::from(pos.y) + 0.5,
            f64::from(pos.z) + 0.5,
        ]
    }
    // Whether a centre survives the Bedrock sound encoding:
    // the adapter hands `at` to `play_sound`, the server casts
    // it to `f32` and the sound packet writes `(pos * 8.0) as
    // i32`, so a centre whose `f32` value scaled by 8 leaves
    // the `i32` range saturates that cast and broadcasts at a
    // garbage edge-of-encoding position (~268M blocks out, far
    // outside any Bedrock world). This is the position arm of
    // the gate `play_mob_sound` applies, checked on the `f32`
    // the wire actually sees rather than the `f64` centre.
    fn sound_encodable(at: [f64; 3]) -> bool {
        // In the `f32` domain directly, as `play_mob_sound`
        // checks it: `f32 * 8 < 2^31 && f32 * 8 > -(2^31) - 1`
        // is exactly `-2^28 <= f32 < 2^28` (no `f32` lies in
        // `(-2^28 - 1/8, -2^28)`), so no `f64` widening or
        // multiply per coordinate.
        at.iter()
            .all(|c| (-268_435_456.0..268_435_456.0).contains(&(*c as f32)))
    }
    match event {
        LevelEvent::Sound {
            pos,
            sound,
            volume,
            pitch,
        } => {
            // The name the adapter broadcasts: an exact
            // `minecraft:` namespace stripped, the rest
            // verbatim. Length and the volume/pitch acceptance
            // ranges gate before the charset scan, so a huge
            // corrupt name is refused without being scanned;
            // NaN/`±inf` volume or pitch fail the ranges. They
            // also gate before the centre is computed, so a
            // corrupt sound pays no position work either; the
            // encodability gate below is the only one that
            // needs the centre.
            let name = sound.strip_prefix("minecraft:").unwrap_or(sound);
            if name.len() > 128
                || !(*volume > 0.0 && *volume <= 100.0)
                || !(*pitch > 0.0 && *pitch <= 10.0)
            {
                return None;
            }
            // One pass over the broadcast name, as in
            // `play_mob_sound`: `prev_dot` starts set, so a
            // leading dot (and the empty name, which never
            // clears it) refuses, a dot right after a dot
            // refuses (empty segment), and ending on a dot
            // refuses; every other byte must be a segment
            // character, which subsumes the whitespace/control/
            // uppercase/colon/slash spellings. The scan runs
            // before the centre/encodability work below, like
            // the length/range gates above: a charset-corrupt
            // name is refused without paying position work it
            // can never use, and a valid name pays exactly the
            // same work in the other order, so no outcome
            // changes.
            let mut prev_dot = true;
            for b in name.bytes() {
                match b {
                    b'.' if !prev_dot => prev_dot = true,
                    b'a'..=b'z' | b'0'..=b'9' | b'_' | b'-' => prev_dot = false,
                    _ => return None,
                }
            }
            if prev_dot {
                return None;
            }
            let at = centre(*pos);
            if !sound_encodable(at) {
                return None;
            }
            Some(BedrockLevelOutcome::Sound {
                at,
                sound,
                volume: *volume,
                pitch: *pitch,
            })
        }
        LevelEvent::LevelEvent { id, pos, data, .. } => {
            // Resolve the effect first: a dropped id/data
            // (every non-villager level event reaching the
            // adapter) pays no centre computation.
            let mut effect = bedrock_level_effect(*id, *data)?;
            let at = centre(*pos);
            // The particle position is a plain float and
            // survives any centre, but the 1500 sound the
            // adapter plays at the same centre does not:
            // strip only the sound, as corrupt 1500 data
            // already does, instead of dropping the
            // particles or saturating the sound encoding.
            if effect.sound.is_some() && !sound_encodable(at) {
                effect.sound = None;
            }
            Some(BedrockLevelOutcome::Effect { at, effect })
        }
        _ => None,
    }
}

/// `VillagerData.NEXT_LEVEL_XP_THRESHOLDS` (Horizon merchant.rs):
/// accumulated trade xp at which levels 1 (novice) .. 5 (master)
/// unlock. The one canonical table — Bedrock `entities` and
/// `villager` both read it through here, never a local copy.
pub const LEVEL_XP: [i32; 5] = [0, 10, 70, 150, 250];

/// Highest villager level (master), derived from [`LEVEL_XP`]
/// so the level range has one spelling instead of a repeated
/// magic 5. `pub` like [`LEVEL_XP`] so `src/villager.rs` /
/// the adapter read the cap from here rather than restating
/// it (no villager-level mirror of it was found in
/// `src/villager.rs` at this read — its other 5s are the
/// Hero-of-the-Village and bad-omen caps, different rules).
pub const MAX_LEVEL: i32 = LEVEL_XP.len() as i32;

/// Career-level names for levels 1..=5 (Minecraft Wiki,
/// Trading), indexed by `level - 1` like [`LEVEL_XP`].
pub const LEVEL_NAMES: [&str; 5] = [
    "Novice",
    "Apprentice",
    "Journeyman",
    "Expert",
    "Master",
];

/// Badge material worn at levels 1..=5 (Minecraft Wiki,
/// Trading: stone, iron, gold, emerald, diamond), indexed by
/// `level - 1` like [`LEVEL_XP`].
pub const LEVEL_BADGES: [&str; 5] = [
    "stone",
    "iron",
    "gold",
    "emerald",
    "diamond",
];

/// Career-level name of `level` (`None` for a corrupt level
/// outside 1..=5, which has no name to display). No
/// production caller yet and no Bedrock UpdateTrade slot
/// for it (the client renders the name from the tier):
/// prepared canonical arithmetic, not a live service — see
/// the module header's integrator note.
pub fn level_name(level: i32) -> Option<&'static str> {
    LEVEL_NAMES.get(usize::try_from(level.checked_sub(1)?).ok()?).copied()
}

/// Badge material of `level` (`None` for a corrupt level
/// outside 1..=5, which wears no badge).
pub fn level_badge(level: i32) -> Option<&'static str> {
    LEVEL_BADGES.get(usize::try_from(level.checked_sub(1)?).ok()?).copied()
}

/// Villager level (1 novice .. 5 master) for accumulated trade
/// xp. Negative (corrupt) xp is still level 1, never 0.
/// A decision tree over the ascending [`LEVEL_XP`] entries
/// (2-3 comparisons, middle threshold first) instead of a
/// reverse scan of the whole table: the common novice total
/// paid all five comparisons plus the iterator/`Option`
/// machinery on every `level()`/trade read, and the entries
/// are read from the table, never restated as literals, so
/// the thresholds keep their one canonical spelling.
pub fn level_for_xp(xp: i32) -> i32 {
    if xp >= LEVEL_XP[2] {
        if xp >= LEVEL_XP[4] {
            5
        } else if xp >= LEVEL_XP[3] {
            4
        } else {
            3
        }
    } else if xp >= LEVEL_XP[1] {
        2
    } else {
        1
    }
}

/// Whether a villager at `level` can still gain a level
/// (master, level 5, cannot; corrupt levels cannot either).
pub fn can_level_up(level: i32) -> bool {
    (1..MAX_LEVEL).contains(&level)
}

/// Least accumulated xp of `level` (0 for a corrupt level).
/// Level 5's minimum is 250, not 0: `can_level_up(5)` is false
/// but the threshold table still has its entry.
pub fn min_xp(level: i32) -> i32 {
    if (1..=MAX_LEVEL).contains(&level) {
        LEVEL_XP[level as usize - 1]
    } else {
        0
    }
}

/// Xp at which `level` ends: the next level's threshold, or
/// 250 at master (no next level); 0 for a corrupt level.
pub fn max_xp(level: i32) -> i32 {
    if (1..MAX_LEVEL).contains(&level) {
        LEVEL_XP[level as usize]
    } else if level == MAX_LEVEL {
        LEVEL_XP[MAX_LEVEL as usize - 1]
    } else {
        0
    }
}

/// Villager xp still needed to leave `level` at accumulated
/// `xp`: the next threshold minus the total, never negative
/// (a total already past the threshold — a level-up the
/// caller has not applied yet — needs 0 more, and a corrupt
/// negative total counts from 0, as in [`apply_trade_xp`],
/// instead of inflating the remainder). `None` at master
/// (level 5 has no next level; master trades still reward
/// villager xp, but it has no effect) and for a corrupt
/// level outside 1..=5.
pub fn xp_to_next_level(xp: i32, level: i32) -> Option<i32> {
    can_level_up(level).then(|| (max_xp(level) - xp.max(0)).max(0))
}

/// Trading-menu experience-bar progress within `level` at
/// accumulated `xp`: `(earned in this level, level span)`,
/// where the span is the threshold distance to the next
/// level (10, 60, 80, 100 for levels 1..=4). The total is
/// clamped into the level's own range, so a stored level
/// ahead of its xp (the never-demote pair [`apply_trade_xp`]
/// preserves) reads as an empty bar rather than a negative
/// one, a total past the next threshold reads as a full bar,
/// and a corrupt negative total counts from 0. `None` at
/// master (no next level, so no span to fill — the caller
/// draws the full bar) and for a corrupt level.
pub fn level_progress(xp: i32, level: i32) -> Option<(i32, i32)> {
    can_level_up(level).then(|| {
        let (min, max) = (min_xp(level), max_xp(level));
        (xp.max(0).clamp(min, max) - min, max - min)
    })
}

/// Whether an offer of `offer_level` is unlocked for a villager
/// at `villager_level`. Both levels are 1..=5: a corrupt offer
/// level outside that range never unlocks (not even at master),
/// and a corrupt villager level outside it unlocks nothing
/// either — a stored level above master (restored state is a
/// bare `u8` in the Bedrock adapter) must not list or execute
/// master offers it never earned; `apply_trade_xp` normalises
/// such a level back into range on the next trade. A locked
/// offer must neither list nor execute.
pub fn trade_unlocked(offer_level: i32, villager_level: i32) -> bool {
    // Three comparisons, not two range checks plus one:
    // `offer_level >= 1 && offer_level <= villager_level`
    // already forces `villager_level >= 1`, and
    // `villager_level <= MAX_LEVEL` with the same ordering
    // forces `offer_level <= MAX_LEVEL`, so the two omitted
    // bounds are implied and every corrupt pair above still
    // refuses. This runs per offer on every trade-list build.
    offer_level >= 1 && offer_level <= villager_level && villager_level <= MAX_LEVEL
}

/// One trade's xp gain applied to a villager's stored xp/level
/// ([`apply_trade_xp`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TradeXpGain {
    /// Accumulated xp after the gain.
    pub xp: i32,
    /// Stored level before the gain, as passed (unclamped, so a
    /// corrupt stored level is visible to the caller).
    pub level_before: i32,
    /// Level after the gain, always in 1..=5.
    pub level_after: i32,
}

impl TradeXpGain {
    /// The gain genuinely raised the villager past its
    /// effective starting level (the stored level clamped
    /// into 1..=5): normalising a corrupt stored 0 to novice
    /// (1) is not a level-up and pays no player-xp bonus or
    /// regeneration, while a corrupt 0 whose xp reaches
    /// apprentice (2) is one. This is the bonus/regen key;
    /// offer refresh keys on
    /// [`needs_offer_refresh`](Self::needs_offer_refresh).
    pub fn leveled_up(&self) -> bool {
        self.level_after > self.level_before.clamp(1, MAX_LEVEL)
    }

    /// The stored level changed, so offers must refresh: a
    /// genuine level-up, or normalisation of a corrupt
    /// stored level in either direction (0 -> 1 unlocks the
    /// novice offers the corrupt level locked; 9 -> 5 makes
    /// master offers listable again). Normalisation alone
    /// is not [`leveled_up`](Self::leveled_up): it pays no
    /// bonus and grants no regeneration.
    pub fn needs_offer_refresh(&self) -> bool {
        self.level_after != self.level_before
    }

    /// Player xp this trade rewards ([`player_trade_xp`] with
    /// this gain's own level-up verdict, so the +5 bonus can
    /// never be claimed for a trade that did not level the
    /// villager, nor dropped for one that did).
    pub fn player_xp(&self, roll: i32, reward_exp: bool) -> i32 {
        player_trade_xp(roll, reward_exp, self.leveled_up())
    }

    /// [`player_xp`](Self::player_xp) with the villager's
    /// willing-to-breed verdict ([`player_trade_xp_willing`]:
    /// 8-11 while willing, the +5 never stacked with the
    /// level-up bonus).
    pub fn player_xp_willing(
        &self,
        roll: i32,
        reward_exp: bool,
        willing_to_breed: bool,
    ) -> i32 {
        player_trade_xp_willing(
            roll,
            reward_exp,
            self.leveled_up(),
            willing_to_breed,
        )
    }
}

/// Apply one completed trade's villager xp. A negative
/// (corrupt) gain grants nothing instead of stealing xp, a
/// negative (corrupt) stored total is normalised to 0 first
/// instead of persisting as a debt later trades must repay
/// before levelling (the caller stores the returned total),
/// the total saturates instead of overflowing, and the level never
/// drops below the stored level (clamped to 1..=5): xp/level
/// pairs restored from storage may disagree, and trading must
/// not demote a villager or re-lock its offers. A stored level
/// above 5 normalises to 5.
pub fn apply_trade_xp(xp: i32, level: i32, gained: i32) -> TradeXpGain {
    let xp = xp.max(0).saturating_add(gained.max(0));
    TradeXpGain {
        xp,
        level_before: level,
        level_after: level_for_xp(xp).max(level.clamp(1, MAX_LEVEL)),
    }
}

/// Least player xp one villager trade rewards (Minecraft
/// Wiki, Trading: every villager trade rewards the player
/// 3-6 experience).
pub const PLAYER_TRADE_XP_MIN: i32 = 3;
/// Most player xp one villager trade rewards before the
/// level-up bonus (see [`PLAYER_TRADE_XP_MIN`]).
pub const PLAYER_TRADE_XP_MAX: i32 = 6;
/// Extra player xp when the trade levels the villager up
/// (Minecraft Wiki, Trading: plus an additional 5).
pub const PLAYER_TRADE_XP_LEVEL_UP_BONUS: i32 = 5;
/// Extra player xp when the villager is willing to breed
/// (Minecraft Wiki, Villager: a successful trade while
/// willing drops 8-11 xp instead of 3-6). The same +5 as
/// the level-up bonus, not a second one: see
/// [`player_trade_xp_willing`].
pub const PLAYER_TRADE_XP_WILLING_BONUS: i32 = 5;

/// Food points at which a villager is willing to breed
/// (Minecraft Wiki, Villager breeding: 12 points — 3 bread
/// at 4 points, or 12 carrots/potatoes/beetroots at 1).
pub const WILLING_FOOD_POINTS: i32 = 12;

/// Whether `food_points` make a villager willing to breed
/// ([`WILLING_FOOD_POINTS`] or more; a corrupt negative
/// total is not willing). The food half only: age and the
/// breed cooldown gate mating itself, not this verdict,
/// which is what the trade orb keys on.
pub fn villager_willing_to_breed(food_points: i32) -> bool {
    food_points >= WILLING_FOOD_POINTS
}

/// Regeneration duration a level-up grants the villager:
/// 10 seconds (Minecraft Wiki, Trading) at 20 ticks/second.
pub const LEVEL_UP_REGEN_TICKS: i32 = 200;
/// Regeneration amplifier a level-up grants: Regeneration I
/// is amplifier 0 (totaling 4 HP over the 10 seconds).
pub const LEVEL_UP_REGEN_AMPLIFIER: i32 = 0;

/// Player xp one completed villager trade rewards: the
/// caller's uniform draw `roll` over
/// [`PLAYER_TRADE_XP_MIN`]..=[`PLAYER_TRADE_XP_MAX`], plus
/// [`PLAYER_TRADE_XP_LEVEL_UP_BONUS`] when the trade leveled
/// the villager up. The draw is clamped into range, so a
/// corrupt roll from an rng adapter can neither mint xp
/// past the wiki maximum nor steal it below the minimum.
/// An offer that does not reward experience
/// (`reward_exp == false`, the Horizon offer flag) rewards
/// none at all — the level-up bonus rides on the same orb,
/// so it is not paid either; every Bedrock villager trade
/// rewards experience, so the live adapter passes `true`.
/// Prefer `TradeXpGain::player_xp`, which supplies the
/// level-up verdict from the gain itself, and
/// [`player_trade_xp_willing`] when the caller knows the
/// villager's willing-to-breed verdict (this spelling
/// assumes not willing).
pub fn player_trade_xp(roll: i32, reward_exp: bool, leveled_up: bool) -> i32 {
    player_trade_xp_willing(roll, reward_exp, leveled_up, false)
}

/// [`player_trade_xp`] with the willing-to-breed verdict
/// (Minecraft Wiki, Villager: a successful trade while
/// willing to breed drops 8-11 player xp instead of
/// 3-6). The willing +5 and the level-up +5 are the same
/// bonus, not two: the wiki willing range is 8-11 total,
/// so a willing villager that also levels up still pays
/// 8-11, never 13-16 — stacking them would break the
/// stated willing range. A no-reward offer pays neither,
/// as in [`player_trade_xp`].
pub fn player_trade_xp_willing(
    roll: i32,
    reward_exp: bool,
    leveled_up: bool,
    willing_to_breed: bool,
) -> i32 {
    if !reward_exp {
        return 0;
    }
    roll.clamp(PLAYER_TRADE_XP_MIN, PLAYER_TRADE_XP_MAX)
        + if leveled_up {
            PLAYER_TRADE_XP_LEVEL_UP_BONUS
        } else if willing_to_breed {
            PLAYER_TRADE_XP_WILLING_BONUS
        } else {
            0
        }
}

/// Bedrock ActorEvent a level-up emits: 23 `VILLAGER_HAPPY`,
/// the green plus-shaped particles of the wiki account (the
/// magenta particles are the Regeneration effect's own).
/// Spelled once here so the trade caller emits this event
/// instead of restating the id — the same 23
/// [`bedrock_actor_event`] maps Java 12 to.
pub const LEVEL_UP_ACTOR_EVENT: u8 = 23;

/// The level-up regeneration one trade grants, resolved
/// whole: duration, amplifier and the happy-particle actor
/// event that accompanies it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LevelUpRegen {
    pub ticks: i32,
    pub amplifier: i32,
    pub actor_event: u8,
}

/// Everything one completed trade rewards, resolved whole
/// from its [`TradeXpGain`]. No production caller yet:
/// both trade paths still key orb/regen/refresh separately
/// (equivalently, pinned in-file), so this is prepared,
/// not live — see the module header's integrator note for
/// the exact adoption, including the actor-event queue
/// without which it changes nothing visible. A caller
/// only realises it (spawn the orb, apply the effect,
/// refresh the offers); it does not re-decide which key
/// gates what. The keys
/// differ and must not be conflated: the orb (with its +5
/// bonus) is gated by the offer's `reward_exp`, the
/// regeneration and its particles only by the genuine
/// level-up — a no-reward offer that levels the villager
/// still grants Regeneration I — and offer refresh also
/// covers corrupt-level normalisation, which pays neither
/// bonus nor regeneration.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TradeReward {
    /// Player xp orb total (0 = spawn no orb).
    pub orb_xp: i32,
    /// Regeneration to apply to the villager, if it leveled.
    pub regen: Option<LevelUpRegen>,
    /// Offers must rebuild (level-up or normalisation).
    pub refresh_offers: bool,
}

impl TradeXpGain {
    /// Resolve this gain's whole [`TradeReward`] for the
    /// caller's uniform orb `roll` and the offer's
    /// `reward_exp` flag (see [`player_trade_xp`]).
    pub fn reward(&self, roll: i32, reward_exp: bool) -> TradeReward {
        self.reward_willing(roll, reward_exp, false)
    }

    /// [`reward`](Self::reward) with the villager's
    /// willing-to-breed verdict: only the orb changes
    /// (8-11 while willing, +5 never stacked with the
    /// level-up bonus); regeneration and offer refresh
    /// key on the level-up/normalisation as before — a
    /// willing villager that does not level up gains no
    /// regeneration from willingness alone.
    pub fn reward_willing(
        &self,
        roll: i32,
        reward_exp: bool,
        willing_to_breed: bool,
    ) -> TradeReward {
        TradeReward {
            orb_xp: self.player_xp_willing(roll, reward_exp, willing_to_breed),
            regen: self.leveled_up().then_some(LevelUpRegen {
                ticks: LEVEL_UP_REGEN_TICKS,
                amplifier: LEVEL_UP_REGEN_AMPLIFIER,
                actor_event: LEVEL_UP_ACTOR_EVENT,
            }),
            refresh_offers: self.needs_offer_refresh(),
        }
    }
}

/// Seeds one bone meal costs in `compost_items` (the 7:1 the
/// Bedrock farmer code uses), spelled once for the count, the
/// capacity cap and the spend below.
const COMPOST_SEEDS_PER_BONE_MEAL: u32 = 7;
/// Seeds of each type a farmer keeps for planting instead of
/// composting (Minecraft Wiki, Farmer: at least 10 of each
/// type of seed are retained).
const COMPOST_RETAIN_PER_SEED_TYPE: u32 = 10;
/// Most seeds composted in one work session (Minecraft Wiki,
/// Farmer: up to 20 total seeds in one work session).
const COMPOST_MAX_SEEDS_PER_SESSION: u32 = 20;
/// Ready composter fill level (`ComposterBlock` level 8):
/// insertion refuses from one below (7 is maturing), and a
/// farmer empties a ready composter before composting.
const COMPOSTER_MAX_LEVEL: i32 = 8;

/// Which compostable seed `item` is (`None` for anything
/// else, sniffer seeds included — the wiki farmer never
/// composts those). One classification for both the seed
/// count and the spend, so the two can never disagree on
/// what was counted vs consumed, and the retain floor is
/// per type, so the types are told apart, not pooled.
fn compost_seed_index(item: &str) -> Option<usize> {
    match item {
        "minecraft:wheat_seeds" => Some(0),
        "minecraft:beetroot_seeds" => Some(1),
        _ => None,
    }
}

/// Whether a position is inside the level in effect: every
/// coordinate in the same `-2^28..2^28` domain
/// `bedrock_level_outcome`'s sound gate uses. Finite alone
/// is not enough — a corrupt finite-but-astronomical
/// coordinate (1e300) passed the old `is_finite` arm and
/// poisoned every cast inheriting it (the compost overflow
/// drop and the raw-spawn row cast it to an infinite `f32`
/// position and a saturated `i32` block edge), while no
/// legitimate villager stands past ~30M blocks (the world
/// border), so the bound refuses no real row. NaN and the
/// infinities fail the range on their own, so it subsumes
/// the finite check it replaces.
fn encodable_position(at: [f64; 3]) -> bool {
    at.iter()
        .all(|c| (-268_435_456.0..268_435_456.0).contains(c))
}

/// The adult-awake villager gate: a real-id (runtime ids
/// start at 1, so an id-0 row is a phantom — the same
/// refusal `villager_index` / `wake_villager` /
/// `record_pending_trade_player` state), live, not-removed,
/// encodable-position, awake, adult villager row. Composter
/// work and (test-only) pending-trade recording are adult
/// awake brain work, so both defaults below re-gate on this one
/// predicate instead of restating it (a phantom-id/sleeping/
/// dead/removed/baby/non-finite-or-past-encoding row does
/// neither, whoever calls — `compost_items` resolves its
/// row by index, not
/// through `villager_index`, so without the id arm here a
/// phantom farmer composted and minted bone meal).
/// `villagers.rs` still has a private copy of the
/// same predicate for its passes; this is the canonical
/// one it should import when that copy is deleted — until
/// then the duplicate is named in the module header, not
/// hidden.
pub fn adult_awake_villager(m: &Mob) -> bool {
    m.id != 0
        && m.species() == Species::Villager
        && m.alive()
        && !m.removed
        && encodable_position([m.position.x, m.position.y, m.position.z])
        && !villager::sleeping(m)
        && !m.is_baby()
}

/// The services villager code calls on its level beyond its data.
pub trait VillagerLevel: MobLevel {
    /// The item table the world plays with, shared (`parts().items` needs the level borrowed mutably).
    fn items(&self) -> &Items;
    /// The station tables the world plays with, shared.
    fn stations(&self) -> &StationData;
    /// The `minecraft:villager_picks_up` item tag of the game's own resources, cloned.
    fn villager_picks_up(&self) -> Option<HashSet<String>> {
        self.items()
            .tag_members(TagRegistry::Item, "minecraft:villager_picks_up")
            .map(|members| members.iter().cloned().collect())
    }
    /// The mob type `id` of the game's resources.
    fn mob_type(&self, id: &str) -> Option<Arc<MobType>>;
    /// The level as mob rules read it, with `others` as the mobs it has seen.
    fn mob_world_seen<'s>(&'s self, others: &'s [Seen]) -> MobWorld<'s>;
    /// Stores the last id handed out. `MobParts::next_entity` holds the same value, and the next
    /// entity takes that value plus one (`try_spawn_iron_golem` reads it, adds one and stores the result).
    fn set_next_entity(&mut self, id: u32);
    /// The mod hooks for the mob at `from` having joined the level (`natural`: a natural spawn).
    /// Bedrock has no mod hooks to notify (same harmonization as
    /// `MobLevel`'s advancement defaults), so the default does nothing.
    fn mob_joined(&mut self, _from: usize, _natural: bool) {}
    /// Biome facts at a position for `finalizeSpawn` and variant rules.
    fn biome_facts(&self, x: i32, y: i32, z: i32) -> BiomeFacts;
    /// A mob of `kind` created without `finalizeSpawn`'s rolls: its id, unless it did not join.
    /// The default is the whole creation over the other services:
    /// the type from `mob_type` (an unknown kind joins nothing and
    /// advances no counter), the next id after `MobParts::next_entity`
    /// stored back through `set_next_entity`, pushed onto the level's
    /// mobs where `apply_back` realises it as a Bedrock spawn. No
    /// `finalizeSpawn` rolls run — the caller (`villager_birth`)
    /// stamps variant/bed itself. A non-finite or
    /// past-encoding `at` joins nothing and advances no
    /// counter: such a row is outside the level in effect
    /// and poisons every block cast, drop and spawn that
    /// inherits its coordinates (`encodable_position`).
    #[cfg(test)]
    fn spawn_mob_raw(&mut self, kind: &str, at: [f64; 3], persistent: bool) -> Option<u32> {
        if !encodable_position(at) {
            return None;
        }
        let mob_type = self.mob_type(kind)?;
        // Fail closed on a saturated counter or a stale one whose
        // next id is already taken: wrapping/panicking, or pushing
        // a second row with a live id, corrupts every id lookup
        // (`villager_index`, wake, gossip) downstream. Nothing
        // joins and the counter does not advance, as for an
        // unknown kind.
        let id = self.parts().next_entity.checked_add(1)?;
        if self.mobs().iter().any(|m| m.id == id) {
            return None;
        }
        let mut m = Mob::new(id, mob_type, Vec3::new(at[0], at[1], at[2]), 0.0);
        m.persistent = persistent;
        self.parts().mobs.push(m);
        self.set_next_entity(id);
        Some(id)
    }
    /// `Level.broadcastEntityEvent` of an event that draws particles about mob `id`.
    /// `event` is the Java id; the Bedrock adapter harmonizes
    /// it through [`bedrock_actor_event`], never raw.
    fn mob_event_particles(&mut self, id: u32, event: i8);
    /// The `BonemealEvent` for villager bone meal from `stack` on `pos` and the growth. The first
    /// value is the effective success: the answer a mod gave in vanilla's place when it canceled
    /// the event, the crop's growth otherwise. The second is that answer (`Some(successful)`) or
    /// `None` when no mod canceled the event.
    fn bonemeal_grow(&mut self, pos: BlockPos, stack: &mut ItemStack) -> (bool, Option<bool>);
    /// `UseBonemeal.pickNextTarget` for villager `id`, over the level as it
    /// stands now (after the growth): the reservoir draws are the grow
    /// tick's, before any later tick's, as vanilla draws them in `tick`.
    fn bonemeal_pick(&mut self, id: u32) -> Option<[i32; 3]>;
    /// Queues a level event and plays what it asks for.
    /// Villager code emits `Sound` plus level-event ids
    /// 1500/1505; adapters resolve the whole event through
    /// [`bedrock_level_outcome`] and only realise the outcome.
    fn level_event(&mut self, event: LevelEvent);
    /// The fill level of the composter at `pos`, if there is one.
    fn composter_level(&self, pos: [i32; 3]) -> Option<i32>;
    /// Write the composter fill level at `pos` (`ComposterBlock`
    /// layer state). Required, with no default: the former
    /// no-op default let an implementor inherit a stub
    /// silently while `compost_items` minted bone meal, so
    /// every implementor states its write path (the Bedrock
    /// adapter's is a state-carrying `SetBlock` event the
    /// server realises, so composting raises the real fill
    /// level) or its explicit refusal.
    fn composter_set_level(&mut self, pos: [i32; 3], level: i32);
    /// `WorkAtComposter.compostItems` for the villager at `mob`.
    /// Bedrock harmonization: no composter at `pos` at all
    /// (`composter_level` is `None`) composts nothing — the
    /// production caller already gates on presence, but the
    /// default must not mint bone meal at a phantom composter
    /// for any other caller. A composter at level 7 is
    /// maturing (`ComposterBlock.insertItem` refuses at 7), so
    /// seeds are left unconsumed there; a ready composter at
    /// level 8 is emptied first, in the wiki work-session
    /// order (bread in the caller, then extract, then
    /// compost): `ComposterBlock.extractProduce` drops one
    /// bone meal at the composter (picked up separately
    /// later, never straight into the inventory), writes
    /// level 0 through `composter_set_level` and plays
    /// `block.composter.empty`, and only then do excess
    /// seeds compost into the emptied composter in the same
    /// session — extraction happens even with no excess
    /// seeds, and if the drop cannot spawn the ready
    /// composter is left untouched instead of losing the
    /// bone meal. A corrupt fill level outside 0..=8
    /// likewise composts and extracts nothing (the adapter
    /// clamps its snapshot, but the default must not write
    /// a layer for any other caller). Below that, only
    /// excess seeds compost (Minecraft Wiki, Farmer: up to
    /// 20 total seeds in one work session, at least 10 of
    /// each type retained for planting, inventory slots
    /// checked in reverse order) — a farmer holding 7 seeds
    /// of a type keeps them all instead of composting its
    /// planting stock away, and one holding hundreds still
    /// spends at most the session's 20. The excess composts
    /// inventory-side at the 7:1 the
    /// Bedrock farmer code uses — capped at the layers the
    /// composter still has room for (`8 - fill`, one layer
    /// per bone meal produced below), so seeds beyond that
    /// capacity stay unconsumed instead of minting bone meal
    /// the capped layer write never paid for — bone meal
    /// landing in the villager's
    /// inventory where sync-out recounts it, with the fill-level
    /// rise and level event 1500 below; a stale index or
    /// non-villager row composts
    /// nothing and gains no extension, and neither does a
    /// phantom id-0, sleeping, dead, removed, baby or
    /// non-finite-or-past-encoding-position villager, and
    /// neither does a
    /// non-farmer: composting is
    /// the farmer brain's `WorkAtComposter`, so a librarian
    /// (or unemployed villager) merely carrying seeds must
    /// not compost through this default for a caller that
    /// skipped the production caller's farmer gate —
    /// composter work is adult awake farmer brain work,
    /// re-gated here as `villager_make_bread` re-gates it, not
    /// only in the composter caller, so no other caller (or a
    /// host that slept/killed the farmer after that caller's
    /// check) composts from a bed or from outside the level. A villager with no extension
    /// (or fewer than 7 excess seeds) likewise gains none just to be
    /// checked — readers distinguish "no extension" from a default
    /// one (see `wake_villager`). Bone meal that does not fit the
    /// 8-slot inventory (e.g. a part-spent seed stack frees no slot
    /// in a full inventory) is not silently lost: like
    /// `makeBread`'s overflow it drops at the villager
    /// (`spawnAtLocation(level, stack, 0.5F)`, 10-tick pickup delay),
    /// where `apply_back` realises it as a Bedrock item entity.
    fn compost_items(&mut self, mob: usize, pos: [i32; 3]) {
        // The mob gate first: it reads only local row fields,
        // while `composter_level` is a host lookup (the
        // adapter resolves the world block and its fill
        // snapshot), so a stale index or a non-farmer /
        // sleeping / dead row pays no host lookup for a
        // compost that cannot happen. Either gate refusing
        // composts nothing, so the order changes no outcome.
        let Some(m) = self
            .mobs()
            .get(mob)
            .filter(|m| adult_awake_villager(m) && villager::is_farmer(m))
        else {
            return;
        };
        // Snapshot what the session reads from the row before the
        // extract below mutates the level: the seed counts, the
        // zero-stack note and the drop position. The overflow
        // verdict is still only acted on after the extract, as
        // before.
        let mut has_zero_stack = false;
        let counts_snapshot = villager::ext(m).map_or(Some([0, 0]), |ext| {
            ext.inventory.iter().try_fold([0u32; 2], |mut counts, s| {
                has_zero_stack |= s.count == 0;
                if let Some(kind) = compost_seed_index(&s.item) {
                    counts[kind] = counts[kind].checked_add(s.count)?;
                }
                Some(counts)
            })
        });
        let at = [m.position.x, m.position.y + 0.5, m.position.z];
        // One read, gated once: the fill the capacity cap and
        // the layer write below are computed from is the fill
        // that passed the gate, never a second read. Level 7
        // is maturing and takes no seeds; a ready level 8 is
        // extracted first (wiki order, above) and the session
        // then composts into the emptied composter, so the
        // fill the cap below sees is the post-extract 0.
        let Some(mut fill) = self
            .composter_level(pos)
            .filter(|level| (0..=COMPOSTER_MAX_LEVEL).contains(level))
        else {
            return;
        };
        if fill == COMPOSTER_MAX_LEVEL - 1 {
            return;
        }
        if fill == COMPOSTER_MAX_LEVEL {
            // `extractProduce`: the bone meal pops out at the
            // composter centre first; only a spawned drop
            // empties the composter, so a host that cannot
            // spawn it loses nothing and retries next session.
            let centre = [
                f64::from(pos[0]) + 0.5,
                f64::from(pos[1]) + 0.5,
                f64::from(pos[2]) + 0.5,
            ];
            if self
                .spawn_item_own(
                    ItemStack::new("minecraft:bone_meal", 1),
                    centre,
                    10,
                )
                .is_none()
            {
                return;
            }
            self.composter_set_level(pos, 0);
            self.level_event(LevelEvent::Sound {
                pos: BlockPos::new(pos[0], pos[1], pos[2]),
                sound: Arc::from("minecraft:block.composter.empty"),
                volume: 1.0,
                pitch: 1.0,
            });
            fill = 0;
        }
        // Per-type counts, checked, not saturating: a corrupt
        // inventory whose seed counts overflow `u32` (per type
        // or in total) must compost nothing rather than panic
        // (debug) or mint bone meal for seeds that were never
        // spent (a saturated total). The total is checked once
        // after the fold, not after every seed stack: the
        // per-type checked adds already refuse a per-type
        // overflow mid-fold, and a total-only overflow (each
        // type in range, their sum past `u32::MAX`) is the
        // same sum whenever it is checked, so the verdict is
        // identical with one checked add instead of one per
        // stack.
        // The same fold also notes any pre-existing zero-count
        // stack: the spend below only has to sweep those (and
        // stacks it empties) out of the inventory, so recording
        // it here — a pass that already visits every stack —
        // lets that sweep be skipped entirely when neither
        // happened, instead of rescanning the whole inventory
        // with `retain` on every compost.
        let Some(counts) = counts_snapshot else {
            return;
        };
        if counts[0].checked_add(counts[1]).is_none() {
            return;
        }
        // Only the excess over the per-type retain floor is
        // spendable, and one session spends at most 20 seeds
        // however much excess there is (wiki, above). The
        // total was checked above, so the excess sum cannot
        // overflow either.
        let mut excess =
            counts.map(|count| count.saturating_sub(COMPOST_RETAIN_PER_SEED_TYPE));
        let spendable = (excess[0] + excess[1]).min(COMPOST_MAX_SEEDS_PER_SESSION);
        // Capacity cap: one layer per bone meal, full at 8,
        // and `fill` is 0..=6 here, so at least one bone meal
        // always fits; seeds past the cap stay in inventory.
        let produced = (spendable / COMPOST_SEEDS_PER_BONE_MEAL)
            .min((COMPOSTER_MAX_LEVEL - fill) as u32);
        if produced == 0 {
            return;
        }
        let max_stack = self.item_max_stack("minecraft:bone_meal");
        let ext = villager::ext_mut(&mut self.parts().mobs[mob]);
        // Spend in reverse slot order (wiki, above), never
        // dipping into a type's retained floor: each type's
        // spend is budgeted by its own excess, so spending
        // wheat can never eat the beetroot floor or the
        // reverse.
        let mut left = produced * COMPOST_SEEDS_PER_BONE_MEAL;
        let mut emptied_stack = false;
        for s in ext.inventory.iter_mut().rev() {
            if left == 0 {
                break;
            }
            if let Some(kind) = compost_seed_index(&s.item) {
                let take = s.count.min(left).min(excess[kind]);
                s.count -= take;
                emptied_stack |= take > 0 && s.count == 0;
                left -= take;
                excess[kind] -= take;
            }
        }
        // Sweep zero-count stacks only when one can exist:
        // a pre-existing one (noted by the count fold) or one
        // the spend just emptied. With neither, every stack
        // is positive and the unconditional `retain` this
        // replaces was a provable no-op rescan — the common
        // case, since the retained floor usually leaves the
        // spent seed stack part-full. When the sweep does
        // run it is the same `retain`, so a freed slot still
        // takes the bone meal below exactly as before.
        if has_zero_stack || emptied_stack {
            ext.inventory.retain(|s| s.count > 0);
        }
        if let Some(rest) =
            ext.add_item(ItemStack::new("minecraft:bone_meal", produced), max_stack)
        {
            self.spawn_item_own(rest, at, 10);
        }
        // Layer write + fill effects: one layer per bone meal
        // produced (the capacity cap above keeps this at or
        // under the full 8), then level event 1500 once
        // (`spawnComposterFillEffects`, data 1 when the state
        // changed — it always does here, `produced >= 1`).
        let next = fill + produced as i32;
        if next != fill {
            self.composter_set_level(pos, next);
            self.level_event(LevelEvent::LevelEvent {
                id: 1500,
                pos: BlockPos::new(pos[0], pos[1], pos[2]),
                data: 1,
                source: None,
            });
        }
    }
    /// The UUID of `attacker` for a hurt event on mob `id` when the queued hit
    /// carries none of its own: players through the remembered (latest) player
    /// credit, mobs through their own entity UUID. A player hit stamped with
    /// its attacker's UUID when it landed is used as-is by the caller.
    fn hurt_by_uuid(&mut self, id: u32, attacker: Who) -> Option<[i32; 4]>;
    /// The UUID of a player by connection (None for the host).
    /// Bedrock harmonization: a dedicated server has no host
    /// player, so the adapter answers `None` for `None` and the
    /// runtime-id UUID for `Some(conn)`.
    fn player_uuid_of(&self, who: Option<u32>) -> Option<[i32; 4]>;
    /// The connection of the guest acting now, if any.
    /// Bedrock harmonization (honest demote, see module header):
    /// the levels the tick passes build have no acting guest —
    /// there is no LAN host/guest split and no player is acting
    /// through them — so the default is `None`, and
    /// `player_uuid_of(lan_acting())` therefore records no
    /// pending-trade player. A level constructed for one
    /// player's trade must override this with that player's
    /// connection (runtime id, when it fits `u32`); until such a
    /// production caller exists, no adapter restates the default.
    /// An override must never invent a connection: `Some(0)` is
    /// not a player (Bedrock runtime ids start at 1, and
    /// `horizon_id` filters 0), it is a corrupt/absent acting
    /// guest — [`pending_trade_player`](Self::pending_trade_player)
    /// treats it as nobody. Demoted to `#[cfg(test)]`: no
    /// production caller/override exists (see module header),
    /// so this is not compiled into production and not live.
    #[cfg(test)]
    fn lan_acting(&self) -> Option<u32> {
        None
    }
    /// The player a pending trade records: the acting guest's
    /// UUID, resolved through `player_uuid_of`. Fail-closed —
    /// no acting guest (`lan_acting` is `None`, the tick-pass
    /// truth) and a corrupt `Some(0)` both record nobody,
    /// `player_uuid_of` is never called with `None`, so a host
    /// UUID can never leak in as the trader on a dedicated
    /// server that has no host, and a nil `[0, 0, 0, 0]` UUID
    /// back from `player_uuid_of` for a real connection (a
    /// corrupt/absent identity, the same nil sentinel
    /// `leads` refuses) records nobody either instead of
    /// stamping a phantom player a reader would trust. This
    /// is the one canonical resolution; consumers must not
    /// restate `player_uuid_of(lan_acting())` (which would
    /// stamp the phantom UUID of connection 0). Demoted to
    /// `#[cfg(test)]` with `lan_acting`: no production caller
    /// exists, so this is not compiled into production.
    #[cfg(test)]
    fn pending_trade_player(&self) -> Option<[i32; 4]> {
        match self.lan_acting() {
            Some(conn) if conn != 0 => self
                .player_uuid_of(Some(conn))
                .filter(|uuid| *uuid != [0, 0, 0, 0]),
            _ => None,
        }
    }
    /// Stamp [`pending_trade_player`](Self::pending_trade_player)
    /// as villager `id`'s `last_traded_player`; true only when
    /// stamped. The one canonical stamp (consumers must not
    /// restate `player_uuid_of(lan_acting())` + their own gate):
    /// no acting guest / corrupt `Some(0)` / nil UUID stamps
    /// nobody, a
    /// corrupt villager `id` of 0 stamps nobody either (runtime
    /// ids start at 1, so an id-0 row is a phantom, not a
    /// trader — the guest-side `Some(0)` guard alone left it
    /// stampable), and only the adult awake villager row
    /// `villager_index` resolves — alive, not removed, finite
    /// position, not sleeping, not a baby (trading is adult
    /// brain work) — takes the stamp. A villager with no
    /// extension gains none just to be stamped (readers
    /// distinguish "no extension" from a default one, as in
    /// `wake_villager`);
    /// such a row records nothing instead of inventing villager
    /// data. This records identity only: no gossip/xp is added
    /// here, so it cannot double the Trading gossip the live
    /// trade path already adds. Demoted to `#[cfg(test)]`
    /// with the rest of the trio: its sole consumer
    /// (`villagers::villager_trade_pending`) is test-only.
    #[cfg(test)]
    fn record_pending_trade_player(&mut self, id: u32) -> bool {
        if id == 0 {
            return false;
        }
        let Some(player) = self.pending_trade_player() else {
            return false;
        };
        let Some(i) = self.villager_index(id) else {
            return false;
        };
        let m = &mut self.parts().mobs[i];
        if !adult_awake_villager(m) {
            return false;
        }
        let Some(ext) = m.extra.villager.as_deref_mut() else {
            return false;
        };
        ext.last_traded_player = Some(player);
        true
    }
    /// `LivingEntity.stopSleeping` for the villager `id`, outside its own tick.
    /// The default clears the sleeping flag (`extra.ints[1]`, which
    /// `villager::sleeping` reads) and the claimed sleeping position on
    /// the villager itself; a stale id or a non-villager mob is left
    /// untouched, and a villager with no extension yet does not gain
    /// one just to clear a sleeping position it cannot hold
    /// (`villager::ext_mut` would create a default `Ext` — empty
    /// gossips/inventory, `data_finalized` false — where readers such
    /// as `villager_reputation_of` and `villager::meet` distinguish
    /// "no extension" from a default one).
    #[cfg(test)]
    fn wake_villager(&mut self, id: u32) {
        // The id-0 phantom `villager_index` refuses resolves
        // to nobody here too: this default finds its row
        // itself instead of through that gate, so it states
        // the same refusal rather than waking a corrupt row.
        if id == 0 {
            return;
        }
        if let Some(m) = self
            .parts()
            .mobs
            .iter_mut()
            .find(|m| m.id == id && m.species() == Species::Villager)
        {
            m.extra.ints[1] = 0;
            if let Some(ext) = m.extra.villager.as_deref_mut() {
                ext.sleeping_pos = None;
            }
        }
    }
    /// The index of the villager `id` in the level's mobs.
    /// A corrupt `id` of 0 resolves to nobody: runtime ids
    /// start at 1 (the same phantom `record_pending_trade_player`
    /// refuses to stamp), so an id-0 row is not a villager any
    /// pass may act on — and this default is the one gate the
    /// id-keyed defaults share (`villager_golem_check` and
    /// `villager_reputation_of` both resolve through it), so
    /// the refusal here covers them without restating it.
    /// The free `villagers::villager_index` this delegates to
    /// is still unguarded for its direct callers; guarding
    /// that spelling is that file's step, not claimed here.
    fn villager_index(&self, id: u32) -> Option<usize> {
        if id == 0 {
            return None;
        }
        crate::villagers::villager_index(self, id)
    }
    /// The largest stack of `item` (64 for an unknown item).
    fn item_max_stack(&self, item: &str) -> u32 {
        crate::villagers::item_max_stack(self.items(), item)
    }
    /// `WorkAtComposter.makeBread` for the villager at `i`.
    fn villager_make_bread(&mut self, i: usize) {
        crate::villagers::villager_make_bread(self, i);
    }
    /// `BehaviorUtils.throwItem`: toss a stack from a villager's hand toward a point.
    fn villager_throw(&mut self, from: Vec3, eye: f64, to: Vec3, stack: ItemStack) {
        crate::villagers::villager_throw(self, from, eye, to, stack);
    }
    /// `Villager.spawnGolemIfNeeded` for the villager `id`.
    fn villager_golem_check(&mut self, id: u32, needed: usize) {
        crate::villagers::villager_golem_check(self, id, needed);
    }
    /// `SpawnUtil.trySpawnMob(IRON_GOLEM, ...)` near `start`.
    fn try_spawn_iron_golem(&mut self, start: [i32; 3]) -> bool {
        crate::villagers::try_spawn_iron_golem(self, start)
    }
    /// `Villager.getPlayerReputation` of the player `uuid`.
    #[cfg(test)]
    fn villager_reputation_of(&self, id: u32, uuid: [i32; 4]) -> i32 {
        crate::villagers::villager_reputation_of(self, id, uuid)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{item_areas::ItemAreas, mob_level::MobParts};
    use horizon_client::{
        blocks::BlockFacts,
        entities::ItemEntity,
        fast_hash::FxHashSet,
        join_seq::JoinList,
        mobs::{
            Anim, Brain, Mob, MobWorld, Part,
            equip::{Facts, Slot},
            villager,
        },
        world::World,
    };
    use horizon_world::registry::BlockStateId;
    use std::collections::HashMap;

    /// A level implementing only the required services: every
    /// pure-logic service must answer through the trait defaults,
    /// so these tests pin the single canonical implementation
    /// production runs (the adapter restates none of them — see
    /// the module header).
    struct Stub {
        mobs: JoinList<Mob>,
        dropped: JoinList<ItemEntity>,
        ticked: FxHashSet<u32>,
        items: Items,
        stations: StationData,
        facts: BlockFacts,
        world: World,
        item_areas: ItemAreas,
        next_entity: u32,
        thrown: Vec<(ItemStack, [f64; 3], [f64; 3], u32)>,
        composter: Option<i32>,
        composter_reads: std::cell::Cell<usize>,
        composter_writes: Vec<([i32; 3], i32)>,
        level_events: Vec<i32>,
        sound_events: Vec<String>,
        acting: Option<u32>,
        nil_uuid: bool,
    }

    impl Stub {
        fn new(mobs: Vec<Mob>, items: Items) -> Self {
            Self {
                mobs: mobs.into_iter().collect(),
                dropped: JoinList::default(),
                ticked: FxHashSet::default(),
                items,
                stations: StationData::default(),
                facts: BlockFacts {
                    states: Vec::new(),
                    air: BlockStateId(0),
                    woods: HashMap::new(),
                    sign_texts: HashMap::new(),
                    experience: HashMap::new(),
                },
                world: World::new(BlockStateId(0), 0),
                item_areas: ItemAreas::default(),
                next_entity: 100,
                thrown: Vec::new(),
                composter: Some(0),
                composter_reads: std::cell::Cell::new(0),
                composter_writes: Vec::new(),
                level_events: Vec::new(),
                sound_events: Vec::new(),
                acting: None,
                nil_uuid: false,
            }
        }
    }

    impl MobLevel for Stub {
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
            stack: ItemStack,
            at: [f64; 3],
            pickup_delay: u32,
        ) -> Option<u32> {
            // Recorded like `spawn_item` (zero velocity) so the
            // compost-overflow drop is pinned by its test.
            self.thrown.push((stack, at, [0.0; 3], pickup_delay));
            Some(1)
        }
        fn spawn_item(
            &mut self,
            stack: ItemStack,
            at: [f64; 3],
            velocity: [f64; 3],
            pickup_delay: u32,
            _thrower: Option<[i32; 4]>,
        ) -> Option<u32> {
            self.thrown.push((stack, at, velocity, pickup_delay));
            Some(1)
        }
        fn item_entity_mut(&mut self, _id: u32) -> Option<&mut ItemEntity> {
            None
        }
        fn mob_uuid(&mut self, id: u32) -> [i32; 4] {
            [0, 0, 0, id as i32]
        }
        fn play_sound(&mut self, _event: &str, _at: [f64; 3], _volume: f32, _pitch: f32) {}
        fn take(&mut self, _collector: u32, _item: ItemEntity) {}
        fn discard_item(&mut self, _index: usize) -> ItemEntity {
            unreachable!("defaults under test never discard items")
        }
        fn on_equip_item(&mut self, _id: u32, _at: [f64; 3], _equip: bool) {}
        fn equip_prepare(&self, _index: usize, _stack: &ItemStack) -> Self::Equip {}
        fn equip_item_if_possible(&mut self, _index: usize, _stack: &ItemStack) -> Option<u32> {
            None
        }
        fn stack_facts(&self, _m: &Mob, _stack: &ItemStack, _slot: Slot) -> Facts {
            Facts::default()
        }
    }

    impl VillagerLevel for Stub {
        fn items(&self) -> &Items {
            &self.items
        }
        fn stations(&self) -> &StationData {
            &self.stations
        }
        fn mob_type(&self, id: &str) -> Option<Arc<MobType>> {
            // Only the villager type is in this stub's catalog, so
            // `spawn_mob_raw` joins villagers and refuses the rest
            // (and `try_spawn_iron_golem` still finds no golem type).
            (id == "minecraft:villager").then(|| test_mob_type(id, Species::Villager))
        }
        fn mob_world_seen<'s>(&'s self, others: &'s [Seen]) -> MobWorld<'s> {
            MobWorld::new(others)
        }
        fn set_next_entity(&mut self, id: u32) {
            self.next_entity = id;
        }
        fn biome_facts(&self, _x: i32, _y: i32, _z: i32) -> BiomeFacts {
            BiomeFacts::default()
        }
        fn mob_event_particles(&mut self, _id: u32, _event: i8) {}
        fn bonemeal_grow(&mut self, _pos: BlockPos, _stack: &mut ItemStack) -> (bool, Option<bool>) {
            (false, None)
        }
        fn bonemeal_pick(&mut self, _id: u32) -> Option<[i32; 3]> {
            None
        }
        fn level_event(&mut self, event: LevelEvent) {
            match event {
                LevelEvent::LevelEvent { id, .. } => {
                    self.level_events.push(id);
                }
                LevelEvent::Sound { sound, .. } => {
                    self.sound_events.push(sound.to_string());
                }
                _ => {}
            }
        }
        fn composter_level(&self, _pos: [i32; 3]) -> Option<i32> {
            self.composter_reads.set(self.composter_reads.get() + 1);
            self.composter
        }
        fn composter_set_level(&mut self, pos: [i32; 3], level: i32) {
            self.composter_writes.push((pos, level));
            self.composter = Some(level);
        }
        fn hurt_by_uuid(&mut self, _id: u32, _attacker: Who) -> Option<[i32; 4]> {
            None
        }
        fn player_uuid_of(&self, who: Option<u32>) -> Option<[i32; 4]> {
            // Mirrors the Bedrock adapter: no host player, a
            // connection resolves to its runtime-id UUID.
            // `nil_uuid` simulates a corrupt adapter answering
            // the nil UUID for a real connection.
            who.map(|conn| {
                if self.nil_uuid {
                    [0, 0, 0, 0]
                } else {
                    [0, 0, 0, conn as i32]
                }
            })
        }
        fn lan_acting(&self) -> Option<u32> {
            // Defaults to `None`, the production tick-pass truth
            // (the Bedrock adapter restates no override and runs
            // the trait default); a test sets `acting` to
            // simulate a level constructed for one player's trade.
            self.acting
        }
    }

    fn test_mob_type(id: &str, species: Species) -> Arc<MobType> {
        Arc::new(MobType {
            shadow: None,
            id: id.into(),
            species,
            width: 0.6,
            height: 1.95,
            eye_height: 1.62,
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
            sounds: ["entity.villager.ambient"; 3],
            sound_overrides: Default::default(),
            food: Arc::default(),
            tempt: Arc::default(),
            passenger_attachments: Vec::new(),
        })
    }

    fn farmer(id: u32) -> Mob {
        let mut m = mob(id, Species::Villager);
        m.extra.profession =
            villager::ProfessionState::from_id("minecraft:farmer");
        m
    }

    fn mob(id: u32, species: Species) -> Mob {
        let name = match species {
            Species::Villager => "minecraft:villager",
            _ => "minecraft:zombie",
        };
        Mob::new(id, test_mob_type(name, species), Vec3::ZERO, 0.0)
    }

    #[test]
    fn level_xp_thresholds_and_trade_unlock() {
        // Every threshold boundary, both sides.
        for (xp, level) in [
            (i32::MIN, 1),
            (-1, 1),
            (0, 1),
            (9, 1),
            (10, 2),
            (69, 2),
            (70, 3),
            (149, 3),
            (150, 4),
            (249, 4),
            (250, 5),
            (i32::MAX, 5),
        ] {
            assert_eq!(level_for_xp(xp), level, "xp {xp}");
        }
        assert_eq!(LEVEL_XP, [0, 10, 70, 150, 250]);
        assert!(can_level_up(1) && can_level_up(4));
        assert!(!can_level_up(5) && !can_level_up(0) && !can_level_up(6));
        assert_eq!((min_xp(1), max_xp(1)), (0, 10));
        assert_eq!((min_xp(5), max_xp(5)), (250, 250));
        assert_eq!((min_xp(6), max_xp(0), max_xp(6), max_xp(0)), (0, 0, 0, 0));
        // Unlock: at or below the villager's level, 1..=5 only.
        assert!(trade_unlocked(1, 1));
        assert!(trade_unlocked(2, 2) && trade_unlocked(1, 5));
        assert!(!trade_unlocked(2, 1) && !trade_unlocked(5, 4));
        assert!(!trade_unlocked(0, 5), "corrupt offer level");
        assert!(!trade_unlocked(6, 5), "corrupt offer level");
        assert!(!trade_unlocked(1, 0), "corrupt villager level");
        // A corrupt stored level above master earns nothing:
        // it must not list/execute master offers.
        assert!(!trade_unlocked(5, 6), "corrupt villager level");
        assert!(!trade_unlocked(1, i32::MAX), "corrupt villager level");
        assert!(trade_unlocked(5, 5), "master offer at master");
        assert!(!trade_unlocked(i32::MIN, i32::MAX), "corrupt offer level");
        assert!(!trade_unlocked(1, i32::MIN), "corrupt villager level");
        assert!(!trade_unlocked(6, i32::MAX), "corrupt pair earns nothing");
        // Wiki names/badges, one per level, corrupt is none.
        assert_eq!(
            LEVEL_NAMES,
            ["Novice", "Apprentice", "Journeyman", "Expert", "Master"]
        );
        assert_eq!(
            LEVEL_BADGES,
            ["stone", "iron", "gold", "emerald", "diamond"]
        );
        for level in 1..=MAX_LEVEL {
            assert_eq!(level_name(level), Some(LEVEL_NAMES[level as usize - 1]));
            assert_eq!(level_badge(level), Some(LEVEL_BADGES[level as usize - 1]));
        }
        assert_eq!((level_name(0), level_name(6)), (None, None));
        assert_eq!((level_badge(0), level_badge(6)), (None, None));
        assert_eq!(level_name(i32::MIN), None);
        assert_eq!(level_badge(i32::MAX), None);
        // Xp to next level: threshold distance, master/corrupt none.
        assert_eq!(xp_to_next_level(0, 1), Some(10));
        assert_eq!(xp_to_next_level(9, 1), Some(1));
        assert_eq!(xp_to_next_level(10, 2), Some(60));
        assert_eq!(xp_to_next_level(69, 2), Some(1));
        assert_eq!(xp_to_next_level(70, 3), Some(80));
        assert_eq!(xp_to_next_level(150, 4), Some(100));
        assert_eq!(xp_to_next_level(249, 4), Some(1));
        assert_eq!(xp_to_next_level(250, 5), None, "master has no next");
        assert_eq!(xp_to_next_level(999, 5), None);
        assert_eq!((xp_to_next_level(0, 0), xp_to_next_level(0, 6)), (None, None));
        // Past the threshold needs 0 more; corrupt negative
        // counts from 0; stored level ahead of xp still owes
        // the full distance from the real total.
        assert_eq!(xp_to_next_level(50, 1), Some(0));
        assert_eq!(xp_to_next_level(-100, 1), Some(10));
        assert_eq!(xp_to_next_level(5, 2), Some(65));
        // Experience bar: (earned in level, span 10/60/80/100).
        assert_eq!(level_progress(0, 1), Some((0, 10)));
        assert_eq!(level_progress(9, 1), Some((9, 10)));
        assert_eq!(level_progress(10, 2), Some((0, 60)));
        assert_eq!(level_progress(40, 2), Some((30, 60)));
        assert_eq!(level_progress(70, 3), Some((0, 80)));
        assert_eq!(level_progress(149, 3), Some((79, 80)));
        assert_eq!(level_progress(150, 4), Some((0, 100)));
        assert_eq!(level_progress(249, 4), Some((99, 100)));
        assert_eq!(level_progress(250, 5), None, "master has no span");
        assert_eq!((level_progress(0, 0), level_progress(0, 6)), (None, None));
        // Clamped into the level: ahead-of-xp stored level is
        // an empty bar, past-threshold is full, negative is 0.
        assert_eq!(level_progress(5, 2), Some((0, 60)));
        assert_eq!(level_progress(999, 2), Some((60, 60)));
        assert_eq!(level_progress(-100, 1), Some((0, 10)));
    }

    #[test]
    fn apply_trade_xp_levels_up_without_demoting_or_overflowing() {
        // Crossing one threshold unlocks exactly that level.
        let gain = apply_trade_xp(8, 1, 2);
        assert_eq!((gain.xp, gain.level_before, gain.level_after), (10, 1, 2));
        assert!(gain.leveled_up());
        // No crossing: level stands.
        let gain = apply_trade_xp(10, 2, 5);
        assert_eq!((gain.xp, gain.level_after), (15, 2));
        assert!(!gain.leveled_up());
        // A large gain crosses several thresholds at once.
        let gain = apply_trade_xp(0, 1, 250);
        assert_eq!(gain.level_after, 5);
        assert!(gain.leveled_up());
        // Stored level above what xp derives (restored pair
        // disagreeing): trading never demotes or re-locks.
        let gain = apply_trade_xp(0, 5, 2);
        assert_eq!((gain.xp, gain.level_after), (2, 5));
        assert!(!gain.leveled_up());
        // Corrupt stored levels normalise into 1..=5, but
        // normalisation alone is not a level-up: 0 -> 1 pays
        // no bonus/regen, yet offers must refresh (novice
        // offers were locked at the corrupt level), and
        // 9 -> 5 likewise refreshes without levelling up.
        let gain = apply_trade_xp(0, 0, 0);
        assert_eq!(gain.level_after, 1);
        assert!(!gain.leveled_up(), "0 -> 1 is normalisation");
        assert!(gain.needs_offer_refresh());
        let gain = apply_trade_xp(0, 9, 0);
        assert_eq!(gain.level_after, 5);
        assert!(!gain.leveled_up());
        assert!(gain.needs_offer_refresh());
        // A corrupt 0 whose xp reaches apprentice genuinely
        // levels up past novice.
        let gain = apply_trade_xp(0, 0, 10);
        assert_eq!(gain.level_after, 2);
        assert!(gain.leveled_up() && gain.needs_offer_refresh());
        // No level change: neither level-up nor refresh.
        let gain = apply_trade_xp(10, 2, 5);
        assert!(!gain.leveled_up() && !gain.needs_offer_refresh());
        // Negative gain grants nothing; total saturates.
        assert_eq!(apply_trade_xp(10, 2, -5).xp, 10);
        // Corrupt negative stored xp normalises to 0 instead of
        // persisting as a debt: the gain counts from zero.
        let gain = apply_trade_xp(-100, 1, 10);
        assert_eq!((gain.xp, gain.level_after), (10, 2));
        assert_eq!(apply_trade_xp(i32::MIN, 1, 0).xp, 0);
        let gain = apply_trade_xp(i32::MAX - 1, 5, 30);
        assert_eq!((gain.xp, gain.level_after), (i32::MAX, 5));
    }

    #[test]
    fn player_trade_xp_is_wiki_range_plus_level_up_bonus() {
        // Wiki: 3-6 player xp per trade, +5 on level-up.
        assert_eq!(
            (PLAYER_TRADE_XP_MIN, PLAYER_TRADE_XP_MAX, PLAYER_TRADE_XP_LEVEL_UP_BONUS),
            (3, 6, 5)
        );
        for roll in 3..=6 {
            assert_eq!(player_trade_xp(roll, true, false), roll);
            assert_eq!(player_trade_xp(roll, true, true), roll + 5);
        }
        // Corrupt rolls clamp into the wiki range.
        assert_eq!(player_trade_xp(i32::MIN, true, false), 3);
        assert_eq!(player_trade_xp(0, true, true), 8);
        assert_eq!(player_trade_xp(i32::MAX, true, false), 6);
        assert_eq!(player_trade_xp(100, true, true), 11);
        // No-reward offer pays nothing, bonus included.
        assert_eq!(player_trade_xp(6, false, false), 0);
        assert_eq!(player_trade_xp(6, false, true), 0);
        // Through the gain: bonus exactly when it leveled up.
        assert_eq!(apply_trade_xp(8, 1, 2).player_xp(4, true), 9);
        assert_eq!(apply_trade_xp(10, 2, 5).player_xp(4, true), 4);
        assert_eq!(apply_trade_xp(0, 1, 250).player_xp(3, true), 8);
        // Master trades still reward the player (no bonus:
        // no level-up is possible), villager xp has no effect.
        let gain = apply_trade_xp(250, 5, 30);
        assert!(!gain.leveled_up());
        assert_eq!(gain.player_xp(6, true), 6);
        // Normalising a corrupt stored level pays no bonus:
        // 0 -> 1 (or a negative stored level -> 1) crossed no
        // threshold, however the trade went.
        assert_eq!(apply_trade_xp(0, 0, 2).player_xp(6, true), 6);
        assert_eq!(apply_trade_xp(0, -3, 0).player_xp(6, true), 6);
        // But a corrupt 0 reaching apprentice does level up.
        assert_eq!(apply_trade_xp(0, 0, 10).player_xp(6, true), 11);
        // Wiki willing account: 8-11 while willing to breed,
        // the same +5 as the level-up bonus, never stacked
        // to 13-16 when both hold.
        assert_eq!(PLAYER_TRADE_XP_WILLING_BONUS, 5);
        for roll in 3..=6 {
            assert_eq!(player_trade_xp_willing(roll, true, false, true), roll + 5);
            assert_eq!(player_trade_xp_willing(roll, true, true, true), roll + 5);
            assert_eq!(player_trade_xp_willing(roll, true, false, false), roll);
        }
        // No-reward offer pays no willing bonus either, and a
        // corrupt roll still clamps before the bonus.
        assert_eq!(player_trade_xp_willing(6, false, false, true), 0);
        assert_eq!(player_trade_xp_willing(i32::MAX, true, false, true), 11);
        // Through the gain: a willing master (no level-up
        // possible) and a willing non-levelling trade both
        // pay the bonus the plain spelling missed.
        assert_eq!(apply_trade_xp(250, 5, 30).player_xp_willing(6, true, true), 11);
        assert_eq!(apply_trade_xp(10, 2, 5).player_xp_willing(4, true, true), 9);
        assert_eq!(apply_trade_xp(10, 2, 5).player_xp_willing(4, true, false), 4);
        // Willing food threshold: 12 points, corrupt negative
        // is not willing.
        assert_eq!(WILLING_FOOD_POINTS, 12);
        assert!(!villager_willing_to_breed(11));
        assert!(villager_willing_to_breed(12));
        assert!(villager_willing_to_breed(48));
        assert!(!villager_willing_to_breed(-12));
        // Level-up regeneration: 10 seconds of Regeneration I.
        assert_eq!((LEVEL_UP_REGEN_TICKS, LEVEL_UP_REGEN_AMPLIFIER), (200, 0));
        // Whole-reward resolution: one verdict for orb, regen
        // and refresh, with their different keys.
        let regen = Some(LevelUpRegen {
            ticks: 200,
            amplifier: 0,
            actor_event: 23,
        });
        assert_eq!(LEVEL_UP_ACTOR_EVENT, bedrock_actor_event(12).unwrap());
        // Plain trade: orb only.
        assert_eq!(
            apply_trade_xp(10, 2, 5).reward(4, true),
            TradeReward { orb_xp: 4, regen: None, refresh_offers: false }
        );
        // Level-up: orb +5, regen with happy particles, refresh.
        assert_eq!(
            apply_trade_xp(8, 1, 2).reward(4, true),
            TradeReward { orb_xp: 9, regen, refresh_offers: true }
        );
        // No-reward offer that levels the villager: no orb and
        // no bonus, but regeneration is not gated by
        // `reward_exp` and still applies.
        assert_eq!(
            apply_trade_xp(8, 1, 2).reward(4, false),
            TradeReward { orb_xp: 0, regen, refresh_offers: true }
        );
        // Normalising a corrupt stored level: refresh only —
        // orb without bonus, no regeneration.
        assert_eq!(
            apply_trade_xp(0, 0, 2).reward(6, true),
            TradeReward { orb_xp: 6, regen: None, refresh_offers: true }
        );
        assert_eq!(
            apply_trade_xp(0, 9, 0).reward(6, true),
            TradeReward { orb_xp: 6, regen: None, refresh_offers: true }
        );
        // Master trade: orb, no regen, no refresh.
        assert_eq!(
            apply_trade_xp(250, 5, 30).reward(6, true),
            TradeReward { orb_xp: 6, regen: None, refresh_offers: false }
        );
        // Willing without level-up: orb +5 only — willingness
        // alone grants no regeneration and refreshes nothing.
        assert_eq!(
            apply_trade_xp(10, 2, 5).reward_willing(4, true, true),
            TradeReward { orb_xp: 9, regen: None, refresh_offers: false }
        );
        // Willing level-up: orb still 8-11 (no stacking),
        // regeneration and refresh as a plain level-up.
        assert_eq!(
            apply_trade_xp(8, 1, 2).reward_willing(4, true, true),
            TradeReward { orb_xp: 9, regen, refresh_offers: true }
        );
    }

    #[test]
    fn trade_reward_and_level_name_match_the_integrator_contract() {
        // Integrator contract (module header): adopting
        // `reward_willing` in `entities::execute_trade` must
        // be behaviour-preserving against the three separate
        // keyings production uses today — orb from
        // `player_xp_willing`, regen exactly on `leveled_up`,
        // refresh exactly on `needs_offer_refresh` — for
        // every stored pair/gain/roll/flag combination,
        // corrupt stored levels included. The only new
        // output adoption adds is `regen.actor_event`.
        for xp in [-100, 0, 8, 10, 69, 70, 149, 150, 249, 250, 999] {
            for level in [-3, 0, 1, 2, 5, 6, 9] {
                for gained in [-5, 0, 2, 30, 250] {
                    let gain = apply_trade_xp(xp, level, gained);
                    for roll in [i32::MIN, 3, 6, i32::MAX] {
                        for reward_exp in [true, false] {
                            for willing in [true, false] {
                                let reward =
                                    gain.reward_willing(roll, reward_exp, willing);
                                assert_eq!(
                                    reward.orb_xp,
                                    gain.player_xp_willing(roll, reward_exp, willing),
                                    "xp {xp} level {level} gained {gained}"
                                );
                                assert_eq!(
                                    reward.regen.is_some(),
                                    gain.leveled_up(),
                                    "xp {xp} level {level} gained {gained}"
                                );
                                if let Some(regen) = reward.regen {
                                    assert_eq!(
                                        (regen.ticks, regen.amplifier, regen.actor_event),
                                        (
                                            LEVEL_UP_REGEN_TICKS,
                                            LEVEL_UP_REGEN_AMPLIFIER,
                                            LEVEL_UP_ACTOR_EVENT
                                        )
                                    );
                                }
                                assert_eq!(
                                    reward.refresh_offers,
                                    gain.needs_offer_refresh(),
                                    "xp {xp} level {level} gained {gained}"
                                );
                                // The plain spelling is the
                                // not-willing case, never a
                                // second rule.
                                assert_eq!(
                                    gain.reward(roll, reward_exp),
                                    gain.reward_willing(roll, reward_exp, false)
                                );
                            }
                        }
                    }
                }
            }
        }
        // `level_name`/`level_badge`/`level_progress`/
        // `xp_to_next_level` agree with the threshold table
        // a server-side consumer would feed them from
        // `TradeUiData`: at each threshold the derived level
        // names/badges as that tier with an empty bar owing
        // the whole span; one xp below the next threshold
        // the bar is one short and one xp is still owed;
        // master names/badges but has no bar or remainder.
        for level in 1..=MAX_LEVEL {
            let at = LEVEL_XP[level as usize - 1];
            assert_eq!(level_for_xp(at), level);
            assert_eq!(level_name(level_for_xp(at)), level_name(level));
            assert!(level_name(level).is_some() && level_badge(level).is_some());
            if level < MAX_LEVEL {
                let span = LEVEL_XP[level as usize] - at;
                assert_eq!(level_progress(at, level), Some((0, span)));
                assert_eq!(xp_to_next_level(at, level), Some(span));
                assert_eq!(
                    level_progress(at + span - 1, level),
                    Some((span - 1, span))
                );
                assert_eq!(xp_to_next_level(at + span - 1, level), Some(1));
            } else {
                assert_eq!(level_progress(at, level), None);
                assert_eq!(xp_to_next_level(at, level), None);
            }
        }
    }

    #[test]
    fn particle_effects_harmonize_to_bedrock_ids() {
        // Java 12/13 are Bedrock 23 happy / 22 angry; raw
        // 12/13 on Bedrock are fish-hook events, and unknown
        // Java events drop instead of guessing.
        assert_eq!(bedrock_actor_event(12), Some(23));
        assert_eq!(bedrock_actor_event(13), Some(22));
        assert_eq!(bedrock_actor_event(0), None);
        assert_eq!(bedrock_actor_event(-1), None);
        // 1500 composter fill: particles plus the success
        // sound only when a layer was added (data == 1).
        assert_eq!(
            bedrock_level_effect(1500, 1),
            Some(BedrockLevelEffect {
                particle: "minecraft:villager_happy",
                sound: Some("block.composter.fill_success"),
            })
        );
        assert_eq!(
            bedrock_level_effect(1500, 0).and_then(|e| e.sound),
            Some("block.composter.fill")
        );
        // 1505 bone meal: particles, no sound. Other ids
        // have no villager caller and drop.
        assert_eq!(
            bedrock_level_effect(1505, 15),
            Some(BedrockLevelEffect {
                particle: "minecraft:villager_happy",
                sound: None,
            })
        );
        assert_eq!(bedrock_level_effect(2001, 0), None);
        // Corrupt data invents no effect: 1500 data outside
        // 0/1 is not "a layer was added" — particles still
        // draw (vanilla draws them unconditionally) but
        // neither composter sound plays.
        for data in [-1, 2, i32::MAX] {
            assert_eq!(
                bedrock_level_effect(1500, data),
                Some(BedrockLevelEffect {
                    particle: "minecraft:villager_happy",
                    sound: None,
                }),
                "1500 data {data}"
            );
        }
        // 1505 data is vanilla's particle count: zero or
        // negative draws nothing, so no phantom sparkle.
        assert_eq!(bedrock_level_effect(1505, 0), None);
        assert_eq!(bedrock_level_effect(1505, -15), None);
    }

    #[test]
    fn catalog_defaults_read_the_item_table() {
        let tags = HashMap::from([(
            "minecraft:villager_picks_up".to_string(),
            HashSet::from(["minecraft:wheat".to_string()]),
        )]);
        let stub = Stub::new(Vec::new(), Items::for_tests(tags));
        assert_eq!(
            stub.villager_picks_up(),
            Some(HashSet::from(["minecraft:wheat".to_string()]))
        );
        // Unknown item: the copied 64 fallback, not a panic.
        assert_eq!(stub.item_max_stack("minecraft:stone"), 64);
        // No tag in the catalog: None, so pickup wants fall back
        // to food/profession only.
        let bare = Stub::new(Vec::new(), Items::for_tests(HashMap::new()));
        assert_eq!(bare.villager_picks_up(), None);
    }

    #[test]
    fn lan_acting_default_records_no_pending_trade_player() {
        let mut stub = Stub::new(Vec::new(), Items::for_tests(HashMap::new()));
        // The demoted default: no guest is acting through a
        // tick-pass level, so the pending-trade identity
        // resolution `player_uuid_of(lan_acting())` (the sole
        // consumer, `villagers::villager_trade_pending`, is
        // `#[cfg(test)]`) records no player — not a host player
        // either, as a Bedrock dedicated server has none.
        assert_eq!(stub.lan_acting(), None);
        assert_eq!(stub.pending_trade_player(), None);
        // The resolution an overriding trade level would feed:
        // a real connection does resolve to a UUID, so the
        // demote is the missing caller, not broken identity.
        stub.acting = Some(7);
        assert_eq!(stub.pending_trade_player(), Some([0, 0, 0, 7]));
        // Corrupt `Some(0)`: runtime ids start at 1, so this is
        // nobody — the canonical resolution must not stamp the
        // phantom UUID the direct `player_uuid_of(Some(0))`
        // restatement would produce.
        assert_eq!(stub.player_uuid_of(Some(0)), Some([0, 0, 0, 0]));
        stub.acting = Some(0);
        assert_eq!(stub.pending_trade_player(), None);
        // A real connection whose adapter answers the nil
        // UUID is likewise nobody: stamping `[0, 0, 0, 0]`
        // would record a phantom player a reader trusts.
        stub.acting = Some(7);
        stub.nil_uuid = true;
        assert_eq!(stub.player_uuid_of(Some(7)), Some([0, 0, 0, 0]));
        assert_eq!(stub.pending_trade_player(), None);
    }

    #[test]
    fn level_outcome_and_pending_trade_stamp_are_canonical() {
        // Whole-event resolution: Sound and 1500/1505 realise,
        // corrupt sounds and non-villager variants/ids drop.
        let sound = LevelEvent::Sound {
            pos: BlockPos::new(1, 64, -2),
            sound: Arc::from("minecraft:block.composter.fill"),
            volume: 1.0,
            pitch: 0.9,
        };
        assert_eq!(
            bedrock_level_outcome(&sound),
            Some(BedrockLevelOutcome::Sound {
                at: [1.5, 64.5, -1.5],
                sound: "minecraft:block.composter.fill",
                volume: 1.0,
                pitch: 0.9,
            })
        );
        for (id, volume, pitch) in [
            ("", 1.0, 1.0),
            (" minecraft:x", 1.0, 1.0),
            ("minecraft:x ", 1.0, 1.0),
            ("   ", 1.0, 1.0),
            ("minecraft:x", f32::NAN, 1.0),
            ("minecraft:x", 0.0, 1.0),
            ("minecraft:x", 1.0, f32::INFINITY),
            ("minecraft:x", 1.0, -1.0),
            // The half of the `play_mob_sound` gate this
            // resolution used to miss: the adapter strips an
            // exact `minecraft:` and broadcasts the rest
            // verbatim, so a bare namespace, a second/foreign
            // namespace, whitespace or a control character
            // inside the name, uppercase, a path slash, or an
            // empty dot segment is not a sound id any client
            // knows, and a huge-but-finite volume/pitch is
            // past the plugin-validated wire bounds.
            ("minecraft:", 1.0, 1.0),
            ("foo:entity.villager.yes", 1.0, 1.0),
            ("minecraft:minecraft:entity.villager.yes", 1.0, 1.0),
            ("MINECRAFT:entity.villager.yes", 1.0, 1.0),
            ("minecraft:entity villager.yes", 1.0, 1.0),
            ("minecraft:entity.\u{1}villager", 1.0, 1.0),
            ("minecraft:Entity.Villager.Yes", 1.0, 1.0),
            ("minecraft:entity/villager.yes", 1.0, 1.0),
            ("minecraft:.entity.villager", 1.0, 1.0),
            ("minecraft:entity..villager", 1.0, 1.0),
            ("minecraft:entity.villager.", 1.0, 1.0),
            ("minecraft:entity.villager.yes", 100.1, 1.0),
            ("minecraft:entity.villager.yes", 1.0e30, 1.0),
            ("minecraft:entity.villager.yes", 1.0, 10.1),
            ("minecraft:entity.villager.yes", 1.0, 1.0e30),
        ] {
            let bad = LevelEvent::Sound {
                pos: BlockPos::new(0, 64, 0),
                sound: Arc::from(id),
                volume,
                pitch,
            };
            assert_eq!(bedrock_level_outcome(&bad), None, "{id} {volume} {pitch}");
        }
        // The gate's edges still play: a bare (namespace-less)
        // id, volume/pitch exactly at the bounds, and a
        // broadcast name of exactly 128 bytes; one byte over
        // drops whole, refused by length before any scan.
        for (id, volume, pitch) in [
            ("block.composter.fill".to_string(), 1.0, 1.0),
            ("minecraft:entity.villager.yes".to_string(), 100.0, 10.0),
            (format!("minecraft:{}", "a".repeat(128)), 1.0, 1.0),
        ] {
            let ok = LevelEvent::Sound {
                pos: BlockPos::new(0, 64, 0),
                sound: Arc::from(id.as_str()),
                volume,
                pitch,
            };
            assert!(
                matches!(
                    bedrock_level_outcome(&ok),
                    Some(BedrockLevelOutcome::Sound { .. })
                ),
                "{id} {volume} {pitch}"
            );
        }
        let overlong = LevelEvent::Sound {
            pos: BlockPos::new(0, 64, 0),
            sound: Arc::from(format!("minecraft:{}", "a".repeat(129)).as_str()),
            volume: 1.0,
            pitch: 1.0,
        };
        assert_eq!(bedrock_level_outcome(&overlong), None);
        // 1500 excludes nobody: a named source still draws.
        let fill = LevelEvent::LevelEvent {
            id: 1500,
            pos: BlockPos::new(0, 64, 0),
            data: 1,
            source: Some(horizon_world::level::LevelEventPlayer(7)),
        };
        assert_eq!(
            bedrock_level_outcome(&fill),
            Some(BedrockLevelOutcome::Effect {
                at: [0.5, 64.5, 0.5],
                effect: BedrockLevelEffect {
                    particle: "minecraft:villager_happy",
                    sound: Some("block.composter.fill_success"),
                },
            })
        );
        for event in [
            LevelEvent::LevelEvent {
                id: 1505,
                pos: BlockPos::new(0, 64, 0),
                data: 0,
                source: None,
            },
            LevelEvent::LevelEvent {
                id: 2001,
                pos: BlockPos::new(0, 64, 0),
                data: 1,
                source: None,
            },
            LevelEvent::PrimeTnt {
                pos: BlockPos::new(0, 64, 0),
                rot: 0.0,
            },
        ] {
            assert_eq!(bedrock_level_outcome(&event), None, "{event:?}");
        }

        // A centre past the sound encoding (~268M blocks:
        // the wire casts the centre to `f32` and writes
        // `pos * 8` as `i32`, which saturates) plays no
        // sound: a `Sound` drops whole and a 1500 keeps its
        // particles, losing only the fill sound.
        for pos in [
            BlockPos::new(300_000_000, 64, 0),
            BlockPos::new(0, -300_000_000, 0),
            BlockPos::new(0, 64, i32::MAX),
        ] {
            let far_sound = LevelEvent::Sound {
                pos,
                sound: Arc::from("minecraft:x"),
                volume: 1.0,
                pitch: 1.0,
            };
            assert_eq!(bedrock_level_outcome(&far_sound), None, "{pos:?}");
            let far_fill = LevelEvent::LevelEvent {
                id: 1500,
                pos,
                data: 1,
                source: None,
            };
            assert_eq!(
                bedrock_level_outcome(&far_fill),
                Some(BedrockLevelOutcome::Effect {
                    at: [
                        f64::from(pos.x) + 0.5,
                        f64::from(pos.y) + 0.5,
                        f64::from(pos.z) + 0.5,
                    ],
                    effect: BedrockLevelEffect {
                        particle: "minecraft:villager_happy",
                        sound: None,
                    },
                }),
                "{pos:?}"
            );
        }
        // Just inside the encoding the sound still plays:
        // centre 268_435_447.5 casts to `f32` 268_435_440,
        // whose `* 8` fits `i32`; one block further the cast
        // rounds up to 268_435_456 and `* 8` saturates.
        let edge = LevelEvent::Sound {
            pos: BlockPos::new(268_435_447, 64, 0),
            sound: Arc::from("minecraft:x"),
            volume: 1.0,
            pitch: 1.0,
        };
        assert!(matches!(
            bedrock_level_outcome(&edge),
            Some(BedrockLevelOutcome::Sound { .. })
        ));
        let past = LevelEvent::Sound {
            pos: BlockPos::new(268_435_448, 64, 0),
            sound: Arc::from("minecraft:x"),
            volume: 1.0,
            pitch: 1.0,
        };
        assert_eq!(bedrock_level_outcome(&past), None);
        // Gate order (charset scan before centre/encodability,
        // so a corrupt name pays no position work) changes no
        // outcome: a charset-corrupt name drops at an
        // encodable centre, at the encoding edge, and past
        // it alike — neither gate can rescue the other.
        for pos in [
            BlockPos::new(0, 64, 0),
            BlockPos::new(268_435_447, 64, 0),
            BlockPos::new(268_435_448, 64, 0),
            BlockPos::new(i32::MIN, i32::MAX, 0),
        ] {
            for id in ["", "minecraft:Entity.Villager", "minecraft:entity..villager"] {
                let bad = LevelEvent::Sound {
                    pos,
                    sound: Arc::from(id),
                    volume: 1.0,
                    pitch: 1.0,
                };
                assert_eq!(bedrock_level_outcome(&bad), None, "{id} {pos:?}");
            }
        }

        // Canonical stamp: only a real acting guest stamps only
        // the adult awake villager that already has an ext.
        let mut trader = mob(2, Species::Villager);
        villager::ext_mut(&mut trader);
        let bare = mob(3, Species::Villager);
        // Corrupt phantom row: runtime ids start at 1, so an
        // id-0 villager with an extension is not a trader.
        let mut phantom = mob(0, Species::Villager);
        villager::ext_mut(&mut phantom);
        let mut stub = Stub::new(
            vec![mob(1, Species::Zombie), trader, bare, phantom],
            Items::for_tests(HashMap::new()),
        );
        assert!(!stub.record_pending_trade_player(2), "no acting guest");
        stub.acting = Some(0);
        assert!(!stub.record_pending_trade_player(2), "corrupt guest");
        assert_eq!(
            villager::ext(&stub.mobs[1]).and_then(|e| e.last_traded_player),
            None
        );
        stub.acting = Some(7);
        assert!(stub.record_pending_trade_player(2));
        assert_eq!(
            villager::ext(&stub.mobs[1]).and_then(|e| e.last_traded_player),
            Some([0, 0, 0, 7])
        );
        // Sleeping/baby rows and non-villagers take no stamp,
        // and the old stamp is not overwritten by a later guest.
        stub.acting = Some(8);
        stub.mobs[1].extra.ints[1] = 1;
        assert!(!stub.record_pending_trade_player(2), "sleeping");
        stub.mobs[1].extra.ints[1] = 0;
        stub.mobs[1].extra.age = -24000;
        assert!(!stub.record_pending_trade_player(2), "baby");
        assert_eq!(
            villager::ext(&stub.mobs[1]).and_then(|e| e.last_traded_player),
            Some([0, 0, 0, 7])
        );
        // Dead / removed / non-finite rows take no stamp either
        // (the same `adult_awake_villager` arms compost pins).
        stub.mobs[1].extra.age = 0;
        stub.mobs[1].health = 0.0;
        assert!(!stub.record_pending_trade_player(2), "dead");
        stub.mobs[1].health = 20.0;
        stub.mobs[1].removed = true;
        assert!(!stub.record_pending_trade_player(2), "removed");
        stub.mobs[1].removed = false;
        stub.mobs[1].position = Vec3::new(f64::NAN, 64.0, 0.0);
        assert!(!stub.record_pending_trade_player(2), "non-finite");
        assert_eq!(
            villager::ext(&stub.mobs[1]).and_then(|e| e.last_traded_player),
            Some([0, 0, 0, 7])
        );
        assert!(!stub.record_pending_trade_player(1), "zombie");
        assert!(!stub.record_pending_trade_player(99), "stale id");
        // No extension: none is created just to stamp.
        assert!(!stub.record_pending_trade_player(3), "no ext");
        assert!(villager::ext(&stub.mobs[2]).is_none());
        // Corrupt villager id 0: even with a real acting guest
        // (still Some(8)) and an extension to stamp, the
        // phantom row records nobody — the same fail-closed
        // rule as the corrupt `Some(0)` guest above.
        assert!(!stub.record_pending_trade_player(0), "phantom id");
        assert_eq!(
            villager::ext(&stub.mobs[3]).and_then(|e| e.last_traded_player),
            None
        );
        // Nil UUID for a real acting guest stamps nobody and
        // leaves the earlier real stamp untouched.
        stub.mobs[1].position = Vec3::ZERO;
        stub.nil_uuid = true;
        assert!(!stub.record_pending_trade_player(2), "nil uuid");
        assert_eq!(
            villager::ext(&stub.mobs[1]).and_then(|e| e.last_traded_player),
            Some([0, 0, 0, 7])
        );
    }

    #[test]
    fn villager_index_and_reputation_filter_by_species_and_ext() {
        let stub = Stub::new(
            vec![
                mob(1, Species::Zombie),
                mob(2, Species::Villager),
                mob(0, Species::Villager),
            ],
            Items::for_tests(HashMap::new()),
        );
        assert_eq!(stub.villager_index(2), Some(1));
        assert_eq!(stub.villager_index(1), None, "a zombie is not a villager");
        assert_eq!(stub.villager_index(99), None);
        // A corrupt id-0 row is a phantom (runtime ids start
        // at 1): it resolves to nobody, and the reputation
        // default resolving through the same gate reads 0.
        assert_eq!(stub.villager_index(0), None);
        assert_eq!(stub.villager_reputation_of(0, [1, 2, 3, 4]), 0);
        // No extension yet: reputation reads 0, never creates one.
        assert_eq!(stub.villager_reputation_of(2, [1, 2, 3, 4]), 0);
        assert!(villager::ext(&stub.mobs[1]).is_none());
    }

    #[test]
    fn wake_villager_default_is_villager_only_and_creates_no_ext() {
        let mut sleeper = mob(2, Species::Villager);
        sleeper.extra.ints[1] = 1;
        villager::ext_mut(&mut sleeper).sleeping_pos = Some([4, 64, 8]);
        let mut bare = mob(3, Species::Villager);
        bare.extra.ints[1] = 1;
        let mut zombie = mob(1, Species::Zombie);
        zombie.extra.ints[1] = 1;
        let mut phantom = mob(0, Species::Villager);
        phantom.extra.ints[1] = 1;
        let mut stub = Stub::new(
            vec![zombie, sleeper, bare, phantom],
            Items::for_tests(HashMap::new()),
        );
        stub.wake_villager(2);
        assert_eq!(stub.mobs[1].extra.ints[1], 0);
        assert_eq!(
            villager::ext(&stub.mobs[1]).and_then(|e| e.sleeping_pos),
            None
        );
        // No extension: flag clears, none is created just to wake.
        stub.wake_villager(3);
        assert_eq!(stub.mobs[2].extra.ints[1], 0);
        assert!(villager::ext(&stub.mobs[2]).is_none());
        // Non-villager and stale ids are left untouched.
        stub.wake_villager(1);
        stub.wake_villager(99);
        assert_eq!(stub.mobs[0].extra.ints[1], 1);
        assert!(villager::ext(&stub.mobs[0]).is_none());
        // The corrupt id-0 phantom is left untouched too.
        stub.wake_villager(0);
        assert_eq!(stub.mobs[3].extra.ints[1], 1);
        assert!(villager::ext(&stub.mobs[3]).is_none());
    }

    #[test]
    fn bread_throw_and_golem_defaults_have_output_effects() {
        let mut farmer = farmer(2);
        villager::ext_mut(&mut farmer)
            .inventory
            .push(ItemStack::new("minecraft:wheat", 9));
        let mut stub = Stub::new(vec![farmer], Items::for_tests(HashMap::new()));
        // Nine wheat become three loaves through the default.
        stub.villager_make_bread(0);
        let ext = villager::ext(&stub.mobs[0]).expect("ext present");
        assert_eq!(ext.count_item("minecraft:wheat"), 0);
        assert_eq!(ext.count_item("minecraft:bread"), 3);
        // Throw: 0.3F hand drop below the eye, velocity toward
        // the target at the same speed, 10-tick pickup delay.
        let k = f64::from(0.3_f32);
        stub.villager_throw(
            Vec3::new(0.0, 64.0, 0.0),
            65.62,
            Vec3::new(10.0, 64.0, 0.0),
            ItemStack::new("minecraft:bread", 1),
        );
        assert_eq!(stub.thrown.len(), 1);
        let (stack, at, velocity, delay) = &stub.thrown[0];
        assert_eq!(&*stack.item, "minecraft:bread");
        assert_eq!(*at, [0.0, 65.62 - k, 0.0]);
        assert_eq!(*velocity, [k, 0.0, 0.0]);
        assert_eq!(*delay, 10);
        // No iron-golem type in the catalog: no spawn, and the
        // entity counter is not advanced for a golem that never
        // joined; an unmeetable quorum likewise spawns nothing.
        assert!(!stub.try_spawn_iron_golem([0, 64, 0]));
        stub.villager_golem_check(2, usize::MAX);
        assert_eq!(stub.next_entity, 100);
        assert_eq!(stub.mobs.len(), 1);
    }

    #[test]
    fn spawn_and_compost_defaults_have_output_effects() {
        let mut farmer = farmer(2);
        {
            let ext = villager::ext_mut(&mut farmer);
            ext.inventory
                .push(ItemStack::new("minecraft:wheat_seeds", 24));
            ext.inventory
                .push(ItemStack::new("minecraft:beetroot_seeds", 17));
        }
        let mut stub = Stub::new(
            vec![farmer, mob(1, Species::Zombie)],
            Items::for_tests(HashMap::new()),
        );
        // Wiki excess only (Farmer: at most 20 seeds a
        // session, at least 10 of each type retained, slots
        // in reverse order): excess is 14 wheat + 7 beetroot,
        // the session cap spends 14 of it 7:1 for 2 bone
        // meal, reverse slots first — beetroot's 7 excess
        // goes before wheat's, and neither type dips under
        // its retained 10.
        stub.compost_items(0, [0, 64, 0]);
        // Layer write: 2 bone meal from fill 0 -> level 2,
        // with level event 1500 once.
        assert_eq!(stub.composter_writes, vec![([0, 64, 0], 2)]);
        assert_eq!(stub.level_events, vec![1500]);
        let ext = villager::ext(&stub.mobs[0]).expect("ext present");
        assert_eq!(ext.count_item("minecraft:wheat_seeds"), 17);
        assert_eq!(ext.count_item("minecraft:beetroot_seeds"), 10);
        assert_eq!(ext.count_item("minecraft:bone_meal"), 2);
        // Next session the remaining 7 excess wheat composts
        // for one more bone meal, landing exactly on the
        // retained floor; after that nothing is excess, so
        // further sessions compost nothing and the planting
        // stock of both types survives.
        stub.compost_items(0, [0, 64, 0]);
        stub.compost_items(0, [0, 64, 0]);
        let ext = villager::ext(&stub.mobs[0]).expect("ext present");
        assert_eq!(ext.count_item("minecraft:wheat_seeds"), 10);
        assert_eq!(ext.count_item("minecraft:beetroot_seeds"), 10);
        assert_eq!(ext.count_item("minecraft:bone_meal"), 3);
        assert_eq!(stub.composter_writes, vec![([0, 64, 0], 2), ([0, 64, 0], 3)]);
        // A non-villager row and a stale index compost nothing
        // and gain no extension — and pay no host composter
        // lookup: the mob gate runs first, so the three
        // farmer sessions above are still the only reads.
        assert_eq!(stub.composter_reads.get(), 3);
        stub.compost_items(1, [0, 64, 0]);
        stub.compost_items(99, [0, 64, 0]);
        assert_eq!(stub.composter_reads.get(), 3);
        assert!(villager::ext(&stub.mobs[1]).is_none());
        // Full 8-slot inventory whose part-spent seed stack frees
        // no slot: the bone meal drops at the villager instead of
        // vanishing with the spent seeds.
        let mut full = farmer(4);
        full.position = Vec3::new(1.0, 64.0, 2.0);
        {
            let ext = villager::ext_mut(&mut full);
            ext.inventory
                .push(ItemStack::new("minecraft:wheat_seeds", 17));
            for filler in [
                "minecraft:stone",
                "minecraft:dirt",
                "minecraft:sand",
                "minecraft:gravel",
                "minecraft:oak_log",
                "minecraft:apple",
                "minecraft:stick",
            ] {
                ext.inventory.push(ItemStack::new(filler, 1));
            }
        }
        let mut stub = Stub::new(
            vec![full, mob(5, Species::Villager)],
            Items::for_tests(HashMap::new()),
        );
        stub.compost_items(0, [1, 64, 2]);
        let ext = villager::ext(&stub.mobs[0]).expect("ext present");
        // 7 excess spent, the retained 10 stay.
        assert_eq!(ext.count_item("minecraft:wheat_seeds"), 10);
        assert_eq!(ext.count_item("minecraft:bone_meal"), 0);
        assert_eq!(stub.thrown.len(), 1);
        let (stack, at, _velocity, delay) = &stub.thrown[0];
        assert_eq!(&*stack.item, "minecraft:bone_meal");
        assert_eq!(stack.count, 1);
        assert_eq!(*at, [1.0, 64.5, 2.0]);
        assert_eq!(*delay, 10);
        // No extension yet: composting checks create none.
        stub.compost_items(1, [0, 64, 0]);
        assert!(villager::ext(&stub.mobs[1]).is_none());
        assert_eq!(stub.thrown.len(), 1);
        // Raw spawn: next id after the counter, persistent flag
        // carried, counter stored back; the join hook is the
        // Bedrock no-op default.
        let id = stub
            .spawn_mob_raw("minecraft:villager", [1.0, 64.0, 2.0], true)
            .expect("villager joins");
        assert_eq!(id, 101);
        assert_eq!(stub.next_entity, 101);
        let baby = stub.mobs.last().expect("spawned row");
        assert_eq!(baby.id, 101);
        assert!(baby.persistent);
        stub.mob_joined(stub.mobs.len() - 1, false);
        // Unknown kind: nothing joins, counter does not advance.
        assert_eq!(
            stub.spawn_mob_raw("minecraft:iron_golem", [0.0, 64.0, 0.0], false),
            None
        );
        assert_eq!(stub.next_entity, 101);
        assert_eq!(stub.mobs.len(), 3);
        // A ready composter (level 8) is emptied first, in
        // the wiki work-session order (extract, then
        // compost): one bone meal drops at the composter
        // centre (not into the inventory), the level writes
        // 0 with the empty sound, and the same session then
        // composts the 14 excess seeds into the emptied
        // composter for 2 inventory bone meal and level 2.
        let mut farmer = farmer(6);
        villager::ext_mut(&mut farmer)
            .inventory
            .push(ItemStack::new("minecraft:wheat_seeds", 24));
        let mut stub = Stub::new(
            vec![farmer], Items::for_tests(HashMap::new()));
        stub.composter = Some(8);
        stub.compost_items(0, [0, 64, 0]);
        let ext = villager::ext(&stub.mobs[0]).expect("ext present");
        assert_eq!(ext.count_item("minecraft:wheat_seeds"), 10);
        assert_eq!(ext.count_item("minecraft:bone_meal"), 2);
        assert_eq!(
            stub.composter_writes,
            vec![([0, 64, 0], 0), ([0, 64, 0], 2)]
        );
        assert_eq!(
            stub.sound_events,
            vec!["minecraft:block.composter.empty".to_string()]
        );
        assert_eq!(stub.level_events, vec![1500]);
        assert_eq!(stub.thrown.len(), 1);
        let (stack, at, _velocity, delay) = &stub.thrown[0];
        assert_eq!(&*stack.item, "minecraft:bone_meal");
        assert_eq!(stack.count, 1);
        assert_eq!(*at, [0.5, 64.5, 0.5]);
        assert_eq!(*delay, 10);
        // Extraction needs no excess seeds: a farmer at the
        // retained floor still empties a ready composter,
        // and a maturing level 7 (or a corrupt level 9)
        // extracts and composts nothing.
        stub.composter = Some(8);
        stub.compost_items(0, [0, 64, 0]);
        let ext = villager::ext(&stub.mobs[0]).expect("ext present");
        assert_eq!(ext.count_item("minecraft:wheat_seeds"), 10);
        assert_eq!(ext.count_item("minecraft:bone_meal"), 2);
        assert_eq!(stub.composter_writes.len(), 3);
        assert_eq!(stub.composter_writes[2], ([0, 64, 0], 0));
        assert_eq!(stub.thrown.len(), 2);
        assert_eq!(stub.level_events, vec![1500]);
        for level in [7, 9] {
            stub.composter = Some(level);
            stub.compost_items(0, [0, 64, 0]);
        }
        let ext = villager::ext(&stub.mobs[0]).expect("ext present");
        assert_eq!(ext.count_item("minecraft:wheat_seeds"), 10);
        assert_eq!(ext.count_item("minecraft:bone_meal"), 2);
        assert_eq!(stub.composter_writes.len(), 3);
        assert_eq!(stub.thrown.len(), 2);
        assert_eq!(stub.sound_events.len(), 2);
        // No composter at the position at all: nothing composts
        // (no bone meal minted at a phantom composter).
        stub.composter = None;
        stub.compost_items(0, [0, 64, 0]);
        let ext = villager::ext(&stub.mobs[0]).expect("ext present");
        assert_eq!(ext.count_item("minecraft:wheat_seeds"), 10);
        assert_eq!(ext.count_item("minecraft:bone_meal"), 2);
        assert_eq!(stub.thrown.len(), 2);
        // Below full a fresh farmer's seeds compost their
        // excess: 14 spent, the retained 10 stay, 2 bone meal.
        let mut farmer = farmer(6);
        villager::ext_mut(&mut farmer)
            .inventory
            .push(ItemStack::new("minecraft:wheat_seeds", 24));
        let mut stub = Stub::new(
            vec![farmer], Items::for_tests(HashMap::new()));
        stub.composter = Some(6);
        stub.compost_items(0, [0, 64, 0]);
        let ext = villager::ext(&stub.mobs[0]).expect("ext present");
        assert_eq!(ext.count_item("minecraft:wheat_seeds"), 10);
        assert_eq!(ext.count_item("minecraft:bone_meal"), 2);
        // Session + capacity caps: fill 6 has room for 2
        // layers and a session spends at most 20 seeds, so
        // 38 seeds (28 excess) mint only 2 bone meal and the
        // rest stays unconsumed instead of minting bone meal
        // the capped-at-8 layer write never paid for.
        let mut farmer = farmer(8);
        villager::ext_mut(&mut farmer)
            .inventory
            .push(ItemStack::new("minecraft:wheat_seeds", 38));
        let mut stub = Stub::new(
            vec![farmer], Items::for_tests(HashMap::new()));
        stub.composter = Some(6);
        stub.compost_items(0, [0, 64, 0]);
        let ext = villager::ext(&stub.mobs[0]).expect("ext present");
        assert_eq!(ext.count_item("minecraft:wheat_seeds"), 24);
        assert_eq!(ext.count_item("minecraft:bone_meal"), 2);
        assert_eq!(stub.composter_writes, vec![([0, 64, 0], 8)]);
        assert_eq!(stub.level_events, vec![1500]);
        // A corrupt negative fill composts nothing and writes
        // no negative layer.
        stub.composter = Some(-3);
        stub.compost_items(0, [0, 64, 0]);
        let ext = villager::ext(&stub.mobs[0]).expect("ext present");
        assert_eq!(ext.count_item("minecraft:wheat_seeds"), 24);
        assert_eq!(ext.count_item("minecraft:bone_meal"), 2);
        assert_eq!(stub.composter_writes.len(), 1);
        // Corrupt seed counts overflowing `u32` compost nothing
        // instead of panicking or minting unspent bone meal.
        let mut corrupt = farmer(7);
        {
            let ext = villager::ext_mut(&mut corrupt);
            ext.inventory
                .push(ItemStack::new("minecraft:wheat_seeds", u32::MAX));
            ext.inventory
                .push(ItemStack::new("minecraft:beetroot_seeds", 7));
        }
        let mut stub = Stub::new(
            vec![corrupt], Items::for_tests(HashMap::new()));
        stub.compost_items(0, [0, 64, 0]);
        let ext = villager::ext(&stub.mobs[0]).expect("ext present");
        assert_eq!(ext.count_item("minecraft:wheat_seeds"), u32::MAX);
        assert_eq!(ext.count_item("minecraft:bone_meal"), 0);
        // Saturated / stale entity counter: raw spawn joins
        // nothing and advances nothing (no wrap, no duplicate id).
        stub.next_entity = u32::MAX;
        assert_eq!(
            stub.spawn_mob_raw("minecraft:villager", [0.0, 64.0, 0.0], false),
            None
        );
        assert_eq!(stub.next_entity, u32::MAX);
        stub.next_entity = 6; // next id 7 is the corrupt villager's
        assert_eq!(
            stub.spawn_mob_raw("minecraft:villager", [0.0, 64.0, 0.0], false),
            None
        );
        assert_eq!(stub.next_entity, 6);
        assert_eq!(stub.mobs.len(), 1);
        // Zero-stack sweep, both arms of its gate (the sweep
        // is skipped when no zero stack can exist, so these
        // pin that it still runs — and frees the slot for
        // the bone meal — when one does): a pre-existing
        // zero-count stack is swept even though the spend
        // only part-empties the seed stack...
        let mut farmer = farmer(10);
        {
            let ext = villager::ext_mut(&mut farmer);
            ext.inventory
                .push(ItemStack::new("minecraft:wheat_seeds", 17));
            ext.inventory.push(ItemStack::new("minecraft:stone", 0));
            ext.inventory.push(ItemStack::new("minecraft:apple", 1));
        }
        let mut stub = Stub::new(vec![farmer], Items::for_tests(HashMap::new()));
        stub.compost_items(0, [0, 64, 0]);
        let ext = villager::ext(&stub.mobs[0]).expect("ext present");
        assert_eq!(ext.count_item("minecraft:wheat_seeds"), 10);
        assert_eq!(ext.count_item("minecraft:bone_meal"), 1);
        assert!(
            ext.inventory.iter().all(|s| s.count > 0),
            "pre-existing zero stack swept"
        );
        // Wheat, apple, bone meal: the stone slot is gone.
        assert_eq!(ext.inventory.iter().count(), 3);
        assert!(stub.thrown.is_empty());
        // ...and a seed stack the reverse spend empties is
        // swept too (7 excess over the pooled retained 10,
        // spent from the second stack first).
        let mut farmer = farmer(11);
        {
            let ext = villager::ext_mut(&mut farmer);
            ext.inventory
                .push(ItemStack::new("minecraft:wheat_seeds", 10));
            ext.inventory
                .push(ItemStack::new("minecraft:wheat_seeds", 7));
        }
        let mut stub = Stub::new(vec![farmer], Items::for_tests(HashMap::new()));
        stub.compost_items(0, [0, 64, 0]);
        let ext = villager::ext(&stub.mobs[0]).expect("ext present");
        assert_eq!(ext.count_item("minecraft:wheat_seeds"), 10);
        assert_eq!(ext.count_item("minecraft:bone_meal"), 1);
        assert!(
            ext.inventory.iter().all(|s| s.count > 0),
            "emptied seed stack swept"
        );
        // Retained wheat plus the bone meal, nothing else.
        assert_eq!(ext.inventory.iter().count(), 2);
        assert!(stub.thrown.is_empty());
    }

    #[test]
    fn compost_and_raw_spawn_fail_closed_off_the_awake_adult_path() {
        // Composter work is adult awake brain work: a sleeping,
        // dead, removed, baby, non-finite-position or
        // finite-but-past-encoding-position villager composts
        // nothing through the default itself (the composter
        // caller gates too, as makeBread's does, but the
        // default must not compost from a bed or from outside
        // the level for any other caller). 17 seeds is 7 over
        // the retained floor — a real awake farmer would mint
        // 1 bone meal — so every variant discriminates the
        // gate, and the mob gate runs first, so no variant
        // pays the host composter lookup either. The
        // past-encoding variants are the finite hole the old
        // `is_finite` arm left: 1e300 casts to an infinite
        // `f32` drop position, and 300M is past the
        // `-2^28..2^28` domain every encoding here uses.
        for variant in 0..7 {
            let mut farmer = farmer(2);
            villager::ext_mut(&mut farmer)
                .inventory
                .push(ItemStack::new("minecraft:wheat_seeds", 17));
            match variant {
                0 => farmer.extra.ints[1] = 1, // sleeping
                1 => farmer.health = 0.0,      // dead
                2 => farmer.removed = true,    // removed
                3 => farmer.extra.age = -24000, // baby
                4 => farmer.position = Vec3::new(f64::NAN, 64.0, 0.0),
                5 => farmer.position = Vec3::new(1e300, 64.0, 0.0),
                _ => farmer.position = Vec3::new(0.0, 64.0, -300_000_000.0),
            }
            let mut stub = Stub::new(vec![farmer], Items::for_tests(HashMap::new()));
            stub.compost_items(0, [0, 64, 0]);
            let ext = villager::ext(&stub.mobs[0]).expect("ext present");
            assert_eq!(
                ext.count_item("minecraft:wheat_seeds"),
                17,
                "variant {variant} spent seeds"
            );
            assert_eq!(ext.count_item("minecraft:bone_meal"), 0, "variant {variant}");
            assert!(stub.composter_writes.is_empty(), "variant {variant}");
            assert!(stub.level_events.is_empty(), "variant {variant}");
            assert!(stub.thrown.is_empty(), "variant {variant}");
            assert_eq!(stub.composter_reads.get(), 0, "variant {variant}");
        }
        // The encodable bound refuses no real row: the world
        // border (~30M) and the domain's own edges are still
        // adult-awake, one block past the top edge is not.
        let mut edge = mob(2, Species::Villager);
        edge.position = Vec3::new(29_999_984.0, 320.0, -29_999_984.0);
        assert!(adult_awake_villager(&edge), "world border");
        edge.position = Vec3::new(-268_435_456.0, 64.0, 268_435_455.0);
        assert!(adult_awake_villager(&edge), "encoding edges");
        edge.position.x = 268_435_456.0;
        assert!(!adult_awake_villager(&edge), "past encoding");
        // A phantom id-0 farmer composts nothing either:
        // runtime ids start at 1, and `compost_items`
        // resolves by index (not through `villager_index`'s
        // id-0 refusal), so the adult-awake gate itself must
        // refuse the row. 17 seeds is 7 over the retained
        // floor — a real farmer would mint 1 bone meal — so
        // the seeds, the layer write and the host lookup
        // (the mob gate runs first) must all stay untouched.
        let mut phantom = farmer(0);
        villager::ext_mut(&mut phantom)
            .inventory
            .push(ItemStack::new("minecraft:wheat_seeds", 17));
        let mut stub = Stub::new(vec![phantom], Items::for_tests(HashMap::new()));
        stub.compost_items(0, [0, 64, 0]);
        let ext = villager::ext(&stub.mobs[0]).expect("ext present");
        assert_eq!(ext.count_item("minecraft:wheat_seeds"), 17);
        assert_eq!(ext.count_item("minecraft:bone_meal"), 0);
        assert!(stub.composter_writes.is_empty());
        assert!(stub.level_events.is_empty());
        assert!(stub.thrown.is_empty());
        assert_eq!(stub.composter_reads.get(), 0);
        // A non-farmer carrying seeds composts nothing through
        // the default itself: composting is the farmer brain's
        // WorkAtComposter, whoever calls.
        let mut librarian = mob(2, Species::Villager);
        librarian.extra.profession =
            villager::ProfessionState::from_id("minecraft:librarian");
        villager::ext_mut(&mut librarian)
            .inventory
            .push(ItemStack::new("minecraft:wheat_seeds", 14));
        let mut stub = Stub::new(vec![librarian], Items::for_tests(HashMap::new()));
        stub.compost_items(0, [0, 64, 0]);
        let ext = villager::ext(&stub.mobs[0]).expect("ext present");
        assert_eq!(ext.count_item("minecraft:wheat_seeds"), 14);
        assert_eq!(ext.count_item("minecraft:bone_meal"), 0);
        assert!(stub.composter_writes.is_empty());
        assert!(stub.level_events.is_empty());
        // No excess, no compost: 10 wheat + 10 beetroot seeds
        // pool to 20, but each type is exactly at its
        // retained floor, so nothing composts (the pooled
        // count used to mint 2 bone meal from planting
        // stock); sniffer seeds are never composted either
        // (wiki, Farmer), however many there are.
        let mut stocked = farmer(9);
        {
            let ext = villager::ext_mut(&mut stocked);
            ext.inventory
                .push(ItemStack::new("minecraft:wheat_seeds", 10));
            ext.inventory
                .push(ItemStack::new("minecraft:beetroot_seeds", 10));
            ext.inventory
                .push(ItemStack::new("minecraft:torchflower_seeds", 30));
        }
        let mut stub = Stub::new(vec![stocked], Items::for_tests(HashMap::new()));
        stub.compost_items(0, [0, 64, 0]);
        let ext = villager::ext(&stub.mobs[0]).expect("ext present");
        assert_eq!(ext.count_item("minecraft:wheat_seeds"), 10);
        assert_eq!(ext.count_item("minecraft:beetroot_seeds"), 10);
        assert_eq!(ext.count_item("minecraft:torchflower_seeds"), 30);
        assert_eq!(ext.count_item("minecraft:bone_meal"), 0);
        assert!(stub.composter_writes.is_empty());
        assert!(stub.level_events.is_empty());
        // Raw spawn at a non-finite or finite-but-past-encoding
        // position joins nothing and advances no counter, like
        // an unknown kind.
        let mut stub = Stub::new(Vec::new(), Items::for_tests(HashMap::new()));
        for at in [
            [f64::NAN, 64.0, 0.0],
            [0.0, f64::INFINITY, 0.0],
            [0.0, 64.0, f64::NEG_INFINITY],
            [1e300, 64.0, 0.0],
            [0.0, 64.0, -300_000_000.0],
            [268_435_456.0, 64.0, 0.0],
        ] {
            assert_eq!(stub.spawn_mob_raw("minecraft:villager", at, false), None);
        }
        assert_eq!(stub.next_entity, 100);
        assert!(stub.mobs.is_empty());
        // The domain's own edges still join: the bound refuses
        // corrupt positions, not the encoding's last block.
        assert_eq!(
            stub.spawn_mob_raw(
                "minecraft:villager",
                [-268_435_456.0, 64.0, 268_435_455.0],
                false
            ),
            Some(101)
        );
        assert_eq!(stub.next_entity, 101);
        assert_eq!(stub.mobs.len(), 1);
    }
}
