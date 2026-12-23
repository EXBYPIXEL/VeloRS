//! Blocks driven by the overworld day timeline's environment attributes
//! (`gameplay/eyeblossom_open`, `gameplay/turtle_egg_hatch_chance`) and the
//! dried ghast's hydration ticks.
//!
//! Horizon copy (byte-identical before this pass), harmonized to Bedrock at
//! the boundary: the Java day-timeline windows are sampled from the single
//! owner in `environment_system::day_timeline` instead of a second
//! hard-coded copy here, and the Bedrock production windows/chances the
//! live server already used are owned here as `bedrock_*` entries so
//! `src/` delegates instead of duplicating them.
use super::{LevelAccess, LevelEvent, Sim, update::below};
use crate::registry::BlockStateId;
use horizon_core::{position::BlockPos, random::RandomSource};
use std::sync::Arc;

/// `EyeblossomBlock.Type.OPEN` and `CLOSED`'s `particleColor`.
const EYEBLOSSOM_OPEN_COLOR: u32 = 16_545_810;
const EYEBLOSSOM_CLOSED_COLOR: u32 = 6_250_335;

/// `BlockScanUtils.findBlocks` order: sections by x, z, y; blocks by y, z, x.
pub(crate) fn box_scan_order(min: BlockPos, max: BlockPos) -> Vec<BlockPos> {
    let mut out = Vec::new();
    for sx in (min.x >> 4)..=(max.x >> 4) {
        for sz in (min.z >> 4)..=(max.z >> 4) {
            for sy in (min.y >> 4)..=(max.y >> 4) {
                for y in (sy * 16).max(min.y)..=(sy * 16 + 15).min(max.y) {
                    for z in (sz * 16).max(min.z)..=(sz * 16 + 15).min(max.z) {
                        for x in (sx * 16).max(min.x)..=(sx * 16 + 15).min(max.x) {
                            out.push(BlockPos::new(x, y, z));
                        }
                    }
                }
            }
        }
    }
    out
}

/// `TURTLE_EGG_HATCH_CHANCE` from the built-in `minecraft:day` timeline
/// (1.0 around dawn, otherwise the 0.002 default; no timeline, the
/// default), sampled through `environment_system` — the one owner of the
/// window, not a hard-coded copy.
pub(crate) fn horizon_turtle_hatch_chance(has_day_timeline: bool, day_time: i64) -> f32 {
    // Sample the level module's cached built-in system (the same one the
    // eyeblossom window uses): building `System::vanilla` here re-parsed
    // the day timeline and rebuilt every attribute layer on every turtle
    // egg random tick.
    super::vanilla_environment(has_day_timeline).turtle_egg_hatch_chance(day_time)
}

/// Bedrock eyeblossom window the live server ticks by: open at night
/// (12541..=23458, the window beds allow sleep in), closed by day. This
/// is the Bedrock boundary form of `gameplay/eyeblossom_open`; the Java
/// timeline window (12600..23400) stays with `environment_system`.
pub fn bedrock_eyeblossom_open(time_of_day: i64) -> bool {
    (12541..=23458).contains(&time_of_day.rem_euclid(24000))
}

/// Bedrock turtle-egg hatch chance per random tick the live server rolls:
/// 0.002 through the night window, 0.0005 otherwise. Bedrock boundary
/// form of `gameplay/turtle_egg_hatch_chance` (the Java dawn window is
/// [`horizon_turtle_hatch_chance`]).
pub fn bedrock_turtle_egg_hatch_chance(day_time: i64) -> f64 {
    let t = day_time.rem_euclid(24000);
    if (12542..23460).contains(&t) {
        0.002
    } else {
        0.0005
    }
}

/// Whether `DriedGhastBlock.randomTick` schedules its 5000-tick hydration
/// tick: while waterlogged or still hydrated, and not already scheduled.
/// No `hydration` property (`None`) never schedules: `dried_ghast_tick`
/// bails without it, so the tick would be a guaranteed no-op re-queued
/// every 5000 ticks for as long as the block stays waterlogged.
fn dried_ghast_should_schedule(waterlogged: bool, hydration: Option<i32>, has_tick: bool) -> bool {
    hydration.is_some_and(|h| waterlogged || h > 0) && !has_tick
}

impl<L: LevelAccess + ?Sized> Sim<'_, L> {
    /// `EnvironmentAttributes.EYEBLOSSOM_OPEN` at `pos`, sampled by the level
    /// (the built-in day timeline's window where it samples nothing of its
    /// own); None (TriState.DEFAULT) leaves the flower as it is.
    fn eyeblossom_open(&self, pos: BlockPos) -> Option<bool> {
        self.level.eyeblossom_open(pos)
    }
    /// `EnvironmentAttributes.TURTLE_EGG_HATCH_CHANCE`, sampled from the
    /// built-in day timeline's single owner.
    fn turtle_hatch_chance(&self) -> f32 {
        horizon_turtle_hatch_chance(
            self.level
                .dimension_type()
                .has_timeline("minecraft:day"),
            self.level.day_time(),
        )
    }
    fn named_state(&self, name: &str) -> Option<BlockStateId> {
        self.b
            .table
            .block_by_name(name)
            .map(|b| self.b.default_of(b))
    }
    fn play(&mut self, pos: BlockPos, sound: &str, volume: f32, pitch: f32) {
        self.emit(LevelEvent::Sound {
            pos,
            sound: Arc::from(sound),
            volume,
            pitch,
        });
    }
    /// `EyeblossomBlock.Type.spawnTransformParticle`: four random draws for a
    /// lifetime and a velocity, then one trail particle from the block's
    /// centre towards `start + velocity * lifetime`, coloured by the type the
    /// block becomes (`open`).
    fn eyeblossom_particle(&mut self, pos: BlockPos, open: bool) {
        let lifetime = 0.5 + self.random().next_double();
        let velocity = [
            self.random().next_double() - 0.5,
            self.random().next_double() + 1.0,
            self.random().next_double() - 0.5,
        ];
        let target = [
            f64::from(pos.x) + 0.5 + velocity[0] * lifetime,
            f64::from(pos.y) + 0.5 + velocity[1] * lifetime,
            f64::from(pos.z) + 0.5 + velocity[2] * lifetime,
        ];
        self.emit(LevelEvent::TrailParticle {
            pos,
            target,
            color: if open {
                EYEBLOSSOM_OPEN_COLOR
            } else {
                EYEBLOSSOM_CLOSED_COLOR
            },
            duration: (20.0 * lifetime) as i32,
        });
    }
    /// `EyeblossomBlock.tryChangingState`; `long` picks the random-tick sound.
    pub(crate) fn eyeblossom_tick(&mut self, state: BlockStateId, pos: BlockPos, long: bool) {
        let b = self.b;
        let open = b.table.name(state) == "minecraft:open_eyeblossom";
        let Some(should_be_open) = self.eyeblossom_open(pos) else {
            return;
        };
        if should_be_open == open {
            return;
        }
        let new_name = if open {
            "minecraft:closed_eyeblossom"
        } else {
            "minecraft:open_eyeblossom"
        };
        let Some(next) = self.named_state(new_name) else {
            return;
        };
        self.set_block_and_update(pos, next);
        self.game_event_state(pos, "minecraft:block_change", state);
        self.eyeblossom_particle(pos, !open);
        let min = pos.offset(-3, -2, -3);
        let max = pos.offset(3, 2, 3);
        let block = b.block(state);
        for near in box_scan_order(min, max) {
            if self.state(near) != state {
                continue;
            }
            let (dx, dy, dz) = (near.x - pos.x, near.y - pos.y, near.z - pos.z);
            let distance = f64::from(dx * dx + dy * dy + dz * dz).sqrt();
            let (lo, hi) = ((distance * 5.0) as i32, (distance * 10.0) as i32);
            let delay = self
                .random()
                .next_int_between_inclusive(lo, hi)
                .unwrap_or(lo);
            self.schedule_tick(near, block, delay);
        }
        let sound = match (!open, long) {
            (true, true) => "minecraft:block.eyeblossom.open_long",
            (true, false) => "minecraft:block.eyeblossom.open",
            (false, true) => "minecraft:block.eyeblossom.close_long",
            (false, false) => "minecraft:block.eyeblossom.close",
        };
        self.play(pos, sound, 1.0, 1.0);
    }
    /// `FlowerPotBlock.randomTick` for potted eyeblossoms.
    pub(crate) fn potted_eyeblossom_tick(&mut self, state: BlockStateId, pos: BlockPos) {
        let name = self.b.table.name(state);
        let open = match name {
            "minecraft:potted_open_eyeblossom" => true,
            "minecraft:potted_closed_eyeblossom" => false,
            _ => return,
        };
        let Some(should_be_open) = self.eyeblossom_open(pos) else {
            return;
        };
        if open == should_be_open {
            return;
        }
        let other = if open {
            "minecraft:potted_closed_eyeblossom"
        } else {
            "minecraft:potted_open_eyeblossom"
        };
        let Some(next) = self.named_state(other) else {
            return;
        };
        self.set_block_and_update(pos, next);
        self.eyeblossom_particle(pos, !open);
        let sound = if open {
            "minecraft:block.eyeblossom.close_long"
        } else {
            "minecraft:block.eyeblossom.open_long"
        };
        self.play(pos, sound, 1.0, 1.0);
    }
    /// `TurtleEggBlock.randomTick`: crack, then hatch on sand.
    pub(crate) fn turtle_egg_tick(&mut self, state: BlockStateId, pos: BlockPos) {
        let b = self.b;
        let chance = self.turtle_hatch_chance();
        if !(chance > 0.0 && self.random().next_float() < chance) {
            return;
        }
        if !b
            .tag("minecraft:sand")
            .is_some_and(|t| b.in_set(self.state(below(pos)), t))
        {
            return;
        }
        let hatch = b.table.int(state, b.props.hatch);
        let pitch = 0.9 + self.random().next_float() * 0.2;
        if hatch < 2 {
            self.play(pos, "minecraft:entity.turtle.egg_crack", 0.7, pitch);
            let next = b.table.set_int(state, b.props.hatch, hatch + 1);
            self.set_block(pos, next, 2);
            self.game_event_state(pos, "minecraft:block_change", state);
        } else {
            self.play(pos, "minecraft:entity.turtle.egg_hatch", 0.7, pitch);
            self.remove_block(pos, false);
            self.game_event_state(pos, "minecraft:block_destroy", state);
            for _ in 0..b.table.int(state, b.props.eggs) {
                self.level_event(2001, pos, state.0 as i32);
            }
            // Baby turtles are entities the caller spawns (one per egg).
            self.emit(LevelEvent::BlockEvent {
                pos,
                state,
                kind: "hatch_turtles",
            });
        }
    }
    /// `SnifferEggBlock.tick`: crack twice, then hatch a snifflet.
    pub(crate) fn sniffer_egg_tick(&mut self, state: BlockStateId, pos: BlockPos) {
        let b = self.b;
        let hatch = b.table.int(state, b.props.hatch);
        let pitch = 0.9 + self.random().next_float() * 0.2;
        if hatch < 2 {
            self.play(pos, "minecraft:block.sniffer_egg.crack", 0.7, pitch);
            self.set_block(pos, b.table.set_int(state, b.props.hatch, hatch + 1), 2);
        } else {
            self.play(pos, "minecraft:block.sniffer_egg.hatch", 0.7, pitch);
            self.destroy_block(pos, false, 512);
            // The snifflet is an entity the caller spawns.
            self.emit(LevelEvent::BlockEvent {
                pos,
                state,
                kind: "hatch_sniffer",
            });
        }
    }
    /// `DriedGhastBlock.tick`: hydrate while waterlogged, dry out otherwise.
    pub(crate) fn dried_ghast_tick(&mut self, state: BlockStateId, pos: BlockPos) {
        let b = self.b;
        let Some(key) = b.table.key_of("hydration") else {
            return;
        };
        let hydration = b.table.int(state, key);
        if b.table.bool(state, b.props.waterlogged) {
            if hydration < 3 {
                self.play(pos, "minecraft:block.dried_ghast.transition", 1.0, 1.0);
                let next = b.table.set_int(state, key, hydration + 1);
                self.set_block(pos, next, 2);
                self.game_event_state(pos, "minecraft:block_change", state);
            } else {
                self.remove_block(pos, false);
                // The happy ghastling is an entity the caller spawns.
                self.emit(LevelEvent::BlockEvent {
                    pos,
                    state,
                    kind: "spawn_ghastling",
                });
            }
        } else if hydration > 0 {
            let next = b.table.set_int(state, key, hydration - 1);
            self.set_block(pos, next, 2);
            self.game_event_state(pos, "minecraft:block_change", state);
        }
    }
    /// `DriedGhastBlock.randomTick`: keep a 5000-tick hydration tick scheduled.
    pub(crate) fn dried_ghast_random_tick(&mut self, state: BlockStateId, pos: BlockPos) {
        let b = self.b;
        let hydration = b
            .table
            .key_of("hydration")
            .map(|k| b.table.int(state, k));
        let block = b.block(state);
        if dried_ghast_should_schedule(
            b.table.bool(state, b.props.waterlogged),
            hydration,
            self.ticks.has_block_tick(pos, block),
        ) {
            self.schedule_tick(pos, block, 5000);
        }
    }
}

#[cfg(test)]
mod bedrock_timeline_tests {
    use super::*;

    #[test]
    fn bedrock_windows_keep_the_live_server_values() {
        assert!(!bedrock_eyeblossom_open(12540));
        assert!(bedrock_eyeblossom_open(12541));
        assert!(bedrock_eyeblossom_open(23458));
        assert!(!bedrock_eyeblossom_open(23459));
        assert!(bedrock_eyeblossom_open(18000 + 24000));
        assert_eq!(bedrock_turtle_egg_hatch_chance(12541), 0.0005);
        assert_eq!(bedrock_turtle_egg_hatch_chance(12542), 0.002);
        assert_eq!(bedrock_turtle_egg_hatch_chance(23459), 0.002);
        assert_eq!(bedrock_turtle_egg_hatch_chance(23460), 0.0005);
        assert_eq!(bedrock_turtle_egg_hatch_chance(i64::MIN), 0.002);
        assert_eq!(bedrock_turtle_egg_hatch_chance(i64::MAX), 0.0005);
    }

    #[test]
    fn horizon_turtle_chance_samples_the_day_timeline_owner() {
        assert_eq!(horizon_turtle_hatch_chance(true, 21061), 0.002);
        assert_eq!(horizon_turtle_hatch_chance(true, 21062), 1.0);
        assert_eq!(horizon_turtle_hatch_chance(true, 21904), 1.0);
        assert_eq!(horizon_turtle_hatch_chance(true, 21905), 0.002);
        assert_eq!(horizon_turtle_hatch_chance(false, 21500), 0.002);
    }

    #[test]
    fn dried_ghast_random_tick_never_schedules_a_tick_that_cannot_run() {
        // No hydration property: dried_ghast_tick bails, so even a
        // waterlogged block must not queue the 5000-tick no-op.
        assert!(!dried_ghast_should_schedule(true, None, false));
        assert!(!dried_ghast_should_schedule(false, None, false));
        // Property present: waterlogged or still hydrated schedules,
        // dry and fully dried does not, and never twice.
        assert!(dried_ghast_should_schedule(true, Some(0), false));
        assert!(dried_ghast_should_schedule(false, Some(1), false));
        assert!(!dried_ghast_should_schedule(false, Some(0), false));
        assert!(!dried_ghast_should_schedule(true, Some(3), true));
    }
}
